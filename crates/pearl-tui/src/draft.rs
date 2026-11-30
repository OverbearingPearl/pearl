//! draft --- where a draft is placed on the glass.
//!
//! The words, the caret and the editing keys live in `pearl-text`,
//! `pearl-emacs` and `pearl-vim`; what is left here is the part that is the
//! surface's own: how a buffer becomes rows, where the label goes, which row
//! is windowed into view, and where the caret lands among them.
//!
//! Positions are counted in characters, never bytes (see `pearl-text`); this
//! module converts the caret's character column into the cells a terminal
//! draws, which is why it needs `unicode-width`.

use crate::fit;
use pearl_text::Buffer;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// A draft placed on the glass: the lines to draw, the label already on the
/// first of them, where the caret landed among them, and which characters a
/// mark has chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub lines: Vec<String>,
    pub caret: (usize, usize),
    /// The marked characters, one run per row: `(row, from, to)` counted in
    /// characters of that row's string, `to` past the last one. A mark that
    /// spans rows is one run on each row it touches, which is what the surface
    /// needs to draw it: a row is a line of spans, and a selection cut by the
    /// glass is a selection the human can still read.
    pub marked: Vec<(usize, usize, usize)>,
}

/// Lay a buffer out in `width` cells: wrapped at the glass, windowed so the
/// caret is always one of the rows, with the label kept on the first visible
/// row -- a prompt that hides which act is being typed has to be left to be
/// identified -- and the hint pushed to the right end of the last row when it
/// fits at all. A hint that does not fit is dropped entire: a half hint is a
/// word the human will read wrong.
pub fn place(
    buffer: &Buffer,
    label: &str,
    hint: Option<&str>,
    width: usize,
    max_rows: usize,
) -> Placed {
    let label_width = UnicodeWidthStr::width(label);
    let width = width.max(1);
    // The first row of the text carries the label, so it has that much less
    // room; every row after it keeps the one column of margin the surface
    // gives its furniture, and no more -- a hanging indent as wide as the
    // label would spend the glass on white.
    let first_room = width.saturating_sub(label_width).max(1);
    let row_room = width.saturating_sub(1).max(1);
    let chars: Vec<char> = buffer.text().chars().collect();
    let selection = buffer.selection();
    let mut rows: Vec<(String, usize)> = vec![(String::new(), 0)];
    let mut marked: Vec<(usize, usize, usize)> = Vec::new();
    let mut col_in_row = 0;
    let mut caret_row = 0;
    let mut caret_used = 0;
    for (i, &c) in chars.iter().enumerate() {
        if i == buffer.caret() {
            caret_row = rows.len() - 1;
            caret_used = rows.last().expect("a row is always there").1;
        }
        if c == '\n' {
            rows.push((String::new(), 0));
            col_in_row = 0;
            continue;
        }
        let cell = UnicodeWidthChar::width(c).unwrap_or(0);
        let room = if rows.len() == 1 {
            first_room
        } else {
            row_room
        };
        if rows.last().expect("a row is always there").1 + cell > room {
            rows.push((String::new(), 0));
            col_in_row = 0;
        }
        if let Some((from, to)) = selection {
            if i >= from && i < to {
                let row_at = rows.len() - 1;
                match marked.last_mut() {
                    Some(run) if run.0 == row_at && run.2 == col_in_row => run.2 += 1,
                    _ => marked.push((row_at, col_in_row, col_in_row + 1)),
                }
            }
        }
        let row = rows.last_mut().expect("a row is always there");
        row.0.push(c);
        row.1 += cell;
        col_in_row += 1;
    }
    if buffer.caret() >= chars.len() {
        caret_row = rows.len() - 1;
        caret_used = rows.last().expect("a row is always there").1;
    }

    let max_rows = max_rows.max(1);
    let start = (caret_row + 1).saturating_sub(max_rows).min(rows.len() - 1);
    let end = (start + max_rows).min(rows.len());
    let mut caret = (caret_row - start, caret_used);
    let mut lines: Vec<String> = rows[start..end]
        .iter()
        .enumerate()
        .map(|(i, (t, _))| if i == 0 { t.clone() } else { format!(" {t}") })
        .collect();
    // A label that the text does not know about takes its cells out of the
    // first visible row, and the row is cut where the glass ends.
    let kept = fit::head(&lines[0], width.saturating_sub(label_width));
    lines[0] = format!("{label}{kept}");
    // Every visible row carries something the text does not know about: the
    // label on the first, the hanging margin on the rest. A caret is placed in
    // cells, so it pays for whichever of the two it sits behind -- and a caret
    // on a line the human opened with `C-j`, or one the glass wrapped, is a
    // cell further right than the row it is drawn on.
    let shift = if caret.0 == 0 { label_width } else { 1 };
    caret.1 = (caret.1 + shift).min(width.saturating_sub(1));

    if let Some(hint) = hint {
        let hint_width = UnicodeWidthStr::width(hint);
        let last = lines.len() - 1;
        let taken = UnicodeWidthStr::width(lines[last].as_str());
        if taken + 1 + hint_width <= width {
            let pad = width - taken - hint_width;
            lines[last].push_str(&" ".repeat(pad));
            lines[last].push_str(hint);
            if caret == (last, taken) {
                caret.1 = caret.1.min(taken);
            }
        }
    }
    // The window drops the rows above it, the label takes cells out of the
    // first row it is written on, and the glass may cut that row short: a mark
    // is moved by each of those, and a mark that ran off the row is a mark the
    // human cannot see, so it is dropped rather than drawn in the wrong place.
    let label_chars = label.chars().count();
    let kept_chars = kept.chars().count();
    let mut chosen = Vec::new();
    for (row, from, to) in marked {
        if row < start || row >= end {
            continue;
        }
        let i = row - start;
        // The label is written in front of the row's own characters, so a
        // mark on the first row moves right by the label and the row then ends
        // where the glass cut it: `label + kept` characters.
        let (shift, limit) = if i == 0 {
            (label_chars, label_chars + kept_chars)
        } else {
            (1, usize::MAX)
        };
        let from = (from + shift).min(limit);
        let to = (to + shift).min(limit);
        if from < to {
            chosen.push((i, from, to));
        }
    }
    Placed {
        lines,
        caret,
        marked: chosen,
    }
}
