#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use cpui::{App, Options, Ui};

struct Hello;

impl App for Hello {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("Hello, world!");
    }
}

fn main() -> Result<(), cpui::Error> {
    cpui::run(Options::new("Rui probe - CPUI").size(800, 600), Hello)
}
