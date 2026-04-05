#![windows_subsystem = "windows"]

use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::path::PathBuf;

struct TocEntry {
    title: String,
    level: u8,
    byte_offset: usize,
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
                current_level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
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
    let mut _is_strong = false;
    let mut is_emphasis = false;
    let mut elem_text = String::new();
    let mut elem_sections: Vec<egui::text::LayoutSection> = Vec::new();

    let parser = Parser::new_ext(block_text, Options::all()).into_offset_iter();

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                heading_level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
            }
            Event::End(TagEnd::Heading(_)) => {
                if !elem_text.is_empty() {
                    let job = egui::text::LayoutJob {
                        text: std::mem::take(&mut elem_text),
                        sections: std::mem::take(&mut elem_sections),
                        wrap: egui::text::TextWrapping {
                            max_width: available_width,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    ui.label(job);
                }
                heading_level = 0;
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => {
                if !elem_text.is_empty() {
                    let job = egui::text::LayoutJob {
                        text: std::mem::take(&mut elem_text),
                        sections: std::mem::take(&mut elem_sections),
                        wrap: egui::text::TextWrapping {
                            max_width: available_width,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    ui.label(job);
                }
            }
            Event::Start(Tag::Strong) => _is_strong = true,
            Event::End(TagEnd::Strong) => _is_strong = false,
            Event::Start(Tag::Emphasis) => is_emphasis = true,
            Event::End(TagEnd::Emphasis) => is_emphasis = false,
            // Bail on complex block elements
            Event::Start(
                Tag::Table(_) | Tag::CodeBlock(_) | Tag::BlockQuote(_) | Tag::List(_),
            ) => return false,
            Event::Text(t) => {
                let font = if heading_level > 0 {
                    let scale = match heading_level {
                        1 => 1.0,
                        2 => 0.8,
                        3 => 0.65,
                        _ => 0.55,
                    };
                    egui::FontId::new(
                        heading_font.size * scale,
                        heading_font.family.clone(),
                    )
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

    // Flush remaining
    if !elem_text.is_empty() {
        let job = egui::text::LayoutJob {
            text: elem_text,
            sections: elem_sections,
            wrap: egui::text::TextWrapping {
                max_width: available_width,
                ..Default::default()
            },
            ..Default::default()
        };
        ui.label(job);
    }

    true
}

// --- Math preprocessing: LaTeX → Unicode approximation ---

fn to_superscript(c: char) -> Option<char> {
    // Only characters confirmed present in STIX Two Math's cmap.
    // Digits from Superscripts block, select letters from Spacing Modifier
    // Letters block, operators from Superscripts block.
    match c {
        '0' => Some('⁰'),
        '1' => Some('¹'),
        '2' => Some('²'),
        '3' => Some('³'),
        '4' => Some('⁴'),
        '5' => Some('⁵'),
        '6' => Some('⁶'),
        '7' => Some('⁷'),
        '8' => Some('⁸'),
        '9' => Some('⁹'),
        'h' => Some('ʰ'),
        'i' => Some('ⁱ'),
        'j' => Some('ʲ'),
        'l' => Some('ˡ'),
        'n' => Some('ⁿ'),
        'r' => Some('ʳ'),
        's' => Some('ˢ'),
        'w' => Some('ʷ'),
        'x' => Some('ˣ'),
        'y' => Some('ʸ'),
        '+' => Some('⁺'),
        '-' => Some('⁻'),
        '=' => Some('⁼'),
        '(' => Some('⁽'),
        ')' => Some('⁾'),
        _ => None,
    }
}

fn to_subscript(c: char) -> Option<char> {
    // Only characters confirmed present in STIX Two Math's cmap.
    // Digits and operators from the Superscripts and Subscripts block.
    // Subscript letters (ₐₑₒₓ etc.) are NOT in STIX Two Math.
    match c {
        '0' => Some('₀'),
        '1' => Some('₁'),
        '2' => Some('₂'),
        '3' => Some('₃'),
        '4' => Some('₄'),
        '5' => Some('₅'),
        '6' => Some('₆'),
        '7' => Some('₇'),
        '8' => Some('₈'),
        '9' => Some('₉'),
        '+' => Some('₊'),
        '-' => Some('₋'),
        '=' => Some('₌'),
        '(' => Some('₍'),
        ')' => Some('₎'),
        _ => None,
    }
}

/// Find the position of the closing `}` that matches the `{` at `open_pos`.
fn find_matching_brace(s: &str, open_pos: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if open_pos >= bytes.len() || bytes[open_pos] != b'{' {
        return None;
    }
    let mut depth = 1u32;
    let mut i = open_pos + 1;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    if depth == 0 { Some(i - 1) } else { None }
}

/// Process `^{...}` / `^x` superscripts and `_{...}` / `_x` subscripts.
fn process_scripts(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut result = String::new();
    let mut i = 0;

    while i < chars.len() {
        if (chars[i] == '^' || chars[i] == '_') && i + 1 < chars.len() {
            let conv: fn(char) -> Option<char> = if chars[i] == '^' {
                to_superscript
            } else {
                to_subscript
            };

            if chars[i + 1] == '{' {
                // ^{...} or _{...}
                let mut j = i + 2;
                let mut depth = 1u32;
                while j < chars.len() && depth > 0 {
                    match chars[j] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        j += 1;
                    }
                }
                // All-or-nothing: convert ALL chars or fall back to ^(content)/_(content)
                let content: String = chars[(i + 2)..j].iter().collect();
                let converted: Option<String> = content.chars().map(conv).collect();
                if let Some(sup) = converted {
                    result.push_str(&sup);
                } else {
                    // Readable fallback: ^(content) or _(content)
                    result.push(chars[i]); // ^ or _
                    if content.chars().count() > 1 {
                        result.push('(');
                        result.push_str(&content);
                        result.push(')');
                    } else {
                        result.push_str(&content);
                    }
                }
                i = j + 1; // skip past closing }
            } else {
                // ^x or _x — single character
                if let Some(sc) = conv(chars[i + 1]) {
                    result.push(sc);
                } else {
                    result.push(chars[i]);
                    result.push(chars[i + 1]);
                }
                i += 2;
            }
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }
    result
}

/// Convert a single LaTeX math expression to a unicode approximation.
fn latex_to_unicode(latex: &str) -> String {
    let mut s = latex.to_string();

    // 1. Structural commands (must process before brace stripping)

    // \frac{num}{den} → num/den (with parens when complex)
    while let Some(pos) = s.find("\\frac{") {
        let brace_start = pos + 5;
        let Some(close1) = find_matching_brace(&s, brace_start) else {
            break;
        };
        let num = s[brace_start + 1..close1].to_string();
        if close1 + 1 >= s.len() || s.as_bytes()[close1 + 1] != b'{' {
            break;
        }
        let Some(close2) = find_matching_brace(&s, close1 + 1) else {
            break;
        };
        let den = s[close1 + 2..close2].to_string();
        // Wrap in parens if numerator/denominator contains operators or spaces
        let needs_parens = |t: &str| {
            t.contains(' ') || t.contains('+') || t.contains('-') || t.contains('\\') || t.len() > 3
        };
        let num_s = if needs_parens(&num) {
            format!("({})", num)
        } else {
            num
        };
        let den_s = if needs_parens(&den) {
            format!("({})", den)
        } else {
            den
        };
        s = format!("{}{}/{}{}", &s[..pos], num_s, den_s, &s[close2 + 1..]);
    }

    // \sqrt{x} → √x or √(x)
    while let Some(pos) = s.find("\\sqrt{") {
        let brace_start = pos + 5;
        let Some(close) = find_matching_brace(&s, brace_start) else {
            break;
        };
        let content = &s[brace_start + 1..close];
        let repl = if content.chars().count() == 1 {
            format!("√{}", content)
        } else {
            format!("√({})", content)
        };
        s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
    }

    // \mathbb{X} → blackboard bold
    let mathbb_map: &[(&str, &str)] = &[("R", "ℝ"), ("Z", "ℤ"), ("N", "ℕ"), ("Q", "ℚ"), ("C", "ℂ")];
    loop {
        let Some(pos) = s.find("\\mathbb{") else {
            break;
        };
        let brace_start = pos + 7;
        let Some(close) = find_matching_brace(&s, brace_start) else {
            break;
        };
        let content = &s[brace_start + 1..close];
        let repl = mathbb_map
            .iter()
            .find(|(k, _)| *k == content)
            .map(|(_, v)| *v)
            .unwrap_or(content);
        s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
    }

    // \hat{x} → x̂, \bar{x} → x̄, \vec{x} → x⃗
    for (cmd, combining) in [
        ("\\hat", '\u{0302}'),
        ("\\bar", '\u{0304}'),
        ("\\vec", '\u{20D7}'),
        ("\\tilde", '\u{0303}'),
        ("\\dot", '\u{0307}'),
        ("\\ddot", '\u{0308}'),
        ("\\acute", '\u{0301}'),
        ("\\grave", '\u{0300}'),
        ("\\breve", '\u{0306}'),
        ("\\check", '\u{030C}'),
    ] {
        let pattern = format!("{}{{", cmd);
        while let Some(pos) = s.find(&pattern) {
            let brace_start = pos + cmd.len();
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("{}{}", content, combining);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \binom{n}{k} -> (n, k)
    while let Some(pos) = s.find("\\binom{") {
        let brace_start = pos + 6;
        let Some(close1) = find_matching_brace(&s, brace_start) else {
            break;
        };
        let top = s[brace_start + 1..close1].to_string();
        if close1 + 1 >= s.len() || s.as_bytes()[close1 + 1] != b'{' {
            break;
        }
        let Some(close2) = find_matching_brace(&s, close1 + 1) else {
            break;
        };
        let bottom = s[close1 + 2..close2].to_string();
        s = format!("{}({}, {}){}", &s[..pos], top, bottom, &s[close2 + 1..]);
    }

    // \overline{x} -> x with combining overline (U+0305)
    {
        let pattern = "\\overline{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("{}\u{0305}", content);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \underline{x} -> x with combining underline (U+0332)
    {
        let pattern = "\\underline{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("{}\u{0332}", content);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \boxed{x} -> [x]
    {
        let pattern = "\\boxed{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("[{}]", content);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \overset{a}{b} -> b (show base, drop overscript for simplicity)
    for cmd in ["\\overset", "\\underset", "\\stackrel"] {
        let pattern = format!("{}{{", cmd);
        while let Some(pos) = s.find(&pattern) {
            let brace_start = pos + cmd.len();
            let Some(close1) = find_matching_brace(&s, brace_start) else {
                break;
            };
            if close1 + 1 >= s.len() || s.as_bytes()[close1 + 1] != b'{' {
                break;
            }
            let Some(close2) = find_matching_brace(&s, close1 + 1) else {
                break;
            };
            let base = s[close1 + 2..close2].to_string();
            s = format!("{}{}{}", &s[..pos], base, &s[close2 + 1..]);
        }
    }

    // \color{...}{content} -> content (strip color, keep content)
    {
        let pattern = "\\color{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close1) = find_matching_brace(&s, brace_start) else {
                break;
            };
            if close1 + 1 >= s.len() || s.as_bytes()[close1 + 1] != b'{' {
                // \color{red} without second brace group â€” just strip \color{...}
                let content_after = &s[close1 + 1..];
                s = format!("{}{}", &s[..pos], content_after);
                continue;
            }
            let Some(close2) = find_matching_brace(&s, close1 + 1) else {
                break;
            };
            let content = s[close1 + 2..close2].to_string();
            s = format!("{}{}{}", &s[..pos], content, &s[close2 + 1..]);
        }
    }

    // Strip sizing commands
    for cmd in [
        "\\Bigg",
        "\\bigg",
        "\\Big",
        "\\big",
        "\\displaystyle",
        "\\textstyle",
        "\\scriptstyle",
        "\\scriptscriptstyle",
    ] {
        s = s.replace(cmd, "");
    }

    // Strip annotation commands
    for cmd in [
        "\\nonumber",
        "\\notag",
        "\\phantom",
        "\\hphantom",
        "\\vphantom",
    ] {
        // Strip command and its optional brace group
        while let Some(pos) = s.find(cmd) {
            let after = pos + cmd.len();
            if after < s.len()
                && s.as_bytes()[after] == b'{'
                && let Some(close) = find_matching_brace(&s, after)
            {
                s = format!("{}{}", &s[..pos], &s[close + 1..]);
                continue;
            }
            s = format!("{}{}", &s[..pos], &s[after..]);
        }
    }

    // \tag{...} -> (...)
    {
        let pattern = "\\tag{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("({})", content);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \label{...} -> strip entirely
    {
        let pattern = "\\label{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            s = format!("{}{}", &s[..pos], &s[close + 1..]);
        }
    }
    // Environment handling: \begin{env}...\end{env}
    for env in [
        "bmatrix", "pmatrix", "vmatrix", "Bmatrix", "Vmatrix", "matrix",
    ] {
        let begin_tag = format!("\\begin{{{}}}", env);
        let end_tag = format!("\\end{{{}}}", env);
        loop {
            let Some(begin_pos) = s.find(&begin_tag) else {
                break;
            };
            let Some(end_pos) = s.find(&end_tag) else {
                break;
            };
            if end_pos <= begin_pos {
                break;
            }
            let content = &s[begin_pos + begin_tag.len()..end_pos];
            let rows: Vec<&str> = content.split("\\\\").collect();
            let formatted: Vec<String> = rows
                .iter()
                .map(|row| {
                    row.split('&')
                        .map(|cell| cell.trim())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|r| !r.is_empty())
                .collect();
            let inner = formatted.join("; ");
            let (open, close) = match env {
                "pmatrix" => ("(", ")"),
                "vmatrix" | "Vmatrix" => ("|", "|"),
                "Bmatrix" => ("{", "}"),
                _ => ("[", "]"),
            };
            let repl = format!("{}{}{}", open, inner, close);
            s = format!(
                "{}{}{}",
                &s[..begin_pos],
                repl,
                &s[end_pos + end_tag.len()..]
            );
        }
    }

    // \begin{aligned}...\end{aligned}
    for env in [
        "aligned",
        "align",
        "align*",
        "gather",
        "gather*",
        "gathered",
        "multline",
        "multline*",
        "equation",
        "equation*",
        "split",
        "array",
    ] {
        let begin_tag = format!("\\begin{{{}}}", env);
        let end_tag = format!("\\end{{{}}}", env);
        loop {
            let Some(begin_pos) = s.find(&begin_tag) else {
                break;
            };
            let Some(end_pos) = s.find(&end_tag) else {
                break;
            };
            if end_pos <= begin_pos {
                break;
            }
            let content = &s[begin_pos + begin_tag.len()..end_pos];
            let lines: Vec<String> = content
                .split("\\\\")
                .map(|line| line.replace('&', " ").trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            let repl = lines.join("  \n");
            s = format!(
                "{}{}{}",
                &s[..begin_pos],
                repl,
                &s[end_pos + end_tag.len()..]
            );
        }
    }

    // \begin{cases}...\end{cases}
    {
        let begin_tag = "\\begin{cases}";
        let end_tag = "\\end{cases}";
        loop {
            let Some(begin_pos) = s.find(begin_tag) else {
                break;
            };
            let Some(end_pos) = s.find(end_tag) else {
                break;
            };
            if end_pos <= begin_pos {
                break;
            }
            let content = &s[begin_pos + begin_tag.len()..end_pos];
            let lines: Vec<String> = content
                .split("\\\\")
                .map(|line| line.replace('&', "  ").trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            // Use fullwidth left brace U+FF5B so it survives the ASCII brace-stripping step
            let repl = format!("\u{FF5B} {}", lines.join("  \n  "));
            s = format!(
                "{}{}{}",
                &s[..begin_pos],
                repl,
                &s[end_pos + end_tag.len()..]
            );
        }
    }

    // Font commands: strip command, keep content
    for cmd in [
        "\\mathbf",
        "\\mathrm",
        "\\mathit",
        "\\mathcal",
        "\\mathsf",
        "\\mathtt",
        "\\text",
        "\\textbf",
        "\\textit",
        "\\textrm",
        "\\textsf",
        "\\boldsymbol",
        "\\operatorname",
        "\\mathnormal",
    ] {
        let pattern = format!("{}{{", cmd);
        while let Some(pos) = s.find(&pattern) {
            let brace_start = pos + cmd.len();
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = s[brace_start + 1..close].to_string();
            s = format!("{}{}{}", &s[..pos], content, &s[close + 1..]);
        }
    }

    // \pmod{n} -> (mod n)
    {
        let pattern = "\\pmod{";
        while let Some(pos) = s.find(pattern) {
            let brace_start = pos + pattern.len() - 1;
            let Some(close) = find_matching_brace(&s, brace_start) else {
                break;
            };
            let content = &s[brace_start + 1..close];
            let repl = format!("(mod {})", content);
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
        }
    }

    // \bmod -> mod
    s = s.replace("\\bmod", "mod");

    // Strip display hint commands (no visual effect in unicode rendering)
    for cmd in ["\\limits", "\\nolimits", "\\middle"] {
        s = s.replace(cmd, "");
    }

    // \not prefix: \not= -> ≠, \not\in -> ∉, etc.
    // Common \not combinations with their negated Unicode equivalents
    let not_map: &[(&str, &str)] = &[
        ("\\not=", "\u{2260}"),          // ≠
        ("\\not<", "\u{226E}"),          // ≮
        ("\\not>", "\u{226F}"),          // ≯
        ("\\not\\leq", "\u{2270}"),      // ≰
        ("\\not\\geq", "\u{2271}"),      // ≱
        ("\\not\\in", "\u{2209}"),       // ∉
        ("\\not\\ni", "\u{220C}"),       // ∌
        ("\\not\\subset", "\u{2284}"),   // ⊄
        ("\\not\\supset", "\u{2285}"),   // ⊅
        ("\\not\\equiv", "\u{2262}"),    // ≢
        ("\\not\\sim", "\u{2241}"),      // ≁
        ("\\not\\approx", "\u{2249}"),   // ≉
        ("\\not\\cong", "\u{2247}"),     // ≇
        ("\\not\\exists", "\u{2204}"),   // ∄
        ("\\not\\parallel", "\u{2226}"), // ∦
    ];
    for (from, to) in not_map {
        s = s.replace(from, to);
    }
    // Remaining \not followed by a character: add combining slash U+0338
    while let Some(pos) = s.find("\\not") {
        let after = pos + 4;
        if after >= s.len() {
            break;
        }
        // Get the next character after \not and add combining slash
        let rest = &s[after..];
        // Safe: `after < s.len()` is checked above, so `rest` is non-empty.
        let Some(next_char) = rest.chars().next() else {
            break;
        };
        let next_len = next_char.len_utf8();
        let repl = format!("{}\u{0338}", next_char);
        s = format!("{}{}{}", &s[..pos], repl, &s[after + next_len..]);
    }

    // Handle remaining \\ as line breaks (display math outside environments)
    s = s.replace("\\\\", "  \n");
    // 2. Replace LaTeX commands -> unicode (ordered longest-first to avoid prefix conflicts)
    //
    // Symbol data from two sources (merged, deduplicated, sorted longest-first):
    //   1. unicode-math-table.tex (LPPL License) - 382 additional standard LaTeX math symbols
    //      https://github.com/wspr/unicode-math/blob/master/unicode-math-table.tex
    //   2. Julia's latex_symbols.jl (MIT License) - 1371 entries from W3C unicode.xml
    //      https://github.com/JuliaLang/julia/blob/master/stdlib/REPL/src/latex_symbols.jl
    // Plus function names and spacing commands for LaTeX math compatibility.
    let replacements: &[(&str, &str)] = &[
        ("\\barleftarrowrightarrowbar", "↹"),
        ("\\leftarrowshortrightarrow", "⥃"),
        ("\\leftrightharpoondowndown", "⥐"),
        ("\\rightarrowshortleftarrow", "⥂"),
        ("\\shortrightarrowleftarrow", "⥄"),
        ("\\concavediamondtickright", "⟣"),
        ("\\downupharpoonsleftright", "⥯"),
        ("\\invwhitelowerhalfcircle", "◛"),
        ("\\invwhiteupperhalfcircle", "◚"),
        ("\\NotNestedGreaterGreater", "⪢̸"),
        ("\\nvtwoheadrightarrowtail", "⤗"),
        ("\\nVtwoheadrightarrowtail", "⤘"),
        ("\\smallblacktriangleright", "▸"),
        ("\\updownharpoonrightright", "⥏"),
        ("\\updownharpoonsleftright", "⥮"),
        ("\\blackcircleulquadwhite", "◕"),
        ("\\concavediamondtickleft", "⟢"),
        ("\\downtrianglerightblack", "⧩"),
        ("\\leftrightarrowtriangle", "⇿"),
        ("\\leftrightharpoondownup", "⥋"),
        ("\\leftrightharpoonupdown", "⥊"),
        ("\\nvtwoheadleftarrowtail", "⬼"),
        ("\\nVtwoheadleftarrowtail", "⬽"),
        ("\\partialmeetcontraction", "⪣"),
        ("\\smallblacktriangleleft", "◂"),
        ("\\updownharpoonleftright", "⥍"),
        ("\\updownharpoonrightleft", "⥌"),
        ("\\barovernorthwestarrow", "↸"),
        ("\\blackdiamonddownarrow", "⧪"),
        ("\\circlebottomhalfblack", "◒"),
        ("\\closedvarcupsmashprod", "⩐"),
        ("\\downharpoonsleftright", "⥥"),
        ("\\downtriangleleftblack", "⧨"),
        ("\\leftrightharpoonsdown", "⥧"),
        ("\\rangledownzigzagarrow", "⍼"),
        ("\\rightleftharpoonsdown", "⥩"),
        ("\\twoheadrightarrowtail", "⤖"),
        ("\\underrightharpoondown", "⃬"),
        ("\\updownharpoonleftleft", "⥑"),
        ("\\barrightarrowdiamond", "⤠"),
        ("\\bigblacktriangledown", "▼"),
        ("\\blackcircledownarrow", "⧭"),
        ("\\blackcircledrightdot", "⚈"),
        ("\\blackrighthalfcircle", "◗"),
        ("\\circlerighthalfblack", "◑"),
        ("\\curvearrowrightminus", "⤼"),
        ("\\dashrightharpoondown", "⥭"),
        ("\\downrightcurvedarrow", "⤵"),
        ("\\leftrightarrowcircle", "⥈"),
        ("\\leftrightharpoonupup", "⥎"),
        ("\\NestedGreaterGreater", "⪢"),
        ("\\ReverseUpEquilibrium", "⥯"),
        ("\\rightarrowbackapprox", "⭈"),
        ("\\rightdowncurvedarrow", "⤷"),
        ("\\twoheadleftarrowtail", "⬻"),
        ("\\twoheaduparrowcircle", "⥉"),
        ("\\underleftharpoondown", "⃭"),
        ("\\whiteinwhitetriangle", "⟁"),
        ("\\whitesquaretickright", "⟥"),
        ("\\bardownharpoonright", "⥝"),
        ("\\barrightharpoondown", "⥟"),
        ("\\blackcircledtwodots", "⚉"),
        ("\\blackinwhitediamond", "◈"),
        ("\\blacklefthalfcircle", "◖"),
        ("\\blockthreeqtrshaded", "▓"),
        ("\\circlelefthalfblack", "◐"),
        ("\\dashleftharpoondown", "⥫"),
        ("\\diamondleftarrowbar", "⤟"),
        ("\\downharpoonrightbar", "⥕"),
        ("\\DownLeftRightVector", "⥐"),
        ("\\leftarrowbackapprox", "⭂"),
        ("\\leftdowncurvedarrow", "⤶"),
        ("\\leftrightharpoonsup", "⥦"),
        ("\\leftrightsquigarrow", "↭"),
        ("\\longrightsquigarrow", "⟿"),
        ("\\NotRightTriangleBar", "⧐̸"),
        ("\\nvtwoheadrightarrow", "⤀"),
        ("\\nVtwoheadrightarrow", "⤁"),
        ("\\rightharpoondownbar", "⥗"),
        ("\\rightharpoonsupdown", "⥤"),
        ("\\rightleftharpoonsup", "⥨"),
        ("\\twoheadleftdbkarrow", "⬷"),
        ("\\underleftrightarrow", "͍"),
        ("\\upharpoonsleftright", "⥣"),
        ("\\whitearrowupfrombar", "⇪"),
        ("\\whitesquaretickleft", "⟤"),
        ("\\acwopencirclearrow", "↺"),
        ("\\bardownharpoonleft", "⥡"),
        ("\\barleftharpoondown", "⥖"),
        ("\\bigblacktriangleup", "▲"),
        ("\\blackinwhitesquare", "▣"),
        ("\\blacktriangleright", "▶"),
        ("\\bsimilarrightarrow", "⭇"),
        ("\\ccwundercurvearrow", "⤿"),
        ("\\circledwhitebullet", "⦾"),
        ("\\circleonrightarrow", "⇴"),
        ("\\circletophalfblack", "◓"),
        ("\\curvearrowleftplus", "⤽"),
        ("\\downharpoonleftbar", "⥙"),
        ("\\DownRightTeeVector", "⥟"),
        ("\\DownRightVectorBar", "⥗"),
        ("\\errbarblackdiamond", "⧱"),
        ("\\inversewhitecircle", "◙"),
        ("\\leftharpoondownbar", "⥞"),
        ("\\leftharpoonsupdown", "⥢"),
        ("\\Longleftrightarrow", "⟺"),
        ("\\longleftrightarrow", "⟷"),
        ("\\longleftsquigarrow", "⬳"),
        ("\\measuredrightangle", "⊾"),
        ("\\NotLeftTriangleBar", "⧏̸"),
        ("\\nvtwoheadleftarrow", "⬴"),
        ("\\nVtwoheadleftarrow", "⬵"),
        ("\\overleftrightarrow", "⃡"),
        ("\\parallelogramblack", "▰"),
        ("\\rightarrowbsimilar", "⭌"),
        ("\\rightarrowtriangle", "⇾"),
        ("\\RightDownTeeVector", "⥝"),
        ("\\RightDownVectorBar", "⥕"),
        ("\\rightharpoonaccent", "⃑"),
        ("\\rightharpoonupdash", "⥬"),
        ("\\rightpentagonblack", "⭓"),
        ("\\smalltriangleright", "▹"),
        ("\\trianglerightblack", "◮"),
        ("\\acwgapcirclearrow", "⟲"),
        ("\\barrightharpoonup", "⥛"),
        ("\\barupharpoonright", "⥔"),
        ("\\blackpointerright", "►"),
        ("\\blacktriangledown", "▾"),
        ("\\blacktriangleleft", "◀"),
        ("\\bsimilarleftarrow", "⭁"),
        ("\\circleonleftarrow", "⬰"),
        ("\\circleurquadblack", "◔"),
        ("\\cwopencirclearrow", "↻"),
        ("\\cwundercurvearrow", "⤾"),
        ("\\diamondrightblack", "⬗"),
        ("\\DownLeftTeeVector", "⥞"),
        ("\\DownLeftVectorBar", "⥖"),
        ("\\errbarblackcircle", "⧳"),
        ("\\errbarblacksquare", "⧯"),
        ("\\kernelcontraction", "∻"),
        ("\\leftarrowbsimilar", "⭋"),
        ("\\leftarrowtriangle", "⇽"),
        ("\\LeftDownTeeVector", "⥡"),
        ("\\LeftDownVectorBar", "⥙"),
        ("\\leftharpoonaccent", "⃐"),
        ("\\leftharpoonupdash", "⥪"),
        ("\\leftrightharpoons", "⇋"),
        ("\\measuredangleleft", "⦛"),
        ("\\NotGreaterGreater", "≫̸"),
        ("\\NotNestedLessLess", "⪡̸"),
        ("\\NotSquareSuperset", "⊐̸"),
        ("\\nvartriangleright", "⋫"),
        ("\\rightarrowdiamond", "⤞"),
        ("\\rightarrowonoplus", "⟴"),
        ("\\rightarrowsimilar", "⥴"),
        ("\\rightharpoonupbar", "⥓"),
        ("\\rightleftharpoons", "⇌"),
        ("\\RightUpDownVector", "⥏"),
        ("\\similarrightarrow", "⥲"),
        ("\\smalltriangleleft", "◃"),
        ("\\triangleleftblack", "◭"),
        ("\\twoheadrightarrow", "↠"),
        ("\\upharpoonrightbar", "⥜"),
        ("\\uprightcurvearrow", "⤴"),
        ("\\varcarriagereturn", "⏎"),
        ("\\vardoublebarwedge", "⌆"),
        ("\\varhexagonlrbonds", "⌬"),
        ("\\whitepointerright", "▻"),
        ("\\acwunderarcarrow", "⤻"),
        ("\\barleftharpoonup", "⥒"),
        ("\\barupharpoonleft", "⥘"),
        ("\\blackpointerleft", "◄"),
        ("\\circlearrowright", "↻"),
        ("\\cwgapcirclearrow", "⟳"),
        ("\\diamondleftarrow", "⤝"),
        ("\\diamondleftblack", "⬖"),
        ("\\DownArrowUpArrow", "⇵"),
        ("\\downharpoonright", "⇂"),
        ("\\hermitconjmatrix", "⊹"),
        ("\\leftarrowonoplus", "⬲"),
        ("\\leftarrowsimilar", "⥳"),
        ("\\leftharpoonupbar", "⥚"),
        ("\\LeftUpDownVector", "⥑"),
        ("\\mathvisiblespace", "␣"),
        ("\\ntrianglerighteq", "⋭"),
        ("\\nvartriangleleft", "⋪"),
        ("\\nvleftrightarrow", "⇹"),
        ("\\nvLeftrightarrow", "⤄"),
        ("\\nVleftrightarrow", "⇼"),
        ("\\nVrightarrowtail", "⤕"),
        ("\\nvrightarrowtail", "⤔"),
        ("\\ointctrclockwise", "∳"),
        ("\\openbracketright", "⟧"),
        ("\\overrightharpoon", "⃑"),
        ("\\rightarrowapprox", "⥵"),
        ("\\rightarrowsupset", "⭄"),
        ("\\rightcurvedarrow", "⤳"),
        ("\\rightharpoondown", "⇁"),
        ("\\rightrightarrows", "⇉"),
        ("\\rightthreearrows", "⇶"),
        ("\\RightTriangleBar", "⧐"),
        ("\\RightUpTeeVector", "⥜"),
        ("\\RightUpVectorBar", "⥔"),
        ("\\similarleftarrow", "⭉"),
        ("\\sphericalangleup", "⦡"),
        ("\\squarerightblack", "◨"),
        ("\\twoheaddownarrow", "↡"),
        ("\\twoheadleftarrow", "↞"),
        ("\\upharpoonleftbar", "⥠"),
        ("\\varointclockwise", "∲"),
        ("\\vartriangleright", "⊳"),
        ("\\whitepointerleft", "◅"),
        ("\\acwleftarcarrow", "⤹"),
        ("\\acwoverarcarrow", "⤺"),
        ("\\APLnotbackslash", "⍀"),
        ("\\bigtriangledown", "▽"),
        ("\\bigtriangleleft", "⨞"),
        ("\\blockhalfshaded", "▒"),
        ("\\circlearrowleft", "↺"),
        ("\\circledownarrow", "⧬"),
        ("\\circledparallel", "⦷"),
        ("\\circledrightdot", "⚆"),
        ("\\curvearrowright", "↷"),
        ("\\cwrightarcarrow", "⤸"),
        ("\\diamondbotblack", "⬙"),
        ("\\diamondtopblack", "⬘"),
        ("\\downarrowbarred", "⤈"),
        ("\\downharpoonleft", "⇃"),
        ("\\downzigzagarrow", "↯"),
        ("\\enclosetriangle", "⃤"),
        ("\\enleadertwodots", "‥"),
        ("\\equalrightarrow", "⥱"),
        ("\\eulermascheroni", "ℇ"),
        ("\\hrectangleblack", "▬"),
        ("\\leftarrowapprox", "⭊"),
        ("\\leftarrowsubset", "⥺"),
        ("\\leftcurvedarrow", "⬿"),
        ("\\leftharpoondown", "↽"),
        ("\\leftrightarrows", "⇆"),
        ("\\LeftRightVector", "⥎"),
        ("\\leftthreearrows", "⬱"),
        ("\\LeftTriangleBar", "⧏"),
        ("\\LeftUpTeeVector", "⥠"),
        ("\\LeftUpVectorBar", "⥘"),
        ("\\llblacktriangle", "◣"),
        ("\\lrblacktriangle", "◢"),
        ("\\measangledltosw", "⦯"),
        ("\\measangledrtose", "⦮"),
        ("\\measangleldtosw", "⦫"),
        ("\\measanglelutonw", "⦩"),
        ("\\measanglerdtose", "⦪"),
        ("\\measanglerutone", "⦨"),
        ("\\measangleultonw", "⦭"),
        ("\\measangleurtone", "⦬"),
        ("\\nLeftrightarrow", "⇎"),
        ("\\nleftrightarrow", "↮"),
        ("\\NotSquareSubset", "⊏̸"),
        ("\\ntrianglelefteq", "⋬"),
        ("\\nvleftarrowtail", "⬹"),
        ("\\nVleftarrowtail", "⬺"),
        ("\\openbracketleft", "⟦"),
        ("\\overleftharpoon", "⃐"),
        ("\\perspcorrespond", "⩞"),
        ("\\rightleftarrows", "⇄"),
        ("\\rightsquigarrow", "⇝"),
        ("\\rightthreetimes", "⋌"),
        ("\\rightwhitearrow", "⇨"),
        ("\\squarecrossfill", "▩"),
        ("\\squareleftblack", "◧"),
        ("\\trianglerighteq", "⊵"),
        ("\\twoheadmapsfrom", "⬶"),
        ("\\ulblacktriangle", "◤"),
        ("\\underrightarrow", "⃯"),
        ("\\unicodeellipsis", "…"),
        ("\\uparrowoncircle", "⦽"),
        ("\\urblacktriangle", "◥"),
        ("\\varhexagonblack", "⬢"),
        ("\\vartriangleleft", "⊲"),
        ("\\vrectangleblack", "▮"),
        ("\\widebridgeabove", "⃩"),
        ("\\acwcirclearrow", "⥀"),
        ("\\APLboxquestion", "⍰"),
        ("\\approxnotequal", "≆"),
        ("\\bigslopedwedge", "⩘"),
        ("\\blackhourglass", "⧗"),
        ("\\blockqtrshaded", "░"),
        ("\\blockrighthalf", "▐"),
        ("\\carriagereturn", "↵"),
        ("\\circledtwodots", "⚇"),
        ("\\circlevertfill", "◍"),
        ("\\concavediamond", "⟡"),
        ("\\curvearrowleft", "↶"),
        ("\\dblarrowupdown", "⇅"),
        ("\\doublebarwedge", "⩞"),
        ("\\downdownarrows", "⇊"),
        ("\\downwhitearrow", "⇩"),
        ("\\enclosediamond", "⃟"),
        ("\\equalleftarrow", "⭀"),
        ("\\fdiagovnearrow", "⤯"),
        ("\\guillemotright", "»"),
        ("\\guilsinglright", "›"),
        ("\\harrowextender", "⎯"),
        ("\\hookrightarrow", "↪"),
        ("\\lbrackextender", "⎢"),
        ("\\leftleftarrows", "⇇"),
        ("\\leftrightarrow", "↔"),
        ("\\Leftrightarrow", "⇔"),
        ("\\leftsquigarrow", "⇜"),
        ("\\leftthreetimes", "⋋"),
        ("\\leftwhitearrow", "⇦"),
        ("\\longrightarrow", "⟶"),
        ("\\Longrightarrow", "⟹"),
        ("\\looparrowright", "↬"),
        ("\\lparenextender", "⎜"),
        ("\\mathoctothorpe", "#"),
        ("\\mdlgblkdiamond", "◆"),
        ("\\mdlgblklozenge", "⧫"),
        ("\\mdlgwhtdiamond", "◇"),
        ("\\mdlgwhtlozenge", "◊"),
        ("\\NestedLessLess", "⪡"),
        ("\\notgreaterless", "≹"),
        ("\\notlessgreater", "≸"),
        ("\\ntriangleright", "⋫"),
        ("\\ocommatopright", "̕"),
        ("\\overrightarrow", "⃗"),
        ("\\pertenthousand", "‱"),
        ("\\rbrackextender", "⎥"),
        ("\\rdiagovsearrow", "⤰"),
        ("\\reversesolidus", "⧵"),
        ("\\rightanglemdot", "⦝"),
        ("\\rightarrowplus", "⥅"),
        ("\\rightarrowtail", "↣"),
        ("\\rightdasharrow", "⇢"),
        ("\\rightharpoonup", "⇀"),
        ("\\rightouterjoin", "⟖"),
        ("\\RightTeeVector", "⥛"),
        ("\\RightVectorBar", "⥓"),
        ("\\rightwavearrow", "↝"),
        ("\\rparenextender", "⎟"),
        ("\\sphericalangle", "∢"),
        ("\\squarebotblack", "⬓"),
        ("\\squareneswfill", "▨"),
        ("\\squarenwsefill", "▧"),
        ("\\squaretopblack", "⬒"),
        ("\\trianglelefteq", "⊴"),
        ("\\triangleserifs", "⧍"),
        ("\\twoheaduparrow", "↟"),
        ("\\underleftarrow", "⃮"),
        ("\\updownarrowbar", "↨"),
        ("\\upharpoonright", "↾"),
        ("\\vardiamondsuit", "♦"),
        ("\\vbraceextender", "⎪"),
        ("\\wedgedoublebar", "⩠"),
        ("\\APLboxupcaret", "⍓"),
        ("\\bdtriplevdash", "┆"),
        ("\\biginterleave", "⫼"),
        ("\\bigtalloblong", "⫿"),
        ("\\bigtriangleup", "△"),
        ("\\blacktriangle", "▴"),
        ("\\blocklefthalf", "▌"),
        ("\\botsemicircle", "◡"),
        ("\\circledbullet", "⦿"),
        ("\\cwcirclearrow", "⥁"),
        ("\\divideontimes", "⋇"),
        ("\\dotsminusdots", "∺"),
        ("\\downdasharrow", "⇣"),
        ("\\draftingarrow", "➛"),
        ("\\emptysetoarrl", "⦴"),
        ("\\emptysetocirc", "⦲"),
        ("\\enclosecircle", "⃝"),
        ("\\enclosesquare", "⃞"),
        ("\\equalparallel", "⋕"),
        ("\\errbardiamond", "⧰"),
        ("\\fallingdotseq", "≒"),
        ("\\fullouterjoin", "⟗"),
        ("\\guillemotleft", "«"),
        ("\\guilsinglleft", "‹"),
        ("\\Hermaphrodite", "⚥"),
        ("\\hermaphrodite", "⚥"),
        ("\\hookleftarrow", "↩"),
        ("\\inversebullet", "◘"),
        ("\\leftarrowless", "⥷"),
        ("\\leftarrowplus", "⥆"),
        ("\\leftarrowtail", "↢"),
        ("\\leftdasharrow", "⇠"),
        ("\\leftharpoonup", "↼"),
        ("\\leftouterjoin", "⟕"),
        ("\\LeftTeeVector", "⥚"),
        ("\\LeftVectorBar", "⥒"),
        ("\\leftwavearrow", "↜"),
        ("\\llparenthesis", "⦇"),
        ("\\Longleftarrow", "⟸"),
        ("\\longleftarrow", "⟵"),
        ("\\looparrowleft", "↫"),
        ("\\mathampersand", "&"),
        ("\\mathparagraph", "¶"),
        ("\\mathsemicolon", ";"),
        ("\\mdlgblkcircle", "●"),
        ("\\mdlgblksquare", "■"),
        ("\\mdlgwhtcircle", "○"),
        ("\\mdlgwhtsquare", "□"),
        ("\\mdsmblkcircle", "⦁"),
        ("\\mdsmblksquare", "◾"),
        ("\\mdsmwhtcircle", "⚬"),
        ("\\mdsmwhtsquare", "◽"),
        ("\\measuredangle", "∡"),
        ("\\ntriangleleft", "⋪"),
        ("\\overleftarrow", "⃖"),
        ("\\parallelogram", "▱"),
        ("\\pentagonblack", "⬟"),
        ("\\rightanglearc", "⊾"),
        ("\\rightanglesqr", "⦜"),
        ("\\rightarrowbar", "⇥"),
        ("\\rightarrowgtr", "⭃"),
        ("\\rightdotarrow", "⤑"),
        ("\\rightfishtail", "⥽"),
        ("\\rightpentagon", "⭔"),
        ("\\rrparenthesis", "⦈"),
        ("\\sansLmirrored", "⅃"),
        ("\\shortdowntack", "⫟"),
        ("\\shortlefttack", "⫞"),
        ("\\squarellblack", "⬕"),
        ("\\squarelrblack", "◪"),
        ("\\squareulblack", "◩"),
        ("\\squareurblack", "⬔"),
        ("\\threedotcolon", "⫶"),
        ("\\threeunderdot", "⃨"),
        ("\\topsemicircle", "◠"),
        ("\\triangleminus", "⨺"),
        ("\\triangleright", "▷"),
        ("\\triangletimes", "⨻"),
        ("\\twoheadmapsto", "⤅"),
        ("\\uparrowbarred", "⤉"),
        ("\\upbackepsilon", "϶"),
        ("\\UpEquilibrium", "⥮"),
        ("\\upharpoonleft", "↿"),
        ("\\varlrtriangle", "⊿"),
        ("\\vysmblkcircle", "∙"),
        ("\\vysmblksquare", "⬝"),
        ("\\vysmwhtcircle", "∘"),
        ("\\vysmwhtsquare", "⬞"),
        ("\\wideangledown", "⦦"),
        ("\\barleftarrow", "⇤"),
        ("\\bigslopedvee", "⩗"),
        ("\\bigwhitestar", "☆"),
        ("\\blacklozenge", "⧫"),
        ("\\blocklowhalf", "▄"),
        ("\\circledequal", "⊜"),
        ("\\circlellquad", "◵"),
        ("\\circlelrquad", "◶"),
        ("\\circleulquad", "◴"),
        ("\\circleurquad", "◷"),
        ("\\closedvarcap", "⩍"),
        ("\\closedvarcup", "⩌"),
        ("\\cupleftarrow", "⊌"),
        ("\\dingasterisk", "✽"),
        ("\\dottedcircle", "◌"),
        ("\\dottedsquare", "⬚"),
        ("\\doublebarvee", "⩢"),
        ("\\DownArrowBar", "⤓"),
        ("\\downarrowbar", "⤓"),
        ("\\downfishtail", "⥿"),
        ("\\downuparrows", "⇵"),
        ("\\emptysetoarr", "⦳"),
        ("\\emptysetobar", "⦱"),
        ("\\eqqslantless", "⪛"),
        ("\\errbarcircle", "⧲"),
        ("\\errbarsquare", "⧮"),
        ("\\fdiagovrdiag", "⤬"),
        ("\\hermitmatrix", "⊹"),
        ("\\hexagonblack", "⬣"),
        ("\\hyphenbullet", "⁃"),
        ("\\intclockwise", "∱"),
        ("\\lbracklltick", "⦏"),
        ("\\lbrackultick", "⦍"),
        ("\\leftdbkarrow", "⤎"),
        ("\\leftdotarrow", "⬸"),
        ("\\leftfishtail", "⥼"),
        ("\\longdivision", "⟌"),
        ("\\longmapsfrom", "⟻"),
        ("\\Longmapsfrom", "⟽"),
        ("\\lozengeminus", "⟠"),
        ("\\lrtriangleeq", "⧡"),
        ("\\mathquestion", "?"),
        ("\\mathsterling", "£"),
        ("\\mathunderbar", "̲"),
        ("\\mdblkdiamond", "⬥"),
        ("\\mdblklozenge", "⬧"),
        ("\\mdwhtdiamond", "⬦"),
        ("\\mdwhtlozenge", "⬨"),
        ("\\medblackstar", "⭑"),
        ("\\medwhitestar", "⭐"),
        ("\\notbackslash", "⍀"),
        ("\\npreccurlyeq", "⋠"),
        ("\\nsucccurlyeq", "⋡"),
        ("\\nvRightarrow", "⤃"),
        ("\\nvrightarrow", "⇸"),
        ("\\nVrightarrow", "⇻"),
        ("\\odotslashdot", "⦼"),
        ("\\ogreaterthan", "⧁"),
        ("\\ordmasculine", "º"),
        ("\\oturnedcomma", "̒"),
        ("\\PropertyLine", "⅊"),
        ("\\questiondown", "¿"),
        ("\\rbracklrtick", "⦎"),
        ("\\rbrackurtick", "⦐"),
        ("\\rdiagovfdiag", "⤫"),
        ("\\revangleubar", "⦥"),
        ("\\rightbkarrow", "⤍"),
        ("\\rightdbltail", "⤜"),
        ("\\risingdotseq", "≓"),
        ("\\RoundImplies", "⥰"),
        ("\\smblkdiamond", "⬩"),
        ("\\smblklozenge", "⬪"),
        ("\\smwhtdiamond", "⋄"),
        ("\\smwhtlozenge", "⬫"),
        ("\\squarehvfill", "▦"),
        ("\\squarellquad", "◱"),
        ("\\squarelrquad", "◲"),
        ("\\squareulquad", "◰"),
        ("\\squareurquad", "◳"),
        ("\\subsetapprox", "⫉"),
        ("\\supsetapprox", "⫊"),
        ("\\trianglecdot", "◬"),
        ("\\triangledown", "▿"),
        ("\\triangleleft", "◁"),
        ("\\triangleodot", "⧊"),
        ("\\triangleplus", "⨹"),
        ("\\triangleubar", "⧋"),
        ("\\underbracket", "⎵"),
        ("\\unicodecdots", "⋯"),
        ("\\updownarrows", "⇅"),
        ("\\upwhitearrow", "⇧"),
        ("\\varheartsuit", "♥"),
        ("\\varspadesuit", "♤"),
        ("\\veedoublebar", "⩣"),
        ("\\verymuchless", "⋘"),
        ("\\visiblespace", "␣"),
        ("\\wedgemidvert", "⩚"),
        ("\\wedgeonwedge", "⩕"),
        ("\\APLnotslash", "⌿"),
        ("\\approxident", "≋"),
        ("\\asteraccent", "⃰"),
        ("\\backepsilon", "϶"),
        ("\\backppprime", "‷"),
        ("\\backtrprime", "‷"),
        ("\\blacksmiley", "☻"),
        ("\\blacksquare", "■"),
        ("\\blanksymbol", "␢"),
        ("\\blkhorzoval", "⬬"),
        ("\\blkvertoval", "⬮"),
        ("\\blockuphalf", "▀"),
        ("\\boxquestion", "⍰"),
        ("\\capricornus", "♑"),
        ("\\caretinsert", "‸"),
        ("\\circledcirc", "⊚"),
        ("\\circleddash", "⊝"),
        ("\\circledstar", "✪"),
        ("\\circledvert", "⦶"),
        ("\\clwintegral", "∱"),
        ("\\curlyeqprec", "⋞"),
        ("\\curlyeqsucc", "⋟"),
        ("\\diamondcdot", "⟐"),
        ("\\diamondsuit", "♢"),
        ("\\eqqslantgtr", "⪜"),
        ("\\eqslantless", "⪕"),
        ("\\gleichstark", "⧦"),
        ("\\intextender", "⎮"),
        ("\\lcurvyangle", "⧼"),
        ("\\leftbkarrow", "⤌"),
        ("\\leftdbltail", "⤛"),
        ("\\lgblkcircle", "⬤"),
        ("\\lgblksquare", "⬛"),
        ("\\lgwhtcircle", "◯"),
        ("\\lgwhtsquare", "⬜"),
        ("\\mathpercent", "%"),
        ("\\mathsection", "§"),
        ("\\mdblkcircle", "⚫"),
        ("\\mdblksquare", "◼"),
        ("\\mdwhtcircle", "⚪"),
        ("\\mdwhtsquare", "◻"),
        ("\\midbarwedge", "⩜"),
        ("\\multimapinv", "⟜"),
        ("\\neovnwarrow", "⤱"),
        ("\\neovsearrow", "⤮"),
        ("\\nHdownarrow", "⇟"),
        ("\\NotLessLess", "≪̸"),
        ("\\nrightarrow", "↛"),
        ("\\nRightarrow", "⇏"),
        ("\\nsqsubseteq", "⋢"),
        ("\\nsqsupseteq", "⋣"),
        ("\\nVleftarrow", "⇺"),
        ("\\nvleftarrow", "⇷"),
        ("\\nvLeftarrow", "⤂"),
        ("\\nwovnearrow", "⤲"),
        ("\\ordfeminine", "ª"),
        ("\\otimeslhrim", "⨴"),
        ("\\otimesrhrim", "⨵"),
        ("\\overbracket", "⎴"),
        ("\\perthousand", "‰"),
        ("\\Planckconst", "ℎ"),
        ("\\preccurlyeq", "≼"),
        ("\\precnapprox", "⪹"),
        ("\\quarternote", "♩"),
        ("\\rcurvyangle", "⧽"),
        ("\\revemptyset", "⦰"),
        ("\\rightarrowx", "⥇"),
        ("\\Rrightarrow", "⇛"),
        ("\\RRightarrow", "⭆"),
        ("\\ruledelayed", "⧴"),
        ("\\RuleDelayed", "⧴"),
        ("\\sagittarius", "♐"),
        ("\\sansLturned", "⅂"),
        ("\\seovnearrow", "⤭"),
        ("\\shortuptack", "⫠"),
        ("\\simminussim", "⩬"),
        ("\\smblkcircle", "•"),
        ("\\smblksquare", "▪"),
        ("\\smwhitestar", "⭒"),
        ("\\smwhtcircle", "◦"),
        ("\\smwhtsquare", "▫"),
        ("\\sqsubsetneq", "⋤"),
        ("\\sqsupsetneq", "⋥"),
        ("\\squarehfill", "▤"),
        ("\\squarevfill", "▥"),
        ("\\succcurlyeq", "≽"),
        ("\\succnapprox", "⪺"),
        ("\\threedangle", "⟀"),
        ("\\updasharrow", "⇡"),
        ("\\Updownarrow", "⇕"),
        ("\\updownarrow", "↕"),
        ("\\varbarwedge", "⌅"),
        ("\\varclubsuit", "♧"),
        ("\\varisinobar", "⋶"),
        ("\\vartriangle", "▵"),
        ("\\vertoverlay", "⃒"),
        ("\\whthorzoval", "⬭"),
        ("\\whtvertoval", "⬯"),
        ("\\wideangleup", "⦧"),
        ("\\wideoverbar", "̅"),
        ("\\backdprime", "‶"),
        ("\\backpprime", "‶"),
        ("\\baruparrow", "⤒"),
        ("\\boxupcaret", "⍓"),
        ("\\capovercup", "⩇"),
        ("\\circledast", "⊛"),
        ("\\circlehbar", "⦵"),
        ("\\commaminus", "⨩"),
        ("\\complement", "∁"),
        ("\\conictaper", "⌲"),
        ("\\cupovercap", "⩆"),
        ("\\curlywedge", "⋏"),
        ("\\Ddownarrow", "⤋"),
        ("\\DDownarrow", "⟱"),
        ("\\doublepipe", "ǂ"),
        ("\\doubleplus", "⧺"),
        ("\\eighthnote", "♪"),
        ("\\eqslantgtr", "⪖"),
        ("\\equivVvert", "⩩"),
        ("\\Eulerconst", "ℇ"),
        ("\\exclamdown", "¡"),
        ("\\fourthroot", "∜"),
        ("\\gtreqqless", "⪌"),
        ("\\hrectangle", "▭"),
        ("\\interleave", "⫴"),
        ("\\lblkbrbrak", "⦗"),
        ("\\lbracelend", "⎩"),
        ("\\lbraceuend", "⎧"),
        ("\\lbracklend", "⎣"),
        ("\\lbrackubar", "⦋"),
        ("\\lbrackuend", "⎡"),
        ("\\leftarrowx", "⬾"),
        ("\\lessapprox", "⪅"),
        ("\\lesseqqgtr", "⪋"),
        ("\\LLeftarrow", "⭅"),
        ("\\Lleftarrow", "⇚"),
        ("\\lltriangle", "◺"),
        ("\\lmoustache", "⎰"),
        ("\\longmapsto", "⟼"),
        ("\\Longmapsto", "⟾"),
        ("\\lparenlend", "⎝"),
        ("\\lparenless", "⦓"),
        ("\\lparenuend", "⎛"),
        ("\\lrtriangle", "◿"),
        ("\\mathatsign", "@"),
        ("\\mathdollar", "$"),
        ("\\mathexclam", "!"),
        ("\\mathhyphen", "‐"),
        ("\\mathperiod", "."),
        ("\\minusfdots", "⨫"),
        ("\\minusrdots", "⨬"),
        ("\\nLeftarrow", "⇍"),
        ("\\nleftarrow", "↚"),
        ("\\nsubseteqq", "⫅̸"),
        ("\\nsupseteqq", "⫆̸"),
        ("\\opluslhrim", "⨭"),
        ("\\oplusrhrim", "⨮"),
        ("\\plussubtwo", "⨧"),
        ("\\postalmark", "〒"),
        ("\\precapprox", "⪷"),
        ("\\rblkbrbrak", "⦘"),
        ("\\rbracelend", "⎭"),
        ("\\rbraceuend", "⎫"),
        ("\\rbracklend", "⎦"),
        ("\\rbrackubar", "⦌"),
        ("\\rbrackuend", "⎤"),
        ("\\rightangle", "∟"),
        ("\\Rightarrow", "⇒"),
        ("\\rightarrow", "→"),
        ("\\rightimply", "⥰"),
        ("\\rmoustache", "⎱"),
        ("\\rparenlend", "⎠"),
        ("\\Rparenless", "⦖"),
        ("\\rparenuend", "⎞"),
        ("\\smashtimes", "⨳"),
        ("\\sqrtbottom", "⎷"),
        ("\\sqsubseteq", "⊑"),
        ("\\sqsupseteq", "⊒"),
        ("\\subsetcirc", "⟃"),
        ("\\subsetneqq", "⫋"),
        ("\\subsetplus", "⪿"),
        ("\\succapprox", "⪸"),
        ("\\supsetcirc", "⟄"),
        ("\\supsetneqq", "⫌"),
        ("\\supsetplus", "⫀"),
        ("\\talloblong", "⫾"),
        ("\\thickspace", " "),
        ("\\tripleplus", "⧻"),
        ("\\turnediota", "℩"),
        ("\\twolowline", "‗"),
        ("\\ultriangle", "◸"),
        ("\\underbrace", "⏟"),
        ("\\underparen", "⏝"),
        ("\\UpArrowBar", "⤒"),
        ("\\upfishtail", "⥾"),
        ("\\upuparrows", "⇈"),
        ("\\urtriangle", "◹"),
        ("\\varepsilon", "ε"),
        ("\\varhexagon", "⬡"),
        ("\\varnothing", "∅"),
        ("\\veemidvert", "⩛"),
        ("\\veeonwedge", "⩙"),
        ("\\vrectangle", "▯"),
        ("\\wideutilde", "̰"),
        ("\\accurrent", "⏦"),
        ("\\angleubar", "⦤"),
        ("\\approxeqq", "⩰"),
        ("\\arabichad", "𞻱"),
        ("\\arabicmaj", "𞻰"),
        ("\\backprime", "‵"),
        ("\\backsimeq", "⋍"),
        ("\\backslash", "\\"),
        ("\\bagmember", "⋿"),
        ("\\bigcupdot", "⨃"),
        ("\\bigotimes", "⨂"),
        ("\\blockfull", "█"),
        ("\\boxbslash", "⧅"),
        ("\\boxcircle", "⧇"),
        ("\\brokenbar", "¦"),
        ("\\capbarcup", "⩉"),
        ("\\checkmark", "✓"),
        ("\\clockoint", "⨏"),
        ("\\conjquant", "⨇"),
        ("\\copyright", "©"),
        ("\\cupbarcap", "⩈"),
        ("\\dashcolon", "∹"),
        ("\\dashVdash", "⟛"),
        ("\\DashVDash", "⟚"),
        ("\\disjquant", "⨈"),
        ("\\Downarrow", "⇓"),
        ("\\downarrow", "↓"),
        ("\\downvDash", "⫪"),
        ("\\drbkarrow", "⤐"),
        ("\\equivVert", "⩨"),
        ("\\fourvdots", "⦙"),
        ("\\fracslash", "⁄"),
        ("\\geqqslant", "⫺"),
        ("\\gtrapprox", "⪆"),
        ("\\gtreqless", "⋛"),
        ("\\hatapprox", "⩯"),
        ("\\heartsuit", "♡"),
        ("\\highminus", "¯"),
        ("\\hknearrow", "⤤"),
        ("\\hknwarrow", "⤣"),
        ("\\hksearrow", "⤥"),
        ("\\hkswarrow", "⤦"),
        ("\\hourglass", "⧖"),
        ("\\impliedby", "⟸"),
        ("\\increment", "∆"),
        ("\\intbottom", "⌡"),
        ("\\langledot", "⦑"),
        ("\\lbracemid", "⎨"),
        ("\\leftarrow", "←"),
        ("\\Leftarrow", "⇐"),
        ("\\leqqslant", "⫹"),
        ("\\lesseqgtr", "⋚"),
        ("\\llbracket", "⟦"),
        ("\\longdashv", "⟞"),
        ("\\Lparengtr", "⦕"),
        ("\\lvboxline", "⎸"),
        ("\\mathcolon", ":"),
        ("\\mathcomma", ","),
        ("\\mathratio", "∶"),
        ("\\mathslash", "/"),
        ("\\midbarvee", "⩝"),
        ("\\modtwosum", "⨊"),
        ("\\neswarrow", "⤢"),
        ("\\ngeqslant", "⩾̸"),
        ("\\nHuparrow", "⇞"),
        ("\\nleqslant", "⩽̸"),
        ("\\notaccent", "̸"),
        ("\\nparallel", "∦"),
        ("\\nsubseteq", "⊈"),
        ("\\nsupseteq", "⊉"),
        ("\\nwsearrow", "⤡"),
        ("\\olessthan", "⧀"),
        ("\\otimeshat", "⨶"),
        ("\\overbrace", "⏞"),
        ("\\overparen", "⏜"),
        ("\\pitchfork", "⋔"),
        ("\\rangledot", "⦒"),
        ("\\rbracemid", "⎬"),
        ("\\rightmoon", "☽"),
        ("\\righttail", "⤚"),
        ("\\rparengtr", "⦔"),
        ("\\rrbracket", "⟧"),
        ("\\rvboxline", "⎹"),
        ("\\spadesuit", "♠"),
        ("\\sqlozenge", "⌑"),
        ("\\starequal", "≛"),
        ("\\subsetdot", "⪽"),
        ("\\subseteqq", "⫅"),
        ("\\subsetneq", "⊊"),
        ("\\sumbottom", "⎳"),
        ("\\supsetdot", "⪾"),
        ("\\supseteqq", "⫆"),
        ("\\supsetneq", "⊋"),
        ("\\therefore", "∴"),
        ("\\thinspace", " "),
        ("\\tieconcat", "⁀"),
        ("\\tildetrpl", "≋"),
        ("\\trademark", "™"),
        ("\\trapezium", "⏢"),
        ("\\triangleq", "≜"),
        ("\\triangles", "⧌"),
        ("\\turnangle", "⦢"),
        ("\\turnednot", "⌙"),
        ("\\typecolon", "⦂"),
        ("\\updigamma", "ϝ"),
        ("\\upDigamma", "Ϝ"),
        ("\\varniobar", "⋽"),
        ("\\varveebar", "⩡"),
        ("\\vlongdash", "⟝"),
        ("\\wedgeodot", "⩑"),
        ("\\widebreve", "̆"),
        ("\\widecheck", "̌"),
        ("\\widetilde", "̃"),
        ("\\acidfree", "♾"),
        ("\\allequal", "≌"),
        ("\\Angstrom", "Å"),
        ("\\approxeq", "≊"),
        ("\\aquarius", "♒"),
        ("\\astrosun", "☉"),
        ("\\backcong", "≌"),
        ("\\barwedge", "⊼"),
        ("\\bbrktbrk", "⎶"),
        ("\\bigoplus", "⨁"),
        ("\\bigsqcap", "⨅"),
        ("\\bigsqcup", "⨆"),
        ("\\bigtimes", "⨉"),
        ("\\biguplus", "⨄"),
        ("\\bigwedge", "⋀"),
        ("\\boxminus", "⊟"),
        ("\\boxonbox", "⧉"),
        ("\\boxtimes", "⊠"),
        ("\\bsolhsub", "⟈"),
        ("\\bullseye", "◎"),
        ("\\capwedge", "⩄"),
        ("\\circledR", "®"),
        ("\\circledS", "Ⓢ"),
        ("\\cirfnint", "⨐"),
        ("\\clubsuit", "♣"),
        ("\\cuberoot", "∛"),
        ("\\curlyvee", "⋎"),
        ("\\dbkarrow", "⤏"),
        ("\\diagdown", "╲"),
        ("\\diameter", "⌀"),
        ("\\divslash", "∕"),
        ("\\dotequiv", "⩧"),
        ("\\dotminus", "∸"),
        ("\\dottimes", "⨰"),
        ("\\elinters", "⏧"),
        ("\\emptyset", "∅"),
        ("\\eqvparsl", "⧥"),
        ("\\forksnot", "⫝"),
        ("\\geqslant", "⩾"),
        ("\\gesdotol", "⪄"),
        ("\\gnapprox", "⪊"),
        ("\\hksearow", "⤥"),
        ("\\hkswarow", "⤦"),
        ("\\horizbar", "―"),
        ("\\intercal", "⊺"),
        ("\\intlarhk", "⨗"),
        ("\\intprodr", "⨽"),
        ("\\invlazys", "∾"),
        ("\\isinobar", "⋷"),
        ("\\lazysinv", "∾"),
        ("\\leftmoon", "☾"),
        ("\\lefttail", "⤙"),
        ("\\leqslant", "⩽"),
        ("\\lesdotor", "⪃"),
        ("\\lfbowtie", "⧑"),
        ("\\linefeed", "↴"),
        ("\\llcorner", "⌞"),
        ("\\lnapprox", "⪉"),
        ("\\lrcorner", "⌟"),
        ("\\Lvzigzag", "⧚"),
        ("\\lvzigzag", "⧘"),
        ("\\mapsdown", "↧"),
        ("\\Mapsfrom", "⤆"),
        ("\\mapsfrom", "↤"),
        ("\\mathplus", "+"),
        ("\\minusdot", "⨪"),
        ("\\multimap", "⊸"),
        ("\\ngtrless", "≹"),
        ("\\nlessgtr", "≸"),
        ("\\nlesssim", "≴"),
        ("\\notslash", "⌿"),
        ("\\nprecsim", "≾̸"),
        ("\\nsuccsim", "≿̸"),
        ("\\oldKoppa", "Ϙ"),
        ("\\oldkoppa", "ϙ"),
        ("\\original", "⊶"),
        ("\\parallel", "∥"),
        ("\\pentagon", "⬠"),
        ("\\plustrif", "⨨"),
        ("\\pointint", "⨕"),
        ("\\pppprime", "⁗"),
        ("\\precneqq", "⪵"),
        ("\\precnsim", "⋨"),
        ("\\profline", "⌒"),
        ("\\profsurf", "⌓"),
        ("\\pullback", "⟓"),
        ("\\Question", "⁇"),
        ("\\recorder", "⌕"),
        ("\\revangle", "⦣"),
        ("\\rfbowtie", "⧒"),
        ("\\ringplus", "⨢"),
        ("\\rppolint", "⨒"),
        ("\\rtriltri", "⧎"),
        ("\\rvzigzag", "⧙"),
        ("\\Rvzigzag", "⧛"),
        ("\\scpolint", "⨓"),
        ("\\setminus", "∖"),
        ("\\simrdots", "⩫"),
        ("\\sinewave", "∿"),
        ("\\smeparsl", "⧤"),
        ("\\sqsubset", "⊏"),
        ("\\sqsupset", "⊐"),
        ("\\sterling", "£"),
        ("\\subseteq", "⊆"),
        ("\\succneqq", "⪶"),
        ("\\succnsim", "⋩"),
        ("\\supseteq", "⊇"),
        ("\\tieinfty", "⧝"),
        ("\\tildelow", "˜"),
        ("\\timesbar", "⨱"),
        ("\\twonotes", "♫"),
        ("\\ulcorner", "⌜"),
        ("\\underbar", "̲"),
        ("\\urcorner", "⌝"),
        ("\\Uuparrow", "⤊"),
        ("\\UUparrow", "⟰"),
        ("\\varisins", "⋳"),
        ("\\varkappa", "ϰ"),
        ("\\varsigma", "ς"),
        ("\\vartheta", "ϑ"),
        ("\\varTheta", "ϴ"),
        ("\\varVdash", "⫦"),
        ("\\vectimes", "⨯"),
        ("\\veeonvee", "⩖"),
        ("\\viewdata", "⌗"),
        ("\\wedgebar", "⩟"),
        ("\\wedgedot", "⟑"),
        ("\\zproject", "⨡"),
        ("\\annuity", "⃧"),
        ("\\backsim", "∽"),
        ("\\because", "∵"),
        ("\\benzenr", "⏣"),
        ("\\between", "≬"),
        ("\\bigcirc", "○"),
        ("\\bigodot", "⨀"),
        ("\\bigstar", "★"),
        ("\\boxdiag", "⧄"),
        ("\\boxplus", "⊞"),
        ("\\bumpeqq", "⪮"),
        ("\\cirscir", "⧂"),
        ("\\closure", "⁐"),
        ("\\coloneq", "≔"),
        ("\\Coloneq", "⩴"),
        ("\\congdot", "⩭"),
        ("\\dbkarow", "⤏"),
        ("\\ddagger", "‡"),
        ("\\ddotseq", "⩷"),
        ("\\diamond", "⋄"),
        ("\\diceiii", "⚂"),
        ("\\digamma", "ϝ"),
        ("\\Digamma", "Ϝ"),
        ("\\dotplus", "∔"),
        ("\\dualmap", "⧟"),
        ("\\Elroang", "⦆"),
        ("\\enspace", " "),
        ("\\epsilon", "ϵ"),
        ("\\Epsilon", "Ε"),
        ("\\eqcolon", "≕"),
        ("\\eqqless", "⪙"),
        ("\\eqqplus", "⩱"),
        ("\\equivDD", "⩸"),
        ("\\fbowtie", "⧓"),
        ("\\fisheye", "◉"),
        ("\\gesdoto", "⪂"),
        ("\\gggnest", "⫸"),
        ("\\greater", ">"),
        ("\\gtquest", "⩼"),
        ("\\gtrless", "≷"),
        ("\\hexagon", "⎔"),
        ("\\hzigzag", "〰"),
        ("\\imageof", "⊷"),
        ("\\implies", "⟹"),
        ("\\intprod", "⨼"),
        ("\\isindot", "⋵"),
        ("\\jupiter", "♃"),
        ("\\Lbrbrak", "⟬"),
        ("\\lbrbrak", "❲"),
        ("\\lesdoto", "⪁"),
        ("\\lessdot", "⋖"),
        ("\\lessgtr", "≶"),
        ("\\lesssim", "≲"),
        ("\\lftimes", "⧔"),
        ("\\llangle", "⦉"),
        ("\\lllnest", "⫷"),
        ("\\lozenge", "◊"),
        ("\\lsqhook", "⫍"),
        ("\\ltquest", "⩻"),
        ("\\maltese", "✠"),
        ("\\matheth", "ð"),
        ("\\mathyen", "¥"),
        ("\\mercury", "☿"),
        ("\\napprox", "≉"),
        ("\\natural", "♮"),
        ("\\nbumpeq", "≏̸"),
        ("\\nBumpeq", "≎̸"),
        ("\\nearrow", "↗"),
        ("\\Nearrow", "⇗"),
        ("\\neptune", "♆"),
        ("\\nexists", "∄"),
        ("\\ngtrsim", "≵"),
        ("\\nhVvert", "⫵"),
        ("\\npolint", "⨔"),
        ("\\npreceq", "⪯̸"),
        ("\\nsubset", "⊄"),
        ("\\nsucceq", "⪰̸"),
        ("\\nsupset", "⊅"),
        ("\\nvinfty", "⧞"),
        ("\\nwarrow", "↖"),
        ("\\Nwarrow", "⇖"),
        ("\\obrbrak", "⏠"),
        ("\\obslash", "⦸"),
        ("\\olcross", "⦻"),
        ("\\Omicron", "Ο"),
        ("\\omicron", "ο"),
        ("\\overbar", "̅"),
        ("\\partial", "∂"),
        ("\\plusdot", "⨥"),
        ("\\pluseqq", "⩲"),
        ("\\plushat", "⨣"),
        ("\\plussim", "⨦"),
        ("\\ppprime", "‴"),
        ("\\preceqq", "⪳"),
        ("\\precneq", "⪱"),
        ("\\precsim", "≾"),
        ("\\pushout", "⟔"),
        ("\\questeq", "≟"),
        ("\\Rbrbrak", "⟭"),
        ("\\rbrbrak", "❳"),
        ("\\revnmid", "⫮"),
        ("\\rftimes", "⧕"),
        ("\\rrangle", "⦊"),
        ("\\rsolbar", "⧷"),
        ("\\rsqhook", "⫎"),
        ("\\scorpio", "♏"),
        ("\\searrow", "↘"),
        ("\\Searrow", "⇘"),
        ("\\shuffle", "⧢"),
        ("\\simless", "⪝"),
        ("\\simneqq", "≆"),
        ("\\simplus", "⨤"),
        ("\\smallin", "∊"),
        ("\\smallni", "∍"),
        ("\\squoval", "▢"),
        ("\\subedot", "⫃"),
        ("\\submult", "⫁"),
        ("\\subrarr", "⥹"),
        ("\\succeqq", "⪴"),
        ("\\succneq", "⪲"),
        ("\\succsim", "≿"),
        ("\\supdsub", "⫘"),
        ("\\supedot", "⫄"),
        ("\\suphsol", "⟉"),
        ("\\suphsub", "⫗"),
        ("\\suplarr", "⥻"),
        ("\\supmult", "⫂"),
        ("\\Swarrow", "⇙"),
        ("\\swarrow", "↙"),
        ("\\thermod", "⧧"),
        ("\\topfork", "⫚"),
        ("\\trprime", "‴"),
        ("\\trslash", "⫻"),
        ("\\twocaps", "⩋"),
        ("\\twocups", "⩊"),
        ("\\ubrbrak", "⏡"),
        ("\\uparrow", "↑"),
        ("\\Uparrow", "⇑"),
        ("\\Upsilon", "Υ"),
        ("\\upsilon", "υ"),
        ("\\upvDash", "⫫"),
        ("\\varbeta", "ϐ"),
        ("\\varstar", "✶"),
        ("\\veeodot", "⩒"),
        ("\\vzigzag", "⦚"),
        ("\\widehat", "̂"),
        ("\\angdnr", "⦟"),
        ("\\angles", "⦞"),
        ("\\approx", "≈"),
        ("\\assert", "⊦"),
        ("\\barcap", "⩃"),
        ("\\barcup", "⩂"),
        ("\\barvee", "⊽"),
        ("\\bigbot", "⟘"),
        ("\\bigcap", "⋂"),
        ("\\bigcup", "⋃"),
        ("\\bigtop", "⟙"),
        ("\\bigvee", "⋁"),
        ("\\bkarow", "⤍"),
        ("\\bowtie", "⋈"),
        ("\\boxast", "⧆"),
        ("\\boxbar", "◫"),
        ("\\boxbox", "⧈"),
        ("\\boxdot", "⊡"),
        ("\\btimes", "⨲"),
        ("\\bullet", "•"),
        ("\\bumpeq", "≏"),
        ("\\Bumpeq", "≎"),
        ("\\cancer", "♋"),
        ("\\candra", "̐"),
        ("\\capdot", "⩀"),
        ("\\cirbot", "⟟"),
        ("\\circeq", "≗"),
        ("\\cirmid", "⫯"),
        ("\\clomeg", "ɷ"),
        ("\\coprod", "∐"),
        ("\\cupdot", "⊍"),
        ("\\cupvee", "⩅"),
        ("\\dagger", "†"),
        ("\\daleth", "ℸ"),
        ("\\danger", "☡"),
        ("\\ddddot", "⃜"),
        ("\\degree", "°"),
        ("\\diagup", "╱"),
        ("\\diceii", "⚁"),
        ("\\diceiv", "⚃"),
        ("\\dicevi", "⚅"),
        ("\\dlcorn", "⎣"),
        ("\\dotsim", "⩪"),
        ("\\dprime", "″"),
        ("\\droang", "̚"),
        ("\\dshfnc", "┆"),
        ("\\egsdot", "⪘"),
        ("\\elsdot", "⪗"),
        ("\\emdash", "—"),
        ("\\endash", "–"),
        ("\\eparsl", "⧣"),
        ("\\eqcirc", "≖"),
        ("\\eqeqeq", "⩶"),
        ("\\eqless", "⋜"),
        ("\\eqqgtr", "⪚"),
        ("\\eqqsim", "⩳"),
        ("\\Exclam", "‼"),
        ("\\exists", "∃"),
        ("\\female", "♀"),
        ("\\forall", "∀"),
        ("\\gemini", "♊"),
        ("\\gesdot", "⪀"),
        ("\\gesles", "⪔"),
        ("\\gtlpar", "⦠"),
        ("\\gtrarr", "⥸"),
        ("\\gtrdot", "⋗"),
        ("\\gtrsim", "≳"),
        ("\\hslash", "ℏ"),
        ("\\hspace", " "),
        ("\\iiiint", "⨌"),
        ("\\iinfin", "⧜"),
        ("\\inglst", "ʖ"),
        ("\\intBar", "⨎"),
        ("\\intbar", "⨍"),
        ("\\intcap", "⨙"),
        ("\\intcup", "⨚"),
        ("\\inttop", "⌠"),
        ("\\invnot", "⌐"),
        ("\\isinvb", "⋸"),
        ("\\Lambda", "Λ"),
        ("\\lambda", "λ"),
        ("\\lAngle", "⟪"),
        ("\\langle", "⟨"),
        ("\\laplac", "⧠"),
        ("\\lbrace", "{"),
        ("\\lBrace", "⦃"),
        ("\\lbrack", "["),
        ("\\lBrack", "⟦"),
        ("\\lesdot", "⩿"),
        ("\\lesges", "⪓"),
        ("\\lfloor", "⌊"),
        ("\\lgroup", "⟮"),
        ("\\lowint", "⨜"),
        ("\\lparen", "("),
        ("\\lParen", "⦅"),
        ("\\lpargt", "⦠"),
        ("\\ltimes", "⋉"),
        ("\\ltlarr", "⥶"),
        ("\\ltrivb", "⧏"),
        ("\\Mapsto", "⤇"),
        ("\\mapsto", "↦"),
        ("\\mapsup", "↥"),
        ("\\measeq", "≞"),
        ("\\midcir", "⫰"),
        ("\\minhat", "⩟"),
        ("\\models", "⊧"),
        ("\\nasymp", "≭"),
        ("\\neqsim", "≂̸"),
        ("\\nequiv", "≢"),
        ("\\neuter", "⚲"),
        ("\\niobar", "⋾"),
        ("\\nsimeq", "≄"),
        ("\\numero", "№"),
        ("\\nVdash", "⊮"),
        ("\\nvdash", "⊬"),
        ("\\nvDash", "⊭"),
        ("\\nVDash", "⊯"),
        ("\\oiiint", "∰"),
        ("\\ominus", "⊖"),
        ("\\origof", "⊶"),
        ("\\oslash", "⊘"),
        ("\\Otimes", "⨷"),
        ("\\otimes", "⊗"),
        ("\\ovhook", "̉"),
        ("\\parsim", "⫳"),
        ("\\pgamma", "ɣ"),
        ("\\pisces", "♓"),
        ("\\planck", "ℎ"),
        ("\\pprime", "″"),
        ("\\preceq", "⪯"),
        ("\\propto", "∝"),
        ("\\prurel", "⊰"),
        ("\\pupsil", "ʊ"),
        ("\\qprime", "⁗"),
        ("\\rAngle", "⟫"),
        ("\\rangle", "⟩"),
        ("\\rbrace", "}"),
        ("\\rBrace", "⦄"),
        ("\\rbrack", "]"),
        ("\\rBrack", "⟧"),
        ("\\reapos", "‛"),
        ("\\reglst", "ʕ"),
        ("\\rfloor", "⌋"),
        ("\\rgroup", "⟯"),
        ("\\rparen", ")"),
        ("\\rParen", "⦆"),
        ("\\rtimes", "⋊"),
        ("\\rttrnr", "ɻ"),
        ("\\rvbull", "◘"),
        ("\\saturn", "♄"),
        ("\\scurel", "⊱"),
        ("\\simgtr", "⪞"),
        ("\\sqrint", "⨖"),
        ("\\square", "□"),
        ("\\sslash", "⫽"),
        ("\\stareq", "≛"),
        ("\\stigma", "ϛ"),
        ("\\Stigma", "Ϛ"),
        ("\\strike", "̶"),
        ("\\Subset", "⋐"),
        ("\\subset", "⊂"),
        ("\\subsim", "⫇"),
        ("\\subsub", "⫕"),
        ("\\subsup", "⫓"),
        ("\\succeq", "⪰"),
        ("\\sumint", "⨋"),
        ("\\sumtop", "⎲"),
        ("\\supset", "⊃"),
        ("\\Supset", "⋑"),
        ("\\supsim", "⫈"),
        ("\\supsub", "⫔"),
        ("\\supsup", "⫖"),
        ("\\taurus", "♉"),
        ("\\tminus", "⧿"),
        ("\\topbot", "⌶"),
        ("\\topcir", "⫱"),
        ("\\trnmlr", "ɰ"),
        ("\\uminus", "⩁"),
        ("\\uranus", "♅"),
        ("\\varnis", "⋻"),
        ("\\varphi", "φ"),
        ("\\varrho", "ϱ"),
        ("\\vbrtri", "⧐"),
        ("\\vDdash", "⫢"),
        ("\\veebar", "⊻"),
        ("\\veedot", "⟇"),
        ("\\vrecto", "▯"),
        ("\\Vvdash", "⊪"),
        ("\\wedgeq", "≙"),
        ("\\adots", "⋰"),
        ("\\aleph", "ℵ"),
        ("\\alpha", "α"),
        ("\\Alpha", "Α"),
        ("\\amalg", "⨿"),
        ("\\angle", "∠"),
        ("\\Angle", "⦜"),
        ("\\arceq", "≘"),
        ("\\aries", "♈"),
        ("\\asteq", "⩮"),
        ("\\asymp", "≍"),
        ("\\awint", "⨑"),
        ("\\bbsum", "⅀"),
        ("\\cdotp", "·"),
        ("\\cdots", "⋯"),
        ("\\cirfb", "◒"),
        ("\\cirfl", "◐"),
        ("\\cirfr", "◑"),
        ("\\Colon", "∷"),
        ("\\csube", "⫑"),
        ("\\csupe", "⫒"),
        ("\\DashV", "⫥"),
        ("\\dashV", "⫣"),
        ("\\dashv", "⊣"),
        ("\\Dashv", "⫤"),
        ("\\dddot", "⃛"),
        ("\\ddfnc", "⦙"),
        ("\\ddots", "⋱"),
        ("\\defas", "⧋"),
        ("\\delta", "δ"),
        ("\\Delta", "Δ"),
        ("\\dicei", "⚀"),
        ("\\dicev", "⚄"),
        ("\\disin", "⋲"),
        ("\\doteq", "≐"),
        ("\\Doteq", "≑"),
        ("\\dyogh", "ʤ"),
        ("\\eqdef", "≝"),
        ("\\eqdot", "⩦"),
        ("\\eqgtr", "⋝"),
        ("\\eqsim", "≂"),
        ("\\Equal", "⩵"),
        ("\\equal", "="),
        ("\\Equiv", "≣"),
        ("\\equiv", "≡"),
        ("\\euler", "ℯ"),
        ("\\fltns", "⏥"),
        ("\\forks", "⫝̸"),
        ("\\forkv", "⫙"),
        ("\\frown", "⌢"),
        ("\\gamma", "γ"),
        ("\\Gamma", "Γ"),
        ("\\gescc", "⪩"),
        ("\\gimel", "ℷ"),
        ("\\gneqq", "≩"),
        ("\\gnsim", "⋧"),
        ("\\gsime", "⪎"),
        ("\\gsiml", "⪐"),
        ("\\gtcir", "⩺"),
        ("\\hlmrk", "ˑ"),
        ("\\house", "⌂"),
        ("\\hvlig", "ƕ"),
        ("\\iiint", "∭"),
        ("\\image", "⊷"),
        ("\\imath", "ı"),
        ("\\indep", "⫫"),
        ("\\infty", "∞"),
        ("\\isinE", "⋹"),
        ("\\isins", "⋴"),
        ("\\jmath", "ȷ"),
        ("\\kappa", "κ"),
        ("\\Kappa", "Κ"),
        ("\\Koppa", "Ϟ"),
        ("\\koppa", "ϟ"),
        ("\\lceil", "⌈"),
        ("\\ldots", "…"),
        ("\\lescc", "⪨"),
        ("\\libra", "♎"),
        ("\\llarc", "◟"),
        ("\\lneqq", "≨"),
        ("\\lnsim", "⋦"),
        ("\\lrarc", "◞"),
        ("\\lsime", "⪍"),
        ("\\lsimg", "⪏"),
        ("\\ltcir", "⩹"),
        ("\\ltlmr", "ɱ"),
        ("\\ltphi", "ɸ"),
        ("\\minus", "−"),
        ("\\nabla", "∇"),
        ("\\ncong", "≇"),
        ("\\nhpar", "⫲"),
        ("\\nless", "≮"),
        ("\\notin", "∉"),
        ("\\nprec", "⊀"),
        ("\\nrleg", "ƞ"),
        ("\\nsime", "≄"),
        ("\\nsucc", "⊁"),
        ("\\ocirc", "̊"),
        ("\\oiint", "∯"),
        ("\\Omega", "Ω"),
        ("\\omega", "ω"),
        ("\\openo", "ɔ"),
        ("\\operp", "⦹"),
        ("\\oplus", "⊕"),
        ("\\pbgam", "ɤ"),
        ("\\perps", "⫡"),
        ("\\pluto", "♇"),
        ("\\prime", "′"),
        ("\\pscrv", "ʋ"),
        ("\\rarrx", "⥇"),
        ("\\rceil", "⌉"),
        ("\\rLarr", "⥄"),
        ("\\Rlarr", "⥂"),
        ("\\Sampi", "Ϡ"),
        ("\\sampi", "ϡ"),
        ("\\sbbrg", "̪"),
        ("\\sblhr", "˓"),
        ("\\sbrhr", "˒"),
        ("\\schwa", "ə"),
        ("\\sharp", "♯"),
        ("\\Sigma", "Σ"),
        ("\\sigma", "σ"),
        ("\\simeq", "≃"),
        ("\\simgE", "⪠"),
        ("\\simlE", "⪟"),
        ("\\smile", "⌣"),
        ("\\sqcap", "⊓"),
        ("\\Sqcap", "⩎"),
        ("\\Sqcup", "⩏"),
        ("\\sqcup", "⊔"),
        ("\\sqfse", "◪"),
        ("\\sqint", "⨖"),
        ("\\strns", "⏤"),
        ("\\tdcol", "⫶"),
        ("\\theta", "θ"),
        ("\\Theta", "Θ"),
        ("\\times", "×"),
        ("\\Times", "⨯"),
        ("\\tplus", "⧾"),
        ("\\trnrl", "ɺ"),
        ("\\trnsa", "ɒ"),
        ("\\turnk", "ʞ"),
        ("\\ularc", "◜"),
        ("\\upand", "⅋"),
        ("\\upint", "⨛"),
        ("\\uplus", "⊎"),
        ("\\urarc", "◝"),
        ("\\varpi", "ϖ"),
        ("\\vBarv", "⫩"),
        ("\\VDash", "⊫"),
        ("\\Vdash", "⊩"),
        ("\\vdash", "⊢"),
        ("\\vDash", "⊨"),
        ("\\vdots", "⋮"),
        ("\\veeeq", "≚"),
        ("\\venus", "♀"),
        ("\\verti", "ˌ"),
        ("\\verts", "ˈ"),
        ("\\virgo", "♍"),
        ("\\Vvert", "⦀"),
        ("\\wedge", "∧"),
        ("\\Wedge", "⩓"),
        ("\\xbsol", "⧹"),
        ("\\zpipe", "⨠"),
        ("\\barV", "⫪"),
        ("\\Barv", "⫧"),
        ("\\beta", "β"),
        ("\\Beta", "Β"),
        ("\\beth", "ℶ"),
        ("\\bNot", "⫭"),
        ("\\btdl", "ɬ"),
        ("\\cbrt", "∛"),
        ("\\cdot", "⋅"),
        ("\\circ", "∘"),
        ("\\cirE", "⧃"),
        ("\\cong", "≅"),
        ("\\csub", "⫏"),
        ("\\csup", "⫐"),
        ("\\dots", "…"),
        ("\\dsol", "⧶"),
        ("\\dsub", "⩤"),
        ("\\ElOr", "⩖"),
        ("\\eqeq", "⩵"),
        ("\\euro", "€"),
        ("\\fcmp", "⨾"),
        ("\\fint", "⨏"),
        ("\\Finv", "Ⅎ"),
        ("\\flat", "♭"),
        ("\\Game", "⅁"),
        ("\\geqq", "≧"),
        ("\\glst", "ʔ"),
        ("\\gneq", "⪈"),
        ("\\gtcc", "⪧"),
        ("\\hbar", "ħ"),
        ("\\iint", "∬"),
        ("\\intx", "⨘"),
        ("\\invv", "ʌ"),
        ("\\invw", "ʍ"),
        ("\\iota", "ι"),
        ("\\Iota", "Ι"),
        ("\\Join", "⨝"),
        ("\\join", "⨝"),
        ("\\late", "⪭"),
        ("\\lbag", "⟅"),
        ("\\Ldsh", "↲"),
        ("\\leqq", "≦"),
        ("\\less", "<"),
        ("\\lmrk", "ː"),
        ("\\lneq", "⪇"),
        ("\\ltcc", "⪦"),
        ("\\ltln", "ɲ"),
        ("\\male", "♂"),
        ("\\mars", "♂"),
        ("\\mlcp", "⫛"),
        ("\\nand", "⊼"),
        ("\\ngeq", "≱"),
        ("\\ngtr", "≯"),
        ("\\nisd", "⋺"),
        ("\\nleq", "≰"),
        ("\\nmid", "∤"),
        ("\\nsim", "≁"),
        ("\\obar", "⌽"),
        ("\\obot", "⦺"),
        ("\\odiv", "⨸"),
        ("\\odot", "⊙"),
        ("\\oint", "∮"),
        ("\\palh", "̡"),
        ("\\perp", "⟂"),
        ("\\Prec", "⪻"),
        ("\\prec", "≺"),
        ("\\prod", "∏"),
        ("\\quad", " "),
        ("\\rais", "˔"),
        ("\\rasp", "ʼ"),
        ("\\rbag", "⟆"),
        ("\\Rdsh", "↳"),
        ("\\rsub", "⩥"),
        ("\\rtld", "ɖ"),
        ("\\rtll", "ɭ"),
        ("\\rtln", "ɳ"),
        ("\\rtlr", "ɽ"),
        ("\\rtls", "ʂ"),
        ("\\rtlt", "ʈ"),
        ("\\rtlz", "ʐ"),
        ("\\sime", "≃"),
        ("\\smte", "⪬"),
        ("\\sout", "̶"),
        ("\\sqfl", "◧"),
        ("\\sqfr", "◨"),
        ("\\star", "⋆"),
        ("\\succ", "≻"),
        ("\\Succ", "⪼"),
        ("\\surd", "√"),
        ("\\tesh", "ʧ"),
        ("\\toea", "⤨"),
        ("\\tona", "⤧"),
        ("\\tosa", "⤩"),
        ("\\towa", "⤪"),
        ("\\trna", "ɐ"),
        ("\\trnh", "ɥ"),
        ("\\trnm", "ɯ"),
        ("\\trnr", "ɹ"),
        ("\\trnt", "ʇ"),
        ("\\trny", "ʎ"),
        ("\\upin", "⟒"),
        ("\\Vbar", "⫫"),
        ("\\vBar", "⫨"),
        ("\\Vert", "‖"),
        ("\\vert", "|"),
        ("\\xrat", "℞"),
        ("\\xsol", "⧸"),
        ("\\yogh", "ʒ"),
        ("\\Zbar", "Ƶ"),
        ("\\zcmp", "⨟"),
        ("\\Zeta", "Ζ"),
        ("\\zeta", "ζ"),
        ("\\And", "⩓"),
        ("\\ast", "∗"),
        ("\\bot", "⊥"),
        ("\\Bot", "⫫"),
        ("\\cap", "∩"),
        ("\\Cap", "⋒"),
        ("\\chi", "χ"),
        ("\\Chi", "Χ"),
        ("\\Cup", "⋓"),
        ("\\cup", "∪"),
        ("\\del", "∇"),
        ("\\div", "÷"),
        ("\\ell", "ℓ"),
        ("\\esh", "ʃ"),
        ("\\Eta", "Η"),
        ("\\eta", "η"),
        ("\\eth", "ð"),
        ("\\fhr", "ɾ"),
        ("\\geq", "≥"),
        ("\\ggg", "⋙"),
        ("\\gla", "⪥"),
        ("\\glE", "⪒"),
        ("\\glj", "⪤"),
        ("\\iff", "⟺"),
        ("\\int", "∫"),
        ("\\Lap", "⧊"),
        ("\\lat", "⪫"),
        ("\\ldq", "“"),
        ("\\leo", "♌"),
        ("\\leq", "≤"),
        ("\\lgE", "⪑"),
        ("\\lll", "⋘"),
        ("\\low", "˕"),
        ("\\Lsh", "↰"),
        ("\\mho", "℧"),
        ("\\mid", "∣"),
        ("\\neg", "¬"),
        ("\\neq", "≠"),
        ("\\nis", "⋼"),
        ("\\nni", "∌"),
        ("\\nor", "⊽"),
        ("\\Not", "⫬"),
        ("\\not", "̸"),
        ("\\ohm", "Ω"),
        ("\\pes", "₧"),
        ("\\phi", "ϕ"),
        ("\\Phi", "Φ"),
        ("\\Psi", "Ψ"),
        ("\\psi", "ψ"),
        ("\\QED", "∎"),
        ("\\rdq", "”"),
        ("\\rho", "ρ"),
        ("\\Rho", "Ρ"),
        ("\\Rsh", "↱"),
        ("\\sim", "∼"),
        ("\\smt", "⪪"),
        ("\\sum", "∑"),
        ("\\sun", "☼"),
        ("\\Tau", "Τ"),
        ("\\tau", "τ"),
        ("\\Top", "⫪"),
        ("\\top", "⊤"),
        ("\\Vee", "⩔"),
        ("\\vee", "∨"),
        ("\\xor", "⊻"),
        ("\\yen", "¥"),
        ("\\Yup", "⅄"),
        ("\\AA", "Å"),
        ("\\aa", "å"),
        ("\\ae", "æ"),
        ("\\AE", "Æ"),
        ("\\DH", "Ð"),
        ("\\dh", "ð"),
        ("\\DJ", "Đ"),
        ("\\dj", "đ"),
        ("\\ge", "≥"),
        ("\\gg", "≫"),
        ("\\Gt", "⪢"),
        ("\\Im", "ℑ"),
        ("\\in", "∈"),
        ("\\le", "≤"),
        ("\\ll", "≪"),
        ("\\lq", "‘"),
        ("\\Lt", "⪡"),
        ("\\mp", "∓"),
        ("\\Mu", "Μ"),
        ("\\mu", "μ"),
        ("\\ne", "≠"),
        ("\\ng", "ŋ"),
        ("\\NG", "Ŋ"),
        ("\\ni", "∋"),
        ("\\Nu", "Ν"),
        ("\\nu", "ν"),
        ("\\OE", "Œ"),
        ("\\oe", "œ"),
        ("\\Or", "⩔"),
        ("\\pi", "π"),
        ("\\Pi", "Π"),
        ("\\pm", "±"),
        ("\\Re", "ℜ"),
        ("\\rh", "̢"),
        ("\\rl", "ɼ"),
        ("\\rq", "’"),
        ("\\ss", "ß"),
        ("\\TH", "Þ"),
        ("\\th", "þ"),
        ("\\to", "→"),
        ("\\wp", "℘"),
        ("\\wr", "≀"),
        ("\\xi", "ξ"),
        ("\\Xi", "Ξ"),
        ("\\H", "̋"),
        ("\\L", "Ł"),
        ("\\O", "Ø"),
        ("\\P", "¶"),
        ("\\S", "§"),
        // --- Function names (not in symbol data) ---
        ("\\arcsin", "arcsin"),
        ("\\arccos", "arccos"),
        ("\\arctan", "arctan"),
        ("\\sinh", "sinh"),
        ("\\cosh", "cosh"),
        ("\\tanh", "tanh"),
        ("\\coth", "coth"),
        ("\\sin", "sin"),
        ("\\cos", "cos"),
        ("\\tan", "tan"),
        ("\\cot", "cot"),
        ("\\sec", "sec"),
        ("\\csc", "csc"),
        ("\\log", "log"),
        ("\\ln", "ln"),
        ("\\exp", "exp"),
        ("\\lim", "lim"),
        ("\\limsup", "lim sup"),
        ("\\liminf", "lim inf"),
        ("\\max", "max"),
        ("\\min", "min"),
        ("\\det", "det"),
        ("\\dim", "dim"),
        ("\\ker", "ker"),
        ("\\hom", "hom"),
        ("\\arg", "arg"),
        ("\\deg", "deg"),
        ("\\gcd", "gcd"),
        ("\\sup", "sup"),
        ("\\inf", "inf"),
        ("\\Pr", "Pr"),
        // --- Spacing commands ---
        ("\\qquad", "  "),
        ("\\quad", " "),
        ("\\,", "\u{2009}"),
        ("\\:", "\u{2005}"),
        ("\\;", " "),
        ("\\!", ""),
        ("\\ ", " "),
        // --- Delimiter commands (strip) ---
        ("\\left", ""),
        ("\\right", ""),
        // --- Logic operators ---
        ("\\land", "\u{2227}"),
        ("\\lor", "\u{2228}"),
        ("\\lnot", "\u{00AC}"),
    ];

    for (from, to) in replacements {
        s = s.replace(from, to);
    }

    // 3. Superscripts and subscripts
    s = process_scripts(&s);

    // 4. Strip remaining braces
    s = s.replace(['{', '}'], "");

    s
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

                let highlight_offset: Option<usize> = if !self.search_matches.is_empty() {
                    Some(self.search_matches[self.current_match])
                } else {
                    None
                };
                let dark_mode = self.dark_mode;
                let query = self.search_query.clone();

                let output = scroll_area.show(ui, |ui| {
                    ui.add_space(8.0);

                    let blocks = split_blocks(&self.markdown_content);
                    for (j, &(block_offset, block_text)) in blocks.iter().enumerate() {
                        let is_match = highlight_offset.is_some_and(|off| {
                            off >= block_offset && off < block_offset + block_text.len()
                        });

                        if is_match {
                            let match_off = highlight_offset.unwrap();
                            let rendered = ui.push_id(j, |ui| {
                                render_block_with_highlight(
                                    ui,
                                    block_text,
                                    match_off - block_offset,
                                    query.len(),
                                    dark_mode,
                                )
                            });
                            if !rendered.inner {
                                // Fallback for tables/code blocks: CommonMarkViewer + block highlight
                                let resp = ui.push_id(format!("{}_fb", j), |ui| {
                                    CommonMarkViewer::new()
                                        .show(ui, &mut self.cache, block_text);
                                });
                                draw_highlight_rect(ui, resp.response.rect, dark_mode);
                            }
                        } else {
                            ui.push_id(j, |ui| {
                                CommonMarkViewer::new()
                                    .show(ui, &mut self.cache, block_text);
                            });
                        }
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

                let highlight_offset: Option<usize> = if !self.search_matches.is_empty() {
                    Some(self.search_matches[self.current_match])
                } else {
                    None
                };
                let dark_mode = self.dark_mode;
                let content_len = self.markdown_content.len();
                let query = self.search_query.clone();

                let output = scroll_area.show(ui, |ui| {
                    ui.add_space(8.0);

                    // Content before first heading (if any)
                    if offsets[0] > 0 {
                        let preamble = &self.markdown_content[..offsets[0]];
                        if !preamble.trim().is_empty() {
                            let blocks = split_blocks(preamble);
                            for (j, &(block_offset, block_text)) in blocks.iter().enumerate() {
                                let is_match = highlight_offset.is_some_and(|off| {
                                    off >= block_offset
                                        && off < block_offset + block_text.len()
                                });
                                if is_match {
                                    let match_off = highlight_offset.unwrap();
                                    let rendered = ui.push_id(format!("pre_b{}", j), |ui| {
                                        render_block_with_highlight(
                                            ui,
                                            block_text,
                                            match_off - block_offset,
                                            query.len(),
                                            dark_mode,
                                        )
                                    });
                                    if !rendered.inner {
                                        let resp =
                                            ui.push_id(format!("pre_b{}_fb", j), |ui| {
                                                CommonMarkViewer::new()
                                                    .show(ui, &mut self.cache, block_text);
                                            });
                                        draw_highlight_rect(
                                            ui,
                                            resp.response.rect,
                                            dark_mode,
                                        );
                                    }
                                } else {
                                    ui.push_id(format!("pre_b{}", j), |ui| {
                                        CommonMarkViewer::new()
                                            .show(ui, &mut self.cache, block_text);
                                    });
                                }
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
                                let abs_start = sec_start + block_offset;
                                let is_match = highlight_offset.is_some_and(|off| {
                                    off >= abs_start
                                        && off < abs_start + block_text.len()
                                });
                                if is_match {
                                    let match_off = highlight_offset.unwrap();
                                    let rendered = ui.push_id(j, |ui| {
                                        render_block_with_highlight(
                                            ui,
                                            block_text,
                                            match_off - abs_start,
                                            query.len(),
                                            dark_mode,
                                        )
                                    });
                                    if !rendered.inner {
                                        let resp = ui.push_id(format!("{}_fb", j), |ui| {
                                            CommonMarkViewer::new()
                                                .show(ui, &mut self.cache, block_text);
                                        });
                                        draw_highlight_rect(
                                            ui,
                                            resp.response.rect,
                                            dark_mode,
                                        );
                                    }
                                } else {
                                    ui.push_id(j, |ui| {
                                        CommonMarkViewer::new()
                                            .show(ui, &mut self.cache, block_text);
                                    });
                                }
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
