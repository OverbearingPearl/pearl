# 63. Why the cursor holds column 0 and a topic wears a cross

Date: 2026-12-01

## Status

Accepted

Supersedes [51](superseded/0051-why-the-cursor-is-weight-and-a-glyph-of-its-own.md)

## Context

A human using the queue reported two things in the same breath: "cursor符号不好看"
-- the cursor's mark is ugly -- and "topic符号不醒目" -- the mark a topic wears
does not catch the eye. The second report is about `▸`, which ADR 11 gave a topic
and which a row also opened with before ADR 51 moved the hand's mark into the
gutter: four ink units of a stem and a triangle, the same weight as a bullet.

The first report has a cause ADR 51 did not consider, because ADR 51 was about
*which* glyph the cursor wears and not *where* it stands. The row was built as
`{indent}{cursor}{badge} {step}`, so the indent came first and the cursor
stepped in with the row. Moving the hand down a list that crosses a topic
therefore moved the mark sideways: on a root row it stood in column 0, under a
topic it stood in column 2, two levels down in column 4. The human asked for the
other order directly -- "cursor ➜ 在上下移动时也不应该缩进，否则很难找" -- for the
reason the order is wrong: a mark whose column changes as it moves is a mark the
eye has to hunt for, which is the one thing a cursor may not be.

`❯` U+276F is also drawn small: it is 0.51 of a cell wide and 1.22 em tall, a
narrow chevron that at the weight and size of a terminal looks like a speck of
dirt on a row that holds nothing else -- an empty row, which is exactly where a
human most needs to see where the hand is.

## Options considered

1. **Keep `❯` and only fix the indent.** The column is the larger half of the
   report, but the glyph was reported ugly on its own, in a batch of five that
   the human was shown as pictures.
2. **`»` U+00BB, `›` U+203A, `▶` U+25B6, `▸` U+25B8.** Offered as a batch. None
   is longer than half a cell of ink; `▶` collides with a running task's badge
   (ADR 51's reason for moving off it in the first place).
3. **`⇛` U+21DB, `↪` U+21AA, `⇥` U+21E5, `⇉` U+21C9, `⇒` U+21D2.** Offered as a
   second batch. All are in the font, all read as arrows, but each is under a
   cell wide and none reads on an otherwise empty row.
4. **`⟶` U+27F6 (chosen).** 1.13 cells wide and 0.85 em tall, drawn in JetBrains
   Mono's own bold: the longest mark of the ones offered, so a row with nothing
   else on it still shows the hand, and it is in the font, so its weight and
   alignment are the terminal's rather than a fallback font's.
5. **A cross or a block for a topic, chosen from a batch of eight.** `✚` U+271A
   (chosen) is a heavy cross: the one shape in the batch that reads as "this row
   is a container" rather than as another bullet, and the human picked it from
   the pictures. `✴`, `✶`, `◼`, `⬟`, `◩`, `♦`, `⭓` were the rest.

## Decision

The cursor's row opens with `⟶ ` at **column 0**, before the indent rather than
after it: `format!("{cursor}{indent}{} {step}", badge(state))`. The indent still
applies to the badge column, so a part still steps in under its topic -- what
moved is the hand's mark, which no longer does. The hole left by a lifted row
keeps the cursor's two cells empty so its badge stays in the badge column.

A topic wears `✚ ` in place of `▸ `, in the list, on the held row, and in the
queue text the model reads. The cursor keeps `⟶`; a running task keeps `▶`. No
two of the three ever stand for each other.

Consequence for the drawing code: the badge is no longer at a fixed character
index. `crates/pearl-tui/src/view.rs` re-applies the badge's style at `2 +
2 * depth` -- the cursor's two cells plus the row's own indent, which is ASCII
spaces so a character count is a column count.

`✚` is **not in JetBrains Mono**: the terminal draws it from a fallback font
(DejaVu Sans here), at that font's weight and in a cell it overspills -- 0.73 em
of ink in a font whose cell is 0.6 em. This is the same class of compromise
ADR 51 already lived with (`❯` was in the font; the `↳` a part wears was not,
and still is not). It was accepted because the alternative in-font heaviest
mark, `■` U+25A0, is a solid block that reads as a bullet rather than a
container, and because a cross's ink sits in the middle of its cell, so the
overspill lands in the gap on either side rather than against a neighbour.

## Consequences

The hand is in one column for the whole list, at every depth, which is what
makes it findable while moving up and down. A topic's mark now carries four
times the ink it did and is the heaviest mark in a row short of a failure.

Cost: the mark that says where the hand is is now drawn by a font PEARL did not
choose and cannot measure, so on a terminal with no fallback for U+27F6 the
cursor degrades to a heavier row and nothing else -- the glyph carries most of
the meaning, and weight alone does not distinguish the cursor from a topic
(ADR 51's point, still true). The same is true of `✚`. A human on such a
terminal should say so rather than be told the mark is there.

The stories that hold this are
`crates/pearl-tui/tests/layout-tests.rs::given_a_focused_row_when_the_list_is_drawn_then_the_cursor_holds_column_0_at_every_depth`,
`crates/pearl-tui/tests/layout-tests.rs::given_a_topic_with_a_part_when_the_queue_is_read_then_the_part_steps_in_under_it`
and
`crates/pearl-tui/tests/layout-tests.rs::given_a_running_task_and_the_cursor_on_another_when_the_list_is_drawn_then_the_two_marks_are_different_glyphs`.