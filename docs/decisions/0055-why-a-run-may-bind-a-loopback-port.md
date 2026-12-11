# 55. Why a run may bind a loopback port

Date: 2026-11-30

## Status

Accepted. Amended by [87](0087-why-a-launch-may-reach-the-network.md).

## Context

A run is regularly asked to make a project's own tests pass, and a test that
brings a server up binds a port. Until this record the macOS profile was
`(deny default)(allow process*)(allow file-read*)` plus writes under the
workspace, so `bind(("127.0.0.1", 0))` inside a run answered
`PermissionError: [Errno 1] Operation not permitted`. The run then either
worked blind or reported the suite as broken, and a task about the tests
became a task about the sandbox.

The profile's promise, recorded in ADR 18, is that writes are bounded and
reads are not. The network never entered it: a confined command could reach
the world only because nothing had stopped it.

Two neighbours of this decision are worth recording here, because they are
what make it narrow. A confined process is never handed a setuid program
(`/bin/ps` on macOS is one, so a run cannot read the process table), never a
second sandbox (`sandbox_apply` is refused), and never a terminal -- the
helper that opens a pty is setuid too. Those three were measured, not guessed,
and no profile grants them.

## Options considered

- **Leave the loopback denied.** Every run hands its tests to the human. The
  price is a queue that cannot verify its own work for any project whose tests
  open a socket, which is most of them.
- **Allow the network.** A run could fetch, post, and phone home. The write
  boundary would stay, and what a run could *send* would be unbounded. Too
  large a hole for the reason at hand.
- **Allow loopback only.** A bound port is a port on this machine, reachable
  by this machine, and a test suite's own client is usually the same process.
  The world stays out.
- **Offer `Policy::Full` and let the human choose.** It exists in
  `pearl-tools`, and it is exactly what would let a run run its own
  repository's suite. It was rejected: a task must not be able to obtain an
  unbounded shell from the code it has been asked to repair, and a setting is
  something the model can argue a human into.

## Decision

`WorkspaceWrite` allows `network-bind`, `network-inbound` and `network-outbound`
for `localhost`, and nothing else. `Policy::Full` stays unreachable from the
product: no setting selects it. A refusal that the machine will not take back
-- a setuid program, a nested sandbox, a terminal -- is named by the run's
report as the machine's refusal rather than as a write that landed in the
wrong place, so the person reads whose work it is instead of retrying twice.

## Consequences

A run can bind and reach a service on this machine, including one the human
started: a database on `localhost:5432` is reachable by a confined command
that was written to talk to it. The sandbox still bounds writes, which is the
promise ADR 18 made.

pearl's own suite remains out of reach inside a run -- its sandbox stories
nest a sandbox and its log stories read the process table -- so a task about
this repository ends by handing `make test` to the human or to CI, and the
report says so in those words.

Cost: loopback is no longer refused, so a run that was taught "the sandbox
will not let me" about a local service now simply connects to it, and the
human's only account of that is the report.