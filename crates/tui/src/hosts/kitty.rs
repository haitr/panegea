//! kitty (macOS, Linux). Not tried yet.
//! Known from its docs: `KITTY_WINDOW_ID` and `TERM=xterm-kitty` are set, and `clear_terminal` is its clear action.
//! To find out: what `clear_terminal` does to a full-screen program, and which keys it has by default.
use super::{Env, Host};

pub struct Kitty;

impl Host for Kitty {
    fn name(&self) -> &'static str {
        "kitty"
    }

    fn detect(&self, env: Env) -> bool {
        env("KITTY_WINDOW_ID").is_some() || env("TERM").is_some_and(|v| v == "xterm-kitty")
    }
}
