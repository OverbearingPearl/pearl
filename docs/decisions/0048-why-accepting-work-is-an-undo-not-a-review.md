# 48. Why accepting work is an undo, not a review

Date: 2026-11-29

## Status

Accepted. Amended by [89](0089-why-a-topic-is-a-work-line.md): a lane's
landing is now one revertible op, so a second writer is allowed, and the
runner no longer steps one task at a time.

## Context

The queue exists because the human's attention is the scarce resource (ADR 2),
and the surface gives it one focus (ADR 11). Every operation pearl performs can
already be taken back: an edit keeps its before-image (ADR 8), a shell op keeps
a baseline (ADR 13), an undo names the one op it took back (ADR 28), and the
store keeps one copy of each unchanged file rather than one per command
(ADR 32). The product has therefore never run on "ask first"; it runs on "do
it, show it, take it back".

Git worktrees make a second writer affordable: a lane can have its own checkout
in tens of milliseconds, its work is attributable by diff, and its revert is
scoped to its own tree. That raises the question this record answers: should a
lane's work be accepted by review before it reaches the trunk?

A review gate asks the human to read a diff and judge it. For the person this
product is for -- someone who shapes the queue and reads reports, not diffs
(ADR 2) -- that is a decision they cannot make, asked once per lane. Its cost
does not fall with use; it grows with the number of lanes, and the queue becomes
a second backlog, which is the thing it was built to replace.

## Options considered

- **A review gate: the human reads a diff and approves a merge.** Safe on
  paper, but it asks for the one judgment the audience cannot make, and charges
  it per lane. A gate that cannot be performed is worse than no gate: it
  produces the feeling of approval without the reading.
- **No parallel writer, ever.** Coherent, and it removes divergence rather than
  reconciling it. But it does not remove reconciliation: a fan-out returns text
  and not files (ADR 15), and a human editing while a run is in flight is
  already a second writer whose edits `z` can take back. It also caps the queue
  at one unit of work, which is a scheduling accident rather than a principle.
- **Land automatically, and make the landing one revertible op.** The trunk
  stays the place work lands, the report is what the human reads, and the undo
  is the channel for being wrong. Chosen.

## Decision

A unit of work is accepted by landing, not by approval. A landing is allowed
only when it can be taken back as one op: the log records the base commit and
the commits a lane brought, so one undo puts the trunk back. Tests are the only
automatic gate; a conflict or a red test stops the landing and names the files
rather than asking a question. The human's channel is the report and the undo,
not a diff.

Concurrency follows from this rule instead of preceding it: a lane may write in
parallel only when its landing is one revertible op, and the number of unlanded
lanes is capped, because unlanded work is a backlog whether or not it is
reviewed. Until a landing can be taken back as one op, no second writer is
enabled -- which is why the runner still steps one task at a time.

## Consequences

The definition of done grows "landed": a task that finished in a lane and did
not land is not done. The surface offers "revert this lane", not "accept this
diff". The log grows a lane record (base, commits, op). A merge that cannot be
reverted as one is refused before it happens.

Cost: the only automatic check is the project's tests, so a semantic break the
tests do not cover lands silently and is found by the human, or not at all. That
is the price of removing a gate the audience cannot perform, paid in the same
currency as everything else here -- the undo -- rather than in attention. A
landing is also a new op class whose before-image is a commit range rather than
a file: until a story proves that revert, the second writer stays closed.