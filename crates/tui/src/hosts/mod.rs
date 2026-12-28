//! What depends on the terminal program the app runs in, one file each. A method not overridden there behaves as in any
//! other terminal. What depends on the operating system is in `platform`.
//!
//! To add a terminal: copy a file, implement `detect`, add it to `ALL`.
use std::io::{Result, Write};

mod ghostty;
mod kitty;
mod other;
mod windows_terminal;

/// Looks up an environment variable.
type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

#[allow(dead_code)] // each system calls only some of these
pub trait Host: Sync {
    /// For messages.
    fn name(&self) -> &'static str;

    /// Is this the terminal we run in?
    fn detect(&self, env: Env) -> bool;

    /// Its own "clear" also wipes a full-screen program's window. Only Windows can check for that.
    fn clear_wipes_window(&self) -> bool {
        true
    }

    /// Escape sequences only this terminal needs, after the usual ones.
    fn setup(&self, _: &mut dyn Write) -> Result<()> {
        Ok(())
    }

    /// Undoes `setup`; also runs after a panic.
    fn restore(&self, _: &mut dyn Write) -> Result<()> {
        Ok(())
    }
}

/// The first match wins; `Other` matches always.
const ALL: [&dyn Host; 4] = [&windows_terminal::WindowsTerminal, &ghostty::Ghostty, &kitty::Kitty, &other::Other];

pub fn current() -> &'static dyn Host {
    find(&|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

fn find(env: Env) -> &'static dyn Host {
    // tmux sits in between and passes the outer terminal's variables on.
    let known = if env("TMUX").is_some() { None } else { ALL.into_iter().find(|h| h.detect(env)) };
    known.unwrap_or(&other::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection() {
        let name = |vars: &[(&str, &str)]| find(&|k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())).name();
        assert_eq!(name(&[("WT_SESSION", "1b2c")]), "Windows Terminal");
        assert_eq!(name(&[("TERM_PROGRAM", "ghostty")]), "Ghostty");
        assert_eq!(name(&[("KITTY_WINDOW_ID", "1")]), "kitty");
        assert_eq!(name(&[("TERM", "xterm-kitty")]), "kitty");
        assert_eq!(name(&[("TERM_PROGRAM", "vscode")]), "this terminal");
        assert_eq!(name(&[("TMUX", "/tmp/x"), ("KITTY_WINDOW_ID", "1")]), "this terminal");
        assert_eq!(name(&[]), "this terminal");
    }
}
