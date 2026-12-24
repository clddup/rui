use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};
use std::path::Path;

thread_local! {
    pub(crate) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static SEARCH_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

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

fn open_dialog(cx: &mut VisualTestContext) {
    click(cx, 450., 42.);
    assert!(cx.did_prompt_for_paths());
    assert!(!cx.simulate_close(), "open picker must guard close");
}

fn save_as_dialog(cx: &mut VisualTestContext) {
    click(cx, 500., 42.);
    assert!(cx.did_prompt_for_new_path());
    assert!(!cx.simulate_close(), "save picker must guard close");
}

#[test]
fn open_cancel_and_failures_keep_selection_and_original_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.json");
    let missing = dir.path().join("missing.json");
    let corrupt = dir.path().join("corrupt.json");
    std::fs::write(&corrupt, "{").unwrap();
    session(&path, |cx| {
        create(cx, "first", "one");
        create(cx, "second", "two");
        click(cx, 450., 42.);
        assert!(!cx.did_prompt_for_paths(), "dirty drafts cannot open files");
        save(cx);
        open_dialog(cx);
        click(cx, 45., 190.);
        click(cx, 270., 42.);
        click(cx, 800., 337.);
        click(cx, 500., 42.);
        assert!(!cx.did_prompt_for_new_path());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert!(cx.simulate_close());
        for paths in [vec![], vec![missing.clone()], vec![corrupt.clone()]] {
            open_dialog(cx);
            cx.simulate_path_prompt_response(|_| Some(paths));
            cx.run_until_parked();
            assert!(cx.simulate_close());
        }
        enter(cx, 550., 220., " changed");
        save(cx);
    });
    let saved = storage::File::open_existing(path).unwrap().saved;
    assert_eq!(saved.snippets.len(), 2);
    assert_eq!(saved.snippets[0].body, "two changed");
    assert_eq!(saved.snippets[1].body, "one");
    assert!(!missing.exists());
    assert_eq!(std::fs::read_to_string(corrupt).unwrap(), "{");
}

#[test]
fn open_replaces_document_and_resets_filter_at_minimum_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("before.json");
    let other = dir.path().join("打开 另一个片段库.json");
    std::fs::write(
        &other,
        r#"{"snippets":[{"title":"A","body":"a"},{"title":"B","body":"b"}]}"#,
    )
    .unwrap();
    session(&path, |cx| {
        cx.simulate_resize(size(px(740.), px(440.)));
        cx.run_until_parked();
        create(cx, "before", "old");
        save(cx);
        enter(cx, 50., 98., "before");
        open_dialog(cx);
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.multiple && !options.directories);
            Some(vec![other.clone()])
        });
        cx.run_until_parked();
        assert!(cx.simulate_close());
        assert_eq!(
            cx.window_title().unwrap(),
            format!("{} — 片段库", other.display())
        );
        enter(cx, 550., 220., "1");
        click(cx, 45., 190.);
        enter(cx, 550., 220., "2");
        create(cx, "C", "c");
        save(cx);
        save_as_dialog(cx);
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(cx.simulate_close());
    });
    assert_eq!(
        storage::File::open_existing(path).unwrap().saved.snippets[0].body,
        "old"
    );
    let saved = storage::File::open_existing(other).unwrap().saved;
    assert_eq!(saved.snippets.len(), 3);
    assert_eq!(saved.snippets[0].body, "c");
    assert_eq!(saved.snippets[1].body, "a1");
    assert_eq!(saved.snippets[2].body, "b2");
}

#[test]
fn save_as_keeps_edits_on_cancel_or_conflict_and_switches_only_on_success() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.json");
    let copy = dir.path().join("copy.json");
    let body = |path: &Path| {
        storage::File::open_existing(path.into())
            .unwrap()
            .saved
            .snippets[0]
            .body
            .clone()
    };
    session(&path, |cx| {
        create(cx, "draft", "one");
        save(cx);
        save_as_dialog(cx);
        click(cx, 450., 42.);
        assert!(!cx.did_prompt_for_paths());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(cx.simulate_close());
        enter(cx, 550., 220., " two");
        save_as_dialog(cx);
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(!cx.simulate_close());
        save_as_dialog(cx);
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.run_until_parked();
        assert!(!cx.simulate_close());
        assert_eq!(body(&path), "one");
        save_as_dialog(cx);
        enter(cx, 550., 220., " three");
        click(cx, 338., 42.);
        click(cx, 400., 42.);
        cx.simulate_new_path_selection(|folder| {
            assert_eq!(folder, dir.path());
            Some(copy.clone())
        });
        cx.run_until_parked();
        assert!(!cx.simulate_close(), "newer edits still need saving");
        assert_eq!(
            cx.window_title().unwrap(),
            format!("{} — 片段库", copy.display())
        );
        assert_eq!(body(&copy), "one two");
        save(cx);
    });
    assert_eq!(body(&copy), "one two three");
    assert_eq!(body(&path), "one");
}

#[test]
fn startup_checks_all_documents_before_creating_windows() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("首个 文件.json");
    let broken = dir.path().join("broken.json");
    std::fs::write(&broken, "not json").unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    assert!(documents([]).is_err());
    assert!(documents([first.clone(), broken]).is_err());
    assert!(documents([first.clone(), dir.path().join("sub/../首个 文件.json")]).is_err());
    assert!(!first.exists());
    #[cfg(unix)]
    {
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&first, &link).unwrap();
        assert!(documents([link]).is_err());
    }
}

#[test]
fn switching_documents_keeps_shortcuts_drafts_and_guards_window_local() {
    use gpui::VisualContext;
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("中文 左.json"), dir.path().join("右.json")];
    let mut app = TestAppContext::single();
    app.update(init);
    let handles: Vec<_> = documents(paths.clone())
        .unwrap()
        .into_iter()
        .map(|props| {
            let (_, cx) = app.add_window_view(move |w, cx| {
                props.guard.install(w, cx);
                Root::mount_with(Notes::render, props, w, cx)
            });
            cx.simulate_resize(size(px(880.), px(560.)));
            cx.window_handle()
        })
        .collect();
    let activate = |i: usize| {
        let mut cx = VisualTestContext::from_window(handles[i], &app);
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        app.update(|app| assert_eq!(app.active_window(), Some(handles[i])));
        cx
    };
    create(&mut activate(0), "A", "left");
    create(&mut activate(1), "B", "right");
    for (i, body) in ["left续", "right续"].into_iter().enumerate() {
        let mut current = activate(i);
        assert!(!current.simulate_close());
        // Reactivation alone must restore the editor and its insertion point.
        current.simulate_input("续");
        current.run_until_parked();
        current.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
        current.run_until_parked();
        assert!(current.simulate_close());
        assert_eq!(
            storage::File::open_existing(paths[i].clone())
                .unwrap()
                .saved
                .snippets[0]
                .body,
            body
        );
        if i == 0 {
            assert!(!paths[1].exists());
            assert!(!VisualTestContext::from_window(handles[1], &app).simulate_close());
        }
    }
}

#[test]
fn save_shortcut_works_with_the_body_editor_focused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shortcut.json");
    session(&path, |cx| {
        create(cx, "Shortcut", "from editor");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
        cx.run_until_parked();
        assert!(cx.simulate_close());
    });
    let saved = storage::File::open_existing(path).unwrap().saved;
    assert_eq!(saved.snippets[0].body, "from editor");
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
fn same_title_rows_keep_distinct_edit_targets_without_rescanning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("same-title.json");
    std::fs::write(
        &path,
        r#"{"snippets":[{"title":"Same","body":"first"},{"title":"Same","body":"second"}]}"#,
    )
    .unwrap();
    session(&path, |cx| {
        enter(cx, 50., 98., "same");
        SEARCH_SCANS.set(0);
        for y in [190., 148., 190.] {
            click(cx, 45., y);
        }
        assert_eq!(
            SEARCH_SCANS.get(),
            0,
            "selection should reuse search results"
        );
        enter(cx, 550., 220., " edited");
        assert!(
            SEARCH_SCANS.get() > 0,
            "body edits invalidate search results"
        );
        save(cx);
    });
    let saved = storage::File::open(path).unwrap().saved;
    assert_eq!(saved.snippets[0].body, "first");
    assert_eq!(saved.snippets[1].body, "second edited");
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
        assert!(!cx.simulate_close());
        assert_eq!(cx.pending_prompt().unwrap().0, "放弃所有未保存的修改？");
        cx.simulate_prompt_answer("取消");
        cx.run_until_parked();
        assert!(!cx.simulate_close());
        click(cx, 400., 42.);
        cx.simulate_prompt_answer("放弃修改");
        cx.run_until_parked();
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

#[test]
#[ignore = "Release profiling: isolated test window, disposable document"]
fn measure_notes_interactions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let snippets = (0..storage::CAPACITY)
        .map(|i| {
            serde_json::json!({
                "title": format!("Note {i:03}"), "body": "draft"
            })
        })
        .collect::<Vec<_>>();
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"snippets":snippets})).unwrap(),
    )
    .unwrap();
    session(&path, |cx| {
        for phase in ["filter", "edit"] {
            if phase == "filter" {
                click(cx, 50., 98.);
            } else {
                click(cx, 45., 148.);
                click(cx, 550., 220.);
            }
            let mut times = Vec::with_capacity(100);
            for i in 0..110 {
                if i == 10 {
                    if phase == "filter" {
                        assert_eq!(SEARCH_SCANS.get(), 1, "one distinct nonempty term");
                    }
                    BUILDS.set(0);
                    SEARCH_SCANS.set(0);
                }
                let now = std::time::Instant::now();
                if phase == "edit" {
                    cx.simulate_input("文");
                } else if i % 2 == 0 {
                    cx.simulate_input("1");
                } else {
                    cx.simulate_keystrokes("backspace");
                }
                cx.run_until_parked();
                if i >= 10 {
                    times.push(now.elapsed().as_micros());
                }
            }
            times.sort_unstable();
            println!(
                "notes {phase} n=100 p50_us={} p95_us={} builds={} scans={}",
                times[49],
                times[94],
                BUILDS.get(),
                SEARCH_SCANS.get()
            );
            assert!(BUILDS.get() >= 100);
            // Alternating the last query and the full list uses both caches.
            assert_eq!(SEARCH_SCANS.get(), 0);
        }
        save(cx);
    });
    let saved = storage::File::open(path).unwrap().saved;
    assert_eq!(saved.snippets[0].body, format!("draft{}", "文".repeat(110)));
}
