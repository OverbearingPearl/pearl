//! Stories for the ledger behind undo: a row's writes are takeable back
//! together, an id is never shared between two writers, and a file touched
//! since the row wrote it is left alone.

use pearl_tools::{Baseline, Ops};
use rstest::rstest;
use tempfile::TempDir;

#[rstest]
fn given_a_written_file_when_its_op_is_taken_back_then_the_old_words_return() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "before").unwrap();
    let ops = Ops::new();
    let op = ops.next_op();
    std::fs::write(&path, "after").unwrap();
    ops.record_file(
        op,
        "task-a",
        "edit a.txt",
        path.clone(),
        Some(b"before".to_vec()),
        b"after".to_vec(),
    );

    let undone = ops.take_back("task-a").unwrap();
    assert_eq!(undone.paths, 1, "the row's write was not restored");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before");
}

#[rstest]
fn given_a_file_the_tool_created_when_its_op_is_taken_back_then_the_file_is_gone() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("new.txt");
    let ops = Ops::new();
    let op = ops.next_op();
    std::fs::write(&path, "made").unwrap();
    ops.record_file(
        op,
        "task-a",
        "write new.txt",
        path.clone(),
        None,
        b"made".to_vec(),
    );
    ops.take_back("task-a").unwrap();
    assert!(!path.exists(), "the created file survived its own undo");
}

#[rstest]
fn given_a_file_changed_after_the_write_when_it_is_taken_back_then_it_is_left_alone() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.txt");
    let ops = Ops::new();
    let op = ops.next_op();
    std::fs::write(&path, "op wrote this").unwrap();
    ops.record_file(
        op,
        "task-a",
        "write a.txt",
        path.clone(),
        Some(b"older".to_vec()),
        b"op wrote this".to_vec(),
    );
    std::fs::write(&path, "the human wrote this").unwrap();

    let refused = ops.take_back("task-a");
    assert!(refused.is_err(), "an undo overwrote a later write");
    let said = refused
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(
        said.contains("changed after this row wrote it"),
        "the refusal does not say why: {said}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "the human wrote this"
    );
}

#[rstest]
fn given_a_refused_undo_when_the_path_is_put_back_then_the_row_can_still_be_taken_back() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "op wrote this").unwrap();
    let ops = Ops::new();
    let op = ops.next_op();
    ops.record_file(
        op,
        "task-a",
        "write a.txt",
        path.clone(),
        Some(b"older".to_vec()),
        b"op wrote this".to_vec(),
    );
    std::fs::write(&path, "the human wrote this").unwrap();
    assert!(
        ops.take_back("task-a").is_err(),
        "a later write did not refuse the undo"
    );

    // The human puts the row's bytes back, so the later write no longer blocks
    // it. The row is still on the ledger and has not been taken back yet.
    std::fs::write(&path, "op wrote this").unwrap();

    let undone = ops.take_back("task-a").unwrap();
    assert_eq!(undone.paths, 1, "the refused undo ate the row's entry");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "older");
}

#[rstest]
fn given_two_writers_on_one_ledger_when_each_takes_an_id_then_the_ids_differ() {
    let ops = Ops::new();
    let one = ops.clone();
    let first = ops.next_op();
    let second = one.next_op();
    assert_ne!(first, second, "two writers shared an op id");
}

#[rstest]
fn given_two_tasks_on_one_ledger_when_one_is_asked_what_it_touched_then_it_names_only_its_own() {
    let dir = TempDir::new().unwrap();
    let ours = dir.path().join("ours.txt");
    let theirs = dir.path().join("theirs.txt");
    std::fs::write(&ours, "before").unwrap();
    std::fs::write(&theirs, "before").unwrap();
    let ops = Ops::new();
    let first = ops.next_op();
    std::fs::write(&ours, "after").unwrap();
    ops.record_file(
        first,
        "task-a",
        "write ours.txt",
        ours.clone(),
        Some(b"before".to_vec()),
        b"after".to_vec(),
    );
    let second = ops.next_op();
    std::fs::write(&theirs, "after").unwrap();
    ops.record_file(
        second,
        "task-b",
        "write theirs.txt",
        theirs.clone(),
        Some(b"before".to_vec()),
        b"after".to_vec(),
    );

    let said = ops.report("task-a").unwrap();

    assert!(said.contains("ours.txt"), "{said}");
    assert!(!said.contains("theirs.txt"), "{said}");
    assert!(said.contains("1 file(s)"), "{said}");
    assert_eq!(ops.report("task-c"), None);
}

/// The ledger counts what it can name; the report names what the tree did.
/// A screen that printed one number as if it were the other sent a person to
/// look for files a shell command had written without naming them.
#[rstest]
fn given_a_row_that_wrote_a_file_and_ran_a_command_when_it_read_what_it_touched_then_the_count_names_its_own_measure()
 {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "before").unwrap();
    let ops = Ops::new();
    let first = ops.next_op();
    std::fs::write(&path, "after").unwrap();
    ops.record_file(
        first,
        "task-a",
        "edit a.txt",
        path,
        Some(b"before".to_vec()),
        b"after".to_vec(),
    );
    ops.record(
        ops.next_op(),
        "task-a",
        "make a change",
        Baseline::capture(dir.path()).unwrap(),
    );

    let said = ops.report("task-a").unwrap();

    assert!(
        said.contains("1 file(s) written by name, 1 command(s)"),
        "the count did not say what it measures:\n{said}"
    );
    assert!(
        said.contains("the report names the paths the tree actually changed"),
        "the screen did not point at the tree's own paths:\n{said}"
    );
}

/// An op number is the ledger's own id, shared across tasks and skipped when
/// another task wrote in between. Nothing on the surface takes an op, so a
/// screen that printed the number offered a handle nobody could pull.
#[rstest]
fn given_a_row_that_wrote_twice_when_it_read_what_it_touched_then_it_sees_paths_not_ledger_ids() {
    let dir = TempDir::new().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    std::fs::write(&first, "before").unwrap();
    std::fs::write(&second, "before").unwrap();
    let ops = Ops::new();
    for path in [&first, &second] {
        std::fs::write(path, "after").unwrap();
        ops.record_file(
            ops.next_op(),
            "task-a",
            format!("edit {}", path.display()),
            path.clone(),
            Some(b"before".to_vec()),
            b"after".to_vec(),
        );
    }

    let said = ops.report("task-a").unwrap();

    assert!(said.contains("first.txt"), "{said}");
    assert!(said.contains("second.txt"), "{said}");
    assert!(
        !said.contains("op "),
        "the ledger's private ids are on the screen:\n{said}"
    );
}

#[rstest]
fn given_two_lines_of_work_when_one_asks_what_moved_then_it_hears_about_the_other() {
    let dir = TempDir::new().unwrap();
    let ops = Ops::new();
    std::fs::write(dir.path().join("mine.txt"), b"mine").unwrap();
    std::fs::write(dir.path().join("theirs.txt"), b"theirs").unwrap();
    ops.record_file(
        0,
        "mine",
        "write mine.txt",
        dir.path().join("mine.txt"),
        None,
        b"mine".to_vec(),
    );
    ops.record_file(
        1,
        "theirs",
        "write theirs.txt",
        dir.path().join("theirs.txt"),
        None,
        b"theirs".to_vec(),
    );

    let said = ops
        .elsewhere(&[String::from("mine")])
        .expect("nothing said");

    assert!(said.contains("theirs.txt"), "{said}");
    assert!(
        !said.contains("mine.txt"),
        "it reported its own work: {said}"
    );
    assert!(
        ops.elsewhere(&[String::from("mine"), String::from("theirs")])
            .is_none()
    );
}
