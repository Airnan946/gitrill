//! The helper accepts a single request on an inherited pipe. It derives the
//! target from the running installation, never from a release or download URL.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    process::{Child, ChildStdin, Stdio},
    thread,
    time::Duration,
};
const ACK: &str = "GITRILL_RESTART_TOKEN";
const WAIT: Duration = Duration::from_millis(100);
const FAILED: &str = "update-recovery";

#[derive(Default, Serialize, Deserialize)]
pub struct Session {
    pub paths: Vec<PathBuf>,
    pub active: Option<PathBuf>,
}
#[derive(Serialize, Deserialize)]
struct Request {
    exe: PathBuf,
    token: String,
    session: Session,
    version: String,
}
pub struct Pending {
    child: Child,
    pipe: ChildStdin,
}
impl Pending {
    pub fn commit(mut self) -> Result<()> {
        self.pipe.write_all(b"Y").map_err(|_| FAILED)?;
        // Keep the pipe open until the OS closes the parent's handles at exit.
        std::mem::forget(self);
        Ok(())
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.pipe.write_all(b"N");
        let _ = self.child.wait();
    }
}
fn lock(dir: &Path) -> Result<fs::File> {
    let path = dir.join("install.lock");
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| STORAGE)?;
    file.try_lock().map_err(|_| "update-busy")?;
    Ok(file)
}
fn token() -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 24];
    SystemRandom::new().fill(&mut bytes).map_err(|_| FAILED)?;
    Ok(hex(&bytes))
}
pub fn resume() -> Result<Option<Session>> {
    if KEY.is_empty() {
        return Ok(None);
    }
    let dir = cache()?;
    let Some(value) = std::env::var_os(ACK) else {
        if dir.join("install.lock").exists() {
            drop(lock(&dir)?)
        }
        return Ok(None);
    };
    let request: Request = serde_json::from_slice(&read(&dir.join("restart.json"), 1024 * 1024)?)
        .map_err(|_| FAILED)?;
    ensure(
        request.token == value.to_string_lossy()
            && request.version == VERSION
            && (request.exe == std::env::current_exe().map_err(|_| FAILED)?
                || image(&std::env::current_exe().map_err(|_| FAILED)?).as_ref()
                    == Some(&request.exe)),
    )?;
    Ok(Some(request.session))
}
pub fn acknowledge() -> Result<()> {
    let dir = cache()?;
    let value = std::env::var(ACK).map_err(|_| FAILED)?;
    store(&dir, "healthy", value.as_bytes())
}
pub fn prepare(session: Session, target: &str) -> Result<Pending> {
    let dir = cache()?;
    let exe = std::env::current_exe().map_err(|_| MANUAL)?;
    let request = Request {
        exe: exe.clone(),
        token: token()?,
        session,
        version: target.to_owned(),
    };
    let mut bytes = serde_json::to_vec(&request).map_err(|_| FAILED)?;
    ensure(bytes.len() < 1024 * 1024)?;
    bytes.push(b'\n');
    let temp = tempfile::Builder::new()
        .prefix("helper-")
        .tempdir_in(&dir)
        .map_err(|_| STORAGE)?;
    let copy = temp.path().join(exe.file_name().ok_or(MANUAL)?);
    fs::copy(&exe, &copy).map_err(|_| STORAGE)?;
    let mut child = Command::new(&copy)
        .arg("--update-helper")
        .env("GITRILL_CONFIG_DIR", dir.parent().ok_or(STORAGE)?)
        .env_remove(ACK)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| MANUAL)?;
    let mut pipe = child.stdin.take().ok_or(FAILED)?;
    pipe.write_all(&bytes).map_err(|_| FAILED)?;
    let mut ready = [0; 1];
    child
        .stdout
        .take()
        .ok_or(FAILED)?
        .read_exact(&mut ready)
        .map_err(|_| MANUAL)?;
    if ready != [1] {
        let _ = child.wait();
        return Err(PROBLEMS
            .get(ready[0].saturating_sub(2) as usize)
            .copied()
            .unwrap_or(MANUAL));
    }
    let _ = temp.keep();
    Ok(Pending { child, pipe })
}
fn same_location(path: &Path) -> bool {
    let Ok(real) = path.canonicalize() else {
        return false;
    };
    if cfg!(windows) {
        let norm = |p: &Path| {
            p.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('/', r"\")
                .to_lowercase()
        };
        norm(path) == norm(&real)
    } else {
        real == path
    }
}
struct Swap {
    target: PathBuf,
    stage: tempfile::TempDir,
    switched: bool,
}
impl Swap {
    fn new(target: &Path, source: &Path) -> Result<Self> {
        let parent = target.parent().ok_or(MANUAL)?;
        ensure(target.is_file() && !target.is_symlink() && same_location(target))?;
        let stage = tempfile::Builder::new()
            .prefix(".gitrill-")
            .tempdir_in(parent)
            .map_err(|_| MANUAL)?;
        fs::copy(source, stage.path().join("new")).map_err(|_| STORAGE)?;
        Ok(Self {
            target: target.into(),
            stage,
            switched: false,
        })
    }
    fn switch(&mut self) -> Result<()> {
        let old = self.stage.path().join("old");
        fs::rename(&self.target, &old).map_err(|_| FAILED)?;
        self.switched = true;
        fs::rename(self.stage.path().join("new"), &self.target).map_err(|_| FAILED)
    }
    fn rollback(&mut self) -> Result<()> {
        if self.switched {
            if self.target.exists() {
                fs::rename(&self.target, self.stage.path().join("failed")).map_err(|_| FAILED)?
            }
            fs::rename(self.stage.path().join("old"), &self.target).map_err(|_| FAILED)?;
            self.switched = false;
        }
        Ok(())
    }
}
fn plan(exe: &Path, path: &Path, r: &Release, kind: &str) -> Result<Vec<Swap>> {
    let tmp = tempfile::tempdir().map_err(|_| STORAGE)?;
    let root = exe.parent().ok_or(MANUAL)?;
    match kind {
        "app.zip" => {
            let app = exe.ancestors().nth(3).ok_or(MANUAL)?;
            if !app.ends_with("GitRill.app")
                || app.starts_with("/Volumes")
                || app.to_string_lossy().contains("/AppTranslocation/")
                || exe != app.join("Contents/MacOS/gitrill")
            {
                return Err(MANUAL);
            }
            let team = mac_bundle(app, VERSION)?;
            let stage = tempfile::Builder::new()
                .prefix(".gitrill-")
                .tempdir_in(app.parent().ok_or(MANUAL)?)
                .map_err(|_| MANUAL)?;
            archive(path, stage.path(), r, kind)?;
            let new = stage.path().join("GitRill.app");
            ensure(team == mac_bundle(&new, &r.version)?)?;
            fs::rename(new, stage.path().join("new")).map_err(|_| STORAGE)?;
            Ok(vec![Swap {
                target: app.into(),
                stage,
                switched: false,
            }])
        }
        "portable.zip" => {
            ensure(exe.ends_with("gitrill.exe") && read(&root.join(WINDOWS[1]), 2)? == b"1\n")?;
            archive(path, tmp.path(), r, kind)?;
            WINDOWS
                .iter()
                .map(|n| Swap::new(&root.join(n), &tmp.path().join(n)))
                .collect()
        }
        "portable.tar.gz" => {
            archive(path, tmp.path(), r, kind)?;
            let prefix = root.parent().ok_or(MANUAL)?;
            ensure(exe.ends_with("bin/gitrill") && !exe.starts_with("/usr"))?;
            let home = PathBuf::from(std::env::var_os("HOME").ok_or(MANUAL)?);
            let share = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share"));
            if prefix == home.join(".local") {
                let marker = share.join("doc/gitrill/gitrill.install");
                ensure(
                    fs::read_to_string(marker).ok()
                        == Some(format!("user\n{}\n{}\n", root.display(), share.display())),
                )?;
                let mut swaps = vec![Swap::new(exe, &tmp.path().join(LINUX[0]))?];
                for name in &LINUX[2..5] {
                    let src = tmp.path().join(name);
                    if name.ends_with(".desktop") {
                        let data = fs::read_to_string(&src).map_err(|_| INVALID)?;
                        ensure(
                            !exe.to_string_lossy()
                                .contains(['\n', '"', '%', '$', '`', '\\']),
                        )?;
                        fs::write(
                            &src,
                            data.replace(
                                "Exec=gitrill %f",
                                &format!("Exec=\"{}\" %f", exe.display()),
                            ),
                        )
                        .map_err(|_| STORAGE)?;
                    }
                    swaps.push(Swap::new(&share.join(&name[6..]), &src)?);
                }
                Ok(swaps)
            } else {
                ensure(
                    read(&prefix.join(LINUX[5]), 64)? == format!("archive\n{VERSION}\n").as_bytes(),
                )?;
                LINUX
                    .iter()
                    .map(|n| Swap::new(&prefix.join(n), &tmp.path().join(n)))
                    .collect()
            }
        }
        "portable.AppImage" => {
            let target = image(exe).ok_or(MANUAL)?;
            let swap = Swap::new(&target, path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    swap.stage.path().join("new"),
                    fs::Permissions::from_mode(0o755),
                )
                .map_err(|_| STORAGE)?;
            }
            Ok(vec![swap])
        }
        _ => Err(MANUAL),
    }
}
fn launch(exe: &Path, request: &Request, dir: &Path) -> Result<()> {
    let mut child = Command::new(exe)
        .env_remove("APPIMAGE")
        .env_remove("APPDIR")
        .env(ACK, &request.token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    for _ in 0..300 {
        if child.try_wait().map_err(|_| FAILED)?.is_some() {
            return Err(FAILED);
        }
        if read(&dir.join("healthy"), 64).is_ok_and(|b| b == request.token.as_bytes()) {
            return Ok(());
        }
        thread::sleep(WAIT);
    }
    // Never restore files underneath a live application.
    child.wait().map_err(|_| FAILED)?;
    Err(FAILED)
}
const PROBLEMS: &[&str] = &[
    MANUAL,
    FAILED,
    INVALID,
    STORAGE,
    "update-system-lock",
    "update-system-deps",
    "update-system-repair",
    "update-system-cancel",
    "update-system-signature",
    "update-busy",
];
pub fn helper() -> Result<()> {
    let result = transaction();
    if let Err(key) = result {
        let code = PROBLEMS.iter().position(|v| *v == key).unwrap_or_default();
        let _ = std::io::stdout().write_all(&[code as u8 + 2]);
    }
    result
}
fn transaction() -> Result<()> {
    use std::io::BufRead;
    let dir = cache()?;
    let _lock = lock(&dir)?;
    if dir.join("recovery.json").exists() {
        return Err(FAILED);
    }
    let me = std::env::current_exe().map_err(|_| FAILED)?;
    let folder = me.parent().ok_or(FAILED)?;
    ensure(
        folder.parent().and_then(|v| v.canonicalize().ok()) == dir.canonicalize().ok()
            && folder
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("helper-")),
    )?;
    let mut input = std::io::stdin().lock();
    let mut raw = Vec::new();
    input
        .by_ref()
        .take(1024 * 1024)
        .read_until(b'\n', &mut raw)
        .map_err(|_| FAILED)?;
    let request: Request = serde_json::from_slice(&raw).map_err(|_| FAILED)?;
    let exe = &request.exe;
    ensure(same_location(exe) && read(&me, 256 << 20)? == read(exe, 256 << 20)?)?;
    compatible()?;
    let r = cached(&dir)?;
    ensure(r.newer() && r.version == request.version)?;
    let kind = super::kind_for(exe);
    let asset = r.asset(kind)?;
    let path = dir.join(&asset.file.name);
    verify_file(&path, &asset.file)?;
    let system_package = matches!(kind, "package.deb" | "package.rpm");
    let setup = kind == "setup.exe";
    let mut swaps = if setup {
        system::registered(exe, VERSION)?;
        system::windows_version(&path, &r.version, true)?;
        let notice = exe.with_file_name("resources").join("Notices.txt");
        vec![Swap::new(exe, exe)?, Swap::new(&notice, &notice)?]
    } else if system_package {
        // Keep the current desktop running while the OS requests consent.
        system::packagekit(exe, &path, kind, &r)?;
        vec![]
    } else {
        plan(exe, &path, &r, kind)?
    };
    let run = if kind == "portable.AppImage" {
        &swaps[0].target
    } else {
        exe
    }
    .clone();
    std::io::stdout()
        .write_all(&[1])
        .and_then(|_| std::io::stdout().flush())
        .map_err(|_| FAILED)?;
    let mut cmd = [0; 1];
    input.read_exact(&mut cmd).map_err(|_| FAILED)?;
    if cmd != *b"Y" {
        return Ok(());
    }
    ensure(input.read(&mut cmd).map_err(|_| FAILED)? == 0)?;
    thread::sleep(Duration::from_millis(400));
    let journal = serde_json::to_vec(
        &swaps
            .iter()
            .map(|s| (&s.target, s.stage.path()))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| FAILED)?;
    store(&dir, "recovery.json", &journal)?;
    if kind == "portable.AppImage" {
        let mut item: Request = serde_json::from_slice(&raw).map_err(|_| FAILED)?;
        item.exe = run.clone();
        raw = serde_json::to_vec(&item).map_err(|_| FAILED)?;
    }
    store(&dir, "restart.json", &raw)?;
    let result = (|| {
        verify_file(&path, &asset.file)?;
        if system_package {
            ensure(package_db(exe, kind, &r.version))?;
        } else {
            if kind != "portable.AppImage" {
                ensure(read(&me, 256 << 20)? == read(exe, 256 << 20)?)?;
            }
            if setup {
                system::registered(exe, VERSION)?;
                for swap in &mut swaps {
                    fs::rename(swap.stage.path().join("new"), swap.stage.path().join("old"))
                        .map_err(|_| FAILED)?;
                    swap.switched = true;
                }
                system::setup(exe, &path, &r.version)?;
            } else {
                for swap in &mut swaps {
                    swap.switch()?
                }
            }
        }
        launch(&run, &request, &dir)
    })();
    if result.is_err() {
        let mut failed = false;
        for swap in swaps.iter_mut().rev() {
            failed |= swap.rollback().is_err()
        }
        if setup && swaps.iter().any(|s| s.switched) {
            failed = true;
        }
        if setup && !failed {
            failed = system::restore_registration().is_err()
                || system::registered(exe, VERSION).is_err();
        }
        if failed || system_package {
            for s in swaps {
                let _ = s.stage.keep();
            }
            return Err(FAILED);
        }
        store(&dir, "failed", b"rollback")?;
        drop(_lock);
        let _ = Command::new(run).env_remove(ACK).spawn();
    } else {
        let _ = fs::remove_file(dir.join("failed"));
        let _ = fs::remove_file(path);
    }
    for name in ["recovery.json", "restart.json", "healthy"] {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_file(me.as_path());
    let _ = fs::remove_dir(folder);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_resources_accept_archive_separators_in_a_native_path() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("便携 GitRill");
        fs::create_dir_all(root.join("resources")).unwrap();
        let native = root.join("resources").join("Notices.txt");
        fs::write(&native, b"old").unwrap();
        let source = tmp.path().join("new");
        fs::write(&source, b"new").unwrap();
        let mut swap = Swap::new(&root.join("resources/Notices.txt"), &source).unwrap();
        swap.switch().unwrap();
        assert_eq!(fs::read(&native).unwrap(), b"new");
        swap.rollback().unwrap();
        assert_eq!(fs::read(native).unwrap(), b"old");
    }
    #[test]
    fn interrupted_swap_recovers_original_and_leaves_user_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let file = root.join("gitrill");
        let data = root.join("data");
        let source = root.join("source");
        fs::write(&file, b"old").unwrap();
        fs::write(&data, b"mine").unwrap();
        fs::write(&source, b"new").unwrap();
        let mut swap = Swap::new(&file, &source).unwrap();
        swap.switch().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        swap.rollback().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"old");
        let mut swap = Swap::new(&file, &source).unwrap();
        fs::remove_file(swap.stage.path().join("new")).unwrap();
        assert!(swap.switch().is_err());
        swap.rollback().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(fs::read(data).unwrap(), b"mine");
    }
}
