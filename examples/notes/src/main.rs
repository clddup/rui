use std::{
    collections::HashSet,
    env, io,
    path::{self, PathBuf},
};

mod storage;
#[cfg(test)]
mod tests;

rui::components!();

// Prepare all documents before starting the event loop. Resolve parent aliases
// only: the storage layer must still be able to reject a symlink at the leaf.
fn documents(paths: impl IntoIterator<Item = PathBuf>) -> io::Result<Vec<Notes::Props>> {
    let mut seen = HashSet::new();
    let mut windows = Vec::new();
    for path in paths {
        let absolute = path::absolute(path)?;
        let (Some(parent), Some(name)) = (absolute.parent(), absolute.file_name()) else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "请指定文件名"));
        };
        let path = parent.canonicalize()?.join(name);
        if !seen.insert(path.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("重复文档：{}", path.display()),
            ));
        }
        windows.push(Notes::Props {
            file: storage::File::open(path)?,
            guard: rui::CloseGuard::default(),
        });
    }
    if windows.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "用法：rui-notes <文件.json> [其他文件.json …]",
        ));
    }
    Ok(windows)
}

fn main() -> io::Result<()> {
    use rui::{Command, Menu, MenuItem, Tray};
    let mut app = rui::Application::new();
    if Tray::supports_hiding() {
        app =
            app.optional_tray(Tray::new("片段库").labels("显示片段库", "隐藏片段库", "退出片段库"));
    }
    if Menu::supported() {
        app = app.menus([
            Menu::new("片段库").items([
                MenuItem::hide("隐藏片段库"),
                MenuItem::separator(),
                MenuItem::quit("退出片段库"),
            ]),
            Menu::new("文件").items([
                MenuItem::command("打开…", Command::Open),
                MenuItem::separator(),
                MenuItem::command("保存", Command::Save),
                MenuItem::command("另存为…", Command::SaveAs),
            ]),
        ]);
    }
    for props in documents(env::args_os().skip(1).map(PathBuf::from))? {
        let window = rui::Window::new(Notes::window_title(&props.file))
            .size(880., 560.)
            .min_size(740., 440.)
            .close_guard(props.guard.clone());
        app = app.window_with(window, Notes::render, props);
    }
    app.try_run()
}
