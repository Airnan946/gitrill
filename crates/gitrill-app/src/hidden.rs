//! Hidden CPUI windows used when Git invokes this binary as its editor or askpass program.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cpui::{App, Options, Ui, t};

use crate::cli::EditorKind;

fn window(editor: Option<EditorKind>) -> Options {
    crate::translations::install();
    let prefs = gitrill_state::Preferences::load();
    if let Some(language) = &prefs.language {
        cpui::i18n::set_language(language);
    }
    let title = match editor {
        Some(EditorKind::Core) => t!("editor-message"),
        Some(EditorKind::RebaseMessage) => t!("editor-rebase"),
        Some(EditorKind::RebaseTodo) => t!("editor-todo"),
        None => t!("auth-title"),
    };
    Options::new(title.to_string())
        .themes(gitrill_ui::light(), gitrill_ui::dark())
        .appearance(crate::app::appearance_to_cpui(prefs.appearance))
}

struct AskpassApp {
    prompt: String,
    value: String,
    outcome: Arc<Mutex<Option<String>>>,
}

impl App for AskpassApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        #[cfg(windows)]
        crate::windows_icon::install(ui);
        let mut submit = false;
        let mut cancel = false;
        ui.column().fill().p(16).gap(12).children(|ui| {
            ui.text(&self.prompt).w_fill().line_clamp(3);
            if gitrill_ui::theme::field(ui, |ui| {
                ui.text_input(&mut self.value)
                    .w_fill()
                    .aria_label(&self.prompt)
                    .password()
                    .autofocus()
                    .submitted()
            }) {
                submit = true;
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button(t!("action-cancel")).ghost().clicked() {
                    cancel = true;
                }
                if ui.button(t!("auth-ok")).primary().clicked() {
                    submit = true;
                }
            });
        });

        if submit {
            *self.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.value.clone());
            ui.close_window();
        } else if cancel {
            ui.close_window();
        }
    }
}

/// Runs an askpass prompt. Prints the secret to stdout and returns 0 on success, 1 on cancel.
pub fn run_askpass(prompt: String) -> i32 {
    let outcome = Arc::new(Mutex::new(None));
    let app = AskpassApp {
        prompt,
        value: String::new(),
        outcome: Arc::clone(&outcome),
    };
    let options = window(None).size(420, 190).resizable(false);
    if let Err(err) = cpui::run(options, app) {
        eprintln!("gitrill askpass: {err}");
        return 1;
    }
    let answer = outcome.lock().unwrap_or_else(|e| e.into_inner()).take();
    match answer {
        Some(secret) => {
            println!("{secret}");
            0
        }
        None => 1,
    }
}

fn check_editor_file(path: &std::path::Path) -> std::io::Result<()> {
    if !path.symlink_metadata()?.is_file() {
        return Err(std::io::Error::other("Expected a regular Git editor file"));
    }
    Ok(())
}

struct EditorApp {
    path: PathBuf,
    text: String,
    error: Option<String>,
    saved: Arc<Mutex<bool>>,
}

impl App for EditorApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        #[cfg(windows)]
        crate::windows_icon::install(ui);
        let mut wrap = ui.local("editor-wrap", || {
            gitrill_state::Preferences::load().wrap_code
        });
        let mut save = false;
        let mut cancel = false;
        ui.column().fill().p(12).gap(8).children(|ui| {
            if let Some(error) = &self.error {
                ui.alert(error.as_str()).danger();
            }
            let composing = !ui.input().preedit.is_empty();
            gitrill_ui::theme::field(ui, |ui| {
                let editor = ui
                    .textarea(&mut self.text)
                    .aria_label(t!("editor-content"))
                    .w_fill()
                    .h_fill()
                    .mono()
                    .autofocus();
                if !wrap {
                    editor.no_wrap();
                }
            });
            if composing {
                ui.text(t!("editor-composing")).text_sm().muted();
            }
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                crate::app::wrap_button(ui, &mut wrap);
                ui.spacer();
                if ui.button(t!("action-cancel")).ghost().clicked() {
                    cancel = true;
                }
                if ui
                    .button(t!("settings-save"))
                    .primary()
                    .disabled(composing)
                    .clicked()
                {
                    save = true;
                }
            });
        });

        ui.local_mut("editor-wrap", || wrap, |v| *v = wrap);
        if save {
            match check_editor_file(&self.path)
                .and_then(|()| std::fs::write(&self.path, self.text.as_bytes()))
            {
                Ok(()) => {
                    *self.saved.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    ui.close_window();
                }
                Err(err) => {
                    self.error = Some(
                        t!(
                            "editor-write-failed",
                            path = self.path.display().to_string(),
                            error = err.to_string()
                        )
                        .to_string(),
                    );
                }
            }
        } else if cancel {
            ui.close_window();
        }
    }
}

/// Opens the CPUI editor for a Git-edited file. Returns 0 when saved, 1 otherwise.
pub fn run_editor(kind: EditorKind, path: PathBuf) -> i32 {
    let text = match check_editor_file(&path).and_then(|()| std::fs::read_to_string(&path)) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("gitrill editor: cannot read `{}`: {err}", path.display());
            return 1;
        }
    };
    let saved = Arc::new(Mutex::new(false));
    let app = EditorApp {
        path,
        text,
        error: None,
        saved: Arc::clone(&saved),
    };
    let options = window(Some(kind)).size(640, 480).min_size(420, 280);
    if let Err(err) = cpui::run(options, app) {
        eprintln!("gitrill editor: {err}");
        return 1;
    }
    if *saved.lock().unwrap_or_else(|e| e.into_inner()) {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role};
    fn install() {
        crate::translations::install_for_tests();
    }

    #[test]
    fn askpass_returns_typed_secret() {
        install();
        let outcome = Arc::new(Mutex::new(None));
        let mut harness = Harness::new(AskpassApp {
            prompt: "Password:".into(),
            value: String::new(),
            outcome: Arc::clone(&outcome),
        });
        harness.type_text("s3cret");
        harness.click(Role::Button, "OK");
        assert_eq!(
            outcome.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            Some("s3cret".to_owned())
        );
    }

    #[test]
    fn askpass_cancel_leaves_no_secret() {
        install();
        let outcome = Arc::new(Mutex::new(None));
        let mut harness = Harness::new(AskpassApp {
            prompt: "Password:".into(),
            value: "typed".into(),
            outcome: Arc::clone(&outcome),
        });
        harness.click(Role::Button, "Cancel");
        assert!(outcome.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    }

    #[test]
    fn editor_requires_an_existing_regular_target() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check_editor_file(dir.path()).is_err());
        let file = dir.path().join("COMMIT_EDITMSG");
        assert!(check_editor_file(&file).is_err());
        std::fs::write(&file, "test").unwrap();
        check_editor_file(&file).unwrap();
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(file, &link).unwrap();
            assert!(check_editor_file(&link).is_err());
        }
    }

    #[test]
    fn editor_save_writes_the_file() {
        install();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("COMMIT_EDITMSG");
        std::fs::write(&path, "old").unwrap();
        let saved = Arc::new(Mutex::new(false));
        let mut harness = Harness::new(EditorApp {
            path: path.clone(),
            text: "new message".into(),
            error: None,
            saved: Arc::clone(&saved),
        });
        assert_eq!(
            harness
                .focused()
                .and_then(|e| e.name().map(str::to_owned))
                .as_deref(),
            Some("Editor content")
        );
        harness.ctx.input.preedit = "pin".into();
        harness.frame();
        assert!(harness.get(Role::Button, "Save").node.is_disabled());
        harness.ctx.input.preedit.clear();
        harness.frame();
        harness.click(Role::Button, "Save");
        assert!(*saved.lock().unwrap_or_else(|e| e.into_inner()));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new message");
    }

    #[test]
    fn editor_cancel_leaves_the_file_untouched() {
        install();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("git-rebase-todo");
        std::fs::write(&path, "pick abc123 original").unwrap();
        let saved = Arc::new(Mutex::new(false));
        let mut harness = Harness::new(EditorApp {
            path: path.clone(),
            text: "changed".into(),
            error: None,
            saved: Arc::clone(&saved),
        });
        harness.click(Role::Button, "Cancel");
        assert!(!*saved.lock().unwrap_or_else(|e| e.into_inner()));
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "pick abc123 original"
        );
    }
}
