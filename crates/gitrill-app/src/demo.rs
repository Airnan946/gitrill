//! Deterministic demo data for the UI Spike screen.

use gitrill_model::{Commit, CommitRef, RefKind, Signature};

pub fn commits() -> Vec<Commit> {
    let mut commits: Vec<Commit> = Vec::new();
    let mut next = 0_u64;
    let mut sha = || {
        next += 1;
        format!("{:040x}", 0xabc000_u64 + next)
    };
    let mut time = 1_700_000_000_i64;
    let mut main = sha();
    commits.push(Commit {
        sha: main.clone(),
        parents: Vec::new(),
        refs: Vec::new(),
        author: Signature {
            name: "Alice".into(),
            email: "alice@example.com".into(),
        },
        author_time: time,
        committer: Signature {
            name: "Alice".into(),
            email: "alice@example.com".into(),
        },
        committer_time: time,
        commit_date: String::new(),
        subject: "Initial commit".into(),
    });

    for index in 1..=15 {
        time += 60;
        let feature_sha = sha();
        let feature = Commit {
            sha: feature_sha.clone(),
            parents: vec![main.clone()],
            refs: Vec::new(),
            author: Signature {
                name: "Bob".into(),
                email: "bob@example.com".into(),
            },
            author_time: time,
            committer: Signature {
                name: "Bob".into(),
                email: "bob@example.com".into(),
            },
            committer_time: time,
            commit_date: String::new(),
            subject: format!("Add feature {index}"),
        };
        commits.push(feature);

        time += 60;
        let merge_sha = sha();
        let merge = Commit {
            sha: merge_sha.clone(),
            parents: vec![main, feature_sha],
            refs: Vec::new(),
            author: Signature {
                name: "Alice".into(),
                email: "alice@example.com".into(),
            },
            author_time: time,
            committer: Signature {
                name: "Alice".into(),
                email: "alice@example.com".into(),
            },
            committer_time: time,
            commit_date: String::new(),
            subject: format!("Merge feature {index}"),
        };
        commits.push(merge);
        main = merge_sha;
    }

    commits.reverse();
    if let Some(head) = commits.first_mut() {
        head.refs = vec![CommitRef {
            kind: RefKind::CurrentBranch,
            name: "main".into(),
        }];
    }
    if let Some(feature) = commits.get_mut(1) {
        feature.refs = vec![CommitRef {
            kind: RefKind::LocalBranch,
            name: "feature/last".into(),
        }];
    }
    if let Some(tagged) = commits.get_mut(4) {
        tagged.refs = vec![CommitRef {
            kind: RefKind::Tag,
            name: "v0.1".into(),
        }];
    }
    commits
}

pub const OLD: &str = "\
fn main() {
    let items = vec![1, 2, 3];
    for item in items {
        println!(\"{item}\");
    }
}
";

pub const NEW: &str = "\
fn main() {
    let items = vec![1, 2, 3, 4];
    for item in items {
        println!(\"item = {item}\");
    }
    println!(\"done\");
}
";
