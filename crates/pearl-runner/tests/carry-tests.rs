//! Stories for the page a round writes: the model says when its own work is
//! worth less than the room it takes, and the rounds before the page are
//! replaced by the page rather than by a summary of them.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// A provider that reads a file for two rounds, writes a page on the third,
/// and answers on the fourth.
struct Paging {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    page: &'static str,
}

impl Paging {
    fn new(page: &'static str) -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
            page,
        }
    }
}

impl Provider for Paging {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        let name = match n {
            0 => "a.txt",
            1 => "b.txt",
            2 => "c.txt",
            _ => "",
        };
        if name.is_empty() {
            return Ok(Completion::text("the answer is in a.txt", "mock"));
        }
        // The third round reads one more file and writes the page that stands
        // in for the two before it.
        let page = if n == 2 { self.page } else { "" };
        Ok(Completion {
            content: page.to_string(),
            reasoning: None,
            model: "mock".into(),
            tool_calls: vec![ToolCall {
                id: format!("c{n}"),
                kind: "function".into(),
                function: Function {
                    name: "read".into(),
                    arguments: format!(r#"{{"path":"{name}"}}"#),
                },
            }],
            usage: Default::default(),
        })
    }
}

/// A page that does what it must: says what it did and what is still owed.
const PAGE: &str =
    "```carry\nPAGE: a.txt and b.txt were read; what is left is the answer.\nstill owed: none.\n```\n";

fn said(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A provider that answers its first round with a page and nothing else: no
/// tool call, so the round is the one that settles the row. What it says after
/// the page is the answer the person asked for.
struct FoldsFirst {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
}

impl FoldsFirst {
    fn new() -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
        }
    }
}

impl Provider for FoldsFirst {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            return Ok(Completion::text(PAGE, "mock"));
        }
        Ok(Completion::text("the answer is a.txt", "mock"))
    }
}

fn setup<P: Provider + Sync>(dir: &TempDir, provider: P) -> Runner<P> {
    std::fs::write(dir.path().join("a.txt"), "alpha\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "bravo\n").unwrap();
    std::fs::write(dir.path().join("c.txt"), "charlie\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

#[rstest]
#[tokio::test]
async fn given_a_round_that_answers_with_only_a_page_when_no_tool_ran_then_the_page_is_folded_and_the_answer_is_read()
 {
    let dir = TempDir::new().unwrap();
    let provider = FoldsFirst::new();
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done);
    assert_eq!(
        row.result.as_deref(),
        Some("the answer is a.txt"),
        "the page stood where the answer belongs: the request was settled by a round that said nothing"
    );

    let asked = asked.lock().unwrap();
    assert_eq!(
        asked.len(),
        2,
        "the row settled on the page instead of reading on"
    );
    let after = said(&asked[1]);
    assert!(
        after.contains("PAGE: a.txt and b.txt were read"),
        "the page was not carried after the round that wrote it: {after}"
    );
    assert!(
        row.notices.iter().any(|n| n.contains("folded")),
        "the person was not told the round was folded: {:?}",
        row.notices
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_read_two_files_when_it_writes_a_page_then_the_request_carries_the_page() {
    let dir = TempDir::new().unwrap();
    let provider = Paging {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        page: PAGE,
    };
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = said(asked.last().expect("a request"));
    assert!(
        last.contains("PAGE: a.txt and b.txt were read"),
        "the page was not carried: {last:?}"
    );
    assert!(
        !last.contains("alpha"),
        "a round before the page is still in the request: {last}"
    );
    assert!(
        !last.contains("bravo"),
        "a round before the page is still in the request: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_wrote_a_page_when_the_report_is_read_then_it_says_how_much_it_folded() {
    let dir = TempDir::new().unwrap();
    let provider = Paging {
        asked: Arc::new(Mutex::new(Vec::new())),
        round: AtomicUsize::new(0),
        page: PAGE,
    };
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    let folded = row
        .notices
        .iter()
        .find(|said| said.contains("into a page"))
        .unwrap_or_else(|| panic!("the page happened in silence: {:?}", row.notices));
    assert!(
        folded.contains("folded 2 rounds into a page"),
        "the notice does not say how much was written down: {folded}"
    );
    assert!(
        folded.contains("->") && folded.contains("to fit the window"),
        "the notice does not say what the page bought: {folded}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_page_that_does_not_say_what_is_still_owed_when_it_is_written_then_the_fold_is_not_taken(
) {
    let dir = TempDir::new().unwrap();
    let provider = Paging::new(
        "```carry\nPAGE: a.txt and b.txt were read; what is left is the answer.\n```\n",
    );
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    let last = said(asked.last().expect("a request"));
    assert!(
        last.contains("the page you wrote was not taken"),
        "the row was not told why its page was refused: {last:?}"
    );
    assert!(
        last.contains("alpha"),
        "a page that says nothing about what is owed took the answer with it: {last}"
    );

    let row = a.queue.get(id).unwrap();
    assert!(
        row.notices
            .iter()
            .any(|said| said.contains("a page that does not say what is still owed was not taken")),
        "the report does not say the page was refused: {:?}",
        row.notices
    );
}
