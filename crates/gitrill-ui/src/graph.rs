//! Commit topology for a virtualized, newest-first history. Each visible edge
//! owns its lane until the parent row, including edges sharing a parent.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cpui::{Color, Painter, Path, Rect, StrokeStyle};
use gitrill_model::{Commit, CommitRows, RefKind};

use crate::theme::graph_color;

mod spans;
use spans::{Through, Tracks};

// (column at the row boundary, line identifier, skips hidden commits)
type Edge = (usize, usize, bool);

const STEP: f32 = 19.0;
const LEFT: f32 = 30.0;
const RIGHT: f32 = 12.0;
const STROKE: f32 = 2.2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub lane: usize,
    pub color: usize,
    pub lane_count: usize,
    widest: usize,
    pub head: bool,
    pub merge: bool,
    incoming: Edges,
    outgoing: Edges,
    through: Through,
}

impl GraphRow {
    pub fn edge_count(&self) -> usize {
        self.outgoing.len()
    }

    pub fn has_bridge(&self) -> bool {
        self.outgoing
            .iter()
            .chain(self.incoming.iter())
            .copied()
            .chain(self.through.iter())
            .any(|e| e.2)
    }

    pub fn line_at(&self, x: f32, y: f32, limit: f32, height: f32) -> Option<usize> {
        let pitch = self.pitch(limit);
        let mid = height * 0.5;
        let edges = if y < mid {
            &self.incoming
        } else {
            &self.outgoing
        };
        let center = LEFT + pitch * self.lane as f32;
        if (x - center).abs() < 7. && (y - mid).abs() < 7. {
            return Some(self.color);
        }
        edges
            .iter()
            .copied()
            .chain(
                self.through
                    .matching(|col| (LEFT + pitch * col as f32 - x).abs() < 7.),
            )
            .map(|(col, id, _)| ((LEFT + pitch * col as f32 - x).abs(), id))
            .filter(|(dx, _)| *dx < 7.)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    pub fn width(&self) -> f32 {
        self.width_with_limit(f32::INFINITY)
    }

    fn pitch(&self, limit: f32) -> f32 {
        ((limit - LEFT - RIGHT) / self.widest.saturating_sub(1).max(1) as f32).clamp(0.0, STEP)
    }

    pub fn width_with_limit(&self, limit: f32) -> f32 {
        LEFT + RIGHT + self.pitch(limit) * self.lane_count.saturating_sub(1) as f32
    }
}

// A reused row should not copy two heap allocations for a linear commit.
// Keep the common zero- and one-edge cases inline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Edges {
    #[default]
    Empty,
    One(Edge),
    Many(Vec<Edge>),
}

impl Edges {
    fn push(&mut self, edge: Edge) {
        match self {
            Self::Empty => *self = Self::One(edge),
            Self::One(first) => *self = Self::Many(vec![*first, edge]),
            Self::Many(many) => many.push(edge),
        }
    }

    #[cfg(test)]
    fn heap_slots(&self) -> usize {
        match self {
            Self::Many(many) => many.capacity(),
            _ => 0,
        }
    }
}

impl std::ops::Deref for Edges {
    type Target = [Edge];

    fn deref(&self) -> &[Edge] {
        match self {
            Self::Empty => &[],
            Self::One(edge) => std::slice::from_ref(edge),
            Self::Many(many) => many,
        }
    }
}

fn vacant(lanes: &[bool], start: usize) -> usize {
    (start..lanes.len())
        .find(|&i| !lanes[i])
        .unwrap_or(lanes.len().max(start))
}

pub fn layout(commits: &[Commit]) -> Vec<GraphRow> {
    layout_visible(commits, &HashMap::new(), &[])
}

pub fn layout_visible(
    commits: &[Commit],
    bridges: &HashMap<String, Vec<String>>,
    previous: &[GraphRow],
) -> Vec<GraphRow> {
    layout_visible_until_cancelled(commits, bridges, previous, || false).unwrap_or_default()
}

/// Stop a superseded history layout without publishing an incomplete graph.
pub fn layout_visible_until_cancelled(
    commits: &[Commit],
    bridges: &HashMap<String, Vec<String>>,
    previous: &[GraphRow],
    cancelled: impl Fn() -> bool,
) -> Option<Vec<GraphRow>> {
    layout_rows(
        commits.len(),
        commits.iter(),
        bridges,
        previous,
        0,
        cancelled,
    )
}

pub fn layout_history(commits: &CommitRows) -> Vec<GraphRow> {
    layout_history_until_cancelled(commits, &HashMap::new(), &[], || false).unwrap_or_default()
}

pub fn layout_history_until_cancelled(
    commits: &CommitRows,
    bridges: &HashMap<String, Vec<String>>,
    previous: &[GraphRow],
    cancelled: impl Fn() -> bool,
) -> Option<Vec<GraphRow>> {
    layout_rows(
        commits.len(),
        commits.iter(),
        bridges,
        previous,
        0,
        cancelled,
    )
}

/// Append an unfiltered page whose commits strictly extend the old history.
/// The caller must have verified that the old rows are an unchanged prefix,
/// IDs are unique, and the previous layout has no projected edges.
pub fn append_history_until_cancelled(
    commits: &CommitRows,
    previous: &[GraphRow],
    cancelled: impl Fn() -> bool,
) -> Option<Vec<GraphRow>> {
    let start = append_start(commits, previous, &cancelled)?;
    layout_rows(
        commits.len(),
        commits.iter(),
        &HashMap::new(),
        previous,
        start,
        cancelled,
    )
}

// A newly visible parent can change the child's outgoing order, the
// assignment of every later lane, and the incoming edges at much older rows.
fn append_start(
    commits: &CommitRows,
    previous: &[GraphRow],
    cancelled: &impl Fn() -> bool,
) -> Option<usize> {
    let old = previous.len();
    if old == 0 || old >= commits.len() {
        return Some(0);
    }
    let mut added = HashSet::with_capacity(commits.len() - old);
    for (i, commit) in commits.iter().rev().take(commits.len() - old).enumerate() {
        if i % 256 == 0 && cancelled() {
            return None;
        }
        added.insert(commit.sha.as_str());
    }
    for (i, (commit, row)) in commits.iter().zip(previous).enumerate() {
        if i % 256 == 0 && cancelled() {
            return None;
        }
        if commit.parents.len() != row.edge_count()
            && commit.parents.iter().any(|p| added.contains(p.as_str()))
        {
            return Some(i);
        }
    }
    Some(old)
}

#[derive(Default)]
struct Boundary {
    start: usize,
    edges: Vec<(usize, Edge)>,
}

// Immediately below the last reusable node, each occupied lane has exactly
// one pending target. Its first arrival in the old suffix identifies that
// row even if the lane and color are later reused. Rebuild on any mismatch.
fn crossing_edges(
    previous: &[GraphRow],
    start: usize,
    cancelled: &impl Fn() -> bool,
) -> Option<Boundary> {
    if start == 0 {
        return Some(Boundary::default());
    }
    let boundary = &previous[start - 1];
    let mut pending = vec![None; boundary.lane_count];
    let mut count = 0;
    for edge in boundary
        .through
        .iter()
        .chain(boundary.outgoing.iter().copied())
    {
        if edge.0 >= pending.len() || pending[edge.0].replace(edge).is_some() {
            return Some(Boundary::default());
        }
        count += 1;
    }
    let mut crossing = Vec::with_capacity(count);
    for (index, row) in previous.iter().enumerate().skip(start) {
        if crossing.len() == count {
            break;
        }
        if index % 256 == 0 && cancelled() {
            return None;
        }
        for &edge in row.incoming.iter() {
            if let Some(expected) = pending.get_mut(edge.0).and_then(Option::take) {
                if edge != expected {
                    return Some(Boundary::default());
                }
                crossing.push((index, edge));
            }
        }
    }
    if crossing.len() != count {
        return Some(Boundary::default());
    }
    Some(Boundary {
        start,
        edges: crossing,
    })
}

fn layout_rows<'a>(
    count: usize,
    commits: impl Iterator<Item = &'a Commit> + Clone,
    bridges: &HashMap<String, Vec<String>>,
    previous: &[GraphRow],
    mut start: usize,
    cancelled: impl Fn() -> bool,
) -> Option<Vec<GraphRow>> {
    if cancelled() {
        return None;
    }
    let is_head = |c: &Commit| {
        c.refs
            .iter()
            .any(|r| matches!(r.kind, RefKind::CurrentBranch | RefKind::Head))
    };
    // A checkout first appearing in the new page reserves column zero
    // from the very top, so none of the earlier lanes are reusable.
    let checkout = commits.clone().position(is_head);
    if checkout.is_some_and(|row| row >= previous.len()) {
        start = 0;
    }
    let Boundary { start, edges } = crossing_edges(previous, start, &cancelled)?;
    let mut reserve = usize::from(checkout.is_some_and(|row| row >= start));
    let suffix = commits.enumerate().skip(start);
    let mut visible = HashMap::with_capacity(count - start);
    for (i, commit) in suffix.clone() {
        if i % 256 == 0 && cancelled() {
            return None;
        }
        visible.entry(commit.sha.as_str()).or_insert(i);
    }
    // Deliver each incoming edge only at its target. All row coordinates
    // remain global except slots in this temporary suffix array.
    let mut incoming_at = vec![Edges::default(); count - start];
    let mut tracks = Tracks::prefix(&previous[..start]);
    let mut lanes = Vec::new();
    for (target, edge) in edges {
        if edge.0 >= lanes.len() {
            lanes.resize(edge.0 + 1, false);
        }
        lanes[edge.0] = true;
        incoming_at[target - start].push(edge);
        tracks.resume(start, target, edge);
    }
    let mut next = previous
        .iter()
        .flat_map(|r| std::iter::once(r.color).chain(r.outgoing.iter().map(|e| e.1)))
        .max()
        .map_or(reserve, |id| id + 1);
    let mut allocate = || {
        let id = next;
        next += 1;
        id
    };
    // Repeated appends alternate two live graphs. Group their capacities so
    // a freed row buffer is large enough for a later page of the same size class.
    let capacity = if start == 0 || count <= 4096 {
        count
    } else if count <= 8192 {
        8192
    } else {
        count.next_multiple_of(16_384)
    };
    let mut result = Vec::with_capacity(capacity);
    for (index, old) in previous[..start].iter().enumerate() {
        if index % 256 == 0 && cancelled() {
            return None;
        }
        // Only positions survive. One shared tracks table will back both
        // old and new rows, and its widest lane count can change.
        result.push(GraphRow {
            through: old.through.detached(),
            incoming: old.incoming.clone(),
            outgoing: old.outgoing.clone(),
            ..*old
        });
    }
    for (index, commit) in suffix {
        if cancelled() {
            return None;
        }
        let mut incoming = std::mem::take(&mut incoming_at[index - start]);
        // The leftmost arriving lane owns the node, even if its child was
        // visited after a child targeting a lane to its right.
        if let Edges::Many(many) = &mut incoming {
            many.sort_unstable_by_key(|edge| edge.0);
        }
        for &(lane, _, _) in incoming.iter() {
            lanes[lane] = false;
        }
        let head = checkout == Some(index);
        let old = previous.get(result.len());
        let (lane, color) = if head {
            reserve = 0;
            (0, 0)
        } else {
            incoming
                .first()
                .map(|&(lane, id, _)| (lane, id))
                .unwrap_or_else(|| {
                    (
                        vacant(&lanes, reserve),
                        old.map_or_else(&mut allocate, |r| r.color),
                    )
                })
        };
        let color = old.map_or(color, |r| r.color);
        let through = Through::new(index, lane, lanes.len());
        let mut outgoing = Edges::default();
        let extra = bridges
            .get(&commit.sha)
            .into_iter()
            .flatten()
            .filter(|sha| !commit.parents.contains(sha));
        for parent in commit.parents.iter().chain(extra) {
            // Search results, shallow clones and truncated logs can omit parents.
            // Never draw an endless line for an absent target.
            let Some(parent_row) = visible
                .get(parent.as_str())
                .copied()
                .filter(|&row| row > index)
            else {
                continue;
            };
            let i = outgoing.len();
            let column = if i == 0 {
                lane
            } else {
                vacant(&lanes, lane + 1)
            };
            let id = if i == 0 {
                color
            } else {
                old.and_then(|r| r.outgoing.get(i))
                    .map_or_else(&mut allocate, |e| e.1)
            };
            if column >= lanes.len() {
                lanes.resize(column + 1, false);
            }
            let hidden = !commit.parents.contains(parent);
            lanes[column] = true;
            let edge = (column, id, hidden);
            incoming_at[parent_row - start].push(edge);
            outgoing.push(edge);
            tracks.add(index, parent_row, lane, edge);
        }
        let lane_count = lanes.len().max(lane + 1);
        result.push(GraphRow {
            lane,
            color,
            lane_count,
            widest: lane_count,
            head,
            merge: commit.parents.len() > 1,
            incoming,
            outgoing,
            through,
        });
        while lanes.last() == Some(&false) {
            lanes.pop();
        }
    }
    // A shared pitch keeps adjacent rows connected when wide histories are compressed.
    let widest = result.iter().map(|row| row.lane_count).max().unwrap_or(1);
    let tracks = Arc::new(tracks);
    for (index, row) in result.iter_mut().enumerate() {
        if index % 256 == 0 && cancelled() {
            return None;
        }
        row.widest = widest;
        row.through.connect(&tracks);
    }
    Some(result)
}

pub fn paint_row(p: &mut Painter<'_>, row: &GraphRow, height: f32, dark: bool) {
    let bg = p.theme().surface;
    paint_on(p, row, height, dark, bg, p.size().0);
}

pub fn paint_on(
    p: &mut Painter<'_>,
    row: &GraphRow,
    height: f32,
    dark: bool,
    bg: Color,
    limit: f32,
) {
    paint_traced(p, row, height, dark, bg, limit, None)
}

pub fn paint_traced(
    p: &mut Painter<'_>,
    row: &GraphRow,
    height: f32,
    dark: bool,
    bg: Color,
    limit: f32,
    trace: Option<usize>,
) {
    let mid = height * 0.5;
    let step = row.pitch(limit);
    let x = |i: usize| LEFT + step * i as f32;
    let center = x(row.lane);
    let tint = |id| {
        if trace.is_some_and(|t| t != id) {
            graph_color(id, dark).mix(bg, 0.65)
        } else {
            graph_color(id, dark)
        }
    };
    let stroke = |id| {
        if trace == Some(id) {
            STROKE + 1.4
        } else {
            STROKE
        }
    };
    for (lane, id, hidden) in row.through.iter() {
        if hidden {
            for k in 0..5 {
                let y = k as f32 * height / 5.;
                p.line(
                    (x(lane), y),
                    (x(lane), y + height / 10.),
                    stroke(id),
                    tint(id),
                );
            }
        } else {
            p.line((x(lane), 0.), (x(lane), height), stroke(id), tint(id));
        }
    }
    for (edges, edge_y) in [(&row.incoming, 0.), (&row.outgoing, height)] {
        for &(lane, id, hidden) in edges.iter() {
            let color = tint(id);
            if hidden {
                let point = |t: f32| {
                    (
                        center + (x(lane) - center) * (1. - (1. - t).powi(3)),
                        mid + (edge_y - mid) * t.powi(3),
                    )
                };
                for (a, b) in [(0., 0.35), (0.45, 0.65), (0.78, 0.88), (0.94, 1.)] {
                    p.line(point(a), point(b), stroke(id), color);
                }
            } else if lane == row.lane {
                p.line((center, mid), (center, edge_y), stroke(id), color);
            } else {
                let mut path = Path::new();
                path.move_to(center, mid)
                    .cubic_to(x(lane), mid, x(lane), mid, x(lane), edge_y);
                p.stroke_path(&path, StrokeStyle::new(stroke(id)), color);
            }
        }
    }
    let color = tint(row.color);
    let mut circle =
        |r: f32, fill| p.rounded(Rect::new(center - r, mid - r, 2.0 * r, 2.0 * r), r, fill);
    if row.head {
        circle(5.6, color);
        circle(3.7, bg);
        circle(2.0, color);
    } else if row.merge {
        circle(4.7, color);
        circle(2.7, bg);
    } else {
        circle(4.6, color);
        circle(2.6, bg);
    }
}

#[cfg(test)]
mod tests;
