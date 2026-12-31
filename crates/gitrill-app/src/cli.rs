//! Command-line modes, including the hidden modes Git invokes as editor/askpass.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKind {
    Core,
    RebaseMessage,
    RebaseTodo,
}

impl EditorKind {
    pub fn flag(self) -> &'static str {
        match self {
            EditorKind::Core => "--core-editor",
            EditorKind::RebaseMessage => "--rebase-message-editor",
            EditorKind::RebaseTodo => "--rebase-todo-editor",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            EditorKind::Core => "Edit message",
            EditorKind::RebaseMessage => "Edit rebase message",
            EditorKind::RebaseTodo => "Edit rebase todo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    Main { path: Option<PathBuf> },
    Askpass { prompt: String },
    Editor { kind: EditorKind, path: PathBuf },
    Help,
    Version,
    Copyright,
    UpdateHelper,
}

pub fn parse_args<I, S>(args: I, launch_as_askpass: bool) -> Result<Cli, String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();

    // SSH_ASKPASS and Git's editors share the executable and the inherited
    // environment. A malformed explicit editor invocation must also fail here,
    // before either an authentication prompt or single-instance forwarding.
    for kind in [
        EditorKind::Core,
        EditorKind::RebaseMessage,
        EditorKind::RebaseTodo,
    ] {
        if args.first().is_some_and(|arg| arg == kind.flag()) {
            return parse_editor(kind, &mut args.into_iter().skip(1));
        }
    }
    if launch_as_askpass {
        let prompt = args
            .iter()
            .find(|arg| !arg.to_string_lossy().starts_with('-'))
            .map(|arg| arg.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Password:".to_owned());
        return Ok(Cli::Askpass { prompt });
    }

    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Cli::Main { path: None });
    };
    let text = first.to_string_lossy();
    match text.as_ref() {
        "--help" | "-h" => Ok(Cli::Help),
        "--update-helper" if args.len() == 0 => Ok(Cli::UpdateHelper),
        "--copyright" => Ok(Cli::Copyright),
        "--version" | "-V" => Ok(Cli::Version),
        "--askpass" => {
            let prompt = args
                .next()
                .map(|arg| arg.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Password:".to_owned());
            Ok(Cli::Askpass { prompt })
        }
        "--" => {
            let path = args.next().map(PathBuf::from);
            if args.next().is_some() {
                return Err("expected one repository path".to_owned());
            }
            Ok(Cli::Main { path })
        }
        option if option.starts_with("--") || (option.starts_with('-') && option.len() > 1) => {
            Err(format!("unknown option `{option}`"))
        }
        _ => {
            if args.next().is_some() {
                return Err("expected one repository path".to_owned());
            }
            Ok(Cli::Main {
                path: Some(PathBuf::from(first)),
            })
        }
    }
}

/// CPUI forwards argv without the executable and the sender's working directory.
/// Hidden modes have already been handled by the launching process.
pub(crate) fn activation_path(args: &[OsString], cwd: &Path) -> Option<PathBuf> {
    match parse_args(args.iter().cloned(), false) {
        Ok(Cli::Main { path: Some(path) }) => Some(cwd.join(path)),
        _ => None,
    }
}

fn parse_editor<I>(kind: EditorKind, args: &mut I) -> Result<Cli, String>
where
    I: Iterator<Item = OsString>,
{
    let path = args
        .next()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| format!("{} requires a file path", kind.flag()))?;
    if args.next().is_some() {
        return Err(format!("{} accepts one file path", kind.flag()));
    }
    Ok(Cli::Editor {
        kind,
        path: PathBuf::from(path),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_main_modes() {
        assert_eq!(
            parse_args(Vec::<OsString>::new(), false),
            Ok(Cli::Main { path: None })
        );
        assert_eq!(
            parse_args(["/tmp/repo"], false),
            Ok(Cli::Main {
                path: Some(PathBuf::from("/tmp/repo"))
            })
        );
        assert_eq!(parse_args(["--help"], false), Ok(Cli::Help));
        assert_eq!(parse_args(["--copyright"], false), Ok(Cli::Copyright));
        assert_eq!(parse_args(["--version"], false), Ok(Cli::Version));
        assert!(parse_args(["--unknown"], false).is_err());
        assert!(parse_args(["/a", "/b"], false).is_err());
    }

    #[test]
    fn forwarded_paths_use_main_syntax_and_the_senders_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path().join("sender");
        let forwarded = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(OsString::from).collect();
            activation_path(&args, &cwd)
        };
        for name in ["普通 仓库", "-开发分支", "--help", "--core-editor", "-"] {
            assert_eq!(forwarded(&["--", name]), Some(cwd.join(name)));
        }
        assert_eq!(forwarded(&["普通 仓库"]), Some(cwd.join("普通 仓库")));
        assert_eq!(forwarded(&["./-开发分支"]), Some(cwd.join("-开发分支")));
        let absolute = tmp.path().join("other");
        assert_eq!(
            activation_path(&[absolute.clone().into_os_string()], &cwd),
            Some(absolute)
        );
        for args in [
            &[][..],
            &["--"],
            &["--help"],
            &["--version"],
            &["-开发分支"],
            &["--bad", "repo"],
            &["repo", "other"],
            &["--", "repo", "other"],
            &["--askpass", "prompt"],
            &["--core-editor", "message"],
        ] {
            assert_eq!(forwarded(args), None);
        }
    }

    #[test]
    fn environment_askpass_takes_prompt_from_ssh() {
        assert_eq!(
            parse_args(["Enter passphrase for key"], true),
            Ok(Cli::Askpass {
                prompt: "Enter passphrase for key".into()
            })
        );
        assert_eq!(
            parse_args(Vec::<OsString>::new(), true),
            Ok(Cli::Askpass {
                prompt: "Password:".into()
            })
        );
    }

    #[test]
    fn explicit_editors_take_priority_over_the_inherited_askpass_flag() {
        for kind in [
            EditorKind::Core,
            EditorKind::RebaseMessage,
            EditorKind::RebaseTodo,
        ] {
            let flag = kind.flag();
            assert_eq!(
                parse_args([flag, "message file"], true),
                Ok(Cli::Editor {
                    kind,
                    path: "message file".into()
                })
            );
            assert!(parse_args([flag], true).is_err());
            assert!(parse_args([flag, ""], true).is_err());
            assert!(parse_args([flag, "first", "second"], true).is_err());
        }
        assert_eq!(
            parse_args(["--askpass", "prompt"], true),
            Ok(Cli::Askpass {
                prompt: "prompt".into()
            })
        );
    }

    #[test]
    fn real_git_editors_inherit_askpass_and_can_cancel() {
        use gitrill_git::{EditorMode, Git};
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repository with spaces");
        std::fs::create_dir(&root).unwrap();
        let hook = tmp.path().join("capture callback.sh");
        let capture = tmp.path().join("capture");
        std::fs::write(
            &hook,
            r#"#!/bin/sh
test "$#" -eq 2 && test -f "$2" || exit 2
printf '%s\000%s\000%s' "$GITRILL_LAUNCH_AS_ASKPASS" "$1" "$2" > "$GITRILL_CAPTURE"
exit 1
"#,
        )
        .unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o700)).unwrap();
        let git = Git::discover()
            .unwrap()
            .with_global_config(tmp.path().join("gitconfig"));
        let command = || {
            git.command(&root)
                .editor_executable(Some(hook.clone()))
                .env("GITRILL_CAPTURE", &capture)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
        };
        let run = |args: &[&str]| {
            command()
                .args(args.iter().copied())
                .run()
                .unwrap()
                .into_success()
                .unwrap()
        };
        run(&["init", "-q"]);
        std::fs::write(root.join("base.txt"), "base\n").unwrap();
        run(&["add", "base.txt"]);
        run(&["commit", "-m", "base"]);
        let original = run(&["rev-parse", "HEAD"]);
        for (mode, kind, args) in [
            (
                EditorMode::Core,
                EditorKind::Core,
                &["commit", "--allow-empty"][..],
            ),
            (
                EditorMode::Rebase,
                EditorKind::RebaseMessage,
                &["commit", "--allow-empty"],
            ),
            (
                EditorMode::Rebase,
                EditorKind::RebaseTodo,
                &["rebase", "-i", "--root"],
            ),
        ] {
            let output = command()
                .editor(mode)
                .args(args.iter().copied())
                .run()
                .unwrap();
            assert!(!output.success);
            let record = std::fs::read_to_string(&capture).unwrap();
            std::fs::remove_file(&capture).unwrap();
            let parts: Vec<_> = record.split('\0').collect();
            assert_eq!(parts[0], "1");
            assert_eq!(
                parse_args(parts[1..].iter().copied(), parts[0] == "1"),
                Ok(Cli::Editor {
                    kind,
                    path: parts[2].into()
                })
            );
            assert_eq!(run(&["rev-parse", "HEAD"]), original);
        }
    }

    #[test]
    fn editor_modes_require_a_path() {
        assert_eq!(
            parse_args(["--core-editor", "/tmp/COMMIT_EDITMSG"], false),
            Ok(Cli::Editor {
                kind: EditorKind::Core,
                path: PathBuf::from("/tmp/COMMIT_EDITMSG"),
            })
        );
        assert_eq!(
            parse_args(["--rebase-todo-editor", "/tmp/git-rebase-todo"], false),
            Ok(Cli::Editor {
                kind: EditorKind::RebaseTodo,
                path: PathBuf::from("/tmp/git-rebase-todo"),
            })
        );
        assert!(parse_args(["--rebase-message-editor"], false).is_err());
    }
}
