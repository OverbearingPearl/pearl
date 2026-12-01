# 51. Why the cursor is weight and a glyph of its own

Date: 2026-11-29

## Status

Superseded by [63](../0063-why-the-cursor-holds-column-0-and-a-topic-wears-a-cross.md)

## Context

ADR 45 answered a reversed cursor row with an underline and kept `▶` as the
glyph that says where the hand is. A human using the queue reported both halves
of that answer: the gutter's `▶` is the same glyph a running task's badge wears,
so the mark for the hand and the mark for the state read as one symbol in two
columns; and the line under the cursor's row is noise on a list read line by
line -- "无需下划线".

The collision is not cosmetic. `▶` in the gutter and `▶` in the badge column
are one cell apart on a running row, so a row that is both running and focused
wears the same glyph twice and the human cannot tell which one moved when a key
is pressed. The underline is a second, quieter version of the same error: it
marks a row for a fact the row already states in its first cell, and it turns
each row the hand passes over into a ruled line.

## Options considered

1. **Keep the underline and change the badge.** The running task would lose
   `▶`, and the badge column -- the one place the states are read down a pane --
   would be the thing that moved. Rejected: the badges are a vocabulary the
   human scans, the cursor is one mark that moves.
2. **Keep `▶` and drop the underline.** The smallest diff, and it leaves the
   two marks identical on the one row where both apply.
3. **A glyph of its own and weight.** `❯` in the gutter, which no badge wears,
   and bold on the row, which the terminal draws from its own foreground. The
   eye finds the hand by the mark's shape first and by its weight second.
4. **Colour.** Not available: the surface names no colour (ADR 24), and a
   terminal's palette is not something PEARL can see.

## Decision

`style::cursor()` is weight alone, and the cursor's row opens with `❯ ` in the
gutter. A running task keeps `▶` in the badge column; the two glyphs never
stand for each other. No row in the queue is underlined or reversed.

The stories that hold this are
`crates/pearl-tui/tests/layout-tests.rs::given_a_root_list_with_a_topic_when_it_is_drawn_then_the_cursor_row_is_heavy_and_nothing_is_underlined`
and
`crates/pearl-tui/tests/layout-tests.rs::given_a_running_task_and_the_cursor_on_another_when_the_list_is_drawn_then_the_two_marks_are_different_glyphs`.

## Consequences

A topic is bold too (ADR 11), so weight alone does not say "cursor": what sorts
the two is the glyph the row opens with, which is why the glyph is the half of
this decision that cannot be dropped. The underline survives only where ADR 44
put it, on the part of an example the human must type, and nowhere else; a
screen showing both the queue and a typed example uses underline for exactly
one meaning again.

Cost: the cursor is quiet -- a `❯` and a heavier weight, not a band -- so a
human scanning for a highlight finds weight rather than a block, and a terminal
whose bold is faint falls back to the glyph alone. Losing a glyph in a font
that lacks `❯` costs the first cell of every row, which is why the glyph must
stay a plain ornament rather than a private-use icon.