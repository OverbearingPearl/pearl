//! Stories for what a row says its work will cost before it spends it.
//!
//! The human's attention is the scarce thing: a question asked before the
//! spend is one key, and a wall after it is a person deciding what the machine
//! should try next. So the first message of a row is the estimate, the preset
//! decides whether it runs at once, and every round after it reads how far the
//! plan has run -- the number that makes a loop converge instead of being
//! stopped.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{
    Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall, Usage,
};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

const SMALL: &str = "one edit in one file.\n\n```plan\nrounds: 2\ntokens: 20k\nminutes: 1\n```";

const LARGE: &str =
    "a rewrite across the view.\n\n```plan\nrounds: 40\ntokens: 300000\nminutes: 20\n```";

/// One round of a scripted conversation: words, or the calls it asks for.
enum Step {
    Say(&'static str),
    Call(Vec<(&'static str, &'static str)>),
}

/// A provider that answers from a script, one round at a time, and keeps every
/// request it was asked so a story can read what the model would have read.
struct Script {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    steps: Vec<Step>,
}

impl Script {
    fn new(steps: Vec<Step>) -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
            steps,
        }
    }
}

impl Provider for Script {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        match self.steps.get(n) {
            Some(Step::Say(text)) => Ok(Completion {
                usage: Usage {
                    prompt_tokens: 6_000,
                    completion_tokens: 60,
                    cached_tokens: 0,
                },
                ..Completion::text(*text, "mock")
            }),
            Some(Step::Call(calls)) => {
                let tool_calls = calls
                    .iter()
                    .enumerate()
                    .map(|(i, (name, args))| ToolCall {
                        id: format!("c{n}_{i}"),
                        kind: "function".into(),
                        function: Function {
                            name: (*name).into(),
                            arguments: (*args).into(),
                        },
                    })
                    .collect();
                Ok(Completion {
                    content: String::new(),
                    reasoning: None,
                    model: "mock".into(),
                    tool_calls,
                    usage: Usage {
                        prompt_tokens: 6_000,
                        completion_tokens: 60,
                        cached_tokens: 0,
                    },
                })
            }
            None => Ok(Completion::text("answered", "mock")),
        }
    }
}

fn setup(dir: &TempDir, script: Script, preset: Option<&str>) -> Runner<Script> {
    std::fs::write(dir.path().join("a.txt"), "alpha\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let settings = Settings::new("mock");
    if let Some(line) = preset {
        settings.apply(line).unwrap();
    }
    Runner::new(Queue::new(), script, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

fn said(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_priced_a_small_change_when_it_is_run_then_the_work_starts_without_a_key()
{
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![
        Step::Say(SMALL),
        Step::Say("changed the view, and the line reads `❯`"),
    ]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, None);
    let (id, _) = a.queue.append("move the cursor mark");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done, "a small price should not wait");
    assert_eq!(row.plan.map(|p| p.tokens), Some(20_000));
    assert_eq!(
        row.result.as_deref(),
        Some("changed the view, and the line reads `❯`")
    );

    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "the estimate is a round, not the answer");
    let second = said(&asked[1]);
    assert!(
        second.contains("the plan is taken"),
        "the round after the price did not say it was taken: {second}"
    );
}

// The price this story carries is the third shape a real row wrote: all three
// counts on one line, separated by commas. The row settled unpriced and Done
// after one round, having announced the work it never did. The price is the
// one a person reads, so it has to be the one the loop reads.
#[rstest]
#[tokio::test]
async fn given_a_row_that_priced_its_work_on_one_line_when_it_is_run_then_the_work_starts() {
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![
        Step::Say(
            "我先查一下仓库里 pre-commit 的实际行为。\n\n\
             ```plan\nrounds: 3, tokens: 25k, minutes: 3\n```",
        ),
        Step::Call(vec![("read", r#"{"path":"a.txt"}"#)]),
        Step::Say("the hook formats one file at a time"),
    ]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, None);
    let (id, _) = a.queue.append("check the hook");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.plan,
        Some(pearl_core::Plan::new(3, 25_000, 3)),
        "the price on one line was not read"
    );
    assert_eq!(row.state, NodeState::Done);
    assert_eq!(
        row.cost.rounds, 3,
        "the price, the work it priced, and the answer: three rounds"
    );
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 3, "price, work, answer");
}

// The price this story carries is the one the first real row wrote, word
// before number, and the row answered without the work ever starting: the
// estimate had been read as prose. A price a person would read is a price.
#[rstest]
#[tokio::test]
async fn given_a_row_that_priced_a_small_change_count_first_when_it_is_run_then_the_work_starts() {
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![
        Step::Say(
            "I'll search ci/ for the workflow and answer in a file and a line.\n\n\
             ```plan\n2 rounds\n12k tokens\n2 minutes\n```",
        ),
        Step::Say("`ci/status.yml` has a cron trigger and sends the counts"),
    ]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, None);
    let (id, _) = a.queue.append("does anything send the download counts?");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done);
    assert_eq!(
        row.plan.map(|p| p.tokens),
        Some(12_000),
        "the price was read as prose"
    );

    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "the estimate is a round, not the answer");
    assert!(said(&asked[1]).contains("the plan is taken"));
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_priced_more_than_the_preset_when_it_is_run_then_the_row_shows_the_price_and_one_key()
 {
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![Step::Say(LARGE), Step::Say("the view now reads `❯`")]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, Some("plan 10000"));
    let (id, _) = a.queue.append("rework the marks");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.state,
        NodeState::Paused,
        "an estimate over the preset must wait for the human"
    );
    let activity = row.activity.clone().unwrap_or_default();
    assert!(
        activity.contains("~40 rounds, ~300.0k tokens, ~20 min -- space runs it"),
        "the row does not say what it will cost: {activity}"
    );
    assert!(
        asked.lock().unwrap().len() == 1,
        "nothing may be spent before the human's key"
    );

    a.queue.run(id).unwrap();
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);
    let asked = asked.lock().unwrap();
    let second = said(&asked[1]);
    assert!(
        second.contains("plan: ~40 rounds, ~300.0k tokens, ~20 min"),
        "the resumed round was not told the price it was approved at: {second}"
    );
    assert!(
        second.contains("the plan is taken"),
        "the key the human pressed is not said in their name: {second}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_ran_past_its_own_price_when_the_next_round_is_asked_then_it_is_told_to_converge()
 {
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![
        Step::Say(SMALL),
        Step::Call(vec![("read", r#"{"path":"a.txt"}"#)]),
        Step::Call(vec![("read", r#"{"path":"a.txt","offset":1}"#)]),
        Step::Call(vec![("read", r#"{"path":"a.txt","limit":1}"#)]),
        Step::Say("done"),
    ]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, None);
    let (id, _) = a.queue.append("change one line");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    // The plan is two rounds: the second is inside it, the third is past it.
    let inside = said(&asked[1]);
    assert!(
        inside.contains("round 2 of 2"),
        "a round inside the plan was not told where it stood: {inside}"
    );
    let past = said(&asked[2]);
    assert!(
        past.contains("are past it") && past.contains("The next message is the change"),
        "a row past its own price was not told to converge: {past}"
    );
}

// A price is a number a model can be told, and a number it can read is a
// number it can be calibrated by. Its own promises are not enough: what makes
// the next estimate better is the bill the last ones earned, in this tree. The
// line costs about forty tokens and cannot be argued with.
#[rstest]
#[tokio::test]
async fn given_two_rows_that_promised_and_spent_when_a_third_is_priced_then_its_first_request_carries_their_bills()
 {
    let dir = TempDir::new().unwrap();
    let script = Script::new(vec![
        Step::Say(SMALL),
        Step::Say("first done"),
        Step::Say(SMALL),
        Step::Say("second done"),
        Step::Say(SMALL),
        Step::Say("third done"),
    ]);
    let asked = script.asked.clone();
    let mut a = setup(&dir, script, None);
    a.queue.append("the first row");
    a.queue.append("the second row");
    a.queue.append("the third row");
    a.run().await.unwrap();

    // A row in a line reads the log of the rows above it, so the third row's
    // request carries the other two as well -- the ledger is what it carries
    // that they cannot: their price against their bill.
    let asked = asked.lock().unwrap();
    let first_of_the_third = said(asked.last().unwrap());
    assert!(first_of_the_third.contains("the third row"));
    assert!(
        first_of_the_third.contains("[the last 2 rows on this tree, promised -> spent:"),
        "the third row priced without the bills of the two before it: {first_of_the_third}"
    );
    assert!(
        first_of_the_third.contains("~2r/20.0k -> 2r/12.0k"),
        "the bills of the two rows before it are not on the line: {first_of_the_third}"
    );
    // A pair of numbers is something the model has to divide; the quotient is
    // what it acts on. So the line carries the quotient, and the task the bill
    // was earned on, because a miss nobody can name is a miss nobody learns.
    assert!(
        first_of_the_third
            .contains("\"the first row\" ~2r/20.0k -> 2r/12.0k (rounds 1.0x, tokens 0.6x)"),
        "the line does not say whose bill it is or how far off it ran: {first_of_the_third}"
    );
}
