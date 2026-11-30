//! Stories for the moves an answer ends with: read out of the block the model
//! writes, or the answer left as the model said it.
//!
//! The block is the model's, the keys are the surface's, and a sentence the
//! model miscounts costs nothing: an answer with no block is an answer.

use pearl_core::next::split;
use pearl_gwt::gwt;

gwt! {
    given "an answer that ends with a block of moves"
    when "the answer is read"
    then "the moves come out and the words are the ones the model meant" {
        let answer = "The test failed on line 3.\n\nThe fix is in the loop.\n\n\
                      ```next\n1. apply the fix\n2. run the tests\n3. show the diff\n```\n";
        let (said, moves) = split(answer);
        assert_eq!(said, "The test failed on line 3.\n\nThe fix is in the loop.");
        assert_eq!(moves, ["apply the fix", "run the tests", "show the diff"]);
    }
}

gwt! {
    given "an answer with no block"
    when "the answer is read"
    then "it is read as it stands" {
        let answer = "Nothing to do: the file already says what the message asked for.\n";
        let (said, moves) = split(answer);
        assert_eq!(said, answer);
        assert!(moves.is_empty());
    }
}

gwt! {
    given "a block with prose after it"
    when "the answer is read"
    then "the block was the answer talking and the words stay" {
        let answer = "Here is the shape:\n\n```next\n1. one\n```\n\nand that is all.\n";
        let (said, moves) = split(answer);
        assert_eq!(said, answer);
        assert!(moves.is_empty());
    }
}

gwt! {
    given "a block shown inside another fence"
    when "the answer is read"
    then "it is a sample of a block, not an offer" {
        let answer = "The ground asks for this:\n\n````text\n```next\n1. a move\n```\n````\n";
        let (said, moves) = split(answer);
        assert_eq!(said, answer);
        assert!(moves.is_empty());
    }
}

gwt! {
    given "a block that bullets some of its moves and numbers the rest"
    when "the answer is read"
    then "the markers come off and the fourth move is the one not offered" {
        let answer = "done\n```next\n- first\n* second\n+ third\n4. fourth\n```\n";
        let (_, moves) = split(answer);
        assert_eq!(moves, ["first", "second", "third"]);
    }
}

gwt! {
    given "a block the answer never closed"
    when "the answer is read"
    then "it still names its moves" {
        let answer = "done\n\n```next\n1) run it\n2) read it\n";
        let (said, moves) = split(answer);
        assert_eq!(said, "done");
        assert_eq!(moves, ["run it", "read it"]);
    }
}

gwt! {
    given "an empty block"
    when "the answer is read"
    then "no move is offered" {
        let answer = "done\n```next\n```\n";
        let (said, moves) = split(answer);
        assert_eq!(said, "done");
        assert!(moves.is_empty());
    }
}

gwt! {
    given "a move that begins with a number"
    when "the answer is read"
    then "the number is part of the sentence, not a list marker" {
        let answer = "done\n```next\n3 moves are left\n```\n";
        let (_, moves) = split(answer);
        assert_eq!(moves, ["3 moves are left"]);
    }
}
