use super::*;

impl GitRillApp {
    pub(in crate::app) fn workspaces_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("workspaces") {
            return;
        }
        let Some(mut draft) = self.workspace_draft.take() else {
            ui.close_dialog("workspaces");
            return;
        };
        if let Some(paths) = ui.file_dialog_result("workspace-folder")
            && let Some(name) = draft.picking_folder.take()
            && let Some(group) = self.prefs.workspaces.iter_mut().find(|g| g.name == name)
            && let Some(folder) = paths.first()
        {
            group.clone_dir = Some(folder.canonicalize().unwrap_or_else(|_| folder.clone()));
            self.save_preferences();
        }
        let groups = &self.prefs.workspaces;
        let library = self.library_index();
        let mut clear_dir = None;
        let active_root = self
            .active_repo()
            .filter(|r| !self.home.is_sample(&r.path))
            .map(|repo| repo.path.clone());
        let mut add = false;
        let mut delete = None;
        let mut open_all = None;
        let mut cancel = false;
        chrome::dialog(ui, "workspaces", t!("workspaces-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                match &active_root {
                    Some(root) => {
                        ui.text(format!(
                            "{}: {}",
                            t!("workspaces-current-repo"),
                            root.display()
                        ))
                        .text_sm()
                        .muted()
                        .truncate();
                    }
                    None => {
                        ui.text(t!("workspaces-no-current")).text_sm().muted();
                    }
                }
                ui.text(t!("workspaces-name")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.name)
                        .small()
                        .aria_label(t!("workspaces-name"));
                });
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("workspaces-add"))
                        .primary()
                        .disabled(
                            draft.name.trim().is_empty()
                                || draft.name.trim() == t!("library-default").to_string()
                                || active_root.is_none(),
                        )
                        .clicked()
                    {
                        add = true;
                    }
                });
                ui.row()
                    .w_fill()
                    .pt(6)
                    .gap(6)
                    .items_center()
                    .children(|ui| {
                        ui.text(t!("library-default")).font_semibold().w_fill();
                        if ui
                            .button(format!(
                                "{} {}",
                                t!("workspaces-open-all"),
                                t!("library-default")
                            ))
                            .ghost()
                            .small()
                            .disabled(library.defaults.is_empty())
                            .clicked()
                        {
                            open_all = Some(
                                library
                                    .defaults
                                    .iter()
                                    .map(|&i| library.paths[i].clone())
                                    .collect(),
                            );
                        }
                    });
                if !groups.is_empty() {
                    ui.scroll()
                        .w_fill()
                        .h((groups.len() as f32 * 46.).min(212.))
                        .children(|ui| {
                            for group in groups {
                                let count = group.repos.len();
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    ui.column().w_fill().gap(0).children(|ui| {
                                        item_name(ui, &group.name);
                                        ui.text(t!("workspaces-count", count = count))
                                            .text_sm()
                                            .muted();
                                    });
                                    if let Some(dir) = &group.clone_dir
                                        && ui
                                            .button(t!("repo-clear-dir"))
                                            .icon(I::Close)
                                            .small()
                                            .ghost()
                                            .icon_only()
                                            .tooltip(format!(
                                                "{}\n{}",
                                                t!("repo-clear-dir"),
                                                dir.display()
                                            ))
                                            .clicked()
                                    {
                                        clear_dir = Some(group.name.clone());
                                    }
                                    if ui
                                        .button(t!("repo-default-dir"))
                                        .icon(I::FolderOpen)
                                        .small()
                                        .ghost()
                                        .icon_only()
                                        .tooltip(
                                            group
                                                .clone_dir
                                                .as_ref()
                                                .map(|p| p.display().to_string())
                                                .unwrap_or_else(|| {
                                                    t!("repo-default-dir").to_string()
                                                }),
                                        )
                                        .clicked()
                                    {
                                        draft.picking_folder = Some(group.name.clone());
                                        let mut dialog = FileDialog::open_folder()
                                            .title(t!("repo-default-dir").to_string());
                                        if let Some(dir) = &group.clone_dir {
                                            dialog = dialog.directory(dir);
                                        }
                                        ui.show_file_dialog("workspace-folder", dialog);
                                    }
                                    if ui
                                        .button(t!("workspaces-open-all"))
                                        .aria_label(format!(
                                            "{} {}",
                                            t!("workspaces-open-all"),
                                            group.name
                                        ))
                                        .small()
                                        .disabled(group.repos.is_empty())
                                        .clicked()
                                    {
                                        open_all = Some(group.repos.clone());
                                    }
                                    if ui
                                        .button(t!("workspaces-delete"))
                                        .aria_label(format!(
                                            "{} {}",
                                            t!("workspaces-delete"),
                                            group.name
                                        ))
                                        .small()
                                        .clicked()
                                    {
                                        delete = Some(group.name.clone());
                                    }
                                });
                            }
                        });
                }
            });
        });
        if add {
            let name = draft.name.trim().to_owned();
            if !name.is_empty()
                && let Some(root) = active_root
            {
                let index = groups
                    .iter()
                    .position(|g| g.name == name)
                    .unwrap_or_else(|| {
                        self.prefs.workspaces.push(gitrill_state::WorkspaceGroup {
                            name,
                            ..Default::default()
                        });
                        self.prefs.workspaces.len() - 1
                    });
                self.prefs.move_to_group(&root, Some(index));
                self.prefs.add_recent(&root);
                self.home.invalidate_library();
                self.schedule_save(Some("toast-workspace-added"));
                draft.name.clear();
            }
        }
        let clear_dir = guard::confirm_change(
            ui,
            "review-directory",
            clear_dir.map(|name| (name.clone(), name)),
        );
        let delete = guard::confirm_change(
            ui,
            "review-group",
            delete.map(|name| {
                let message = format!("{}\n{}", name, t!("review-group-note"));
                (name, message)
            }),
        );
        if let Some(name) = clear_dir
            && let Some(group) = self.prefs.workspaces.iter_mut().find(|g| g.name == name)
        {
            group.clone_dir = None;
            self.save_preferences();
        }
        if let Some(name) = delete {
            self.prefs.delete_group(&name);
            self.home.invalidate_library();
            self.schedule_save(Some("toast-workspace-deleted"));
        }
        if let Some(repos) = open_all {
            self.workspace_draft = None;
            ui.close_dialog("workspaces");
            for path in repos {
                self.start_open(waker.clone(), path);
            }
            return;
        }
        self.workspace_draft = Some(draft);
        if cancel || ui.dialog_dismissed("workspaces") {
            self.workspace_draft = None;
            ui.close_dialog("workspaces");
        }
    }

    pub(in crate::app) fn custom_actions_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("custom-actions") {
            return;
        }
        let Some(mut draft) = self.custom_actions_draft.take() else {
            ui.close_dialog("custom-actions");
            return;
        };
        let mut add = false;
        let mut run = None;
        let mut remove = None;
        let mut cancel = false;
        chrome::dialog(ui, "custom-actions", t!("custom-actions-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                if draft.actions.is_empty() {
                    ui.text(t!("custom-actions-empty")).muted();
                } else {
                    ui.scroll()
                        .w_fill()
                        .h((draft.actions.len() as f32 * 46.).min(194.))
                        .children(|ui| {
                            for (index, action) in draft.actions.iter().enumerate() {
                                let name = action.name.clone();
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    ui.column().w_fill().gap(0).children(|ui| {
                                        item_name(ui, &name);
                                        ui.text(&action.command)
                                            .mono()
                                            .text_sm()
                                            .muted()
                                            .w_fill()
                                            .truncate()
                                            .tooltip(&action.command);
                                    });
                                    if ui
                                        .button(t!("custom-action-run"))
                                        .aria_label(format!("{} {name}", t!("custom-action-run")))
                                        .disabled(self.active_repo.is_none())
                                        .small()
                                        .clicked()
                                    {
                                        run = Some(index);
                                    }
                                    if ui
                                        .button(t!("custom-action-remove"))
                                        .aria_label(format!(
                                            "{} {name}",
                                            t!("custom-action-remove")
                                        ))
                                        .small()
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                });
                            }
                        });
                }
                ui.row().h(2).children(|_| {});
                ui.text(t!("custom-action-name")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.name)
                        .w_fill()
                        .aria_label(t!("custom-action-name"));
                });
                ui.text(t!("custom-action-command")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.command)
                        .w_fill()
                        .aria_label(t!("custom-action-command"));
                });
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("custom-action-add"))
                        .primary()
                        .disabled(draft.name.trim().is_empty() || draft.command.trim().is_empty())
                        .clicked()
                    {
                        add = true;
                    }
                });
            });
        });
        if add {
            draft.actions.push(CustomAction {
                name: draft.name.trim().to_owned(),
                command: draft.command.trim().to_owned(),
            });
            draft.name.clear();
            draft.command.clear();
            self.prefs.custom_actions = draft.actions.clone();
            self.save_preferences();
        }
        let request =
            remove.map(|i| ((i, draft.actions[i].clone()), draft.actions[i].name.clone()));
        if let Some((index, action)) = guard::confirm_change(ui, "review-custom", request)
            && draft.actions.get(index) == Some(&action)
        {
            draft.actions.remove(index);
            self.prefs.custom_actions = draft.actions.clone();
            self.save_preferences();
        }
        if let Some(index) = run
            && let Some(action) = draft.actions.get(index).cloned()
            && let Some(repo_index) = self.active_repo
        {
            self.prefs.custom_actions = draft.actions.clone();
            self.save_preferences();
            self.custom_actions_draft = None;
            ui.close_dialog("custom-actions");
            let root = self.repos[repo_index].path.clone();
            self.run_custom_action(waker, root, action.command);
            return;
        }
        self.custom_actions_draft = Some(draft);
        if cancel || ui.dialog_dismissed("custom-actions") {
            self.custom_actions_draft = None;
            ui.close_dialog("custom-actions");
        }
    }

    pub(in crate::app) fn run_custom_action(
        &mut self,
        waker: &Waker,
        root: PathBuf,
        command: String,
    ) {
        let toast = t!("toast-custom-action-finished").to_string();
        self.spawn_write(
            waker,
            &root,
            t!("action-custom-actions").to_string(),
            Some(toast),
            writes::Feedback::Foreground,
            move |info| {
                let root = &info.root;
                let (shell, flag) = if cfg!(windows) {
                    ("cmd", "/C")
                } else {
                    ("sh", "-c")
                };
                // User scripts can print credentials and arbitrarily large data on either stream.
                let status = gitrill_git::background_command(shell)
                    .args([flag, &command])
                    .current_dir(root)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_err(|error| GitError::Io(error.to_string()))?;
                if status.success() {
                    Ok(())
                } else {
                    Err(GitError::Io(diagnostics::exit_status(status.code())))
                }
            },
        );
    }

    pub(in crate::app) fn links_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("links") {
            return;
        }
        let Some(mut draft) = self.links_draft.take() else {
            ui.close_dialog("links");
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let mut open = None;
        let mut copy_issue = false;
        let mut copy_pr = false;
        let (branch, sha) = self
            .active_repo()
            .map(|repo| {
                let branch = repo.snapshot.branch.clone().unwrap_or_default();
                let sha = repo
                    .snapshot
                    .branches
                    .iter()
                    .find(|b| b.is_current)
                    .map(|b| b.head.clone())
                    .or_else(|| repo.selected_commit().map(|commit| commit.sha.clone()))
                    .unwrap_or_default();
                (branch, sha)
            })
            .unwrap_or_default();
        let inferred = self.active_repo().and_then(|repo| {
            let remotes = &repo.snapshot.remotes;
            let remote = remotes
                .iter()
                .find(|remote| remote.name == "origin")
                .or_else(|| remotes.first())?;
            links::forge(&remote.url)
        });
        let issue_preview = (!draft.issue.trim().is_empty())
            .then(|| {
                if branch.is_empty() && sha.is_empty() {
                    draft.issue.trim().to_owned()
                } else {
                    render_link_template(draft.issue.trim(), &branch, &sha)
                }
            })
            .or_else(|| inferred.as_ref().map(|urls| urls.0.clone()));
        let pr_preview = (!draft.pr.trim().is_empty())
            .then(|| {
                if branch.is_empty() && sha.is_empty() {
                    draft.pr.trim().to_owned()
                } else {
                    render_link_template(draft.pr.trim(), &branch, &sha)
                }
            })
            .or_else(|| inferred.map(|urls| urls.1));
        chrome::dialog(ui, "links", t!("links-title"), |ui| {
            ui.column().w_fill().gap(6).children(|ui| {
                ui.text(t!("links-issue-template")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.issue)
                        .w_fill()
                        .placeholder(t!("links-issue-placeholder"))
                        .aria_label(t!("links-issue-template"));
                });
                ui.text(t!("links-pr-template")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.pr)
                        .w_fill()
                        .placeholder(t!("links-pr-placeholder"))
                        .aria_label(t!("links-pr-template"));
                });
                if let Some(url) = &issue_preview {
                    ui.text(format!("{}: {url}", t!("links-issue-preview")))
                        .w_fill()
                        .line_clamp(2)
                        .tooltip(url)
                        .mono()
                        .text_sm()
                        .selectable();
                    copy_issue = links::actions(ui, url, false, &branch, &mut open);
                }
                if let Some(url) = &pr_preview {
                    ui.text(format!("{}: {url}", t!("links-pr-preview")))
                        .w_fill()
                        .line_clamp(2)
                        .tooltip(url)
                        .mono()
                        .text_sm()
                        .selectable();
                    copy_pr = links::actions(ui, url, true, &branch, &mut open);
                }
                ui.text(t!("links-hint")).w_fill().muted().text_sm();
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    save = ui.button(t!("links-save")).primary().clicked();
                });
            });
        });
        self.links_draft = Some(draft);
        if let Some(url) = open
            && let Err(e) = links::launch(url)
        {
            self.pending_toast = Some(e.to_string());
        }
        if copy_issue && let Some(url) = issue_preview {
            ui.copy_text(url);
            ui.toast(t!("toast-link-copied"));
        }
        if copy_pr && let Some(url) = pr_preview {
            ui.copy_text(url);
            ui.toast(t!("toast-link-copied"));
        }
        if cancel || ui.dialog_dismissed("links") {
            self.links_draft = None;
            ui.close_dialog("links");
            return;
        }
        if save {
            let draft = self.links_draft.take().unwrap_or_default();
            let issue = draft.issue.trim();
            let pr = draft.pr.trim();
            self.prefs.issue_url_template = (!issue.is_empty()).then(|| issue.to_owned());
            self.prefs.pr_url_template = (!pr.is_empty()).then(|| pr.to_owned());
            self.schedule_save(Some("toast-links-saved"));
            ui.close_dialog("links");
        }
    }
}

fn item_name(ui: &mut Ui<'_>, name: &str) {
    let row = ui
        .canvas(Sizing::FILL, 20)
        .aria_role(cpui::accesskit::Role::Label)
        .aria_label(name)
        .paint(|p| {
            let font = cpui::Font::ui(13.).bold();
            let label = file_rows::fit(p, font, name, p.size().0, true);
            p.text(font, (0., 1.), label, p.theme().foreground);
        });
    ui.tooltip(&row, name);
}
