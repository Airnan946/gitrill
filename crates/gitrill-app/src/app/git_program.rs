//! Validate a candidate in isolation. Replacing the pending read discards late results.
use super::*;
use inspector::Read;

#[derive(Default)]
pub(super) struct ProgramSettings {
    pub(super) current: Read<Git>,
    candidate: Read<Git>,
    draft: String,
    custom: bool,
}

impl ProgramSettings {
    pub(super) fn open(&mut self, program: &GitProgram) {
        self.custom =
            matches!(program, GitProgram::File(_)) || matches!(self.candidate, Read::Pending(_));
        self.draft = match program {
            GitProgram::File(path) => path.display().to_string(),
            _ => String::new(),
        };
        if matches!(self.candidate, Read::Failed(_)) {
            self.candidate = Read::Idle;
        }
    }
}

impl GitRillApp {
    pub(super) fn poll_git_program(&mut self, ui: &mut Ui<'_>) {
        let state = &mut self.home.git;
        if matches!(state.current, Read::Idle) {
            let source = self.prefs.git_program.clone();
            state.current.load(&ui.waker(), move || {
                source.resolve().map_err(|e| e.to_string())
            });
        }
        state.current.poll();
        state.candidate.poll();
        if let Read::Ready(git) = &state.candidate {
            state.custom = true;
            self.prefs.git_program = GitProgram::File(git.program().to_owned());
            state.draft = git.program().display().to_string();
            state.current = std::mem::take(&mut state.candidate);
            self.save_preferences();
        }
    }

    pub(super) fn git_program_settings(&mut self, ui: &mut Ui<'_>) {
        let state = &mut self.home.git;
        let system = t!("language-system").to_string();
        let custom = t!("git-custom").to_string();
        let mut changed = false;
        preferences::setting_row(ui, "git-program", |ui| {
            changed = gitrill_ui::theme::field(ui, |ui| {
                ui.select(
                    &mut state.custom,
                    &[(false, system.as_str()), (true, custom.as_str())],
                )
                .changed()
            });
        });
        if changed && !state.custom {
            state.candidate = Read::Idle;
            state.current = Read::Idle;
            self.prefs.git_program = GitProgram::System;
            ui.request_repaint();
        }
        let pick = ui.file_dialog_result("git-program");
        if state.custom {
            let mut pick = pick.and_then(|p| p.first().cloned());
            if let Some(path) = &pick {
                state.draft = path.display().to_string();
            }
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                repo_fields::picker_row(ui, |ui| {
                    if ui
                        .text_input(&mut state.draft)
                        .unframed()
                        .w_fill()
                        .aria_label(t!("git-program"))
                        .placeholder(t!("git-path"))
                        .changed()
                    {
                        state.candidate = Read::Idle;
                    }
                    if tool_button(ui, "git-choose", I::FolderOpen, false, false) {
                        ui.show_file_dialog(
                            "git-program",
                            FileDialog::open_file().title(t!("git-choose").to_string()),
                        );
                    }
                });
                if ui
                    .button(t!("git-apply"))
                    .small()
                    .disabled(state.draft.is_empty() || matches!(state.candidate, Read::Pending(_)))
                    .clicked()
                {
                    pick = Some(PathBuf::from(&state.draft));
                }
            });
            if let Some(path) = pick {
                state.candidate.load(&ui.waker(), move || {
                    GitProgram::File(path).resolve().map_err(|e| e.to_string())
                });
            }
        }
        if let Read::Failed(error) = &state.candidate {
            let danger = ui.theme().danger;
            ui.text(t!("git-invalid"))
                .w_fill()
                .text_sm()
                .text_color(danger)
                .tooltip(error);
        }
        ui.row()
            .w_fill()
            .h(40)
            .items_center()
            .gap(8)
            .children(|ui| {
                ui.text(t!("settings-version")).muted().text_sm();
                match &state.current {
                    Read::Ready(git) => {
                        ui.text(git.version().to_string()).mono().text_sm();
                        let path = git.program().display().to_string();
                        ui.text(&path)
                            .w_fill()
                            .text_sm()
                            .muted()
                            .truncate()
                            .tooltip(&path);
                    }
                    Read::Failed(error) => {
                        ui.text(t!("git-unavailable"))
                            .w_fill()
                            .truncate()
                            .tooltip(error);
                    }
                    _ => {
                        ui.spinner();
                    }
                }
                if matches!(state.candidate, Read::Pending(_)) {
                    ui.spinner();
                }
                if matches!(state.current, Read::Failed(_))
                    || matches!(state.candidate, Read::Failed(_))
                {
                    const URL: &str = "https://git-scm.com/install/";
                    if ui
                        .button(t!("git-download"))
                        .small()
                        .ghost()
                        .icon_end(I::ArrowUpRight)
                        .tooltip(URL)
                        .clicked()
                    {
                        updates::launch_link(ui, URL);
                    }
                }
            });
        if changed && !state.custom {
            self.save_preferences();
        }
    }
}
