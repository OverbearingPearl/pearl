//! The styles PEARL owns, and the reason they are all attributes.
//!
//! The surface runs in the human's terminal, whose palette PEARL cannot see and
//! must not assume. A colour of our own is a guess about that palette: `Cyan`
//! on a theme that uses cyan for its background is a title the same shade as
//! the page, and a red that reads as a warning on one theme reads as a link on
//! the next. An attribute is not a guess -- the terminal derives dim, bold,
//! underline and reverse from whatever foreground and background it was
//! configured with, so they are legible in a palette we have never seen,
//! including a monochrome one.
//!
//! So: weight for what matters, dimness for furniture, an underline for the
//! part of an example the human must type, reverse for the badge of a task that
//! failed, and a slant for a topic. Nothing else. A meaning that cannot be
//! carried by one of these is carried by a glyph or by words, which is where
//! the badges and the notice line already live.

use ratatui::style::{Modifier, Style};

/// Furniture: rules, hints, what the eye may skip and the hand may not.
pub fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

/// Emphasis: a notice, the thing the eye should land on first.
pub fn strong() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

/// A topic: the ordinary row, slanted. A topic is a row of the list and not a
/// heading over it, so it is drawn in the weight every other row is drawn in --
/// bold made it the cursor's weight and left a glyph to say which of the two
/// rows the hand was on. A slant is the one mark no task wears, and it survives
/// a terminal that draws no bold at all.
pub fn topic() -> Style {
    Style::default().add_modifier(Modifier::ITALIC)
}

/// The part of an example the human actually types: weight and an underline,
/// both drawn by the terminal, so an address split into "what you write" and
/// "what PEARL appends" stays one line and still reads as two.
pub fn typed() -> Style {
    Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
}

/// The cursor's own row: weight, and nothing else. A reversed row is a solid
/// strap of the human's background through a list they read line by line, and
/// a rule under the row turned a list they read line by line into a ruled
/// form; the glyph the row opens with says where the hand is, and the weight
/// says the row is the one being read.
pub fn cursor() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

/// The words a mark has chosen, in the terminal's own two colours swapped: a
/// run of them reads as one thing, and the caret inside it is still the caret.
/// The same two colours carry a failed task's badge, which is the one place
/// where being mistaken for something else is worse than being plain.
pub fn chosen() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}

/// The badge of a task that ended badly, in the terminal's own two colours
/// swapped: the one state that must not be mistaken for `Done`.
pub fn marked() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}
