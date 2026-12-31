//! Commit inspector. Each pending read owns its receiver. Changing commit or
//! file drops the old receiver, so late replies cannot replace the preview.
use super::*;
use crate::workspace::change_rows;

pub(super) struct Pending<T> {
    rx: Receiver<Result<T, String>>,
    token: CancelToken,
}
impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

#[derive(Default)]
pub(super) enum Read<T> {
    #[default]
    Idle,
    Pending(Pending<T>),
    Ready(T),
    Failed(String),
}

impl Read<tempfile::TempDir> {
    // The sample builder creates and commits a disposable repository.
    pub(super) fn create_sample(&mut self, waker: &Waker, program: GitProgram) {
        let (_, reply) = self.begin(waker);
        thread::spawn(move || reply(sample::build(program)));
    }
}

impl<T: Send + 'static> Read<T> {
    pub(super) fn load(
        &mut self,
        waker: &Waker,
        read: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) {
        self.cancellable(waker, move |_| read())
    }
    pub(super) fn cancellable(
        &mut self,
        waker: &Waker,
        read: impl FnOnce(CancelToken) -> Result<T, String> + Send + 'static,
    ) {
        let (token, reply) = self.begin(waker);
        read_budget::read(token, read, reply);
    }

    pub(super) fn local_preview(
        &mut self,
        waker: &Waker,
        work: impl FnOnce(CancelToken) -> Result<T, String> + Send + 'static,
    ) {
        let (token, reply) = self.begin(waker);
        if let Err(error) = read_budget::preview(token.clone(), move || reply(work(token))) {
            *self = Self::Failed(error.to_string());
        }
    }

    fn begin(
        &mut self,
        waker: &Waker,
    ) -> (
        CancelToken,
        impl FnOnce(Result<T, String>) + Clone + Send + 'static + use<T>,
    ) {
        let token = CancelToken::new();
        let (tx, rx) = mpsc::channel();
        let waker = waker.clone();
        *self = Self::Pending(Pending {
            rx,
            token: token.clone(),
        });
        (token, move |result| {
            if tx.send(result).is_ok() {
                waker.wake();
            }
        })
    }

    pub(super) fn feedback(&mut self, ui: &mut Ui<'_>) {
        ui.row()
            .w_fill()
            .items_center()
            .justify_center()
            .gap(8)
            .children(|ui| match self {
                Self::Pending(_) => {
                    ui.spinner();
                    if ui.button(t!("diff-cancel")).small().ghost().clicked() {
                        *self = Self::Failed(t!("read-cancelled").to_string());
                    }
                }
                Self::Failed(e) => {
                    ui.text(e.as_str())
                        .text_sm()
                        .truncate()
                        .w_fill()
                        .tooltip(e.as_str());
                    if ui.button(t!("diff-retry")).small().ghost().clicked() {
                        *self = Self::Idle;
                        ui.request_repaint();
                    }
                }
                _ => {}
            });
    }

    pub(super) fn poll(&mut self) {
        if let Self::Pending(rx) = self {
            if rx.token.is_cancelled() {
                *self = Self::Failed(t!("read-cancelled").to_string());
                return;
            }
            *self = match rx.rx.try_recv() {
                Ok(Ok(value)) => Self::Ready(value),
                Ok(Err(e)) => Self::Failed(e),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Self::Idle,
            };
        }
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash)]
enum Tab {
    #[default]
    Files,
    Info,
    Tree,
}

struct Tree {
    files: Vec<Change>,
    rows: Vec<ChangeRow>,
    collapsed: BTreeSet<String>,
}

// Both panes share a single request, including pending reads and retry state.
pub(super) type Preview = std::rc::Rc<std::cell::RefCell<Read<PreparedDiff>>>;
#[derive(Clone)]
pub(super) struct OpenFile {
    pub sha: String,
    pub parent: Option<String>,
    pub change: Change,
    pub preview: Preview,
}
impl OpenFile {
    pub fn text_controls(&self, ui: &mut Ui<'_>, wrap: &mut bool) {
        if let Read::Ready(d) = &mut *self.preview.borrow_mut()
            && let Some(model) = &d.model
        {
            context_button(ui, model, &mut d.folds);
            wrap_button(ui, wrap);
        }
    }
    pub fn ensure(&self, info: &gitrill_git::RepoInfo, waker: &Waker, defaults: GitDefaults) {
        let mut read = self.preview.borrow_mut();
        read.poll();
        if !matches!(*read, Read::Idle) {
            return;
        }
        let info = info.clone();
        let sha = self.sha.clone();
        let parent = self.parent.clone();
        let change = self.change.clone();
        let redraw = waker.clone();
        let tree = parent.as_ref() == Some(&sha);
        let (token, reply) = read.begin(waker);
        read_budget::file(
            token,
            move |token| {
                discover_git(defaults)
                    .and_then(|g| {
                        g.with_cancel(token).commit_file_diff(
                            &info,
                            &sha,
                            if tree { None } else { parent.as_deref() },
                            &change,
                        )
                    })
                    .map_err(|e| e.to_string())
            },
            move |diff, token| prepare_file_diff(diff, token, &redraw, tree),
            reply,
        );
    }
    pub fn show(&self, ui: &mut Ui<'_>, split: bool, wrap: bool) {
        let mut read = self.preview.borrow_mut();
        match &mut *read {
            Read::Ready(data) => preview(ui, data, split, wrap),
            _ => read.feedback(ui),
        }
    }
}
#[derive(Default)]
pub struct Inspector {
    tab: Tab,
    sha: String,
    tree: Read<Tree>,
    selected: usize,
    preview: Preview,

    width: f32,
}

#[derive(Default)]
pub(super) struct Response {
    pub open: Option<OpenFile>,
    pub copy: bool,
    pub cancel: bool,
    pub retry: bool,
    pub parent: Option<usize>,
}

impl Inspector {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        waker: &Waker,
        defaults: &GitDefaults,
        single: &mut bool,
        wrap: &mut bool,
        dates: Dates,
    ) -> Response {
        let mut result = Response::default();
        let Some(commit) = repo.selected_commit() else {
            self.preview = Preview::default();
            self.tree = Read::Idle;
            chrome::empty(ui, I::FileGit, t!("repo-empty"));
            return result;
        };
        if self.sha != commit.sha {
            self.sha.clone_from(&commit.sha);
            self.tree = Read::Idle;
            self.select(0);
        }

        self.tree.poll();
        let theme = ui.theme();
        let width = ui.available_width();
        let prev = self.tab;
        ui.column().fill().bg(theme.surface).children(|ui| {
            ui.row()
                .w_fill()
                .h(48)
                .px(10)
                .gap(10)
                .items_center()
                .bg(theme.background)
                .children(|ui| {
                    ui.segmented(&mut self.tab).children(|group| {
                        group.item(Tab::Files, t!("history-changed-files"));
                        group.item(Tab::Info, t!("history-info"));
                        group.item(Tab::Tree, t!("history-tree"));
                    });
                    if self.tab != prev {
                        self.select(0);
                    }
                    if self.tab == Tab::Info {
                        ui.spacer();
                        ui.text(&commit.sha)
                            .mono()
                            .muted()
                            .text_sm()
                            .truncate()
                            .selectable()
                            .tooltip(&commit.sha);
                    } else if width > 560. {
                        ui.text(commit.short_sha()).mono().muted().text_sm();
                    }
                    result.copy = tool_button(ui, "history-copy", I::Copy, false, false);
                    if self.tab != Tab::Info {
                        ui.spacer();
                    }
                    if self.tab == Tab::Files
                        && repo.detail.sha.as_deref() == Some(&commit.sha)
                        && let Some(detail) = &repo.detail.detail
                    {
                        ui.text(format!("+{}", detail.additions))
                            .text_size(15)
                            .font_semibold()
                            .text_color(theme.success);
                        ui.text(format!("−{}", detail.deletions))
                            .text_size(15)
                            .font_semibold()
                            .text_color(theme.danger);
                    }
                });
            if self.tab == Tab::Info {
                result.parent = ui.key(&commit.sha, |ui| info(ui, repo, commit, dates));
                return;
            }
            let tree = self.tab == Tab::Tree;
            if tree && matches!(self.tree, Read::Idle) {
                let info = repo.snapshot.info.clone();
                let sha = commit.sha.clone();
                let defaults = defaults.clone();
                self.tree.cancellable(waker, move |token| {
                    let paths = discover_git(defaults)
                        .and_then(|git| git.with_cancel(token).commit_paths(&info, &sha))
                        .map_err(|e| e.to_string())?;
                    let files = paths
                        .into_iter()
                        .map(|path| Change {
                            path,
                            original_path: None,
                            index: ChangeState::None,
                            worktree: ChangeState::None,
                            conflict: Default::default(),
                        })
                        .collect::<Vec<_>>();
                    let collapsed = BTreeSet::new();
                    let rows = change_rows(&files, ChangeViewMode::Tree, &collapsed);
                    Ok(Tree {
                        files,
                        rows,
                        collapsed,
                    })
                });
            }
            let (files, rows) = if tree {
                match &mut self.tree {
                    Read::Ready(tree) => (
                        tree.files.as_slice(),
                        Some((&mut tree.rows, &mut tree.collapsed)),
                    ),
                    _ => {
                        self.tree.feedback(ui);
                        return;
                    }
                }
            } else if let Some(e) = &repo.detail.error {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(e).truncate().w_fill().tooltip(e);
                    result.retry = ui.button(t!("diff-retry")).small().ghost().clicked();
                });
                return;
            } else if let Some(detail) = &repo.detail.detail
                && repo.detail.sha.as_deref() == Some(&commit.sha)
            {
                (detail.files.as_slice(), None)
            } else {
                ui.row()
                    .w_fill()
                    .justify_center()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        ui.spinner();
                        result.cancel = ui.button(t!("diff-cancel")).small().ghost().clicked();
                    });
                return;
            };
            if files.is_empty() {
                if tree {
                    chrome::empty(ui, I::FileText, t!("repo-tree-empty"));
                } else {
                    chrome::empty(ui, I::FileDiff, t!("repo-files-empty"));
                }
                return;
            }
            let mut selected = self.selected.min(files.len() - 1);
            if self.width == 0. {
                self.width = (width * 0.25).clamp(160., 285.);
            }
            let parent = if tree {
                None
            } else {
                commit.parents.first().cloned()
            };
            ui.resizable(&mut self.width)
                .min(132)
                .max(480)
                .min_rest(255)
                .first(|ui| {
                    ui.key((&commit.sha, tree), |ui| {
                        let stats = repo
                            .detail
                            .detail
                            .as_ref()
                            .filter(|_| !tree)
                            .map(|d| &d.file_stats);
                        file_list(ui, files, rows, &mut selected, |file| {
                            stats?.get(&file.path).copied()
                        })
                    });
                })
                .second(|ui| {
                    if self.selected != selected {
                        self.selected = selected;
                        self.preview = Preview::default();
                    }
                    let file = &files[selected];
                    let open = OpenFile {
                        sha: commit.sha.clone(),
                        parent: if tree {
                            Some(commit.sha.clone())
                        } else {
                            parent
                        },
                        change: file.clone(),
                        preview: self.preview.clone(),
                    };
                    open.ensure(&repo.snapshot.info, waker, defaults.clone());
                    ui.column().fill().children(|ui| {
                        ui.row()
                            .w_fill()
                            .h(34)
                            .px(10)
                            .gap(4)
                            .items_center()
                            .bg(theme.background)
                            .children(|ui| {
                                ui.text(&file.path).font_semibold().truncate().w_fill();
                                open.text_controls(ui, wrap);
                                if !tree
                                    && tool_button(
                                        ui,
                                        if !*single {
                                            "diff-unified"
                                        } else {
                                            "diff-split"
                                        },
                                        I::Compare,
                                        false,
                                        false,
                                    )
                                {
                                    *single = !*single;
                                }
                                if tool_button(ui, "history-expand", I::Expand, false, false) {
                                    result.open = Some(open.clone());
                                }
                            });
                        ui.separator();
                        ui.key((&commit.sha, tree, selected), |ui| {
                            open.show(ui, !tree && !*single, *wrap);
                        });
                    });
                });
        });
        result
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.preview = Preview::default();
    }
}

pub(super) fn preview(ui: &mut Ui<'_>, prepared: &mut PreparedDiff, split: bool, wrap: bool) {
    if let Some(model) = &prepared.model {
        diff::preview(
            ui,
            model,
            &mut BTreeSet::new(),
            diff::Options {
                folds: Some(&mut prepared.folds),
                single: !split,
                wrap,
                ..Default::default()
            },
        );
    } else if let Some(pair) = prepared.image.as_mut() {
        image::show(
            ui,
            pair,
            &t!("diff-binary-old"),
            &t!("diff-binary-new"),
            &t!("diff-image-empty"),
            &t!("diff-image-dimensions-differ"),
            &t!("diff-image-opacity"),
            ImageDiffMode::SideBySide,
            &mut 0.5,
        );
    } else {
        binary(ui, &prepared.diff)
    }
}

pub(super) fn binary(ui: &mut Ui<'_>, diff: &FileDiff) {
    fn prefix(data: &Option<Vec<u8>>) -> &[u8] {
        let bytes = data.as_deref().unwrap_or_default();
        &bytes[..bytes.len().min(gitrill_model::BINARY_PREVIEW_LIMIT)]
    }
    let (old_size, new_size, old_preview, new_preview) = match &diff.content {
        FileDiffContent::Binary {
            old_size,
            new_size,
            old_preview,
            new_preview,
            ..
        } => (
            old_size,
            new_size,
            old_preview.as_slice(),
            new_preview.as_slice(),
        ),
        FileDiffContent::Image {
            old,
            new,
            old_size,
            new_size,
        } => (old_size, new_size, prefix(old), prefix(new)),
        FileDiffContent::Text { .. } => return,
    };
    let key = (
        "hex",
        &diff.path,
        &diff.old_label,
        &diff.new_label,
        *old_size,
        *new_size,
    );
    let mut current = ui.local(key, || *new_size > 0);
    let sides = [(*old_size, old_preview), (*new_size, new_preview)];
    let is_image = |data: &[u8]| {
        data.starts_with(b"\x89PNG\r\n\x1a\n")
            || data.starts_with(&[255, 216, 255])
            || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"))
    };
    let image_limit = if sides
        .iter()
        .any(|(size, data)| *size > gitrill_model::IMAGE_BYTES_LIMIT && is_image(data))
    {
        Some("image-large")
    } else if diff.is_image() {
        Some("image-memory-limit")
    } else {
        None
    };
    ui.row()
        .w_fill()
        .h(38)
        .px(10)
        .gap(8)
        .items_center()
        .children(|ui| {
            ui.text("Hex").font_semibold();
            ui.segmented(&mut current).small().children(|g| {
                g.item(false, t!("diff-binary-old"));
                g.item(true, t!("diff-binary-new"));
            });
            if let Some(message) = image_limit {
                ui.text(t!(message))
                    .text_sm()
                    .muted()
                    .w_fill()
                    .truncate()
                    .tooltip(t!(message));
            }
        });
    ui.local_mut(key, || current, |v| *v = current);
    ui.separator();
    let (bytes, size, label) = if current {
        (new_preview, *new_size, t!("diff-binary-new"))
    } else {
        (old_preview, *old_size, t!("diff-binary-old"))
    };
    ui.key((key, current), |ui| {
        hex::show_pane(
            ui,
            label,
            bytes,
            size,
            (bytes.len() < size).then_some(t!("binary-limit")),
        );
    });
}

pub(super) fn file_list(
    ui: &mut Ui<'_>,
    files: &[Change],
    mut tree: Option<(&mut Vec<ChangeRow>, &mut BTreeSet<String>)>,
    selected: &mut usize,
    counts: impl Fn(&Change) -> Option<(usize, usize)>,
) {
    let count = tree.as_ref().map_or(files.len(), |(rows, _)| rows.len());
    let mut toggle = None;
    ui.column().fill().p(6).children(|ui| {
        ui.list(count)
            .fill()
            .row_height(file_rows::HEIGHT)
            .show(|ui, n| {
                let (i, depth) = match tree.as_ref().map(|(rows, _)| &rows[n]) {
                    Some(ChangeRow::Directory {
                        depth, path, name, ..
                    }) => {
                        ui.row()
                            .fill()
                            .items_center()
                            .pl((*depth).min(8) as f32 * 14.)
                            .children(|ui| {
                                let closed =
                                    tree.as_ref().is_some_and(|(_, dirs)| dirs.contains(path));
                                let r = sidebar::compact_folder(ui, path, name, closed);
                                if sidebar::activated(ui, &r) {
                                    toggle = Some(path.clone());
                                }
                            });
                        return;
                    }
                    Some(ChangeRow::File {
                        change_index,
                        depth,
                    }) => (*change_index, *depth),
                    None => (n, 0),
                };
                let file = &files[i];
                let state = file.index.badge();
                let label = if tree.is_some() {
                    file.path.clone()
                } else {
                    format!("{state} {}", file.path)
                };
                let (r, _) = file_rows::FileRow {
                    path: &file.path,
                    depth: tree.is_some().then_some(depth),
                    state: if tree.is_some() {
                        ChangeState::None
                    } else {
                        file.index
                    },
                    active: i == *selected,
                    counts: counts(file),
                }
                .show(ui, &label, false);
                if sidebar::activated(ui, &r) {
                    *selected = i;
                }
            });
    });
    if let Some(path) = toggle
        && let Some((rows, dirs)) = tree.take()
    {
        if !dirs.remove(&path) {
            dirs.insert(path);
        }
        *rows = change_rows(files, ChangeViewMode::Tree, dirs);
    }
}

fn info(ui: &mut Ui<'_>, repo: &OpenRepo, commit: &Commit, dates: Dates) -> Option<usize> {
    let mut selected = None;
    let message = repo
        .detail
        .detail
        .as_ref()
        .filter(|_| repo.detail.sha.as_deref() == Some(&commit.sha))
        .map_or(commit.subject.as_str(), |detail| &detail.message);
    let muted = ui.theme().muted_foreground;
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().px(16).py(12).gap(10).children(|ui| {
            if !message.is_empty() {
                // Keep the original line breaks and a single selection across title and body.
                let title = message.lines().next().unwrap_or_default();
                ui.rich_text::<()>(|text| {
                    text.bold(title);
                    text.text(&message[title.len()..]);
                })
                .w_fill()
                .text_size(14)
                .line_height(21)
                .selectable();
                ui.separator();
            }
            ui.row()
                .w_fill()
                .gap(6)
                .items_center()
                .flex_wrap()
                .children(|ui| {
                    ui.icon(I::User).size(15).text_color(muted);
                    ui.text(&commit.author.name).font_semibold().selectable();
                    ui.text(&commit.author.email).muted().text_sm().selectable();
                    ui.spacer();
                    ui.row().gap(5).items_center().children(|ui| {
                        ui.icon(I::Clock).size(14).text_color(muted);
                        ui.text(dates.commit(commit, true))
                            .muted()
                            .text_sm()
                            .selectable();
                    });
                });
            if !commit.parents.is_empty() || !commit.refs.is_empty() {
                ui.row()
                    .w_fill()
                    .gap(6)
                    .items_center()
                    .flex_wrap()
                    .children(|ui| {
                        if !commit.parents.is_empty() {
                            ui.text(t!("history-parents")).text_sm().muted();
                        }
                        for parent in &commit.parents {
                            let pos = repo.commits().iter().position(|c| c.sha == *parent);
                            if ui
                                .button(&parent[..8.min(parent.len())])
                                .link()
                                .small()
                                .disabled(pos.is_none())
                                .tooltip(parent)
                                .clicked()
                            {
                                selected = pos;
                            }
                        }
                        let lane = repo
                            .selected_commit
                            .and_then(|i| repo.graph().get(i))
                            .map_or(0, |row| row.color);
                        for reference in &commit.refs {
                            history::ref_badge(ui, reference, lane);
                        }
                    });
            }
        });
    });
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role};

    struct PreviewTest(Read<usize>);
    impl App for PreviewTest {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.0.poll();
            self.0.feedback(ui);
        }
    }

    #[test]
    fn cancelled_pending_read_can_retry_before_its_worker_starts() {
        crate::translations::install();
        cpui::i18n::set_language("en-US");
        let mut read = Read::<usize>::Idle;
        let (token, reply) = read.begin(&Waker::new(|| {}));
        token.cancel();
        read.poll();
        assert!(matches!(read, Read::Failed(_)));
        let mut h = Harness::new(PreviewTest(read));
        h.frame();
        h.click(Role::Button, "Retry");
        assert!(matches!(h.app.0, Read::Idle));
        reply(Ok(1));
        h.frame();
        assert!(matches!(h.app.0, Read::Idle));
    }

    #[test]
    fn cancel_and_retry_isolate_late_preview_replies() {
        crate::translations::install_for_tests();
        let (old, rx) = mpsc::channel();
        let token = CancelToken::new();
        let mut h = Harness::new(PreviewTest(Read::Pending(Pending {
            rx,
            token: token.clone(),
        })));
        h.frame();
        h.click(Role::Button, "Cancel");
        assert!(token.is_cancelled());
        h.frame();
        h.click(Role::Button, "Retry");
        assert!(matches!(h.app.0, Read::Idle));
        let (new, rx) = mpsc::channel();
        h.app.0 = Read::Pending(Pending {
            rx,
            token: CancelToken::new(),
        });
        assert!(old.send(Ok(1)).is_err());
        new.send(Ok(2)).unwrap();
        h.frame();
        assert!(matches!(h.app.0, Read::Ready(2)));
    }
}
