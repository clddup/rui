#![cfg(test)]
mod transfers;
rui::components!();
thread_local! {
    static EDITS: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    static SAVES: RefCell<Vec<(u64, String)>> = const { RefCell::new(Vec::new()) };
    static CAPTURE: RefCell<Option<capture::Props>> = const { RefCell::new(None) };
}

// Test harness only. Keep real generated callbacks across renders so a late
// delivery can be driven independently of the platform's IME event ordering.
mod capture {
    use gpui::IntoElement;
    use rui::{
        Callback,
        native::{Scope, View},
    };

    pub struct Props {
        pub on_open: Callback<u64>,
        pub on_lock: Callback<bool>,
        pub on_input: Callback<String>,
        pub on_submit: Callback,
    }

    pub fn render(_: &mut Scope<'_>, props: Props) -> View {
        super::CAPTURE.set(Some(props));
        gpui::div().into_any_element()
    }
}

use gpui::{EntityInputHandler, Focusable, TestAppContext};
use gpui_base::input::InputState;
use rui::native::{Root, init};
use std::{cell::RefCell, rc::Rc};

type LastEditor = Rc<RefCell<Option<gpui::Entity<InputState>>>>;

#[test]
fn stale_edits_and_submits_are_rejected_even_before_the_next_render() {
    SAVES.take();
    CAPTURE.take();
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Session::render, w, cx));
    cx.run_until_parked();
    let first = CAPTURE.take().unwrap();
    cx.update(|_, cx| {
        first.on_open.emit(1, cx);
        first.on_submit.emit((), cx);
    });
    cx.run_until_parked();
    let second = CAPTURE.take().unwrap();
    cx.update(|_, cx| {
        first.on_input.emit("stale".into(), cx);
        second.on_submit.emit((), cx);
        second.on_open.emit(0, cx);
    });
    cx.run_until_parked();
    let reopened = CAPTURE.take().unwrap();
    cx.update(|_, cx| {
        reopened.on_input.emit("current".into(), cx);
        first.on_input.emit("wrong session".into(), cx);
        first.on_submit.emit((), cx);
        reopened.on_lock.emit(true, cx);
        reopened.on_input.emit("locked".into(), cx);
        reopened.on_submit.emit((), cx);
        reopened.on_lock.emit(false, cx);
        reopened.on_submit.emit((), cx);
    });
    assert_eq!(SAVES.take(), [(1, String::new()), (0, "current".into())]);
}

fn observe(app: &mut TestAppContext) -> (LastEditor, gpui::Subscription) {
    EDITS.take();
    app.update(init);
    let last = Rc::new(RefCell::new(None));
    let observer = last.clone();
    let watch = app.update(|cx| {
        cx.observe_new::<InputState>(move |_, _, cx| *observer.borrow_mut() = Some(cx.entity()))
    });
    (last, watch)
}

#[test]
fn rejected_edit_with_an_equal_projection() {
    let mut app = TestAppContext::single();
    let (last, _watch) = observe(&mut app);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Decline::render, w, cx));
    cx.run_until_parked();
    let input = last.borrow().clone().unwrap();
    cx.update(|w, cx| input.update(cx, |s, cx| s.replace_all("invalid", w, cx)));
    cx.run_until_parked();
    let shown = cx.update(|_, cx| input.read(cx).value().to_string());
    assert_eq!(EDITS.take(), [(1, "invalid".into())]);
    assert_eq!(shown, "");
}

#[derive(Debug, PartialEq)]
struct Outcome {
    replaced: bool,
    composing: bool,
    edits: Vec<(usize, String)>,
    displayed: String,
}

fn during_preedit(keyed: bool, change: impl Fn(&Retarget::Props)) -> Outcome {
    let result = run_preedit(keyed, false, &change);
    if keyed {
        assert_eq!(
            result,
            run_preedit(true, true, &change),
            "#key vs single #each"
        );
    }
    result
}

fn run_preedit(keyed: bool, single_row: bool, change: impl Fn(&Retarget::Props)) -> Outcome {
    let mut app = TestAppContext::single();
    let (last, _watch) = observe(&mut app);
    let props = Retarget::Props {
        target: rui::Store::new(1),
        keyed,
        single_row,
        ..Default::default()
    };
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(Retarget::render, props.clone(), w, cx));
    cx.run_until_parked();
    let old = last.borrow().clone().unwrap();
    cx.update(|w, cx| {
        old.read(cx).focus_handle(cx).focus(w, cx);
        old.update(cx, |s, cx| {
            s.replace_and_mark_text_in_range(None, "ni", None, w, cx)
        });
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| old.read(cx).is_composing()));
    assert!(EDITS.take().is_empty());
    change(&props);
    cx.run_until_parked();
    let now = last.borrow().clone().unwrap();
    let composing = cx.update(|_, cx| now.read(cx).is_composing());
    if composing {
        cx.update(|w, cx| now.update(cx, |s, cx| s.replace_text_in_range(None, "你", w, cx)));
    }
    cx.run_until_parked();
    let outcome = Outcome {
        replaced: now != old,
        composing,
        edits: EDITS.take(),
        displayed: cx.update(|_, cx| now.read(cx).value().to_string()),
    };
    println!("{outcome:?}");
    outcome
}

fn cancelled() -> Outcome {
    Outcome {
        replaced: true,
        composing: false,
        edits: vec![],
        displayed: String::new(),
    }
}

#[test]
fn stable_identity_preserves_composition_on_unrelated_refresh() {
    let out = during_preedit(true, |p| p.noise.set(1));
    assert_eq!(out.edits, [(1, "你".into())]);
    assert!(!out.replaced && out.composing);
}

#[test]
fn external_reset_wins_after_composition() {
    let out = during_preedit(true, |p| p.content.set("newer".into()));
    assert!(out.edits.is_empty());
    assert_eq!(out.displayed, "newer");
}

#[test]
fn new_record_starts_another_editor_even_when_values_are_equal() {
    assert_eq!(during_preedit(true, |p| p.target.set(2)), cancelled());
}

#[test]
fn reusing_an_id_with_a_fresh_session_starts_another_editor() {
    assert_eq!(during_preedit(true, |p| p.session.set(1)), cancelled());
}

#[test]
fn switching_back_with_an_explicit_new_session_cancels_preedit() {
    assert_eq!(
        during_preedit(true, |p| {
            p.target.set(2);
            p.target.set(1);
            p.session.set(1);
        }),
        cancelled()
    );
}

// These characterize unsafe application assumptions. They are observations of
// this revision, not promises that future releases should preserve the hazards.
#[test]
fn observed_unkeyed_editor_routes_old_composition_to_the_new_record() {
    let out = during_preedit(false, |p| p.target.set(2));
    assert!(!out.replaced && out.composing);
    assert_eq!(out.edits, [(2, "你".into())]);
}

#[test]
fn observed_intermediate_target_can_be_coalesced() {
    let out = during_preedit(true, |p| {
        p.target.set(2);
        p.target.set(1);
    });
    assert!(!out.replaced && out.composing);
    assert_eq!(out.edits, [(1, "你".into())]);
}

#[test]
fn observed_stale_snapshot_overwrites_an_independent_edit() {
    let settings = rui::Store::new((false, 1000));
    let a = settings.snapshot();
    let b = settings.snapshot();
    settings.set((true, a.1));
    settings.set((b.0, 250));
    assert_eq!(*settings.snapshot(), (false, 250));
}
