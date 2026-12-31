use super::*;

pub(super) fn web(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !host.contains('@')
        && !url.contains(['\\', '"', '{', '}'])
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Suggest browser routes for common HTTPS and SCP-style remotes. Never persist
/// inferred values as templates shared between unrelated repositories.
pub(super) fn forge(remote: &str) -> Option<(String, String)> {
    let remote = remote.trim_end_matches('/');
    let remote = remote.strip_suffix(".git").unwrap_or(remote);
    let base = if let Some(ssh) = remote.strip_prefix("git@") {
        let (host, project) = ssh.split_once(':')?;
        format!("https://{host}/{project}")
    } else if let Some(ssh) = remote.strip_prefix("ssh://git@") {
        format!("https://{ssh}")
    } else {
        remote.to_string()
    };
    if !web(&base) || base.contains(['?', '#']) {
        return None;
    }
    let (host, project) = base.split_once("://")?.1.split_once('/')?;
    if !project.contains('/') {
        return None;
    }
    if host.split('.').next() == Some("gitlab") {
        Some((
            format!("{base}/-/issues"),
            format!("{base}/-/merge_requests"),
        ))
    } else {
        Some((format!("{base}/issues"), format!("{base}/pulls")))
    }
}

pub(super) fn encoded(branch: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in branch.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn create_url(url: &str, pr: bool, branch: &str) -> Option<String> {
    if !web(url) {
        return None;
    }
    let path = url.split(['?', '#']).next()?;
    let (base, kind) = if pr {
        ["/pulls", "/pull", "/merge_requests", "/compare"]
            .iter()
            .find_map(|k| {
                path.rsplit_once(k)
                    .filter(|(_, tail)| tail.is_empty() || tail.starts_with('/'))
                    .map(|(base, _)| (base, *k))
            })?
    } else {
        (path.rsplit_once("/issues")?.0, "/issues")
    };
    if !web(base) {
        return None;
    }
    let branch = encoded(branch);
    Some(if !pr {
        format!("{base}/issues/new")
    } else if kind == "/merge_requests" {
        format!("{base}/merge_requests/new?merge_request%5Bsource_branch%5D={branch}")
    } else if base.starts_with("https://github.com/") {
        format!("{base}/compare/{branch}?expand=1")
    } else {
        format!("{base}/compare/{branch}")
    })
}

pub(super) fn actions(
    ui: &mut Ui<'_>,
    url: &str,
    pr: bool,
    branch: &str,
    open: &mut Option<String>,
) -> bool {
    let create = create_url(url, pr, branch);
    let mut copy = false;
    ui.row().w_fill().gap(6).children(|ui| {
        copy = ui
            .button(if pr {
                t!("links-copy-pr")
            } else {
                t!("links-copy-issue")
            })
            .small()
            .clicked();
        if ui
            .button(if pr {
                t!("links-open-pr")
            } else {
                t!("links-open-issue")
            })
            .small()
            .disabled(!web(url))
            .clicked()
        {
            *open = Some(url.into());
        }
        if let Some(target) = create
            && ui
                .button(if pr {
                    t!("links-new-pr")
                } else {
                    t!("links-new-issue")
                })
                .tooltip(&target)
                .small()
                .clicked()
        {
            *open = Some(target);
        }
    });
    copy
}

pub(super) fn launch(url: String) -> std::io::Result<()> {
    if !web(&url) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(url).spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[test]
fn web_routes() {
    assert_eq!(
        forge("git@github.com:project/tool.git").unwrap().1,
        "https://github.com/project/tool/pulls"
    );
    assert!(forge("https://person:key@git.example.org/g/r.git").is_none());
    assert!(!web("file:///tmp/example"));
    assert!(!web("https://user:password@site/path"));
    assert_eq!(
        create_url("https://github.com/a/b/pull/9", true, "fix/a#1").unwrap(),
        "https://github.com/a/b/compare/fix/a%231?expand=1"
    );
    assert_eq!(
        create_url("https://gitlab.com/a/b/-/issues/5", false, "").unwrap(),
        "https://gitlab.com/a/b/-/issues/new"
    );
}
