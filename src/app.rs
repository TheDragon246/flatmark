use eframe::egui;
use egui_commonmark::CommonMarkCache;
use std::path::{Path, PathBuf};

use crate::math::preprocess_math;
use crate::search::SearchState;
use crate::toc::{TocEntry, extract_toc};

pub struct MarkdownReaderApp {
    pub current_file: Option<PathBuf>,
    pub markdown_content: String,
    pub raw_content: String,
    pub cache: CommonMarkCache,
    pub dark_mode: bool,
    pub math_enabled: bool,
    pub zoom_level: f32,
    pub toc: Vec<TocEntry>,
    pub toc_visible: bool,
    pub scroll_to_index: Option<usize>,
    pub section_offsets: Vec<f32>,
    pub scroll_to_byte_offset: Option<usize>,
    pub last_content_height: f32,
    pub search: SearchState,
}

impl MarkdownReaderApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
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
            zoom_level: 1.5,
            toc: Vec::new(),
            toc_visible: true,
            scroll_to_index: None,
            section_offsets: Vec::new(),
            scroll_to_byte_offset: None,
            last_content_height: 0.0,
            search: SearchState::default(),
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        match std::fs::read_to_string(path) {
            Ok(content) => {
                self.raw_content = content;
                self.markdown_content = if self.math_enabled {
                    preprocess_math(&self.raw_content)
                } else {
                    self.raw_content.clone()
                };
                self.toc = extract_toc(&self.markdown_content);
                self.current_file = Some(path.to_path_buf());
                self.cache = CommonMarkCache::default();
                self.search.clear();
                self.search.invalidate_cache(&self.markdown_content);
                self.section_offsets.clear();
                self.scroll_to_byte_offset = None;
            }
            Err(e) => {
                self.markdown_content = format!("**Error reading file:** {}", e);
                self.current_file = Some(path.to_path_buf());
                self.toc.clear();
            }
        }
    }

    pub fn open_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "txt"])
            .add_filter("All files", &["*"])
            .pick_file()
        {
            self.open_file(&path);
        }
    }

    /// Deduplicated math toggle (was duplicated in keyboard handler + toolbar button)
    pub fn toggle_math(&mut self) {
        if self.raw_content.is_empty() {
            return;
        }
        self.math_enabled = !self.math_enabled;
        self.markdown_content = if self.math_enabled {
            preprocess_math(&self.raw_content)
        } else {
            self.raw_content.clone()
        };
        self.toc = extract_toc(&self.markdown_content);
        self.cache = CommonMarkCache::default();
        self.search.invalidate_cache(&self.markdown_content);
        self.section_offsets.clear();
    }

    /// Deduplicated theme toggle (was duplicated in keyboard handler + toolbar button)
    pub fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.dark_mode = !self.dark_mode;
        ctx.set_visuals(if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
    }

    /// Deduplicated zoom setter with clamping and cache invalidation
    pub fn set_zoom(&mut self, new_zoom: f32) {
        let clamped = new_zoom.clamp(0.5, 4.0);
        if clamped != self.zoom_level {
            self.zoom_level = clamped;
            self.cache = CommonMarkCache::default();
        }
    }

    pub fn title(&self) -> String {
        match &self.current_file {
            Some(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                format!("{} - FlatMark", name)
            }
            None => "FlatMark".to_string(),
        }
    }
}
