//! A bounded worker for image composition. Each preview has its own result channel,
//! so closing it or selecting another file also invalidates outstanding results.
use std::sync::{Arc, LazyLock, Weak, mpsc};

use cpui::Waker;

use super::{
    Composite, ImageDiffMode, ImagePair, Inputs, difference_bitmap, overlay_bitmap, swipe_bitmap,
};

struct Job {
    inputs: Weak<Inputs>,
    mode: ImageDiffMode,
    step: u32,
    send: mpsc::Sender<Composite>,
    wake: Waker,
}

impl Job {
    fn run(self) {
        let Some(inputs) = self.inputs.upgrade() else {
            return;
        };
        let (Some(old), Some(new)) = (&inputs.old, &inputs.new) else {
            return;
        };
        let position = self.step as f32 / 1000.0;
        let bitmap = match self.mode {
            ImageDiffMode::Difference => difference_bitmap(old, new),
            ImageDiffMode::Swipe => swipe_bitmap(old, new, position),
            ImageDiffMode::Overlay => overlay_bitmap(old, new, position),
            ImageDiffMode::SideBySide => None,
        };
        if let Some(bitmap) = bitmap
            && self
                .send
                .send(Composite {
                    mode: self.mode,
                    step: self.step,
                    bitmap,
                })
                .is_ok()
        {
            self.wake.wake();
        }
    }
}

static WORKER: LazyLock<Option<mpsc::SyncSender<Job>>> = LazyLock::new(|| {
    let (send, receive) = mpsc::sync_channel::<Job>(2);
    std::thread::Builder::new()
        .name("gitrill-image".into())
        .spawn(move || {
            for job in receive {
                job.run();
            }
        })
        .ok()?;
    Some(send)
});

#[derive(Debug, PartialEq, Eq)]
pub(super) enum State {
    Ready,
    Pending,
    Busy,
    Unavailable,
}

impl ImagePair {
    /// Keep at most one in-flight operation per pair. Slider motion while busy
    /// collapses to a single new request on the first frame after completion.
    pub(super) fn request(&mut self, mode: ImageDiffMode, step: u32, wake: Waker) -> State {
        let step = if mode == ImageDiffMode::Difference {
            0
        } else {
            step
        };
        let matches = |result: &Composite| result.mode == mode && result.step == step;
        if let Some(receive) = &self.pending {
            match receive.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    if matches(&result) {
                        self.composite = Some(result);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    return State::Unavailable;
                }
            }
        }
        if self.composite.as_ref().is_some_and(matches) {
            return State::Ready;
        }
        if self.pending.is_some() {
            return State::Pending;
        }
        let Some(worker) = WORKER.as_ref() else {
            return State::Unavailable;
        };
        let (send, receive) = mpsc::channel();
        let job = Job {
            inputs: Arc::downgrade(&self.inputs),
            mode,
            step,
            send,
            wake,
        };
        match worker.try_send(job) {
            Ok(()) => {
                self.pending = Some(receive);
                State::Pending
            }
            Err(mpsc::TrySendError::Full(_)) => State::Busy,
            Err(mpsc::TrySendError::Disconnected(_)) => State::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::Bitmap;
    use std::time::Duration;

    #[test]
    fn coalesces_slider_changes_and_drops_outdated_results() {
        let old = Bitmap::from_rgba(1, 1, [0, 0, 0, 255]).unwrap();
        let new = Bitmap::from_rgba(1, 1, [200, 100, 10, 255]).unwrap();
        let mut pair = ImagePair::try_new(Some(old.clone()), Some(new)).unwrap();
        let (send, receive) = mpsc::channel();
        pair.pending = Some(receive);
        let (notify, notified) = mpsc::channel();
        let wake = Waker::new(move || {
            let _ = notify.send(());
        });
        for step in 0..1000 {
            assert_eq!(
                pair.request(ImageDiffMode::Overlay, step, wake.clone()),
                State::Pending
            );
        }
        send.send(Composite {
            mode: ImageDiffMode::Swipe,
            step: 500,
            bitmap: old,
        })
        .unwrap();
        assert_eq!(
            pair.request(ImageDiffMode::Overlay, 500, wake.clone()),
            State::Pending
        );
        assert!(pair.composite.is_none());
        notified.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            pair.request(ImageDiffMode::Overlay, 500, wake),
            State::Ready
        );
        assert_eq!(pair.composite.unwrap().bitmap.rgba(), &[100, 50, 5, 255]);
    }

    #[test]
    #[ignore = "standalone image worker latency and memory sample"]
    fn composite_request_cost() {
        use std::time::Instant;
        let side = 2048;
        let bytes = side * side * 4;
        let source = |value| {
            let pixels: Arc<[u8]> = std::iter::repeat_n(value, bytes).collect();
            Bitmap::from_rgba(side as u32, side as u32, pixels).unwrap()
        };
        let mut pair = ImagePair::try_new(Some(source(0)), Some(source(200))).unwrap();
        let (notify, notified) = mpsc::channel();
        let wake = Waker::new(move || {
            let _ = notify.send(());
        });
        let mut submitted = Vec::new();
        let mut completed = Vec::new();
        for step in (0..=1000).step_by(10) {
            let start = Instant::now();
            assert_eq!(
                pair.request(ImageDiffMode::Overlay, step, wake.clone()),
                State::Pending
            );
            submitted.push(start.elapsed());
            notified.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(
                pair.request(ImageDiffMode::Overlay, step, wake.clone()),
                State::Ready
            );
            completed.push(start.elapsed());
            if matches!(step, 0 | 500 | 1000) {
                let expected = (step / 5) as u8;
                assert!(
                    pair.composite
                        .as_ref()
                        .unwrap()
                        .bitmap
                        .rgba()
                        .iter()
                        .all(|&byte| byte == expected)
                );
            }
        }
        submitted.sort_unstable();
        completed.sort_unstable();
        eprintln!(
            "2048x2048 overlay n=101, RGBA cache {} bytes, in-flight output {} bytes, submit p50 {:?} p95 {:?}, completed p50 {:?} p95 {:?}",
            3 * bytes,
            bytes,
            submitted[50],
            submitted[95],
            completed[50],
            completed[95]
        );
    }
}
