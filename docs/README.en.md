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
