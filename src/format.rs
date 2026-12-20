//! Safe, dependency-free Arduino/C++ code formatting (Auto Format).
//!
//! The formatter only rewrites leading indentation. It never adds, removes or
//! reorders non-whitespace tokens, so it cannot corrupt user code. It follows
//! the Arduino style of two spaces per indentation level.

/// Formats C/C++/Arduino source, returning the formatted text.
pub fn format_arduino(source: &str) -> String {
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let had_trailing_newline = source.ends_with('\n');
    let lines: Vec<&str> = source.split('\n').collect();
    let lines = if had_trailing_newline {
        &lines[..lines.len().saturating_sub(1)]
    } else {
        &lines[..]
    };

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut depth: i32 = 0;
    let mut in_block_comment = false;

    for raw in lines {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed_start = line.trim_start();
        let trimmed_end = line.trim_end();

        if trimmed_start.is_empty() {
            out.push(String::new());
            // A blank line inside a block comment does not affect depth.
            continue;
        }

        if in_block_comment {
            // Leave block comment bodies untouched (minus trailing whitespace).
            out.push(trimmed_end.to_owned());
            if has_block_comment_end(trimmed_start) {
                in_block_comment = false;
            }
            continue;
        }

        let starts_block_comment =
            trimmed_start.starts_with("/*") && !trimmed_start[2..].contains("*/");

        let indent_levels = if trimmed_start.starts_with('#') {
            0
        } else {
            let leading_closes = trimmed_start.chars().take_while(|c| *c == '}').count() as i32;
            let case_adjust = if (trimmed_start.starts_with("case ")
                || trimmed_start.starts_with("default:"))
                && depth > 0
            {
                1
            } else {
                0
            };
            (depth - leading_closes - case_adjust).max(0)
        };

        let indent = "  ".repeat(indent_levels as usize);
        out.push(format!("{indent}{}", trimmed_start.trim_end()));

        let (new_depth, still_in_block) = scan_line_braces(trimmed_start, depth);
        depth = new_depth;
        if starts_block_comment || still_in_block {
            in_block_comment = still_in_block;
        }
    }

    let mut result = out.join(newline);
    if had_trailing_newline {
        result.push_str(newline);
    }
    result
}

fn has_block_comment_end(line: &str) -> bool {
    line.contains("*/")
}

/// Updates brace depth across one line, ignoring comments, strings and chars.
/// Returns (new_depth, in_block_comment_at_end_of_line).
fn scan_line_braces(line: &str, mut depth: i32) -> (i32, bool) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_char = false;
    let mut in_block = false;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if in_block {
            if c == '*' && next == Some('/') {
                in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        match c {
            '/' if next == Some('/') => break,
            '/' if next == Some('*') => {
                in_block = true;
                i += 2;
                continue;
            }
            '"' => in_string = true,
            '\'' => in_char = true,
            '{' => depth += 1,
            '}' => depth = (depth - 1).max(0),
            _ => {}
        }
        i += 1;
    }
    (depth, in_block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn non_whitespace(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn formats_blink_style_code() {
        let src = "void setup() {\npinMode(LED_BUILTIN, OUTPUT);\n}\n\nvoid loop() {\nif (true) {\ndigitalWrite(13, HIGH);\n}\n}\n";
        let expected = "void setup() {\n  pinMode(LED_BUILTIN, OUTPUT);\n}\n\nvoid loop() {\n  if (true) {\n    digitalWrite(13, HIGH);\n  }\n}\n";
        let out = format_arduino(src);
        assert_eq!(out, expected);
        assert_eq!(non_whitespace(&out), non_whitespace(src));
        // Idempotent
        assert_eq!(format_arduino(&out), out);
    }

    #[test]
    fn handles_closing_braces_and_else_chains() {
        let src = "void f() {\nif (a) {\nx();\n} else {\ny();\n}\nswitch (v) {\ncase 1:\nz();\nbreak;\ndefault:\nq();\n}\n}\n";
        let out = format_arduino(src);
        let expected = "void f() {\n  if (a) {\n    x();\n  } else {\n    y();\n  }\n  switch (v) {\n  case 1:\n    z();\n    break;\n  default:\n    q();\n  }\n}\n";
        assert_eq!(out, expected);
        assert_eq!(non_whitespace(&out), non_whitespace(src));
    }

    #[test]
    fn ignores_braces_in_strings_chars_and_comments() {
        let src = "void f() {\nconst char* s = \"}{\";\nchar c = '}';\n// } comment {\n/* } block\n} still comment */\nint x = 1;\n}\n";
        let out = format_arduino(src);
        assert_eq!(non_whitespace(&out), non_whitespace(src));
        assert!(out.contains("\n  const char* s = \"}{\";\n"));
        assert!(out.contains("\n  int x = 1;\n"));
        // The final closing brace must be at column 0, proving braces in literals/comments were ignored.
        assert!(out.ends_with("\n}\n"));
        assert_eq!(format_arduino(&out), out);
    }

    #[test]
    fn preprocessor_lines_stay_at_column_zero() {
        let src = "void f() {\n#include <Wire.h>\n#define X 1\n  int x;\n}\n";
        let out = format_arduino(src);
        assert!(out.contains("\n#include <Wire.h>\n"));
        assert!(out.contains("\n#define X 1\n"));
        assert_eq!(non_whitespace(&out), non_whitespace(src));
    }

    #[test]
    fn preserves_crlf_and_missing_trailing_newline() {
        let src = "void setup() {\r\nint x = 1;\r\n}";
        let out = format_arduino(src);
        assert_eq!(out, "void setup() {\r\n  int x = 1;\r\n}");
        assert_eq!(format_arduino(""), "");
        assert_eq!(format_arduino("\n\n"), "\n\n");
    }

    #[test]
    fn array_initializers_and_lambdas_stay_stable() {
        let src = "int a[] = {\n1,\n2,\n3\n};\nauto f = []() {\nreturn 1;\n};\n";
        let out = format_arduino(src);
        let expected = "int a[] = {\n  1,\n  2,\n  3\n};\nauto f = []() {\n  return 1;\n};\n";
        assert_eq!(out, expected);
        assert_eq!(non_whitespace(&out), non_whitespace(src));
    }
}
