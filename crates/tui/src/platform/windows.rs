//! Windows: asks the system for what terminals do not report (modifier taps, a wiped window), and puts pastes together.
use super::{Drawn, Focused, forward};
use crate::hosts::Host;
use crate::{Msg, tap::Tap};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::crossterm::execute;
use std::io::stdout;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::SyncSender;
use std::thread;
use std::time::Duration;
use tui_workspace_core::action::ModKey;
use windows_sys::Win32::System::Console::{
    CHAR_INFO, CONSOLE_SCREEN_BUFFER_INFO, COORD, GetConsoleScreenBufferInfo, GetStdHandle, ReadConsoleOutputW,
    SMALL_RECT, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

pub fn setup(_: ModKey, host: &dyn Host) -> Result<()> {
    execute!(stdout(), event::EnableMouseCapture, event::EnableFocusChange)?;
    Ok(host.setup(&mut stdout())?)
}

pub fn restore(host: &dyn Host) {
    let _ = host.restore(&mut stdout());
    let _ = execute!(stdout(), event::DisableMouseCapture, event::DisableFocusChange);
}

pub fn watch(key: ModKey, host: &dyn Host, focused: &Focused, drawn: &Drawn, tx: &SyncSender<Msg>) {
    if let ModKey::Tap(m) = key {
        let tx = tx.clone();
        watch_tap(m, focused.clone(), move || drop(tx.send(Msg::ModTap)));
    }
    if host.clear_wipes_window() {
        let tx = tx.clone();
        watch_wiped(drawn.clone(), move || drop(tx.send(Msg::Cleared)));
    }
}

/// Git Bash where its installer puts it, else PowerShell 7, else the one that comes with Windows.
pub fn detect_shell() -> Vec<String> {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    let git = [var("ProgramFiles"), var("LOCALAPPDATA").map(|d| d.join("Programs"))];
    if let Some(bash) = git.into_iter().flatten().map(|d| d.join("Git/bin/bash.exe")).find(|p| p.is_file()) {
        return vec![bash.display().to_string().replace('\\', "/"), "--login".into(), "-i".into()];
    }
    // The Store's pwsh.exe is a link that cannot be followed, so only ask whether it is there.
    let pwsh = var("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("pwsh.exe").symlink_metadata().is_ok()));
    vec![if pwsh { "pwsh" } else { "powershell" }.into()]
}

/// The text a plain key press types; `None` for shortcuts and other events.
fn typed(ev: &Event) -> Option<char> {
    let Event::Key(k) = ev else { return None };
    if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
        return None;
    }
    match k.code {
        KeyCode::Char(c) => Some(c),
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        _ => None,
    }
}

/// Windows delivers a paste as single key presses within a few milliseconds. Such a burst is a paste when it is long
/// or goes on after a line break; a finished IME syllable followed by Enter is still typing.
fn is_paste(text: &str) -> bool {
    text.chars().count() >= 8 || text.trim_end_matches('\n').contains('\n')
}

/// Turns key events that arrived together into one paste, or leaves them as they are.
fn join(burst: Vec<Event>) -> Vec<Event> {
    let pressed = |e: &&Event| matches!(e, Event::Key(k) if k.kind != KeyEventKind::Release);
    let text: String = burst.iter().filter(pressed).filter_map(typed).collect();
    if is_paste(&text) { vec![Event::Paste(text)] } else { burst }
}

/// Reads terminal events; bursts of typed text become one `Event::Paste`.
pub fn read_input(tx: SyncSender<Msg>, focused: Focused, _: ModKey) {
    let send = |ev| forward(ev, &focused, &tx);
    while let Ok(ev) = event::read() {
        if typed(&ev).is_none() {
            if !send(ev) {
                return;
            }
            continue;
        }
        let (mut burst, mut next) = (vec![ev], None);
        while event::poll(Duration::from_millis(3)).unwrap_or(false) {
            let Ok(ev) = event::read() else { return };
            if typed(&ev).is_none() {
                next = Some(ev);
                break;
            }
            burst.push(ev);
        }
        if !join(burst).into_iter().chain(next).all(send) {
            return;
        }
    }
}

/// Polls until the process ends, calling `tapped` for each tap made while `focused` is set.
fn watch_tap(want: KeyModifiers, focused: Focused, tapped: impl Fn() + Send + 'static) {
    // The high bit: down now.
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) < 0 };
    // Each modifier: its general key code, and the left / right ones that are down along with it.
    let mods = [
        (KeyModifiers::SHIFT, i32::from(VK_SHIFT), [0xA0, 0xA1]),
        (KeyModifiers::CONTROL, i32::from(VK_CONTROL), [0xA2, 0xA3]),
        (KeyModifiers::ALT, i32::from(VK_MENU), [0xA4, 0xA5]),
    ];
    let wanted: Vec<_> = mods.into_iter().filter(|(m, ..)| want.contains(*m)).collect();
    thread::spawn(move || {
        let mut tap = Tap::default();
        loop {
            thread::sleep(Duration::from_millis(10));
            if !focused.load(Relaxed) {
                tap = Tap::default();
                continue;
            }
            let held = wanted.iter().filter(|(_, vk, _)| down(*vk)).count();
            let ours = |vk: i32| wanted.iter().any(|(_, k, sides)| *k == vk || sides.contains(&vk));
            let other = held > 0 && (1..0xFF).any(|vk| !ours(vk) && down(vk));
            if tap.step(held > 0, held == wanted.len(), other) {
                tapped();
            }
        }
    });
}

/// Notices when the terminal itself wipes the window, as Windows Terminal's "Clear buffer" does. Programs get no event
/// for that, but the console buffer behind the window is wiped too, so our left border is suddenly missing from it.
///
/// `drawn`: size of the last complete frame, locked while one is drawn. A wipe is reported once per frame.
fn watch_wiped(drawn: Drawn, cleared: impl Fn() + Send + 'static) {
    let wiped = move || {
        let size = drawn.lock().unwrap_or_else(|e| e.into_inner());
        size.1 >= 4 && first_column(*size).is_some_and(|c| is_wiped(&c))
    };
    thread::spawn(move || {
        let mut reported = false;
        loop {
            // Short, as the window stays blank until this notices; a check costs next to nothing.
            thread::sleep(Duration::from_millis(10));
            if !wiped() {
                reported = false;
            } else if !reported {
                // Look again: clearing throws a panel's history away, so a passing state must not trigger it.
                thread::sleep(Duration::from_millis(5));
                if wiped() {
                    reported = true;
                    cleared();
                }
            }
        }
    });
}

/// Every row but the status bar starts with a border, so a normal frame has no blank there. A clear may keep the
/// cursor's row.
fn is_wiped(column: &[u16]) -> bool {
    let borders = &column[..column.len() - 1];
    borders.iter().filter(|c| !matches!(**c, 0 | 0x20)).count() <= 1
}

/// The characters in the window's first column; `None` when it cannot be read or the window has another size by now.
fn first_column((width, height): (u16, u16)) -> Option<Vec<u16>> {
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        if GetConsoleScreenBufferInfo(out, &mut info) == 0 {
            return None;
        }
        let w = info.srWindow;
        if (w.Right - w.Left + 1, w.Bottom - w.Top + 1) != (width as i16, height as i16) {
            return None;
        }
        let mut cells: Vec<CHAR_INFO> = vec![std::mem::zeroed(); height.into()];
        let mut region = SMALL_RECT { Left: w.Left, Top: w.Top, Right: w.Left, Bottom: w.Bottom };
        let size = COORD { X: 1, Y: height as i16 };
        let ok = ReadConsoleOutputW(out, cells.as_mut_ptr(), size, COORD { X: 0, Y: 0 }, &mut region);
        (ok != 0).then(|| cells.iter().map(|c| c.Char.UnicodeChar).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    #[test]
    fn paste_bursts() {
        assert!(is_paste("a\nb") && is_paste("long text") && is_paste("\n\nx"));
        assert!(!is_paste("한\n") && !is_paste("ab") && !is_paste("\n"));
    }

    #[test]
    fn bursts_become_one_paste() {
        let keys = |s: &str| -> Vec<Event> {
            let code = |c| if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) };
            let event = |c, kind| Event::Key(KeyEvent::new_with_kind(code(c), KeyModifiers::NONE, kind));
            s.chars().flat_map(|c| [event(c, KeyEventKind::Press), event(c, KeyEventKind::Release)]).collect()
        };
        assert_eq!(join(keys("one\ntwo\n")), [Event::Paste("one\ntwo\n".into())]);
        assert_eq!(join(keys("한\n")), keys("한\n"), "typing stays as it is");
    }

    #[test]
    fn borders_gone() {
        let col = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert!(!is_wiped(&col("┏┃┃┗╭│╰ ")));
        assert!(is_wiped(&col("        ")) && is_wiped(&col("┃       ")), "the cursor's row may stay");
        assert!(!is_wiped(&col("┏┃┃┗    ")), "a grown window");
    }
}
