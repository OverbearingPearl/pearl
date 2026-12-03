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
//! part of an example the human must type, reverse for the words a mark has
//! chosen. Nothing else. A meaning that cannot be carried by one of these is
//! carried by a glyph or by words, which is where the badges and the notice
//! line already live -- a topic is a row of the list with a cross in front of
//! it and no style of its own.

use ratatui::style::{Modifier, Style};

/// Furniture: rules, hints, what the eye may skip and the hand may not.
pub fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

/// Emphasis: a notice, the thing the eye should land on first.
pub fn strong() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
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
///
/// This is one of the two reverses the surface owns; the other is `marked()`,
/// the row a picker's hand is on. Both sit where the human's own press put
/// them. A reverse on a mark they did not reach for is a block of the
/// terminal's other colour on a page they are reading, and the glyph already
/// says what it means, so there is no third.
pub fn chosen() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}

/// The row a picker's hand is on, in the terminal's own two colours swapped:
/// the block sits where the arrows have walked to, which is where the press
/// that put it there left the human's attention.
///
/// A task that ended badly used to be drawn with this too. It is not any more:
/// the block was a strap of the terminal's other colour inside a list read line
/// by line, on a row the human never walked to, and the `✗` says the state on
/// its own in a monochrome terminal. `strong()` says `Failed`.
pub fn marked() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}
