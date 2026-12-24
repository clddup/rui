//! Read-only consumer of Rui. No system enumeration unless explicitly requested.
mod feed;
mod grid;
rui::components!();

fn main() -> std::io::Result<()> {
    let system = std::env::args_os().skip(1).any(|arg| arg == "--system");
    let feed = feed::start(system)?;
    rui::Window::new("进程观察")
        .size(800., 560.)
        .min_size(640., 540.)
        .try_run_with(Monitor::render, Monitor::Props { feed, system })
}

#[cfg(test)]
mod interaction;
