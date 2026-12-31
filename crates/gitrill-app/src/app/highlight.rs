//! Optional text decoration never participates in accepting or replacing a diff.
//! Each job binds to the exact model instance owned by the preview.
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

use cpui::Waker;
use gitrill_model::Diff;
use gitrill_ui::syntax;

struct Job {
    model: Weak<Diff>,
    path: String,
    waker: Waker,
}

impl Job {
    fn run(self) {
        let Some(model) = self.model.upgrade() else {
            return;
        };
        // The only strong owner left when a view/result is dropped is this worker.
        let cancelled = || Arc::strong_count(&model) == 1;
        gitrill_model::annotate_word_ranges(&model, cancelled);
        if cancelled() {
            return;
        }
        self.waker.wake();
        let mut last = Instant::now();
        syntax::annotate_in_batches(&model, &self.path, cancelled, || {
            if last.elapsed() >= Duration::from_millis(16) && !cancelled() {
                self.waker.wake();
                last = Instant::now();
            }
        });
        if !cancelled() {
            self.waker.wake();
        }
    }
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, job: Job) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.retain(|j| j.model.strong_count() > 0);
        // Only optional highlighting may be dropped. Preserve the newest views.
        if jobs.len() >= 8 {
            jobs.pop_front();
        }
        jobs.push_back(job);
        self.ready.notify_one();
    }

    fn next(&self) -> Job {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(job) = jobs.pop_back() {
                return job;
            }
            jobs = self.ready.wait(jobs).unwrap_or_else(|e| e.into_inner());
        }
    }
}

static QUEUE: LazyLock<Option<Arc<Queue>>> = LazyLock::new(|| {
    let queue = Arc::new(Queue::default());
    let worker = queue.clone();
    std::thread::Builder::new()
        .name("gitrill-highlight".into())
        .spawn(move || {
            loop {
                worker.next().run();
            }
        })
        .ok()?;
    Some(queue)
});

pub(super) fn schedule(model: &Arc<Diff>, path: &str, waker: &Waker) {
    if !model.rows.is_empty()
        && let Some(queue) = QUEUE.as_ref()
    {
        queue.push(Job {
            model: Arc::downgrade(model),
            path: path.to_owned(),
            waker: waker.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::prepare_file_diff;
    use crate::workspace::WorkingState;
    use gitrill_git::CancelToken;
    use gitrill_model::{FileDiff, FileDiffContent};
    use std::sync::mpsc;

    fn source(old: String, new: String) -> FileDiff {
        FileDiff {
            path: "src/main.rs".into(),
            original_path: None,
            old_label: "Old".into(),
            new_label: "New".into(),
            content: FileDiffContent::Text { old, new },
        }
    }

    #[test]
    fn first_result_is_selectable_before_syntax_and_retains_selection_and_row_identity() {
        // Pause between word and syntax decoration. The first result must still
        // arrive and allow input before the syntax worker is released.
        let (entered, ready) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let gate = Mutex::new(Some(held));
        let waker = Waker::new(move || {
            let _ = entered.send(());
            if let Some(held) = gate.lock().unwrap().take() {
                let _ = held.recv_timeout(Duration::from_secs(10));
            }
        });
        let file = source("let n = 1;\n".into(), "let n = 2;\n".into());
        let prepared = prepare_file_diff(file, &CancelToken::new(), &waker, false).unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        let mut working = WorkingState::default();
        working.selected_rows.insert(0);
        working.diff_model = prepared.model;
        working.diff_blocks = prepared.blocks;
        let model = working.diff_model.as_ref().unwrap();
        let rows = model.rows.as_ptr();
        assert_eq!(working.diff_blocks, [vec![0]]);
        assert!(!model.rows[0].old_highlight.is_empty());
        assert!(model.rows[0].old_syntax.is_empty());
        release.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(!model.rows[0].old_syntax.is_empty());
        assert_eq!(rows, model.rows.as_ptr());
        assert_eq!(working.selected_rows, [0].into_iter().collect());
        assert_eq!(working.diff_blocks, [vec![0]]);
    }

    #[test]
    fn closed_previews_disappear_from_the_queue_and_cannot_touch_reopened_files() {
        let queue = Queue::default();
        let stale = Arc::new(gitrill_model::build_line_diff("a", "b"));
        let job = |model: &Arc<Diff>| Job {
            model: Arc::downgrade(model),
            path: "same.rs".into(),
            waker: Waker::new(|| panic!("stale highlighting woke the view")),
        };
        queue.push(job(&stale));
        let discarded = job(&stale);
        drop(stale);
        let current = Arc::new(gitrill_model::build_line_diff("a", "b"));
        queue.push(job(&current));
        discarded.run();
        assert!(current.rows[0].old_highlight.is_empty());
        assert_eq!(queue.jobs.lock().unwrap().len(), 1);
        assert!(Arc::ptr_eq(
            &queue.next().model.upgrade().unwrap(),
            &current
        ));
    }

    #[test]
    fn tree_view_uses_only_the_new_source_and_preserves_the_original_preview() {
        let file = source(String::new(), "fn main() {}\r\n".into());
        let prepared =
            prepare_file_diff(file, &CancelToken::new(), &Waker::new(|| {}), true).unwrap();
        let model = prepared.model.as_ref().unwrap();
        assert_eq!(prepared.diff.text(), Some(("", "fn main() {}\r\n")));
        assert!(prepared.blocks.is_empty());
        let row = &model.rows[0];
        assert_eq!(row.kind, gitrill_model::DiffRowKind::Context);
        assert_eq!(row.old_text.as_ref().unwrap().raw(), "fn main() {}\r\n");
        assert_eq!(
            row.old_text.as_ref().unwrap().as_ptr(),
            row.new_text.as_ref().unwrap().as_ptr()
        );
    }

    #[test]
    #[ignore = "standalone line model and complete syntax timing"]
    fn text_preview_latency() {
        let mut first = Vec::new();
        let mut full = Vec::new();
        for _ in 0..7 {
            let old = (0..30_000)
                .map(|i| format!("let n{i} = {i};\n"))
                .collect::<String>();
            let new = old.replace("n15000 = 15000;", "n15000 = 0;");
            let file = source(old, new);
            let (progress, updated) = mpsc::channel();
            let wake = Waker::new(move || {
                let _ = progress.send(());
            });
            let start = Instant::now();
            let preview = prepare_file_diff(file, &CancelToken::new(), &wake, false).unwrap();
            first.push(start.elapsed());
            let model = preview.model.as_ref().unwrap();
            assert_eq!(preview.blocks, [vec![15_000]]);
            while model.rows.last().unwrap().new_syntax.is_empty() {
                updated.recv_timeout(Duration::from_secs(30)).unwrap();
            }
            full.push(start.elapsed());
        }
        let cold = (first[0], full[0]);
        let mut long_line = Vec::new();
        for _ in 0..31 {
            let mut file = source("a".repeat(8192), "b".repeat(8192));
            file.path = "test.txt".into();
            let start = Instant::now();
            let preview =
                prepare_file_diff(file, &CancelToken::new(), &Waker::new(|| {}), false).unwrap();
            long_line.push(start.elapsed());
            assert_eq!(preview.blocks, [vec![0]]);
        }
        first.sort_unstable();
        full.sort_unstable();
        long_line.sort_unstable();
        eprintln!(
            "30k Rust lines initial/full cold={cold:?}, n=7 initial={first:?}, full={full:?}, 8192x2 n=31 p50={:?} p95={:?}",
            long_line[15], long_line[29]
        );
    }
}
