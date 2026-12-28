//! The bottom row: tabs and the focused panel normally; in Mod mode it lights up with the keys.
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use tui_workspace_core::action::{Action, Dir};
use tui_workspace_core::app::App;

/// The commands with their keys, related ones joined: ("1-9", "panel"). Unbound ones are left out.
pub fn hints(app: &App) -> Vec<(String, &'static str)> {
    let first = |a| app.cfg.keymap.keys_for(a).into_iter().next();
    let join = |acts: &[Action], sep: &str| acts.iter().filter_map(|a| first(*a)).collect::<Vec<_>>().join(sep);
    let panels: Vec<String> = (1..=9).filter_map(|n| first(Action::Focus(n))).collect();
    let digits = panels.iter().map(String::as_str).eq(["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    let mut v = vec![
        (if digits { "1-9".into() } else { panels.join("") }, "panel"),
        (join(&[Action::Maximize], ""), if app.maximized { "restore" } else { "max" }),
        (join(&[Action::SplitRight, Action::SplitDown], " "), "split"),
        (join(&[Dir::Left, Dir::Down, Dir::Up, Dir::Right].map(Action::Resize), ""), "size"),
        (join(&[Action::Close], ""), "close"),
        (join(&[Action::Clear], ""), "clear"),
    ];
    if app.tabs.len() > 1 {
        v.push((join(&[Action::PrevTab, Action::NextTab], " "), "tab"));
    }
    v.push((join(&[Action::Animation], ""), app.cfg.animation.name()));
    v.extend([(join(&[Action::Help], ""), "help"), (join(&[Action::Quit], ""), "quit")]);
    v.retain(|(k, _)| !k.is_empty());
    v
}

/// Returns each tab title's cells, for clicks: (tab, first column, end column).
pub fn draw(f: &mut Frame, area: Rect, app: &App) -> Vec<(usize, u16, u16)> {
    let s = &app.styles;
    if app.mod_since.is_some() {
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let mut spans = vec![Span::styled(" MOD ", bold.add_modifier(Modifier::REVERSED))];
        for (k, label) in hints(app) {
            spans.extend([Span::raw(" "), Span::styled(k, bold), Span::raw(format!(" {label} "))]);
        }
        spans.extend([Span::raw(" "), Span::styled("esc", bold), Span::raw(" leave")]);
        f.render_widget(Line::from(spans).style(s.statusbar_mod), area);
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
    f.render_widget(Line::from(spans).style(s.statusbar), area);
    let right = Line::styled(format!("{}: commands ", app.cfg.mod_key.label()), s.statusbar).right_aligned();
    let used = x + 30;
    if used + (right.width() as u16) < area.right() {
        f.render_widget(right, area);
    }
    hits
}
