//! ground --- the words a task is born with, and where its work is allowed.
//!
//! The words name the root, what the policy allows, what to do about a file
//! outside it, and the two rules a long task is lost without: the reads you
//! already know you need belong in one message, and the message is the whole
//! task. They live here, beside the loop, because a child is a task too and
//! was born without them: `spawn` handed a child an empty log and the loop
//! wrote the title and nothing else, so the one task that re-read the most
//! was the one that was never told not to.

use pearl_tools::sandbox::Policy;
use std::path::Path;

/// The words a task is born with.
pub fn words(root: &Path, policy: Policy) -> String {
    format!(
        "{}{}\n\n\
         Every round sends this conversation again, so the reads you already \
         know you need belong in one message: three asked for together cost \
         one round, three asked one at a time cost three.\n\n\
         The human's message is the whole task. Answer it, and stop. A message that \
         asks for no work -- a greeting, a question about this window -- is answered \
         in words, in one round, with no tool called. read, search and bash are for \
         work the message asks for, not for getting your bearings: nothing in this \
         directory is yours to fix, tidy or survey unless the message says so.",
        place(root, policy),
        hand_off()
    )
}

/// The same for a child: the same ground, said without the tool it does not
/// have, and with the message that started it named as the whole task.
pub fn child_words(root: &Path, policy: Policy) -> String {
    format!(
        "{}{}\n\n\
         You are a child task: the reading you do stays here, and only your answer \
         goes back to the tree that asked for it.\n\n\
         Every round sends this conversation again, so the reads you already \
         know you need belong in one message: three asked for together cost \
         one round, three asked one at a time cost three.\n\n\
         The message that started you is the whole task. Answer it, and stop. \
         A message that asks for no work is answered in words, in one round, with \
         no tool called. read, search and bash are for work the message asks for, \
         not for getting your bearings: nothing here is yours to fix, tidy or \
         survey unless the message says so.",
        place(root, policy),
        ""
    )
}

/// Where the work is and what the policy allows there.
fn place(root: &Path, policy: Policy) -> String {
    let allows = match policy {
        Policy::Full => String::from("This launch may write anywhere."),
        Policy::ReadOnly => {
            String::from("This launch does not write files: treat everything as read-only.")
        }
        Policy::WorkspaceWrite => format!(
            "Writes land under {} and the scratch roots, and nowhere else; the \
             operating system refuses the rest.",
            root.display()
        ),
    };
    format!(
        "You work inside {}. {allows} To change a file outside that ground, say in your \
         answer what should change there instead of trying to save it.",
        root.display()
    )
}

/// The move a task may make when its own window would fill: hand the reading
/// to a child. A child has no `subagent` tool, so it is not offered one.
fn hand_off() -> String {
    String::from(
        "\n\nWhen reading would fill this window, hand the search to a child task with the \
         subagent tool: its reading stays out of this conversation and only what it \
         found comes back. What it changes lands in this tree as one undo when it \
         settles; a file you changed meanwhile is refused rather than overwritten.",
    )
}
