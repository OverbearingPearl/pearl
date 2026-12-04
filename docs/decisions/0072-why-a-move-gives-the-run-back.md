# 72. Why a move gives the run back

Date: 2026-12-04

## Status

Superseded by [77](0077-why-a-kept-row-stays-stopped.md): a landed row keeps
the stop it was lifted with. Amended by [73](0073-why-a-row-a-human-writes-waits.md) on its
premise: rows no longer land running, so the row a human moves is usually one
that was waiting to be started.

## Context

ADR 71 made `t` stop the row it lifts, so a row could be rearranged in one key
instead of two. It was right about the lift and wrong about the landing: the stop
outlived the move. A row put down somewhere stayed stopped, the line said `the
row is stopped, ␠ runs it`, and every move ended with a keypress the human had
not asked for and did not necessarily know about.

The same stop made the two undo paths false. `␛` on a lifted row says `the task
is back where it was`; the row came back paused, so it was not where it was and
it was not doing what it was doing. `Z` puts a move back and left the row
stopped in the same way. Both are keys whose whole promise is that a mistake
costs nothing, and both charged the round the row had been in.

Rows land running -- a queue that waits for a hand is a list, not a queue -- so
the row a human moves is almost always a row that was working. That made the
stopped landing the normal case rather than the edge.

## Options considered

- Land stopped and teach `␠`: two keys per move, the second on the row just left,
  and a rule ("moving stops work") that has to be remembered for every drag.
- Keep the row running through the carry: ADR 71 already pays for the stop, and
  a row writing entries while it is off the list is a row whose parent changed
  between two rounds. The stop is what makes the carry safe, so this trades a
  keypress for a race.
- Give the run back at the landing: the stop lasts exactly as long as the carry.
  The row is off the list, nobody is writing for it, and when it comes back the
  queue puts it in line again.

## Decision

`Restore` carries whether the row was working when it was lifted, and every door
that ends a carry puts the run back: `place_node`, `put_back` and `undo_move`
all resume a row that was running. A row the human had stopped before lifting
stays stopped, because the rule is not "a move runs things" but "a move does not
change whether a row runs", and that has to hold in both directions.

The surface says which of the two happened, because a stopped row and a row at
work look the same on a line that only names a place: `; it goes on` when the run
came back, `; the row is stopped, ␠ runs it` when it did not.

## Consequences

`t` then `␛` is a no-op again: no keypress, no stopped row, no round abandoned.
Moving a working row costs the round only in the sense that the round was
paused and resumed -- the frame is kept and the work done is not repeated, which
is the same bargain `␠ pause` has always made.

Cost: a move can now wake a topic by itself. A running row put inside a stopped
topic reopens it and the row goes on, which is a spend the human did not name
with the key they pressed -- the line says `runs again` for it, as it did for
typed words, but the key said "move". The alternative was a stopped row and a
second key, and this document is about which of those is the smaller burden.
