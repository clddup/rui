// Appended to the unmodified view definitions from examples/epochs.rs in a disposable workspace.
unsafe extern "C" {
    fn r6_desktop() -> i32;
    fn r6_active() -> i32;
    fn r6_invalid() -> i32;
    fn r6_begin(serial: u32, injected: i32) -> i32;
    fn r6_post(serial: u32) -> i32;
    fn r6_render(serial: u32);
    fn r6_completed() -> u32;
}

const END: u32 = 90; // 15 warm, 75 steady
#[derive(Default)]
struct Gate {
    ready: Cell<bool>,
    issued: Cell<u32>,
    skipped: Cell<u32>,
    late: Cell<u32>,
    invalid: Cell<bool>,
}
struct Host {
    view: AnyView,
    gate: Rc<Gate>,
    injected: bool,
    model: Store<Data>,
    data: Rc<Cell<Data>>,
    mode: Mode,
}

impl Host {
    fn input(&self, w: &gpui::Window, cx: &mut gpui::App) {
        let gate = &self.gate;
        if !gate.ready.get() || gate.issued.get() == END {
            return;
        }
        if gate.issued.get() != unsafe { r6_completed() } {
            gate.skipped.update(|n| n + 1);
            return;
        }
        let n = gate.issued.get() + 1;
        if !usable(w) {
            println!(
                "invalid=input-window frame={n} visible={} active={} a11y={}",
                w.is_visible(),
                unsafe { r6_active() },
                w.is_a11y_active()
            );
            gate.invalid.set(true);
            return;
        }
        match unsafe { r6_begin(n, self.injected.into()) } {
            1 => (),
            -1 => return gate.late.update(|n| n + 1),
            code => {
                let why = match code {
                    -2 => "wrong-key-window",
                    -3 => "wrong-event-type",
                    _ => "event-validation",
                };
                println!("invalid={why} frame={n} code={code}");
                return gate.invalid.set(true);
            }
        }
        gate.issued.set(n);
        let v = (n as usize, n / 25 % 2 != 0, n as usize);
        if self.mode == Mode::Native {
            self.data.set(v);
            cx.notify(self.view.entity_id());
        } else {
            self.model.set(v);
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|s, event: &gpui::MouseDownEvent, w, cx| {
                    if s.injected && !event.first_mouse {
                        s.input(w, cx)
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, _, w, cx| {
                if !s.injected {
                    s.input(w, cx)
                }
            }))
            .child(self.view.clone())
    }
}

fn usable(w: &gpui::Window) -> bool {
    w.is_visible() && !w.is_a11y_active() && unsafe { r6_active() == 1 }
}

fn run(cx: &mut gpui::App, mode: Mode, success: Rc<Cell<bool>>) {
    rui::native::init(cx);
    let injected = match std::env::args().nth(2).as_deref() {
        Some("quartz") => true,
        Some("manual") => false,
        _ => panic!("quartz|manual"),
    };
    let gate = Rc::new(Gate::default());
    let observed = gate.clone();
    let stats = COUNTS.with(Clone::clone);
    let input = Input {
        mode,
        source: Store::default(),
        stats: stats.clone(),
    };
    let bounds = Bounds::centered(None, size(px(300.), px(340.)), cx);
    let pending = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |w, cx| {
            let step = std::env::args().nth(3).unwrap_or_default();
            let label = if injected {
                "Quartz → Metal"
            } else {
                "请在窗口内持续移动鼠标"
            };
            w.set_window_title(&format!("Rui {step} · {label}"));
            let monitor = observed.clone();
            w.observe_window_visibility(move |w, _, _| {
                if monitor.ready.get() && !w.is_visible() {
                    println!("invalid=occluded issued={}", monitor.issued.get());
                    monitor.invalid.set(true)
                }
            })
            .detach();
            cx.new(|cx| {
                let data = Rc::new(Cell::new((0, false, 0)));
                let model = input.source.clone();
                let view = if mode == Mode::Native {
                    let child = cx.new(|_| Lines(false, input.stats.clone()));
                    cx.new(|_| Native(data.clone(), input.stats, child)).into()
                } else {
                    cx.new(|_| Root::with_props(render, input)).into()
                };
                Host {
                    view,
                    gate: observed,
                    injected,
                    model,
                    data,
                    mode,
                }
            })
        },
    );
    cx.spawn(async move |cx| {
        let w = pending.await.unwrap();
        cx.update(|cx| cx.activate(true));
        w.update(cx, |_, w, _| w.activate_window()).unwrap();
        let executor = cx.background_executor().clone();
        let wait = |ms| executor.timer(Duration::from_millis(ms));
        wait(750).await;
        for _ in 0..25 {
            if w.update(cx, |_, w, _| usable(w)).unwrap_or(false) {
                break;
            }
            wait(100).await;
        }
        let mut sent = 0;
        let timeout =
            std::time::Instant::now() + Duration::from_secs(if injected { 20 } else { 90 });
        while std::time::Instant::now() < timeout && !gate.invalid.get() {
            if !w
                .update(cx, |_, w, _| {
                    let ok = usable(w);
                    if !ok {
                        println!(
                            "invalid=window visible={} gpui_active={} appkit_active={} a11y={}",
                            w.is_visible(),
                            w.is_window_active(),
                            unsafe { r6_active() },
                            w.is_a11y_active()
                        );
                    }
                    ok
                })
                .unwrap_or_else(|_| {
                    println!("invalid=window-closed");
                    false
                })
            {
                break;
            }
            let done = unsafe { r6_completed() };
            if unsafe { r6_invalid() != 0 || r6_desktop() == 0 } {
                println!("invalid=desktop-or-presentation");
                break;
            }
            if done == END {
                success.set(
                    stats.number.get() == END as usize
                        && stats.dark.get() == (END / 25 % 2 != 0)
                        && (!injected || (sent == END && gate.skipped.get() == 0)),
                );
                break;
            }
            gate.ready.set(true);
            if injected && sent == done {
                sent += 1;
                if unsafe { r6_post(sent) } == 0 {
                    println!("invalid=permission-or-desktop");
                    break;
                }
            }
            wait(if injected { 8 } else { 25 }).await;
        }
        if !success.get() && std::time::Instant::now() >= timeout {
            println!("invalid=timeout completed={}", unsafe { r6_completed() });
        }
        println!(
            "mode={mode:?} source={} issued={} skipped={} late={} final={} passed={}",
            if injected { "quartz" } else { "manual" },
            gate.issued.get(),
            gate.skipped.get(),
            gate.late.get(),
            stats.number.get(),
            success.get()
        );
        cx.update(|cx| cx.quit());
    })
    .detach();
}
