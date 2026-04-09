use crate::app::MarkdownReaderApp;
use crate::rendering::{HighlightState, render_block};
use crate::toc::split_blocks;
use eframe::egui;

impl MarkdownReaderApp {
    pub(crate) fn show_content(&mut self, ctx: &egui::Context) {
        let scroll_target = self.scroll_to_index.take();
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.markdown_content.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.heading("FlatMark");
                    ui.add_space(10.0);
                    ui.label("Drop a .md file here or press Ctrl+O to open");
                });
            } else if self.toc.is_empty() {
                self.show_content_no_toc(ui);
            } else {
                self.show_content_with_toc(ui, scroll_target);
            }
        });
    }

    fn show_content_no_toc(&mut self, ui: &mut egui::Ui) {
        let mut scroll_area =
            egui::ScrollArea::both().auto_shrink([false, false]);

        if let Some(byte_off) = self.scroll_to_byte_offset.take() {
            let fraction = byte_off as f32 / self.markdown_content.len().max(1) as f32;
            let target = fraction * self.last_content_height;
            scroll_area = scroll_area.vertical_scroll_offset(target);
        }

        let hl = HighlightState {
            offset: self.search.current_offset(),
            query: &self.search.query,
            dark_mode: self.dark_mode,
        };

        let output = scroll_area.show(ui, |ui| {
            ui.add_space(8.0);
            let blocks = split_blocks(&self.markdown_content);
            for (j, &(block_offset, block_text)) in blocks.iter().enumerate() {
                render_block(ui, j, block_text, &mut self.cache, block_offset, &hl);
            }
            ui.add_space(40.0);
        });
        self.last_content_height = output.content_size.y;
    }

    fn show_content_with_toc(&mut self, ui: &mut egui::Ui, scroll_target: Option<usize>) {
        let offsets: Vec<usize> = self.toc.iter().map(|e| e.byte_offset).collect();

        let mut scroll_area = egui::ScrollArea::both()
            .auto_shrink([false, false])
            .id_salt("content_scroll");

        if let Some(byte_off) = self.scroll_to_byte_offset.take() {
            let fraction = byte_off as f32 / self.markdown_content.len().max(1) as f32;
            let target = fraction * self.last_content_height;
            scroll_area = scroll_area.vertical_scroll_offset(target);
        } else if let Some(idx) = scroll_target
            && idx < self.section_offsets.len()
        {
            scroll_area = scroll_area.vertical_scroll_offset(self.section_offsets[idx]);
        }

        let hl = HighlightState {
            offset: self.search.current_offset(),
            query: &self.search.query,
            dark_mode: self.dark_mode,
        };
        let content_len = self.markdown_content.len();

        let output = scroll_area.show(ui, |ui| {
            ui.add_space(8.0);

            if offsets[0] > 0 {
                let preamble = &self.markdown_content[..offsets[0]];
                if !preamble.trim().is_empty() {
                    let blocks = split_blocks(preamble);
                    for (j, &(block_offset, block_text)) in blocks.iter().enumerate() {
                        render_block(
                            ui,
                            format!("pre_b{}", j),
                            block_text,
                            &mut self.cache,
                            block_offset,
                            &hl,
                        );
                    }
                }
            }

            let mut section_rects = Vec::with_capacity(offsets.len());
            for i in 0..offsets.len() {
                let sec_start = offsets[i];
                let sec_end = if i + 1 < offsets.len() {
                    offsets[i + 1]
                } else {
                    content_len
                };
                let section = &self.markdown_content[sec_start..sec_end];

                let response = ui.push_id(format!("section_{}", i), |ui| {
                    let blocks = split_blocks(section);
                    for (j, &(block_offset, block_text)) in blocks.iter().enumerate() {
                        render_block(
                            ui,
                            j,
                            block_text,
                            &mut self.cache,
                            sec_start + block_offset,
                            &hl,
                        );
                    }
                });

                section_rects.push(response.response.rect);
            }

            ui.add_space(40.0);
            section_rects
        });

        self.last_content_height = output.content_size.y;

        let inner_top = output.inner_rect.top();
        let current_scroll = output.state.offset.y;
        self.section_offsets = output
            .inner
            .iter()
            .map(|rect| rect.top() - inner_top + current_scroll)
            .collect();
    }
}
