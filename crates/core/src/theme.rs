//! `ratatui-themes` palette mapped to the roles the UI draws with, then config overrides on top.
use ratatui::style::{Modifier, Style};
use ratatui_themes::{Theme, ThemeName};
use std::collections::HashMap;

pub const ROLES: &[&str] =
    &["text", "muted", "border", "border_focused", "title", "selected", "statusbar", "statusbar_mod", "error"];

#[derive(Clone, Debug, Default)]
pub struct Styles {
    /// Popups; panels keep the terminal's own background.
    pub text: Style,
    pub muted: Style,
    pub border: Style,
    pub border_focused: Style,
    pub title: Style,
    pub selected: Style,
    pub statusbar: Style,
    /// The status bar while in Mod mode.
    pub statusbar_mod: Style,
    pub error: Style,
}

impl Styles {
    pub fn new(name: ThemeName, overrides: &HashMap<String, Style>) -> Self {
        let p = Theme::new(name).palette();
        let fg = |c| Style::new().fg(c);
        let mut s = Styles {
            text: fg(p.fg).bg(p.bg),
            muted: fg(p.muted),
            border: fg(p.muted),
            border_focused: fg(p.accent),
            title: fg(p.accent).add_modifier(Modifier::BOLD),
            selected: Style::new().bg(p.selection),
            statusbar: fg(p.muted),
            statusbar_mod: fg(p.bg).bg(p.accent),
            error: fg(p.error).add_modifier(Modifier::BOLD),
        };
        for (role, style) in overrides {
            if let Some(slot) = s.role_mut(role) {
                *slot = slot.patch(*style);
            }
        }
        s
    }

    fn role_mut(&mut self, role: &str) -> Option<&mut Style> {
        Some(match role {
            "text" => &mut self.text,
            "muted" => &mut self.muted,
            "border" => &mut self.border,
            "border_focused" => &mut self.border_focused,
            "title" => &mut self.title,
            "selected" => &mut self.selected,
            "statusbar" => &mut self.statusbar,
            "statusbar_mod" => &mut self.statusbar_mod,
            "error" => &mut self.error,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_role_is_overridable() {
        let mut s = super::Styles::default();
        for r in super::ROLES {
            assert!(s.role_mut(r).is_some(), "{r}");
        }
    }
}
