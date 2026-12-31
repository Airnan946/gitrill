//! Repository file watching with coalesced refresh scopes.
//!
//! The watcher follows SourceGit's model: changes inside the worktree mark worktree changes,
//! changes inside the Git directory are classified into refs/tags/stashes/index/config scopes,
//! and a debounce window merges bursts of events into one notification.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gitrill_git::RepoInfo;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

mod debounce;

pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefreshScope(u16);

impl RefreshScope {
    pub const EMPTY: Self = Self(0);
    pub const WORKING_COPY: Self = Self(1 << 0);
    pub const BRANCHES: Self = Self(1 << 1);
    pub const TAGS: Self = Self(1 << 2);
    pub const STASHES: Self = Self(1 << 3);
    pub const SUBMODULES: Self = Self(1 << 4);
    pub const WORKTREES: Self = Self(1 << 5);
    pub const CONFIG: Self = Self(1 << 6);
    pub const GIT_DIR: Self = Self(1 << 7);
    pub const ALL: Self = Self(0x00ff);

    pub const fn empty() -> Self {
        Self::EMPTY
    }

    pub const fn all() -> Self {
        Self::ALL
    }

    pub const fn bits(self) -> u16 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl std::ops::BitOr for RefreshScope {
    type Output = RefreshScope;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for RefreshScope {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchError(String);

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WatchError {}

/// A quick, non-blocking wake-up. Callbacks run on the shared debounce thread.
pub type NotifyCallback = Arc<dyn Fn() + Send + Sync>;

/// Watches a repository's working tree and Git directory.
///
/// Native events are classified immediately. A shared clock publishes the combined
/// scope for [`drain`](Self::drain) and invokes the optional wake-up callback.
pub struct RepositoryWatcher {
    registration: debounce::Registration,
    _watcher: RecommendedWatcher,
}

impl RepositoryWatcher {
    pub fn new(repo: &RepoInfo, debounce: Duration) -> Result<Self, WatchError> {
        Self::with_notify(repo, debounce, None)
    }

    pub fn with_notify(
        repo: &RepoInfo,
        debounce: Duration,
        on_change: Option<NotifyCallback>,
    ) -> Result<Self, WatchError> {
        let common = common_dir(&repo.git_dir)?;
        let registration = debounce::Registration::new(debounce, on_change)?;
        let record = registration.sender();
        let shared = common.clone();
        let root = repo.root.clone();
        let git_dir = repo.git_dir.clone();
        let error = |e: notify::Error| WatchError(e.to_string());
        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            record(result.map_or(RefreshScope::ALL, |event| {
                classify_event(&event, &git_dir, &shared, &root)
            }));
        })
        .map_err(error)?;
        // A linked gitdir normally sits inside the common directory.
        let mut roots = [&repo.root, &repo.git_dir, &common];
        roots.sort_by_key(|dir| dir.components().count());
        for (i, root) in roots.iter().enumerate() {
            if !roots[..i].iter().any(|parent| root.starts_with(parent)) {
                watcher
                    .watch(root, RecursiveMode::Recursive)
                    .map_err(error)?;
            }
        }
        Ok(Self {
            registration,
            _watcher: watcher,
        })
    }

    /// Takes all refresh scopes queued since the last call, combined with bitwise OR.
    pub fn drain(&self) -> RefreshScope {
        self.registration.drain()
    }
}

fn common_dir(git_dir: &Path) -> Result<PathBuf, WatchError> {
    let raw = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(git_dir.to_owned()),
        Err(e) => return Err(WatchError(e.to_string())),
    };
    git_dir
        .join(raw.trim_end_matches(['\r', '\n']))
        .canonicalize()
        .map_err(|e| WatchError(e.to_string()))
}

fn classify_event(event: &Event, git_dir: &Path, common: &Path, root: &Path) -> RefreshScope {
    if event.need_rescan() || event.paths.is_empty() {
        return RefreshScope::ALL;
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return RefreshScope::empty();
    }
    let mut scope = RefreshScope::empty();
    for path in &event.paths {
        let base = if !path.starts_with(git_dir) && path.starts_with(common) {
            common
        } else {
            git_dir
        };
        // ReadDirectoryChangesW reports changes to the info directory itself
        // on Git reads. Its child events still carry the actual file changes.
        if cfg!(windows)
            && event.kind == EventKind::Modify(notify::event::ModifyKind::Any)
            && path.strip_prefix(base) == Ok(Path::new("info"))
        {
            continue;
        }
        scope |= classify_repo_path(path, base, Some(root));
    }
    scope
}

/// Classifies one changed filesystem path into a refresh scope.
pub fn classify_path(path: &Path, git_dir: &Path) -> RefreshScope {
    classify_repo_path(path, git_dir, None)
}

fn classify_repo_path(path: &Path, git_dir: &Path, root: Option<&Path>) -> RefreshScope {
    if let Ok(relative) = path.strip_prefix(git_dir) {
        return classify_git_dir_path(relative);
    }
    match path.file_name().and_then(|name| name.to_str()) {
        Some(".git") => RefreshScope::ALL,
        // Git reads identities from the worktree root, even in a linked
        // checkout. Without a known root, invalidate conservatively.
        Some(name)
            if name.eq_ignore_ascii_case(".mailmap")
                && (root.is_none() || path.parent() == root) =>
        {
            RefreshScope::CONFIG | RefreshScope::WORKING_COPY
        }
        Some(".gitmodules") => RefreshScope::SUBMODULES | RefreshScope::WORKING_COPY,
        _ => RefreshScope::WORKING_COPY,
    }
}

fn classify_git_dir_path(relative: &Path) -> RefreshScope {
    let relative = relative.to_string_lossy().replace('\\', "/");
    let relative = relative.trim_end_matches('/');
    if relative.is_empty() {
        return RefreshScope::ALL;
    }
    if relative.ends_with(".lock")
        || relative.starts_with("lfs/")
        || relative.contains("/lfs/")
        || relative.starts_with("fsmonitor--daemon")
    {
        return RefreshScope::empty();
    }
    if relative == "config" {
        return RefreshScope::CONFIG;
    }
    if relative == "index" || relative == "objects" || relative.starts_with("objects/") {
        return RefreshScope::WORKING_COPY;
    }
    if relative == "packed-refs" {
        return RefreshScope::BRANCHES | RefreshScope::TAGS;
    }
    if relative == "reftable" || relative.starts_with("reftable/") {
        return RefreshScope::BRANCHES | RefreshScope::TAGS | RefreshScope::STASHES;
    }
    if relative == "refs" {
        return RefreshScope::BRANCHES | RefreshScope::TAGS | RefreshScope::STASHES;
    }
    if relative == "refs/heads"
        || relative.starts_with("refs/heads/")
        || relative == "refs/remotes"
        || relative.starts_with("refs/remotes/")
        || relative == "HEAD"
        || relative == "BISECT_START"
    {
        return RefreshScope::BRANCHES;
    }
    if relative == "refs/tags"
        || relative.starts_with("refs/tags/")
        || relative == "logs/refs/tags"
        || relative.starts_with("logs/refs/tags/")
    {
        return RefreshScope::TAGS;
    }
    if relative == "refs/stash"
        || relative.starts_with("refs/stash/")
        || relative == "logs/refs/stash"
        || relative.starts_with("logs/refs/stash/")
    {
        return RefreshScope::STASHES;
    }
    if relative == "worktrees" || relative.starts_with("worktrees/") {
        return RefreshScope::WORKTREES | RefreshScope::BRANCHES;
    }
    if relative == "modules" || relative.starts_with("modules/") {
        return RefreshScope::SUBMODULES | RefreshScope::WORKING_COPY;
    }
    if relative == "MERGE_HEAD" || relative == "AUTO_MERGE" {
        return RefreshScope::SUBMODULES | RefreshScope::WORKING_COPY;
    }
    if relative == "logs" || relative.starts_with("logs/") {
        return RefreshScope::BRANCHES | RefreshScope::TAGS | RefreshScope::STASHES;
    }
    RefreshScope::GIT_DIR
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    #[test]
    fn info_directory_noise_does_not_hide_children_or_removals() {
        use notify::event::{ModifyKind, RemoveKind};
        let root = Path::new("repo");
        let dir = root.join(".git");
        let info = dir.join("info");
        let classify = |event: Event| classify_event(&event, &dir, &dir, root);
        let event = Event::new(EventKind::Modify(ModifyKind::Any)).add_path(info.clone());
        assert_eq!(classify(event.clone()).is_empty(), cfg!(windows));
        assert_eq!(
            classify(event.add_path(info.join("exclude"))),
            RefreshScope::GIT_DIR
        );
        assert_eq!(
            classify(Event::new(EventKind::Remove(RemoveKind::Any)).add_path(info)),
            RefreshScope::GIT_DIR
        );
    }

    #[test]
    fn classifies_git_dir_and_worktree_paths() {
        let git_dir = Path::new("/tmp/repo/.git");
        let head = classify_path(&git_dir.join("refs/heads/main"), git_dir);
        assert!(head.contains(RefreshScope::BRANCHES));
        assert_eq!(
            classify_path(&git_dir.join("refs/heads"), git_dir),
            RefreshScope::BRANCHES
        );
        assert_eq!(
            classify_path(&git_dir.join("refs/tags/v1"), git_dir),
            RefreshScope::TAGS
        );
        assert_eq!(
            classify_path(&git_dir.join("refs/stash"), git_dir),
            RefreshScope::STASHES
        );
        assert_eq!(
            classify_path(&git_dir.join("index"), git_dir),
            RefreshScope::WORKING_COPY
        );
        assert_eq!(
            classify_path(&git_dir.join("config"), git_dir),
            RefreshScope::CONFIG
        );
        assert_eq!(classify_path(git_dir, git_dir), RefreshScope::ALL);
        assert_eq!(
            classify_path(Path::new("/tmp/repo/.mailmap"), git_dir),
            RefreshScope::CONFIG | RefreshScope::WORKING_COPY
        );
        assert_eq!(
            classify_repo_path(
                Path::new("/tmp/repo/sub/.mailmap"),
                git_dir,
                Some(Path::new("/tmp/repo"))
            ),
            RefreshScope::WORKING_COPY
        );
        assert!(classify_path(&git_dir.join("refs/heads/main.lock"), git_dir).is_empty());
        assert_eq!(
            classify_path(Path::new("/tmp/repo/src/main.rs"), git_dir),
            RefreshScope::WORKING_COPY
        );
        assert_eq!(
            classify_path(Path::new("/tmp/repo/.gitmodules"), git_dir),
            RefreshScope::SUBMODULES | RefreshScope::WORKING_COPY
        );
    }

    #[test]
    fn missing_paths_and_native_queue_overflow_always_request_a_full_refresh() {
        let git_dir = Path::new("/repo/.git");
        let event = Event::new(EventKind::Any);
        assert_eq!(
            classify_event(&event, git_dir, git_dir, Path::new("/repo")),
            RefreshScope::ALL
        );
        let event = event
            .add_path(git_dir.join("config"))
            .set_flag(notify::event::Flag::Rescan);
        assert_eq!(
            classify_event(&event, git_dir, git_dir, Path::new("/repo")),
            RefreshScope::ALL
        );
    }

    #[test]
    fn scope_combines_and_checks_bits() {
        let mut scope = RefreshScope::BRANCHES;
        scope |= RefreshScope::TAGS;
        assert!(scope.contains(RefreshScope::BRANCHES));
        assert!(scope.contains(RefreshScope::TAGS));
        assert!(!scope.contains(RefreshScope::WORKING_COPY));
        assert!(RefreshScope::ALL.contains(scope));
        assert!(RefreshScope::empty().is_empty());
        assert!(!RefreshScope::empty().contains(RefreshScope::GIT_DIR));
    }

    struct TempRepo {
        _dir: tempfile::TempDir,
        root: PathBuf,
        gitconfig: PathBuf,
    }

    impl TempRepo {
        fn new() -> TempRepo {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            let gitconfig = dir.path().join("gitconfig");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(&gitconfig, "").unwrap();
            let repo = TempRepo {
                _dir: dir,
                root,
                gitconfig,
            };
            repo.run(&["init"]);
            repo.run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
            repo
        }

        fn run(&self, args: &[&str]) {
            let output = std::process::Command::new("git")
                .current_dir(&self.root)
                .env("GIT_CONFIG_GLOBAL", &self.gitconfig)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "-c",
                    "user.name=Test User",
                    "-c",
                    "user.email=test@example.com",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .expect("git must be installed");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    fn wait_for(watcher: &RepositoryWatcher, wanted: RefreshScope) -> RefreshScope {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut seen = RefreshScope::empty();
        while std::time::Instant::now() < deadline {
            seen |= watcher.drain();
            if seen.contains(wanted) {
                return seen;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("expected {wanted:?}, saw {seen:?}");
    }

    #[test]
    fn linked_watcher_observes_shared_refs_and_local_files() {
        let repo = TempRepo::new();
        repo.run(&["commit", "--allow-empty", "-m", "base"]);
        let holder = tempfile::tempdir().unwrap();
        let linked = holder.path().join("linked");
        repo.run(&["worktree", "add", "--detach", linked.to_str().unwrap()]);
        let info = gitrill_git::Git::discover().unwrap().open(&linked).unwrap();
        let watcher = RepositoryWatcher::new(&info, Duration::from_millis(30)).unwrap();
        repo.run(&["branch", "elsewhere"]);
        wait_for(&watcher, RefreshScope::BRANCHES);
        std::fs::write(linked.join("change"), "work").unwrap();
        wait_for(&watcher, RefreshScope::WORKING_COPY);
        std::fs::write(linked.join(".mailmap"), "# mapping").unwrap();
        wait_for(&watcher, RefreshScope::CONFIG | RefreshScope::WORKING_COPY);
    }

    #[test]
    fn watcher_reports_worktree_and_branch_changes() {
        let repo = TempRepo::new();
        repo.run(&["commit", "--allow-empty", "-m", "Initial"]);
        let git = gitrill_git::Git::discover().unwrap();
        let info = git.open(&repo.root).unwrap();

        let woken = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&woken);
        let watcher = RepositoryWatcher::with_notify(
            &info,
            Duration::from_millis(60),
            Some(Arc::new(move || flag.store(true, Ordering::SeqCst))),
        )
        .unwrap();

        std::fs::write(repo.root.join("file.txt"), "hello").unwrap();
        let scope = wait_for(&watcher, RefreshScope::WORKING_COPY);
        assert!(scope.contains(RefreshScope::WORKING_COPY));
        assert!(woken.load(Ordering::SeqCst));

        repo.run(&["branch", "feature"]);
        let scope = wait_for(&watcher, RefreshScope::BRANCHES);
        assert!(scope.contains(RefreshScope::BRANCHES));
    }
}
