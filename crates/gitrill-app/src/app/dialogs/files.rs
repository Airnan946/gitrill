use super::*;

impl GitRillApp {
    pub(in crate::app) fn goto_line_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("goto-line") {
            return;
        }
        let mut draft = std::mem::take(&mut self.goto_line_draft);
        let mut go = false;
        let mut cancel = false;
        let error = self.goto_line_error.clone();
        chrome::dialog(ui, "goto-line", t!("goto-line-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(t!("goto-line-number")).text_sm().muted();
                let submitted = gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft)
                        .small()
                        .placeholder(t!("goto-line-number"))
                        .aria_label(t!("goto-line-number"))
                        .submitted()
                });
                if submitted {
                    go = true;
                }
                if let Some(error) = &error {
                    ui.alert(error.as_str()).danger();
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui.button(t!("goto-line-apply")).primary().clicked() {
                        go = true;
                    }
                });
            });
        });
        self.goto_line_draft = draft;
        if cancel || ui.dialog_dismissed("goto-line") {
            self.goto_line_draft.clear();
            self.goto_line_error = None;
            self.goto_line_repo = None;
            self.goto_line_commit = false;
            ui.close_dialog("goto-line");
            return;
        }
        if go {
            let Ok(line) = self.goto_line_draft.trim().parse::<usize>() else {
                self.goto_line_error = Some(format!("{}", t!("goto-line-invalid")));
                return;
            };
            let display = if self.goto_line_commit {
                self.commit_file.as_ref().and_then(|view| {
                    let model = view.model()?;
                    locate_diff_line(&model, line, self.diff_single_column)
                })
            } else {
                let Some(root) = self.goto_line_repo.clone() else {
                    return;
                };
                let Some(index) = self.repos.iter().position(|repo| repo.path == root) else {
                    return;
                };
                self.repos[index]
                    .working
                    .diff_model
                    .as_ref()
                    .and_then(|model| locate_diff_line(model, line, self.diff_single_column))
            };
            match display {
                Some(row) => {
                    if self.goto_line_commit {
                        if let Some(view) = self.commit_file.as_mut() {
                            view.pending_scroll_row = Some(row);
                        }
                    } else if let Some(root) = self.goto_line_repo.clone()
                        && let Some(index) = self.repos.iter().position(|repo| repo.path == root)
                    {
                        self.repos[index].working.pending_scroll_row = Some(row);
                    }
                    self.goto_line_draft.clear();
                    self.goto_line_error = None;
                    self.goto_line_repo = None;
                    self.goto_line_commit = false;
                    ui.close_dialog("goto-line");
                }
                None => {
                    self.goto_line_error = Some(format!("{}", t!("goto-line-not-found")));
                }
            }
        }
    }

    pub(in crate::app) fn apply_patch_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("apply-patch") {
            return;
        }
        let mut draft = std::mem::take(&mut self.apply_patch_draft);
        let mut apply = false;
        let mut cancel = false;
        chrome::dialog(ui, "apply-patch", t!("apply-patch-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(t!("apply-patch-file")).text_sm().muted();
                let valid = draft.check.field(
                    ui,
                    self.apply_patch_repo.as_deref(),
                    &mut draft.path,
                    "apply-patch-file",
                    forms::Rule::Patch,
                    None,
                );
                ui.switch(&mut draft.mailbox, t!("apply-patch-mailbox"));
                if draft.mailbox {
                    ui.switch(&mut draft.three_way, t!("apply-patch-three-way"));
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("apply-patch-submit"))
                        .primary()
                        .disabled(!valid)
                        .clicked()
                    {
                        apply = true;
                    }
                });
            });
        });
        self.apply_patch_draft = draft;
        if cancel || ui.dialog_dismissed("apply-patch") {
            self.apply_patch_draft = ApplyPatchDraft::default();
            self.apply_patch_repo = None;
            ui.close_dialog("apply-patch");
            return;
        }
        if apply {
            let draft = std::mem::take(&mut self.apply_patch_draft);
            let Some(root) = self.apply_patch_repo.take() else {
                return;
            };
            ui.close_dialog("apply-patch");
            let toast = if draft.mailbox {
                format!("{}", t!("toast-mailbox-applied"))
            } else {
                format!("{}", t!("toast-patch-applied"))
            };
            self.run_repo_op_by_root(waker, &root, "git am / apply", toast, move |git, info| {
                let path = std::path::PathBuf::from(draft.path.trim());
                forms::Rule::Patch.recheck(&info.root.join(&path), false)?;
                if draft.mailbox {
                    git.am(info, &[path], draft.three_way).map(|_| ())
                } else {
                    git.apply_patch(info, &path).map(|_| ())
                }
            });
        }
    }

    pub(in crate::app) fn archive_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("create-archive") {
            return;
        }
        let mut draft = std::mem::take(&mut self.archive_draft);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "create-archive", t!("archive-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(t!("archive-target")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.target)
                        .w_fill()
                        .aria_label(t!("archive-target"));
                });
                ui.text(t!("archive-output")).text_sm().muted();
                let output_ok = draft.check.field(
                    ui,
                    self.archive_repo.as_deref(),
                    &mut draft.output,
                    "archive-output",
                    forms::Rule::Output,
                    Some(&mut draft.overwrite),
                );
                ui.switch(&mut draft.zip, t!("archive-zip"));
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("archive-submit"))
                        .primary()
                        .disabled(draft.target.trim().is_empty() || !output_ok)
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.archive_draft = draft;
        if cancel || ui.dialog_dismissed("create-archive") {
            self.archive_draft = ArchiveDraft::default();
            self.archive_repo = None;
            ui.close_dialog("create-archive");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.archive_draft);
            let Some(root) = self.archive_repo.take() else {
                return;
            };
            ui.close_dialog("create-archive");
            let toast = format!("{}", t!("toast-archive-created"));
            self.run_repo_op_by_root(waker, &root, "git archive", toast, move |git, info| {
                let output = info.root.join(draft.output.trim());
                forms::Rule::Output.recheck(&output, draft.overwrite)?;

                let format = if draft.zip {
                    ArchiveFormat::Zip
                } else {
                    ArchiveFormat::TarGz
                };
                git.archive(
                    info,
                    &draft.target,
                    std::path::Path::new(draft.output.trim()),
                    format,
                )
                .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn format_patch_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("format-patch") {
            return;
        }
        let mut draft = std::mem::take(&mut self.format_patch_draft);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "format-patch", t!("format-patch-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(t!("format-patch-target")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.target)
                        .w_fill()
                        .aria_label(t!("format-patch-target"));
                });
                ui.text(t!("format-patch-output")).text_sm().muted();
                let output_ok = draft.check.field(
                    ui,
                    self.format_patch_repo.as_deref(),
                    &mut draft.output,
                    "format-patch-output",
                    forms::Rule::Output,
                    Some(&mut draft.overwrite),
                );
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("format-patch-submit"))
                        .primary()
                        .disabled(draft.target.trim().is_empty() || !output_ok)
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.format_patch_draft = draft;
        if cancel || ui.dialog_dismissed("format-patch") {
            self.format_patch_draft = FormatPatchDraft::default();
            self.format_patch_repo = None;
            ui.close_dialog("format-patch");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.format_patch_draft);
            let Some(root) = self.format_patch_repo.take() else {
                return;
            };
            ui.close_dialog("format-patch");
            let toast = format!("{}", t!("toast-format-patch-created"));
            self.run_repo_op_by_root(waker, &root, "git format-patch", toast, move |git, info| {
                let output = info.root.join(draft.output.trim());
                forms::Rule::Output.recheck(&output, draft.overwrite)?;

                git.format_patch(
                    info,
                    &draft.target,
                    std::path::Path::new(draft.output.trim()),
                )
                .map(|_| ())
            });
        }
    }
}
