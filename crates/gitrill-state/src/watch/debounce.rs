//! One clock for all repositories, with an independent window per registration.
//! Native watcher threads classify events and merge scope bits before waking us.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{NotifyCallback, RefreshScope, WatchError};

struct Batch {
    scope: RefreshScope,
    first: Instant,
    last: Instant,
}

impl Batch {
    fn remaining(&self, now: Instant, period: Duration) -> Duration {
        let quiet = period.saturating_sub(now.duration_since(self.last));
        let limit = period
            .saturating_mul(5)
            .saturating_sub(now.duration_since(self.first));
        quiet.min(limit)
    }
}

struct Slot {
    period: Duration,
    pending: Option<Batch>,
    ready: Arc<AtomicU16>,
    callback: Option<NotifyCallback>,
}

#[derive(Default)]
struct State {
    slots: HashMap<u64, Slot>,
    next_id: u64,
    invoking: Option<u64>,
    stopped: bool,
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

impl Queue {
    fn record(&self, id: u64, scope: RefreshScope) {
        if scope.is_empty() {
            return;
        }
        let mut state = self.state.lock().unwrap();
        // An old native event cannot be routed to a reopened copy of the same path.
        let Some(slot) = state.slots.get_mut(&id) else {
            return;
        };
        let now = Instant::now();
        if let Some(batch) = &mut slot.pending {
            batch.scope |= scope;
            batch.last = now;
            // Extending an existing window can never make it due earlier.
        } else {
            slot.pending = Some(Batch {
                scope,
                first: now,
                last: now,
            });
            self.changed.notify_all();
        }
    }

    fn run(&self) {
        let mut state = self.state.lock().unwrap();
        while !state.stopped {
            let now = Instant::now();
            let next = state
                .slots
                .iter()
                .filter_map(|(&id, slot)| {
                    let pending = slot.pending.as_ref()?;
                    // When several windows are already due, serve the oldest first.
                    Some((pending.remaining(now, slot.period), pending.first, id))
                })
                .min();
            let Some((delay, _, id)) = next else {
                state = self.changed.wait(state).unwrap();
                continue;
            };
            if !delay.is_zero() {
                state = self.changed.wait_timeout(state, delay).unwrap().0;
                continue;
            }

            let slot = state.slots.get_mut(&id).unwrap();
            let batch = slot.pending.take().unwrap();
            slot.ready.fetch_or(batch.scope.bits(), Ordering::Release);
            if let Some(callback) = slot.callback.clone() {
                state.invoking = Some(id);
                drop(state);
                // An application callback must not poison the clock for other tabs.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || callback()));
                state = self.state.lock().unwrap();
                state.invoking = None;
                self.changed.notify_all();
            }
        }
    }
}

struct Worker {
    queue: Arc<Queue>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn shared() -> Result<Arc<Self>, WatchError> {
        static CURRENT: Mutex<Weak<Worker>> = Mutex::new(Weak::new());
        let mut current = CURRENT.lock().unwrap();
        if let Some(worker) = current.upgrade() {
            return Ok(worker);
        }
        let queue = Arc::new(Queue::default());
        let run = queue.clone();
        let thread = thread::Builder::new()
            .name("gitrill-watch".into())
            .spawn(move || run.run())
            .map_err(|e| WatchError(e.to_string()))?;
        let worker = Arc::new(Self {
            queue,
            thread: Some(thread),
        });
        *current = Arc::downgrade(&worker);
        Ok(worker)
    }

    fn is_current(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|h| h.thread().id() == thread::current().id())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.queue.state.lock().unwrap().stopped = true;
        self.queue.changed.notify_all();
        if !self.is_current()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

pub(super) struct Registration {
    worker: Arc<Worker>,
    id: u64,
    ready: Arc<AtomicU16>,
}

impl Registration {
    pub(super) fn new(
        period: Duration,
        callback: Option<NotifyCallback>,
    ) -> Result<Self, WatchError> {
        let worker = Worker::shared()?;
        let ready = Arc::new(AtomicU16::new(0));
        let mut state = worker.queue.state.lock().unwrap();
        let id = state.next_id;
        state.next_id += 1;
        state.slots.insert(
            id,
            Slot {
                period,
                pending: None,
                ready: ready.clone(),
                callback,
            },
        );
        drop(state);
        Ok(Self { worker, id, ready })
    }

    pub(super) fn sender(&self) -> impl Fn(RefreshScope) + Send + 'static + use<> {
        let queue = self.worker.queue.clone();
        let id = self.id;
        move |scope| queue.record(id, scope)
    }

    pub(super) fn drain(&self) -> RefreshScope {
        RefreshScope(self.ready.swap(0, Ordering::AcqRel))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let queue = &self.worker.queue;
        let mut state = queue.state.lock().unwrap();
        let removed = state.slots.remove(&self.id);
        queue.changed.notify_all();
        // Wait for our own in-flight callback only, never another repository's.
        while state.invoking == Some(self.id) && !self.worker.is_current() {
            state = queue.changed.wait(state).unwrap();
        }
        drop(state);
        drop(removed);
    }
}

#[cfg(test)]
#[path = "debounce_tests.rs"]
mod tests;
