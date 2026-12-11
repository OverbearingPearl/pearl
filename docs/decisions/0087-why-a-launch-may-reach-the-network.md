# 87. Why a launch may reach the network

Date: 2026-12-11

## Status

Accepted. Amends [55](0055-why-a-run-may-bind-a-loopback-port.md).

## Context

A run is regularly asked to do work that needs the world: read a vendor's
changelog, fetch a dependency the project names, check whether an endpoint
answers. Until this record the sandbox had one answer about the network and it
was loopback (ADR 55) -- enough for a project's own tests to bind a port, and
nothing else. A task that needed more met a refusal nobody could act on, or
found a way around it, and the row's report said nothing about which.

The write boundary is the promise ADR 18 made and it is not in question here.
What is in question is a second axis: where a command may connect. It was never
a setting and never the model's to ask for, for the reason ADR 55 already
recorded -- a setting is something a model can argue a human into, and a task
must not be able to obtain an unbounded shell from the code it was asked to
repair. The same argument holds for a socket, which is why this is a flag a
human types at a launch rather than a key in a kept file.

Two of the three platforms cannot say "loopback only", which is what makes this
a decision rather than a parameter:

- macOS Seatbelt's network address takes `*` or `localhost` and nothing else --
  an explicit `127.0.0.1`, a CIDR and `::1` are all refused at compile time --
  and `localhost` covers every address this host answers on, the loopback and
  its own addresses alike. So the default can stay exactly what ADR 55 made
  it, and what it means is "this machine", which is wider than the record
  said.
- Linux Landlock (0.4.8, ABI 4) handles `BindTcp` and `ConnectTcp` for the
  whole process, and its port rules name a port rather than an address, so
  "this machine only" cannot be expressed. Handling the network at all denies
  every TCP bind and connect, loopback included.
- Windows AppContainer grants the network by capability. With no capability the
  container has none, and its loopback stays blocked unless an exemption is
  set, which takes administrator rights.

## Options considered

- **A key in the kept knobs (`network = true`), or a setting the surface can
  flip.** Rejected for the reason ADR 55 gave: it outlives the launch, so one
  time a human is talked into it and every launch afterwards has it.
- **Let the model ask for it.** A tool that says "this task needs the network"
  is the model asking for a privilege, and the human's answer would arrive
  after the work has already failed.
- **A flag on the launch, and nothing else.** Chosen: `pearl --allow-network`.
  It opens the network for this process and is forgotten when the process
  ends; nothing is written to the kept knobs and no row can ask for it.
- **Fold the network into `Policy`, with `Full` meaning everything.** `Policy`
  answers where a command may write, and `Policy::Full` is unreachable in the
  product on purpose (ADR 55). Two axes in one enum makes `Full` mean two
  things at once and invites the next reader to reach for it as a network
  switch.
- **Leave Landlock's network unhandled on Linux, so nothing changes there.**
  Rejected: the flag would be a no-op on one platform, and the default would be
  "the world is reachable" -- a promise no screen makes.
- **Narrow the macOS default to the loopback alone.** Not expressible: the
  profile language has one token for a host and it is `localhost`, which is
  this machine rather than the loopback interface.
- **Drop the macOS default to no network at all, so the three platforms say
  the same thing.** It would make the flag provable against a service on this
  machine, and it would take away the port a project's own tests bind (ADR
  55) on the one platform that still has it. Not taken: a launch nobody
  opened may still reach this machine, and the stories are aimed past it.
- **Upgrade landlock until its network rules can approximate the loopback.**
  Landlock's port rules arrive with ABI 5 (Linux 6.10), and a port is still not
  an address: a rule naming a port lets a command reach whatever answers on it,
  here or anywhere. Upgrading a dependency is a decision of its own, and it
  would buy a boundary that still cannot say "this machine only".
- **Give the model a `fetch` tool that performs one GET.** Rejected as a
  separate decision: that is a question about what a model may ask for, while
  this record is about the shell the human already runs. It is not mixed in
  here, and it can be argued on its own once this flag exists.

## Decision

`Network` is a second axis beside `Policy`, with two values: `Loopback`, which
every launch starts with, and `Any`. Only `--allow-network`, a global flag on
the launch, chooses `Any`; `pearl usage` refuses it, because a report opens no
process for it to open.

A launch says what it was given in the three places a person can read: the
surface header carries `net:on` beside the write boundary, the ground the model
is born with says `This launch may reach the network.`, and the launch mark in
the log carries `net:on`, so a week later the record still says which run could
send something. Silence is the default: a launch nobody opened says nothing
about the network. The mark is a note on a launch entry and the readers of that
entry filter by role alone, so a log written before this record still reads.

The three platforms keep different defaults because they can express different
things, and this is stated rather than smoothed over:

- **macOS**: `Loopback` keeps ADR 55's `localhost:*` rules, which is this
  machine. `Any` replaces them with an allow on bind, inbound and outbound,
  still under `(deny default)`. The write rules are not touched.
- **Linux**: `Loopback` handles `AccessNet` and adds no network rule, which
  denies every TCP bind and connect, loopback included. `Any` does not handle
  the network at all. The ruleset that confines the network is built with
  `HardRequirement`, so a kernel without Landlock ABI 4 (Linux 6.7) refuses the
  launch with a sentence naming the requirement instead of degrading into a
  command that can reach everything.
- **Windows**: `Loopback` grants no capability, which is what an AppContainer
  already does. `Any` adds the `internetClient` capability (`S-1-15-3-1`),
  which opens the internet and not this machine.

## Consequences

ADR 55's promise that a confined command may bind a loopback port now holds on
macOS only. On Linux it takes `--allow-network`, which is the price of a kernel
that cannot name an address; the story that proves it says so and runs under
the flag there. On Windows the promise was never proved: the story is
`#[cfg(unix)]`, and nothing in this record makes it true, because the exemption
that would needs administrator rights this work cannot take for granted.

A launch with the flag can send what it read: a line of `~/.authinfo`, the
contents of a log, a token it found in the tree. It can push a branch, and it
can spend money at an endpoint. `u` and `z` take writes back; nothing takes
back a request that left the machine, which is why the header, the ground and
the log all say the launch was opened.

Because macOS's default already reaches this machine, the flag's effect there
is only visible past it: the stories that prove it ask a public address for an
answer, and a runner with no way out cannot tell the two launches apart. That
is the price of a profile language that has one token for a host.

What the flag gives is not one promise across the three platforms, and a person
who reads "the network is open" as one will be surprised once:

- **macOS**: the default already reaches this machine, loopback included, so
  the flag changes only what is past it. A project's own tests bind a port
  without it.
- **Linux**: the default denies every TCP bind and connect, so anything that
  needs a socket needs the flag -- a local test server as much as the
  internet.
- **Windows**: the flag opens the internet and nothing else. An AppContainer
  cannot reach this machine's own addresses with `internetClient` either: the
  first CI run of this work had a confined `curl.exe` sit for its whole
  timeout and exit 28 against a service on this machine's own address. The
  loopback exemption that would change that takes administrator rights, which
  this work does not take. A task that needs a dev server on localhost is not
  served by this flag on Windows.

Three things this record promises or implies have never been watched:

- The refusal on a kernel without Landlock ABI 4. The ruleset is built with
  `HardRequirement` and the runner this work was proved on is 6.8, so that
  sentence has never been read by anyone. It also survives only while the
  failure is in building the ruleset: `restrict_self` still runs in the child
  before exec, and std sends only the errno back from there, so a failure at
  that last step arrives as a bare `EINVAL`.
- Linux and Windows by hand. Both were proved by CI alone.
- Anything but TCP on Linux. Landlock ABI 4 governs `BindTcp` and `ConnectTcp`
  and nothing else, so what a shut launch is denied is TCP; whether a datagram
  leaves is not this record's to say, and nothing here has tested it.

Cost: the flag is a privilege a human has to remember exists, and the three
platforms no longer mean the same thing by "the default" -- macOS reaches this
machine, Linux and Windows reach nothing. A project whose tests bind a port now
needs the flag on two of the three, and a person who does not read the header
will not know why a run failed.
