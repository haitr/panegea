//! Any terminal without a file of its own: the defaults.
use super::{Env, Host};

pub struct Other;

impl Host for Other {
    fn name(&self) -> &'static str {
        "this terminal"
    }

    fn detect(&self, _: Env) -> bool {
        true
    }
}
