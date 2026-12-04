//! Stories for the outputs a request carries: the newest ones whole, the
//! older ones a line saying what was there, and the log holding all of them.

use pearl_log::{Budget, Entry, Fold, Role, fold_results};
use rstest::rstest;

/// A night of shell work: `count` rounds, each asking for one command and
/// getting `bytes` of output back.
fn night(count: u64, bytes: usize) -> Vec<Entry> {
    let mut entries = Vec::new();
    for i in 0..count {
        let call = format!("c{i}");
        entries.push(Entry::asked(
            i * 2,
            format!("[{{\"id\":\"{call}\",\"name\":\"bash\"}}]"),
            "",
        ));
        entries.push(Entry::answered(
            i * 2 + 1,
            &call,
            format!("[op {i}] {}\n", "x".repeat(bytes)),
        ));
    }
    entries
}

/// The rule a fold point of `at` tokens follows, with the defaults the runner
/// hands it.
fn rule(at: u32) -> Fold {
    Fold::new(12, 16, at)
}

/// The projection as the log's own shape takes it: a tool message is an entry
/// that answers a call, its address is its sequence number, and its content is
/// the output.
fn fold(entries: &mut [Entry], at: u32) -> usize {
    fold_results(
        entries,
        |e| {
            (e.role == Role::Tool && e.call.is_some())
                .then(|| (Some(e.seq), e.content.as_str()))
        },
        |e| &mut e.content,
        &rule(at),
    )
    .folded
}

/// The tool outputs in a view, in order.
fn outputs(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .filter(|e| e.role == Role::Tool)
        .map(|e| e.content.as_str())
        .collect()
}

#[rstest]
fn given_a_night_of_shell_work_when_the_request_is_built_then_the_older_outputs_are_a_line_and_the_newest_are_whole()
 {
    let mut entries = night(40, 2_000);
    let folded = fold(&mut entries, 48_000);
    // Twenty-eight are older than the twelve kept; one whole group of sixteen
    // has gone by, so sixteen are a line and the rest wait for the next group.
    assert_eq!(folded, 16);
    let shown = outputs(&entries);
    assert_eq!(shown.len(), 40);
    assert!(
        shown[0].starts_with("[folded:"),
        "the oldest output was carried whole: {}",
        shown[0]
    );
    assert!(
        shown[0].contains("2008 bytes"),
        "the line says how much was there: {}",
        shown[0]
    );
    assert!(
        shown[0].contains("[op 0]"),
        "the line keeps the handle it had"
    );
    // The address is what makes the line askable again (ADR 79).
    assert!(
        shown[0].contains("[seq 1]"),
        "the line says where the whole of it is: {}",
        shown[0]
    );
    assert!(shown[15].starts_with("[folded:"));
    // Everything past the line is the work in hand and is read as it was.
    assert!(shown[16].contains(&"x".repeat(2_000)));
    assert!(shown[39].contains(&"x".repeat(2_000)));
    // Every call is still answered: a stub is a shorter answer, not a
    // missing one, and an endpoint refuses a question left open.
    for e in entries.iter().filter(|e| e.role == Role::Tool) {
        assert!(e.call.is_some());
    }
}

#[rstest]
fn given_a_request_one_output_longer_when_it_is_built_then_the_older_outputs_read_exactly_as_they_did()
 {
    // The prefix a cache is paid for has to be the same bytes twice running.
    // A fold line that moved with every round would rewrite the middle of the
    // conversation each time and make the whole tail a miss.
    let mut before = night(40, 2_000);
    fold(&mut before, 48_000);
    let mut after = night(41, 2_000);
    fold(&mut after, 48_000);
    let was = outputs(&before);
    let now = outputs(&after);
    for (i, old) in was.iter().enumerate() {
        assert_eq!(*old, now[i], "output {i} changed under the cache");
    }
}

#[rstest]
fn given_an_output_of_one_line_when_the_request_is_built_then_it_is_kept_whole() {
    // A stub is longer than an acknowledgement. Folding `ok` would spend
    // tokens to say less.
    let mut entries = night(40, 2_000);
    for e in entries.iter_mut().filter(|e| e.role == Role::Tool) {
        if e.content.contains("[op 0]") {
            e.content = "[op 0] ok".to_string();
        }
    }
    fold(&mut entries, 48_000);
    assert_eq!(outputs(&entries)[0], "[op 0] ok");
}

#[rstest]
fn given_a_night_of_shell_work_when_the_log_is_read_back_then_every_output_is_still_whole() {
    // The projection is over a copy. The file is the record, and a human
    // reading it back finds what the command actually printed.
    let entries = night(40, 2_000);
    let mut shown = entries.clone();
    fold(&mut shown, 48_000);
    assert!(outputs(&shown)[0].starts_with("[folded:"));
    assert!(outputs(&entries)[0].contains(&"x".repeat(2_000)));
}

#[rstest]
fn given_twelve_outputs_too_big_for_the_tail_when_the_request_is_built_then_the_tail_is_bounded_by_weight()
 {
    // A count of twelve is not a size. Twelve outputs of forty kilobytes is a
    // tail bigger than the fold point it was folded at, and that is the request
    // that gets refused for length and loses its oldest rounds to the fallback.
    // The budget is what the count could not say.
    let mut entries = night(40, 40_000);
    let at = 48_000;
    let folded = fold_results(
        &mut entries,
        |e| {
            (e.role == Role::Tool && e.call.is_some())
                .then(|| (Some(e.seq), e.content.as_str()))
        },
        |e| &mut e.content,
        &rule(at),
    );
    assert!(
        folded.whole < 12,
        "twelve forty-kilobyte outputs were carried whole: {}",
        folded.whole
    );
    assert!(
        folded.carried <= Budget::of(at).tokens(),
        "the tail weighs {} against a budget of {}",
        folded.carried,
        Budget::of(at).tokens()
    );
    // The budget bounds the tail; it never takes away the output just asked
    // for. A round shown a stub of what it just ran has nothing to answer from.
    let shown = outputs(&entries);
    assert!(shown[39].contains(&"x".repeat(40_000)));
}

#[rstest]
fn given_one_output_of_its_own_when_the_request_is_built_then_it_is_carried_though_the_budget_cannot_hold_it()
 {
    // The newest output is carried whatever it weighs: the alternative is a
    // request whose last word about the last command is a line describing it.
    let mut entries = night(1, 200_000);
    let folded = fold_results(
        &mut entries,
        |e| {
            (e.role == Role::Tool && e.call.is_some())
                .then(|| (Some(e.seq), e.content.as_str()))
        },
        |e| &mut e.content,
        &Fold::new(12, 16, 4_000),
    );
    assert_eq!(folded.whole, 1);
    assert_eq!(folded.folded, 0);
    assert!(outputs(&entries)[0].contains(&"x".repeat(200_000)));
}

#[rstest]
fn given_no_address_when_an_output_is_folded_then_the_line_says_what_was_there_and_no_more() {
    // A projection over messages that are not the log's own records -- a
    // child's replay, a request built from memory -- has nothing to point at,
    // and a line that invented a number would send the reader to the wrong one.
    let mut entries = night(40, 2_000);
    let folded = fold_results(
        &mut entries,
        |e| {
            (e.role == Role::Tool && e.call.is_some())
                .then(|| (None, e.content.as_str()))
        },
        |e| &mut e.content,
        &rule(48_000),
    );
    assert!(folded.folded > 0);
    let shown = outputs(&entries);
    assert!(shown[0].starts_with("[folded:"));
    assert!(
        !shown[0].contains("[seq"),
        "a line with no address named one: {}",
        shown[0]
    );
}
