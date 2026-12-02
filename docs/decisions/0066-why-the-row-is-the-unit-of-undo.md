# 66. Why the row is the unit of undo

Date: 2026-12-02

## Status

Accepted. Amends [8](0008-why-edits-are-anchored-and-revertible.md),
[13](0013-why-shell-revert-is-a-workspace-baseline.md) and
[32](0032-why-a-before-image-waits-on-disk.md) on what the unit of undo is.

## Context

The undo was per op: each `bash` captured a baseline, each `edit` and `write`
kept one file's two sides, and `revert <op>` / `revert_bash(op)` took back that
one op. A row that read for forty rounds and then wrote in three had thirty-nine
op ids a human never saw and three the log named, and undoing a mistake meant
undoing three ops in the right order -- a handle nobody can hold. The human
asked for one unit: the row.

## Options considered

- Keep the op as the unit and offer "undo the row" as a loop over its ops: two
  vocabularies for one act, and the ledger's per-op entries stay the thing the
  code reasons about.
- One baseline per row, taken before the row's first write: the smallest unit
  a person can name, one image per path for the whole row.
- A git commit per row: history in the tree, but the row would have to be
  committed on a branch the human did not ask for, and a tree with no git is
  still a tree pearl must be able to undo.

## Decision

A row is one undo. `revert` takes no argument and `u` takes nothing: both go
through `Ops::take_back(task)`, which takes back every write the row made, in
reverse order, so the earliest before-image lands last and the tree is how the
row found it. One before-image per path per row is kept -- the first state of
the row -- which is also what bounds the ledger's memory: twenty rewrites of a
two-megabyte file cost two megabytes, not forty.

The check that protected one op still stands and is now per path: the newest
write's fingerprint is compared with what the tree holds, and a file written
afterwards by the human or by another row refuses the whole undo, naming it.
What the sentence says is unchanged -- paths restored, commits landed since --
because an undo of files never undoes a commit.

## Consequences

The op id stays in the log and in `[op N]` on a tool's answer, as a handle for a
human reading the transcript, and nothing asks a human to name one. A landing is
recorded under the row that asked for the child, because the trunk changed
during that row's round and the child's copy is thrown away. A step that used to
be two entries in the ledger is now one, and a step that was an op of a row
another row cannot see is not reachable from the surface at all.

Cost: a human who wants back only the last of a row's five writes cannot have
it -- the row goes back whole, and the way to keep a piece is to copy it before
the undo. A file the human edited after the row wrote it refuses the whole row,
which is stricter than refusing one path, and the sentence names the path so the
reason is readable.
