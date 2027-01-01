//! User preferences persisted as JSON.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateRoute {
    #[default]
    Auto,
    Github,
    #[serde(rename = "gh-proxy")]
    GhProxy,
    // Preserve existing user-defined routes until the user selects a preset.
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitProgram {
    /// Respect GITRILL_GIT_PATH for existing installations and launchers.
    #[default]
    #[serde(alias = "default")]
    System,
    File(PathBuf),
}

impl GitProgram {
    pub fn resolve(&self) -> Result<gitrill_git::Git, gitrill_git::GitError> {
        use gitrill_git::{Git, GitError};
        match self {
            Self::System => Git::discover(),
            Self::File(path) if path.is_absolute() && path.is_file() => Git::from_program(path),
            Self::File(_) => Err(GitError::NotFound),
        }
    }
}

pub const APP_DIR_NAME: &str = "gitrill";
pub const PREFERENCES_FILE: &str = "preferences.json";
pub const MAX_RECENT_OPENED: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearancePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CustomAction {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkspaceGroup {
    #[serde(default)]
    pub clone_dir: Option<PathBuf>,
    pub name: String,
    pub repos: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    #[default]
    YmdSlash,
    YmdDot,
    YmdDash,
    MdySlash,
    MdyDot,
    MdyDash,
    DmySlash,
    DmyDot,
    DmyDash,
    MonthDayYear,
    DayMonthYear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub git_program: GitProgram,
    pub appearance: AppearancePreference,
    /// BCP 47 language tag; `None` follows the system language.
    pub language: Option<String>,
    pub date_format: DateFormat,
    pub clock_24h: bool,
    /// Default SSH identity file applied to Git commands.
    pub ssh_key: Option<String>,
    /// Default `credential.helper` applied to Git commands.
    pub credential_helper: Option<String>,
    /// Sign commits with `git commit -S` using `signing_key` when set.
    pub sign_commits: bool,
    /// Signing key id/path passed to `git commit -S<key>`.
    pub signing_key: Option<String>,
    /// Issue URL template supporting `{branch}`, `{sha}` and `{short_sha}`.
    pub issue_url_template: Option<String>,
    /// PR URL template supporting `{branch}`, `{sha}` and `{short_sha}`.
    pub pr_url_template: Option<String>,
    /// User-defined shell actions shown in the Custom Actions dialog.
    pub custom_actions: Vec<CustomAction>,
    /// Named repository groups shown on the Welcome page.
    pub workspaces: Vec<WorkspaceGroup>,
    /// Repositories returned to the default group must outlive the bounded recent list.
    pub default_repos: std::collections::BTreeSet<PathBuf>,
    pub pinned_branches: std::collections::BTreeMap<PathBuf, std::collections::BTreeSet<String>>,
    pub clone_parent: Option<PathBuf>,
    pub favorites: std::collections::BTreeSet<PathBuf>,
    pub auto_fetch: bool,
    pub auto_update_check: bool,
    pub update_route: UpdateRoute,
    pub update_proxy: String,
    pub split_diff: bool,
    pub wrap_code: bool,
    pub shortcuts: std::collections::BTreeMap<String, String>,
    pub avatar_folder: Option<PathBuf>,
    pub recent_repos: Vec<PathBuf>,
    /// Transitional builds saved a separate, opens-only list. Prefer it once.
    #[serde(default, rename = "recent_opened", skip_serializing)]
    pub legacy_opened: Option<Vec<PathBuf>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            git_program: GitProgram::System,
            appearance: AppearancePreference::System,
            language: None,
            date_format: DateFormat::default(),
            clock_24h: true,
            ssh_key: None,
            credential_helper: None,
            sign_commits: false,
            signing_key: None,
            issue_url_template: None,
            pr_url_template: None,
            custom_actions: Vec::new(),
            workspaces: Vec::new(),
            default_repos: Default::default(),
            pinned_branches: Default::default(),
            clone_parent: None,
            favorites: Default::default(),
            auto_fetch: false,
            auto_update_check: true,
            update_route: UpdateRoute::Auto,
            update_proxy: String::new(),
            split_diff: false,
            wrap_code: false,
            shortcuts: Default::default(),
            avatar_folder: None,
            recent_repos: Vec::new(),
            legacy_opened: None,
        }
    }
}

impl Preferences {
    pub fn group_index(&self, root: &Path) -> Option<usize> {
        self.workspaces
            .iter()
            .position(|g| g.repos.iter().any(|p| p == root))
    }

    pub fn move_to_group(&mut self, root: &Path, index: Option<usize>) {
        for group in &mut self.workspaces {
            group.repos.retain(|p| p != root);
        }
        if let Some(group) = index.and_then(|i| self.workspaces.get_mut(i)) {
            group.repos.push(root.to_owned());
            self.default_repos.remove(root);
        } else {
            self.default_repos.insert(root.to_owned());
        }
    }

    pub fn delete_group(&mut self, name: &str) {
        if let Some(index) = self.workspaces.iter().position(|g| g.name == name) {
            let group = self.workspaces.remove(index);
            for root in group.repos {
                if self.group_index(&root).is_none() {
                    self.default_repos.insert(root);
                }
            }
        }
    }

    /// An absent file is a first run. Existing files that cannot be read
    /// must not be overwritten with defaults on the next automatic save.
    pub fn try_load_from(dir: &Path) -> std::io::Result<Preferences> {
        let path = dir.join(PREFERENCES_FILE);
        match std::fs::read(&path) {
            Ok(bytes) => {
                let mut prefs: Self = serde_json::from_slice(&bytes)
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
                if let Some(opened) = prefs.legacy_opened.take() {
                    prefs.recent_repos = opened;
                }
                let paths = &mut prefs.recent_repos;
                let mut seen = std::collections::HashSet::new();
                paths.retain(|path| seen.insert(path.clone()));
                paths.truncate(MAX_RECENT_OPENED);
                Ok(prefs)
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && path
                        .symlink_metadata()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                Ok(Preferences::default())
            }
            Err(e) => Err(e),
        }
    }

    /// Read-only clients may fall back to defaults. Writers use try_load_from.
    pub fn load_from(dir: &Path) -> Preferences {
        Self::try_load_from(dir).unwrap_or_default()
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        write_atomic(&dir.join(PREFERENCES_FILE), text.as_bytes())
    }

    pub fn load() -> Preferences {
        config_dir()
            .map(|dir| Preferences::load_from(&dir))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        match config_dir() {
            Some(dir) => self.save_to(&dir),
            None => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "cannot determine configuration directory",
            )),
        }
    }

    /// Records a repository at the front of the recent list, removing duplicates.
    pub fn add_recent(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.record_recent(path);
    }

    /// Scan results already contain normalized working-tree roots.
    pub fn import_repository(&mut self, root: &Path) {
        if self.group_index(root).is_none() {
            self.default_repos.insert(root.to_owned());
        }
    }

    fn record_recent(&mut self, path: PathBuf) {
        self.recent_repos.retain(|existing| existing != &path);
        self.recent_repos.insert(0, path);
        self.recent_repos.truncate(MAX_RECENT_OPENED);
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "file has no parent directory",
        )
    })?;
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Platform configuration directory for GitRill.
///
/// `GITRILL_CONFIG_DIR` overrides the default, which is useful for tests and portable setups.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GITRILL_CONFIG_DIR")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    if cfg!(target_os = "macos") {
        home_dir().map(|home| home.join("Library/Application Support").join(APP_DIR_NAME))
    } else if cfg!(windows) {
        std::env::current_exe()
            .ok()
            .as_deref()
            .and_then(portable_dir)
            .or_else(|| {
                std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(APP_DIR_NAME))
            })
    } else {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join(APP_DIR_NAME));
        }
        home_dir().map(|home| home.join(".config").join(APP_DIR_NAME))
    }
}

fn portable_dir(executable: &Path) -> Option<PathBuf> {
    let dir = executable.parent()?;
    dir.join("gitrill.portable")
        .is_file()
        .then(|| dir.join("data"))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_storage_requires_an_adjacent_marker() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("gitrill.exe");
        assert!(portable_dir(&exe).is_none());
        std::fs::write(dir.path().join("gitrill.portable"), "1").unwrap();
        assert_eq!(portable_dir(&exe), Some(dir.path().join("data")));
    }

    #[test]
    fn deleting_a_group_keeps_older_repositories_available() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("older");
        let mut prefs = Preferences::default();
        prefs.workspaces.push(WorkspaceGroup {
            name: "Work".into(),
            repos: vec![root.clone()],
            ..Default::default()
        });
        prefs.delete_group("Work");
        for i in 0..=MAX_RECENT_OPENED {
            prefs.add_recent(&dir.path().join(i.to_string()));
        }
        prefs.save_to(dir.path()).unwrap();
        let mut loaded = Preferences::load_from(dir.path());
        assert!(loaded.default_repos.contains(&root));
        loaded.workspaces.push(WorkspaceGroup {
            name: "Personal".into(),
            ..Default::default()
        });
        loaded.move_to_group(&root, Some(0));
        assert_eq!(loaded.group_index(&root), Some(0));
        assert!(!loaded.default_repos.contains(&root));
    }

    #[test]
    fn preferences_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences {
            appearance: AppearancePreference::Dark,
            language: Some("zh-CN".into()),
            date_format: DateFormat::DmyDot,
            clock_24h: false,
            shortcuts: [("welcome-open".to_string(), "mod-k".to_string())].into(),
            avatar_folder: Some(dir.path().join("avatars")),
            ssh_key: Some("/tmp/id_ed25519".into()),
            credential_helper: Some("osxkeychain".into()),
            sign_commits: true,
            signing_key: Some("/tmp/id_ed25519.pub".into()),
            issue_url_template: Some("https://example.com/issues/{branch}/{sha}".into()),
            pr_url_template: Some("https://example.com/pulls/{branch}".into()),
            custom_actions: vec![CustomAction {
                name: "Say hi".into(),
                command: "echo hi".into(),
            }],
            workspaces: vec![WorkspaceGroup {
                clone_dir: Some(PathBuf::from("/tmp")),
                name: "Frontend".into(),
                repos: vec![PathBuf::from("/tmp/frontend")],
            }],
            ..Preferences::default()
        };
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        prefs.add_recent(&repo);
        prefs.add_recent(&repo);
        assert_eq!(prefs.recent_repos.len(), 1);

        prefs.save_to(dir.path()).unwrap();
        let loaded = Preferences::load_from(dir.path());
        assert_eq!(loaded, prefs);
    }

    #[test]
    fn checked_load_distinguishes_first_run_legacy_and_corrupt_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFERENCES_FILE);
        assert_eq!(
            Preferences::try_load_from(dir.path()).unwrap(),
            Preferences::default()
        );
        std::fs::write(&path, br#"{"recent_repos":["a"],"favorites":["b"]}"#).unwrap();
        let prefs = Preferences::try_load_from(dir.path()).unwrap();
        assert_eq!(prefs.recent_repos, [PathBuf::from("a")]);
        assert!(prefs.favorites.contains(Path::new("b")));
        assert!(prefs.default_repos.is_empty());
        assert_eq!(prefs.date_format, DateFormat::YmdSlash);
        assert!(prefs.clock_24h);
        assert!(prefs.auto_update_check && !prefs.auto_fetch);
        assert_eq!(prefs.update_route, UpdateRoute::Auto);
        assert!(prefs.update_proxy.is_empty());
        std::fs::write(&path, b"{corrupt").unwrap();
        assert_eq!(
            Preferences::try_load_from(dir.path()).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn legacy_open_history_keeps_five_distinct_roots_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(PREFERENCES_FILE);
        std::fs::write(&file, br#"{"recent_repos":["a","b","a","c","d","e","f"]}"#).unwrap();
        let prefs = Preferences::try_load_from(dir.path()).unwrap();
        assert_eq!(
            prefs.recent_repos,
            ["a", "b", "c", "d", "e"].map(PathBuf::from)
        );
        std::fs::write(&file, br#"{"recent_repos":["scan"],"recent_opened":[]}"#).unwrap();
        let prefs = Preferences::try_load_from(dir.path()).unwrap();
        prefs.save_to(dir.path()).unwrap();
        assert!(
            Preferences::try_load_from(dir.path())
                .unwrap()
                .recent_repos
                .is_empty()
        );
    }

    #[test]
    fn corrupt_preferences_fall_back_to_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PREFERENCES_FILE), b"not json").unwrap();
        assert_eq!(Preferences::load_from(dir.path()), Preferences::default());
    }
}
