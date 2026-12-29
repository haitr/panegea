//! The questions of `panegea init` and of `panegea` without a layout: a list with a preview, drawn below the prompt instead of over the whole window.
use anyhow::{Result, bail};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::crossterm::terminal::disable_raw_mode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame, TerminalOptions, Viewport};
use std::io::{IsTerminal, stdin, stdout};
use panegea_core::config::Project;
use panegea_core::layout::{Node, Tree};
use panegea_core::template::{self, Template};
use panegea_core::theme::Styles;

/// Rows and columns used at most, whatever the window's size.
const HEIGHT: u16 = 19;
const WIDTH: u16 = 80;
/// Columns of the list, and the fewest that are worth a preview beside it.
const LIST: u16 = 24;
const PREVIEW: u16 = 30;

/// What to do when there is no layout to open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    /// Go on with `panegea init`.
    Create,
    /// Run the default layout; nothing is saved.
    Default,
}

impl Missing {
    const ALL: [Missing; 2] = [Missing::Create, Missing::Default];
}

#[derive(Debug, PartialEq)]
enum Step {
    Stay,
    Cancel,
    Take,
}

/// What is shown beside the list.
enum Preview {
    Panels(Node),
    Note(String),
}

struct Picker<'a> {
    styles: &'a Styles,
    title: &'static str,
    question: String,
    /// What Enter does, for the hint.
    enter: &'static str,
    items: Vec<(&'static str, Preview)>,
    selected: usize,
    /// Asked before an item is taken.
    confirm: Option<String>,
    /// `confirm` is being asked.
    asking: bool,
}

fn file_name(p: &Project) -> String {
    p.file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl<'a> Picker<'a> {
    /// Which layout to save.
    fn layouts(p: &'a Project) -> Result<Self> {
        let file = file_name(p);
        Ok(Self {
            styles: &p.styles,
            title: "Layout",
            question: format!("Which layout should {file} start with?"),
            enter: "save and launch",
            items: template::ALL.iter().map(|t| Ok((t.title, Preview::Panels(t.node()?)))).collect::<Result<_>>()?,
            selected: 0,
            confirm: p.file.exists().then(|| format!("Overwrite {file}?")),
            asking: false,
        })
    }

    /// What to do without a layout file; the items match `Missing::ALL`.
    fn missing(p: &'a Project) -> Result<Self> {
        let file = file_name(p);
        let create = format!("Choose a layout, save it as {file} in this folder and open it.");
        Ok(Self {
            styles: &p.styles,
            title: "No layout",
            question: format!("There is no {file} here. What now?"),
            enter: "select",
            items: vec![
                ("Create a file", Preview::Note(create)),
                ("Run the default", Preview::Panels(template::DEFAULT.node()?)),
            ],
            selected: 0,
            confirm: None,
            asking: false,
        })
    }

    fn key(&mut self, k: KeyEvent) -> Step {
        // Windows also reports releases, the first one from the Enter that started this command.
        if k.kind != KeyEventKind::Press {
            return Step::Stay;
        }
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            return Step::Cancel;
        }
        if self.asking {
            if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                return Step::Take;
            }
            self.asking = false;
            return Step::Stay;
        }
        let n = self.items.len();
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1) % n,
            KeyCode::Char(c) => {
                if let Some(i) = c.to_digit(10).map(|d| d as usize).filter(|d| (1..=n).contains(d)) {
                    self.selected = i - 1;
                }
            }
            KeyCode::Enter if self.confirm.is_some() => self.asking = true,
            KeyCode::Enter => return Step::Take,
            KeyCode::Esc => return Step::Cancel,
            _ => {}
        }
        Step::Stay
    }

    fn draw(&self, f: &mut Frame) {
        let s = self.styles;
        let area = Rect { width: f.area().width.min(WIDTH), ..f.area() };
        let one = Constraint::Length(1);
        let [rule, chip, _, question, _, main, _, foot] =
            Layout::vertical([one, one, one, one, one, Constraint::Fill(1), one, one]).areas(area);
        f.render_widget(Block::new().borders(Borders::TOP).border_style(s.border), rule);
        f.render_widget(Line::from(Span::styled(format!(" □ {} ", self.title), s.statusbar_mod)), chip);
        f.render_widget(Line::raw(self.question.as_str()).bold(), question);
        let rows = self.items.iter().enumerate().map(|(i, (title, _))| {
            let (mark, style) = if i == self.selected { ("❯", s.title) } else { (" ", Style::new()) };
            let number = Span::styled(format!("{}. ", i + 1), s.muted);
            Line::from(vec![Span::styled(format!("{mark} "), s.title), number, Span::styled(*title, style)])
        });
        f.render_widget(Paragraph::new(rows.collect::<Vec<_>>()), main);
        if main.width >= LIST + PREVIEW {
            let frame = Block::bordered().border_style(s.border).padding(Padding::symmetric(2, 1));
            let r = Rect { x: main.x + LIST, width: main.width - LIST, ..main };
            match &self.items[self.selected].1 {
                Preview::Panels(node) => preview(f, s, node, frame.inner(r)),
                Preview::Note(text) => {
                    f.render_widget(Paragraph::new(text.as_str()).wrap(Wrap { trim: true }).style(s.muted), frame.inner(r));
                }
            }
            f.render_widget(frame, r);
        }
        f.render_widget(
            match &self.confirm {
                Some(question) if self.asking => Line::styled(format!("{question} y/N"), s.error),
                _ => Line::styled(format!("Enter to {} · ↑/↓ to navigate · Esc to cancel", self.enter), s.muted),
            },
            foot,
        );
    }
}

/// The first tab's panels as they will be placed, each with its name; below them the tabs, if any, as in the status bar.
fn preview(f: &mut Frame, s: &Styles, node: &Node, mut area: Rect) {
    let tabs = node.tabs();
    if tabs.len() > 1 {
        let [panels, bar] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
        area = panels;
        let titles = tabs.iter().enumerate();
        let titles = titles.flat_map(|(i, (t, _))| [Span::styled(format!(" {t} "), if i == 0 { s.title } else { s.muted }), Span::styled("│", s.muted)]);
        f.render_widget(Line::from_iter(titles), bar);
    }
    let mut panels = Vec::new();
    let tree = Tree::build(tabs[0].1, &mut |n| {
        panels.push(n.clone());
        panels.len() - 1
    });
    for (id, r) in tree.rects(area) {
        let p = &panels[id];
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(s.border)
            .title(Line::styled(format!(" {} ", p.name.as_deref().unwrap_or_default()), s.title));
        f.render_widget(block, r);
    }
}

pub fn can_ask() -> bool {
    stdin().is_terminal() && stdout().is_terminal()
}

/// Asks which layout to save; `None` when cancelled.
pub fn pick(project: &Project) -> Result<Option<&'static Template>> {
    if !can_ask() {
        bail!("`init` needs a terminal to ask which layout to use");
    }
    Ok(run(Picker::layouts(project)?)?.map(|i| &template::ALL[i]))
}

/// Asks what to do without a layout; `None` when cancelled.
pub fn ask_missing(project: &Project) -> Result<Option<Missing>> {
    Ok(run(Picker::missing(project)?)?.map(|i| Missing::ALL[i]))
}

/// The chosen item. The terminal is back to normal afterwards.
fn run(mut picker: Picker) -> Result<Option<usize>> {
    let opened = ratatui::try_init_with_options(TerminalOptions { viewport: Viewport::Inline(HEIGHT) });
    let result = opened.map_err(Into::into).and_then(|mut terminal| {
        let result = ask(&mut terminal, &mut picker);
        wipe(&mut terminal).and(result)
    });
    // Not `ratatui::restore`: it also leaves the alternate screen, which was never entered.
    disable_raw_mode()?;
    result
}

fn ask(terminal: &mut DefaultTerminal, picker: &mut Picker) -> Result<Option<usize>> {
    loop {
        terminal.draw(|f| picker.draw(f))?;
        // Read here, not on a thread: one left behind would take the app's first key.
        if let Event::Key(k) = event::read()? {
            match picker.key(k) {
                Step::Stay => {}
                Step::Cancel => return Ok(None),
                Step::Take => return Ok(Some(picker.selected)),
            }
        }
    }
}

/// Removes the picker, so that the next output starts where it was.
fn wipe(terminal: &mut DefaultTerminal) -> Result<()> {
    let top = terminal.get_frame().area().as_position();
    terminal.clear()?;
    terminal.set_cursor_position(top)?;
    Ok(terminal.show_cursor()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn project(exists: bool) -> Project {
        let file = if exists { concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml") } else { "no/such/.panegea.toml" };
        Project { file: file.into(), missing: !exists, has_shell: false, styles: Styles::default() }
    }

    fn press(p: &mut Picker, code: KeyCode) -> Step {
        p.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn screen(p: &Picker, width: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(width, HEIGHT)).unwrap();
        t.draw(|f| p.draw(f)).unwrap();
        t.backend().to_string()
    }

    #[test]
    fn choosing_changes_the_preview() {
        let project = project(false);
        let mut p = Picker::layouts(&project).unwrap();
        let s = screen(&p, 80);
        assert!(s.contains("Which layout should .panegea.toml") && s.contains("❯ 1. 2 columns"), "{s}");
        let wide = screen(&p, 200);
        assert!(wide.lines().all(|l| l.trim_matches('"').trim_end().chars().count() <= WIDTH.into()), "{wide}");
        assert!(s.contains("│  ╭ left "), "the preview has a box with padding\n{s}");
        assert!(s.contains(" left ") && s.contains(" right "), "{s}");
        assert_eq!(press(&mut p, KeyCode::Up), Step::Stay);
        let s = screen(&p, 80);
        assert!(s.contains("❯ 4. 2 tabs") && s.contains(" one │ two │") && s.contains(" right ") && !s.contains(" full "), "{s}");
        press(&mut p, KeyCode::Up);
        let s = screen(&p, 80);
        assert!(s.contains("❯ 3. 3 panels") && s.contains(" top ") && s.contains(" bottom ") && s.contains(" right "), "{s}");
        press(&mut p, KeyCode::Char('2'));
        press(&mut p, KeyCode::Char('9'));
        assert_eq!(p.selected, 1);
        let s = screen(&p, 30);
        assert!(s.contains("❯ 2. 2 rows") && !s.contains("bottom"), "no room for a preview\n{s}");
        assert_eq!(press(&mut p, KeyCode::Enter), Step::Take);
    }

    #[test]
    fn without_a_layout() {
        let project = project(false);
        let mut p = Picker::missing(&project).unwrap();
        assert_eq!(p.items.len(), Missing::ALL.len());
        let s = screen(&p, 80);
        assert!(s.contains("There is no .panegea.toml") && s.contains("❯ 1. Create a file") && s.contains("Choose a layout"), "{s}");
        press(&mut p, KeyCode::Down);
        let s = screen(&p, 80);
        assert!(s.contains("❯ 2. Run the default") && s.contains(" left ") && s.contains(" right "), "{s}");
        assert_eq!((press(&mut p, KeyCode::Enter), Missing::ALL[p.selected]), (Step::Take, Missing::Default));
    }

    #[test]
    fn overwriting_and_leaving() {
        let project = project(true);
        let mut p = Picker::layouts(&project).unwrap();
        let release = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Release);
        assert_eq!((p.key(release), p.asking), (Step::Stay, false));
        for no in [KeyCode::Char('n'), KeyCode::Esc, KeyCode::Enter] {
            assert_eq!(press(&mut p, KeyCode::Enter), Step::Stay);
            assert!(screen(&p, 80).contains("Overwrite Cargo.toml? y/N"));
            assert_eq!((press(&mut p, no), p.asking), (Step::Stay, false));
        }
        press(&mut p, KeyCode::Enter);
        assert_eq!(p.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), Step::Cancel);
        assert_eq!(press(&mut p, KeyCode::Char('y')), Step::Take);
        p.asking = false;
        assert_eq!(press(&mut p, KeyCode::Esc), Step::Cancel);
    }
}
