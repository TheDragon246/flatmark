use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub struct TocEntry {
    pub title: String,
    pub level: u8,
    pub byte_offset: usize,
}

pub fn heading_level_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

pub fn extract_toc(markdown: &str) -> Vec<TocEntry> {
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
pub fn split_blocks(text: &str) -> Vec<(usize, &str)> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_levels() {
        assert_eq!(heading_level_to_u8(HeadingLevel::H1), 1);
        assert_eq!(heading_level_to_u8(HeadingLevel::H3), 3);
        assert_eq!(heading_level_to_u8(HeadingLevel::H6), 6);
    }

    #[test]
    fn toc_single_heading() {
        let md = "# Hello\nSome text";
        let toc = extract_toc(md);
        assert_eq!(toc.len(), 1);
        assert_eq!(toc[0].title, "Hello");
        assert_eq!(toc[0].level, 1);
        assert_eq!(toc[0].byte_offset, 0);
    }

    #[test]
    fn toc_nested_headings() {
        let md = "# Top\n## Sub\n### SubSub";
        let toc = extract_toc(md);
        assert_eq!(toc.len(), 3);
        assert_eq!(toc[0].level, 1);
        assert_eq!(toc[1].level, 2);
        assert_eq!(toc[2].level, 3);
    }

    #[test]
    fn toc_code_in_heading() {
        let md = "# Hello `world`";
        let toc = extract_toc(md);
        assert_eq!(toc.len(), 1);
        assert_eq!(toc[0].title, "Hello world");
    }

    #[test]
    fn toc_no_headings() {
        let md = "Just text\nMore text";
        assert!(extract_toc(md).is_empty());
    }

    #[test]
    fn toc_empty() {
        assert!(extract_toc("").is_empty());
    }

    #[test]
    fn blocks_paragraph_break() {
        let text = "First paragraph.\n\nSecond paragraph.";
        let blocks = split_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].1.contains("First"));
        assert!(blocks[1].1.contains("Second"));
    }

    #[test]
    fn blocks_code_fence_preserved() {
        let text = "Before\n\n```\nline1\n\nline2\n```\n\nAfter";
        let blocks = split_blocks(text);
        let code_block = blocks.iter().find(|(_, t)| t.contains("```")).unwrap();
        assert!(code_block.1.contains("line1"));
        assert!(code_block.1.contains("line2"));
    }

    #[test]
    fn blocks_consecutive_blank_lines() {
        let text = "First\n\n\n\nSecond";
        let blocks = split_blocks(text);
        assert_eq!(blocks.len(), 2);
    }

    #[test]
    fn blocks_single_block() {
        let text = "Just one block with no breaks.";
        let blocks = split_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].0, 0);
        assert_eq!(blocks[0].1, text);
    }

    #[test]
    fn blocks_empty() {
        assert!(split_blocks("").is_empty());
    }

    #[test]
    fn blocks_whitespace_only() {
        assert!(split_blocks("   \n\n   ").is_empty());
    }

    #[test]
    fn blocks_trailing_content() {
        let text = "First\n\nSecond";
        let blocks = split_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[1].1.contains("Second"));
    }

    #[test]
    fn blocks_offsets_correct() {
        let text = "AAA\n\nBBB";
        let blocks = split_blocks(text);
        assert_eq!(blocks[0].0, 0);
        assert_eq!(blocks[1].0, 5);
    }
}
