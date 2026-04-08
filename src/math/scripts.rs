pub fn to_superscript(c: char) -> Option<char> {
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

pub fn to_subscript(c: char) -> Option<char> {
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

/// Process `^{...}` / `^x` superscripts and `_{...}` / `_x` subscripts.
pub fn process_scripts(s: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn superscript_digit() {
        assert_eq!(to_superscript('2'), Some('²'));
        assert_eq!(to_superscript('0'), Some('⁰'));
    }

    #[test]
    fn superscript_letter() {
        assert_eq!(to_superscript('n'), Some('ⁿ'));
        assert_eq!(to_superscript('x'), Some('ˣ'));
    }

    #[test]
    fn superscript_unsupported() {
        assert_eq!(to_superscript('a'), None);
    }

    #[test]
    fn subscript_digit() {
        assert_eq!(to_subscript('1'), Some('₁'));
    }

    #[test]
    fn subscript_operator() {
        assert_eq!(to_subscript('+'), Some('₊'));
    }

    #[test]
    fn subscript_unsupported() {
        assert_eq!(to_subscript('a'), None);
    }

    #[test]
    fn process_single_superscript() {
        assert_eq!(process_scripts("x^2"), "x²");
    }

    #[test]
    fn process_single_subscript() {
        assert_eq!(process_scripts("x_3"), "x₃");
    }

    #[test]
    fn process_braced_subscript() {
        assert_eq!(process_scripts("x_{10}"), "x₁₀");
    }

    #[test]
    fn process_braced_superscript_operators() {
        assert_eq!(process_scripts("x^{2+3}"), "x²⁺³");
    }

    #[test]
    fn process_unsupported_single_fallback() {
        assert_eq!(process_scripts("x^a"), "x^a");
    }

    #[test]
    fn process_unsupported_braced_fallback() {
        assert_eq!(process_scripts("x^{ab}"), "x^(ab)");
    }

    #[test]
    fn process_unsupported_single_char_braced() {
        assert_eq!(process_scripts("x^{a}"), "x^a");
    }

    #[test]
    fn process_mixed_super_sub() {
        assert_eq!(process_scripts("x^2_3"), "x²₃");
    }

    #[test]
    fn process_no_scripts() {
        assert_eq!(process_scripts("hello world"), "hello world");
    }

    #[test]
    fn process_empty() {
        assert_eq!(process_scripts(""), "");
    }
}
