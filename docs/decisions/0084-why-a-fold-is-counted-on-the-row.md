# 84. Why a fold is counted on the row

Date: 2026-12-09

## Status

Accepted.

## Context

Every number this design is tuned by was chosen by reasoning: `keep = 12`,
`step = 16`, `KEEP_BYTES = 200`, `HEAD_CHARS = 60`, the quarter of the fold
point the tail may weigh, the 0.375 the fold point is drawn at. ADR 36 says so
about its own number -- "tuned to a night that was measured, not a law" -- and
no night has been measured since, because the readings that would measure it
were not all kept.

The cache rate was kept twice over: `Cost::cached` on every bill, and a rate on
`Gauge` for the status row. The folds were kept for a running window only, in a
`Gauge` map that is empty again when the window is reopened, and the notice that
announced each fold is the one line a long report scrolls past. The rounds a
refusal made the request leave out were counted to build one sentence in the
request and then forgotten: they are the only words this design really does take
away, and no surface has ever said how many.

So a human watching a night could not answer the question the design is
answerable to -- is folding paying for itself -- and every proposed change to a
knob could only be argued from arithmetic about averages.

## Options considered

**A statistics file beside the log, and a command that reads it.** A second
artifact with its own schema, its own write path, and its own chance of
disagreeing with the log. Rejected: the numbers are about a row, and the log is
already the row.

**A per-round cache rate on every bill.** The rate a bill could carry is the
round's own, which jumps with whatever the round happened to add: the round that
reads a file has a different rate from the round that answers, and neither is
the figure a human acts on. Rejected in favour of the row's total, which is
what a night is spent on.

**Keep the `Gauge` map and draw it in the status row.** The map is per launch
and dies with the window; a human who reopens a directory in the morning reads
the row's bill from the log and would read its fold count from nothing.
Rejected: a reading that lives only in memory is a reading the next window does
not have.

**Count them on the row's cost.** One struct the surface already draws, one
place the log already keeps, and the same shape for a fold, a refusal and the
rounds it cost. This is the decision.

## Decision

`Cost` carries three more counts -- `folded`, `window_full`, `left_out` -- added
like the others, defaulted when absent, and summed when costs are. The runner
records them at the three places they happen: a results fold that put new stubs
on the wire, a page taken, and the refusal branch, where the rounds dropped from
the front are counted as they are dropped.

The report draws them once, under the round bills: `ledger  89% cached · folded
once · the window was full once, 10 rounds left out`. Only what happened is
printed -- a row that never folded and never overflowed has no line, because a
zero is a claim about a thing that did not happen -- and the row's tail is left
as it was, since a queue row is one line and its readings must stay comparable
down the column.

A fold is counted once per round in which new stubs appear, not once per stub:
the seam is what a request pays for, and the number of outputs behind it is the
notice's business, not the ledger's.

## Consequences

A night can be read back: the fold count against the cache rate says whether
the seam is buying anything, and a nonzero `window_full` names the rows whose
fold point was wrong for the model, with the rounds that cost. `folded` is what
`step = 16` and the quarter can now be moved against; before it, moving them was
an argument.

The counts are per row and per launch: a topic that aggregates its children sums
them without knowing which child folded, so the line answers "was this line of
work expensive to fold" and not "which row did it".

Cost: three fields on a struct that everything that reads a bill deserializes,
and a line in the report drawn from numbers whose meaning a reader has to learn
once; a fold in a fan-out child is counted on the child and only seen through
the parent's total.
