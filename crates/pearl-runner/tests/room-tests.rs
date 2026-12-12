//! Stories for the room a row is told it has.
//!
//! The figure is the meter's estimate of what this round's request weighs --
//! the conversation the row will carry, not the rounds a handover stands in
//! for. A room priced on the rounds tells a row to fold work it is not
//! carrying, and the page it writes then stands where the answer belongs.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// A row that reads one fat file and then answers in words. The row after it
/// on the line is the one this file is about: what it inherits is a handover,
/// and the line is what its own first request pays.
struct Reads {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
}

impl Reads {
    fn new() -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
        }
    }
}

impl Provider for Reads {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        // The runner asks once on its own to price a row whose answer carried
        // no plan. That retry is the runner's turn, not one more ask from the
        // second row: answer it without counting it, so the story reads the
        // room from the row's one request.
        let price_retry = request
            .messages
            .iter()
            .any(|m| m.content.contains("has not priced itself"));
        if price_retry {
            return Ok(Completion::text("the row answered", "mock"));
        }
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            return Ok(Completion {
                content: String::from(
                    "pricing the row.\n\n```plan\nrounds: 2\ntokens: 12k\nminutes: 1\n```",
                ),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![ToolCall {
                    id: String::from("c0"),
                    kind: String::from("function"),
                    function: Function {
                        name: String::from("read"),
                        arguments: String::from(r#"{"path":"fat.txt"}"#),
                    },
                }],
                usage: Default::default(),
            });
        }
        Ok(Completion::text("the row answered", "mock"))
    }
}

fn said(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The share the room line reports, as the number before the percent sign.
fn share(room: &str) -> f64 {
    room.split_whitespace()
        .find_map(|word| word.strip_suffix('%'))
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("the room line has no share: {room:?}"))
}

#[rstest]
#[tokio::test]
async fn given_a_line_whose_row_has_settled_when_the_next_row_begins_then_the_room_weighs_what_it_carries()
 {
    let dir = TempDir::new().unwrap();
    // Fat enough that the round above is a third of the window and the
    // handover that stands in for it is a line.
    let mut fat = String::new();
    for n in 0..3_000 {
        fat.push_str(&format!("{n:0>4} sed do eiusmod tempor\n"));
    }
    std::fs::write(dir.path().join("fat.txt"), fat).unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let settings = Settings::new("mock");
    settings.apply("window 20000").unwrap();
    let provider = Reads::new();
    let asked = provider.asked.clone();
    let mut a = Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite);

    let (first, _) = a.queue.append("read the fat file");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(first).unwrap().state, NodeState::Done);

    let (second, _) = a.queue.append("answer after the line");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(second).unwrap().state, NodeState::Done);

    // The first row's rounds are the two before its answer: what the room for
    // the second row must not price.
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 3, "the second row asked more than once");
    let room = asked[2]
        .messages
        .iter()
        .find(|m| m.content.starts_with("[the room:"))
        .map(|m| m.content.clone())
        .unwrap_or_else(|| panic!("the second row was not told the room: {}", said(&asked[2])));
    assert!(
        share(&room) < 80.0,
        "the room priced the rounds its handover stands in for: {room}"
    );
    assert!(
        !room.contains("Fold now"),
        "the row was told to fold a conversation it is not carrying: {room}"
    );
}
