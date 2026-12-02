# 64. Why a repository outside the tree is inside the write root

Date: 2026-12-02

## Status

Accepted

## Context

A row working inside a submodule could change four files and not commit them.
`git add` failed on `<gitdir>/index.lock` with `Operation not permitted`, and
the row had nothing to act on: the same command from a shell outside pearl
succeeds. The launcher had named `~/Projects/elisp` as the tree, and that tree
is a checkout of a submodule whose repository lives in
`~/Projects/.git/modules/elisp` -- one directory above the walk, and outside
every grant the sandbox makes.

The shape is not exotic. A submodule, and a linked worktree, keep `.git` as a
one-line pointer to a repository somewhere else, and every write a commit makes
lands there: the index, the message, the objects, the refs, the reflog. A write
root that names only the tree therefore gives a row a repository it can read
and cannot commit to, which is the one thing a repository is for. A plain
checkout, whose `.git` sits inside the tree, has always worked -- so the same
instruction meant one thing in one repository layout and something else in the
next.

ADR 18 fixed what the boundary is made of: writes only, the workspace plus the
scratch roots. This record extends the workspace side of that sentence with the
repositories the workspace is part of.

## Options considered

- Tell the row to commit from a shell outside pearl: the work is done and the
  repository is half usable, which is the state this record exists to end.
- Grant `~/Projects/.git` wholesale: the fix for one submodule becomes write
  access to every repository on the machine, including the ones no row is
  working in.
- Move the index with `GIT_INDEX_FILE` into the tree: the index is one of five
  things a commit writes, and the other four stay denied. It also invents a
  commit the real repository's index does not know about.
- Copy the repository into the tree and point `.git` at the copy with
  `--git-dir`: the commit lands in the copy, and the human's repository never
  learns about it.
- Name the repositories this tree is part of: one `git rev-parse` for the tree,
  one `git ls-files -s` to find the gitlinks, one more resolve per submodule,
  and the grant is exactly the repositories a command in this tree commits into.

## Decision

The write root is the tree, the scratch roots, and the repositories the tree is
part of: its own git directory and common directory, and those of the
submodules it records, two levels deep. The directories are resolved before
they are named (the sandbox matches resolved paths), a repository already
inside the tree adds no rule, and the answer is cached per root because it
costs processes and sits on the spawn path.

The same three loops exist on all three platforms, so `Policy::WorkspaceWrite`
means the same thing on macOS, Linux and Windows: a command can commit in any
repository its tree is part of.

## Consequences

A row can commit where a human could, in a plain checkout, a submodule, or a
linked worktree, and the reason it could not is gone rather than documented.

Two things follow that the sandbox now allows and the undo still does not
cover. `objects/`, `refs/`, `hooks/` and the repository's own `config` are
writable through the grant, so a command can do anything `git` can do to that
repository: rewrite history, set a hook, change a remote. And an undo restores
files from a baseline that skips `.git` by design (ADR 13), so a commit outlives
the undo that takes its files back; the revert now says how many commits landed
since, which is the honest half of not fixing it.

What bounds the damage is what already bounded the row: outbound network is
loopback only, so a commit cannot be pushed anywhere, and the human can see the
history the row left.

Cost: pearl's write boundary is now "the tree, its scratch, and the
repositories that tree belongs to", which is a longer sentence to hold in the
head than "the tree" -- and a nested submodule three levels down is still out
of reach, with launching pearl in the inner tree as the answer.
