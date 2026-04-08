use crate::app::MarkdownReaderApp;
use eframe::egui;

impl MarkdownReaderApp {
    pub(crate) fn show_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui
                        .add(egui::Button::new("Open...").shortcut_text("Ctrl+O"))
                        .clicked()
                    {
                        ui.close_menu();
                        self.open_file_dialog();
                    }
                });

                ui.separator();

                let theme_label = if self.dark_mode { "Light" } else { "Dark" };
                if ui
                    .add(egui::Button::new(theme_label).shortcut_text("Ctrl+D"))
                    .clicked()
                {
                    self.toggle_theme(ctx);
                }

                ui.separator();

                if ui.button("-").clicked() {
                    self.set_zoom(self.zoom_level - 0.1);
                }
                ui.label(format!("{}%", (self.zoom_level / 1.5 * 100.0) as u32));
                if ui.button("+").clicked() {
                    self.set_zoom(self.zoom_level + 0.1);
                }

                ui.separator();

                let toc_label = if self.toc_visible { "Hide ToC" } else { "ToC" };
                if ui
                    .add(egui::Button::new(toc_label).shortcut_text("Ctrl+T"))
                    .clicked()
                {
                    self.toc_visible = !self.toc_visible;
                }

                ui.separator();

                let math_label = if self.math_enabled {
                    "Math: On"
                } else {
                    "Math: Off"
                };
                if ui.button(math_label).clicked() {
                    self.toggle_math();
                }

                ui.separator();

                let search_label = if self.search.visible {
                    "Hide Search"
                } else {
                    "Search"
                };
                if ui
                    .add(egui::Button::new(search_label).shortcut_text("Ctrl+F"))
                    .clicked()
                {
                    self.search.visible = !self.search.visible;
                    if !self.search.visible {
                        self.search.clear();
                    }
                }
            });
        });
    }
}
