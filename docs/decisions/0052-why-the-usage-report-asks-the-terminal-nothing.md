# 52. Why the usage report asks the terminal nothing

Date: 2026-11-29

## Status

Accepted

## Context

`pearl --usage` reads a log of presses and says which keys the screen named
that the hand never reached for. The list comes from the surface's own tables,
and the tables depend on one thing the surface learns at startup: whether the
terminal speaks the enhanced keyboard encoding, because a legacy terminal sends
`Ctrl+v` and `Ctrl+Shift+v` as the same byte and so cannot name a key that needs
Shift under Control.

The surface learns it by writing two queries -- `ESC [ ? u` for the encoding,
`ESC [ c` for the terminal's identity -- to `/dev/tty` and reading the answer
back off it. The report asked its own copy of that question, which read as the
more careful choice: a report that names the keys the human's terminal can
really send.

It is not careful, it is a report that is not a report. Reading `/dev/tty` is
the one read a process group that does not own the terminal is refused, and the
refusal is a signal, not an error: the process stops and waits for a `SIGCONT`
no one will send. A test harness that gives each test its own process group
turns "print a report" into "hang forever" -- which is how a `pre-push` hook
running `make test` came to never return, and a `git push` came to look dead.
A terminal that is present but answers nothing is the other way out: crossterm
retries the read in a loop, so the report spins a core instead.

## Options considered

- **Keep asking, and bound it.** The query has a two-second poll and a retry
  loop; making it a single bounded attempt would still write escape sequences
  into the human's terminal and still stop a process whose group the shell took
  back. A report is output; output does not ask.
- **Ask only when the report is on a terminal.** `stdout` being a tty says
  nothing about whether this process owns it -- a background job's output is
  still a terminal -- so the test would be the very one that lies.
- **Read the encoding from the log.** A log written by a capable launch could
  carry it, but the report reads whatever log it is pointed at, and a report
  that changes its answer because an older line mentioned a different terminal
  is a report about the past, not about the screen.
- **Name the legacy set.** The smaller set: every key in it arrives on every
  terminal, and the report says what the row names without asking anyone.

## Decision

The report passes `false` for the encoding -- the legacy, smaller set -- and
never calls `keys_capable`. The screen may ask the terminal; a report of what
the screen named may not. The story that holds this runs the report in a real
pty that answers nothing and asserts both that it comes back and that the
query sequences never reached the terminal.

## Consequences

The report is output again: it runs in a pipe, in a background job, in a
subshell and under a test harness, and it finishes in every one of them.
What a capable terminal adds stays unsaid: a press of a key only the enhanced
encoding can send (`S-⏎`, `S-⇦`) is reported under `pressed, not a key the
screen names`, which on a kitty terminal is the report being smaller than the
screen.

Cost: on a terminal that does speak the encoding, the report names the row's
legacy keys and files the enhanced ones as presses nothing names -- a lie in
the direction of saying less, paid to keep a report from asking.