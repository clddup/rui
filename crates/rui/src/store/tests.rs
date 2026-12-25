use super::*;
use crate::{Update, task::Instance};
use gpui::{AppContext, TestAppContext};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

#[test]
#[ignore = "release-only Store publication benchmark, no window or consumer polling"]
fn publication_cost() {
    use std::{hint::black_box, time::Instant};
    assert!(!black_box(cfg!(debug_assertions)), "use --release");
    const COUNT: usize = 100_000;
    for (case, roots) in [
        ("alone", 0),
        ("pending", 1),
        ("hidden", 1),
        ("shared", 1),
        ("four", 4),
        ("writers", 1),
    ] {
        let store = Store::new(0usize);
        let reads: Vec<_> = (0..roots)
            .map(|_| capture(&None, || store.select(|v| *v)).1)
            .collect();
        if case == "hidden" {
            reads[0]
                .signal
                .as_ref()
                .unwrap()
                .visible
                .store(false, Ordering::Release);
        }
        let mut times = Vec::new();
        for pass in 0..=10 {
            let start = Instant::now();
            match case {
                "writers" => std::thread::scope(|scope| {
                    for _ in 0..4 {
                        scope.spawn(|| {
                            for n in 1..=COUNT / 4 {
                                store.set(n);
                            }
                        });
                    }
                }),
                "shared" => {
                    for n in 1..=COUNT {
                        let previous = store.snapshot();
                        store.set(n);
                        black_box(previous);
                    }
                }
                _ => {
                    for n in 1..=COUNT {
                        store.set(n);
                    }
                }
            }
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(
                *store.snapshot(),
                if case == "writers" { COUNT / 4 } else { COUNT }
            );
            for root in &reads {
                assert_eq!(
                    root.signal.as_ref().unwrap().rx.len(),
                    usize::from(case != "hidden")
                );
            }
            if pass > 0 {
                times.push(elapsed);
            }
        }
        times.sort_unstable();
        println!(
            "publish={case} count={COUNT} median_ns={}",
            (times[4] + times[5]) / 2
        );
    }
}

#[test]
fn publication_preserves_external_owners_and_weak_snapshot_identity() {
    let store = Store::new(1);
    let old = store.snapshot();
    store.set(2);
    let second = store.snapshot();
    assert_eq!(*old, 1);
    assert!(!Arc::ptr_eq(&old, &second));
    let weak = Arc::downgrade(&second);
    drop(second);
    store.set(3);
    assert!(weak.upgrade().is_none());
    assert_eq!(*store.snapshot(), 3);
}

#[test]
fn unobserved_burst_reuses_slots_but_never_reuses_a_pinned_revision() {
    let store = Store::new(0);
    let (_, mut reads) = capture(&None, || store.select(|v| *v));
    let addresses = || {
        let model = store.0.lock().unwrap();
        (Arc::as_ptr(&model.value), Arc::as_ptr(&model.revision))
    };
    let initial = addresses();
    store.set(1);
    let current = addresses();
    assert_eq!(initial.0, current.0);
    assert_ne!(initial.1, current.1);
    for n in 2..=100 {
        store.set(n);
        assert_eq!(current, addresses());
    }
    assert!(reads.changed());
    assert_eq!(reads.signal.unwrap().rx.len(), 1);
}

#[test]
fn concurrent_writers_publish_complete_snapshots_to_every_root() {
    fn exercise<const N: usize>() {
        let store = Store::new([0u64; N]);
        let mut readers: Vec<_> = (0..4)
            .map(|_| capture(&None, || store.select(|v| v[0])).1)
            .collect();
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for id in 1..=4 {
                let store = &store;
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    for i in 1..=500 {
                        let previous = store.snapshot();
                        let first = previous[0];
                        store.set([10 * i + id; N]);
                        assert!(previous.iter().all(|x| *x == first));
                    }
                });
            }
        });
        let last = store.snapshot();
        assert!((5001..=5004).contains(&last[0]));
        assert!(last.iter().all(|x| *x == last[0]));
        for reads in &mut readers {
            assert_eq!(reads.signal.as_ref().unwrap().rx.len(), 1);
            assert!(reads.changed());
        }
    }
    exercise::<2>();
    exercise::<256>();
}

#[test]
fn displaced_value_can_reenter_after_publication() {
    struct Value(Option<Box<dyn FnOnce()>>);
    impl Drop for Value {
        fn drop(&mut self) {
            if let Some(run) = self.0.take() {
                run();
            }
        }
    }
    for retain in [false, true] {
        let store = Store::new(Value(None));
        let writer = store.clone();
        let fired = Rc::new(Cell::new(false));
        let flag = fired.clone();
        store.set(Value(Some(Box::new(move || {
            assert!(writer.0.try_lock().is_ok());
            writer.set(Value(None));
            flag.set(true);
        }))));
        let held = retain.then(|| store.snapshot());
        store.set(Value(None));
        assert_eq!(fired.get(), !retain);
        drop(held);
        assert!(fired.get());
    }
}

#[test]
fn promotion_preserves_first_pin_and_all_subscriptions() {
    let left = Store::new((1, 2));
    let right = Store::new(String::from("right"));
    let third = Store::new(true);
    let (_, mut reads) = capture(&None, || {
        assert_eq!(left.select(|p| p.0), 1);
        left.set((1, 9));
        assert_eq!(right.select(String::len), 5);
        assert!(third.select(|b| *b));
        assert_eq!(left.select(|p| p.1), 2);
    });
    assert!(matches!(&reads.sources, ReadMap::Many(m) if m.len() == 3));
    assert_eq!(left.0.lock().unwrap().listeners.len(), 1);
    assert!(reads.changed());
    left.set((1, 2));
    assert!(!reads.changed());
    right.set(String::from("changed"));
    assert!(reads.changed());
    drop(reads);
    assert!(left.0.lock().unwrap().listeners.is_empty());
    assert!(right.0.lock().unwrap().listeners.is_empty());
    assert!(third.0.lock().unwrap().listeners.is_empty());
}

#[test]
fn one_snapshot_per_frame_even_when_a_worker_publishes_during_render() {
    let store = Store::new((10, 20));
    let (_, mut reads) = capture(&None, || {
        assert_eq!(store.select(|v| v.0), 10);
        let writer = store.clone();
        std::thread::spawn(move || {
            for n in 0..10000 {
                writer.set((10, n));
            }
        })
        .join()
        .unwrap();
        assert_eq!(store.select(|v| v.1), 20);
    });
    assert_eq!(store.0.lock().unwrap().listeners.len(), 1);
    assert_eq!(reads.signal.as_ref().unwrap().rx.len(), 1);
    assert!(reads.changed());
    assert_eq!(store.select(|v| v.1), 9999);
    drop(reads);
    assert!(store.0.lock().unwrap().listeners.is_empty());
}

#[test]
fn nested_roots_do_not_leak_dependencies_across_panic_or_branch_change() {
    let left = Store::new(1);
    let right = Store::new(2);
    let (_, mut reads) = capture(&None, || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            capture(&None, || {
                right.select(|n| *n);
                panic!("unwind nested render");
            })
        }));
        assert!(result.is_err());
        left.select(|n| *n);
    });
    assert!(right.0.lock().unwrap().listeners.is_empty());
    assert!(matches!(reads.sources, ReadMap::One(..)));
    right.set(7);
    assert!(reads.signal.as_ref().unwrap().rx.is_empty());
    left.set(9);
    assert!(reads.changed());
}

#[test]
fn windows_unsubscribe_independently_and_reconcile_an_interrupted_frame() {
    use crate::native::{Root, Scope, View, init};
    use gpui::{IntoElement, WindowVisibility};
    #[derive(Clone, Default)]
    struct Props {
        data: Store<u32>,
        last: Rc<Cell<u32>>,
    }
    fn view(_: &mut Scope, props: Props) -> View {
        props.last.set(props.data.select(|n| *n));
        gpui::div().into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let a = Props::default();
    let b = Props {
        data: a.data.clone(),
        ..Default::default()
    };
    let (_, first) = app.add_window_view(|w, cx| Root::mount_with(view, a.clone(), w, cx));
    let mut first = first.clone();
    let (_, second) = app.add_window_view(|w, cx| Root::mount_with(view, b.clone(), w, cx));
    let mut second = second.clone();
    let listeners = || a.data.0.lock().unwrap().listeners.len();
    app.run_until_parked();
    assert_eq!(listeners(), 2);
    a.data.set(1);
    first.simulate_visibility_change(WindowVisibility::Hidden);
    app.run_until_parked();
    let hidden_value = a.last.get();
    a.data.set(2);
    app.run_until_parked();
    assert_eq!(a.last.get(), hidden_value);
    assert_eq!(b.last.get(), 2);
    first.simulate_visibility_change(WindowVisibility::Visible);
    app.run_until_parked();
    assert_eq!(a.last.get(), 2);
    first.update(|w, _| w.remove_window());
    app.run_until_parked();
    assert_eq!(listeners(), 1);
    b.data.set(3);
    app.run_until_parked();
    assert_eq!((a.last.get(), b.last.get()), (2, 3));
    second.update(|w, _| w.remove_window());
    app.run_until_parked();
    assert_eq!(listeners(), 0);
}

#[test]
fn ordinary_and_explicit_handler_outcomes_are_distinct() {
    let app = TestAppContext::single();
    let calls = Rc::new(Cell::new(0));
    let instance = app.update(|cx| {
        let instance = cx.new(|_| Instance::new(0usize, None));
        let seen = calls.clone();
        cx.observe(&instance, move |_, _| seen.update(|n| n + 1))
            .detach();
        instance
    });
    app.update(|cx| instance.update(cx, |i, cx| i.dispatch(cx, |_| Update::Unchanged)));
    assert_eq!(calls.get(), 0);
    app.update(|cx| instance.update(cx, |i, cx| i.dispatch(cx, |_| ())));
    assert_eq!(calls.get(), 1);
    app.update(|cx| {
        instance.update(cx, |i, cx| {
            i.dispatch(cx, |n| {
                *n += 1;
                Update::Changed
            })
        })
    });
    assert_eq!(calls.get(), 2);
}

use crate::native::{Root, Scope, View, init};
use gpui::IntoElement;

#[test]
fn default_roots_initialize_once_per_mount_and_share_only_explicit_sources() {
    thread_local! {
        static CREATED:Cell<usize>=const { Cell::new(0) };
        static OBS:RefCell<Vec<(Store<u32>,u32)>>=const { RefCell::new(Vec::new()) };
    }
    #[derive(Clone)]
    struct Input(Store<u32>);
    impl Default for Input {
        fn default() -> Self {
            CREATED.with(|n| n.update(|n| n + 1));
            Self(Store::default())
        }
    }
    fn view(_: &mut Scope, input: Input) -> View {
        let v = input.0.select(|n| *n);
        OBS.with_borrow_mut(|obs| obs.push((input.0, v)));
        gpui::div().into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    drop(Root::new(view));
    assert_eq!(CREATED.get(), 0);
    let mut previous = None;
    for i in 1..=2 {
        let (_, cx) = app.add_window_view(|w, cx| Root::mount(view, w, cx));
        cx.run_until_parked();
        let source = OBS.with_borrow(|obs| obs.last().unwrap().0.clone());
        assert!(previous.as_ref() != Some(&source));
        for n in [1, 2] {
            source.set(n);
            cx.run_until_parked();
            OBS.with_borrow(|obs| assert!(obs.last() == Some(&(source.clone(), n))));
        }
        assert_eq!(CREATED.get(), i);
        cx.update(|w, _| w.remove_window());
        app.run_until_parked();
        assert!(source.0.lock().unwrap().listeners.is_empty());
        previous = Some(source);
    }
}

#[test]
fn deferred_views_share_the_parent_read_even_when_a_worker_publishes_before_registration() {
    thread_local! { static PAIRS:RefCell<Vec<(usize,usize)>>=const{ RefCell::new(Vec::new()) }; }
    type Input = (Store<usize>, usize, bool);
    fn child(_: &mut Scope, (source, parent, _): Input) -> View {
        let n = source.select(|v| *v);
        PAIRS.with_borrow_mut(|v| v.push((parent, n)));
        gpui::div().into_any_element()
    }
    fn parent(scope: &mut Scope, (source, _, retained): Input) -> View {
        let n = source.select(|v| *v);
        if n == 0 {
            let s = source.clone();
            std::thread::spawn(move || s.set(1)).join().unwrap();
        }
        assert_eq!(source.select(|v| *v), n);
        if retained {
            scope.retained_component(160., child, (source, n, true))
        } else {
            child(scope, (source, n, false))
        }
    }
    for retained in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let (_, cx) = app.add_window_view(|w, cx| {
            Root::mount_with(parent, (Store::default(), 0, retained), w, cx)
        });
        cx.run_until_parked();
        let mut pairs = PAIRS.take();
        pairs.dedup();
        assert_eq!(pairs, [(0, 0), (1, 1)]);
    }
}

#[test]
fn equal_sources_stay_valid_across_other_wakes_and_parent_redraws() {
    type Input = [Store<(u32, u32)>; 2];
    thread_local! {
        static CHECKS: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
        static BUILDS: Cell<usize> = const { Cell::new(0) };
        static LAST: Cell<[u32; 2]> = const { Cell::new([0; 2]) };
    }
    fn leaf(_: &mut Scope, input: Input) -> View {
        BUILDS.with(|n| n.update(|n| n + 1));
        LAST.set([0, 1].map(|i| {
            input[i].select(move |value| {
                CHECKS.with(|counts| {
                    counts.update(|mut counts| {
                        counts[i] += 1;
                        counts
                    })
                });
                value.0
            })
        }));
        gpui::div().into_any_element()
    }
    fn parent(scope: &mut Scope, input: Input) -> View {
        scope.retained_component(64., leaf, input)
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let input = Input::default();
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(parent, input.clone(), w, cx));
    cx.run_until_parked();
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    CHECKS.set([0; 2]);
    BUILDS.set(0);
    input[0].set((0, 1));
    cx.run_until_parked();
    for n in 1..=8 {
        input[1].set((0, n));
        cx.run_until_parked();
    }
    assert_eq!(CHECKS.get(), [1, 8]);
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    assert_eq!(BUILDS.get(), 0);
    input[0].set((7, 1));
    cx.run_until_parked();
    assert_eq!(LAST.get(), [7, 0]);
}

#[test]
fn failed_or_partial_checks_never_validate_a_revision() {
    let store = Store::new((0, 0));
    let fail = Rc::new(Cell::new(false));
    let (_, mut reads) = capture(&None, || {
        store.select(|v| v.0);
        let fail = fail.clone();
        store.select(move |v| {
            assert!(!fail.take(), "selector panic");
            v.1
        });
    });
    let source = reads.sources.get_mut(&store.key()).unwrap();
    store.set((0, 1));
    fail.set(true);
    assert!(catch_unwind(AssertUnwindSafe(|| source.changed())).is_err());
    assert!(source.changed());
    assert!(source.changed());
    assert!(!source.current(&BuildEpoch::default()));
}

#[test]
fn publish_during_equal_check_validates_only_the_checked_snapshot() {
    let store = Store::new((0, false));
    let (_, mut reads) = capture(&None, || {
        let writer = store.clone();
        store.select(move |v| {
            if v.1 {
                let writer = writer.clone();
                std::thread::spawn(move || writer.set((1, false)))
                    .join()
                    .unwrap();
            }
            v.0
        });
    });
    let source = reads.sources.get_mut(&store.key()).unwrap();
    let epoch = BuildEpoch::default();
    let rx = &reads.signal.as_ref().unwrap().rx;
    store.set((0, true));
    rx.try_recv().unwrap();
    assert!(!source.current(&epoch));
    assert!(!source.changed());
    assert!(source.current(&epoch));
    rx.try_recv().unwrap();
    assert!(!source.current(&BuildEpoch::default()));
    assert!(source.changed());
}

#[test]
fn equal_projection_releases_old_snapshot_without_redraw() {
    type Input = (Store<Vec<u8>>, Rc<Cell<usize>>);
    fn view(_: &mut Scope, (source, calls): Input) -> View {
        calls.update(|n| n + 1);
        assert_eq!(source.select(|v| v[0]), 7);
        gpui::div().into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let source = Store::new(vec![7; 16 * 1024 * 1024]);
    let old = Arc::downgrade(&source.snapshot());
    let calls = Rc::new(Cell::new(0));
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(view, (source.clone(), calls.clone()), w, cx));
    cx.run_until_parked();
    let before = calls.get();
    source.set(vec![7]);
    cx.run_until_parked();
    assert_eq!(calls.get(), before);
    assert!(old.upgrade().is_none());
}

#[test]
fn factory_recreates_non_clone_input_but_not_the_source() {
    struct Input(Store<u32>, Rc<Cell<u32>>);
    fn render(_: &mut Scope, Input(source, last): Input) -> View {
        last.set(source.select(|v| *v));
        gpui::div().into_any_element()
    }
    let source = Store::new(1);
    let last = Rc::new(Cell::new(0));
    let (render, factory) = crate::native::root_factory(render, {
        let source = source.clone();
        let last = last.clone();
        move || Input(source.clone(), last.clone())
    });
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(render, factory, w, cx));
    cx.run_until_parked();
    assert_eq!(last.get(), 1);
    source.set(2);
    cx.run_until_parked();
    assert_eq!(last.get(), 2);
}

#[test]
fn late_subscription_is_reconciled_even_when_the_parent_selection_is_unchanged() {
    type Input = Store<Vec<u32>>;
    thread_local! { static LAST: RefCell<Vec<u32>>=const{ RefCell::new(Vec::new()) }; }
    fn child(_: &mut Scope, source: Input) -> View {
        let value = source.select(|v| v[0]);
        LAST.with_borrow_mut(|values| values.push(value));
        gpui::div().into_any_element()
    }
    fn parent(scope: &mut Scope, source: Input) -> View {
        source.select(|v| v.len());
        if source.snapshot()[0] == 0 {
            source.set(vec![7]);
        }
        scope.retained_component(160., child, source)
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(parent, Store::new(vec![0]), w, cx));
    cx.run_until_parked();
    let mut values = LAST.take();
    values.dedup();
    assert_eq!(values, [0, 7]);
}

#[test]
fn cached_siblings_pin_before_replay_even_under_another_boundary() {
    use gpui::ParentElement;
    thread_local! { static LAST: Cell<[usize;2]>=const{Cell::new([0;2])}; }
    type Input = (Store<Vec<usize>>, usize);
    fn leaf(_: &mut Scope, (source, index): Input) -> View {
        let value = source.select(|v| v[v.len() - 1]);
        LAST.with(|n| {
            n.update(|mut values| {
                values[index] = value;
                values
            })
        });
        gpui::div().into_any_element()
    }
    fn nested(scope: &mut Scope, input: Input) -> View {
        scope.child(
            3,
            |scope, input| scope.retained_component(64., leaf, input),
            input,
        )
    }
    fn parent(scope: &mut Scope, source: Store<Vec<usize>>) -> View {
        let a = scope.child(
            1,
            |s, p| s.retained_component(80., nested, p),
            (source.clone(), 0),
        );
        if source.snapshot()[0] == 3 {
            source.set(vec![4]);
        }
        let b = scope.child(2, |s, p| s.retained_component(64., leaf, p), (source, 1));
        gpui::div().child(a).child(b).into_any_element()
    }
    let source = Store::new(vec![1, 2]);
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(parent, source.clone(), w, cx));
    cx.run_until_parked();
    assert_eq!(LAST.get(), [2, 2]);
    let old = Arc::downgrade(&source.snapshot());
    cx.update(|w, cx| {
        for i in 5..105 {
            source.set(vec![i]);
            w.draw(cx).clear(cx);
            assert_eq!(LAST.get(), [i, i]);
        }
        source.set(vec![3]);
        w.draw(cx).clear(cx);
        assert_eq!(LAST.get(), [4, 4]);
    });
    cx.run_until_parked();
    assert!(old.upgrade().is_none());
    assert_eq!(source.0.lock().unwrap().listeners.len(), 2);
}

#[test]
fn comparable_context_replays_but_never_skips_shadow_changes_or_removal() {
    use crate::{context, provide, provide_eq};
    thread_local! {static BUILDS:Cell<usize>=const{Cell::new(0)}; static VALUE:Cell<Option<u32>>=const{Cell::new(None)};}
    fn view(s: &mut Scope, mode: Rc<Cell<u8>>) -> View {
        let mut child = || {
            s.retained_component(
                160.,
                |_, ()| {
                    BUILDS.with(|n| n.update(|n| n + 1));
                    VALUE.set(context::<u32>().as_deref().copied());
                    gpui::div().into_any_element()
                },
                (),
            )
        };
        match mode.get() {
            0 => provide_eq(7u32, child),
            1 => provide_eq(9u32, child),
            2 => provide_eq(9u32, || provide_eq(12u32, child)),
            3 => provide(12u32, child),
            _ => child(),
        }
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let mode = Rc::new(Cell::new(0));
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, mode.clone(), w, cx));
    cx.run_until_parked();
    for (m, expected) in [
        (0, Some(7)),
        (1, Some(9)),
        (2, Some(12)),
        (3, Some(12)),
        (4, None),
    ] {
        mode.set(m);
        for _ in 0..2 {
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        }
        BUILDS.set(0);
        for _ in 0..12 {
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            assert_eq!(VALUE.get(), expected);
        }
        assert_eq!(BUILDS.get(), if m == 3 { 12 } else { 0 });
    }
}

#[test]
fn replay_check_pins_siblings_before_an_interleaved_write() {
    use gpui::ParentElement;
    thread_local! { static LAST: Cell<[usize;2]>=const{Cell::new([0;2])}; }
    type Input = (Store<usize>, usize);
    fn leaf(_: &mut Scope, (source, index): Input) -> View {
        let value = source.select(|v| *v);
        LAST.with(|n| {
            n.update(|mut values| {
                values[index] = value;
                values
            })
        });
        gpui::div().into_any_element()
    }
    fn parent(scope: &mut Scope, (source, write): (Store<usize>, Rc<Cell<bool>>)) -> View {
        let a = scope.child(
            1,
            |s, p| s.retained_component(64., leaf, p),
            (source.clone(), 0),
        );
        let force = write.take();
        if force {
            let worker = source.clone();
            std::thread::spawn(move || worker.set(2)).join().unwrap();
        }
        // The second child changes height as well, forcing an actual read.
        let b = scope.child(
            2,
            |s, (p, force)| s.retained_component(if force { 65. } else { 64. }, leaf, p),
            ((source.clone(), 1), force),
        );
        let repeated = source.select(|v| *v);
        assert_eq!(source.select(|v| *v), repeated);
        gpui::div().child(a).child(b).into_any_element()
    }
    let source = Store::new(1);
    let write = Rc::new(Cell::new(false));
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app
        .add_window_view(|w, cx| Root::mount_with(parent, (source.clone(), write.clone()), w, cx));
    cx.run_until_parked();
    cx.update(|w, cx| {
        write.set(true);
        w.draw(cx).clear(cx);
        assert_eq!(LAST.get(), [1, 1]);
    });
    cx.run_until_parked();
    assert_eq!(LAST.get(), [2, 2]);
}

#[test]
fn switching_a_retained_consumer_adds_and_removes_its_listener() {
    type Input = (Store<usize>, bool);
    fn leaf(_: &mut Scope, (store, enabled): Input) -> View {
        if enabled {
            store.select(|v| *v);
        }
        gpui::div().into_any_element()
    }
    fn parent(s: &mut Scope, (source, active): (Store<usize>, Rc<Cell<bool>>)) -> View {
        s.retained_component(64., leaf, (source, active.get()))
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let store = Store::new(3);
    let active = Rc::new(Cell::new(false));
    let (root, cx) = app
        .add_window_view(|w, cx| Root::mount_with(parent, (store.clone(), active.clone()), w, cx));
    for enabled in [false, true, false, true, false] {
        active.set(enabled);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(
            store.0.lock().unwrap().listeners.len(),
            usize::from(enabled)
        );
    }
}
