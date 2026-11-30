//! Stories for a question the runner really waits on.
//!
//! An agent that cannot ask guesses, and guessing is paid for in the human's
//! money and their files.

use std::sync::{Arc, Mutex};

use pearl_core::{NodeState, Queue, TaskId};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::Runner;
use rstest::rstest;
use tempfile::TempDir;

/// A provider that asks one question through the tool, then answers.
struct Asker {
    calls: Mutex<usize>,
}

impl Provider for Asker {
    async fn complete(&self, _request: CompletionRequest) -> Result<Completion, ProviderError> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            return Ok(Completion {
                content: String::new(),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![ToolCall {
                    id: "call_ask".into(),
                    kind: "function".into(),
                    function: Function {
                        name: "ask".into(),
                        arguments: "{\"question\":\"which crate?\"}".into(),
                    },
                }],
                usage: Default::default(),
            });
        }
        Ok(Completion {
            content: String::from("the tools one, as you said"),
            reasoning: None,
            model: "mock".into(),
            tool_calls: Vec::new(),
            usage: Default::default(),
        })
    }
}

#[rstest]
#[tokio::test]
async fn given_a_task_that_asks_when_the_human_answers_then_the_runner_carries_on() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let (id, _) = queue.append("which crate should hold this?");
    let runner = Runner::new(
        queue.clone(),
        Asker {
            calls: Mutex::new(0),
        },
        store,
        "mock",
    );
    let mut runner = runner;
    let watching = queue.clone();
    let answered = tokio::spawn(async move {
        // Wait until the row says it is waiting, then answer it like a human.
        for _ in 0..50 {
            if watching.get(id).map(|n| n.state) == Some(NodeState::AwaitingInput) {
                let asked = watching.get(id).unwrap().question.clone();
                assert_eq!(
                    asked.as_deref(),
                    Some("which crate?"),
                    "the question is not on the row"
                );
                watching.answer(id, "the tools one").unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the runner never asked");
    });

    let ran = runner.run().await.unwrap();
    answered.await.unwrap();

    assert_eq!(ran, 1, "the runner ran one task");
    assert_eq!(queue.get(id).unwrap().state, NodeState::Done);
    assert_eq!(
        queue.get(id).unwrap().result.as_deref(),
        Some("the tools one, as you said")
    );
}

/// The human is not a machine: they read the question, then answer it. The
/// wait must last as long as the question stands, not as long as one poll.
#[rstest]
#[tokio::test]
async fn given_a_human_who_reads_before_answering_when_they_answer_then_the_round_carries_on() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let (id, _) = queue.append("which crate should hold this?");
    let runner = Runner::new(
        queue.clone(),
        Asker {
            calls: Mutex::new(0),
        },
        store,
        "mock",
    );
    let mut runner = runner;
    let watching = queue.clone();
    let answered = tokio::spawn(async move {
        for _ in 0..200 {
            if watching.get(id).map(|n| n.state) == Some(NodeState::AwaitingInput) {
                // The human takes a second to read what was asked.
                tokio::time::sleep(std::time::Duration::from_millis(900)).await;
                watching.answer(id, "the tools one").unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the runner never asked");
    });

    let ran = runner.run().await.unwrap();
    answered.await.unwrap();

    assert_eq!(ran, 1, "the runner ran one task");
    assert_eq!(
        queue.get(id).unwrap().state,
        NodeState::Done,
        "the task was left behind by its own wait"
    );
    assert_eq!(
        queue.get(id).unwrap().result.as_deref(),
        Some("the tools one, as you said")
    );
}

/// A provider that asks once, then remembers every message it was handed.
struct Remembering {
    calls: Mutex<usize>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Provider for Remembering {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            return Ok(Completion {
                content: String::new(),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![ToolCall {
                    id: "call_ask".into(),
                    kind: "function".into(),
                    function: Function {
                        name: "ask".into(),
                        arguments: "{\"question\":\"which crate?\"}".into(),
                    },
                }],
                usage: Default::default(),
            });
        }
        let mut seen = self.seen.lock().unwrap();
        seen.extend(request.messages.iter().map(|m| m.content.clone()));
        Ok(Completion {
            content: String::from("the tools one, as you said"),
            reasoning: None,
            model: "mock".into(),
            tool_calls: Vec::new(),
            usage: Default::default(),
        })
    }
}

/// Ask, wait, and hand the row to `shape` before answering. What `shape` says
/// on a waiting row must still reach the model that asked.
async fn shaped_while_waiting(
    shape: impl FnOnce(&Queue, TaskId) + Send + 'static,
) -> (Vec<String>, NodeState, Option<String>) {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let (id, _) = queue.append("which crate should hold this?");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut runner = Runner::new(
        queue.clone(),
        Remembering {
            calls: Mutex::new(0),
            seen: seen.clone(),
        },
        store,
        "mock",
    );
    let watching = queue.clone();
    let answered = tokio::spawn(async move {
        for _ in 0..200 {
            if watching.get(id).map(|n| n.state) == Some(NodeState::AwaitingInput) {
                shape(&watching, id);
                // Long enough for the wait's own poll to come round again:
                // a wait that read the change as a cancel has ended by now.
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                if watching.get(id).unwrap().state == NodeState::AwaitingInput {
                    watching.answer(id, "the tools one").unwrap();
                }
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the runner never asked");
    });
    runner.run().await.unwrap();
    answered.await.unwrap();
    let node = queue.get(id).unwrap();
    let seen = seen.lock().unwrap().clone();
    (seen, node.state, node.result)
}

#[rstest]
#[tokio::test]
async fn given_a_task_that_waits_when_the_human_rewrites_it_then_the_new_objective_arrives() {
    let (seen, state, result) = shaped_while_waiting(|queue, id| {
        let _ = queue.redirect(id, "collect the parts from the other crate");
    })
    .await;

    assert_eq!(state, NodeState::Done, "the rewrite did not strand the row");
    assert_eq!(result.as_deref(), Some("the tools one, as you said"));
    let objective = seen
        .iter()
        .position(|m| m.contains("New objective: collect the parts from the other crate"));
    let answer = seen.iter().position(|m| m.contains("the tools one"));
    assert!(objective.is_some(), "the new objective never reached the model");
    assert!(answer.is_some(), "the answer never reached the model");
    assert!(
        objective < answer,
        "the answer was read against the objective it replaced"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_task_that_waits_when_the_human_steers_it_then_the_words_arrive() {
    let (seen, state, _) = shaped_while_waiting(|queue, id| {
        let _ = queue.steer(id, "keep it in pearl-core");
    })
    .await;

    assert_eq!(state, NodeState::Done);
    assert!(
        seen.iter().any(|m| m.contains("keep it in pearl-core")),
        "words given to a waiting row were dropped"
    );
}
