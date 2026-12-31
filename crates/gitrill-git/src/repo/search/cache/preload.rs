//! A single, cancellable successor to an almost consumed order window.
//! A job never owns the receiver: closing the last view cancels the walk.
use super::*;
use crate::CancelToken;
use std::sync::{Mutex, mpsc};

pub(super) struct Pending {
    pub(super) start: usize,
    cancel: CancelToken,
    bytes: Arc<AtomicUsize>,
    rx: Mutex<mpsc::Receiver<packed::Ids>>,
}

impl Pending {
    pub(super) fn begin(
        git: &Git,
        stamp: Arc<Stamp>,
        start: usize,
        blocks: usize,
        offer: batches::Offer,
    ) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        let worker = git.clone().with_cancel(cancel.clone());
        let bytes = Arc::new(AtomicUsize::new(0));
        let size = bytes.clone();
        let accepted = offer(Box::new(move || {
            if let Ok(Some(ids)) = packed::Ids::read(&worker, &stamp.repo, start, blocks)
                && !worker.is_cancelled()
                && Stamp::read(&worker, &stamp.repo).as_deref() == Some(&stamp)
            {
                size.store(ids.bytes(), Ordering::Relaxed);
                let _ = tx.send(ids);
            }
        }));
        accepted.then_some(Self {
            start,
            cancel,
            bytes,
            rx: Mutex::new(rx),
        })
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    pub(super) fn take(&self, git: &Git) -> Result<Option<packed::Ids>, GitError> {
        let Ok(rx) = self.rx.try_lock() else {
            return Ok(None);
        };
        loop {
            if git.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok(ids) => {
                    self.bytes.store(0, Ordering::Relaxed);
                    return Ok(Some(ids));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_reader_does_not_consume_the_shared_successor() {
        let git = Git::discover().unwrap();
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        let pending = Arc::new(Pending {
            start: 15,
            cancel: cancel.clone(),
            bytes: Arc::new(AtomicUsize::new(0)),
            rx: Mutex::new(rx),
        });
        let view = pending.clone();
        let reader = CancelToken::new();
        reader.cancel();
        assert!(matches!(
            view.take(&git.clone().with_cancel(reader)),
            Err(GitError::Cancelled)
        ));
        drop(view);
        assert!(!cancel.is_cancelled());
        tx.send(packed::Ids::default()).unwrap();
        drop(tx);
        assert!(pending.take(&git).unwrap().is_some());
        assert!(pending.take(&git).unwrap().is_none());
        drop(pending);
        assert!(cancel.is_cancelled());
    }
}
