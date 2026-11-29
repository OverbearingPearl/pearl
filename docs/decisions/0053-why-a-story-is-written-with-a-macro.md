# 53. Why a story is written with a macro

Date: 2026-11-29

## Status

Accepted. Supersedes [6](superseded/0006-why-tests-are-rstest-stories.md).

## Context

Every test is a Given-When-Then story that fails without the feature, and the
name has to say the three clauses for a reader who will never open the file. By
hand that name is a long identifier typed once into the `fn` and never checked
again: 748 of them in this tree, each one the author's own transcription, and
nothing noticed when a body stopped matching the name it was filed under.

The Elisp PEARL has `ert-gwt`, which takes the clauses and derives the name, so
the words a person writes are the words the report prints. ADR 6 chose the
opposite for Rust, on the finding that no GWT crate exists on crates.io. That
finding was about what could be downloaded; it did not price what is paid by
every story after it, and the price is a name that drifts from its body.

## Options considered

- Keep the naming convention and enforce it with the lint suite. A regex can
  see the shape of an identifier, never the meaning of a body, so the drift this
  is about stays invisible. The name is also still transcribed rather than said.
- Depend on a third-party GWT macro. None of the candidates exists or is
  maintained, and the ones that do exist bring `syn` and `quote` and their own
  idea of a fixture into every test crate.
- Put the macro in `pearl-core`, where the stories are. Then the emacs, vim and
  text crates -- and anything published later -- carry the queue to write a
  test, which is a dependency arrow pointing the wrong way.
- A runtime crate with a closure-taking `story("given", "when", "then", || …)`.
  The clauses are then arguments, the name cannot become the test's name, and
  the harness still needs a `#[test]` around each call.
- A proc macro that parses the clauses with `proc-macro2` alone. `macro_rules!`
  cannot turn a string literal into an identifier, `paste` concatenates only
  what it is given, so a declarative macro can generate the body but never the
  name.

## Decision

Two crates below every unit that has stories:
`crates/pearl-gwt-macros/` (a proc macro over `proc-macro2` and `quote`) and
`crates/pearl-gwt/` (the runtime it expands to). They depend on nothing in
PEARL, name nothing of PEARL's, and are written to be published on their own.

`gwt!` reads attributes, an optional `effects ( … );` line, an optional
`async`, and the clauses:

```text
gwt! {
    effects(process);
    given "a parent with a child"
    when "the next task is chosen"
    then "the child goes first" { … }
}
```

The name is derived from the clauses, one `_` between words:
`given_a_parent_with_a_child_when_the_next_task_is_chosen_then_the_child_goes_first`.
A second `given` adds `_and_…`; the slug is shared with `ert-gwt`'s spirit and
not its hashing, because a Rust test is already filed under its file and binary,
so a story name needs no digest to be unique. An attribute written on the story
replaces the generated `#[test]` (`#[tokio::test]`), and a `///` line arrives as
a documentation attribute and stays on the story.

A story is given a room under `CARGO_TARGET_TMPDIR` named after the binary and
the story, and the machine it runs on is audited against the room when it ends:
the environment variables it wrote, the working directory it moved, the files
that appeared beside it and the effects it declared and never used. A story that
ends badly reports what it did not put back and keeps its room; one that leaves
nothing removes it. `home`, `env` and `process` are the three effects a story
asks for, and asking is what makes the audit possible: a story that starts a
program without saying `effects(process)` fails saying so.

## Consequences

A story's name cannot drift from its clauses, because it is derived from them.
The three clauses are read as clauses at the call site, and the report libtest
prints is the sentence the author wrote. Effects are a greppable inventory:
`effects(process);` is how many stories start programs.

`rstest` stays for what it is for: fixtures, `#[case]` tables and parameterized
stories. A story whose input varies by case keeps a hand-written name, because
the derived one cannot carry the case's value.

Cost: a story is no longer a `fn given_…` you can grep for and jump to, so
finding one means grepping for the words of its clauses; the crate adds a
proc-macro to every test build; and the `effects` line is one more thing an
author has to know before the first story compiles anywhere near a machine.