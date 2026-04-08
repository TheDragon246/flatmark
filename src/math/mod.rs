mod scripts;
pub use scripts::process_scripts;

mod symbols;
pub use symbols::SYMBOL_TABLE;

mod latex;
pub use latex::{find_matching_brace, latex_to_unicode};

/// Pre-process markdown: replace `$...$` and `$$...$$` with unicode-approximated text.
/// Skips code spans (backticks) and fenced code blocks. Respects escaped `\$`.
pub fn preprocess_math(markdown: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_math_processed() {
        let input = "The value $x^2$ is important.";
        let result = preprocess_math(input);
        assert!(result.contains("x²"));
        assert!(result.contains("The value "));
        assert!(result.contains(" is important."));
        assert!(!result.contains('$'));
    }

    #[test]
    fn display_math_processed() {
        let input = "Before\n$$\\alpha + \\beta$$\nAfter";
        let result = preprocess_math(input);
        assert!(result.contains('α'));
        assert!(result.contains('β'));
        assert!(!result.contains("$$"));
    }

    #[test]
    fn code_fence_skipped() {
        let input = "```\n$x^2$\n```";
        let result = preprocess_math(input);
        assert_eq!(result, input);
    }

    #[test]
    fn inline_code_skipped() {
        let input = "Use `$x$` for math.";
        let result = preprocess_math(input);
        assert!(result.contains("`$x$`"));
    }

    #[test]
    fn no_math_unchanged() {
        let input = "Just regular text.";
        assert_eq!(preprocess_math(input), input);
    }

    #[test]
    fn escaped_dollar_preserved() {
        let input = "Price is \\$5.";
        let result = preprocess_math(input);
        assert!(result.contains("$5"));
        assert!(!result.contains('\\'));
    }

    #[test]
    fn empty_input() {
        assert_eq!(preprocess_math(""), "");
    }

    #[test]
    fn unclosed_inline_math_passthrough() {
        let input = "Value $x is here.";
        let result = preprocess_math(input);
        assert!(result.contains("$x"));
    }

    #[test]
    fn unclosed_display_math_passthrough() {
        let input = "Value $$x is here.";
        let result = preprocess_math(input);
        assert!(result.contains("$$x"));
    }
}
