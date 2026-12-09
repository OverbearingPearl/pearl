# 86. Why an unanswered call is dropped from a request

Date: 2026-12-09

## Status

Accepted

## Context

The log records what each round said, and the next request is built from it. A
round that calls a tool writes the call into the assistant message; the tool
writes the result with the id it answers.

A row can end between those two entries. The human's stop lands while the call is
in flight, or the tool has answered and the human stops before the next request;
either way the log's last assistant message carries a call with no result after
it. A row's rounds can also be folded to a line when a handover stands in for
them, and the fold keeps the last answer: the assistant message with the call,
not the tool message that answered it.

The endpoint refuses the whole request that carries such a message —
`An assistant message with 'tool_calls' must be followed by tool messages
responding to each 'tool_call_id'. (insufficient tool messages following
tool_calls message)` — and the row that pays is the one the human typed next,
which has nothing wrong with it and can do nothing about it. This cost a real
night: a shell command spun for five minutes, the human stopped the row, and the
next task failed on its first request.

## Options considered

- **Keep the call and send it as it is.** The endpoint refuses the request, so
  this is what happens today by omission rather than by choice: the row after a
  stopped one cannot start.
- **Write a tool result the loop invents.** A result saying "stopped" would make
  the pair whole, and the model would know it asked. But the log is the record of
  what happened, and the loop writing a tool message the tool never wrote is the
  record claiming an answer nobody gave; a resumed log would carry it forever.
- **Drop the message with the call.** The assistant's words in that round can
  carry context the row needs ("I will read the file first"), and the words are
  the model's own.
- **Drop the call and keep the words.** The message stays as an assistant
  message with the content it had, minus the `tool_calls` field when no answer is
  in the view; a message that is left with nothing to say is left out.

## Decision

A call whose id has no tool message in the view is dropped from the replay, and
the assistant message keeps its content. A message whose calls are all dropped
and whose content is empty is not sent at all.

The mirror holds too: a tool message whose call is not in the view is dropped,
because a view can begin mid-round at a fold's boundary and a result with nobody
to answer is the same refusal.

The log is not rewritten: the call is still in the record, because a call that was
never answered is what happened, and it is what the human reads when they look at
a stopped row.

The same rule applies to every request, not only the row that follows a stopped
one: the view is assembled from several rows, a fold, a handover and a page, and
any of them can cut a call from its answer.

## Consequences

A request never carries a call the endpoint cannot be given an answer for, so a
row stopped mid-call no longer costs the next row its first request.

The model does not see that the call was ever made, so it may decide to make the
same call again — which is the cheap answer: the tool runs, and the log shows the
retry next to the call it repeats.

The record and the request differ: reading the log shows a call the next request
does not, and a reader who compares the two has to know that the call was dropped
for being unanswered.

Cost: a rule that every replay path must keep (a request carries calls and
answers in pairs, whatever assembled the view), and a difference between the
record and the wire that a reader of both has to learn.
