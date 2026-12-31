//! A disposable, local repository for trying the actual Git views.
use super::*;
use std::fs;

pub(super) fn build(program: GitProgram) -> Result<tempfile::TempDir, String> {
    let base = std::env::temp_dir()
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let temp = tempfile::tempdir_in(base).map_err(|e| e.to_string())?;
    let root = temp.path().join("CloudNotes");
    fs::create_dir_all(root.join("src")).map_err(|e| e.to_string())?;
    let git = program.resolve().map_err(|e| e.to_string())?;
    // Give each change its own time so that history order and graph lanes are reproducible.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let tick = std::cell::Cell::new(now.saturating_sub(14 * 1800));
    let run = |args: &[&str], name: &str| {
        if matches!(args[0], "commit" | "merge" | "stash") {
            tick.set(tick.get() + 1800);
        }
        let date = format!("@{} +0000", tick.get());
        git.command(&root)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", "sample@example.invalid")
            .env("GIT_COMMITTER_NAME", name)
            .env("GIT_COMMITTER_EMAIL", "sample@example.invalid")
            .args([
                "-c",
                "commit.gpgSign=false",
                "-c",
                "core.hooksPath=.git/disabled-hooks",
            ])
            .args(args.iter().copied())
            .run()
            .and_then(|r| r.into_success())
            .map_err(|e| e.to_string())
    };
    let write =
        |path: &str, text: &str| fs::write(root.join(path), text).map_err(|e| e.to_string());
    let commit = |name: &str, subject: &str| {
        run(&["add", "."], name)?;
        run(&["commit", "-m", subject], name)
    };
    let lin = "Lin Chen";
    let ava = "Ava Wu";
    let kai = "Kai Liu";
    run(&["init"], lin)?;
    run(&["config", "--local", "user.name", lin], lin)?;
    run(
        &["config", "--local", "user.email", "sample@example.invalid"],
        lin,
    )?;
    run(&["config", "--local", "commit.gpgSign", "false"], lin)?;
    run(&["symbolic-ref", "HEAD", "refs/heads/main"], lin)?;
    write("README.md", "# CloudNotes\n")?;
    write(
        "src/Editor.tsx",
        "export function Editor({ note }) {\n  return <textarea value={note.body} />\n}\n",
    )?;
    write("src/editor.css", ".editor { padding: 10px; }\n")?;
    commit(lin, "Refactor local storage")?;
    write("src/scroll.ts", "export const scroll = new Map()\n")?;
    commit(kai, "Preserve editor scroll position")?;
    write("CHANGELOG.md", "# 0.3.0\n")?;
    commit(ava, "Update release notes")?;
    run(&["tag", "v0.3.0"], ava)?;
    write("src/shortcuts.ts", "keys.bind('mod+s', save)\n")?;
    commit(lin, "Add keyboard shortcuts")?;
    run(&["checkout", "-b", "feature/sync"], kai)?;
    write("src/cache.ts", "export const cache = new Map()\n")?;
    commit(ava, "Cache recent documents")?;
    write("src/sync.ts", "client.on('reconnect', sync)\n")?;
    commit(kai, "Retry sync on reconnect")?;
    run(&["checkout", "main"], kai)?;
    run(
        &[
            "merge",
            "--no-ff",
            "feature/sync",
            "-m",
            "Merge branch 'feature/sync'",
        ],
        kai,
    )?;
    run(&["branch", "develop"], lin)?;
    write(
        "src/Sidebar.tsx",
        "const active = notes.find(n => n.id === selected) ?? notes[0]\n",
    )?;
    write(
        "src/SearchView.tsx",
        "export function SearchView({ note, query }) {\n  const title = note.title\n\n  return (\n    <article className=\"result\">\n      <h3>{title}</h3>\n      <p>{note.body}</p>\n    </article>\n  )\n}\n",
    )?;
    commit(ava, "Fix sidebar selection after refresh")?;
    run(&["branch", "fix/sidebar"], lin)?;
    run(&["checkout", "-b", "feature/search"], lin)?;
    write("src/index.ts", "index.add(note.title, note.tags)\n")?;
    commit(lin, "Index note titles and tags")?;
    write(
        "src/SearchView.tsx",
        "import { highlight } from './highlight'\n\nexport function SearchView({ note, query }) {\n  const title = highlight(note.title, query)\n\n  return (\n    <article className=\"result\">\n      <h3>{title}</h3>\n      <p>{highlight(note.body, query)}</p>\n    </article>\n  )\n}\n",
    )?;
    write(
        "src/highlight.ts",
        "export function highlight(text, query) {\n  if (!query) return text\n  const start = text.indexOf(query)\n  if (start < 0) return text\n  const end = start + query.length\n  return [text.slice(0, start), { match: query }, text.slice(end)]\n}\n",
    )?;
    write(
        "src/search.css",
        "mark {\n  background: var(--match);\n  color: inherit;\n}\n",
    )?;
    commit(lin, "Highlight matches in search results")?;
    run(&["checkout", "main"], ava)?;
    run(
        &[
            "merge",
            "--no-ff",
            "feature/search",
            "-m",
            "Merge branch 'feature/search'",
        ],
        ava,
    )?;
    write(
        "src/NotesList.tsx",
        "const items = notes.slice().sort((a, b) => Number(b.pinned) - Number(a.pinned))\n",
    )?;
    commit(lin, "Keep pinned notes at the top")?;
    // The only remote is a bare repository inside the same temporary directory.
    run(&["init", "--bare", "../origin.git"], lin)?;
    run(&["remote", "add", "origin", "../origin.git"], lin)?;
    run(&["push", "origin", "develop", "fix/sidebar:main"], lin)?;
    run(&["branch", "--set-upstream-to=origin/main", "main"], lin)?;
    for (path, body, subject) in [
        (
            "src/search.css",
            "mark { color: blue; }\n",
            "Draft search filters",
        ),
        (
            "src/editor.css",
            ".editor { color: gray; }\n",
            "Polish the editor toolbar",
        ),
    ] {
        write(path, body)?;
        run(&["stash", "push", "-m", subject], lin)?;
    }
    write(
        "src/editor.css",
        ".editor { padding: 16px; line-height: 1.6; }\n",
    )?;
    run(&["add", "src/editor.css"], lin)?;
    write(
        "src/Editor.tsx",
        "import { useDebounce } from './useDebounce'\n\nexport function Editor({ note }) {\n  const saveDraft = useDebounce(note.save, 300)\n  return <textarea value={note.body} onChange={saveDraft} />\n}\n",
    )?;
    write(
        "src/useDebounce.ts",
        "export function useDebounce(fn, delay) {\n  let timer\n  return (...args) => {\n    clearTimeout(timer)\n    timer = setTimeout(() => fn(...args), delay)\n  }\n}\n",
    )?;
    Ok(temp)
}
