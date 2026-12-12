//! Stories for the page a round writes: the model says when its own work is
//! worth less than the room it takes, and the rounds before the page are
//! replaced by the page rather than by a summary of them.

use pearl_core::{NodeState, Plan, Queue, Settings};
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
        // in for the two before it. Price the first read in the same message:
        // an unpriced first answer is spent on the runner's retry, so no file
        // is opened and the page is never written.
        let page = if n == 2 { self.page } else { "" };
        let price = if n == 0 {
            "\n\n```plan\nrounds: 3\ntokens: 12k\nminutes: 1\n```"
        } else {
            ""
        };
        Ok(Completion {
            content: format!("{page}{price}"),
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
const PAGE: &str = "```carry\nPAGE: a.txt and b.txt were read; what is left is the answer.\nstill owed: none.\n```\n";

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

/// A page longer than everything it would stand in for: taking it would make
/// the next request bigger rather than smaller.
#[rstest]
#[tokio::test]
async fn given_a_page_heavier_than_the_rounds_it_would_replace_when_the_answer_is_read_then_the_reads_stay()
 {
    let dir = TempDir::new().unwrap();
    let body =
        "the row's own words, said again until the page is heavier than what it would replace. "
            .repeat(32);
    let page: &'static str =
        Box::leak(format!("```carry\nPAGE: {body}\nstill owed: none.\n```\n").into_boxed_str());
    let provider = Night::heavy(20, 20).page(page);
    let asked = provider.asked.clone();
    let mut a = setup_night(&dir, provider);
    let (id, _) = a.queue.append("work");
    a.run().await.unwrap();
    let last = asked.lock().unwrap().last().cloned().unwrap();
    assert!(
        said(&last).contains("mark19"),
        "the page took the reads it was heavier than"
    );
    let node = a.queue.get(id).unwrap();
    assert!(
        node.notices.iter().any(|n| n.contains("heavier than")),
        "the person was not told why the page was not taken: {:?}",
        node.notices
    );
}

/// A page written after a night of reads, when there is something for it to
/// stand in for.
const NIGHT: &str =
    "```carry\nPAGE: the files were read; what is left is the answer.\nstill owed: none.\n```\n";

/// A provider that reads one file per round for `reads` rounds, writes a page
/// on the next, and answers after it.
struct Night {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    reads: usize,
    size: usize,
    page: &'static str,
}

impl Night {
    fn new(reads: usize) -> Self {
        Self::heavy(reads, 320)
    }

    fn heavy(reads: usize, size: usize) -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
            reads,
            size,
            page: NIGHT,
        }
    }

    /// The page this model writes, whatever it read.
    fn page(mut self, page: &'static str) -> Self {
        self.page = page;
        self
    }
}

impl Provider for Night {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        if n < self.reads {
            return Ok(Completion {
                content: String::from(
                    "pricing the row.\n\n```plan\nrounds: 2\ntokens: 12k\nminutes: 1\n```",
                ),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![ToolCall {
                    id: format!("c{n}"),
                    kind: "function".into(),
                    function: Function {
                        name: "read".into(),
                        arguments: format!(r#"{{"path":"f{n:02}.txt"}}"#),
                    },
                }],
                usage: Default::default(),
            });
        }
        if n == self.reads {
            return Ok(Completion::text(self.page, "mock"));
        }
        Ok(Completion::text("the answer is in the files", "mock"))
    }
}

fn setup_night(dir: &TempDir, provider: Night) -> Runner<Night> {
    for n in 0..provider.reads {
        std::fs::write(dir.path().join(format!("f{n:02}.txt")), {
            let mut body = format!("mark{n:02}");
            while body.len() < provider.size {
                body.push_str(&format!("mark{n:02}"));
            }
            format!("{body}\n")
        })
        .unwrap();
    }
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite)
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
async fn given_a_round_that_answers_with_only_a_page_when_no_tool_ran_then_the_page_takes_nothing_and_the_answer_is_read()
 {
    let dir = TempDir::new().unwrap();
    let provider = FoldsFirst::new();
    let asked = provider.asked.clone();
    let mut a = setup(&dir, provider);
    let (id, _) = a.queue.append("read it");
    // This story is about a page written with no tool, not about a row that
    // forgot to price itself. Price it first so the page reaches the round
    // that has to decide whether to take it; an unpriced answer would be
    // spent on the runner's correction instead.
    a.queue
        .plan_the_row(
            id,
            Plan {
                rounds: 2,
                tokens: 12_000,
                minutes: 1,
            },
        )
        .unwrap();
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
        row.notices
            .iter()
            .any(|n| n.contains("would have replaced nothing")),
        "the person was not told why the page was not taken: {:?}",
        row.notices
    );
    assert!(
        after.contains("replaces nothing"),
        "the next round was not told the page took nothing: {after}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_night_of_reads_when_the_row_writes_a_page_then_the_request_carries_the_page_and_the_newest_reads()
 {
    let dir = TempDir::new().unwrap();
    let provider = Night::new(20);
    let asked = provider.asked.clone();
    let mut a = setup_night(&dir, provider);
    let (id, _) = a.queue.append("read the files");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = said(asked.last().expect("a request"));
    assert!(
        last.contains("PAGE: the files were read"),
        "the page was not carried: {last:?}"
    );
    // The newest work is verbatim, so the row can read what it just found
    // without spending a round to find it again.
    assert!(
        last.contains("mark19"),
        "the newest read is not in the request: {last}"
    );
    assert!(
        !last.contains("mark00"),
        "a round the page stands in for is still in the request: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_night_of_reads_when_the_report_is_read_then_it_says_what_the_page_folded_and_what_it_kept()
 {
    let dir = TempDir::new().unwrap();
    let provider = Night::new(20);
    let mut a = setup_night(&dir, provider);
    let (id, _) = a.queue.append("read the files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    let folded = row
        .notices
        .iter()
        .find(|said| said.contains("into a page"))
        .unwrap_or_else(|| panic!("the page happened in silence: {:?}", row.notices));
    assert!(
        folded.contains("folded 20 rounds into a page"),
        "the notice does not say how much was written down: {folded}"
    );
    assert!(
        folded.contains("kept the last ") && folded.contains("entries readable"),
        "the notice does not say what stayed readable: {folded}"
    );
    assert!(
        folded.contains("->") && folded.contains("to fit the window"),
        "the notice does not say what the page bought: {folded}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_tail_heavier_than_a_quarter_of_the_point_when_a_page_is_written_then_it_covers_everything_and_says_so()
 {
    let dir = TempDir::new().unwrap();
    let provider = Night::heavy(20, 6_000);
    let asked = provider.asked.clone();
    for n in 0..20 {
        let mut body = format!("mark{n:02}");
        while body.len() < 6_000 {
            body.push_str(&format!("mark{n:02}"));
        }
        std::fs::write(dir.path().join(format!("f{n:02}.txt")), format!("{body}\n")).unwrap();
    }
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let settings = Settings::new("mock");
    settings.apply("window 8000").unwrap();
    let mut a = Runner::new(Queue::new(), provider, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    let (id, _) = a.queue.append("read the files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    let folded = row
        .notices
        .iter()
        .find(|said| said.contains("into a page"))
        .unwrap_or_else(|| panic!("the page happened in silence: {:?}", row.notices));
    assert!(
        folded.contains("the tail did not fit, so the page covers everything"),
        "the notice does not say the tail was dropped: {folded}"
    );

    let asked = asked.lock().unwrap();
    let last = said(asked.last().expect("a request"));
    assert!(
        last.contains("PAGE: the files were read"),
        "the page was not carried: {last:?}"
    );
    assert!(
        !last.contains("mark19"),
        "a read the page covers is still in the request: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_page_that_does_not_say_what_is_still_owed_when_it_is_written_then_the_fold_is_not_taken()
 {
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
