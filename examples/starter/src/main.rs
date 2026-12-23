rui::components!();

fn main() -> std::io::Result<()> {
    let window = rui::Window::new(env!("CARGO_PKG_NAME"))
        .size(520., 320.)
        .min_size(400., 260.);
    rui::run!(window, App::render)
}
