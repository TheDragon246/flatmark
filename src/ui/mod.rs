mod content;
mod search_bar;
mod toc_panel;
mod top_bar;

use crate::app::MarkdownReaderApp;
use eframe::egui;
use std::path::PathBuf;

impl eframe::App for MarkdownReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
        self.handle_dropped_files(ctx);
        ctx.set_pixels_per_point(self.zoom_level);
        self.handle_input(ctx);
        self.show_top_bar(ctx);
        self.show_search_bar(ctx);
        self.show_toc_panel(ctx);
        self.show_content(ctx);
    }
}

impl MarkdownReaderApp {
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.open_file(&path);
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let mut open_file = false;
        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::O) {
                open_file = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::F) {
                self.search.visible = !self.search.visible;
                if !self.search.visible {
                    self.search.clear();
                }
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::D) {
                self.toggle_theme(ctx);
            }
            if i.key_pressed(egui::Key::Escape) && self.search.visible {
                self.search.visible = false;
                self.search.clear();
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::T) {
                self.toc_visible = !self.toc_visible;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::M) {
                self.toggle_math();
            }
            if i.modifiers.ctrl
                && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus))
            {
                self.set_zoom(self.zoom_level + 0.1);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Minus) {
                self.set_zoom(self.zoom_level - 0.1);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num0) {
                self.set_zoom(1.5);
            }
            if i.modifiers.ctrl && i.raw_scroll_delta.y != 0.0 {
                let delta = i.raw_scroll_delta.y.signum() * 0.1;
                self.set_zoom(self.zoom_level + delta);
            }
        });
        if open_file {
            self.open_file_dialog();
        }
    }
}
