#![windows_subsystem = "windows"]

mod app;
mod math;
mod rendering;
mod search;
mod toc;
mod ui;

use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::path::PathBuf;
use crate::math::latex_to_unicode;

struct TocEntry {
    title: String,
    level: u8,
    byte_offset: usize,
}

fn heading_level_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Search highlight state passed to block rendering.
struct HighlightState<'a> {
    offset: Option<usize>,
    query: &'a str,
    dark_mode: bool,
}

/// Render a block, using LayoutJob with highlighting for the match block,
/// or CommonMarkViewer for non-match blocks.
fn render_block(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    block_text: &str,
    cache: &mut CommonMarkCache,
    block_abs_start: usize,
    hl: &HighlightState<'_>,
) {
    let block_abs_end = block_abs_start + block_text.len();
    let is_match = hl
        .offset
        .is_some_and(|off| off >= block_abs_start && off < block_abs_end);

    if is_match {
        let match_off = hl.offset.unwrap();
        let rendered = ui.push_id(id, |ui| {
            render_block_with_highlight(
                ui,
                block_text,
                match_off - block_abs_start,
                hl.query.len(),
                hl.dark_mode,
            )
        });
        if !rendered.inner {
            let resp = ui.push_id("fb", |ui| {
                CommonMarkViewer::new().show(ui, cache, block_text);
            });
            draw_highlight_rect(ui, resp.response.rect, hl.dark_mode);
        }
    } else {
        ui.push_id(id, |ui| {
            CommonMarkViewer::new().show(ui, cache, block_text);
        });
    }
}

fn extract_toc(markdown: &str) -> Vec<TocEntry> {
    let parser = Parser::new_ext(markdown, Options::all()).into_offset_iter();
    let mut entries = Vec::new();
    let mut in_heading = false;
    let mut current_level = 0u8;
    let mut current_title = String::new();
    let mut current_offset = 0usize;

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                in_heading = true;
                current_offset = range.start;
                current_level = heading_level_to_u8(level);
                current_title.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                in_heading = false;
                if !current_title.is_empty() {
                    entries.push(TocEntry {
                        title: current_title.clone(),
                        level: current_level,
                        byte_offset: current_offset,
                    });
                }
            }
            Event::Text(text) | Event::Code(text) if in_heading => {
                current_title.push_str(&text);
            }
            _ => {}
        }
    }
    entries
}

/// Split markdown into blocks at paragraph boundaries (`\n\n`), respecting code fences.
/// Returns `(byte_offset, block_text)` pairs where offset is relative to the input.
fn split_blocks(text: &str) -> Vec<(usize, &str)> {
    let mut blocks = Vec::new();
    let mut start = 0;
    let mut in_fence = false;
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Detect code fence at start of line
        if i == 0 || bytes[i - 1] == b'\n' {
            let rest = &text[i..];
            if rest.starts_with("```") || rest.starts_with("~~~") {
                in_fence = !in_fence;
            }
        }

        // Detect paragraph break (\n\n) outside code fences
        if !in_fence && bytes[i] == b'\n' && i + 1 < len && bytes[i + 1] == b'\n' {
            if start <= i {
                let block = &text[start..i + 1];
                if !block.trim().is_empty() {
                    blocks.push((start, block));
                }
            }
            // Skip consecutive blank lines
            i += 1;
            while i < len && bytes[i] == b'\n' {
                i += 1;
            }
            start = i;
            continue;
        }

        i += 1;
    }

    // Remaining content
    if start < len {
        let block = &text[start..];
        if !block.trim().is_empty() {
            blocks.push((start, block));
        }
    }

    if blocks.is_empty() && !text.trim().is_empty() {
        blocks.push((0, text));
    }

    blocks
}

fn draw_highlight_rect(ui: &egui::Ui, rect: egui::Rect, dark_mode: bool) {
    let bg = if dark_mode {
        egui::Color32::from_rgba_unmultiplied(255, 200, 0, 40)
    } else {
        egui::Color32::from_rgba_unmultiplied(255, 165, 0, 55)
    };
    ui.painter().rect_filled(rect, 2.0, bg);
    let bar = egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.top()),
        egui::pos2(rect.left() + 4.0, rect.bottom()),
    );
    let accent = if dark_mode {
        egui::Color32::from_rgb(255, 200, 0)
    } else {
        egui::Color32::from_rgb(255, 140, 0)
    };
    ui.painter().rect_filled(bar, 0.0, accent);
}

/// Append text to a LayoutJob, splitting at match boundaries to add highlight background.
fn append_with_highlight(
    text: &mut String,
    sections: &mut Vec<egui::text::LayoutSection>,
    content: &str,
    base_format: egui::TextFormat,
    source_range: std::ops::Range<usize>,
    match_range: &std::ops::Range<usize>,
    highlight_bg: egui::Color32,
) {
    let start = text.len();
    text.push_str(content);
    let end = text.len();

    if match_range.start < source_range.end && match_range.end > source_range.start {
        let ov_start = match_range.start.max(source_range.start);
        let ov_end = match_range.end.min(source_range.end);
        let plain_hl_start = start + (ov_start - source_range.start).min(content.len());
        let plain_hl_end = start + (ov_end - source_range.start).min(content.len());

        if start < plain_hl_start {
            sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: start..plain_hl_start,
                format: base_format.clone(),
            });
        }
        let mut hl_fmt = base_format.clone();
        hl_fmt.background = highlight_bg;
        if plain_hl_start < plain_hl_end {
            sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: plain_hl_start..plain_hl_end,
                format: hl_fmt,
            });
        }
        if plain_hl_end < end {
            sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: plain_hl_end..end,
                format: base_format,
            });
        }
    } else {
        sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: start..end,
            format: base_format,
        });
    }
}

/// Render a markdown block using egui LayoutJob with inline highlight on the match.
/// Returns false if the block contains unsupported elements (tables, code blocks, lists)
/// and the caller should fall back to CommonMarkViewer + block-level highlight.
fn render_block_with_highlight(
    ui: &mut egui::Ui,
    block_text: &str,
    match_pos: usize,
    query_len: usize,
    dark_mode: bool,
) -> bool {
    // Bail on elements that need CommonMarkViewer's complex rendering
    let trimmed = block_text.trim_start();
    if trimmed.starts_with('|') || trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return false;
    }

    let text_color = ui.visuals().text_color();
    let body_font = egui::TextStyle::Body.resolve(ui.style());
    let heading_font = egui::TextStyle::Heading.resolve(ui.style());
    let mono_font = egui::TextStyle::Monospace.resolve(ui.style());
    let available_width = ui.available_width();
    let highlight_bg = if dark_mode {
        egui::Color32::from_rgba_unmultiplied(255, 200, 0, 100)
    } else {
        egui::Color32::from_rgba_unmultiplied(255, 165, 0, 120)
    };
    let match_range = match_pos..match_pos + query_len;

    let mut heading_level: u8 = 0;
    let mut is_emphasis = false;
    let mut elem_text = String::new();
    let mut elem_sections: Vec<egui::text::LayoutSection> = Vec::new();

    let mut flush_element = |text: &mut String, sections: &mut Vec<egui::text::LayoutSection>| {
        if !text.is_empty() {
            let job = egui::text::LayoutJob {
                text: std::mem::take(text),
                sections: std::mem::take(sections),
                wrap: egui::text::TextWrapping {
                    max_width: available_width,
                    ..Default::default()
                },
                ..Default::default()
            };
            ui.label(job);
        }
    };

    let parser = Parser::new_ext(block_text, Options::all()).into_offset_iter();

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                heading_level = heading_level_to_u8(level);
            }
            Event::End(TagEnd::Heading(_)) => {
                flush_element(&mut elem_text, &mut elem_sections);
                heading_level = 0;
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => {
                flush_element(&mut elem_text, &mut elem_sections);
            }
            // TODO: apply bold styling when egui adds TextFormat::bold support
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => {}
            Event::Start(Tag::Emphasis) => is_emphasis = true,
            Event::End(TagEnd::Emphasis) => is_emphasis = false,
            // Bail on complex block elements
            Event::Start(Tag::Table(_) | Tag::CodeBlock(_) | Tag::BlockQuote(_) | Tag::List(_)) => {
                return false;
            }
            Event::Text(t) => {
                let font = if heading_level > 0 {
                    let scale = match heading_level {
                        1 => 1.0,
                        2 => 0.8,
                        3 => 0.65,
                        _ => 0.55,
                    };
                    egui::FontId::new(heading_font.size * scale, heading_font.family.clone())
                } else {
                    body_font.clone()
                };
                let fmt = egui::TextFormat {
                    font_id: font,
                    color: text_color,
                    italics: is_emphasis,
                    ..Default::default()
                };
                append_with_highlight(
                    &mut elem_text,
                    &mut elem_sections,
                    &t,
                    fmt,
                    range.clone(),
                    &match_range,
                    highlight_bg,
                );
            }
            Event::Code(c) => {
                // range includes backticks; find where content actually starts
                let src = &block_text[range.start..range.end];
                let content_off = src.find(c.as_ref()).unwrap_or(0);
                let content_range =
                    (range.start + content_off)..(range.start + content_off + c.len());
                let fmt = egui::TextFormat {
                    font_id: mono_font.clone(),
                    color: text_color,
                    background: egui::Color32::from_gray(if dark_mode { 50 } else { 230 }),
                    ..Default::default()
                };
                append_with_highlight(
                    &mut elem_text,
                    &mut elem_sections,
                    &c,
                    fmt,
                    content_range,
                    &match_range,
                    highlight_bg,
                );
            }
            Event::SoftBreak => {
                let start = elem_text.len();
                elem_text.push(' ');
                elem_sections.push(egui::text::LayoutSection {
                    leading_space: 0.0,
                    byte_range: start..elem_text.len(),
                    format: egui::TextFormat {
                        font_id: body_font.clone(),
                        color: text_color,
                        ..Default::default()
                    },
                });
            }
            Event::HardBreak => {
                let start = elem_text.len();
                elem_text.push('\n');
                elem_sections.push(egui::text::LayoutSection {
                    leading_space: 0.0,
                    byte_range: start..elem_text.len(),
                    format: egui::TextFormat {
                        font_id: body_font.clone(),
                        color: text_color,
                        ..Default::default()
                    },
                });
            }
            _ => {}
        }
    }

    flush_element(&mut elem_text, &mut elem_sections);
    true
}

/// Pre-process markdown: replace `$...$` and `$$...$$` with unicode-approximated text.
/// Skips code spans (backticks) and fenced code blocks. Respects escaped `\$`.
fn preprocess_math(markdown: &str) -> String {
    let chars: Vec<char> = markdown.chars().collect();
    let len = chars.len();
    let mut result = String::with_capacity(markdown.len());
    let mut i = 0;

    while i < len {
        // --- Skip fenced code blocks (``` or ~~~) ---
        if (chars[i] == '`' || chars[i] == '~')
            && i + 2 < len
            && chars[i + 1] == chars[i]
            && chars[i + 2] == chars[i]
        {
            let fence_char = chars[i];
            let mut fence_len = 0;
            while i + fence_len < len && chars[i + fence_len] == fence_char {
                fence_len += 1;
            }
            // Copy opening fence + rest of line
            for j in 0..fence_len {
                result.push(chars[i + j]);
            }
            i += fence_len;
            while i < len && chars[i] != '\n' {
                result.push(chars[i]);
                i += 1;
            }
            if i < len {
                result.push('\n');
                i += 1;
            }
            // Copy until closing fence
            loop {
                if i >= len {
                    break;
                }
                let mut cl = 0;
                while i + cl < len && chars[i + cl] == fence_char {
                    cl += 1;
                }
                if cl >= fence_len {
                    for _ in 0..cl {
                        result.push(fence_char);
                    }
                    i += cl;
                    while i < len && chars[i] != '\n' {
                        result.push(chars[i]);
                        i += 1;
                    }
                    if i < len {
                        result.push('\n');
                        i += 1;
                    }
                    break;
                }
                while i < len && chars[i] != '\n' {
                    result.push(chars[i]);
                    i += 1;
                }
                if i < len {
                    result.push('\n');
                    i += 1;
                }
            }
            continue;
        }

        // --- Skip inline code spans ---
        if chars[i] == '`' {
            let mut tick_len = 0;
            while i + tick_len < len && chars[i + tick_len] == '`' {
                tick_len += 1;
            }
            // Push opening backticks
            for _ in 0..tick_len {
                result.push('`');
            }
            let content_start = i + tick_len;
            i = content_start;
            // Find matching closing backticks
            let mut found = false;
            while i < len {
                if chars[i] == '`' {
                    let mut cl = 0;
                    while i + cl < len && chars[i + cl] == '`' {
                        cl += 1;
                    }
                    if cl == tick_len {
                        // Copy content + closing backticks
                        for ch in &chars[content_start..i] {
                            result.push(*ch);
                        }
                        for _ in 0..cl {
                            result.push('`');
                        }
                        i += cl;
                        found = true;
                        break;
                    }
                    i += cl;
                } else {
                    i += 1;
                }
            }
            if !found {
                for ch in &chars[content_start..len] {
                    result.push(*ch);
                }
                i = len;
            }
            continue;
        }

        // --- Skip escaped \$ ---
        if chars[i] == '\\' && i + 1 < len && chars[i + 1] == '$' {
            result.push('$');
            i += 2;
            continue;
        }

        // --- Display math $$...$$ ---
        if chars[i] == '$' && i + 1 < len && chars[i + 1] == '$' {
            let start = i + 2;
            let mut j = start;
            let mut found = false;
            while j + 1 < len {
                if chars[j] == '$' && chars[j + 1] == '$' {
                    let math: String = chars[start..j].iter().collect();
                    let converted = latex_to_unicode(math.trim());
                    result.push('\n');
                    result.push_str(&converted);
                    result.push('\n');
                    i = j + 2;
                    found = true;
                    break;
                }
                j += 1;
            }
            if !found {
                result.push('$');
                result.push('$');
                i = start;
            }
            continue;
        }

        // --- Inline math $...$ ---
        if chars[i] == '$' && i + 1 < len && chars[i + 1] != ' ' && chars[i + 1] != '\n' {
            let start = i + 1;
            let mut j = start;
            let mut found = false;
            while j < len && chars[j] != '\n' {
                if chars[j] == '$' && j > start && chars[j - 1] != ' ' {
                    let math: String = chars[start..j].iter().collect();
                    let converted = latex_to_unicode(&math);
                    result.push_str(&converted);
                    i = j + 1;
                    found = true;
                    break;
                }
                j += 1;
            }
            if !found {
                result.push('$');
                i = start;
            }
            continue;
        }

        result.push(chars[i]);
        i += 1;
    }

    result
}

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
    search_query: String,
    search_visible: bool,
    search_matches: Vec<usize>,
    current_match: usize,
    search_attempted: bool,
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
            search_query: String::new(),
            search_visible: false,
            search_matches: Vec::new(),
            current_match: 0,
            search_attempted: false,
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
                self.clear_search();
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

    fn clear_search(&mut self) {
        self.search_matches.clear();
        self.current_match = 0;
        self.search_attempted = false;
    }

    fn update_search(&mut self) {
        self.search_matches.clear();
        self.current_match = 0;
        if self.search_query.is_empty() {
            return;
        }
        let query_lower = self.search_query.to_lowercase();
        let content_lower = self.markdown_content.to_lowercase();
        let mut start = 0;
        while let Some(pos) = content_lower[start..].find(&query_lower) {
            self.search_matches.push(start + pos);
            start += pos + query_lower.len();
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
                self.search_visible = !self.search_visible;
                if !self.search_visible {
                    self.clear_search();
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
            if i.key_pressed(egui::Key::Escape) && self.search_visible {
                self.search_visible = false;
                self.clear_search();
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
                    self.toc = extract_toc(&self.markdown_content);
                    self.cache = CommonMarkCache::default();
                    self.section_offsets.clear();
                }

                ui.separator();

                let search_label = if self.search_visible {
                    "Hide Search"
                } else {
                    "Search"
                };
                if ui
                    .add(egui::Button::new(search_label).shortcut_text("Ctrl+F"))
                    .clicked()
                {
                    self.search_visible = !self.search_visible;
                    if !self.search_visible {
                        self.clear_search();
                    }
                }
            });
        });

        // Search bar
        if self.search_visible {
            egui::TopBottomPanel::top("search_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Find:");
                    let response = ui.text_edit_singleline(&mut self.search_query);

                    // Clear matches when query text changes so Enter re-searches
                    if response.changed() {
                        self.clear_search();
                    }

                    // Enter: first press searches, subsequent presses advance
                    let enter_pressed =
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if enter_pressed {
                        if self.search_matches.is_empty() {
                            self.update_search();
                            self.search_attempted = true;
                        } else {
                            self.current_match =
                                (self.current_match + 1) % self.search_matches.len();
                        }
                        self.scroll_to_byte_offset =
                            self.search_matches.get(self.current_match).copied();
                        response.request_focus();
                    }

                    // Go button: always triggers fresh search
                    if ui.button("Go").clicked() {
                        self.update_search();
                        self.search_attempted = true;
                        self.scroll_to_byte_offset =
                            self.search_matches.get(self.current_match).copied();
                    }

                    if !self.search_matches.is_empty() {
                        ui.label(format!(
                            "{}/{}",
                            self.current_match + 1,
                            self.search_matches.len()
                        ));

                        if ui.button("Prev").clicked() {
                            if self.current_match == 0 {
                                self.current_match = self.search_matches.len() - 1;
                            } else {
                                self.current_match -= 1;
                            }
                            self.scroll_to_byte_offset =
                                self.search_matches.get(self.current_match).copied();
                        }
                        if ui.button("Next").clicked() {
                            self.current_match =
                                (self.current_match + 1) % self.search_matches.len();
                            self.scroll_to_byte_offset =
                                self.search_matches.get(self.current_match).copied();
                        }
                    } else if self.search_attempted {
                        ui.label("No matches");
                    }

                    // Context snippet around current match
                    if !self.search_matches.is_empty() {
                        let pos = self.search_matches[self.current_match];
                        let content = &self.markdown_content;
                        let start = content.floor_char_boundary(pos.saturating_sub(25));
                        let end = content.ceil_char_boundary(
                            (pos + self.search_query.len() + 25).min(content.len()),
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
                    offset: if self.search_matches.is_empty() {
                        None
                    } else {
                        Some(self.search_matches[self.current_match])
                    },
                    query: &self.search_query,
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
                    offset: if self.search_matches.is_empty() {
                        None
                    } else {
                        Some(self.search_matches[self.current_match])
                    },
                    query: &self.search_query,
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
