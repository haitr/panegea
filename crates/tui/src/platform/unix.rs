//! macOS and Linux: the terminal reports everything itself. A tapped Mod key needs every key's press and release, which
//! only the kitty keyboard protocol gives (kitty, Ghostty, WezTerm, foot); an ordinary Mod key works in any terminal.
//!
//! Tried by hand in Ghostty on Linux only: taps, pastes, the mouse and Korean input work while the protocol is on.
//! Not possible here: noticing that the terminal wiped the window (`Msg::Cleared`); Mod then `k` clears a panel.
use super::{Drawn, Focused, forward};
use crate::hosts::Host;
use crate::{Msg, tap::Tap};
use anyhow::{Result, bail};
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags as K, ModifierKeyCode as M,
    MouseEventKind,
};
use ratatui::crossterm::{execute, terminal};
use std::io::stdout;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;
use tui_workspace_core::action::ModKey;

/// The keyboard protocol is on, so `restore` must turn it off.
static PROTOCOL: AtomicBool = AtomicBool::new(false);

pub fn setup(key: ModKey, host: &dyn Host) -> Result<()> {
    if matches!(key, ModKey::Tap(_)) {
        if !terminal::supports_keyboard_enhancement().unwrap_or(false) {
            bail!(
                "{} cannot report a tap of {}; set an ordinary key, e.g. `key = \"f12\"` under [mod]",
                host.name(),
                key.label()
            );
        }
        let flags = K::DISAMBIGUATE_ESCAPE_CODES
            | K::REPORT_EVENT_TYPES
            | K::REPORT_ALTERNATE_KEYS
            | K::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
        PROTOCOL.store(true, Relaxed);
        execute!(stdout(), event::PushKeyboardEnhancementFlags(flags))?;
    }
    execute!(stdout(), event::EnableMouseCapture, event::EnableFocusChange, event::EnableBracketedPaste)?;
    Ok(host.setup(&mut stdout())?)
}

pub fn restore(host: &dyn Host) {
    let _ = host.restore(&mut stdout());
    let _ = execute!(stdout(), event::DisableMouseCapture, event::DisableFocusChange, event::DisableBracketedPaste);
    if PROTOCOL.swap(false, Relaxed) {
        let _ = execute!(stdout(), event::PopKeyboardEnhancementFlags);
    }
}

/// The user's login shell.
pub fn detect_shell() -> Vec<String> {
    vec![std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())]
}

/// Nothing to start: taps come with the input.
pub fn watch(_: ModKey, _: &dyn Host, _: &Focused, _: &Drawn, _: &SyncSender<Msg>) {}

pub fn read_input(tx: SyncSender<Msg>, focused: Focused, key: ModKey) {
    let mut taps = match key {
        ModKey::Tap(m) => Some(KeyTaps::new(m)),
        ModKey::Key(_) => None,
    };
    while let Ok(ev) = event::read() {
        if let Some(t) = &mut taps
            && t.event(&ev)
            && tx.send(Msg::ModTap).is_err()
        {
            return;
        }
        if !forward(ev, &focused, &tx) {
            return;
        }
    }
}

/// Finds taps in key events; needs press and release reports for every key.
struct KeyTaps {
    want: KeyModifiers,
    held: KeyModifiers,
    tap: Tap,
}

impl KeyTaps {
    fn new(want: KeyModifiers) -> Self {
        Self { want, held: KeyModifiers::NONE, tap: Tap::default() }
    }

    /// The terminal keeps the last key of its own shortcuts, so Ctrl+Shift+V looks like a tap. What such a shortcut
    /// causes (a paste, the focus gone along with the releases) starts the tap over, and so does a mouse button.
    fn event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Key(k) => return self.step(k),
            Event::Paste(_) | Event::FocusLost => *self = Self::new(self.want),
            Event::Mouse(m) if matches!(m.kind, MouseEventKind::Down(_)) => *self = Self::new(self.want),
            _ => {}
        }
        false
    }

    fn step(&mut self, ev: &KeyEvent) -> bool {
        let m = match ev.code {
            KeyCode::Modifier(M::LeftShift | M::RightShift) => KeyModifiers::SHIFT,
            KeyCode::Modifier(M::LeftControl | M::RightControl) => KeyModifiers::CONTROL,
            KeyCode::Modifier(M::LeftAlt | M::RightAlt) => KeyModifiers::ALT,
            _ => KeyModifiers::NONE,
        };
        if ev.kind == KeyEventKind::Release { self.held.remove(m) } else { self.held.insert(m) }
        let other = !self.want.contains(m) || m.is_empty();
        self.tap.step(self.held.intersects(self.want), self.held.contains(self.want), other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{MouseButton, MouseEvent};

    #[test]
    fn taps_in_key_events() {
        use KeyEventKind::{Press, Release};
        let (ctrl, shift, f) = (KeyCode::Modifier(M::LeftControl), KeyCode::Modifier(M::RightShift), KeyCode::Char('f'));
        let hits = |keys: &[(KeyCode, KeyEventKind)]| {
            let mut t = KeyTaps::new(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
            keys.iter().filter(|(c, k)| t.step(&KeyEvent::new_with_kind(*c, KeyModifiers::NONE, *k))).count()
        };
        assert_eq!(hits(&[(ctrl, Press), (shift, Press), (ctrl, Release), (shift, Release)]), 1);
        assert_eq!(hits(&[(ctrl, Press), (shift, Press), (f, Press), (f, Release), (shift, Release), (ctrl, Release)]), 0);
        assert_eq!(hits(&[(ctrl, Press), (ctrl, Release), (shift, Press), (shift, Release)]), 0);
    }

    #[test]
    fn terminal_shortcuts_are_no_taps() {
        use KeyEventKind::{Press, Release};
        let key = |m, kind| Event::Key(KeyEvent::new_with_kind(KeyCode::Modifier(m), KeyModifiers::NONE, kind));
        let press = [key(M::LeftControl, Press), key(M::LeftShift, Press)];
        let release = [key(M::LeftShift, Release), key(M::LeftControl, Release)];
        let click = MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 0, row: 0, modifiers: KeyModifiers::NONE };
        for between in [Event::Paste("x".into()), Event::FocusLost, Event::Mouse(click)] {
            let mut t = KeyTaps::new(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
            let mut hits = |evs: &[Event]| evs.iter().filter(|e| t.event(e)).count();
            assert_eq!(hits(&press) + hits(std::slice::from_ref(&between)), 0);
            if between != Event::FocusLost {
                assert_eq!(hits(&release), 0, "{between:?}");
            } // else the releases went to another window
            assert_eq!(hits(&press) + hits(&release), 1, "the next real tap after {between:?}");
        }
    }
}
