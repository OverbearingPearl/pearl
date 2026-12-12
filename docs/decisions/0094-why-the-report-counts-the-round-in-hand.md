# 94. Why the report counts the round in hand

Date: 2026-12-12

## Status

Accepted

## Context

A bill is written when a round ends, so the report itemised every round except
the one the human was waiting on. A row at work showed the activity line --
`asking the model`, the tool it called -- with no number for how long that had
been going on. The row's own clock counted the whole stretch, which is the
wrong scale for a wait inside one round: a row on four rounds says `4m` even
when the fifth has been waiting for thirty seconds.

The architecture said a wait is a number and not a new number. That rule kept
one reading on one row, but it left the report silent at the moment the
number would have been read. A spinner would not have helped: a frame cannot
be asserted on a screen or read back in a story.

## Options considered

- Keep only the row's whole-stretch clock. Rejected: it does not answer how
  long this round has taken, and a bill with no predecessor on the screen
  gives the human nothing to watch.
- Draw a spinner beside the activity. Rejected: a frame is not a reading and
  cannot be asserted; it hides the question rather than answering it.
- Draw the round in hand as one more round line, ending in the column where
  the bill will stand, with `so far` in the place of uncharged tokens. Chosen.
  The reading stops when the state leaves Running and the bill takes its
  place, so the two are one number at two moments, not two competing clocks.

## Decision

The runner starts a clock on the row at the moment it starts the request. The
report draws that clock as `round N  in flight ... <time> so far` beneath the
bills already written. It is folded into the report's digest by whole seconds,
so a pane drawn ten times a second does not lay out the same answer ten times
a second for a digit nobody reads that fast. Time waiting for a human is not
work: the clock stops when the row leaves Running, and a resumed row starts a
new one.

## Consequences

The report now itemises the round being waited on as well as the rounds that
are over. A human can tell a slow round from a slow row without subtracting
bills, and a story can assert the number while work is still in flight.

There are two time readings on a working row: the row's whole stretch at the
right of its title, and the round in hand under `round` in the report. They
answer different questions and sit in different panes; a reader who treats
them as one number will be wrong about a row with several rounds.

The live line carries no tokens. It is a wait, not a charge, and naming a
bill before the endpoint has answered would put a number on the page that no
ledger can confirm.

Cost: one instant on the node and one call at each round's start; one extra
line in a running report and one layout a second while it ticks. A row waited
on by a human has no clock, because that time is not work.
