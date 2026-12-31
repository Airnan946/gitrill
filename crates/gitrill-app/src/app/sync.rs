//! Header and remote menus share the same review and execution path.
use super::*;
use gitrill_model::Remote;
use gitrill_state::RepoSnapshot;
use inspector::Read;

pub(super) struct Sync {
    root: PathBuf,
    session: u64,
    op: RemoteOp,
    local: String,
    head: Option<String>,
    upstream: Option<String>,
    remotes: Vec<Remote>,
    remote: String,
    target: String,
    sources: Vec<(String, String)>,
    preview: Read<gitrill_git::PushPlan>,
    preview_for: Option<(String, String)>,
    prune: bool,
    tags: bool,
    rebase: bool,
    autostash: bool,
    set_upstream: bool,
    force: bool,
}

impl Sync {
    fn new(open: &OpenRepo, op: RemoteOp, selected: Option<String>) -> Option<Self> {
        let repo = &open.snapshot;
        let current = repo
            .branches
            .iter()
            .find(|b| b.is_current && !b.is_detached_head);
        let upstream = current.and_then(|b| b.upstream.clone());
        let remote = selected
            .or_else(|| {
                let up = upstream.as_ref()?.strip_prefix("refs/remotes/")?;
                repo.remotes
                    .iter()
                    .filter(|r| {
                        up.strip_prefix(&r.name)
                            .is_some_and(|tail| tail.starts_with('/'))
                    })
                    .max_by_key(|r| r.name.len())
                    .map(|r| r.name.clone())
            })
            .or_else(|| {
                repo.remotes
                    .iter()
                    .find(|r| r.name == "origin")
                    .or_else(|| repo.remotes.first())
                    .map(|r| r.name.clone())
            })?;
        let mut draft = Self {
            root: repo.info.root.clone(),
            session: open.session,
            op,
            remote,
            upstream,
            remotes: repo.remotes.clone(),
            local: repo.branch.clone().unwrap_or_default(),
            head: current.map(|b| b.head.clone()),
            target: String::new(),
            sources: Vec::new(),
            preview: Read::Idle,
            preview_for: None,
            prune: true,
            tags: false,
            rebase: false,
            autostash: true,
            set_upstream: false,
            force: false,
        };
        draft.change_remote(repo);
        draft.force = op == RemoteOp::PushForce;
        Some(draft)
    }

    fn change_remote(&mut self, repo: &RepoSnapshot) {
        let prefix = format!("refs/remotes/{}/", self.remote);
        let tracked = self
            .upstream
            .as_deref()
            .and_then(|u| u.strip_prefix(&prefix));
        self.target = tracked.unwrap_or(&self.local).to_owned();
        self.force = false;
        self.set_upstream = self.upstream.is_none();
        self.preview = Read::Idle;
        self.preview_for = None;
        self.sources = repo
            .branches
            .iter()
            .filter_map(|b| b.full_name.strip_prefix(&prefix))
            .map(|s| (s.to_owned(), s.to_owned()))
            .collect();
        // Never silently substitute a different source when an upstream is gone.
        if self.op == RemoteOp::Pull && !self.sources.iter().any(|(s, _)| s == &self.target) {
            if self.sources.is_empty() && tracked.is_none() && !self.local.is_empty() {
                self.sources.push((self.local.clone(), self.local.clone()));
            } else {
                self.target.clear();
            }
        }
    }

    fn remote_field(&mut self, ui: &mut Ui<'_>, repo: &RepoSnapshot) {
        ui.text(t!("sync-remote")).text_sm().muted();
        let choices: Vec<_> = self
            .remotes
            .iter()
            .map(|r| (r.name.clone(), r.name.clone()))
            .collect();
        if gitrill_ui::theme::field(ui, |ui| {
            ui.select(&mut self.remote, &choices)
                .aria_label(t!("sync-remote"))
                .w_fill()
                .changed()
        }) {
            self.change_remote(repo);
        }
    }

    fn dialog_size(&self, ui: &Ui<'_>) -> (f32, f32) {
        if self.op == RemoteOp::Fetch {
            return (512., 244.);
        }
        // Leave room for wrapped refs. The body can still scroll for unusually long names.
        let font = cpui::Font::ui(ui.theme().font_size).bold();
        let width = |name: &str| ui.font_system().measure(font, name);
        let wrapped = width(&self.local) > 290.
            || width(&self.remote) + width("/") + width(&self.target) > 290.;
        let mut height = if self.op == RemoteOp::Pull {
            320.
        } else {
            360.
        };
        if wrapped {
            height += 80.;
        }
        if self.op == RemoteOp::Pull && (self.target.is_empty() || self.local.is_empty()) {
            height += 52.;
        }
        if self.force {
            height += 64.;
        }
        (560., height)
    }

    fn form(&mut self, ui: &mut Ui<'_>, repo: &RepoSnapshot, defaults: GitDefaults) -> bool {
        if self.op == RemoteOp::Fetch {
            ui.column()
                .w_fill()
                .gap(6)
                .children(|ui| self.remote_field(ui, repo));
            ui.switch(&mut self.prune, t!("fetch-option-prune"));
            ui.switch(&mut self.tags, t!("fetch-option-tags"));
            return true;
        }
        ui.row().w_fill().gap(12).children(|ui| {
            ui.column()
                .w(180)
                .gap(6)
                .children(|ui| self.remote_field(ui, repo));
            ui.column().w_fill().gap(6).children(|ui| {
                if self.op == RemoteOp::Pull {
                    ui.text(t!("sync-source")).text_sm().muted();
                    if !self.sources.is_empty() {
                        gitrill_ui::theme::field(ui, |ui| {
                            ui.select(&mut self.target, &self.sources)
                                .aria_label(t!("sync-source"))
                                .w_fill();
                        });
                    }
                    return;
                }
                ui.text(t!("sync-target")).text_sm().muted();
                if gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut self.target)
                        .aria_label(t!("sync-target"))
                        .w_fill()
                        .changed()
                }) {
                    self.force = false;
                }
            });
        });
        if self.local.is_empty() || repo.info.bare {
            ui.alert(t!("sync-no-branch")).warning();
            return false;
        }
        if self.op == RemoteOp::Pull {
            chrome::review_panel(ui, 0., |ui| {
                chrome::review_ref(ui, "review-local", &self.local, self.head.as_deref());
                if !self.target.is_empty() {
                    let source = format!("{}/{}", self.remote, self.target);
                    chrome::review_ref(ui, "sync-from", &source, None);
                }
            });
            if self.target.is_empty() {
                ui.alert(t!("sync-source-missing")).warning();
            }
            ui.switch(&mut self.rebase, t!("pull-option-rebase"));
            ui.switch(&mut self.autostash, t!("pull-option-autostash"));
            return !self.target.is_empty();
        }
        self.push_form(ui, repo, defaults)
    }

    fn push_form(&mut self, ui: &mut Ui<'_>, repo: &RepoSnapshot, defaults: GitDefaults) -> bool {
        let Some(head) = self.head.clone() else {
            ui.alert(t!("sync-no-head")).warning();
            return false;
        };
        let key = (self.remote.clone(), self.target.clone());
        self.preview.poll();
        // Coalesce edits while a read is in flight. Never enable a stale preview.
        if self.preview_for.as_ref() != Some(&key) && !matches!(self.preview, Read::Pending(_)) {
            let Some(remote) = self.remotes.iter().find(|r| r.name == self.remote).cloned() else {
                return false;
            };
            let info = repo.info.clone();
            let local = self.local.clone();
            let target = self.target.clone();
            self.preview_for = Some(key.clone());
            self.preview.cancellable(&ui.waker(), move |token| {
                discover_git(defaults)
                    .and_then(|git| {
                        git.with_cancel(token)
                            .prepare_push(&info, &remote, &local, &head, &target)
                    })
                    .map_err(|e| match e {
                        GitError::MultiplePushDestinations(labels) => format!(
                            "{}\n{}",
                            t!("sync-multiple-destinations"),
                            labels.join("\n")
                        ),
                        other => diagnostics::git_error(other),
                    })
            });
        }
        // Keep the options steady while the outgoing count is loading.
        let ready = chrome::review_panel(ui, 120., |ui| {
            chrome::review_ref(ui, "review-local", &self.local, self.head.as_deref());
            match &self.preview {
                Read::Ready(plan) if self.preview_for.as_ref() == Some(&key) => {
                    let target = format!("{}/{}", self.remote, self.target);
                    chrome::review_ref(ui, "review-target", &target, plan.expected());
                    let address = plan.destination_label();
                    chrome::review_row(ui, "sync-destination", |ui| {
                        ui.text(address)
                            .text_sm()
                            .w_fill()
                            .truncate()
                            .tooltip(address);
                    });
                    ui.separator();
                    let label = if plan.expected().is_some() {
                        "sync-outgoing"
                    } else {
                        "sync-estimate"
                    };
                    ui.text(t!(label, count = plan.outgoing))
                        .font_semibold()
                        .w_fill();
                    true
                }
                Read::Failed(error) => {
                    ui.text(error).w_fill().line_clamp(3).tooltip(error);
                    false
                }
                _ => {
                    ui.text(t!("sync-preview")).text_sm().muted();
                    false
                }
            }
        });
        ui.column().w_fill().gap(10).children(|ui| {
            ui.checkbox(&mut self.set_upstream, t!("sync-upstream"));
            ui.checkbox(&mut self.force, t!("remote-push-force"));
        });
        ready
    }
}

impl GitRillApp {
    pub(super) fn open_sync(
        &mut self,
        ui: &mut Ui<'_>,
        index: usize,
        op: RemoteOp,
        remote: Option<String>,
    ) {
        self.sync = Sync::new(&self.repos[index], op, remote);
        if self.sync.is_some() {
            ui.open_dialog("sync-remote");
        }
    }

    pub(super) fn sync_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "sync-remote";
        let Some(mut draft) = self.sync.take() else {
            return;
        };
        if !ui.is_dialog_open(key) {
            return;
        }
        let Some(repo) = self
            .active_repo()
            .filter(|r| r.path == draft.root && r.session == draft.session)
        else {
            ui.close_dialog(key);
            return;
        };
        let (title, submit, toast) = match draft.op {
            RemoteOp::Fetch => (
                "remote-fetch-options-title",
                "remote-fetch",
                "toast-fetched",
            ),
            RemoteOp::Pull => ("remote-pull-options-title", "remote-pull", "toast-pulled"),
            _ => ("sync-push-title", "remote-push", "toast-pushed"),
        };
        let mut accept = false;
        let mut cancel = false;
        let closed =
            chrome::wide_dialog(ui, key, t!(title), t!(title), draft.dialog_size(ui), |ui| {
                ui.column()
                    .fill()
                    .px(16)
                    .pt(4)
                    .pb(16)
                    .gap(6)
                    .children(|ui| {
                        let mut valid = !repo.working.mutating;
                        ui.scroll().fill().children(|ui| {
                            ui.column().w_fill().gap(12).children(|ui| {
                                valid &= draft.form(ui, &repo.snapshot, self.git_defaults());
                            });
                        });
                        if draft.force {
                            let warning = match &draft.preview {
                                Read::Ready(plan) if plan.expected().is_none() => {
                                    "sync-lease-missing"
                                }
                                _ => "sync-lease",
                            };
                            ui.alert(t!(warning)).warning();
                        }
                        chrome::dialog_actions(ui, |ui| {
                            ui.spacer();
                            cancel = ui.button(t!("action-cancel")).ghost().clicked();
                            let button = ui
                                .button(if draft.force {
                                    t!("remote-push-force")
                                } else {
                                    t!(submit)
                                })
                                .disabled(!valid);
                            accept = (if draft.force {
                                button.danger()
                            } else {
                                button.primary()
                            })
                            .clicked();
                        });
                    });
            });
        if cancel || closed || ui.dialog_dismissed(key) {
            ui.close_dialog(key);
            return;
        }
        if !accept {
            self.sync = Some(draft);
            return;
        }
        ui.close_dialog(key);
        let Some(remote) = draft
            .remotes
            .iter()
            .find(|r| r.name == draft.remote)
            .cloned()
        else {
            return;
        };
        self.run_repo_op_by_root(
            waker,
            &draft.root,
            t!(submit),
            t!(toast).to_string(),
            move |git, info| {
                match draft.op {
                    RemoteOp::Fetch => {
                        git.verify_remote(info, &remote)?;
                        git.fetch(info, &draft.remote, draft.prune, draft.tags)?;
                    }
                    RemoteOp::Pull => {
                        git.verify_remote(info, &remote)?;
                        git.verify_checkout(info, Some(&draft.local), draft.head.as_deref())?;
                        git.pull_branch(
                            info,
                            Some((&draft.remote, &draft.target)),
                            draft.rebase,
                            draft.autostash,
                        )?;
                    }
                    _ => {
                        let Read::Ready(plan) = draft.preview else {
                            return Err(GitError::Io("Push preview expired".into()));
                        };
                        git.push_plan(info, &plan, draft.set_upstream, draft.force)?;
                    }
                }
                Ok(())
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitrill_model::Branch;

    #[test]
    fn remote_change_clears_unavailable_source_and_unsafe_options() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        let mut s = gitrill_state::load_snapshot(&Git::discover().unwrap(), dir.path()).unwrap();
        s.branch = Some("main".into());
        s.remotes = ["origin", "mirror"]
            .map(|name| Remote {
                name: name.into(),
                ..Default::default()
            })
            .to_vec();
        s.branches = vec![
            Branch {
                is_current: true,
                is_local: true,
                head: "001".into(),
                name: "main".into(),
                upstream: Some("refs/remotes/mirror/release".into()),
                ..Default::default()
            },
            Branch {
                full_name: "refs/remotes/mirror/release".into(),
                ..Default::default()
            },
            Branch {
                full_name: "refs/remotes/origin/topic".into(),
                ..Default::default()
            },
        ];
        let mut repo = OpenRepo::new(s, None);
        let mut pull = Sync::new(&repo, RemoteOp::Pull, None).unwrap();
        assert_eq!(
            (pull.remote.as_str(), pull.target.as_str()),
            ("mirror", "release")
        );
        pull.remote = "origin".into();
        pull.change_remote(&repo.snapshot);
        assert!(pull.target.is_empty());
        assert_eq!(
            pull.sources,
            vec![("topic".to_string(), "topic".to_string())]
        );
        let mut push = Sync::new(&repo, RemoteOp::PushForce, None).unwrap();
        assert!(push.force);
        push.remote = "origin".into();
        push.change_remote(&repo.snapshot);
        assert_eq!(push.target, "main");
        assert!(!push.set_upstream && !push.force);
        repo.snapshot.branches.truncate(1);
        assert!(
            Sync::new(&repo, RemoteOp::Pull, None)
                .unwrap()
                .target
                .is_empty()
        );
        repo.snapshot.branches[0].upstream = None;
        assert!(Sync::new(&repo, RemoteOp::Push, None).unwrap().set_upstream);
        assert_eq!(
            Sync::new(&repo, RemoteOp::Pull, None).unwrap().target,
            "main"
        );
    }
}
