//! facts --- the one place that says what the loop tells the model about the
//! row it is working.
//!
//! These sentences used to be written where they were needed: the price beside
//! the tool output, the room in its own message, the "nothing changed" line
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
//! The gauges, and nothing else:
//!
//! - the room left: how much of the window's point the request is carrying.
//!   The point is `window * trigger`, and it is the only size in the system;
//! - how sober the row looks, and the one fact that made it say so. This is
//!   read from what the row has done, never from the effort sent to the
//!   endpoint: effort is a control, sobriety is an observation;
//! - whether the tree has changed, when it has not (an answer is words, and
//!   the tree is the fact);
//! - what the last few rows on this tree promised and spent.

use pearl_core::{Cost, Plan, tokens};

/// How much of the point a request may carry before the row is told to
/// converge on its own. The rest of the room is what a round of tool output
/// needs, and the human's trigger is what decides the point.
const TIP: f64 = 0.8;

/// The rounds without a change in the tree at which a row reads as tipsy, and
/// then as drunk.
const TIPSY_SINCE: usize = 4;
const DRUNK_SINCE: usize = 8;

/// The share of a row's own bill that is new, under which the row is reading
/// more than it is learning. Only read once a row is long enough for the
/// ratio to say anything: the first rounds always carry the request.
const THIN: f64 = 0.25;
const THIN_FROM: usize = 5;

/// The calls in one round under which the row is asking twice for what one
/// message could have asked for once.
const FEW_CALLS: usize = 1;
const SINGLE_CALLS: usize = 4;

/// How the row looks from the outside.
///
/// A word and the fact behind it, and nothing else: the loop has no bound to
/// enforce and no wall to build. A bound that stops work is a decision taken
/// away from the human and handed back as a keypress; a word is read by the
/// model that can still do something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sober {
    Sober,
    Tipsy,
    Drunk,
}

impl Sober {
    pub fn as_str(self) -> &'static str {
        match self {
            Sober::Sober => "sober",
            Sober::Tipsy => "tipsy",
            Sober::Drunk => "drunk",
        }
    }
}

/// The page a round wrote to stand in for the rounds before it.
///
/// A page is the model's own account -- what the row has established, what it
/// tried, what is left -- and it replaces the summariser entirely: one call per
/// fold, written by the loop the request was already paying for, with no
/// fifteen hundred characters of head and five hundred of tail deciding which
/// half of a list survives. `None` when the round wrote no page, which is most
/// rounds.
pub fn carry(said: &str) -> Option<String> {
    let mut inside = false;
    let mut page = String::new();
    for line in said.lines() {
        if inside {
            if line.trim_start().starts_with("```") {
                let page = page.trim();
                return (!page.is_empty()).then(|| page.to_string());
            }
            page.push_str(line);
            page.push('\n');
        } else if opens_a_page(line) {
            inside = true;
        }
    }
    None
}

/// Whether the line is the fence that opens a page.
fn opens_a_page(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("```")
        .is_some_and(|tag| tag.trim() == "carry")
}

/// The round's words with the page taken out.
///
/// A round may answer and fold in the same message: the block is the page the
/// next request carries, and what the human reads is what is left of the
/// answer beside it (ADR 68). A page alone leaves nothing, which is how the
/// loop knows the row has folded and not yet answered.
pub fn without_page(said: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in said.lines() {
        if inside {
            if line.trim_start().starts_with("```") {
                inside = false;
            }
            continue;
        }
        if opens_a_page(line) {
            inside = true;
            continue;
        }
        out.push(line);
    }
    out.join("\n").trim().to_string()
}

/// Whether the round's words carry a tool call the wire did not.
///
/// A provider can leak its own call syntax into `content` instead of the
/// `tool_calls` field: the fullwidth-pipe dump a chat template writes, the
/// `<|tool▁calls|>` of another, `antml:invoke` of a third. The wire carried no
/// call, so nothing ran and nothing was written, and the dump is all the round
/// has said -- a call that never happened, in words nobody can read.
///
/// The test is on the spelling, not on the intent: a round that also carried a
/// real call is a round that acted, and the words beside it are its own. This
/// only asks whether a fence a template would write is in the text at all.
pub fn words_carry_a_call(said: &str) -> bool {
    said.lines().any(|line| {
        let line = line.trim();
        !line.is_empty()
            && (NAMED.iter().any(|needle| line.contains(needle)) || in_pipe_fences(line))
    })
}

/// The markers whose spelling is a call however the leak opened: a name and a
/// parameter, a function-call tag, a tool block in brackets.
const NAMED: &[&str] = &[
    "antml:",
    "invoke name=",
    "parameter name=",
    "<function_calls",
    "[TOOL_CALLS]",
];

/// Whether the line is fenced in the pipes a chat template writes: two
/// fullwidth pipes, or a `<|` and the `|>` that closes it.
fn in_pipe_fences(line: &str) -> bool {
    line.matches("｜｜").count() >= 2
        || line
            .find("<|")
            .is_some_and(|at| line[at + 2..].contains("|>"))
}

/// What a round is told when its words carried a call the wire did not.
///
/// The words are logged and read, so the correction names what happened to
/// them rather than saying the answer was wrong: the call did not run, and the
/// row still has the tool if it meant to use it.
pub fn call_in_words() -> String {
    String::from(
        "[a tool call written in words does not run: this round's content carried call markup \
         and the wire carried no call, so nothing happened and nothing changed. Ask for what you \
         need with a tool call, or answer in words]",
    )
}

/// Why a row stopped: the model kept answering in markup, so there is no
/// answer to read and no work to point at.
pub fn never_words(rounds: usize) -> String {
    format!(
        "the model answered in call markup, not words ({rounds} rounds in a row): the calls it \
         wrote did not run and nothing was changed"
    )
}

/// The line a page must carry: what the rows on this line promised and have
/// not done, or `still owed: none`.
///
/// A page covers every entry before it, answers included, so a page that says
/// only what it did throws away what anybody promised. The mechanism asks for
/// the line and refuses a page without it, so the obligation is not a hope that
/// the model remembers to be thorough.
pub const OWED: &str = "still owed:";

/// Whether a page says what is still owed.
pub fn carries_the_owed(page: &str) -> bool {
    page.lines().any(|line| {
        let line = line
            .trim_start()
            .trim_start_matches(['*', '-', '#', '`', ' '])
            .trim_start();
        line.to_lowercase().starts_with(OWED)
    })
}

/// What a row is told when its page was not taken for lacking the line.
pub fn page_without_the_owed() -> String {
    String::from(
        "[the page you wrote was not taken: it does not say what is still owed. Write the carry \
         block again with a line that starts `still owed:` -- what the rows on this line promised \
         and has not been done, or `still owed: none`]",
    )
}

/// The words a row is given when the window fills and it has written no page.
///
/// The room line asks every round; this is the round where the endpoint has
/// already refused, so the ask is not advice about a window that might fill
/// later. It is the one message the loop pushes that the model did not write.
pub fn page_needed() -> String {
    String::from(
        "[the window is full and there is no page. Write the carry block now -- what this row \
         has established, what it tried and what it learned, what is left -- and nothing else, \
         because the rounds before it are about to be replaced by it]",
    )
}

/// The correction a row gets when its first answer did not price the work.
///
/// This is not a gate on the estimate: a row that misses its number still
/// runs. It is a retry on the missing promise, because a price written after
/// the tools have run is a report, not an estimate.
pub fn plan_needed() -> String {
    String::from(
        "[the row has not priced itself: the first answer had no plan block and no tool has \
         run because of this correction. Answer once more with one sentence and a plan block \
         naming rounds, tokens and minutes, then do the work. Tokens are the whole row's bill, \
         not one request: every round re-sends the conversation]",
    )
}

/// The line a request carries when the window refused it and rounds were left
/// out to make it fit.
pub fn left_out(rounds: usize) -> String {
    format!(
        "[the window would not take this conversation: {rounds} of the oldest turns were left \
         out of this request. The log keeps them, so read any of it again rather than guessing \
         at what it said]"
    )
}

/// What a settled row leaves for the row after it: the answer is what the human
/// reads, and this is what the next row needs -- what the row promised, what it
/// was billed, and whether the tree it was asked about moved. It is short on
/// purpose: it stands in for every round of the row in every later request of
/// the line, so its size is what a line of work pays for its history.
pub fn handover(node: &pearl_core::Node, stopped: Option<&str>) -> String {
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
    let minutes = if plan.minutes == 0 {
        String::from("?")
    } else {
        format!(
            "{:.1}x",
            cost.ms as f64 / 60_000.0 / f64::from(plan.minutes)
        )
    };
    format!(
        "rounds {}, tokens {}, minutes {}",
        ratio(cost.rounds, plan.rounds),
        ratio(cost.up, plan.tokens),
        minutes
    )
}

/// Everything the row knows about itself at the moment a round begins.
pub struct Row<'a> {
    /// The round about to run, counted from the start of this stretch's row.
    pub round: usize,
    /// The weight the last request carried, in tokens.
    pub carried: u32,
    /// The point past which the carry is asked for, in tokens.
    pub point: u32,
    /// Whether the tree differs from how the row found it.
    pub changed: bool,
    /// Rounds since the tree last moved, this stretch.
    pub since: usize,
    /// Tool calls in the round before this one.
    pub calls: usize,
    /// The share of this row's own bill that was new, 0..1.
    pub fresh: f64,
    /// The last few rows on this tree, oldest first: what each was called,
    /// how it ended (`None` when it finished), what it promised, and what it
    /// was billed.
    pub ledger: &'a [(String, Option<&'static str>, Plan, Cost)],
    /// The last few settled rows, priced or not. The ledger can only compare
    /// rows that wrote a price; the anchor reads every bill, because a row
    /// that answered in words still cost what it cost.
    pub settled: &'a [(String, Option<&'static str>, Option<Plan>, Cost)],
    /// Whether this round is the one retry after an unpriced first answer.
    /// The anchor belongs to the round that writes the price, and a retry is
    /// still that round even though its counter says two.
    pub price_owed: bool,
    /// Whether the last page this row wrote was refused, and why it has not
    /// been told yet.
    pub refused: bool,
    /// Whether the last page the row wrote had nothing to stand in for,
    /// because everything in the request was still readable (ADR 75).
    pub covered_nothing: bool,
}

/// How sober the row looks, and the fact that says so.
///
/// The thresholds are magic numbers, and they are magic numbers on purpose:
/// they are the experience of watching rows wander, and they are written in
/// this one place so the next person can argue with them instead of hunting
/// them across the loop. Nothing here stops a row and nothing here changes the
/// effort sent to the endpoint -- a row that is drunk is still the one who
/// knows what it was asked.
pub fn sober(row: &Row<'_>) -> (Sober, String) {
    if row.since >= DRUNK_SINCE {
        return (
            Sober::Drunk,
            format!(
                "[the loop reads drunk: {} rounds in a row have changed nothing in the tree. \
                 Write the answer now, in words, with no tool calls -- what is missing is a \
                 change, and another look is not one]",
                row.since
            ),
        );
    }
    if row.since >= TIPSY_SINCE {
        return (
            Sober::Tipsy,
            format!(
                "[the loop reads tipsy: {} rounds in a row have changed nothing in the tree. \
                 Either write the answer from what you have, or make the change]",
                row.since
            ),
        );
    }
    if row.round >= THIN_FROM && row.fresh < THIN {
        return (
            Sober::Tipsy,
            format!(
                "[the loop reads tipsy: only {:.0}% of this row's {} is new -- the rest is the \
                 same conversation re-sent. Make the change, or answer, rather than read it \
                 again]",
                row.fresh * 100.0,
                tokens(row.carried.max(1))
            ),
        );
    }
    if row.calls >= SINGLE_CALLS && row.calls <= FEW_CALLS {
        return (Sober::Sober, String::new());
    }
    (Sober::Sober, String::new())
}

/// The words a round begins with.
pub fn row(row: &Row<'_>) -> String {
    let mut said = Vec::new();
    if row.round > 1 || row.point > 0 {
        said.push(room(row));
    }
    if row.round > 1 && !row.changed {
        said.push(String::from(
            "[the tree has not changed since this row began: what the request asked for is not \
             on disk]",
        ));
    }
    let (sober, because) = sober(row);
    if sober != Sober::Sober && !because.is_empty() {
        said.push(because);
    }
    if row.refused {
        said.push(page_without_the_owed());
    }
    if row.covered_nothing {
        said.push(String::from(
            "[the page you wrote was not taken: everything it would have covered is still in \
             this request, so the page replaces nothing -- answer the request, and fold only \
             when your own older work is worth less than the room it takes]",
        ));
    }
    if !row.ledger.is_empty() {
        said.push(ledger(row.ledger));
    }
    // The anchor is a fact for the round that writes the price. A retry is
    // still that round even though the counter moved: the first answer had
    // no plan, so the second one has to price from the same starting point.
    if (row.round == 1 || row.price_owed) && !row.settled.is_empty() {
        said.push(price_anchor(row.settled));
    }
    said.join("\n")
}

/// How much room is left, said as a share and as numbers: the one size the
/// system still has, so the model can see the wall before it is against it.
fn room(row: &Row<'_>) -> String {
    if row.point == 0 {
        return String::new();
    }
    let share = row.carried as f64 / row.point as f64;
    if share >= TIP {
        format!(
            "[the room: {:.0}% of the point, {} of {}. Fold now: write the carry block -- what \
             this row has established, what it tried and what it learned, and a line that starts \
             `still owed:` for what any row on this line promised and has not done, or \
             `still owed: none`. The rounds before the page will be replaced by it]",
            share * 100.0,
            tokens(row.carried),
            tokens(row.point)
        )
    } else {
        format!(
            "[the room: {:.0}% of the point, {} of {}]",
            share * 100.0,
            tokens(row.carried),
            tokens(row.point)
        )
    }
}

/// What this tree's rows promised, what they spent, and whose they were.
///
/// A distribution and not an opinion: pairs of numbers the model cannot
/// reason its way around, at the moment it is choosing its own. The cost is
/// one line, and it is the same line this row will join when it settles.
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

/// The price the rows before this one actually paid, in the units a promise
/// is written in.
///
/// The ledger says how far each row missed; a quotient does not tell the next
/// row what number to write. Rows under-price themselves by naming a few
/// rounds and one request's weight, while the bill is every round re-sent, so
/// the anchor names three things a model can copy: the rounds the last rows
/// ran, the weight of one of those rounds, and the whole-row total. The miss
/// is said as a multiplier too, because a row that names two rounds and runs
/// six has to learn to move its own first instinct, not just read a bill.
/// Medians keep one wild row from setting the price for everyone after it.
pub fn price_anchor(rows: &[(String, Option<&'static str>, Option<Plan>, Cost)]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let mut ran: Vec<u32> = rows.iter().map(|(_, _, _, c)| c.rounds).collect();
    let mut each: Vec<u32> = rows
        .iter()
        .map(|(_, _, _, c)| c.up / c.rounds.max(1))
        .collect();
    let mut whole: Vec<u32> = rows.iter().map(|(_, _, _, c)| c.up).collect();
    let mut priced: Vec<u32> = rows
        .iter()
        .filter_map(|(_, _, p, _)| p.filter(|p| p.rounds > 0))
        .map(|p| p.rounds)
        .collect();
    let mut missed: Vec<f64> = rows
        .iter()
        .filter_map(|(_, _, p, c)| {
            p.filter(|p| p.rounds > 0 && c.rounds > 0)
                .map(|p| f64::from(c.rounds) / f64::from(p.rounds))
        })
        .collect();
    // The log has rows that promised six minutes and took one. The ledger
    // says how far rounds and tokens missed; without the clock the next row
    // can only guess at the third number it has to write. Rows whose clock
    // never reached a minute say nothing about minutes: a quotient from a
    // start/stop reading of zero is not a measurement.
    let mut clocks: Vec<u32> = rows
        .iter()
        .map(|(_, _, _, c)| (c.ms / 60_000) as u32)
        .collect();
    let clock = if clocks.iter().any(|m| *m > 0) {
        format!(", {}m on the clock", median(&mut clocks))
    } else {
        String::new()
    };
    let mut priced_minutes: Vec<u32> = rows
        .iter()
        .filter_map(|(_, _, p, _)| p.filter(|p| p.minutes > 0).map(|p| p.minutes))
        .collect();
    let mut missed_minutes: Vec<f64> = rows
        .iter()
        .filter_map(|(_, _, p, c)| {
            p.filter(|p| p.minutes > 0 && c.ms >= 60_000)
                .map(|p| c.ms as f64 / 60_000.0 / f64::from(p.minutes))
        })
        .collect();
    let correction = if missed.is_empty() {
        String::new()
    } else {
        let named = if priced_minutes.is_empty() || missed_minutes.is_empty() {
            format!("{} rounds", median(&mut priced))
        } else {
            format!(
                "{} rounds and {} min",
                median(&mut priced),
                median(&mut priced_minutes)
            )
        };
        let ran = if missed_minutes.is_empty() {
            format!("{:.1}x that", median_f(&mut missed))
        } else {
            format!(
                "{:.1}x rounds and {:.1}x minutes that",
                median_f(&mut missed),
                median_f(&mut missed_minutes)
            )
        };
        format!("; their prices named {named} and ran {ran}")
    };
    format!(
        "[price anchor: the last {} rows ran {} rounds, {} tokens a round and {} tokens the whole row{}{}. Price the whole row: each round re-sends the conversation.]",
        rows.len(),
        median(&mut ran),
        tokens(median(&mut each)),
        tokens(median(&mut whole)),
        clock,
        correction
    )
}

/// The middle of a sample, with an even count split down the middle.
fn median(values: &mut [u32]) -> u32 {
    values.sort_unstable();
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        values[mid - 1].saturating_add(values[mid]) / 2
    }
}

fn median_f(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

/// What a row's first message is for while the gate on it is still written:
/// kept until the estimate path is rebuilt around the carry.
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
