//! The layout as written in TOML (`Node`), and the live panel tree built from it (`Tree`), which can be
//! split, closed and resized while running.
use crate::action::Dir;
use anyhow::{Result, bail};
use ratatui::layout::{Position, Rect};
use serde::{Deserialize, Deserializer, de};
use std::fmt;
use std::path::PathBuf;

pub type PaneId = usize;

/// Smallest width / height (borders included) a resize leaves on either side of a divider.
const MIN: (u16, u16) = (8, 3);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Split {
    /// Side by side.
    Horizontal,
    /// Stacked.
    Vertical,
    /// Root only: one child shown at a time.
    Tabs,
}

/// A string, or a list whose first item is the program.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl From<OneOrMany> for Vec<String> {
    fn from(v: OneOrMany) -> Self {
        match v {
            OneOrMany::One(s) => vec![s],
            OneOrMany::Many(v) => v,
        }
    }
}

/// A node's share of its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Percent(u16),
    /// `"*"`: what the siblings leave, shared equally when there are several.
    #[default]
    Rest,
}

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Size;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a percentage such as 40, or \"*\" for the rest")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Size, E> {
                u16::try_from(v).map(Size::Percent).map_err(|_| E::invalid_value(de::Unexpected::Signed(v), &self))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Size, E> {
                if v == "*" { Ok(Size::Rest) } else { Err(E::invalid_value(de::Unexpected::Str(v), &self)) }
            }
        }
        d.deserialize_any(Visitor)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Ignored on the root and on tabs.
    #[serde(default)]
    pub size: Size,
    /// Tab label; only for children of a `tabs` root.
    pub title: Option<String>,
    pub split: Option<Split>,
    #[serde(default)]
    pub children: Vec<Node>,
    // The rest is for panels (nodes without `split`).
    pub name: Option<String>,
    pub cmd: Option<String>,
    pub cwd: Option<PathBuf>,
    pub shell: Option<OneOrMany>,
}

impl Node {
    pub fn validate(&self) -> Result<()> {
        if self.split != Some(Split::Tabs) {
            return self.validate_inner();
        }
        self.validate_split()?;
        for c in &self.children {
            if c.title.is_none() {
                bail!("every tab needs a `title`");
            }
            c.validate_inner()?;
        }
        Ok(())
    }

    fn validate_split(&self) -> Result<()> {
        if self.children.is_empty() {
            bail!("`split` needs `children`");
        }
        if self.name.is_some() || self.cmd.is_some() || self.cwd.is_some() || self.shell.is_some() {
            bail!("`name`, `cmd`, `cwd` and `shell` belong to a panel, not to a node with `split`");
        }
        Ok(())
    }

    fn validate_inner(&self) -> Result<()> {
        match self.split {
            Some(Split::Tabs) => bail!("`tabs` is only allowed at the root of a layout"),
            None if !self.children.is_empty() => bail!("`children` needs `split`"),
            None => {}
            Some(_) => {
                self.validate_split()?;
                let (sum, rest) = self.fixed();
                if self.children.iter().any(|c| c.size == Size::Percent(0)) {
                    bail!("a child's size is 0");
                }
                if rest == 0 && sum != 100 {
                    bail!("children sizes sum to {sum}, must be 100; `size = \"*\"` takes the rest");
                }
                if rest > 0 && sum >= 100 {
                    bail!("children sizes sum to {sum}, which leaves nothing for \"*\" (or a child without `size`)");
                }
                for c in &self.children {
                    c.validate_inner()?;
                }
            }
        }
        Ok(())
    }

    /// The children's percentages added up, and how many take the rest.
    fn fixed(&self) -> (u32, usize) {
        self.children.iter().fold((0, 0), |(sum, rest), c| match c.size {
            Size::Percent(p) => (sum + u32::from(p), rest),
            Size::Rest => (sum, rest + 1),
        })
    }

    /// The trees shown one at a time, with their titles: each tab, or just the root.
    pub fn tabs(&self) -> Vec<(String, &Node)> {
        if self.split == Some(Split::Tabs) {
            self.children.iter().map(|c| (c.title.clone().unwrap_or_default(), c)).collect()
        } else {
            vec![(String::new(), self)]
        }
    }

    /// Every panel, in layout order.
    pub fn panels(&self) -> Vec<&Node> {
        if self.split.is_none() { vec![self] } else { self.children.iter().flat_map(Node::panels).collect() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Leaf(PaneId),
    /// Children with their share in percent (sum 100).
    Split(Axis, Vec<(f64, Tree)>),
}

/// The border between child `index` and the next one of the split at `path`.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    path: Vec<usize>,
    index: usize,
    axis: Axis,
    /// The split's own area.
    area: Rect,
    /// First column / row of the child after the border.
    pub pos: u16,
}

impl Divider {
    /// Is this cell on either of the two border lines that meet here?
    pub fn hit(&self, x: u16, y: u16) -> bool {
        let at = if self.axis == Axis::Horizontal { x } else { y };
        self.area.contains(Position { x, y }) && (at == self.pos || at + 1 == self.pos)
    }

    /// The coordinate a drag to (x, y) moves it to.
    pub fn along(&self, x: u16, y: u16) -> u16 {
        if self.axis == Axis::Horizontal { x } else { y }
    }
}

/// Cut `area` along `axis` by the children's shares; no gaps, no overlap.
fn cut(area: Rect, axis: Axis, children: &[(f64, Tree)]) -> Vec<Rect> {
    let len = f64::from(if axis == Axis::Horizontal { area.width } else { area.height });
    let (mut sum, mut from) = (0.0, 0);
    children
        .iter()
        .map(|(s, _)| {
            sum += s;
            let to = (len * sum / 100.0).round().min(len) as u16;
            let (start, size) = (from, to.saturating_sub(from));
            from = to;
            match axis {
                Axis::Horizontal => Rect { x: area.x + start, width: size, ..area },
                Axis::Vertical => Rect { y: area.y + start, height: size, ..area },
            }
        })
        .collect()
}

fn renormalise(children: &mut [(f64, Tree)]) {
    let sum: f64 = children.iter().map(|c| c.0).sum();
    for c in children {
        c.0 *= 100.0 / sum;
    }
}

impl Tree {
    /// Build from a validated node; `id` hands out one id per panel, in layout order.
    pub fn build(n: &Node, id: &mut impl FnMut(&Node) -> PaneId) -> Tree {
        let axis = match n.split {
            None => return Tree::Leaf(id(n)),
            Some(Split::Vertical) => Axis::Vertical,
            Some(_) => Axis::Horizontal,
        };
        let (sum, rest) = n.fixed();
        let share = |s| match s {
            Size::Percent(p) => f64::from(p),
            Size::Rest => (100.0 - f64::from(sum)) / rest as f64,
        };
        Tree::Split(axis, n.children.iter().map(|c| (share(c.size), Tree::build(c, id))).collect())
    }

    pub fn rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        match self {
            Tree::Leaf(p) => vec![(*p, area)],
            Tree::Split(axis, ch) => {
                cut(area, *axis, ch).into_iter().zip(ch).flat_map(|(r, (_, t))| t.rects(r)).collect()
            }
        }
    }

    /// Panels in layout order: what focus_N counts.
    pub fn leaves(&self) -> Vec<PaneId> {
        self.rects(Rect::default()).into_iter().map(|(p, _)| p).collect()
    }

    /// Put `new` after `at`, sharing its space equally.
    pub fn split(&mut self, at: PaneId, axis: Axis, new: PaneId) {
        match self {
            Tree::Leaf(p) if *p == at => {
                *self = Tree::Split(axis, vec![(50.0, Tree::Leaf(at)), (50.0, Tree::Leaf(new))]);
            }
            Tree::Leaf(_) => {}
            Tree::Split(a, ch) => {
                if *a == axis
                    && let Some(i) = ch.iter().position(|(_, t)| *t == Tree::Leaf(at))
                {
                    ch[i].0 /= 2.0;
                    let half = ch[i].0;
                    ch.insert(i + 1, (half, Tree::Leaf(new)));
                } else {
                    ch.iter_mut().for_each(|(_, t)| t.split(at, axis, new));
                }
            }
        }
    }

    /// Remove a panel; siblings grow in proportion and a split left with one child becomes that child.
    /// `None` when nothing is left.
    pub fn close(self, id: PaneId) -> Option<Tree> {
        match self {
            Tree::Leaf(p) => (p != id).then_some(Tree::Leaf(p)),
            Tree::Split(axis, ch) => {
                let mut ch: Vec<_> = ch.into_iter().filter_map(|(s, t)| Some((s, t.close(id)?))).collect();
                if ch.len() < 2 {
                    return ch.pop().map(|(_, t)| t);
                }
                renormalise(&mut ch);
                Some(Tree::Split(axis, ch))
            }
        }
    }

    pub fn dividers(&self, area: Rect) -> Vec<Divider> {
        let mut out = Vec::new();
        self.collect_dividers(area, &mut Vec::new(), &mut out);
        out
    }

    fn collect_dividers(&self, area: Rect, path: &mut Vec<usize>, out: &mut Vec<Divider>) {
        let Tree::Split(axis, ch) = self else { return };
        let rects = cut(area, *axis, ch);
        for (index, r) in rects.iter().enumerate().skip(1) {
            let pos = if *axis == Axis::Horizontal { r.x } else { r.y };
            out.push(Divider { path: path.clone(), index: index - 1, axis: *axis, area, pos });
        }
        for (i, ((_, t), r)) in ch.iter().zip(rects).enumerate() {
            path.push(i);
            t.collect_dividers(r, path, out);
            path.pop();
        }
    }

    /// Move a divider to column / row `to`; only the two children beside it change size.
    pub fn move_divider(&mut self, d: &Divider, to: u16) {
        let mut t = self;
        for &i in &d.path {
            let Tree::Split(_, ch) = t else { return };
            let Some((_, next)) = ch.get_mut(i) else { return };
            t = next;
        }
        let Tree::Split(axis, ch) = t else { return };
        if *axis != d.axis || d.index + 1 >= ch.len() {
            return; // the tree changed during the drag
        }
        let (start, len, min) = match axis {
            Axis::Horizontal => (d.area.x, d.area.width, MIN.0),
            Axis::Vertical => (d.area.y, d.area.height, MIN.1),
        };
        let pct = |cells: u16| f64::from(cells) * 100.0 / f64::from(len.max(1));
        let before: f64 = ch[..d.index].iter().map(|c| c.0).sum();
        let both = ch[d.index].0 + ch[d.index + 1].0;
        if both < 2.0 * pct(min) {
            return;
        }
        let size = (pct(to.saturating_sub(start)) - before).clamp(pct(min), both - pct(min));
        ch[d.index].0 = size;
        ch[d.index + 1].0 = both - size;
    }

    /// Move the panel's border one step: the one after it, or the one before it when it is last.
    pub fn resize(&mut self, id: PaneId, dir: Dir, step: u16, area: Rect) {
        let axis = if matches!(dir, Dir::Left | Dir::Right) { Axis::Horizontal } else { Axis::Vertical };
        let Some(path) = self.path_to(id) else { return };
        // Deepest split on this axis holding the panel: its border is the panel's own.
        let best = self
            .dividers(area)
            .into_iter()
            .filter(|d| d.axis == axis && path.len() > d.path.len() && path.starts_with(&d.path))
            .filter(|d| {
                let i = path[d.path.len()];
                d.index == i || d.index + 1 == i
            })
            .max_by_key(|d| (d.path.len(), d.index));
        if let Some(d) = best {
            let to = if matches!(dir, Dir::Left | Dir::Up) { d.pos.saturating_sub(step) } else { d.pos + step };
            self.move_divider(&d, to);
        }
    }

    fn path_to(&self, id: PaneId) -> Option<Vec<usize>> {
        match self {
            Tree::Leaf(p) => (*p == id).then(Vec::new),
            Tree::Split(_, ch) => ch.iter().enumerate().find_map(|(i, (_, t))| {
                let mut p = t.path_to(id)?;
                p.insert(0, i);
                Some(p)
            }),
        }
    }
}

pub fn hit(rects: &[(PaneId, Rect)], x: u16, y: u16) -> Option<(PaneId, Rect)> {
    rects.iter().copied().find(|(_, r)| r.contains(Position { x, y }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, width: 100, height: 40 };

    fn node(s: &str) -> Node {
        toml::from_str(s).unwrap()
    }

    /// 0 over 1 on the left (42%), 2 on the right.
    fn tree() -> Tree {
        let n = node(
            "split = \"horizontal\"\nchildren = [\
             { size = 42, split = \"vertical\", children = [{ size = 55, name = \"a\" }, { size = 45 }] },\
             { size = 58, cmd = \"claude\" }]",
        );
        n.validate().unwrap();
        let mut next = 0;
        Tree::build(&n, &mut |_| {
            next += 1;
            next - 1
        })
    }

    fn dims(t: &Tree) -> Vec<(PaneId, u16, u16)> {
        t.rects(AREA).into_iter().map(|(p, r)| (p, r.width, r.height)).collect()
    }

    fn sums(t: &Tree) {
        if let Tree::Split(_, ch) = t {
            assert!((ch.iter().map(|c| c.0).sum::<f64>() - 100.0).abs() < 1e-6, "{t:?}");
            ch.iter().for_each(|c| sums(&c.1));
        }
    }

    #[test]
    fn rects_and_hit() {
        let t = tree();
        assert_eq!(dims(&t), [(0, 42, 22), (1, 42, 18), (2, 58, 40)]);
        let r = t.rects(AREA);
        assert_eq!((hit(&r, 41, 21).unwrap().0, hit(&r, 41, 22).unwrap().0, hit(&r, 42, 0).unwrap().0), (0, 1, 2));
        assert!(hit(&r, 100, 0).is_none());
    }

    #[test]
    fn rest_of_the_space() {
        let shares = |children: &str| {
            let n = node(&format!("split = \"horizontal\"\nchildren = [{children}]"));
            n.validate().unwrap();
            let t = Tree::build(&n, &mut |_| 0);
            sums(&t);
            dims(&t).into_iter().map(|(_, w, _)| w).collect::<Vec<_>>()
        };
        assert_eq!(shares("{ size = 30 }, { size = \"*\" }"), [30, 70]);
        assert_eq!(shares("{ size = \"*\" }, { size = 40 }, {}"), [30, 40, 30], "several share it; no size = \"*\"");
        assert_eq!(shares("{}"), [100]);
        for bad in ["\"x\"", "\"30\"", "-1", "1.5"] {
            let e = toml::from_str::<Node>(&format!("size = {bad}")).unwrap_err().to_string();
            assert!(e.contains("such as 40") && e.contains("\"*\""), "{bad}: {e}");
        }
    }

    #[test]
    fn split_and_close() {
        let mut t = tree();
        t.split(2, Axis::Horizontal, 3); // same axis: a sibling
        assert_eq!(dims(&t), [(0, 42, 22), (1, 42, 18), (2, 29, 40), (3, 29, 40)]);
        t.split(3, Axis::Vertical, 4); // other axis: nested
        assert_eq!(t.leaves(), [0, 1, 2, 3, 4]);
        sums(&t);
        let t = t.close(4).unwrap().close(3).unwrap().close(0).unwrap();
        sums(&t);
        assert_eq!(t.leaves(), [1, 2]);
        assert!(matches!(&t, Tree::Split(_, ch) if ch[0].1 == Tree::Leaf(1)), "single-child split collapsed: {t:?}");
        assert_eq!(t.close(1).unwrap().close(2), None);
        let mut one = Tree::Leaf(0);
        one.split(0, Axis::Vertical, 1);
        assert_eq!(dims(&one), [(0, 100, 20), (1, 100, 20)]);
    }

    #[test]
    fn resize_moves_the_panels_border() {
        let mut t = tree();
        t.resize(0, Dir::Down, 2, AREA);
        t.resize(0, Dir::Right, 3, AREA);
        assert_eq!(dims(&t), [(0, 45, 24), (1, 45, 16), (2, 55, 40)]);
        t.resize(2, Dir::Left, 5, AREA); // last child: its left border moves
        assert_eq!(dims(&t)[2], (2, 60, 40));
        t.resize(2, Dir::Up, 5, AREA); // no border on that axis
        assert_eq!(dims(&t)[2], (2, 60, 40));
        for _ in 0..50 {
            t.resize(0, Dir::Left, 5, AREA);
        }
        assert_eq!(dims(&t)[0].1, MIN.0);
        sums(&t);
    }

    #[test]
    fn drag_divider() {
        let mut t = tree();
        let d = t.dividers(AREA).into_iter().find(|d| d.hit(41, 5)).unwrap();
        assert!(d.hit(42, 39) && !d.hit(43, 5));
        t.move_divider(&d, 60);
        assert_eq!(dims(&t)[2], (2, 40, 40));
    }

    #[test]
    fn rejects_bad_nodes() {
        for bad in [
            "split = \"vertical\"",
            "children = [{}]",
            "split = \"vertical\"\ncmd = \"x\"\nchildren = [{}]",
            "split = \"vertical\"\nchildren = [{ size = 70 }, { size = 20 }]",
            "split = \"vertical\"\nchildren = [{ size = 100 }, { size = 0 }]",
            "split = \"vertical\"\nchildren = [{ size = 100 }, { size = \"*\" }]",
            "split = \"vertical\"\nchildren = [{ size = 0 }, { size = \"*\" }]",
            "split = \"tabs\"\nchildren = [{ name = \"a\" }]",
            "split = \"vertical\"\nchildren = [{ split = \"tabs\", children = [{ title = \"a\" }] }]",
        ] {
            assert!(node(bad).validate().is_err(), "{bad}");
        }
        let tabs = node("split = \"tabs\"\nchildren = [{ title = \"a\" }, { title = \"b\", cmd = \"x\" }]");
        tabs.validate().unwrap();
        assert_eq!((tabs.tabs().len(), tabs.panels().len()), (2, 2));
    }
}
