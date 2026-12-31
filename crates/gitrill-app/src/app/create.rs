//! Repository setup is separate from opening an existing repository: a failed
//! clone must not implicitly open a partially populated destination.
use super::*;

#[derive(Default)]
pub(super) struct CreateRepo {
    clone: bool,
    source: String,
    name: String,
    extra: String,
    recursive: bool,
    placement: repo_fields::Placement,
    readme: bool,
    path: String,
    branch: String,
    monitor: gitrill_git::CloneMonitor,
    pub(super) running: Option<CancelToken>,
    error: Option<String>,
}

fn clone_name(source: &str) -> &str {
    let source = source.trim();
    let path = source
        .strip_prefix(r"\\?\")
        .unwrap_or(source)
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(['/', '\\']);
    let path = path
        .strip_suffix("/.git")
        .or_else(|| path.strip_suffix("\\.git"))
        .unwrap_or(path);
    let name = path.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(name)
}

fn clone_path(parent: &Path, source: &str, name: &str) -> Option<PathBuf> {
    let name = if name.trim().is_empty() {
        clone_name(source)
    } else {
        name.trim()
    };
    if matches!(name, "" | "." | ".." | ".git") || name.contains(['/', '\\', ':', '\0']) {
        return None;
    }
    Some(parent.join(name))
}

impl GitRillApp {
    pub(super) fn open_create(&mut self, ui: &mut Ui<'_>, clone: bool) {
        if self.create.running.is_none() {
            self.create = CreateRepo {
                clone,
                recursive: clone,
                path: if clone {
                    self.current_group_dir()
                        .or(self.prefs.clone_parent.as_deref())
                        .or_else(|| self.prefs.recent_repos.first().and_then(|p| p.parent()))
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                },
                branch: if clone { String::new() } else { "main".into() },
                ..Default::default()
            };
            ui.open_dialog("create-repository");
        } else {
            ui.open_dialog("create-progress");
        }
    }

    pub(super) fn create_result(
        &mut self,
        result: Result<(PathBuf, Option<String>), String>,
        waker: &Waker,
    ) {
        let cancelled = self.create.running.take().is_some_and(|c| c.is_cancelled());
        match result {
            Ok(_) if cancelled && !self.create.clone => self.create = CreateRepo::default(),
            Ok((path, warning)) => {
                if let Some(message) = warning {
                    self.pending_toast = Some(format!("{} {}", t!("init-readme-error"), message));
                }
                let draft = std::mem::take(&mut self.create);
                if draft.clone {
                    self.prefs.clone_parent = path.parent().map(Path::to_owned);
                    self.open_placed(waker.clone(), path, draft.placement);
                } else {
                    self.start_open(waker.clone(), path);
                }
            }
            Err(error) if !cancelled => self.create.error = Some(error),
            Err(_) if self.create.clone => {
                self.create.error = Some(t!("clone-cancelled").to_string())
            }
            Err(_) => self.create = CreateRepo::default(),
        }
    }

    pub(super) fn create_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let draft = &mut self.create;
        if draft.error.is_some() && !ui.is_dialog_open("create-repository") {
            ui.open_dialog("create-repository");
        }
        if !ui.is_dialog_open("create-repository") {
            return;
        }
        if let Some(dir) = ui
            .file_dialog_result("create-destination")
            .and_then(|files| files.first().cloned())
        {
            draft.path = dir.display().to_string();
        }
        let mut submit = false;
        let mut cancel = false;
        chrome::dialog(
            ui,
            "create-repository",
            if draft.clone {
                t!("clone-title")
            } else {
                t!("create-init")
            },
            |ui| {
                ui.column().w_fill().gap(10).children(|ui| {
                    if draft.clone {
                        repo_fields::row(ui, t!("clone-remote"), |ui| {
                            gitrill_ui::theme::field(ui, |ui| {
                                ui.text_input(&mut draft.source)
                                    .aria_label(t!("create-source"))
                                    .icon(I::Link)
                                    .placeholder(t!("create-source"))
                                    .w_fill()
                                    .autofocus();
                            });
                        });
                    }
                    let path_label = if draft.clone {
                        "clone-parent"
                    } else {
                        "create-path"
                    };
                    repo_fields::row(ui, t!(path_label), |ui| {
                        repo_fields::directory(
                            ui,
                            &mut draft.path,
                            "create-destination",
                            t!(path_label),
                            !draft.clone,
                            false,
                        );
                    });
                    if draft.clone {
                        let inferred = clone_name(&draft.source);
                        repo_fields::row(ui, t!("clone-name"), |ui| {
                            gitrill_ui::theme::field(ui, |ui| {
                                ui.text_input(&mut draft.name)
                                    .aria_label(t!("clone-name"))
                                    .placeholder(if inferred.is_empty() {
                                        t!("clone-infer").to_string()
                                    } else {
                                        inferred.to_owned()
                                    })
                                    .w_fill();
                            });
                        });
                    }
                    let branch_label = if draft.clone {
                        "create-branch"
                    } else {
                        "create-initial"
                    };
                    repo_fields::row(
                        ui,
                        t!(if draft.clone {
                            "clone-branch-label"
                        } else {
                            branch_label
                        }),
                        |ui| {
                            gitrill_ui::theme::field(ui, |ui| {
                                let input = ui
                                    .text_input(&mut draft.branch)
                                    .aria_label(t!(branch_label))
                                    .w_fill();
                                if draft.clone {
                                    input.placeholder(t!("create-branch"));
                                }
                            });
                        },
                    );
                    if draft.clone {
                        repo_fields::row(ui, t!("clone-extra"), |ui| {
                            gitrill_ui::theme::field(ui, |ui| {
                                ui.text_input(&mut draft.extra)
                                    .aria_label(t!("clone-extra"))
                                    .placeholder("--depth 1 --single-branch")
                                    .w_fill();
                            });
                        });
                        repo_fields::row(ui, t!("repo-group"), |ui| {
                            if draft.placement.select(ui, &self.prefs)
                                && let Some(group) = self
                                    .prefs
                                    .workspaces
                                    .iter()
                                    .find(|g| Some(&g.name) == draft.placement.group.as_ref())
                                && let Some(dir) = &group.clone_dir
                            {
                                draft.path = dir.display().to_string();
                            }
                        });
                        repo_fields::row(ui, "", |ui| {
                            ui.checkbox(&mut draft.recursive, t!("clone-recursive"));
                        });
                    } else {
                        ui.checkbox(&mut draft.readme, t!("create-readme"));
                    }
                    if let Some(error) = &draft.error {
                        ui.alert(error).danger();
                    }
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        submit = ui
                            .button(if draft.clone {
                                t!("create-copy")
                            } else {
                                t!("create-new")
                            })
                            .primary()
                            .disabled(
                                draft.path.trim().is_empty()
                                    || (draft.clone && draft.source.trim().is_empty()),
                            )
                            .clicked();
                    });
                });
            },
        );
        if cancel || ui.dialog_dismissed("create-repository") {
            ui.close_dialog("create-repository");
            *draft = CreateRepo::default();
        } else if submit {
            let path = PathBuf::from(draft.path.trim());
            if !path.is_absolute() {
                draft.error = Some(t!("create-absolute").to_string());
                return;
            }
            let (path, options) = if draft.clone {
                let Some(dest) = clone_path(&path, &draft.source, &draft.name) else {
                    draft.error = Some(t!("clone-invalid-name").to_string());
                    return;
                };
                let Ok(options) = gitrill_git::CloneOptions::parse(&draft.extra, draft.recursive)
                else {
                    draft.error = Some(t!("clone-invalid-args").to_string());
                    return;
                };
                (dest, options)
            } else {
                (path, Default::default())
            };
            ui.close_dialog("create-repository");
            ui.open_dialog("create-progress");
            let source = draft.clone.then(|| draft.source.trim().to_owned());
            let branch = draft.branch.trim().to_owned();
            let readme = draft.readme && !draft.clone;
            draft.error = None;
            let token = CancelToken::new();
            draft.running = Some(token.clone());
            draft.monitor = Default::default();
            let monitor = draft.monitor.clone();
            let defaults = self.git_defaults();
            let sign = self.prefs.sign_commits;
            let signing_key = self.prefs.signing_key.clone();
            let sender = self.task_tx.clone();
            let waker = waker.clone();
            thread::spawn(move || {
                let result = discover_git(defaults)
                    .and_then(|git| {
                        if readme {
                            match path.join("README.md").symlink_metadata() {
                                Ok(_) => {
                                    return Err(GitError::Io(
                                        t!("create-readme-exists").to_string(),
                                    ));
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                                Err(e) => return Err(GitError::Io(e.to_string())),
                            }
                        }
                        git.create_with_options(
                            &path,
                            source.as_deref(),
                            &branch,
                            token.clone(),
                            monitor,
                            options,
                        )?;
                        // A failed initial commit still leaves a usable repository.
                        let warning = if readme && !token.is_cancelled() {
                            initialize_readme(&git, &path, sign, signing_key.as_deref())
                                .err()
                                .map(diagnostics::git_error)
                        } else {
                            None
                        };
                        Ok((path, warning))
                    })
                    .map_err(diagnostics::git_error);
                let _ = sender.send(BackgroundResult::RepoCreated(result));
                waker.wake();
            });
        }
    }

    pub(super) fn create_status(&self, ui: &mut Ui<'_>) {
        if self.create.running.is_some() {
            ui.spinner();
            if ui
                .button(if self.create.clone {
                    t!("clone-progress")
                } else {
                    t!("init-progress")
                })
                .small()
                .ghost()
                .clicked()
            {
                ui.open_dialog("create-progress");
            }
        }
    }

    pub(super) fn create_progress(&self, ui: &mut Ui<'_>) {
        let Some(token) = self.create.running.as_ref() else {
            if ui.is_dialog_open("create-progress") {
                ui.close_dialog("create-progress");
            }
            return;
        };
        let mut cancel = false;
        let mut hide = false;
        chrome::dialog(
            ui,
            "create-progress",
            if self.create.clone {
                t!("clone-progress")
            } else {
                t!("init-progress")
            },
            |ui| {
                ui.column().w_fill().gap(14).children(|ui| {
                    ui.text(&self.create.path).w_fill().line_clamp(2);
                    if token.is_cancelled() {
                        ui.text(t!("create-cancelling")).muted();
                        ui.progress(None).w_fill();
                    } else if let Some(progress) = self.create.monitor.latest() {
                        use gitrill_git::CloneStage::*;
                        let label = match progress.stage {
                            Enumerating => "clone-enumerating",
                            Counting => "clone-counting",
                            Compressing => "clone-compressing",
                            Receiving => "clone-receiving",
                            Resolving => "clone-resolving",
                            Updating => "clone-updating",
                            Filtering => "clone-filtering",
                        };
                        ui.text(t!(label));
                        ui.progress(progress.percent.map(|n| f64::from(n) / 100.))
                            .w_fill();
                        if let Some(p) = progress.percent {
                            let counts = progress
                                .counts
                                .map(|(done, total)| format!(" ({done}/{total})"))
                                .unwrap_or_default();
                            ui.text(format!("{p}%{counts}")).text_sm().muted();
                        }
                    } else {
                        ui.progress(None).w_fill();
                    }
                    ui.request_repaint_after(std::time::Duration::from_millis(80));
                    ui.row().w_fill().justify_end().children(|ui| {
                        hide = ui.button(t!("progress-hide")).ghost().clicked();
                        cancel = ui
                            .button(if self.create.clone {
                                t!("clone-cancel")
                            } else {
                                t!("action-cancel")
                            })
                            .ghost()
                            .disabled(token.is_cancelled())
                            .clicked();
                    });
                });
            },
        );
        if hide {
            ui.close_dialog("create-progress");
        }
        if cancel {
            token.cancel();
        }
    }
}

fn initialize_readme(
    git: &Git,
    path: &Path,
    sign: bool,
    key: Option<&str>,
) -> Result<(), GitError> {
    use std::io::Write;
    let title = path.file_name().unwrap_or_default().to_string_lossy();
    std::fs::File::create_new(path.join("README.md"))
        .and_then(|mut f| writeln!(f, "# {title}"))
        .map_err(|e| GitError::Io(e.to_string()))?;
    let info = git.open(path)?;
    git.stage_paths(&info, &["README.md".to_owned()])?;
    git.commit_signed(&info, "Initial commit", false, sign, key)
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_clone_progress_keeps_the_job_running_until_explicit_cancel() {
        use cpui_test::{Harness, Role};
        crate::translations::install_for_tests();
        let mut app = GitRillApp::for_test();
        let token = CancelToken::new();
        app.create.clone = true;
        app.create.running = Some(token.clone());
        let mut h = Harness::new(app);
        h.resize(900, 600);
        h.frame();
        h.click(Role::Button, "Cloning repository");
        h.click(Role::Button, "Hide progress");
        h.frame();
        assert!(!token.is_cancelled());
        h.click(Role::Button, "Cloning repository");
        h.click(Role::Button, "Cancel clone");
        assert!(token.is_cancelled());
    }

    #[test]
    fn clone_infers_one_child_and_rejects_paths() {
        let parent = Path::new("checkout");
        for source in [
            "git@host:demo.git",
            "https://host/a/demo.git/?test=1",
            "ssh://git@host:22/team/demo",
            "/tmp/demo/.git",
            r"C:\src\demo.git",
            r"\\?\C:\src\demo.git",
        ] {
            assert_eq!(clone_path(parent, source, ""), Some(parent.join("demo")));
        }
        assert_eq!(
            clone_path(parent, "demo.git", "local name"),
            Some(parent.join("local name"))
        );
        for name in [
            ".",
            "..",
            ".git",
            "../escape",
            r"..\escape",
            "/absolute",
            "C:folder",
        ] {
            assert!(clone_path(parent, "demo.git", name).is_none());
        }
    }
}
