//! A line occupies its lane from a child to a visible parent. Store the
//! intervening rows once, excluding both endpoints (drawn as curves).
use std::{fmt, sync::Arc};

use super::{Edge, GraphRow};

#[derive(Clone)]
struct Span {
    start: usize,
    end: usize,
    color: usize,
    bridge: bool,
}

#[derive(Default)]
pub(super) struct Tracks(Vec<Vec<Span>>);

impl Tracks {
    // Retain just the visible prefix of each lane. Spans may be coalesced
    // across nodes, so a span crossing the cut can extend *past* the next
    // arrival. Restore only up to that arrival via resume().
    pub(super) fn prefix(rows: &[GraphRow]) -> Self {
        let Some(old) = rows.iter().find_map(|row| row.through.tracks.as_ref()) else {
            return Self::default();
        };
        let cut = rows.len();
        let mut lanes = Vec::new();
        for (lane, spans) in old.0.iter().enumerate() {
            let n = spans.partition_point(|span| span.start < cut);
            if n == 0 {
                continue;
            }
            let mut prefix = spans[..n].to_vec();
            prefix[n - 1].end = prefix[n - 1].end.min(cut);
            lanes.resize_with(lane, Vec::new);
            lanes.push(prefix);
        }
        Self(lanes)
    }

    pub(super) fn resume(&mut self, start: usize, parent: usize, edge: Edge) {
        self.extend(start, parent, Some(start), edge);
    }

    pub(super) fn add(&mut self, child: usize, parent: usize, node: usize, edge: Edge) {
        // Join consecutive segments only along the node's own lane.
        // That lane is always skipped by Through on the intervening node.
        self.extend(child + 1, parent, (node == edge.0).then_some(child), edge);
    }

    fn extend(
        &mut self,
        start: usize,
        parent: usize,
        join: Option<usize>,
        (lane, color, bridge): Edge,
    ) {
        if let Some(join) = join
            && let Some(last) = self.0.get_mut(lane).and_then(|spans| spans.last_mut())
            && last.end == join
            && last.color == color
            && last.bridge == bridge
        {
            last.end = parent;
            return;
        }
        if start == parent {
            return;
        }
        if self.0.len() <= lane {
            self.0.resize_with(lane + 1, Vec::new);
        }
        debug_assert!(self.0[lane].last().is_none_or(|line| line.end <= start));
        self.0[lane].push(Span {
            start,
            end: parent,
            color,
            bridge,
        });
    }
}

#[derive(Clone)]
pub(super) struct Through {
    row: usize,
    node: usize,
    width: usize,
    tracks: Option<Arc<Tracks>>,
}

impl Through {
    pub(super) fn new(row: usize, node: usize, width: usize) -> Self {
        Self {
            row,
            node,
            width,
            tracks: None,
        }
    }

    pub(super) fn detached(&self) -> Self {
        Self::new(self.row, self.node, self.width)
    }

    pub(super) fn connect(&mut self, tracks: &Arc<Tracks>) {
        if self.width != 0 && !tracks.0.is_empty() {
            self.tracks = Some(tracks.clone());
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = Edge> {
        self.matching(|_| true)
    }

    pub(super) fn matching(&self, test: impl Fn(usize) -> bool) -> impl Iterator<Item = Edge> {
        let row = self.row;
        let lanes = self
            .tracks
            .as_ref()
            .map_or(&[][..], |tracks| tracks.0.as_slice());
        lanes
            .iter()
            .take(self.width)
            .enumerate()
            .filter_map(move |(lane, spans)| {
                if lane == self.node || !test(lane) {
                    return None;
                }
                let span = match spans.as_slice() {
                    [] => return None,
                    [one] => one,
                    many => many.get(many.partition_point(|s| s.end <= row))?,
                };
                (span.start <= row && row < span.end).then_some((lane, span.color, span.bridge))
            })
    }

    #[cfg(test)]
    pub(super) fn weak_tracks(&self) -> Option<std::sync::Weak<Tracks>> {
        self.tracks.as_ref().map(Arc::downgrade)
    }

    #[cfg(test)]
    pub(super) fn shared_bytes(&self) -> Option<usize> {
        self.tracks.as_ref().map(|tracks| {
            size_of::<Tracks>()
                + 2 * size_of::<usize>()
                + tracks.0.capacity() * size_of::<Vec<Span>>()
                + tracks
                    .0
                    .iter()
                    .map(|lane| lane.capacity() * size_of::<Span>())
                    .sum::<usize>()
        })
    }
}

// Preserve per-row equality and diagnostics. The backing tracks may also
// describe unrelated rows that differ after loading another page.
impl PartialEq for Through {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl Eq for Through {}

impl fmt::Debug for Through {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}
