use super::symbols::SYMBOL_TABLE;
use super::scripts::process_scripts;

pub fn find_matching_brace(s: &str, open_pos: usize) -> Option<usize> {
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

/// Convert a single LaTeX math expression to a unicode approximation.
pub fn latex_to_unicode(latex: &str) -> String {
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
                // \color{red} without second brace group — just strip \color{...}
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
    for (from, to) in SYMBOL_TABLE {
        s = s.replace(from, to);
    }

    // 3. Superscripts and subscripts
    s = process_scripts(&s);

    // 4. Strip remaining braces
    s = s.replace(['{', '}'], "");

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- find_matching_brace ---
    #[test]
    fn brace_simple() {
        assert_eq!(find_matching_brace("{abc}", 0), Some(4));
    }
    #[test]
    fn brace_nested() {
        assert_eq!(find_matching_brace("{a{b}c}", 0), Some(6));
    }
    #[test]
    fn brace_inner() {
        assert_eq!(find_matching_brace("{a{b}c}", 2), Some(4));
    }
    #[test]
    fn brace_unmatched() {
        assert_eq!(find_matching_brace("{abc", 0), None);
    }
    #[test]
    fn brace_not_at_brace() {
        assert_eq!(find_matching_brace("abc", 0), None);
    }
    #[test]
    fn brace_out_of_bounds() {
        assert_eq!(find_matching_brace("abc", 10), None);
    }

    // --- latex_to_unicode: fractions ---
    #[test]
    fn frac_simple() {
        assert_eq!(latex_to_unicode("\\frac{a}{b}"), "a/b");
    }
    #[test]
    fn frac_complex_args() {
        assert_eq!(latex_to_unicode("\\frac{x + 1}{y - 2}"), "(x + 1)/(y - 2)");
    }

    // --- sqrt ---
    #[test]
    fn sqrt_single_char() {
        assert_eq!(latex_to_unicode("\\sqrt{x}"), "√x");
    }
    #[test]
    fn sqrt_multi_char() {
        assert_eq!(latex_to_unicode("\\sqrt{xy}"), "√(xy)");
    }

    // --- mathbb ---
    #[test]
    fn mathbb_known() {
        assert_eq!(latex_to_unicode("\\mathbb{R}"), "ℝ");
        assert_eq!(latex_to_unicode("\\mathbb{Z}"), "ℤ");
    }
    #[test]
    fn mathbb_unknown() {
        assert_eq!(latex_to_unicode("\\mathbb{X}"), "X");
    }

    // --- combining diacritics ---
    #[test]
    fn hat() {
        assert_eq!(latex_to_unicode("\\hat{x}"), "x\u{0302}");
    }
    #[test]
    fn bar() {
        assert_eq!(latex_to_unicode("\\bar{x}"), "x\u{0304}");
    }
    #[test]
    fn vec_diacritic() {
        assert_eq!(latex_to_unicode("\\vec{x}"), "x\u{20D7}");
    }

    // --- binom ---
    #[test]
    fn binom() {
        assert_eq!(latex_to_unicode("\\binom{n}{k}"), "(n, k)");
    }

    // --- environments ---
    #[test]
    fn bmatrix() {
        let input = "\\begin{bmatrix}1 & 2\\\\3 & 4\\end{bmatrix}";
        assert_eq!(latex_to_unicode(input), "[1, 2; 3, 4]");
    }
    #[test]
    fn pmatrix() {
        let input = "\\begin{pmatrix}a & b\\end{pmatrix}";
        assert_eq!(latex_to_unicode(input), "(a, b)");
    }
    #[test]
    fn aligned_env() {
        let input = "\\begin{aligned}x &= 1\\\\y &= 2\\end{aligned}";
        let result = latex_to_unicode(input);
        assert!(result.contains("x  = 1"));
        assert!(result.contains("y  = 2"));
    }
    #[test]
    fn cases_env() {
        let input = "\\begin{cases}x & y\\\\a & b\\end{cases}";
        let result = latex_to_unicode(input);
        assert!(result.contains('\u{FF5B}'));
    }

    // --- font commands ---
    #[test]
    fn mathbf_stripped() {
        assert_eq!(latex_to_unicode("\\mathbf{x}"), "x");
    }
    #[test]
    fn text_stripped() {
        assert_eq!(latex_to_unicode("\\text{hello}"), "hello");
    }

    // --- negation ---
    #[test]
    fn not_equals() {
        assert_eq!(latex_to_unicode("\\not="), "≠");
    }
    #[test]
    fn not_in() {
        assert_eq!(latex_to_unicode("\\not\\in"), "∉");
    }

    // --- symbol table ---
    #[test]
    fn alpha_symbol() {
        assert_eq!(latex_to_unicode("\\alpha"), "α");
    }
    #[test]
    fn rightarrow_symbol() {
        assert_eq!(latex_to_unicode("\\rightarrow"), "→");
    }

    // --- nested ---
    #[test]
    fn frac_inside_sqrt() {
        assert_eq!(latex_to_unicode("\\sqrt{\\frac{a}{b}}"), "√(a/b)");
    }
    #[test]
    fn superscript_in_latex() {
        assert_eq!(latex_to_unicode("x^2"), "x²");
    }

    // --- brace stripping ---
    #[test]
    fn remaining_braces_stripped() {
        assert_eq!(latex_to_unicode("{x}"), "x");
    }

    // --- sizing ---
    #[test]
    fn sizing_stripped() {
        assert_eq!(latex_to_unicode("\\Big("), "(");
    }

    // --- pmod ---
    #[test]
    fn pmod() {
        assert_eq!(latex_to_unicode("a \\pmod{n}"), "a (mod n)");
    }

    // --- tag ---
    #[test]
    fn tag() {
        assert_eq!(latex_to_unicode("x \\tag{1}"), "x (1)");
    }

    // --- label ---
    #[test]
    fn label_stripped() {
        assert_eq!(latex_to_unicode("x \\label{eq1}"), "x ");
    }
}
