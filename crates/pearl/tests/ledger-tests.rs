//! Stories for what a row's ledger says about its own history.
//!
//! A row that folds is a row that is cheaper than it looks, and the fold is the
//! one part of the design nobody can see: the notice says it happened, and then
//! the notice scrolls away. The numbers that decide whether folding is worth
//! what it costs -- how often this row folded, and how much of what it sent the
//! cache had already -- are only in the ledger, so the ledger has to say them.

use pearl_core::{Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall, Usage};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

/// What the report window shows for the focused row, as one string.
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

/// A model that reads six kilobytes thirteen times and then answers, billing
/// the token count a provider would: the conversation it read, with the part
/// that was already there served from the cache.
///
/// Thirteen outputs of six kilobytes is the shape the tail's budget exists for
/// -- twenty thousand tokens of tool output against a twelve thousand token
/// tail -- so this model folds without any setting having to be turned down.
struct Heavy {
    round: AtomicUsize,
}

impl Provider for Heavy {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let billed: u32 = request
            .messages
            .iter()
            .map(|m| pearl_log::estimate_text(&m.content))
            .sum();
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        let mut done = if n < 13 {
            Completion {
                content: String::new(),
                reasoning: None,
                model: String::from("mock"),
                tool_calls: vec![ToolCall {
                    id: format!("c{n}"),
                    kind: String::from("function"),
                    function: Function {
                        name: String::from("bash"),
                        arguments: json!({"command": "head -c 6000 work.txt"}).to_string(),
                    },
                }],
                usage: Usage::default(),
            }
        } else {
            Completion::text("every line of it is read", "mock")
        };
        // Nine tenths of the prompt was read on some earlier round, which is
        // the ordinary shape of a long row and the one the ledger is about.
        done.usage = Usage {
            prompt_tokens: billed,
            completion_tokens: 20,
            cached_tokens: billed / 10 * 9,
        };
        Ok(done)
    }
}

#[rstest]
#[tokio::test]
async fn given_a_row_whose_outputs_outgrew_the_work_in_hand_when_the_report_is_read_then_the_ledger_says_how_often_it_folded()
 {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("work.txt"), "WORK".repeat(1_600)).unwrap();
    let queue = Queue::new();
    let store = Store::open(dir.path().join("pearl-log.jsonl")).unwrap();
    let mut runner = Runner::new(
        queue.clone(),
        Heavy {
            round: AtomicUsize::new(0),
        },
        store,
        "mock",
    )
    .with_settings(Settings::new("mock"))
    .with_tools(dir.path(), Policy::WorkspaceWrite);
    let (id, _) = queue.append("read the file through");

    runner.run().await.unwrap();

    let app = pearl_tui::App::new(queue.clone());
    let report = rows_text!(pearl_tui::report_lines(&app, 100));

    // The fold is the one thing about a row that no round's bill can show: a
    // request that carries twelve outputs and one that carries six cost very
    // different money, and the ledger is where the difference is counted.
    let cost = queue.get(id).map(|n| n.cost).unwrap_or_default();
    assert!(cost.folded > 0, "the row never folded, so the story proves nothing");
    assert!(
        report.contains("folded"),
        "the report does not say the row folded:\n{report}"
    );
    // And the share the cache served, which is the number that turns a token
    // count into a bill: the same prompts at a tenth of the price are not the
    // same night.
    assert!(
        report.contains("% cached"),
        "the row does not say how much of it the cache served:\n{report}"
    );
}

/// An endpoint whose window it never states: it refuses anything over `limit`
/// characters of conversation. The human's setting says 128k; this one will not
/// take twelve thousand characters, which is the ordinary case.
struct WillNotTakeMore {
    limit: usize,
    calls: AtomicUsize,
}

impl Provider for WillNotTakeMore {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let size: usize = request.messages.iter().map(|m| m.content.len()).sum();
        if size > self.limit {
            return Err(ProviderError::Refused {
                status: 400,
                message: String::from("this model's maximum context length is exceeded"),
            });
        }
        Ok(if n < 14 {
            Completion {
                content: String::new(),
                reasoning: None,
                model: String::from("mock"),
                tool_calls: vec![ToolCall {
                    id: format!("call_{n}"),
                    kind: String::from("function"),
                    function: Function {
                        name: String::from("read"),
                        arguments: json!({"path": "log.txt", "offset": n + 1, "limit": 10})
                            .to_string(),
                    },
                }],
                usage: Usage::default(),
            }
        } else {
            Completion::text("the log says little", "mock")
        })
    }
}

#[rstest]
#[tokio::test]
async fn given_a_request_the_window_would_not_take_when_the_report_is_read_then_the_ledger_says_the_window_was_full()
 {
    let dir = TempDir::new().unwrap();
    let lines: Vec<String> = (0..20).map(|_| "LOGENTRY".repeat(10)).collect();
    std::fs::write(dir.path().join("log.txt"), lines.join("\n")).unwrap();
    let queue = Queue::new();
    let store = Store::open(dir.path().join("pearl-log.jsonl")).unwrap();
    let mut runner = Runner::new(
        queue.clone(),
        WillNotTakeMore {
            limit: 12_000,
            calls: AtomicUsize::new(0),
        },
        store,
        "mock",
    )
    .with_settings(Settings::new("mock"))
    .with_tools(dir.path(), Policy::ReadOnly);
    let (id, _) = queue.append("read the log");

    runner.run().await.unwrap();

    let app = pearl_tui::App::new(queue.clone());
    let report = rows_text!(pearl_tui::report_lines(&app, 100));

    // A refusal for length is the endpoint saying the fold did not reach far
    // enough, and the rounds it then cost are gone from the request the model
    // reads -- words the log keeps and the conversation does not. A row that
    // says nothing about it is a row the human reads as having lost nothing.
    let cost = queue.get(id).map(|n| n.cost).unwrap_or_default();
    assert_eq!(cost.window_full, 1, "the refusal was not counted");
    assert!(cost.left_out > 0, "no round was left out, so nothing was measured");
    assert!(
        report.contains("window was full"),
        "the report does not say the window refused it:\n{report}"
    );
    assert!(
        report.contains("left out"),
        "the report does not say what the refusal cost the request:\n{report}"
    );
}
