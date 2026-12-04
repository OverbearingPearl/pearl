# 76. Why take refuses work in flight

Date: 2026-12-04

## Status

Superseded by [80](0080-why-a-lift-changes-a-place-and-not-a-state.md).

Supersedes [71](0071-why-the-key-that-moves-a-row-also-stops-it.md) on what
`t` does to a row that is working.

## Context

ADR 71 made `t` stop the row it lifts, so a row could be rearranged in one key:
the stop was the safety, and the human's press named moving, so the row's round
was spent on what they asked for. The rule worked because rows used to be
started by the key that placed them -- the row a human lifted was one the
runner had already begun.

ADR 73 changed which row is in the hand: rows a human writes wait, so the row
worth moving is usually one that is already stopped. What was left of ADR 71
was the expensive half -- a row at work, lifted, pays for a round that is
stopped mid-answer and never sees its frame again unless the human presses
`␠`. `t` was a key that named moving and stopped work.

Worse for a place: taking a topic with a running part stopped the topic's own
row and left the part running, so the hand held a row whose work was still going
somewhere else -- the exact thing the refusal in ADR 71 was written to prevent,
moved one level up.

## Options considered

- Keep stopping the row at the lift: one key for move and stop, and the human
  who wanted only to rearrange pays for a round they did not name. The cost of a
  key that stops work is money, and it is invisible on the row until the notice
  line says so after the fact.
- Refuse on `QueueError::WorkInFlight`: the row stays where it is and works, the
  hand stays empty, and the sentence names `␠` as the way to stop it first. Two
  keys, but each names exactly one thing.
- Pause only the parts, leaving the row: the hand holds a row whose parts can
  still write, which is the state ADR 71's refusal existed for.

## Decision

`t` refuses work in flight. `Verb::Take` does not accept `Running` or
`AwaitingInput` on the row itself, and `Tree::take` refuses a row with any
descendant in either state (`QueueError::WorkInFlight`), so a place holding a
running part cannot be lifted.

Every refusal comes before anything is stopped: a refused take leaves the queue
exactly as it was. A row that is paused or waiting is still taken, and the lift
stops whatever inside it was free to start (`stop_where_it_stands`), because a
row off the list has nobody writing for it and a part that starts while the
hand holds its topic would spend a round for a row that is nowhere.

The surface says which of the two happened: the row offers `t take` only when
the queue would take it, and a refused press reports `it is still running; ␠
stops it, and then the row can move` -- `a part of it is still running` when the
running work is a part, because the key the human pressed was on the place.

## Consequences

A row at work is moved in two keys: `␠` stops the work the human named, `t`
moves the row. A queued row that has not started is moved in one, and so is a
paused one, and a topic is moved when its parts are settled or stopped.

The hand always holds a row that is stopped, so a landing can keep the stop
without claiming a round was abandoned (ADR 77).

Cost: the key that moves a row can no longer be the key that silences a round
the human had already paid for -- and a human who presses `t` on a working row
learns the work is still going from a sentence rather than from a stopped row,
which is the second press ADR 71 wanted to remove.
