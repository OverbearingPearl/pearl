//! Stories for what a long task carries: the newest tool outputs whole, the
//! older ones a line, and the human told that is what happened.
//!
//! A night of shell work is mostly output. On the log this was read from, tool
//! results were four fifths of every request and the model's own answers were
//! under a fiftieth. The human pays for the same `grep` forty times because
//! each round re-reads the whole conversation -- and the fortieth reading of
//! the first `grep` is worth nothing that the first reading was not.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use pearl_core::{Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Provider, ProviderError, Usage};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use tempfile::TempDir;

/// The shell's own way of printing a file. `cat` on Windows is an MSYS
/// program, and the sandbox cannot start one (ADR 19), so a story that asks
/// for it there measures the cage instead of the feature it names.
fn read_work() -> String {
    let verb = if cfg!(windows) { "type" } else { "cat" };
    format!(r#"{{"command":"{verb} work.txt"}}"#)
}

/// The rows as text, the way the pane would read them.
macro_rules! rows_text {
    ($rows:expr) => {
        $rows
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<String>>()
            .join("\n")
    };
}

/// A night of reading the same file: `rounds` rounds of `cat`, then an answer.
struct Printer {
    rounds: usize,
    asked: Mutex<Vec<CompletionRequest>>,
    done: AtomicUsize,
}

impl Printer {
    fn new(rounds: usize) -> Self {
        Self {
            rounds,
            asked: Mutex::new(Vec::new()),
            done: AtomicUsize::new(0),
        }
    }

    fn last(&self) -> CompletionRequest {
        self.asked.lock().unwrap().last().unwrap().clone()
    }
}

impl Provider for Printer {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let mut done = if self.done.fetch_add(1, Ordering::SeqCst) < self.rounds {
            Completion {
                content: String::new(),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![pearl_provider::ToolCall {
                    id: "1".into(),
                    kind: "function".into(),
                    function: pearl_provider::Function {
                        name: "bash".into(),
                        arguments: read_work().into(),
                    },
                }],
                usage: Usage::default(),
            }
        } else {
            Completion::text("the file is the same every time", "mock")
        };
        done.usage = Usage {
            prompt_tokens: 1_000,
            completion_tokens: 20,
            cached_tokens: 0,
        };
        Ok(done)
    }
}

// Thirty readings of one file. The newest few are the work in hand; the rest
// are a line saying how much was there, and the person is told so rather than
// left to wonder why the agent stopped quoting its first command.
#[rstest]
#[tokio::test]
async fn given_a_night_of_reading_one_file_when_the_report_is_read_then_the_older_outputs_are_a_line_and_the_row_says_so()
 {
    let dir = TempDir::new().unwrap();
    let body = "x".repeat(2_000);
    std::fs::write(dir.path().join("work.txt"), format!("{body}\n")).unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let mut runner = Runner::new(queue.clone(), Printer::new(30), store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    // Thirty reads of one file are also thirty rounds that only looked, which
    // no longer stops a row: the story is about a folded output's words.
    queue.append("read work.txt until you are sure");

    runner.run().await.unwrap();

    let last = runner.provider().last();
    let outputs: Vec<&str> = last
        .messages
        .iter()
        .filter(|m| m.tool_call_id.is_some())
        .map(|m| m.content.as_str())
        .collect();
    assert!(
        outputs.len() >= 30,
        "the night did not happen: {}",
        outputs.len()
    );
    assert!(
        outputs[0].starts_with("[folded:"),
        "the first output was carried whole on the last request: {}",
        outputs[0]
    );
    assert!(
        outputs.last().unwrap().contains(&body),
        "the newest output is the work in hand and must be whole"
    );
    let app = pearl_tui::App::new(queue);
    let report = rows_text!(pearl_tui::report_lines(&app, 100));
    assert!(
        report.contains("the log keeps them whole"),
        "the row never says what became of the older outputs:\n{report}"
    );
    let notice = report
        .lines()
        .find(|line| line.contains("results: folded"))
        .expect("the report has no line about the folded outputs");
    // The hour it happened at leads, the round follows: a row read back after
    // a resume is a list of things that happened at different times, and the
    // round is a count, not a clock.
    let said = notice.trim_start().trim_start_matches('·').trim_start();
    assert!(
        said.len() > "00:00 round 1: ".len()
            && said.as_bytes()[2] == b':'
            && said["00:00".len()..].starts_with(" round "),
        "the line says what happened but not when, or not which round it happened in:\n{report}"
    );
}

// A row that read and changed nothing says so before its answer, because that
// is the fact a human checks first: the answer is words, and the tree is what
// happened.
#[rstest]
#[tokio::test]
async fn given_a_row_that_read_the_tree_and_changed_nothing_when_the_report_is_read_then_it_says_the_tree_is_as_it_was()
 {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("work.txt"), "the same every time\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let mut runner = Runner::new(queue.clone(), Printer::new(2), store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    queue.append("read work.txt and say what it holds");
    runner.run().await.unwrap();

    let app = pearl_tui::App::new(queue);
    let report = rows_text!(pearl_tui::report_lines(&app, 100));
    assert!(
        report.contains("nothing in the tree changed"),
        "the report did not say the tree was untouched: {report}"
    );
    assert!(
        report.contains("the file is the same every time"),
        "the answer did not follow the fact: {report}"
    );
}

// The line is a promise to the row after it, so it is on the screen the human
// reads: what the next row will be told, next to what this one did.
#[rstest]
#[tokio::test]
async fn given_a_row_that_settled_when_the_report_is_read_then_it_shows_the_line_it_left() {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("work.txt"), "the same every time\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let mut runner = Runner::new(queue.clone(), Printer::new(2), store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    queue.append("read work.txt and say what it holds");
    runner.run().await.unwrap();

    let app = pearl_tui::App::new(queue);
    let report = rows_text!(pearl_tui::report_lines(&app, 100));
    assert!(
        report.contains("handed on: read work.txt and say what it holds"),
        "the report does not say what the row left: {report}"
    );
    assert!(
        report.contains("nothing in the tree changed"),
        "the line it left does not say the tree was untouched: {report}"
    );
}

/// A row that prices three rounds and answers in one is the shape a human
/// cannot tell from a question answered well -- so the line states the two
/// numbers and leaves the judgement to the person reading it.
struct Pricer {
    rounds: AtomicUsize,
}

impl Provider for Pricer {
    async fn complete(&self, _request: CompletionRequest) -> Result<Completion, ProviderError> {
        let said = if self.rounds.fetch_add(1, Ordering::SeqCst) == 0 {
            "I will find where the downloads are wired.\n\n\
             ```plan\nrounds: 3, tokens: 25k, minutes: 3\n```\n"
        } else {
            "the manifest names no trigger for it"
        };
        let mut done = Completion::text(said, "mock");
        done.usage = Usage {
            prompt_tokens: 4_500,
            completion_tokens: 60,
            cached_tokens: 0,
        };
        Ok(done)
    }
}

// The row promised three rounds, spent two, and touched nothing: on the screen
// that is one line saying so, next to the answer it produced instead.
#[rstest]
#[tokio::test]
async fn given_a_row_that_promised_more_than_it_spent_when_the_report_is_read_then_the_line_names_both_numbers()
 {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let queue = Queue::new();
    let mut runner = Runner::new(
        queue.clone(),
        Pricer {
            rounds: AtomicUsize::new(0),
        },
        store,
        "mock",
    )
    .with_settings(Settings::new("mock"))
    .with_tools(dir.path(), Policy::WorkspaceWrite);
    queue.append("where is the downloads workflow wired");
    runner.run().await.unwrap();

    let app = pearl_tui::App::new(queue);
    let report = rows_text!(pearl_tui::report_lines(&app, 100));
    assert!(
        report.contains("nothing in the tree changed; promised ~3 rounds, spent 2"),
        "the report does not put the promise beside what was spent: {report}"
    );
}
