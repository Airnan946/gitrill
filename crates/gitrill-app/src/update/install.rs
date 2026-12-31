//! Recognize the installed tree separately from the preferences location.
use super::*;
use std::{collections::BTreeSet, process::Command};
mod handoff;
mod system;
pub use handoff::{Pending, Session, acknowledge, helper, prepare, resume};

const MANUAL: &str = "update-manual";
const LINUX: &[&str] = &[
    "bin/gitrill",
    "install.sh",
    "share/applications/cn.airnan.gitrill.desktop",
    "share/icons/hicolor/1024x1024/apps/gitrill.png",
    "share/doc/gitrill/Notices.txt",
    "share/doc/gitrill/gitrill.install",
];
const WINDOWS: &[&str] = &["gitrill.exe", "gitrill.portable", "resources/Notices.txt"];
const MAC: &[&str] = &[
    "GitRill.app/Contents/Info.plist",
    "GitRill.app/Contents/MacOS/gitrill",
    "GitRill.app/Contents/Resources/Notices.txt",
    "GitRill.app/Contents/Resources/AppIcon.icns",
    "GitRill.app/Contents/_CodeSignature/CodeResources",
];
fn output(cmd: &mut Command) -> Result<String> {
    let out = cmd.output().map_err(|_| MANUAL)?;
    ensure(out.status.success())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn image(exe: &Path) -> Option<PathBuf> {
    let app = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mount = PathBuf::from(std::env::var_os("APPDIR")?);
    if !app.is_absolute()
        || app.is_symlink()
        || !app.is_file()
        || mount.join("usr/bin/gitrill") != exe
    {
        return None;
    }
    let filename = app.file_name()?.to_string_lossy().to_string();
    let mounts = fs::read_to_string("/proc/self/mountinfo").ok()?;
    mounts
        .lines()
        .any(|s| {
            s.split_whitespace().nth(4) == mount.to_str()
                && s.contains(" - fuse.")
                && s.contains(&filename)
        })
        .then_some(app)
}
fn package_db(exe: &Path, kind: &str, v: &str) -> bool {
    if exe != Path::new("/usr/bin/gitrill") {
        return false;
    }
    if kind == "package.deb" {
        let arch = if arch() == "x64" { "amd64" } else { "arm64" };
        output(Command::new("/usr/bin/dpkg-query").args(["-S", "/usr/bin/gitrill"]))
            .ok()
            .as_deref()
            == Some("gitrill: /usr/bin/gitrill")
            && output(Command::new("/usr/bin/dpkg-query").args([
                "-W",
                "-f=${Status} ${Version} ${Architecture}",
                "gitrill",
            ]))
            .ok()
                == Some(format!("install ok installed {v} {arch}"))
    } else {
        output(Command::new("/usr/bin/rpm").args([
            "-qf",
            "/usr/bin/gitrill",
            "--qf",
            "%{NAME} %{VERSION}-%{RELEASE} %{ARCH}",
        ]))
        .ok()
            == Some(format!("gitrill {v}-1 {}", std::env::consts::ARCH))
    }
}
pub fn compatible() -> Result<()> {
    let supported = match std::env::consts::OS {
        "macos" => output(Command::new("/usr/bin/sw_vers").arg("-productVersion"))?
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n >= 11),
        "linux" => {
            let libc = output(Command::new("/usr/bin/getconf").arg("GNU_LIBC_VERSION"))?;
            libc.strip_prefix("glibc ")
                .and_then(|v| v.split_once('.'))
                .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))
                .is_some_and(|n| n >= (2, 35))
        }
        "windows" => system::supported_windows(),
        _ => false,
    };
    supported.then_some(()).ok_or("update-platform")
}
pub fn kind() -> &'static str {
    kind_for(&std::env::current_exe().unwrap_or_default())
}
fn kind_for(exe: &Path) -> &'static str {
    match std::env::consts::OS {
        "macos" => "app.zip",
        "windows"
            if fs::read(exe.with_file_name("gitrill.portable"))
                .as_deref()
                .ok()
                == Some(b"1\n") =>
        {
            "portable.zip"
        }
        "windows" => "setup.exe",
        _ if image(exe).is_some() => "portable.AppImage",
        _ if package_db(exe, "package.deb", VERSION) => "package.deb",
        _ if package_db(exe, "package.rpm", VERSION) => "package.rpm",
        _ => "portable.tar.gz",
    }
}
fn write_entry(mut src: impl Read, dest: &Path, size: u64, executable: bool) -> Result<()> {
    ensure((1..=256 * 1024 * 1024).contains(&size))?;
    fs::create_dir_all(dest.parent().ok_or(INVALID)?).map_err(|_| STORAGE)?;
    let mut dst = fs::File::create_new(dest).map_err(|_| STORAGE)?;
    let n = std::io::copy(&mut src.by_ref().take(size + 1), &mut dst).map_err(|_| INVALID)?;
    ensure(n == size)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        dst.set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(|_| STORAGE)?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    dst.sync_all().map_err(|_| STORAGE)
}
fn archive(path: &Path, dest: &Path, r: &Release, kind: &str) -> Result<()> {
    let file = fs::File::open(path).map_err(|_| STORAGE)?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let required = match kind {
        "app.zip" => MAC,
        "portable.zip" => WINDOWS,
        "portable.tar.gz" => LINUX,
        _ => return Err(INVALID),
    };
    let mut entry = |name: &str, is_dir: bool, size: u64, src: &mut dyn Read| -> Result<()> {
        let name = name.trim_end_matches('/');
        ensure(
            !name.is_empty()
                && !name.contains(['\\', ':'])
                && name.split('/').all(|s| !matches!(s, "" | "." | ".."))
                && seen.insert(name.to_lowercase())
                && seen.len() <= 128,
        )?;
        if is_dir {
            return ensure(required.iter().any(|n| n.starts_with(&format!("{name}/"))));
        }
        if kind == "app.zip" && name.rsplit('/').next().is_some_and(|s| s.starts_with("._")) {
            return ensure(size < 1024 * 1024);
        }
        ensure(required.contains(&name))?;
        total += size.min(1 << 30);
        ensure(total <= 512 * 1024 * 1024)?;
        write_entry(
            src,
            &dest.join(name),
            size,
            name.ends_with("/gitrill") || name == "install.sh",
        )
    };
    if kind.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|_| INVALID)?;
        ensure(zip.len() <= 128)?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|_| INVALID)?;
            let ty = f.unix_mode().unwrap_or_default() & 0o170000;
            ensure(matches!(ty, 0 | 0o040000 | 0o100000))?;
            let name = f.name().to_owned();
            entry(&name, f.is_dir(), f.size(), &mut f)?;
        }
    } else {
        let root = r.asset(kind)?.file.name.trim_end_matches(".tar.gz");
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file).take(536_936_448));
        for item in tar.entries().map_err(|_| INVALID)? {
            let mut f = item.map_err(|_| INVALID)?;
            let ty = f.header().entry_type();
            ensure(ty.is_file() || ty.is_dir())?;
            let path = f.path().map_err(|_| INVALID)?.into_owned();
            if path == Path::new(root) && ty.is_dir() {
                continue;
            }
            entry(
                path.strip_prefix(root)
                    .map_err(|_| INVALID)?
                    .to_str()
                    .ok_or(INVALID)?,
                ty.is_dir(),
                f.size(),
                &mut f,
            )?;
        }
    }
    ensure(required.iter().all(|s| dest.join(s).is_file()))?;
    match kind {
        "app.zip" => {
            mac_bundle(&dest.join("GitRill.app"), &r.version)?;
            Ok(())
        }
        "portable.zip" => {
            ensure(read(&dest.join(WINDOWS[1]), 2)? == b"1\n")?;
            let exe = dest.join(WINDOWS[0]);
            let mut f = fs::File::open(&exe).map_err(|_| INVALID)?;
            use std::io::{Seek, SeekFrom};
            f.seek(SeekFrom::Start(60)).map_err(|_| INVALID)?;
            let mut offset = [0; 4];
            f.read_exact(&mut offset).map_err(|_| INVALID)?;
            f.seek(SeekFrom::Start(u32::from_le_bytes(offset).into()))
                .map_err(|_| INVALID)?;
            let mut machine = [0; 6];
            f.read_exact(&mut machine).map_err(|_| INVALID)?;
            ensure(
                &machine[..4] == b"PE\0\0"
                    && machine[4..]
                        == if arch() == "x64" {
                            [0x64, 0x86]
                        } else {
                            [0x64, 0xaa]
                        },
            )?;
            system::windows_version(&exe, &r.version, false)
        }
        _ => {
            let b = read_head(&dest.join(LINUX[0]), 20)?;
            ensure(&b[..5] == b"\x7fELF\x02" && b[18] == if arch() == "x64" { 62 } else { 183 })?;
            ensure(
                read(&dest.join(LINUX[5]), 64)? == format!("archive\n{}\n", r.version).as_bytes(),
            )
        }
    }
}
fn mac_bundle(app: &Path, v: &str) -> Result<String> {
    let plist = app.join("Contents/Info.plist");
    for (k, val) in [
        ("CFBundleIdentifier", "cn.airnan.gitrill"),
        ("CFBundleVersion", v),
        ("CFBundleShortVersionString", v),
        ("CFBundleExecutable", "gitrill"),
    ] {
        ensure(
            output(
                Command::new("/usr/bin/plutil")
                    .args(["-extract", k, "raw"])
                    .arg(&plist),
            )? == val,
        )?;
    }
    ensure(
        output(
            Command::new("/usr/bin/lipo")
                .arg("-archs")
                .arg(app.join("Contents/MacOS/gitrill")),
        )? == if arch() == "x64" { "x86_64" } else { "arm64" },
    )?;
    output(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(app),
    )?;
    let info = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=4"])
        .arg(app)
        .output()
        .map_err(|_| MANUAL)?;
    ensure(info.status.success())?;
    String::from_utf8_lossy(&info.stderr)
        .lines()
        .find_map(|s| s.strip_prefix("TeamIdentifier=").map(String::from))
        .ok_or(INVALID)
}
pub fn inspect(path: &Path, r: &Release, kind: &str) -> Result<()> {
    let tmp = tempfile::tempdir().map_err(|_| STORAGE)?;
    match kind {
        "setup.exe" => {
            ensure(read_head(path, 2)? == b"MZ")?;
            let exe = tmp.path().join("setup.exe");
            fs::copy(path, &exe).map_err(|_| STORAGE)?;
            system::windows_version(&exe, &r.version, true)
        }
        "portable.AppImage" => {
            let b = read_head(path, 20)?;
            ensure(
                &b[..5] == b"\x7fELF\x02"
                    && &b[8..11] == b"AI\x02"
                    && b[18] == if arch() == "x64" { 62 } else { 183 },
            )
        }
        "package.deb" => {
            for (key, value) in [
                ("Package", "gitrill"),
                ("Version", &r.version),
                (
                    "Architecture",
                    if arch() == "x64" { "amd64" } else { "arm64" },
                ),
            ] {
                ensure(
                    output(
                        Command::new("/usr/bin/dpkg-deb")
                            .arg("-f")
                            .arg(path)
                            .arg(key),
                    )? == value,
                )?;
            }
            Ok(())
        }
        "package.rpm" => ensure(
            output(
                Command::new("/usr/bin/rpm")
                    .args(["-qp", "--qf", "%{NAME} %{VERSION}-%{RELEASE} %{ARCH}"])
                    .arg(path),
            )? == format!("gitrill {}-1 {}", r.version, std::env::consts::ARCH),
        ),
        _ => archive(path, tmp.path(), r, kind),
    }
}
fn read_head(path: &Path, len: usize) -> Result<Vec<u8>> {
    let mut b = vec![0; len];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|_| INVALID)?;
    Ok(b)
}
