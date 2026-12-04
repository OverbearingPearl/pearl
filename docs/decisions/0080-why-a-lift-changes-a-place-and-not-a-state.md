# 80. Why a lift changes a place and not a state

Date: 2026-12-04

## Status

Accepted

Supersedes [76](0076-why-take-refuses-work-in-flight.md) and
[77](0077-why-a-kept-row-stays-stopped.md).

## Context

ADR 76 refused to lift a row at work, and ADR 77 made every door that ends a
carry keep the stop the lift had just made. Both were written to keep one rule
-- "a move does not change whether a row runs" -- and both broke it: a lift
stopped a running row, so pressing `t` and pressing `␠` cost the same round.

The premise behind the pair was that a row off the list cannot receive an
answer. That premise is about the place, and the answer is not addressed to a
place: a round is written for a task id, and the runner holds that id while the
row stands anywhere. The list is a way to read and order the queue, not the
thing the runner looks up. Once the entries are named by id, a lifted row can go
on being written for, and the hand can hold work that is over in a few seconds.

The refusal had a second cost: it made the key's answer depend on invisible
state. The row offered `t take` or not depending on whether anything under it
was running, so the same list showed two different keyboards on two rounds, and
the human read the row to learn which key they had.

## Options considered

- Keep the refusal (ADR 76): the row stays put and works, and two keys move a
  row that is running. The lift never has to answer for an answer in flight, but
  the key is missing exactly when the human is looking at work they want to
  rearrange.
- Let the lift stop the row (ADR 71's rule): one key moves and silences, and the
  human pays for a round they did not name, in a currency the screen shows only
  afterwards.
- Let a lift be a place change: `t`, `a`, `␛` and `Z` never write a row's state,
  a running row stays running off the list, and a stopped row lands stopped.
  Nothing is refused, the row's own badge is the answer, and no key spends money
  by being pressed.

## Decision

A lift is a place change and asks the row nothing. `Tree::take` refuses nothing,
stops nothing, and writes no state: it records the place, detaches the row, and
returns. `place_node`, `put_back` and `undo_move` likewise change only where the
row stands -- the `stop_where_it_stands` calls and the `WorkInFlight` refusal are
gone, and `Verb::Take` accepts every form in every state.

A row at work goes on working in the hand, because the runner's entries name the
task, not the place it stood in. The row is drawn off the list while it is
carried, and its hole is drawn where it will land.

Because a part can settle while its topic is in the hand, the landing tells the
place what happened: `place_node` and `put_back` notify the parent, so a line
whose last part finished in the hand reads as finished when the row comes back
rather than staying open on a part that is over.

## Consequences

`t` is offered on every row, and the row's badge is the whole answer to "will
pressing it cost me a round". `␛` and `Z` are pure no-ops on state, so a human
can carry a running row for a minute and put it back having changed nothing.

The rule is easy to state and to test: no key that names a place writes a state.

Cost: a row at work is now off the list while it is in the hand, so the one
place it was still readable was the hole and the hand's title -- a human who
lifts a running row and then looks for its round finds it in the hole, not on a
row with its progress beside it. And a running row carried for a long time may
settle in the hand, which the landing has to report rather than the row.
