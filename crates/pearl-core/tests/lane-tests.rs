//! Stories for work lines: a topic is its own line, and every bare row under
//! the root shares the default line. Two lines may run at once; two rows of
//! one line may not.

use pearl_core::Queue;
use pearl_gwt::gwt;

gwt! {
    given "a loose row and a part of a topic"
    when "the next row is chosen"
    then "the loose row goes first" {
        let q = Queue::new();
        let (loose, _) = q.append("a loose row");
        let (topic, _) = q.topic("a topic").unwrap();
        let (part, _) = q.add_child(topic, "a part").unwrap();
        assert_eq!(q.next_queued_except(&[]), Some(loose));
        assert_eq!(q.line_of(part), Some(topic));
        assert_eq!(q.line_of(loose), None);
    }
}

gwt! {
    given "the default line is busy"
    when "the next row is chosen"
    then "a part of a topic goes" {
        let q = Queue::new();
        let (_loose, _) = q.append("a loose row");
        let (topic, _) = q.topic("a topic").unwrap();
        let (part, _) = q.add_child(topic, "a part").unwrap();
        assert_eq!(q.next_queued_except(&[None]), Some(part));
    }
}

gwt! {
    given "one topic is busy"
    when "the next row is chosen"
    then "a part of the other topic goes" {
        let q = Queue::new();
        let (a, _) = q.topic("topic a").unwrap();
        let (part_a, _) = q.add_child(a, "a part").unwrap();
        let (b, _) = q.topic("topic b").unwrap();
        let (part_b, _) = q.add_child(b, "a part").unwrap();
        assert_eq!(q.next_queued_except(&[Some(a)]), Some(part_b));
        let _ = part_a;
    }
}

gwt! {
    given "both lines are busy"
    when "the next row is chosen"
    then "nothing is handed out" {
        let q = Queue::new();
        let (loose, _) = q.append("a loose row");
        let (topic, _) = q.topic("a topic").unwrap();
        let (part, _) = q.add_child(topic, "a part").unwrap();
        assert_eq!(q.next_queued_except(&[None, Some(topic)]), None);
        let _ = (loose, part);
    }
}
