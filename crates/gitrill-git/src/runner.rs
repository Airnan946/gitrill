//! Git executable discovery and safe subprocess execution.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::cancel::CancelToken;
use crate::error::GitError;

pub const MIN_GIT_VERSION: (u32, u32, u32) = (2, 25, 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone)]
pub struct Git {
    program: PathBuf,
    version: GitVersion,
    trusted: std::collections::BTreeSet<PathBuf>,
    /// Overrides `GIT_CONFIG_GLOBAL` for isolated tests/tools.
    global_config: Option<PathBuf>,
    default_ssh_key: Option<PathBuf>,
    default_credential_helper: Option<String>,
    cancel: Option<CancelToken>,
}

impl fmt::Debug for Git {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Git")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// Run a captured background command without creating a console on Windows.
pub fn background_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let command = Command::new(program);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let mut command = command;
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    command
}

impl Git {
    /// Finds `git` (`GITRILL_GIT_PATH` first, then `PATH`) and verifies its version.
    pub fn discover() -> Result<Git, GitError> {
        let program = match std::env::var_os("GITRILL_GIT_PATH") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => find_in_path().ok_or(GitError::NotFound)?,
        };
        Git::from_program(program)
    }

    /// Validates a specific executable as Git.
    pub fn from_program(program: impl Into<PathBuf>) -> Result<Git, GitError> {
        let program = program.into();
        let output = background_command(&program)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    GitError::NotFound
                } else {
                    GitError::Io(format!("failed to run `{}`: {err}", program.display()))
                }
            })?;
        if !output.status.success() {
            return Err(GitError::Io(format!(
                "`{} --version` exited with {}",
                program.display(),
                output.status
            )));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let version = parse_version(&text)
            .ok_or_else(|| GitError::Io("unrecognized git version output".into()))?;
        if (version.major, version.minor, version.patch) < MIN_GIT_VERSION {
            return Err(GitError::VersionTooOld {
                found: version.to_string(),
                minimum: "2.25.1",
            });
        }
        Ok(Git {
            program,
            version,
            trusted: Default::default(),
            global_config: None,
            default_ssh_key: None,
            default_credential_helper: None,
            cancel: None,
        })
    }

    /// Session-only ownership exceptions. Git checks the exact root, even from a subfolder.
    pub fn with_trusted_directories(mut self, roots: std::collections::BTreeSet<PathBuf>) -> Self {
        self.trusted = roots;
        self
    }

    /// Uses `path` as Git's global config and ignores the system config.
    pub fn with_global_config(mut self, path: impl Into<PathBuf>) -> Self {
        self.global_config = Some(path.into());
        self
    }

    /// Applies an SSH identity file to every command unless a remote overrides it.
    pub fn with_ssh_key(mut self, key: Option<PathBuf>) -> Self {
        self.default_ssh_key = key;
        self
    }

    /// Applies a `credential.helper` override to every command.
    pub fn with_credential_helper(mut self, helper: Option<String>) -> Self {
        self.default_credential_helper = helper;
        self
    }

    /// Applies cancellation to all commands in a multi-step background read.
    pub fn with_cancel(mut self, token: CancelToken) -> Self {
        self.cancel = Some(token);
        self
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(CancelToken::is_cancelled)
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    pub fn version(&self) -> GitVersion {
        self.version
    }

    /// Older Git ignores GIT_CONFIG_GLOBAL. Explicitly select an override
    /// for config reads and writes so they cannot fall back to HOME.
    pub(crate) fn global_config_command(&self, directory: PathBuf) -> GitCommand {
        let command = self.command(directory).arg("config");
        let override_path = self
            .global_config
            .clone()
            .or_else(|| std::env::var_os("GIT_CONFIG_GLOBAL").map(PathBuf::from));
        match override_path {
            Some(path) => command.arg("--file").arg(path),
            None => command.arg("--global"),
        }
    }

    /// Begins a command whose working directory is `working_directory`.
    pub fn command(&self, working_directory: impl Into<PathBuf>) -> GitCommand {
        GitCommand {
            git: self.clone(),
            working_directory: working_directory.into(),
            input: None,
            args: Vec::new(),
            env: Vec::new(),
            editor: EditorMode::Core,
            editor_exe: std::env::current_exe().ok(),
            ssh_key: self.default_ssh_key.clone(),
            credential_helper: self.default_credential_helper.clone(),
            monitor: None,
            cancel: self.cancel.clone(),
        }
    }
}

fn find_in_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let names: &[&str] = if cfg!(windows) {
        &["git.exe", "git"]
    } else {
        &["git"]
    };
    for dir in std::env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn parse_version(text: &str) -> Option<GitVersion> {
    let rest = text.trim().strip_prefix("git version ")?;
    let mut parts = rest.split(|ch: char| !ch.is_ascii_digit());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some(GitVersion {
        major,
        minor,
        patch,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorMode {
    None,
    /// `--core-editor`: commits, tag messages, etc.
    #[default]
    Core,
    /// Rebase todo/message editing with the sequence editor.
    Rebase,
}

#[derive(Clone)]
pub struct GitCommand {
    pub(crate) monitor: Option<crate::CloneMonitor>,
    git: Git,
    working_directory: PathBuf,
    input: Option<Vec<u8>>,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    editor: EditorMode,
    editor_exe: Option<PathBuf>,
    ssh_key: Option<PathBuf>,
    credential_helper: Option<String>,
    cancel: Option<CancelToken>,
}

impl fmt::Debug for GitCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitCommand")
            .field("editor", &self.editor)
            .finish_non_exhaustive()
    }
}

impl GitCommand {
    /// Pipe input alongside both drains. Never include it in diagnostics.
    pub(crate) fn input(mut self, bytes: Vec<u8>) -> Self {
        self.input = Some(bytes);
        self
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn editor(mut self, mode: EditorMode) -> Self {
        self.editor = mode;
        self
    }

    pub(crate) fn unattended(mut self) -> Self {
        let mut ssh = self
            .ssh_key
            .as_deref()
            .map(ssh_command)
            .unwrap_or_else(|| OsString::from("ssh"));
        ssh.push(" -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=15");
        self.editor_exe = None;
        self.env("GIT_SSH_COMMAND", ssh)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "false")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "never")
            .args([
                "-c",
                "credential.interactive=false",
                "-c",
                "http.lowSpeedLimit=1",
                "-c",
                "http.lowSpeedTime=30",
            ])
    }

    pub fn editor_executable(mut self, exe: Option<PathBuf>) -> Self {
        self.editor_exe = exe;
        self
    }

    pub fn ssh_key(mut self, key: Option<PathBuf>) -> Self {
        self.ssh_key = key;
        self
    }

    pub fn credential_helper(mut self, helper: Option<String>) -> Self {
        self.credential_helper = helper;
        self
    }

    pub fn cancel_token(mut self, token: Option<CancelToken>) -> Self {
        self.cancel = token.or(self.cancel);
        self
    }

    /// Runs the command and captures stdout/stderr as UTF-8 (lossy).
    pub fn run(self) -> Result<GitOutput, GitError> {
        let (raw, operation) = self.execute(Capture::Bytes(None))?;
        let stdout = String::from_utf8_lossy(&raw.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&raw.stderr).into_owned();
        Ok(GitOutput {
            success: raw.code == Some(0),
            code: raw.code,
            stdout,
            stderr,
            operation,
        })
    }

    /// Runs the command and returns raw stdout bytes, for binary blobs/images.
    pub fn run_bytes(self) -> Result<GitBytesOutput, GitError> {
        self.read_bytes(None)
    }

    /// Capture at most the first `limit` bytes of stdout. The rest is drained
    /// so Git can finish and its exit status and read errors remain meaningful.
    /// A prefix alone does not indicate the original size of a blob.
    pub fn run_bytes_prefix(self, limit: usize) -> Result<GitBytesOutput, GitError> {
        self.read_bytes(Some(limit))
    }

    fn read_bytes(self, limit: Option<usize>) -> Result<GitBytesOutput, GitError> {
        let (raw, operation) = self.execute(Capture::Bytes(limit))?;
        Ok(GitBytesOutput {
            success: raw.code == Some(0),
            code: raw.code,
            stdout: raw.stdout,
            stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
            operation,
        })
    }

    /// Read-only walks may stop once a page is complete. This never signals
    /// cancellation to the owner, which still needs to deliver that page.
    pub(crate) fn visit_lines(
        self,
        mut visit: impl FnMut(&str) -> ControlFlow<()> + Send,
    ) -> Result<GitOutput, GitError> {
        let (raw, operation) = self.execute(Capture::Lines(&mut visit))?;
        Ok(GitOutput {
            success: raw.code == Some(0),
            code: raw.code,
            stdout: String::new(),
            stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
            operation,
        })
    }

    fn execute(self, capture: Capture<'_>) -> Result<(RawOutput, &'static str), GitError> {
        if self.cancel.as_ref().is_some_and(CancelToken::is_cancelled) {
            return Err(GitError::Cancelled);
        }
        let operation = crate::error::operation(&self.args);
        let mut command = background_command(&self.git.program);
        command.current_dir(&self.working_directory);
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());

        command.args(self.global_args());
        command.args(&self.args);

        // Git output parsing depends on a fixed, machine-readable locale.
        #[cfg(not(windows))]
        {
            command.env("LANG", "C");
            command.env("LC_ALL", "C");
        }

        if let Some(exe) = &self.editor_exe
            && let Some(exe) = exe.to_str()
        {
            command.env("SSH_ASKPASS", exe);
            command.env("SSH_ASKPASS_REQUIRE", "prefer");
            command.env("GITRILL_LAUNCH_AS_ASKPASS", "1");
        }
        if !cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_none() {
            command.env("DISPLAY", "required");
        }
        if let Some(key) = &self.ssh_key {
            command.env("GIT_SSH_COMMAND", ssh_command(key));
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        if let Some(global_config) = &self.git.global_config {
            command.env("GIT_CONFIG_GLOBAL", global_config);
            command.env("GIT_CONFIG_NOSYSTEM", "1");
        }

        let output = match (self.cancel, capture, self.input) {
            (None, Capture::Bytes(None), None) => run_plain(command),
            (token, capture, input) => run_cancellable(
                command,
                token.unwrap_or_default(),
                self.monitor,
                capture,
                input,
            ),
        }
        .map_err(|err| match err {
            RunError::Cancelled => GitError::Cancelled,
            RunError::Pipe(err) => GitError::Io(format!("git pipe failed: {err}")),
            RunError::Spawn(err) => GitError::Io(format!(
                "failed to run `{}` in `{}`: {err}",
                self.git.program.display(),
                self.working_directory.display()
            )),
            RunError::Wait(err) => GitError::Io(format!("failed to wait for git: {err}")),
        })?;
        Ok((output, operation))
    }

    fn global_args(&self) -> Vec<OsString> {
        let mut args = vec![
            OsString::from("--no-pager"),
            OsString::from("-c"),
            OsString::from("core.quotepath=off"),
        ];
        for root in &self.git.trusted {
            if self.working_directory.starts_with(root)
                && let Some(value) = crate::safe::exact_directory(root)
            {
                args.push("-c".into());
                args.push(format!("safe.directory={value}").into());
            }
        }
        if let Some(helper) = &self.credential_helper {
            args.push(OsString::from("-c"));
            args.push(OsString::from(format!("credential.helper={helper}")));
        }
        match self.editor {
            EditorMode::None => args.extend(editor_config(EditorMode::None, Path::new(""))),
            mode => {
                if let Some(exe) = &self.editor_exe {
                    args.extend(editor_config(mode, exe));
                }
            }
        }
        args
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    operation: &'static str,
}

impl fmt::Debug for GitOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitOutput")
            .field("operation", &self.operation)
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct GitBytesOutput {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    operation: &'static str,
}

impl fmt::Debug for GitBytesOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitBytesOutput")
            .field("operation", &self.operation)
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

impl GitBytesOutput {
    pub fn into_success(self) -> Result<Vec<u8>, GitError> {
        if self.success {
            Ok(self.stdout)
        } else {
            Err(GitError::command(self.operation, self.code, &self.stderr))
        }
    }
}

impl GitOutput {
    pub(crate) fn failure(&self) -> GitError {
        GitError::command(self.operation, self.code, &self.stderr)
    }

    pub fn into_success(self) -> Result<String, GitError> {
        if self.success {
            Ok(self.stdout)
        } else {
            Err(self.failure())
        }
    }
}

struct RawOutput {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

enum RunError {
    Cancelled,
    Spawn(io::Error),
    Pipe(io::Error),
    Wait(io::Error),
}

fn run_plain(mut command: Command) -> Result<RawOutput, RunError> {
    let output = command.output().map_err(RunError::Spawn)?;
    Ok(RawOutput {
        code: output.status.code(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

fn read_stdout(mut pipe: impl Read, stdout: &mut Vec<u8>, limit: Option<usize>) -> io::Result<()> {
    if let Some(limit) = limit {
        pipe.by_ref().take(limit as u64).read_to_end(stdout)?;
        io::copy(&mut pipe, &mut io::sink())?;
    } else {
        pipe.read_to_end(stdout)?;
    }
    Ok(())
}

enum Capture<'a> {
    Bytes(Option<usize>),
    Lines(&'a mut (dyn FnMut(&str) -> ControlFlow<()> + Send)),
}

impl Capture<'_> {
    fn read(self, pipe: impl Read, stdout: &mut Vec<u8>) -> io::Result<ControlFlow<()>> {
        match self {
            Self::Bytes(limit) => read_stdout(pipe, stdout, limit)?,
            Self::Lines(visit) => {
                let mut input = BufReader::with_capacity(64 * 1024, pipe);
                let mut line = Vec::new();
                while input.read_until(b'\n', &mut line)? != 0 {
                    if line.last() == Some(&b'\n') {
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                    }
                    if visit(&String::from_utf8_lossy(&line)).is_break() {
                        return Ok(ControlFlow::Break(()));
                    }
                    line.clear();
                }
            }
        }
        Ok(ControlFlow::Continue(()))
    }
}

fn run_cancellable(
    mut command: Command,
    token: CancelToken,
    monitor: Option<crate::CloneMonitor>,
    capture: Capture<'_>,
    input: Option<Vec<u8>>,
) -> Result<RawOutput, RunError> {
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    if token.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    #[cfg(windows)]
    let (mut child, job) = crate::job::Job::spawn(&mut command).map_err(RunError::Spawn)?;
    #[cfg(not(windows))]
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let stdout_pipe = child.stdout.take().expect("stdout is piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr is piped");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = thread::scope(|scope| {
        let readers = [
            thread::Builder::new().spawn_scoped(scope, || capture.read(stdout_pipe, &mut stdout)),
            thread::Builder::new().spawn_scoped(scope, || {
                if let Some(monitor) = monitor {
                    monitor.drain(stderr_pipe, &mut stderr)?;
                } else {
                    stderr_pipe.read_to_end(&mut stderr)?;
                }
                Ok(ControlFlow::Continue(()))
            }),
        ];
        let writer = input.map(|bytes| {
            let mut pipe = child.stdin.take().expect("stdin is piped");
            thread::Builder::new().spawn_scoped(scope, move || {
                pipe.write_all(&bytes)?;
                Ok(ControlFlow::Continue(()))
            })
        });
        let result = wait_for_output(&mut child, &token, readers, writer);
        if !matches!(result, Ok(ControlFlow::Continue(_))) {
            #[cfg(windows)]
            job.terminate();
            #[cfg(unix)]
            terminate_group(child.id());
            let _ = child.kill();
            child.wait().map_err(RunError::Wait)?;
        }
        result
    })?;
    if token.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    Ok(RawOutput {
        code: match code {
            ControlFlow::Continue(status) => status,
            ControlFlow::Break(()) => Some(0),
        },
        stdout,
        stderr,
    })
}

type Reader<'a> = thread::ScopedJoinHandle<'a, io::Result<ControlFlow<()>>>;

fn wait_for_output(
    child: &mut Child,
    token: &CancelToken,
    [out, err]: [io::Result<Reader<'_>>; 2],
    writer: Option<io::Result<Reader<'_>>>,
) -> Result<ControlFlow<(), Option<i32>>, RunError> {
    let mut pending = [
        Some(out.map_err(RunError::Pipe)?),
        Some(err.map_err(RunError::Pipe)?),
        writer.transpose().map_err(RunError::Pipe)?,
    ];
    loop {
        if token.is_cancelled() {
            return Err(RunError::Cancelled);
        }
        for reader in &mut pending {
            if reader.as_ref().is_some_and(Reader::is_finished) {
                let decision = reader
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| RunError::Pipe(io::Error::other("Git pipe worker stopped")))?
                    .map_err(RunError::Pipe)?;
                if decision.is_break() {
                    return Ok(ControlFlow::Break(()));
                }
            }
        }
        // A descendant may inherit a pipe after Git exits. Keep checking the
        // token and reserve the process group ID until both pipes are drained.
        if pending.iter().all(Option::is_none)
            && let Some(status) = child.try_wait().map_err(RunError::Wait)?
        {
            return Ok(ControlFlow::Continue(status.code()));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn terminate_group(pid: u32) {
    // SAFETY: We created this group and have not reaped its leader. The
    // negative PID targets only that group, including helpers holding pipes.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    thread::sleep(Duration::from_millis(20));
    // SAFETY: The leader still reserves the same group ID. A helper may
    // ignore SIGTERM or have inherited an ignored signal disposition.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}

fn ssh_command(key: &Path) -> OsString {
    let mut value = OsString::from("ssh -i ");
    value.push(quote_for_shell(key));
    value.push(OsString::from(" -o AddKeysToAgent=yes"));
    value
}

/// Quotes an executable path for the shell Git uses to run `core.editor`/`sequence.editor`.
pub fn quote_for_shell(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// Returns the extra arguments Git would see for an editor mode, exposed for tests.
pub fn editor_config(mode: EditorMode, exe: &Path) -> Vec<OsString> {
    let quoted = quote_for_shell(exe);
    match mode {
        EditorMode::None => vec![OsString::from("-c"), OsString::from("core.editor=true")],
        EditorMode::Core => vec![
            OsString::from("-c"),
            OsString::from(format!("core.editor={quoted} --core-editor")),
        ],
        EditorMode::Rebase => vec![
            OsString::from("-c"),
            OsString::from(format!("core.editor={quoted} --rebase-message-editor")),
            OsString::from("-c"),
            OsString::from(format!("sequence.editor={quoted} --rebase-todo-editor")),
            OsString::from("-c"),
            OsString::from("rebase.abbreviateCommands=true"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_discard_arguments_environment_and_untrusted_output() {
        const MARKER: &str = "TEST_SENTINEL";
        let git = Git::discover()
            .unwrap()
            .with_credential_helper(Some(MARKER.into()));
        let command = git.command(".").arg(MARKER).env("TOKEN", MARKER);
        assert!(!format!("{git:?} {command:?}").contains(MARKER));
        let output = GitOutput {
            success: false,
            code: Some(128),
            operation: crate::error::operation(&[
                "-c".into(),
                format!("credential.helper={MARKER}").into(),
                "fetch".into(),
                format!("https://user:{MARKER}@example.invalid/?token={MARKER}").into(),
            ]),
            stdout: MARKER.into(),
            stderr: format!(
                "fatal: Authentication failed for {MARKER}\n{}",
                MARKER.repeat(2000)
            ),
        };
        let bytes = GitBytesOutput {
            success: false,
            code: None,
            operation: crate::error::operation(&[
                "--literal-pathspecs".into(),
                "submodule".into(),
                MARKER.into(),
            ]),
            stdout: MARKER.as_bytes().to_vec(),
            stderr: format!("-----BEGIN PRIVATE KEY-----\n{MARKER}\n-----END PRIVATE KEY-----"),
        };
        assert!(!format!("{output:?} {bytes:?}").contains(MARKER));
        for (error, expected) in [
            (
                output.into_success().unwrap_err(),
                &["fetch", "128", "Authentication"][..],
            ),
            (bytes.into_success().unwrap_err(), &["submodule"][..]),
        ] {
            assert!(!format!("{error:?} {error}").contains(MARKER));
            let summary = error.to_string();
            assert!(summary.len() <= 256);
            assert!(expected.iter().all(|part| summary.contains(part)));
        }
    }

    #[test]
    fn byte_prefix_checks_for_read_errors_in_discarded_output() {
        struct BrokenPipe;
        impl Read for BrokenPipe {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
        let source = io::repeat(0xff).take(2 * 1024 * 1024).chain(BrokenPipe);
        let mut bytes = Vec::new();
        let error = read_stdout(source, &mut bytes, Some(3)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(bytes, [0xff; 3]);
    }

    #[test]
    fn streamed_lines_handle_boundaries_and_an_unterminated_final_record() {
        let long = "x".repeat(70_000);
        let input = format!("first\r\n{long}\n\nlast");
        let mut rows = Vec::new();
        let mut output = Vec::new();
        let state = Capture::Lines(&mut |line| {
            rows.push(line.to_owned());
            ControlFlow::Continue(())
        })
        .read(input.as_bytes(), &mut output)
        .unwrap();
        assert!(state.is_continue());
        assert!(output.is_empty());
        assert_eq!(rows, ["first", long.as_str(), "", "last"]);
    }

    #[test]
    fn parses_versions() {
        assert_eq!(
            parse_version("git version 2.54.0 (Apple Git-157)\n"),
            Some(GitVersion {
                major: 2,
                minor: 54,
                patch: 0
            })
        );
        assert_eq!(
            parse_version("git version 2.25.1"),
            Some(GitVersion {
                major: 2,
                minor: 25,
                patch: 1
            })
        );
        assert_eq!(parse_version("not a version"), None);
    }

    #[test]
    fn editor_configs_point_back_to_this_binary() {
        let (exe, expected) = if cfg!(windows) {
            (
                Path::new(r"C:\Program Files\GitRill\gitrill.exe"),
                r#"core.editor="C:\Program Files\GitRill\gitrill.exe" --core-editor"#,
            )
        } else {
            (
                Path::new("/tmp/GitRill App/gitrill"),
                "core.editor='/tmp/GitRill App/gitrill' --core-editor",
            )
        };
        let core = editor_config(EditorMode::Core, exe);
        assert_eq!(core.len(), 2);
        assert_eq!(core[1], expected);
        let rebase = editor_config(EditorMode::Rebase, exe);
        assert!(
            rebase
                .iter()
                .any(|arg| arg == "rebase.abbreviateCommands=true")
        );
        assert!(
            rebase
                .iter()
                .any(|arg| { arg.to_string_lossy().ends_with("--rebase-todo-editor") })
        );
    }
}

#[test]
fn cancellation_stops_descendants_holding_pipes() {
    use std::net::TcpListener;
    let probe = || {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "runner::cancellation_stops_descendants_holding_pipes",
        ]);
        command
    };
    if let Some(dir) = std::env::var_os("GITRILL_TEST_CHILD_DIR") {
        let orphan = std::env::var_os("GITRILL_TEST_PARENT_EXITS").is_some();
        if std::env::var_os("GITRILL_TEST_GRANDCHILD").is_some() {
            #[cfg(unix)]
            if orphan {
                // Exercise escalation in the isolated descendant, never in the test runner.
                #[allow(unsafe_code)]
                // SAFETY: SIG_IGN is a valid disposition for SIGTERM.
                unsafe {
                    libc::signal(libc::SIGTERM, libc::SIG_IGN);
                }
            }
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            std::fs::write(
                Path::new(&dir).join("ready"),
                listener.local_addr().unwrap().to_string(),
            )
            .unwrap();
            thread::sleep(Duration::from_secs(3));
        } else {
            let mut child = probe().env("GITRILL_TEST_GRANDCHILD", "1").spawn().unwrap();
            if orphan {
                // Deliberately leave the grandchild holding both pipes after the leader exits.
                std::process::exit(0);
            }
            child.wait().unwrap();
        }
        return;
    }

    for orphan in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let mut command = probe();
        command
            .env("GITRILL_TEST_CHILD_DIR", tmp.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if orphan {
            command.env("GITRILL_TEST_PARENT_EXITS", "1");
        }
        let token = CancelToken::new();
        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                matches!(
                    run_cancellable(
                        command,
                        token.clone(),
                        None,
                        Capture::Bytes(orphan.then_some(0)),
                        Some(vec![0; 1024 * 1024]),
                    ),
                    Err(RunError::Cancelled)
                )
            });
            let ready = tmp.path().join("ready");
            let address = (0..500)
                .find_map(|_| {
                    thread::sleep(Duration::from_millis(10));
                    std::fs::read_to_string(&ready)
                        .ok()
                        .filter(|s| !s.is_empty())
                })
                .expect("grandchild did not start");
            if orphan {
                thread::sleep(Duration::from_millis(100));
            }
            let start = std::time::Instant::now();
            token.cancel();
            token.cancel();
            let failed = worker.join().unwrap();
            eprintln!(
                "parent exited first={orphan}, cancellation took {:?}",
                start.elapsed()
            );
            assert!(failed, "cancellation must not report a successful command");
            assert!(start.elapsed() < Duration::from_secs(1));
            // Rebinding proves the holder was torn down, rather than leaving a detached reader.
            TcpListener::bind(address).expect("descendant is still alive");
        });
    }
}

#[cfg(windows)]
#[test]
#[allow(unsafe_code)]
fn background_commands_have_no_console() {
    const PROBE: &str = "GITRILL_TEST_CONSOLE_PROBE";
    if std::env::var_os(PROBE).is_some() {
        // SAFETY: GetConsoleWindow takes no arguments and returns a borrowed handle.
        let window = unsafe { windows_sys::Win32::System::Console::GetConsoleWindow() };
        assert!(window.is_null(), "unexpected console window");
        println!("console probe completed");
        return;
    }
    for cancellable in [false, true] {
        let mut command = background_command(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "runner::background_commands_have_no_console",
                "--nocapture",
            ])
            .env(PROBE, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = if cancellable {
            run_cancellable(
                command,
                CancelToken::new(),
                None,
                Capture::Bytes(None),
                None,
            )
        } else {
            run_plain(command)
        }
        .unwrap_or_else(|_| panic!("could not launch console probe"));
        assert_eq!(
            output.code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("console probe completed"));
    }
}
