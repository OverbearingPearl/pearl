//! Stories for the level words land on.
//!
//! A row can hold work: a topic is what a human names to keep parts under, and
//! a task with steps of its own is the same place seen smaller. So the row the
//! cursor stands on is where the next words belong, and the level beside it is
//! something the human says with `u` instead of something the screen infers
//! from how many rows happen to be around.
//!
//! Before this the level came from the cursor's parent alone, so `a` on a topic
//! went beside it, which is what the help promised it would not do, and a topic
//! with no parts yet could never receive its first one.

use pearl_core::{Form, NodeState, Position, Queue, Request};
use pearl_gwt::gwt;

gwt! {
    given "a topic with a part under it and the cursor on the topic"
    when "a new task is appended"
    then "it lands inside the topic, after the part it holds" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q.add_child(topic, "the lexer").unwrap();
        q.focus_on(topic).unwrap();

        let (id, _) = q.place(Request::task("the ast"), Position::Last).unwrap();

        assert_eq!(
            q.get(topic).unwrap().children,
            vec![part, id],
            "the words did not go into the topic the cursor named"
        );
        assert_eq!(q.get(id).unwrap().parent, Some(topic));
    }
}

gwt! {
    given "a topic with a part under it and the cursor on the topic"
    when "a task is inserted now"
    then "it is the first part of the topic" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q.add_child(topic, "the lexer").unwrap();
        q.focus_on(topic).unwrap();

        let (id, _) = q.place(Request::task("the ast"), Position::Now).unwrap();

        assert_eq!(q.get(topic).unwrap().children, vec![id, part]);
    }
}

gwt! {
    given "a topic with nothing in it and the cursor on the topic"
    when "a new task is appended"
    then "the topic has its first part" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        q.focus_on(topic).unwrap();

        let (id, _) = q.place(Request::task("the lexer"), Position::Last).unwrap();

        assert_eq!(q.get(topic).unwrap().children, vec![id]);
        assert_eq!(
            q.view().len(),
            2,
            "the row landed beside the topic instead of inside it"
        );
    }
}

gwt! {
    given "a topic that has settled and the cursor on it"
    when "a task is appended into it"
    then "the topic is queued again, because it is as finished as its parts" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        q.start(topic).unwrap();
        q.complete(topic, "the parser is done").unwrap();
        assert_eq!(q.get(topic).unwrap().state, NodeState::Done);
        q.focus_on(topic).unwrap();

        q.place(Request::task("the ast"), Position::Last).unwrap();

        assert_eq!(q.get(topic).unwrap().state, NodeState::Queued);
    }
}

gwt! {
    given "a root that holds only topics and the cursor on one of them"
    when "the human steps out a level and appends"
    then "the row lands at the root, beside the topics" {
        let q = Queue::new();
        let (parser, _) = q.topic("parser").unwrap();
        q.topic("docs").unwrap();
        q.focus_on(parser).unwrap();

        q.step_out();
        let (id, _) = q.place(Request::task("read the notes"), Position::Last).unwrap();

        assert_eq!(q.get(parser).unwrap().children, Vec::new());
        assert_eq!(q.get(id).unwrap().parent, None);
        let roots = q.view().iter().filter(|n| n.parent.is_none()).count();
        assert_eq!(roots, 3, "the root took no row");
    }
}

gwt! {
    given "a part inside a topic and the cursor on it"
    when "the human steps out a level and appends"
    then "the row lands beside the topic, not beside the part" {
        let q = Queue::new();
        let (topic, _) = q.topic("parser").unwrap();
        let (part, _) = q.add_child(topic, "the lexer").unwrap();
        q.focus_on(part).unwrap();

        q.step_out();
        let (id, _) = q.place(Request::task("read the notes"), Position::Last).unwrap();

        assert_eq!(q.get(id).unwrap().parent, None);
        assert_eq!(q.get(topic).unwrap().children, vec![part]);
    }
}

gwt! {
    given "a topic at the root and the cursor on it"
    when "a new topic is started"
    then "it lands at the root beside it, because a topic is a root by nature" {
        let q = Queue::new();
        let (parser, _) = q.topic("parser").unwrap();
        q.focus_on(parser).unwrap();

        let (docs, _) = q.place(Request::topic("docs"), Position::Root).unwrap();

        assert_eq!(q.get(docs).unwrap().parent, None);
        assert_eq!(q.get(docs).unwrap().form, Form::Topic);
        assert_eq!(q.get(parser).unwrap().children, Vec::new());
    }
}

gwt! {
    given "a row taken off a root whose next row is a topic"
    when "the hand is put down"
    then "it goes back to the root, not inside the topic the cursor was handed" {
        // The lift leaves the cursor on the row that took the hole, and that
        // row can be a topic. Read from the cursor, the words belong inside
        // it; read from the row that was lifted, they belong where it stood.
        // The hand is a move half made, so it reads its own place.
        let q = Queue::new();
        let (row, _) = q.append("read the notes");
        let (topic, _) = q.topic("parser").unwrap();
        q.focus_on(row).unwrap();

        q.take(row).unwrap();
        assert_eq!(q.focus(), Some(topic), "the lift did not hand the cursor on");
        q.place_node(row, Position::Last).unwrap();

        assert_eq!(
            q.get(row).unwrap().parent,
            None,
            "the row came back inside the topic the cursor pointed at"
        );
    }
}
