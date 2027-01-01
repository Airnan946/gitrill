![GitRill, a Git client built in Rust. With 100,000 commits on macOS, the app used about 50 MiB on the first page and 76 MiB after indexing. Median indexed search time was 44.5 ms.](images/readme/en-header.jpg)

<p align="center">
  <a href="https://github.com/Airnan946/gitrill/releases"><strong>Download</strong></a> ·
  <a href="#screenshots-and-quick-start">Screenshots</a> ·
  <a href="#performance">Performance</a> ·
  <a href="features.md">Feature guide (Chinese)</a> ·
  <a href="../README.md">简体中文</a>
</p>

**GitRill is a cross-platform desktop Git client built in Rust.** With a **100,000-commit** test repository on macOS, the app’s [memory footprint](#memory-use) was about **50 MiB** after loading the first page and **76 MiB** after the first search indexed the full history. In a separate [search benchmark](#reproducible-local-benchmarks), the median indexed search time was **44.5 ms**.

Trace branches, compare revisions and stage changes line by line on macOS, Windows and Linux. GitRill uses your local Git installation. The interface supports English, Simplified Chinese and Traditional Chinese, with light, dark and system themes.

## Download and install

Install **Git 2.25.1 or later**, then choose a package from [GitHub Releases](https://github.com/Airnan946/gitrill/releases). Choose `arm64` for Apple silicon and other ARM64 devices, or `x64` for Intel Macs and 64-bit Intel or AMD PCs. Use the matching `.sha256` file to check the download.

| System | Packages | Installation |
| --- | --- | --- |
| macOS 13+ | DMG, app ZIP | Open the DMG or extract the ZIP. Drag GitRill.app to Applications before launching it. |
| Windows 10+ | EXE installer, portable ZIP | Run the installer or extract the ZIP into a writable folder. The portable build stores preferences in a `data` folder beside the executable. |
| Linux | DEB, RPM, AppImage, tar.gz | Use your package manager for DEB or RPM. Make the AppImage executable, or extract the tar.gz and run `./install.sh` for a per-user installation. |

<details>
<summary>First launch, code signing and Linux compatibility</summary>

- The macOS build is ad hoc signed and has no Apple notarization. If macOS cannot verify the developer, check the source and checksum first. Follow [Apple’s instructions](https://support.apple.com/guide/mac-help/mh40616/mac) to allow this app in System Settings → Privacy & Security. Stop if macOS reports damage or malware.
- The Windows installer and portable build lack Authenticode signatures. Check the download source and checksum.
- The Linux source targets glibc 2.28 or later. Prebuilt packages may require a newer version depending on the build environment. On older distributions, try [building from source](#run-from-source).

</details>

## Screenshots and quick start

Choose **Open sample repository** on the welcome screen or in the command palette. GitRill creates **CloudNotes**, a temporary repository with a local remote. You can try all four steps without a hosting account. Click a screenshot to enlarge it. GitRill removes the sample when you quit normally.

| ① Trace a branch | ② Compare revisions |
| :--- | :--- |
| [![The selected feature/search commit and its file changes in the history view](images/readme/en-history.png)](images/readme/en-history.png) | [![Split view showing the new search highlighting in SearchView.tsx](images/readme/en-compare.png)](images/readme/en-compare.png) |
| Hover over the green line to see where `feature/search` merged into `main`. Select **Highlight matches in search results** to inspect the change. | Select the commit marked `fix/sidebar`, then hold `Cmd` or `Ctrl` and click the tip of `main`. Open `SearchView.tsx` and choose **Split**. |
| **③ Stage individual lines** | **④ Review a push** |
| [![Two lines selected in Editor.tsx with editor.css already staged](images/readme/en-stage.png)](images/readme/en-stage.png) | [![Push Options showing main, origin/main and four outgoing commits](images/readme/en-push.png)](images/readme/en-push.png) |
| In **Local Changes**, open `Editor.tsx`, hover over a changed line, check the box beside its line number and choose **Stage Lines** from the floating toolbar or context menu. Review the already staged `editor.css` before committing. | Click **Push** to check the branch, remote target and destination. In the sample, `main` is four commits ahead of `origin/main`. Click **Cancel** to leave the remote untouched. |

### Work with your own repositories

Drag a repository folder into the window, or open, clone or create one from the welcome screen. GitRill opens one repository at a time. Click its name in the toolbar to switch between the five most recent repositories. Closing the repository returns you to the repository library. Scan a parent directory to import projects and organize them with groups and favorites.

- **Find the source of a change.** Search by author, message, SHA, path or content. Jump from file history or blame to the commit graph.
- **Review files.** Text diffs show three lines around each change. Click a folded row to reveal just that section or expand the entire file from the toolbar. Compare images side by side, slide a divider across them or overlay two versions. Inspect binary files in hex.
- **Manage history.** Merge, rebase, cherry-pick or revert. When cherry-picking or reverting a merge, select the mainline parent and preview the changes. Keep the left, right or both sides of each conflict. Undo choices or edit the result before saving and staging.
- **Sync with remotes.** Force pushes use an explicit `--force-with-lease`. If the remote branch differs from the expected state in the preview, Git refuses the push. Fetch and review the changes before retrying.

Repository trust lasts for the current session by default. GitRill adds a path to Git’s global `safe.directory` configuration only when you explicitly choose to trust it permanently.

### Default shortcuts

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Open repository | `Cmd O` | `Ctrl O` |
| Command palette | `Cmd P` | `Ctrl P` |
| Search | `Cmd F` | `Ctrl F` |
| Settings | `Cmd ,` | `Ctrl ,` |
| Refresh | `F5` | `F5` |

Change shortcuts or restore the defaults in **Settings → Keyboard shortcuts**. The command palette also includes repository statistics, bisect, patches, GitFlow and Git LFS.

Choose a date format and a 12-hour or 24-hour clock in **Settings → General and appearance → Display**. Changes apply immediately to the commit graph, commit details, file history and line history.

### Software updates

Open **Settings → About GitRill** to see the installed version, architecture and release history. Release builds with a configured verification key check at startup and hourly by default. Click the version in the status bar to check manually, then click the upgrade arrow to download. After verification, save your drafts and click **Restart to update**.

Automatic routing may use a third-party proxy if GitHub requests fail. In **About GitRill**, choose Automatic, GitHub or gh-proxy, view notes by version, or turn off automatic checks. If your Linux package manager blocks installation, use the verified package path in Details. See [manual installation and recovery (Chinese)](features.md#软件更新).

## Performance

### Memory use

We opened a temporary repository in a native GitRill v0.1.0 window on an Apple M4 Pro running macOS 27.3. The [search benchmark fixture](../crates/gitrill-app/src/app/pages/tests.rs) has **100,000 linear commits**, each changing the same short text file. GitRill loads history in pages, starting with the latest 1,000 commits.

| Measurement point | Main process footprint | Resident set size (RSS) |
| --- | ---: | ---: |
| Installed app after loading the first 1,000 commits | **49.88 MiB** | 146.27 MiB |
| After a search with no matches scanned all 100,000 commits and retained the index | **75.75 MiB** | 157.72 MiB |

For the second measurement, a release build of the same version included a test driver to trigger the search and verify the scan count. Its first-page footprint was 49.86 MiB. Each measurement covered three fresh launches. We waited two seconds after loading or searching, then took 21 [macOS process readings](../scripts/soak_macos.c) at 200 ms intervals. The table reports the median of the three per-run medians.

The banner rounds the main process footprint to the nearest MiB. It excludes Git subprocesses. Footprint and RSS overlap and should be read separately. Memory use varies with branch structure, file sizes and the number of open repositories.

### First search vs. a new query in the same repository

Both queries scan the entire history for different terms with no matches. The later query can reuse the session’s search index. These earlier measurements use three real repositories and 1,000 commits per page.

| Repository and sample HEAD | Commits | Load page 55 | First search | New query |
| --- | ---: | ---: | ---: | ---: |
| Homebrew/brew `32a8866f741c` | 55,000 | 57 ms | 1,362 ms | **69 ms** |
| git/git `b8df996a24bc` | 86,839 | 54 ms | 2,033 ms | **85 ms** |
| python/cpython `b3fb63549b87` | 175,819 | 44 ms | 5,291 ms | **192 ms** |

Each row records a single run of a development build on macOS ARM64. Timings exclude the reference Git queries. The OS may have cached files, and the next checkout was being prepared during the first two runs. GitRill reads history from Git again if refs change or the index exceeds its memory budget.

### Reproducible local benchmarks

GitRill v0.1.0 development build on an Apple M4 Pro running macOS 27.3, Rust 1.99.1 and Git 2.54.0. Ranges cover four independent runs for the 100,000-commit search and three for each other test. Offscreen measurements exclude display latency.

| Workload | Results |
| :--- | :--- |
| 10,000 commits | First commit visible in **520–591 ms**. Scroll handling p95 of **0.32–0.52 ms**. |
| 100,000 linear commits | First search with no matches in **665–745 ms**. The 20 indexed queries (five per run) took **38–47 ms** each, with a median of **44.5 ms**. Index reserved **27.625 MiB**. |
| 10,000 graph rows across 128 lanes | Median time across 11 layouts per run was **6.27–6.38 ms**. About **1.32 MiB** of graph data. |
| Read an 8 MiB working tree change | **21.8–22.1 ms** |

## Development

### Run from source

Install Rust 1.89 or later, Cargo and Git 2.25.1 or later. On Debian or Ubuntu, also install `build-essential`, `pkg-config` and `libfontconfig1-dev`.

```sh
git clone https://github.com/Airnan946/gitrill.git
cd gitrill
cargo run --locked -p gitrill-app -- .
```

Omit `-- .` to launch without specifying a repository, or replace `.` with another path. If the executable is on your `PATH`, use `gitrill <path>` or `gitrill -- -topic` for a directory whose name starts with a dash.

GitRill looks for Git on `PATH` by default. In **Settings → Git and diffs**, choose **Follow system** or **Custom**. Follow system also respects `GITRILL_GIT_PATH`. Set `GITRILL_CONFIG_DIR` to isolate preferences and recent repositories. See the [architecture guide (Chinese)](architecture.md) for crate boundaries, background tasks and write safeguards.

<details>
<summary>Run tests and benchmarks</summary>

See [desktop CI](../.github/workflows/desktop.yml) for the full set of checks. Run benchmarks one at a time.

```sh
cargo test --workspace --locked --no-fail-fast
cargo test --locked -p gitrill-app --test performance -- --ignored --nocapture
cargo test --locked -p gitrill-app --lib large_search -- --ignored --nocapture
cargo test --locked -p gitrill-ui --lib wide_history_cost -- --ignored --nocapture
```

For the [real repository benchmark](../crates/gitrill-app/src/app/pages/tests/field.rs), use a disposable full checkout with remote-tracking refs. Set `GITRILL_BENCH_REPO` to its absolute path, `GITRILL_BENCH_PAGES` to `55` and `GIT_OPTIONAL_LOCKS` to `0`. Leave `GITRILL_BENCH_CASE` unset. Run `cargo test --locked -p gitrill-app --lib real_history_pages -- --ignored --nocapture` and check the reported commit count. The test skips the workload if the repository path is missing.

</details>

<details>
<summary>Build desktop packages</summary>

- **macOS** — Install Xcode Command Line Tools and the Rust target. Run `scripts/package-macos.sh` with an optional `arm64` or `x86_64` argument.
- **Linux** — On Debian or Ubuntu add `curl rpm squashfs-tools desktop-file-utils` to the build dependencies and run `scripts/package-linux.sh`.
- **Windows** — Install NSIS 3 and the Rust MSVC target. Run the following commands in a separate PowerShell session. For ARM64, change the target to `aarch64-pc-windows-msvc`.

```powershell
$target = 'x86_64-pc-windows-msvc'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release -p gitrill-app --bin gitrill --target $target
if ($LASTEXITCODE -eq 0) {
    python -B scripts/package.py windows "target/$target/release/gitrill.exe" --installer
}
```

Collect all six sets and their SHA-256 files in per-target directories under `target/package/v<version>/`. Run `python3 -B scripts/package.py check-set` to verify them. Manually running the [packaging workflow](../.github/workflows/packages.yml) rehearses all six builds, tests RPM installation on both architectures with Fedora 44 and signs metadata with a temporary key. Protected version tags trigger publication.

</details>

## Acknowledgments

GitRill is built with [Rust](https://www.rust-lang.org/) and [CPUI](https://github.com/DEEIX-AI/cpui) and uses [Git](https://git-scm.com/) for repository operations. Thanks to [SourceGit](https://github.com/sourcegit-org/sourcegit) (MIT) for the feature design, Git commands and status handling that informed parts of GitRill, and to [Winc](https://github.com/DEEIX-AI/Winc) for interface and interaction design inspiration.

## License

GitRill’s own code and assets are licensed under the [Apache License 2.0](../LICENSE-APACHE). See [NOTICE](../NOTICE) for attribution. Third-party components retain their own licenses. See the [third-party notices](../THIRD-PARTY-LICENSES.md) and [dependency inventory](../LICENSE-THIRD-PARTY.txt).
