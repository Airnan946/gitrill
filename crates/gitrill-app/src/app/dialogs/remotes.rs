use super::*;

impl GitRillApp {
    pub(in crate::app) fn git_credentials_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("git-credentials") {
            return;
        }
        let mut draft = std::mem::take(&mut self.git_credentials_draft);
        let mut save = false;
        let mut cancel = false;
        chrome::dialog(ui, "git-credentials", t!("git-credentials-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::input(
                    ui,
                    "git-credentials-ssh-key",
                    &mut draft.ssh_key,
                    Some("git-credentials-ssh-key-placeholder"),
                );
                repo_fields::input(
                    ui,
                    "git-credentials-helper",
                    &mut draft.credential_helper,
                    Some("git-credentials-helper-placeholder"),
                );
                repo_fields::input(
                    ui,
                    "git-credentials-signing-key",
                    &mut draft.signing_key,
                    Some("git-credentials-signing-key-placeholder"),
                );
                repo_fields::switch(ui, &mut draft.sign_commits, "git-credentials-sign");
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui.button(t!("git-credentials-submit")).primary().clicked() {
                        save = true;
                    }
                });
            });
        });
        self.git_credentials_draft = draft;
        if cancel || ui.dialog_dismissed("git-credentials") {
            self.git_credentials_draft = GitCredentialsDraft::default();
            ui.close_dialog("git-credentials");
            return;
        }
        if save {
            let draft = std::mem::take(&mut self.git_credentials_draft);
            let ssh_key = draft.ssh_key.trim();
            let credential_helper = draft.credential_helper.trim();
            let signing_key = draft.signing_key.trim();
            self.prefs.ssh_key = (!ssh_key.is_empty()).then(|| ssh_key.to_owned());
            self.prefs.credential_helper =
                (!credential_helper.is_empty()).then(|| credential_helper.to_owned());
            self.prefs.signing_key = (!signing_key.is_empty()).then(|| signing_key.to_owned());
            self.prefs.sign_commits = draft.sign_commits;
            self.schedule_save(Some("toast-git-credentials-saved"));
            ui.close_dialog("git-credentials");
        }
    }

    pub(in crate::app) fn submodule_add_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("submodule-add") {
            return;
        }
        let mut draft = std::mem::take(&mut self.submodule_add_draft);
        let mut add = false;
        let mut cancel = false;
        chrome::dialog(ui, "submodule-add", t!("submodule-add-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::input(ui, "submodule-url", &mut draft.url, None);
                forms::path_field(
                    ui,
                    &mut draft.path,
                    "submodule-path",
                    self.submodule_add_repo.as_deref(),
                );
                let invalid_path = Path::new(draft.path.trim())
                    .components()
                    .any(|component| !matches!(component, std::path::Component::Normal(_)));
                if invalid_path {
                    ui.text(t!("module-relative")).muted().text_sm();
                }
                repo_fields::input(
                    ui,
                    "submodule-branch",
                    &mut draft.branch,
                    Some("submodule-branch-placeholder"),
                );
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("submodule-add-submit"))
                        .primary()
                        .disabled(invalid_path || draft.url.trim().is_empty())
                        .clicked()
                    {
                        add = true;
                    }
                });
            });
        });
        self.submodule_add_draft = draft;
        if cancel || ui.dialog_dismissed("submodule-add") {
            self.submodule_add_draft = SubmoduleAddDraft::default();
            self.submodule_add_repo = None;
            ui.close_dialog("submodule-add");
            return;
        }
        if add {
            let draft = std::mem::take(&mut self.submodule_add_draft);
            let Some(root) = self.submodule_add_repo.take() else {
                return;
            };
            ui.close_dialog("submodule-add");
            let toast = format!("{}", t!("toast-submodule-added"));
            self.run_repo_op_by_root(
                waker,
                &root,
                "git submodule add",
                toast,
                move |git, info| {
                    let path = (!draft.path.trim().is_empty()).then_some(draft.path.as_str());
                    let branch = (!draft.branch.trim().is_empty()).then_some(draft.branch.as_str());
                    git.submodule_add(info, &draft.url, path, branch)
                        .map(|_| ())
                },
            );
        }
    }

    pub(in crate::app) fn remote_add_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("remote-add") {
            return;
        }
        let mut draft = std::mem::take(&mut self.remote_add_draft);
        let mut add = false;
        let mut cancel = false;
        chrome::dialog(ui, "remote-add", t!("remote-add-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                let valid = forms::remote_fields(ui, &mut draft, self.active_repo());
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    let invalid = !valid;
                    if ui
                        .button(t!("remote-add-submit"))
                        .primary()
                        .disabled(invalid)
                        .clicked()
                    {
                        add = true;
                    }
                });
            });
        });
        self.remote_add_draft = draft;
        if cancel || ui.dialog_dismissed("remote-add") {
            self.remote_add_draft = RemoteSettingsDraft::default();
            self.remote_add_repo = None;
            ui.close_dialog("remote-add");
            return;
        }
        if add {
            let draft = std::mem::take(&mut self.remote_add_draft);
            let Some(root) = self.remote_add_repo.take() else {
                return;
            };
            ui.close_dialog("remote-add");
            let toast = format!("{}", t!("toast-remote-added"));
            self.run_repo_op_by_root(waker, &root, "git remote add", toast, move |git, info| {
                draft.apply(git, info)
            });
        }
    }

    pub(in crate::app) fn remote_rename_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("remote-rename") {
            return;
        }
        let mut draft = std::mem::take(&mut self.remote_rename_draft);
        let mut rename = false;
        let mut cancel = false;
        chrome::dialog(ui, "remote-rename", t!("remote-rename-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::value(ui, "remote-old-name", &draft.old_name);
                repo_fields::input(ui, "remote-new-name", &mut draft.new_name, None);
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    let invalid =
                        draft.new_name.trim().is_empty() || draft.new_name.trim() == draft.old_name;
                    if ui
                        .button(t!("remote-rename-submit"))
                        .primary()
                        .disabled(invalid)
                        .clicked()
                    {
                        rename = true;
                    }
                });
            });
        });
        self.remote_rename_draft = draft;
        if cancel || ui.dialog_dismissed("remote-rename") {
            self.remote_rename_draft = RemoteRenameDraft::default();
            self.remote_rename_repo = None;
            ui.close_dialog("remote-rename");
            return;
        }
        if rename {
            let draft = std::mem::take(&mut self.remote_rename_draft);
            let Some(root) = self.remote_rename_repo.take() else {
                return;
            };
            ui.close_dialog("remote-rename");
            let toast = format!("{}", t!("toast-remote-renamed"));
            self.run_repo_op_by_root(
                waker,
                &root,
                "git remote rename",
                toast,
                move |git, info| {
                    git.remote_rename(info, &draft.old_name, &draft.new_name)
                        .map(|_| ())
                },
            );
        }
    }

    pub(in crate::app) fn remote_url_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("remote-url") {
            return;
        }
        let mut draft = std::mem::take(&mut self.remote_url_draft);
        let mut save = false;
        let mut cancel = false;
        chrome::dialog(ui, "remote-url", t!("remote-change-url-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::value(ui, "remote-name", &draft.name);
                repo_fields::input(ui, "remote-url", &mut draft.url, None);
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("remote-url-submit"))
                        .primary()
                        .disabled(draft.url.trim().is_empty())
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        });
        self.remote_url_draft = draft;
        if cancel || ui.dialog_dismissed("remote-url") {
            self.remote_url_draft = RemoteUrlDraft::default();
            self.remote_url_repo = None;
            ui.close_dialog("remote-url");
            return;
        }
        if save {
            let draft = std::mem::take(&mut self.remote_url_draft);
            let Some(root) = self.remote_url_repo.take() else {
                return;
            };
            ui.close_dialog("remote-url");
            let toast = format!("{}", t!("toast-remote-url-changed"));
            self.run_repo_op_by_root(
                waker,
                &root,
                "git remote set-url",
                toast,
                move |git, info| {
                    git.remote_set_url(info, &draft.name, &draft.url)
                        .map(|_| ())
                },
            );
        }
    }

    pub(in crate::app) fn remote_settings_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("remote-settings") {
            return;
        }
        let mut draft = std::mem::take(&mut self.remote_settings_draft);
        let mut save = false;
        let mut cancel = false;
        chrome::dialog(ui, "remote-settings", t!("remote-settings-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                let valid = forms::remote_fields(ui, &mut draft, self.active_repo());
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("remote-settings-submit"))
                        .disabled(!valid)
                        .primary()
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        });
        self.remote_settings_draft = draft;
        if cancel || ui.dialog_dismissed("remote-settings") {
            self.remote_settings_draft = RemoteSettingsDraft::default();
            self.remote_settings_repo = None;
            ui.close_dialog("remote-settings");
            return;
        }
        if save {
            let draft = std::mem::take(&mut self.remote_settings_draft);
            let Some(root) = self.remote_settings_repo.take() else {
                return;
            };
            ui.close_dialog("remote-settings");
            let toast = format!("{}", t!("toast-remote-updated"));
            self.run_repo_op_by_root(waker, &root, "git remote", toast, move |git, info| {
                draft.apply(git, info)
            });
        }
    }
}
