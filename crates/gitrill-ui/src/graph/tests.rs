use super::*;
use gitrill_model::CommitRef;
fn commit(sha: &str, parents: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        parents: parents.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn linear_history_stays_in_one_lane() {
    let rows = layout(&[commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])]);
    assert!(
        rows.iter()
            .all(|r| r.lane == 0 && r.color == 0 && r.width() == LEFT + RIGHT)
    );
    assert_eq!(rows[0].outgoing, rows[1].incoming);
    assert!(rows[2].outgoing.is_empty());
}

#[test]
fn merge_preserves_each_line_until_the_common_parent() {
    let rows = layout(&[
        commit("m", &["a", "b"]),
        commit("a", &["r"]),
        commit("b", &["r"]),
        commit("r", &[]),
    ]);
    assert_eq!(&rows[0].outgoing[..], &[(0, 0, false), (1, 1, false)]);
    assert_eq!(rows[1].through.iter().collect::<Vec<_>>(), [(1, 1, false)]);
    assert_eq!(&rows[2].outgoing[..], &[(1, 1, false)]);
    assert_eq!(&rows[3].incoming[..], &[(0, 0, false), (1, 1, false)]);
    assert_eq!(rows[3].lane, 0);
}

#[test]
fn octopus_and_reuse() {
    let rows = layout(&[
        commit("m", &["a", "b", "c"]),
        commit("a", &["r"]),
        commit("b", &["r"]),
        commit("c", &["r"]),
        commit("r", &["z"]),
        commit("y", &["z"]),
        commit("z", &[]),
    ]);
    assert_eq!(
        &rows[0].outgoing[..],
        &[(0, 0, false), (1, 1, false), (2, 2, false)]
    );
    assert_eq!(rows[4].incoming, rows[0].outgoing);
    assert_eq!(rows[5].lane, 1);
    assert_eq!(rows[5].color, 3);
}

#[test]
fn newer_branch_does_not_displace_head() {
    let mut head = commit("h", &["r"]);
    head.refs.push(CommitRef {
        kind: RefKind::CurrentBranch,
        name: "main".into(),
    });
    let rows = layout(&[commit("b", &["h"]), head, commit("r", &[])]);
    assert_eq!(rows[0].lane, 1);
    assert!(rows[1].head);
    assert_eq!(rows[1].lane, 0);
    assert_eq!(&rows[1].incoming[..], &[(1, 1, false)]);
    assert_eq!(&rows[2].incoming[..], &[(0, 0, false)]);
}

#[test]
fn compressed_graph_preserves_pitch_between_rows() {
    let rows = layout(&[
        commit("a", &["x", "y", "z"]),
        commit("y", &[]),
        commit("z", &[]),
        commit("x", &[]),
    ]);
    assert_eq!(rows[0].width_with_limit(64.0), 64.0);
    assert_eq!(rows[0].pitch(64.0), rows[3].pitch(64.0));
}

#[test]
fn cancelled_layout_never_publishes_a_partial_graph() {
    let rows = [commit("a", &["b"]), commit("b", &["c"]), commit("c", &[])];
    let checks = std::cell::Cell::new(0);
    let graph = layout_visible_until_cancelled(&rows, &HashMap::new(), &[], || {
        checks.set(checks.get() + 1);
        checks.get() == 3
    });
    assert!(graph.is_none());
    assert_eq!(checks.get(), 3);
}

#[test]
fn projected_edges_are_distinct_and_paging_preserves_color() {
    let commits = [
        commit("m", &["hidden", "r"]),
        commit("b", &["r"]),
        commit("r", &["end"]),
        commit("end", &[]),
    ];
    let first = layout(&commits[..2]);
    let links = HashMap::from([("m".into(), vec!["b".into(), "r".into()])]);
    let rows = layout_visible(&commits, &links, &first);
    assert!(rows[0].has_bridge());
    assert_eq!(rows[0].edge_count(), 2);
    assert!(!rows[3].has_bridge());
    assert_eq!(
        rows[1].line_at(
            LEFT + rows[1].lane as f32 * rows[1].pitch(120.),
            17.,
            120.,
            34.
        ),
        Some(rows[1].color)
    );
    assert_eq!(rows[0].color, first[0].color);
    assert_eq!(rows[1].color, first[1].color);
}

#[test]
fn filtered_out_parents_do_not_leave_phantom_lanes() {
    let rows = layout(&[commit("a", &["missing"]), commit("b", &["other"])]);
    assert!(
        rows.iter()
            .all(|r| r.lane_count == 1 && r.edge_count() == 0)
    );
}

#[test]
fn through_segments_follow_lane_reuse_and_bridge_style() {
    // Lane 0 chains a solid line, two hidden sections with a node in
    // between, then a gap and a fresh independent solid line.
    let cs = [
        commit("top", &["first"]),
        commit("p1", &[]),
        commit("first", &["filtered1"]),
        commit("p2", &[]),
        commit("middle", &["filtered2"]),
        commit("p3", &[]),
        commit("end", &[]),
        commit("gap", &[]),
        commit("next", &["root"]),
        commit("p4", &[]),
        commit("root", &[]),
    ];
    let links = HashMap::from([
        ("first".into(), vec!["middle".into()]),
        ("middle".into(), vec!["end".into()]),
    ]);
    let rows = layout_visible(&cs, &links, &[]);
    for i in [0, 2, 4, 6, 7, 8, 10] {
        assert!(rows[i].through.iter().next().is_none());
    }
    for (i, from, hidden) in [(1, 0, false), (3, 2, true), (5, 4, true), (9, 8, false)] {
        let id = rows[from].color;
        assert_eq!(
            rows[i].through.iter().collect::<Vec<_>>(),
            [(0, id, hidden)]
        );
        assert_eq!(rows[i].line_at(LEFT, 0., 150., 34.), Some(id));
        assert_eq!(rows[i].has_bridge(), hidden);
    }
    assert_ne!(rows[0].color, rows[8].color);
    assert_eq!(rows[7].line_at(LEFT, 0., 150., 34.), None);
}

#[test]
fn wide_paging_preserves_traces_and_reduces_storage() {
    let commits = parallel_history(2048, 64);
    let first = layout(&commits[..1024]);
    let rows = layout_visible(&commits, &HashMap::new(), &first);
    assert_eq!(rows[..960], first[..960]);
    for i in 960..1024 {
        assert_eq!(first[i].color, rows[i].color);
        assert_eq!(first[i].edge_count(), 0);
        assert_eq!(rows[i].outgoing, rows[i + 64].incoming);
    }
    // The same logical line spans 31 edges with a node every 64 rows.
    // No through segment is drawn over its node.
    let mut count = 0;
    for (index, row) in rows.iter().enumerate() {
        for (lane, id, hidden) in row.through.iter() {
            assert_ne!(lane, row.lane);
            assert_eq!(rows[lane].color, id);
            assert!(!hidden);
            assert!(index > lane && index < commits.len() - 64 + lane);
            count += 1;
        }
    }
    assert_eq!(count, (commits.len() - 64) * 63);
    assert!(graph_bytes(&rows) < count * size_of::<Edge>() / 4);
}

#[test]
fn older_child_can_deliver_the_leftmost_lane_at_a_merge() {
    let rows = layout(&[
        commit("first", &["fork"]),
        commit("other", &["root"]),
        commit("fork", &["root"]),
        commit("root", &[]),
    ]);
    assert_eq!(&rows[3].incoming[..], &[(0, 0, false), (1, 1, false)]);
    assert_eq!((rows[3].lane, rows[3].color), (0, 0));
    // When all lanes share the same x, the incoming curve wins over the
    // through line, as it did before compressing the through segments.
    assert_eq!(rows[2].line_at(LEFT, 0., 42., 34.), Some(0));
}

fn parallel_history(count: usize, width: usize) -> Vec<Commit> {
    (0..count)
        .map(|n| Commit {
            sha: format!("{n:040x}"),
            parents: (n + width < count)
                .then(|| format!("{:040x}", n + width))
                .into_iter()
                .collect(),
            ..Default::default()
        })
        .collect()
}

fn graph_bytes(rows: &[GraphRow]) -> usize {
    std::mem::size_of_val(rows)
        + rows
            .iter()
            .map(|r| (r.incoming.heap_slots() + r.outgoing.heap_slots()) * size_of::<Edge>())
            .sum::<usize>()
        + rows
            .iter()
            .find_map(|row| row.through.shared_bytes())
            .unwrap_or_default()
}

#[test]
#[ignore = "isolated 10000-row, 128-lane graph and hover probe"]
fn wide_history_cost() {
    use std::{hint::black_box, time::Instant};
    let commits = parallel_history(10000, 128);
    let initial = Instant::now();
    let mut previous = layout(&commits);
    let first = initial.elapsed();
    let mut builds = Vec::new();
    let mut drops = Vec::new();
    let mut hover = Vec::new();
    let mut render = Vec::new();
    for _ in 0..11 {
        let start = Instant::now();
        let rows = layout_visible(&commits, &HashMap::new(), &previous);
        builds.push(start.elapsed());
        let start = Instant::now();
        for i in 0..1000 {
            black_box(rows[i + 300].line_at(black_box(65.), 0., 256., 34.));
        }
        hover.push(start.elapsed() / 1000);
        let start = Instant::now();
        for i in 0..100 {
            for row in &rows[300 + i..330 + i] {
                for edge in row.through.iter() {
                    black_box(edge);
                }
            }
        }
        render.push(start.elapsed() / 100);
        let start = Instant::now();
        previous = rows;
        drops.push(start.elapsed());
    }
    builds.sort();
    drops.sort();
    hover.sort();
    render.sort();
    let bytes = graph_bytes(&previous);
    println!(
        "10k/128 first={first:?} retained={bytes} build p50/p95={:?}/{:?} drop={:?}/{:?} 1 hover={:?}/{:?} 30 rows through={:?}/{:?}",
        builds[5], builds[10], drops[5], drops[10], hover[5], hover[10], render[5], render[10]
    );
}

#[test]
fn a_later_head_decoration_cannot_replace_an_occupied_lane() {
    // HEAD can move between reads of two pages. Preserve the original
    // checkout lane until a fresh, consistent snapshot is available.
    let mut commits = [
        commit("first", &["old-base"]),
        commit("second", &["new-base"]),
        commit("new-base", &[]),
        commit("old-base", &[]),
    ];
    for c in &mut commits[..2] {
        c.refs.push(CommitRef {
            kind: RefKind::CurrentBranch,
            name: "main".into(),
        });
    }
    let old = layout(&commits[..1]);
    let rows = layout_visible(&commits, &HashMap::new(), &old);
    assert!(rows[0].head);
    assert!(!rows[1].head);
    assert_eq!(rows[0].outgoing, rows[3].incoming);
    assert_eq!(rows[1].outgoing, rows[2].incoming);
    assert_eq!(rows[1].lane, 1);
    assert_eq!(
        rows[1].through.iter().collect::<Vec<_>>(),
        &rows[0].outgoing[..]
    );
}

fn check_append(commits: &CommitRows, previous: &[GraphRow]) -> Vec<GraphRow> {
    let rows = append_history_until_cancelled(commits, previous, || false).unwrap();
    // The full layout receives the same previous colors as the append.
    let full =
        layout_history_until_cancelled(commits, &HashMap::new(), previous, || false).unwrap();
    assert_eq!(rows.len(), commits.len());
    for (i, (row, expected)) in rows.iter().zip(&full).enumerate() {
        assert_eq!(row, expected, "different layout at row {i}");
        for limit in [42., 90., 512.] {
            assert_eq!(
                row.width_with_limit(limit),
                expected.width_with_limit(limit)
            );
            for (x, y) in [(LEFT, 0.), (LEFT + 6., 17.), (LEFT + STEP, 33.)] {
                assert_eq!(
                    row.line_at(x, y, limit, 34.),
                    expected.line_at(x, y, limit, 34.)
                );
            }
        }
    }
    rows
}

#[test]
fn append_starts_at_first_revealed_parent_and_rescales_earlier_rows() {
    let mut commits: CommitRows = vec![
        commit("top", &["fixed"]),
        commit("truncated", &["still-missing"]),
        commit("merge", &["later", "fixed", "extra", "other"]),
        commit("fixed", &["root"]),
        commit("root", &[]),
    ]
    .into();
    let old = layout_history(&commits);
    commits.push_page(vec![
        commit("later", &[]),
        commit("extra", &[]),
        commit("other", &[]),
    ]);
    assert_eq!(append_start(&commits, &old, &|| false), Some(2));
    let rows = check_append(&commits, &old);
    assert!(rows[0].pitch(90.) < old[0].pitch(90.));
    assert_eq!(rows[2].edge_count(), 4);
    assert_eq!(rows[2].color, old[2].color);
    assert_eq!(rows[2].outgoing[0], rows[5].incoming[0]);
}

#[test]
fn first_checkout_in_a_later_page_reserves_lane_zero_from_the_top() {
    let mut commits: CommitRows = vec![
        commit("a", &["b"]),
        commit("b", &["old"]),
        commit("old", &["base"]),
    ]
    .into();
    let old = layout_history(&commits);
    let mut head = commit("checkout", &["base"]);
    head.refs.push(CommitRef {
        name: "main".into(),
        kind: RefKind::CurrentBranch,
    });
    commits.push_page(vec![head, commit("base", &[])]);
    let appended = check_append(&commits, &old);
    assert_eq!(old[0].lane, 0);
    assert_eq!(appended[0].lane, 1);
    assert!(appended[3].head);
}

#[test]
fn repeated_appends_match_full_layout_across_varied_histories() {
    for seed in 0..24 {
        let mut commits = CommitRows::default();
        let mut graph = Vec::new();
        for end in [17, 43, 59, 90, 137, 160, 193] {
            let mut page = Vec::new();
            for i in commits.len()..end {
                let n = i * 31 + seed * 17;
                let mut row = commit(&i.to_string(), &[]);
                if !n.is_multiple_of(19) {
                    row.parents.push((i + 1 + n % 7).to_string());
                }
                if n.is_multiple_of(5) {
                    row.parents.push((i + 9 + n % 67).to_string());
                }
                if n.is_multiple_of(23) {
                    row.parents.push((i + 77 + n % 109).to_string());
                }
                if i == seed * 47 % 233 || (seed == 0 && i == 131) {
                    row.refs.push(CommitRef {
                        kind: RefKind::Head,
                        name: "HEAD".into(),
                    });
                }
                page.push(row);
            }
            commits.push_page(page);
            graph = check_append(&commits, &graph);
        }
    }
}

#[test]
fn crossing_lanes_continue_through_a_cut_without_retaining_the_old_table() {
    let mut first = parallel_history(640, 64);
    let tail = first.split_off(320);
    let mut commits = CommitRows::from(first);
    let old = layout_history(&commits);
    let backing = old.iter().find_map(|r| r.through.weak_tracks()).unwrap();
    commits.push_page(tail);
    let start = append_start(&commits, &old, &|| false).unwrap();
    assert_eq!(start, 256);
    let boundary = crossing_edges(&old, start, &|| false).unwrap();
    assert_eq!(boundary.edges.len(), 64);
    assert!(crossing_edges(&old, start, &|| true).is_none());
    let rows = check_append(&commits, &old);
    drop(old);
    assert!(backing.upgrade().is_none());
    assert_eq!(rows[start].through.iter().count(), 63);
}

#[test]
fn cancelling_any_append_stage_drops_the_partial_layout() {
    use std::cell::Cell;
    let mut first = parallel_history(32, 8);
    let tail = first.split_off(16);
    let mut commits = CommitRows::from(first);
    let old = layout_history(&commits);
    commits.push_page(tail);
    let checks = Cell::new(0);
    let run = |stop| {
        checks.set(0);
        append_history_until_cancelled(&commits, &old, || {
            checks.set(checks.get() + 1);
            checks.get() == stop
        })
    };
    assert!(run(0).is_some());
    for stop in 1..=checks.get() {
        assert!(run(stop).is_none(), "ignored cancellation at check {stop}");
    }
}

#[test]
fn consecutive_appends_share_capacity_classes_without_retaining_the_old_graph() {
    let mut history = parallel_history(18_000, 4);
    let mut extra = history.split_off(4_000).into_iter();
    let mut commits = CommitRows::from(history);
    let mut graph = layout_history(&commits);
    for (pages, expected) in [(4, 8192), (8, 16_384), (2, 32_768)] {
        for _ in 0..pages {
            let old = graph
                .iter()
                .find_map(|row| row.through.weak_tracks())
                .unwrap();
            commits.push_page(extra.by_ref().take(1000).collect());
            graph = append_history_until_cancelled(&commits, &graph, || false).unwrap();
            assert_eq!(graph.len(), commits.len());
            assert_eq!(graph.capacity(), expected);
            assert!(old.upgrade().is_none());
        }
    }
}
