use super::*;
use crate::{Callback, dialogs};

#[derive(Default)]
struct Events {
    ask: RefCell<Option<Callback>>,
    child: RefCell<Option<Callback>>,
    answers: RefCell<Vec<Result<bool, dialogs::DialogError>>>,
    snapshots: RefCell<Vec<WindowState>>,
    messages: RefCell<Vec<String>>,
}

fn editor(scope: &mut Scope, (events, reply): (Rc<Events>, Callback<String>)) -> View {
    scope.with_state(reply, Clone::clone, |_, _, _, owner| {
        let send = bind(
            &owner,
            |reply: &mut Callback<String>| reply.send("已编辑".into()),
            (),
        );
        events.child.replace(Some(send));
        gpui::div().into_any_element()
    })
}

fn host(scope: &mut Scope, events: Rc<Events>) -> View {
    scope.with_state(events, Clone::clone, |_, events, _, owner| {
        let reply = bind(
            &owner,
            |state: &mut Rc<Events>, text: String| {
                state.messages.borrow_mut().push(text);
                Window::snapshot(|state: &mut Rc<Events>, result| {
                    state.snapshots.borrow_mut().push(result.unwrap());
                    Window::set_title("收到回复", |_, result| result.unwrap())
                })
            },
            (),
        );
        let open = bind(
            &owner,
            |state: &mut Rc<Events>, reply: Callback<String>| {
                Window::new("编辑器").open_with(editor, (state.clone(), reply), |_, handle| {
                    handle.unwrap();
                })
            },
            (reply,),
        );
        let ask = bind(
            &owner,
            |_: &mut Rc<Events>| {
                dialogs::confirm(
                    "是否继续？",
                    "继续",
                    "返回",
                    |state: &mut Rc<Events>, answer| {
                        state.answers.borrow_mut().push(answer);
                    },
                )
            },
            (),
        );
        events.ask.replace(Some(ask));
        gpui::div()
            .id("open")
            .size_full()
            .on_click(listener(open))
            .into_any_element()
    })
}

fn mount(app: &mut TestAppContext, events: &Rc<Events>) -> gpui::AnyWindowHandle {
    let (_, cx) =
        app.add_window_view(|window, cx| Root::mount_with(host, events.clone(), window, cx));
    cx.simulate_resize(size(px(560.), px(350.)));
    cx.run_until_parked();
    cx.window_handle()
}

#[test]
fn child_replies_to_the_inactive_parent_without_owning_it() {
    let mut app = TestAppContext::single();
    app.update(gpui_base::init);
    let events = Rc::new(Events::default());
    let parent = mount(&mut app, &events);
    let mut view = VisualTestContext::from_window(parent, &app);
    view.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    app.run_until_parked();
    let child = app.windows().into_iter().find(|&w| w != parent).unwrap();
    let mut child_view = VisualTestContext::from_window(child, &app);
    child_view.update(|window, _| window.activate_window());
    app.run_until_parked();
    let send = events.child.borrow().clone().unwrap();
    app.update(|cx| send.emit((), cx));
    app.run_until_parked();
    assert_eq!(*events.messages.borrow(), ["已编辑"]);
    let state = events.snapshots.borrow()[0];
    assert_eq!((state.width, state.height), (560., 350.));
    assert!(!state.active && state.scale_factor > 0.);
    assert_eq!(view.window_title().as_deref(), Some("收到回复"));
    assert_eq!(child_view.window_title().as_deref(), Some("编辑器"));
    view.update(|window, _| window.remove_window());
    app.run_until_parked();
    app.update(|cx| send.emit((), cx));
    app.run_until_parked();
    assert_eq!(*events.messages.borrow(), ["已编辑"]);
}

#[test]
fn prompts_are_exclusive_per_window_and_do_not_retain_closed_components() {
    let mut app = TestAppContext::single();
    app.update(gpui_base::init);
    let first = Rc::new(Events::default());
    let second = Rc::new(Events::default());
    let parent = mount(&mut app, &first);
    mount(&mut app, &second);
    let ask = |events: &Events| {
        let callback = events.ask.borrow().clone().unwrap();
        app.update(|cx| callback.emit((), cx));
        app.run_until_parked();
    };
    ask(&first);
    ask(&first);
    ask(&second);
    assert_eq!(*first.answers.borrow(), [Err(dialogs::DialogError::Busy)]);
    assert!(second.answers.borrow().is_empty());
    app.update(|cx| {
        parent
            .update(cx, |_, window, _| window.remove_window())
            .unwrap()
    });
    app.run_until_parked();
    app.simulate_prompt_answer("继续");
    app.simulate_prompt_answer("返回");
    app.run_until_parked();
    assert_eq!(*first.answers.borrow(), [Err(dialogs::DialogError::Busy)]);
    assert_eq!(*second.answers.borrow(), [Ok(false)]);
    ask(&second);
    app.simulate_prompt_answer("继续");
    app.run_until_parked();
    assert_eq!(*second.answers.borrow(), [Ok(false), Ok(true)]);
}
