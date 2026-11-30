//! Stories for fold: a view over the log, priced in tokens.

use pearl_log::{
    Budget, Coverage, Covered, Entry, FoldSummary, Meter, Role, closing, estimate_text, project,
    split, view, view_in, view_in_owned,
};
use rstest::rstest;

/// A budget small enough that a handful of short entries can exceed it.
fn budget(keep_recent: usize, tail_tokens: u32) -> Budget {
    Budget {
        keep_recent,
        tail_tokens,
        min_fold_tokens: 1,
    }
}

fn user(seq: u64, text: impl Into<String>) -> Entry {
    Entry::new(seq, Role::User, text)
}

#[rstest]
fn given_chinese_text_when_estimated_then_a_character_counts_as_a_token() {
    // Four ideographs are four tokens, where len/4 would have said one.
    assert_eq!(estimate_text("你好世界"), 4);
    // Latin text is about a quarter of a character per token.
    assert_eq!(estimate_text("hello"), 2);
    assert_eq!(estimate_text(""), 0);
    // Mixed text counts each part on its own scale.
    assert_eq!(estimate_text("ok 你好"), 3);
}

#[rstest]
fn given_a_low_estimate_when_billed_then_the_meter_learns_the_scale() {
    let mut meter = Meter::new();
    assert_eq!(meter.tokens(&"x".repeat(8_000)), 2_000);
    // The provider billed four times what the character count predicted.
    meter.observe(2_000, 8_000);
    assert_eq!(meter.samples(), 1);
    assert_eq!(meter.tokens(&"x".repeat(8_000)), 8_000);
}

#[rstest]
fn given_a_request_too_small_to_measure_when_observed_then_the_meter_ignores_it() {
    let mut meter = Meter::new();
    // A billed figure under the calibration floor is prompt template, not a
    // reading of this conversation.
    meter.observe(100, 400);
    assert_eq!(meter.samples(), 0);
    assert_eq!(meter.weight(), 1.0);
}

#[rstest]
fn given_a_wild_sample_when_observed_then_the_weight_stays_inside_its_band() {
    let mut meter = Meter::new();
    meter.observe(2_000, 2_000 * 9);
    // Nine times is not this conversation: the sample is refused.
    assert_eq!(meter.samples(), 0);
    // Four times is accepted, and the published factor is clamped to its band.
    meter.observe(2_000, 8_000);
    assert_eq!(meter.weight(), 4.0);
}

#[rstest]
fn given_a_log_with_a_summary_when_viewed_then_the_covered_range_is_hidden_and_kept() {
    let log = vec![
        user(0, "first"),
        user(1, "second"),
        user(2, "third"),
        Entry::fold(3, "the first two, folded", Coverage { first: 0, last: 1 }),
    ];
    let shown = view(&log);
    assert_eq!(shown.len(), 2);
    // The summary stands at the head of the range it covers, not at the end
    // where it was appended: a digest of the first messages belongs before
    // them.
    assert_eq!(shown[0].role, Role::Fold);
    assert_eq!(shown[1].seq, 2);
    // The log is a record, not a draft: the folded entries are still in it.
    assert_eq!(log.len(), 4);
    assert_eq!(log[0].content, "first");
}

#[rstest]
fn given_a_full_log_when_split_then_the_tail_fits_the_budget() {
    let entries: Vec<Entry> = (0..10).map(|i| user(i, &format!("m{i}"))).collect();
    let meter = Meter::new();
    let cut = split(&entries, &budget(3, 5), &meter).unwrap();
    assert_eq!(cut.keep.len(), 5);
    assert_eq!(cut.keep[0].seq, 5);
    assert_eq!(cut.fold.len(), 5);
    assert_eq!(cut.coverage(), Some(Coverage { first: 0, last: 4 }));
}

#[rstest]
fn given_a_result_small_enough_when_split_then_the_tail_starts_at_a_user_message() {
    // The tool result would fit, but the call that produced it would not: a
    // result without its call is worse than a longer context, so the cut moves
    // forward until the kept tail begins at a message the model can answer.
    let long = "x".repeat(40);
    let entries = vec![
        user(0, "u0"),
        Entry::new(1, Role::Assistant, "a1"),
        user(2, "u2"),
        Entry::new(3, Role::Assistant, "calling a tool"),
        Entry::new(4, Role::Tool, &long),
        user(5, "u5"),
        Entry::new(6, Role::Assistant, "a6"),
    ];
    let meter = Meter::new();
    let cut = split(&entries, &budget(1, 12), &meter).unwrap();
    assert_eq!(cut.keep[0].role, Role::User);
    assert_eq!(cut.keep[0].seq, 5);
    // The result was folded with the call it answers, not away from it.
    assert_eq!(cut.fold.last().unwrap().seq, 4);
}

#[rstest]
fn given_a_prefix_below_the_minimum_when_split_then_nothing_is_folded() {
    let entries: Vec<Entry> = (0..6).map(|i| user(i, &format!("m{i}"))).collect();
    let meter = Meter::new();
    let strict = Budget {
        keep_recent: 2,
        tail_tokens: 2,
        min_fold_tokens: 2_000,
    };
    // Folding four one-token entries would cost a request to reclaim nothing.
    assert!(split(&entries, &strict, &meter).is_none());
}

#[rstest]
fn given_a_log_that_fits_when_split_then_nothing_is_folded() {
    let entries: Vec<Entry> = (0..3).map(|i| user(i, &format!("m{i}"))).collect();
    let meter = Meter::new();
    assert!(split(&entries, &budget(3, 8_000), &meter).is_none());
}

#[rstest]
fn given_a_summary_at_the_head_when_folded_again_then_the_range_starts_where_it_did() {
    // A summary can only be folded again once it sits at the head of the view:
    // four entries written after it, two of which the tail budget keeps.
    let mut log: Vec<Entry> = (0..7).map(|i| user(i, format!("m{i}"))).collect();
    log.push(Entry::fold(
        7,
        "folded once",
        Coverage { first: 0, last: 6 },
    ));
    log.extend((8..12).map(|i| user(i, format!("m{i}"))));

    let meter = Meter::new();
    let shown = view(&log);
    assert_eq!(shown[0].role, Role::Fold);

    let second = split(&shown, &budget(2, 3), &meter).unwrap();
    // The second summary accounts for the first one's whole range, so a reader
    // following it backwards reaches the start of the conversation.
    assert_eq!(second.fold[0].role, Role::Fold);
    assert_eq!(second.coverage().unwrap().first, 0);
}

#[rstest]
#[tokio::test]
async fn given_a_long_log_when_projected_then_recent_kept_and_old_folded() {
    let entries: Vec<Entry> = (0..10).map(|i| user(i, &format!("m{i}"))).collect();
    let meter = Meter::new();
    let projection = project(&entries, &budget(3, 5), &FoldSummary, &meter).await;
    assert_eq!(projection.retained.len(), 5);
    assert_eq!(projection.retained[0].seq, 5);
    assert_eq!(projection.summary, "folded 5 entries (seq 0..=4)");
    assert_eq!(projection.covered, Some(Coverage { first: 0, last: 4 }));
    // The input log is untouched: projection is a view, not a rewrite.
    assert_eq!(entries.len(), 10);
}

#[rstest]
fn given_one_user_message_and_a_tail_of_tool_rounds_when_split_then_a_message_is_kept_first() {
    // A task that is one request and forty tool results has no user message in
    // its tail. The first version snapped the cut forward to a user message,
    // found none, and folded nothing -- so a log of single tasks never folded
    // at all. The seam only has to keep a tool result with the call it answers.
    // It starts where a launch starts, with the ground sentence. That entry is
    // load-bearing: it moves the one user message to index 1, where the search
    // can reach it and where it leaves nothing but the ground sentence to fold.
    // Without it the user message sits at index 0, out of reach, and the story
    // passes while every real single-task log goes unfolded.
    let mut entries = vec![
        Entry::new(
            0,
            Role::System,
            String::from("You work inside /tmp. Writes land here."),
        ),
        user(1, "the one request of this task"),
    ];
    for i in 1..=12u64 {
        entries.push(Entry::new(
            i,
            Role::Assistant,
            format!("[calling 1 tool(s)] {i}"),
        ));
        entries.push(Entry::new(i + 100, Role::Tool, "x".repeat(400)));
    }
    let meter = Meter::new();
    // A floor worth naming: the product scales it to the window, and a fold
    // of one token is not a fold. With no floor the ground sentence alone
    // qualifies and the seam stops there.
    let floor = Budget {
        keep_recent: 3,
        tail_tokens: 100,
        min_fold_tokens: 200,
    };
    let cut = split(&entries, &floor, &meter).expect("a long task must be foldable");
    assert!(!cut.fold.is_empty());
    assert!(
        cut.keep[0].role != Role::Tool,
        "the kept tail began with a tool result whose call was folded away"
    );
    assert!(cut.fold.len() > 1, "nothing worth folding was folded");
    assert!(
        cut.fold.len() > 2,
        "the seam took the one user message and left only the ground sentence to fold"
    );
}

#[rstest]
fn given_a_queue_snapshot_in_the_log_when_the_view_is_read_then_it_is_not_a_message() {
    let entries = vec![
        Entry::new(0, Role::User, "a task"),
        Entry::new(1, Role::Queue, "{\"nodes\":{}}"),
        Entry::new(2, Role::Assistant, "an answer"),
    ];

    let shown = view(&entries);

    assert!(
        shown.iter().all(|entry| entry.role != Role::Queue),
        "the snapshot was shown to the model: {shown:?}"
    );
    assert_eq!(shown.len(), 2);
}

#[rstest]
fn given_two_topics_when_one_is_read_then_the_others_messages_are_not_on_the_wire() {
    let mut a = Entry::new(1, Role::User, "topic a: read the printer");
    a.topic = Some(String::from("a"));
    let mut b = Entry::new(2, Role::User, "topic b: read the parser");
    b.topic = Some(String::from("b"));
    let global = Entry::new(3, Role::User, "the ground everyone reads");

    let shown = view_in(&[a, b, global], Some("a"));

    let words: Vec<_> = shown.iter().map(|e| e.content.as_str()).collect();
    assert_eq!(
        words,
        ["topic a: read the printer", "the ground everyone reads"]
    );
}

#[rstest]
fn given_a_task_moved_to_another_topic_when_the_new_one_is_read_then_its_entries_are_there() {
    // An entry names the task it was spoken for. The topic is read off the
    // list as it stands, so moving the row moves the record -- nothing has to
    // be rewritten in the log.
    let mut entry = Entry::new(1, Role::User, "read the printer");
    entry.topic = Some(String::from("a"));
    entry.task = Some(String::from("t1"));
    let owners = std::collections::HashMap::from([(String::from("t1"), String::from("b"))]);

    let was: Vec<_> = view_in_owned(std::slice::from_ref(&entry), Some("a"), &owners)
        .iter()
        .map(|e| e.content.clone())
        .collect();
    let now: Vec<_> = view_in_owned(std::slice::from_ref(&entry), Some("b"), &owners)
        .iter()
        .map(|e| e.content.clone())
        .collect();

    assert!(was.is_empty(), "the old topic still reads it: {was:?}");
    assert_eq!(now, ["read the printer"], "the new topic does not: {now:?}");
}

#[rstest]
fn given_a_fold_in_one_topic_when_the_other_is_read_then_its_entries_are_still_there() {
    let mut a = Entry::new(1, Role::User, "a one");
    a.topic = Some(String::from("a"));
    let mut a2 = Entry::new(2, Role::Assistant, "a two");
    a2.topic = Some(String::from("a"));
    let mut b = Entry::new(3, Role::User, "b one");
    b.topic = Some(String::from("b"));
    // The summary covers the sequence numbers both topics used.
    let mut summary = Entry::fold(4, "a, folded", Coverage { first: 1, last: 3 });
    summary.topic = Some(String::from("a"));

    let shown = view_in(&[a, a2, b, summary], Some("b"));

    let words: Vec<_> = shown.iter().map(|e| e.content.as_str()).collect();
    assert_eq!(
        words,
        ["b one"],
        "the other topic's fold swallowed this one: {words:?}"
    );
}

// --- a row that has settled leaves one line, not its rounds ----------------

/// An entry spoken for a task, as the store writes it.
fn for_task(entry: Entry, task: &str) -> Entry {
    Entry {
        task: Some(task.into()),
        ..entry
    }
}

/// A row that read a file and answered from it: four entries, three of them the
/// working.
fn answered_row() -> Vec<Entry> {
    vec![
        for_task(user(1, "read the printer"), "t1"),
        for_task(Entry::asked(2, r#"[{"name":"read"}]"#, ""), "t1"),
        for_task(Entry::answered(3, "call_1", &"x".repeat(4_000)), "t1"),
        for_task(Entry::new(4, Role::Assistant, "the printer is fine"), "t1"),
    ]
}

#[rstest]
fn given_a_row_that_has_answered_when_it_is_closed_then_its_rounds_become_one_line() {
    let log = answered_row();
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    // The words it was given and the answer it gave are outside the range:
    // what a reader of the conversation needs from a finished row is the
    // question and the conclusion, and the middle was only ever the way there.
    assert_eq!(closing.covers, Coverage { first: 2, last: 3 });
    assert_eq!(
        closing.line,
        "[folded: 1 round, 1 tool call, 4000 bytes of output] this task's working, kept in the log"
    );
}

#[rstest]
fn given_a_row_that_failed_when_it_is_closed_then_the_round_that_failed_is_kept_whole() {
    let log = vec![
        for_task(user(1, "run the tests"), "t1"),
        for_task(Entry::asked(2, r#"[{"name":"read"}]"#, ""), "t1"),
        for_task(Entry::answered(3, "call_1", &"y".repeat(4_000)), "t1"),
        for_task(Entry::asked(4, r#"[{"name":"bash"}]"#, ""), "t1"),
        for_task(Entry::answered(5, "call_2", "sandbox: Operation not permitted"), "t1"),
    ];
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    // A row that failed has no answer to keep, so the round it was in is what
    // stands for it: the fold stops at the call, and the output that failed --
    // the one line that says what went wrong -- travels with it. Stopping one
    // entry later would leave the output without its call, which is a request
    // the endpoint refuses.
    assert_eq!(closing.covers, Coverage { first: 2, last: 3 });
}

#[rstest]
fn given_a_correction_in_the_middle_of_a_row_when_it_is_closed_then_the_correction_is_working() {
    let log = vec![
        for_task(user(1, "parse the config"), "t1"),
        for_task(Entry::asked(2, "[]", ""), "t1"),
        for_task(Entry::answered(3, "call_1", &"z".repeat(4_000)), "t1"),
        // The human, two rounds in. It is not a request: the request is the
        // words the row started from, and this one is answerable only in the
        // light of the rounds it interrupted.
        for_task(user(4, "use serde instead"), "t1"),
        for_task(Entry::new(5, Role::Assistant, "serde it is"), "t1"),
    ];
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    assert_eq!(closing.covers, Coverage { first: 2, last: 4 });
}

#[rstest]
fn given_a_row_too_small_to_be_worth_a_line_when_it_is_closed_then_nothing_is_taken() {
    let log = vec![
        for_task(user(1, "hello"), "t1"),
        for_task(Entry::new(2, Role::Assistant, "hi"), "t1"),
    ];
    // The answer is the first thing the row did: there is no middle to count,
    // and a line per greeting is a conversation made of lines.
    assert!(closing(&log, 1, &budget(3, 100), &Meter::new()).is_none());
}

#[rstest]
fn given_a_row_that_ran_twice_when_the_second_stretch_ends_then_only_that_stretch_is_counted() {
    let mut log = answered_row();
    // The row was given another stretch after it answered: a second request, a
    // second round, a second answer -- and the first stretch closed already.
    log.insert(3, Entry::fold(5, "the first stretch", Coverage { first: 2, last: 3 }));
    log.push(for_task(user(6, "and the tray"), "t1"));
    log.push(for_task(Entry::asked(7, r#"[{"name":"read"}]"#, ""), "t1"));
    log.push(for_task(Entry::answered(8, "call_9", &"w".repeat(4_000)), "t1"));
    log.push(for_task(Entry::new(9, Role::Assistant, "the tray is empty"), "t1"));

    let closing = closing(&log, 6, &budget(3, 100), &Meter::new()).expect("a row worth counting");

    // Seam to seam: the second stretch starts at the second request, and the
    // first stretch's line is not counted twice.
    assert_eq!(closing.covers, Coverage { first: 7, last: 8 });
}

#[rstest]
fn given_another_row_between_the_rounds_when_the_row_is_closed_then_it_is_still_the_row_that_folds() {
    let mut log = answered_row();
    // The human started a second task while the first was waiting on a tool.
    log.insert(3, for_task(user(9, "also rename it"), "t2"));
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    assert_eq!(closing.covers, Coverage { first: 2, last: 3 });
}
#[rstest]
fn given_a_row_that_was_stopped_when_it_is_closed_then_the_note_is_kept_and_the_round_is_counted() {
    let log = vec![
        for_task(user(1, "read the printer"), "t1"),
        for_task(Entry::asked(2, r#"[{"name":"read"}]"#, ""), "t1"),
        for_task(Entry::answered(3, "call_1", &"v".repeat(4_000)), "t1"),
        // What the runner writes when the human takes the row away: the row has
        // no answer, so this note is the last thing it says to anyone.
        for_task(user(4, "[the human cancelled this task while the read was running]"), "t1"),
    ];
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    // The note stands for the row, and the round it interrupted is working:
    // a stopped row that kept its rounds would be the most expensive kind,
    // because it was stopped precisely when there was most to read.
    assert_eq!(closing.covers, Coverage { first: 2, last: 3 });
}

// --- the ranges a view asks about, asked once -------------------------------

#[rstest]
fn given_ranges_that_touch_when_they_are_put_together_then_one_question_answers_both() {
    let held = Covered::of(&[
        (10, Coverage { first: 2, last: 6 }),
        (14, Coverage { first: 7, last: 9 }),
        (20, Coverage { first: 15, last: 18 }),
    ]);
    // Two summaries that meet cover one stretch: `2..=9`, and `15..=18`.
    assert_eq!(held.len(), 2);
    for seq in 2..=9 {
        assert!(held.holds(seq), "{seq} is inside the first stretch");
    }
    assert!(!held.holds(10), "a summary is not covered by itself");
    for seq in 15..=18 {
        assert!(held.holds(seq), "{seq} is inside the second stretch");
    }
    for seq in [0, 1, 11, 14, 19, 20] {
        assert!(!held.holds(seq), "{seq} is not inside either stretch");
    }
}

#[rstest]
fn given_no_folds_when_the_ranges_are_put_together_then_nothing_is_covered() {
    let held = Covered::of(&[]);
    assert!(held.is_empty());
    assert!(!held.holds(0));
    assert!(!held.holds(41));
}

#[rstest]
fn given_a_row_that_read_two_files_when_it_is_closed_then_the_line_names_them() {
    let log = vec![
        for_task(user(1, "look at the printer"), "t1"),
        for_task(
            Entry::asked(
                2,
                r#"[{"function":{"name":"read","arguments":"{\"path\":\"src/b.rs\"}"}}]"#,
                "",
            ),
            "t1",
        ),
        for_task(Entry::answered(3, "call_1", &"x".repeat(4_000)), "t1"),
        for_task(
            Entry::asked(
                4,
                r#"[{"function":{"name":"read","arguments":"{\"path\":\"src/a.rs\"}"}}]"#,
                "",
            ),
            "t1",
        ),
        for_task(Entry::answered(5, "call_2", "the end"), "t1"),
        for_task(Entry::new(6, Role::Assistant, "both are fine"), "t1"),
    ];
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    // Named, sorted, and deduplicated: the next row can go straight to the two
    // files instead of reading the tree again, and a request built twice is
    // built the same way.
    assert!(
        closing.line.ends_with("; it touched src/a.rs, src/b.rs"),
        "{}",
        closing.line
    );
}

#[rstest]
fn given_a_row_that_read_many_files_when_it_is_closed_then_the_line_names_a_few_and_counts_the_rest() {
    let mut log = vec![for_task(user(1, "read everything"), "t1")];
    let mut seq = 2;
    for i in 0..12 {
        log.push(for_task(
            Entry::asked(
                seq,
                format!(
                    r#"[{{"function":{{"name":"read","arguments":"{{\"path\":\"f{i:02}.txt\"}}"}}}}]"#
                ),
                "",
            ),
            "t1",
        ));
        log.push(for_task(Entry::answered(seq + 1, "c", &"y".repeat(400)), "t1"));
        seq += 2;
    }
    log.push(for_task(Entry::new(seq, Role::Assistant, "twelve files"), "t1"));
    let closing = closing(&log, 1, &budget(3, 100), &Meter::new()).expect("a row worth counting");
    // Eight named, the rest counted: the line is a signpost back into the log,
    // and a manifest of every file a long row read is the bytes a fold exists
    // to stop carrying.
    assert!(
        closing
            .line
            .ends_with("f07.txt, +4 more"),
        "{}",
        closing.line
    );
    assert!(
        !closing.line.contains("f11.txt"),
        "the line is a signpost, not a manifest: {}",
        closing.line
    );
}
