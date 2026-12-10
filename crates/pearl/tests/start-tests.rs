//! Stories for the whole product: a person comes back to a log, puts the
//! cursor on a row and says where the work starts again. A queue state is not
//! enough here; the row and the sentence the surface answers have to agree.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use pearl_core::Queue;
use pearl_tui::{App, screen};
use rstest::rstest;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[rstest]
fn given_a_resumed_list_when_start_is_pressed_on_the_middle_row_then_the_screen_says_where_work_resumes()
 {
    let source = Queue::new();
    let (a, _) = source.append("earlier work");
    let (b, _) = source.append("chosen work");
    let (c, _) = source.append("later work");
    let snapshot = source.snapshot();
    let q = Queue::new();
    q.restore(&snapshot).unwrap();
    q.focus_on(b).unwrap();
    let mut app = App::new(q.clone());

    let before = screen(&app, 180, 20);
    assert!(
        before.contains("! start here"),
        "the key was not on the row: {before}"
    );

    app.handle_key(key(KeyCode::Char('!')));

    let after = screen(&app, 180, 20);
    assert!(
        after.contains("start here: 2 row(s) will run"),
        "the surface did not say what started: {after}"
    );
    assert_eq!(q.next_queued(), Some(b), "the chosen row was not first");
    assert!(q.get(a).unwrap().held, "an earlier row began on its own");
    assert!(!q.get(c).unwrap().held, "a later row stayed held");
}
