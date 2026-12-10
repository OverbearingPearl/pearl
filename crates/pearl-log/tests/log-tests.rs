//! Stories for the log: one writer, appended, resumable.

use pearl_log::{Coverage, Entry, Role, Store, view};
use rstest::{fixture, rstest};
use std::fs::OpenOptions;
use std::io::Write;
use tempfile::TempDir;

/// Given a fresh temporary directory for a log file.
#[fixture]
fn dir() -> TempDir {
    TempDir::new().unwrap()
}

#[rstest]
fn given_new_store_when_append_then_read_back_in_order(dir: TempDir) {
    let path = dir.path().join("log.jsonl");
    let mut store = Store::open(&path).unwrap();
    store.append(Role::User, "hello").unwrap();
    store.append(Role::Assistant, "hi").unwrap();
    let entries = store.read().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].seq, 0);
    assert_eq!(entries[1].seq, 1);
    assert_eq!(entries[1].content, "hi");
}

#[rstest]
fn given_closed_store_when_reopened_then_history_resumes(dir: TempDir) {
    let path = dir.path().join("log.jsonl");
    {
        let mut store = Store::open(&path).unwrap();
        store.append(Role::User, "before the kill").unwrap();
    }
    // A new process opens the same file: the history is there, and the next
    // append continues the sequence rather than restarting it.
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.read().unwrap().len(), 1);
    let seq = store.append(Role::Assistant, "after reopen").unwrap();
    assert_eq!(seq, 1);
    assert_eq!(store.read().unwrap().len(), 2);
}

// A log is every run in a directory; a request is one conversation.
// The launch mark is where the view starts, so what a person types today is not
// answered against what an earlier run typed -- a resumed run still reads
// the real history, it just says which stretch of it this request is in.
#[rstest]
fn given_a_log_with_an_earlier_run_when_the_view_is_read_then_it_begins_at_the_launch() {
    let log = vec![
        Entry::new(0, Role::User, "last week's task"),
        Entry::new(1, Role::Assistant, "last week's answer"),
        Entry::new(2, Role::Launch, ""),
        Entry::new(3, Role::User, "today's task"),
    ];
    let shown = view(&log);
    assert_eq!(
        shown.len(),
        1,
        "the view carried the earlier run: {shown:?}"
    );
    assert_eq!(shown[0].content, "today's task");
}

// Before the mark existed a log had no way to say where a run started, and such
// a file is still the conversation it holds: dropping those messages would lose
// the history of every run written until now.
#[rstest]
fn given_a_log_written_before_the_mark_when_the_view_is_read_then_it_holds_every_message() {
    let log = vec![
        Entry::new(0, Role::User, "an older task"),
        Entry::new(1, Role::Assistant, "an older answer"),
    ];
    assert_eq!(view(&log).len(), 2);
}

/// The queue watcher and a run append to the same file from two threads. A
/// record whose newline is a second write lets the next record land inside it,
/// and the log then opens as `malformed log line ... trailing characters` --
/// one bad line and the product will not start.
#[rstest]
fn given_two_threads_appending_at_once_when_the_log_is_read_then_no_line_is_torn(dir: TempDir) {
    let path = dir.path().join("log.jsonl");
    let mut first = Store::open(&path).unwrap();
    let mut second = first.clone();
    let filler = "the line a fold keeps ".repeat(100);
    let a = std::thread::spawn(move || {
        for i in 0..200 {
            first.append(Role::User, format!("{filler}{i}")).unwrap();
        }
    });
    let b = std::thread::spawn(move || {
        for i in 0..200 {
            second
                .append(Role::Queue, format!("{{\"i\":{i}}}"))
                .unwrap();
        }
    });
    a.join().unwrap();
    b.join().unwrap();
    let read = Store::peek(&path);
    assert!(
        read.is_ok(),
        "two writers tore a line: {:?}",
        read.err().map(|e| e.to_string())
    );
    assert_eq!(read.unwrap().len(), 400);
}

/// A kill in the middle of an append leaves the record's first bytes behind and
/// no newline. Those bytes were never a record, so the open drops them rather
/// than refusing the whole log for them.
#[rstest]
fn given_a_write_cut_short_when_the_log_is_opened_then_the_rest_is_readable(dir: TempDir) {
    let path = dir.path().join("log.jsonl");
    let mut store = Store::open(&path).unwrap();
    store.append(Role::User, "before the kill").unwrap();
    store.append(Role::Assistant, "also before").unwrap();
    drop(store);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(br#"{"seq":2,"role":"user","content":"the write tha"#)
        .unwrap();
    drop(file);
    let mut store = Store::open(&path).unwrap();
    let entries = store.read().unwrap();
    assert_eq!(
        entries.len(),
        2,
        "a torn record was kept or the log refused"
    );
    assert_eq!(store.append(Role::User, "after the kill").unwrap(), 2);
}

/// A record whose bytes all landed but whose newline did not is a whole record:
/// the open writes the newline it lost instead of dropping a message that is
/// there.
#[rstest]
fn given_a_record_whose_newline_was_lost_when_the_log_is_opened_then_it_is_kept(dir: TempDir) {
    let path = dir.path().join("log.jsonl");
    let mut store = Store::open(&path).unwrap();
    store.append(Role::User, "before the kill").unwrap();
    let last = r#"{"seq":1,"role":"assistant","content":"the answer that landed"}"#;
    drop(store);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(last.as_bytes()).unwrap();
    drop(file);
    let mut store = Store::open(&path).unwrap();
    let entries = store.read().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].content, "the answer that landed");
    // And the next record lands on a line of its own, not inside it.
    store.append(Role::User, "after the kill").unwrap();
    assert_eq!(store.read().unwrap().len(), 3);
}

#[rstest]
fn given_a_log_whose_last_record_is_torn_when_it_is_opened_then_it_is_refused(dir: TempDir) {
    let path = dir.path().join("l.jsonl");
    {
        let mut store = Store::open(&path).unwrap();
        store.append(Role::User, "one").unwrap();
        store.append(Role::User, "two").unwrap();
    }
    // Not the half-written newline `repair_tail` puts right (ADR 46): a whole
    // line that is not a record. It is the line this launch would append
    // after, so opening reads it and refuses it.
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{\"seq\":9,\"role\":\n");
    std::fs::write(&path, text).unwrap();
    assert!(matches!(
        Store::open(&path),
        Err(pearl_log::StoreError::Malformed { .. })
    ));
}

#[rstest]
fn given_a_log_whose_middle_is_unreadable_when_it_is_opened_then_the_read_refuses_it(dir: TempDir) {
    let path = dir.path().join("l.jsonl");
    {
        let mut store = Store::open(&path).unwrap();
        store.append(Role::User, "one").unwrap();
        store.append(Role::User, "two").unwrap();
        store.append(Role::User, "three").unwrap();
    }
    // Opening reads the last record, because a sequence is append-only and the
    // next number is one past it. What that does not buy is a check of every
    // line ever written: a launch that has to re-read its whole history to
    // start is a launch that costs its own log. The read finds it instead --
    // the same error, the same line number, one call later.
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    lines[1] = "{\"seq\":1,\"role\":".into();
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();

    let store = Store::open(&path).expect("the tail is whole, so opening is fine");
    let owners = std::collections::HashMap::new();
    assert!(matches!(
        store.read_view(None, &owners),
        Err(pearl_log::StoreError::Malformed { line: 2, .. })
    ));
}

#[rstest]
fn given_a_log_of_any_length_when_it_is_reopened_then_the_next_append_continues_the_sequence(
    dir: TempDir,
) {
    let path = dir.path().join("l.jsonl");
    // A record longer than the window the tail is read in, so that finding the
    // last number means widening rather than assuming a line fits.
    let long = "a very long record. ".repeat(2_000);
    let last = {
        let mut store = Store::open(&path).unwrap();
        for i in 0..10 {
            store.append(Role::User, format!("{i} {long}")).unwrap();
        }
        store.append(Role::User, "the last one").unwrap()
    };
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.append(Role::Assistant, "after").unwrap(), last + 1);
}

#[rstest]
fn given_a_fold_that_covers_the_round_a_human_answered_in_when_the_view_is_read_then_their_words_come_back_apart(
    dir: TempDir,
) {
    let path = dir.path().join("log.jsonl");
    let mut store = Store::open(&path).unwrap();
    store
        .append(Role::User, "which glyph reads as a cursor?")
        .unwrap();
    store
        .append_asked(
            "[{\"id\":\"c1\",\"function\":{\"name\":\"ask\"}}]",
            "[calling 1 tool(s)]",
        )
        .unwrap();
    store
        .append_answered(
            "c1",
            "the human has answered; their answer is the next message",
        )
        .unwrap();
    store.append(Role::User, "换一批").unwrap();
    store.append(Role::Assistant, "round two").unwrap();
    store.append(Role::Tool, "[op 0] exit 0").unwrap();
    store.append(Role::User, "cursor用I，topic换一批").unwrap();
    store.append(Role::Assistant, "round three").unwrap();
    // A summary standing in for everything above, which is what a fold does to
    // a long row: the rounds go, and the human's turns go with them.
    store
        .append_fold(
            "folded: the row asked which glyph reads as a cursor and was told twice to try another batch",
            Coverage { first: 1, last: 7 },
        )
        .unwrap();
    store.append(Role::User, "17").unwrap();
    store.append(Role::Assistant, "round five").unwrap();

    let owners = std::collections::HashMap::new();
    let (view, said) = store.read_view_scoped_spared(None, &owners, None).unwrap();
    let shown: Vec<&str> = view.iter().map(|e| e.content.as_str()).collect();
    let spared: Vec<&str> = said.iter().map(|e| e.content.as_str()).collect();
    assert!(
        shown.iter().any(|s| s.starts_with("folded:")),
        "the summary left the view with the rounds it stands for: {shown:?}"
    );
    // The rounds are gone from the view, and the human's turns are not: they
    // come back apart, in the order they were said, so "17" still has a list to
    // be a number in.
    assert!(
        !shown.iter().any(|s| s.contains("换一批")),
        "the view kept what the summary stands for: {shown:?}"
    );
    assert_eq!(
        spared,
        vec!["换一批", "cursor用I，topic换一批"],
        "the human's turns came back out of order or not at all"
    );
}
