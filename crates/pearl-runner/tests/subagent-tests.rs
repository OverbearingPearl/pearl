//! Stories for subagents: a node fans out into derived runs that settle
//! back as queue events while the human keeps one focus. Each story fails
//! without the fan-out it names.

use pearl_core::{NodeState, Queue};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::{Runner, ToolRegistry};
use rstest::rstest;
use tempfile::TempDir;

/// A provider that answers with a fixed string, so the loop is testable
/// offline and every subagent settles deterministically.
struct Fixed(&'static str);

impl Provider for Fixed {
    async fn complete(&self, _request: CompletionRequest) -> Result<Completion, ProviderError> {
        Ok(Completion {
            content: self.0.to_string(),
            reasoning: None,
            model: "mock".into(),
            tool_calls: vec![],
            usage: Default::default(),
        })
    }
}

#[rstest]
#[tokio::test]
async fn given_running_parent_when_spawn_then_children_have_their_own_logs() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Fixed("ok"), store, "mock");
    let (parent, _) = a.queue.append("the big task");
    a.queue.start(parent).unwrap();
    let spawned = a.spawn(parent, &["part A", "part B"]).unwrap();
    assert_eq!(spawned.len(), 2);
    // Each child is a node under the parent, with a distinct log file.
    for s in &spawned {
        assert_eq!(a.queue.get(s.child).unwrap().parent, Some(parent));
        assert!(s.log.exists());
        assert_ne!(s.log, dir.path().join("parent.jsonl"));
    }
    assert_ne!(spawned[0].log, spawned[1].log);
}

#[rstest]
#[tokio::test]
async fn given_fanned_out_parent_when_children_settle_then_parent_finishes() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Fixed("done"), store, "mock");
    let (parent, _) = a.queue.append("the big task");
    a.queue.start(parent).unwrap();
    let spawned = a.spawn(parent, &["part A", "part B"]).unwrap();
    // The parent records its result but cannot finish while children run.
    a.queue.complete(parent, "orchestrated").unwrap();
    assert_eq!(a.queue.get(parent).unwrap().state, NodeState::Running);
    // The children run the way a fan-out runs them, and settle.
    assert_eq!(a.run_children(&spawned).await.unwrap(), 2);
    for s in &spawned {
        assert_eq!(a.queue.get(s.child).unwrap().state, NodeState::Done);
    }
    // The last child settling lets the waiting parent finish.
    assert_eq!(a.queue.get(parent).unwrap().state, NodeState::Done);
}

#[rstest]
#[tokio::test]
async fn given_fan_out_when_children_run_then_human_focus_stays_on_parent() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Fixed("done"), store, "mock");
    let (parent, _) = a.queue.append("the big task");
    a.queue.start(parent).unwrap();
    a.queue.focus_on(parent).unwrap();
    let spawned = a.spawn(parent, &["part A", "part B"]).unwrap();
    a.run_children(&spawned).await.unwrap();
    // Execution fanned out; attention did not. One focus, on the parent.
    assert_eq!(a.queue.focus(), Some(parent));
}

#[rstest]
#[tokio::test]
async fn given_subagent_when_it_runs_then_its_log_is_separate_from_parent() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Fixed("child answer"), store, "mock");
    let (parent, _) = a.queue.append("parent task");
    a.queue.start(parent).unwrap();
    let spawned = a.spawn(parent, &["child task"]).unwrap();
    let s = &spawned[0];
    a.run_children(&spawned).await.unwrap();
    // The child's answer is in the child's log, not the parent's.
    let child_entries = Store::open(&s.log).unwrap().read().unwrap();
    assert!(child_entries.iter().any(|e| e.content == "child answer"));
    let parent_entries = a.log().read().unwrap();
    assert!(!parent_entries.iter().any(|e| e.content == "child answer"));
}

/// Every round a child buys is a row in the child's own log, owned by the
/// child, exactly as a round the human's row buys is a row in the parent's.
/// The report of a fan-out is read back from there: a child whose rounds were
/// only charged to the queue, never written, reports nothing but its answer.
#[rstest]
#[tokio::test]
async fn given_a_child_when_it_answers_then_its_own_log_carries_what_the_round_cost() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Fixed("part done"), store, "mock");
    let (parent, _) = a.queue.append("the big task");
    a.queue.start(parent).unwrap();
    let spawned = a.spawn(parent, &["part A"]).unwrap();
    a.run_children(&spawned).await.unwrap();

    let own = Store::open(&spawned[0].log).unwrap().read().unwrap();
    let bills: Vec<&pearl_log::Entry> = own
        .iter()
        .filter(|e| e.role == pearl_log::Role::Bill)
        .collect();
    assert_eq!(bills.len(), 1, "the round the child bought left no row");
    assert_eq!(
        bills[0].task,
        Some(spawned[0].child.to_string()),
        "the child's bill is not owned by the child, so no report reads it"
    );
    // The parent's log is the parent's conversation. A child's rounds do not
    // appear in it, or the parent pays for two reports of the same work.
    let ours = a.log().read().unwrap();
    assert!(
        !ours
            .iter()
            .any(|e| e.role == pearl_log::Role::Bill && e.task.as_deref()
                == Some(spawned[0].child.to_string().as_str())),
        "the child's bill was written into the parent's log"
    );
}

/// First round: ask to write a file. Later: answer as if it had.
struct Writer;

impl Provider for Writer {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        let tried = request
            .messages
            .iter()
            .any(|m| m.role == pearl_provider::Role::Tool);
        if !tried {
            return Ok(Completion {
                content: String::new(),
                reasoning: None,
                model: "mock".into(),
                tool_calls: vec![ToolCall {
                    id: "w1".into(),
                    kind: "function".into(),
                    function: Function {
                        name: "write".into(),
                        arguments: r#"{"path":"out.txt","content":"child work"}"#.into(),
                    },
                }],
                usage: Default::default(),
            });
        }
        Ok(Completion::text("wrote it", "mock"))
    }
}

#[rstest]
#[tokio::test]
async fn given_a_read_only_launch_when_a_child_tries_to_write_then_the_copy_stays_clean()
{
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("seed.txt"), "seed").unwrap();
    let store = Store::open(dir.path().join("parent.jsonl")).unwrap();
    let mut a = Runner::new(Queue::new(), Writer, store, "mock")
        .with_tools(dir.path(), pearl_tools::sandbox::Policy::ReadOnly);
    let (parent, _) = a.queue.append("the big task");
    a.queue.start(parent).unwrap();
    let spawned = a.spawn(parent, &["part A"]).unwrap();
    a.run_children(&spawned).await.unwrap();
    let copy = spawned[0].workspace.clone();
    assert!(
        !copy.join("out.txt").exists(),
        "a child wrote into a copy that never lands: {}",
        copy.display()
    );
    let log = std::fs::read_to_string(&spawned[0].log).unwrap();
    assert!(
        log.contains("read-only"),
        "the child was not refused; its log says:\n{log}"
    );
}

#[rstest]
fn given_a_read_only_workspace_when_its_tools_are_listed_then_no_writer_is_offered() {
    let dir = TempDir::new().unwrap();
    let tools = ToolRegistry::new(dir.path(), pearl_tools::sandbox::Policy::ReadOnly);
    let names: Vec<String> = tools
        .specs()
        .iter()
        .map(|s| s.function.name.clone())
        .collect();
    assert!(
        !names
            .iter()
            .any(|n| n == "write" || n == "edit" || n == "revert_bash"),
        "a read-only registry offers a writer it can only refuse: {names:?}"
    );
    assert!(
        names.iter().any(|n| n == "read"),
        "a read-only registry is still the reader: {names:?}"
    );
}
