# 81. Why a row typed into a line waits like every other row

Date: 2026-12-04

## Status

Accepted

Amends [73](0073-why-a-row-a-human-writes-waits.md) on what a row typed inside
a line does.

## Context

ADR 73 made a row a human writes land held, so the list could be composed
before any of it was paid for. One case was left out: a task typed into a topic
that was not stopped joined the line's motion and started as soon as it landed.
The reasoning was that the line was already spending, so one more part cost
nothing new to decide.

That exception made the key's price depend on state the screen does not show.
The same `a`, in the same place, on the same list, started work when a sibling
part happened to be running and waited when the line was stopped or empty -- and
the human decided before pressing Enter, which is before any of that is on the
screen. The row that waited also read `◇` while its sibling read `▶`, two
answers to the same keystroke.

ADR 79 then removed the other half of the same asymmetry: a carried row keeps
its state, so a row that is moved into a going line keeps whatever it had. The
two rules together say one thing -- the place decides nothing about whether
work runs -- and the exception was the last place saying otherwise.

## Options considered

- Keep joining the motion: fewer presses when a human adds a part to a line
  already at work; the list costs nothing extra, because the line is open. The
  human cannot tell the two outcomes apart before the key is pressed, and a
  mistyped part spends a round.
- Make every typed row wait, in every place: one rule for one key, `◇` always
  means "yours to start", and `␠` on the topic starts the parts together. The
  human presses one more key when the line is already going, and never spends
  money typing.
- Make every typed row run where the line is going, and let the human stop it:
  the opposite asymmetry, and it makes `a` a key that spends without saying so,
  which ADR 73 exists to prevent.

## Decision

`land` waits for form and not for place: a task a human types lands held
wherever it lands, inside an empty topic, inside a stopped one, and inside one
that is at work. The `line_stopped` test and the "a going line carries the new
part" exception are gone, and the placement's wake of its host is decided by
that one flag, so landing beside a running part neither starts the new part nor
reopens anything for it.

The rule for rows that are not typed is unchanged: a part the model nests under
a row that is already named lands free, because that is a line being divided
rather than a list being composed.

## Consequences

`a` costs the same in every place and at every moment, and the row it makes is
the one the human started: `◇` until `␠`.

A topic whose parts are at work can now collect waiting parts, and `␠` on the
topic runs them together -- which is the same key that would have been pressed
per part before, now said once.

Cost: adding a part to a line that is already going costs one more keystroke
than the exception did, and a human who expected the list to keep its momentum
finds the new row waiting with `◇` beside a `▶` sibling -- the rule is now the
same one everywhere, so the screen has to explain nothing.
