#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod cleaner;
mod models;
mod monitor;
mod scanner;
mod ui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1080.0, 740.0]),
        ..Default::default()
    };
    eframe::run_native(
        "pk-computer-utility",
        options,
        Box::new(|cc| Ok(Box::new(ui::UtilityApp::new(cc)))),
    )
}
