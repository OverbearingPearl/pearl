# 75. Why a page leaves the last few rounds readable

Date: 2026-12-04

## Status

Accepted, amends [68](0068-why-the-row-writes-the-page-that-replaces-it.md) and
[37](0037-why-the-fold-point-is-three-eighths-of-the-window.md). In the code:
`take_page` computes the boundary, and a page whose tail would be the whole view
or whose weight is more than the rounds it would replace is refused in words
rather than taken.

Amended by [82](0082-why-the-work-in-hand-is-bounded-by-weight.md), whose
`Budget::of` is the ceiling this page's tail was given, so the two tails now
share one scale; and by [79](0079-why-a-folded-line-can-be-asked-for-again.md),
which answers the other half of what a page leaves behind: the range it covers
is already an address, and after 79 the entries inside it can be read again by
number.

## Context

[68](0068-why-the-row-writes-the-page-that-replaces-it.md) made the page the
row's own, and gave it a range: `covers: 1..last`, where `last` was
`store.watermark()`. Everything the row had said before the round that wrote the
page leaves the request with it. Nothing is lost -- the page is one more entry
in the log and the conversation is a projection
([7](0007-why-folding-is-a-projection.md)) -- but the request the row reads next
holds the page and nothing else.

Three things are wrong with that, and they are not the same wrong.

**The page cannot hold bytes.** A page is prose: what was established, what was
tried, what was learned, what is owed. The material a row needs to keep going is
not prose -- it is the exact text a command printed, the path that did not
exist, the number in a failing assertion, the handle `[op 12]` that an undo
names. A row that has just spent four rounds narrowing a failure and then writes
a page loses the four rounds' evidence in the act of saying what they meant.

**It overrides the projection that was measured.** `fold_results`
([36](0036-why-an-older-tool-output-is-a-line-and-not-a-summary.md)) carries the
newest twelve tool outputs whole and reduces the older ones to a line, because
twelve outputs is about the work in hand and the older ones are the bulk. A page
covers those twelve too, so the one part of the history whose value was
established by measurement is the part a fold deletes first. Two projections now
disagree about what is old, and the model has no way to know which one it is
reading.

**A page cannot be checked against the record.** [68](0068-why-the-row-writes-the-page-that-replaces-it.md)
kept the page honest about promises -- a page without `still owed:` is refused
-- but there is no such rule for facts. A row that writes `the test passes at
48k` when it printed `52k` has produced a page that is unfalsifiable until
someone spends a round re-running the command. ADR 68's glyph-17 story is the
summariser's version of this failure; the row's own handwriting has exactly the
same one, and it is likelier at the end of a long night, which is when pages are
written.

One more thing is in the file rather than in the design: `docs/architecture.md`
still draws `min_fold_tokens`, `tail_tokens` and `keep_recent` from the fold
point and promises a retained tail, and none of the three exists in the code
any more. Whatever is decided here, that paragraph has to say what the code
does.

## Options considered

**Leave it as it is.** The cheapest request that has ever been sent: the page
and nothing else. Rejected because the cheapest request is not the cheapest
task. A row that has to re-run a command to recover a number it printed two
rounds ago pays a round to save five thousand tokens.

**Keep the last N rounds.** Rounds are not a unit of size. A round that read
four files is thirty thousand tokens; a round that answered a question is two
hundred. A count of rounds makes the tail's price a property of the task rather
than of the window, which is the same mistake as setting the fold point in
absolute tokens ([37](0037-why-the-fold-point-is-three-eighths-of-the-window.md)).

**Bring back `tail_tokens`, eight kilobytes as before.** It is the number
ADR 37 left behind, and it is measured in the right unit. Rejected on the seam:
a tail measured in tokens is cut wherever the tokens run out, and that is
usually in the middle of an exchange -- an assistant message that asked for
three tools, with two of the answers behind the page. Endpoints refuse a tool
message whose call is gone (`messages[84]: missing field 'tool_call_id'`), so
the cut would need a repair pass, and the repair pass needs the per-message
head-and-tail trimming that ADR 68 removed eight knobs to be rid of.

**Keep the twelve newest tool outputs and everything after them.** One boundary,
shared with the projection that already exists, so the two never disagree about
where "old" starts. This is the decision.

**Let the row ask for its own tail.** A second number in the page, written by
the row that wants it. Rejected: the room line is one number for the whole
request, and a row cannot tell how much of it is its own last four messages. It
would be guessing with a worse instrument than the loop's own meter.

## Decision

A page covers `1..=boundary`, and the boundary is computed rather than taken
from the watermark. The tail -- the entries a page does not cover -- is:

1. **Every entry at or after the oldest of the twelve newest tool outputs** in
   the view. The twelve is ADR 36's number, not a new one, and it is counted on
   the same projection that decides which outputs to fold to a line, so the page
   and the result-fold stop at the same place. The model is never told that a
   transcript ended where another projection thought it continued.
2. **Backed up to the request that caused it.** If the boundary would fall
   between an assistant message carrying `calls` and any tool message answering
   it, or between a human's message and its answer, the boundary moves back
   until the exchange is whole on one side. A tail that begins with a tool
   message whose call is behind the page is a request the endpoint refuses, and
   a tail that begins with an answer whose question is gone reads as an
   interruption.
3. **Capped at a quarter of the fold point** -- twelve thousand tokens at 48k
   -- with the excess dropped from the front of the tail, keeping at least the
   newest four entries. Four is the smallest tail that still holds one whole
   exchange: a human's ask, the call it caused, the answer, and the row's next
   step. If those four still exceed the cap, the tail is empty and the page
   covers to the watermark, which is the case a fold exists for; the notice says
   so rather than leaving the human to work out why the row can no longer read
   its own last round.
4. **Never the whole view.** If the boundary comes out below the first entry
   there is nothing for the page to replace. The page is not taken, and the row
   is told that it would have replaced nothing, which is a different sentence
   from a page refused for not saying what is owed.
5. **Never heavier than what it replaces.** A page is prose and its length is
   the model's, so the same refusal is weighed: a page that costs more tokens
   than the rounds it would stand in for buys no room, and taking it would make
   the request after it larger than the one before, with the row's history
   already gone. It is refused in words -- `{paid} over {replaced} tokens` --
   and the rounds stay where the log has them.

The three quantities are drawn from points that already exist: twelve from
ADR 36, a quarter from the fold point, four from the shape of an exchange. That
is the whole of the arithmetic, and it is deliberately less than ADR 68 removed
-- one inherited count and one derived cap, against eight knobs nobody could
set.

The page still reaches back to the start (`first: 1`), and a second page still
covers the first, because the boundary only ever grows. Nothing about the
ordering changes: `accounts_from()` already stands a page where the range it
covers stood ([16](0016-why-a-fold-writes-its-summary-to-the-log.md)), so the
view reads as the page first and the last few rounds after it, verbatim, with no
new placement code.

The notice gains the tail: `history: folded 31 rounds into a page, kept the last
4 readable, 46.1k -> 9.8k`.

The paragraph in `docs/architecture.md` that names `min_fold_tokens`,
`tail_tokens` and `keep_recent` is replaced with this rule, since the knobs it
describes do not exist.

## Consequences

Price: up to about five thousand tokens on every request that a page used to
drop -- a tenth of a 48k fold point -- paid until the next page. In exchange the
tail is the part of the history ADR 36 already measured as work in hand, and the
page is relieved of restating it.

The page's contract gets narrower and its refusals rarer. A row is no longer
asked to carry output in prose: the outputs under twelve are still on the wire,
so the page should say what they meant rather than what they said. A row that
pastes a transcript into its page is now doing work the request already carries.

Cost: the tail is still judgement. Twelve outputs can be thirty thousand tokens
when every output is a file read, and then the cap fires and the fold takes the
tail the row wanted; a row doing that has to know that its last readable round
is the one after the fold, not the one before it. And the cap can be reached
before the floor, on a small window -- at a 6k fold point the cap is 1.5k, which
is four entries of ordinary size and not much else. Small windows fold tighter
and carry less; that is the price of the window and the human chose it
([37](0037-why-the-fold-point-is-three-eighths-of-the-window.md)).

No claim is made about the cache. A prefix cache matches from the front of the
request, the page is at the front, and the head moves once per page either way;
a tail cannot rescue what the page breaks. What the tail buys is exactness, and
it is bought against tokens, not against cache hits.

What this does not fix: the seam is now a real cut in the story rather than the
end of it. The rounds immediately before the tail are gone and the tail begins
mid-task, so a page that does not say what it was doing reads as a conversation
that started at an odd place. `still owed:` covers the promises; the rest is
still the row's to write well.

The change in the code is small and sits in one place: `take_page` computes the
boundary from the view instead of reading the watermark, the notice names the
tail, and a story proves the four rules -- a boundary backed up over a tool call,
a cap that empties the tail, a tail equal to the whole view refused, and a page
that keeps its twelve outputs readable after it.
