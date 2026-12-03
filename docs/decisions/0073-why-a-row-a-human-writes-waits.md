# 73. Why a row a human writes waits

Date: 2026-12-04

## Status

Accepted, and it takes back the premise of [72](0072-why-a-move-gives-the-run-back.md)
that rows land running. Amended by
[74](0074-why-the-row-leads-with-the-rows-keys.md) on the cost below: the legend
now keeps the key this decision's landing line names.

## Context

Every row landed `Queued` and the runner took it at its next look, so the row a
human typed on the surface was working before they had finished reading the
list they were writing it into. `a`, the words, Enter -- and a round was billed
before the list existed. Putting a row in front of it, renaming it, stepping
into the topic it was landing in: all of that happened to work in flight.

ADR 71 answered this by making `t` stop the row it lifts, and ADR 72 gave the
run back when the row came down. Both are right, and both are about a stop
carried inside a move. But the stop was in the wrong key. The reason the human
was moving the row is that the list was still being written, and a list being
written is not work. Paying for it and then rearranging it is the sequence the
queue was imposing on the one thing it asks the human to do.

The bill is not small. A round is a model request, and a request can rewrite
files. Writing three rows and deciding what order they go in cost three
requests, spent on rows whose text was still being decided.

## Options considered

- Land running and keep `t` stopping (the state after ADR 72): right for the row
  and wrong for the list. The human writes, the queue spends, and only then does
  the arrangement begin -- with the first row already in flight.
- Land stopped only when the queue is idle, or only behind other work: two rules
  for one question, and the human cannot tell which of them applied without
  looking at the runner.
- Land stopped and name the key: every row waits for `␠`, a list is released
  with `!`, and nothing a human writes costs anything until they say so.

## Decision

`Landing` is a property of the placing, not of the row. `place` is the queue's
own door and lands `Free`: a follow-up a settled row leaves, a part a task is
being divided into, anything the runner writes is work already under way, and a
part that waited for a keypress nobody was standing at would park the line it
belongs to with nothing on the screen to say why. `place_held` is the surface's
door and lands the row `Held`: `Queued` with the flag the scheduler already
skips, wearing `◇` instead of the `·` of a row the runner is about to lift.

`␠` starts one held row, because it is already the key that lets a stopped row
go on and the row's own word says which reading applies. `!` starts the focused
row and every row after it, which is how a list written in one sitting begins in
one keystroke -- it was the resumed-list key and it is the same question.

Two rows do not wait. A topic is a place and has no round of its own, so it
lands like a place; and `n` puts a part inside a row that is already named, so
the part lands free. A held part would also be a trap: `ready` stops at a held
child, so the parent would idle with the reason filed one level down.

A topic that receives a waiting row still opens -- a held place hides
everything inside it, and a place that says "done" is not looked at at all -- but
opening is not running, so the landing line says `; ␠ runs it` and drops the
`runs again` warning it used to add: nothing was spent.

## Consequences

The list is composed before it is paid for. A row written and then moved,
renamed, or put in front of costs nothing, which is what the two previous
decisions were spending keys to approximate. `t` still stops a working row,
because a row released with `␠` and a row resumed from a launch are both working
rows, and the move that carries one is still a stop carried for the length of
the carry.

The cursor has to be allowed to stand on a held row, and it did not used to be:
`carry_cursor` skipped held rows as "a key nobody presses". With every row
beginning held that rule would leave the cursor on the row that just finished
while the whole list waited. It now prefers a row that can move and takes a held
one when there is nothing else, which keeps the old reading for a row the human
paused and gives the new one a place to stand.

Cost: one keypress per row, and a queue that no longer starts what you type.
`pearl run` is unchanged -- one task, fire and forget -- but the surface is now
a place where writing and working are two acts, and a human who types a row and
walks away gets nothing done. That is the trade: the mistake this prevents is
silent and costs money; the mistake it introduces is visible and costs a key.

Cost: two doors into one operation, and the difference between them -- who wrote
the words -- is not in the type. A caller that picks the wrong one either spends
a request or stalls a line, and only the story that exercises the door says
which it got.

Cost: on a narrow terminal the row's own keys are the ones the legend drops.
A hundred columns showed `a add · A topic · 1|2|3 panes · f files · z undo · y
copy · i first · t take…`, so `␠ run` was off the line for a row the human comes
back to. The landing line names the key at the moment the row is written, which
is when it is needed, and `◇` plus the help carry it after that.

**Settled by [74](0074-why-the-row-leads-with-the-rows-keys.md):** the row now
has its own order of groups, `ROW_GROUPS`, with the keys that act on the row
before the one key that reshapes the screen -- so the same hundred columns keep
`␠ run` and yield `1|2|3 panes`. Help keeps the table's order, because there a
group is a page; the words are the table's in both places.
