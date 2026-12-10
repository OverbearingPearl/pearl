//! Stories for the file a fresh start leaves behind.
//!
//! `--fresh` appends a launch mark rather than truncating the log, so the
//! bytes of the run before it survive. Every reader begins after the newest
//! mark (ADR 23), though, so on the same file that run is gone from the
//! product while still sitting on disk. The launch keeps the file aside and
//! names it before writing the mark; the way back is then `--log <that file>`.

use pearl_core::{NodeState, Position, Queue, Request};
use pearl_gwt::gwt;
use pearl_log::Store;

gwt! {
    given "a log that holds one row"
    when "a fresh start keeps the file before writing its mark"
    then "the row is gone from the log and still on the list of the file kept beside it" {
        let path = story.file("pearl-log.jsonl");
        let queue = Queue::new();
        queue
            .place(Request::task("the row before the mark"), Position::Last)
            .unwrap();
        {
            let mut store = pearl::log(&path, false).unwrap();
            store.append_queue(queue.snapshot()).unwrap();
        }

        let kept = pearl::keep_before_fresh(&path)
            .unwrap()
            .expect("no file was kept beside the log");

        // The fresh mark is where every reader starts: the row is gone from
        // the log it was written to.
        let fresh = pearl::log(&path, false).unwrap();
        let after = Queue::new();
        pearl::restore_queue(&fresh, &after).unwrap();
        assert!(
            after.view().is_empty(),
            "the fresh launch still sees the row: {:?}",
            after.view().iter().map(|node| &node.title).collect::<Vec<_>>()
        );

        // The kept file is the run before the mark, and it reads back.
        let before = Store::open(&kept).unwrap();
        let list = Queue::new();
        pearl::restore_queue(&before, &list).unwrap();
        let rows = list.view();
        assert_eq!(rows.len(), 1, "the kept file does not hold the row");
        assert_eq!(rows[0].title, "the row before the mark");
        assert_eq!(
            rows[0].state,
            NodeState::Queued,
            "the row came back in a state that would spend by itself"
        );
    }
}

gwt! {
    given "a log whose run was just kept before a fresh mark"
    when "another fresh start keeps the file"
    then "the second copy is a file of its own and the first is still whole" {
        let path = story.file("pearl-log.jsonl");
        let queue = Queue::new();
        queue
            .place(Request::task("the row before the mark"), Position::Last)
            .unwrap();
        {
            let mut store = pearl::log(&path, false).unwrap();
            store.append_queue(queue.snapshot()).unwrap();
        }

        let first = pearl::keep_before_fresh(&path)
            .unwrap()
            .expect("no file was kept beside the log");
        let first_bytes = std::fs::read(&first).unwrap();

        let second = pearl::keep_before_fresh(&path)
            .unwrap()
            .expect("the second keep made no file");

        assert_ne!(
            first, second,
            "the second keep reused the first copy's name"
        );
        assert_eq!(
            std::fs::read(&first).unwrap(),
            first_bytes,
            "the second keep overwrote the first copy"
        );
        assert_eq!(
            std::fs::read(&second).unwrap(),
            first_bytes,
            "the second copy does not hold the same run"
        );
    }
}
