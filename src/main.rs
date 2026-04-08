#![windows_subsystem = "windows"]

mod app;
mod math;
mod rendering;
mod search;
mod toc;
mod ui;

use eframe::egui;
use egui_commonmark::CommonMarkCache;
use std::path::PathBuf;
use crate::math::preprocess_math;
use crate::rendering::{HighlightState, render_block};
use crate::toc::{TocEntry, extract_toc, split_blocks};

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
        viewport: egui::ViewportBuilder::default()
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
            let mut app = MarkdownReaderApp::new(cc);
            if let Some(path) = initial_file {
                app.open_file(&path);
            }
            Ok(Box::new(app))
        }),
    )
}

struct MarkdownReaderApp {
    current_file: Option<PathBuf>,
    markdown_content: String,
    raw_content: String,
    cache: CommonMarkCache,
    dark_mode: bool,
    math_enabled: bool,
    search: crate::search::SearchState,
    zoom_level: f32,
    toc: Vec<TocEntry>,
    toc_visible: bool,
    scroll_to_index: Option<usize>,
    section_offsets: Vec<f32>,
    scroll_to_byte_offset: Option<usize>,
    last_content_height: f32,
}

impl MarkdownReaderApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Embed STIX Two Math (SIL OFL 1.1) as a fallback font for Unicode
        // math symbol coverage. The default egui font (NotoSans) lacks glyphs
        // for mathematical operators, arrows, Greek, combining chars, etc.
        // STIX Two Math also covers Superscripts/Subscripts and Spacing Modifier
        // Letters blocks, enabling Unicode super/subscript rendering.
        // This makes the binary fully self-contained — no system font dependency.
        let mut fonts = egui::FontDefinitions::default();
        let math_font = include_bytes!("../fonts/STIXTwoMath-Regular.otf");
        fonts.font_data.insert(
            "stix_math".into(),
            egui::FontData::from_static(math_font).into(),
        );
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.push("stix_math".into());
        }
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.push("stix_math".into());
        }
        cc.egui_ctx.set_fonts(fonts);

        let dark_mode = true;
        if dark_mode {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
        }
        cc.egui_ctx.style_mut(|style| {
            style.interaction.resize_grab_radius_side = 20.0;
        });
        Self {
            current_file: None,
            markdown_content: String::new(),
            raw_content: String::new(),
            cache: CommonMarkCache::default(),
            dark_mode,
            math_enabled: true,
            search: crate::search::SearchState::default(),
            zoom_level: 1.5,
            toc: Vec::new(),
            toc_visible: true,
            scroll_to_index: None,
            section_offsets: Vec::new(),
            scroll_to_byte_offset: None,
            last_content_height: 0.0,
        }
    }

    fn open_file(&mut self, path: &PathBuf) {
        match std::fs::read_to_string(path) {
            Ok(content) => {
                self.raw_content = content;
                self.markdown_content = if self.math_enabled {
                    preprocess_math(&self.raw_content)
                } else {
                    self.raw_content.clone()
                };
                self.toc = extract_toc(&self.markdown_content);
                self.current_file = Some(path.clone());
                self.cache = CommonMarkCache::default();
                self.search.invalidate_cache(&self.markdown_content);
                self.search.clear();
                self.section_offsets.clear();
                self.scroll_to_byte_offset = None;
            }
            Err(e) => {
                self.markdown_content = format!("**Error reading file:** {}", e);
                self.current_file = Some(path.clone());
                self.toc.clear();
            }
        }
    }

    fn open_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "txt"])
            .add_filter("All files", &["*"])
            .pick_file()
        {
            self.open_file(&path);
        }
    }

    fn title(&self) -> String {
        match &self.current_file {
            Some(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                format!("{} - FlatMark", name)
            }
            None => "FlatMark".to_string(),
        }
    }
}

impl eframe::App for MarkdownReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Update window title
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));

        // Handle dropped files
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

        // Apply zoom
        ctx.set_pixels_per_point(self.zoom_level);

        // Keyboard shortcuts
        let mut open_file = false;
        let old_zoom = self.zoom_level;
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
                self.dark_mode = !self.dark_mode;
                ctx.set_visuals(if self.dark_mode {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
            }
            if i.key_pressed(egui::Key::Escape) && self.search.visible {
                self.search.visible = false;
                self.search.clear();
            }
            // ToC toggle
            if i.modifiers.ctrl && i.key_pressed(egui::Key::T) {
                self.toc_visible = !self.toc_visible;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::M) && !self.raw_content.is_empty() {
                self.math_enabled = !self.math_enabled;
                self.markdown_content = if self.math_enabled {
                    preprocess_math(&self.raw_content)
                } else {
                    self.raw_content.clone()
                };
                self.search.invalidate_cache(&self.markdown_content);
                self.toc = extract_toc(&self.markdown_content);
                self.cache = CommonMarkCache::default();
                self.section_offsets.clear();
            }
            // Zoom shortcuts
            if i.modifiers.ctrl
                && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus))
            {
                self.zoom_level = (self.zoom_level + 0.1).min(4.0);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Minus) {
                self.zoom_level = (self.zoom_level - 0.1).max(0.5);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num0) {
                self.zoom_level = 1.5;
            }
            // Ctrl+scroll wheel zoom
            if i.modifiers.ctrl && i.raw_scroll_delta.y != 0.0 {
                let delta = i.raw_scroll_delta.y.signum() * 0.1;
                self.zoom_level = (self.zoom_level + delta).clamp(0.5, 4.0);
            }
        });
        if self.zoom_level != old_zoom {
            self.cache = CommonMarkCache::default();
        }
        if open_file {
            self.open_file_dialog();
        }

        // Top panel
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
                    self.dark_mode = !self.dark_mode;
                    ctx.set_visuals(if self.dark_mode {
                        egui::Visuals::dark()
                    } else {
                        egui::Visuals::light()
                    });
                }

                ui.separator();

                // Zoom controls
                if ui.button("-").clicked() {
                    self.zoom_level = (self.zoom_level - 0.1).max(0.5);
                    self.cache = CommonMarkCache::default();
                }
                ui.label(format!("{}%", (self.zoom_level / 1.5 * 100.0) as u32));
                if ui.button("+").clicked() {
                    self.zoom_level = (self.zoom_level + 0.1).min(4.0);
                    self.cache = CommonMarkCache::default();
                }

                ui.separator();

                // ToC toggle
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
                if ui.button(math_label).clicked() && !self.raw_content.is_empty() {
                    self.math_enabled = !self.math_enabled;
                    self.markdown_content = if self.math_enabled {
                        preprocess_math(&self.raw_content)
                    } else {
                        self.raw_content.clone()
                    };
                    self.search.invalidate_cache(&self.markdown_content);
                    self.toc = extract_toc(&self.markdown_content);
                    self.cache = CommonMarkCache::default();
                    self.section_offsets.clear();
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

        // Search bar
        if self.search.visible {
            egui::TopBottomPanel::top("search_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Find:");
                    let response = ui.text_edit_singleline(&mut self.search.query);

                    // Clear matches when query text changes so Enter re-searches
                    if response.changed() {
                        self.search.clear();
                    }

                    // Enter: first press searches, subsequent presses advance
                    let enter_pressed =
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if enter_pressed {
                        if self.search.matches.is_empty() {
                            self.search.update();
                            self.search.attempted = true;
                        } else {
                            self.search.current_match =
                                (self.search.current_match + 1) % self.search.matches.len();
                        }
                        self.scroll_to_byte_offset =
                            self.search.matches.get(self.search.current_match).copied();
                        response.request_focus();
                    }

                    // Go button: always triggers fresh search
                    if ui.button("Go").clicked() {
                        self.search.update();
                        self.search.attempted = true;
                        self.scroll_to_byte_offset =
                            self.search.matches.get(self.search.current_match).copied();
                    }

                    if !self.search.matches.is_empty() {
                        ui.label(format!(
                            "{}/{}",
                            self.search.current_match + 1,
                            self.search.matches.len()
                        ));

                        if ui.button("Prev").clicked() {
                            if self.search.current_match == 0 {
                                self.search.current_match = self.search.matches.len() - 1;
                            } else {
                                self.search.current_match -= 1;
                            }
                            self.scroll_to_byte_offset =
                                self.search.matches.get(self.search.current_match).copied();
                        }
                        if ui.button("Next").clicked() {
                            self.search.current_match =
                                (self.search.current_match + 1) % self.search.matches.len();
                            self.scroll_to_byte_offset =
                                self.search.matches.get(self.search.current_match).copied();
                        }
                    } else if self.search.attempted {
                        ui.label("No matches");
                    }

                    // Context snippet around current match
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

        // Table of contents sidebar
        if self.toc_visible && !self.toc.is_empty() {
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
                                let response = ui
                                    .add(egui::Label::new(text).wrap().sense(egui::Sense::click()));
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

        // Central panel with markdown content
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
                // No headings — render as single block
                let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);

                if let Some(byte_off) = self.scroll_to_byte_offset.take() {
                    let fraction = byte_off as f32 / self.markdown_content.len().max(1) as f32;
                    let target = fraction * self.last_content_height;
                    scroll_area = scroll_area.vertical_scroll_offset(target);
                }

                let hl = HighlightState {
                    offset: if self.search.matches.is_empty() {
                        None
                    } else {
                        Some(self.search.matches[self.search.current_match])
                    },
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
            } else {
                // Split markdown into sections at heading boundaries and render
                // each separately so we can scroll to specific headings.
                let offsets: Vec<usize> = self.toc.iter().map(|e| e.byte_offset).collect();

                // Build scroll area — search scroll or ToC scroll
                let mut scroll_area = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt("content_scroll");

                // Search scroll takes priority over ToC scroll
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
                    offset: if self.search.matches.is_empty() {
                        None
                    } else {
                        Some(self.search.matches[self.search.current_match])
                    },
                    query: &self.search.query,
                    dark_mode: self.dark_mode,
                };
                let content_len = self.markdown_content.len();

                let output = scroll_area.show(ui, |ui| {
                    ui.add_space(8.0);

                    // Content before first heading (if any)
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

                    // Each heading section — split into blocks for accurate highlighting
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

                // Track content height for search scroll
                self.last_content_height = output.content_size.y;

                // Update stored offsets: content-relative Y for each section
                let inner_top = output.inner_rect.top();
                let current_scroll = output.state.offset.y;
                self.section_offsets = output
                    .inner
                    .iter()
                    .map(|rect| rect.top() - inner_top + current_scroll)
                    .collect();
            }
        });
    }
}
