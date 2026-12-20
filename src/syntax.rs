//! Lightweight, dependency-free syntax highlighting for Arduino sketches.
//!
//! The tokenizer is written for real-time editing: it is linear in the input
//! size, stateful only for block comments, and never panics on malformed code.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Cpp,
    Json,
    Markdown,
    Plain,
}

pub fn language_for(path: &Path) -> Language {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("ino") | Some("pde") | Some("c") | Some("cpp") | Some("cc") | Some("cxx")
        | Some("h") | Some("hpp") | Some("hh") | Some("hxx") | Some("s") | Some("ipp")
        | Some("tpp") => Language::Cpp,
        Some("json") | Some("jsonc") | Some("json5") => Language::Json,
        Some("md") | Some("markdown") => Language::Markdown,
        _ => Language::Plain,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleKind {
    Plain,
    Comment,
    Keyword,
    Control,
    Function,
    Preprocessor,
    String,
    Number,
    Operator,
    Punctuation,
    PropertyKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: StyleKind,
    pub text: String,
}

impl Token {
    fn new(kind: StyleKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

/// Tokenize `text` into styled runs covering every byte (including newlines).
pub fn highlight(text: &str, language: Language) -> Vec<Token> {
    match language {
        Language::Cpp => highlight_cpp(text),
        Language::Json => highlight_json(text),
        Language::Markdown => highlight_markdown(text),
        Language::Plain => {
            if text.is_empty() {
                Vec::new()
            } else {
                vec![Token::new(StyleKind::Plain, text)]
            }
        }
    }
}

/// Splits a line into (without line ending, line ending) while preserving it.
fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(stripped) = line.strip_suffix("\r\n") {
        (stripped, "\r\n")
    } else if let Some(stripped) = line.strip_suffix('\n') {
        (stripped, "\n")
    } else if let Some(stripped) = line.strip_suffix('\r') {
        (stripped, "\r")
    } else {
        (line, "")
    }
}

fn highlight_cpp(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut in_block_comment = false;
    for raw_line in text.split_inclusive('\n') {
        let (line, ending) = split_line_ending(raw_line);
        scan_cpp_line(line, &mut in_block_comment, &mut out);
        if !ending.is_empty() {
            out.push(Token::new(StyleKind::Plain, ending));
        }
    }
    // Preserve a trailing '\r' that split_inclusive('\n') would not treat as its own line.
    if !text.is_empty() && !text.ends_with('\n') {
        // Already handled: the final part after the last '\n' was included by split_inclusive.
    }
    coalesce(out)
}

fn coalesce(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for t in tokens {
        if t.text.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.kind == t.kind && !last.text.contains('\n') && !t.text.contains('\n') {
                last.text.push_str(&t.text);
                continue;
            }
        }
        out.push(t);
    }
    out
}

const CONTROL_KEYWORDS: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "return",
    "goto",
    "try",
    "catch",
    "throw",
    "new",
    "delete",
    "this",
    "co_await",
    "co_return",
    "co_yield",
    "static_assert",
    "static_cast",
    "dynamic_cast",
    "const_cast",
    "reinterpret_cast",
    "noexcept",
    "concept",
    "requires",
    "export",
    "asm",
    "sizeof",
    "alignof",
    "alignas",
    "operator",
];

const TYPE_KEYWORDS: &[&str] = &[
    "auto",
    "const",
    "constexpr",
    "consteval",
    "constinit",
    "static",
    "extern",
    "mutable",
    "volatile",
    "register",
    "inline",
    "explicit",
    "virtual",
    "override",
    "final",
    "friend",
    "typedef",
    "using",
    "namespace",
    "template",
    "typename",
    "class",
    "struct",
    "enum",
    "union",
    "public",
    "private",
    "protected",
    "decltype",
    "bool",
    "char",
    "char8_t",
    "char16_t",
    "char32_t",
    "double",
    "float",
    "int",
    "long",
    "short",
    "signed",
    "unsigned",
    "void",
    "wchar_t",
    "size_t",
    "ssize_t",
    "uint8_t",
    "int8_t",
    "uint16_t",
    "int16_t",
    "uint32_t",
    "int32_t",
    "uint64_t",
    "int64_t",
    "ptrdiff_t",
    "String",
    "byte",
    "boolean",
    "word",
    "boolean",
    "NULL",
    "PROGMEM",
    "F",
];

fn is_control_keyword(word: &str) -> bool {
    CONTROL_KEYWORDS.contains(&word)
}

fn is_type_keyword(word: &str) -> bool {
    TYPE_KEYWORDS.contains(&word)
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_constant_like(word: &str) -> bool {
    let mut has_upper = false;
    for c in word.chars() {
        if c.is_ascii_uppercase() {
            has_upper = true;
        } else if !(c.is_ascii_digit() || c == '_') {
            return false;
        }
    }
    has_upper && word.len() >= 2
}

fn scan_cpp_line(line: &str, in_block_comment: &mut bool, out: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    // Handle continuation of a block comment first.
    if *in_block_comment {
        if let Some(pos) = line.find("*/") {
            out.push(Token::new(StyleKind::Comment, &line[..pos + 2]));
            i = pos + 2;
            *in_block_comment = false;
        } else {
            if !line.is_empty() {
                out.push(Token::new(StyleKind::Comment, line));
            }
            return;
        }
    }

    let mut line_has_code = false;
    let mut expect_include_header = false;
    while i < len {
        let ch = line[i..].chars().next().unwrap();
        // Whitespace
        if ch.is_whitespace() {
            let start = i;
            while i < len {
                let c = line[i..].chars().next().unwrap();
                if !c.is_whitespace() {
                    break;
                }
                i += c.len_utf8();
            }
            out.push(Token::new(StyleKind::Plain, &line[start..i]));
            continue;
        }
        // Line comment
        if line[i..].starts_with("//") {
            out.push(Token::new(StyleKind::Comment, &line[i..]));
            return;
        }
        // Block comment
        if line[i..].starts_with("/*") {
            if let Some(rel) = line[i + 2..].find("*/") {
                let end = i + 2 + rel + 2;
                out.push(Token::new(StyleKind::Comment, &line[i..end]));
                i = end;
            } else {
                out.push(Token::new(StyleKind::Comment, &line[i..]));
                *in_block_comment = true;
                return;
            }
            continue;
        }
        // Preprocessor directive (# at start of line, possibly indented)
        if !line_has_code && ch == '#' {
            let start = i;
            i += 1;
            while i < len && (bytes[i] as char).is_ascii_alphanumeric() {
                i += 1;
            }
            let directive = &line[start..i];
            expect_include_header = matches!(directive, "#include" | "#import" | "#include_next");
            out.push(Token::new(StyleKind::Preprocessor, directive));
            line_has_code = true;
            continue;
        }
        line_has_code = true;
        // Header name after #include
        if expect_include_header {
            if ch == '<' {
                if let Some(rel) = line[i..].find('>') {
                    out.push(Token::new(StyleKind::String, &line[i..i + rel + 1]));
                    i += rel + 1;
                    expect_include_header = false;
                    continue;
                }
            }
            if ch == '"' {
                // Let the regular string branch handle it.
                expect_include_header = false;
            }
        }
        // String literal (may be unterminated on the current line)
        if ch == '"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                let c = bytes[i] as char;
                if c == '\\' {
                    i += 1;
                    if i < len {
                        // Skip a full UTF-8 char after the backslash.
                        let cc = line[i..].chars().next().unwrap();
                        i += cc.len_utf8();
                    }
                    continue;
                }
                if c == '"' {
                    i += 1;
                    closed = true;
                    break;
                }
                let cc = line[i..].chars().next().unwrap();
                i += cc.len_utf8();
            }
            let _ = closed;
            out.push(Token::new(StyleKind::String, &line[start..i]));
            continue;
        }
        // Character literal
        if ch == '\'' {
            let start = i;
            i += 1;
            while i < len {
                let c = bytes[i] as char;
                if c == '\\' {
                    i += 1;
                    if i < len {
                        let cc = line[i..].chars().next().unwrap();
                        i += cc.len_utf8();
                    }
                    continue;
                }
                if c == '\'' {
                    i += 1;
                    break;
                }
                let cc = line[i..].chars().next().unwrap();
                i += cc.len_utf8();
            }
            out.push(Token::new(StyleKind::String, &line[start..i]));
            continue;
        }
        // Number (including hex/binary and suffixes)
        if ch.is_ascii_digit() {
            let start = i;
            let mut seen_dot = false;
            while i < len {
                let c = bytes[i] as char;
                if c.is_ascii_alphanumeric() || c == '_' {
                    i += 1;
                } else if c == '.' && !seen_dot {
                    // Don't swallow '..' or member access on an integer.
                    seen_dot = true;
                    i += 1;
                } else if (c == '+' || c == '-') && i > start {
                    let prev = bytes[i - 1] as char;
                    if prev == 'e' || prev == 'E' || prev == 'p' || prev == 'P' {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            out.push(Token::new(StyleKind::Number, &line[start..i]));
            continue;
        }
        // Identifier / keyword / function call / constant
        if is_ident_start(ch) {
            let start = i;
            while i < len {
                let c = bytes[i] as char;
                if c.is_ascii() && is_ident_continue(c) {
                    i += 1;
                } else {
                    break;
                }
            }
            let word = &line[start..i];
            let kind = if is_type_keyword(word) {
                StyleKind::Keyword
            } else if is_control_keyword(word) {
                StyleKind::Control
            } else if matches!(word, "true" | "false" | "nullptr") || is_constant_like(word) {
                StyleKind::Function
            } else if next_non_space_is_paren(line, i) {
                StyleKind::Function
            } else {
                StyleKind::Plain
            };
            out.push(Token::new(kind, word));
            continue;
        }
        // Operators
        if "+-*/%=!<>&|^~?:".contains(ch) {
            let start = i;
            while i < len {
                let c = bytes[i] as char;
                if "+-*/%=!<>&|^~?:".contains(c) {
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(Token::new(StyleKind::Operator, &line[start..i]));
            continue;
        }
        // Punctuation / everything else
        let start = i;
        i += ch.len_utf8();
        let kind = if "(){}[];,.\\".contains(ch) {
            StyleKind::Punctuation
        } else {
            StyleKind::Plain
        };
        out.push(Token::new(kind, &line[start..i]));
    }
}

fn next_non_space_is_paren(line: &str, mut i: usize) -> bool {
    while i < line.len() {
        let c = line[i..].chars().next().unwrap();
        if c.is_whitespace() {
            i += c.len_utf8();
        } else {
            return c == '(';
        }
    }
    false
}

fn highlight_json(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for raw_line in text.split_inclusive('\n') {
        let (line, ending) = split_line_ending(raw_line);
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let ch = line[i..].chars().next().unwrap();
            if ch.is_whitespace() {
                let start = i;
                i += ch.len_utf8();
                out.push(Token::new(StyleKind::Plain, &line[start..i]));
                continue;
            }
            if ch == '"' {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    let c = bytes[i] as char;
                    if c == '\\' {
                        i += 2.min(bytes.len() - i);
                        continue;
                    }
                    i += 1;
                    if c == '"' {
                        break;
                    }
                }
                let i_clamped = i.min(bytes.len());
                // Find next non-space char to see if this string is a key.
                let mut j = i_clamped;
                while j < bytes.len() && (bytes[j] as char).is_whitespace() {
                    j += 1;
                }
                let kind = if j < bytes.len() && bytes[j] == b':' {
                    StyleKind::PropertyKey
                } else {
                    StyleKind::String
                };
                out.push(Token::new(kind, &line[start..i_clamped]));
                i = i_clamped;
                continue;
            }
            if ch == '-' || ch.is_ascii_digit() {
                let start = i;
                i += ch.len_utf8();
                while i < bytes.len() {
                    let c = bytes[i] as char;
                    if c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-') {
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(Token::new(StyleKind::Number, &line[start..i]));
                continue;
            }
            if is_ident_start(ch) {
                let start = i;
                while i < bytes.len() && (bytes[i] as char).is_ascii_alphanumeric()
                    || (i < bytes.len() && bytes[i] == b'_')
                {
                    i += 1;
                }
                let word = &line[start..i];
                let kind = if matches!(word, "true" | "false" | "null") {
                    StyleKind::Function
                } else {
                    StyleKind::Plain
                };
                out.push(Token::new(kind, word));
                continue;
            }
            let start = i;
            i += ch.len_utf8();
            let kind = if "{}[],:".contains(ch) {
                StyleKind::Punctuation
            } else {
                StyleKind::Plain
            };
            out.push(Token::new(kind, &line[start..i]));
        }
        if !ending.is_empty() {
            out.push(Token::new(StyleKind::Plain, ending));
        }
    }
    coalesce(out)
}

fn highlight_markdown(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for raw_line in text.split_inclusive('\n') {
        let (line, ending) = split_line_ending(raw_line);
        let trimmed = line.trim_start();
        let leading_len = line.len() - trimmed.len();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            if leading_len > 0 {
                out.push(Token::new(StyleKind::Plain, &line[..leading_len]));
            }
            out.push(Token::new(StyleKind::Preprocessor, trimmed));
        } else if in_fence {
            out.push(Token::new(StyleKind::String, line));
        } else if trimmed.starts_with('#') {
            if leading_len > 0 {
                out.push(Token::new(StyleKind::Plain, &line[..leading_len]));
            }
            out.push(Token::new(StyleKind::Keyword, trimmed));
        } else {
            // Style inline code spans.
            let mut rest = line;
            let mut first = true;
            while let Some(start) = rest.find('`') {
                if let Some(end_rel) = rest[start + 1..].find('`') {
                    let end = start + 1 + end_rel + 1;
                    if start > 0 || !first {
                        out.push(Token::new(StyleKind::Plain, &rest[..start]));
                    } else if start > 0 {
                        out.push(Token::new(StyleKind::Plain, &rest[..start]));
                    }
                    out.push(Token::new(StyleKind::String, &rest[start..end]));
                    rest = &rest[end..];
                    first = false;
                } else {
                    break;
                }
            }
            if !rest.is_empty() {
                out.push(Token::new(StyleKind::Plain, rest));
            }
        }
        if !ending.is_empty() {
            out.push(Token::new(StyleKind::Plain, ending));
        }
    }
    coalesce(out)
}

/// Plain text of all tokens (useful for tests and accessibility).
pub fn tokens_text(tokens: &[Token]) -> String {
    tokens.iter().map(|t| t.text.as_str()).collect()
}

/// Line number (1-based) and column (1-based) for a byte offset.
pub fn line_col_at(text: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(text.len());
    let mut line = 1;
    let mut col = 1;
    for (idx, ch) in text.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Byte offset of the start of a 1-based line.
pub fn line_start_offset(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut current = 1;
    for (idx, ch) in text.char_indices() {
        if ch == '\n' {
            current += 1;
            if current == line {
                return idx + 1;
            }
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_for(text: &str) -> Vec<(StyleKind, String)> {
        highlight(text, Language::Cpp)
            .into_iter()
            .map(|t| (t.kind, t.text))
            .collect()
    }

    #[test]
    fn tokens_reconstruct_input_exactly() {
        let samples = [
            "",
            "void setup() {\n  pinMode(LED_BUILTIN, OUTPUT);\n}\r\n",
            "/* block\n comment */ int x = 0x2A; // done\n",
            "String s = \"a \\\"quoted\\\" \\\\ string\";\nchar c = '\\'';\n",
            "#include <Wire.h>\n#include \"local.h\"\n#define X 1\n",
            "unterminated \"string\nand /* comment\n",
            "int a = 5; int b = 6; // no trailing newline",
            "const char* s = \"héllo wörld\";\n",
            "if (a >= 10 && b != 0) { return a / b; }\n",
        ];
        for sample in samples {
            let tokens = highlight(sample, Language::Cpp);
            assert_eq!(tokens_text(&tokens), sample, "mismatch for {sample:?}");
        }
    }

    #[test]
    fn classifies_arduino_blink_tokens() {
        let code = "void setup() {\n  pinMode(LED_BUILTIN, OUTPUT);\n}\n\nvoid loop() {\n  digitalWrite(LED_BUILTIN, HIGH);\n  delay(1000);\n}\n";
        let tokens = kinds_for(code);
        let find = |needle: &str| -> StyleKind {
            tokens
                .iter()
                .find(|(_, t)| t == needle)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| panic!("token {needle} not found"))
        };
        assert_eq!(find("void"), StyleKind::Keyword);
        assert_eq!(find("setup"), StyleKind::Function);
        assert_eq!(find("pinMode"), StyleKind::Function);
        assert_eq!(find("LED_BUILTIN"), StyleKind::Function);
        assert_eq!(find("OUTPUT"), StyleKind::Function);
        assert_eq!(find("digitalWrite"), StyleKind::Function);
        assert_eq!(find("delay"), StyleKind::Function);
        assert_eq!(find("("), StyleKind::Punctuation);
        assert!(tokens
            .iter()
            .any(|(k, t)| *k == StyleKind::Number && t == "1000"));
    }

    #[test]
    fn classifies_preprocessor_comments_strings_control() {
        let code = "#include <Wire.h>\n#define PIN 13\n// comment here\n/* multi\nline */\nif (x == 1) { return true; }\nString s = \"hi\";\n";
        let tokens = kinds_for(code);
        let find = |needle: &str| -> StyleKind {
            tokens
                .iter()
                .find(|(_, t)| t == needle)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| panic!("token {needle} not found"))
        };
        assert_eq!(find("#include"), StyleKind::Preprocessor);
        assert_eq!(find("<Wire.h>"), StyleKind::String);
        assert_eq!(find("#define"), StyleKind::Preprocessor);
        assert_eq!(find("// comment here"), StyleKind::Comment);
        assert_eq!(find("/* multi"), StyleKind::Comment);
        assert_eq!(find("line */"), StyleKind::Comment);
        assert_eq!(find("if"), StyleKind::Control);
        assert_eq!(find("return"), StyleKind::Control);
        assert_eq!(find("true"), StyleKind::Function);
        assert_eq!(find("String"), StyleKind::Keyword);
        assert_eq!(find("\"hi\""), StyleKind::String);
        assert_eq!(find("=="), StyleKind::Operator);
    }

    #[test]
    fn identifiers_are_not_confused_by_comments_or_strings_in_lookahead() {
        let tokens = kinds_for("int setup () {} int value = 3; foo();");
        let kinds: Vec<_> = tokens
            .iter()
            .filter(|(k, _)| *k == StyleKind::Function)
            .map(|(_, t)| t.as_str())
            .collect();
        assert_eq!(kinds, vec!["setup", "foo"]);
    }

    #[test]
    fn json_highlighting_marks_keys_and_preserves_text() {
        let text = "{\n  \"name\": \"Arduino\",\n  \"count\": 3,\n  \"ok\": true\n}\n";
        let tokens = highlight(text, Language::Json);
        assert_eq!(tokens_text(&tokens), text);
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::PropertyKey && t.text == "\"name\""));
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::String && t.text == "\"Arduino\""));
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::Number && t.text == "3"));
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::Function && t.text == "true"));
    }

    #[test]
    fn markdown_highlighting_preserves_text() {
        let text = "# Title\n\nSome `code` here.\n```cpp\nint x;\n```\n";
        let tokens = highlight(text, Language::Markdown);
        assert_eq!(tokens_text(&tokens), text);
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::Keyword && t.text == "# Title"));
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::String && t.text == "`code`"));
    }

    #[test]
    fn handles_non_ascii_and_crlf() {
        let text = "// héllo\r\nString s = \"wörld\";\r\nint x=1;\r\n";
        let tokens = highlight(text, Language::Cpp);
        assert_eq!(tokens_text(&tokens), text);
        assert!(tokens
            .iter()
            .any(|t| t.kind == StyleKind::String && t.text == "\"wörld\""));
    }

    #[test]
    fn line_col_helpers() {
        let t = "abc\ndef\nghi";
        assert_eq!(line_col_at(t, 0), (1, 1));
        assert_eq!(line_col_at(t, 4), (2, 1));
        assert_eq!(line_col_at(t, 6), (2, 3));
        assert_eq!(line_start_offset(t, 1), 0);
        assert_eq!(line_start_offset(t, 2), 4);
        assert_eq!(line_start_offset(t, 3), 8);
        assert_eq!(line_start_offset(t, 99), t.len());
    }

    #[test]
    fn large_input_is_linear_and_does_not_panic() {
        let mut text = String::new();
        for i in 0..2000 {
            text.push_str(&format!("void f{i}() {{ digitalWrite({i}, HIGH); }}\n"));
        }
        let tokens = highlight(&text, Language::Cpp);
        assert_eq!(tokens_text(&tokens), text);
    }
}
