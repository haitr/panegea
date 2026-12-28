//! App state: tabs of panel trees, focus, Mod mode, popups. Frontends feed keys, mouse events and panel events in
//! and draw what the fields say.
use crate::action::{Action, ModKey, normalize};
use crate::config::{Config, PaneSpec};
use crate::layout::{Axis, Divider, PaneId, Tree, hit};
use crate::pane::{Pane, PaneEvent, Sink};
use crate::select::{Selection, base64, top};
use crate::theme::Styles;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const WHEEL_LINES: i32 = 3;

pub struct Tab {
    pub title: String,
    pub tree: Tree,
    /// The focused panel; kept per tab.
    pub focus: PaneId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Help,
    /// "Quit?" with yes / no.
    Quit,
}

/// What the held left button is doing.
enum Drag {
    Divider(Divider),
    Select(PaneId),
    /// Began in a program that takes the mouse; it gets the rest too.
    Program(PaneId),
}

pub struct App {
    pub cfg: Config,
    pub styles: Styles,
    pub panes: BTreeMap<PaneId, Pane>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    /// The focused panel fills the tab.
    pub maximized: bool,
    /// In Mod mode since then.
    pub mod_since: Option<Instant>,
    pub popup: Option<Popup>,
    pub selection: Option<(PaneId, Selection)>,
    pub quit: bool,
    drag: Option<Drag>,
    area: Rect,
    next_id: PaneId,
    sink: Sink,
    clipboard: Vec<String>,
    closing: Vec<JoinHandle<()>>,
}

/// A panel's content: its box without the border.
pub fn inner(r: Rect) -> Rect {
    r.inner(ratatui::layout::Margin::new(1, 1))
}

impl App {
    /// Starts every panel. `area`: where panels go (the window without the status bar).
    pub fn new(cfg: Config, area: Rect, sink: Sink) -> Self {
        let mut specs: Vec<PaneSpec> = Vec::new();
        let tabs = cfg
            .layout
            .tabs()
            .into_iter()
            .map(|(title, node)| {
                let tree = Tree::build(node, &mut |n| {
                    specs.push(cfg.spec(n).expect("checked by Config"));
                    specs.len() - 1
                });
                Tab { title, focus: tree.leaves()[0], tree }
            })
            .collect();
        let mut app = Self {
            styles: Styles::new(cfg.theme, &cfg.theme_overrides),
            cfg,
            panes: BTreeMap::new(),
            tabs,
            tab: 0,
            maximized: false,
            mod_since: None,
            popup: None,
            selection: None,
            quit: false,
            drag: None,
            area,
            next_id: specs.len(),
            sink,
            clipboard: Vec::new(),
            closing: Vec::new(),
        };
        for (id, spec) in specs.into_iter().enumerate() {
            app.open(id, spec);
        }
        app
    }

    /// Start a panel already placed in a tree, at its real size so nothing is drawn twice.
    fn open(&mut self, id: PaneId, spec: PaneSpec) {
        let rect = self.tabs.iter().flat_map(|t| t.tree.rects(self.area)).find(|(p, _)| *p == id);
        let r = inner(rect.map_or(self.area, |(_, r)| r));
        self.panes.insert(id, Pane::new(id, spec, r.height, r.width, self.cfg.scrollback, self.sink.clone()));
    }

    pub fn focus(&self) -> PaneId {
        self.tabs[self.tab].focus
    }

    fn focused(&mut self) -> &mut Pane {
        let id = self.focus();
        self.panes.get_mut(&id).expect("the focused panel exists")
    }

    /// Visible panels of the current tab.
    pub fn rects(&self) -> Vec<(PaneId, Rect)> {
        if self.maximized { vec![(self.focus(), self.area)] } else { self.tabs[self.tab].tree.rects(self.area) }
    }

    /// 1-based number of a panel in the current tab: its focus_N.
    pub fn number(&self, id: PaneId) -> Option<usize> {
        self.tabs[self.tab].tree.leaves().iter().position(|p| *p == id).map(|i| i + 1)
    }

    pub fn set_area(&mut self, area: Rect) {
        if self.area != area {
            self.area = area;
            self.fit();
        }
    }

    /// Give every program the size its panel has now.
    fn fit(&mut self) {
        let mut rects: Vec<_> = self.tabs.iter().flat_map(|t| t.tree.rects(self.area)).collect();
        if self.maximized {
            rects.push((self.focus(), self.area));
            let id = self.focus();
            let first = rects.iter().position(|(p, _)| *p == id).unwrap_or(0);
            rects.remove(first); // the maximized size replaces the tree's
        }
        for (id, r) in rects {
            let r = inner(r);
            if let Some(p) = self.panes.get_mut(&id) {
                p.resize(r.height, r.width);
            }
        }
    }

    /// Focusing another panel ends maximize.
    fn set_focus(&mut self, id: PaneId) {
        if self.focus() != id {
            self.tabs[self.tab].focus = id;
            if std::mem::take(&mut self.maximized) {
                self.fit();
            }
        }
    }

    pub fn set_tab(&mut self, i: usize) {
        if i < self.tabs.len() && i != self.tab {
            let restore = std::mem::take(&mut self.maximized);
            self.tab = i;
            self.selection = None;
            if restore {
                self.fit();
            }
        }
    }

    pub fn event(&mut self, ev: PaneEvent) {
        match ev {
            PaneEvent::Output(id, data) => {
                if let Some(p) = self.panes.get_mut(&id) {
                    p.output(&data);
                    self.clipboard.extend(p.take_clipboard());
                    // Each new line now drops the oldest, which shifts the row numbers a selection is made of.
                    if p.screen().scrollback_len() >= self.cfg.scrollback && self.selection.is_some_and(|(s, _)| s == id) {
                        self.selection = None;
                    }
                }
            }
            PaneEvent::Exit(id, 0) => self.close(id),
            PaneEvent::Exit(id, code) => {
                if let Some(p) = self.panes.get_mut(&id) {
                    // Windows reports crashes and closed consoles as large codes, usually read in hex.
                    p.ended = Some(if code > 0xFFFF { format!("exit code {code:#x}") } else { format!("exit code {code}") });
                }
            }
        }
    }

    /// Base64 texts for the terminal's clipboard since the last call.
    pub fn take_clipboard(&mut self) -> Vec<String> {
        std::mem::take(&mut self.clipboard)
    }

    fn close(&mut self, id: PaneId) {
        let Some(mut pane) = self.panes.remove(&id) else { return };
        self.closing.extend(pane.kill());
        self.closing.retain(|h| !h.is_finished());
        if self.selection.is_some_and(|(p, _)| p == id) {
            self.selection = None;
        }
        self.drag = None;
        let Some(i) = self.tabs.iter().position(|t| t.tree.leaves().contains(&id)) else { return };
        let tab = &mut self.tabs[i];
        let at = tab.tree.leaves().iter().position(|p| *p == id).unwrap_or(0);
        match std::mem::replace(&mut tab.tree, Tree::Leaf(id)).close(id) {
            Some(tree) => {
                let leaves = tree.leaves();
                tab.tree = tree;
                if tab.focus == id {
                    tab.focus = leaves[at.min(leaves.len() - 1)];
                    if i == self.tab {
                        self.maximized = false;
                    }
                }
            }
            None => {
                if self.tabs.len() == 1 {
                    self.quit = true;
                    // Keep the tab: `focus` must stay readable, but nothing is drawn after quitting.
                    return;
                }
                self.tabs.remove(i);
                if i == self.tab {
                    self.maximized = false;
                }
                if self.tab > i || self.tab == self.tabs.len() {
                    self.tab -= 1;
                }
            }
        }
        self.fit();
    }

    /// End every panel; waits briefly so no program is left behind.
    pub fn shutdown(&mut self) {
        let mut handles = std::mem::take(&mut self.closing);
        handles.extend(self.panes.values_mut().filter_map(Pane::kill));
        let end = Instant::now() + Duration::from_secs(3);
        while handles.iter().any(|h| !h.is_finished()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The Mod key was tapped or pressed: enter Mod mode, or leave it.
    pub fn mod_key(&mut self) {
        if self.popup.is_none() {
            self.mod_since = if self.mod_since.is_some() { None } else { Some(Instant::now()) };
        }
    }

    pub fn key(&mut self, ev: KeyEvent) {
        // The kitty keyboard protocol also reports modifiers and locks pressed alone: the Shift of a capital Y is no key.
        let alone = matches!(ev.code, KeyCode::Modifier(_) | KeyCode::CapsLock | KeyCode::NumLock | KeyCode::ScrollLock);
        if alone || ev.kind == KeyEventKind::Release {
            return;
        }
        if let Some(p) = self.popup.take() {
            if p == Popup::Quit && matches!(ev.code, KeyCode::Enter | KeyCode::Char('y' | 'Y')) {
                self.quit = true;
            }
            return;
        }
        if self.cfg.mod_key == ModKey::Key(normalize((ev.code, ev.modifiers))) {
            return self.mod_key();
        }
        if self.mod_since.is_some() {
            if ev.code == KeyCode::Esc {
                self.mod_since = None;
            } else if let Some(a) = self.cfg.keymap.get(&ev) {
                // Resizing takes repeated presses and an animation shows only in Mod mode, so these never end it.
                if !self.cfg.sticky && !matches!(a, Action::Resize(_) | Action::Animation) {
                    self.mod_since = None;
                }
                self.action(a);
            }
            return;
        }
        self.selection = None;
        self.focused().key(&ev);
    }

    /// With a popup or Mod mode open the text cannot be meant for a program, so it is ignored.
    pub fn paste(&mut self, text: &str) {
        if self.popup.is_none() && self.mod_since.is_none() {
            self.selection = None;
            self.focused().paste(text);
        }
    }

    /// Clears the focused panel; also for the terminal's own "clear", which wiped the window but is meant for one panel.
    pub fn cleared(&mut self) {
        self.selection = None;
        self.focused().clear();
    }

    fn action(&mut self, a: Action) {
        let id = self.focus();
        match a {
            Action::Focus(n) => {
                if let Some(&p) = self.tabs[self.tab].tree.leaves().get(usize::from(n) - 1) {
                    self.set_focus(p);
                }
            }
            Action::Maximize => {
                self.maximized = !self.maximized;
                self.fit();
            }
            Action::SplitRight => self.split(Axis::Horizontal),
            Action::SplitDown => self.split(Axis::Vertical),
            Action::Close => self.close(id),
            Action::Clear => self.cleared(),
            Action::Resize(dir) => {
                if !self.maximized {
                    let step = if matches!(dir, crate::action::Dir::Left | crate::action::Dir::Right) { 2 } else { 1 };
                    self.tabs[self.tab].tree.resize(id, dir, step, self.area);
                    self.fit();
                }
            }
            Action::NextTab => self.set_tab((self.tab + 1) % self.tabs.len()),
            Action::PrevTab => self.set_tab((self.tab + self.tabs.len() - 1) % self.tabs.len()),
            Action::Animation => self.cfg.animation = self.cfg.animation.next(),
            Action::Help => self.open_popup(Popup::Help),
            Action::Quit => self.open_popup(Popup::Quit),
        }
    }

    fn open_popup(&mut self, p: Popup) {
        self.mod_since = None;
        self.popup = Some(p);
    }

    fn split(&mut self, axis: Axis) {
        let at = self.focus();
        let spec = PaneSpec { name: None, cmd: None, ..self.panes[&at].spec.clone() };
        let id = self.next_id;
        self.next_id += 1;
        self.maximized = false;
        self.tabs[self.tab].tree.split(at, axis, id);
        self.tabs[self.tab].focus = id;
        self.open(id, spec);
        self.fit();
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        if self.popup.is_some() {
            return;
        }
        let (x, y) = (m.column, m.row);
        if let MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) = m.kind
            && self.drag.is_some()
        {
            return self.dragging(m);
        }
        let rects = self.rects();
        let Some((id, r)) = hit(&rects, x, y) else { return };
        // Hovering focuses, but not while a key for the focused panel is awaited or a button is held.
        let hover = m.kind == MouseEventKind::Moved && self.mod_since.is_none();
        if (hover || matches!(m.kind, MouseEventKind::Down(_))) && !self.maximized {
            self.set_focus(id);
        }
        let left = m.kind == MouseEventKind::Down(MouseButton::Left);
        if left {
            self.selection = None;
            let dividers = self.tabs[self.tab].tree.dividers(self.area);
            if !self.maximized && let Some(d) = dividers.into_iter().find(|d| d.hit(x, y)) {
                self.drag = Some(Drag::Divider(d));
                return;
            }
        }
        let c = inner(r);
        if !c.contains((x, y).into()) {
            return;
        }
        let pane = self.panes.get_mut(&id).expect("a drawn panel exists");
        if pane.wants_mouse() {
            pane.mouse(m.kind, m.modifiers, x - c.x, y - c.y);
            if left {
                self.drag = Some(Drag::Program(id));
            }
            return;
        }
        match m.kind {
            MouseEventKind::ScrollUp => pane.scroll(WHEEL_LINES),
            MouseEventKind::ScrollDown => pane.scroll(-WHEEL_LINES),
            MouseEventKind::Down(MouseButton::Left) => {
                let at = (top(pane.screen()) + usize::from(y - c.y), x - c.x);
                self.selection = Some((id, Selection { from: at, to: at }));
                self.drag = Some(Drag::Select(id));
            }
            _ => {}
        }
    }

    /// Left button moved or released after a press that started a drag.
    fn dragging(&mut self, m: MouseEvent) {
        let up = matches!(m.kind, MouseEventKind::Up(_));
        let rects = self.rects();
        // The cell under the mouse, kept inside the panel the drag began in.
        let cell = |id: PaneId| {
            let c = inner(rects.iter().find(|(p, _)| *p == id)?.1);
            let x = m.column.clamp(c.x, c.right().max(c.x + 1) - 1) - c.x;
            let y = m.row.clamp(c.y, c.bottom().max(c.y + 1) - 1) - c.y;
            Some((x, y))
        };
        match &self.drag {
            Some(Drag::Divider(d)) => {
                let (d, to) = (d.clone(), d.along(m.column, m.row));
                self.tabs[self.tab].tree.move_divider(&d, to);
                // Programs get their new size once, on release: every resize makes them redraw.
                if up {
                    self.fit();
                }
            }
            Some(Drag::Select(id)) => {
                if let (Some((x, y)), Some((_, sel)), Some(p)) = (cell(*id), &mut self.selection, self.panes.get_mut(id)) {
                    if m.kind == MouseEventKind::Drag(MouseButton::Left) {
                        sel.to = (top(p.screen()) + usize::from(y), x);
                    }
                    let text = if up { sel.text(p.screen_mut()) } else { String::new() };
                    if !text.is_empty() {
                        self.clipboard.push(base64(text.as_bytes()));
                    }
                }
            }
            Some(Drag::Program(id)) => {
                if let (Some((x, y)), Some(p)) = (cell(*id), self.panes.get(id)) {
                    p.mouse(m.kind, m.modifiers, x, y);
                }
            }
            None => {}
        }
        if up {
            self.drag = None;
        }
    }
}
