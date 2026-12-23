#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

rui::components!();

#[cfg(test)]
mod tests;

mod colors;

fn main() -> std::io::Result<()> {
    let window = rui::Window::new("色笺  ·  Tint")
        .size(960., 610.)
        .min_size(790., 500.);
    rui::run!(window, Palette::render)
}
