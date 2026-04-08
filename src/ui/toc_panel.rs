use crate::app::MarkdownReaderApp;
use eframe::egui;

impl MarkdownReaderApp {
    pub(crate) fn show_toc_panel(&mut self, ctx: &egui::Context) {
        if !self.toc_visible || self.toc.is_empty() {
            return;
        }

        let mut clicked_index: Option<usize> = None;

        egui::SidePanel::left("toc_panel")
            .resizable(true)
            .default_width(200.0)
            .width_range(80.0..=800.0)
            .show(ctx, |ui| {
                ui.heading("Contents");
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, entry) in self.toc.iter().enumerate() {
                        let indent = (entry.level.saturating_sub(1) as f32) * 12.0;
                        let margin = egui::Margin {
                            left: indent,
                            right: 0.0,
                            top: 0.0,
                            bottom: 0.0,
                        };
                        egui::Frame::none().inner_margin(margin).show(ui, |ui| {
                            let text = match entry.level {
                                1 => egui::RichText::new(&entry.title).strong(),
                                2 => egui::RichText::new(&entry.title),
                                _ => egui::RichText::new(&entry.title).small(),
                            };
                            let response =
                                ui.add(egui::Label::new(text).wrap().sense(egui::Sense::click()));
                            if response.clicked() {
                                clicked_index = Some(i);
                            }
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                        });
                    }
                });
            });

        if let Some(idx) = clicked_index {
            self.scroll_to_index = Some(idx);
        }
    }
}
