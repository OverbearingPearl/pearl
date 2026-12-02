//! facts --- the one place that says what the loop tells the model about the
//! row it is working.
//!
//! These sentences used to be written where they were needed: the price beside
//! the tool output, the ceiling in its own message, the "nothing changed" line
//! stapled to the last result of a round. Each was right on its own and the set
//! was a patchwork -- a fact about the row could arrive in a tool result, in a
//! user message, or not at all, depending on which branch ran.
//!
//! The split that replaces it is one rule: **what is true of the row is
//! rebuilt every round from the row; what happened in the work is a message and
//! may be folded.** A fact is never stored in the stream, so a projection
//! cannot lose it, and there is one function to read when the question is "what
//! does the model know about this row".
//!
//! What a row is told:
//!
//! - the price it promised, against the rounds and tokens it has spent;
//! - that the tree has not changed, when it has not (an answer is words, and
//!   the tree is the fact);
//! - what the last few priced rows on this tree promised and spent, because a
//!   model that can read its predecessors' misses prices the next one better
//!   than one told to grade itself;
//! - the ceiling, on the round it is crossed.

use pearl_core::{Cost, Plan, tokens};

/// What a settled row leaves for the row after it: the answer is what the human
/// reads, and this is what the next row needs -- what the row promised, what it
/// was billed, and whether the tree it was asked about moved. It is short on
/// purpose: it stands in for every round of the row in every later request of
/// the line, so its size is what a line of work pays for its history.
pub fn handover(node: &pearl_core::TaskNode, stopped: Option<&str>) -> String {
    let moved = match node.changed {
        Some(0) => String::from("nothing in the tree changed"),
        Some(1) => String::from("one path changed"),
        Some(paths) => format!("{paths} paths changed"),
        None => String::from("the tree was not measured"),
    };
    let price = match node.plan {
        Some(plan) => format!("promised {plan}"),
        None => String::from("promised nothing"),
    };
    let where_it_stopped = match stopped.map(one_line) {
        Some(said) if !said.is_empty() => format!(", stopped: {said}"),
        _ => String::new(),
    };
    format!(
        "handed on: {} -- {moved}, {price}, spent {}r/{} up{where_it_stopped}",
        node.title,
        node.cost.rounds,
        tokens(node.cost.up),
    )
}

/// The first line of a reason, short enough to stand in a line that rides
/// every later request of the line.
fn one_line(said: &str) -> String {
    short(said, 160)
}

/// The first line of a title, cut at `width` characters: a row's name rides
/// every request of the lines after it, so it is cut to what identifies it.
fn short(said: &str, width: usize) -> String {
    let line = said.lines().next().unwrap_or_default().trim();
    match line.char_indices().nth(width) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line.to_string(),
    }
}

/// How far a bill came from the promise it was priced on.
///
/// The arithmetic is the part a model skips: told a pair of numbers it reads
/// them as two facts, and told the quotient it reads a miss. So the ratio is
/// computed here, once, for the row that has to price the next one.
fn off(plan: Plan, cost: Cost) -> String {
    fn ratio(spent: u32, promised: u32) -> String {
        if promised == 0 {
            return String::from("?");
        }
        format!("{:.1}x", spent as f64 / promised as f64)
    }
    format!(
        "rounds {}, tokens {}",
        ratio(cost.rounds, plan.rounds),
        ratio(cost.up, plan.tokens)
    )
}

/// Everything the row knows about itself at the moment a round begins.
pub struct Row<'a> {
    /// What the row said its work would cost, once it has said it.
    pub plan: Option<Plan>,
    /// The round about to run, counted from the start of this stretch's row.
    pub round: usize,
    /// Prompt tokens the row has paid so far, across stretches.
    pub paid: u32,
    /// The rounds this stretch's ceiling allows.
    pub ceiling: usize,
    /// The tokens this stretch's budget allows, or 0 for none.
    pub budget: u32,
    /// Whether this is the round that crossed the ceiling.
    pub at_ceiling: bool,
    /// Whether the tree differs from how the row found it.
    pub changed: bool,
    /// The last few priced rows on this tree, oldest first: what each was
    /// called, how it ended (`None` when it finished), what it promised, and
    /// what it was billed.
    pub ledger: &'a [(String, Option<&'static str>, Plan, Cost)],
}

/// The words a round begins with.
pub fn row(row: &Row<'_>) -> String {
    let mut said = Vec::new();
    if let Some(plan) = row.plan {
        said.push(progress(plan, row.round, row.paid));
    }
    if row.round > 1 && !row.changed {
        said.push(String::from(
            "[the tree has not changed since this row began: what the request asked for is not \
             on disk]",
        ));
    }
    if !row.ledger.is_empty() {
        said.push(ledger(row.ledger));
    }
    if row.at_ceiling {
        said.push(at_the_ceiling(row.round, row.paid, row.ceiling, row.budget));
    }
    said.join("\n")
}

/// What this tree's priced rows promised, what they spent, and whose they
/// were.
///
/// A distribution and not an opinion: five pairs of numbers the model cannot
/// reason its way around, at the moment it is choosing its own. The cost is
/// one line, and it is the same line this row will join when it settles.
///
/// Each pair says which row it belongs to, because a bill with no task on it
/// cannot be recalled: `~3r/45k -> 6r/37k` is a number, and the same number
/// beside "read the whole crate and change nothing" is a lesson the row can
/// apply to the request in front of it.
fn ledger(rows: &[(String, Option<&'static str>, Plan, Cost)]) -> String {
    let pairs: Vec<String> = rows
        .iter()
        .map(|(title, ending, plan, cost)| {
            let ended = match ending {
                Some(word) => format!(", {word}"),
                None => String::new(),
            };
            format!(
                "\"{}\" ~{}r/{} -> {}r/{} ({}{ended})",
                short(title, 40),
                plan.rounds,
                tokens(plan.tokens),
                cost.rounds,
                tokens(cost.up),
                off(*plan, *cost)
            )
        })
        .collect();
    let count = if rows.len() == 1 {
        String::from("the last row on this tree")
    } else {
        format!("the last {} rows on this tree", rows.len())
    };
    format!("[{count}, promised -> spent: {}]", pairs.join(", "))
}

/// How far the plan has run, said to the row every round.
///
/// This is the whole of the convergence pressure: a number the model can read,
/// against the number it promised, at the moment it is deciding what to do
/// next. A wall would say the same thing once, to the human, after the money
/// is spent -- and the press it asks for buys another stretch of the same
/// wandering. Past the plan the sentence stops being advice: the next message
/// is the change, or the reason there is none.
pub fn progress(plan: Plan, round: usize, paid: u32) -> String {
    if round as u32 > plan.rounds || paid > plan.tokens {
        format!(
            "[plan: {plan}; round {round} and {} billed are past it. The next message is the \
             change it names and what proves it, or one sentence naming what blocks it]",
            tokens(paid)
        )
    } else {
        format!(
            "[plan: {plan}; round {round} of {}, {} billed so far. Converge: the change it \
             names, and then stop]",
            plan.rounds,
            tokens(paid)
        )
    }
}

/// What a row is told when a stretch has run past its ceiling: the round is
/// bought, and what it can be spent on is words.
///
/// The stop that follows is the harness's, not a question for the human: a
/// model that asks for another tool after this line has been told what the
/// round is for, and the row says so on its line rather than in a prompt.
pub fn at_the_ceiling(rounds: usize, paid: u32, ceiling: usize, budget: u32) -> String {
    let _ = (ceiling, budget);
    format!(
        "[the ceiling: {rounds} rounds and {} billed. The next message must be the change the \
         request names, or one sentence naming what blocks it -- no tool calls, because a round \
         that asks for one ends this stretch]",
        tokens(paid),
    )
}

/// What a row's line says when the ceiling round asked for tools instead of
/// answering. The same shape as the notes beside it: what happened, what it
/// cost, and what the human's next key buys.
pub fn out_of_ceiling(rounds: usize, paid: u32, ceiling: usize, budget: u32) -> String {
    let bill = if budget > 0 {
        format!(
            ", {} of the stretch's budget of {}",
            tokens(paid),
            tokens(budget)
        )
    } else {
        String::new()
    };
    format!(
        "stopped: {rounds} rounds of tools against a ceiling of {ceiling}{bill} -- the round \
         before was asked for the change, and asked for tools instead; space gives it another \
         {ceiling}"
    )
}

/// What a row reads when its estimate is over the preset and it is waiting
/// for one key: the price, and nothing else the human has to work out.
pub fn priced(plan: Plan) -> String {
    format!("this looks like {plan} -- space runs it")
}

/// What a row reads after it has said its price: the estimate is taken, and
/// the next round is the work it names rather than another estimate.
pub fn plan_taken(plan: Option<Plan>) -> String {
    match plan {
        Some(plan) => format!(
            "[the plan is taken: {plan}. Now the work it names, and stop at the change it promised]"
        ),
        None => String::from(
            "[the plan is taken. Now the work it names, and stop at the change it promised]",
        ),
    }
}
