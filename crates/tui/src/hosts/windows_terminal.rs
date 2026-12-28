//! Windows Terminal. In daily use: tap, paste, copy, and its "Clear buffer" (`clear_wipes_window` stays true).
use super::{Env, Host};

pub struct WindowsTerminal;

impl Host for WindowsTerminal {
    fn name(&self) -> &'static str {
        "Windows Terminal"
    }

    fn detect(&self, env: Env) -> bool {
        env("WT_SESSION").is_some()
    }
}
