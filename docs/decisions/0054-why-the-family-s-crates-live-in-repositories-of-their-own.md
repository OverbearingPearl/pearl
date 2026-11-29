# 54. Why the family's crates live in repositories of their own

Date: 2026-11-29

## Status

Accepted

## Context

Five crates of this design are not about a queue. `pearl-gwt` and its macro
crate write a story and hand it a room; `pearl-text` is a character buffer with
a caret; `pearl-emacs` and `pearl-vim` are key tables over that buffer. Each was
written to be published on its own (ADR 53), and each was a directory of this
workspace, so its proofs ran inside a suite of 955 stories about dispatch,
folding and sandboxing, and a change to the story macro was proven by running
PEARL.

`cargo package -p pearl-gwt` also failed with `no matching package named
'pearl-gwt-macros' found`: publishing one member out of a workspace publishes
the queue along with it.

## Options considered

**Leave them in the workspace until they are published.** Price: a reader who
finds the story macro finds a terminal agent, the macro's suite is PEARL's
suite, and the first publish is also the first time the crate is built without
its neighbours.

**Extract them now into public repositories, and keep this workspace's
dependency on them by `git`.** Price: a build needs the network, and
`cargo package` here fails until the family is on crates.io.

**Extract them and publish to crates.io in the same change.** Price: the API
still moves whenever an async or spawning story is converted, and the compile
errors of the macro have no test, so the first publish would be immediately
followed by a versions bump on four repositories.

## Decision

The five crates live in four repositories named after them: `pearl-gwt`
(holding `pearl-gwt-macros` beside the runtime it feeds), `pearl-text`,
`pearl-vim` and `pearl-emacs`. The personal configuration repository gave the
name back: it is `pearl.emacs.d`, and it is checked out where a personal
configuration belongs, at `~/.emacs.d`. Each repository carries the suite as a
`ci/` subtree, its own
`config/ci.toml`, `AGENTS.md`, `LICENSE` and a workspace manifest holding the
metadata a published crate needs. This workspace depends on them by
`git` and `version`, so the day they are published only the source changes.

Nothing is published yet: conversion of the async and spawning stories, and a
test for the macro's own refusals, come first.

## Consequences

`config/ci.toml` here names the layers of this repository's crates only, and
the `gwt` layer is gone because no crate in this repository is below `core`.
`make test` here no longer runs the family's stories; a change to the macro is
proven in `pearl-gwt`'s own suite first, and this workspace's `Cargo.lock`
second. The version lockstep that kept the pair in step is now two manifests in
two repositories. ADR 53's note still holds: `gwt!` expands to paths rooted at
`::pearl_gwt`, so the dependency's name cannot change downstream.

Cost: a change that crosses the seam -- a new effect ticket, a `Key` variant --
is two commits in two repositories and a lock bump here, and until the family
is published this workspace cannot be built without the network.