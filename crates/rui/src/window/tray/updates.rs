//! Win32 replacement protocol, independent of HWNDs so it can be exercised
//! without a shell. Only the owning foreground task mutates the queue.
use super::Tray;
#[cfg(test)]
mod tests;
use async_channel::{Receiver, Sender};
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const CAPACITY: usize = 8; // Including the single in-flight request.
pub(super) const UPDATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
pub(super) type ResultRx = Receiver<io::Result<()>>;
type Reply = Sender<io::Result<()>>;

pub(super) async fn receive(rx: ResultRx) -> io::Result<()> {
    rx.recv().await.map_err(|_| io::ErrorKind::BrokenPipe)?
}

pub(super) async fn response(rx: ResultRx, deadline: impl Future<Output = ()>) -> io::Result<()> {
    // Fail closed when the executor observes both events together: the
    // acknowledgement may have arrived after an already-expired deadline.
    futures_lite::future::or(
        async {
            deadline.await;
            Err(io::ErrorKind::TimedOut.into())
        },
        receive(rx),
    )
    .await
}

pub(super) fn next_generation(version: usize) -> usize {
    version.wrapping_add(1).max(1)
}

pub(super) struct Ticket {
    owner: Arc<AtomicUsize>,
    generation: usize,
    request: u64,
}

struct Active {
    request: u64,
    recoverable: bool,
    reply: Reply,
}

#[derive(PartialEq, Debug)]
pub(super) enum Outcome {
    Stale,
    Next,
    Stop,
}

pub(super) struct Queue {
    pending: VecDeque<(Tray, Reply)>,
    active: Option<Active>,
    serial: u64,
    pub(super) recoverable: bool,
}

impl Queue {
    pub(super) fn new(recoverable: bool) -> Self {
        Self {
            pending: VecDeque::new(),
            active: None,
            serial: 0,
            recoverable,
        }
    }

    pub(super) fn can_hide(&self) -> bool {
        self.recoverable && self.active.as_ref().is_none_or(|a| a.recoverable)
    }

    pub(super) fn busy(&self) -> bool {
        self.active.is_some() || !self.pending.is_empty()
    }

    pub(super) fn enqueue(&mut self, tray: Tray) -> io::Result<ResultRx> {
        if self.pending.len() + usize::from(self.active.is_some()) >= CAPACITY {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let (reply, result) = async_channel::bounded(1);
        self.pending.push_back((tray, reply));
        Ok(result)
    }

    pub(super) fn start(&mut self, owner: &Arc<AtomicUsize>) -> Option<(Ticket, Tray)> {
        let generation = owner.load(Ordering::Acquire);
        if self.active.is_some() || generation == 0 {
            return None;
        }
        let (tray, reply) = self.pending.pop_front()?;
        self.serial = self.serial.wrapping_add(1);
        self.active = Some(Active {
            request: self.serial,
            recoverable: tray.recoverable(),
            reply,
        });
        let ticket = Ticket {
            owner: owner.clone(),
            generation,
            request: self.serial,
        };
        Some((ticket, tray))
    }

    pub(super) fn finish(
        &mut self,
        owner: &Arc<AtomicUsize>,
        ticket: Ticket,
        result: io::Result<()>,
    ) -> Outcome {
        if !Arc::ptr_eq(owner, &ticket.owner)
            || self
                .active
                .as_ref()
                .is_none_or(|a| a.request != ticket.request)
        {
            return Outcome::Stale;
        }
        let active = self.active.take().unwrap();
        let expected = if result.is_ok() {
            next_generation(ticket.generation)
        } else {
            ticket.generation
        };
        // A normal rejection retains the old icon. Transport failures and
        // unexpected commits leave the state unknown: invalidate the item.
        if result.as_ref().is_err_and(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::BrokenPipe | io::ErrorKind::TimedOut
            )
        }) || owner.load(Ordering::Acquire) != expected
        {
            let _ = active
                .reply
                .try_send(result.and(Err(io::ErrorKind::BrokenPipe.into())));
            self.disconnect();
            return Outcome::Stop;
        }
        if result.is_ok() {
            self.recoverable = active.recoverable;
        }
        let _ = active.reply.try_send(result);
        Outcome::Next
    }

    pub(super) fn disconnect(&mut self) {
        // Dropping the only sender completes remaining requests as BrokenPipe.
        self.active = None;
        self.pending.clear();
        self.recoverable = false;
    }
}
