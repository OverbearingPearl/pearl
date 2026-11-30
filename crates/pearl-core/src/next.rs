//! next --- the moves an answer ends with, and the block that carries them.
//!
//! An answer is read to find out what to do with it. The model ends every
//! answer a human will read with a fenced block naming the moves it would make
//! next, and the surface offers each one on its own key: the human presses the
//! key and the sentence is in the line they send from, to edit, to send, or to
//! drop.
//!
//! The block is not part of the answer. `split` takes it out, so a copy of an
//! answer is the words the model meant, the report draws the moves as keys
//! rather than as a code block nobody can press, and an answer that ends
//! without a block is read as it stands: a move nobody offered costs nothing.

/// The most moves a block may name: the surface has three keys, and a fourth
/// line in the block is a move with nothing to press.
pub const MOST: usize = 3;

/// What a block opens with: a fence tagged `next`, so a model writing code in
/// another fence cannot make one by accident, and an answer that quotes the
/// block as an example is read as the example it is.
pub const FENCE: &str = "```next";

/// The tag the fence carries, as the reader compares it.
const TAG: &str = "next";

/// The answer without its block, and the moves it named.
///
/// Only the last block counts, and only when nothing but blank lines follows
/// it: a block with prose after it is the model talking about moves rather
/// than offering them, and then the answer keeps its words -- a document that
/// happens to show the block still reads as the document.
pub fn split(answer: &str) -> (&str, Vec<String>) {
    match block(answer) {
        Some((start, _, moves)) => (answer[..start].trim_end(), moves),
        None => (answer, Vec::new()),
    }
}

/// Where the block that ends the answer begins and ends, and what it names.
fn block(answer: &str) -> Option<(usize, usize, Vec<String>)> {
    // The last block that closed, as (where the fence line begins, where the
    // block ends, where its body ends).
    let mut found: Option<(usize, usize, usize)> = None;
    // The fence we are inside, if any, and where the one we are collecting
    // opened: a `next` block inside a `rust` block is a sample of one.
    let mut inside: Option<&str> = None;
    let mut opened = 0;
    let mut body = 0;
    let mut at = 0;
    for line in answer.split_inclusive('\n') {
        let said = line.trim();
        match inside {
            Some(tag) => {
                if said.starts_with("```") {
                    if tag == TAG {
                        // The closing line begins at `at`, so the body ends
                        // there: the fence is the frame, not the words.
                        found = Some((opened, at + line.len(), at));
                    }
                    inside = None;
                }
            }
            None => {
                if let Some(tag) = opens(said) {
                    inside = Some(tag);
                    opened = at;
                    body = at + line.len();
                }
            }
        }
        at += line.len();
    }
    // A block the answer never closed still names the moves: the model ran out
    // of words, not the human out of keys.
    if inside == Some(TAG) {
        found = Some((opened, answer.len(), answer.len()));
    }
    let (start, end, body_end) = found?;
    // Anything but blank lines after the block is the answer going on, and the
    // block was part of its prose.
    if !answer[end..].trim().is_empty() {
        return None;
    }
    let moves = moves_of(&answer[body.min(end)..body_end.min(end)])
        .into_iter()
        .take(MOST)
        .collect::<Vec<String>>();
    Some((start, end, moves))
}

/// The tag a fence line opens, if it opens one: `None` for the lines inside a
/// block that are not fences, and `Some("")` for a fence with no tag.
fn opens(said: &str) -> Option<&str> {
    let opened = said.strip_prefix("```")?;
    // A closing fence carries no tag, and neither does a tag written with a
    // space after the backticks.
    Some(opened.trim())
}

/// The moves a block's body names, one per line, with the marker taken off.
///
/// A block is read as one move per line whether the model numbered them or
/// not: the number is the order, and `1.` typed into the draft would be the
/// list syntax arriving as part of the sentence.
fn moves_of(body: &str) -> Vec<String> {
    body.lines()
        .map(markerless)
        .filter(|line| !line.is_empty())
        .collect()
}

/// One line of a block with its list marker taken off.
fn markerless(line: &str) -> String {
    let said = line.trim();
    let said = ["- ", "* ", "+ ", "> "]
        .iter()
        .find_map(|marker| said.strip_prefix(marker))
        .unwrap_or(said);
    // `1.` and `1)` alike.
    let digits = said.bytes().take_while(u8::is_ascii_digit).count();
    // `3 moves are left` is a sentence that begins with a number, not a marker:
    // the digits only count when a dot or a bracket follows them.
    if digits > 0
        && let Some(rest) = said[digits..].strip_prefix(['.', ')'])
    {
        return rest.trim().to_string();
    }
    said.trim().to_string()
}
