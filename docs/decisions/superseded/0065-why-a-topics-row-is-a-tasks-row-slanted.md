# 65. Why a topic's row is a task's row slanted

Date: 2026-12-02

## Status

Superseded by [69](../0069-why-a-topic-s-row-wears-no-style-of-its-own.md)

Amends [24](../0024-why-the-surface-owns-weight-not-colours.md) and
[63](../0063-why-the-cursor-holds-column-0-and-a-topic-wears-a-cross.md)

## Context

A human read the queue and said one thing about it: "topic的字体和高亮和cursor所在
行视觉效果一致，这不好，topic也应该和其它任务一样，唯独可以加点斜体" -- a topic's
face and highlight look the same as the row the cursor stands on, and that is
wrong; a topic should be like every other task, with italic as its one
addition.

They are right, and the reason is in the list itself. ADR 24 gave emphasis one
attribute, weight, and from then on a topic and the cursor's row were both
drawn `strong()`. ADR 51 and ADR 63 saw the collision and solved it where it
was cheapest: the hand got a glyph of its own, `⟶` in column 0, and the story
that holds the drawing says in as many words that "a topic is weight too, so the
glyph is what the eye sorts by". That is a mark answering for a style. The
human moving down a list of topics and tasks had two rows drawn alike and one
glyph to tell them apart, and the weight that was supposed to say "this row
matters" said nothing at all -- it was the ordinary look of a topic.

A topic is also not the same kind of thing as the hand. The hand is where the
human is standing; a topic is a line of work the queue holds. One is a place in
the list and one is a row of it, and a row of the list should look like the rows
around it -- otherwise the eye reads the queue as headings with work hanging
under them, which is the reading ADR 63's `✚` and its `↳` were drawn to avoid.

## Options considered

1. **Keep weight and let the glyph sort the rows.** That is what ADR 63 said,
   and it is the state the human reported. A style that both a topic and the
   hand wear says neither: the eye has to read the glyph in every row to know
   which weight means what.
2. **Give the cursor an attribute of its own and leave a topic heavy.** Then
   two attributes trade places instead of one being freed, and the row under
   the hand changes face every time it moves -- the same hunt ADR 63 removed
   from the glyph, moved into the weight.
3. **A rule under the topic, or a strap of the terminal's other colour.** The
   surface already refused both for the cursor's row, for a reason that holds
   here too: they mark a row for a fact its first cell already states, and a
   rule under a row reads as a heading.
4. **A slug of the modifier inline at the call site** -- `style::strong()
   .remove_modifier(Modifier::BOLD).add_modifier(Modifier::ITALIC)` in the
   `view.rs` match arm. One row, one edit, and no new word in the vocabulary.
   ADR 24 keeps the vocabulary in `style.rs` for the reason a second place to
   spell a style is a second place to disagree about it.
5. **A new record**, as opposed to editing ADR 63's decision in place or
   reopening ADR 24. Amendments are how this repository records a change of
   mind; a rewritten ADR 63 would leave no trace that a topic ever wore the
   cursor's weight.

## Decision

A topic's row is the row every task gets -- no weight, no dimness, no reversed
cell, the same ink as the task beside it -- with a slant on top, and nothing
else. `style::topic()` is that style: `Modifier::ITALIC` on a default style.

The cursor keeps its row whole. A topic the hand stands on is drawn `cursor()`
and is *not* slanted, because one row cannot carry two of the surface's styles
and the hand is the more useful of the two: the glyph already says which row it
is, and a slanted cursor row would say the row is a topic first and the hand's
place second.

The slant is chosen over any other single attribute because a task's row never
wears it. Weight is the cursor's, dimness is what is done or held, an underline
is the part of an example the human types, reverse is a failed badge; italic
was free, and it was already the answer pane's mark for an emphasised word, so
a human has one meaning to learn for it rather than two. It is also drawn on
terminals that have no bold at all, which is where ADR 63 recorded the surface
already degrading to a glyph.

The `✚` stays. It says a row is a topic in a glance a slant may not survive --
a terminal with no italic, a font whose slanted face is faint -- and it is the
mark a human reads first. What changes is that it now says the only thing the
row says besides its face; it no longer carries the difference between a topic
and the hand.

## Consequences

The queue reads as one list. A topic is a row of it with a slant, a task is a
row of it plain, the hand's row is heavier than both and opens with `⟶`, and the
eye sorts rows by weight into "the row I am on" and "the rows I am not" -- which
is the only distinction weight can carry when only one row at a time is heavy.

Cost: a topic is quieter than it was. On a surface with no italic it is the `✚`
and the words, and a human who wanted topics to stand out of a long list more
than ADR 63's cross already made them stand out will not get that from a slant.
That is the human's call to reverse, and ADR 63 is where it would be reversed.

The stories that hold this are
`crates/pearl-tui/tests/layout-tests.rs::given_a_root_list_with_a_topic_when_it_is_drawn_then_the_cursor_row_is_heavy_and_the_topic_is_only_slanted`
and
`crates/pearl-tui/tests/layout-tests.rs::given_the_cursor_on_a_topic_when_the_list_is_drawn_then_the_row_is_the_cursor_and_not_slanted`.