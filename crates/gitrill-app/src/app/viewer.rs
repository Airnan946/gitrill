//! A single file viewer. Each read is scoped to the file and revision that
//! started it, so switching files or closing the dialog drops stale replies.
use super::*;
use inspector::Read;

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Diff,
    History,
    Blame,
    Lines,
}

pub(super) struct Viewer {
    info: gitrill_git::RepoInfo,
    path: String,
    revision: String,
    file: inspector::OpenFile,
    history: Timeline,
    blame: Read<Vec<BlameLine>>,
    lines: Timeline,
    tab: Tab,
    start: String,
    end: String,
    pub(super) pending_scroll_row: Option<usize>,
}

impl GitRillApp {
    pub(super) fn open_commit_file_diff(
        &mut self,
        waker: &Waker,
        index: usize,
        file: inspector::OpenFile,
    ) {
        let Some(repo) = self.repos.get(index) else {
            return;
        };
        let info = repo.snapshot.info.clone();
        let revision = if file.change.index == ChangeState::Deleted {
            file.parent.as_ref().unwrap_or(&file.sha)
        } else {
            &file.sha
        };
        file.ensure(&info, waker, self.git_defaults());
        self.commit_file = Some(Viewer {
            info,
            path: file.change.path.clone(),
            revision: revision.clone(),
            file,
            history: Timeline::default(),
            blame: Read::Idle,
            lines: Timeline::default(),
            tab: Tab::Diff,
            start: "1".into(),
            end: "1".into(),
            pending_scroll_row: None,
        });
    }
    pub(super) fn commit_file_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "commit-file-diff";
        if !ui.is_dialog_open(key) {
            self.commit_file = None;
            return;
        }
        let Some(mut view) = self.commit_file.take() else {
            ui.close_dialog(key);
            return;
        };
        view.file.preview.borrow_mut().poll();
        let mut jump = None;
        let mut goto = false;
        let single = self.diff_single_column;
        let wrap = self.prefs.wrap_code;
        let dates = Dates::new(&self.prefs);
        let size = (1060., 680.);
        let name = view.path.clone();
        let closed = chrome::wide_dialog(ui, key, &name, t!("viewer-title"), size, |ui| {
            ui.row()
                .w_fill()
                .h(48)
                .items_center()
                .px(16)
                .gap(10)
                .children(|ui| {
                    ui.icon(I::FileCode);
                    ui.text(&view.path).font_semibold().truncate().w_fill();
                    if view.tab == Tab::Blame {
                        wrap_button(ui, &mut self.prefs.wrap_code);
                    }
                    ui.segmented(&mut view.tab).children(|g| {
                        g.item(Tab::Diff, t!("viewer-diff"));
                        g.item(Tab::History, t!("file-history"));
                        g.item(Tab::Blame, t!("blame"));
                        g.item(Tab::Lines, t!("line-history"));
                    });
                });
            // Keep full-bleed diff backgrounds inside the rounded panel.
            ui.column().fill().px(16).pb(16).children(|ui| {
                ui.key(view.tab, |ui| match view.tab {
                    Tab::Diff => goto = view.show_diff(ui, self),
                    Tab::History => {
                        let target = view.target();
                        jump = view.history.show(ui, target, self.git_defaults(), dates);
                    }
                    Tab::Blame | Tab::Lines if view.no_lines() => {
                        chrome::empty(ui, I::FileText, t!("viewer-no-lines"));
                    }
                    Tab::Blame => {
                        jump = view.show_blame(
                            ui,
                            waker,
                            self.git_defaults(),
                            self.prefs.wrap_code,
                            dates,
                        )
                    }
                    Tab::Lines => jump = view.show_lines(ui, self.git_defaults(), dates),
                });
            });
        });
        if self.diff_single_column != single || self.prefs.wrap_code != wrap {
            self.prefs.split_diff = !self.diff_single_column;
            self.save_preferences();
        }
        if let Some(sha) = jump {
            ui.close_dialog(key);
            self.goto_line_commit = false;
            self.jump_to_commit(waker, &view.info.root, &sha);
        } else if closed {
            self.goto_line_commit = false;
        } else {
            self.commit_file = Some(view);
            if goto {
                self.goto_line_draft.clear();
                self.goto_line_error = None;
                self.goto_line_repo = None;
                self.goto_line_commit = true;
                self.open_repo_dialog(ui, "goto-line");
            }
        }
    }

    fn jump_to_commit(&mut self, waker: &Waker, root: &Path, sha: &str) {
        let Some(index) = self.repos.iter().position(|repo| repo.path == root) else {
            return;
        };
        self.show_repo(index);
        let repo = &mut self.repos[index];
        repo.mode = RepoMode::History;
        if !repo.commits().iter().any(|c| c.sha == sha) {
            if !repo.snapshot.commits.iter().any(|c| c.sha == sha) {
                self.apply_filter(
                    waker,
                    index,
                    Some(FilterRef {
                        label: sha.chars().take(8).collect(),
                        full_name: sha.into(),
                        ..Default::default()
                    }),
                );
                return;
            }
            self.clear_view(waker, index);
        }
        let repo = &mut self.repos[index];
        let selected = repo.commits().iter().position(|c| c.sha == sha);
        repo.selected_commit = selected;
        repo.pending_history_row = repo.selected_commit;
        self.request_detail_if_needed(waker, index);
    }
}

impl Viewer {
    fn target(&self) -> (gitrill_git::RepoInfo, String, String) {
        (self.info.clone(), self.path.clone(), self.revision.clone())
    }
    pub(super) fn model(&self) -> Option<std::cell::Ref<'_, diff::Diff>> {
        std::cell::Ref::filter_map(self.file.preview.borrow(), |r| match r {
            Read::Ready(d) => d.model.as_deref(),
            _ => None,
        })
        .ok()
    }
    fn no_lines(&self) -> bool {
        matches!(&*self.file.preview.borrow(),Read::Ready(d) if !matches!(&d.diff.content,FileDiffContent::Text{old,new} if !old.is_empty()||!new.is_empty()))
    }
    fn show_diff(&mut self, ui: &mut Ui<'_>, app: &mut GitRillApp) -> bool {
        let mut goto = false;
        self.file
            .ensure(&self.info, &ui.waker(), app.git_defaults());
        let mut read = self.file.preview.borrow_mut();
        let Some(d) = loaded(ui, &mut read) else {
            return false;
        };
        let bg = ui.theme().background;
        ui.row()
            .w_fill()
            .h(40)
            .rounded_md()
            .px(10)
            .gap(8)
            .items_center()
            .bg(bg)
            .children(|ui| {
                ui.text(format_args!("{} → {}", d.diff.old_label, d.diff.new_label))
                    .mono()
                    .text_sm()
                    .muted()
                    .truncate()
                    .w_fill();
                if let Some(model) = &d.model {
                    if self.pending_scroll_row.is_some_and(|n| {
                        d.folds
                            .rows(model, app.diff_single_column)
                            .visible(n)
                            .is_none()
                    }) {
                        d.folds.toggle_all();
                    }
                    context_button(ui, model, &mut d.folds);
                    wrap_button(ui, &mut app.prefs.wrap_code);
                    goto = ui.button(t!("goto-line")).ghost().small().clicked();
                    ui.segmented(&mut app.diff_single_column)
                        .small()
                        .children(|g| {
                            g.item(true, t!("diff-unified"));
                            g.item(false, t!("diff-split"));
                        });
                } else if d.image.is_some() {
                    image_mode_buttons(ui, &mut app.image_mode);
                }
            });
        if let Some(model) = &d.model {
            let single = app.diff_single_column;
            diff::preview(
                ui,
                model,
                &mut BTreeSet::new(),
                diff::Options {
                    single,
                    folds: Some(&mut d.folds),
                    wrap: app.prefs.wrap_code,
                    jump: self.pending_scroll_row.take(),
                    ..Default::default()
                },
            );
        } else if let Some(pair) = d.image.as_mut() {
            let slider = if app.image_mode == ImageDiffMode::Swipe {
                t!("diff-image-reveal")
            } else {
                t!("diff-image-opacity")
            };
            image::show(
                ui,
                pair,
                &t!("diff-binary-old"),
                &t!("diff-binary-new"),
                &t!("diff-image-empty"),
                &t!("diff-image-dimensions-differ"),
                &slider,
                app.image_mode,
                &mut app.image_position,
            );
        } else {
            inspector::preview(ui, d, false, app.prefs.wrap_code);
        }
        goto
    }
    fn show_lines(
        &mut self,
        ui: &mut Ui<'_>,
        defaults: GitDefaults,
        dates: Dates,
    ) -> Option<String> {
        let mut show = self.lines.range.is_none();
        ui.row()
            .w_fill()
            .h(48)
            .gap(10)
            .items_center()
            .children(|ui| {
                for (key, value) in [
                    ("line-history-start", &mut self.start),
                    ("line-history-end", &mut self.end),
                ] {
                    ui.text(t!(key)).muted();
                    show |= gitrill_ui::theme::field(ui, |ui| {
                        ui.text_input(value).w(90).aria_label(t!(key)).submitted()
                    });
                }
                show |= ui
                    .button(t!("line-history-show"))
                    .icon(I::Search)
                    .ghost()
                    .clicked();
            });
        ui.separator();
        if show {
            match (
                self.start.trim().parse::<usize>(),
                self.end.trim().parse::<usize>(),
            ) {
                (Ok(start), Ok(end)) if start > 0 && end >= start => {
                    self.lines = Timeline {
                        range: Some((start, end)),
                        ..Default::default()
                    };
                }
                _ => {
                    self.lines = Timeline::default();
                    ui.alert(t!("line-history-invalid")).danger();
                    return None;
                }
            }
        }
        let target = self.target();
        self.lines.show(ui, target, defaults, dates)
    }
    fn show_blame(
        &mut self,
        ui: &mut Ui<'_>,
        waker: &Waker,
        defaults: GitDefaults,
        wrap: bool,
        dates: Dates,
    ) -> Option<String> {
        if matches!(self.blame, Read::Idle) {
            let (info, path, rev) = self.target();
            self.blame.cancellable(waker, move |token| {
                discover_git(defaults)
                    .and_then(|g| g.with_cancel(token).blame(&info, &path, Some(&rev)))
                    .map_err(|e| e.to_string())
            });
        }
        let lines = loaded(ui, &mut self.blame)?;
        if lines.is_empty() {
            chrome::empty(ui, I::FileText, t!("blame-empty"));
            return None;
        }
        let mut jump = None;
        let mut range = None;
        let id = lines.as_ptr() as usize;
        let text = |n: usize, _| lines.get(n).map(|l| l.text.as_str());
        let width = ui.available_width() - 301.;
        let view = gitrill_ui::code::View::new(ui, (id, 3), lines.len(), 1, width, wrap, text);
        let mut selection = gitrill_ui::text_selection::TextSelection::begin(ui, id, 3, &view);
        let list = ui
            .list(view.layout.len())
            .fill()
            .row_height(30)
            .show(|ui, visual| {
                let n = view.layout.line(visual);
                let line = &lines[n];
                ui.row()
                    .fill()
                    .px(12)
                    .gap(10)
                    .items_center()
                    .children(|ui| {
                        if visual == view.layout.first(n) {
                            let short = line.sha.chars().take(8).collect::<String>();
                            if ui
                                .button(&short)
                                .w(78)
                                .link()
                                .small()
                                .tooltip(t!("viewer-jump"))
                                .clicked()
                            {
                                jump = Some(line.sha.clone());
                            }
                            ui.text(&line.author)
                                .text_sm()
                                .muted()
                                .truncate()
                                .w(104)
                                .tooltip(format_args!(
                                    "{}\n{}",
                                    line.author,
                                    dates.local(line.author_time, true)
                                ));
                            ui.vertical_separator();
                            if ui
                                .button(line.line)
                                .w(44)
                                .ghost()
                                .small()
                                .tooltip(t!("viewer-line"))
                                .clicked()
                            {
                                range = Some(line.line.to_string());
                            }
                        } else {
                            ui.row().w(257).children(|_| {});
                        }
                        selection.line(ui, visual, 0, text);
                    });
            });
        selection.finish(ui, &list, text);
        view.finish(ui, &list, None);
        if let Some(line) = range {
            self.start.clone_from(&line);
            self.end = line;
            self.lines = Timeline::default();
            self.tab = Tab::Lines;
        }
        jump
    }
}

fn loaded<'a, T: Send + 'static>(ui: &mut Ui<'_>, read: &'a mut Read<T>) -> Option<&'a mut T> {
    read.poll();
    match read {
        Read::Ready(data) => Some(data),
        _ => {
            read.feedback(ui);
            None
        }
    }
}

#[derive(Default)]
struct Timeline {
    rows: Vec<Commit>,
    next: Read<Vec<Commit>>,
    end: bool,
    range: Option<(usize, usize)>,
}
impl Timeline {
    fn show(
        &mut self,
        ui: &mut Ui<'_>,
        target: (gitrill_git::RepoInfo, String, String),
        defaults: GitDefaults,
        dates: Dates,
    ) -> Option<String> {
        const SIZE: usize = 200;
        self.next.poll();
        if let Read::Ready(batch) = &mut self.next {
            self.end = batch.len() < SIZE;
            self.rows.append(batch);
            self.next = Read::Idle;
        }
        let commits = &self.rows;
        let mut jump = None;
        let mut more = false;
        ui.list(commits.len() + 1)
            .fill()
            .row_height(34)
            .show(|ui, i| {
                if i == commits.len() {
                    if self.end {
                        let label = if !commits.is_empty() {
                            "history-end"
                        } else if self.range.is_some() {
                            "line-history-empty"
                        } else {
                            "file-history-empty"
                        };
                        ui.row()
                            .fill()
                            .justify_center()
                            .items_center()
                            .children(|ui| {
                                ui.text(t!(label)).muted().text_sm();
                            });
                    } else {
                        self.next.feedback(ui);
                        more = matches!(self.next, Read::Idle);
                    }
                    return;
                }
                let commit = &commits[i];
                ui.row()
                    .fill()
                    .items_center()
                    .px(12)
                    .gap(12)
                    .children(|ui| {
                        let r =
                            sidebar::item(ui, &commit.subject, &commit.subject, I::History, false);
                        if sidebar::activated(ui, &r) {
                            jump = Some(commit.sha.clone());
                        }
                        ui.text(&commit.author.name)
                            .text_sm()
                            .muted()
                            .truncate()
                            .w(120);
                        ui.text(commit.short_sha()).muted().text_sm().mono().w(80);
                        dates.commit_cell(ui, commit);
                    });
            });
        if more {
            let offset = self.rows.len();
            let range = self.range;
            let (info, path, rev) = target;
            self.next.cancellable(&ui.waker(), move |token| {
                discover_git(defaults)
                    .and_then(|g| {
                        let git = g.with_cancel(token);
                        let page = offset..offset + SIZE;
                        if let Some((start, end)) = range {
                            git.line_history_page(&info, &path, start, end, Some(&rev), page)
                        } else {
                            git.file_history_page(&info, &path, Some(&rev), page)
                        }
                    })
                    .map_err(|e| e.to_string())
            });
        }
        jump
    }
}
