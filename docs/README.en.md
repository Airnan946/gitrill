<p align="center">
  <img src="../logo.png" width="112" height="112" alt="GitRill">
</p>
<h1 align="center">GitRill</h1>
<p align="center">Trace branches through the commit graph and stage changes line by line.</p>
<p align="center">
  <a href="../README.md">简体中文</a> &nbsp; / &nbsp;
  <a href="features.md">Feature guide (Chinese)</a> &nbsp; / &nbsp;
  <a href="architecture.md">Architecture (Chinese)</a>
</p>

GitRill is a desktop Git client for macOS, Windows and Linux. Built in Rust with [CPUI](https://github.com/DEEIX-AI/cpui), it uses your local Git installation. The interface supports English, Simplified Chinese and Traditional Chinese, with light, dark and system themes.

## Features

- **Manage repositories.** Open, clone or initialize a repository. Scan a directory to import multiple repositories and organize them with tabs, groups and favorites.
- **Trace changes.** Filter by branch or search by author, message, SHA or path. Jump from file history or blame to the commit graph.
- **Review differences.** Compare revisions in unified or split view, inspect changes within lines, compare images and preview binary files in hex.
- **Prepare commits.** Stage and unstage files, hunks or lines. Preview stashes, resolve conflicts one block at a time and edit the result.
- **Manage branches.** Merge, rebase, cherry-pick or revert. When cherry-picking or reverting a merge, select the mainline parent and preview the changes before confirming.
- **Sync with remotes.** Check the source and destination before pushing. Force pushes use an explicit lease and fail if the remote branch differs from the expected state.

## Build packages

Run the [packaging workflow](../.github/workflows/packages.yml) manually to rehearse all six builds, test the RPMs in Fedora 44 containers on both architectures and sign the metadata with a temporary key. Publication requires a protected stable tag on the main branch, successful regression checks, a matching production signing key and verification of every draft attachment. Production signing and GitHub publication still need validation. Git must be installed separately.

| Platform | Formats | Local build |
| --- | --- | --- |
| Windows | Installer and portable ZIP | Install NSIS 3 and the Rust MSVC target, then use the PowerShell commands below |
| macOS | DMG and app ZIP | Install Xcode Command Line Tools and run `scripts/package-macos.sh`. Pass `arm64` or `x86_64` to select an installed Rust target |
| Linux | AppImage, deb, rpm and tar.gz | On Debian or Ubuntu add `curl rpm squashfs-tools desktop-file-utils` to the build dependencies and run `scripts/package-linux.sh` |

Windows packages link the C runtime statically. Run these commands in a separate PowerShell session. For ARM64, change the target to `aarch64-pc-windows-msvc`.

```powershell
$target = 'x86_64-pc-windows-msvc'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release -p gitrill-app --bin gitrill --target $target
if ($LASTEXITCODE -eq 0) {
    python -B scripts/package.py windows "target/$target/release/gitrill.exe" --installer
}
```

- Extract the Windows portable ZIP into a writable folder. It stores preferences in the adjacent `data` directory.
- The macOS build is ad hoc signed and has no Apple notarization. Copy GitRill.app to Applications before opening it. If macOS cannot verify the developer, check the download source and SHA-256 first. Follow [Apple’s instructions](https://support.apple.com/guide/mac-help/mh40616/mac) to allow this app in System Settings → Privacy & Security. Stop if macOS reports damage or malware.
- On Linux, run `./install.sh` from the extracted tar.gz for a user installation, or make the downloaded AppImage executable.

Collect all six sets and their SHA-256 files in per-target directories under `target/package/v0.1.0/` and run `python3 -B scripts/package.py check-set` to verify them.

## Software updates

Open Settings → About GitRill to see the installed version and architecture, check for updates, or read the bilingual release history offline. Expand Details in the Updates section on that page to choose a download route. Release builds with a configured verification key check for updates at startup and hourly by default. Click the version in the status bar to check manually, then click the upgrade arrow to download and confirm the restart after verification. Automatic routing may use a third-party proxy when GitHub is unavailable. Choose GitHub only or turn off automatic checks in Settings.

Local upgrade tests use temporary signing keys and a loopback server. Linux system packages require a compatible PackageKit backend and system authorization. If the installation cannot be identified, use the verified package path in Details. Finish Git tasks and save drafts before restarting.

## Run from source

Use Rust 1.89 or later, Cargo and Git 2.25.1 or later. Target platforms are macOS 13+, Windows 10+ and Linux.

On Debian or Ubuntu, install `build-essential`, `pkg-config` and `libfontconfig1-dev` before building. The Linux source targets glibc 2.28 or later. Prebuilt binaries may require a newer glibc depending on the build environment. On older distributions, build from source locally.

```sh
git clone https://github.com/Airnan946/gitrill.git
cd gitrill
cargo run --locked -p gitrill-app
```

Run `cargo run --locked -p gitrill-app -- .` from the project root to open the current repository. Replace `.` with another repository path as needed. With GitRill installed, use `gitrill <path>` or `gitrill -- -topic` for a directory whose name starts with a dash.

Set `GITRILL_GIT_PATH` to select a Git executable or `GITRILL_CONFIG_DIR` to change the app's preferences directory. Repository trust lasts for the current session unless you explicitly save the path in Git's global `safe.directory` configuration.

## Try the sample repository

Choose **Open sample repository** on the welcome screen or in the command palette. GitRill creates **CloudNotes**, a temporary repository with a local remote. No hosting account is required. GitRill removes the sample when you quit normally.

1. Hover over a graph line to follow a branch through a merge. Select a branch in the sidebar to filter history.
2. Select a base commit, then hold Cmd or Ctrl and click a target. Swap the revisions to see additions become deletions.
3. Open **Local Changes**. Compare the staged `src/editor.css` with the unstaged `src/Editor.tsx`. Stage a few lines and check what the next commit will contain.

## Default shortcuts

| Action | macOS | Windows / Linux |
|---|---|---|
| Open repository | `Cmd O` | `Ctrl O` |
| Command palette | `Cmd P` | `Ctrl P` |
| Search | `Cmd F` | `Ctrl F` |
| Settings | `Cmd ,` | `Ctrl ,` |
| Refresh | `F5` | `F5` |

Change these shortcuts or restore their defaults in Settings.

## License and credits

GitRill's own code and assets are licensed under the [Apache License 2.0](../LICENSE-APACHE). See [NOTICE](../NOTICE) for attribution.

GitRill uses Rust and CPUI. Its features, some Git commands and status handling draw on [SourceGit](https://github.com/sourcegit-org/sourcegit) (MIT). [Winc](https://github.com/DEEIX-AI/Winc) informs the interface and interaction design. Third-party components retain their own licenses. See the [third-party notices](../THIRD-PARTY-LICENSES.md) and [dependency inventory](../LICENSE-THIRD-PARTY.txt).
