use super::*;
use gpui::TestAppContext;
use std::{rc::Rc, sync::Arc};

type Model = Vec<u8>;

struct Probe {
    reply: async_channel::Sender<u8>,
    worker: std::sync::Weak<()>,
    apply: std::rc::Weak<()>,
}

impl Probe {
    fn pending(name: &'static str) -> (Self, Task<Model>) {
        let (reply, rx) = async_channel::bounded(1);
        let worker = Arc::new(());
        let apply = Rc::new(());
        let probe = Self {
            reply,
            worker: Arc::downgrade(&worker),
            apply: Rc::downgrade(&apply),
        };
        let task = Task::run(
            name,
            async move {
                let value = rx.recv().await.unwrap();
                drop(worker);
                value
            },
            move |state: &mut Model, value| {
                drop(apply);
                state.push(value);
            },
        );
        (probe, task)
    }

    fn check(&self, running: bool) {
        assert_eq!(self.worker.upgrade().is_some(), running);
        assert_eq!(self.apply.upgrade().is_some(), running);
        assert_eq!(self.reply.is_closed(), !running);
    }
}

#[test]
fn replacing_one_name_preserves_others_and_releases_both_captures() {
    let mut app = TestAppContext::single();
    let owner = app.new(|_| Instance::new(Model::new(), None));
    let start = |app: &mut TestAppContext, task: Task<Model>| {
        owner.update(app, |s, cx| task.start(s, cx));
        app.run_until_parked();
    };
    let (old, task) = Probe::pending("a");
    start(&mut app, task);
    let (other, task) = Probe::pending("b");
    start(&mut app, task);
    old.check(true);
    let (new, task) = Probe::pending("a");
    start(&mut app, task);
    old.check(false);
    other.check(true);
    new.check(true);
    owner.update(&mut app, |s, _| {
        assert!(!s.workers.remove("a", Some(1)));
    });
    start(&mut app, Task::cancel("unknown"));
    new.reply.try_send(42).unwrap();
    app.run_until_parked();
    new.check(false);
    other.check(true);
    start(&mut app, Task::cancel("b"));
    other.check(false);
    owner.update(&mut app, |s, _| {
        assert_eq!(s.state, [42]);
        assert!(s.workers.slots.is_none());
    });
}

#[test]
fn distinct_names_can_complete_out_of_order_and_cancel_by_value() {
    static FIRST: &str = "slot";
    static SECOND: &str = "slot-other";
    let mut app = TestAppContext::single();
    let owner = app.new(|_| Instance::new(Model::new(), None));
    let (a, first) = Probe::pending(FIRST);
    let (b, middle) = Probe::pending(SECOND);
    let (c, last) = Probe::pending("third");
    owner.update(&mut app, |s, cx| {
        first.start(s, cx);
        middle.start(s, cx);
        last.start(s, cx);
        Task::cancel(&SECOND[..4]).start(s, cx);
    });
    app.run_until_parked();
    a.check(false);
    b.check(true);
    c.reply.try_send(3).unwrap();
    app.run_until_parked();
    b.reply.try_send(2).unwrap();
    app.run_until_parked();
    b.check(false);
    c.check(false);
    owner.update(&mut app, |s, _| {
        assert_eq!(s.state, [3, 2]);
        assert!(s.workers.slots.is_none());
    });
}

#[test]
fn completion_can_restart_the_same_slot_and_old_ids_cannot_cancel_it() {
    let mut app = TestAppContext::single();
    let owner = app.new(|_| Instance::new(Model::new(), None));
    let (next, task) = Probe::pending("load");
    owner.update(&mut app, |s, cx| {
        Task::run("load", async { 1 }, move |state: &mut Model, value| {
            state.push(value);
            task
        })
        .start(s, cx);
    });
    app.run_until_parked();
    owner.update(&mut app, |s, cx| {
        assert_eq!(s.state, [1]);
        assert!(!s.workers.remove("load", Some(1)));
        Task::cancel("other").start(s, cx);
    });
    app.run_until_parked();
    next.check(true);
    owner.update(&mut app, |s, cx| Task::cancel("load").start(s, cx));
    app.run_until_parked();
    next.check(false);
    owner.update(&mut app, |s, _| assert!(s.workers.slots.is_none()));
}

#[test]
fn replacement_and_unmount_drop_pending_work_without_completing() {
    let mut app = TestAppContext::single();
    let owner = app.new(|_| Instance::new(Model::new(), None));
    let (old, task) = Probe::pending("a");
    owner.update(&mut app, |s, cx| task.start(s, cx));
    app.run_until_parked();
    old.check(true);
    let (a, task) = Probe::pending("a");
    owner.update(&mut app, |s, cx| task.start(s, cx));
    app.run_until_parked();
    old.check(false);
    let (b, task) = Probe::pending("b");
    owner.update(&mut app, |s, cx| task.start(s, cx));
    app.run_until_parked();
    a.check(true);
    b.check(true);
    drop(owner);
    app.update(|_| {});
    app.run_until_parked();
    a.check(false);
    b.check(false);
}
