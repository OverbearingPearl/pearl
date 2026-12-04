# 71. Why the key that moves a row also stops it

Date: 2026-12-04

## Status

Superseded by [76](0076-why-take-refuses-work-in-flight.md): `t` no longer
stops a working row, it refuses one, and a lift stops only what was free to
start. Amended by [72](0072-why-a-move-gives-the-run-back.md)
on what happens after the stop: the row goes on where it lands, so a move
is a detour and not a decision to stop; and by
[73](0073-why-a-row-a-human-writes-waits.md) on why a row has to be stopped to be
lifted at all -- the human's own words now land held, so the row worth stopping
is one that has been let go, not one whose typing has just ended.

## Context

A row placed on the list is queued, and the runner dispatches whatever is
queued: a task typed into `a` is running within the same second it lands. The
key that picks a row up refused work in flight (`take` took a queued, paused or
finished row and nothing else), so the row a human had just typed was the one
row they could not move. The workaround was `space` and then `t`: a key they had
to be told about, on a screen whose row said `t take` and never said why it did
nothing.

The refusal was written when the alternative looked worse -- something is using
the row, and a row that moves under a running loop is a row whose entries are
being written somewhere else. But the queue is one tree behind a mutex (ADR 17)
and an entry is written for a task by id, not by position, so a lift is a list
edit the runner never reads. What the refusal actually protected was the
human's money: a lift of a running row stops a round in flight.

That is the same round `space` stops. So the choice was never "move it or keep
the work": it was "move it in one key or in two", and two is the version that
needs explaining.

## Options considered

- Keep the refusal and teach the workaround: the row offers `t take`, the key is
  refused, and the sentence names `␠ pause` as the way. One more sentence in a
  place nobody reads while aiming.
- Take refuses, `space` lifts: one key that pauses and another that moves, with
  two words for one act and a state in between that the human has to keep in
  their head.
- Stop the row on `take`: the key the human pressed is the key that stops the
  work, the hand holds a stopped row, and it goes on from there when it is put
  down and run.
- Let the row run and lift it anyway: the loop keeps writing entries for a row
  that is no longer where it was reading it, and a topic that reopens has a
  running part it never dispatched.

## Decision

`take` stops the row it lifts. Work in flight is paused where it was -- frame,
rounds and before-images kept -- and only then taken off the list, so a lift is
always a stopped row.

- `Verb::Take` accepts every state but `AwaitingInput`: a question standing is
  the row asking for its answer, and a lifted row would leave the loop waiting
  on nobody.
- A row with a part running is refused (`QueueError::WorkInFlight`), because a
  part is not the row the human pressed the key on, and stopping work they did
  not name is not what the key means.
- Every refusal comes before the stop, so a take that is refused leaves the
  queue exactly as it was.
- The surface says it: `t` on a running row reports `stopped "x" where it was; a
  places it, ␛ puts it back`, and a stopped row put down inside a topic says
  `the row is stopped, ␠ runs it` instead of promising a run that will not
  happen.

## Consequences

A row can be rearranged from the moment it lands, which is the moment a human is
most likely to want it: the list stopped having a state that only `space` could
leave. The row that comes back out of the hand is stopped, which is the honest
reading of what happened to it -- the work it did is kept and `␠` is one key.

Cost: `t` on a row that is working stops a round in flight, and a round costs
money that has already been spent. The human pressed a key that named moving, so
the sentence says the row was stopped -- but the money is gone, and no key here
can give it back.
