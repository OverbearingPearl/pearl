//! Stories for what a round tells the model about the round: which one it is,
//! that the last four each asked for one read, that the same file read twice
//! is one read, and that two readings asked for together are answered
//! together.

use pearl_core::{NodeState, Queue, Settings};
use pearl_log::Store;
use pearl_provider::{Completion, CompletionRequest, Function, Provider, ProviderError, ToolCall};
use pearl_runner::{Policy, Runner};
use rstest::rstest;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

/// A provider that reads a plan of tool calls, one round at a time, and
/// answers when the plan runs out. Every request it was asked is kept, so a
/// story can read what the model would have read.
struct Plan {
    asked: Arc<Mutex<Vec<CompletionRequest>>>,
    round: AtomicUsize,
    plan: Vec<Vec<(&'static str, &'static str)>>,
}

impl Plan {
    fn new(plan: Vec<Vec<(&'static str, &'static str)>>) -> Self {
        Self {
            asked: Arc::new(Mutex::new(Vec::new())),
            round: AtomicUsize::new(0),
            plan,
        }
    }
}

impl Provider for Plan {
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, ProviderError> {
        self.asked.lock().unwrap().push(request);
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        let Some(calls) = self.plan.get(n) else {
            return Ok(Completion::text("answered", "mock"));
        };
        let tool_calls = calls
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

fn answers(request: &CompletionRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .filter(|m| m.role == pearl_provider::Role::Tool)
        .map(|m| m.content.clone())
        .collect()
}

/// The facts a round begins with: the loop's own words about the row, which
/// are rebuilt every round rather than stapled to a tool result.
fn facts(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .filter(|m| m.role == pearl_provider::Role::User && m.content.starts_with("[the tree has"))
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

fn setup(dir: &TempDir, plan: Plan) -> Runner<Plan> {
    std::fs::write(dir.path().join("a.txt"), "alpha\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "bravo\n").unwrap();
    std::fs::write(dir.path().join("c.txt"), "charlie\n").unwrap();
    std::fs::write(dir.path().join("d.txt"), "delta\n").unwrap();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    Runner::new(Queue::new(), plan, store, "mock")
        .with_settings(Settings::new("mock"))
        .with_tools(dir.path(), Policy::WorkspaceWrite)
}

#[rstest]
#[tokio::test]
async fn given_a_round_that_ran_a_tool_when_the_next_is_asked_then_the_answer_names_the_round() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![vec![("read", r#"{"path":"a.txt"}"#)]]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let want = format!("[round 1 of {}]", Settings::new("mock").rounds());
    let last = answers(&asked[1]).pop().expect("a tool answer");
    assert!(
        last.contains(&want),
        "the answer does not say which round it was: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_three_rounds_in_a_row_that_each_asked_for_one_read_when_the_next_is_asked_then_the_loop_says_so()
 {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
        vec![("read", r#"{"path":"c.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read three files");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[3]).pop().expect("a tool answer");
    assert!(
        last.contains("3 rounds in a row have each asked for one call"),
        "three single reads in a row went unremarked: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_three_rounds_in_a_row_that_each_ran_one_command_when_the_next_is_asked_then_the_loop_says_so()
 {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("bash", r#"{"command":"ls"}"#)],
        vec![("bash", r#"{"command":"ls"}"#)],
        vec![("bash", r#"{"command":"ls"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("run three commands");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[3]).pop().expect("a tool answer");
    assert!(
        last.contains("3 rounds in a row have each asked for one call"),
        "a command asked for alone is the same round-trip and went unremarked: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_round_that_asked_for_two_reads_when_they_are_answered_then_both_are_there_in_order()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![vec![
        ("read", r#"{"path":"a.txt"}"#),
        ("read", r#"{"path":"b.txt"}"#),
    ]]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read two files");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let got = answers(&asked[1]);
    assert_eq!(got.len(), 2, "one of the two readings is missing: {got:?}");
    assert!(got[0].contains("alpha"), "the first answer is not a's: {got:?}");
    assert!(got[1].contains("bravo"), "the second answer is not b's: {got:?}");
    assert!(
        !got[1].contains("the loop:"),
        "a round that asked for two calls was told it asked for one: {got:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_the_same_file_read_twice_when_nothing_changed_then_the_second_answer_says_so() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read it twice");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let got = answers(&asked[2]);
    assert_eq!(got.len(), 2, "the second read is missing: {got:?}");
    assert!(
        got[1].starts_with("[unchanged since round 1"),
        "the same words were paid for twice: {}",
        got[1]
    );
}

/// What a notice says once the hour it happened at is behind it.
fn after_the_clock(line: &str) -> &str {
    match line.split_once(' ') {
        Some((when, rest)) if when.len() == 5 && when.as_bytes()[2] == b':' => rest,
        _ => line,
    }
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_reads_past_the_kept_results_when_the_older_fold_then_the_notice_names_the_row_s_round()
{
    // Thirty files, each read once: past the kept dozen the older outputs
    // fold, and the notice must say the round the row is on -- its lifetime
    // count, not a stretch's -- because a resumed row re-derives the folds it
    // was already told about, and "round 1" for that is a lie.
    let dir = TempDir::new().unwrap();
    let mut plan = Vec::new();
    for i in 0..30 {
        std::fs::write(dir.path().join(format!("f{i}.txt")), "x".repeat(60).repeat(5)).unwrap();
        plan.push(vec![("read", format!(r#"{{"path":"f{i}.txt"}}"#).leak() as &str)]);
    }
    let plan = Plan::new(plan);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read thirty files");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let notices = &a.queue.get(id).unwrap().notices;
    let fold = notices
        .iter()
        .find(|n| n.contains("results: folded"))
        .expect("the fold never said itself: {notices:?}");
    assert!(
        after_the_clock(fold).starts_with("round 29:"),
        "the fold happened while the row was on its twenty-ninth round, \
         not the round the notice named: {fold}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_the_human_gave_another_stretch_when_the_older_outputs_refold_then_no_round_one_says_so()
 {
    // A stretch is born into a conversation that already holds folds: the
    // notice that announced them is still on the row, and the stretch's
    // first round sets the baseline without speaking. Before this the
    // resumed stretch said "round 1: results: folded" every time it went on,
    // once per stretch, for folds the row had already been told about.
    let dir = TempDir::new().unwrap();
    let mut rounds = Vec::new();
    for i in 0..40 {
        std::fs::write(dir.path().join(format!("f{i}.txt")), "x".repeat(60).repeat(5)).unwrap();
        rounds.push(vec![("read", format!(r#"{{"path":"f{i}.txt"}}"#).leak() as &str)]);
    }
    let plan = Plan::new(rounds);
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let mut settings = Settings::new("mock");
    settings.apply("rounds 30").unwrap();
    let mut a = Runner::new(Queue::new(), plan, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    let (id, _) = a.queue.append("read forty files across two stretches");
    a.run().await.unwrap();
    assert_eq!(
        a.queue.get(id).unwrap().state,
        NodeState::Paused,
        "the first stretch did not stop for want of rounds"
    );

    a.queue.run(id).unwrap();
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let node = a.queue.get(id).unwrap();
    let folds: Vec<&String> = node
        .notices
        .iter()
        .filter(|n| n.contains("results: folded"))
        .collect();
    assert_eq!(
        folds.len(),
        1,
        "the fold was said once for the work that caused it, got {folds:?}"
    );
    assert!(
        after_the_clock(folds[0]).starts_with("round 29:"),
        "the notice names the round the row was on when the fold grew, not \
         a stretch's first: {}",
        folds[0]
    );
}

#[rstest]
#[tokio::test]
async fn given_four_rounds_in_a_row_that_only_looked_when_the_next_is_asked_then_the_loop_says_to_batch_or_spawn()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("bash", r#"{"command":"grep -n alpha a.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha b.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha c.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha d.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("survey the files");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[4]).pop().expect("a tool answer");
    assert!(
        last.contains("4 rounds in a row have only looked"),
        "a run of looks went unremarked: {last}"
    );
    assert!(
        last.contains("child (spawn)"),
        "the remark does not name the way out: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_round_that_worked_when_the_run_of_looks_broke_then_the_count_starts_over() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("bash", r#"{"command":"grep -n alpha a.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha b.txt"}"#)],
        vec![("bash", r#"{"command":"echo wrote >> a.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha c.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha d.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("look, write, look");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    for (n, round) in asked.iter().enumerate().skip(1) {
        for answer in answers(round) {
            assert!(
                !answer.contains("only looked"),
                "round {n} was told of a run the write had broken: {answer}"
            );
        }
    }
}

#[rstest]
#[tokio::test]
async fn given_a_run_of_looks_when_the_loop_remarks_it_then_the_one_call_remark_is_not_repeated()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
        vec![("read", r#"{"path":"c.txt"}"#)],
        vec![("read", r#"{"path":"d.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read four files one at a time");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[4]).pop().expect("a tool answer");
    assert!(last.contains("only looked"), "the run went unremarked: {last}");
    assert!(
        !last.contains("each asked for one call"),
        "two remarks said the same thing twice: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_rounds_that_batched_their_reads_when_they_still_only_look_then_the_loop_says_so()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![
            ("read", r#"{"path":"a.txt"}"#),
            ("read", r#"{"path":"b.txt"}"#),
        ],
        vec![
            ("read", r#"{"path":"c.txt"}"#),
            ("read", r#"{"path":"d.txt"}"#),
        ],
        vec![
            ("read", r#"{"path":"a.txt"}"#),
            ("read", r#"{"path":"b.txt"}"#),
        ],
        vec![
            ("read", r#"{"path":"c.txt"}"#),
            ("read", r#"{"path":"d.txt"}"#),
        ],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read in pairs");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[4]).pop().expect("a tool answer");
    assert!(
        last.contains("4 rounds in a row have only looked"),
        "batching the looking is still looking: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_look_that_touches_a_file_already_read_when_the_answer_is_read_then_the_repeat_is_named()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("bash", r#"{"command":"cat a.txt"}"#)],
        vec![("bash", r#"{"command":"grep -n alpha a.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("look twice");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[2]).pop().expect("a tool answer");
    assert!(
        last.contains("a.txt") && last.contains("round 1"),
        "a re-read went unnamed: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_file_written_between_looks_when_the_look_comes_again_then_the_repeat_is_not_named()
{
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("bash", r#"{"command":"cat a.txt"}"#)],
        vec![("bash", r#"{"command":"echo wrote >> a.txt"}"#)],
        vec![("bash", r#"{"command":"cat a.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read, write, read");
    a.run().await.unwrap();
    assert_eq!(a.queue.get(id).unwrap().state, NodeState::Done);

    let asked = asked.lock().unwrap();
    let last = answers(&asked[3]).pop().expect("a tool answer");
    assert!(
        !last.contains("was already read"),
        "a file the row itself wrote was called a re-read: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_only_looked_for_five_rounds_when_the_next_round_is_asked_then_it_is_told_where_it_stands()
{
    let dir = TempDir::new().unwrap();
    // Six reads of the same file: nothing written, nothing changed. The loop
    // used to spend a wall here and hand the row to the human; the round says
    // where it stands instead, and the row goes on to answer.
    let mut rounds: Vec<Vec<(&str, &str)>> = (0..6)
        .map(|_| vec![("read", r#"{"path":"a.txt"}"#)])
        .collect();
    rounds.push(vec![]);
    let plan = Plan::new(rounds);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read a file all day");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.state,
        NodeState::Done,
        "a row that only looked was stopped instead of answered: {:?} / {:?}",
        row.error,
        row.activity
    );
    let asked = asked.lock().unwrap();
    let last = said(&asked[6]);
    assert!(
        last.contains("[the loop: 5 rounds in a row have only looked"),
        "the round was not told how long it had been looking: {last}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_read_without_writing_when_it_settles_then_the_row_says_the_tree_is_as_it_was() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
    ]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read two files and say what they hold");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done);
    assert_eq!(
        row.changed,
        Some(0),
        "a row that wrote nothing claimed the tree moved"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_wrote_a_file_when_it_settles_then_the_row_counts_that_path() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![vec![(
        "write",
        r#"{"path":"a.txt","content":"alpha\nbeta\n"}"#,
    )]]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("add a line to a.txt");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done);
    assert_eq!(
        row.changed,
        Some(1),
        "the path the row wrote was not counted: {:?}",
        row.changed
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_read_and_then_answered_when_the_tree_is_untouched_then_the_answer_says_so() {
    // The claim a loop cannot read: the row says the work is done, and the
    // tree is exactly as it found it. The loop does not argue -- it says the
    // fact in the round the model is deciding in, and the row is not held, so
    // the second answer (or the same one) is taken. What the row leaves behind
    // is the count on the row, and what the model reads is the fact.
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("read two files and say what they hold");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    let last = facts(&asked[2]);
    assert!(
        last.contains("[the tree has not changed since this row began: what the request asked for is not on disk]"),
        "the round that read twice said nothing about the untouched tree: {last}"
    );
    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done, "the fact ended the row");
    assert_eq!(row.changed, Some(0), "the row did not carry the fact");
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_wrote_and_then_read_when_the_next_round_is_asked_then_it_is_not_told_the_tree_stood_still()
 {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![(
            "write",
            r#"{"path":"a.txt","content":"alpha\nbeta\n"}"#,
        )],
        vec![("read", r#"{"path":"a.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("add a line to a.txt and read it back");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    let last = answers(&asked[2]).pop().expect("a tool answer");
    assert!(
        !last.contains("nothing in the tree has changed"),
        "a row that wrote was told the tree stood still: {last}"
    );
    assert_eq!(a.queue.get(id).unwrap().changed, Some(1));
}

#[rstest]
#[tokio::test]
async fn given_a_row_whose_ceiling_came_before_its_answer_when_the_last_round_answers_in_words_then_the_row_settles()
 {
    // The ceiling is a last resort, and a last resort earns its round: the
    // row is told what the next message has to be, and a message in words is
    // an answer even if it arrives a round late. Before this the ceiling
    // stopped the row without ever saying why, and the only way on was a key
    // that bought the same rounds again.
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let mut settings = Settings::new("mock");
    settings.apply("rounds 2").unwrap();
    let mut a = Runner::new(Queue::new(), plan, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    let (id, _) = a.queue.append("read two files and say what they hold");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Done, "the ceiling round was not taken as an answer");
    let asked = asked.lock().unwrap();
    let last = asked.last().expect("the ceiling round's request");
    assert!(
        said(last).contains("[the ceiling: 3 rounds and"),
        "the round past the ceiling was not told what it was for: {:?}",
        said(last)
    );
    assert!(
        said(last).contains("no tool calls"),
        "the ceiling round did not say what it could be spent on: {:?}",
        said(last)
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_whose_ceiling_round_asks_for_a_tool_when_the_next_round_begins_then_the_stretch_stops()
 {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
        vec![("read", r#"{"path":"c.txt"}"#)],
    ]);
    let store = Store::open(dir.path().join("log.jsonl")).unwrap();
    let mut settings = Settings::new("mock");
    settings.apply("rounds 2").unwrap();
    let mut a = Runner::new(Queue::new(), plan, store, "mock")
        .with_settings(settings)
        .with_tools(dir.path(), Policy::WorkspaceWrite);
    let (id, _) = a.queue.append("read three files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Paused, "a round that asked for tools past the ceiling ran on");
    let said = row.activity.clone().unwrap_or_default();
    assert!(
        said.contains("asked for the change, and asked for tools instead"),
        "the row does not say why it stopped: {said:?}"
    );
}

// A line of work is a list of rows, and each row reads the log of the ones
// above it. That is how "carry on" works -- and it is also why a line gets
// slowly unaffordable: a row was read in full by every row after it. A row
// that settled leaves one line instead, saying what it promised and what it was
// billed, and the rounds behind it stop riding the requests ahead of them.
#[rstest]
#[tokio::test]
async fn given_a_settled_row_when_the_row_after_it_is_sent_then_its_rounds_are_one_line() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![
        vec![("read", r#"{"path":"a.txt"}"#)],
        vec![("read", r#"{"path":"b.txt"}"#)],
    ]);
    let asked = plan.asked.clone();
    let mut a = setup(&dir, plan);
    a.queue.append("read two files and say what they hold");
    a.run().await.unwrap();
    a.queue.append("and now read the third");
    a.run().await.unwrap();

    let asked = asked.lock().unwrap();
    let after = asked.last().unwrap();
    let seen = said(after);
    assert!(
        seen.contains("handed on: read two files and say what they hold"),
        "the row after it did not read the line it was left: {seen}"
    );
    assert!(
        !seen.contains("alpha"),
        "the settled row's file still rides the next row's request: {seen}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_that_changed_the_tree_when_it_settles_then_the_line_it_leaves_says_so() {
    let dir = TempDir::new().unwrap();
    let plan = Plan::new(vec![vec![(
        "write",
        r#"{"path":"a.txt","content":"alpha\nbeta\n"}"#,
    )]]);
    let mut a = setup(&dir, plan);
    let (id, _) = a.queue.append("write the two lines");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    let line = row.handover.expect("the row left no line");
    assert!(line.contains("one path changed"), "{line}");
    assert!(line.contains("spent "), "{line}");
    assert!(line.contains(" up"), "{line}");
}
