use super::*;
use std::sync::mpsc;

const TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn quiet_period_never_extends_past_five_windows() {
    let now = Instant::now();
    let period = Duration::from_millis(100);
    let mut pending = Batch {
        scope: RefreshScope::WORKING_COPY,
        first: now,
        last: now,
    };
    assert_eq!(pending.remaining(now, period), period);
    pending.last = now + Duration::from_millis(480);
    assert_eq!(
        pending.remaining(pending.last, period),
        Duration::from_millis(20)
    );
    assert!(pending.remaining(now + period * 5, period).is_zero());
}

fn watched(period: Duration) -> (Registration, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let callback = Arc::new(move || {
        let _ = tx.send(());
    });
    (Registration::new(period, Some(callback)).unwrap(), rx)
}

#[test]
fn windows_are_independent_and_reopening_cannot_receive_old_events() {
    let (slow, slow_rx) = watched(Duration::from_secs(60));
    let (fast, fast_rx) = watched(Duration::ZERO);
    assert!(Arc::ptr_eq(&slow.worker, &fast.worker));
    let old_sender = slow.sender();
    old_sender(RefreshScope::BRANCHES);
    let send = fast.sender();
    send(RefreshScope::WORKING_COPY);
    fast_rx.recv_timeout(TIMEOUT).unwrap();
    send(RefreshScope::TAGS);
    fast_rx.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        fast.drain(),
        RefreshScope::WORKING_COPY | RefreshScope::TAGS
    );
    assert!(fast.drain().is_empty());
    assert!(slow.drain().is_empty());
    drop(slow);
    assert_eq!(slow_rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));

    let (new, new_rx) = watched(Duration::ZERO);
    old_sender(RefreshScope::ALL);
    new.sender()(RefreshScope::STASHES);
    new_rx.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(new.drain(), RefreshScope::STASHES);
    assert!(fast.drain().is_empty());
}

#[test]
fn bursts_merge_before_publication_without_storing_paths() {
    let (one, _) = watched(Duration::from_secs(60));
    let send = one.sender();
    send(RefreshScope::empty());
    assert!(
        one.worker.queue.state.lock().unwrap().slots[&one.id]
            .pending
            .is_none()
    );
    for _ in 0..2000 {
        send(RefreshScope::BRANCHES);
        send(RefreshScope::WORKING_COPY);
    }
    let state = one.worker.queue.state.lock().unwrap();
    let batch = state.slots[&one.id].pending.as_ref().unwrap();
    assert_eq!(
        batch.scope,
        RefreshScope::BRANCHES | RefreshScope::WORKING_COPY
    );
}

#[test]
fn callback_can_drop_its_registration_without_self_join_or_lock_inversion() {
    let (tx, rx) = mpsc::channel();
    let owner = Arc::new(Mutex::new(None::<Registration>));
    let release = owner.clone();
    let callback = Arc::new(move || {
        drop(release.lock().unwrap().take());
        let _ = tx.send(());
    });
    let one = Registration::new(Duration::ZERO, Some(callback)).unwrap();
    let send = one.sender();
    *owner.lock().unwrap() = Some(one);
    send(RefreshScope::ALL);
    rx.recv_timeout(TIMEOUT).unwrap();
    assert!(owner.lock().unwrap().is_none());
}
