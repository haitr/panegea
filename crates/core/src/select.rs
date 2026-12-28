//! Drag selection inside one panel, as text and as highlighted cells. Rows count from the oldest scrollback line,
//! so a selection stays on its text while the panel scrolls.
use vt100::Screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// (row, column) where the drag began, and where it is now.
    pub from: (usize, u16),
    pub to: (usize, u16),
}

/// Absolute row of the first visible one.
pub fn top(s: &Screen) -> usize {
    s.scrollback_len() - s.scrollback()
}

impl Selection {
    fn ordered(&self) -> ((usize, u16), (usize, u16)) {
        (self.from.min(self.to), self.from.max(self.to))
    }

    pub fn contains(&self, row: usize, col: u16) -> bool {
        let (a, b) = self.ordered();
        self.from != self.to && (a..=b).contains(&(row, col))
    }

    /// The selected text; wrapped lines are joined and trailing blanks dropped.
    pub fn text(&self, s: &mut Screen) -> String {
        if self.from == self.to {
            return String::new();
        }
        let (a, b) = self.ordered();
        let (rows, cols) = (usize::from(s.size().0.get()), s.size().1.get());
        let (len, old) = (s.scrollback_len(), s.scrollback());
        let mut out = String::new();
        for row in a.0..=b.0.min(len + rows - 1) {
            s.set_scrollback(len.saturating_sub(row));
            let y = (row - top(s)) as u16;
            let start = if row == a.0 { a.1 } else { 0 };
            let end = if row == b.0 { (b.1 + 1).min(cols) } else { cols };
            let mut line = String::new();
            for cell in (start..end).filter_map(|x| s.cell(y, x)).filter(|c| !c.is_wide_continuation()) {
                line += if cell.has_contents() { cell.contents() } else { " " };
            }
            let wrapped = s.row_wrapped(y) && row != b.0;
            out += if wrapped { &line } else { line.trim_end() };
            if row != b.0 && !wrapped {
                out.push('\n');
            }
        }
        s.set_scrollback(old);
        out
    }
}

/// Base64, for the terminal's clipboard sequence (OSC 52).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU16;

    #[test]
    fn text_across_scrollback_and_wraps() {
        let n = |x| NonZeroU16::new(x).unwrap();
        let mut p = vt100::Parser::new(n(3), n(6), 100);
        p.process("one\r\ntwo  \r\nabcdefgh\r\n한글 x".as_bytes());
        let s = p.screen_mut();
        assert_eq!((s.scrollback_len(), top(s)), (2, 2));
        let sel = Selection { from: (0, 1), to: (4, 5) };
        assert_eq!(sel.text(s), "ne\ntwo\nabcdefgh\n한글 x");
        assert_eq!(Selection { from: (3, 1), to: (2, 4) }.text(s), "efgh", "dragged backwards");
        assert_eq!(s.scrollback(), 0, "view restored");
        assert!(sel.contains(1, 0) && !sel.contains(0, 0) && !Selection { from: (1, 1), to: (1, 1) }.contains(1, 1));
    }

    #[test]
    fn base64_padding() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }
}
