# 56. Why a settled row leaves a line, not its rounds

Date: 2026-12-04

## Status

Accepted

## Context

Every request carries the conversation so far, so an entry is paid for once by
the round that wrote it and again by every round after it. Round 10 put steering
at the boundary for the same reason in miniature: a note is worth what the
rounds after it do with it.

What that arithmetic does to a finished row was measured on this repository's
own log: a session of ten rows made 390 requests and sent 14.6M prompt tokens,
of which 94% were prefix-cache hits, and 61% of the tokens the log holds were
written by a row that had already settled -- an upper bound, since the window
fold takes some of them too -- and each of those was paid for again by every
request that followed. The rounds of a row are read once, by the human who
asked for them, and then carried by every request of every row that comes
after: one task's working charged to the next task's answer.

The window fold does not reach this. It fires when the window is nearly full,
so a row's rounds live until the conversation is about to overflow, and a
session whose rows are short enough never folds at all. Fold is also the only
place a fold *can* go without lying: the log keeps every round, and a fold is a
projection over it (ADR 7).

## Options considered

- **Leave it to the window fold.** The conversation stays whole and the price
  stays. On the log above, the nine-tenths figure is not a corner case: it is
  what a session that finishes things looks like.
- **Fold every row's rounds including its answer.** Cheapest, and it takes the
  one thing the next row needs. A conversation of lines is not a conversation.
- **Trim tool output as it arrives.** Bounds one entry and not the shape of the
  prompt; a session of small outputs costs the same as before, and a run loses
  the text it may need in the same round.
- **Fold a settled row to its request, its last word, and a count.** The next
  row reads what was asked and what came of it, which is what a conversation is
  for, and the working stays in the log where a human can open it.

## Decision

When a row settles -- answered, failed, or cancelled -- the runner folds its
working to one line and writes that line into the log as a summary covering the
range (ADR 7). The request and the last word stay outside it. For a row that
answered the last word is the answer; for a row that was stopped it is the note
saying so, and the rounds before it are working like any other.

The fold ends at the last entry the row spoke to the human with, so a row cut
off mid-round keeps the round it was in, with its output beside it. That is not
about honesty: a fold that took a tool call and left its result builds a request
the endpoint refuses.

The floor is the window fold's own `min_fold_tokens`. A one-round row carries
about what its line would, and a line per greeting is a conversation made of
lines.

## Consequences

A settled row costs one line instead of its rounds, and the saving compounds:
the line is charged to every later request too.

The row's rounds are no longer on the wire, so a later task cannot quote them.
It can ask for the log, read the row's report, or do the reading again -- and it
has to, where before it could lean on work it had not done. The line says how
many rounds and how many bytes are behind it, so the choice to go back is an
informed one.

A row still in hand keeps its rounds: it is in the middle of something, and its
own rounds are what it is about to answer from.

Cost: a conversation after a long session reads as a list of conclusions, and a
human scrolling back through the log and the screen no longer agree about what
the model was shown. The report is where the difference is legible.
