//! Run one scenario per process. Count Rust heap requests, not Metal, RSS or
//! allocator capacity. This instrumented fixture must not be used to time draws.
use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, div, point, prelude::*, px, size};
use rui::{
    Callback, elements,
    native::{Root, Scope, View, init},
};
use rui_consumer_tests::ListBench;
use rui_kit::{DataGrid, Row, Rows};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Meter;
#[global_allocator]
static HEAP: Meter = Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);

fn record(ptr: *mut u8, size: usize, old: usize) -> *mut u8 {
    if !ptr.is_null() {
        CALLS.fetch_add(1, Relaxed);
        REQUESTED.fetch_add(size, Relaxed);
        LIVE.fetch_add(size.wrapping_sub(old), Relaxed);
    }
    ptr
}

// SAFETY: All pointers, layouts and sizes pass unchanged to System. The
// counters never allocate, call user code or panic, even during TLS teardown.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(unsafe { System.alloc(layout) }, layout.size(), 0)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(unsafe { System.alloc_zeroed(layout) }, layout.size(), 0)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(
            unsafe { System.realloc(ptr, layout, size) },
            size,
            layout.size(),
        )
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Clone, Copy)]
struct Mark(usize, usize, usize);
impl Mark {
    fn now() -> Self {
        Self(
            CALLS.load(Relaxed),
            REQUESTED.load(Relaxed),
            LIVE.load(Relaxed),
        )
    }
    fn delta(self) -> (usize, usize, i64) {
        let end = Self::now();
        (end.0 - self.0, end.1 - self.1, end.2 as i64 - self.2 as i64)
    }
}

#[derive(Clone)]
enum Case {
    Buttons(bool),
    List { rows: Rows, edit: Option<usize> },
    Grid(Rows, DataGrid::RowHeights),
    Editor(Rc<str>),
}
#[derive(Clone)]
struct Data {
    case: Case,
    roots: Rc<Cell<usize>>,
    buttons: Rc<Cell<usize>>,
    hit: Rc<Cell<(usize, usize)>>,
}

#[derive(Clone)]
struct Action {
    hit: Callback,
    count: Rc<Cell<usize>>,
}

fn action(scope: &mut Scope, p: Action) -> View {
    p.count.update(|n| n + 1);
    div()
        .id(scope.click_id(0))
        .size_full()
        .child("Action")
        .on_click(move |_, _, cx| p.hit.emit((), cx))
        .into_any_element()
}

fn cached(scope: &mut Scope, p: Action) -> View {
    scope.retained_button(
        24.,
        action,
        p,
        |a, b| Rc::ptr_eq(&a.count, &b.count),
        |p| &mut p.hit,
    )
}

fn plain(scope: &mut Scope, p: Action) -> View {
    div()
        .w_full()
        .h(px(24.))
        .flex_shrink_0()
        .child(action(scope, p))
        .into_any_element()
}

const BUTTONS: usize = 16;
fn render(scope: &mut Scope, data: Data) -> View {
    let revision = data.roots.get() + 1;
    data.roots.set(revision);
    match data.case {
        Case::Buttons(retained) => {
            let rows = (0..BUTTONS).map(|i| {
                let hit = data.hit.clone();
                let p = Action {
                    hit: Callback::new(move |()| hit.set((revision, i))),
                    count: data.buttons.clone(),
                };
                scope.child(i, if retained { cached } else { plain }, p)
            });
            div()
                .size_full()
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element()
        }
        Case::List { mut rows, edit } => {
            // Edit the first on-screen record from the same immutable base.
            // Only cell zero is displayed; both edit modes pay for replace.
            if let Some(index) = edit {
                let mut cells = ["Record".to_owned(), "Detail".to_owned()];
                cells[index] = revision.to_string();
                assert!(rows.replace(Row::new("0", cells)).unwrap());
            }
            ListBench::render(
                scope,
                ListBench::Props {
                    items: Rc::default(),
                    snapshot: Some(rows),
                    select: Callback::new(move |id: String| {
                        data.hit.set((revision, id.parse().unwrap()))
                    }),
                },
            )
        }
        Case::Grid(rows, heights) => DataGrid::render(
            scope,
            DataGrid::Props::builder()
                .rows(rows)
                .headers(vec!["Record".into()])
                .row_heights(heights)
                .height(325.)
                .value(Default::default())
                .on_change(Callback::new(
                    move |ids: std::collections::BTreeSet<String>| {
                        data.hit
                            .set((revision, ids.first().unwrap().parse().unwrap()));
                    },
                ))
                .finish_props(),
        ),
        Case::Editor(text) => elements::textarea(
            scope,
            elements::textarea::Props {
                value: text.to_string(),
                style: Default::default(),
                label: Some("Document".into()),
                placeholder: None,
                placeholder_color: None,
                disabled: None,
                readonly: None,
                on_input: Callback::new(|_| panic!("unexpected change")),
                on_submit: None,
            },
        ),
    }
}

// Exercise real stateful child instances, not virtual rows (which do not
// individually allocate State). Dispatch as one batch per step.
fn tasks() {
    use rui::{__private::bind, Task};
    use std::cell::RefCell;

    const COUNT: usize = 512;
    type Command = (&'static str, bool);
    type Handles = Rc<RefCell<Vec<Callback<Command>>>>;
    fn dispatch(_: &mut (), (name, start): Command) -> Task<()> {
        if start {
            Task::run::<_, ()>(name, std::future::pending::<()>(), |_, _| {
                panic!("pending worker completed")
            })
        } else {
            Task::cancel(name)
        }
    }
    fn item(scope: &mut Scope, handles: Handles) -> View {
        scope.with_state(
            handles,
            |_| (),
            |_, handles, _, owner| {
                handles.borrow_mut().push(bind(&owner, dispatch, ()));
                div().into_any_element()
            },
        )
    }
    fn group(scope: &mut Scope, handles: Handles) -> View {
        handles.borrow_mut().clear();
        div()
            .children((0..COUNT).map(|i| scope.child(i, item, handles.clone())))
            .into_any_element()
    }

    let mut app = TestAppContext::single();
    app.update(init);
    let handles: Handles = Rc::default();
    let baseline = Mark::now();
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(group, handles.clone(), w, cx));
    cx.run_until_parked();
    let idle = baseline.delta().2;
    let mut results = [("", 0, 0, 0); 6];
    for (sample, (label, command)) in results.iter_mut().zip([
        ("one", ("a", true)),
        ("replace", ("a", true)),
        ("two", ("b", true)),
        ("cancel-a", ("a", false)),
        ("cancel-b", ("b", false)),
        ("restart", ("a", true)),
    ]) {
        let mark = Mark::now();
        cx.update(|_, cx| {
            let handles = handles.borrow();
            assert_eq!(handles.len(), COUNT);
            for cb in handles.iter() {
                cb.emit(command, cx);
            }
        });
        let (calls, bytes, _) = mark.delta();
        cx.run_until_parked();
        *sample = (label, calls, bytes, baseline.delta().2);
    }
    drop(root);
    cx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    drop(handles);
    let closed = baseline.delta().2;
    app.quit();
    println!("mode=tasks count={COUNT} idle={idle} closed={closed}");
    for (label, calls, bytes, held) in results {
        println!("step={label} calls={calls} bytes={bytes} held={held}");
    }
}

fn main() {
    let name = std::env::args().nth(1).expect(
        "plain | cached | list | list-hidden | list-visible | grid | editor | editor-crlf | tasks",
    );
    let case = match name.as_str() {
        "tasks" => return tasks(),
        "plain" | "cached" => Case::Buttons(name == "cached"),
        "grid" => Case::Grid(
            Rows::new((0..100_000).map(|i| Row::new(i.to_string(), [format!("Record {i:06}")]))),
            DataGrid::RowHeights::new((0..100_000).map(|i| (i.to_string(), 32.5))),
        ),
        "list" => Case::List {
            rows: Rows::new(
                (0..100_000).map(|i| Row::new(i.to_string(), [format!("Record {i:06}")])),
            ),
            edit: None,
        },
        "list-hidden" | "list-visible" => Case::List {
            rows: Rows::new((0..100_000).map(|i| Row::new(i.to_string(), ["Record", "Detail"]))),
            edit: Some(usize::from(name == "list-hidden")),
        },
        "editor" => Case::Editor("中文🦀 sample text\n".repeat(512).into()),
        "editor-crlf" => Case::Editor("中文🦀 sample text\r\n".repeat(512).into()),
        _ => panic!("unknown case"),
    };
    let data = Data {
        case,
        roots: Rc::default(),
        buttons: Rc::default(),
        hit: Rc::default(),
    };
    let mut app = TestAppContext::single();
    app.update(init);
    let mut samples = Vec::with_capacity(100);
    // Two fractional-height rows per grid step, one fixed row for the list.
    let grid = name == "grid";
    let scrolling = grid || name == "list";
    let steps = if scrolling {
        let scrolls = std::env::args()
            .nth(2)
            .map_or(1000, |n| n.parse::<usize>().unwrap());
        assert!((100..=if grid { 45_000 } else { 90_000 }).contains(&scrolls));
        scrolls + 10
    } else {
        110
    };
    let baseline = Mark::now();
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(render, data.clone(), w, cx));
    cx.simulate_resize(size(px(400.), px(400.)));
    cx.run_until_parked();
    let mut last = 0;
    let mut base = (0, 0, 0);
    for i in 0..steps {
        if i == 10 {
            base = (data.roots.get(), data.buttons.get(), LIVE.load(Relaxed));
        }
        let mark = Mark::now();
        if scrolling {
            cx.simulate_event(ScrollEvent {
                position: point(px(80.), px(64.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(if grid { -65. } else { -32. }))),
                ..Default::default()
            });
        } else {
            cx.update(|_, cx| cx.notify(root.entity_id()));
        }
        cx.run_until_parked();
        if i >= steps - 100 {
            samples.push(mark.delta());
        }
        if i == 109 {
            last = LIVE.load(Relaxed);
        }
    }
    let held = baseline.delta().2;
    let drift = LIVE.load(Relaxed) as i64 - base.2 as i64;
    let roots = data.roots.get() - base.0;
    let children = data.buttons.get() - base.1;
    let tail = LIVE.load(Relaxed) as i64 - last as i64;
    assert_eq!(roots, steps - 10);
    assert_eq!(children, if name == "plain" { BUTTONS * 100 } else { 0 });
    samples.sort_unstable_by_key(|s| s.0);
    let calls = samples[49].0;
    samples.sort_unstable_by_key(|s| s.1);
    let bytes = samples[49].1;
    if !matches!(data.case, Case::Editor(_)) {
        // A click may itself cause a redraw. Verify it targets the current
        // row and does not call an old captured revision.
        let revision = data.roots.get();
        cx.simulate_click(
            point(px(80.), px(if grid { 44. } else { 12. })),
            Modifiers::none(),
        );
        cx.run_until_parked();
        let (rev, index) = data.hit.get();
        assert!(rev >= revision && rev <= data.roots.get());
        assert_eq!(
            index,
            if grid {
                2 * steps
            } else if scrolling {
                steps
            } else {
                0
            }
        );
    }
    drop(root);
    cx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    let closed = baseline.delta().2;
    app.quit();
    assert_eq!(Rc::strong_count(&data.hit), 1);
    println!(
        "mode={name} roots={roots} children={children} calls={calls} bytes={bytes} held={held} drift={drift} tail={tail} closed={closed}"
    );
}
