//! Delegate installation to the original installer. No shell commands are
//! supplied by the release. Always read back the registry / package database.
use super::*;

struct PackageKit {
    tool: &'static str,
    roles: &'static [&'static str],
    install: &'static [&'static str],
}

fn packagekit_client(available: impl Fn(&str) -> bool) -> Result<PackageKit> {
    [
        PackageKit {
            tool: "/usr/bin/pkgcli",
            roles: &["backend"],
            install: &["--yes", "install"],
        },
        PackageKit {
            tool: "/usr/bin/pkcon",
            roles: &["--plain", "get-roles"],
            install: &["--plain", "--noninteractive", "install-local"],
        },
    ]
    .into_iter()
    .find(|client| available(client.tool))
    .ok_or(MANUAL)
}

pub(super) fn packagekit(exe: &Path, path: &Path, kind: &str, r: &Release) -> Result<()> {
    ensure(package_db(exe, kind, VERSION))?;
    inspect(path, r, kind)?;
    let client = packagekit_client(|p| Path::new(p).is_file())?;
    let roles = output(
        Command::new(client.tool)
            .env("LC_ALL", "C")
            .args(client.roles),
    )
    .map_err(|_| MANUAL)?;
    if !roles.contains("install-files") {
        return Err(MANUAL);
    }
    verify_file(path, &r.asset(kind)?.file)?;
    // Never retry a failed transaction through another frontend.
    let result = Command::new(client.tool)
        .env("LC_ALL", "C")
        .args(client.install)
        .arg(path)
        .output()
        .map_err(|_| MANUAL)?;
    if package_db(exe, kind, &r.version)
        && output(Command::new(exe).arg("--version"))? == format!("gitrill {}", r.version)
    {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&result.stdout).to_lowercase()
        + &String::from_utf8_lossy(&result.stderr).to_lowercase();
    Err(if !package_db(exe, kind, VERSION) {
        "update-system-repair"
    } else if message.contains("lock") {
        "update-system-lock"
    } else if message.contains("cancel") || message.contains("authoriz") {
        "update-system-cancel"
    } else if message.contains("depend") {
        "update-system-deps"
    } else if message.contains("signature") || message.contains("trust") {
        "update-system-signature"
    } else {
        MANUAL
    })
}

fn powershell() -> Result<Command> {
    let root = std::env::var_os("SystemRoot").ok_or(MANUAL)?;
    let mut command =
        Command::new(PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    command.args(["-NoProfile", "-NonInteractive", "-Command"]);
    Ok(command)
}

pub(super) fn windows_version(exe: &Path, version: &str, setup: bool) -> Result<()> {
    output(powershell()?.env("GITRILL_FILE",exe).env("GITRILL_VERSION",version)
        .env("GITRILL_ORIGINAL",if setup{""}else{"gitrill.exe"}).arg(r#"
        $ErrorActionPreference = 'Stop'
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($env:GITRILL_FILE)
        if ($info.ProductName -cne 'GitRill' -or $info.FileVersion -cne $env:GITRILL_VERSION) {exit 1}
        if ($env:GITRILL_ORIGINAL -and $info.OriginalFilename -cne $env:GITRILL_ORIGINAL) {exit 1}
        "#))?;
    Ok(())
}

pub(super) fn registered(exe: &Path, version: &str) -> Result<()> {
    windows_version(exe, version, false)?;
    output(powershell()?.env("GITRILL_HOME",exe.parent().ok_or(MANUAL)?).env("GITRILL_VERSION",version).arg(r#"
        $ErrorActionPreference = 'Stop'
        $item = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\GitRill'
        $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'GitRill.lnk'
        if ($item.InstallLocation -ne $env:GITRILL_HOME -or $item.DisplayVersion -ne $env:GITRILL_VERSION) {exit 1}
        if (!(Test-Path -LiteralPath $shortcut)) {exit 1}
        if (!(Test-Path -LiteralPath (Join-Path $env:GITRILL_HOME 'Uninstall.exe'))) {exit 1}
        "#))?;
    Ok(())
}
pub(super) fn restore_registration() -> Result<()> {
    output(powershell()?.env("GITRILL_VERSION",VERSION).arg(r#"
        $ErrorActionPreference = 'Stop'
        Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\GitRill' DisplayVersion $env:GITRILL_VERSION
        "#))?;
    Ok(())
}
pub(super) fn setup(exe: &Path, path: &Path, version: &str) -> Result<()> {
    let root = exe.parent().ok_or(MANUAL)?;
    let mut installer = Command::new(path);
    installer.args(["/S", "/GITRILLUPDATE"]);
    // NSIS consumes the entire unquoted remainder after /D=, including spaces.
    let mut destination = std::ffi::OsString::from("/D=");
    destination.push(root);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut installer, destination);
    #[cfg(not(windows))]
    installer.arg(destination);
    let result = installer.status().map_err(|_| MANUAL)?;
    ensure(result.success())?;
    registered(exe, version)
}

pub(super) fn supported_windows() -> bool {
    powershell()
        .and_then(|mut cmd| {
            output(cmd.arg(r#"if ([Environment]::OSVersion.Version.Major -lt 10) { exit 1 }"#))
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packagekit_selects_one_available_frontend() {
        let new = packagekit_client(|_| true).unwrap();
        assert_eq!(new.tool, "/usr/bin/pkgcli");
        assert_eq!(new.roles, ["backend"]);
        assert_eq!(new.install, ["--yes", "install"]);
        let legacy = packagekit_client(|p| p.ends_with("/pkcon")).unwrap();
        assert_eq!(legacy.roles, ["--plain", "get-roles"]);
        assert_eq!(
            legacy.install,
            ["--plain", "--noninteractive", "install-local"]
        );
        assert_eq!(packagekit_client(|_| false).err(), Some(MANUAL));
    }
}
