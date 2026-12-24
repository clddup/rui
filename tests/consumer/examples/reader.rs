//! Visible macOS reader fixture. No simulated input and no GPUI tree inspection.
use gpui::{div, prelude::*, px, rgb};
use rui::{
    Callback, Children, Store,
    native::{Scope, View},
};
use rui_kit::{Button, Choice, Dialog, Row, Rows, Select, Table, VirtualList};

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage {
    #[default]
    Orders,
    Review,
    Confirm,
    Quit,
}

#[derive(Clone)]
struct Input {
    stage: Store<Stage>,
    rows: Rows,
    method: Store<String>,
}

impl Input {
    fn go(&self, next: Stage) -> Callback {
        let stage = self.stage.clone();
        Callback::new(move |()| stage.set(next))
    }

    fn button(&self, scope: &mut Scope<'_>, site: usize, label: &str, next: Stage) -> View {
        scope.child(
            site,
            Button::render,
            Button::Props::builder()
                .label(label.to_owned())
                .on_click(self.go(next))
                .finish_props(),
        )
    }
}

fn render(scope: &mut Scope<'_>, input: Input) -> View {
    let stage = input.stage.select(|stage| *stage);
    if stage == Stage::Quit {
        scope.with_context(|_, cx| cx.defer(|cx| cx.quit()));
    }
    let table = |label: &str| {
        Table::Props::builder()
            .label(label.to_owned())
            .rows(input.rows.clone())
            .headers(vec!["订单号".into()])
            .value(String::new())
            .height(64.)
            .on_change(Callback::new(|_| {}))
            .finish_props()
    };
    let list = VirtualList::Props::builder()
        .label("最近访问".into())
        .rows(input.rows.clone())
        .value(String::new())
        .height(64.)
        .on_change(Callback::new(|_| {}))
        .finish_props();
    let mut review = Children::default();
    if matches!(stage, Stage::Review | Stage::Confirm) {
        let method = input.method.clone();
        let select = Select::Props::builder()
            .label("配送方式".into())
            .items(vec![
                Choice::new("home", "送货"),
                Choice::new("store", "自取"),
            ])
            .value(method.select(Clone::clone))
            .on_change(Callback::new(move |id| method.set(id)))
            .finish_props();
        review.push(scope.child(4, Select::render, select));
        review.push(input.button(scope, 5, "查看确认", Stage::Confirm));
        let mut confirm = Children::default();
        confirm.push(input.button(scope, 6, "返回审阅", Stage::Review));
        review.push(scope.child(
            7,
            Dialog::render,
            Dialog::Props {
                open: stage == Stage::Confirm,
                title: "确认订单".into(),
                children: confirm,
                on_dismiss: input.go(Stage::Review),
            },
        ));
    }
    let dialog = scope.child(
        8,
        Dialog::render,
        Dialog::Props {
            open: matches!(stage, Stage::Review | Stage::Confirm),
            title: "审阅订单".into(),
            children: review,
            on_dismiss: input.go(Stage::Orders),
        },
    );
    div()
        .size_full()
        .flex()
        .flex_col()
        .p(px(18.))
        .gap(px(10.))
        .bg(rgb(0xf8fafc))
        .text_color(rgb(0x1e293b))
        .child(input.button(scope, 0, "打开审阅", Stage::Review))
        .child("待审批订单")
        .child(scope.child(1, Table::render, table("待审批订单")))
        .child("已审批订单")
        .child(scope.child(2, Table::render, table("已审批订单")))
        .child("最近访问")
        .child(scope.child(3, VirtualList::render, list))
        .child(dialog)
        .into_any_element()
}

fn main() -> std::io::Result<()> {
    let input = Input {
        stage: Store::default(),
        rows: Rows::new([Row::new("1", ["R-001"]), Row::new("2", ["R-002"])]),
        method: Store::new("home".to_owned()),
    };
    if std::env::args().nth(1).as_deref() == Some("--ax") {
        // The collector advances only this app's model over a private pipe.
        // Human runs do not read stdin or change state on a timer.
        let stage = input.stage.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                stage.set(match line.as_deref() {
                    Ok("review") => Stage::Review,
                    Ok("confirm") => Stage::Confirm,
                    Ok("orders") => Stage::Orders,
                    _ => break,
                });
            }
            stage.set(Stage::Quit);
        });
    }
    rui::Window::new("Rui R6 Reader")
        .size(540., 530.)
        .try_run_with(render, input)
}
