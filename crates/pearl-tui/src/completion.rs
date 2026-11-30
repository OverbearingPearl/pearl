//! The paths a draft can name, offered while the human types one.
//!
//! This module knows the filesystem and nothing about keys or screens: the
//! surface answers `Tab` with `offer`, `cycle` and `said`, and the buffer does
//! the replacing. A completion is a fact about the tree, kept only while the
//! human presses `Tab` on the same word -- the work changes under a run, so
//! nothing here is cached.
//!
//! `pearl-text` is not asked to help: a word boundary is a scan of the text
//! this module was handed, and replacing a range is `cut` and `insert`, which
//! a buffer already does. An editor crate that learned about directories would
//! be an editor that could not be published on its own.

use pearl_text::Buffer;
use std::path::Path;

/// The most names one press offers. A directory with a thousand entries would
/// otherwise be read into a row nobody can finish reading.
const MOST: usize = 50;

/// A word under the caret, and the paths that start with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The character range the candidates replace.
    from: usize,
    to: usize,
    /// What stood there before any candidate was put in.
    written: String,
    candidates: Vec<String>,
    /// Which candidate is in the draft, or `None` before the first press.
    at: Option<usize>,
}

impl Completion {
    /// What `Tab` would offer at `caret`, if anything: the word there, read as
    /// a path from `root`, and the entries of its directory that start the
    /// same way. `None` when the word names no file, or names exactly the one
    /// candidate there is -- a completion that changes nothing would take the
    /// key that means "take the keys to the work".
    pub fn offer(text: &str, caret: usize, root: &Path) -> Option<Completion> {
        let chars: Vec<char> = text.chars().collect();
        if caret > chars.len() {
            return None;
        }
        let mut from = caret;
        while from > 0 && !chars[from - 1].is_whitespace() {
            from -= 1;
        }
        let mut to = caret;
        while to < chars.len() && !chars[to].is_whitespace() {
            to += 1;
        }
        if from == to {
            return None;
        }
        let written: String = chars[from..to].iter().collect();
        let (dir, stem) = match written.rfind('/') {
            Some(i) => (&written[..=i], &written[i + 1..]),
            None => ("", &written[..]),
        };
        let here = if dir.is_empty() {
            root.to_path_buf()
        } else {
            root.join(dir)
        };
        let mut candidates: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(&here).ok()? {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            // A dotfile is offered only when the human has started typing one:
            // every draft begins with a letter, and `.git` would be the first
            // row of every list.
            if name.starts_with('.') && !stem.starts_with('.') {
                continue;
            }
            if !name.starts_with(stem) {
                continue;
            }
            let mut shown = format!("{dir}{name}");
            if entry.path().is_dir() {
                shown.push('/');
            }
            candidates.push(shown);
        }
        if candidates.len() <= 1 && candidates.first() == Some(&written) {
            return None;
        }
        candidates.sort();
        candidates.truncate(MOST);
        if candidates.is_empty() {
            return None;
        }
        Some(Completion {
            from,
            to,
            written,
            candidates,
            at: None,
        })
    }

    /// Whether the draft still holds exactly what this completion last put
    /// there: another press walks the list, and any other edit starts over.
    pub fn fits(&self, buffer: &Buffer) -> bool {
        let Some(at) = self.at else {
            return false;
        };
        let chars: Vec<char> = buffer.text().chars().collect();
        if buffer.caret() != self.to || self.to > chars.len() {
            return false;
        }
        let held: String = chars[self.from..self.to].iter().collect();
        held == self.candidates[at]
    }

    /// Put the next candidate in the draft, wrapping round at the end.
    pub fn cycle(&mut self, buffer: &mut Buffer) {
        let next = match self.at {
            None => 0,
            Some(i) => (i + 1) % self.candidates.len(),
        };
        self.at = Some(next);
        let words = self.candidates[next].clone();
        buffer.set_caret(self.from);
        buffer.cut(self.from, self.to);
        buffer.insert(&words);
        self.to = self.from + words.chars().count();
        buffer.set_caret(self.to);
    }

    /// What the row says while the list is open: which candidate is in the
    /// draft, how many there are, and the word it was read from.
    pub fn said(&self) -> String {
        match self.at {
            Some(i) => format!(
                "path {} of {}: {} (was {})",
                i + 1,
                self.candidates.len(),
                self.candidates[i],
                if self.written.is_empty() {
                    String::from("nothing")
                } else {
                    self.written.clone()
                }
            ),
            None => format!("path: {} candidates", self.candidates.len()),
        }
    }
}
