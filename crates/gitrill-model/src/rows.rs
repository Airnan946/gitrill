//! Immutable pages keep the old commit strings alive across history appends.
use std::ops::Index;
use std::sync::Arc;

use crate::Commit;

#[derive(Clone, Debug)]
struct Page {
    start: usize,
    rows: Arc<Vec<Commit>>,
}

#[derive(Clone, Debug, Default)]
pub struct CommitRows {
    pages: Vec<Page>,
    len: usize,
}

impl From<Vec<Commit>> for CommitRows {
    fn from(rows: Vec<Commit>) -> Self {
        let mut result = Self::default();
        result.push_page(rows);
        result
    }
}

impl CommitRows {
    pub fn push_page(&mut self, rows: Vec<Commit>) {
        if rows.is_empty() {
            return;
        }
        let start = self.len;
        self.len += rows.len();
        self.pages.push(Page {
            start,
            rows: Arc::new(rows),
        });
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<&Commit> {
        if index >= self.len {
            return None;
        }
        let end = self.pages.partition_point(|page| page.start <= index);
        let page = &self.pages[end - 1];
        page.rows.get(index - page.start)
    }

    pub fn last(&self) -> Option<&Commit> {
        self.pages.last()?.rows.last()
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Commit> + Clone {
        self.pages.iter().flat_map(|page| page.rows.iter())
    }
}

impl Index<usize> for CommitRows {
    type Output = Commit;

    fn index(&self, index: usize) -> &Self::Output {
        self.get(index).expect("commit index out of bounds")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_pages_share_rows_and_have_independent_lengths() {
        let mut rows = CommitRows::default();
        assert!(rows.get(0).is_none() && rows.last().is_none());
        let row = |id: usize| Commit {
            sha: id.to_string(),
            ..Commit::default()
        };
        rows.push_page(vec![row(0), row(1)]);
        let old = rows.clone();
        let weak = Arc::downgrade(&old.pages[0].rows);
        rows.push_page(vec![]);
        rows.push_page(vec![row(2)]);
        rows.push_page(vec![row(3), row(4), row(5)]);
        assert!(std::ptr::eq(&old[1], &rows[1]));
        assert_eq!(old.len(), 2);
        assert!(old.get(2).is_none());
        drop(old);
        for (i, commit) in rows.iter().enumerate() {
            assert_eq!(commit.sha, i.to_string());
            assert!(std::ptr::eq(commit, &rows[i]));
        }
        assert_eq!(rows.last().unwrap().sha, "5");
        assert!(rows.get(rows.len()).is_none());
        drop(rows);
        assert!(weak.upgrade().is_none());
    }
}
