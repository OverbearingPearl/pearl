//! plan --- what a row says its work will cost, before it spends it.
//!
//! A request is a sentence, and its price is not in the sentence: "move the
//! cursor mark" is one edit in one file, and "make it look right" can be an
//! afternoon. The row that reads the request can tell which it is, roughly,
//! and the first moment the human can say whether they want to pay for it is
//! before anything is spent rather than after a wall has stopped a run.
//!
//! So the first message of a row is the estimate, and two decisions are read
//! out of it: whether the work starts at once or waits for one key, and how
//! far the rounds have got against what was promised. The second is what lets
//! a loop converge on its own instead of being stopped and asked -- a number
//! it can read every round beats a wall the human has to press their way
//! through.

use std::fmt;

/// What a row says its work will cost.
///
/// Rounds and minutes are what the human feels; tokens are what they pay. The
/// three are kept together because an estimate of one is not an estimate: a
/// run can be short and expensive (a wide window re-sent twice) or long and
/// cheap (a hundred rounds of one file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub rounds: u32,
    pub tokens: u32,
    pub minutes: u32,
}

impl Plan {
    pub fn new(rounds: u32, tokens: u32, minutes: u32) -> Self {
        Self {
            rounds,
            tokens,
            minutes,
        }
    }

    /// The estimate a row's first answer carries, if it carries one at all.
    ///
    /// The block is fenced and named so that it can be read without guessing
    /// at prose: a line ```plan, three lines of price, then a closing fence.
    /// A number says what it counts, in either order -- `rounds: 2` and
    /// `2 rounds` are the same sentence to a person, and the first model to
    /// write a price here wrote the second, so the reader takes both. The three
    /// may share a line, because one did: `rounds: 3, tokens: 25k, minutes: 3`
    /// is how a row wrote its price while the reader was taking one pair per
    /// line, and the row settled unpriced. Anything else on those lines is
    /// ignored, and a block missing a number is no estimate: half a price is
    /// not a price the human can decide on.
    pub fn parse(text: &str) -> Option<Self> {
        let mut inside = false;
        let mut rounds = None;
        let mut tokens = None;
        let mut minutes = None;
        for line in text.lines() {
            let line = line.trim();
            if !inside {
                if line == "```plan" || line.starts_with("```plan ") {
                    inside = true;
                }
                continue;
            }
            if line.starts_with("```") {
                break;
            }
            // A pair is a number and the word that counts it, in either
            // order, and a line may hold all three: `rounds: 3, tokens: 25k,
            // minutes: 3` is how one row wrote its price, and a reader that
            // took one pair per line read that as prose and settled the row
            // unpriced. So the numbers are paired as they arrive, and a word
            // still waiting for its number keeps waiting until it comes.
            let mut last: Option<u32> = None;
            let mut wanting: Option<&str> = None;
            for word in line.split(|c: char| c == ':' || c.is_whitespace() || c == ',') {
                let word = word.trim().trim_end_matches('.');
                if word.is_empty() {
                    continue;
                }
                let kind = match word.to_ascii_lowercase().trim_end_matches('s') {
                    "round" => Some("round"),
                    "token" => Some("token"),
                    "minute" | "min" => Some("minute"),
                    _ => None,
                };
                let Some(word_kind) = kind else {
                    match count(word) {
                        Some(number) => match wanting.take() {
                            Some(kind) => {
                                said(kind, number, &mut rounds, &mut tokens, &mut minutes)
                            }
                            None => last = Some(number),
                        },
                        None => {}
                    }
                    continue;
                };
                match last.take() {
                    Some(number) => said(word_kind, number, &mut rounds, &mut tokens, &mut minutes),
                    None => wanting = Some(word_kind),
                }
            }
        }
        Some(Self::new(rounds?, tokens?, minutes?))
    }

    /// The three numbers in the room a round's line can spare:
    /// `2r/20.0k/1min`. The long form belongs on the report's promise line,
    /// where it is the whole of what is said; this one stands in the note
    /// column of a bill, where the words would push the bill off the glass.
    pub fn compact(&self) -> String {
        format!(
            "{}r/{}/{}min",
            self.rounds,
            crate::tokens(self.tokens),
            self.minutes
        )
    }
}

/// File one number under the thing it counts.
fn said(
    kind: &str,
    number: u32,
    rounds: &mut Option<u32>,
    tokens: &mut Option<u32>,
    minutes: &mut Option<u32>,
) {
    match kind {
        "round" => *rounds = Some(number),
        "token" => *tokens = Some(number),
        _ => *minutes = Some(number),
    }
}

/// A count as a person writes it: `12`, `60k`, `1,200`, `1_500`.
fn count(value: &str) -> Option<u32> {
    let word = value.split_whitespace().next()?.replace(['_', ','], "");
    let (digits, scale) = match word.chars().last()? {
        'k' | 'K' => (&word[..word.len() - 1], 1_000u32),
        'm' | 'M' => (&word[..word.len() - 1], 1_000_000u32),
        _ => (word.as_str(), 1u32),
    };
    let number: u32 = digits.parse().ok()?;
    number.checked_mul(scale)
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "~{} rounds, ~{} tokens, ~{} min",
            self.rounds,
            crate::tokens(self.tokens),
            self.minutes
        )
    }
}
