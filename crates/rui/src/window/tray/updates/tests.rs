use super::*;
use crate::MenuItem;
use futures_lite::future::{block_on, poll_once};
use std::future::{pending, ready};
use std::io::ErrorKind::{BrokenPipe, InvalidInput, TimedOut, WouldBlock};

fn owner() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(1))
}

fn limited() -> Tray {
    Tray::new("limited").menu([MenuItem::quit("Quit")])
}

#[test]
fn foreground_progresses_while_waiting_for_shell_and_expires_on_gpui_clock() {
    let app = gpui::TestAppContext::single();
    let (shell, receipt) = async_channel::bounded(1);
    let (done, result) = async_channel::bounded(1);
    app.update(|cx| {
        let executor = cx.background_executor();
        let deadline = executor.timer(UPDATE_TIMEOUT);
        let ack = executor.spawn(response(receipt, deadline));
        cx.spawn(async move |_| {
            done.try_send(ack.await).unwrap();
        })
        .detach();
    });
    app.run_until_parked();
    app.dispatcher.advance_clock(UPDATE_TIMEOUT / 2);
    app.run_until_parked();
    app.update(|_| assert!(result.is_empty()));
    app.dispatcher.advance_clock(UPDATE_TIMEOUT / 2);
    app.run_until_parked();
    assert_eq!(result.try_recv().unwrap().unwrap_err().kind(), TimedOut);
    assert!(shell.try_send(Ok(())).is_err());
}

#[test]
fn fifo_has_one_in_flight_and_backpressure_includes_it() {
    let mut queue = Queue::new(true);
    let generation = owner();
    for i in 0..CAPACITY {
        // Abandon the component-side futures without cancelling work.
        drop(queue.enqueue(Tray::new(i.to_string())).unwrap());
    }
    for i in 0..CAPACITY {
        let (ticket, tray) = queue.start(&generation).unwrap();
        assert_eq!(tray.title, i.to_string());
        assert!(queue.start(&generation).is_none());
        assert!(queue.busy());
        assert!(queue.can_hide());
        if i == 0 {
            assert_eq!(queue.enqueue(limited()).unwrap_err().kind(), WouldBlock);
        }
        generation.fetch_add(1, Ordering::Release);
        assert_eq!(queue.finish(&generation, ticket, Ok(())), Outcome::Next);
    }
    assert!(!queue.busy());
}

#[test]
fn revalidation_rejects_loss_of_recovery_and_keeps_the_old_item() {
    let mut queue = Queue::new(true);
    let generation = owner();
    let candidate = limited();
    candidate.validate_content(false, false).unwrap();
    let result = queue.enqueue(candidate).unwrap();
    assert!(queue.can_hide()); // not yet dispatched
    let (ticket, tray) = queue.start(&generation).unwrap();
    assert!(!queue.can_hide());
    // Another request hid the window while this one was waiting.
    let rejected = tray.validate_content(false, true);
    assert_eq!(queue.finish(&generation, ticket, rejected), Outcome::Next);
    assert!(queue.can_hide());
    assert_eq!(block_on(receive(result)).unwrap_err().kind(), InvalidInput);
    let committed = queue.enqueue(limited()).unwrap();
    let (ticket, _) = queue.start(&generation).unwrap();
    assert!(queue.recoverable && !queue.can_hide());
    generation.fetch_add(1, Ordering::Release);
    assert_eq!(queue.finish(&generation, ticket, Ok(())), Outcome::Next);
    assert!(!queue.recoverable);
    block_on(receive(committed)).unwrap();
}

#[test]
fn timeout_and_disconnect_release_waiters_and_ignore_late_acks() {
    for failure in [TimedOut, BrokenPipe] {
        let mut queue = Queue::new(true);
        let generation = owner();
        let first = queue.enqueue(Tray::new("first")).unwrap();
        let second = queue.enqueue(Tray::new("second")).unwrap();
        let (ticket, _) = queue.start(&generation).unwrap();
        let (sender, receipt) = async_channel::bounded(1);
        assert!(block_on(poll_once(response(receipt.clone(), pending()))).is_none());
        let error = if failure == BrokenPipe {
            sender.close();
            block_on(response(receipt, pending()))
        } else {
            // A stalled task can see both a late receipt and the deadline.
            sender.try_send(Ok(())).unwrap();
            block_on(response(receipt, ready(())))
        };
        assert_eq!(queue.finish(&generation, ticket, error), Outcome::Stop);
        assert_eq!(block_on(receive(first)).unwrap_err().kind(), failure);
        assert_eq!(block_on(receive(second)).unwrap_err().kind(), BrokenPipe);
        assert!(sender.try_send(Ok(())).is_err());
        assert!(!queue.busy() && !queue.can_hide());
    }
}

#[test]
fn stale_owner_or_request_is_ignored_but_generation_mismatch_seals_item() {
    let mut queue = Queue::new(true);
    let generation = owner();
    let result = queue.enqueue(limited()).unwrap();
    let (ticket, _) = queue.start(&generation).unwrap();
    for (owner, request) in [(owner(), ticket.request), (generation.clone(), 99)] {
        let stale = Ticket {
            owner,
            generation: 1,
            request,
        };
        assert_eq!(queue.finish(&generation, stale, Ok(())), Outcome::Stale);
        assert!(queue.busy() && queue.recoverable);
    }
    assert_eq!(queue.finish(&generation, ticket, Ok(())), Outcome::Stop);
    assert_eq!(block_on(receive(result)).unwrap_err().kind(), BrokenPipe);
    assert!(!queue.busy() && !queue.can_hide());
}
