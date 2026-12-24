//! R6 manual acceptance, not unattended CI. See docs/r6-windows.md.
#[cfg(not(windows))]
fn main() {
    eprintln!("Requires an interactive Windows VM");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    probe::run()
}

#[cfg(windows)]
mod probe {
    use gpui::{div, prelude::*, rgb};
    use rui::{
        Application, Desktop, MenuItem, Tray, TrayStatus, Window,
        native::{Scope, View},
    };
    use serde_json::json;
    use std::{
        cell::RefCell,
        io, process,
        rc::Rc,
        time::{Duration, Instant},
    };

    // Read-only Win32 observations. Never synthesize input, control Explorer,
    // enumerate windows, or change another process's window state.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetShellWindow() -> isize;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
        fn CloseDesktop(desktop: isize) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    }

    fn owner(hwnd: isize) -> u32 {
        let mut pid = 0;
        // SAFETY: output is writable, a stale HWND fails the ownership check.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    fn shell() -> u32 {
        // SAFETY: borrowed shell desktop handle; query only its PID.
        owner(unsafe { GetShellWindow() })
    }

    fn session(pid: u32) -> Option<u32> {
        let mut id = 0;
        // SAFETY: process query with a valid output pointer.
        (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 && id != 0).then_some(id)
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Step {
        Arm,
        Start,
        Updating,
        Hide,
        Hiding,
        Restore,
        Showing,
        Restart,
        Finish,
        Passed,
        Failed,
    }

    impl Step {
        fn prompt(self) -> &'static str {
            match self {
                Self::Arm => "Click here to arm the probe",
                Self::Start => "Tray: select 1. Queue updates",
                Self::Updating => "Waiting for eight Win32 acknowledgements...",
                Self::Hide => "Tray: select 2. Hide. Wait one second, then select 3. Restore.",
                Self::Hiding | Self::Restore => "Tray: select 3. Restore",
                Self::Showing => "Waiting for the window to return...",
                Self::Restart => {
                    "Isolated VM only: manually restart Windows Explorer in Task Manager"
                }
                Self::Finish => "Click here to finish",
                Self::Passed => "Done",
                Self::Failed => "Failed; see the console",
            }
        }
    }

    type Shared = Rc<RefCell<Probe>>;
    type Check = Result<(), &'static str>;
    struct Probe {
        step: Step,
        started: Instant,
        since: Instant,
        timer_started: bool,
        hwnd: isize,
        shell: u32,
        round: u8,
        ack: u8,
        full: bool,
        last_tick: Instant,
        max_gap_ms: u128,
    }

    impl Probe {
        fn transition(&mut self, step: Step) {
            self.step = step;
            self.since = Instant::now();
            println!(
                "RUI_TRAY {}",
                json!({
                    "step": format!("{step:?}"), "ms": self.started.elapsed().as_millis(),
                    "round": self.round, "hwnd": self.hwnd, "shell": self.shell,
                    "pid": process::id(), "ack": self.ack, "full": self.full,
                    "max_gap_ms": self.max_gap_ms,
                "visible": self.shown().ok(), "observed_shell": shell(),
                })
            );
        }

        fn check(&mut self, result: Check) {
            if let Err(message) = result {
                println!("RUI_TRAY {}", json!({"error":message}));
                self.transition(Step::Failed);
            }
        }

        fn shown(&self) -> Result<bool, &'static str> {
            if owner(self.hwnd) != process::id() {
                return Err("original window lost");
            }
            // SAFETY: read-only queries for this process's original HWND.
            unsafe {
                if IsIconic(self.hwnd) != 0 {
                    return Err("minimizing the window is not a tray hide");
                }
                Ok(IsWindowVisible(self.hwnd) != 0)
            }
        }

        fn click(&mut self) -> Check {
            // SAFETY: no arguments, returns a borrowed window handle.
            let hwnd = unsafe { GetForegroundWindow() };
            if owner(hwnd) != process::id() {
                return Err("click did not activate the probe");
            }
            if self.step == Step::Arm {
                self.hwnd = hwnd;
                if !self.shown()? || shell() != self.shell {
                    return Err("missing visible probe or Explorer");
                }
                self.transition(Step::Start);
            } else if self.step == Step::Finish {
                if hwnd != self.hwnd || !self.shown()? || shell() != self.shell {
                    return Err("final window or Explorer changed");
                }
                self.transition(Step::Passed);
            }
            Ok(())
        }

        fn tick(&mut self) -> Check {
            let now = Instant::now();
            let elapsed = now.duration_since(self.since);
            if now.duration_since(self.started) > Duration::from_secs(300) {
                return Err("manual acceptance timed out");
            }
            if matches!(self.step, Step::Hiding | Step::Showing | Step::Updating)
                && elapsed > Duration::from_secs(10)
            {
                return Err("automatic transition timed out");
            }
            match self.step {
                Step::Updating => {
                    self.max_gap_ms = self
                        .max_gap_ms
                        .max(now.duration_since(self.last_tick).as_millis());
                    if self.max_gap_ms > 250 {
                        return Err("foreground timer stalled");
                    }
                    if self.ack == 8 && self.full && elapsed >= Duration::from_millis(250) {
                        self.transition(Step::Hide);
                    }
                }
                Step::Hiding if !self.shown()? => self.transition(Step::Restore),
                Step::Restore if self.shown()? => return Err("restored without the test action"),
                Step::Showing if self.shown()? => {
                    if shell() != self.shell {
                        return Err("Explorer changed outside the manual restart step");
                    }
                    self.transition(if self.round == 1 {
                        Step::Restart
                    } else {
                        Step::Finish
                    });
                }
                Step::Restart => {
                    let next = shell();
                    if next != 0
                        && next != self.shell
                        && session(next) == session(process::id())
                        && self.shown()?
                    {
                        self.round = 2;
                        self.shell = next;
                        self.transition(Step::Hide);
                    }
                }
                _ => {}
            }
            self.last_tick = now;
            Ok(())
        }
    }

    fn tray(revision: u8) -> Tray {
        Tray::new("Rui R6")
            .tooltip(format!("Rui R6 tray probe #{revision}"))
            .menu([
                MenuItem::action("1. Queue updates", "burst").disabled(revision != 0),
                MenuItem::action("2. Hide", format!("hide-{revision}")).disabled(revision != 8),
                MenuItem::action("3. Restore", format!("restore-{revision}"))
                    .disabled(revision != 8),
                MenuItem::separator(),
                MenuItem::show("Emergency show (not a test step)"),
                MenuItem::quit("Abort"),
            ])
    }

    fn action(probe: &Shared, id: &str, desk: &mut Desktop<'_>) -> Check {
        let mut p = probe.borrow_mut();
        if desk.tray_status() != TrayStatus::Ready || shell() != p.shell {
            return Err("action without ready tray or expected Explorer");
        }
        match (id, p.step) {
            ("burst", Step::Start) if p.shown()? => {
                p.transition(Step::Updating);
                let start = Instant::now();
                p.last_tick = start;
                for revision in 1..=9 {
                    let state = probe.clone();
                    desk.request_tray(tray(revision), move |result, _| {
                        let mut p = state.borrow_mut();
                        if revision == 9
                            && result
                                .as_ref()
                                .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
                        {
                            p.full = true;
                        } else if revision <= 8 && result.is_ok() && revision == p.ack + 1 {
                            p.ack = revision;
                        } else {
                            p.check(Err("wrong Win32 acknowledgement, order or backpressure"));
                        }
                    });
                }
                let submit = start.elapsed().as_millis();
                println!("RUI_TRAY {}", json!({"submit_ms":submit}));
                if submit > 150 {
                    return Err("foreground submission blocked");
                }
            }
            ("hide-8", Step::Hide) if p.shown()? => {
                desk.try_hide().map_err(|_| "hide rejected")?;
                p.transition(Step::Hiding);
            }
            ("restore-8", Step::Restore)
                if !p.shown()? && p.since.elapsed() >= Duration::from_millis(500) =>
            {
                desk.show();
                p.transition(Step::Showing);
            }
            _ => return Err("wrong action, order, visibility or hidden duration"),
        }
        Ok(())
    }

    fn render(scope: &mut Scope<'_>, probe: Shared) -> View {
        if !probe.borrow().timer_started {
            probe.borrow_mut().timer_started = true;
            println!(
                "RUI_TRAY {}",
                json!({"first_render_ms":probe.borrow().started.elapsed().as_millis()})
            );
            let state = probe.clone();
            scope.with_context(|_, cx| {
                cx.spawn(async move |cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                        let mut p = state.borrow_mut();
                        let old = p.step;
                        let result = p.tick();
                        p.check(result);
                        let step = p.step;
                        drop(p);
                        if matches!(step, Step::Failed | Step::Passed) {
                            cx.update(|cx| cx.quit());
                            break;
                        }
                        if old != step {
                            cx.update(|cx| cx.refresh_windows());
                        }
                    }
                })
                .detach();
            });
        }
        let p = probe.borrow();
        let label = format!("Rui R6 | Round {} | {}", p.round, p.step.prompt());
        drop(p);
        div()
            .id("probe")
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(0xeeeeee))
            .text_color(rgb(0x171717))
            .child(label)
            .on_click(move |_, _, cx| {
                let mut p = probe.borrow_mut();
                let result = p.click();
                p.check(result);
                cx.refresh_windows();
            })
            .into_any_element()
    }

    pub(super) fn run() -> io::Result<()> {
        let pid = process::id();
        let shell = shell();
        let session_id = session(pid);
        // SAFETY: open with DESKTOP_READOBJECTS only and release immediately.
        let input = unsafe { OpenInputDesktop(0, 0, 1) };
        if input != 0 {
            unsafe {
                CloseDesktop(input);
            }
        }
        if std::env::args().nth(1).as_deref() != Some("--isolated-vm")
            || input == 0
            || shell == 0
            || session_id.is_none()
            || session_id != session(shell)
        {
            return Err(io::Error::other(
                "requires confirmed isolated VM, interactive desktop and Explorer",
            ));
        }
        println!(
            "RUI_TRAY {}",
            json!({"session":session_id,"pid":pid,"shell":shell})
        );
        let start = Instant::now();
        let probe = Rc::new(RefCell::new(Probe {
            step: Step::Arm,
            started: start,
            since: start,
            timer_started: false,
            hwnd: 0,
            shell,
            round: 1,
            ack: 0,
            full: false,
            last_tick: start,
            max_gap_ms: 0,
        }));
        let state = probe.clone();
        Application::new()
            .tray(tray(0))
            .on_action(move |id, desk| {
                let result = action(&state, id, desk);
                state.borrow_mut().check(result);
            })
            .window_with(
                Window::new("Rui R6 tray probe").size(820., 200.),
                render,
                probe.clone(),
            )
            .try_run()?;
        let p = probe.borrow();
        if p.step != Step::Passed {
            return Err(io::Error::other("incomplete Windows tray acceptance"));
        }
        println!(
            "RUI_TRAY {}",
            json!({"passed":true,"exit_ms":p.since.elapsed().as_millis()})
        );
        Ok(())
    }
}
