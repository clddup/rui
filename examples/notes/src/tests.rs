use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};
use std::path::Path;

fn session(path: &Path, run: impl FnOnce(&mut VisualTestContext)) {
    let file = storage::File::open(path.into()).unwrap();
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|window, cx| {
        let guard = rui::CloseGuard::default();
        guard.install(window, cx);
        Root::mount_with(Notes::render, Notes::Props { file, guard }, window, cx)
    });
    cx.simulate_resize(size(px(880.), px(560.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.simulate_close());
    run(cx);
}

fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}

fn enter(cx: &mut VisualTestContext, x: f32, y: f32, text: &str) {
    click(cx, x, y);
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn create(cx: &mut VisualTestContext, title: &str, body: &str) {
    click(cx, 270., 42.);
    assert!(!cx.simulate_close(), "new draft must guard close");
    enter(cx, 300., 145., title);
    enter(cx, 300., 220., body);
}

fn save(cx: &mut VisualTestContext) {
    click(cx, 338., 42.);
    assert!(cx.simulate_close(), "successful save must release guard");
}

#[test]
fn create_search_edit_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("中文 路径.json");
    session(&path, |cx| {
        create(cx, "First", "番茄");
        create(cx, "Second", "second value");
        save(cx);
    });
    let load = || storage::File::open(path.clone()).unwrap().saved;
    assert_eq!(load().snippets[1].title, "First");
    assert_eq!(load().snippets[1].body, "番茄");
    session(&path, |cx| {
        enter(cx, 50., 98., "fIrSt");
        assert!(cx.simulate_close(), "search is not an edit");
        click(cx, 45., 148.);
        enter(cx, 550., 220., " changed");
        assert!(!cx.simulate_close());
        save(cx);
    });
    let data = load();
    assert_eq!(data.snippets[0].body, "second value");
    assert_eq!(data.snippets[1].body, "番茄 changed");
}

#[test]
fn delete_can_be_discarded_or_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    session(&path, |cx| {
        create(cx, "One", "body");
        save(cx);
        click(cx, 800., 337.);
        assert!(!cx.simulate_close());
        click(cx, 400., 42.);
        assert!(cx.simulate_close());
        click(cx, 800., 337.);
        assert!(!cx.simulate_close());
        save(cx);
    });
    assert!(storage::File::open(path).unwrap().saved.snippets.is_empty());
}

#[test]
fn failed_save_keeps_edits_and_allows_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("retry.json");
    session(&path, |cx| {
        create(cx, "draft", "keep me");
        std::fs::write(&path, "different").unwrap();
        click(cx, 338., 42.);
        assert!(!cx.simulate_close());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "different");
        std::fs::remove_file(&path).unwrap();
        save(cx);
    });
    assert_eq!(
        storage::File::open(path).unwrap().saved.snippets[0].body,
        "keep me"
    );
}

#[test]
fn multiline_submit_reopen_and_return_to_legacy_format() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.json");
    session(&path, |cx| {
        create(cx, "Draft", "第一行");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(!path.exists(), "Enter must not save the note");
        cx.simulate_input("第二行\tend");
        cx.run_until_parked();
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        });
        cx.run_until_parked();
        assert!(cx.simulate_close());
    });
    let load = || storage::File::open(path.clone()).unwrap().saved;
    assert_eq!(load().snippets[0].body, "第一行\n第二行\tend");
    let json =
        || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(json()["version"], 2);
    session(&path, |cx| {
        click(cx, 305., 220.);
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        cx.simulate_input("one line");
        cx.run_until_parked();
        save(cx);
    });
    assert_eq!(load().snippets[0].body, "one line");
    assert!(json().get("version").is_none());
}
