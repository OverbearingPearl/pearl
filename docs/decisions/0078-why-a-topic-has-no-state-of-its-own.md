# 78. Why a topic has no state of its own

Date: 2026-12-04

## Status

Accepted

Amends [69](0069-why-a-topic-s-row-wears-no-style-of-its-own.md): a topic's
row still wears no style of its own, and it no longer wears a state badge
either.

## Context

A task's badge answers a question about that task: is it queued, running,
paused, settled. A topic's badge answered a question about work the row does
not own. The state was derived -- any part settled or started read the place as
`Running` (`state_read` in `queue.rs`) -- and the row wore `·` until the first
part moved, then `▶`, then `✓` once every part had settled. The derived state
was never stored, so the badge and the queue's own reading of the row lived in
two places, and the one the human saw was the one no key could act on.

`␠` on the row made the mismatch visible. The badge said the place was running,
so the legend offered `␠ pause`, and pressing it held the row and nothing
inside it: the parts kept their rounds, the badge became `◇`, and the parts
went on writing. The row said "stop" in the one place where stopping meant
"stop nothing".

The same badge made `✓` mean two things. A place settles when its parts do, and
the row already says `done/total`; the badge repeated the count in a glyph that
a paused part would contradict.

## Options considered

- Keep the derived state and the badge, and make `␠` act on it: the row would
  have a state whose only key pauses other rows, and the badge would be the
  only place a paused part was not drawn.
- Keep the state but drop the badge: the legend would still offer `␠ pause` on
  a row that cannot be paused, and `Verb` would still have arm for a form the
  runner never dispatches.
- Give the place no state: the row says what it is (`✚`, `done/total`), the
  parts say what they are doing, and the one key that acts on a place asks the
  parts it holds.

## Decision

A place has no state of its own. `state_read` is gone; the topic arm of `Verb`
refuses `Hold` and `Run`; a topic's row wears `✚` at the badge's column and no
badge at all.

`␠` on a topic asks its parts, and only the parts it can act on:

- any part stopped (`Paused`, or `Queued` and held): every stopped part runs --
  the key says `␠ run`;
- otherwise, any part free to start: every such part is held -- the key says
  `␠ pause`;
- a part at work -- `Running` or `AwaitingInput` -- is never touched by the key
  on the place; it is stopped on itself, with the key pressed on it, because a
  place is not the row the human named.

The count `done/total` and the parts' own badges are what the row says about the
work inside it, and `Queue::children_settled` still decides when the place has
finished for the runner. The legend reads its word from the parts
(`parts_can_run` / `parts_can_pause`), so the key the row offers is the key the
queue would take.

## Consequences

A topic row is drawn `⟶ ✚ parser 0/1`: the cross, the title, the count. No
separator dot, no state, no `◇` -- a place in the hand looks like a place.

A place with parts in flight does not offer `␠ pause`, because the key would
stop nothing; the parts' rows offer it, and that is where the stop belongs.

Cost: the row no longer says at a glance whether anything inside is going. A
human looking at a collapsed line reads `3/4` and has to look at the part that
is not settled to learn whether it is running or waiting.
