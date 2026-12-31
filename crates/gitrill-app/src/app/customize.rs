//! User-configurable application commands and local, opt-in author portraits.
use super::*;
use inspector::Read;

const COMMANDS: [(&str, &str); 5] = [
    ("welcome-open", "mod-o"),
    ("nav-commands", "mod-p"),
    ("repo-search-placeholder", "mod-f"),
    ("repo-settings", "mod-,"),
    ("repo-refresh", "f5"),
];
pub(super) fn has_keys(query: &str) -> bool {
    COMMANDS
        .iter()
        .any(|(key, _)| preferences::matches(query, key, &[]))
}

fn parse(text: &str) -> Option<Shortcut> {
    let key = Shortcut::parse(text)?;
    let m = key.mods;
    if m.cmd
        || m.ctrl
        || m.alt
        || text
            .trim()
            .to_ascii_lowercase()
            .strip_prefix('f')
            .and_then(|s| s.parse::<u8>().ok())
            .is_some_and(|n| (1..=12).contains(&n))
    {
        Some(key)
    } else {
        None
    }
}

fn bindings(values: &[String]) -> Result<Vec<Shortcut>, &'static str> {
    let mut keys = Vec::new();
    for text in values {
        let key = parse(text).ok_or("keys-invalid")?;
        if keys.contains(&key)
            || ['a', 'c', 'x', 'v', 'z']
                .iter()
                .any(|ch| key == Shortcut::command(*ch))
        {
            return Err("keys-conflict");
        }
        keys.push(key);
    }
    Ok(keys)
}

pub(super) fn is_bound(prefs: &Preferences, shortcut: Shortcut) -> bool {
    (0..COMMANDS.len()).any(|i| key(prefs, i) == shortcut)
}

pub(super) fn key(prefs: &Preferences, index: usize) -> Shortcut {
    let (id, default) = COMMANDS[index];
    prefs
        .shortcuts
        .get(id)
        .and_then(|s| parse(s))
        .unwrap_or_else(|| Shortcut::parse(default).unwrap())
}

#[derive(Default)]
pub(super) struct Customization {
    draft: Vec<String>,
    avatars: Read<HashMap<String, Bitmap>>,
}
impl Customization {
    pub fn unsaved(&self, prefs: &Preferences) -> bool {
        COMMANDS.iter().zip(&self.draft).any(|((id, default), s)| {
            s.trim()
                != prefs
                    .shortcuts
                    .get(*id)
                    .map(String::as_str)
                    .unwrap_or(default)
        })
    }
    pub fn reset_key_draft(&mut self) {
        self.draft.clear();
    }

    pub fn keys(&mut self, ui: &mut Ui<'_>, prefs: &mut Preferences, query: &str) -> bool {
        if self.draft.is_empty() {
            self.draft = COMMANDS
                .iter()
                .map(|(id, d)| {
                    prefs
                        .shortcuts
                        .get(*id)
                        .cloned()
                        .unwrap_or_else(|| d.to_string())
                })
                .collect();
        }
        ui.row().w_fill().py(8).children(|ui| {
            ui.text(t!("keys-help")).w_fill().muted().text_sm();
        });
        for ((id, _), value) in COMMANDS.iter().zip(&mut self.draft) {
            if !preferences::matches(query, id, &[]) {
                continue;
            }
            ui.separator();
            preferences::setting_row(ui, id, |ui| {
                ui.text(parse(value).map(|s| s.to_string()).unwrap_or_default())
                    .muted();
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(value).aria_label(t!(id)).w(145);
                });
            });
        }
        let result = bindings(&self.draft);
        if let Err(message) = result {
            ui.alert(t!(message)).danger();
        }
        let mut save = false;
        let mut reset = false;
        ui.row()
            .w_fill()
            .pt(10)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.text(format!(
                    "↑ ↓  {}    Esc  {}",
                    t!("keys-move"),
                    t!("keys-close")
                ))
                .text_sm()
                .muted()
                .truncate()
                .w_fill();
                if ui.button(t!("keys-reset")).ghost().clicked() {
                    reset = true;
                }
                if ui
                    .button(t!("settings-save"))
                    .primary()
                    .disabled(result.is_err())
                    .clicked()
                {
                    prefs.shortcuts = COMMANDS
                        .iter()
                        .zip(&self.draft)
                        .map(|((id, _), s)| (id.to_string(), s.trim().to_owned()))
                        .collect();
                    save = true;
                }
            });
        if guard::confirm_change(
            ui,
            "review-keys",
            reset.then(|| ((), t!("review-keys-note").to_string())),
        )
        .is_some()
        {
            self.draft.clear();
            prefs.shortcuts.clear();
            save = true;
        }
        save
    }
    pub fn poll(&mut self, ui: &mut Ui<'_>, prefs: &mut Preferences) -> bool {
        let mut changed = false;
        if let Some(path) = ui.file_dialog_result("avatars").and_then(|v| v.first()) {
            prefs.avatar_folder = Some(path.clone());
            self.avatars = Read::Idle;
            changed = true;
        }
        if matches!(self.avatars, Read::Idle)
            && let Some(folder) = prefs.avatar_folder.clone()
        {
            self.avatars.local_preview(&ui.waker(), move |token| {
                let entries = folder.read_dir().map_err(|e| e.to_string())?;
                let mut cache = HashMap::new();
                for file in entries.flatten() {
                    if token.is_cancelled() || cache.len() >= 128 {
                        break;
                    }
                    let name = file.file_name();
                    let path = Path::new(&name);
                    // Ignore unrelated files before any per-entry stat or open.
                    if !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                        || !file.file_type().is_ok_and(|t| t.is_file())
                    {
                        continue;
                    }
                    let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if let Some(bitmap) = read_portrait(&file.path()) {
                        cache.insert(name.to_lowercase(), bitmap);
                    }
                }
                Ok(cache)
            });
        }
        self.avatars.poll();
        changed
    }
    pub fn picture(&self, email: &str, name: &str) -> Option<&Bitmap> {
        if let Read::Ready(cache) = &self.avatars {
            cache
                .get(&email.to_lowercase())
                .or_else(|| cache.get(&name.to_lowercase()))
        } else {
            None
        }
    }
    pub fn folder(&mut self, ui: &mut Ui<'_>, prefs: &mut Preferences) -> bool {
        let mut changed = false;
        let mut clear = None;
        preferences::setting_row(ui, "avatar-source", |ui| {
            if let Some(path) = &prefs.avatar_folder {
                ui.text(path.display())
                    .truncate()
                    .w(148)
                    .tooltip(path.display().to_string());
                if tool_button(ui, "avatar-reload", I::Refresh, false, false) {
                    self.avatars = Read::Idle;
                }
                if ui.button(t!("avatar-clear")).small().clicked() {
                    clear = Some((path.clone(), path.display().to_string()));
                }
            }
            if ui.button(t!("create-browse")).small().clicked() {
                ui.show_file_dialog(
                    "avatars",
                    FileDialog::open_folder().title(t!("avatar-source").to_string()),
                );
            }
        });
        if matches!(self.avatars, Read::Failed(_)) {
            ui.alert(t!("avatar-failed")).warning();
        }
        ui.row().w_fill().pb(8).children(|ui| {
            ui.text(t!("avatar-help")).text_sm().muted().w_fill();
        });
        if let Some(path) = guard::confirm_change(ui, "review-avatar", clear)
            && prefs.avatar_folder.as_ref() == Some(&path)
        {
            prefs.avatar_folder = None;
            self.avatars = Read::Idle;
            changed = true;
        }
        changed
    }
}

fn read_portrait(path: &Path) -> Option<Bitmap> {
    use std::io::Read;
    const LIMIT: u64 = 1024 * 1024;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    portrait(&bytes)
}

fn portrait(bytes: &[u8]) -> Option<Bitmap> {
    for offset in [16, 20] {
        if u32::from_be_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?) > 256 {
            return None;
        }
    }
    Bitmap::from_png(bytes).ok()
}

#[test]
fn checks_shortcut_collisions_and_limits() {
    assert_eq!(
        bindings(&["mod-j".into(), "MOD-J".into()]),
        Err("keys-conflict")
    );
    assert!(bindings(&["f3".into(), "mod-shift-j".into()]).is_ok());
    assert!(parse("s").is_none());
    assert!(portrait(&[0; 32]).is_none());
}
