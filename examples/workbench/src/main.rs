rui::components!();

#[cfg(test)]
mod sort_cost;
#[cfg(test)]
mod tests;

use rui::{Menu, MenuItem, Tray, Window};

fn window() -> Window {
    Window::new("Rui Kit · 组件工作台")
        .size(980., 676.)
        .min_size(810., 540.)
}

fn tray(show_name: bool) -> Tray {
    Tray::new(if show_name { "Rui" } else { "" })
        .icon(include_bytes!("../resources/tray.png"))
        .template(true)
        .tooltip("Rui Kit · 组件工作台")
        .menu([
            MenuItem::show("显示工作台"),
            MenuItem::action("新建窗口", "new-window"),
            #[cfg(windows)]
            MenuItem::hide("隐藏工作台"),
            #[cfg(target_os = "macos")]
            MenuItem::separator(),
            #[cfg(target_os = "macos")]
            MenuItem::action("在菜单栏显示名称", "toggle-name").checked(show_name),
            MenuItem::separator(),
            MenuItem::quit("退出工作台"),
        ])
}

fn main() -> std::io::Result<()> {
    // Keep one outstanding toggle. A failed request must not flip the check mark.
    let show_name = std::rc::Rc::new(std::cell::Cell::new(Some(false)));
    let mut app = rui::Application::new()
        .window(window(), Workbench::render)
        .on_action(move |id, desktop| match id {
            "new-window" => desktop.open(window(), Workbench::render),
            "toggle-name" => {
                let Some(previous) = show_name.take() else {
                    return;
                };
                let current = show_name.clone();
                desktop.request_tray(tray(!previous), move |result, _| {
                    if let Err(error) = result {
                        current.set(Some(previous));
                        eprintln!("{error}");
                    } else {
                        current.set(Some(!previous));
                    }
                });
            }
            _ => (),
        });
    app = app.optional_tray(tray(false));
    if Menu::supported() {
        let new_window = MenuItem::action("新建窗口", "new-window");
        app = app
            .menus([
                Menu::new("Rui").items([
                    MenuItem::hide("隐藏工作台"),
                    MenuItem::separator(),
                    MenuItem::quit("退出工作台"),
                ]),
                Menu::new("文件").items([new_window.clone()]),
            ])
            .dock_menu([new_window]);
    }
    app.try_run()
}

#[test]
fn records_icon_needs_no_application_asset() {
    use gpui::AssetSource;
    use rui_kit::Icon::Props;
    assert!(
        rui::assets!()
            .unwrap()
            .load("icons/records.svg")
            .unwrap()
            .is_none()
    );
    let icon = Props!(Props {
        name: "rui:table-2".into()
    });
    gpui::SvgRenderer::new(std::sync::Arc::new(rui::Assets::default()))
        .render_single_frame(icon.1.unwrap(), 2.)
        .unwrap();
}
