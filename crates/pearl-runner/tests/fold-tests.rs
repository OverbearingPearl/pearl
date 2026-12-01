//! Stories for folding history when the context fills up.
//!
//! The loop is what decides, so these stories drive a run to the window and
//! read what the model was shown: a fold is real when the request after it is
//! smaller and still carries the work.

use std::sync::Mutex;

use pearl_core::Queue;
use pearl_log::{Budget, Role, Store};
use pearl_provider::{Completion, CompletionRequest, Provider, ProviderError, Usage};
use pearl_runner::{FoldPolicy, Runner};
use rstest::rstest;
use tempfile::TempDir;

/// A provider that writes a summary when it is asked to fold, answers a task
/// when it is asked to work, and remembers every request it saw.
struct Recorder {
    requested: Mutex<Vec<CompletionRequest>>,
    answer: &'static str,
}

impl Recorder {
    fn new() -> Self {
        Self {
            requested: Mutex::new(Vec::new()),
            answer: "the task is done",
        }
    }

    fn folds(&self) -> usize {
        self.requested
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                r.messages
                    .iter()
                    .any(|m| m.content.contains("You are folding"))
            })
            .count()
    }

    /// What the fold itself was shown, which is not what the task was shown.
    fn fold_messages(&self) -> Vec<String> {
        self.requested
            .lock()
            .unwrap()
            .iter()
            .find(|r| {
                r.messages
                    .iter()
                    .any(|m| m.content.contains("You are folding"))
            })
            .map(|r| r.messages.iter().map(|m| m.content.clone()).collect())
            .unwrap_or_default()
    }

    /// Which model each request was addressed to, and whether it was a fold.
    fn models_asked(&self) -> Vec<(String, bool)> {
        self.requested
            .lock()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r.model.clone(),
                    r.messages
                        .iter()
                        .any(|m| m.content.contains("You are folding")),
                )
            })
            .collect()
    }

    fn last_messages(&self) -> Vec<String> {
        self.requested
            .lock()
            .unwrap()
            .last()
            .map(|r| r.messages.iter().map(|m| m.content.clone()).collect())
            .unwrap_or_default()
    }
}

impl Provider for Recorder {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let folding = request
            .messages
            .iter()
            .any(|m| m.content.contains("You are folding"));
        let content = if folding {
            "SUMMARY: we read files and decided things"
        } else {
            self.answer
        };
        self.requested.lock().unwrap().push(request);
        Ok(Completion {
            content: content.to_string(),
            reasoning: None,
            model: "mock".into(),
            tool_calls: vec![],
            usage: Usage {
                prompt_tokens: 4_000,
                completion_tokens: 20,
                cached_tokens: 0,
            },
        })
    }
}

/// A budget that lets a short seeded history exceed the tail.
fn tight() -> FoldPolicy {
    FoldPolicy {
        budget: Budget {
            keep_recent: 3,
            tail_tokens: 200,
            min_fold_tokens: 100,
        },
    }
}

/// A window small enough that the seeded history is over it. The window is a
/// live setting now, so the story sets it the way the human would.
fn small_window() -> pearl_core::Settings {
    let settings = pearl_core::Settings::new("mock");
    settings.apply("window 1000").unwrap();
    settings
}

/// Seed a log with `rounds` user/assistant pairs of readable size.
fn seed(dir: &TempDir, bills: usize) -> Store {
    let mut store = Store::open(dir.path().join("log.jsonl")).unwrap();
    for i in 0..bills {
        store
            .append(Role::User, format!("round {i}: {}", "x".repeat(400)))
            .unwrap();
        store
            .append(Role::Assistant, format!("reply {i}: {}", "y".repeat(400)))
            .unwrap();
    }
    store
}

#[rstest]
#[tokio::test]
async fn given_a_log_over_the_window_when_a_task_starts_then_the_model_reads_a_summary() {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 20);
    let recorder = Recorder::new();
    let mut runner = Runner::new(Queue::new(), recorder, store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    runner.queue.append("the next task");

    runner.run().await.unwrap();

    // The fold happened before the task's own request.
    assert_eq!(runner.provider().folds(), 1);
    let shown = runner.provider().last_messages();
    assert!(
        shown[0].starts_with("SUMMARY: we read files"),
        "first message was {shown:?}"
    );
    // The summary is in the log, and so is everything it stands in for: the
    // view is folded, the record is not.
    let entries = runner.log().read().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e.role == Role::Fold && e.covers.is_some())
    );
    assert!(entries.len() > 40);
}

#[rstest]
#[tokio::test]
async fn given_a_folded_log_when_it_is_reopened_then_the_summary_is_reused() {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 20);
    let path = store.path().to_path_buf();

    let mut first = Runner::new(Queue::new(), Recorder::new(), store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    first.queue.append("first task");
    first.run().await.unwrap();
    assert_eq!(first.provider().folds(), 1);
    drop(first);

    // A second process opens the same file. The view is still over the window,
    // but the summary it needs is already in the log, so no model is asked for
    // it a second time.
    let second_store = Store::open(&path).unwrap();
    let mut second = Runner::new(Queue::new(), Recorder::new(), second_store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    second.queue.append("second task");
    second.run().await.unwrap();

    assert_eq!(second.provider().folds(), 0);
    assert!(second.provider().last_messages()[0].starts_with("SUMMARY: we read files"));
}

#[rstest]
#[tokio::test]
async fn given_billed_usage_when_the_model_reports_it_then_the_meter_learns_the_scale() {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 10);
    let mut runner = Runner::new(Queue::new(), Recorder::new(), store, "mock");
    runner.queue.append("a task");
    runner.run().await.unwrap();

    // The mock billed 4000 prompt tokens for a request the character count
    // read as roughly two thousand: the meter learns the scale, so the next
    // estimate is close.
    assert_eq!(runner.meter().samples(), 1);
    assert!(runner.meter().weight() > 1.0);
}

#[rstest]
#[tokio::test]
async fn given_a_log_that_fits_when_a_task_starts_then_nothing_is_folded() {
    let dir = TempDir::new().unwrap();
    // One pair is eight hundred characters, two hundred tokens against a
    // window of a thousand: a history that fits, whatever the fold fraction.
    let store = seed(&dir, 1);
    let mut runner = Runner::new(Queue::new(), Recorder::new(), store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    runner.queue.append("a small task");

    runner.run().await.unwrap();

    assert_eq!(runner.provider().folds(), 0);
    assert!(
        !runner
            .log()
            .read()
            .unwrap()
            .iter()
            .any(|e| e.role == Role::Fold)
    );
}

#[rstest]
#[tokio::test]
async fn given_a_history_over_the_window_when_it_folds_then_the_task_carries_the_news() {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 20);
    let mut runner = Runner::new(Queue::new(), Recorder::new(), store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    let (id, _) = runner.queue.append("the next task");

    runner.run().await.unwrap();

    let notices = runner.queue.get(id).unwrap().notices;
    assert!(
        notices.iter().any(|n| n.contains("folded")),
        "history folded and the task carried none of the news: {notices:?}"
    );
    // A fold and the fold of older outputs happen in a round, and a notice
    // read under the bills has to say which one or the reader cannot tell
    // what the round was doing when the history changed under it. It leads
    // with the hour for the same reason: a row read back after a resume is a
    // list of things that happened at different times, and the round is a
    // count, not a clock.
    assert!(
        notices.iter().all(|n| after_the_clock(n).starts_with("round ")),
        "a notice arrived without the hour or the round it happened in: {notices:?}"
    );
}

/// Seed a log whose bulk is shell output: a call, then a long answer to it.
/// The opening line is the op handle and the last line is what went wrong,
/// which is the pair a fold has to keep.
/// What a notice says once the hour it happened at is behind it.
fn after_the_clock(line: &str) -> &str {
    match line.split_once(' ') {
        Some((when, rest)) if when.len() == 5 && when.as_bytes()[2] == b':' => rest,
        _ => line,
    }
}

fn seed_output(dir: &TempDir, bills: usize, bytes: usize) -> Store {
    let mut store = Store::open(dir.path().join("log.jsonl")).unwrap();
    for i in 0..bills {
        store
            .append_asked(
                format!(
                    "[{{\"id\":\"c{i}\",\"type\":\"function\",\"function\":\
                     {{\"name\":\"bash\",\"arguments\":\"{{}}\"}}}}]"
                ),
                format!("calling round {i}"),
            )
            .unwrap();
        let body = format!(
            "[op {i}] cargo test\n{}\nerror: test failed, to rerun pass `--lib`",
            "x".repeat(bytes)
        );
        store.append_answered(format!("c{i}"), body).unwrap();
    }
    store
}

#[rstest]
#[tokio::test]
async fn given_a_history_of_long_shell_output_when_it_folds_then_the_summary_reads_the_ends_and_not_the_middle()
 {
    let dir = TempDir::new().unwrap();
    let store = seed_output(&dir, 12, 8_000);
    let recorder = Recorder::new();
    let mut runner = Runner::new(Queue::new(), recorder, store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    runner.queue.append("the next task");

    runner.run().await.unwrap();

    assert_eq!(runner.provider().folds(), 1, "the history never folded");
    let shown = runner.provider().fold_messages();
    let transcript = shown
        .iter()
        .find(|m| m.starts_with("Fold these entries"))
        .expect("the fold read no transcript");
    // The handle and the failure survive: a summary that drops either makes
    // the agent run the command again to learn what it already knew.
    assert!(
        transcript.contains("[op 0] cargo test"),
        "{transcript:.200}"
    );
    assert!(
        transcript.contains("error: test failed, to rerun pass `--lib`"),
        "the fold lost the line that said what went wrong"
    );
    // The middle does not. Twelve outputs of eight thousand characters are
    // ninety-six thousand characters of `x`, and a fold that reads them all
    // pays for the bulk it exists to throw away.
    assert!(
        transcript.len() < 30_000,
        "the fold read {} characters of a history it was meant to shorten",
        transcript.len()
    );
    assert!(
        transcript.contains("folded]"),
        "nothing said the middle was left out: {transcript:.200}"
    );
}

/// A provider that asks for one shell round after another, so a single task
/// can fill the window by itself -- the shape a log has when a launch
/// runs one task.
struct Rounder {
    requested: Mutex<Vec<CompletionRequest>>,
    left: Mutex<usize>,
}

impl Rounder {
    fn folds(&self) -> usize {
        self.requested
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                r.messages
                    .iter()
                    .any(|m| m.content.contains("You are folding"))
            })
            .count()
    }

    fn last_messages(&self) -> Vec<String> {
        self.requested
            .lock()
            .unwrap()
            .last()
            .map(|r| r.messages.iter().map(|m| m.content.clone()).collect())
            .unwrap_or_default()
    }

    /// What the task's own rounds were shown, with the fold requests removed.
    fn work_messages(&self) -> Vec<Vec<String>> {
        self.requested
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                !r.messages
                    .iter()
                    .any(|m| m.content.contains("You are folding"))
            })
            .map(|r| r.messages.iter().map(|m| m.content.clone()).collect())
            .collect()
    }
}

impl Provider for Rounder {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let folding = request
            .messages
            .iter()
            .any(|m| m.content.contains("You are folding"));
        let mut left = self.left.lock().unwrap();
        let tool_calls = if folding || *left == 0 {
            vec![]
        } else {
            *left -= 1;
            vec![pearl_provider::ToolCall {
                id: format!("call-{left}"),
                kind: "function".into(),
                function: pearl_provider::Function {
                    name: "bash".into(),
                    // A literal, not a shell expansion: `seq` and `printf`
                    // are not `cmd` builtins, and a story about the window
                    // must not depend on which programs the platform ships.
                    arguments: serde_json::json!({"command": format!("echo {}", "x".repeat(900))})
                        .to_string(),
                },
            }]
        };
        let content = if folding {
            "SUMMARY: the task read a lot".to_string()
        } else {
            "done".to_string()
        };
        self.requested.lock().unwrap().push(request);
        Ok(Completion {
            content,
            reasoning: None,
            model: "mock".into(),
            tool_calls,
            usage: Usage {
                prompt_tokens: 4_000,
                completion_tokens: 20,
                cached_tokens: 0,
            },
        })
    }
}

#[rstest]
#[tokio::test]
async fn given_one_task_that_fills_the_window_when_it_runs_then_it_folds_its_own_messages() {
    // The fold used to be attempted once, before a task's first request. A
    // launch that runs one task therefore never folded, however long the task
    // grew: the header showed a context past the window and no summary.
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let provider = Rounder {
        requested: Mutex::new(Vec::new()),
        left: Mutex::new(8),
    };
    let mut runner = Runner::new(Queue::new(), provider, store, "mock")
        .with_fold(tight())
        .with_settings(small_window())
        .with_tools(dir.path(), pearl_tools::sandbox::Policy::WorkspaceWrite);
    let (id, _) = runner.queue.append("one long task");

    runner.run().await.unwrap();

    let entries = runner.log().read().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e.role == Role::Fold && e.covers.is_some()),
        "a task past the window folded nothing"
    );
    let notices = runner.queue.get(id).unwrap().notices.clone();
    let fold = notices
        .iter()
        .find(|n| n.contains("folded"))
        .expect("no fold notice");
    assert!(
        fold.contains("→"),
        "the fold notice does not say how much it reclaimed: {fold:?}"
    );
    assert!(
        fold.contains("→ ") && fold.contains(", to fit"),
        "the notice counts entries but not the size it saved: {fold:?}"
    );
}

/// The request is the one message a fold may not take away: the kept tail is
/// rounds of answers, and a model shown those without the question reads the
/// queue digest as the thing to answer -- which is how a task once answered
/// the list instead of the human.
#[rstest]
#[tokio::test]
async fn given_one_task_that_folds_its_own_rounds_when_it_runs_then_its_request_is_still_read() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let provider = Rounder {
        requested: Mutex::new(Vec::new()),
        left: Mutex::new(8),
    };
    let mut runner = Runner::new(Queue::new(), provider, store, "mock")
        .with_fold(tight())
        .with_settings(small_window())
        .with_tools(dir.path(), pearl_tools::sandbox::Policy::WorkspaceWrite);
    runner.queue.append("one long task");

    runner.run().await.unwrap();

    assert!(
        runner.provider().folds() >= 1,
        "the task never folded its own rounds"
    );
    let shown = runner.provider().last_messages();
    assert!(
        shown.iter().any(|m| m.contains("one long task")),
        "the fold took the request away: {shown:?}"
    );
    // Not only the last one: every round after the fold reads the question.
    let work = runner.provider().work_messages();
    for (round, messages) in work.iter().enumerate().skip(1) {
        assert!(
            messages.iter().any(|m| m.contains("one long task")),
            "round {round} lost the request: {messages:?}"
        );
    }
}

// Writing a page of prose from a transcript is not the work the expensive
// model is for. The human who names a cheaper one on the same endpoint should
// have every fold go to it, and the work still go where they chose.
#[rstest]
#[tokio::test]
async fn given_a_cheaper_model_named_for_the_fold_when_the_history_folds_then_the_summary_is_asked_of_it()
 {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 20);
    let settings = small_window();
    settings.apply("fold cheap-writer").unwrap();
    let recorder = Recorder::new();
    let mut runner = Runner::new(Queue::new(), recorder, store, "mock")
        .with_fold(tight())
        .with_settings(settings);
    runner.queue.append("the next task");

    runner.run().await.unwrap();

    let asked = runner.provider().models_asked();
    assert_eq!(runner.provider().folds(), 1, "the history never folded");
    assert!(
        asked
            .iter()
            .any(|(m, folding)| *folding && m == "cheap-writer"),
        "the fold went to the working model: {asked:?}"
    );
    assert!(
        asked.iter().any(|(m, folding)| !*folding && m == "mock"),
        "the work followed the fold to the cheap model: {asked:?}"
    );
}

// A fold rewrites the head of the conversation, and the endpoint's cache is a
// promise about prefixes: the first request after a fold is billed the whole
// conversation at full price. On the log this was read from, two folds cost
// 92k and 156k full price -- a tenth of all the full-price spend, for six
// folds -- and no line ever said so.
#[rstest]
#[tokio::test]
async fn given_a_task_that_folds_its_own_rounds_when_the_next_request_is_billed_then_the_row_says_what_the_rewrite_cost()
 {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let provider = Rounder {
        requested: Mutex::new(Vec::new()),
        left: Mutex::new(8),
    };
    let mut runner = Runner::new(Queue::new(), provider, store, "mock")
        .with_fold(tight())
        .with_settings(small_window())
        .with_tools(dir.path(), pearl_tools::sandbox::Policy::WorkspaceWrite);
    let (id, _) = runner.queue.append("one long task");

    runner.run().await.unwrap();

    assert!(runner.provider().folds() >= 1, "the task never folded");
    let notices = runner.queue.get(id).unwrap().notices;
    let said = notices
        .iter()
        .find(|n| n.contains("fold: the rewrite was billed"))
        .expect("a fold was billed and the row said nothing of it");
    assert!(
        said.contains("4.0k full price"),
        "the notice does not say the price in the provider's own bill: {said:?}"
    );
    assert!(
        said.contains("a wider window carries the same history at cache price"),
        "the notice names a cost but not the shape that avoids it: {said:?}"
    );
    // The round after a fold is billed whole by design: that is the rewrite
    // speaking, not a cache that let go, and one fall has one name.
    assert!(
        notices.iter().all(|n| !n.contains("cache:")),
        "a fold's rewrite was also called a collapse: {notices:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_task_that_never_folded_when_it_settles_then_no_rewrite_price_is_named()
 {
    let dir = TempDir::new().unwrap();
    let store = seed(&dir, 1);
    let mut runner = Runner::new(Queue::new(), Recorder::new(), store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    let (id, _) = runner.queue.append("a small task");

    runner.run().await.unwrap();

    assert_eq!(runner.provider().folds(), 0);
    let notices = runner.queue.get(id).unwrap().notices;
    assert!(
        notices
            .iter()
            .all(|n| !n.contains("fold: the rewrite was billed")),
        "a task that never folded was billed for a rewrite: {notices:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_resumed_after_a_hold_when_its_history_folds_again_then_noted_reads_in_the_order_the_rounds_happened()
 {
    // A fold was numbered by the stretch it happened in, while every other
    // notice on the row counts the rounds the row has billed. On a resumed
    // row the report then read `round 17`, `round 18`, `round 12`, `round 39`
    // -- numbers that go backwards inside a list that is in order, so the
    // reader has no way to tell which clock a number is on.
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let provider = Rounder {
        requested: Mutex::new(Vec::new()),
        left: Mutex::new(10),
    };
    let settings = small_window();
    settings.apply("rounds 5").unwrap();
    let mut runner = Runner::new(Queue::new(), provider, store, "mock")
        .with_fold(tight())
        .with_settings(settings)
        .with_tools(dir.path(), pearl_tools::sandbox::Policy::WorkspaceWrite);
    let (id, _) = runner.queue.append("one long task");

    runner.run().await.unwrap();
    assert_eq!(
        runner.queue.get(id).unwrap().state,
        pearl_core::NodeState::Paused,
        "the round limit did not stop the stretch"
    );
    runner.queue.run(id).unwrap();
    runner.run().await.unwrap();

    let notices = runner.queue.get(id).unwrap().notices;
    let folds: Vec<&String> = notices.iter().filter(|n| n.contains("history: folded")).collect();
    assert!(
        folds.len() >= 2,
        "the second stretch never folded again, so nothing was numbered twice: {notices:?}"
    );
    let rounds: Vec<usize> = notices
        .iter()
        .map(|n| {
            n.strip_prefix("round ")
                .and_then(|rest| rest.split(':').next())
                .and_then(|n| n.parse().ok())
                .unwrap_or(0)
        })
        .collect();
    let backwards: Vec<usize> = rounds
        .windows(2)
        .filter(|pair| pair[1] < pair[0])
        .map(|pair| pair[0])
        .collect();
    assert!(
        backwards.is_empty(),
        "noted goes backwards in a list that is in order, at rounds {backwards:?}: {notices:?}"
    );
}

struct Prose {
    requested: Mutex<Vec<CompletionRequest>>,
    prose: String,
}

impl Provider for Prose {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let folding = request
            .messages
            .iter()
            .any(|m| m.content.contains("You are folding"));
        let content = if folding {
            self.prose.clone()
        } else {
            "the task is done".to_string()
        };
        self.requested.lock().unwrap().push(request);
        Ok(Completion {
            content,
            reasoning: None,
            model: "mock".into(),
            tool_calls: vec![],
            usage: Usage {
                prompt_tokens: 4_000,
                completion_tokens: 20,
                cached_tokens: 0,
            },
        })
    }
}

/// The sizes a fold notice claims, in the unit the header writes: `12.4k` or
/// `840`.
fn sizes(notice: &str) -> Option<(f64, f64)> {
    let said = notice.split(", ").nth(1)?;
    let mut halves = said.split(" → ");
    let left = halves.next()?.trim();
    let right = halves.next()?.split(',').next()?.trim();
    let weigh = |text: &str| -> Option<f64> {
        match text.strip_suffix('k') {
            Some(k) => k.parse::<f64>().ok().map(|n| n * 1000.0),
            None => text.parse::<f64>().ok(),
        }
    };
    Some((weigh(left)?, weigh(right)?))
}

/// A page of prose is what a fold writes, and prose is not free. A history
/// whose old entries already go out as a line each is what a page can cost
/// more than.
#[tokio::test]
async fn given_a_page_that_costs_more_than_the_lines_it_replaces_when_the_window_is_full_then_no_fold_is_written()
 {
    let dir = TempDir::new().unwrap();
    let store = seed_output(&dir, 60, 800);
    let prose = Prose {
        requested: Mutex::new(Vec::new()),
        prose: "y".repeat(30_000),
    };
    let mut runner = Runner::new(Queue::new(), prose, store, "mock")
        .with_settings(some_window(4_000));
    let (id, _) = runner.queue.append("the next task");

    runner.run().await.unwrap();

    let notices = runner.queue.get(id).unwrap().notices;
    assert!(
        !notices.iter().any(|n| n.contains("folded")),
        "a page larger than the lines it replaced was written anyway: {notices:?}"
    );
    // The row still finished: a window that cannot be made smaller by folding
    // is the endpoint's to refuse, not the loop's to fail over.
    assert_eq!(
        runner.queue.get(id).unwrap().state,
        pearl_core::NodeState::Done,
        "the row stopped over a fold it did not write"
    );
    // Asked at most twice: once as the budget stands, once with the tail given
    // up. A third request buys the same page it already knows is too long.
    assert!(
        runner.provider().requested.lock().unwrap().len() <= 4,
        "the fold was asked for over and over"
    );
}

/// The window is a setting, so a story sets it the way the human does.
fn some_window(tokens: u32) -> pearl_core::Settings {
    let settings = pearl_core::Settings::new("mock");
    settings.apply(&format!("window {tokens}")).unwrap();
    settings
}

#[tokio::test]
async fn given_a_page_smaller_than_the_lines_it_replaces_when_the_window_is_full_then_the_notice_says_the_history_shrank()
 {
    let dir = TempDir::new().unwrap();
    let store = seed_output(&dir, 60, 800);
    let prose = Prose {
        requested: Mutex::new(Vec::new()),
        prose: "y".repeat(6_000),
    };
    let mut runner = Runner::new(Queue::new(), prose, store, "mock")
        .with_settings(some_window(4_000));
    let (id, _) = runner.queue.append("the next task");

    runner.run().await.unwrap();

    let notices = runner.queue.get(id).unwrap().notices;
    let folded: Vec<&String> = notices.iter().filter(|n| n.contains("folded")).collect();
    assert_eq!(folded.len(), 1, "the history folded once: {notices:?}");
    let (before, after) = sizes(folded[0]).expect("the notice says both sizes");
    // Both sizes are what the request carries, so the second can be read
    // against the first: a fold that prints a number in a different measure
    // reads as one that made the window bigger when it made it smaller.
    assert!(
        after < before,
        "the notice says the fold grew the window: {}",
        folded[0]
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_the_human_spoke_in_when_its_history_folds_then_the_request_carries_what_they_said()
{
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(dir.path().join("log.jsonl")).unwrap();
    for i in 0..10 {
        store
            .append(Role::Assistant, format!("round {i}: {}", "x".repeat(400)))
            .unwrap();
        if i == 4 {
            store.append(Role::User, "换一批").unwrap();
        }
        if i == 7 {
            store.append(Role::User, "cursor用I，topic换一批").unwrap();
        }
    }
    let recorder = Recorder::new();
    let mut runner = Runner::new(Queue::new(), recorder, store, "mock")
        .with_fold(tight())
        .with_settings(small_window());
    runner.queue.append("the next task");
    runner.run().await.unwrap();

    // The rounds are folded and paid for once. The human's turns are not
    // rounds: they come back with the summary, in the order they were said, so
    // an answer still has the list it was answering.
    assert_eq!(runner.provider().folds(), 1);
    let shown = runner.provider().last_messages();
    let summary = shown
        .iter()
        .position(|m| m.starts_with("SUMMARY:"))
        .unwrap_or_else(|| panic!("no summary in the request: {shown:?}"));
    let batch = shown
        .iter()
        .position(|m| m.contains("换一批"))
        .unwrap_or_else(|| panic!("the fold took what the human said: {shown:?}"));
    let cursor = shown
        .iter()
        .position(|m| m.contains("cursor用I"))
        .unwrap_or_else(|| panic!("the fold took what the human said: {shown:?}"));
    assert!(
        summary < batch && batch < cursor,
        "what the human said came back out of order: {shown:?}"
    );
}
