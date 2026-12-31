use super::*;
use crate::topology::Ancestors;
use std::collections::{HashMap, HashSet};

type Links = HashMap<String, Vec<String>>;

/// Child-before-parent walk of this visit only, possibly just the prefix
/// through its last match. Never use it as a live query or a search index.
pub struct HistoryTopology(pub(super) Option<Arc<Index>>);

impl HistoryTopology {
    /// Project the original parents from the same snapshot as the search.
    /// None requests the ordinary rev-list walk, including for earlier pages
    /// outside a retained prefix or for different revision scopes.
    pub fn bridges(
        &self,
        git: &Git,
        repo: &RepoInfo,
        visible: &HashSet<String>,
    ) -> Result<Option<Links>, GitError> {
        let Some(index) = &self.0 else {
            return Ok(None);
        };
        // The unfiltered search excludes refs/stash, rev-list --all includes it.
        if &index.stamp.repo != repo
            || index.stamp.program != git.program()
            || index
                .stamp
                .refs
                .split(|&b| b == b'\n')
                .any(|r| r.starts_with(b"refs/stash\0"))
        {
            return Ok(None);
        }
        if visible.len() < 2 {
            return Ok(Some(HashMap::new()));
        }
        let mut walk = Ancestors::new(visible);
        for block in &index.blocks {
            if git.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            let data = block.text()?;
            let mut start = 0;
            for &(split, end) in &block.ends {
                if git.is_cancelled() {
                    return Err(GitError::Cancelled);
                }
                let mut fields = data[start..split as usize].split('\0');
                let (Some(id), Some(parents)) = (fields.next(), fields.next()) else {
                    return Ok(None);
                };
                if walk.step(id, parents.split_ascii_whitespace()).is_break() {
                    return Ok(walk.into_complete());
                }
                start = end as usize;
            }
        }
        Ok(None)
    }
}
