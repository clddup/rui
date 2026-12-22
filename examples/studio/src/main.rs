#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod theme;
rui::components!();

fn main() {
    rui::Window::new("Rui — Studio")
        .size(560., 340.)
        .min_size(510., 340.)
        .run(Studio::render);
}
