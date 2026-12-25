//! Identical child sites, with or without inherited inputs.
use crate::RetainedRows;
use rui::native::{Scope, View};
use std::{cell::Cell, num::NonZeroU16, rc::Rc};

#[derive(Default)]
pub struct Input {
    pub count: usize,
    pub depth: usize,
    pub theme: Cell<u8>,
    pub value: Cell<u32>,
    pub tall: Cell<bool>,
    pub roots: Cell<usize>,
}

pub fn render(scope: &mut Scope, input: Rc<Input>) -> View {
    input.roots.update(|n| n + 1);
    let mut body = || {
        scope.child(
            0,
            RetainedRows::render,
            RetainedRows::Props {
                count: input.count,
                value: input.value.get(),
                height: NonZeroU16::new(if input.tall.get() { 21 } else { 20 }).unwrap(),
            },
        )
    };
    match input.depth {
        0 => body(),
        1 => rui::provide_eq(input.theme.get(), body),
        3 => rui::provide_eq(1u16, || {
            rui::provide_eq(false, || rui::provide_eq(input.theme.get(), body))
        }),
        _ => unreachable!(),
    }
}

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct Builds {
    pub count: usize,
    pub theme: u8,
    pub value: u32,
    pub height: u16,
}

thread_local! {
    static BUILDS: Cell<Builds> = Cell::default();
}

pub(crate) fn observe(theme: u8, value: u32, height: u16) {
    BUILDS.update(|b| {
        if b.count > 0 {
            assert_eq!((b.theme, b.height), (theme, height));
        }
        Builds {
            count: b.count + 1,
            theme,
            value: b.value + value,
            height,
        }
    });
}

pub fn take_builds() -> Builds {
    BUILDS.take()
}

#[test]
fn dpi_invalidates_retained_pixels_then_reuses_the_new_scale() {
    let mut app = gpui::TestAppContext::single();
    app.update(rui::native::init);
    let input = Rc::new(Input {
        count: 4,
        depth: 3,
        ..Default::default()
    });
    let (root, cx) =
        app.add_window_view(|w, cx| rui::native::Root::mount_with(render, input.clone(), w, cx));
    cx.run_until_parked();
    for scale in [1.25, 1.5, 2., 1.] {
        take_builds();
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        assert_eq!(take_builds().count, input.count, "scale {scale}");
        // GPUI primes the cached path on the first stable redraw after bypass.
        for _ in 0..2 {
            take_builds();
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        }
        assert_eq!(take_builds(), Builds::default());
    }
}

#[test]
fn retained_siblings_refresh_only_for_changed_inputs() {
    let mut app = gpui::TestAppContext::single();
    app.update(rui::native::init);
    let input = Rc::new(Input {
        count: 4,
        depth: 3,
        ..Default::default()
    });
    let (root, cx) =
        app.add_window_view(|w, cx| rui::native::Root::mount_with(render, input.clone(), w, cx));
    cx.run_until_parked();
    let mut redraw = || {
        take_builds();
        let roots = input.roots.get();
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(input.roots.get(), roots + 1);
        take_builds()
    };
    redraw();
    assert_eq!(redraw(), Builds::default());
    input.value.set(7);
    assert_eq!(
        redraw(),
        Builds {
            count: 1,
            theme: 0,
            value: 7,
            height: 20
        }
    );
    input.theme.set(3);
    let themed = Builds {
        count: 4,
        theme: 3,
        value: 7,
        height: 20,
    };
    assert_eq!(redraw(), themed);
    input.tall.set(true);
    assert_eq!(
        redraw(),
        Builds {
            height: 21,
            ..themed
        }
    );
    redraw();
    assert_eq!(redraw(), Builds::default());
}
