//! fold --- a projection over the log, never a rewrite of it.
//!
//! Folding does not edit the log. It produces a view: a summary of
//! the old entries plus the recent ones kept verbatim. The log on disk stays
//! whole, so a resume reads the real history and the projection is recomputed,
//! not trusted. The queue lives outside this entirely and is never folded.
//!
//! The summary is itself an entry, appended with the range it covers. That is
//! what makes folding resumable: a second process reads the log, sees the
//! summary and the range behind it, and shows the view without asking a model
//! to write the same summary again.

use crate::entry::{Coverage, Entry, Role};
use crate::tokens::Meter;

/// The entries a reader should see: the conversation the last launch began,
/// without what a fold entry later in the log stands in for. The log
/// itself is untouched.
pub fn view(entries: &[Entry]) -> Vec<Entry> {
    view_in(entries, None)
}

/// The entries one topic's conversation holds: its own, and the shared line.
///
/// The filter runs before coverage on purpose. A fold in one topic covers a
/// stretch of sequence numbers, and those numbers run across every topic in
/// the file, so asking what is covered first would let one topic's summary
/// swallow another topic's entries.
pub fn view_in(entries: &[Entry], topic: Option<&str>) -> Vec<Entry> {
    view_in_owned(entries, topic, &std::collections::HashMap::new())
}

/// The view of one topic, with each entry read where the task it was spoken for
/// sits now.
///
/// An entry belongs to a task, not to a folder: `owners` maps a task id to the
/// topic it is under at this moment, and the last word wins over the topic
/// stamped when the entry was written. Moving a finished task under another
/// topic therefore moves its record with it — the alternative is a
/// conversation that answers with entries it can no longer show.
pub fn view_in_owned(
    entries: &[Entry],
    topic: Option<&str>,
    owners: &std::collections::HashMap<String, String>,
) -> Vec<Entry> {
    view_in_owned_scoped(entries, topic, owners, None)
}

/// The view of one topic, limited to the rows a request may read.
///
/// `allowed` is the set of task ids at or above the row in hand on its own
/// line. A row written below it is a plan the human has not asked about yet,
/// and a row on another line is another conversation; neither belongs here.
pub fn view_in_owned_scoped(
    entries: &[Entry],
    topic: Option<&str>,
    owners: &std::collections::HashMap<String, String>,
    allowed: Option<&std::collections::HashSet<String>>,
) -> Vec<Entry> {
    // The roles a view drops are dropped before anything is copied. A night
    // of list snapshots is most of a long log, and copying them on the way to
    // throwing them away cost one question 48 MiB over a 21 MiB log.
    let entries: Vec<Entry> = entries
        .iter()
        .filter(|entry| {
            keeps(
                entry.role,
                entry.task.as_deref(),
                entry.topic.as_deref(),
                topic,
                owners,
                allowed,
            )
        })
        .cloned()
        .collect();
    view_of(&entries)
}

/// The topic a record is spoken for as the view reads it now: the topic its
/// task sits under at this moment, else the one it was written under.
///
/// `owners` is what makes moving a finished task under another topic move its
/// record with it, rather than leaving a conversation answering with entries it
/// can no longer show.
pub fn here(
    task: Option<&str>,
    topic: Option<&str>,
    owners: &std::collections::HashMap<String, String>,
) -> Option<String> {
    task.and_then(|task| owners.get(task).cloned())
        .or_else(|| topic.map(str::to_string))
}

/// Whether one record belongs in the view of `asked`.
///
/// This is the filter a streaming reader applies to a line before it decides
/// to hold it, so it is stated once here: a reader that skipped records and a
/// view that dropped them may not drift apart.
pub fn keeps(
    role: Role,
    task: Option<&str>,
    topic: Option<&str>,
    asked: Option<&str>,
    owners: &std::collections::HashMap<String, String>,
    allowed: Option<&std::collections::HashSet<String>>,
) -> bool {
    if NOT_MESSAGES.contains(&role) {
        return false;
    }
    // A summary is the line's, not the row's that happened to ask for it. The
    // stretch it stands in for was read before the row in hand existed, and a
    // later row is exactly who needs it; filtering it by the row in hand drops
    // the summary and the ranges it covers together, and the next request buys
    // the same summary a second time.
    let row = if role == Role::Fold {
        None
    } else {
        task.zip(allowed)
    };
    if row.is_some_and(|(task, allowed)| !allowed.contains(task)) {
        return false;
    }
    match (here(task, topic, owners), asked) {
        (Some(own), Some(topic)) => own == topic,
        // The shared line: entries that belong to no topic, and the reader
        // that asked for no topic either.
        (None, _) => true,
        (Some(_), None) => false,
    }
}

/// The ranges the log's summaries stand in for, gathered once.
///
/// Asking every entry to scan every other entry was quadratic in the length
/// of the run.
pub fn folds<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<(u64, Coverage)> {
    entries
        .into_iter()
        .filter_map(|e| e.covers.map(|c| (e.seq, c)))
        .collect()
}

/// Whether a summary later in the log stands in for the record at `seq`.
///
/// A summary counts only for records written before it: the fold was taken
/// over what existed then, and folds after it may cover a wider stretch.
pub fn covered(seq: u64, folds: &[(u64, Coverage)]) -> bool {
    // A summary covers what came before it, so `at > seq` is implied by
    // `seq <= last < at` and the test is the range alone.
    folds
        .iter()
        .any(|(_, c)| c.first <= seq && seq <= c.last)
}

/// The ranges a view's summaries stand in for, asked once per entry.
///
/// Asking `covered` per entry is a scan of every fold for every line, which is
/// the one cost in a read that grows with both numbers at once: a night of
/// work folds a hundred times, and the log it folded is tens of thousands of
/// lines. Built once, the same question is a binary search.
#[derive(Debug, Default, Clone)]
pub struct Covered {
    /// Sorted by `first`, disjoint, and merged where they touch.
    ranges: Vec<(u64, u64)>,
}

impl Covered {
    /// Build from the folds a skim found, in any order.
    pub fn of(folds: &[(u64, Coverage)]) -> Self {
        let mut ranges: Vec<(u64, u64)> = folds.iter().map(|(_, c)| (c.first, c.last)).collect();
        ranges.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
        for (first, last) in ranges {
            match merged.last_mut() {
                // Overlapping or touching: one range covers both.
                Some(open) if first <= open.1.saturating_add(1) => {
                    open.1 = open.1.max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        Self { ranges: merged }
    }

    /// Whether a summary already stands in for this record.
    pub fn holds(&self, seq: u64) -> bool {
        // The last range that starts at or before `seq`, if any, decides it.
        let at = self.ranges.partition_point(|(first, _)| *first <= seq);
        at > 0 && seq <= self.ranges[at - 1].1
    }

    /// How many ranges there are, after merging.
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
}

/// The roles no view carries: the human's list and the keys they pressed are
/// the surface's state, never a message (ADR 29). Named once so the reader that
/// skips them and the view that drops them cannot drift apart.
pub const NOT_MESSAGES: &[Role] = &[Role::Queue, Role::Bill, Role::Usage];

fn view_of(entries: &[Entry]) -> Vec<Entry> {
    // A queue snapshot is not a message and not a token: it is the human's
    // list, read by the surface rather than by the model (ADR 29).
    let entries = conversation(entries);
    let kept: Vec<&Entry> = entries
        .iter()
        .filter(|entry| !NOT_MESSAGES.contains(&entry.role))
        .collect();
    let folds = folds(kept.iter().copied());
    let gone = Covered::of(&folds);
    let mut shown: Vec<Entry> = kept
        .iter()
        .filter(|e| !gone.holds(e.seq))
        .map(|e| (*e).clone())
        .collect();
    // A summary stands where the range it covers stood, not where it was
    // appended: appending happens at the end, which would put the old entries'
    // digest after the new ones it is supposed to come before.
    shown.sort_by_key(Entry::accounts_from);
    shown
}

/// The stretch of the log the last launch began.
///
/// A log is every run in a directory, and a request is one
/// conversation. A log written before the launch mark existed has no marker of
/// where a run started, so it is the conversation it holds.
fn conversation(entries: &[Entry]) -> &[Entry] {
    match entries.iter().rposition(|e| e.role == Role::Launch) {
        Some(at) => &entries[at + 1..],
        None => entries,
    }
}

/// The most of a folded output's first line that is kept. A shell result
/// opens with the operation's handle, which is how the model asks to undo it;
/// the rest of that line is the output itself.
const HEAD_CHARS: usize = 60;

/// Below this an output is cheaper to carry than to describe.
const KEEP_BYTES: usize = 200;

/// The share of the fold point the work in hand may weigh.
///
/// Without a weight the tail is bounded by a count alone, and a count is not a
/// size: twelve outputs of forty kilobytes each is a tail bigger than the fold
/// point, so the fold buys nothing, the request is refused for length, and the
/// fallback drops whole rounds from the front -- the one path in which a
/// request really loses words. A quarter is the largest share that still leaves
/// the folded conversation visibly smaller than the point it was folded at.
const TAIL_SHARE: u32 = 4;

/// The least the work in hand may weigh, so a small window still carries the
/// output it has just asked for.
const TAIL_FLOOR: u32 = 1_000;

/// What the tail of a request may weigh, in the meter's scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    tokens: u32,
}

impl Budget {
    /// The allowance that follows from a fold point.
    pub fn of(at: u32) -> Self {
        Self {
            tokens: (at / TAIL_SHARE).max(TAIL_FLOOR),
        }
    }

    /// How much the newest outputs, carried whole, may weigh between them.
    pub fn tokens(&self) -> u32 {
        self.tokens
    }
}

/// The rule one fold follows: how many outputs the work in hand may hold, how
/// often the line it leaves them above may move, and what that tail may weigh.
///
/// These three numbers are one decision and are kept in one place for that
/// reason. The line position is priced in cache misses -- bytes before it are
/// the prefix an endpoint charges a tenth for, so it moves once every `step`
/// rounds and not once a round. The tail is not priced that way at all: it sits
/// after the line, where every round writes new bytes, so trimming it costs no
/// hit and can be decided afresh on each request. Splitting the same three
/// numbers between this crate and its callers is what let a tail be bounded by
/// a count while nothing bounded it by a weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fold {
    keep: usize,
    step: usize,
    tail: Budget,
    meter: Meter,
}

impl Fold {
    /// The rule for a conversation folded at `at`, in the meter's scale.
    pub fn new(keep: usize, step: usize, at: u32) -> Self {
        Self {
            keep,
            step: step.max(1),
            tail: Budget::of(at),
            meter: Meter::new(),
        }
    }

    /// The same rule, weighed in the provider's scale rather than in
    /// characters: a budget in tokens is only a budget if the count is in
    /// tokens.
    pub fn metered(mut self, meter: Meter) -> Self {
        self.meter = meter;
        self
    }

    /// What the work in hand may weigh.
    pub fn tail(&self) -> Budget {
        self.tail
    }
}

/// What one fold did: how many outputs it shortened, and what it left whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Folded {
    /// How many outputs became a line.
    pub folded: usize,
    /// How many of the newest were carried whole.
    pub whole: usize,
    /// What those carried whole weigh, in the meter's scale.
    pub carried: u32,
}

/// Shorten the older outputs in a conversation to a line saying what was
/// there.
///
/// The newest outputs are carried whole, as many as the tail budget allows and
/// never more than `keep`: they are the work in hand, and a round that cannot
/// be shown the output it has just asked for has nothing to answer from. Of the
/// older ones only whole groups of `step` are folded, so the line they are
/// folded at moves once every `step` rounds instead of every round -- that is
/// what a prefix cache is paid for, and a line that moved every round would
/// rewrite the middle of the conversation and make everything after it a miss.
///
/// `part` answers, for one message, whether it is an output at all, what it
/// weighs, and where the whole of it can be asked for again (ADR 79); `text`
/// reaches the one field that changes. The conversation is a copy either way:
/// the log keeps every output whole, and a human reading the file finds what
/// the command actually printed (ADR 7).
pub fn fold_results<T>(
    messages: &mut [T],
    part: impl Fn(&T) -> Option<(Option<u64>, &str)>,
    text: impl Fn(&mut T) -> &mut String,
    fold: &Fold,
) -> Folded {
    // Read once, then write: a budget cannot be spent before it is known what
    // everything in the tail weighs, and reading is what this pass is for.
    let mut found: Vec<(usize, u32, Option<u64>)> = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        if let Some((address, body)) = part(message) {
            found.push((at, fold.meter.tokens(body), address));
        }
    }
    // The work in hand: the newest outputs, whole, while the budget allows.
    // Walking from the newest keeps the tail contiguous, which is what makes
    // the fold line a line rather than a scatter of holes.
    let mut whole = 0usize;
    let mut carried = 0u32;
    for (_, weight, _) in found.iter().rev() {
        if whole >= fold.keep {
            break;
        }
        // The newest output is carried whatever it weighs. The budget bounds
        // the tail; it does not take away the answer to the question just
        // asked, and a stub of it is what an endpoint would refuse to answer.
        if whole > 0 && carried.saturating_add(*weight) > fold.tail.tokens() {
            break;
        }
        carried = carried.saturating_add(*weight);
        whole += 1;
    }
    // Where the line sits. Two rules, and the larger wins.
    //
    // The first is the seam: of the outputs older than the work in hand, only
    // whole groups of `step` are folded, so the line moves once every `step`
    // rounds and the bytes before it stay the ones an endpoint has already
    // charged a tenth for.
    //
    // The second is the tail's weight. A tail over its budget is folded at
    // once, with no regard for the seam: a line that waited for the next group
    // would carry a request past the point it was folded at, and that request
    // is refused for length and loses its oldest rounds to the fallback. The
    // cache is not what this rule trades against, because the bytes it changes
    // are the ones just after the line, and the smaller the tail it leaves,
    // the smaller the miss it causes.
    let older = found.len().saturating_sub(whole);
    let group = older / fold.step * fold.step;
    let take = if whole < fold.keep { older } else { group };
    let mut folded = 0;
    for (at, _, address) in found.iter().take(take) {
        let body = text(&mut messages[*at]);
        if body.len() <= KEEP_BYTES {
            continue;
        }
        *body = stub(body, *address);
        folded += 1;
    }
    Folded {
        folded,
        whole,
        carried,
    }
}

/// What stands in for an output: how much was there, where the whole of it can
/// be asked for again, and the line it opened with. Derived from the output and
/// its address alone, so the same output always folds to the same bytes however
/// much later it is read.
fn stub(content: &str, address: Option<u64>) -> String {
    let lines = content.lines().count();
    let word = if lines == 1 { "line" } else { "lines" };
    let first = content.lines().next().unwrap_or_default();
    let mut head: String = first.chars().take(HEAD_CHARS).collect();
    if first.chars().count() > HEAD_CHARS {
        head.push('\u{2026}');
    }
    match address {
        Some(seq) => format!(
            "[folded: {} bytes, {lines} {word}] [seq {seq}] {head}",
            content.len()
        ),
        None => format!("[folded: {} bytes, {lines} {word}] {head}", content.len()),
    }
}
