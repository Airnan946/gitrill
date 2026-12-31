use super::*;
mod path_check;
pub(super) use path_check::{PathCheck, Rule};

pub(super) fn path_field(
    ui: &mut Ui<'_>,
    field: &mut String,
    label: &'static str,
    root: Option<&Path>,
) -> bool {
    let mut changed = false;
    if let Some(path) = ui.file_dialog_result(label).and_then(|p| p.first()) {
        let value = if label == "submodule-path" {
            root.and_then(|dir| path.strip_prefix(dir).ok())
                .unwrap_or(path)
        } else {
            path
        };
        *field = value.to_string_lossy().into_owned();
        changed = true;
    }
    repo_fields::row(ui, t!(label), |ui| {
        repo_fields::picker_row(ui, |ui| {
            let placeholder = format!("{label}-placeholder");
            changed |= ui
                .text_input(field)
                .unframed()
                .w_fill()
                .aria_label(t!(label))
                .when(label != "remote-ssh-key", |b| {
                    b.placeholder(t!(&placeholder))
                })
                .changed();
            if ui
                .button(t!("path-browse"))
                .small()
                .icon(I::FolderOpen)
                .icon_only()
                .ghost()
                .tooltip(t!("path-browse"))
                .clicked()
            {
                let dialog = match label {
                    "archive-output" | "format-patch-output" => FileDialog::save_file(),
                    "remote-ssh-key" | "apply-patch-file" => FileDialog::open_file(),
                    _ => FileDialog::open_folder(),
                };
                let dialog = if let Some(root) = root {
                    dialog.directory(root)
                } else {
                    dialog
                };
                ui.show_file_dialog(label, dialog.title(t!(label).to_string()));
            }
        });
    });
    changed
}

pub(super) fn remote_fields(
    ui: &mut Ui<'_>,
    draft: &mut RemoteSettingsDraft,
    repo: Option<&OpenRepo>,
) -> bool {
    for (key, value) in [
        ("remote-name", &mut draft.name),
        ("remote-url", &mut draft.url),
        ("remote-push-url", &mut draft.push_url),
    ] {
        repo_fields::input(ui, key, value, None);
    }
    path_field(ui, &mut draft.ssh_key, "remote-ssh-key", None);
    repo_fields::switch(
        ui,
        &mut draft.disable_auto_fetch,
        "remote-disable-auto-fetch",
    );
    let name = draft.name.trim();
    let duplicate = repo.is_some_and(|r| {
        r.snapshot
            .remotes
            .iter()
            .any(|v| v.name == name && v.name != draft.original)
    });
    if duplicate
        || name.starts_with(['-', '.'])
        || name.ends_with(['.', '/'])
        || name.contains("..")
        || name.contains("//")
        || name.contains("@{")
        || name.ends_with(".lock")
        || name.contains([' ', '\\', '~', '^', ':', '?', '*', '['])
        || name.chars().any(char::is_control)
        || draft.url.trim().starts_with('-')
    {
        ui.text(t!("remote-invalid")).text_sm().muted();
        return false;
    }
    !name.is_empty() && !draft.url.trim().is_empty()
}
impl RemoteSettingsDraft {
    pub(super) fn apply(self, git: &Git, info: &gitrill_git::RepoInfo) -> Result<(), GitError> {
        let name = self.name.trim();
        if self.original.is_empty() {
            git.remote_add(info, name, &self.url)?;
        } else {
            if self.original != name {
                git.remote_rename(info, &self.original, name)?;
            }
            if self.url.trim() != self.original_url {
                git.remote_set_url(info, name, &self.url)?;
            }
        }
        git.remote_update(
            info,
            name,
            Some(&self.push_url),
            Some(&self.ssh_key),
            self.disable_auto_fetch,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_edits_keep_fetch_and_push_destinations_distinct() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(d.path())
                .status()
                .unwrap()
                .success()
        );
        let git = Git::discover().unwrap();
        let info = git.open(d.path()).unwrap();
        git.remote_add(&info, "before", "../old").unwrap();
        RemoteSettingsDraft {
            original: "before".into(),
            name: "after".into(),
            original_url: "../old".into(),
            url: "../fetch".into(),
            push_url: "../push".into(),
            ssh_key: "/tmp/test key".into(),
            disable_auto_fetch: true,
        }
        .apply(&git, &info)
        .unwrap();
        let remotes = git.remotes(&info).unwrap();
        assert_eq!(remotes.len(), 1);
        let r = &remotes[0];
        assert_eq!(r.name, "after");
        assert_eq!(r.url, "../fetch");
        assert_eq!(r.push_url.as_deref(), Some("../push"));
        assert_eq!(r.private_ssh_key.as_deref(), Some("/tmp/test key"));
        assert!(r.disable_auto_fetch);
    }
}
