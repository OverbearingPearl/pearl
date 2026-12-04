//! Stories for nesting: a task's children are its decomposition.
//!
//! `add_child` existed and the scheduler only walked roots, so a child nested
//! under a queued parent was work nobody would ever pick up. Nesting has to
//! mean something the runner does: the parts run, then the whole.

use pearl_core::{NodeState, Queue};
use pearl_gwt::gwt;

gwt! {
    given "a parent with a child"
    when "the next task is chosen"
    then "the child goes first" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        assert_eq!(q.next_queued(), Some(child));
    }
}

gwt! {
    given "a child that settled"
    when "the next task is chosen"
    then "the parent goes" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        q.start(child).unwrap();
        q.complete(child, "found it").unwrap();
        assert_eq!(q.next_queued(), Some(parent));
    }
}

gwt! {
    given "two children"
    when "the work is taken in order"
    then "both parts precede the whole" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (a, _) = q.add_child(parent, "part a").unwrap();
        let (b, _) = q.add_child(parent, "part b").unwrap();
        let mut order = Vec::new();
        while let Some(id) = q.next_queued() {
            order.push(id);
            q.start(id).unwrap();
            q.complete(id, "done").unwrap();
        }
        assert_eq!(order, vec![a, b, parent]);
    }
}

gwt! {
    given "a grandchild"
    when "the next task is chosen"
    then "the deepest part goes first" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        let (grand, _) = q.add_child(child, "a detail").unwrap();
        assert_eq!(q.next_queued(), Some(grand));
    }
}

gwt! {
    given "a held child"
    when "the next task is chosen"
    then "the parent waits" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        q.hold(child, "paused by hand").unwrap();
        assert_eq!(
            q.next_queued(),
            None,
            "a paused part let the whole run without it"
        );
        q.run(child).unwrap();
        assert_eq!(q.next_queued(), Some(child));
    }
}

gwt! {
    given "one held part beside a ready part"
    when "the next task is chosen"
    then "the ready part goes and the held part waits" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (held, _) = q.add_child(parent, "held part").unwrap();
        let (ready, _) = q.add_child(parent, "ready part").unwrap();
        q.hold(held, "stopped by hand").unwrap();
        assert_eq!(
            q.next_queued(),
            Some(ready),
            "a held part held its sibling back"
        );
        assert!(q.get(held).unwrap().held);
    }
}

gwt! {
    given "a failed child"
    when "the next task is chosen"
    then "the parent still goes" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        q.start(child).unwrap();
        q.fail(child, "could not").unwrap();
        assert_eq!(
            q.next_queued(),
            Some(parent),
            "a failed part stranded the whole"
        );
        assert_eq!(q.get(child).unwrap().state, NodeState::Failed);
    }
}

gwt! {
    given "a running child"
    when "the next task is chosen"
    then "the parent waits" {
        let q = Queue::new();
        let (parent, _) = q.append("the whole");
        let (child, _) = q.add_child(parent, "a part").unwrap();
        q.start(child).unwrap();
        assert_eq!(q.next_queued(), None);
    }
}

gwt! {
    given "two roots each with a child"
    when "the work is taken"
    then "each whole follows its parts" {
        let q = Queue::new();
        let (p1, _) = q.append("whole one");
        let (c1, _) = q.add_child(p1, "part one").unwrap();
        let (p2, _) = q.append("whole two");
        let (c2, _) = q.add_child(p2, "part two").unwrap();
        let mut order = Vec::new();
        while let Some(id) = q.next_queued() {
            order.push(id);
            q.start(id).unwrap();
            q.complete(id, "done").unwrap();
        }
        assert_eq!(order, vec![c1, p1, c2, p2]);
    }
}

gwt! {
    given "a topic brought back held"
    when "a task is added to it"
    then "the new part waits with it" {
        // A resumed run brings every open topic back held, so nothing spends
        // money on its own. Work the human then puts into that topic is work
        // that goes into a line already stopped: the landing keeps the stop,
        // and `␠` is the one word that starts it.
        let queue = Queue::new();
        let (topic, _) = queue.topic("parser").unwrap();
        queue.add_child(topic, "write the lexer").unwrap();
        let resumed = queue.snapshot();
        let queue = Queue::new();
        queue.restore(&resumed).unwrap();

        let (child, _) = queue
            .place_held(
                pearl_core::Request::task("read the tokens"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();

        assert!(
            queue.get(child).unwrap().held,
            "the new part started in a line the human had stopped"
        );
        assert_eq!(queue.next_queued(), None, "a stopped line handed out work");
    }
}

gwt! {
    given "a part lifted out of a topic"
    when "it is made a topic"
    then "it becomes one" {
        // The lift detaches the node but used to leave its parent behind, so
        // `A` answered "needs a root task" about a row the human had just
        // taken out. Out of the topic, the part is a row of its own and can
        // lead one.
        let queue = Queue::new();
        let (topic, _) = queue.topic("parser").unwrap();
        let (part, _) = queue
            .place(
                pearl_core::Request::task("write the lexer"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();
        queue.take(part).unwrap();

        queue.promote(part).unwrap();

        assert_eq!(queue.get(part).unwrap().form, pearl_core::Form::Topic);
        assert_eq!(queue.get(topic).unwrap().children.len(), 0);
    }
}

gwt! {
    given "a row lifted from the middle"
    when "it is put back"
    then "it returns to its place" {
        // A mis-pressed `t` must not cost a place: the queue remembers where
        // the row stood and gives it back, its parts with it.
        let queue = Queue::new();
        queue.append("first");
        let (second, _) = queue.append("second");
        queue.append("third");
        let before: Vec<_> = queue.view().into_iter().map(|n| n.id).collect();
        queue.take(second).unwrap();
        assert!(
            !queue.view().iter().any(|n| n.id == second),
            "the row did not lift"
        );

        queue.put_back(second).unwrap();

        let after: Vec<_> = queue.view().into_iter().map(|n| n.id).collect();
        assert_eq!(after, before, "the row did not return to its place");
        assert_eq!(
            queue.focus(),
            Some(second),
            "the cursor did not follow it back"
        );
    }
}

gwt! {
    /// A topic is as finished as its parts are: put work into one that has
    /// closed and the row opens again, instead of saying "done" over a waiting
    /// task.
    given "a finished topic"
    when "work is placed into it"
    then "the topic opens again" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q.add_child(topic, "write the lexer").unwrap();
        q.start(part).unwrap();
        q.complete(part, "ok").unwrap();
        assert_eq!(
            q.get(topic).unwrap().state,
            NodeState::Done,
            "the topic did not close"
        );

        q.add_child(topic, "write the parser").unwrap();

        assert_eq!(
            q.get(topic).unwrap().state,
            NodeState::Queued,
            "the topic still reads done"
        );
        assert!(q.next_queued().is_some(), "nothing is ready to run");
    }
}

gwt! {
    /// Where a waiting row is put decides when it runs, and the running row is
    /// not interrupted: put in front of it, the new row is the next one taken.
    given "a running row"
    when "a queued row is placed in front"
    then "the new row is taken next" {
        let q = Queue::new();
        let (running, _) = q.append("long one");
        let (waiting, _) = q.append("short one");
        q.start(running).unwrap();
        q.hold(waiting, "").unwrap();

        q.take(waiting).unwrap();
        q.place_node(waiting, pearl_core::Position::Now).unwrap();
        let _ = q.run(waiting);

        assert_eq!(
            q.next_queued(),
            Some(waiting),
            "the row put in front is not taken next"
        );
        assert_eq!(
            q.get(running).unwrap().state,
            NodeState::Running,
            "the running row was interrupted"
        );
    }
}

gwt! {
    /// What the model is handed instead of another line of work's
    /// conversation: the rows, the one sentence each finished task concluded
    /// in, and the work still waiting -- including the work it must not take.
    given "a finished topic"
    given "a waiting row"
    when "the digest is read"
    then "both are named" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (lexer, _) = q.add_child(topic, "write the lexer").unwrap();
        q.start(lexer).unwrap();
        q.complete(lexer, "tokens come out of the lexer").unwrap();
        q.append("write the docs");

        let said = q.digest(None);

        assert!(
            said.contains("✚ parser (1/1) — write the lexer: tokens come out"),
            "the topic is not named with its conclusion: {said}"
        );
        assert!(
            said.contains("· write the docs"),
            "the waiting row is missing: {said}"
        );
    }
}

gwt! {
    /// A failed task says so in the digest, and a long topic is counted rather
    /// than printed: the list is a page, not the whole window.
    given "a failed task"
    given "a long topic"
    when "the digest is read"
    then "both are summarised" {
        let q = Queue::new();
        let (bad, _) = q.append("break the build");
        q.start(bad).unwrap();
        q.fail(bad, "the compiler said no").unwrap();

        let (topic, _) = q.topic("parser").unwrap();
        for i in 0..10 {
            let _ = q.add_child(topic, format!("part {i}"));
        }

        let said = q.digest(Some(bad));
        assert!(
            !said.contains("break the build"),
            "the row read itself: {said}"
        );

        let other = q.digest(None);
        assert!(
            other.contains("✗ break the build"),
            "the failure is not named: {other}"
        );
        assert!(
            other.contains("✚ parser (0/10)"),
            "the count is wrong: {other}"
        );
        assert!(
            !other.contains("part 8"),
            "a topic outside the line should be counted, not printed: {other}"
        );
    }
}

gwt! {
    /// The row in flight is not told what it is about to do, its parts are not
    /// its business, and a row queued below it is a plan the human has not
    /// asked about: a title there is a request nobody put to this task.
    given "a task with parts in flight"
    given "a row queued below it"
    when "the digest is read"
    then "only the rows above it are named" {
        let q = Queue::new();
        q.append("the row above");
        let (busy, _) = q.append("write the parser");
        let _ = q.add_child(busy, "read the tokens");
        q.append("write the docs");

        let said = q.digest(Some(busy));

        assert!(
            !said.contains("write the parser"),
            "the row read itself: {said}"
        );
        assert!(
            !said.contains("read the tokens"),
            "the row read its own parts: {said}"
        );
        assert!(
            said.contains("the row above"),
            "the row above is missing: {said}"
        );
        assert!(
            !said.contains("write the docs"),
            "a row below the cursor reached the context: {said}"
        );
    }
}

gwt! {
    /// The place is the row under the cursor, not the level the human stepped
    /// into. The list draws a topic's parts wherever the topic is drawn, so a
    /// cursor can stand on a part while the scope is still the root, and work
    /// typed there belongs beside that part -- not at the root's end.
    given "a cursor on a part drawn at the root"
    when "work is typed"
    then "it lands in its topic" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q
            .place(
                pearl_core::Request::task("write the lexer"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();
        q.focus_on(part).unwrap();
        assert_eq!(q.scope(), None, "the cursor was not looking at the root");

        let (typed, _) = q
            .place_held(
                pearl_core::Request::task("write the parser"),
                pearl_core::Position::After,
            )
            .unwrap();

        assert_eq!(
            q.get(typed).unwrap().parent,
            Some(topic),
            "the task fell out of the topic to the root's end"
        );
        assert_eq!(q.get(topic).unwrap().children, vec![part, typed]);
    }
}

gwt! {
    /// The same rule for a row in the hand: put down "after" the row under the
    /// cursor, it rejoins that row's topic. Before, the hand fell to the root
    /// while the cursor was pointing inside a topic.
    given "a hand"
    given "a cursor on a part at the root"
    when "a arrives"
    then "the row rejoins the topic" {
        let q = Queue::new();
        let (loose, _) = q.append("read the docs");
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q
            .place(
                pearl_core::Request::task("write the lexer"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();
        q.take(loose).unwrap();
        q.focus_on(part).unwrap();

        q.place_node(loose, pearl_core::Position::After).unwrap();

        assert_eq!(
            q.get(loose).unwrap().parent,
            Some(topic),
            "the hand landed at the root, not in the topic the cursor was in"
        );
        assert_eq!(q.get(topic).unwrap().children, vec![part, loose]);
    }
}

gwt! {
    /// And "now" is the front of that same level: `i` and `a` name one place
    /// and differ in which end of it they use.
    given "a hand"
    given "a cursor on a part at the root"
    when "i arrives"
    then "the row leads its topic" {
        let q = Queue::new();
        let (loose, _) = q.append("read the docs");
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q
            .place(
                pearl_core::Request::task("write the lexer"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();
        q.take(loose).unwrap();
        q.focus_on(part).unwrap();

        q.place_node(loose, pearl_core::Position::Now).unwrap();

        assert_eq!(q.get(topic).unwrap().children, vec![loose, part]);
    }
}

gwt! {
    /// Work put beside a part of a stopped topic is work the human is still
    /// composing: the line is stopped, so the new row lands stopped beside it
    /// and `␠` starts the whole line at once. A row that started on its own
    /// here would be a run nobody asked for.
    given "a stopped topic"
    when "work is typed beside a part"
    then "the row waits with it" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q
            .place(
                pearl_core::Request::task("write the lexer"),
                pearl_core::Position::Into(topic),
            )
            .unwrap();
        q.hold(part, "after lunch").unwrap();
        q.focus_on(part).unwrap();

        let (typed, _) = q
            .place_held(
                pearl_core::Request::task("write the parser"),
                pearl_core::Position::After,
            )
            .unwrap();

        assert_eq!(q.get(typed).unwrap().parent, Some(topic));
        assert!(
            q.get(typed).unwrap().held,
            "the new row started in a line the human had stopped"
        );
        assert_eq!(q.next_queued(), None, "a stopped line handed out work");
    }
}

gwt! {
    /// The rows a request may read are the ones at or above the row in hand,
    /// on its own line. Another line is another conversation, and a row below
    /// is a plan the human has not asked about.
    given "rows above and below on two lines"
    when "the context rows of a part are read"
    then "only the rows above it on its own line are named" {
        let q = Queue::new();
        q.append("the row on the shared line");
        let (topic, _) = q.topic("console").unwrap();
        let (before, _) = q.add_child(topic, "the row above").unwrap();
        let (cursor, _) = q.add_child(topic, "the row in hand").unwrap();
        let (after, _) = q.add_child(topic, "the row below").unwrap();
        let (other, _) = q.topic("parser").unwrap();
        let (elsewhere, _) = q.add_child(other, "another line").unwrap();

        let allowed = q.context_tasks(cursor);

        assert!(!allowed.contains(&topic.to_string()));
        assert!(allowed.contains(&before.to_string()));
        assert!(allowed.contains(&cursor.to_string()));
        assert!(!allowed.contains(&after.to_string()));
        assert!(!allowed.contains(&elsewhere.to_string()));
    }
}

gwt! {
    /// The shared line is a line of its own: a task there reads the rows
    /// above it there, and no part of a topic.
    given "a shared row with a topic beside it"
    when "the context rows of that row are read"
    then "the topic's parts are left out" {
        let q = Queue::new();
        let (before, _) = q.append("the row above");
        let (cursor, _) = q.append("the row in hand");
        q.append("the row below");
        let (topic, _) = q.topic("console").unwrap();
        let (part, _) = q.add_child(topic, "a part of the topic").unwrap();

        let allowed = q.context_tasks(cursor);

        assert!(allowed.contains(&before.to_string()));
        assert!(allowed.contains(&cursor.to_string()));
        assert!(!allowed.contains(&topic.to_string()));
        assert!(!allowed.contains(&part.to_string()));
    }
}
