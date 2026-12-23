mod bridge;
mod cart;

mod app {
    include!(concat!(env!("OUT_DIR"), "/app.rs"));
}

fn main() -> std::io::Result<()> {
    rui::Window::new("Rui · TSX")
        .size(380., 216.)
        .min_size(320., 216.)
        .try_run(app::render)
}

#[cfg(test)]
mod tests;
