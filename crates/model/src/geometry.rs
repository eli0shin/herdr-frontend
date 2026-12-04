use herdr_shared::{Axis, Node, Size};
use serde_json::Value;

use crate::action::{Direction, Edge};

pub const RESIZE_COLUMNS: f32 = 5.0;
pub const RESIZE_ROWS: f32 = 2.0;

pub const RESIZE_STEP: f32 = 40.0;

pub const DRAG_MIN: f32 = 24.0;

pub const GRIP_ROW: f32 = 18.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub area: Rect,
    pub gap: f32,
    pub zoom: f32,
    pub cell: (f32, f32),
}

impl Default for Geometry {
    fn default() -> Self {
        Geometry {
            area: Rect::new(0.0, 0.0, 1200.0, 800.0),
            gap: 1.0,
            zoom: 1.0,
            cell: (0.0, 0.0),
        }
    }
}

impl Geometry {
    pub fn cell_along(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Row => self.cell.0,
            Axis::Column => self.cell.1,
        }
    }
}

fn number(node: &Node, key: &str) -> Option<f32> {
    node.extra
        .get(key)
        .and_then(Value::as_f64)
        .map(|n| n as f32)
}

fn weight(node: &Node) -> f32 {
    match node.size() {
        Some(Size::Px(_)) => 0.0,
        Some(Size::Weight(weight)) => weight,
        None => 1.0,
    }
}

pub fn shares(children: &[&Node], available: f32, zoom: f32) -> Vec<f32> {
    let min = |n: &Node| number(n, "min").unwrap_or(0.0) * zoom;
    let max = |n: &Node| number(n, "max").unwrap_or(f32::INFINITY) * zoom;
    let mut sizes = vec![0.0; children.len()];
    let mut pending = Vec::new();
    let mut left = available;
    for (i, n) in children.iter().enumerate() {
        match n.size() {
            Some(Size::Px(px)) => {
                sizes[i] = (px * zoom).max(min(n)).min(max(n));
                left -= sizes[i];
            }
            _ => pending.push(i),
        }
    }
    let total_weight = pending
        .iter()
        .map(|&i| weight(children[i]))
        .sum::<f32>()
        .max(f32::EPSILON);
    let initial_free = left.max(0.0);
    while !pending.is_empty() {
        let total = pending
            .iter()
            .map(|&i| weight(children[i]))
            .sum::<f32>()
            .max(f32::EPSILON);
        let free = left.max(0.0).min(initial_free * (total / total_weight));
        let mut violations = Vec::new();
        for &i in &pending {
            let n = children[i];
            let share = free * weight(n) / total;
            sizes[i] = share.min(max(n)).max(min(n));
            violations.push((i, sizes[i] - share));
        }
        let total_violation = violations.iter().map(|(_, v)| v).sum::<f32>();
        if total_violation == 0.0 {
            break;
        }
        for (i, violation) in violations {
            if (total_violation > 0.0 && violation <= 0.0)
                || (total_violation < 0.0 && violation >= 0.0)
            {
                continue;
            }
            left -= sizes[i];
            pending.retain(|&j| j != i);
        }
    }
    sizes
}

pub fn snap(spans: &[f32], inner: &[usize], gap: f32, cell: f32, from_start: bool) -> Vec<f32> {
    let n = spans.len();
    if cell <= 0.0 || n < 2 {
        return spans.to_vec();
    }
    let total = spans.iter().sum::<f32>() + gap * (n - 1) as f32;
    let order: Vec<usize> = if from_start {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let mut out = spans.to_vec();
    let (mut shared, mut snapped) = (0.0, 0.0);
    for &i in &order[..n - 1] {
        shared += spans[i];
        out[i] = whole_cells(shared - snapped, inner_gaps(inner, i, gap), cell);
        snapped += out[i] + gap;
        shared += gap;
    }
    let last = order[n - 1];
    out[last] = total - snapped;
    let need = cell.min(spans[last]);
    for &i in order[..n - 1].iter().rev() {
        let least = cell + inner_gaps(inner, i, gap);
        while out[last] < need && out[i] - cell >= least - 1e-3 {
            out[i] -= cell;
            out[last] += cell;
        }
    }
    if out[last] < need {
        return spans.to_vec();
    }
    out
}

fn whole_cells(len: f32, inner: f32, cell: f32) -> f32 {
    ((len - inner) / cell).round().max(1.0) * cell + inner
}

fn inner_gaps(inner: &[usize], i: usize, gap: f32) -> f32 {
    inner.get(i).copied().unwrap_or(0) as f32 * gap
}

pub fn gaps_along(node: &Node, axis: Axis) -> usize {
    if node.hidden() || node.content().is_some() {
        return 0;
    }
    let shown = || node.children().iter().filter(|c| !c.hidden());
    match node.axis() {
        Some(own) if own == axis => {
            shown().count().saturating_sub(1) + shown().map(|c| gaps_along(c, axis)).sum::<usize>()
        }
        Some(_) => shown().map(|c| gaps_along(c, axis)).max().unwrap_or(0),
        None => {
            let children = node.children();
            node.active()
                .and_then(|id| children.iter().find(|c| c.id == id))
                .or(children.first())
                .map_or(0, |c| gaps_along(c, axis))
        }
    }
}

fn spans(node: &Node, children: &[&Node], rect: Rect, g: &Geometry) -> Vec<f32> {
    let Some(axis) = node.axis() else {
        return Vec::new();
    };
    let along = match axis {
        Axis::Row => rect.w,
        Axis::Column => rect.h,
    };
    let available = along - g.gap * children.len().saturating_sub(1) as f32;
    let shared = shares(children, available, g.zoom);
    let inner: Vec<usize> = children.iter().map(|c| gaps_along(c, axis)).collect();
    snap(
        &shared,
        &inner,
        g.gap,
        g.cell_along(axis),
        axis == Axis::Row,
    )
}

pub fn blocks(node: &Node, geometry: &Geometry) -> Vec<(String, Rect)> {
    let mut out = Vec::new();
    place(node, geometry.area, geometry, &mut out, false);
    out
}

pub fn nodes(node: &Node, geometry: &Geometry) -> Vec<(String, Rect)> {
    let mut out = Vec::new();
    place(node, geometry.area, geometry, &mut out, true);
    out
}

fn place(node: &Node, rect: Rect, g: &Geometry, out: &mut Vec<(String, Rect)>, all: bool) {
    if node.hidden() {
        return;
    }
    if all || node.content().is_some() {
        out.push((node.id.clone(), rect));
    }
    if node.content().is_some() {
        return;
    }
    if let Some(axis) = node.axis() {
        let row = axis == herdr_shared::Axis::Row;
        let children: Vec<&Node> = node.children().iter().filter(|c| !c.hidden()).collect();
        let mut at = if row { rect.x } else { rect.y };
        for (child, span) in children.iter().zip(spans(node, &children, rect, g)) {
            let child_rect = if row {
                Rect::new(at, rect.y, span, rect.h)
            } else {
                Rect::new(rect.x, at, rect.w, span)
            };
            place(child, child_rect, g, out, all);
            at += span + g.gap;
        }
        return;
    }
    let children = node.children();
    let shown = node
        .active()
        .and_then(|id| children.iter().find(|c| c.id == id))
        .or(children.first());
    if let Some(child) = shown {
        place(child, rect, g, out, all);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    pub container: String,
    pub index: usize,
    pub axis: Axis,
    pub rect: Rect,
}

pub fn dividers(node: &Node, geometry: &Geometry) -> Vec<Divider> {
    splits(node, geometry, true)
}

pub fn gaps(node: &Node, geometry: &Geometry) -> Vec<Rect> {
    splits(node, geometry, false)
        .into_iter()
        .map(|d| d.rect)
        .collect()
}

fn splits(node: &Node, geometry: &Geometry, resizable_only: bool) -> Vec<Divider> {
    let rects = nodes(node, geometry);
    let rect_of = |id: &str| rects.iter().find(|(n, _)| n == id).map(|(_, r)| *r);
    let mut out = Vec::new();
    for n in node.walk() {
        let (Some(axis), Some(own)) = (n.axis(), rect_of(&n.id)) else {
            continue;
        };
        if resizable_only && !n.resizable() {
            continue;
        }
        let shown: Vec<&Node> = n.children().iter().filter(|c| !c.hidden()).collect();
        for (index, pair) in shown.windows(2).enumerate() {
            let (Some(a), Some(b)) = (rect_of(&pair[0].id), rect_of(&pair[1].id)) else {
                continue;
            };
            let rect = match axis {
                Axis::Row => Rect::new(a.right(), own.y, b.x - a.right(), own.h),
                Axis::Column => Rect::new(own.x, a.bottom(), own.w, b.y - a.bottom()),
            };
            out.push(Divider {
                container: n.id.clone(),
                index,
                axis,
                rect,
            });
        }
    }
    out
}

pub fn drag_sizes(
    root: &Node,
    container: &str,
    index: usize,
    at: f32,
    geometry: &Geometry,
) -> Option<Vec<(String, Size)>> {
    let node = root.find(container)?;
    let axis = node.axis()?;
    if !node.resizable() {
        return None;
    }
    let shown: Vec<&Node> = node.children().iter().filter(|c| !c.hidden()).collect();
    let (a, b) = (shown.get(index)?, shown.get(index + 1)?);
    let rects = nodes(root, geometry);
    let rect_of = |id: &str| rects.iter().find(|(n, _)| n == id).map(|(_, r)| *r);
    let (own, ra, rb) = (rect_of(container)?, rect_of(&a.id)?, rect_of(&b.id)?);
    let (own_start, along, a_start, b_end) = match axis {
        Axis::Row => (own.x, own.w, ra.x, rb.right()),
        Axis::Column => (own.y, own.h, ra.y, rb.bottom()),
    };
    let available = along - geometry.gap * shown.len().saturating_sub(1) as f32;
    let shared = shares(&shown, available, geometry.zoom);
    let start = own_start + shared[..index].iter().sum::<f32>() + geometry.gap * index as f32;
    let (la, lb) = (shared[index], shared[index + 1]);
    let cell = geometry.cell_along(axis);
    let gaps = |n: &Node| gaps_along(n, axis) as f32 * geometry.gap;
    let at = if cell <= 0.0 {
        at
    } else if axis == Axis::Row {
        let len = ((at - a_start - gaps(a)) / cell).round() * cell + gaps(a);
        a_start + len
    } else {
        let len = ((b_end - at - geometry.gap - gaps(b)) / cell).round() * cell + gaps(b);
        b_end - len - geometry.gap
    };
    let zoom = geometry.zoom.max(f32::EPSILON);
    let (la, lb, start, at) = (la / zoom, lb / zoom, start / zoom, at / zoom);
    let total = la + lb;
    if total <= 2.0 * DRAG_MIN {
        return None;
    }
    let mut new_a = (at - start).clamp(DRAG_MIN, total - DRAG_MIN);
    if let Some(min) = number(a, "min") {
        new_a = new_a.max(min);
    }
    if let Some(max) = number(a, "max") {
        new_a = new_a.min(max);
    }
    let new_a = new_a.min(total - DRAG_MIN);
    Some(match (a.size(), b.size()) {
        (Some(Size::Px(_)), _) => vec![(a.id.clone(), Size::Px(new_a.round()))],
        (_, Some(Size::Px(_))) => vec![(b.id.clone(), Size::Px((total - new_a).round()))],
        (wa, wb) => {
            let w = |s: Option<Size>| match s {
                Some(Size::Weight(w)) => w,
                _ => 1.0,
            };
            let sum = w(wa) + w(wb);
            vec![
                (a.id.clone(), Size::Weight(sum * new_a / total)),
                (b.id.clone(), Size::Weight(sum * (total - new_a) / total)),
            ]
        }
    })
}

pub fn resize_step(geometry: &Geometry, axis: Axis) -> f32 {
    let cell = geometry.cell_along(axis);
    if cell <= 0.0 {
        return RESIZE_STEP * geometry.zoom;
    }
    let cells = match axis {
        Axis::Row => RESIZE_COLUMNS,
        Axis::Column => RESIZE_ROWS,
    };
    cells * cell
}

pub fn resize_divider(root: &Node, pane: &str, direction: Direction) -> Option<(String, usize)> {
    let (axis, forward) = match direction {
        Direction::Left => (Axis::Row, false),
        Direction::Right => (Axis::Row, true),
        Direction::Up => (Axis::Column, false),
        Direction::Down => (Axis::Column, true),
    };
    let path = root.path_to(pane)?;
    for i in (0..path.len().saturating_sub(1)).rev() {
        let Some(node) = root.find(&path[i]) else {
            continue;
        };
        if node.axis() != Some(axis) || !node.resizable() {
            continue;
        }
        let shown: Vec<&Node> = node.children().iter().filter(|c| !c.hidden()).collect();
        if shown.len() < 2 {
            continue;
        }
        let Some(at) = shown.iter().position(|c| c.id == path[i + 1]) else {
            continue;
        };
        let index = if forward {
            if at + 1 < shown.len() { at } else { at - 1 }
        } else {
            at.saturating_sub(1)
        };
        return Some((node.id.clone(), index));
    }
    None
}

pub fn drop_zone(rect: Rect, x: f32, y: f32) -> Option<Edge> {
    if !rect.contains(x, y) || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let fx = (x - rect.x) / rect.w;
    let fy = (y - rect.y) / rect.h;
    let (distance, edge) = [
        (fx, Edge::Left),
        (1.0 - fx, Edge::Right),
        (fy, Edge::Top),
        (1.0 - fy, Edge::Bottom),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .expect("four edges");
    Some(if distance < 0.25 { edge } else { Edge::Center })
}

pub fn drop_rect(rect: Rect, edge: Edge) -> Rect {
    let (hw, hh) = (rect.w / 2.0, rect.h / 2.0);
    match edge {
        Edge::Center => rect,
        Edge::Left => Rect::new(rect.x, rect.y, hw, rect.h),
        Edge::Right => Rect::new(rect.x + hw, rect.y, hw, rect.h),
        Edge::Top => Rect::new(rect.x, rect.y, rect.w, hh),
        Edge::Bottom => Rect::new(rect.x, rect.y + hh, rect.w, hh),
    }
}

pub fn nearest<'a>(
    from: Rect,
    direction: Direction,
    candidates: impl IntoIterator<Item = (&'a str, Rect)>,
    history: &[String],
) -> Option<&'a str> {
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a1.min(b1) - a0.max(b0)).max(0.0);
    let cmp = |a: f32, b: f32| {
        if (a - b).abs() < 1.0 {
            std::cmp::Ordering::Equal
        } else {
            a.total_cmp(&b)
        }
    };
    candidates
        .into_iter()
        .filter_map(|(id, r)| {
            let (gap, ov) = match direction {
                Direction::Left => (
                    from.x - r.right(),
                    overlap(from.y, from.bottom(), r.y, r.bottom()),
                ),
                Direction::Right => (
                    r.x - from.right(),
                    overlap(from.y, from.bottom(), r.y, r.bottom()),
                ),
                Direction::Up => (
                    from.y - r.bottom(),
                    overlap(from.x, from.right(), r.x, r.right()),
                ),
                Direction::Down => (
                    r.y - from.bottom(),
                    overlap(from.x, from.right(), r.x, r.right()),
                ),
            };
            let recent = history.iter().position(|pane| pane == id);
            (gap > -2.0 && ov > 0.0).then_some((gap, recent, ov, id))
        })
        .reduce(|best, next| {
            let better = cmp(next.0, best.0)
                .then(best.1.cmp(&next.1))
                .then(cmp(best.2, next.2))
                .is_lt();
            if better { next } else { best }
        })
        .map(|(_, _, _, id)| id)
}

pub fn remember(history: &mut Vec<String>, id: &str) {
    if history.last().is_some_and(|last| last == id) {
        return;
    }
    history.retain(|pane| pane != id);
    history.push(id.to_owned());
    if history.len() > 64 {
        history.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use herdr_shared::Axis;
    use serde_json::json;

    fn pane(id: &str) -> Node {
        Node::pane(id, format!("t-{id}"))
    }

    fn sized(mut node: Node, size: Size) -> Node {
        node.set_size(Some(size));
        node
    }

    fn rects(root: &Node, w: f32, h: f32, gap: f32) -> Vec<(String, Rect)> {
        blocks(
            root,
            &Geometry {
                area: Rect::new(0.0, 0.0, w, h),
                gap,
                zoom: 1.0,
                ..Geometry::default()
            },
        )
    }

    #[test]
    fn a_row_shares_its_width_by_weight_after_gaps() {
        let root = Node::container(
            "r",
            Axis::Row,
            vec![pane("a"), sized(pane("b"), Size::Weight(3.0))],
        );
        let r = rects(&root, 401.0, 100.0, 1.0);
        assert_eq!(r[0], ("a".into(), Rect::new(0.0, 0.0, 100.0, 100.0)));
        assert_eq!(r[1], ("b".into(), Rect::new(101.0, 0.0, 300.0, 100.0)));
    }

    #[test]
    fn px_children_take_their_size_first_and_scale_with_zoom() {
        let children = [sized(pane("a"), Size::Px(100.0)), pane("b")];
        let refs: Vec<&Node> = children.iter().collect();
        assert_eq!(shares(&refs, 500.0, 1.0), [100.0, 400.0]);
        assert_eq!(shares(&refs, 500.0, 2.0), [200.0, 300.0]);
    }

    #[test]
    fn min_and_max_hold_and_the_rest_reshares() {
        let mut a = pane("a");
        a.extra.insert("max".into(), json!(50));
        let mut c = pane("c");
        c.extra.insert("min".into(), json!(200));
        let children = [a, pane("b"), c];
        let refs: Vec<&Node> = children.iter().collect();
        let sizes = shares(&refs, 300.0, 1.0);
        assert_eq!(sizes[0], 50.0);
        assert_eq!(sizes[2], 200.0);
        assert_eq!(sizes[1], 50.0);
    }

    #[test]
    fn nested_columns_and_hidden_nodes() {
        let mut hidden = pane("h");
        hidden.extra.insert("hidden".into(), json!(true));
        let root = Node::container(
            "r",
            Axis::Row,
            vec![
                pane("a"),
                Node::container("c", Axis::Column, vec![pane("b"), hidden, pane("d")]),
            ],
        );
        let r = rects(&root, 201.0, 101.0, 1.0);
        let ids: Vec<&str> = r.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "d"]);
        assert_eq!(r[1].1, Rect::new(101.0, 0.0, 100.0, 50.0));
        assert_eq!(r[2].1, Rect::new(101.0, 51.0, 100.0, 50.0));
    }

    #[test]
    fn a_stack_shows_its_active_child_else_its_first() {
        let mut stack = Node::new(
            "s",
            herdr_shared::Kind::Stack {
                children: vec![pane("a"), pane("b")],
            },
        );
        assert_eq!(rects(&stack, 10.0, 10.0, 1.0)[0].0, "a");
        stack.extra.insert("active".into(), json!("b"));
        assert_eq!(rects(&stack, 10.0, 10.0, 1.0)[0].0, "b");
    }

    fn three() -> Vec<(String, Rect)> {
        let root = Node::container(
            "r",
            Axis::Row,
            vec![
                pane("a"),
                Node::container("col", Axis::Column, vec![pane("b"), pane("c")]),
            ],
        );
        rects(&root, 201.0, 201.0, 1.0)
    }

    fn go(layout: &[(String, Rect)], from: &str, d: Direction, history: &[&str]) -> Option<String> {
        let from = layout.iter().find(|(id, _)| id == from).unwrap().1;
        let history: Vec<String> = history.iter().map(|s| s.to_string()).collect();
        let candidates = layout
            .iter()
            .filter(|(_, r)| *r != from)
            .map(|(id, r)| (id.as_str(), *r));
        nearest(from, d, candidates, &history).map(str::to_owned)
    }

    #[test]
    fn nearest_goes_along_the_direction_and_stops_at_edges() {
        let l = three();
        assert_eq!(go(&l, "b", Direction::Down, &[]).as_deref(), Some("c"));
        assert_eq!(go(&l, "c", Direction::Up, &[]).as_deref(), Some("b"));
        assert_eq!(go(&l, "b", Direction::Left, &[]).as_deref(), Some("a"));
        assert_eq!(go(&l, "a", Direction::Left, &[]), None);
        assert_eq!(go(&l, "a", Direction::Up, &[]), None);
        assert_eq!(go(&l, "c", Direction::Down, &[]), None);
    }

    #[test]
    fn nearest_prefers_the_most_recently_focused_along_the_edge() {
        let l = three();
        assert_eq!(go(&l, "a", Direction::Right, &[]).as_deref(), Some("b"));
        assert_eq!(go(&l, "a", Direction::Right, &["c"]).as_deref(), Some("c"));
        assert_eq!(
            go(&l, "a", Direction::Right, &["c", "b"]).as_deref(),
            Some("b")
        );
        assert_eq!(
            go(&l, "a", Direction::Right, &["b", "c"]).as_deref(),
            Some("c")
        );
    }

    #[test]
    fn nearest_prefers_more_overlap_among_unvisited_panes() {
        let layout = vec![
            ("a".to_string(), Rect::new(0.0, 0.0, 100.0, 300.0)),
            ("b".to_string(), Rect::new(101.0, 0.0, 100.0, 50.0)),
            ("c".to_string(), Rect::new(101.0, 51.0, 100.0, 249.0)),
        ];
        assert_eq!(
            go(&layout, "a", Direction::Right, &[]).as_deref(),
            Some("c")
        );
    }

    fn geometry(w: f32, h: f32) -> Geometry {
        Geometry {
            area: Rect::new(0.0, 0.0, w, h),
            gap: 1.0,
            zoom: 1.0,
            ..Geometry::default()
        }
    }

    fn three_tree() -> Node {
        Node::container(
            "r",
            Axis::Row,
            vec![
                pane("a"),
                Node::container("col", Axis::Column, vec![pane("b"), pane("c")]),
            ],
        )
    }

    #[test]
    fn dividers_sit_in_the_gaps_of_resizable_splits() {
        let root = three_tree();
        let d = dividers(&root, &geometry(201.0, 201.0));
        assert_eq!(
            d,
            [
                Divider {
                    container: "r".into(),
                    index: 0,
                    axis: Axis::Row,
                    rect: Rect::new(100.0, 0.0, 1.0, 201.0),
                },
                Divider {
                    container: "col".into(),
                    index: 0,
                    axis: Axis::Column,
                    rect: Rect::new(101.0, 100.0, 100.0, 1.0),
                },
            ]
        );
        let mut fixed = three_tree();
        fixed.extra.insert("resizable".into(), json!(false));
        assert_eq!(dividers(&fixed, &geometry(201.0, 201.0)).len(), 1);
        assert_eq!(
            gaps(&fixed, &geometry(201.0, 201.0)),
            [d[0].rect, d[1].rect]
        );
    }

    #[test]
    fn a_divider_drag_shares_weight_and_keeps_px_and_the_minimum() {
        let root = three_tree();
        let g = geometry(201.0, 201.0);
        assert_eq!(
            drag_sizes(&root, "r", 0, 150.0, &g),
            Some(vec![
                ("a".into(), Size::Weight(1.5)),
                ("col".into(), Size::Weight(0.5)),
            ])
        );
        let sizes = drag_sizes(&root, "r", 0, 500.0, &g).unwrap();
        assert_eq!(sizes[1], ("col".into(), Size::Weight(2.0 * 24.0 / 200.0)));
        let mut px = three_tree();
        px.find_mut("col").unwrap().set_size(Some(Size::Px(100.0)));
        assert_eq!(
            drag_sizes(&px, "r", 0, 60.0, &g),
            Some(vec![("col".into(), Size::Px(140.0))])
        );
        let mut max = three_tree();
        max.find_mut("a")
            .unwrap()
            .extra
            .insert("max".into(), json!(80));
        let sizes = drag_sizes(&max, "r", 0, 150.0, &g).unwrap();
        assert_eq!(sizes[0], ("a".into(), Size::Weight(2.0 * 80.0 / 180.0)));
        assert_eq!(drag_sizes(&root, "r", 0, 20.0, &geometry(40.0, 40.0)), None);
        assert_eq!(drag_sizes(&root, "a", 0, 20.0, &g), None);
        assert_eq!(drag_sizes(&root, "r", 1, 20.0, &g), None);
    }

    #[test]
    fn a_divider_drag_measures_in_unzoomed_points() {
        let root = three_tree();
        let mut g = geometry(402.0, 402.0);
        g.zoom = 2.0;
        g.gap = 2.0;
        let sizes = drag_sizes(&root, "r", 0, 300.0, &g).unwrap();
        assert_eq!(sizes[0], ("a".into(), Size::Weight(1.5)));
    }

    fn celled() -> Geometry {
        Geometry {
            cell: (10.0, 20.0),
            ..geometry(204.0, 205.0)
        }
    }

    #[test]
    fn split_panes_are_whole_cells_and_the_right_and_top_panes_take_the_rest() {
        let root = three_tree();
        let layout = blocks(&root, &celled());
        assert_eq!(
            layout,
            [
                ("a".into(), Rect::new(0.0, 0.0, 100.0, 205.0)),
                ("b".into(), Rect::new(101.0, 0.0, 103.0, 104.0)),
                ("c".into(), Rect::new(101.0, 105.0, 103.0, 100.0)),
            ]
        );
        let d = dividers(&root, &celled());
        assert_eq!(d[0].rect, Rect::new(100.0, 0.0, 1.0, 205.0));
        assert_eq!(d[1].rect, Rect::new(101.0, 104.0, 103.0, 1.0));
    }

    #[test]
    fn snapping_never_adds_up_along_a_split() {
        let spans = snap(&[14.6; 5], &[], 1.0, 10.0, true);
        assert_eq!(spans[..4], [10.0, 20.0, 10.0, 20.0]);
        assert!((spans[4] - 13.0).abs() < 1e-4, "{spans:?}");
        let spans = snap(&[14.6; 5], &[], 1.0, 10.0, false);
        assert_eq!(spans[1..], [20.0, 10.0, 20.0, 10.0]);
        assert!((spans[0] - 13.0).abs() < 1e-4, "{spans:?}");
        assert_eq!(snap(&[14.6, 15.0], &[], 1.0, 0.0, true), [14.6, 15.0]);
        assert_eq!(snap(&[14.6], &[], 1.0, 10.0, true), [14.6]);
        assert_eq!(snap(&[4.0, 4.0], &[], 1.0, 10.0, true), [4.0, 4.0]);
        assert_eq!(snap(&[18.0, 3.0], &[], 1.0, 10.0, true), [10.0, 11.0]);
        assert_eq!(snap(&[34.0, 30.0], &[2, 0], 1.0, 10.0, true)[0], 32.0);
    }

    #[test]
    fn a_divider_drag_lands_on_a_cell_boundary() {
        let root = three_tree();
        let g = celled();
        let mut dragged = root.clone();
        for (id, size) in drag_sizes(&root, "r", 0, 143.0, &g).unwrap() {
            dragged.find_mut(&id).unwrap().set_size(Some(size));
        }
        let a = blocks(&dragged, &g)[0].1;
        assert_eq!(a.w, 140.0);
        let mut dragged = root.clone();
        for (id, size) in drag_sizes(&root, "col", 0, 147.0, &g).unwrap() {
            dragged.find_mut(&id).unwrap().set_size(Some(size));
        }
        let laid = blocks(&dragged, &g);
        assert_eq!(laid[2].1, Rect::new(101.0, 145.0, 103.0, 60.0));
        assert_eq!(laid[1].1.bottom(), 144.0);

        let column = Node::container("col", Axis::Column, vec![pane("a"), pane("b"), pane("x")]);
        let whole = |len: f32| ((len / 23.0).round() * 23.0 - len).abs() < 1e-3;
        for h in [805.0, 806.0, 810.0] {
            let g = Geometry {
                cell: (10.0, 23.0),
                ..geometry(400.0, h)
            };
            let mut dragged = column.clone();
            for (id, size) in drag_sizes(&column, "col", 0, 0.0, &g).unwrap() {
                dragged.find_mut(&id).unwrap().set_size(Some(size));
            }
            let laid = blocks(&dragged, &g);
            assert!(laid[0].1.h >= 23.0, "{laid:?}");
            assert!(whole(laid[1].1.h) && whole(laid[2].1.h), "{laid:?}");
        }
    }

    fn assert_whole(layout: &[(String, Rect)], g: &Geometry) {
        let whole = |len: f32, cell: f32| ((len / cell).round() * cell - len).abs() < 1e-3;
        for (id, r) in layout {
            let right_edge = (r.right() - g.area.right()).abs() < 1e-3;
            let top_edge = (r.y - g.area.y).abs() < 1e-3;
            assert!(
                right_edge || whole(r.w, g.cell.0),
                "{id} {r:?} in {layout:?}"
            );
            assert!(top_edge || whole(r.h, g.cell.1), "{id} {r:?} in {layout:?}");
        }
    }

    #[test]
    fn nested_splits_keep_their_panes_whole_cells() {
        let g = Geometry {
            cell: (10.0, 20.0),
            ..geometry(1203.0, 805.0)
        };
        let right_down_right = Node::container(
            "r",
            Axis::Row,
            vec![
                Node::container(
                    "col",
                    Axis::Column,
                    vec![
                        Node::container("inner", Axis::Row, vec![pane("a"), pane("b")]),
                        pane("c"),
                    ],
                ),
                pane("d"),
            ],
        );
        let layout = blocks(&right_down_right, &g);
        let rect = |id: &str| layout.iter().find(|(n, _)| n == id).unwrap().1;
        for id in ["a", "b"] {
            assert_eq!(rect(id).w % 10.0, 0.0, "{id} {:?}", rect(id));
        }
        assert_eq!(rect("c").w, rect("a").w + 1.0 + rect("b").w);
        let down_right_down = Node::container(
            "c",
            Axis::Column,
            vec![
                pane("x"),
                Node::container(
                    "row",
                    Axis::Row,
                    vec![
                        Node::container("inner", Axis::Column, vec![pane("a"), pane("b")]),
                        pane("y"),
                    ],
                ),
            ],
        );
        let layout = blocks(&down_right_down, &g);
        let rect = |id: &str| layout.iter().find(|(n, _)| n == id).unwrap().1;
        for id in ["a", "b"] {
            assert_eq!(rect(id).h % 20.0, 0.0, "{id} {:?}", rect(id));
        }
        assert_whole(
            &layout
                .into_iter()
                .filter(|(id, _)| id != "y")
                .collect::<Vec<_>>(),
            &g,
        );
        let mut dragged = right_down_right.clone();
        for (id, size) in drag_sizes(&right_down_right, "inner", 0, 263.0, &g).unwrap() {
            dragged.find_mut(&id).unwrap().set_size(Some(size));
        }
        let laid = blocks(&dragged, &g);
        let rect = |id: &str| laid.iter().find(|(n, _)| n == id).unwrap().1;
        assert_eq!(rect("a").w, 260.0);
        assert_eq!(rect("b").w % 10.0, 0.0, "{:?}", rect("b"));
        let mut dragged = right_down_right.clone();
        for (id, size) in drag_sizes(&right_down_right, "r", 0, 704.0, &g).unwrap() {
            dragged.find_mut(&id).unwrap().set_size(Some(size));
        }
        let laid = blocks(&dragged, &g);
        let rect = |id: &str| laid.iter().find(|(n, _)| n == id).unwrap().1;
        assert_eq!(rect("c").w, 701.0, "the column, as c spans it");
    }

    #[test]
    fn a_keyboard_resize_steps_whole_cells() {
        let g = celled();
        assert_eq!(resize_step(&g, Axis::Row), 50.0, "5 columns of 10");
        assert_eq!(resize_step(&g, Axis::Column), 40.0, "2 rows of 20");
        let wide = Geometry {
            cell: (30.0, 100.0),
            ..g
        };
        assert_eq!(resize_step(&wide, Axis::Row), 150.0);
        assert_eq!(resize_step(&wide, Axis::Column), 200.0);
        assert_eq!(resize_step(&geometry(10.0, 10.0), Axis::Row), RESIZE_STEP);
    }

    #[test]
    fn a_keyboard_resize_moves_the_nearest_divider_along_its_axis() {
        let root = three_tree();
        let at = |pane, d| resize_divider(&root, pane, d);
        assert_eq!(at("a", Direction::Right), Some(("r".into(), 0)));
        assert_eq!(at("a", Direction::Left), Some(("r".into(), 0)));
        assert_eq!(at("b", Direction::Left), Some(("r".into(), 0)));
        assert_eq!(at("b", Direction::Down), Some(("col".into(), 0)));
        assert_eq!(at("c", Direction::Down), Some(("col".into(), 0)));
        assert_eq!(
            at("a", Direction::Down),
            None,
            "a has nothing above or below"
        );
        assert_eq!(at("gone", Direction::Down), None);
    }

    #[test]
    fn drops_beside_in_the_outer_quarter_and_swap_in_the_middle() {
        let r = Rect::new(100.0, 200.0, 800.0, 400.0);
        for (x, y, edge) in [
            (500.0, 400.0, Some(Edge::Center)),
            (110.0, 400.0, Some(Edge::Left)),
            (890.0, 400.0, Some(Edge::Right)),
            (500.0, 210.0, Some(Edge::Top)),
            (500.0, 590.0, Some(Edge::Bottom)),
            (99.0, 400.0, None),
        ] {
            assert_eq!(drop_zone(r, x, y), edge, "{x}, {y}");
        }
        assert_eq!(
            drop_rect(r, Edge::Right),
            Rect::new(500.0, 200.0, 400.0, 400.0)
        );
        assert_eq!(
            drop_rect(r, Edge::Top),
            Rect::new(100.0, 200.0, 800.0, 200.0)
        );
        assert_eq!(drop_rect(r, Edge::Center), r);
    }

    #[test]
    fn remember_keeps_each_pane_once_most_recent_last() {
        let mut h = Vec::new();
        for id in ["a", "b", "a", "a", "c"] {
            remember(&mut h, id);
        }
        assert_eq!(h, ["b", "a", "c"]);
        for i in 0..100 {
            remember(&mut h, &format!("p{i}"));
        }
        assert_eq!(h.len(), 64);
        assert_eq!(h.last().map(String::as_str), Some("p99"));
    }
}
