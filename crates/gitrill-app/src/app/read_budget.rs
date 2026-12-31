//! Fixed workers for read-only Git tasks and preview construction. Writes, process
//! cancellation, pipe drains and deliveries stay independent of both queues.
use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Condvar, LazyLock, Mutex};

use gitrill_git::{CancelToken, WorkingPreview};
use gitrill_model::{FileDiff, FileDiffContent};

const MAX_WAITING: usize = 64;
const MAX_PREVIEW_BYTES: usize = 64 * 1024 * 1024;
static READS: LazyLock<Pool> = LazyLock::new(|| Pool::new("git", 4));
static PREVIEWS: LazyLock<Pool> = LazyLock::new(|| Pool::new("preview", 2));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Busy {
    Full,
    Cancelled,
}

impl fmt::Display for Busy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => write!(f, "{}", cpui::t!("read-busy")),
            Self::Cancelled => write!(f, "{}", cpui::t!("read-cancelled")),
        }
    }
}

impl From<Busy> for String {
    fn from(error: Busy) -> Self {
        error.to_string()
    }
}

impl From<Busy> for gitrill_git::GitError {
    fn from(error: Busy) -> Self {
        match error {
            Busy::Cancelled => Self::Cancelled,
            Busy::Full => Self::Io(error.to_string()),
        }
    }
}

type Work = Box<dyn FnOnce() + Send>;
struct Task {
    token: CancelToken,
    bytes: usize,
    run: Work,
}

#[derive(Default)]
struct Waiting {
    tasks: VecDeque<Task>,
    idle: usize,
    closed: bool,
}

impl Waiting {
    fn can_lend(&self) -> bool {
        !self.closed && self.idle > self.tasks.len() + 1
    }
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    ready: Condvar,
}

impl Queue {
    fn next(&self) -> Option<Task> {
        let mut pending = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if pending.closed {
                return None;
            }
            if let Some(task) = pending.tasks.pop_front() {
                return Some(task);
            }
            pending.idle += 1;
            pending = self.ready.wait(pending).unwrap_or_else(|e| e.into_inner());
            pending.idle -= 1;
        }
    }
}

struct Pool(Arc<Queue>);

impl Pool {
    fn new(name: &str, count: usize) -> Self {
        let queue = Arc::new(Queue::default());
        let mut available = false;
        for index in 0..count {
            let worker = queue.clone();
            let thread = std::thread::Builder::new()
                .name(format!("gitrill-{name}-{index}"))
                .spawn(move || {
                    while let Some(task) = worker.next() {
                        if !task.token.is_cancelled() {
                            (task.run)();
                        }
                    }
                });
            available |= thread.is_ok();
        }
        if !available {
            queue
                .waiting
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .closed = true;
        }
        Self(queue)
    }

    // Called by a worker which will join the result. Never queue behind
    // busy workers, and keep a spare for unrelated reads. A notified
    // worker remains in idle until it has reacquired the lock.
    fn offer(&self, run: Work) -> bool {
        let mut pending = self.0.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if !pending.can_lend() {
            return false;
        }
        pending.tasks.push_back(Task {
            token: CancelToken::new(),
            bytes: 0,
            run,
        });
        self.0.ready.notify_one();
        true
    }

    fn submit(&self, token: CancelToken, bytes: usize, run: Work) -> Result<(), Busy> {
        if token.is_cancelled() {
            return Err(Busy::Cancelled);
        }
        let mut waiting = self.0.waiting.lock().unwrap_or_else(|e| e.into_inner());
        waiting.tasks.retain(|task| !task.token.is_cancelled());
        let queued: usize = waiting.tasks.iter().map(|task| task.bytes).sum();
        if waiting.closed
            || waiting.tasks.len() >= MAX_WAITING
            || queued.saturating_add(bytes) > MAX_PREVIEW_BYTES
        {
            return Err(Busy::Full);
        }
        waiting.tasks.push_back(Task { token, bytes, run });
        self.0.ready.notify_one();
        Ok(())
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.0
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closed = true;
        self.0.ready.notify_all();
    }
}

/// Pending reads whose owner has cancelled its token are discarded before launch.
pub(super) fn git(token: CancelToken, job: impl FnOnce() + Send + 'static) -> Result<(), Busy> {
    READS.submit(token, 0, Box::new(job))
}

pub(super) fn history_capacity() -> bool {
    READS
        .0
        .waiting
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .can_lend()
}

pub(super) fn offer_history_read(job: Work) -> bool {
    READS.offer(job)
}

pub(super) fn preview(token: CancelToken, job: impl FnOnce() + Send + 'static) -> Result<(), Busy> {
    PREVIEWS.submit(token, 0, Box::new(job))
}

/// Report saturation through the same completion channel as Git errors. This
/// prevents a full queue from stranding a loading view without a retry action.
pub(super) fn read<T, E: From<Busy>>(
    token: CancelToken,
    work: impl FnOnce(CancelToken) -> Result<T, E> + Send + 'static,
    reply: impl FnOnce(Result<T, E>) + Clone + Send + 'static,
) {
    let failed = reply.clone();
    if let Err(error) = git(token.clone(), move || {
        let result = work(token.clone());
        if !token.is_cancelled() {
            reply(result);
        }
    }) {
        failed(Err(error.into()));
    }
}

pub(super) trait PreviewInput: Send + 'static {
    fn diff(&self) -> &FileDiff;
}

impl PreviewInput for WorkingPreview {
    fn diff(&self) -> &FileDiff {
        WorkingPreview::diff(self)
    }
}

impl PreviewInput for FileDiff {
    fn diff(&self) -> &FileDiff {
        self
    }
}

fn pending_bytes(diff: &FileDiff) -> usize {
    match &diff.content {
        FileDiffContent::Text { old, new } => old.capacity().saturating_add(new.capacity()),
        FileDiffContent::Image { old, new, .. } => old
            .as_ref()
            .map_or(0, Vec::capacity)
            .saturating_add(new.as_ref().map_or(0, Vec::capacity)),
        FileDiffContent::Binary {
            old_preview,
            new_preview,
            ..
        } => old_preview
            .capacity()
            .saturating_add(new_preview.capacity()),
    }
}

/// Hand the inputs to the CPU pool once Git has finished. Neither pool waits
/// for the other. Count the retained buffers in addition to pending task count.
pub(super) fn file<I: PreviewInput, T>(
    token: CancelToken,
    fetch: impl FnOnce(CancelToken) -> Result<I, String> + Send + 'static,
    build: impl FnOnce(I, &CancelToken) -> Result<T, String> + Clone + Send + 'static,
    reply: impl FnOnce(Result<T, String>) + Clone + Send + 'static,
) {
    read(token.clone(), fetch, move |result| {
        let input = match result {
            Ok(input) => input,
            Err(error) => return reply(Err(error)),
        };
        let bytes = pending_bytes(input.diff());
        if bytes > MAX_PREVIEW_BYTES && input.diff().text().is_some() {
            return reply(Err(cpui::t!("text-too-large").to_string()));
        }
        let failed = reply.clone();
        let run = {
            let token = token.clone();
            move || {
                let result = build(input, &token);
                if !token.is_cancelled() {
                    reply(result);
                }
            }
        };
        if let Err(error) = PREVIEWS.submit(token, bytes, Box::new(run)) {
            failed(Err(error.to_string()));
        }
    });
}

#[cfg(test)]
mod tests;
