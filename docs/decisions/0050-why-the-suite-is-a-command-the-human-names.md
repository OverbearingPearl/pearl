# 50. Why the suite is a command the human names

Date: 2026-11-29

## Status

Accepted

## Context

A landing is the only check a piece of work gets without a reader (ADR 48),
so something has to run before the files stay. Pearl cannot know what "the
tests" are: a repository may be a Cargo workspace, a Makefile, a directory of
scripts, or nothing at all, and the command is a fact about the project, not
about the language in front of us.

## Options considered

- **Guess from the files.** `Cargo.toml` means `cargo test`, `package.json`
  means `npm test`. Cheap, and wrong exactly where it matters: a workspace
  whose suite is a `make` target, a repository with two suites, a package
  whose script does nothing. A guessed command that passes is a green light
  nobody can see through.
- **Assume `make test`.** One convention, unverifiable, and it fails on every
  repository that does not have it.
- **Refuse landings until a suite is named.** Honest, and it switches off
  M125 everywhere there are no tests, which is most places a human starts.
- **A command named in the config.** One line the person writes once, run in
  the trunk at settle. No new surface, no guessing, and the same words a
  terminal would use.

## Decision

`tests <command>` names the suite in `~/.pearl/config`; `tests -` forgets it.
After a child's files are applied and before the landing is recorded, pearl
runs the command with `sh -c` in the trunk and reads its exit status and its
last three non-empty lines. A green suite records the landing as one op. A red
one restores every applied file, records nothing, and leaves the child's
report saying `not landed: the suite '<command>' refused it: <its own words>`.
With no command named, the landing proceeds and nothing is checked.

## Consequences

The gate is exactly as good as the command: a command that passes without
testing anything is indistinguishable from a suite, and a suite that prints
nothing leaves only its exit code. The command runs with the user's own
authority rather than inside the shell's sandbox, because it is the person's
own suite and confining it would refuse the build tools it needs. Files the
suite itself writes are not part of the landing's undo. The trunk comes back
byte for byte, but empty directories the landing created can remain.

Cost: the person must say once per repository what "the tests" means, and until
they do, a landing is checked by nothing.


## Decision

## Consequences

Cost:
