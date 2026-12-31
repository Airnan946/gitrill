//! Find the closest visible ancestors without inventing parent relationships.
use crate::{Git, GitError, RepoInfo};
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

impl Git {
    pub fn history_bridges(
        &self,
        repo: &RepoInfo,
        visible: &HashSet<String>,
    ) -> Result<HashMap<String, Vec<String>>, GitError> {
        let mut walk = Ancestors::new(visible);
        if visible.len() >= 2 {
            self.command(&repo.root)
                .args(["rev-list", "--parents", "--date-order", "--all"])
                .visit_lines(|line| walk.record(line))?
                .into_success()?;
        }
        Ok(walk.links)
    }
}

/// Children precede parents in date order. Only unresolved edges on the
/// frontier are retained. A visible ancestor ends each path independently.
pub(crate) struct Ancestors<'a> {
    visible: &'a HashSet<String>,
    remaining: usize,
    waiting: HashMap<String, HashSet<&'a str>>,
    links: HashMap<String, Vec<String>>,
}

impl<'a> Ancestors<'a> {
    pub(crate) fn new(visible: &'a HashSet<String>) -> Self {
        Self {
            visible,
            remaining: visible.len(),
            waiting: HashMap::new(),
            links: HashMap::new(),
        }
    }

    fn record(&mut self, line: &str) -> ControlFlow<()> {
        let mut ids = line.split_ascii_whitespace();
        let Some(id) = ids.next() else {
            return ControlFlow::Continue(());
        };
        self.step(id, ids)
    }

    pub(crate) fn into_complete(self) -> Option<HashMap<String, Vec<String>>> {
        (self.remaining == 0).then_some(self.links)
    }

    pub(crate) fn step<'b>(
        &mut self,
        id: &str,
        mut ids: impl Iterator<Item = &'b str>,
    ) -> ControlFlow<()> {
        let (mut key, mut children) = self.waiting.remove_entry(id).unwrap_or_default();
        if let Some(sha) = self.visible.get(id) {
            for child in children.drain() {
                self.links
                    .entry(child.to_owned())
                    .or_default()
                    .push(sha.clone());
            }
            self.remaining -= 1;
            if self.remaining == 0 {
                return ControlFlow::Break(());
            }
            children.insert(sha);
        }
        // Move the frontier and reuse the SHA buffer on single-parent chains.
        // Only merge commits need to propagate a child to several parents.
        if !children.is_empty()
            && let Some(first) = ids.next()
        {
            for parent in ids {
                self.waiting
                    .entry(parent.to_owned())
                    .or_default()
                    .extend(children.iter().copied());
            }
            if let Some(other) = self.waiting.get_mut(first) {
                other.extend(children);
            } else {
                key.clear();
                key.push_str(first);
                self.waiting.insert(key, children);
            }
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_stops_each_path_at_the_nearest_visible_commit() {
        let visible = ["top", "left", "right", "root"].map(String::from).into();
        let mut walk = Ancestors::new(&visible);
        for row in [
            "top a b c",
            "a left",
            "b left",
            "c right",
            "left base",
            "right base",
            "base root",
        ] {
            assert!(walk.record(row).is_continue());
        }
        assert!(walk.record("root older").is_break());
        assert_eq!(walk.links["top"], ["left", "right"]);
        assert_eq!(walk.links["left"], ["root"]);
        assert_eq!(walk.links["right"], ["root"]);
        assert_eq!(walk.links.len(), 3);
        assert!(walk.waiting.is_empty());
    }

    #[test]
    fn unrelated_hidden_rows_do_not_grow_the_frontier() {
        let visible = ["a", "b"].map(String::from).into();
        let mut walk = Ancestors::new(&visible);
        for row in ["", "x y", "y z", "z", "a", "u v"] {
            assert!(walk.record(row).is_continue());
            assert!(walk.waiting.is_empty());
        }
        assert!(walk.record("b").is_break());
        assert!(walk.links.is_empty());
    }
}
