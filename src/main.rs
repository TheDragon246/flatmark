#![windows_subsystem = "windows"]

mod app;
mod math;
mod rendering;
mod search;
mod toc;
mod ui;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let mut initial_file: Option<PathBuf> = None;

    // If launched with a file argument (e.g. double-click association), open it
    if let Some(path) = std::env::args_os().nth(1) {
        let p = PathBuf::from(path);
        if p.exists() {
            initial_file = Some(p);
        }
    }

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../icon.png"))
        .expect("Failed to load icon");

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([400.0, 300.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "FlatMark",
        options,
        Box::new(move |cc| {
            let mut app = app::MarkdownReaderApp::new(cc);
            if let Some(path) = initial_file {
                app.open_file(&path);
            }
            Ok(Box::new(app))
        }),
    )
}
