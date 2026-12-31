//! A selection stays on one side of the index. The visible tree defines range order.
use super::*;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Default)]
pub(crate) struct Selection {
    staged: bool,
    multiple: bool,
    #[cfg(test)]
    reconciles: usize,
    paths: BTreeSet<String>,
    anchor: Option<String>,
}

pub(super) struct Drag {
    pub session: u64,
    pub staged: bool,
    pub changes: Vec<Change>,
}

pub(super) fn eligible(c: &Change, staged: bool) -> bool {
    !c.is_conflicted() && (if staged { c.index } else { c.worktree }) != ChangeState::None
}

fn visible<'a>(
    rows: &'a [ChangeRow],
    changes: &'a [Change],
    staged: bool,
) -> impl Iterator<Item = &'a str> {
    rows.iter().filter_map(move |r| {
        let ChangeRow::File { change_index, .. } = r else {
            return None;
        };
        let c = &changes[*change_index];
        eligible(c, staged).then_some(c.path.as_str())
    })
}

/// Snapshot totals do not depend on filters, folder visibility or selection.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) staged: usize,
    pub(crate) unstaged: usize,
    pub(crate) conflicts: usize,
}

impl Counts {
    pub(crate) fn new(changes: &[Change]) -> Self {
        let mut counts = Self::default();
        for change in changes {
            if change.is_conflicted() {
                counts.conflicts += 1;
            } else {
                counts.staged += usize::from(change.index != ChangeState::None);
                counts.unstaged += usize::from(change.worktree != ChangeState::None);
            }
        }
        counts
    }
}

/// Retain an index only for lists that actually need path lookups (range
/// selection or preserving a selection after the visible rows changed).
#[derive(Debug)]
pub(crate) struct Rows {
    pub(super) items: Vec<ChangeRow>,
    pub(super) files: usize,
    positions: OnceCell<HashMap<String, usize>>,
}

impl Rows {
    pub(super) fn new(items: Vec<ChangeRow>) -> Self {
        Self {
            files: items
                .iter()
                .filter(|r| matches!(r, ChangeRow::File { .. }))
                .count(),
            items,
            positions: OnceCell::new(),
        }
    }

    fn positions(&self, changes: &[Change], staged: bool) -> &HashMap<String, usize> {
        self.positions.get_or_init(|| {
            self.items
                .iter()
                .enumerate()
                .filter_map(|(row, item)| {
                    let ChangeRow::File { change_index, .. } = item else {
                        return None;
                    };
                    let change = &changes[*change_index];
                    eligible(change, staged).then(|| (change.path.clone(), row))
                })
                .collect()
        })
    }
}

impl Selection {
    pub(super) fn action(&self, repo: &OpenRepo, staged: bool, c: &Change) -> WorkingAction {
        WorkingAction::Bulk {
            changes: self.targets(&repo.snapshot.changes, staged, c),
            staged,
        }
    }
    pub(super) fn label(&self, staged: bool, c: &Change) -> String {
        let key = match (staged, self.contains(staged, c) && self.paths.len() > 1) {
            (false, false) => "diff-stage-file",
            (true, false) => "diff-unstage-file",
            (false, true) => "working-stage-selected",
            (true, true) => "working-unstage-selected",
        };
        t!(key).to_string()
    }
    pub(super) fn header(
        &self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        staged: bool,
        closed: &mut bool,
        matches: Option<usize>,
        working_action: &mut Option<WorkingAction>,
    ) {
        let changes = &repo.snapshot.changes;
        let theme = ui.theme();
        let (title, key) = if staged {
            ("diff-staged", "working-unstage-all")
        } else {
            ("diff-unstaged", "working-stage-all")
        };
        let totals = &repo.working.counts;
        let count = if staged {
            totals.staged
        } else {
            totals.unstaged
        };
        let filtered = matches.is_some();
        let selected_count = self.len(staged);
        let selected_only = selected_count > 0 && (self.multiple || filtered);
        let key = if !selected_only {
            t!(key).to_string()
        } else {
            format!(
                "{} ({selected_count})",
                if staged {
                    t!("working-unstage-selected")
                } else {
                    t!("working-stage-selected")
                }
            )
        };

        let total = if staged {
            count
        } else {
            totals.unstaged + totals.conflicts
        };
        let hovering = ui
            .drag_payload::<Drag>()
            .is_some_and(|d| d.session == repo.session && d.staged != staged);
        let (_, header) = ui
            .row()
            .w_fill()
            .h(34)
            .px(6)
            .gap(4)
            .items_center()
            .bg(if hovering {
                theme.surface.mix(theme.accent, 0.15)
            } else {
                theme.surface
            })
            .children_with_response(|ui| {
                if ui
                    .button(t!(title))
                    .icon(if *closed {
                        I::ChevronRight
                    } else {
                        I::ChevronDown
                    })
                    .ghost()
                    .small()
                    .clicked()
                {
                    *closed = !*closed;
                }
                ui.text(matches.map_or_else(|| total.to_string(), |n| format!("{n} / {total}")))
                    .muted()
                    .text_sm();
                ui.spacer();
                if ui
                    .button(key)
                    .link()
                    .small()
                    .disabled(count == 0 || repo.working.mutating || (filtered && !selected_only))
                    .clicked()
                {
                    let changes = changes
                        .iter()
                        .filter(|c| eligible(c, staged))
                        .filter(|c| !selected_only || self.contains(staged, c))
                        .cloned()
                        .collect();
                    *working_action = Some(WorkingAction::Bulk { changes, staged });
                }
            });
        receive(ui, &header, repo, staged, working_action);
    }

    pub(super) fn contains(&self, staged: bool, c: &Change) -> bool {
        self.staged == staged && self.paths.contains(&c.path)
    }
    pub(super) fn len(&self, staged: bool) -> usize {
        if staged == self.staged {
            self.paths.len()
        } else {
            0
        }
    }
    pub(super) fn close_side(&mut self, staged: bool) {
        if self.staged == staged && (!self.paths.is_empty() || self.anchor.is_some()) {
            *self = Self::default();
        }
    }
    pub(super) fn reconcile(&mut self, rows: &[Rows; 2], changes: &[Change]) {
        if self.paths.is_empty() && self.anchor.is_none() {
            return;
        }
        #[cfg(test)]
        {
            self.reconciles += 1;
        }
        let i = usize::from(self.staged);
        let valid = rows[i].positions(changes, self.staged);
        self.paths.retain(|p| valid.contains_key(p));
        self.anchor.take_if(|p| !valid.contains_key(p));
    }
    pub(super) fn click(
        &mut self,
        staged: bool,
        rows: &Rows,
        changes: &[Change],
        c: &Change,
        toggle: bool,
        range: bool,
    ) {
        if self.staged != staged || !eligible(c, staged) {
            *self = Self {
                staged,
                ..Default::default()
            };
            if !eligible(c, staged) {
                return;
            }
        }
        self.multiple = range || toggle;
        if range && let Some(anchor) = self.anchor.as_deref() {
            let positions = rows.positions(changes, staged);
            if let (Some(&a), Some(&b)) = (positions.get(anchor), positions.get(&c.path)) {
                if !toggle {
                    self.paths.clear();
                }
                self.paths.extend(
                    visible(&rows.items[a.min(b)..=a.max(b)], changes, staged).map(str::to_owned),
                );
                return;
            }
        }
        self.anchor = Some(c.path.clone());
        if !toggle {
            self.paths.clear();
        }
        if !self.paths.remove(&c.path) {
            self.paths.insert(c.path.clone());
        }
    }
    pub(super) fn targets(&self, changes: &[Change], staged: bool, source: &Change) -> Vec<Change> {
        if self.contains(staged, source) {
            changes
                .iter()
                .filter(|c| self.contains(staged, c) && eligible(c, staged))
                .cloned()
                .collect()
        } else {
            vec![source.clone()]
        }
    }
}

pub(super) fn receive(
    ui: &mut Ui<'_>,
    r: &cpui::Response,
    repo: &OpenRepo,
    staged: bool,
    action: &mut Option<WorkingAction>,
) {
    if !repo.working.mutating
        && let Some(d) = ui.drop_target::<Drag>(r).drop()
        && d.staged != staged
        && d.session == repo.session
    {
        *action = Some(WorkingAction::Bulk {
            changes: d.changes,
            staged: d.staged,
        });
    }
}

pub(super) fn apply(
    git: &Git,
    info: &gitrill_git::RepoInfo,
    changes: &[Change],
    staged: bool,
) -> Result<(), GitError> {
    let status = git.status(info)?;
    let live: std::collections::HashMap<_, _> = status.iter().map(|c| (&c.path, c)).collect();
    let mut paths = BTreeSet::new();
    for c in changes {
        if live.get(&c.path) != Some(&c) || !eligible(c, staged) {
            return Err(GitError::Io(t!("working-selection-changed").to_string()));
        }
        paths.insert(c.path.clone());
        if (if staged { c.index } else { c.worktree }) == ChangeState::Renamed
            && let Some(old) = &c.original_path
        {
            paths.insert(old.clone());
        }
    }
    let paths: Vec<_> = paths.into_iter().collect();
    if staged {
        git.unstage_paths(info, &paths)
    } else {
        git.stage_paths(info, &paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_selected_frames_never_reconcile_the_full_list() {
        use cpui_test::{Harness, Role};
        use std::time::Duration;

        crate::app::tests::install_translations();
        let tmp = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .arg("init")
                .arg(tmp.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        for name in ["a.txt", "b.txt"] {
            std::fs::write(tmp.path().join(name), "demo").unwrap();
        }
        let mut h = Harness::new(GitRillApp::for_test_open(tmp.path().to_owned()));
        for _ in 0..600 {
            h.frame();
            if h.find(Role::Button, "Local Changes").is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        h.click(Role::Button, "Local Changes");
        h.click(Role::Button, "U a.txt");
        assert_eq!(h.app.repos[0].working.selection.len(false), 1);
        let before = h.app.repos[0].working.selection.reconciles;
        for _ in 0..120 {
            h.frame();
        }
        assert_eq!(h.app.repos[0].working.selection.reconciles, before);
        h.click(Role::Button, "Unstaged");
        h.frame();
        assert_eq!(h.app.repos[0].working.selection.len(false), 0);
    }

    #[test]
    fn ranges_skip_conflicts_and_never_cross_index_sides() {
        let changes = ["a", "conflict", "b"].map(|name| Change {
            path: name.into(),
            original_path: None,
            index: ChangeState::Modified,
            worktree: if name == "conflict" {
                ChangeState::Conflicted
            } else {
                ChangeState::Modified
            },
            conflict: Default::default(),
        });
        let rows = [0, 1, 2].map(|change_index| ChangeRow::File {
            depth: 0,
            change_index,
        });
        let rows = Rows::new(rows.to_vec());
        assert_eq!(
            Counts::new(&changes),
            Counts {
                staged: 2,
                unstaged: 2,
                conflicts: 1
            }
        );
        let mut selected = Selection::default();
        selected.click(false, &rows, &changes, &changes[2], false, false);
        assert!(rows.positions.get().is_none());
        selected.click(false, &rows, &changes, &changes[0], false, true);
        assert_eq!(rows.positions.get().unwrap().len(), 2);
        assert_eq!(
            selected.targets(&changes, false, &changes[0]),
            [changes[0].clone(), changes[2].clone()]
        );
        assert_eq!(
            selected.targets(&changes, true, &changes[0]),
            std::slice::from_ref(&changes[0])
        );
        let filtered = [Rows::new(vec![rows.items[0].clone()]), Rows::new(vec![])];
        selected.reconcile(&filtered, &changes);
        assert_eq!(selected.len(false), 1);
        assert!(selected.contains(false, &changes[0]));
        assert!(selected.anchor.is_none());
        selected.click(true, &rows, &changes, &changes[2], true, false);
        assert_eq!(selected.len(false), 0);
        assert_eq!(selected.len(true), 1);
    }
}
