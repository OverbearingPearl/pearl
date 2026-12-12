//! Stories for a round whose words are a tool call.
//!
//! A provider can leak its own call syntax into `content` instead of the
//! `tool_calls` field: what arrives is markup, the wire carries no call, and
//! nothing runs. The round did nothing and the dump is not the answer, so a
//! row that settles on it reads Done over tag soup -- and the human is left
//! reading a call that was never made.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Provider, ProviderError};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

/// What a leaked DeepSeek call looks like when it lands in `content`: the
/// fullwidth-pipe fence, the name, the arguments, and the closing tag.
const LEAK: &str = r#"<｜｜DSML｜｜ invoke name="bash">
<｜｜DSML｜｜ parameter name="command" string="true">ls</｜｜DSML｜｜ parameter>
</｜｜DSML｜｜ invoke>
<｜｜DSML｜｜ calls>"#;

/// A provider that says the scripted words, one round each, and goes on
/// saying the last one for every round after the script runs out.
struct Scripted {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    said: Vec<&'static str>,
}

impl Provider for Scripted {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        let said = self.said.get(n).or(self.said.last()).copied().unwrap_or("");
        // Price the first round in the same message. Without a plan the
        // runner spends it asking for one, so the leaked call never reaches
        // the correction the story reads back on the next request.
        let content = if n == 0 {
            format!("{said}\n\n```plan\nrounds: 2\ntokens: 12k\nminutes: 1\n```")
        } else {
            said.to_string()
        };
        Ok(Completion::text(content, "mock"))
    }
}

fn setup<P: Provider + Sync>(dir: &TempDir, provider: P) -> Runner<P> {
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

/// Every word the request carried, as one string.
fn said(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

// A row that answers with a call in words has not answered: the call did not
// run, the tree did not move, and what the human would read is a dump. The
// row is told in the next request what happened to it, and the round that
// follows is the one that settles the row.
#[rstest]
#[tokio::test]
async fn given_a_round_whose_words_are_a_leaked_call_when_the_next_round_answers_then_the_dump_is_not_the_answer()
 {
    let dir = TempDir::new().unwrap();
    let provider = Scripted {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        said: vec![LEAK, "The file is written; nothing is left."],
    };
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("write the file");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done, "the row never settled");
    assert_eq!(
        row.result.as_deref(),
        Some("The file is written; nothing is left."),
        "the round with the leaked call was taken as the answer"
    );

    let asked = asked.lock().unwrap();
    let last = asked.last().expect("a second request");
    assert!(
        said(last).contains("a tool call written in words does not run"),
        "the round after the leak was not told what happened: {}",
        said(last)
    );
}

// The correction is bounded. A model that answers in markup every time is not
// leaking once, it is not answering at all, and a row that keeps buying the
// same dump is the loop the human pays for. The row fails with the reason in
// words, so the screen says what happened instead of showing a Done over it.
#[rstest]
#[tokio::test]
async fn given_a_model_that_only_answers_in_call_markup_when_the_bound_is_reached_then_the_row_fails_in_words()
 {
    let dir = TempDir::new().unwrap();
    let provider = Scripted {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        said: vec![LEAK],
    };
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("write the file");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Failed, "the row settled anyway");
    let error = row.error.clone().unwrap_or_default();
    assert!(
        error.contains("call markup") && error.contains("not words"),
        "the row does not say why it stopped: {error:?}"
    );
}
