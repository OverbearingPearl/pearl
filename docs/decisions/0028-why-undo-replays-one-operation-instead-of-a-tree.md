# 28. Why undo replays one operation instead of a tree

Date: 2026-11-25

## Status

Accepted. Amended by [66](0066-why-the-row-is-the-unit-of-undo.md) on the unit
of undo and by [88](0088-why-a-shell-undo-restores-only-the-paths-the-command-changed.md)
on the shape of a shell write.

## Context

`z` promised to take back "the last file change the model made through its
tools" (README, help), and it did not. The ledger recorded only `bash`, because
a shell command's before-image was the whole workspace and nothing else had a
snapshot to restore. `Workspace::revert` and `revert_all` existed and were never
called; the file tools' snapshots lived for the length of one `Workspace`.

Two further faults hid behind that. Every agent started its op counter at zero
and shared one `Ops`, so two tasks wrote `op 0` over each other and `z` took
back whichever insert the map kept. And `baseline::restore` was a whole-tree
restore: it walks the current tree and deletes every path the snapshot does not
know, so taking one op back destroyed everything written after it, including the
human's own edits.

## Options considered

**Record every tool call in one whole-tree snapshot per op.** Simple, and
already written: `Baseline::capture` before each call. The price is the restore
above -- correctness is only restored by deleting other people's work.

**Record each operation's own footprint.** A shell command still needs the tree
(it can write anywhere), but `edit` and `write` name their file. Keeping that
file's before and after bytes makes the revert a single write, leaves every
other path alone, and makes it possible to refuse when the file no longer holds
what the op wrote.

**Rely on git.** Not every workspace is a repository, and a human's uncommitted
work would be at the mercy of a stash.

**Hand the model a revert tool and let it decide.** The promise is the human's
(ADR 16); an undo that needs the model to still be running is not an undo.

## Decision

An op records the paths it touched with their two sides: a shell op records
the paths its command changed (`Entry::Shell`, ADR 88), and `edit`/`write`
record the one file as a `(before, after)` pair (`Entry::File`). `Ops` owns the
id counter, so two registries over one ledger never share an id, and `z` takes
back the focused row's writes (ADR 66) rather than whichever entry the map
happens to hold.

A file op is undone only when the file still holds exactly the bytes the op
wrote. When it does not, `z` says so -- "{path} changed after that write, so it
was left alone" -- and leaves the file. Taking back an older op therefore never
undoes a newer one, by the human or by the model.

## Consequences

`z` now reaches edits and writes, which is what the help sentence and the README
already claimed. The tool that failed records nothing, so no key leads to an
undo that does nothing. [88](0088-why-a-shell-undo-restores-only-the-paths-the-command-changed.md)
later gave a command a footprint by diffing the tree on both sides, so the same
path rule covers a shell write and an undo no longer takes later work with it.

The row, not the op, is the unit of undo (ADR 66): `z` takes back every write a
row made, newest first, so the tree is how the row found it.

Cost: two shapes in the ledger instead of one, a conflict rule the human can
meet (`z` refusing with a sentence), and a shell op that can still outrun the
restore.
