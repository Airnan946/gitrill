//! Configured fetch and push URLs, and Git-resolved push destinations.

use std::collections::BTreeMap;

use gitrill_model::Remote;

use crate::error::GitError;
use crate::repo::RepoInfo;
use crate::runner::Git;

impl Git {
    pub fn remotes(&self, repo: &RepoInfo) -> Result<Vec<Remote>, GitError> {
        let output = self
            .command(&repo.root)
            .args([
                "config",
                "--null",
                "--get-regexp",
                r"^remote\..*\.(url|pushurl|sshkey|disableautofetch)$",
            ])
            .run_bytes()?;
        if output.code == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
            return Ok(Vec::new());
        }
        let records = String::from_utf8(output.into_success()?)
            .map_err(|_| GitError::Io("Invalid remote configuration encoding".into()))?;
        Ok(collect_remotes(
            records
                .split_terminator('\0')
                .filter_map(|s| s.split_once('\n')),
        ))
    }

    /// Git applies pushInsteadOf/insteadOf and the fallback from pushurl to url.
    /// Never substitute a configured value when resolution failed.
    pub(crate) fn push_destination(
        &self,
        repo: &RepoInfo,
        remote: &str,
    ) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args(["remote", "get-url", "--push", "--all", "--", remote])
            .run_bytes()?
            .into_success()?;
        let invalid = || GitError::Io("Cannot determine a single push destination.".into());
        let raw = std::str::from_utf8(&output).map_err(|_| invalid())?;
        let addresses: Vec<_> = raw.split_terminator('\n').collect();
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|s| s.is_empty() || s.chars().any(char::is_control))
        {
            return Err(invalid());
        }
        if addresses.len() > 1 {
            return Err(GitError::MultiplePushDestinations(
                addresses.into_iter().map(remote_label).collect(),
            ));
        }
        Ok(addresses[0].to_owned())
    }
}

/// Use a presentation-only address in previews. Strip userinfo and query data
/// from URLs, and avoid displaying the command embedded in a transport helper.
pub fn remote_label(raw: &str) -> String {
    if raw.chars().any(char::is_control) || raw.contains("::") && !raw.contains("://") {
        return "…".into();
    }
    let raw = raw.split(['?', '#']).next().unwrap_or_default();
    let label = if let Some((scheme, rest)) = raw.split_once("://") {
        if !matches!(
            scheme,
            "ssh" | "https" | "http" | "git" | "file" | "ftp" | "ftps"
        ) {
            return "…".into();
        }
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let host = authority.rsplit('@').next().unwrap_or_default();
        if host.contains(char::is_whitespace) || path.contains('@') {
            return "…".into();
        }
        format!("{scheme}://{host}{path}")
    } else {
        raw.rsplit('@').next().unwrap_or_default().to_owned()
    };
    if label.chars().count() > 160 {
        format!("{}…", label.chars().take(159).collect::<String>())
    } else {
        label
    }
}

/// Parses `remote.<name>.{url,pushurl,sshkey,disableautofetch}` from `git config -l`.
pub fn parse_remotes(config: &str) -> Vec<Remote> {
    collect_remotes(config.lines().filter_map(|s| s.split_once('=')))
}

fn collect_remotes<'a>(records: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Remote> {
    let mut remotes: BTreeMap<String, Remote> = BTreeMap::new();
    for (key, value) in records {
        let Some(rest) = key.strip_prefix("remote.") else {
            continue;
        };
        let Some((name, field)) = rest.rsplit_once('.') else {
            continue;
        };
        let entry = remotes.entry(name.to_owned()).or_insert_with(|| Remote {
            name: name.to_owned(),
            ..Remote::default()
        });
        match field.to_ascii_lowercase().as_str() {
            "url" if entry.url.is_empty() => entry.url = value.to_owned(),
            "url" => entry.additional_urls.push(value.to_owned()),
            "pushurl" if entry.push_url.is_none() => entry.push_url = Some(value.to_owned()),
            "pushurl" => entry.additional_push_urls.push(value.to_owned()),
            "sshkey" => entry.private_ssh_key = Some(value.to_owned()),
            "disableautofetch" => {
                entry.disable_auto_fetch = matches!(
                    value.to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                );
            }
            _ => {}
        }
    }
    remotes
        .into_values()
        .filter(|remote| !remote.url.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_labels_exclude_credentials_and_transport_commands() {
        assert_eq!(
            remote_label("https://user:SENTINEL@example.invalid/a.git?key=SENTINEL#more"),
            "https://example.invalid/a.git"
        );
        assert_eq!(
            remote_label("SENTINEL@example.invalid:org/a.git"),
            "example.invalid:org/a.git"
        );
        assert_eq!(remote_label("ext::SENTINEL"), "…");
        let remote = parse_remotes("remote.origin.url=first\nremote.origin.url=second\nremote.origin.pushurl=third\nremote.origin.pushurl=fourth\n").remove(0);
        assert_eq!(remote.url, "first");
        assert_eq!(remote.additional_urls, ["second"]);
        assert_eq!(remote.push_url.as_deref(), Some("third"));
        assert_eq!(remote.additional_push_urls, ["fourth"]);
        assert!(!format!("{remote:?}").contains("first"));
    }

    #[test]
    fn parses_remote_configuration() {
        let config = concat!(
            "user.name=Test\n",
            "remote.origin.url=https://example.com/repo.git\n",
            "remote.origin.pushurl=ssh://example.com/repo.git\n",
            "remote.origin.sshkey=/tmp/id_ed25519\n",
            "remote.origin.disableautofetch=true\n",
            "remote.alpha.url=file:///tmp/alpha.git\n",
            "remote.alpha.disableautofetch=false\n",
            "branch.main.remote=origin\n",
        );
        let remotes = parse_remotes(config);
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].name, "alpha");
        assert_eq!(remotes[0].url, "file:///tmp/alpha.git");
        assert!(!remotes[0].disable_auto_fetch);

        assert_eq!(remotes[1].name, "origin");
        assert_eq!(remotes[1].url, "https://example.com/repo.git");
        assert_eq!(
            remotes[1].push_url.as_deref(),
            Some("ssh://example.com/repo.git")
        );
        assert_eq!(
            remotes[1].private_ssh_key.as_deref(),
            Some("/tmp/id_ed25519")
        );
        assert!(remotes[1].disable_auto_fetch);
    }
}
