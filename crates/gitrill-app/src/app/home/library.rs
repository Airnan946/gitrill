//! A repository may be recent, starred, grouped and open simultaneously.
//! Keep one row in first-seen order. Filter changes reuse the group index.
use super::*;

pub(in crate::app) struct Library {
    pub(in crate::app) paths: Vec<PathBuf>,
    pub(in crate::app) defaults: Vec<usize>,
    pub(super) regular: Vec<usize>,
    pub(super) ungrouped: usize,
    pub(super) groups: Vec<Option<usize>>,
    search: Vec<String>,
}

impl Library {
    fn build(app: &GitRillApp) -> Self {
        let prefs = &app.prefs;
        let mut membership = HashMap::new();
        for (group, workspace) in prefs.workspaces.iter().enumerate() {
            for path in &workspace.repos {
                membership.entry(path).or_insert(group);
            }
        }
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        let mut groups = Vec::new();
        let mut defaults = Vec::new();
        let mut regular = Vec::new();
        let mut ungrouped = 0;
        let mut search = Vec::new();
        for path in prefs
            .recent_repos
            .iter()
            .chain(&prefs.favorites)
            .chain(&prefs.default_repos)
            .chain(prefs.workspaces.iter().flat_map(|g| g.repos.iter()))
            .chain(app.repos.iter().map(|r| &r.path))
        {
            if !seen.insert(path) {
                continue;
            }
            let group = membership.get(path).copied();
            ungrouped += usize::from(group.is_none());
            if !app.home.is_sample(path) {
                regular.push(paths.len());
                if group.is_none() {
                    defaults.push(paths.len());
                }
            }
            groups.push(group);
            paths.push(path.clone());
            search.push(path.to_string_lossy().to_lowercase());
        }
        Self {
            paths,
            defaults,
            regular,
            ungrouped,
            groups,
            search,
        }
    }
}

pub(super) struct Shown {
    filter: Filter,
    query: String,
    rows: Arc<Vec<usize>>,
}

impl Home {
    pub(in crate::app) fn invalidate_library(&mut self) {
        self.library.take();
        self.shown = None;
    }

    pub(super) fn visible_rows(
        &mut self,
        library: &Library,
        prefs: &Preferences,
    ) -> Arc<Vec<usize>> {
        if let Some(shown) = &self.shown
            && shown.filter == self.filter
            && shown.query == self.query
        {
            return shown.rows.clone();
        }
        let query = self.query.trim().to_lowercase();
        let members = if let Filter::Group(name) = &self.filter {
            prefs
                .workspaces
                .iter()
                .filter(|g| g.name == *name)
                .flat_map(|g| &g.repos)
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        let rows = Arc::new(
            library
                .paths
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let included = match &self.filter {
                        Filter::All => true,
                        Filter::Favorites => prefs.favorites.contains(p),
                        Filter::DefaultGroup => library.groups[i].is_none(),
                        Filter::Group(_) => members.contains(p),
                    };
                    (included && library.search[i].contains(&query)).then_some(i)
                })
                .collect::<Vec<_>>(),
        );
        self.shown = Some(Shown {
            filter: self.filter.clone(),
            query: self.query.clone(),
            rows: rows.clone(),
        });
        rows
    }
}

impl GitRillApp {
    pub(in crate::app) fn library_index(&self) -> Arc<Library> {
        self.home
            .library
            .get_or_init(|| Arc::new(Library::build(self)))
            .clone()
    }
}
