//! Tag listing via `git for-each-ref`.

use gitrill_model::Tag;

use crate::error::GitError;
use crate::repo::RepoInfo;
use crate::runner::Git;

const FORMAT: &str = "%1e%(refname:strip=2)%00%(objecttype)%00%(objectname)%00%(*objectname)%00%(taggername)%00%(taggeremail)%00%(creatordate:unix)%00%(contents:subject)%00%(contents:body)";

impl Git {
    /// Lists tags with creator and message metadata.
    pub fn tags(&self, repo: &RepoInfo) -> Result<Vec<Tag>, GitError> {
        let output = self
            .command(&repo.root)
            .args(["for-each-ref", &format!("--format={FORMAT}"), "refs/tags"])
            .run()?;
        Ok(parse_tags(&output.into_success()?))
    }
}

/// Parses the record-separated tag format (records start with `0x1e`).
pub fn parse_tags(input: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    for record in input.split('\x1e').filter(|record| !record.is_empty()) {
        let record = record.strip_suffix('\n').unwrap_or(record);
        let fields: Vec<&str> = record.split('\0').collect();
        if fields.len() != 9 {
            continue;
        }
        let name = fields[0].to_owned();
        let is_annotated = fields[1] == "tag";
        let sha = if fields[3].is_empty() {
            fields[2].to_owned()
        } else {
            fields[3].to_owned()
        };
        let mut message = String::new();
        let subject = fields[7].trim();
        let body = fields[8].trim();
        if !subject.is_empty() {
            message.push_str(subject);
        }
        if !body.is_empty() {
            if !message.is_empty() {
                message.push_str("\n\n");
            }
            message.push_str(body);
        }
        let message = if message.is_empty() || message == name {
            None
        } else {
            Some(message)
        };
        tags.push(Tag {
            name,
            is_annotated,
            object: fields[2].to_owned(),
            sha,
            creator_name: fields[4].to_owned(),
            // Older Git returns an empty value for taggeremail:trim.
            creator_email: fields[5]
                .strip_prefix('<')
                .and_then(|email| email.strip_suffix('>'))
                .unwrap_or(fields[5])
                .to_owned(),
            creator_date: fields[6].parse().unwrap_or(0),
            message,
        });
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_annotated_and_lightweight_tags() {
        let record = |fields: [&str; 9]| fields.join("\x00");
        let input = format!(
            "\x1e{}\n\x1e{}\n\x1e{}\n",
            record([
                "ann",
                "tag",
                "tagobj",
                "commitobj",
                "Alice",
                "<alice@example.com>",
                "1700000000",
                "annotated subject",
                "body line",
            ]),
            record([
                "light",
                "commit",
                "commitobj2",
                "",
                "",
                "",
                "1700000001",
                "Initial commit",
                "",
            ]),
            record([
                "same",
                "tag",
                "tagobj3",
                "commitobj3",
                "Bob",
                "bob@example.com",
                "1700000002",
                "same",
                "",
            ]),
        );
        let tags = parse_tags(&input);
        assert_eq!(tags.len(), 3);

        let ann = &tags[0];
        assert_eq!(ann.name, "ann");
        assert!(ann.is_annotated);
        assert_eq!(ann.sha, "commitobj");
        assert_eq!(ann.creator_name, "Alice");
        assert_eq!(ann.creator_email, "alice@example.com");
        assert_eq!(ann.creator_date, 1_700_000_000);
        assert_eq!(
            ann.message.as_deref(),
            Some("annotated subject\n\nbody line")
        );

        let light = &tags[1];
        assert!(!light.is_annotated);
        assert_eq!(light.sha, "commitobj2");
        assert_eq!(light.message.as_deref(), Some("Initial commit"));

        // An annotated tag whose message is just its name hides the message.
        assert_eq!(tags[2].message, None);
    }
}
