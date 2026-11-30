# 58. Why the loop may add a round mark to a tool answer

Date: 2026-11-30

## Status

Accepted

## Context

The model and the loop share one conversation, and until now the only thing the
model learned about the round it was in came from the tools it called. A live
log showed what that cost: of 655 rounds, 225 carried exactly one tool call, and
merging only the rounds that read something would have saved 18.4M of 39.3M
tokens. The model was not being lazy about it -- it could not see that each of
those rounds re-sent the whole conversation. It also could not see the wall: the
rounds a launch may spend are set by the human (`rounds`, 64 by default), and
the model learned of that number only by being stopped for it. And a file read
twice, unchanged, was answered with the same text a second time, because the
tool has no memory and the loop said nothing.

Every one of those is a fact about the round, and the round is the loop's.
Telling the model is the cheap half; telling it without paying for the sentence
twice is the part that decides where the sentence goes.

## Options considered

**Say nothing and teach the person to read the bills.** The human can already
see 47 rounds of one read on the report. But the model plans the round, and a
plan made blind is the defect; a human reading the bill afterwards is a
post-mortem, not a fix.

**A system message at every round.** The clearest place for the loop's voice,
and the most expensive: a house fuses the prompt from its first byte and bills
what matched at a fraction, so a message inserted anywhere before the tail
rewrites every byte behind it. ADR 36 moves the fold line in groups of sixteen
for exactly this reason. A line per round would cost the whole conversation,
every round.

**A line appended to the tool answer.** The answer is already new bytes at the
tail; a sentence appended after it invalidates nothing. It reaches the model in
the same round it describes, which is the only round it can still change.

**Refuse a round that asks for one read.** The request is billed when it is
answered, so the refusal is paid for before it can be delivered; ADR 38 says the
runner is the loop and not a strategist; and a model can spend its remaining
rounds arguing with the refusal. The bill is the wrong place to draw the line.

## Decision

The loop may append a line of its own to a tool answer, never to the preamble,
and never to the log:

- `[round N of M]` on every tool answer, so the budget is a number the model can
  plan against rather than a wall in its way;
- one nudge after four rounds in a row that each asked for a single `read` or
  `search`, because three readings in one message are the round the ground asks
  for;
- `[unchanged since round N]` for a file read again with the same arguments and
  the same body, but only while the first copy is still whole in the window
  (`KEEP_RESULTS` answers are kept), because a pointer to text that has been
  folded away is a lie.

The log keeps the answer as the tool gave it. A replay rebuilds the
conversation without any of these lines, and the next round adds its own.

## Consequences

The model can see the wall before it hits it, and a run of single reads is
named in the round it can still be changed in. The prefix is untouched: the mark
sits after the newest answer, and the bytes behind it do not move.

A bill line and a tool answer are no longer byte-identical: a reader comparing
the wire to the log finds one extra line per answer, and the log is the record.
A deduplicated read depends on the fold's keep window, so the constant that
decides folding now also decides when the loop may point back; raising the one
without the other makes the loop lie.

Cost: the loop now speaks inside the model's conversation, which is a step
toward the runner being a participant rather than a pipe. It is bounded to
facts about the round -- never what to do next -- but the boundary is a
sentence in this record and not a line of code.
