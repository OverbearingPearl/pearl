# 13. Why shell revert is a workspace baseline

Date: 2026-11-24

## Status

Accepted. Amended by [31](0031-why-pearl-s-own-state-is-not-part-of-a-baseline.md),
[32](0032-why-a-before-image-waits-on-disk.md),
[35](0035-why-an-unchanged-file-is-recognised-by-its-timestamp.md),
[66](0066-why-the-row-is-the-unit-of-undo.md) and
[88](0088-why-a-shell-undo-restores-only-the-paths-the-command-changed.md):
pearl's own state is left out of the capture, the bytes wait on disk rather
than in memory, a file that has not changed is recognised by its stat rather
than read again, and a shell op now restores the paths the command changed
instead of the whole tree.

## Context

ADR 8 makes file edits revertible: each write keeps a before-image, and
`revert` restores it. A shell command gets no per-write hook — it is arbitrary
code, and the sandbox (ADR 5) confines where it can write but cannot take a
write back. The user's requirement is that every operation class is both
confined and revertible, including under concurrent subagents: a `bash` op
that creates, edits, or deletes files must be undoable by op id, the same
promise the edit path already keeps.

The OS-level answers do not cover the platforms we ship. OverlayFS gives real
copy-on-write isolation but is Linux-only and needs a user namespace; macOS
has no equivalent unprivileged primitive, and Windows has none at all. A FUSE
overlay would work everywhere but adds an external kernel-extension dependency
(macFUSE/WinFsp) that the user must install — the same complexity transfer
ADR 4 refused for LSP.

## Options considered

- OverlayFS per op: real kernel copy-on-write, but Linux-only; macOS and
  Windows would still need a second mechanism.
- A FUSE userspace overlay: cross-platform in theory, but requires macFUSE or
  WinFsp installed by the user, an external dependency with its own lifecycle.
- Classifying commands (git checkpoint, trash instead of rm): covers only the
  commands it knows; an unknown command silently loses the promise.
- Snapshot the whole workspace before the op, diff and restore after: pure
  Rust, identical on every platform, coarse but total.

## Decision

Every `bash` op captures a `Baseline` of the workspace before it runs: every
work file keyed by relative path, skipping `.git` and build output. At the time
this record was written, the op id was reported in the tool output and
`revert_bash(op)` restored the whole tree from that baseline, then consumed it.
ADR 66 made the row the unit of undo and ADR 88 replaced the tree restore with
the paths the command actually changed; neither result is described by the
original sentence. Each op owns its before-images, so taking one back never
touches another's. The baseline was whole-tree, so two agents sharing a tree
could not revert safely; each child of a fan-out therefore works inside its own
copy, and ADR 15 carries that decision.
The command's output is captured through a per-op file inside the root and
removed after reading, so diagnostics reach the model under every sandbox.

## Consequences

Every operation class the agent has — edit, write, bash — is confined and
revertible by the same promise. The original revert was coarse: it restored the
whole tree to the op's start. ADR 88 keeps the per-file granularity that was
missing here by diffing two captures, so an undo writes only the paths a command
changed and refuses one written afterwards. A row's writes still come back
newest-first (ADR 66). Large workspaces pay a tree walk on each side of a
command; the skip list keeps repositories and build output out of the capture.

Cost: a workspace-sized walk on each side of a shell op, paid for the per-file
answer that the original whole-tree restore could not give.
