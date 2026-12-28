//! Keys, pastes and mouse events as the bytes terminal programs expect.
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use vt100::{MouseProtocolEncoding, MouseProtocolMode};

fn control(c: char) -> Option<u8> {
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 & 0x1f,
        ' ' | '@' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '/' | '-' | '7' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Empty for keys programs have no code for.
pub fn key(ev: &KeyEvent, app_cursor: bool) -> Vec<u8> {
    let (shift, alt, ctrl) = (
        ev.modifiers.contains(KeyModifiers::SHIFT),
        ev.modifiers.contains(KeyModifiers::ALT),
        ev.modifiers.contains(KeyModifiers::CONTROL),
    );
    let m = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let esc = |b: &[u8]| if alt { [b"\x1b", b].concat() } else { b.to_vec() };
    // "CSI 1;m X" with modifiers, else "ESC O X" or "CSI X".
    let letter = |c: char, ss3: bool| match (m, ss3) {
        (1, true) => format!("\x1bO{c}").into_bytes(),
        (1, false) => format!("\x1b[{c}").into_bytes(),
        _ => format!("\x1b[1;{m}{c}").into_bytes(),
    };
    let tilde = |n: u8| if m == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{m}~") }.into_bytes();
    match ev.code {
        KeyCode::Char(c) => {
            let mut buf = [0; 4];
            let text = c.encode_utf8(&mut buf).as_bytes();
            // AltGr arrives as ctrl+alt with the finished character.
            if ctrl && alt && !c.is_ascii_alphanumeric() && c != ' ' {
                return text.to_vec();
            }
            match control(c).filter(|_| ctrl) {
                Some(b) => esc(&[b]),
                None => esc(text),
            }
        }
        // Shift+Enter and Ctrl+Enter as a line feed: "new line, don't submit" in Claude Code and others.
        KeyCode::Enter => esc(if shift || ctrl { b"\n" } else { b"\r" }),
        KeyCode::Tab => esc(b"\t"),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => esc(if ctrl { b"\x08" } else { b"\x7f" }),
        KeyCode::Esc => esc(b"\x1b"),
        KeyCode::Up => letter('A', app_cursor),
        KeyCode::Down => letter('B', app_cursor),
        KeyCode::Right => letter('C', app_cursor),
        KeyCode::Left => letter('D', app_cursor),
        KeyCode::Home => letter('H', app_cursor),
        KeyCode::End => letter('F', app_cursor),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n @ 1..=4) => letter((b'P' + n - 1) as char, true),
        KeyCode::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]),
        _ => Vec::new(),
    }
}

/// Newlines become Enter, as terminals send them; escapes are dropped so text cannot end the paste early.
pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let t = text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "");
    if bracketed { format!("\x1b[200~{t}\x1b[201~").into_bytes() } else { t.into_bytes() }
}

/// `x`, `y`: 0-based cell inside the panel. `None` when the program did not ask for this event.
pub fn mouse(kind: MouseEventKind, mods: KeyModifiers, x: u16, y: u16, mode: MouseProtocolMode, enc: MouseProtocolEncoding) -> Option<Vec<u8>> {
    use MouseProtocolMode as M;
    let button = |b| match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (mut b, wanted) = match kind {
        MouseEventKind::Down(b) => (button(b), mode != M::None),
        MouseEventKind::Up(b) => (button(b), !matches!(mode, M::None | M::Press)),
        MouseEventKind::Drag(b) => (button(b) + 32, matches!(mode, M::ButtonMotion | M::AnyMotion)),
        MouseEventKind::Moved => (35, mode == M::AnyMotion),
        MouseEventKind::ScrollUp => (64, mode != M::None),
        MouseEventKind::ScrollDown => (65, mode != M::None),
        MouseEventKind::ScrollLeft => (66, mode != M::None),
        MouseEventKind::ScrollRight => (67, mode != M::None),
    };
    if !wanted {
        return None;
    }
    for (m, bit) in [(KeyModifiers::SHIFT, 4), (KeyModifiers::ALT, 8), (KeyModifiers::CONTROL, 16)] {
        if mods.contains(m) {
            b += bit;
        }
    }
    let up = matches!(kind, MouseEventKind::Up(_));
    if enc == MouseProtocolEncoding::Sgr {
        return Some(format!("\x1b[<{b};{};{}{}", x + 1, y + 1, if up { 'm' } else { 'M' }).into_bytes());
    }
    let b = if up { (b & !3) | 3 } else { b }; // the old encoding does not say which button was released
    let mut out = b"\x1b[M".to_vec();
    for v in [b + 32, x + 33, y + 33] {
        if enc == MouseProtocolEncoding::Utf8 {
            out.extend(char::from_u32(v.into())?.to_string().bytes());
        } else {
            out.push(u8::try_from(v).ok()?);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyModifiers as K;

    #[test]
    fn keys() {
        let k = |c, m| String::from_utf8(key(&KeyEvent::new(c, m), false)).unwrap();
        for (code, mods, want) in [
            (KeyCode::Char('1'), K::NONE, "1"),
            (KeyCode::Char('G'), K::SHIFT, "G"),
            (KeyCode::Char('한'), K::NONE, "한"),
            (KeyCode::Char('c'), K::CONTROL, "\x03"),
            (KeyCode::Char('b'), K::ALT, "\x1bb"),
            (KeyCode::Char('@'), K::CONTROL | K::ALT, "@"),
            (KeyCode::Enter, K::NONE, "\r"),
            (KeyCode::Enter, K::SHIFT, "\n"),
            (KeyCode::BackTab, K::SHIFT, "\x1b[Z"),
            (KeyCode::Up, K::NONE, "\x1b[A"),
            (KeyCode::Left, K::CONTROL, "\x1b[1;5D"),
            (KeyCode::Delete, K::NONE, "\x1b[3~"),
            (KeyCode::F(1), K::NONE, "\x1bOP"),
            (KeyCode::F(5), K::SHIFT, "\x1b[15;2~"),
            (KeyCode::CapsLock, K::NONE, ""),
        ] {
            assert_eq!(k(code, mods), want, "{code:?} {mods:?}");
        }
        assert_eq!(key(&KeyEvent::new(KeyCode::Up, K::NONE), true), b"\x1bOA");
    }

    #[test]
    fn pastes() {
        assert_eq!(paste("a\r\nb\nc", true), b"\x1b[200~a\rb\rc\x1b[201~");
        assert_eq!(paste("x\x1b[201~y", false), b"x[201~y");
    }

    #[test]
    fn mice() {
        use {MouseEventKind::*, MouseProtocolEncoding as E, MouseProtocolMode as M};
        let left = MouseButton::Left;
        let sgr = |k, m| mouse(k, K::NONE, 4, 9, m, E::Sgr).map(|v| String::from_utf8(v).unwrap());
        assert_eq!(sgr(Down(left), M::PressRelease).as_deref(), Some("\x1b[<0;5;10M"));
        assert_eq!(sgr(Up(left), M::PressRelease).as_deref(), Some("\x1b[<0;5;10m"));
        assert_eq!(sgr(ScrollDown, M::AnyMotion).as_deref(), Some("\x1b[<65;5;10M"));
        assert_eq!((sgr(Moved, M::ButtonMotion), sgr(Down(left), M::None), sgr(Up(left), M::Press)), (None, None, None));
        assert_eq!(mouse(Up(left), K::NONE, 0, 0, M::PressRelease, E::Default).unwrap(), b"\x1b[M#!!");
        assert_eq!(mouse(Down(left), K::NONE, 500, 0, M::PressRelease, E::Default), None);
    }
}
