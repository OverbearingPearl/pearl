//! Stories for the help screen. The sentence beside a key is the only place a
//! person learns what the key will cost, so it has to say what the queue does:
//! a task a human writes waits wherever it lands, including inside a line that
//! is already going.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use pearl_core::Queue;
use pearl_gwt::gwt;
use pearl_tui::{App, screen};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

gwt! {
    given "the first screen"
    when "help is asked for"
    then "the key that adds a task says the row waits and does not promise it will join a line" {
        let mut app = App::new(Queue::new());
        app.handle_key(key(KeyCode::Char('?')));

        let frame = screen(&app, 400, 60);
        assert!(
            frame.contains("add a task at the cursor"),
            "help does not describe the key that adds a task:\n{frame}"
        );
        assert!(
            frame.contains("waits wherever it lands"),
            "the row the key adds is not described as waiting:\n{frame}"
        );
        assert!(
            !frame.contains("joins a line"),
            "help still promises a row that runs the moment it lands:\n{frame}"
        );
    }
}
