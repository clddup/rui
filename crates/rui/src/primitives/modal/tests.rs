use super::*;
use crate::{
    Task,
    native::{Root, init},
    primitives::{EditorHandle, Focus, Surface, TextEditor},
    task::Instance,
};
use gpui::{TestAppContext, VisualTestContext};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
struct Targets {
    button: Focus,
    input: EditorHandle,
}

fn scene(scope: &mut Scope<'_>, (depth, targets): (Rc<Cell<usize>>, [Targets; 2])) -> View {
    let mut children = Children::default();
    for (index, target) in targets.into_iter().enumerate().rev() {
        let inner = std::mem::take(&mut children);
        children.push(scope.child(
            3 * index,
            layer::render,
            Props {
                width: 320.,
                right: false,
                backdrop: 0x00000066,
                open: depth.get() > index,
                title: format!("Level {index}"),
                children: inner,
                on_dismiss: Callback::new(|_| {}),
            },
        ));
        children.push(
            scope.child(
                3 * index + 1,
                Surface::render,
                Surface::Props::builder()
                    .focus(target.button)
                    .on_click(Callback::new(|_| {}))
                    .finish_props(),
            ),
        );
        children.push(
            scope.child(
                3 * index + 2,
                TextEditor::render,
                TextEditor::Props::builder()
                    .handle(target.input)
                    .label("Input".to_owned())
                    .value(String::new())
                    .on_input(Callback::new(|_| {}))
                    .finish_props(),
            ),
        );
    }
    div().size_full().children(children).into_any_element()
}

#[test]
fn handle_requests_must_originate_in_the_target_window() {
    let mut app = TestAppContext::single();
    app.update(init);
    let sender = app.add_window(|_, _| gpui::EmptyView);
    let targets = Targets::default();
    let props = (Rc::new(Cell::new(0)), [targets.clone(), Targets::default()]);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(scene, props, w, cx));
    let owner = cx.update(|w, cx| {
        w.activate_window();
        w.blur(cx);
        cx.new(|_| Instance::new(false, Some(sender.into())))
    });
    for task in [targets.button.request(), targets.input.focus()] {
        cx.update(|_, cx| owner.update(cx, |s, cx| task.start(s, cx)));
        cx.run_until_parked();
        assert_eq!(cx.update(|w, cx| w.focused(cx)), None);
    }
    let inspect = targets.input.inspect(|received: &mut bool, status| {
        assert_eq!(status, None);
        *received = true;
    });
    cx.update(|_, cx| owner.update(cx, |s, cx| inspect.start(s, cx)));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| owner.read(cx).state));
}

#[test]
fn programmatic_focus_cannot_escape_the_topmost_dialog() {
    let mut app = TestAppContext::single();
    app.update(init);
    let depth = Rc::new(Cell::new(0));
    let background = Targets::default();
    let dialog = Targets::default();
    let props = (depth.clone(), [background.clone(), dialog.clone()]);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(scene, props, w, cx));
    cx.update(|w, _| w.activate_window());
    let show = |cx: &mut VisualTestContext, count| {
        depth.set(count);
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.focused(cx))
    };
    let owner = cx.update(|w, cx| cx.new(|_| Instance::new((), Some(w.window_handle()))));
    let request = |cx: &mut VisualTestContext, task: Task<()>| {
        cx.update(|_, cx| owner.update(cx, |s, cx| task.start(s, cx)));
        cx.run_until_parked();
        cx.update(|w, cx| w.focused(cx))
    };
    show(cx, 0);
    let button = request(cx, background.button.request()).unwrap();
    let input = request(cx, background.input.focus()).unwrap();
    assert_ne!(input, button);
    let host = show(cx, 1).unwrap();
    assert_ne!(host, input);
    assert_eq!(request(cx, background.button.request()), Some(host.clone()));
    assert_eq!(request(cx, background.input.focus()), Some(host.clone()));
    cx.update(|w, cx| {
        let action = Callback::new(|_| panic!("blocked editor action fired"));
        assert!(!background.input.activate(w, cx, &action, true));
        assert!(host.is_focused(w));
    });
    let child = request(cx, dialog.button.request()).unwrap();
    let editor = request(cx, dialog.input.focus()).unwrap();
    assert_ne!(child, host);
    assert_ne!(editor, child);
    let nested = show(cx, 2).unwrap();
    assert_ne!(nested, editor);
    assert_eq!(request(cx, dialog.input.focus()), Some(nested.clone()));
    assert_eq!(request(cx, dialog.button.request()), Some(nested));
    cx.update(|w, cx| w.blur(cx));
    assert_eq!(request(cx, background.button.request()), None);
    assert_eq!(show(cx, 1), Some(editor));
    assert_eq!(show(cx, 0), Some(input));
    assert_eq!(request(cx, background.button.request()), Some(button));
}
