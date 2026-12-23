// One producer, one UI consumer. Only complete snapshots cross this boundary.
// The bounded wakeup is a signal, not a queue of old hardware readings.
use crate::bridge::Snapshot;
use async_channel::{Receiver, Sender};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub struct Publisher<T> {
    latest: Arc<Mutex<Option<T>>>,
    wake: Sender<()>,
}
pub struct Feed<T> {
    latest: Arc<Mutex<Option<T>>>,
    pub ready: Receiver<()>,
}
pub fn channel<T>() -> (Publisher<T>, Feed<T>) {
    let (wake, ready) = async_channel::bounded(1);
    let latest = Arc::new(Mutex::new(None));
    (
        Publisher {
            latest: latest.clone(),
            wake,
        },
        Feed { latest, ready },
    )
}
impl<T> Publisher<T> {
    pub fn publish(&self, next: T) -> bool {
        *self.latest.lock().unwrap() = Some(next);
        !matches!(
            self.wake.try_send(()),
            Err(async_channel::TrySendError::Closed(_))
        )
    }
}
impl<T> Feed<T> {
    pub fn take(&self) -> Option<T> {
        self.latest.lock().unwrap().take()
    }
}

pub fn start(hz: u32) -> Feed<Snapshot> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut sys = sysinfo::System::new();
        let mut data = Snapshot::default();
        let start = Instant::now();
        let mut next = start;
        let mut sample = start;
        loop {
            let now = Instant::now();
            if now >= sample {
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                data.cpu = sys.global_cpu_usage().round() as u32;
                data.memory_mib = (sys.used_memory() >> 20) as u32;
                data.total_mib = (sys.total_memory() >> 20) as u32;
                sample = now + Duration::from_millis(500);
            }
            data.elapsed = start.elapsed().as_secs() as u32;
            data.sequence = data.sequence.wrapping_add(1);
            if !tx.publish(data.clone()) {
                return;
            }
            let period = Duration::from_nanos(1_000_000_000 / hz as u64);
            next += period;
            if now.saturating_duration_since(next) > period * 4 {
                next = now + period
            }
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    });
    rx
}
#[test]
fn coalescing_delivery_and_shutdown() {
    let (tx, rx) = channel();
    for i in 0..100_000 {
        assert!(tx.publish(i));
    }
    assert_eq!(rx.ready.len(), 1);
    rx.ready.try_recv().unwrap();
    assert_eq!(rx.take(), Some(99_999));
    assert!(rx.take().is_none());
    drop(rx);
    assert!(!tx.publish(100_000));
}
