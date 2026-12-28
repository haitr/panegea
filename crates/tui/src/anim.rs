//! Every Mod mode animation (`[mod] animation`): recolors cells already drawn, so none of them moves content.
//! To add one: a variant in `config::Animation` and an arm in `apply`.
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use std::f32::consts::TAU;
use std::time::Duration;
use tui_workspace_core::config::Animation;

/// Time between frames while Mod mode is on.
pub const FRAME: Duration = Duration::from_millis(50);

/// Does this one change over time? (`dim` and `none` are drawn once.)
pub fn moves(kind: Animation) -> bool {
    matches!(kind, Animation::Pulse | Animation::Running | Animation::Rainbow)
}

/// `focused`: the panel's box; `others`: the other visible boxes; `accent`: the focused border's color.
pub fn apply(buf: &mut Buffer, kind: Animation, elapsed: Duration, focused: Rect, others: &[Rect], accent: Color) {
    let t = elapsed.as_secs_f32();
    let cells = perimeter(focused);
    let n = cells.len().max(1) as f32;
    match kind {
        // Accent to a third of it and back, every 1.2 s.
        Animation::Pulse => {
            let level = 0.65 + 0.35 * (t * TAU / 1.2).cos();
            paint(buf, &cells, |_| shade(accent, level));
        }
        // A bright head with a fading tail, once around in 1.6 s.
        Animation::Running => {
            let head = t / 1.6 * n;
            paint(buf, &cells, |i| {
                let behind = (head - i as f32).rem_euclid(n) / n;
                shade(accent, (1.0 - behind * 3.0).max(0.25))
            });
        }
        // The color wheel laid around the box, turning once every 2 s.
        Animation::Rainbow => paint(buf, &cells, |i| hue(i as f32 / n - t / 2.0)),
        Animation::Dim => {
            for r in others {
                for pos in r.intersection(buf.area).positions() {
                    buf[pos].modifier.insert(Modifier::DIM);
                }
            }
        }
        Animation::None => {}
    }
}

fn paint(buf: &mut Buffer, cells: &[(u16, u16)], color: impl Fn(usize) -> Color) {
    for (i, &pos) in cells.iter().enumerate() {
        if let Some(c) = buf.cell_mut(pos) {
            c.fg = color(i);
        }
    }
}

/// The box's border cells, clockwise from the top left.
fn perimeter(r: Rect) -> Vec<(u16, u16)> {
    if r.width < 2 || r.height < 2 {
        return Vec::new();
    }
    let (right, bottom) = (r.right() - 1, r.bottom() - 1);
    let mut v: Vec<_> = (r.x..=right).map(|x| (x, r.y)).collect();
    v.extend((r.y + 1..=bottom).map(|y| (right, y)));
    v.extend((r.x..right).rev().map(|x| (x, bottom)));
    v.extend((r.y + 1..bottom).rev().map(|y| (r.x, y)));
    v
}

/// `c` at `level` (0..1) of its brightness. Palette colors have no known RGB: they switch to gray when low.
fn shade(c: Color, level: f32) -> Color {
    match c {
        Color::Rgb(r, g, b) => {
            let f = |v: u8| (f32::from(v) * level) as u8;
            Color::Rgb(f(r), f(g), f(b))
        }
        _ if level < 0.6 => Color::DarkGray,
        _ => c,
    }
}

/// Color wheel position (wraps at 1.0).
fn hue(h: f32) -> Color {
    let f = |shift: f32| (((h + shift) * TAU).cos() * 0.45 + 0.55) * 255.0;
    Color::Rgb(f(0.0) as u8, f(-1.0 / 3.0) as u8, f(1.0 / 3.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect { x: 0, y: 0, width: 10, height: 5 };
    const OTHER: Rect = Rect { x: 10, y: 0, width: 10, height: 5 };
    const ACCENT: Color = Color::Rgb(200, 100, 50);

    fn at(kind: Animation, ms: u64) -> Buffer {
        let mut b = Buffer::empty(Rect::new(0, 0, 20, 5));
        apply(&mut b, kind, Duration::from_millis(ms), BOX, &[OTHER], ACCENT);
        b
    }

    #[test]
    fn perimeter_goes_once_around() {
        let p = perimeter(BOX);
        assert_eq!(p.len(), 2 * 10 + 2 * 3);
        assert_eq!(p.iter().collect::<std::collections::HashSet<_>>().len(), p.len());
        assert!(perimeter(Rect::new(0, 0, 1, 5)).is_empty());
    }

    #[test]
    fn every_kind() {
        // pulse: full at 0, a third half a period later, same all around
        assert_eq!(at(Animation::Pulse, 0)[(0, 0)].fg, ACCENT);
        let low = at(Animation::Pulse, 600);
        assert!(matches!(low[(0, 0)].fg, Color::Rgb(55..=65, ..)), "{:?}", low[(0, 0)].fg);
        assert_eq!(low[(0, 0)].fg, low[(9, 4)].fg);
        // running: the head moves
        assert_eq!(at(Animation::Running, 0)[(0, 0)].fg, ACCENT);
        assert_ne!(at(Animation::Running, 800)[(0, 0)].fg, ACCENT);
        // rainbow: differs around the box and over time
        let r = at(Animation::Rainbow, 0);
        assert!(r[(0, 0)].fg != r[(9, 4)].fg && r[(0, 0)].fg != at(Animation::Rainbow, 500)[(0, 0)].fg);
        // dim: only the other panel
        let d = at(Animation::Dim, 0);
        assert!(d[(12, 2)].modifier.contains(Modifier::DIM) && !d[(0, 0)].modifier.contains(Modifier::DIM));
        assert_eq!(at(Animation::None, 300), Buffer::empty(Rect::new(0, 0, 20, 5)));
        // content and the other panel's colors stay
        for k in [Animation::Pulse, Animation::Running, Animation::Rainbow] {
            assert!(at(k, 300)[(5, 2)].fg == Color::Reset && at(k, 300)[(10, 0)].fg == Color::Reset && moves(k));
        }
    }
}
