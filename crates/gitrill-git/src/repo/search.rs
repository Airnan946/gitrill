//! A complete log record is one NUL-delimited header and its changed paths.
//! A commit can match several fields and paths, but is emitted only once.
use super::*;

mod cache;
mod dedicated;
pub use cache::{HistoryCache, HistoryTopology, HistoryVisit};

impl Git {
    /// Visit every scanned record, yielding a commit only on a match.
    /// Use usize::MAX for an unbounded walk and break after a populated page.
    pub fn visit_history(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        query: &str,
        skip: usize,
        mut visit: impl FnMut(Option<Commit>) -> ControlFlow<()> + Send,
    ) -> Result<(), GitError> {
        self.scan_history(
            repo,
            options,
            &query.trim().to_lowercase(),
            skip,
            &mut None,
            &mut |row, _| visit(row),
        )?;
        Ok(())
    }

    fn scan_history(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        query: &str,
        skip: usize,
        building: &mut Option<cache::Index>,
        visit: &mut (impl FnMut(Option<Commit>, bool) -> ControlFlow<()> + Send),
    ) -> Result<bool, GitError> {
        let mut record = Record::default();
        let mut complete = true;
        self.history_command(
            repo,
            options,
            skip,
            options.max_count,
            HistoryFields::WithPaths,
        )
        .visit_lines(|line| {
            if line.contains('\0')
                && !record.header.is_empty()
                && visit(record.finish(building), building.is_some()).is_break()
            {
                complete = false;
                return ControlFlow::Break(());
            }
            record.inspect_line(line, query, building);
            ControlFlow::Continue(())
        })?
        .into_success()?;
        if !record.header.is_empty() {
            let _ = visit(record.finish(building), building.is_some());
        }
        Ok(complete)
    }
}

#[derive(Default)]
struct Record {
    header: String,
    keys: String,
    matched: bool,
}

impl Record {
    fn inspect_line(&mut self, line: &str, query: &str, building: &mut Option<cache::Index>) {
        if line.contains('\0') {
            self.header.push_str(line);
            for (i, field) in line.split('\0').enumerate() {
                match i {
                    0 => self.inspect(field, query, building),
                    3 | 4 | 9 if !self.matched || building.is_some() => {
                        self.inspect(&field.to_lowercase(), query, building)
                    }
                    _ => {}
                }
            }
        } else if (!self.matched || building.is_some()) && !line.is_empty() {
            self.inspect(&line.to_lowercase(), query, building);
        }
    }

    fn inspect(&mut self, field: &str, query: &str, building: &mut Option<cache::Index>) {
        self.matched = self.matched || field.contains(query);
        if building.is_some() {
            if self.header.len() + self.keys.len() + field.len() >= cache::BLOCK_BYTES {
                *building = None;
            } else {
                self.keys.push_str(field);
                self.keys.push('\0');
            }
        }
    }

    fn finish(&mut self, building: &mut Option<cache::Index>) -> Option<Commit> {
        if let Some(index) = building
            && !index.push(&self.header, &self.keys)
        {
            *building = None;
        }
        let result = if self.matched {
            parse_log(&self.header).pop()
        } else {
            None
        };
        self.header.clear();
        self.keys.clear();
        self.matched = false;
        result
    }
}
