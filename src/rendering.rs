use crate::toc::heading_level_to_u8;
use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Search highlight state passed to block rendering.
pub struct HighlightState<'a> {
    pub offset: Option<usize>,
    pub query: &'a str,
    pub dark_mode: bool,
}

/// Render a block, using LayoutJob with highlighting for the match block,
/// or CommonMarkViewer for non-match blocks.
pub fn render_block(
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

pub fn draw_highlight_rect(ui: &egui::Ui, rect: egui::Rect, dark_mode: bool) {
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
pub fn append_with_highlight(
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
pub fn render_block_with_highlight(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn make_format() -> egui::TextFormat {
        egui::TextFormat {
            font_id: egui::FontId::proportional(14.0),
            color: egui::Color32::WHITE,
            ..Default::default()
        }
    }

    #[test]
    fn no_overlap_single_section() {
        let mut text = String::new();
        let mut sections = Vec::new();
        let fmt = make_format();
        let match_range = 100..105;
        append_with_highlight(
            &mut text,
            &mut sections,
            "hello",
            fmt,
            0..5,
            &match_range,
            egui::Color32::YELLOW,
        );
        assert_eq!(text, "hello");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].byte_range, 0..5);
    }

    #[test]
    fn full_overlap_highlighted() {
        let mut text = String::new();
        let mut sections = Vec::new();
        let fmt = make_format();
        let match_range = 0..5;
        append_with_highlight(
            &mut text,
            &mut sections,
            "hello",
            fmt,
            0..5,
            &match_range,
            egui::Color32::YELLOW,
        );
        assert_eq!(text, "hello");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].format.background, egui::Color32::YELLOW);
    }

    #[test]
    fn partial_overlap_splits_sections() {
        let mut text = String::new();
        let mut sections = Vec::new();
        let fmt = make_format();
        let match_range = 2..4;
        append_with_highlight(
            &mut text,
            &mut sections,
            "hello",
            fmt,
            0..5,
            &match_range,
            egui::Color32::YELLOW,
        );
        assert_eq!(text, "hello");
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].byte_range, 0..2);
        assert_eq!(sections[1].byte_range, 2..4);
        assert_eq!(sections[1].format.background, egui::Color32::YELLOW);
        assert_eq!(sections[2].byte_range, 4..5);
    }
}
