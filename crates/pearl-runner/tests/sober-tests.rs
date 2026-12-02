//! Stories for how a row reads: a row that keeps looking without changing
//! anything is asked for words, and the tools are off the table for that
//! round. The words alone were advice -- a row on the log this was read from
//! read the same file fifteen rounds running with every tool still offered.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// A provider that asks for the same readings round after round, whatever the
/// row says about how it reads.
struct Looping {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    calls: Vec<(&'static str, &'static str)>,
    rounds: usize,
}

impl Provider for Looping {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        if n >= self.rounds {
            return Ok(Completion::text("answered", "mock"));
        }
        let tool_calls = self
            .calls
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
            usage: Default::default(),
        })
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

fn setup(dir: &TempDir, provider: Looping) -> Runner<Looping> {
    std::fs::write(dir.path().join("a.txt"), "alpha\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_reads_and_changes_nothing_when_it_goes_drunk_then_no_tools_are_offered() {
    let dir = TempDir::new().unwrap();
    let provider = Looping {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        calls: vec![("read", r#"{"path":"a.txt"}"#)],
        rounds: 12,
    };
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    let last = asked.last().expect("a request");
    assert!(
        last.tools.is_empty(),
        "a round that reads drunk still offered {} tool(s)",
        last.tools.len()
    );
    assert!(
        said(last).contains("[the loop reads drunk"),
        "the round was not told how it reads: {}",
        said(last)
    );
    // The row still settles: no tools and a question is an answer, not a hold.
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_writes_a_file_when_the_next_round_is_asked_then_the_tools_come_back() {
    let dir = TempDir::new().unwrap();
    let provider = Looping {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        calls: vec![(
            "write",
            r#"{"path":"b.txt","content":"bravo\n"}"#,
        )],
        rounds: 3,
    };
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("write it");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    assert!(
        !asked.last().expect("a request").tools.is_empty(),
        "a row that changed the tree was still asked for words only"
    );
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);
}
