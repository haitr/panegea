//! Draws the app: panel boxes, terminal cells, scrollbars, popups, status bar.
use crate::{anim, statusbar};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};
use tui_workspace_core::action::{ACTIONS, Action};
use tui_workspace_core::app::{App, Popup, inner};
use tui_workspace_core::layout::PaneId;
use tui_workspace_core::pane::Pane;
use tui_workspace_core::select::top;
use unicode_width::UnicodeWidthStr;

/// Window split into (panels, status bar).
pub fn areas(area: Rect) -> (Rect, Rect) {
    let [main, bar] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    (main, bar)
}

/// Digits as Unicode superscripts (⁰..⁹).
fn superscript(n: usize) -> String {
    n.to_string().chars().filter_map(|c| c.to_digit(10)).map(|d| ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'][d as usize]).collect()
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [r] = Layout::horizontal([Constraint::Length(w.min(area.width))]).flex(Flex::Center).areas(area);
    let [r] = Layout::vertical([Constraint::Length(h.min(area.height))]).flex(Flex::Center).areas(r);
    r
}

/// Returns the tab titles' cells (`statusbar::draw`).
pub fn draw(f: &mut Frame, app: &mut App) -> Vec<(usize, u16, u16)> {
    let (main, bar) = areas(f.area());
    app.set_area(main);
    let rects = app.rects();
    for &(id, r) in &rects {
        panel(f, app, id, r);
    }
    let focus = app.focus();
    if let Some(since) = app.mod_since
        && let Some(&(_, r)) = rects.iter().find(|(p, _)| *p == focus)
    {
        let others: Vec<Rect> = rects.iter().filter(|(p, _)| *p != focus).map(|(_, r)| *r).collect();
        let accent = app.styles.border_focused.fg.unwrap_or(Color::Cyan);
        anim::apply(f.buffer_mut(), app.cfg.animation, since.elapsed(), r, &others, accent);
    }
    let hits = statusbar::draw(f, bar, app);
    match app.popup {
        Some(Popup::Help) => popup(f, app, main, " Help ", help(app)),
        Some(Popup::Quit) => {
            let n = app.panes.len();
            let text = vec![
                Line::raw(format!("End {n} panel{} and quit?", if n == 1 { "" } else { "s" })),
                Line::raw(""),
                Line::styled("y / enter  quit     any other key  stay", app.styles.muted),
            ];
            popup(f, app, main, " Quit ", text);
        }
        None => {}
    }
    hits
}

fn panel(f: &mut Frame, app: &App, id: PaneId, r: Rect) {
    let (s, Some(p)) = (&app.styles, app.panes.get(&id)) else { return };
    let focused = id == app.focus();
    let mut title = vec![Span::raw(" ")];
    if let Some(n) = app.number(id) {
        title.push(Span::styled(superscript(n), s.muted));
    }
    title.push(Span::raw(format!("{} ", p.title())));
    let mut block = Block::bordered()
        .border_type(if focused { BorderType::Thick } else { BorderType::Rounded })
        .border_style(if focused { s.border_focused } else { s.border })
        .title(Line::from(title).style(if focused { s.title } else { s.muted }));
    if let Some(why) = &p.ended {
        block = block.title_bottom(Line::styled(format!(" {why} "), s.error));
    }
    f.render_widget(block, r);
    let area = inner(r);
    let first = top(p.screen());
    let sel = app.selection.filter(|(q, _)| *q == id).map(|(_, sel)| sel);
    let marked = |x: u16, y: u16| sel.is_some_and(|sel| sel.contains(first + usize::from(y), x));
    cells(f.buffer_mut(), p, area, |x, y| marked(x, y).then_some(s.selected));

    let (back, len) = (p.screen().scrollback(), p.screen().scrollback_len());
    if back > 0 && r.height > 2 {
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("▐")
            .thumb_style(if focused { s.border_focused } else { s.border });
        let mut state = ScrollbarState::new(len + 1).viewport_content_length(area.height.into()).position(len - back);
        f.render_stateful_widget(bar, r.inner(Margin::new(0, 1)), &mut state);
    }
    let (y, x) = p.screen().cursor_position();
    let typing = focused && app.popup.is_none() && app.mod_since.is_none() && p.ended.is_none();
    if typing && back == 0 && !p.screen().hide_cursor() && x < area.width && y < area.height {
        f.set_cursor_position((area.x + x, area.y + y));
    }
}

fn color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Copies the terminal screen into `area`; `mark` styles selected cells.
fn cells(buf: &mut Buffer, p: &Pane, area: Rect, mark: impl Fn(u16, u16) -> Option<Style>) {
    let screen = p.screen();
    let area = area.intersection(buf.area);
    for y in 0..area.height {
        for x in 0..area.width {
            let Some(c) = screen.cell(y, x) else { break };
            let out = &mut buf[(area.x + x, area.y + y)];
            out.reset();
            // The right half of a wide character stays blank; a wide one cut by the border is not drawn.
            if c.has_contents() && !c.is_wide_continuation() && !(c.is_wide() && x + 1 == area.width) {
                let text = c.contents();
                if !c.is_wide() && text.width() > 1 {
                    // "⬆️": one cell here, two for ratatui because of U+FE0F, which would shift the row.
                    out.set_symbol(&text.replace('\u{FE0F}', ""));
                } else {
                    out.set_symbol(text);
                }
            }
            let mut m = Modifier::empty();
            for (on, flag) in [
                (c.bold(), Modifier::BOLD),
                (c.dim(), Modifier::DIM),
                (c.italic(), Modifier::ITALIC),
                (c.underline(), Modifier::UNDERLINED),
                (c.inverse(), Modifier::REVERSED),
            ] {
                m.set(flag, on);
            }
            out.set_style(Style::new().fg(color(c.fgcolor())).bg(color(c.bgcolor())).add_modifier(m));
            if let Some(s) = mark(x, y) {
                out.set_style(s);
            }
        }
    }
}

fn popup(f: &mut Frame, app: &App, area: Rect, title: &str, text: Vec<Line>) {
    let s = &app.styles;
    let w = text.iter().map(Line::width).max().unwrap_or(0) as u16 + 4;
    let r = centered(area, w, text.len() as u16 + 2);
    f.render_widget(Clear, r);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(s.border_focused)
        .title(Line::styled(title.to_string(), s.title))
        .padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(Paragraph::new(text).style(s.text).block(block), r);
}

fn help(app: &App) -> Vec<Line<'static>> {
    let s = &app.styles;
    let mut v = vec![Line::styled(format!("Tap {}, then:", app.cfg.mod_key.label()), s.muted), Line::raw("")];
    let row = |k: String, t: &str| Line::from(vec![Span::styled(format!("{k:<12}"), s.title), Span::raw(t.to_string())]);
    for (name, a) in ACTIONS {
        let keys = app.cfg.keymap.keys_for(*a).join(" ");
        let known = !matches!(a, Action::Focus(n) if app.tabs[app.tab].tree.leaves().len() < usize::from(*n));
        if !keys.is_empty() && known {
            v.push(row(keys, &name.replace('_', " ")));
        }
    }
    v.extend([Line::raw(""), Line::styled("Mouse", s.muted)]);
    for (k, t) in [("hover", "focus"), ("wheel", "history"), ("drag", "select and copy"), ("drag border", "resize")] {
        v.push(row(k.into(), t));
    }
    v
}
