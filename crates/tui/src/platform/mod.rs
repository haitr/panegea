//! Everything that depends on the operating system. `windows.rs` and `unix.rs` (macOS and Linux) provide the same
//! functions, and only one of them is compiled:
//!
//! - `setup`, `restore`: terminal modes on top of raw mode and the alternate screen.
//! - `watch`: starts whatever must run beside the input thread.
//! - `read_input`: the input thread; sends key, paste and mouse events, and `Msg::ModTap` where taps arrive as keys.
//! - `detect_shell`: program and arguments that `workspace init` writes when the user config sets no shell.
//!
//! What depends on the terminal program instead is in `hosts`.
use crate::Msg;
use ratatui::crossterm::event::Event;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};

#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// Does the window have focus?
pub type Focused = Arc<AtomicBool>;
/// Size of the last complete frame, locked while one is drawn.
pub type Drawn = Arc<Mutex<(u16, u16)>>;

/// Passes an event on, noting focus changes; false once the app has ended.
fn forward(ev: Event, focused: &Focused, tx: &SyncSender<Msg>) -> bool {
    match ev {
        Event::FocusGained => focused.store(true, Relaxed),
        Event::FocusLost => focused.store(false, Relaxed),
        _ => {}
    }
    tx.send(Msg::Input(ev)).is_ok()
}
