//! Decides whether a git diff changes only comments, so CI can stand compile,
//! browser and probe jobs down for comment-only pull requests and merge
//! groups. Unsupported files, parse failures, adds/deletes/renames, mode
//! changes and binary content all return false: the fast path fails closed.

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::process::Command;

#[derive(Default)]
struct Mask {
    code: String,
    line: usize,
    protected_lines: BTreeSet<usize>,
    commented_lines: BTreeSet<usize>,
}

impl Mask {
    fn add_char(&mut self, c: char) {
        self.code.push(c);
        if c == '\n' {
            self.line += 1;
        }
    }

    fn add_str(&mut self, text: &str) {
        self.code.push_str(text);
        self.line += text.bytes().filter(|&b| b == b'\n').count();
    }

    fn mark_commented(&mut self) {
        self.commented_lines.insert(self.line);
    }

    fn mark_protected(&mut self, start: usize, end: usize) {
        if start > end {
            return;
        }
        for line in start..=end {
            self.protected_lines.insert(line);
        }
    }

    fn normalized(&self, source: &str) -> Vec<String> {
        let directives = directive_lines(source);
        let source: Vec<&str> = source.split('\n').collect();
        let mut out = Vec::new();
        for (index, raw) in self.code.split('\n').enumerate() {
            if directives.contains(&index) {
                let text = source.get(index).copied().unwrap_or_default();
                out.push(format!("D:{}", text.trim()));
            }
            let protected = self.protected_lines.contains(&index);
            let mut line = raw.to_string();
            // A removed comment can leave the whitespace before it on a line
            // partly inside a multiline literal; trim it even there, while
            // keeping blank lines inside the literal significant.
            if self.commented_lines.contains(&index) {
                line = line.trim_end_matches([' ', '\t']).to_string();
            }
            if !protected && line.trim().is_empty() {
                continue;
            }
            out.push(format!("{}:{line}", if protected { 'P' } else { 'C' }));
        }
        out
    }
}

const DIRECTIVES: &[&str] = &[
    "@ts-",
    "<reference",
    "<amd-",
    "@jsx",
    "@vite-ignore",
    "@vitest-environment",
    "__pure__",
    "__no_side_effects__",
    "sourcemappingurl",
    "svelte-ignore",
    "eslint-",
    "biome-ignore",
    "prettier-ignore",
    "stylelint-",
    "@public",
    "@internal",
    "@lintignore",
    "/*!",
    "@license",
    "@preserve",
    "safety:",
    "shellcheck",
];

fn directive_lines(source: &str) -> BTreeSet<usize> {
    let source = source.to_ascii_lowercase();
    let is_directive = |text: &str| DIRECTIVES.iter().any(|d| text.contains(d));
    let mut lines: BTreeSet<usize> = source
        .split('\n')
        .enumerate()
        .filter(|(_, line)| is_directive(line))
        .map(|(index, _)| index)
        .collect();
    for (open, close) in [("/*", "*/"), ("<!--", "-->")] {
        let mut line = 0;
        let mut rest = source.as_str();
        while let Some((before, from_open)) = rest.split_once(open) {
            line += before.matches('\n').count();
            let Some((body, after)) = from_open.split_once(close) else {
                break;
            };
            let end = line + body.matches('\n').count();
            if is_directive(body) || (open == "/*" && body.starts_with('!')) {
                lines.extend(line..=end);
            }
            line = end;
            rest = after;
        }
    }
    lines
}

fn at(chars: &[char], i: usize) -> Option<char> {
    chars.get(i).copied()
}

fn prev(chars: &[char], i: usize) -> Option<char> {
    i.checked_sub(1).and_then(|p| chars.get(p).copied())
}

fn starts_with_chars(chars: &[char], i: usize, pattern: &[char]) -> bool {
    let Some(slice) = chars.get(i..i.saturating_add(pattern.len())) else {
        return false;
    };
    slice == pattern
}

fn starts_with_str(chars: &[char], i: usize, pattern: &str) -> bool {
    for (offset, expected) in pattern.chars().enumerate() {
        if at(chars, i + offset) != Some(expected) {
            return false;
        }
    }
    true
}

fn starts_with_ignore_ascii_case(chars: &[char], i: usize, pattern: &str) -> bool {
    for (offset, expected) in pattern.chars().enumerate() {
        let Some(actual) = at(chars, i + offset) else {
            return false;
        };
        if !actual.eq_ignore_ascii_case(&expected) {
            return false;
        }
    }
    true
}

fn add_range(mask: &mut Mask, chars: &[char], start: usize, end: usize) {
    if let Some(slice) = chars.get(start..end) {
        for &c in slice {
            mask.add_char(c);
        }
    }
}

fn chars_to_string(chars: &[char], start: usize, end: usize) -> String {
    chars
        .get(start..end)
        .map(|slice| slice.iter().collect())
        .unwrap_or_default()
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_js_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn is_js_ident_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn is_rust_doc_comment(chars: &[char], i: usize) -> bool {
    if starts_with_str(chars, i, "//!") || starts_with_str(chars, i, "/*!") {
        return true;
    }
    let after = at(chars, i + 3);
    (starts_with_str(chars, i, "///") && after != Some('/'))
        || (starts_with_str(chars, i, "/**") && !matches!(after, Some('*' | '/')))
}

fn rust_comment_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start + 2;
    if at(chars, start + 1) == Some('/') {
        while at(chars, i).is_some_and(|c| c != '\n') {
            i += 1;
        }
        return Some(i);
    }
    let mut depth = 1usize;
    while i < chars.len() {
        if starts_with_str(chars, i, "/*") {
            depth += 1;
            i += 2;
        } else if starts_with_str(chars, i, "*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn scan_rust(chars: &[char], mask: &mut Mask) -> bool {
    let mut i = 0;
    while let Some(c) = at(chars, i) {
        if c == '\n' {
            mask.add_char('\n');
            i += 1;
            continue;
        }
        if is_rust_doc_comment(chars, i) {
            let Some(end) = rust_comment_end(chars, i) else {
                return false;
            };
            let start_line = mask.line;
            add_range(mask, chars, i, end);
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            i = end;
            continue;
        }
        if c == '/' && at(chars, i + 1) == Some('/') {
            mask.mark_commented();
            mask.add_char(' ');
            i += 2;
            while at(chars, i).is_some_and(|ch| ch != '\n') {
                i += 1;
            }
            continue;
        }
        if c == '/' && at(chars, i + 1) == Some('*') {
            mask.mark_commented();
            mask.add_char(' ');
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if at(chars, i) == Some('\n') {
                    mask.add_char('\n');
                    i += 1;
                    continue;
                }
                if starts_with_chars(chars, i, &['/', '*']) {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if starts_with_chars(chars, i, &['*', '/']) {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if depth > 0 {
                return false;
            }
            mask.mark_commented();
            continue;
        }
        if (c == 'r' || ((c == 'b' || c == 'c') && at(chars, i + 1) == Some('r')))
            && !prev(chars, i).is_some_and(is_ident_char)
        {
            let mut j = i;
            if matches!(at(chars, j), Some('b' | 'c')) {
                j += 1;
            }
            if at(chars, j) == Some('r') {
                j += 1;
            }
            let mut hashes = 0usize;
            while at(chars, j) == Some('#') {
                hashes += 1;
                j += 1;
            }
            if at(chars, j) == Some('"') {
                let start_line = mask.line;
                add_range(mask, chars, i, j + 1);
                let mut k = j + 1;
                let mut closed = false;
                while k < chars.len() {
                    if at(chars, k) == Some('"') {
                        let mut suffix = true;
                        for offset in 1..=hashes {
                            if at(chars, k + offset) != Some('#') {
                                suffix = false;
                                break;
                            }
                        }
                        if suffix {
                            add_range(mask, chars, k, k + 1 + hashes);
                            k += 1 + hashes;
                            closed = true;
                            break;
                        }
                    }
                    if let Some(ch) = at(chars, k) {
                        mask.add_char(ch);
                    }
                    k += 1;
                }
                if !closed {
                    return false;
                }
                if mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                i = k;
                continue;
            }
        }
        if c == '"' {
            let start_line = mask.line;
            mask.add_char('"');
            let mut j = i + 1;
            let mut closed = false;
            while j < chars.len() {
                let Some(ch) = at(chars, j) else { break };
                if ch == '\\' {
                    mask.add_char(ch);
                    j += 1;
                    if let Some(next) = at(chars, j) {
                        mask.add_char(next);
                        j += 1;
                    }
                    continue;
                }
                if ch == '"' {
                    mask.add_char(ch);
                    j += 1;
                    closed = true;
                    break;
                }
                mask.add_char(ch);
                j += 1;
            }
            if !closed {
                return false;
            }
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            i = j;
            continue;
        }
        if c == '\'' {
            let mut j = i + 1;
            let mut closed = false;
            if let Some(next) = at(chars, j) {
                if next == '\\' {
                    let mut k = j;
                    while let Some(ch) = at(chars, k) {
                        if ch == '\n' {
                            break;
                        }
                        if ch == '\\' {
                            k += 2;
                            continue;
                        }
                        if ch == '\'' {
                            closed = true;
                            j = k + 1;
                            break;
                        }
                        k += 1;
                    }
                } else if at(chars, j + 1) == Some('\'') {
                    closed = true;
                    j += 2;
                }
            }
            if closed {
                add_range(mask, chars, i, j);
                i = j;
                continue;
            }
            mask.add_char('\'');
            i += 1;
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    true
}

const JS_EXPR_KEYWORDS: &[&str] = &[
    "return",
    "throw",
    "case",
    "delete",
    "void",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "do",
    "else",
    "yield",
    "await",
    "default",
];
const JS_CONTROL_KEYWORDS: &[&str] = &["if", "while", "for", "with", "switch", "catch"];

fn scan_regex(chars: &[char], start: usize) -> Option<usize> {
    let mut j = start + 1;
    let mut in_class = false;
    while let Some(c) = at(chars, j) {
        if c == '\n' || c == '\r' {
            return None;
        }
        if c == '\\' {
            j += 2;
            continue;
        }
        if in_class {
            if c == ']' {
                in_class = false;
            }
            j += 1;
            continue;
        }
        if c == '[' {
            in_class = true;
            j += 1;
            continue;
        }
        if c == '/' {
            j += 1;
            while at(chars, j).is_some_and(|ch| ch.is_ascii_alphabetic()) {
                j += 1;
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

fn scan_js_quoted(chars: &[char], mask: &mut Mask, start: usize, quote: char) -> Option<usize> {
    mask.add_char(quote);
    let mut i = start + 1;
    while let Some(c) = at(chars, i) {
        if c == '\\' {
            mask.add_char(c);
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                i += 1;
            }
            continue;
        }
        if c == quote {
            mask.add_char(c);
            return Some(i + 1);
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

fn scan_template(chars: &[char], mask: &mut Mask, start: usize) -> Option<usize> {
    let mut i = start;
    while let Some(c) = at(chars, i) {
        if c == '\\' {
            mask.add_char(c);
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                i += 1;
            }
            continue;
        }
        if c == '`' {
            mask.add_char('`');
            return Some(i + 1);
        }
        if c == '$' && at(chars, i + 1) == Some('{') {
            mask.add_char('$');
            mask.add_char('{');
            i += 2;
            let closing = scan_js_code(chars, mask, i, true)?;
            mask.add_char('}');
            i = closing + 1;
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

fn scan_js_code(
    chars: &[char],
    mask: &mut Mask,
    start: usize,
    stop_at_brace: bool,
) -> Option<usize> {
    let mut i = start;
    let mut expr_allowed = true;
    let mut last_keyword: Option<String> = None;
    let mut brace_depth = 0usize;
    let mut parens: Vec<bool> = Vec::new();
    while let Some(c) = at(chars, i) {
        if matches!(c, '\n' | ' ' | '\t' | '\r' | '\u{0c}' | '\u{0b}') {
            mask.add_char(c);
            i += 1;
            continue;
        }
        if c == '/' && at(chars, i + 1) == Some('/') {
            mask.mark_commented();
            mask.add_char(' ');
            i += 2;
            while at(chars, i).is_some_and(|ch| ch != '\n') {
                i += 1;
            }
            continue;
        }
        if c == '/' && at(chars, i + 1) == Some('*') {
            mask.mark_commented();
            mask.add_char(' ');
            i += 2;
            let mut closed = false;
            while let Some(ch) = at(chars, i) {
                if ch == '\n' {
                    mask.add_char('\n');
                    i += 1;
                    continue;
                }
                if ch == '*' && at(chars, i + 1) == Some('/') {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            mask.mark_commented();
            continue;
        }
        if c == '/' {
            let can_start_regex =
                expr_allowed || at(chars, i + 1) == Some('[') || at(chars, i + 1) == Some('\\');
            if can_start_regex {
                if let Some(end) = scan_regex(chars, i) {
                    add_range(mask, chars, i, end);
                    i = end;
                    expr_allowed = false;
                    last_keyword = None;
                    continue;
                }
            }
            mask.add_char('/');
            i += 1;
            expr_allowed = true;
            last_keyword = None;
            continue;
        }
        if c == '"' || c == '\'' {
            let start_line = mask.line;
            let end = scan_js_quoted(chars, mask, i, c)?;
            i = end;
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            expr_allowed = false;
            last_keyword = None;
            continue;
        }
        if c == '`' {
            let start_line = mask.line;
            mask.add_char('`');
            i += 1;
            let end = scan_template(chars, mask, i)?;
            i = end;
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            expr_allowed = false;
            last_keyword = None;
            continue;
        }
        if is_js_ident_start(c) {
            let mut j = i + 1;
            while at(chars, j).is_some_and(is_js_ident_part) {
                j += 1;
            }
            let word = chars_to_string(chars, i, j);
            add_range(mask, chars, i, j);
            i = j;
            expr_allowed = JS_EXPR_KEYWORDS.contains(&word.as_str());
            last_keyword = Some(word);
            continue;
        }
        if c.is_ascii_digit()
            || (c == '.' && at(chars, i + 1).is_some_and(|ch| ch.is_ascii_digit()))
        {
            let mut j = i + 1;
            while at(chars, j)
                .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
            {
                j += 1;
            }
            add_range(mask, chars, i, j);
            i = j;
            expr_allowed = false;
            last_keyword = None;
            continue;
        }
        if c == '(' {
            let control = last_keyword
                .as_deref()
                .is_some_and(|w| JS_CONTROL_KEYWORDS.contains(&w));
            parens.push(control);
            mask.add_char('(');
            i += 1;
            expr_allowed = true;
            last_keyword = None;
            continue;
        }
        if c == ')' {
            let control = parens.pop().unwrap_or(false);
            mask.add_char(')');
            i += 1;
            expr_allowed = control;
            last_keyword = None;
            continue;
        }
        if c == '[' {
            mask.add_char('[');
            i += 1;
            expr_allowed = true;
            last_keyword = None;
            continue;
        }
        if c == ']' {
            mask.add_char(']');
            i += 1;
            expr_allowed = false;
            last_keyword = None;
            continue;
        }
        if c == '{' {
            mask.add_char('{');
            i += 1;
            if stop_at_brace {
                brace_depth += 1;
            }
            expr_allowed = true;
            last_keyword = None;
            continue;
        }
        if c == '}' {
            if stop_at_brace && brace_depth == 0 {
                return Some(i);
            }
            mask.add_char('}');
            i += 1;
            if stop_at_brace {
                brace_depth = brace_depth.saturating_sub(1);
            }
            expr_allowed = true;
            last_keyword = None;
            continue;
        }
        mask.add_char(c);
        i += 1;
        expr_allowed = c != '.' && c != '#';
        last_keyword = None;
    }
    if stop_at_brace {
        None
    } else {
        Some(i)
    }
}

fn scan_css(chars: &[char], mask: &mut Mask) -> bool {
    let mut i = 0;
    while let Some(c) = at(chars, i) {
        if c == '\n' {
            mask.add_char('\n');
            i += 1;
            continue;
        }
        if c == '/' && at(chars, i + 1) == Some('*') {
            mask.mark_commented();
            mask.add_char(' ');
            i += 2;
            let mut closed = false;
            while let Some(ch) = at(chars, i) {
                if ch == '\n' {
                    mask.add_char('\n');
                    i += 1;
                    continue;
                }
                if ch == '*' && at(chars, i + 1) == Some('/') {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return false;
            }
            mask.mark_commented();
            continue;
        }
        if c == '"' || c == '\'' {
            let start_line = mask.line;
            let Some(end) = scan_js_quoted(chars, mask, i, c) else {
                return false;
            };
            i = end;
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    true
}

fn find_svelte_closing(chars: &[char], start: usize, name: &str) -> Option<(usize, usize)> {
    let mut j = start;
    while j < chars.len() {
        if at(chars, j) == Some('<')
            && at(chars, j + 1) == Some('/')
            && starts_with_ignore_ascii_case(chars, j + 2, name)
        {
            let mut k = j + 2 + name.chars().count();
            while at(chars, k).is_some_and(char::is_whitespace) {
                k += 1;
            }
            if at(chars, k) == Some('>') {
                return Some((j, k + 1));
            }
        }
        j += 1;
    }
    None
}

fn tag_end(chars: &[char], start: usize) -> Option<usize> {
    let mut j = start + 1;
    let mut quote: Option<char> = None;
    while let Some(ch) = at(chars, j) {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            j += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            j += 1;
            continue;
        }
        if ch == '>' {
            return Some(j);
        }
        j += 1;
    }
    None
}

fn svelte_tag_name(chars: &[char], i: usize) -> Option<&'static str> {
    if at(chars, i) != Some('<') {
        return None;
    }
    for name in ["script", "style"] {
        if starts_with_ignore_ascii_case(chars, i + 1, name) {
            let after = at(chars, i + 1 + name.chars().count());
            if after.is_some_and(|c| c.is_whitespace() || c == '>') {
                return Some(name);
            }
        }
    }
    None
}

fn scan_svelte(chars: &[char], mask: &mut Mask) -> bool {
    let mut i = 0;
    while let Some(c) = at(chars, i) {
        if starts_with_str(chars, i, "<!--") {
            mask.mark_commented();
            let mut j = i + 4;
            let mut closed = false;
            while let Some(ch) = at(chars, j) {
                if starts_with_str(chars, j, "-->") {
                    j += 3;
                    closed = true;
                    break;
                }
                if ch == '\n' {
                    mask.add_char('\n');
                }
                j += 1;
            }
            if !closed {
                return false;
            }
            mask.mark_commented();
            i = j;
            continue;
        }
        if let Some(name) = svelte_tag_name(chars, i) {
            let Some(end) = tag_end(chars, i) else {
                return false;
            };
            add_range(mask, chars, i, end + 1);
            let Some((close_start, close_end)) = find_svelte_closing(chars, end + 1, name) else {
                return false;
            };
            let inner = chars.get(end + 1..close_start).unwrap_or(&[]);
            let ok = if name == "script" {
                scan_js_code(inner, mask, 0, false).is_some()
            } else {
                scan_css(inner, mask)
            };
            if !ok {
                return false;
            }
            add_range(mask, chars, close_start, close_end);
            i = close_end;
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    true
}

fn scan_shell_parameter(chars: &[char], mask: &mut Mask, start: usize) -> Option<usize> {
    mask.add_char('$');
    mask.add_char('{');
    let mut i = start + 2;
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let start_line = mask.line;
    while let Some(c) = at(chars, i) {
        if let Some(q) = quote {
            if q == '"' && c == '\\' {
                mask.add_char(c);
                i += 1;
                if let Some(next) = at(chars, i) {
                    mask.add_char(next);
                    i += 1;
                }
                continue;
            }
            if c == q {
                quote = None;
            }
            mask.add_char(c);
            i += 1;
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            mask.add_char(c);
            i += 1;
            continue;
        }
        if c == '\\' {
            mask.add_char(c);
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                i += 1;
            }
            continue;
        }
        if c == '{' {
            depth += 1;
        }
        if c == '}' {
            depth -= 1;
            mask.add_char(c);
            i += 1;
            if depth == 0 {
                if mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                return Some(i);
            }
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

fn scan_shell_arithmetic(chars: &[char], mask: &mut Mask, start: usize) -> Option<usize> {
    let start_line = mask.line;
    mask.add_char('$');
    mask.add_char('(');
    mask.add_char('(');
    let mut i = start + 3;
    let mut depth = 2usize;
    while let Some(c) = at(chars, i) {
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth -= 1;
            mask.add_char(c);
            i += 1;
            if depth == 0 {
                if mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                return Some(i);
            }
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

fn scan_shell_backtick(chars: &[char], mask: &mut Mask, start: usize) -> Option<usize> {
    let start_line = mask.line;
    mask.add_char('`');
    let mut i = start + 1;
    while let Some(c) = at(chars, i) {
        if c == '\\' {
            mask.add_char(c);
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                i += 1;
            }
            continue;
        }
        if c == '`' {
            mask.add_char(c);
            i += 1;
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            return Some(i);
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

fn scan_shell_double(chars: &[char], mask: &mut Mask, start: usize) -> Option<usize> {
    let start_line = mask.line;
    mask.add_char('"');
    let mut i = start + 1;
    while let Some(c) = at(chars, i) {
        if c == '\\' {
            mask.add_char(c);
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                i += 1;
            }
            continue;
        }
        if c == '"' {
            mask.add_char(c);
            i += 1;
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            return Some(i);
        }
        if c == '$' && at(chars, i + 1) == Some('(') {
            if at(chars, i + 2) == Some('(') {
                i = scan_shell_arithmetic(chars, mask, i)?;
                continue;
            }
            mask.add_char('$');
            mask.add_char('(');
            i += 2;
            let end = scan_shell_code(chars, mask, i, true)?;
            mask.add_char(')');
            i = end + 1;
            continue;
        }
        if c == '$' && at(chars, i + 1) == Some('{') {
            i = scan_shell_parameter(chars, mask, i)?;
            continue;
        }
        if c == '`' {
            i = scan_shell_backtick(chars, mask, i)?;
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    None
}

struct Heredoc {
    delimiter: String,
    strip_tabs: bool,
}

fn scan_shell_code(
    chars: &[char],
    mask: &mut Mask,
    start: usize,
    stop_at_paren: bool,
) -> Option<usize> {
    let mut i = start;
    let mut at_word_start = true;
    let mut pending: VecDeque<Heredoc> = VecDeque::new();
    while let Some(c) = at(chars, i) {
        if stop_at_paren && c == ')' {
            return Some(i);
        }
        if c == '\n' {
            mask.add_char('\n');
            i += 1;
            at_word_start = true;
            while !pending.is_empty() {
                let Some(heredoc) = pending.front() else {
                    break;
                };
                let delimiter = heredoc.delimiter.clone();
                let strip_tabs = heredoc.strip_tabs;
                let mut closed = false;
                while i < chars.len() {
                    let mut end = i;
                    while at(chars, end).is_some_and(|ch| ch != '\n') {
                        end += 1;
                    }
                    let raw = chars_to_string(chars, i, end);
                    for ch in raw.chars() {
                        mask.add_char(ch);
                    }
                    mask.mark_protected(mask.line, mask.line);
                    if end < chars.len() {
                        mask.add_char('\n');
                        i = end + 1;
                    } else {
                        i = chars.len();
                    }
                    let compared = if strip_tabs {
                        raw.trim_start_matches('\t')
                    } else {
                        raw.as_str()
                    };
                    if compared == delimiter {
                        closed = true;
                        break;
                    }
                    if end >= chars.len() {
                        break;
                    }
                }
                if !closed {
                    return None;
                }
                let _ = pending.pop_front();
            }
            continue;
        }
        if c == '\'' {
            let start_line = mask.line;
            mask.add_char('\'');
            i += 1;
            let mut closed = false;
            while let Some(ch) = at(chars, i) {
                mask.add_char(ch);
                i += 1;
                if ch == '\'' {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return None;
            }
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            at_word_start = false;
            continue;
        }
        if c == '"' {
            i = scan_shell_double(chars, mask, i)?;
            at_word_start = false;
            continue;
        }
        if c == '`' {
            i = scan_shell_backtick(chars, mask, i)?;
            at_word_start = false;
            continue;
        }
        if c == '\\' {
            let start_line = mask.line;
            mask.add_char('\\');
            i += 1;
            if let Some(next) = at(chars, i) {
                mask.add_char(next);
                if next == '\n' && mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                i += 1;
            }
            at_word_start = false;
            continue;
        }
        if c == '$' && at(chars, i + 1) == Some('(') {
            if at(chars, i + 2) == Some('(') {
                i = scan_shell_arithmetic(chars, mask, i)?;
            } else {
                mask.add_char('$');
                mask.add_char('(');
                i += 2;
                let end = scan_shell_code(chars, mask, i, true)?;
                mask.add_char(')');
                i = end + 1;
            }
            at_word_start = false;
            continue;
        }
        if c == '$' && at(chars, i + 1) == Some('{') {
            i = scan_shell_parameter(chars, mask, i)?;
            at_word_start = false;
            continue;
        }
        if c == '#' {
            if at_word_start {
                mask.mark_commented();
                mask.add_char(' ');
                i += 1;
                while at(chars, i).is_some_and(|ch| ch != '\n') {
                    i += 1;
                }
                continue;
            }
            mask.add_char('#');
            i += 1;
            at_word_start = false;
            continue;
        }
        if starts_with_str(chars, i, "<<<") {
            mask.add_char('<');
            mask.add_char('<');
            mask.add_char('<');
            i += 3;
            at_word_start = true;
            continue;
        }
        if c == '<' && at(chars, i + 1) == Some('<') {
            mask.add_char('<');
            mask.add_char('<');
            i += 2;
            let mut strip_tabs = false;
            if at(chars, i) == Some('-') {
                strip_tabs = true;
                mask.add_char('-');
                i += 1;
            }
            while at(chars, i).is_some_and(|ch| ch == ' ' || ch == '\t') {
                if let Some(ch) = at(chars, i) {
                    mask.add_char(ch);
                }
                i += 1;
            }
            let mut delimiter = String::new();
            let mut copied = String::new();
            while let Some(ch) = at(chars, i) {
                if "\n \t;|&()<>".contains(ch) {
                    break;
                }
                if ch == '\'' || ch == '"' {
                    let q = ch;
                    copied.push(ch);
                    i += 1;
                    while let Some(inner) = at(chars, i) {
                        if inner == q {
                            break;
                        }
                        if q == '"' && inner == '\\' && i + 1 < chars.len() {
                            copied.push(inner);
                            i += 1;
                        }
                        if let Some(c2) = at(chars, i) {
                            delimiter.push(c2);
                            copied.push(c2);
                        }
                        i += 1;
                    }
                    if let Some(close) = at(chars, i) {
                        copied.push(close);
                        i += 1;
                    }
                    continue;
                }
                if ch == '\\' && i + 1 < chars.len() {
                    copied.push(ch);
                    i += 1;
                    if let Some(c2) = at(chars, i) {
                        delimiter.push(c2);
                        copied.push(c2);
                        i += 1;
                    }
                    continue;
                }
                delimiter.push(ch);
                copied.push(ch);
                i += 1;
            }
            mask.add_str(&copied);
            if delimiter.is_empty() {
                return None;
            }
            pending.push_back(Heredoc {
                delimiter,
                strip_tabs,
            });
            at_word_start = false;
            continue;
        }
        if c == ' ' || c == '\t' {
            mask.add_char(c);
            i += 1;
            at_word_start = true;
            continue;
        }
        if ";|&()<>".contains(c) {
            mask.add_char(c);
            i += 1;
            at_word_start = true;
            continue;
        }
        mask.add_char(c);
        i += 1;
        at_word_start = false;
    }
    if stop_at_paren {
        None
    } else {
        Some(i)
    }
}

fn scan_shell(chars: &[char], mask: &mut Mask) -> bool {
    let mut start = 0;
    if starts_with_str(chars, 0, "#!") {
        while at(chars, start).is_some_and(|c| c != '\n') {
            if let Some(c) = at(chars, start) {
                mask.add_char(c);
            }
            start += 1;
        }
    }
    scan_shell_code(chars, mask, start, false) == Some(chars.len())
}

fn scan_toml(chars: &[char], mask: &mut Mask) -> bool {
    let mut i = 0;
    while let Some(c) = at(chars, i) {
        if c == '\n' {
            mask.add_char('\n');
            i += 1;
            continue;
        }
        if c == '#' {
            mask.mark_commented();
            mask.add_char(' ');
            i += 1;
            while at(chars, i).is_some_and(|ch| ch != '\n') {
                i += 1;
            }
            continue;
        }
        let mut triple = false;
        for delim in ["\"\"\"", "'''"] {
            if starts_with_str(chars, i, delim) {
                triple = true;
                let start_line = mask.line;
                add_range(mask, chars, i, i + 3);
                i += 3;
                let mut closed = false;
                while let Some(ch) = at(chars, i) {
                    if delim == "\"\"\"" && ch == '\\' {
                        mask.add_char(ch);
                        i += 1;
                        if let Some(next) = at(chars, i) {
                            mask.add_char(next);
                            i += 1;
                        }
                        continue;
                    }
                    if starts_with_str(chars, i, delim) {
                        add_range(mask, chars, i, i + 3);
                        i += 3;
                        closed = true;
                        break;
                    }
                    mask.add_char(ch);
                    i += 1;
                }
                if !closed {
                    return false;
                }
                if mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                break;
            }
        }
        if triple {
            continue;
        }
        if c == '"' || c == '\'' {
            let quote = c;
            let start_line = mask.line;
            mask.add_char(c);
            i += 1;
            let mut closed = false;
            while let Some(ch) = at(chars, i) {
                if quote == '"' && ch == '\\' {
                    mask.add_char(ch);
                    i += 1;
                    if let Some(next) = at(chars, i) {
                        mask.add_char(next);
                        i += 1;
                    }
                    continue;
                }
                if ch == quote {
                    mask.add_char(ch);
                    i += 1;
                    closed = true;
                    break;
                }
                if ch == '\n' {
                    return false;
                }
                mask.add_char(ch);
                i += 1;
            }
            if !closed {
                return false;
            }
            if mask.line > start_line {
                mask.mark_protected(start_line, mask.line);
            }
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    true
}

fn scan_yaml(text: &str, mask: &mut Mask) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut block_indent: Option<usize> = None;
    let mut in_single = false;
    let mut in_double = false;
    for (index, line) in lines.iter().enumerate() {
        let is_last = index + 1 == lines.len();
        if let Some(indent_limit) = block_indent {
            if line.trim().is_empty() {
                mask.mark_protected(mask.line, mask.line);
                mask.add_str(line);
                if !is_last {
                    mask.add_char('\n');
                }
                continue;
            }
            let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            if indent > indent_limit {
                mask.mark_protected(mask.line, mask.line);
                mask.add_str(line);
                if !is_last {
                    mask.add_char('\n');
                }
                continue;
            }
            block_indent = None;
        }
        let mut out = String::new();
        let quote_at_start = in_single || in_double;
        let mut i = 0usize;
        let chars: Vec<char> = line.chars().collect();
        let mut commented = false;
        let mut previous: Option<char> = None;
        while let Some(c) = at(&chars, i) {
            if in_single {
                if c == '\'' {
                    if at(&chars, i + 1) == Some('\'') {
                        out.push_str("''");
                        i += 2;
                        previous = Some('\'');
                        continue;
                    }
                    in_single = false;
                }
                out.push(c);
                i += 1;
                previous = Some(c);
                continue;
            }
            if in_double {
                if c == '\\' {
                    out.push(c);
                    i += 1;
                    if let Some(next) = at(&chars, i) {
                        out.push(next);
                        previous = Some(next);
                        i += 1;
                    }
                    continue;
                }
                if c == '"' {
                    in_double = false;
                }
                out.push(c);
                i += 1;
                previous = Some(c);
                continue;
            }
            if c == '\'' {
                in_single = true;
                out.push(c);
                i += 1;
                previous = Some(c);
                continue;
            }
            if c == '"' {
                in_double = true;
                out.push(c);
                i += 1;
                previous = Some(c);
                continue;
            }
            if c == '#' && (i == 0 || previous == Some(' ') || previous == Some('\t')) {
                commented = true;
                out.push(' ');
                break;
            }
            out.push(c);
            i += 1;
            previous = Some(c);
        }
        mask.add_str(&out);
        if commented {
            mask.mark_commented();
        }
        let quoted = quote_at_start || in_single || in_double;
        if quoted {
            mask.mark_protected(mask.line, mask.line);
        }
        if !in_single && !in_double {
            let code = out.trim_end_matches([' ', '\t']);
            if is_block_scalar_header(code) {
                block_indent = Some(code.chars().take_while(|c| *c == ' ' || *c == '\t').count());
            }
        }
        if !is_last {
            mask.add_char('\n');
        }
    }
    !(in_single || in_double)
}

fn is_block_scalar_header(code: &str) -> bool {
    let mut rest = code.trim_end();
    loop {
        let Some(last) = rest.chars().last() else {
            return false;
        };
        if last == '-' || last == '+' || last.is_ascii_digit() {
            rest = rest
                .trim_end_matches(|c: char| c == '-' || c == '+' || c.is_ascii_digit())
                .trim_end();
            continue;
        }
        break;
    }
    let before = if let Some(inner) = rest.strip_suffix('|') {
        inner
    } else if let Some(inner) = rest.strip_suffix('>') {
        inner
    } else {
        return false;
    };
    let before = before.trim_end();
    before.is_empty() || before.ends_with(':') || before.ends_with('-')
}

fn scan_unit(text: &str, mask: &mut Mask) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            mask.mark_commented();
            mask.add_char(' ');
        } else {
            mask.add_str(line);
        }
        if index + 1 < lines.len() {
            mask.add_char('\n');
        }
    }
    true
}

fn scan_caddy(chars: &[char], mask: &mut Mask) -> bool {
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut start_line = 0usize;
    while let Some(c) = at(chars, i) {
        if c == '\n' {
            mask.add_char('\n');
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if q == '"' && c == '\\' {
                mask.add_char(c);
                i += 1;
                if let Some(next) = at(chars, i) {
                    mask.add_char(next);
                    i += 1;
                }
                continue;
            }
            if c == q {
                quote = None;
                mask.add_char(c);
                i += 1;
                if mask.line > start_line {
                    mask.mark_protected(start_line, mask.line);
                }
                continue;
            }
            mask.add_char(c);
            i += 1;
            continue;
        }
        if c == '"' || c == '`' {
            quote = Some(c);
            start_line = mask.line;
            mask.add_char(c);
            i += 1;
            continue;
        }
        if c == '#' && (i == 0 || matches!(prev(chars, i), Some(' ' | '\t' | '\n'))) {
            mask.mark_commented();
            mask.add_char(' ');
            i += 1;
            while at(chars, i).is_some_and(|ch| ch != '\n') {
                i += 1;
            }
            continue;
        }
        mask.add_char(c);
        i += 1;
    }
    if quote.is_some() && mask.line > start_line {
        mask.mark_protected(start_line, mask.line);
    }
    quote.is_none()
}

fn scan_gitignore(text: &str, mask: &mut Mask) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with('#') {
            mask.mark_commented();
            mask.add_char(' ');
        } else {
            mask.add_str(line);
        }
        if index + 1 < lines.len() {
            mask.add_char('\n');
        }
    }
    true
}

#[derive(Clone, Copy)]
enum Family {
    Rust,
    Js,
    Svelte,
    Css,
    Shell,
    Toml,
    Yaml,
    Unit,
    Caddy,
    Gitignore,
}

fn family_of(path: &str) -> Option<Family> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == "Caddyfile" || name.starts_with("Caddyfile-") {
        return Some(Family::Caddy);
    }
    if name == ".gitignore" {
        return Some(Family::Gitignore);
    }
    let ext = name.rfind('.')?;
    let suffix = name.get(ext..)?.to_ascii_lowercase();
    match suffix.as_str() {
        ".rs" => Some(Family::Rust),
        ".ts" | ".tsx" | ".js" | ".mjs" | ".cjs" | ".jsonc" => Some(Family::Js),
        ".svelte" => Some(Family::Svelte),
        ".css" => Some(Family::Css),
        ".sh" => Some(Family::Shell),
        ".toml" => Some(Family::Toml),
        ".yml" | ".yaml" => Some(Family::Yaml),
        ".service" | ".timer" | ".path" | ".socket" | ".target" | ".mount" | ".conf" => {
            Some(Family::Unit)
        }
        _ => None,
    }
}

pub fn is_comment_only_file(path: &str, before: &str, after: &str) -> bool {
    if before.contains('\r') || after.contains('\r') {
        return false;
    }
    let Some(family) = family_of(path) else {
        return false;
    };
    let old_chars: Vec<char> = before.chars().collect();
    let new_chars: Vec<char> = after.chars().collect();
    let mut old_mask = Mask::default();
    let mut new_mask = Mask::default();
    let ok = match family {
        Family::Rust => {
            scan_rust(&old_chars, &mut old_mask) && scan_rust(&new_chars, &mut new_mask)
        }
        Family::Js => {
            scan_js_code(&old_chars, &mut old_mask, 0, false).is_some()
                && scan_js_code(&new_chars, &mut new_mask, 0, false).is_some()
        }
        Family::Svelte => {
            scan_svelte(&old_chars, &mut old_mask) && scan_svelte(&new_chars, &mut new_mask)
        }
        Family::Css => scan_css(&old_chars, &mut old_mask) && scan_css(&new_chars, &mut new_mask),
        Family::Shell => {
            scan_shell(&old_chars, &mut old_mask) && scan_shell(&new_chars, &mut new_mask)
        }
        Family::Toml => {
            scan_toml(&old_chars, &mut old_mask) && scan_toml(&new_chars, &mut new_mask)
        }
        Family::Yaml => scan_yaml(before, &mut old_mask) && scan_yaml(after, &mut new_mask),
        Family::Unit => scan_unit(before, &mut old_mask) && scan_unit(after, &mut new_mask),
        Family::Caddy => {
            scan_caddy(&old_chars, &mut old_mask) && scan_caddy(&new_chars, &mut new_mask)
        }
        Family::Gitignore => {
            scan_gitignore(before, &mut old_mask) && scan_gitignore(after, &mut new_mask)
        }
    };
    ok && old_mask.normalized(before) == new_mask.normalized(after)
}

pub struct Classification {
    pub comment_only: bool,
    pub reasons: Vec<String>,
}

impl Classification {
    fn no(reason: impl Into<String>) -> Self {
        Self {
            comment_only: false,
            reasons: vec![reason.into()],
        }
    }
}

fn git(repo: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn git_text(repo: &Path, args: &[&str]) -> Option<String> {
    String::from_utf8(git(repo, args)?).ok()
}

fn has_commit(repo: &Path, rev: &str) -> bool {
    git(repo, &["cat-file", "-e", &format!("{rev}^{{commit}}")]).is_some()
}

fn rev_parse(repo: &Path, rev: &str) -> Option<String> {
    git_text(
        repo,
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
    )
    .map(|s| s.trim().to_string())
}

fn fetch_commit(repo: &Path, sha: &str) {
    let _ = git(repo, &["fetch", "--no-tags", "--depth=1", "origin", sha]);
}

fn ensure_commits(
    repo: &Path,
    base: &str,
    head: &str,
    pr_number: Option<&str>,
    base_ref: Option<&str>,
) -> bool {
    if has_commit(repo, base) && has_commit(repo, head) {
        return true;
    }
    let _ = git(
        repo,
        &["fetch", "--no-tags", "--depth=1", "origin", base, head],
    );
    if !has_commit(repo, base) {
        fetch_commit(repo, base);
    }
    if !has_commit(repo, head) {
        fetch_commit(repo, head);
    }
    if has_commit(repo, base) && has_commit(repo, head) {
        return true;
    }
    if let (Some(pr), Some(base_ref)) = (pr_number, base_ref) {
        if !has_commit(repo, head) {
            let _ = git(
                repo,
                &[
                    "fetch",
                    "--no-tags",
                    "--depth=1",
                    "origin",
                    &format!("refs/pull/{pr}/head"),
                ],
            );
        }
        if rev_parse(repo, "FETCH_HEAD").as_deref() != Some(head) {
            return false;
        }
        if !has_commit(repo, base) {
            let _ = git(
                repo,
                &[
                    "fetch",
                    "--no-tags",
                    "--depth=1",
                    "origin",
                    &format!("refs/heads/{base_ref}"),
                ],
            );
        }
        if rev_parse(repo, "FETCH_HEAD").as_deref() != Some(base) {
            return false;
        }
    }
    has_commit(repo, base) && has_commit(repo, head)
}

fn decode_blob(repo: &Path, sha: &str) -> Option<String> {
    let bytes = git(repo, &["cat-file", "blob", sha])?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub fn classify_diff(repo: &Path, base: &str, head: &str) -> Classification {
    if base == head {
        return Classification::no("base and head are the same commit");
    }
    let Some(diff) = git_text(
        repo,
        &["diff", "--raw", "--no-renames", "--no-abbrev", base, head],
    ) else {
        return Classification::no("git diff failed");
    };
    let lines: Vec<&str> = diff.lines().filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return Classification::no("no changes");
    }
    let mut checked = 0usize;
    for line in lines {
        let Some(rest) = line.strip_prefix(':') else {
            return Classification::no(format!("unparseable diff line: {line}"));
        };
        let Some((meta, path)) = rest.split_once('\t') else {
            return Classification::no(format!("unparseable diff line: {line}"));
        };
        let mut fields = meta.split(' ');
        let old_mode = fields.next();
        let new_mode = fields.next();
        let old_sha = fields.next();
        let new_sha = fields.next();
        let status = fields.next();
        let (Some(old_mode), Some(new_mode), Some(old_sha), Some(new_sha), Some(status)) =
            (old_mode, new_mode, old_sha, new_sha, status)
        else {
            return Classification::no(format!("unparseable diff line: {line}"));
        };
        if fields.next().is_some() {
            return Classification::no(format!("unparseable diff line: {line}"));
        }
        if status != "M" {
            return Classification::no(format!("{path}: status {status}"));
        }
        if old_mode != new_mode || (old_mode != "100644" && old_mode != "100755") {
            return Classification::no(format!("{path}: file mode {old_mode} -> {new_mode}"));
        }
        if old_sha == new_sha {
            continue;
        }
        let (Some(before), Some(after)) = (decode_blob(repo, old_sha), decode_blob(repo, new_sha))
        else {
            return Classification::no(format!("{path}: binary, non-UTF-8, or unreadable blob"));
        };
        checked += 1;
        if !is_comment_only_file(path, &before, &after) {
            return Classification::no(format!("{path}: non-comment or unsupported change"));
        }
    }
    if checked == 0 {
        return Classification::no("no changed content");
    }
    Classification {
        comment_only: true,
        reasons: Vec::new(),
    }
}

pub fn classify_git(
    repo: &Path,
    base: &str,
    head: &str,
    pr_number: Option<&str>,
    base_ref: Option<&str>,
) -> Classification {
    if !ensure_commits(repo, base, head, pr_number, base_ref) {
        return Classification::no("base or head commit unavailable");
    }
    classify_diff(repo, base, head)
}

pub fn run_cli() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(base), Some(head)) = (args.first(), args.get(1)) else {
        println!("false");
        return;
    };
    let Ok(repo) = std::env::current_dir() else {
        println!("false");
        return;
    };
    let pr_number = std::env::var("PR_NUMBER").ok();
    let base_ref = std::env::var("BASE_REF").ok();
    let result = classify_git(&repo, base, head, pr_number.as_deref(), base_ref.as_deref());
    if !result.comment_only {
        let preview: Vec<&str> = result.reasons.iter().take(3).map(String::as_str).collect();
        eprintln!("comment-only: no ({})", preview.join("; "));
    }
    println!("{}", if result.comment_only { "true" } else { "false" });
}
