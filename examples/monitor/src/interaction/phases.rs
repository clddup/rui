//! Opt-in phase samples, never mixed with the uninstrumented latency run.
use super::Monitor;
use gpui::{AnyElement, App, IntoElement, Window};
use std::{cell::RefCell, time::Instant};

thread_local! {
    static SAMPLES: RefCell<Vec<[u128; 3]>> = const {RefCell::new(Vec::new())};
}

pub(super) fn clear() {
    SAMPLES.with_borrow_mut(Vec::clear);
}

pub(super) fn report(phase: &str) {
    SAMPLES.with_borrow(|samples| {
        assert!(!samples.is_empty(), "{phase}: no paint samples");
        for (i, name) in ["layout", "prepaint", "paint"].iter().enumerate() {
            let mut ns: Vec<_> = samples.iter().map(|row| row[i]).collect();
            ns.sort_unstable();
            let n = ns.len();
            println!(
                "phases {phase} {name} n={n} p50_ns={} p95_ns={}",
                ns[n.div_ceil(2) - 1],
                ns[(95 * n).div_ceil(100) - 1]
            );
        }
    });
}

pub(super) fn render(scope: &mut rui::native::Scope<'_>, props: Monitor::Props) -> AnyElement {
    Probe(Monitor::render(scope, props)).into_any_element()
}

struct Probe(AnyElement);
impl gpui::Element for Probe {
    type RequestLayoutState = Instant;
    type PrepaintState = [u128; 2];
    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Instant) {
        // Includes layout solving and any work the host interleaves before prepaint.
        let start = Instant::now();
        (self.0.request_layout(w, cx), start)
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        layout: &mut Instant,
        w: &mut Window,
        cx: &mut App,
    ) -> [u128; 2] {
        let start = Instant::now();
        self.0.prepaint(w, cx);
        [
            start.duration_since(*layout).as_nanos(),
            start.elapsed().as_nanos(),
        ]
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        _: &mut Instant,
        prior: &mut [u128; 2],
        w: &mut Window,
        cx: &mut App,
    ) {
        let start = Instant::now();
        self.0.paint(w, cx);
        let paint = start.elapsed().as_nanos();
        SAMPLES.with_borrow_mut(|v| v.push([prior[0], prior[1], paint]));
    }
}
