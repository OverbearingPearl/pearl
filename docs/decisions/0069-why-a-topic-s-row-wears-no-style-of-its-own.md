# 69. Why a topic's row wears no style of its own

Date: 2026-12-03

## Status

Accepted, amended by [78](0078-why-a-topic-has-no-state-of-its-own.md): a
topic's row wears no state badge either.

Supersedes [65](superseded/0065-why-a-topics-row-is-a-tasks-row-slanted.md)

## Context

ADR 24 gave the surface four attributes and no colours, and ADR 63 put the
cursor at column 0 and a cross in front of a topic. ADR 65 then gave a topic's
row the one attribute no task wore -- a slant -- because a topic is a row of the
list and not a heading over it, and weight would have made it the weight of the
cursor's row.

A slant is the attribute a terminal is least obliged to draw. Many fonts have no
italic and some terminals synthesise it by shearing the glyphs, which at two
cells of indent reads as a row drawn by accident; on a screen the human reads
for hours it is the first thing that stops being information and starts being
noise. The cross had already done the work ADR 65 gave the slant: `✚` in front
of a row says it is a topic, and it says it in a column that never moves.

## Options considered

- Keep the slant: a topic is told from a task by two marks instead of one, and
  the second one is the one the terminal may not draw.
- Make a topic heavy: it becomes the cursor's weight, which is what ADR 65 was
  written to avoid.
- Dim a topic: dimness is what is done or held, so a topic would read as a
  finished row.
- Leave the row plain and let the cross say it: one mark, drawn everywhere, in
  a column the eye already reads.

## Decision

A topic's row is drawn exactly as a task's row is drawn. No weight, no dimness,
no underline, no reverse and no slant; the `✚` it opens with is the whole of
what makes it a topic, and the cursor's weight still says where the hand is.

`style::topic()` is deleted rather than left returning the default, so a later
change cannot quietly reintroduce a mark the human asked to be rid of.

## Consequences

A list of topics and tasks is one weight of type, and the only differences in it
are the glyphs and the badges; the surface uses four attributes instead of five,
and none of them is one a terminal may skip. A topic under the hand is the
cursor's row and nothing else, so the hand is the one thing on the screen that
is heavy.

Cost: a topic is less visible at a glance than it was, and a human who reads the
left column for structure now reads the cross instead; on a line whose text
starts with a glyph of its own the two can sit close enough to need a second
look, and the surface has no other mark to offer.
