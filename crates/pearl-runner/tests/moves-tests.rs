//! Stories for the block an answer ends with: the three moves a human picks
//! from, and the one thing the block must not be.
//!
//! The block is the human's turn back into the row. It names what the row could
//! become next, one sentence per move, and the surface gives each a key. What
//! it may not be is a ranking: a model that marks one of its own moves
//! recommended is asking to be believed rather than read, and the choice in
//! front of the human is not which move is best but what the row should be.

use pearl_runner::ground;
use pearl_runner::{Network, Policy};
use rstest::rstest;

#[rstest]
fn given_a_row_a_human_will_read_when_its_words_are_written_then_the_answer_ends_in_three_kinds() {
    let words = ground::words(
        std::path::Path::new("/tmp/tree"),
        Policy::WorkspaceWrite,
        Network::Loopback,
    );
    for kind in [
        "the move that finishes what this row promised",
        "the move that splits the row",
        "the move that stops and hands the rest to someone else",
    ] {
        assert!(
            words.contains(kind),
            "the model is not asked for this kind of move: {kind}"
        );
    }
    assert!(
        words.contains("Do not rank them") && words.contains("do not mark one recommended"),
        "the block is asked for without being told not to rank it"
    );
}

#[rstest]
fn given_a_child_whose_answer_goes_to_its_parent_when_its_words_are_written_then_no_block_is_asked()
{
    // A child's answer is read by the tree that asked for it, not by a human:
    // three sentences of moves in a parent's context would be chrome with
    // nothing to press.
    let words = ground::child_words(
        std::path::Path::new("/tmp/tree"),
        Policy::WorkspaceWrite,
        Network::Loopback,
    );
    assert!(
        !words.contains("```next"),
        "a child was asked for a block no human will ever press"
    );
}
