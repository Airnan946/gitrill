//! Application state that does not depend on the UI framework.

pub mod preferences;
pub mod repo;
pub mod watch;

pub use preferences::{
    AppearancePreference, CustomAction, Preferences, WorkspaceGroup, config_dir,
};
pub use repo::{
    DEFAULT_LOG_LIMIT, RepoSnapshot, load_open_snapshot, load_snapshot, load_snapshot_with_limit,
};
pub use watch::{DEFAULT_DEBOUNCE, RefreshScope, RepositoryWatcher, WatchError};
