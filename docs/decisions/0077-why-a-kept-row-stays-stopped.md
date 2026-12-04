# 77. Why a kept row stays stopped

Date: 2026-12-04

## Status

Superseded by [80](0080-why-a-lift-changes-a-place-and-not-a-state.md).

Supersedes [72](0072-why-a-move-gives-the-run-back.md).

## Context

ADR 72 gave a row's run back when it landed, so `t` then `␛` was a no-op and a
move cost no round. That premise was "rows land running": the row a human moved
was almost always working, and a resumed landing restored the state the lift
had interrupted.

ADR 73 removed the premise. Rows a human writes wait, and ADR 76 removed the
lift's own stop for anything in flight, so the row a human carries was already
stopped before the hand touched it. Resuming it on landing would then be the
move *starting* work the human had not started: a paused row put down runs
again, and a stopped topic wakes because a part was moved into it. The rule
"a move does not change whether a row runs" held, but it held in the wrong
direction -- it made placement a start key.

## Options considered

- Put the run back at every door: `t`, `a`, `␛`, `Z` all restore a run the
  human had explicitly paused; a move becomes a way to spend money, and the
  surface has to say `; it goes on` after most moves.
- Keep the row stopped at every door: a row is in the position the human put it
  and in wait until they say `␠`; the sentence after a move says what the row
  is waiting for.
- Resume only a row that was running before the lift (ADR 72's rule, with
  `running` still in `Restore`): the row cannot be running when lifted any more,
  so the field is always false and the branch is dead code wearing a promise.

## Decision

A carried row keeps the stop, and every door that ends a carry leaves it
stopped: `place_node`, `put_back` and `undo_move` may all stop work
(`stop_where_it_stands`) and none of them resumes it. `Restore` no longer carries
whether the row was working; there is no branch left to give a run back.

Placing a topic stops what is inside it, and a landing into a stopped or
finished topic reopens the place (it is `Queued` again, so the runner will read
it) without clearing the stop -- the new work waits with the rest. The line
says so: `; it stays stopped, ␠ runs it`, for a task, and for a topic whose
parts are stopped.

## Consequences

`t`, then `␛` restores the row's place and its stop, and `␠` is the one key that
gives it back. `Z` behaves the same way.

The reason a row waits after a move is always visible: either the notice line
just said `it stays stopped, ␠ runs it`, or the row's `◇` says it.

Cost: a move now costs a second key when the human wants the row to work
afterwards, and the surface cannot tell a row the human meant to stop from one
that stopped because it was moved -- both end the same way.
