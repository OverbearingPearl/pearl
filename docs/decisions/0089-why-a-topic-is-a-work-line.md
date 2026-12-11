# 89. Why a topic is a work line

Date: 2026-12-11

## Status

Accepted

## Context

ADR 48 allowed a second writer once a landing could be taken back as one op,
and ADR 49 delivered that landing for fan-out children. The queue, however,
still handed out one row at a time: the runner owned a single conversation,
and a human who put two unrelated topics in the list waited for one to finish
before the other began. That is a scheduling accident, not a promise; the
surface already has the word for independent work.

A topic scopes a conversation, not a set of files (ADR 30). Bare rows under the
root share the default conversation. Those two shapes are exactly the two
kinds of serial line the product already promises: a topic's parts go in
order, and the loose rows go in order. What is missing is the ability to run
one of each, or two topics, at the same time.

The trigger must stay with the human. `space` already releases a row; adding
a second key, a selection, or a concurrency mode would ask someone who shapes
a queue to learn a scheduler. Fan-out is a different mechanism: the model asks
for it, children work in copies, and their files arrive by landing. It does
not contend for the write lane and must not be folded into one.

## Options considered

- **Run every queued row concurrently.** Maximum overlap, but it breaks the
  product's own order: the rows of a topic are a serial conversation, and
  loose root rows are the default line. It also makes every row a potential
  second writer of the trunk.
- **Let the human select rows to run together.** A second way of organizing
  work beside the topic, with a UI for selection and batch operations that
  ADR 11 deliberately left out.
- **Give two topics separate worktrees.** ADR 49 rejected a landing that only
  works in a repository; the product works in any directory.
- **One runner per line, one writer of the trunk.** The human already said
  which work belongs together by making a topic. The runners share the queue,
  log, ledger, gauge and provider; they differ only in the conversation in
  hand, and they take the write lane when a call needs the tree.

## Decision

A launch runs up to four work lines at once. A topic is a line of its own;
every bare row under the root shares the default line. Each line runs its rows
in the order the queue has always given them. A runner claims one row per
line and holds that line until the row settles, so a second runner cannot be
handed work from the same line while it is in flight.

The trunk has one writer at a time. The lane is taken inside the tool call:
a row about to edit, write or run a command that may write waits there, with
a note on the row and a bound on the wait, then continues the same round. It
is never paused between rounds, because a pause would send the request again
and pay twice for work already done. A fan-out is outside this rule: its
children write copies and land by fingerprint, and a refused landing names
the path rather than asking a lane.

## Consequences

Two topics now progress together; a human who wants them serial puts both on
the same line. The report pane still reads the focused row, so several lines
can run while the human reads one story at a time. A waiting line says so in
its activity, because an unexplained stopped row would be read as a hang.

The provider is shared through an `Arc`: four runners ask one endpoint through
one set of credentials. Scratch is per line, so two commands cannot read each
other's captures (ADR 90). The undo ledger stays one linear record: writes are
still one op at a time, and the row remains the unit (ADR 66).

Cost: a line that holds the lane inside a long command or a human question
makes the other lines wait, up to the bound; that is the price of one trunk
with a linear undo. A reader's view of a file can change while it reads if
another line wrote that file first; the report is the place that has to say
so, and the tree's fingerprints are how it can.
