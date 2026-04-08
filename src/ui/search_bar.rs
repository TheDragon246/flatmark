use crate::app::MarkdownReaderApp;
use eframe::egui;

impl MarkdownReaderApp {
    pub(crate) fn show_search_bar(&mut self, ctx: &egui::Context) {
        if !self.search.visible {
            return;
        }
        egui::TopBottomPanel::top("search_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Find:");
                let response = ui.text_edit_singleline(&mut self.search.query);

                if response.changed() {
                    self.search.clear();
                }

                let enter_pressed =
                    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter_pressed {
                    if self.search.matches.is_empty() {
                        self.search.update();
                        self.search.attempted = true;
                    } else {
                        self.scroll_to_byte_offset = self.search.next();
                    }
                    if self.scroll_to_byte_offset.is_none() {
                        self.scroll_to_byte_offset = self.search.current_offset();
                    }
                    response.request_focus();
                }

                if ui.button("Go").clicked() {
                    self.search.update();
                    self.search.attempted = true;
                    self.scroll_to_byte_offset = self.search.current_offset();
                }

                if !self.search.matches.is_empty() {
                    ui.label(format!(
                        "{}/{}",
                        self.search.current_match + 1,
                        self.search.matches.len()
                    ));

                    if ui.button("Prev").clicked() {
                        self.scroll_to_byte_offset = self.search.prev();
                    }
                    if ui.button("Next").clicked() {
                        self.scroll_to_byte_offset = self.search.next();
                    }
                } else if self.search.attempted {
                    ui.label("No matches");
                }

                if !self.search.matches.is_empty() {
                    let pos = self.search.matches[self.search.current_match];
                    let content = &self.markdown_content;
                    let start = content.floor_char_boundary(pos.saturating_sub(25));
                    let end = content.ceil_char_boundary(
                        (pos + self.search.query.len() + 25).min(content.len()),
                    );
                    let snippet = content[start..end].replace('\n', " ");
                    let prefix = if start > 0 { "..." } else { "" };
                    let suffix = if end < content.len() { "..." } else { "" };
                    ui.label(format!("{}{}{}", prefix, snippet.trim(), suffix));
                }

                if !enter_pressed {
                    response.request_focus();
                }
            });
        });
    }
}
