//! Stories for what a row says about its own spend: that a row which has paid
//! a whole window of upstream without settling says so while it can still be
//! split, and says it once per window rather than once per round.
//!
//! On this repository's own log one row spent 26 million tokens upstream over
//! 361 rounds, and nothing on the screen ever said the total had crossed the
//! line a person could have acted on at round twenty.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Provider, ProviderError, Usage};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::Mutex;
use tempfile::TempDir;

/// A provider that reads a plan of tool calls, one round at a time, answers
/// when the plan runs out, and bills the same prompt every round: a
/// conversation that climbs, which is what a long row is.
struct Billed {
    plan: Mutex<Vec<Vec<(&'static str, &'static str)>>>,
}

impl Billed {
    fn new(plan: Vec<Vec<(&'static str, &'static str)>>) -> Self {
        Self {
            plan: Mutex::new(plan),
        }
    }
}

impl Provider for Billed {
    async fn complete(&self, _request: CompletionRequest) -> Result<Completion, ProviderError> {
        let next = {
            let mut calls = self.plan.lock().unwrap();
            if calls.is_empty() {
                None
            } else {
                Some(calls.remove(0))
            }
        };
        let Some(round) = next else {
            return Ok(Completion::text("answered", "mock"));
        };
        let tool_calls = round
            .iter()
            .enumerate()
            .map(|(i, (name, args))| pearl_provider::ToolCall {
                id: format!("c{i}"),
                kind: "function".into(),
                function: pearl_provider::Function {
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
                prompt_tokens: 600,
                completion_tokens: 20,
                cached_tokens: 0,
            },
        })
    }
}

/// The runner with a 1000-token window: 600 billed a round crosses it on the
/// second round without ever sending a request the fold would want.
fn setup(dir: &TempDir, plan: Billed) -> Runner<Billed> {
    std::fs::write(dir.path().join("a.txt"), "alpha\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let settings = Settings::new("mock");
    settings.apply("window 1000").unwrap();
    Runner::new(Queue::new(), plan, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

fn spend_notices(runner: &Runner<Billed>, id: pearl_core::TaskId) -> Vec<String> {
    runner
        .queue
        .get(id)
        .map(|node| {
            node.notices
                .iter()
                .filter(|n| n.contains("spend:"))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

#[rstest]
#[tokio::test]
async fn given_a_row_whose_rounds_have_paid_a_whole_window_when_it_settles_then_the_row_names_the_spend_and_what_to_do_about_it()
 {
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it over and over");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let said = spend_notices(&a, id);
    assert!(
        said.len() == 1,
        "one window crossed is one notice, got {said:?}"
    );
    assert!(
        said[0].contains("spend: 2 rounds have billed 1.2k up, 600 of it new")
            && said[0].contains("re-sent every round")
            && said[0].contains("if the row holds more than one acceptance, split it into rows")
            && !said[0].contains("adds a row"),
        "the notice does not say what was billed, in which rounds, what it mostly \
         was, or what to do, or it names a key this layer does not own: {:?}",
        said[0]
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_settled_under_one_window_when_its_row_is_read_then_no_spend_notice_stands()
 {
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![vec![("read", r#"{"path":"a.txt"}"#)]]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it once");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    assert!(
        spend_notices(&a, id).is_empty(),
        "a row that paid less than a window was told it had paid one: {:?}",
        a.queue.get(id).unwrap().notices
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_keeps_paying_windows_when_each_is_crossed_then_the_row_is_told_again()
 {
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it far too long");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let said = spend_notices(&a, id);
    assert!(
        said.len() == 3,
        "three windows crossed is three notices, once each, got {said:?}"
    );
    assert!(
        said[2].contains("spend: 5 rounds have billed 3.0k up, 600 of it new"),
        "the third crossing is not said in the rounds it took: {:?}",
        said[2]
    );
}

#[rstest]
#[tokio::test]
async fn given_a_stretch_whose_bill_reached_its_budget_when_the_next_round_begins_then_the_row_stops_saying_what_it_cost()
{
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    a.settings().apply("budget 1500").unwrap();
    let (id, _) = a.queue.append("read it four times");
    a.run().await.unwrap();

    // 600 a round: the third round's bill put the stretch at 1800, past the
    // 1500 it was allowed. The fourth round is the ceiling's own -- it is
    // asked for the change, and it asks for a read instead, which is where
    // the stretch ends.
    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Paused, "the budget was not the wall: {:?}", row.error);
    assert!(row.error.is_none(), "a spent budget was reported as a failure");
    let said = row.activity.clone().unwrap_or_default();
    assert!(
        said.contains("budget") && said.contains("asked for the change"),
        "the row does not say what happened or how to go on: {said:?}"
    );
    assert_eq!(row.cost.rounds, 4, "the ceiling round was not paid for");
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_resumed_after_its_budget_when_the_human_gives_it_space_then_the_new_stretch_has_the_budget_again()
{
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    a.settings().apply("budget 1500").unwrap();
    let (id, _) = a.queue.append("read it four times");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Paused);

    // The stretch's bill is its own: a row the human resumed was born
    // billed, and the rounds before the hold are not the new stretch's debt.
    a.queue.run(id).unwrap();
    a.run().await.unwrap();
    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done, "the resume paid the old bill again: {:?}", row.error);
    assert_eq!(row.cost.rounds, 5, "four reads and the answer were the whole of it");
}

#[rstest]
#[tokio::test]
async fn given_no_budget_named_when_a_row_runs_then_it_never_stops_for_money() {
    let dir = TempDir::new().unwrap();
    let plan = Billed::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it four times");
    a.run().await.unwrap();
    assert_eq!(
        a.queue.get(id).unwrap().state,
        NodeState::Done,
        "a knob the human never set held the row"
    );
}
