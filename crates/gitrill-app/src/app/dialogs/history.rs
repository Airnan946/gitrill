use super::*;

impl GitRillApp {
    pub(in crate::app) fn open_bisect(
        &mut self,
        ui: &mut Ui<'_>,
        waker: &Waker,
        info: &gitrill_git::RepoInfo,
    ) {
        let request = request_id();
        self.bisect = Some(BisectView {
            good: String::new(),
            bad: "HEAD".to_owned(),
            request,
            loading: true,
            error: None,
            status: None,
        });
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        let defaults = self.git_defaults();
        let info = info.clone();
        read_budget::read(
            CancelToken::new(),
            move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).bisect_status(&info))
                    .map_err(|error| error.to_string())
            },
            move |result| {
                let _ = sender.send(BackgroundResult::BisectStatusLoaded { request, result });
                waker.wake();
            },
        );
        self.open_repo_dialog(ui, "bisect");
    }

    pub(in crate::app) fn bisect_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("bisect") {
            return;
        }
        let Some(mut view) = self.bisect.take() else {
            ui.close_dialog("bisect");
            return;
        };
        let mut command = None;
        let mut cancel = false;
        let active = view.status.as_ref().is_some_and(|s| s.active);
        let closed = chrome::wide_dialog(
            ui,
            "bisect",
            t!("bisect-title"),
            t!("bisect-title"),
            (
                if active { 622. } else { 512. },
                if active { 418. } else { 330. },
            ),
            |ui| {
                ui.column().fill().gap(10).p(16).children(|ui| {
                    if view.loading {
                        ui.spinner();
                        ui.spacer();
                    } else if let Some(e) = &view.error {
                        ui.alert(e).danger();
                        if ui.button(t!("diff-retry")).clicked() {
                            command = Some(BisectCommand::Retry);
                        }
                        ui.spacer();
                    } else if let Some(status) = &view.status {
                        if active {
                            ui.row().w_fill().gap(12).items_center().children(|ui| {
                                ui.text(t!("bisect-active")).font_semibold();
                                if let Some(current) = &status.current {
                                    ui.text(t!("bisect-current", commit = current))
                                        .mono()
                                        .muted();
                                }
                                ui.spacer();
                                let mut wrap = self.prefs.wrap_code;
                                wrap_button(ui, &mut wrap);
                                if wrap != self.prefs.wrap_code {
                                    self.prefs.wrap_code = wrap;
                                    self.save_preferences();
                                }
                            });
                            gitrill_ui::code::sources(ui, &status.log, None, self.prefs.wrap_code);
                        } else {
                            for (key, value) in [
                                ("bisect-bad-ref", &mut view.bad),
                                ("bisect-good-ref", &mut view.good),
                            ] {
                                ui.text(t!(key)).text_sm().muted();
                                gitrill_ui::theme::field(ui, |ui| {
                                    ui.text_input(value).aria_label(t!(key)).w_fill();
                                });
                            }
                            ui.text(t!("bisect-hint")).w_fill().text_sm().muted();
                            ui.spacer();
                        }
                    }
                    chrome::dialog_actions(ui, |ui| {
                        if active && ui.button(t!("bisect-reset")).ghost().clicked() {
                            command = Some(BisectCommand::Reset);
                        }
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        if active {
                            if ui.button(t!("bisect-good")).primary().clicked() {
                                command = Some(BisectCommand::Good);
                            }
                            if ui.button(t!("bisect-bad")).danger().clicked() {
                                command = Some(BisectCommand::Bad);
                            }
                        } else if view.status.is_some() {
                            let bad = view.bad.trim();
                            let good = view.good.trim();
                            if ui
                                .button(t!("bisect-start"))
                                .primary()
                                .disabled(
                                    bad.is_empty()
                                        || bad.starts_with('-')
                                        || good.starts_with('-')
                                        || bad == good,
                                )
                                .clicked()
                            {
                                command = Some(BisectCommand::Start);
                            }
                        }
                    });
                });
            },
        );
        cancel |= closed;
        if cancel || ui.dialog_dismissed("bisect") {
            self.bisect = None;
            ui.close_dialog("bisect");
            return;
        }
        if let Some(command) = command {
            self.bisect = None;
            ui.close_dialog("bisect");
            let Some(index) = self.active_repo else {
                return;
            };
            let root = self.repos[index].path.clone();
            match command {
                BisectCommand::Retry => {
                    let info = self.repos[index].snapshot.info.clone();
                    self.open_bisect(ui, waker, &info);
                }
                BisectCommand::Start => {
                    let toast = format!("{}", t!("toast-bisect-started"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git bisect start",
                        toast,
                        move |git, info| {
                            git.bisect_start(info, Some(&view.bad), Some(&view.good))
                                .map(|_| ())
                        },
                    );
                }
                BisectCommand::Good => {
                    let toast = format!("{}", t!("toast-bisect-good"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git bisect good",
                        toast,
                        |git, info| git.bisect_good(info, None).map(|_| ()),
                    );
                }
                BisectCommand::Bad => {
                    let toast = format!("{}", t!("toast-bisect-bad"));
                    self.run_repo_op_by_root(waker, &root, "git bisect bad", toast, |git, info| {
                        git.bisect_bad(info, None).map(|_| ())
                    });
                }
                BisectCommand::Reset => {
                    let toast = format!("{}", t!("toast-bisect-reset"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git bisect reset",
                        toast,
                        |git, info| git.bisect_reset(info).map(|_| ()),
                    );
                }
            }
            return;
        }
        self.bisect = Some(view);
    }

    pub(in crate::app) fn open_statistics(&mut self, waker: &Waker, info: &gitrill_git::RepoInfo) {
        let request = request_id();
        self.statistics = Some(StatisticsView {
            request,
            loading: true,
            error: None,
            stats: None,
        });
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        let defaults = self.git_defaults();
        let info = info.clone();
        read_budget::read(
            CancelToken::new(),
            move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).statistics(&info))
                    .map_err(|error| error.to_string())
            },
            move |result| {
                let _ = sender.send(BackgroundResult::StatisticsLoaded { request, result });
                waker.wake();
            },
        );
    }

    pub(in crate::app) fn history_filter_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("history-filter") {
            return;
        }
        let mut draft = std::mem::take(&mut self.history_filter_draft);
        let mut apply = false;
        let mut reset = false;
        let mut cancel = false;
        chrome::dialog(ui, "history-filter", t!("history-filter-title"), |ui| {
            ui.column().w_fill().gap(6).children(|ui| {
                ui.text(t!("history-filter-ref")).text_sm().muted();
                ui.row().w_fill().items_center().gap(6).children(|ui| {
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.text_input(&mut draft.revision)
                            .w_fill()
                            .placeholder(t!("history-filter-ref-placeholder"))
                            .aria_label(t!("history-filter-ref"));
                    });
                    let pick = ui
                        .button(t!("filter-pick"))
                        .icon(I::ChevronDown)
                        .icon_only()
                        .ghost()
                        .tooltip(t!("filter-pick"))
                        .response();
                    ui.dropdown_menu(&pick).children(|ui| {
                        if ui.menu_item(t!("history-all")).icon(I::History).clicked() {
                            draft.revision.clear();
                        }
                        if let Some(repo) = self.active_repo() {
                            chrome::ref_choices(ui, repo, |r| draft.revision = r.full_name);
                        }
                    });
                });
                ui.text(t!("history-filter-author")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.author)
                        .w_fill()
                        .aria_label(t!("history-filter-author"));
                });
                ui.text(t!("history-filter-message")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.message)
                        .w_fill()
                        .aria_label(t!("history-filter-message"));
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    for (key, value) in [
                        ("history-filter-since", &mut draft.since),
                        ("history-filter-until", &mut draft.until),
                    ] {
                        ui.column().w_fill().gap(6).children(|ui| {
                            ui.text(t!(key)).text_sm().muted();
                            gitrill_ui::theme::field(ui, |ui| {
                                ui.text_input(value)
                                    .w_fill()
                                    .placeholder(t!("history-date-example"))
                                    .aria_label(t!(key));
                            });
                        });
                    }
                });
                ui.text(t!("history-filter-path")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.path)
                        .w_fill()
                        .aria_label(t!("history-filter-path"));
                });
                ui.text(t!("history-filter-exclude-path")).text_sm().muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut draft.exclude_path)
                        .w_fill()
                        .aria_label(t!("history-filter-exclude-path"));
                });
                chrome::dialog_actions(ui, |ui| {
                    reset = ui.button(t!("history-filter-reset")).ghost().clicked();
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    apply = ui.button(t!("history-filter-apply")).primary().clicked();
                });
            });
        });
        self.history_filter_draft = draft;
        if cancel || ui.dialog_dismissed("history-filter") {
            ui.close_dialog("history-filter");
            self.history_filter_draft = HistoryFilter::default();
            self.history_filter_repo = None;
            return;
        }
        if reset {
            self.history_filter_draft = HistoryFilter::default();
            apply = true;
        }
        if apply {
            let filter = self.history_filter_draft.to_filter_ref();
            self.history_filter_draft = HistoryFilter::default();
            ui.close_dialog("history-filter");
            if let Some(root) = self.history_filter_repo.take()
                && let Some(index) = self.repos.iter().position(|repo| repo.path == root)
            {
                self.apply_filter(waker, index, filter);
            }
        }
    }
}
