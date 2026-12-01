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

fn answers(request: &CompletionRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .filter(|m| m.role == pearl_provider::Role::Tool)
        .map(|m| m.content.clone())
        .collect()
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
        last.ends_with(&want),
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
    a.settings().apply("survey 0").unwrap();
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
    settings.apply("survey 0").unwrap();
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
async fn given_a_run_of_looks_that_reaches_the_survey_line_when_the_next_round_begins_then_the_row_holds_saying_why()
{
    let dir = TempDir::new().unwrap();
    let rounds: Vec<Vec<(&str, &str)>> = (0..12)
        .map(|n| {
            (
                "bash",
                match n % 3 {
                    0 => r#"{"command":"grep -n alpha a.txt"}"#,
                    1 => r#"{"command":"sed -n '1,40p' b.txt"}"#,
                    _ => r#"{"command":"wc -l c.txt"}"#,
                },
            )
        })
        .map(|(t, a)| vec![(t, a)])
        .collect();
    let mut a = setup(&dir, Plan::new(rounds));
    let (id, _) = a.queue.append("survey the files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(row.state, NodeState::Paused, "the survey was not a wall: {:?}", row.error);
    assert!(row.error.is_none(), "a survey was reported as a failure");
    let said = row.activity.clone().unwrap_or_default();
    assert!(
        said.contains("only looked"),
        "the hold does not say what happened: {said:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_survey_written_the_way_a_shell_really_is_when_it_reaches_the_survey_line_then_the_row_holds_saying_why()
{
    let dir = TempDir::new().unwrap();
    // The three shapes a real row writes that the wall read as work: a `cd`
    // in front of a read, a redirect to the null device, and a `>` inside a
    // pattern. A glyph survey in this repository's own log spent a hundred
    // rounds in these shapes and the survey line never counted one of them.
    let rounds: Vec<Vec<(&str, &str)>> = (0..12)
        .map(|n| {
            (
                "bash",
                match n % 3 {
                    0 => r#"{"command":"cd /tmp && grep -n alpha a.txt"}"#,
                    1 => r#"{"command":"git log --oneline 2>/dev/null | head"}"#,
                    _ => r#"{"command":"grep -n '❯\\|▶' b.txt"}"#,
                },
            )
        })
        .map(|(t, a)| vec![(t, a)])
        .collect();
    let mut a = setup(&dir, Plan::new(rounds));
    let (id, _) = a.queue.append("survey the files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.state,
        NodeState::Paused,
        "the survey was not a wall: {:?}",
        row.error
    );
    let said = row.activity.clone().unwrap_or_default();
    assert!(
        said.contains("12 rounds in a row have only looked"),
        "the wall counted the looks wrong: {said:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_survey_whose_commands_name_work_but_change_nothing_when_it_reaches_the_survey_line_then_the_row_holds()
{
    let dir = TempDir::new().unwrap();
    // The shape that beat the words: a read taken through a wrapper the
    // whitelist does not name. On this repository's own log a row spent
    // twenty-four rounds in this shape -- `sh -c`, `python3 -c`, a scratch
    // script written under /tmp and run -- and the survey line counted none
    // of them, because every command named something that is not a read.
    let rounds: Vec<Vec<(&str, &str)>> = (0..12)
        .map(|_| vec![("bash", r#"{"command":"sh -c 'wc -l a.txt'"}"#)])
        .collect();
    let mut a = setup(&dir, Plan::new(rounds));
    let (id, _) = a.queue.append("survey the files");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.state,
        NodeState::Paused,
        "the survey was not a wall: {:?}",
        row.error
    );
    let said = row.activity.clone().unwrap_or_default();
    assert!(
        said.contains("12 rounds in a row have only looked"),
        "the wall counted the looks wrong: {said:?}"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_survey_broken_by_a_round_that_wrote_a_file_when_the_looks_come_again_then_the_row_keeps_working()
{
    let dir = TempDir::new().unwrap();
    // Eleven looks, one write, eleven looks: the wall counts a run, and a run
    // that ended is over. A count that only added would stop a row that did
    // exactly what the wall asks of it.
    let mut rounds: Vec<Vec<(&str, &str)>> = Vec::new();
    for _ in 0..11 {
        rounds.push(vec![("bash", r#"{"command":"sh -c 'wc -l a.txt'"}"#)]);
    }
    rounds.push(vec![("bash", r#"{"command":"echo wrote >> a.txt"}"#)]);
    for _ in 0..11 {
        rounds.push(vec![("bash", r#"{"command":"sh -c 'wc -l a.txt'"}"#)]);
    }
    let mut a = setup(&dir, Plan::new(rounds));
    let (id, _) = a.queue.append("read, write, read");
    a.run().await.unwrap();

    let row = a.queue.get(id).unwrap();
    assert_eq!(
        row.state,
        NodeState::Done,
        "a write in the middle did not end the run of looks: {:?}",
        row.error
    );
}

#[rstest]
#[tokio::test]
async fn given_a_survey_turned_off_when_a_row_only_looks_then_it_never_stops_for_looking() {
    let dir = TempDir::new().unwrap();
    let rounds: Vec<Vec<(&str, &str)>> = (0..12)
        .map(|n| {
            (
                "read",
                match n % 2 {
                    0 => r#"{"path":"a.txt"}"#,
                    _ => r#"{"path":"b.txt"}"#,
                },
            )
        })
        .map(|(t, a)| vec![(t, a)])
        .collect();
    let mut rounds = rounds;
    rounds.push(vec![]);
    let mut a = setup(&dir, Plan::new(rounds));
    a.settings().apply("survey 0").unwrap();
    let (id, _) = a.queue.append("read all day");
    a.run().await.unwrap();
    assert_eq!(
        a.queue.get(id).unwrap().state,
        NodeState::Done,
        "a knob the human turned off held the row"
    );
}
