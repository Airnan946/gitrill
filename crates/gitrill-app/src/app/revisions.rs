//! Read-only comparisons back both the stash and revision pages. Reads belong
//! to a particular pair of revisions and are discarded when the pair changes.
use super::*;
use gitrill_model::commit::FileStats;
use inspector::Read;

struct Comparison {
    from: String,
    to: String,
    files: Vec<Change>,
    stats: FileStats,
    // A staged deletion and an untracked file may share a path.
    untracked_stats: FileStats,
}

#[derive(Default)]
pub(crate) struct Revisions {
    stash: String,
    pub(super) anchor: Option<String>,
    pair: Option<[String; 2]>,
    base: String,
    target: String,
    stash_files: Files,
    compare_files: Files,
    choices: Vec<(String, String)>,
    choice_language: String,
}
#[derive(Default)]
struct Files {
    from: String,
    to: String,
    files: Read<Comparison>,
    browser: FileBrowser,
}

pub(super) struct FilePair<'a> {
    pub base: &'a str,
    pub head: &'a str,
    pub files: &'a [Change],
    pub stats: &'a FileStats,
    pub untracked: Option<(&'a str, &'a FileStats)>,
    pub expandable: bool,
}

#[derive(Default)]
pub(super) struct FileBrowser {
    index: usize,
    preview: inspector::Preview,
    width: f32,
}
impl Revisions {
    pub(super) fn compare(&mut self, base: String, target: String) {
        self.anchor = None;
        self.choices.clear();
        self.pair = Some([base.clone(), target.clone()]);
        self.base = base;
        self.target = target;
    }
    pub(super) fn invalidate(&mut self) {
        self.choices.clear();
        self.compare_files.files = Read::Idle;
        self.stash_files.files = Read::Idle;
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        mode: RepoMode,
        events: &mut refs::Actions,
        single: &mut bool,
        wrap: &mut bool,
        defaults: &GitDefaults,
        dates: Dates,
    ) -> Option<inspector::OpenFile> {
        if mode == RepoMode::Stashes {
            let stashes = &repo.snapshot.stashes;
            ui.row()
                .h(47)
                .w_fill()
                .gap(8)
                .px(16)
                .items_center()
                .children(|ui| {
                    ui.text(t!("repo-stashes")).font_semibold().text_size(14);
                    ui.text(stashes.len()).text_sm().muted();
                    ui.spacer();
                    if !stashes.is_empty() {
                        events.clear_stashes |= ui
                            .button(t!("stash-clear"))
                            .icon(I::Trash)
                            .ghost()
                            .disabled(repo.working.mutating)
                            .clicked();
                    }
                    events.open_stash_create |= ui
                        .button(t!("stash-create"))
                        .icon(I::Archive)
                        .ghost()
                        .clicked();
                });
            ui.separator();
            if stashes.is_empty() {
                chrome::empty(ui, I::Archive, t!("repo-stashes-empty"));
                return None;
            }
            if !stashes.iter().any(|s| s.sha == self.stash) {
                self.stash.clone_from(&stashes[0].sha);
            }
            let height = (stashes.len() as f32 * 34.).min(ui.window_size().1 * 0.27);
            ui.column().w_fill().p(8).children(|ui| {
                ui.list(stashes.len())
                    .row_height(34)
                    .h(height)
                    .show(|ui, n| {
                        let stash = &stashes[n];
                        let label = format!("{}   {}", stash.name, stash.subject());
                        let response = ui.row().fill().gap(8).items_center().children(|ui| {
                            let response = sidebar::item(
                                ui,
                                &label,
                                &label,
                                I::Archive,
                                self.stash == stash.sha,
                            );
                            ui.text(dates.local(stash.time, false))
                                .text_sm()
                                .muted()
                                .tabular_nums(true)
                                .w(dates.width());
                            response
                        });
                        if sidebar::activated(ui, &response) || response.secondary_clicked() {
                            self.stash.clone_from(&stash.sha);
                        }
                        ui.context_menu(&response).children(|ui| {
                            for (key, op) in stash_actions() {
                                if ui
                                    .menu_item(t!(key))
                                    .icon(match op {
                                        StashOp::Apply => I::Download,
                                        StashOp::Pop => I::Archive,
                                        StashOp::Drop => I::Trash,
                                    })
                                    .clicked()
                                {
                                    events.stash_op = Some((stash.name.clone(), op));
                                }
                            }
                        });
                    });
            });
            ui.separator();
            let stash = stashes.iter().find(|s| s.sha == self.stash)?;
            ui.row()
                .h(47)
                .w_fill()
                .px(16)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.text(t!("nav-changes")).font_semibold();
                    ui.spacer();
                    for (key, op) in stash_actions() {
                        let b = ui.button(t!(key));
                        if (if op == StashOp::Drop {
                            b.icon(I::Trash).icon_only().tooltip(t!(key)).ghost()
                        } else {
                            b.ghost()
                        })
                        .clicked()
                        {
                            events.stash_op = Some((stash.name.clone(), op));
                        }
                    }
                });
            ui.separator();
            let Some(parent) = stash.parents.first() else {
                chrome::empty(ui, I::Archive, t!("stash-preview-incomplete"));
                return None;
            };
            self.stash_files.show(
                ui,
                repo,
                parent,
                &stash.sha,
                Some(stash),
                single,
                wrap,
                defaults,
            )
        } else {
            let current = repo.snapshot.branches.iter().find(|b| b.is_current);
            let language = cpui::i18n::language().unwrap_or_default();
            if self.choices.is_empty() || self.choice_language != language {
                self.choice_language = language;
                let mut refs = vec![("HEAD".to_owned(), "HEAD".to_owned())];
                refs.extend(reference_choices(repo));
                if let Some(pair) = &self.pair {
                    refs.extend(pair.iter().map(|id| (id.clone(), id[..8].to_string())));
                }
                self.choices = refs;
            }
            let refs = &self.choices;
            if !refs.iter().any(|r| r.0 == self.target) {
                self.target = current.map_or("HEAD".into(), |b| b.full_name.clone());
            }
            if !refs.iter().any(|r| r.0 == self.base) {
                self.base = current
                    .and_then(|b| b.upstream.clone())
                    .filter(|up| refs.iter().any(|r| &r.0 == up))
                    .or_else(|| {
                        refs.iter()
                            .skip(1)
                            .find(|r| r.0 != self.target)
                            .map(|r| r.0.clone())
                    })
                    .unwrap_or("HEAD".into());
            }
            let w = (ui.available_width() * 0.2).clamp(106., 204.);
            ui.row()
                .h(47)
                .w_fill()
                .px(14)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.text(t!("nav-compare")).font_semibold().text_size(14);
                    ui.row().h(20).children(|ui| ui.vertical_separator());
                    ui.text(t!("compare-base")).muted();
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.select(&mut self.base, refs).w(w);
                    });
                    if repo_fields::swap_button(ui) {
                        std::mem::swap(&mut self.base, &mut self.target);
                    }
                    ui.text(t!("compare-head")).muted();
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.select(&mut self.target, refs).w(w);
                    });
                });
            ui.separator();
            if repo.snapshot.commits.is_empty() {
                chrome::empty(ui, I::FileGit, t!("repo-empty"));
                return None;
            }
            self.compare_files.show(
                ui,
                repo,
                &self.base,
                &self.target,
                None,
                single,
                wrap,
                defaults,
            )
        }
    }
}
pub(super) fn reference_choices(repo: &OpenRepo) -> Vec<(String, String)> {
    let snapshot = &repo.snapshot;
    let refs = snapshot
        .branches
        .iter()
        .map(|b| {
            let id = if b.is_detached_head {
                b.head.clone()
            } else {
                b.full_name.clone()
            };
            (
                id,
                b.friendly_name(),
                if b.is_local {
                    "repo-branch"
                } else {
                    "compare-remote"
                },
                b.head.as_str(),
            )
        })
        .chain(snapshot.tags.iter().map(|t| {
            (
                format!("refs/tags/{}", t.name),
                t.name.clone(),
                "compare-tag",
                t.sha.as_str(),
            )
        }))
        .collect::<Vec<_>>();
    let mut names = std::collections::HashMap::new();
    for (_, name, _, _) in &refs {
        *names.entry(name.as_str()).or_insert(0) += 1;
    }
    let duplicate = refs
        .iter()
        .map(|(_, label, _, _)| names[label.as_str()] > 1 || label == "HEAD")
        .collect::<Vec<_>>();
    refs.into_iter()
        .zip(duplicate)
        .map(|((id, label, kind, oid), dup)| {
            let label = if dup {
                format!(
                    "{} {} [{}]",
                    t!(kind),
                    label,
                    oid.chars().take(8).collect::<String>()
                )
            } else {
                label
            };
            (id, label)
        })
        .collect()
}
fn stash_actions() -> [(&'static str, StashOp); 3] {
    [
        ("stash-apply", StashOp::Apply),
        ("stash-pop", StashOp::Pop),
        ("stash-drop", StashOp::Drop),
    ]
}
impl Files {
    #[allow(clippy::too_many_arguments)]
    fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        base: &str,
        head: &str,
        stash: Option<&gitrill_model::Stash>,
        single: &mut bool,
        wrap: &mut bool,
        defaults: &GitDefaults,
    ) -> Option<inspector::OpenFile> {
        let untracked = stash.and_then(|s| s.parents.get(2)).map(String::as_str);
        if self.from != base || self.to != head || matches!(self.files, Read::Idle) {
            self.from = base.into();
            self.to = head.into();
            self.browser.reset();
            let info = repo.snapshot.info.clone();
            let from = self.from.clone();
            let to = self.to.clone();
            let config = defaults.clone();
            let is_stash = stash.is_some();
            let third = untracked.map(str::to_owned);
            self.files.cancellable(&ui.waker(), move |token| {
                discover_git(config)
                    .and_then(|g| {
                        let git = g.with_cancel(token);
                        let (from, to) = if is_stash {
                            (from, to)
                        } else {
                            (
                                git.resolve_revision(&info, &from)?,
                                git.resolve_revision(&info, &to)?,
                            )
                        };
                        let mut files = git.compare_revisions(&info, &from, &to)?;
                        let stats = git.revision_stats(&info, &from, &to);
                        let stats = if is_stash {
                            stats?
                        } else {
                            stats.unwrap_or_default()
                        };
                        let mut untracked_stats = FileStats::new();
                        if let Some(sha) = third {
                            // Git stores untracked files in a parentless commit.
                            // commit_detail uses diff-tree --root for this case.
                            let detail = git.commit_detail(&info, &sha)?;
                            untracked_stats = detail.file_stats;
                            files.extend(detail.files.into_iter().map(|mut file| {
                                file.index = ChangeState::Untracked;
                                file
                            }));
                        }
                        Ok(Comparison {
                            from,
                            to,
                            files,
                            stats,
                            untracked_stats,
                        })
                    })
                    .map_err(|e| e.to_string())
            });
        }
        self.files.poll();
        if stash.is_none()
            && let Read::Ready(data) = &self.files
        {
            ui.text(format!("{} → {}", &data.from[..12], &data.to[..12]))
                .mono()
                .text_sm()
                .muted();
        }
        let comparison = match &self.files {
            Read::Ready(data) if !data.files.is_empty() => data,
            Read::Ready(_) => {
                chrome::empty(ui, I::FileDiff, t!("compare-empty"));
                return None;
            }
            _ => {
                if stash.is_some() && matches!(self.files, Read::Failed(_)) {
                    ui.text(t!("stash-preview-incomplete")).text_sm();
                }
                self.files.feedback(ui);
                return None;
            }
        };
        self.browser.show(
            ui,
            repo,
            FilePair {
                base: &comparison.from,
                head: &comparison.to,
                files: &comparison.files,
                stats: &comparison.stats,
                untracked: untracked.map(|sha| (sha, &comparison.untracked_stats)),
                expandable: true,
            },
            single,
            wrap,
            defaults,
        )
    }
}

impl FileBrowser {
    pub(super) fn reset(&mut self) {
        self.index = 0;
        self.preview = Default::default();
    }

    pub(super) fn ready(&self) -> bool {
        matches!(*self.preview.borrow(), Read::Ready(_))
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        pair: FilePair<'_>,
        single: &mut bool,
        wrap: &mut bool,
        defaults: &GitDefaults,
    ) -> Option<inspector::OpenFile> {
        let FilePair {
            base,
            head,
            files,
            stats,
            untracked,
            expandable,
        } = pair;
        if self.width == 0. {
            self.width = (ui.window_size().0 * 0.21).clamp(200., 340.);
        }
        let mut selected = self.index;
        let mut open = None;
        ui.resizable(&mut self.width)
            .min(160)
            .max(460)
            .min_rest(255)
            .first(|ui| {
                inspector::file_list(ui, files, None, &mut selected, |file| {
                    let stats = if file.index == ChangeState::Untracked {
                        untracked.map_or(stats, |(_, stats)| stats)
                    } else {
                        stats
                    };
                    stats.get(&file.path).copied()
                })
            })
            .second(|ui| {
                if self.index != selected {
                    self.index = selected;
                    self.preview = Default::default();
                }
                let file = &files[selected];
                let source = untracked
                    .map(|(sha, _)| sha)
                    .filter(|_| file.index == ChangeState::Untracked);
                let request = inspector::OpenFile {
                    sha: source.unwrap_or(head).into(),
                    parent: source.is_none().then(|| base.into()),
                    change: file.clone(),
                    preview: self.preview.clone(),
                };
                request.ensure(&repo.snapshot.info, &ui.waker(), defaults.clone());
                ui.column().fill().children(|ui| {
                    ui.row()
                        .w_fill()
                        .h(37)
                        .px(12)
                        .items_center()
                        .children(|ui| {
                            if source.is_some() {
                                ui.text(t!("stash-untracked")).text_sm().muted();
                            }
                            let path = match &file.original_path {
                                Some(old) => {
                                    std::borrow::Cow::Owned(format!("{old} → {}", file.path))
                                }
                                None => std::borrow::Cow::Borrowed(file.path.as_str()),
                            };
                            ui.text(&path)
                                .font_semibold()
                                .text_sm()
                                .truncate()
                                .w_fill()
                                .tooltip(&path);
                            request.text_controls(ui, wrap);
                            if tool_button(
                                ui,
                                if *single {
                                    "diff-split"
                                } else {
                                    "diff-unified"
                                },
                                I::Compare,
                                false,
                                false,
                            ) {
                                *single = !*single;
                            }
                            if expandable
                                && tool_button(ui, "history-expand", I::Expand, false, false)
                            {
                                open = Some(request.clone());
                            }
                        });
                    ui.separator();
                    ui.key((base, &request.sha, &file.path), |ui| {
                        request.show(ui, !*single, *wrap)
                    });
                });
            });
        open
    }
}
