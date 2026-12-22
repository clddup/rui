use std::{env, io, path::PathBuf};

mod storage;
#[cfg(test)]
mod tests;

rui::components!();

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "用法：rui-notes <文件.json>",
        ));
    };
    let path = PathBuf::from(path);
    let file = storage::File::open(path.clone())?;
    let guard = rui::CloseGuard::default();
    rui::Window::new(format!("片段库 · {}", path.display()))
        .size(880., 560.)
        .min_size(740., 440.)
        .close_guard(guard.clone())
        .try_run_with(Notes::render, Notes::Props { file, guard })
}
