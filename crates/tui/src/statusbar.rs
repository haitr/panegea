//! The bottom row: tabs and the focused panel normally; in Mod mode it lights up with the keys.
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use tui_workspace_core::action::{Action, Dir};
use tui_workspace_core::app::App;

/// Related commands, shown as one entry in the bar and in the help.
pub struct Command {
    actions: Vec<Action>,
    /// Between the keys in the bar.
    sep: &'static str,
    label: &'static str,
    pub help: &'static str,
}

impl Command {
    /// The first key of each action, for the bar.
    fn keys(&self, app: &App) -> String {
        let first = |a: &Action| app.cfg.keymap.keys_for(*a).into_iter().next();
        digits(self.actions.iter().filter_map(first).collect(), self.sep)
    }

    /// Every key, for the help.
    pub fn all_keys(&self, app: &App) -> String {
        digits(self.actions.iter().flat_map(|a| app.cfg.keymap.keys_for(*a)).collect(), " ")
    }
}

fn digits(keys: Vec<String>, sep: &str) -> String {
    if keys.iter().map(String::as_str).eq(["1", "2", "3", "4", "5", "6", "7", "8", "9"]) { "1-9".into() } else { keys.join(sep) }
}

/// All commands that make sense now. Those without a key are still in it.
pub fn commands(app: &App) -> Vec<Command> {
    let new = |actions: &[Action], sep, label, help| Command { actions: actions.to_vec(), sep, label, help };
    let (max, max_help) = if app.maximized { ("restore", "restore") } else { ("max", "maximize") };
    let mut v = vec![
        new(&[1, 2, 3, 4, 5, 6, 7, 8, 9].map(Action::Focus), "", "panel", "focus panel"),
        new(&[Action::Maximize], "", max, max_help),
        new(&[Action::SplitRight, Action::SplitDown], " ", "split", "split right / down"),
        new(&[Dir::Left, Dir::Down, Dir::Up, Dir::Right].map(Action::Resize), "", "size", "resize"),
        new(&[Action::Close], "", "close", "close"),
        new(&[Action::Clear], "", "clear", "clear screen and history"),
    ];
    if app.tabs.len() > 1 {
        v.push(new(&[Action::PrevTab, Action::NextTab], " ", "tab", "previous / next tab"));
    }
    v.push(new(&[Action::Animation], "", app.cfg.animation.name(), "next animation"));
    v.extend([new(&[Action::Help], "", "help", "help"), new(&[Action::Quit], "", "quit", "quit")]);
    v
}

/// Mod mode's keys. When one row is too narrow, a second one covers the panels' last line, so no program is resized.
/// Never more: `platform::windows` takes a window with too few left borders for a cleared one.
fn draw_hints(f: &mut Frame, area: Rect, app: &App) {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let mut rows = vec![Line::from(Span::styled(" MOD ", bold.add_modifier(Modifier::REVERSED)))];
    let hints = commands(app).into_iter().map(|c| (c.keys(app), c.label)).filter(|(k, _)| !k.is_empty());
    for (k, label) in hints.chain([("esc".into(), "leave")]) {
        let hint = Line::from(vec![Span::raw(" "), Span::styled(k, bold), Span::raw(format!(" {label}"))]);
        if rows.len() == 1 && area.y > 0 && rows[0].width() + hint.width() > area.width.into() {
            rows.push(Line::default());
        }
        let row = rows.last_mut().expect("never empty");
        row.spans.extend(hint.spans);
        row.spans.push(Span::raw(" "));
    }
    let more = rows.len() as u16 - 1;
    let area = Rect { y: area.y - more, height: area.height + more, ..area };
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(rows).style(app.styles.statusbar_mod), area);
}

/// Returns each tab title's cells, for clicks: (tab, first column, end column).
pub fn draw(f: &mut Frame, area: Rect, app: &App) -> Vec<(usize, u16, u16)> {
    let s = &app.styles;
    if app.mod_since.is_some() {
        draw_hints(f, area, app);
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut spans = Vec::new();
    let mut x = area.x;
    if app.tabs.len() > 1 {
        for (i, t) in app.tabs.iter().enumerate() {
            let span = Span::styled(format!(" {} ", t.title), if i == app.tab { s.title } else { s.muted });
            let w = span.width() as u16;
            hits.push((i, x, x + w));
            x += w + 1;
            spans.extend([span, Span::styled("│", s.muted)]);
        }
    }
    let id = app.focus();
    if let (Some(n), Some(p)) = (app.number(id), app.panes.get(&id)) {
        spans.push(Span::raw(format!(" {n} {}{}", p.title(), if app.maximized { " (maximized)" } else { "" })));
    }
    let left = Line::from(spans).style(s.statusbar);
    let right = Line::styled(format!("{}: commands ", app.cfg.mod_key.label()), s.statusbar).right_aligned();
    let both = left.width() + right.width();
    f.render_widget(left, area);
    if both < area.width.into() {
        f.render_widget(right, area);
    }
    hits
}
