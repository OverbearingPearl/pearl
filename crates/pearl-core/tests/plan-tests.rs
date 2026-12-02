//! Stories for reading a price off a row's first message.
//!
//! The first model to write one wrote `2 rounds` rather than `rounds: 2`, and
//! the row went on to answer without ever having been priced: the price was
//! said, and the reader did not take it. Both are one sentence to a person,
//! so both are one price to this reader.

use pearl_core::Plan;

#[test]
fn given_a_plan_that_counts_before_it_names_when_it_is_read_then_the_price_is_the_one_that_was_said() {
    let said = "I'll search the tree for the workflow and answer in a file and a line.\n\n\
                ```plan\n2 rounds\n12k tokens\n2 minutes\n```\n";

    assert_eq!(Plan::parse(said), Some(Plan::new(2, 12_000, 2)));
}

#[test]
fn given_a_plan_that_names_before_it_counts_when_it_is_read_then_the_price_is_the_one_that_was_said() {
    let said = "Three edits, then the suite.\n\n```plan\nrounds: 3\ntokens: 60k\nminutes: 9\n```\n";

    assert_eq!(Plan::parse(said), Some(Plan::new(3, 60_000, 9)));
}

#[test]
fn given_a_plan_that_names_two_of_three_things_when_it_is_read_then_there_is_no_price() {
    let said = "```plan\n2 rounds\n12k tokens\n```\n";

    assert_eq!(Plan::parse(said), None, "half a price is not a price");
}

#[test]
fn given_a_plan_outside_its_fence_when_the_answer_is_read_then_it_is_prose_and_not_a_price() {
    let said = "This will take 2 rounds, 12k tokens and 2 minutes.\n";

    assert_eq!(Plan::parse(said), None);
}
