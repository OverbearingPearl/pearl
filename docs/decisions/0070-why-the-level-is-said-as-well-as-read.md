# 70. Why the level is said as well as read

Date: 2026-12-04

## Status

Accepted

## Context

The help has said for a long time that `a` on a topic puts the task inside it,
and the code read the level off the cursor's parent instead, so the task landed
beside it. That disagreement was settled the other way: a row that holds work is
a place, so naming it is opening it, and a topic can finally receive its first
part -- a case that had no route at all, because the level was read from the row
above and an empty topic has no row above.

The reading that fixed it introduced one hole. Standing on a topic means inside
it, and that is the whole of what the cursor can say, so the level beside a
topic became unreachable. A root that holds nothing but topics -- which is what
a root of work looks like once the topics are written -- has no row a root task
can be put beside, so no new root task could be written at all. Lifting a part
out of a topic had the same shape: every landing place the cursor could name was
inside some topic.

The usual answer is to put the two cases under different keys: `a` beside,
`i` inside, or a second key that opens a topic as a *place* rather than a
*thing*. Every version of that trades one rule for two. `a` and `i` are the same
place seen from its two ends -- the back and the front -- so giving them
different levels makes the pair mean something the row cannot draw, and a human
who learned one has learned a different key than they think.

## Options considered

- Keep the level read from the cursor, and make a root task reachable some other
  way: a key that appends at the root whatever the cursor says. This works for
  one case and leaves the other, because a part taken out of a topic then has
  two rules for where it goes back.
- Put beside and inside on different keys: two rules where there was one, and
  the pair of ends stops being a pair.
- Make the level a state the human sets before typing, and show it in the
  prompt: a value that is read by default, said when the reading is wrong, and
  cleared by the next move of the cursor.
- Ask after the fact -- place it, then offer a key to move it out: the row
  lands somewhere the human did not mean, and the repair is a second command for
  a mistake the screen could have prevented.

## Decision

The level words land on is an aim, and an aim is either the cursor's reading or
a level named outright (`Aim` in `queue.rs`). `place_level` answers from it for
every placement, so the answer the surface reads is the answer `place` uses.

- A step out (`u`, `⌫`, and the style's own key: `⇦`, `h`, `^`) aims at the
  level above the row the cursor stands on, stepping the view out at the same
  time. A step in (`⏎`, and `⇨`, `l`) narrows to the row and aims inside it.
- A move of the cursor, a narrow and an unnarrow all aim back at the cursor,
  because a level said about one row is not a claim about the next one.
- A lift pins the aim to the level the lifted row came from, so the hand is not
  re-read through the topic it was handed: a part taken out of a topic goes back
  to the level it was standing on, not inside the topic it was carried over.
- `append` and a new topic name the root outright (`Position::Root`), because a
  convenience caller has no cursor to read.
- The prompt says which level is in force while the words are typed
  (`append in "parser": `, `append at the root: `), the row that lands says
  where it went, and a landing that woke a stopped topic says that too.
- A move is undoable: `Z` puts the row just moved back where it came from, and
  the line that reports the move names the key, because the rule drops it on a
  narrow window. A merge is not undoable, because it spends a title, so
  dropping a topic on a topic asks twice.

## Consequences

One rule covers append, insert, a taken row's move, and a root that holds only
topics: the words go where the aim says, and the aim is the cursor's reading
unless the human said otherwise. The two cases that had no landing place have
one, and it is the same key in every style.

Cost: the level is now a thing that can be said as well as read, so the screen
has to say which one is in force -- a prompt that named only the verb would let
a human type a task into a topic they had stepped out of and not know it. The
surface pays for that in the prompt's label, in a notice when the aim changes,
and in a legend that has to offer `Z` only when there is a move to take back.
