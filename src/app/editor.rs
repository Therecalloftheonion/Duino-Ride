//! The tabbed code editor: syntax highlighting, line numbers, find/replace,
//! compile-error navigation, undo/redo integration and edit helpers.

use crate::app::theme::{mono, Palette};
use crate::format::format_arduino;
use crate::model::{Diagnostic, OpenFile, Severity};
use crate::syntax::{highlight, language_for, Language};
use eframe::egui::text::{CCursor, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::text_selection::CCursorRange;
use eframe::egui::{
    pos2, Align, Align2, Color32, CornerRadius, Frame, Id, Margin, Rect, ScrollArea, Stroke,
    TextEdit, Ui,
};
use std::collections::HashMap;
use std::path::Path;

pub fn editor_id(path: &Path) -> Id {
    Id::unique(("arduino-ride-editor", path.to_string_lossy().to_lowercase()))
}

pub fn line_height(font_size: f32) -> f32 {
    (font_size * 1.55).round().max(font_size + 4.0)
}

// ----------------------------------------------------------------------
// Search helpers
// ----------------------------------------------------------------------

pub fn find_matches(
    text: &str,
    query: &str,
    match_case: bool,
    whole_word: bool,
) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let (haystack, needle) = if match_case {
        (text.to_owned(), query.to_owned())
    } else {
        (text.to_ascii_lowercase(), query.to_ascii_lowercase())
    };
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = haystack[from..].find(&needle) {
        let start = from + rel;
        let end = start + needle.len();
        let boundary_ok = if whole_word {
            let before_ok = text[..start]
                .chars()
                .next_back()
                .map(|c| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(true);
            let after_ok = text[end..]
                .chars()
                .next()
                .map(|c| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(true);
            before_ok && after_ok
        } else {
            true
        };
        if boundary_ok {
            out.push((start, end));
            from = end.max(start + 1);
        } else {
            // Advance by one char to find overlapping candidates.
            let step = text[start..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            from = start + step;
        }
        if from >= haystack.len() {
            break;
        }
    }
    out
}

pub fn byte_to_char(text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len());
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    text[..b].chars().count()
}

pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

/// 1-based line and column for a character index.
pub fn char_line_col(text: &str, char_index: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if i >= char_index {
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

/// Byte offset for a 1-based line and column, clamped to valid boundaries.
pub fn byte_for_line_col(text: &str, line: usize, col: usize) -> usize {
    let line = line.max(1);
    let mut current = 1usize;
    let mut start = 0usize;
    if line > 1 {
        let mut found = None;
        for (idx, ch) in text.char_indices() {
            if ch == '\n' {
                current += 1;
                if current == line {
                    found = Some(idx + 1);
                    break;
                }
            }
        }
        start = found.unwrap_or(text.len());
    }
    if start >= text.len() {
        return text.len();
    }
    let line_end = text[start..]
        .find('\n')
        .map(|i| start + i)
        .unwrap_or(text.len());
    let line_text = text[start..line_end].trim_end_matches('\r');
    let wanted = col.saturating_sub(1);
    let rel_byte = line_text
        .char_indices()
        .nth(wanted)
        .map(|(i, _)| i)
        .unwrap_or(line_text.len());
    start + rel_byte
}

// ----------------------------------------------------------------------
// TextEditState helpers (undo/redo, cursor, programmatic edits)
// ----------------------------------------------------------------------

/// Stores a new caret/selection for `file` without changing keyboard focus.
pub fn set_selection_no_focus(
    ctx: &eframe::egui::Context,
    file: &OpenFile,
    start_byte: usize,
    end_byte: usize,
) {
    let id = editor_id(&file.path);
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let start_char = byte_to_char(&file.content, start_byte);
    let end_char = byte_to_char(&file.content, end_byte);
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(start_char),
        CCursor::new(end_char),
    )));
    state.store(ctx, id);
}

pub fn set_cursor_byte_range(
    ctx: &eframe::egui::Context,
    file: &OpenFile,
    start_byte: usize,
    end_byte: usize,
) {
    set_selection_no_focus(ctx, file, start_byte, end_byte);
    ctx.memory_mut(|m| m.request_focus(editor_id(&file.path)));
}

pub fn focus_editor(ctx: &eframe::egui::Context, file: &OpenFile) {
    ctx.memory_mut(|m| m.request_focus(editor_id(&file.path)));
}

pub fn undo_editor(ctx: &eframe::egui::Context, file: &mut OpenFile) -> bool {
    let id = editor_id(&file.path);
    let Some(mut state) = TextEditState::load(ctx, id) else {
        return false;
    };
    let cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    let prev = undoer
        .undo(&(cursor, file.content.clone()))
        .map(|(range, text)| (*range, text.clone()));
    match prev {
        Some((range, text)) => {
            file.content = text;
            state.cursor.set_char_range(Some(range));
            state.set_undoer(undoer);
            state.store(ctx, id);
            true
        }
        None => false,
    }
}

pub fn redo_editor(ctx: &eframe::egui::Context, file: &mut OpenFile) -> bool {
    let id = editor_id(&file.path);
    let Some(mut state) = TextEditState::load(ctx, id) else {
        return false;
    };
    let cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    let next = undoer
        .redo(&(cursor, file.content.clone()))
        .map(|(range, text)| (*range, text.clone()));
    match next {
        Some((range, text)) => {
            file.content = text;
            state.cursor.set_char_range(Some(range));
            state.set_undoer(undoer);
            state.store(ctx, id);
            true
        }
        None => false,
    }
}

/// Applies a programmatic edit while keeping egui's TextEdit undo history
/// consistent (so Ctrl+Z can undo Auto Format, comment toggle, includes, ...).
pub fn apply_programmatic_edit(
    ctx: &eframe::egui::Context,
    file: &mut OpenFile,
    new_text: String,
    selection: Option<(usize, usize)>,
) {
    if new_text == file.content {
        return;
    }
    let id = editor_id(&file.path);
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let old_cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    undoer.add_undo(&(old_cursor, file.content.clone()));
    state.set_undoer(undoer);
    file.content = new_text;
    if let Some((sb, eb)) = selection {
        let start = byte_to_char(&file.content, sb);
        let end = byte_to_char(&file.content, eb);
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(start),
            CCursor::new(end),
        )));
    }
    if let Some(range) = state.cursor.char_range() {
        let max_char = file.content.chars().count();
        if range.primary.index.0 > max_char || range.secondary.index.0 > max_char {
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(max_char))));
        }
    }
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

fn current_cursor(file: &OpenFile) -> (usize, usize) {
    let end = file.content.len();
    (end, end)
}

/// Toggles `//` line comments for the lines touched by the caret/selection.
pub fn toggle_line_comment(ctx: &eframe::egui::Context, file: &mut OpenFile) {
    let id = editor_id(&file.path);
    let state = TextEditState::load(ctx, id);
    let content = file.content.clone();
    let (start_char, end_char) = state
        .and_then(|s| s.cursor.char_range())
        .map(|r| {
            let sorted = r.sorted_cursors();
            (sorted[0].index.0, sorted[1].index.0)
        })
        .unwrap_or((0, 0));
    let start_byte = char_to_byte(&content, start_char);
    let end_byte = char_to_byte(&content, end_char);

    let first_line_start = content[..start_byte]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let effective_end = if end_byte > start_byte
        && end_byte > 0
        && content.as_bytes().get(end_byte - 1) == Some(&b'\n')
    {
        end_byte - 1
    } else {
        end_byte
    };
    let last_line_end = content[effective_end..]
        .find('\n')
        .map(|i| effective_end + i)
        .unwrap_or(content.len());

    // Split the affected region into lines (byte ranges without line endings).
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut pos = first_line_start;
    while pos <= last_line_end {
        let line_end = content[pos..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(content.len());
        let visible_end = if content[pos..line_end].ends_with('\r') {
            line_end - 1
        } else {
            line_end
        };
        ranges.push((pos, visible_end));
        if line_end >= content.len() || line_end > last_line_end {
            break;
        }
        pos = line_end + 1;
    }

    let non_empty: Vec<&(usize, usize)> = ranges
        .iter()
        .filter(|(s, e)| !content[*s..*e].trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        return;
    }
    let all_commented = non_empty.iter().all(|(s, e)| {
        let t = &content[*s..*e];
        let trimmed = t.trim_start();
        trimmed.starts_with("//")
    });

    let mut new_content = content.clone();
    // Apply edits from the end so earlier byte offsets stay valid.
    for (s, e) in ranges.iter().rev() {
        let line = &content[*s..*e];
        if line.trim().is_empty() {
            continue;
        }
        let indent_len = line.len() - line.trim_start().len();
        if all_commented {
            let after_indent = &line[indent_len..];
            let remove_len = if after_indent.starts_with("// ") {
                3
            } else if after_indent.starts_with("//") {
                2
            } else {
                0
            };
            if remove_len > 0 {
                let cut_start = *s + indent_len;
                let cut_end = cut_start + remove_len;
                new_content.replace_range(cut_start..cut_end, "");
            }
        } else {
            let insert_at = *s + indent_len;
            new_content.insert_str(insert_at, "// ");
        }
    }
    let _ = current_cursor(file);
    apply_programmatic_edit(ctx, file, new_content, None);
}

/// Inserts text at the caret (used by Sketch > Include Library).
pub fn insert_at_cursor(ctx: &eframe::egui::Context, file: &mut OpenFile, text: &str) {
    let content = file.content.clone();
    let id = editor_id(&file.path);
    let state = TextEditState::load(ctx, id);
    let (start_byte, end_byte) = match state.and_then(|s| s.cursor.char_range()) {
        Some(r) => {
            let sorted = r.sorted_cursors();
            (
                char_to_byte(&content, sorted[0].index.0),
                char_to_byte(&content, sorted[1].index.0),
            )
        }
        None => (0, 0),
    };
    let mut new_content = String::with_capacity(content.len() + text.len());
    new_content.push_str(&content[..start_byte]);
    new_content.push_str(text);
    new_content.push_str(&content[end_byte..]);
    let caret = start_byte + text.len();
    apply_programmatic_edit(ctx, file, new_content, Some((caret, caret)));
}

/// Runs Auto Format on a C/C++ sketch file.
pub fn auto_format(ctx: &eframe::egui::Context, file: &mut OpenFile) -> bool {
    if language_for(&file.path) != Language::Cpp {
        return false;
    }
    let old = file.content.clone();
    let formatted = format_arduino(&old);
    if formatted == old {
        return true;
    }
    let caret = TextEditState::load(ctx, editor_id(&file.path))
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index.0)
        .unwrap_or(0);
    let caret_byte = char_to_byte(&old, caret).min(formatted.len());
    let new_caret_char = byte_to_char(&formatted, floor_char_boundary(&formatted, caret_byte));
    apply_programmatic_edit(ctx, file, formatted, None);
    // Restore caret roughly at the same character offset.
    let id = editor_id(&file.path);
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(new_caret_char))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    true
}

fn floor_char_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

/// Inserts `text` at the caret using the editor's active selection (typing-like edit).
pub fn replace_selection(ctx: &eframe::egui::Context, file: &mut OpenFile, text: &str) -> bool {
    let id = editor_id(&file.path);
    let state = TextEditState::load(ctx, id);
    let Some(range) = state.and_then(|s| s.cursor.char_range()) else {
        return false;
    };
    let sorted = range.sorted_cursors();
    let content = file.content.clone();
    let s = char_to_byte(&content, sorted[0].index.0);
    let e = char_to_byte(&content, sorted[1].index.0);
    let mut new_content = String::with_capacity(content.len() - (e - s) + text.len());
    new_content.push_str(&content[..s]);
    new_content.push_str(text);
    new_content.push_str(&content[e..]);
    let caret = s + text.len();
    apply_programmatic_edit(ctx, file, new_content, Some((caret, caret)));
    true
}

/// Replaces all matches of the current find query in `file`.
pub fn replace_all(
    ctx: &eframe::egui::Context,
    file: &mut OpenFile,
    query: &str,
    replace: &str,
    match_case: bool,
    whole_word: bool,
) -> usize {
    if query.is_empty() {
        return 0;
    }
    let matches = find_matches(&file.content, query, match_case, whole_word);
    if matches.is_empty() {
        return 0;
    }
    let mut out = String::with_capacity(file.content.len());
    let mut last = 0usize;
    for (s, e) in &matches {
        out.push_str(&file.content[last..*s]);
        out.push_str(replace);
        last = *e;
    }
    out.push_str(&file.content[last..]);
    let count = matches.len();
    apply_programmatic_edit(ctx, file, out, None);
    count
}

// ----------------------------------------------------------------------
// Layout job building
// ----------------------------------------------------------------------

pub fn build_layout_job(
    text: &str,
    language: Language,
    pal: &Palette,
    font_size: f32,
    matches: &[(usize, usize)],
    active_match: Option<usize>,
) -> LayoutJob {
    let row_height = line_height(font_size);
    let font = mono(font_size);
    let base_format = |color: Color32, background: Color32| TextFormat {
        font_id: font.clone(),
        color,
        background,
        line_height: Some(row_height),
        ..Default::default()
    };

    let mut job = LayoutJob {
        break_on_newline: true,
        keep_trailing_whitespace: true,
        ..Default::default()
    };
    job.wrap.max_width = f32::INFINITY;

    if text.is_empty() {
        return job;
    }

    let match_bg = pal.accent.gamma_multiply(0.35);
    let active_bg = pal.toolbar_toggle.gamma_multiply(0.75);
    let mut pos = 0usize;
    for token in highlight(text, language) {
        let start = pos;
        let end = (pos + token.text.len()).min(text.len());
        pos = end;
        if start >= end {
            continue;
        }
        let color = pal.syntax(token.kind);
        let mut cursor = start;
        // Matches are sorted; skip those that end before this token.
        for (idx, &(ms, me)) in matches.iter().enumerate() {
            if me <= start {
                continue;
            }
            if ms >= end {
                break;
            }
            let s = ms.max(start);
            let e = me.min(end);
            if e <= s {
                continue;
            }
            if s > cursor {
                job.append(
                    &text[cursor..s],
                    0.0,
                    base_format(color, Color32::TRANSPARENT),
                );
            }
            let bg = if active_match == Some(idx) {
                active_bg
            } else {
                match_bg
            };
            let fg = if active_match == Some(idx) {
                pal.toolbar_toggle_fg
            } else {
                color
            };
            job.append(&text[s..e], 0.0, base_format(fg, bg));
            cursor = e;
        }
        if cursor < end {
            job.append(
                &text[cursor..end],
                0.0,
                base_format(color, Color32::TRANSPARENT),
            );
        }
    }
    if job.sections.is_empty() && !text.is_empty() {
        job.append(text, 0.0, base_format(pal.syn_plain, Color32::TRANSPARENT));
    }
    job
}

// ----------------------------------------------------------------------
// Widget
// ----------------------------------------------------------------------

pub struct CodeEditorResult {
    pub changed: bool,
}

fn diag_matches_file(file: &Path, diag_file: Option<&Path>) -> bool {
    let Some(df) = diag_file else {
        return false;
    };
    let a = file.to_string_lossy().replace('\\', "/").to_lowercase();
    let b = df.to_string_lossy().replace('\\', "/").to_lowercase();
    a == b || a.ends_with(&format!("/{b}")) || b.ends_with(&format!("/{a}"))
}

/// Renders the code editor for `file` filling the available `Ui` space.
pub fn code_editor(
    ui: &mut Ui,
    file: &mut OpenFile,
    pal: &Palette,
    font_size: f32,
    show_line_numbers: bool,
    diagnostics: &[Diagnostic],
    matches: &[(usize, usize)],
    active_match: Option<usize>,
) -> CodeEditorResult {
    let total_rect = ui.available_rect_before_wrap();
    if total_rect.width() < 40.0 || total_rect.height() < 20.0 {
        return CodeEditorResult { changed: false };
    }
    let row_h = line_height(font_size);
    let char_w = font_size * 0.6;
    let total_lines = file.line_count();
    let digits = total_lines.max(1).to_string().len().max(2);
    let marker_w = if diagnostics.is_empty() { 6.0 } else { 18.0 };
    let gutter_w = if show_line_numbers {
        (marker_w + digits as f32 * char_w + 22.0).max(46.0)
    } else {
        0.0
    };
    let top_pad = 9.0f32;
    let left_pad = 10.0f32;

    // ---- Pending go-to-line request -------------------------------------
    let mut scroll_request: Option<f32> = None;
    let mut goto_selection: Option<(usize, usize)> = None;
    let mut goto_selection_keeps_focus = false;
    let viewport_h = total_rect.height();
    if let Some((start_byte, end_byte)) = file.goto_range.take() {
        let s = floor_char_boundary(&file.content, start_byte.min(file.content.len()));
        let e = floor_char_boundary(&file.content, end_byte.min(file.content.len())).max(s);
        goto_selection = Some((s, e));
        // Search jumps must not steal keyboard focus from the find bar, or a
        // subsequent Enter would replace the selected match in the editor.
        goto_selection_keeps_focus = true;
        let line = file.content[..s].bytes().filter(|b| *b == b'\n').count() + 1;
        file.goto_line = None;
        file.goto_col = None;
        let target = ((line.saturating_sub(1)) as f32 * row_h - viewport_h * 0.35).max(0.0);
        scroll_request = Some(target);
    } else if let Some(line) = file.goto_line.take() {
        let col = file.goto_col.take().unwrap_or(1);
        let byte = byte_for_line_col(&file.content, line, col);
        goto_selection = Some((byte, byte));
        let target = ((line.saturating_sub(1)) as f32 * row_h - viewport_h * 0.35).max(0.0);
        scroll_request = Some(target);
    }
    if let Some((start_byte, end_byte)) = goto_selection {
        if goto_selection_keeps_focus {
            set_selection_no_focus(ui.ctx(), file, start_byte, end_byte);
        } else {
            set_cursor_byte_range(ui.ctx(), file, start_byte, end_byte);
        }
    }

    let painter = ui.painter().clone();
    let gutter_rect = Rect::from_min_max(
        total_rect.min,
        pos2(total_rect.left() + gutter_w, total_rect.bottom()),
    );
    let editor_rect = Rect::from_min_max(
        pos2(total_rect.left() + gutter_w, total_rect.top()),
        total_rect.max,
    );

    painter.rect_filled(total_rect, CornerRadius::ZERO, pal.editor_bg);
    if show_line_numbers {
        painter.rect_filled(gutter_rect, CornerRadius::ZERO, pal.gutter_bg);
        painter.line_segment(
            [
                pos2(gutter_rect.right() - 0.5, gutter_rect.top()),
                pos2(gutter_rect.right() - 0.5, gutter_rect.bottom()),
            ],
            Stroke::new(1.0, pal.border.gamma_multiply(0.5)),
        );
    }

    let language = language_for(&file.path);
    let matches_ref = matches;
    let mut active_line = file.cursor_line.max(1);
    let mut changed = false;

    // ---- Editor scroll area ---------------------------------------------
    let mut editor_ui = ui.new_child(
        eframe::egui::UiBuilder::new()
            .max_rect(editor_rect)
            .layout(eframe::egui::Layout::top_down(Align::LEFT)),
    );
    editor_ui.set_clip_rect(editor_rect.intersect(ui.clip_rect()));
    let id_salt = ("editor-scroll", file.path.to_string_lossy().to_lowercase());
    let mut scroll = ScrollArea::both()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .scroll_bar_visibility(eframe::egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(off) = scroll_request {
        scroll = scroll
            .vertical_scroll_offset(off)
            .horizontal_scroll_offset(0.0);
    }
    let desired_rows = ((editor_rect.height() / row_h).ceil() as usize).max(8) + 2;
    let inner = scroll.show(&mut editor_ui, |ui| {
        ui.set_min_size(editor_rect.size());
        let mut layouter = |ui: &Ui, buf: &dyn eframe::egui::TextBuffer, _wrap_width: f32| {
            let job = build_layout_job(
                buf.as_str(),
                language,
                pal,
                font_size,
                matches_ref,
                active_match,
            );
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let frame = Frame::NONE.fill(pal.editor_bg).inner_margin(Margin {
            left: left_pad as i8,
            right: 28,
            top: top_pad as i8,
            bottom: 24,
        });
        let output = TextEdit::multiline(&mut file.content)
            .id(editor_id(&file.path))
            .code_editor()
            .font(mono(font_size))
            .text_color(pal.editor_fg)
            .frame(frame)
            .desired_width(editor_rect.width().max(320.0) - 2.0)
            .desired_rows(desired_rows)
            .layouter(&mut layouter)
            .show(ui);
        changed = output.response.changed();
        (output.cursor_range, output.galley_pos)
    });
    let (cursor_range, _galley_pos) = inner.inner;
    let scroll_y = inner.state.clamped_offset().y;
    if let Some(range) = cursor_range {
        let (line, col) = char_line_col(&file.content, range.primary.index.0);
        active_line = line;
        file.cursor_line = line;
        file.cursor_col = col;
    }

    // ---- Gutter overlay --------------------------------------------------
    if show_line_numbers && gutter_w > 0.0 {
        let clip = painter.with_clip_rect(gutter_rect.intersect(ui.clip_rect()));
        // Optional active line highlight in the gutter.
        let active_top =
            top_pad + (active_line.saturating_sub(1)) as f32 * row_h - scroll_y + editor_rect.top();
        if active_top + row_h > gutter_rect.top() && active_top < gutter_rect.bottom() {
            clip.rect_filled(
                Rect::from_min_max(
                    pos2(gutter_rect.left(), active_top),
                    pos2(gutter_rect.right(), active_top + row_h),
                ),
                CornerRadius::ZERO,
                pal.line_highlight,
            );
        }
        // Severity markers per line for this file.
        let mut markers: HashMap<usize, Severity> = HashMap::new();
        for d in diagnostics {
            if diag_matches_file(&file.path, d.file.as_deref()) {
                if let Some(line) = d.line {
                    let entry = markers
                        .entry(line as usize)
                        .or_insert_with(|| d.severity.clone());
                    if d.severity == Severity::Error {
                        *entry = Severity::Error;
                    }
                }
            }
        }
        let num_font = mono((font_size * 0.86).max(9.0));
        let first_visible = ((scroll_y / row_h).floor() as isize - 1).max(1);
        let last_visible = (((scroll_y + editor_rect.height()) / row_h).ceil() as isize + 2)
            .min(total_lines as isize);
        for line in first_visible..=last_visible {
            let line = line as usize;
            let top =
                top_pad + (line.saturating_sub(1)) as f32 * row_h - scroll_y + editor_rect.top();
            let center_y = top + row_h / 2.0;
            if center_y < gutter_rect.top() - row_h || center_y > gutter_rect.bottom() + row_h {
                continue;
            }
            let severity = markers.get(&line);
            let color = match severity {
                Some(Severity::Error) => pal.error,
                Some(Severity::Warning) => pal.warning,
                _ if line == active_line => pal.gutter_active,
                _ => pal.gutter_fg,
            };
            if let Some(sev) = severity {
                let dot_color = match sev {
                    Severity::Error => pal.error,
                    Severity::Warning => pal.warning,
                    Severity::Info => pal.info,
                };
                clip.circle_filled(pos2(gutter_rect.left() + 9.0, center_y), 3.2, dot_color);
            }
            clip.text(
                pos2(gutter_rect.right() - 10.0, center_y),
                Align2::RIGHT_CENTER,
                line.to_string(),
                num_font.clone(),
                color,
            );
        }
    }
    CodeEditorResult { changed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;
    use std::path::PathBuf;

    fn open_file(content: &str) -> OpenFile {
        OpenFile::new(PathBuf::from("test.ino"), content.to_owned())
    }

    #[test]
    fn find_matches_respects_case_and_whole_word() {
        let text = "digitalWrite(LED_BUILTIN, HIGH);\nled = led + LED;";
        assert_eq!(find_matches(text, "led", false, false).len(), 4);
        let sensitive = find_matches(text, "LED", true, false);
        assert_eq!(sensitive.len(), 2);
        let words = find_matches(text, "led", false, true);
        // Whole-word "led" (case-insensitive) matches the two `led` identifiers and the final `LED`.
        assert_eq!(words.len(), 3);
        for (s, e) in words {
            let matched = &text[s..e];
            assert!(matched.eq_ignore_ascii_case("led"));
        }
        assert!(find_matches(text, "", false, true).is_empty());
    }

    #[test]
    fn find_matches_handles_unicode_and_non_overlapping_results() {
        let text = "héllo héllo\nααα";
        let m = find_matches(text, "héllo", false, false);
        assert_eq!(m.len(), 2);
        for (s, e) in &m {
            assert_eq!(&text[*s..*e], "héllo");
        }
        let a = find_matches(text, "α", false, false);
        assert_eq!(a.len(), 3);
        // Overlapping candidates: "aa" in "aaa" should find matches at [0,2].
        let overlap = find_matches("aaaa", "aa", true, false);
        assert_eq!(overlap, vec![(0, 2), (2, 4)]);
    }

    #[test]
    fn char_and_byte_offsets_roundtrip() {
        let text = "aé\n中b";
        for (byte, _) in text.char_indices() {
            let ch = byte_to_char(text, byte);
            assert_eq!(char_to_byte(text, ch), byte);
        }
        assert_eq!(byte_to_char(text, text.len()), text.chars().count());
        assert_eq!(char_to_byte(text, 999), text.len());
        assert_eq!(char_line_col("ab\ncd", 0), (1, 1));
        assert_eq!(char_line_col("ab\ncd", 3), (2, 1));
        assert_eq!(char_line_col("ab\ncd", 5), (2, 3));
        assert_eq!(byte_for_line_col("ab\ncd\nef", 2, 2), 4); // 'd'
        assert_eq!(byte_for_line_col("ab\ncd\nef", 3, 99), 8); // end of line 3
        assert_eq!(byte_for_line_col("ab\ncd", 99, 1), 5);
        assert_eq!(byte_for_line_col("ab\r\ncd", 1, 3), 2); // clamp before CR
    }

    #[test]
    fn programmatic_edit_can_be_undone_and_redone() {
        let ctx = Context::default();
        let mut file = open_file("old text");
        apply_programmatic_edit(&ctx, &mut file, "new text".to_owned(), Some((3, 3)));
        assert_eq!(file.content, "new text");
        assert!(undo_editor(&ctx, &mut file));
        assert_eq!(file.content, "old text");
        assert!(redo_editor(&ctx, &mut file));
        assert_eq!(file.content, "new text");
        assert!(!redo_editor(&ctx, &mut file));
    }

    #[test]
    fn multiple_programmatic_edits_undo_in_reverse_order() {
        let ctx = Context::default();
        let mut file = open_file("one");
        apply_programmatic_edit(&ctx, &mut file, "two".to_owned(), None);
        apply_programmatic_edit(&ctx, &mut file, "three".to_owned(), None);
        assert!(undo_editor(&ctx, &mut file));
        assert_eq!(file.content, "two");
        assert!(undo_editor(&ctx, &mut file));
        assert_eq!(file.content, "one");
    }

    #[test]
    fn toggle_line_comment_adds_and_removes_slashes() {
        let ctx = Context::default();
        let mut file = open_file("void setup() {\n  pinMode(13, OUTPUT);\n  delay(10);\n}\n");
        // Select lines 2-3.
        let start = file.content.find("  pinMode").unwrap();
        let end = file.content.find("  delay").unwrap() + 6;
        set_cursor_byte_range(&ctx, &file, start, end);
        toggle_line_comment(&ctx, &mut file);
        assert_eq!(
            file.content,
            "void setup() {\n  // pinMode(13, OUTPUT);\n  // delay(10);\n}\n"
        );
        set_cursor_byte_range(&ctx, &file, start, end + 6);
        toggle_line_comment(&ctx, &mut file);
        assert_eq!(
            file.content,
            "void setup() {\n  pinMode(13, OUTPUT);\n  delay(10);\n}\n"
        );
    }

    #[test]
    fn toggle_comment_skips_blank_lines_and_handles_pde() {
        let ctx = Context::default();
        let mut file = open_file("a\n\nb");
        set_cursor_byte_range(&ctx, &file, 0, 4);
        toggle_line_comment(&ctx, &mut file);
        assert_eq!(file.content, "// a\n\n// b");
        let len = file.content.len();
        set_cursor_byte_range(&ctx, &file, 0, len);
        toggle_line_comment(&ctx, &mut file);
        assert_eq!(file.content, "a\n\nb");
    }

    #[test]
    fn auto_format_only_touches_cpp_files() {
        let ctx = Context::default();
        let mut file = open_file("void setup() {\nint x = 1;\n}\n");
        assert!(auto_format(&ctx, &mut file));
        assert_eq!(file.content, "void setup() {\n  int x = 1;\n}\n");
        let mut json = OpenFile::new(PathBuf::from("a.json"), "{\n\"a\":1\n}".to_owned());
        assert!(!auto_format(&ctx, &mut json));
        assert_eq!(json.content, "{\n\"a\":1\n}");
    }

    #[test]
    fn insert_at_cursor_places_text() {
        let ctx = Context::default();
        let mut file = open_file("void setup() {}\n");
        set_cursor_byte_range(&ctx, &file, 0, 0);
        insert_at_cursor(&ctx, &mut file, "#include <Servo.h>\n");
        assert!(file.content.starts_with("#include <Servo.h>\nvoid setup()"));
    }

    #[test]
    fn layout_job_covers_all_text_with_matches() {
        let pal = Palette::dark();
        let text = "void setup() {\n  digitalWrite(13, HIGH);\n}\n";
        let matches = find_matches(text, "digital", true, false);
        let job = build_layout_job(text, Language::Cpp, &pal, 14.0, &matches, Some(0));
        assert_eq!(job.text, text);
        assert!(!job.sections.is_empty());
        // Sections must cover the entire text contiguously (LayoutJob invariant).
        let mut pos = 0;
        for section in &job.sections {
            assert_eq!(section.byte_range.start.0, pos);
            pos = section.byte_range.end.0;
        }
        assert_eq!(pos, text.len());
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.background != Color32::TRANSPARENT));
    }

    #[test]
    fn replace_all_counts_and_replaces() {
        let ctx = Context::default();
        let mut file = open_file("x = 1; x = 2; x = 3;");
        let n = replace_all(&ctx, &mut file, "x", "value", true, true);
        assert_eq!(n, 3);
        assert_eq!(file.content, "value = 1; value = 2; value = 3;");
        assert_eq!(replace_all(&ctx, &mut file, "", "y", true, false), 0);
    }
}
