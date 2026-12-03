# 74. Why the row leads with the row's keys

Date: 2026-12-04

## Status

Accepted, and it settles the cost [73](0073-why-a-row-a-human-writes-waits.md)
left open.

## Context

ADR 73 made the words a human writes land held, and the line that reports the
landing names the key that starts the row: `added at the root; ␠ runs it`. The
line is a moment. The legend is what is left when it scrolls away, and on a
narrow terminal the legend was not naming that key at all: the row is fitted
from its end, and the table's order put `1|2|3 panes` third, so a hundred
columns showed

```
 a add · A topic · 1|2|3 panes · f files · z undo · y copy · i first · t take…
```

The key that reshapes the screen survived and `␠ run` did not. The row is not a
reference: it is the keyboard of the row in front of the cursor, read the way a
key is read -- the two or three that answer the situation, without scrolling.
Ordering it by the table's order is ordering it by nothing, because the table's
order is where a verb was written and it already interleaves the groups
(`f`, then `X`, then the work verbs, then `z` undo, then `Z`).

## Options considered

- Widen the fit, or shorten the words: the row is already at the edge of what a
  hundred columns hold, and a word shortened is a word learned twice.
- Take the panes key off the row and print the layout in the header beside its
  reading: the header is where a knob is learned because its number is there,
  and there is no number for which windows exist.
- Keep the table's order and accept the cut: that is where it was, and what it
  costs is the key the landing line has just named.
- Give the row its own order of groups and leave help the table's.

## Decision

`ROW_GROUPS` is the row's order: **start** (a, A), **work** (i, t, r, s, ␠, R,
!, c, Z), **record** (f, y, z), **ask** (/ , T), **set** (S, :), **look**
(`1|2|3`). Within a group the table's order still holds, so the row and help
never disagree about which key comes first inside its own group.
`key_groups()` walks that list; `help_groups()` keeps walking `VERBS`, where a
group is a page and a page is found by scrolling to it.

The groups are ordered by what the hand is doing, in the order it does it: write
a row and shape its level, set it going and adjust it, read what it did, ask
about it, change a setting -- and the one key that changes the screen comes
last, because it is the one key that leaves the row.

## Consequences

At a hundred columns the row now reads

```
 a add · A topic · i first · t take · r rewrite · s steer · ␠ run…
```

The key the landing line names is still on the row when the line is gone, and
the panes key yields, which is what a narrow window should give up first. `f
files`, `y copy` and `z undo` move to the right of `c cancel`: they are readings
of a row and they are read after the row has run, which is where a hand meets
them anyway.

Cost: two orders over one table, and a reader who learned one no longer knows
the other. Help still names every key in the table's words and the row still
refuses a key the queue would not take, so the two can disagree only about
sequence -- which is the thing each is right about in its own medium.

Cost: a complete row is now about a hundred and ninety columns, so a terminal
that wants all of it has to be wider than one that wanted the old row. Nothing
that a hand reaches for while writing moved; what moved is what it reaches for
afterwards.
