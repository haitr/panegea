//! What counts as a tap of modifier keys alone (Ctrl+Shift). How key states are learned is up to `platform`.

/// Fires when all wanted modifiers were down together and all are released, with no other key or button in between.
#[derive(Default)]
pub struct Tap {
    armed: bool,
    spoiled: bool,
}

impl Tap {
    /// `any`: at least one wanted modifier is down; `all`: every one is; `other`: anything else is.
    pub fn step(&mut self, any: bool, all: bool, other: bool) -> bool {
        if !any {
            let hit = self.armed && !self.spoiled;
            *self = Tap::default();
            return hit;
        }
        self.armed |= all;
        self.spoiled |= other;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps() {
        // (ctrl, shift, other) as polled
        let run = |s: &str| {
            let mut t = Tap::default();
            let hits = s.split(' ').filter(|k| {
                let has = |c| k.contains(c);
                t.step(has('c') || has('s'), has('c') && has('s'), has('x'))
            });
            hits.count()
        };
        assert_eq!(run("c cs s -"), 1);
        assert_eq!(run("cs - cs -"), 2);
        assert_eq!(run("c cs csx cs s -"), 0, "a shortcut such as ctrl+shift+f");
        assert_eq!(run("cx cs -"), 0);
        assert_eq!(run("c - s -"), 0, "one after the other");
    }
}
