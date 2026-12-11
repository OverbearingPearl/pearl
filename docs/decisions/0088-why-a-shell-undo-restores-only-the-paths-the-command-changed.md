# 88. Why a shell undo restores only the paths the command changed

Date: 2026-12-11

## Status

Accepted. Amends [13](0013-why-shell-revert-is-a-workspace-baseline.md),
[28](0028-why-undo-replays-one-operation-instead-of-a-tree.md) and
[66](0066-why-the-row-is-the-unit-of-undo.md) on the shape of a shell write.

## Context

ADR 13 gave a shell command a whole-tree before-image because an arbitrary
command has no per-write hook. That shape kept every undo possible, but its
restore walked the current tree and removed every path the snapshot had never
seen. Undoing a row that had run bash therefore deleted files written later by
the human or by another row. A file op had a per-path before-image and a
fingerprint check since ADR 28; a shell path had neither, so the same `z` could
mean a precise file undo or a tree-wide rollback with no sign which. ADR 28
called that the remaining lie and left the fix for later.

The first user-visible failure was a refusal that ate the receipt: a path
written after the row refused the undo, but the ledger had already dropped the
row, so a second `z` said nothing was taken back. That was repaired. The larger
promise -- an undo may not take back work that came after it -- was still
broken for shell paths.

## Options considered

**Keep the tree restore and say so.** A sentence naming the blast radius after
the fact leaves the lost files gone. Asking before it turns a one-key undo into
a confirmation dialog, which ADR 48 rejects as a gate on the human's attention.

**Confine a command to declared paths.** That changes what `bash` means and
asks the model to know its own footprint before running. The sandbox confines
where a command may write but cannot name what it will write.

**Capture the tree twice and keep the difference.** The walk before the command
already exists; a second walk after it yields the paths whose bytes moved, with
both sides, in the same shape a write or a landing already uses. The cost is a
second walk and one ledger entry per changed path, paid by commands only.

## Decision

`bash_revertible` captures the workspace before and after the command.
`Baseline::diff` returns the paths whose bytes differ, with a `None` side for a
file the command created or removed. `Ops::record_shell` anchors those paths to
the workspace root and stores them as per-path images alongside the `HEAD` the
command started from.

`take_back` treats those paths exactly like the paths of a named write: it
checks each against the bytes on disk, refuses the whole row and names the path
when somebody wrote it afterwards, and restores only those paths on success.
`report` and `elsewhere` name the same paths the undo can check, so neither the
screen nor another row has to guess a command's footprint. If the after-capture
fails the op is not recorded and the tool result says why; a command whose
undo cannot be promised is better reported than silently left unclaimable.

## Consequences

Undoing an early shell row no longer deletes files a later row created. A shell
path written after its command refuses the row, so a human's edit wins over the
undo. A command that changed a whole directory now costs one entry per file and
restores each file's bytes without removing the directory itself.

A second workspace walk is paid for every command. Before-images stay on disk
under content-derived names as ADR 32 describes; the tree is never held whole.
Commits are still outside the image -- the sentence names how many landed since
the command, as ADR 13 requires.

Cost: one extra tree walk per command, one ledger entry per changed path, an
unrecorded op when the second capture fails, and directories left empty where
the old tree restore would have left them empty too.
