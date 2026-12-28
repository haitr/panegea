//! Ghostty (macOS, Linux). Tried on Linux: see CHECKLIST.md.
//! Known from its source: `TERM_PROGRAM=ghostty` is always set, and `clear_screen` does nothing while a full-screen
//! program runs, so its clear shortcut never wipes our panels and never clears one either: use Mod then `k`.
use super::{Env, Host};

pub struct Ghostty;

impl Host for Ghostty {
    fn name(&self) -> &'static str {
        "Ghostty"
    }

    fn detect(&self, env: Env) -> bool {
        env("TERM_PROGRAM").is_some_and(|v| v.eq_ignore_ascii_case("ghostty")) || env("GHOSTTY_RESOURCES_DIR").is_some()
    }

    fn clear_wipes_window(&self) -> bool {
        false
    }
}
