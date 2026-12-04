# 68. Why the row writes the page that replaces it

Date: 2026-12-03

## Status

Accepted, amends [7](0007-why-folding-is-a-projection.md) and
[41](0041-why-folding-is-the-only-word-for-a-shorter-context.md). Amended by
[75](0075-why-a-page-leaves-the-last-few-rounds-readable.md), which keeps the
last few rounds out of the page's range.

## Context

Folding was a model call of its own: when the history passed the fold point,
the loop sent the covered range to the summariser -- a second request, billed
at a window's price, whose answer nobody but the loop read -- and kept the
summary as the `Role::Fold` entry that stood in for the range (ADR 7).

Three things were wrong with it, and each was measured on this repository's
own log. The call cost a full window to buy a shorter conversation, on the
rounds that were already expensive. Its output was the summariser's idea of
what mattered, and the summariser was not the row: on one log a row answered
a question with the number 17 taken from a list of four glyphs, folded the
rounds around the list, and then spent fifty rounds re-deriving which glyph
17 was, while its own summary recorded that the list was gone. And the
thresholds that decided when to fold -- a minimum to make it worth doing, a
tail to keep, a head and tail to keep of each message -- were eight numbers
nobody could set, patched one at a time as each failure was found.

The row that has been working knows what it established, what it tried and
what it learned, and it is the one that will read the page back. It writes
that page in the same answer that does the round's work.

## Options considered

- Keep the summariser and give it the row's own words as guidance. Still a
  second call, still the summariser's judgement, still eight numbers.
- Fold every message to a fixed size. What a fold needs to keep is not a size:
  it is a fact, and the fact is in the row's head, not in the bytes.
- Have the loop write the page itself, from the bills and the tool calls. It
  would write what happened, which is the half the row already has; what the
  page is for is what the row made of it.

## Decision

The page is the row's. Every round carries the room left in the window, and
when the window is nearly full the words ask the row to write the page it
would want to read if its own rounds were replaced: what it has established,
what it tried and what it learned, what is left. The block is taken out of the
answer, stored as the `Role::Fold` entry with the `covers` range it stands in
for, and the answer itself is what the human reads. No second request is made,
no summary is written by anyone else, and a page covers the sequence up to the
round before the one that wrote it, so a later page reaches back to the start
of the conversation (ADR 16).

What the summary call used to be kept for -- that a fold is a projection and
the log keeps every word (ADR 7) -- is unchanged: the page is one more entry
in the log, and a replay that reads it sees what the row knew, not what a
stranger thought it knew.

## Consequences

A fold costs nothing to make and cannot disagree with the row it stands for.
The room line is the only trigger, so a row folds when it is told the window is
nearly full and not before, and a row that never writes a page is a row that
reaches the window full -- where the loop drops whole rounds from the front,
says how many, and leaves the log to hold them.

Cost: a page is only as good as the row that wrote it, and a row that reads
drunk writes a drunk page. Rows that never fold never pay, but a row that
works through a long stretch without one re-sends every round it has, and the
old automatic summaries were at least uniform. The page's own rewrite is
billed at full price on the round after it, because it moves the head of the
conversation; the cache notice names that fall, and there is no second notice
for it.
