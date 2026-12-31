//! Repository outline and context menus. Return requested actions to the
//! application so no background operations start during layout.
use super::*;

#[derive(Default)]
pub(super) struct Actions {
    pub(super) toggle: Option<String>,
    pub(super) pin: Option<String>,
    pub(super) branch_checkout: Option<String>,
    pub(super) remote_checkout: Option<(String, String)>,
    pub(super) branch_rename: Option<String>,
    pub(super) open_branch_create: bool,
    pub(super) branch_create_start: Option<String>,
    pub(super) tag_checkout: Option<String>,
    pub(super) branch_delete: Option<String>,
    pub(super) open_tag_create: bool,
    pub(super) tag_delete: Option<String>,
    pub(super) copy_name: Option<String>,
    pub(super) remote_op: Option<(String, RemoteOp)>,
    pub(super) clear_stashes: bool,
    pub(super) open_stash_create: bool,
    pub(super) stash_op: Option<(String, StashOp)>,
    pub(super) branch_op: Option<(String, BranchOp)>,
    pub(super) open_worktree_create: bool,
    pub(super) worktree_op: Option<(String, WorktreeOp)>,
    pub(super) open_worktree: Option<PathBuf>,
    pub(super) open_submodule_add: bool,
    pub(super) submodule_op: Option<(String, SubmoduleOp)>,
    pub(super) sync_submodule: Option<String>,
    pub(super) deinit_submodule: Option<String>,
    pub(super) open_remote_add: bool,
    pub(super) remote_rename: Option<String>,
    pub(super) remote_url: Option<String>,
    pub(super) remote_settings: Option<String>,
    pub(super) remote_remove: Option<String>,
    pub(super) sidebar_action: Option<SidebarAction>,
    pub(super) copy_sha: Option<String>,
    pub(super) copy_path: Option<String>,
    pub(super) new_change: Option<usize>,
}

pub(super) fn show(
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    outline: &mut sidebar::Outline,
    pins: Option<&BTreeSet<String>>,
    events: &mut Actions,
    mode: &mut RepoMode,
) {
    let theme = ui.theme();
    ui.column().fill().children(|ui| {
        ui.row().w_fill().p(10).children(|ui| {
            if gitrill_ui::theme::field(ui, |ui| {
                ui.text_input(&mut outline.query)
                    .icon(I::Search)
                    .placeholder(if outline.focus == Some(SidebarSection::Stashes) {
                        t!("repo-stashes")
                    } else {
                        t!("repo-find-ref")
                    })
                    .aria_label(if outline.focus == Some(SidebarSection::Stashes) {
                        t!("repo-stashes")
                    } else {
                        t!("repo-find-ref")
                    })
                    .w_fill()
                    .changed()
            }) {
                outline.rows.clear();
            }
            if !outline.query.is_empty() && tool_button(ui, "refs-clear", I::Close, false, false) {
                outline.query.clear();
                outline.rows.clear();
            }
        });
        outline.prepare(&repo.snapshot, pins);
        if outline.empty {
            ui.text(t!("refs-empty")).muted().text_sm();
        }
        let list = ui
            .list(outline.rows.len())
            .fill()
            .row_height(32)
            .show(|ui, n| {
                let (kind, index, depth) = match &outline.rows[n] {
                    Row::Group(kind, count, open) => {
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().pr(12).gap(2).children(|ui| {
                                let label = if *kind == SidebarSection::Branches {
                                    t!("repo-local").to_string()
                                } else {
                                    t!(kind.label_key()).to_string()
                                };
                                let r = sidebar::disclosure(
                                    ui,
                                    &label,
                                    &label,
                                    sidebar::icon(*kind),
                                    8.,
                                    *open,
                                    true,
                                );
                                if sidebar::activated(ui, &r) {
                                    events.toggle = Some(kind.label_key().into());
                                }
                                ui.text(count).text_sm().muted();
                                if *kind == SidebarSection::Remotes
                                    && !outline.query.trim().is_empty()
                                {
                                    ui.icon(I::GitBranch).size(13);
                                    ui.text(outline.remote_branches)
                                        .text_sm()
                                        .muted()
                                        .tooltip(t!("repo-branches"));
                                }
                                let add = match kind {
                                    SidebarSection::Branches => {
                                        Some(("branch-create", &mut events.open_branch_create))
                                    }
                                    SidebarSection::Tags => {
                                        Some(("tag-create", &mut events.open_tag_create))
                                    }
                                    SidebarSection::Remotes => {
                                        Some(("remote-add", &mut events.open_remote_add))
                                    }
                                    SidebarSection::Stashes => {
                                        Some(("stash-create", &mut events.open_stash_create))
                                    }
                                    SidebarSection::Worktrees => {
                                        Some(("worktree-create", &mut events.open_worktree_create))
                                    }
                                    SidebarSection::Submodules => {
                                        Some(("submodule-add", &mut events.open_submodule_add))
                                    }
                                    _ => None,
                                };
                                if let Some((key, flag)) = add {
                                    if tool_button(ui, key, I::Plus, false, false) {
                                        *flag = true;
                                    }
                                } else {
                                    ui.row().w(24).children(|_| {});
                                }
                            })
                        });
                        return;
                    }
                    Row::Folder(key, depth, open) => {
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().children(|ui| {
                                let name = key.rsplit('/').next().unwrap_or(key);
                                let r = sidebar::disclosure(
                                    ui,
                                    name,
                                    name,
                                    if *open { I::FolderOpen } else { I::Folder },
                                    tree_indent(*depth),
                                    *open,
                                    false,
                                );
                                if sidebar::activated(ui, &r) {
                                    events.toggle = Some(key.clone());
                                }
                            })
                        });
                        return;
                    }
                    Row::Item(kind, i, depth) => (*kind, *i, *depth),
                };
                let snapshot = &repo.snapshot;
                match kind {
                    SidebarSection::Changes => {
                        let changes = &snapshot.changes;
                        let change = &changes[index];
                        let state = if change.is_conflicted() {
                            "!"
                        } else if change.index != gitrill_model::ChangeState::None {
                            change.index.badge()
                        } else {
                            change.worktree.badge()
                        };
                        let color = if change.is_conflicted() {
                            theme.danger
                        } else if change.index == gitrill_model::ChangeState::Added
                            || change.worktree == gitrill_model::ChangeState::Added
                        {
                            theme.success
                        } else if change.index == gitrill_model::ChangeState::Deleted
                            || change.worktree == gitrill_model::ChangeState::Deleted
                        {
                            theme.danger
                        } else {
                            theme.muted_foreground
                        };
                        let (_, change_row) = sidebar::highlighted_row(ui, false, |ui| {
                            ui.row()
                                .fill()
                                .items_center()
                                .gap(6)
                                .px(12)
                                .children_with_response(|ui| {
                                    ui.text(state).mono().text_color(color).w(14);
                                    ui.text(&change.path).truncate().w_fill();
                                })
                        });
                        if change_row.clicked() {
                            *mode = RepoMode::WorkingCopy;
                            events.new_change = Some(index);
                        }
                    }
                    SidebarSection::Pinned | SidebarSection::Branches => {
                        let branches = &snapshot.branches;
                        let branch = &branches[index];
                        let target = if branch.is_detached_head {
                            branch.head.clone()
                        } else {
                            branch.full_name.clone()
                        };
                        let active = repo
                            .filter_ref
                            .as_ref()
                            .is_some_and(|filter| filter.full_name == target);
                        let marker = if branch.is_current { "●" } else { "○" };
                        let label = branch.friendly_name();
                        let track = if branch.upstream_gone {
                            t!("branch-upstream-gone").to_string()
                        } else {
                            branch.track_description()
                        };
                        sidebar::highlighted_row(ui, active, |ui| {
                            ui.row().fill().items_center().gap(6).pr(14).children(|ui| {
                                let pinned =
                                    pins.is_some_and(|set| set.contains(&branch.full_name));
                                let text = if kind == SidebarSection::Pinned {
                                    label.as_str()
                                } else {
                                    branch.name.rsplit('/').next().unwrap_or(&label)
                                };
                                let response = sidebar::tree_item(
                                    ui,
                                    format_args!("{marker} {label}"),
                                    text,
                                    if branch.is_current {
                                        I::Check
                                    } else if pinned {
                                        I::Pin
                                    } else {
                                        I::GitBranch
                                    },
                                    active,
                                    tree_indent(depth) + 15.,
                                );
                                if sidebar::activated(ui, &response) {
                                    events.sidebar_action = Some(if active {
                                        SidebarAction::ClearFilter
                                    } else {
                                        SidebarAction::Filter(FilterRef {
                                            label: branch.friendly_name(),
                                            full_name: target,
                                            ..Default::default()
                                        })
                                    });
                                }
                                ui.context_menu(&response).children(|ui| {
                                    if !branch.is_detached_head
                                        && ui
                                            .menu_item(if pinned {
                                                t!("repo-unpin")
                                            } else {
                                                t!("repo-pin")
                                            })
                                            .icon(I::Pin)
                                            .clicked()
                                    {
                                        events.pin = Some(branch.full_name.clone());
                                    }
                                    if ui
                                        .menu_item(t!("branch-checkout"))
                                        .icon(I::GitBranch)
                                        .disabled(branch.is_current || branch.is_detached_head)
                                        .clicked()
                                    {
                                        if branch.is_local {
                                            events.branch_checkout = Some(branch.name.clone());
                                        } else if let Some(remote) = &branch.remote {
                                            events.remote_checkout =
                                                Some((remote.clone(), branch.name.clone()));
                                        }
                                    }
                                    if ui
                                        .menu_item(t!("branch-create"))
                                        .icon(I::GitBranch)
                                        .clicked()
                                    {
                                        events.branch_create_start = Some(branch.name.clone());
                                        events.open_branch_create = true;
                                    }
                                    if ui
                                        .menu_item(t!("branch-rename"))
                                        .icon(I::Edit)
                                        .disabled(!branch.is_local || branch.is_detached_head)
                                        .clicked()
                                    {
                                        events.branch_rename = Some(branch.name.clone());
                                    }
                                    if ui
                                        .menu_item(t!("branch-merge"))
                                        .icon(I::GitMerge)
                                        .disabled(!branch.is_local || branch.is_current)
                                        .clicked()
                                    {
                                        events.branch_op =
                                            Some((branch.name.clone(), BranchOp::Merge));
                                    }
                                    if ui
                                        .menu_item(t!("branch-merge-noff"))
                                        .icon(I::GitMerge)
                                        .disabled(!branch.is_local || branch.is_current)
                                        .clicked()
                                    {
                                        events.branch_op =
                                            Some((branch.name.clone(), BranchOp::MergeNoFF));
                                    }
                                    if ui
                                        .menu_item(t!("branch-rebase"))
                                        .icon(I::GitFork)
                                        .disabled(!branch.is_local || branch.is_current)
                                        .clicked()
                                    {
                                        events.branch_op =
                                            Some((branch.name.clone(), BranchOp::Rebase));
                                    }
                                    if ui
                                        .menu_item(t!("branch-delete"))
                                        .icon(I::Trash)
                                        .disabled(!branch.is_local || branch.is_current)
                                        .clicked()
                                    {
                                        events.branch_delete = Some(branch.name.clone());
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item(t!("copy-name")).icon(I::Copy).clicked() {
                                        events.copy_name = Some(branch.friendly_name());
                                    }
                                    if ui
                                        .menu_item(t!("branch-copy-sha"))
                                        .icon(I::Copy)
                                        .disabled(branch.head.is_empty())
                                        .clicked()
                                    {
                                        events.copy_sha = Some(branch.head.clone());
                                    }
                                });
                                if !track.is_empty() {
                                    let bg = if active {
                                        sidebar::selected_background(&theme)
                                    } else {
                                        theme.surface.mix(theme.foreground, 0.055)
                                    };
                                    ui.text(track).text_sm().text_color(
                                        gitrill_ui::theme::readable(
                                            gitrill_ui::theme::selection_ink(&theme),
                                            bg,
                                        ),
                                    );
                                }
                            })
                        });
                    }
                    SidebarSection::Tags => {
                        let tags = &snapshot.tags;
                        let tag = &tags[index];
                        let full_name = format!("refs/tags/{}", tag.name);
                        let active = repo
                            .filter_ref
                            .as_ref()
                            .is_some_and(|filter| filter.full_name == full_name);
                        sidebar::highlighted_row(ui, active, |ui| {
                            ui.row().fill().items_center().pr(12).children(|ui| {
                                let response = sidebar::tree_item(
                                    ui,
                                    &tag.name,
                                    &tag.name,
                                    I::Tag,
                                    active,
                                    tree_indent(0) + 15.,
                                );
                                if sidebar::activated(ui, &response) {
                                    events.sidebar_action = Some(if active {
                                        SidebarAction::ClearFilter
                                    } else {
                                        SidebarAction::Filter(FilterRef {
                                            label: tag.name.clone(),
                                            full_name,
                                            ..Default::default()
                                        })
                                    });
                                }
                                ui.context_menu(&response).children(|ui| {
                                    if ui.menu_item(t!("tag-create")).icon(I::Tag).clicked() {
                                        events.open_tag_create = true;
                                    }
                                    if ui.menu_item(t!("tag-delete")).icon(I::Trash).clicked() {
                                        events.tag_delete = Some(tag.name.clone());
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item(t!("tag-checkout")).icon(I::Locate).clicked() {
                                        events.tag_checkout = Some(tag.name.clone());
                                    }
                                    if ui
                                        .menu_item(t!("tag-create-branch"))
                                        .icon(I::GitBranch)
                                        .clicked()
                                    {
                                        events.branch_create_start = Some(tag.name.clone());
                                        events.open_branch_create = true;
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item(t!("copy-name")).icon(I::Copy).clicked() {
                                        events.copy_name = Some(tag.name.clone());
                                    }
                                    if ui.menu_item(t!("tag-copy-sha")).icon(I::Copy).clicked() {
                                        events.copy_sha = Some(tag.sha.clone());
                                    }
                                });
                            })
                        });
                    }
                    SidebarSection::Remotes => {
                        let remotes = &snapshot.remotes;
                        let remote = &remotes[index];
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().pr(12).children(|ui| {
                                let open = outline.remote_open(&remote.name);
                                let response = sidebar::disclosure(
                                    ui,
                                    format_args!(
                                        "{} ({})",
                                        remote.name,
                                        gitrill_git::remote_label(&remote.url)
                                    ),
                                    &remote.name,
                                    I::Cloud,
                                    tree_indent(0),
                                    open,
                                    false,
                                );
                                if sidebar::activated(ui, &response) {
                                    events.toggle = Some(format!("refs/remotes/{}", remote.name));
                                }
                                ui.context_menu(&response).children(|ui| {
                                    if ui
                                        .menu_item(t!("remote-fetch"))
                                        .icon(I::DownloadLine)
                                        .disabled(repo.working.mutating)
                                        .clicked()
                                    {
                                        events.remote_op =
                                            Some((remote.name.clone(), RemoteOp::Fetch));
                                    }
                                    if ui
                                        .menu_item(t!("remote-pull"))
                                        .icon(I::ArrowDown)
                                        .disabled(repo.working.mutating)
                                        .clicked()
                                    {
                                        events.remote_op =
                                            Some((remote.name.clone(), RemoteOp::Pull));
                                    }
                                    if ui
                                        .menu_item(t!("remote-push"))
                                        .icon(I::ArrowUp)
                                        .disabled(repo.working.mutating)
                                        .clicked()
                                    {
                                        events.remote_op =
                                            Some((remote.name.clone(), RemoteOp::Push));
                                    }
                                    if ui
                                        .menu_item(t!("remote-push-force"))
                                        .icon(I::Warning)
                                        .disabled(repo.working.mutating)
                                        .clicked()
                                    {
                                        events.remote_op =
                                            Some((remote.name.clone(), RemoteOp::PushForce));
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item(t!("remote-rename")).icon(I::Edit).clicked() {
                                        events.remote_rename = Some(remote.name.clone());
                                    }
                                    if ui
                                        .menu_item(t!("remote-change-url"))
                                        .icon(I::Link)
                                        .clicked()
                                    {
                                        events.remote_url = Some(remote.name.clone());
                                    }
                                    if ui
                                        .menu_item(t!("remote-settings"))
                                        .icon(I::Settings)
                                        .clicked()
                                    {
                                        events.remote_settings = Some(remote.name.clone());
                                    }
                                    if ui.menu_item(t!("remote-remove")).icon(I::Trash).clicked() {
                                        events.remote_remove = Some(remote.name.clone());
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item(t!("remote-copy-url")).icon(I::Copy).clicked() {
                                        events.copy_path = Some(remote.url.clone());
                                    }
                                });
                            })
                        });
                    }
                    SidebarSection::Stashes => {
                        let stashes = &snapshot.stashes;
                        let stash = &stashes[index];
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().pr(12).children(|ui| {
                                let label = format!("{} {}", stash.name, stash.subject());
                                let response = sidebar::tree_item(
                                    ui,
                                    &label,
                                    &label,
                                    I::Layers,
                                    false,
                                    tree_indent(0) + 15.,
                                );
                                ui.context_menu(&response).children(|ui| {
                                    if ui.menu_item(t!("stash-apply")).icon(I::Download).clicked() {
                                        events.stash_op =
                                            Some((stash.name.clone(), StashOp::Apply));
                                    }
                                    if ui.menu_item(t!("stash-pop")).icon(I::Archive).clicked() {
                                        events.stash_op = Some((stash.name.clone(), StashOp::Pop));
                                    }
                                    if ui.menu_item(t!("stash-drop")).icon(I::Trash).clicked() {
                                        events.stash_op = Some((stash.name.clone(), StashOp::Drop));
                                    }
                                });
                            })
                        });
                    }
                    SidebarSection::Worktrees => {
                        let worktrees = &snapshot.worktrees;
                        let worktree = &worktrees[index];
                        let name = Path::new(&worktree.path)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(&worktree.path);
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().pr(12).children(|ui| {
                                let label = match worktree.branch_name() {
                                    Some(branch) => format!("{name} {branch}"),
                                    None => format!("{name} {}", t!("repo-detached")),
                                };
                                let response = sidebar::tree_item(
                                    ui,
                                    &label,
                                    &label,
                                    I::Worktree,
                                    false,
                                    tree_indent(0) + 15.,
                                );
                                if sidebar::activated(ui, &response) {
                                    events.open_worktree = Some(PathBuf::from(&worktree.path));
                                }
                                ui.context_menu(&response).children(|ui| {
                                    if ui
                                        .menu_item(t!("worktree-open"))
                                        .icon(I::FolderOpen)
                                        .clicked()
                                    {
                                        events.open_worktree = Some(PathBuf::from(&worktree.path));
                                    }
                                    if worktree.is_locked {
                                        if ui
                                            .menu_item(t!("worktree-unlock"))
                                            .icon(I::Unlock)
                                            .clicked()
                                        {
                                            events.worktree_op =
                                                Some((worktree.path.clone(), WorktreeOp::Unlock));
                                        }
                                    } else if ui
                                        .menu_item(t!("worktree-lock"))
                                        .icon(I::Lock)
                                        .clicked()
                                    {
                                        events.worktree_op =
                                            Some((worktree.path.clone(), WorktreeOp::Lock));
                                    }
                                    if ui.menu_item(t!("worktree-remove")).icon(I::Trash).clicked()
                                    {
                                        events.worktree_op =
                                            Some((worktree.path.clone(), WorktreeOp::Remove));
                                    }
                                    ui.menu_separator();
                                    if ui
                                        .menu_item(t!("working-copy-path"))
                                        .icon(I::Copy)
                                        .clicked()
                                    {
                                        events.copy_path = Some(worktree.path.clone());
                                    }
                                });
                            })
                        });
                    }
                    SidebarSection::Submodules => {
                        let submodules = &snapshot.submodules;
                        let submodule = &submodules[index];
                        sidebar::highlighted_row(ui, false, |ui| {
                            ui.row().fill().items_center().pr(12).children(|ui| {
                                let label = format!(
                                    "{} ({})",
                                    submodule.path,
                                    t!(submodule_status_key(submodule.status))
                                );
                                let response = sidebar::tree_item(
                                    ui,
                                    &label,
                                    &label,
                                    I::Modules,
                                    false,
                                    tree_indent(0) + 15.,
                                );
                                ui.context_menu(&response).children(|ui| {
                                    if ui
                                        .menu_item(t!("submodule-update"))
                                        .icon(I::ArrowDown)
                                        .clicked()
                                    {
                                        events.submodule_op =
                                            Some((submodule.path.clone(), SubmoduleOp::Update));
                                    }
                                    if ui
                                        .menu_item(t!("submodule-update-recursive"))
                                        .icon(I::DownloadLine)
                                        .clicked()
                                    {
                                        events.submodule_op = Some((
                                            submodule.path.clone(),
                                            SubmoduleOp::UpdateRecursive,
                                        ));
                                    }
                                    if ui
                                        .menu_item(t!("submodule-sync"))
                                        .icon(I::Refresh)
                                        .clicked()
                                    {
                                        events.sync_submodule = Some(submodule.path.clone());
                                    }
                                    if ui
                                        .menu_item(t!("submodule-init"))
                                        .icon(I::Modules)
                                        .disabled(submodule.status != SubmoduleStatus::NotInited)
                                        .clicked()
                                    {
                                        events.submodule_op =
                                            Some((submodule.path.clone(), SubmoduleOp::Init));
                                    }
                                    if ui
                                        .menu_item(t!("submodule-deinit"))
                                        .icon(I::Trash)
                                        .clicked()
                                    {
                                        events.deinit_submodule = Some(submodule.path.clone());
                                    }
                                    ui.menu_separator();
                                    if ui
                                        .menu_item(t!("working-copy-path"))
                                        .icon(I::Copy)
                                        .clicked()
                                    {
                                        events.copy_path = Some(submodule.path.clone());
                                    }
                                    if ui
                                        .menu_item(t!("submodule-copy-url"))
                                        .icon(I::Copy)
                                        .disabled(submodule.url.is_empty())
                                        .clicked()
                                    {
                                        events.copy_path = Some(submodule.url.clone());
                                    }
                                });
                            })
                        });
                    }
                }
            });
        if let Some(group) = outline.jump.take()
            && let Some(n) = outline
                .rows
                .iter()
                .position(|r| matches!(r,Row::Group(g,_,_) if *g==group))
        {
            ui.scroll_to_row(&list, n);
        }
    });
}

// Align leaf icons with the folder icon after its disclosure chevron.
fn tree_indent(depth: usize) -> f32 {
    8. + (depth.min(6) + 1) as f32 * 16.
}
