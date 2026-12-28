//! Mod mode commands, and the key strings from config that map to them.
use anyhow::{Result, bail};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Focus the Nth panel (1-based) of the current tab.
    Focus(u8),
    Maximize,
    SplitRight,
    SplitDown,
    Close,
    /// Wipe the focused panel's screen and history.
    Clear,
    Resize(Dir),
    NextTab,
    PrevTab,
    /// Next Mod mode animation, until the app ends.
    Animation,
    Help,
    Quit,
}

pub const ACTIONS: &[(&str, Action)] = &[
    ("focus_1", Action::Focus(1)),
    ("focus_2", Action::Focus(2)),
    ("focus_3", Action::Focus(3)),
    ("focus_4", Action::Focus(4)),
    ("focus_5", Action::Focus(5)),
    ("focus_6", Action::Focus(6)),
    ("focus_7", Action::Focus(7)),
    ("focus_8", Action::Focus(8)),
 
     ("focus_9", Action::Focus(9)),
    ("maximize", Action::Maximize),
    ("split_right", Action::SplitRight),
    ("split_down", Action::SplitDown),
    ("close", Action::Close),
    ("clear", Action::Clear),
    ("resize_left", Action::Resize(Dir::Left)),
    ("resize_right", Action::Resize(Dir::Right)),
    ("resize_up", Action::Resize(Dir::Up)),
    ("resize_down", Action::Resize(Dir::Down)),
    ("next_tab", Action::NextTab),
    ("prev_tab", Action::PrevTab),
    ("animation", Action::Animation),
    ("help", Action::Help),
    ("quit", Action::Quit),
];

pub type Key = (KeyCode, KeyModifiers);

/// Shift is implied by the character itself ('G') and by BackTab, so drop it for matching.
pub fn normalize((code, mods): Key) -> Key {
    match code {
        KeyCode::Char(_) | KeyCode::BackTab => (code, mods - KeyModifiers::SHIFT),
        _ => (code, mods),
    }
}

fn modifier(s: &str) -> Option<KeyModifiers> {
    Some(match s.to_ascii_lowercase().as_str() {
        "ctrl" => KeyModifiers::CONTROL,
        "alt" => KeyModifiers::ALT,
        "shift" => KeyModifiers::SHIFT,
        _ => return None,
    })
}

pub fn parse_key(s: &str) -> Result<Key> {
    let mut mods = KeyModifiers::NONE;
    let mut rest = s;
    // a bare "+" is a key, not a separator
    while let Some((m, r)) = rest.split_once('+').filter(|(_, r)| !r.is_empty()) {
        let Some(m) = modifier(m) else { bail!("unknown modifier {m:?} in key {s:?}") };
        mods |= m;
        rest = r;
    }
    let code = match rest.to_ascii_lowercase().as_str() {
        "space" => KeyCode::Char(' '),
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" => KeyCode::Backspace,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        f if f.len() > 1 && f.starts_with('f') && f[1..].parse::<u8>().is_ok() => KeyCode::F(f[1..].parse()?),
        _ if rest.chars().count() == 1 => KeyCode::Char(rest.chars().next().unwrap()),
        _ => bail!("unknown key {s:?}"),
    };
    Ok(normalize((code, mods)))
}

pub fn key_label((code, mods): Key) -> String {
    let mut s = String::new();
    for (m, name) in [(KeyModifiers::CONTROL, "ctrl+"), (KeyModifiers::ALT, "alt+"), (KeyModifiers::SHIFT, "shift+")] {
        if mods.contains(m) {
            s += name;
        }
    }
    s += &match code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::F(n) => format!("f{n}"),
        KeyCode::BackTab => "shift+tab".into(),
        KeyCode::Left => "←".into(),
        KeyCode::Right => "→".into(),
        KeyCode::Up => "↑".into(),
        KeyCode::Down => "↓".into(),
        other => format!("{other:?}").to_lowercase(),
    };
    s
}

/// What enters Mod mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModKey {
    /// These modifiers pressed and released with no other key in between.
    Tap(KeyModifiers),
    Key(Key),
}

impl ModKey {
    pub fn parse(s: &str) -> Result<Self> {
        match s.split('+').map(modifier).collect::<Option<Vec<_>>>() {
            Some(m) => Ok(ModKey::Tap(m.into_iter().fold(KeyModifiers::NONE, |a, b| a | b))),
            None => parse_key(s).map(ModKey::Key),
        }
    }

    pub fn label(self) -> String {
        match self {
            ModKey::Tap(m) => key_label((KeyCode::Null, m)).trim_end_matches("+null").to_string(),
            ModKey::Key(k) => key_label(k),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Keymap(HashMap<Key, Action>);

impl Keymap {
    pub fn new(cfg: &HashMap<String, Vec<String>>) -> Result<Self> {
        let mut map: HashMap<Key, Action> = HashMap::new();
        for (name, keys) in cfg {
            let Some(&(_, action)) = ACTIONS.iter().find(|(n, _)| n == name) else {
                bail!("unknown action {name:?} in [keys]");
            };
            for k in keys.iter().filter(|k| !k.is_empty()) {
                let key = parse_key(k)?;
                if key.0 == KeyCode::Esc {
                    bail!("[keys] {name}: esc always leaves Mod mode");
                }
                if let Some(old) = map.insert(key, action).filter(|o| *o != action) {
                    let other = ACTIONS.iter().find(|(_, a)| *a == old).map_or("?", |(n, _)| n);
                    bail!("key {k:?} is bound to both {other:?} and {name:?}; unbind one with \"\"");
                }
            }
        }
        Ok(Self(map))
    }

    pub fn get(&self, ev: &KeyEvent) -> Option<Action> {
        self.0.get(&normalize((ev.code, ev.modifiers))).copied()
    }

    /// Key labels bound to `action`, for hints and help.
    pub fn keys_for(&self, action: Action) -> Vec<String> {
        let mut v: Vec<String> = self.0.iter().filter(|(_, a)| **a == action).map(|(k, _)| key_label(*k)).collect();
        v.sort();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(parse_key("ctrl+c").unwrap(), (KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(parse_key("+").unwrap(), (KeyCode::Char('+'), KeyModifiers::NONE));
        assert!(parse_key("hyper+x").is_err());
        let km = |v: &[(&str, &str)]| Keymap::new(&v.iter().map(|(a, k)| (a.to_string(), vec![k.to_string()])).collect());
        let help = km(&[("help", "?")]).unwrap();
        // terminals report '?' with SHIFT set
        assert_eq!(help.get(&KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT)), Some(Action::Help));
        assert!(km(&[("quit", "")]).unwrap().keys_for(Action::Quit).is_empty(), "blank = unbound");
        for bad in [&[("quit", "x"), ("close", "x")][..], &[("nope", "x")], &[("quit", "esc")]] {
            assert!(km(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn mod_keys() {
        let tap = ModKey::parse("ctrl+shift").unwrap();
        assert_eq!(tap, ModKey::Tap(KeyModifiers::CONTROL | KeyModifiers::SHIFT));
        assert_eq!(tap.label(), "ctrl+shift");
        assert_eq!(ModKey::parse("f12").unwrap(), ModKey::Key((KeyCode::F(12), KeyModifiers::NONE)));
        assert_eq!(ModKey::parse("ctrl+g").unwrap().label(), "ctrl+g");
        assert!(ModKey::parse("ctrl+nope").is_err() && ModKey::parse("").is_err());
    }
}
