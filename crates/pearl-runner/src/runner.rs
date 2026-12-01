//! runner --- the loop that drains the queue through a provider and tools.
//!
//! One runner, not many. The loop dispatches the next queued node, asks the
//! model, and either finishes the node or executes the tool calls the model
//! requests and asks again. Tool calls run under the node; the log records
//! every result, so a file edit is revertible from the log. The model is
//! chosen per request; the queue is the subject the loop serves.

use crate::spawn::{Spawned, SubagentPool, child_copy, child_log, read_base};
use crate::summary::ModelSummary;
use crate::tools::ToolRegistry;
use pearl_core::{Event, Form, Gauge, NodeState, Queue, Scheduler, Settings, TaskId};
use pearl_log::{Budget, Coverage, Entry, Meter, Role as EntryRole, Store, StoreError};
use pearl_provider::wire::{Width, refusal_width};
use pearl_provider::{
    ChatMessage, Completion, CompletionRequest, Provider, ProviderError, Role, ToolCall,
};
use pearl_tools::sandbox::Policy;
use pearl_tools::{Baseline, Image, Scope};
use serde_json::Value;
use std::path::Path;
use tokio::sync::watch;

/// A bound on tool rounds, so a model that never stops calling tools cannot
/// spin forever. The loop finishes the node in error when it trips.
/// The tool the loop performs itself: fan-out needs the queue and the pool.
const FANOUT: &str = "subagent";
/// The tool that lets a task stop and ask the human a question. The loop runs
/// it itself: the answer is the human's next message, not a workspace call.
const ASK: &str = "ask";

fn wants_ask(c: &pearl_provider::Completion) -> bool {
    c.tool_calls.iter().any(|t| t.function.name == ASK)
}

fn wants_fanout(c: &pearl_provider::Completion) -> bool {
    c.tool_calls.iter().any(|t| t.function.name == FANOUT)
}

/// What a row is told when its rounds run out. It says what happened, how
/// much was spent, and the key that buys another stretch: a bound the human
/// can neither see nor pass is a wall, and the work on the row up to here is
/// real. The number is the one the human set, not one the loop chose.
/// What a row is told when a stretch has run past its ceiling: the round is
/// bought, and what it can be spent on is words.
///
/// The stop that follows is the harness's, not a question for the human: a
/// model that asks for another tool after this line has been told what the
/// round is for, and the row says so on its line rather than in a prompt.
fn at_the_ceiling(rounds: usize, paid: u32) -> String {
    format!(
        "[the ceiling: {rounds} rounds and {} billed. The next message must be the change the \
         request names, or one sentence naming what blocks it -- no tool calls, because a round \
         that asks for one ends this stretch]",
        pearl_core::tokens(paid),
    )
}

/// What a row's line says when the ceiling round asked for tools instead of
/// answering. The same shape as the notes beside it: what happened, what it
/// cost, and what the human's next key buys.
fn out_of_ceiling(rounds: usize, paid: u32, ceiling: usize, budget: u32) -> String {
    let bill = if budget > 0 {
        format!(", {} of the stretch's budget of {}", pearl_core::tokens(paid), pearl_core::tokens(budget))
    } else {
        String::new()
    };
    format!(
        "stopped: {rounds} rounds of tools against a ceiling of {ceiling}{bill} -- the round \
         before was asked for the change, and asked for tools instead; space gives it another \
         {ceiling}"
    )
}

/// What a row reads when its estimate is over the preset and it is waiting
/// for one key: the price, and nothing else the human has to work out.
fn priced(plan: pearl_core::Plan) -> String {
    format!("this looks like {plan} -- space runs it")
}

/// What a row reads after it has said its price: the estimate is taken, and
/// the next round is the work it names rather than another estimate.
fn plan_taken(plan: Option<pearl_core::Plan>) -> String {
    match plan {
        Some(plan) => format!(
            "[the plan is taken: {plan}. Now the work it names, and stop at the change it promised]"
        ),
        None => String::from(
            "[the plan is taken. Now the work it names, and stop at the change it promised]",
        ),
    }
}

/// How far the plan has run, said to the row every round.
///
/// This is the whole of the convergence pressure: a number the model can read,
/// against the number it promised, at the moment it is deciding what to do
/// next. A wall would say the same thing once, to the human, after the money
/// is spent -- and the press it asks for buys another stretch of the same
/// wandering. Past the plan the sentence stops being advice: the next message
/// is the change, or the reason there is none.
fn progress(plan: pearl_core::Plan, round: usize, paid: u32) -> String {
    if round as u32 > plan.rounds || paid > plan.tokens {
        format!(
            "[plan: {plan}; round {round} and {} billed are past it. The next message is the \
             change it names and what proves it, or one sentence naming what blocks it]",
            pearl_core::tokens(paid)
        )
    } else {
        format!(
            "[plan: {plan}; round {round} of {}, {} billed so far. Converge: the change it \
             names, and then stop]",
            plan.rounds,
            pearl_core::tokens(paid)
        )
    }
}

/// The clock the report reads by: local time, to the minute. A queue has no
/// clock, so every notice carries the time it was written at -- read back
/// after a resume, a list of news is a list of things that happened at
/// different hours, and the round alone cannot tell the human which.
fn clock() -> String {
    jiff::ZonedDateTime::now().strftime("%H:%M").to_string()
}

/// The files one tool call touches, as far as the loop can see them: a read
/// or an edit names its path, and a shell command is scanned for tokens that
/// look like paths in this tree. The scan over-matches nothing that matters
/// -- a token without a known ending is not a file the loop speaks of.
fn touched(name: &str, args: &str) -> Vec<String> {
    const ENDS: &[&str] = &[
        ".rs", ".md", ".toml", ".sh", ".lock", ".txt", ".json", ".yml", ".yaml", ".py", ".ts",
        ".js", ".sql", ".html", ".css",
    ];
    let mut paths = Vec::new();
    if let Ok(v) = serde_json::from_str::<Value>(args) {
        if let Some(p) = v.get("path").and_then(Value::as_str) {
            paths.push(String::from(p));
        }
    }
    if name == "bash" {
        let mut token = String::new();
        for c in args.chars().chain(std::iter::once(' ')) {
            if c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-') {
                token.push(c);
            } else {
                if token.contains('.')
                    && ENDS.iter().any(|e| token.ends_with(e))
                    && !paths.contains(&token)
                {
                    paths.push(token.clone());
                }
                token.clear();
            }
        }
    }
    paths
}

/// What a child's row says when its rounds run out. The same key goes on:
/// unlike a row of the human's, a child has a copy of the trunk and a log of
/// its own still standing, and the key picks both up rather than starting it
/// again.
fn a_child_out_of_rounds(rounds: usize) -> String {
    format!(
        "paused after {rounds} rounds of tools without an answer -- space gives it another {rounds}"
    )
}

/// How many paths differ between two readings of the tree: written, edited,
/// deleted, or new. A path whose image is the same in both is not a change,
/// which is what makes a re-read of an unchanged file cost nothing.
fn moved(
    before: &[(std::path::PathBuf, pearl_tools::Image)],
    after: &[(std::path::PathBuf, pearl_tools::Image)],
) -> u32 {
    let count = |said: &[(std::path::PathBuf, pearl_tools::Image)]| {
        said.iter()
            .filter(|(path, image)| {
                before
                    .iter()
                    .find(|(p, _)| p == path)
                    .is_none_or(|(_, was)| was != image)
            })
            .count()
    };
    (count(before) + count(after)) as u32
}

/// The workspace's work files, by fingerprint. Two of these around a round
/// answer the only question the survey line really asks: did this round change
/// anything of the row's. `None` when the tree cannot be walked, which is a
/// row with no hands rather than a round that worked.
fn fingerprints(tools: &ToolRegistry) -> Option<Vec<(std::path::PathBuf, pearl_tools::Image)>> {
    let mut said = pearl_tools::Baseline::images_of(tools.root(), tools.own()).ok()?;
    said.sort_by(|a, b| a.0.cmp(&b.0));
    Some(said)
}

/// Whether a tool call only looked: a read or a search by name, or a shell
/// command whose words only read the workspace. A run of such rounds is a
/// survey, and every round of it re-sends the whole conversation to read
/// with -- the one kind of round a child's narrower window does cheaper.
fn a_look(name: &str, args: &str) -> bool {
    match name {
        "read" | "search" => true,
        "bash" => serde_json::from_str::<Value>(args)
            .ok()
            .and_then(|v| {
                v.get("command")
                    .and_then(Value::as_str)
                    .map(only_reads)
            })
            .unwrap_or(false),
        _ => false,
    }
}

/// Whether a shell command only reads. The reading words are a whitelist,
/// and the writing ones are named outright: a command that redirects or
/// edits in place is work, however innocuous its first word.
fn only_reads(command: &str) -> bool {
    let c = without_the_walk_in(command);
    if c.contains("sed -i") || c.contains(" tee ") || names_a_write(c) {
        return false;
    }
    const READS: &[&str] = &[
        "grep", "rg", "cat", "ls", "find", "head", "tail", "wc", "awk", "sed", "diff", "echo",
        "sort", "uniq", "pwd", "which", "file", "stat", "env", "git log", "git show",
        "git diff", "git status", "git branch",
    ];
    READS.iter().any(|w| c.starts_with(w))
}

/// The command with the `cd <path> && ` in front of it taken off. The shell
/// a row is handed starts at the root of its copy, so a row that names a
/// path absolutely begins every command with one, and reading that word as
/// work is how a hundred rounds of looking came to count as none.
fn without_the_walk_in(command: &str) -> &str {
    let mut c = command.trim_start();
    loop {
        let Some(rest) = c.strip_prefix("cd ") else {
            return c;
        };
        let Some(cut) = rest.find("&&").or_else(|| rest.find(';')) else {
            return c;
        };
        // A lone path is a walk-in; `cd a && b && c` is already chained and
        // is peeled one step at a time by the next turn of the loop.
        if rest[..cut].split_whitespace().count() != 1 {
            return c;
        }
        c = rest[cut..]
            .trim_start_matches("&&")
            .trim_start_matches(';')
            .trim_start();
    }
}

/// Whether the words name a file to write: a redirect outside quotes that is
/// not to the null device and not from one stream to another. A pattern with
/// a `>` in it and a `2>/dev/null` on the end of a read are both reads, and a
/// survey written either way is still a survey.
fn names_a_write(command: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, q @ ('"' | '\'')) => quote = Some(q),
            (None, '>') => {
                let rest: String = chars.clone().collect();
                let rest = rest.trim_start();
                if !(rest.starts_with('&') || rest.starts_with("/dev/null")) {
                    return true;
                }
                // Past the device or the stream this redirect names, so a
                // second redirect in the same words is read as one.
                for c in chars.by_ref() {
                    if c.is_whitespace() || matches!(c, ';' | '|' | '&' | ')') {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// How a child's run ended. Spending its rounds is not a failure: the rounds
/// it did are in its log and its writes are in its copy, and the row can buy
/// it another stretch.
enum Ending {
    Answered(String),
    OutOfRounds,
}

/// What a child's row says when the human took it away mid-flight. The parent
/// reports it in the same words, and a rebuild of the report reads it back.
const TAKEN_AWAY: &str = "stopped: the human took this task away";

/// Whether nothing more should be spent on a row. A queued row is not started
/// yet and a running one is in hand; anything else has been settled by the
/// human's press or by the loop itself, and a round spent on it buys nothing.
fn stopped(queue: &Queue, id: TaskId) -> bool {
    !matches!(
        queue.get(id).map(|node| node.state),
        Some(NodeState::Running)
    )
}

/// How long `serve` sleeps before looking at the queue again. Short enough
/// that a task placed by the surface starts before a human notices the wait.
const IDLE_POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// When history is folded, and how much of it survives.
///
/// The window and the fraction live in `Settings`, where the human may set
/// them while the work runs; this holds only what a fold keeps and reclaims,
/// which is a property of the fold rather than a preference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoldPolicy {
    /// What a fold keeps and what it must reclaim.
    pub budget: Budget,
}

impl Default for FoldPolicy {
    fn default() -> Self {
        Self {
            budget: Budget::default(),
        }
    }
}

/// An error from the provider, the log, or the queue.
#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("provider: {0}")]
    Provider(#[from] ProviderError),
    #[error("log: {0}")]
    Log(#[from] StoreError),
    #[error("queue: {0}")]
    Queue(String),
    #[error("workspace: {0}")]
    Workspace(String),
    #[error("record: {0}")]
    Record(String),
}

impl From<pearl_core::QueueError> for RunnerError {
    fn from(e: pearl_core::QueueError) -> Self {
        Self::Queue(e.to_string())
    }
}

/// The loop: a queue, a provider, a log, and optionally a set of tools.
pub struct Runner<P: Provider> {
    pub queue: Queue,
    provider: P,
    store: Store,
    settings: Settings,
    gauge: Gauge,
    tools: Option<ToolRegistry>,
    fold: FoldPolicy,
    meter: Meter,
    /// The topic whose conversation is being written: the task in flight
    /// belongs to it, and every round it asks for is stamped with it.
    topic: Option<String>,
    /// The task in flight. The digest leaves it and its parts out: a task is
    /// not told what it is about to do.
    task: Option<TaskId>,
    /// The request of the task in flight: the task, its sequence in the log,
    /// and the words the human used. The kept tail of a fold is rounds of
    /// answers, so a summary can stand in for the question too -- and a model
    /// shown the answers without it reads the queue digest as the ask. The
    /// wire view puts this message back when the fold took it.
    request: Option<(TaskId, u64, String)>,
    /// How many of the task's rounds the log has been told about. A round's
    /// bill is final only once its tools have run, so it is written after the
    /// round rather than inside it.
    billed: usize,
    /// What the last request of the task in flight was billed for. A request
    /// re-reads the whole conversation and is charged for all of it, so the
    /// part a round added is this round's prompt less the one before it. It is
    /// cleared when a fold rewrites the conversation, because the round after
    /// a fold has read everything in its window afresh.
    read: Option<u32>,
    /// What the view weighed when that request went out, in the meter's own
    /// scale. The bill is a floor for the next round's decision only together
    /// with the reading it was taken against: the view has grown since, and
    /// the growth is the part the endpoint has not seen yet.
    read_view: u32,
    /// The smallest conversation the endpoint has refused for being too long,
    /// in the meter's scale. `None` until one is refused.
    ///
    /// The window is the human's to set, and a number set too large is not a
    /// preference the loop can honour: it is a request that comes back refused,
    /// after the whole prompt has been paid for and none of it answered. The
    /// refusal is the only trustworthy reading of the endpoint's real window,
    /// so it is kept and the fold point is drawn under it.
    ceiling: Option<u32>,
    /// How many older tool outputs the last request carried as a line. The
    /// line moves in steps, and the human is told once each time it moves --
    /// not once per round, which would bury the report in the same sentence.
    stubbed: std::cell::Cell<usize>,
    /// How many whole windows each row has been told it paid. The notice is
    /// a fact about the row's spend, said once per window rather than once
    /// per round, so a long row carries the fact without burying its report.
    spend_told: std::collections::HashMap<TaskId, u32>,
    /// Whether a fold is waiting for the bill that prices its rewrite. The
    /// fold's own notice speaks in the meter's estimate; the rewrite's cost
    /// is only known once the endpoint has billed the first request after
    /// it, so the fold leaves this flag and the bill settles the debt.
    fold_owed: bool,
    /// The share of each row's last request the endpoint served from cache,
    /// in percent. A row whose cache held and then collapses has had its
    /// prefix rewritten or let go, and the bill shows it before any eye does.
    cache_seen: std::collections::HashMap<TaskId, u8>,
    /// The rows that have been told their cache collapsed. Once per row: the
    /// fact is the same fact every round after it, and the report is read.
    cache_told: std::collections::HashMap<TaskId, ()>,
    /// The question the row in flight is waiting on, while it waits. The human
    /// answers with a number or a name, and a fold can take the round that
    /// offered the list the number counts: on the log this was read from, a row
    /// spent fifty rounds re-deriving which codepoint "17" meant while its own
    /// summary said the list was gone. So the turn the human answers in carries
    /// the question with it -- the human's turn outlives the fold, the
    /// question is what makes it an answer.
    asking: Option<String>,
}

/// How many of the newest tool outputs a request carries whole. They are the
/// work in hand: the file just read, the test just run.
const KEEP_RESULTS: usize = 12;

/// How many outputs the fold line takes at a time. It moves once every this
/// many rounds rather than every round, because the bytes before it are what
/// a prefix cache is paid for and rewriting them each round makes the whole
/// tail a miss.
const RESULT_STEP: usize = 16;

impl<P: Provider + Sync> Runner<P> {
    pub fn new(queue: Queue, provider: P, store: Store, model: impl Into<String>) -> Self {
        Self {
            queue,
            provider,
            store,
            settings: Settings::new(model),
            gauge: Gauge::new(),
            tools: None,
            fold: FoldPolicy::default(),
            topic: None,
            task: None,
            request: None,
            billed: 0,
            read: None,
            read_view: 0,
            ceiling: None,
            stubbed: std::cell::Cell::new(0),
            spend_told: std::collections::HashMap::new(),
            fold_owed: false,
            cache_seen: std::collections::HashMap::new(),
            cache_told: std::collections::HashMap::new(),
            asking: None,
            meter: Meter::new(),
        }
    }

    /// Fold history at a different window or different fractions.
    /// Share the live configuration with the surface, so a knob set there
    /// is in force for the next request rather than the next process.
    pub fn with_settings(mut self, settings: Settings) -> Self {
        self.settings = settings;
        self
    }

    /// Take the most recent shell op back, restoring the workspace. `None`
    /// when there is nothing to undo. This is the headline promise made
    /// reachable: the op id was always reported, and nothing could act on it.
    pub fn revert_last(&mut self) -> Result<Option<String>, RunnerError> {
        match &mut self.tools {
            Some(tools) => tools
                .revert_last()
                .map_err(|e| RunnerError::Workspace(e.to_string())),
            None => Ok(None),
        }
    }

    /// The live configuration this runner reads.
    pub fn settings(&self) -> Settings {
        self.settings.clone()
    }

    pub fn with_fold(mut self, fold: FoldPolicy) -> Self {
        self.fold = fold;
        self
    }

    /// The meter that decides how full the context is.
    pub fn meter(&self) -> Meter {
        self.meter
    }

    /// Give the model hands: a workspace and a sandbox policy for its tools.
    pub fn with_tools(self, root: impl AsRef<std::path::Path>, policy: Policy) -> Self {
        let scope = Scope::new(root.as_ref());
        self.with_tools_scoped(root, policy, scope)
    }

    /// Give the model hands that walk the same scope the surface shows.
    pub fn with_tools_scoped(
        mut self,
        root: impl AsRef<std::path::Path>,
        policy: Policy,
        scope: Scope,
    ) -> Self {
        let tools = ToolRegistry::new(root, policy)
            .with_scope(scope)
            .with_limit(self.settings.timeout());
        // The log is a file in the workspace more often than not, and it grows
        // while a command runs. Naming it here is what keeps an undo of that
        // command from rewriting the conversation that recorded it.
        let log = self.store.path().to_path_buf();
        tools.own().add(&log);
        tools.own().add(log.with_extension("lock"));
        self.tools = Some(tools);
        self
    }

    /// Keep the thinking beside the answer: in the log for the record, on the
    /// node for the screen. Neither is sent back to the endpoint.
    fn keep_thinking(
        &mut self,
        id: TaskId,
        done: &pearl_provider::Completion,
    ) -> Result<(), RunnerError> {
        if let Some(thought) = &done.reasoning {
            self.store.append(EntryRole::Reasoning, thought.clone())?;
            let _ = self.queue.thought(id, thought.clone());
        }
        Ok(())
    }

    /// What this node's settled children found, one line each. A child that
    /// failed reports its failure: the parent decides what to do about a part
    /// that could not be done, rather than being stranded by it.
    fn findings(&self, parent: TaskId) -> Vec<String> {
        let Some(node) = self.queue.get(parent) else {
            return Vec::new();
        };
        node.children
            .iter()
            .filter_map(|c| self.queue.get(*c))
            .filter_map(|c| {
                if let Some(said) = c.result.clone().or_else(|| c.error.clone()) {
                    return Some(format!("{}: {said}", c.title));
                }
                // A child that stopped for want of rounds has answered
                // nothing and failed nothing. Saying so is not the same as
                // saying nothing: the parent decides with it or without it,
                // and silence read as success is a decision made by accident.
                (c.state == NodeState::Paused).then(|| {
                    format!(
                        "{}: paused without an answer -- the human can go on from its row",
                        c.title
                    )
                })
            })
            .collect()
    }

    /// The tools this loop offers: the workspace's, plus fan-out, which the
    /// loop performs itself because it needs the queue and the pool.
    pub fn all_specs(&self) -> Vec<pearl_provider::ToolSpec> {
        let mut specs = self.tools.as_ref().map(|t| t.specs()).unwrap_or_default();
        specs.push(pearl_provider::ToolSpec::new(
            ASK,
            "Stop and ask the human one question when the answer decides what to do next and guessing would waste the work. The task waits, visibly, until they answer; the answer arrives as the next message.",
            serde_json::json!({"type":"object","properties":{"question":{"type":"string"}},"required":["question"]}),
        ));
        specs.push(pearl_provider::ToolSpec::new(
            FANOUT,
            "Send work to child tasks that run at the same time, each in its own copy of the workspace and its own log. Use it for a wide search or a lot of reading even when there is only one part: what the child reads stays out of this conversation, and only its conclusion comes back. What a child changes lands in your tree as one undo when it settles; a file you changed meanwhile is refused rather than overwritten. Returns what each child found.",
            serde_json::json!({"type":"object","properties":{"titles":{"type":"array","items":{"type":"string"}}},"required":["titles"]}),
        ));
        specs
    }

    /// The names on offer, for a surface or a story that asks what is possible.
    pub fn tool_names(&self) -> Vec<String> {
        self.all_specs()
            .iter()
            .map(|s| s.function.name.clone())
            .collect()
    }

    /// Fan this node out and wait for the children, then report what each one
    /// found. A refusal is a tool result, not a dead task: the parent reads it
    /// and decides what to do next.
    async fn fanout(&mut self, parent: TaskId, arguments: &str) -> String {
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        let titles: Vec<String> = args
            .get("titles")
            .and_then(|t| t.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if titles.is_empty() {
            return String::from("subagent: no titles given");
        }
        let spawned = match self.spawn(parent, &titles) {
            Ok(s) => s,
            Err(e) => return format!("subagent: {e}"),
        };
        if let Err(e) = self.run_children(&spawned).await {
            return format!("subagent: {e}");
        }
        spawned
            .iter()
            .map(|s| {
                let node = self.queue.get(s.child);
                let title = node.as_ref().map(|n| n.title.clone()).unwrap_or_default();
                // A child taken away alone -- the human drilled into the
                // fan-out and stopped one of them -- has no result and no
                // error, because a cancelled row refuses both. The parent
                // still hears that it stopped, rather than that it said
                // nothing, which is not the same claim.
                let said = node
                    .as_ref()
                    .and_then(|n| {
                        n.result.clone().or_else(|| n.error.clone()).or_else(|| {
                            // A child that stopped for want of rounds is
                            // neither answered nor failed. The parent hears
                            // which, because the two are different work for
                            // it to do next.
                            (n.state == NodeState::Paused).then(|| {
                                String::from(
                                    "paused without an answer -- the human can go on from its row",
                                )
                            })
                        })
                    })
                    .unwrap_or_else(|| String::from("(cancelled before it answered)"));
                format!("- {title}: {said}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Share the window's reading with the surface, so the fill and the folds
    /// are on the screen while the work runs.
    pub fn with_gauge(mut self, gauge: Gauge) -> Self {
        self.gauge = gauge;
        self
    }

    /// Share the ledger of takeable writes with the surface.
    pub fn with_ops(mut self, ops: pearl_tools::Ops) -> Self {
        self.tools = self.tools.take().map(|t| t.with_ops(ops));
        self
    }

    /// The log the loop records into.
    pub fn log(&self) -> &Store {
        &self.store
    }

    /// The provider the loop asks, for callers that inspect or settle it.
    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// The conversation this task may read: the rows at or above it on its
    /// own line. A row written below it is a plan the human has not asked
    /// about, and a row on another line is another conversation.
    fn view_for_task(&self) -> Result<Vec<pearl_log::Entry>, StoreError> {
        let owners = self.queue.owners();
        let allowed = self.task.map(|id| self.queue.context_tasks(id));
        self.store
            .read_view_scoped(self.topic.as_deref(), &owners, allowed.as_ref())
    }

    /// The conversation as it would go on the wire: everything the log holds
    /// except what a summary already stands in for.
    fn messages(&self) -> Result<Vec<ChatMessage>, StoreError> {
        let owners = self.queue.owners();
        let allowed = self.task.map(|id| self.queue.context_tasks(id));
        // The turns of the human a fold stands in for come back with the view,
        // apart from it: the summary measures the view, and what the human said
        // goes on the wire after the summary. A fold summarizes rounds, and the
        // human's turn is not a round.
        let (mut view, said) = self.store.read_view_scoped_spared(
            self.topic.as_deref(),
            &owners,
            allowed.as_ref(),
        )?;
        // A fold keeps the newest rounds and may take the request with them.
        // The rounds are answers, and an answer without its question leaves
        // the queue digest as the only user turn with something to say --
        // which is how a task once answered the list instead of the human.
        // Put the request back where the summary ends and the kept rounds
        // begin, so the view always starts with what was asked.
        let mut asked = false;
        if let Some((task, seq, said)) = &self.request {
            if self.task == Some(*task) && !view.iter().any(|e| e.seq == *seq) {
                let after = view
                    .iter()
                    .take_while(|e| e.role == EntryRole::Fold)
                    .count();
                view.insert(after, Entry::new(*seq, EntryRole::User, said.clone()));
                asked = true;
            }
        }
        // Everything else the human said that a fold covered, in the order they
        // said it, right after the summary and the request: an answer to a
        // question whose list is in the summary is still an answer, and a
        // number alone is not.
        let mut at =
            view.iter().take_while(|e| e.role == EntryRole::Fold).count() + usize::from(asked);
        for entry in said {
            if view.iter().any(|e| e.seq == entry.seq) {
                continue;
            }
            view.insert(at, entry);
            at += 1;
        }
        let mut messages = replay(&view);
        // A heading with nothing under it is not context: a lone task's digest
        // is empty, and the sentence that introduced it talked about rows and
        // their owners to a conversation that has one row and no owner. The
        // digest exists to say what changed elsewhere; with nothing elsewhere
        // there is nothing to say, and the message it came in is a user turn
        // that reads like an instruction.
        let digest = self.queue.digest(self.task);
        if !digest.trim().is_empty() {
            messages.push(ChatMessage::new(
                Role::User,
                format!(
                    "The queue, as it stands. What is done is done -- do not redo it, and do not \
                     take work that another row still owns.\n\n{digest}"
                ),
            ));
        }
        Ok(messages)
    }

    /// Fold history when the context is full enough to need it. Returns
    /// whether anything was folded.
    ///
    /// The summary is written back as a new entry that covers the range it
    /// replaced, so a resumed run shows the same view without paying for
    /// the same summary twice. The folded entries stay in the log.
    async fn fold_if_needed(&mut self, id: TaskId, round: usize) -> Result<bool, RunnerError> {
        let shown = self.view_for_task()?;
        // Remembered before the decision, because the request that follows is
        // the one the next round's bill will be read against.
        self.read_view = self.carried(&shown);
        if !self.over_threshold(&shown) {
            return Ok(false);
        }
        self.fold(id, &shown, round).await
    }

    /// Fold without asking whether the view is over the window. The endpoint
    /// has already answered that question, and it is the only reader that
    /// counts everything the request carries.
    async fn fold(
        &mut self,
        id: TaskId,
        shown: &[Entry],
        round: usize,
    ) -> Result<bool, RunnerError> {
        // Measured here and not carried in from the decision to fold, because
        // a refusal folds without having looked, and the two sizes the notice
        // prints have to be the same size: the window is about what the
        // request carries, not about what the log holds.
        let before = self.carried(shown);
        // The fold is a page of prose written from a transcript, which is not
        // what the working model is priced for. The human names the cheap one.
        let model = self.settings.fold_model();
        let summarizer = ModelSummary::new(&self.provider, &model, self.gauge.clone())
            .for_row(self.queue.clone(), id);
        let mut budget = self.budget();
        let mut projection = pearl_log::project(shown, &budget, &summarizer, &self.meter).await;
        // A page can cost more than the lines it replaces, because those lines
        // already go out as a line each: folded as they stand, the covered
        // entries were a stub apiece and the page is longer than all of them.
        // A fold that leaves the request larger pays a request to make the
        // next one longer, so the tail is given up and the same entries are
        // read again -- `keep_recent` is what the row cannot do without, and
        // the tail was the whole reason the page did not fit. A page that does
        // not fit even then is not written at all.
        while let Some(covers) = projection.covered {
            if self.carried_after_fold(shown, covers, &projection.summary) < before {
                break;
            }
            if budget.tail_tokens == 0 {
                return Ok(false);
            }
            budget.tail_tokens = 0;
            projection = pearl_log::project(shown, &budget, &summarizer, &self.meter).await;
        }
        let Some(covers) = projection.covered else {
            return Ok(false);
        };
        let after = self.carried_after_fold(shown, covers, &projection.summary);
        self.store.append_fold(projection.summary, covers)?;
        self.gauge.folded();
        // The next request reads the folded conversation from its start, so
        // none of it was billed to this task before the fold took it away.
        self.read = None;
        self.fold_owed = true;
        self.read_view = after;
        // The gauge says a fold happened; the task says what it cost, so the
        // human reading this task's report knows why the runner stopped quoting
        // its first messages. Once per fold, with the size before and after: a
        // count alone says how often, never whether it was worth doing, and a
        // running total hides the shape of a long log behind one number.
        let entries = covers.last.saturating_sub(covers.first) + 1;
        // The row's round, not this stretch's: a fold prepares the round now
        // starting, which the row has not billed yet, so its number is the
        // rounds billed plus one -- the count the rewrite and the results are
        // said in. A row the human resumed carries the rounds before the
        // hold, and a count that restarts at one makes the report read
        // 18, 12, 39 in a list that is in order.
        let said = self
            .queue
            .get(id)
            .map(|n| n.cost.rounds as usize + 1)
            .unwrap_or(round);
        let _ = self.noticed(
            id,
            said,
            format!(
                "history: folded {entries} older entries, {} → {}, to fit the window",
                Self::thousands_impl(before),
                Self::thousands_impl(after),
            ),
        );
        Ok(true)
    }

    /// What a view weighs as the request will carry it, not as the log holds
    /// it: the older outputs go out as a line each, and a window measured
    /// against the whole log would fold a conversation that fits with room
    /// spare. A copy, because the fold itself must summarise what was really
    /// said.
    fn carried(&self, entries: &[Entry]) -> u32 {
        let mut carried = entries.to_vec();
        pearl_log::fold_results(
            &mut carried,
            |e| e.role == EntryRole::Tool && e.call.is_some(),
            |e| &mut e.content,
            KEEP_RESULTS,
            RESULT_STEP,
        );
        self.meter.total(carried.iter().flat_map(|e| e.weighed()))
    }

    /// What the view would weigh with the covered range standing as its page:
    /// the entries that stay, and the page where they were.
    fn carried_after_fold(&self, shown: &[Entry], covers: Coverage, summary: &str) -> u32 {
        let mut left: Vec<Entry> = shown
            .iter()
            .filter(|e| !(covers.first..=covers.last).contains(&e.seq))
            .cloned()
            .collect();
        left.push(Entry::fold(u64::MAX, summary, covers));
        self.carried(&left)
    }

    /// A token count as the header writes it: `12.4k`, or `840` under a
    /// thousand, because a size change is read at a glance and `12413` is
    /// arithmetic at a glance.
    fn thousands_impl(tokens: u32) -> String {
        if tokens < 1000 {
            tokens.to_string()
        } else {
            format!("{:.1}k", f64::from(tokens) / 1000.0)
        }
    }

    /// The fold's budget, scaled to the window in force. A tail of eight
    /// thousand tokens is right for a 128k window and impossible for a 2k one:
    /// without this, lowering the window could never reclaim anything.
    fn budget(&self) -> Budget {
        let fold_at = self.fold_at();
        let mut budget = self.fold.budget;
        budget.tail_tokens = budget.tail_tokens.min(fold_at / 2);
        budget.min_fold_tokens = budget.min_fold_tokens.min(fold_at / 4);
        budget
    }

    /// Where the conversation is folded, in the meter's own scale.
    ///
    /// The human sets a window for a model, and nothing in the loop can check
    /// it against the model without spending a request. A refusal spends one:
    /// it says the conversation that went out was too long, and it says so
    /// after the prompt has been paid for and nothing came back. So a refusal
    /// is remembered, and the fold point moves to half of it -- half, because
    /// the reading that let the request out in the first place was the same
    /// estimate, and it must not be trusted to land just under the edge.
    ///
    /// Before any refusal this is the human's number, which is the only
    /// reading there is. A fold still keeps `tail_tokens` and calls a fold
    /// worth making above `min_fold_tokens`, both drawn from whatever this
    /// returns, so a smaller ceiling makes a tighter fold rather than one that
    /// reclaims nothing.
    fn fold_at(&self) -> u32 {
        let set = self.settings.fold_at();
        match self.ceiling {
            Some(ceiling) => set.min(ceiling / 2),
            None => set,
        }
    }

    /// Whether the view is full enough to fold.
    ///
    /// Two readings, and the larger decides. The estimate is what the text and
    /// the calls weigh; the other is what the endpoint actually billed for the
    /// last request, plus what the view has grown by since. The endpoint counts
    /// the framing and the tool schemas as well, which no local count sees: on
    /// the night this was read from, the estimate said 38k where the endpoint
    /// billed 145k, past a 128k window with the fold never called.
    fn over_threshold(&self, entries: &[Entry]) -> bool {
        let now = self.meter.total(entries.iter().flat_map(|e| e.weighed()));
        let known = self
            .read
            .map(|billed| billed.saturating_add(now.saturating_sub(self.read_view)))
            .unwrap_or(0);
        now.max(known) >= self.fold_at()
    }

    /// Teach the meter what the request actually cost, so the next estimate is
    /// in the provider's scale rather than in a character count.
    fn learn(
        &mut self,
        id: TaskId,
        messages: &[ChatMessage],
        usage: pearl_provider::Usage,
        ms: u64,
        note: String,
        rounds: usize,
    ) {
        let billed = usage.prompt_tokens;
        self.gauge.spent_with_cache(billed, usage.cached_tokens);
        let mut cost = pearl_core::Cost::round(billed, usage.completion_tokens, ms);
        cost.cached = usage.cached_tokens;
        let added = self.read.map(|was| billed.saturating_sub(was));
        self.read = Some(billed);
        let bill = match added {
            Some(added) => pearl_core::Bill::reading(cost, added, note),
            None => pearl_core::Bill::doing(cost, note),
        };
        self.queue.charge(id, bill);
        self.gauge.charge(cost);
        self.tell_the_spend(id, rounds == 1);
        self.tell_the_rewrite(id, cost);
        self.tell_the_cache(id, added.is_some(), billed, cost.cached.min(billed));
        // The same basis the view is weighed on, calls included: a meter
        // calibrated on the prose alone would learn a weight inflated by
        // everything it could not see, and then count the calls twice.
        let calls: Vec<String> = messages
            .iter()
            .filter(|m| !m.tool_calls.is_empty())
            .map(|m| serde_json::to_string(&m.tool_calls).unwrap_or_default())
            .collect();
        let estimated = self.meter.total(
            messages
                .iter()
                .map(|m| m.content.as_str())
                .chain(calls.iter().map(|c| c.as_str())),
        );
        self.meter.observe(estimated, billed);
    }

    /// Tell the human what a row has paid, once per whole window.
    ///
    /// The window is the number the human set for a conversation. A row that
    /// has sent more than that without settling is a row paid for twice over
    /// -- every round re-sends the whole conversation -- and the report
    /// already carries the bill of each round; what it does not say is that
    /// the total has crossed the line a person can act on. The number is
    /// what the endpoint billed across the row's rounds, and most of it is
    /// the conversation re-sent, not new work: the notice says so, because a
    /// total that reads like the row's own appetite reads as a lie to anyone
    /// who checks. Said once per window, and never on a stretch's first
    /// round: a row the human resumed was born billed, and the notice it
    /// earned before is still on the row.
    /// A notice stamped with the clock, since the queue keeps the line and the
    /// runner is the one that knows when. Every notice the loop writes goes
    /// through here, so the report never has to guess.
    fn noticed(
        &mut self,
        id: TaskId,
        round: usize,
        said: impl Into<String>,
    ) -> std::result::Result<Vec<Event>, pearl_core::QueueError> {
        self.queue.notice_at(id, &clock(), round, said)
    }

    fn tell_the_spend(&mut self, id: TaskId, first_round: bool) {
        let window = u64::from(self.settings.window());
        if window == 0 {
            return;
        }
        let Some(node) = self.queue.get(id) else {
            return;
        };
        let paid = u64::from(node.cost.up);
        let rounds = node.cost.rounds;
        // How much of that bill was reading the row had not paid for before.
        // The rest is the conversation re-sent, which is the part a human
        // cannot tell from the total: 600.0k billed says nothing about
        // whether the round learned anything. A record older than the
        // measurement counts its prompt as new, which is what it said at the
        // time (Cost::added); every later one says its own growth.
        let bills = self.queue.bills_since(id, 0);
        let mut new = 0u64;
        for (at, bill) in bills.iter().enumerate() {
            new += match bill.added {
                Some(added) => u64::from(added),
                None if at == 0 => u64::from(bill.cost.up),
                None => 0,
            };
        }
        let new = new.min(paid);
        let windows = (paid / window) as u32;
        let told = self.spend_told.get(&id).copied().unwrap_or(0);
        if windows == 0 || windows <= told {
            return;
        }
        self.spend_told.insert(id, windows);
        if first_round {
            return;
        }
        let _ = self.noticed(
            id,
            rounds as usize,
            format!(
                "spend: {rounds} rounds have billed {} up, {} of it new -- the \
                 rest was this conversation re-sent every round; if the row holds \
                 more than one acceptance, split it into rows",
                pearl_core::tokens(node.cost.up),
                pearl_core::tokens(new as u32),
            ),
        );
    }

    /// Tell the human what the endpoint billed for a fold's rewrite.
    ///
    /// A fold rewrites the head of the conversation, and the endpoint's cache
    /// is a promise about prefixes: nothing after a rewritten head can hit,
    /// so the first request after a fold is billed the whole conversation at
    /// full price. The fold's own notice speaks in the meter's estimate; this
    /// speaks in the provider's own bill -- the number a human needs to judge
    /// whether a wider window, which carries the same history at cache price,
    /// would have been the cheaper shape.
    fn tell_the_rewrite(&mut self, id: TaskId, round: pearl_core::Cost) {
        if !std::mem::take(&mut self.fold_owed) {
            return;
        }
        let full = round.up.saturating_sub(round.cached.min(round.up));
        if full == 0 {
            return;
        }
        let rounds = self.queue.get(id).map(|n| n.cost.rounds).unwrap_or(0);
        let _ = self.noticed(
            id,
            rounds as usize,
            format!(
                "fold: the rewrite was billed {} full price -- a wider window \
                 carries the same history at cache price",
                pearl_core::tokens(full),
            ),
        );
    }

    /// Tell the human when a row's cache let go.
    ///
    /// A conversation that grows round by round rides the endpoint's cache:
    /// only the new tail is billed fresh, and the bills show it -- the share
    /// served from cache sits near the top. A round whose share falls off a
    /// cliff, on a conversation that only grew, means the prefix was
    /// rewritten or the endpoint's cache let it go -- a pause long enough to
    /// outlive the cache, a knob changed mid-row, a cache evicted under
    /// load. The bill already carries the price; what it does not carry is
    /// the fall, which is the part a person can act on. Said once per row,
    /// and never on a round that had no cache to lose: a task's first
    /// request and the first after a fold are billed whole by design.
    fn tell_the_cache(&mut self, id: TaskId, grew: bool, up: u32, cached: u32) {
        // A cliff, not a wobble: a row riding its cache loses a few points
        // to the tail's growth, and a row that never had cache sits at nought
        // without owing anyone an explanation.
        const HELD_AT: u8 = 70;
        const FELL_TO: u8 = 50;
        let pct = if up == 0 {
            100
        } else {
            (u64::from(cached) * 100 / u64::from(up)) as u8
        };
        let was = self.cache_seen.insert(id, pct);
        if !grew || up == 0 {
            return;
        }
        let Some(prev) = was else {
            return;
        };
        if prev <= HELD_AT || pct >= FELL_TO || self.cache_told.contains_key(&id) {
            return;
        }
        self.cache_told.insert(id, ());
        let rounds = self.queue.get(id).map(|n| n.cost.rounds).unwrap_or(0);
        let _ = self.noticed(
            id,
            rounds as usize,
            format!(
                "cache: {pct}% of {} was served from cache -- the rest was full \
                 price; the prefix was rewritten or the endpoint's cache let it go",
                pearl_core::tokens(up),
            ),
        );
    }

    /// Run one task to completion: dispatch, ask the model, execute any tool
    /// calls and ask again, then finish. Returns the task id, or `None` when
    /// the queue has nothing dispatchable.
    pub async fn step(&mut self) -> Result<Option<TaskId>, RunnerError> {
        // A row settles without a round ending it too: the human cancels while
        // the runner is between rounds, and then there is no last word to land
        // on. So whatever was in hand is closed before the next row starts. A
        // row already closed closes to nothing, which is what makes this safe
        // to call on every step.
        if let Some(last) = self.request.as_ref().map(|(id, _, _)| *id) {
            self.close_the_row(last)?;
        }
        let Some(id) = self.queue.next_queued() else {
            return Ok(None);
        };
        // A child back in line is not a task of the human's: it goes on in
        // its own log and its own copy, with the rounds it already did, and
        // not in this conversation. Dispatch would give it this store and
        // these hands, which is a different task wearing its title. A part of
        // a topic has a parent too, and it is an ordinary task.
        if self
            .queue
            .get(id)
            .and_then(|n| n.parent)
            .and_then(|parent| self.queue.get(parent))
            .is_some_and(|parent| parent.form != Form::Topic)
        {
            return self.resume_child(id).await;
        }
        let ran = self.step_task(id).await;
        // Every exit lands here, so a round is written whatever ended the
        // task: an answer, a refusal, a cancel, or the round limit.
        if ran.is_ok() {
            self.log_bills(id)?;
            self.close_the_row(id)?;
        }
        ran
    }

    /// The rounds of a row that has settled, as one line.
    ///
    /// A row that has answered is a question and an answer to whoever reads
    /// the conversation next; the rounds between them were the working, and
    /// they say how the answer was reached. Nothing asks again once it has
    /// been reached, but the window carries them into every request of every
    /// row after it, and the endpoint charges for them again each time. On
    /// this repository's own log a ten-row session spent nine tenths of its
    /// prompt on work that had already been read as a conclusion -- the
    /// largest single cost the loop has, and the one nothing was watching.
    ///
    /// The log keeps every round, so this is a projection and not a rewrite
    /// (ADR 7): the conversation gets shorter, the record does not. A row still
    /// in hand is left whole, and so is one the human has held or one that ran
    /// out of rounds: those are waiting for an answer that is still unwritten,
    /// and their rounds are what that answer will be made of.
    fn close_the_row(&mut self, id: TaskId) -> Result<(), RunnerError> {
        let settled = matches!(
            self.queue.get(id).map(|node| node.state),
            Some(NodeState::Done | NodeState::Failed | NodeState::Cancelled)
        );
        if !settled {
            return Ok(());
        }
        // The request this row was given at its last start. A row can run more
        // than once, and the second start's request is the seam this stretch
        // begins at.
        let Some((asked, request, _)) = self.request.clone() else {
            return Ok(());
        };
        if asked != id {
            return Ok(());
        }
        let shown = self.view_for_task()?;
        let budget = self.budget();
        let Some(closing) = pearl_log::closing(&shown, request, &budget, &self.meter) else {
            return Ok(());
        };
        self.store.append_fold(closing.line, closing.covers)?;
        Ok(())
    }

    /// Write the rounds this task has been billed for and the log has not
    /// seen. The bill is the round's own, and the round is over once its
    /// tools have run: that is why it is written here and not when the model
    /// answers.
    fn log_bills(&mut self, id: TaskId) -> Result<(), RunnerError> {
        for bill in self.queue.bills_since(id, self.billed) {
            let bill =
                serde_json::to_string(&bill).map_err(|e| RunnerError::Record(e.to_string()))?;
            self.store.append(EntryRole::Bill, bill)?;
            self.billed += 1;
        }
        Ok(())
    }

    async fn step_task(&mut self, id: TaskId) -> Result<Option<TaskId>, RunnerError> {
        // The rounds already on the row are the rounds the log has seen: a
        // bill is written when a stretch ends, and a row comes back from the
        // log carrying its bills. Starting from nought here wrote the first
        // stretch again every time the human bought another one, so a row
        // that went on cost twice what it cost.
        self.billed = self.queue.get(id).map(|n| n.bills.len()).unwrap_or(0);
        self.read = None;
        self.read_view = 0;
        self.stubbed.set(0);
        let title = self
            .queue
            .get(id)
            .map(|n| n.title.clone())
            .unwrap_or_default();
        let steering: Vec<String> = self
            .queue
            .get(id)
            .map(|n| n.steering.iter().map(|s| s.text.clone()).collect())
            .unwrap_or_default();

        // This task's work belongs to its topic, if it has one: the entries go
        // into the log stamped with it, and the conversation this task reads
        // is that topic's -- its own, plus the shared line.
        let topic = self.queue.topic_of(id);
        self.task = Some(id);
        self.topic = topic.map(|h| h.to_string());
        self.store.in_topic(self.topic.clone());
        // An entry belongs to the task it was spoken for, so the view can read
        // it in whichever topic that task sits under when the list is read.
        self.store.in_task(Some(id.to_string()));
        // A topic scopes the conversation, not the files: say what other lines
        // of work wrote, or this task reads a file as it no longer is.
        if let (Some(topic), Some(tools)) = (topic, self.tools.as_ref()) {
            let own = self.queue.tasks_under(topic);
            if let Some(said) = tools.elsewhere(&own) {
                self.store.append(EntryRole::User, said)?;
            }
        }
        self.queue.start(id)?;
        // The tree as this stretch found it: what a settled row changed is the
        // difference, and only the runner can measure it.
        let began_with = self.tools.as_ref().and_then(fingerprints);
        for s in steering {
            self.store.append(EntryRole::User, s)?;
        }
        self.queue.drain_steering(id)?;
        let said = self.store.append(EntryRole::User, title.clone())?;
        self.request = Some((id, said, title));
        // A nested task is a decomposition: its parts ran first, and the whole
        // is only worth asking for once it can read what they found.
        for finding in self.findings(id) {
            self.store.append(EntryRole::User, finding)?;
        }

        // The wire conversation lives in memory for the tool rounds; the
        // log keeps the durable text record of everything that happened.
        let mut messages = self.messages()?;
        let specs = self.all_specs();

        let mut rounds = 0;
        // The stretch's bill starts from what the row had paid when it began:
        // a row the human resumed was born billed, and the rounds before the
        // hold are not this stretch's debt.
        let spend_at = self.queue.get(id).map(|n| n.cost.up).unwrap_or(0);
        // How many rounds in a row have asked for exactly one read. A run of
        // them is a task reading instead of working, and the loop says so in
        // the round's own answer rather than letting it stay silent.
        let mut single_calls = 0usize;
        // How many rounds in a row have only looked. Every one of them
        // re-sent the whole conversation to read with; a run of them is a
        // survey, and a survey is the one thing a child's narrower window
        // does cheaper. Whether a round looked is measured against the
        // workspace below, not read off its commands.
        let mut looking = 0usize;
        // Whether this stretch has changed anything yet. Said in every round's
        // own answer while it has not: the model that answers a request with
        // words is the one who can tell what the words are worth, and the
        // number it reads costs nothing but the fingerprint it already takes.
        let mut stirred = false;
        // Whether this stretch has spent its one instruction round at the
        // ceiling. The second crossing is the stop.
        let mut told_ceiling = false;
        // A read the model already made: the arguments, how many tool answers
        // the conversation held when it was answered, the round, and the text.
        // The count is what makes the answer findable again after a fold: the
        // messages are rebuilt and renumbered, the number of tool answers is
        // not.
        let mut reads: std::collections::HashMap<String, (usize, usize, String)> =
            std::collections::HashMap::new();
        // The files this stretch has already looked at, and the round it
        // looked at them: a look that touches a known path is a re-read, and
        // the model that re-reads pays a full window to meet text it already
        // had. The flag says the re-read was named once; naming it again on
        // every round is noise, not signal. A fold empties the map -- after
        // one, the old text is gone and a re-read is a first read.
        let mut seen: std::collections::HashMap<String, (usize, bool)> =
            std::collections::HashMap::new();
        // One correction per task. An endpoint that refuses the retry too is
        // refusing something else, and looping would spend the human's money
        // finding that out.
        let mut taught = false;
        // One recovery per task. An endpoint that refuses the folded request
        // too is refusing something a shorter history will not fix.
        let mut overflowed = false;
        loop {
            rounds += 1;
            // The rounds so far reach the log while the task is still running:
            // a window that dies mid-task loses the round in flight, not the
            // ones the human already read.
            self.log_bills(id)?;
            // Cancel is a promise the runner keeps, not one the screen makes.
            // Checked at the top of every round and again before the tools:
            // a task the human stopped stops calling the model and stops
            // spending, and what it did up to now is recorded as unfinished.
            if self.halted(id) {
                self.store.append(
                    EntryRole::User,
                    "[the human cancelled this task: everything above it is work in progress, not an answer]",
                )?;
                return Ok(Some(id));
            }
            // What the row said its work would cost, against what it has
            // spent: a number it can read every round is what lets a loop
            // converge on its own. The alternative -- a wall that stops the
            // row and asks the human -- spends their attention instead of the
            // model's rounds, and the press it asks for buys another stretch
            // of the same wandering.
            if let Some(plan) = self.queue.plan(id) {
                let paid = self.queue.get(id).map(|n| n.cost.up).unwrap_or(0);
                messages.push(ChatMessage::new(Role::User, progress(plan, rounds, paid)));
            }
            // What the human said while the last round was running lands here,
            // at the boundary between rounds and never mid-token: the round is
            // over, so a correction reaches the model before the next request
            // instead of waiting for the task to be resumed -- which for most
            // tasks never happens. A task the human has corrected is a task
            // with a direction, and a direction that arrives after the answer
            // is not a correction at all.
            //
            // Read before the walls below, because a wall that fires before
            // the human's words are read makes the words unreachable: pressing
            // space would stop the row again, forever, without ever seeing what
            // they said.
            for text in self.read_steering(id)? {
                // A direction is work, so the run of looks it interrupts is
                // over and the count starts again.
                looking = 0;
                messages.push(ChatMessage::new(Role::User, text));
            }
            let budget = self.settings.budget();
            // The bill, not the clock: a round re-sends the conversation, so
            // a row of small rounds can spend a window of tokens inside its
            // round count. The bill read here is the one the last round's
            // answer earned -- the round in flight has not been asked for yet.
            let paid = self
                .queue
                .get(id)
                .map(|n| n.cost.up.saturating_sub(spend_at))
                .unwrap_or(0);
            let ceiling = self.settings.rounds();
            if rounds > ceiling || (budget > 0 && paid >= budget) {
                // A ceiling is a last resort, so it is spent on a question
                // before it is spent on a stop: the round that crosses it is
                // told what the next message has to be, and a round that
                // answers in words is an answer. Only a round that asks for
                // tools there ends the stretch -- holding the row is what
                // hands the decision back, and a decision handed back once is
                // one the human has to make again every stretch.
                if told_ceiling {
                    // The round that found the ceiling is the one the row is
                    // on now, and it has not run: the count the line says is
                    // the rounds that did.
                    self.queue
                        .note(id, out_of_ceiling(rounds.saturating_sub(1), paid, ceiling, budget))?;
                    self.queue.hold(id, "")?;
                    return Ok(Some(id));
                }
                told_ceiling = true;
                messages.push(ChatMessage::new(Role::User, at_the_ceiling(rounds, paid)));
            }
            // The clock starts before the fold and before any retry, because
            // it is the human's wait that the line reports, not the length of
            // the call that finally answered.
            let began = std::time::Instant::now();
            // Fold before every request, not only the first: one task with
            // twelve tool rounds can fill the window by itself, and a fold
            // that only happens at a task's start never helps the task that
            // fills it. The wire conversation is rebuilt from the view
            // because the one in memory holds calls the fold may have taken.
            if self.fold_if_needed(id, rounds).await? {
                messages = self.messages()?;
                // What was read before the fold is, at best, a summary line
                // now: a look at the same path again is the text's first
                // reading as far as the model still knows it.
                seen.clear();
            }
            // The older outputs are a line each. Four fifths of a long
            // request was the same tool output re-read every round, and the
            // fortieth reading of the first `grep` is worth nothing the first
            // reading was not. The log keeps them whole, so the model loses
            // nothing it cannot ask for again.
            let folded = pearl_log::fold_results(
                &mut messages,
                |m| m.tool_call_id.is_some(),
                |m| &mut m.content,
                KEEP_RESULTS,
                RESULT_STEP,
            );
            if folded > self.stubbed.get() {
                // A stretch is born into a conversation that may already hold
                // folds -- a row the human resumed, a queue the window
                // restored. Those are the run's shape, and the notice that
                // announced them is still on the row; saying the count again
                // at "round 1" is the one line a long report did not need.
                // What this row's own rounds do to the conversation is the
                // news.
                self.stubbed.set(folded);
                if rounds > 1 {
                    // The fold prepares the round now starting, which the row
                    // has not billed yet: its number is the charged rounds
                    // plus one. A fresh row counts the same way from one.
                    let said = self
                        .queue
                        .get(id)
                        .map(|n| n.cost.rounds as usize + 1)
                        .unwrap_or(rounds);
                    let _ = self.noticed(
                        id,
                        said,
                        format!(
                            "results: folded {folded} older tool outputs to a line each; \
                             the log keeps them whole"
                        ),
                    );
                }
            }
            // The wait for the model is the longest silence the human sits
            // through, so the task says what it is waiting for. A note is
            // presentation: a cancelled node refuses it and the work goes on.
            let _ = self.queue.note(id, "asking the model");
            let request = CompletionRequest {
                model: self.settings.model(),
                reasoning_effort: pearl_provider::wire::effort_word(
                    self.settings.dialect(),
                    self.settings.effort(),
                ),
                extra: pearl_provider::wire::thinking_fields(
                    self.settings.dialect(),
                    self.settings.effort(),
                    self.settings.window(),
                ),
                messages: messages.clone(),
                stream: false,
                tools: specs.clone(),
            };
            // A provider that refuses ends this task, not the run: the
            // surface still has a queue and the human still has other work.
            let completion = match self.provider.complete(request).await {
                Ok(completion) => completion,
                // A refusal about the thinking field is the endpoint telling
                // us its dialect. Believing it once is cheaper than making
                // the human read a 400 and guess which knob to set; asking
                // again without the field is the whole correction.
                Err(ProviderError::Refused {
                    status,
                    ref message,
                }) if !taught && names_thinking(message) => {
                    taught = true;
                    // What the endpoint rejected decides how much of the
                    // ladder goes with it. A value it would not take costs
                    // that rung; a field it does not know costs every rung,
                    // and filing only the one in force would leave four more
                    // 400s waiting for the human to walk into.
                    let said = match self.settings.effort() {
                        Some(rung) if refusal_width(message) == Width::Rung => {
                            let said = self.settings.refuse(rung);
                            let _ = self.settings.apply("effort auto");
                            said
                        }
                        Some(_) | None => {
                            let said = self.settings.refuse_the_field();
                            let _ = self.settings.apply("effort auto");
                            said
                        }
                    };
                    let _ = self
                        .queue
                        .note(id, format!("refused ({status}): {said}, retrying"));
                    continue;
                }
                // A refusal for length is the endpoint saying the window is
                // full, which is the one thing a fold exists for. Failing the
                // row instead makes the human pay for the whole prompt and get
                // nothing, then press space and pay for it again.
                Err(ProviderError::Refused {
                    status,
                    ref message,
                }) if !overflowed && names_overflow(message) => {
                    overflowed = true;
                    let shown = self.view_for_task()?;
                    // The conversation that went out was too long, and that is
                    // the only reading of the endpoint's window that is not a
                    // guess. Taken before the fold, so the fold is drawn under
                    // it and the rounds after it are folded before they reach
                    // it: a window the human set too large is a refusal the
                    // loop would otherwise pay for once a row, forever.
                    let sent = self.meter.total(shown.iter().flat_map(|e| e.weighed()));
                    let learned = self.ceiling.map_or(sent, |seen| seen.min(sent));
                    let was = self.ceiling;
                    self.ceiling = Some(learned);
                    if self.fold(id, &shown, rounds).await? {
                        messages = self.messages()?;
                        let _ = self.queue.note(
                            id,
                            format!("the window was full ({status}): history folded, asking again"),
                        );
                        if was != self.ceiling {
                            let _ = self.noticed(
                                id,
                                rounds,
                                format!(
                                    "window: the endpoint would not take {} -- folding at {} from here",
                                    Self::thousands_impl(learned),
                                    Self::thousands_impl(self.fold_at()),
                                ),
                            );
                        }
                        continue;
                    }
                    self.queue.fail(id, format!("provider: {message}"))?;
                    return Ok(Some(id));
                }
                Err(e) => {
                    self.queue.fail(id, format!("provider: {e}"))?;
                    return Ok(Some(id));
                }
            };
            let root = self.tools.as_ref().map(|tools| tools.root().to_path_buf());
            let note = work(&completion, root.as_deref());
            self.learn(
                id,
                &messages,
                completion.usage,
                began.elapsed().as_millis() as u64,
                note,
                rounds,
            );

            if self.halted(id) {
                self.store.append(
                    EntryRole::User,
                    "[the human cancelled this task while the model was answering: the answer above was not kept]",
                )?;
                return Ok(Some(id));
            }
            if completion.wants_tools()
                && (self.tools.is_some() || wants_fanout(&completion) || wants_ask(&completion))
            {
                messages.push(ChatMessage::assistant_calls(completion.tool_calls.clone()));
                self.store.append_asked(
                    serde_json::to_string(&completion.tool_calls).unwrap_or_default(),
                    format!("[calling {} tool(s)]", completion.tool_calls.len()),
                )?;
                // A question is the loop's own move too: it needs the queue
                // and the human, not the workspace.
                for call in completion
                    .tool_calls
                    .iter()
                    .filter(|c| c.function.name == ASK)
                {
                    let args: Value =
                        serde_json::from_str(&call.function.arguments).unwrap_or(Value::Null);
                    let question = args
                        .get("question")
                        .and_then(|q| q.as_str())
                        .unwrap_or("")
                        .to_string();
                    let said = self.wait_for_human(id, &question).await;
                    self.store.append_answered(call.id.clone(), said.clone())?;
                    messages.push(ChatMessage::tool_result(call.id.clone(), said));
                }
                // Ordinary tools run through the registry; fan-out is the
                // loop's own move, because it needs the queue and the pool.
                {
                    if let Some(tools) = &mut self.tools {
                        let tools_began = std::time::Instant::now();
                        tools.for_task(id.to_string());
                        // A shell command cannot be walked away from between
                        // calls, so the wait asks the row itself whether the
                        // human still wants it. This is the arming for that
                        // question, and the reason a cancel reaches inside a
                        // command rather than waiting for the round to end.
                        tools.for_row(self.queue.clone(), id);
                        let root = tools.root().to_path_buf();
                        // The calls of this round, in the order the model asked
                        // for them. Only the readings are gathered into a list
                        // that may be answered at once: a write and a command
                        // are a sequence, and answering them in a different
                        // order would be a different workspace.
                        let asked: Vec<(usize, Value)> = completion
                            .tool_calls
                            .iter()
                            .enumerate()
                            .filter(|(_, call)| call.function.name != FANOUT)
                            .filter(|(_, call)| call.function.name != ASK)
                            .map(|(at, call)| {
                                (
                                    at,
                                    serde_json::from_str(&call.function.arguments)
                                        .unwrap_or(Value::Null),
                                )
                            })
                            .collect();
                        for (at, args) in &asked {
                            let call = &completion.tool_calls[*at];
                            let _ = self.queue.note(id, act(&call.function.name, args, Some(&root)));
                        }
                        // Three calls in one message are the round the ground
                        // asks for; one call is a round that re-sends the whole
                        // conversation to do one thing. The count is what the
                        // loop says out loud once it has seen three in a row,
                        // whatever the tool: a read is where it shows first,
                        // but a shell command asked for alone is the same
                        // round-trip in slower clothes.
                        let single_call = asked.len() == 1;
                        single_calls = if single_call { single_calls + 1 } else { 0 };
                        // The words are not the evidence. A round that writes
                        // a scratch script in /tmp names a write and changed
                        // nothing of the row's, and a survey made of those is
                        // still a survey: on the log this was read from, a
                        // row wrote fifteen such scripts and never touched a
                        // file of its own. So the count is measured -- the
                        // workspace's fingerprints before the calls and after
                        // -- and `a_look` only decides what to call the round
                        // when a row has no hands to change anything with.
                        let looked = !asked.is_empty()
                            && asked.iter().all(|(at, _)| {
                                let call = &completion.tool_calls[*at];
                                a_look(&call.function.name, &call.function.arguments)
                            });
                        let before = fingerprints(tools);
                        let readings = asked.len() > 1
                            && asked.iter().all(|(at, _)| {
                                matches!(
                                    completion.tool_calls[*at].function.name.as_str(),
                                    "read" | "search"
                                )
                            });
                        let mut outputs: Vec<pearl_tools::ToolOutput> =
                            Vec::with_capacity(asked.len());
                        if readings {
                            // A read changes nothing, so the round's readings
                            // do not depend on each other: asking them together
                            // is one wait instead of three. Their answers are
                            // kept in the order they were asked for.
                            let futures = asked.iter().map(|(at, args)| {
                                let call = &completion.tool_calls[*at];
                                tools.inspect(&call.function.name, args.clone())
                            });
                            for output in futures::future::join_all(futures).await {
                                outputs.push(
                                    output.unwrap_or_else(|| {
                                        pearl_tools::ToolOutput::err("not a reading tool")
                                    }),
                                );
                            }
                        } else {
                            for (at, args) in &asked {
                                let call = &completion.tool_calls[*at];
                                outputs.push(tools.call(&call.function.name, args.clone()).await);
                            }
                        }
                        let worked = match (before, fingerprints(tools)) {
                            (Some(before), Some(after)) => before != after,
                            // A row without hands has no workspace to measure,
                            // so the command's words are all there is to read.
                            _ => !looked,
                        };
                        looking = if !asked.is_empty() && !worked {
                            looking + 1
                        } else {
                            0
                        };
                        for ((at, _), mut output) in asked.iter().zip(outputs) {
                            let call = &completion.tool_calls[*at];
                            if let Some(notice) = output.notice.clone() {
                                let _ = self.noticed(id, rounds, notice);
                            }
                            // A file read twice, unchanged, is the same text
                            // paid for twice. Said as a line when the first
                            // copy is still in the window: once it has been
                            // folded away, the model would be told to look at
                            // text it can no longer see.
                            if call.function.name == "read" {
                                let held = messages
                                    .iter()
                                    .filter(|m| m.tool_call_id.is_some())
                                    .count();
                                match reads.get(&call.function.arguments) {
                                    Some((at, round, body))
                                        if *body == output.content
                                            && held.saturating_sub(*at) <= KEEP_RESULTS =>
                                    {
                                        output.content = format!(
                                            "[unchanged since round {round}: the file has not \
                                             changed, and the text you read then is above]"
                                        );
                                    }
                                    _ => {
                                        reads.insert(
                                            call.function.arguments.clone(),
                                            (held, rounds, output.content.clone()),
                                        );
                                    }
                                }
                            }
                            // The log keeps the answer as the tool gave it:
                            // the round number is the loop talking, not the
                            // tool, and a replay must not inherit it.
                            self.store.append_answered(call.id.clone(), output.content.clone())?;
                            let mut said = output.content;
                            // A look at a file this stretch already read is
                            // named once: the window was paid to carry the
                            // text once, and paying again to meet the same
                            // words is a re-read the loop can see and the
                            // model cannot. A call that is not a look may
                            // have written -- a file the row itself changed
                            // is a file whose old text is gone, and a look
                            // at it again is fresh.
                            let is_look =
                                a_look(&call.function.name, &call.function.arguments);
                            for path in touched(&call.function.name, &call.function.arguments) {
                                match seen.get(&path).copied() {
                                    Some((at, false)) if is_look => {
                                        seen.insert(path.clone(), (at, true));
                                        said.push_str(&format!(
                                            "\n[the loop: {path} was already read in round {at}]"
                                        ));
                                    }
                                    Some(known) if is_look => {
                                        seen.insert(path, known);
                                    }
                                    _ if is_look => {
                                        seen.insert(path, (rounds, false));
                                    }
                                    _ => {
                                        seen.remove(&path);
                                    }
                                }
                            }
                            if looking >= 4 {
                                // One remark, not two: a run of looks is
                                // made of single calls, and the round count
                                // that names the run names the shape of it.
                                said.push_str(&format!(
                                    "\n[the loop: {looking} rounds in a row have only looked; \
                                     the readings you still need belong in one message, and a \
                                     survey this long belongs to a child (spawn) -- its answer \
                                     comes back a paragraph, not a window]"
                                ));
                            } else if single_calls >= 3 {
                                said.push_str(&format!(
                                    "\n[the loop: {single_calls} rounds in a row have each \
                                     asked for one call; the calls you already know you \
                                     need belong in one message]"
                                ));
                            }
                            said.push_str(&format!(
                                "\n[round {rounds} of {}]",
                                self.settings.rounds()
                            ));
                            // A row that has run rounds and left the tree as
                            // it found it is told so, once per round it stays
                            // that way: the loop cannot read an answer and
                            // tell a finished job from a cheerful one, so the
                            // fact rides the round in which the model is
                            // deciding what to do next.
                            if !stirred && !worked {
                                said.push_str(
                                    "\n[nothing in the tree has changed yet: what the request \
                                     asked for is not on disk]",
                                );
                            }
                            messages.push(ChatMessage::tool_result(call.id.clone(), said));
                        }
                        // The round's line is one round-trip: the model's wait
                        // and the tools it asked for.
                        self.queue
                            .add_time(id, tools_began.elapsed().as_millis() as u64);
                        stirred |= worked;
                    }
                }
                for call in &completion.tool_calls {
                    if call.function.name != FANOUT {
                        continue;
                    }
                    let _ = self.queue.note(id, "fanning out");
                    let text = self.fanout(id, &call.function.arguments).await;
                    self.store.append_answered(call.id.clone(), text.clone())?;
                    messages.push(ChatMessage::tool_result(
                        call.id.clone(),
                        format!("{text}\n[round {rounds} of {}]", self.settings.rounds()),
                    ));
                }
                continue;
            }

            self.keep_thinking(id, &completion)?;
            self.store
                .append(EntryRole::Assistant, completion.content.clone())?;
            // A row's first message is what the work will cost. Under the
            // preset the work starts at once; over it the row waits for one
            // key, with the price written on it, because a question asked
            // before the spend is cheaper than a wall after it. The estimate
            // never ends a row: the answer to a request is the change, and the
            // price of making it is not the change.
            if self.queue.plan(id).is_none() {
                if let Some(plan) = pearl_core::Plan::parse(&completion.content) {
                    let preset = self.settings.plan();
                    self.queue.plan_the_row(id, plan)?;
                    if preset > 0 && plan.tokens > preset {
                        self.queue.note(id, priced(plan))?;
                        self.queue.hold(id, "")?;
                        return Ok(Some(id));
                    }
                }
            }
            if self.queue.plan_owed(id) {
                // The price is said and the round after it is the work: the
                // debt is one round, not a state the row can stay in. A row
                // that says nothing but its price would otherwise price itself
                // forever.
                self.queue.plan_paid(id)?;
                messages.push(ChatMessage::new(Role::Assistant, completion.content.clone()));
                messages.push(ChatMessage::new(
                    Role::User,
                    plan_taken(pearl_core::Plan::parse(&completion.content)),
                ));
                continue;
            }
            // What the tree looks like now, so the row can say whether its
            // work happened: an answer is words, and the tree is the fact.
            let now = self.tools.as_ref().and_then(fingerprints);
            if let (Some(began_with), Some(now)) = (began_with.as_ref(), now) {
                self.queue.changed_to(id, moved(began_with, &now))?;
            }
            self.queue.complete(id, completion.content)?;
            return Ok(Some(id));
        }
    }

    /// Put the task in front of the human and wait for their answer.
    ///
    /// The row says it is waiting and shows the question; the answer comes back
    /// as the human's next message, so the model reads it where a person would
    /// put it. A task taken away, finished or failed while the question stands
    /// ends the wait -- a question nobody can answer is not a reason to hang.
    async fn wait_for_human(&mut self, id: TaskId, question: &str) -> String {
        // The line is written while the row is still running: a note is only
        // kept on a running row, and asking first put the row in the state
        // that refused it -- so the one line that said the loop was waiting on
        // a human was the one line that never landed.
        let _ = self.queue.note(id, "waiting for you");
        if let Err(e) = self.queue.ask(id, question) {
            return format!("ask: {e}");
        }
        self.asking = Some(question.to_string());
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            if self.halted(id) {
                self.asking = None;
                return String::from("ask: the human took the task away before answering");
            }
            match self.queue.get(id).map(|n| n.state) {
                Some(pearl_core::NodeState::Running) => {
                    return String::from(
                        "ask: the human has answered; their answer is the next message",
                    );
                }
                Some(pearl_core::NodeState::Queued)
                | Some(pearl_core::NodeState::Paused)
                | Some(pearl_core::NodeState::AwaitingInput) => {}
                _ => {
                    self.asking = None;
                    return String::from("ask: the task ended before the question was answered");
                }
            }
        }
    }

    /// Move what the human said while the task worked into the conversation.
    ///
    /// The scheduler decides where the boundary is; this only carries out what
    /// it drained. Each drained message is written to the log in the human's
    /// name and handed back for the wire, in that order, so a resumed task
    /// reads it from the record rather than being told it twice. A task whose
    /// state has moved on drains nothing: the words stay on the row for
    /// whoever picks the work up next.
    fn read_steering(&mut self, id: TaskId) -> Result<Vec<String>, RunnerError> {
        let mut read = Vec::new();
        let mut asking = self.asking.take();
        for event in Scheduler::new().at_boundary(&mut self.queue, id) {
            if let Event::SteeringInjected { text, .. } = event {
                // The first thing the human says after a question answers it,
                // and the words alone do not say what: "17" is a number only
                // beside the list it counts. The question goes with the answer
                // into the human's own turn, which is the one thing a fold
                // keeps.
                let text = match asking.take() {
                    Some(asked) => format!("{text}\n\n[answering: {asked}]"),
                    None => text,
                };
                self.store.append(EntryRole::User, text.clone())?;
                read.push(text);
            }
        }
        self.asking = asking;
        Ok(read)
    }

    /// Whether the human has taken this task away from the runner.
    ///
    /// Waiting on an answer is the runner's own work, not the human's: the row
    /// it asked the question on is the row it is holding. Read as a cancel,
    /// the wait ended on its first poll -- a fifth of a second, less time than
    /// it takes to read a question -- and the answer that came later arrived
    /// at a row no loop was standing on. The human answered, the row said it
    /// was running, and the round never moved again.
    fn halted(&self, id: TaskId) -> bool {
        !matches!(
            self.queue.get(id).map(|node| node.state),
            Some(NodeState::Running | NodeState::AwaitingInput)
        )
    }

    /// A side question: ask the model against the log as read-only
    /// context and return the answer. Nothing enters the queue or the log;
    /// the aside lives on the surface, not in the record.
    pub async fn btw(&mut self, question: &str) -> Result<String, RunnerError> {
        let mut messages = self.messages()?;
        messages.push(ChatMessage::new(Role::User, question.to_string()));
        let request = CompletionRequest {
            model: self.settings.model(),
            reasoning_effort: pearl_provider::wire::effort_word(
                self.settings.dialect(),
                self.settings.effort(),
            ),
            extra: pearl_provider::wire::thinking_fields(
                self.settings.dialect(),
                self.settings.effort(),
                self.settings.window(),
            ),
            messages,
            stream: false,
            tools: vec![],
        };
        let began = std::time::Instant::now();
        let completion = self.provider.complete(request).await?;
        // A side question enters no task and no log, but it is still billed.
        let mut cost = pearl_core::Cost::round(
            completion.usage.prompt_tokens,
            completion.usage.completion_tokens,
            began.elapsed().as_millis() as u64,
        );
        cost.cached = completion.usage.cached_tokens;
        self.gauge.charge(cost);
        Ok(completion.content)
    }

    /// Drain the queue, running every dispatchable task in order.
    pub async fn run(&mut self) -> Result<usize, RunnerError> {
        let mut count = 0;
        while self.step().await?.is_some() {
            count += 1;
        }
        Ok(count)
    }

    /// Serve the queue until `stop` trips: run what has been placed, then wait
    /// for more instead of returning. This is the surface's engine -- the
    /// process keeps one queue in front of the human and behind it a runner
    /// that never exits because the queue happened to be empty.
    pub async fn serve(&mut self, mut stop: watch::Receiver<bool>) -> Result<usize, RunnerError> {
        let mut count = 0;
        while !*stop.borrow() {
            if self.queue.next_queued().is_none() {
                tokio::select! {
                    _ = stop.changed() => break,
                    _ = tokio::time::sleep(IDLE_POLL) => {}
                }
                continue;
            }
            if self.step().await?.is_some() {
                count += 1;
            }
        }
        Ok(count)
    }

    /// Fan a running node out into child tasks, each with its own derived
    /// log. The children are the parallel execution; the human keeps one
    /// focus on the parent. The parent finishes only when every child settles.
    pub fn spawn(
        &mut self,
        parent: TaskId,
        titles: &[impl AsRef<str>],
    ) -> Result<Vec<Spawned>, RunnerError> {
        let pool = SubagentPool::new(self.store.dir()).with_own(
            self.tools
                .as_ref()
                .map(|t| t.own().clone())
                .unwrap_or_default(),
        );
        let workspace = self.tools.as_ref().map(|t| t.root().to_path_buf());
        Ok(pool.spawn(&mut self.queue, parent, titles, workspace.as_deref())?)
    }

    /// Run the children of a fan-out at the same time, each in its own
    /// workspace copy, and settle each one as its result arrives. The queue
    /// marks every child running before the fan-in, so the surface shows them
    /// all in flight while they are, and the human's focus never leaves the
    /// parent.
    pub async fn run_children(&mut self, spawned: &[Spawned]) -> Result<usize, RunnerError> {
        // A child has the hands its parent has, because its work lands: the
        // copy keeps two children from colliding, and `land` puts what one of
        // them changed into the trunk as one op (M125).
        let mut titles = Vec::with_capacity(spawned.len());
        for s in spawned {
            titles.push(
                self.queue
                    .get(s.child)
                    .map(|n| n.title.clone())
                    .unwrap_or_default(),
            );
            self.queue.start(s.child)?;
        }

        let provider = &self.provider;
        let settings = &self.settings;
        let queue = &self.queue;
        let gauge = &self.gauge;
        let hands = self.tools.as_ref();
        let runs = spawned.iter().zip(titles).map(|(s, title)| {
            async move {
                let settled = match Store::open(&s.log) {
                    Ok(store) => {
                        let tools = child_tools(
                            hands,
                            settings,
                            queue,
                            &s.workspace,
                            &s.log,
                            s.child,
                        );
                        run_child(
                            provider,
                            settings,
                            title,
                            store,
                            tools,
                            queue.clone(),
                            s.child,
                            gauge.clone(),
                        )
                        .await
                    }
                    Err(e) => Err(e.to_string()),
                };
                (s.child, settled)
            }
        });
        let outcomes = futures::future::join_all(runs).await;

        let mut settled = 0;
        for (child, result) in outcomes {
            let Some(spawn) = spawned.iter().find(|s| s.child == child) else {
                continue;
            };
            self.settle_child(spawn, result)?;
            settled += 1;
        }
        Ok(settled)
    }

    /// Put a child's ending on its row: what it answered and what that lands
    /// in the trunk, that it stopped for want of rounds and may go on, or why
    /// it failed with its copy kept as the only record of the attempt.
    fn settle_child(
        &mut self,
        spawn: &Spawned,
        ended: Result<Ending, String>,
    ) -> Result<(), RunnerError> {
        let child = spawn.child;
        // The human's cancel walks the tree, so a child can be settled by the
        // press before its last round is read back here. There is no row left
        // to report to, and work nobody asked for any more does not land in
        // the trunk -- and its copy goes the way a landed one goes, because a
        // whole workspace per child is not free. What it wrote is still in its
        // own log, which is where the row is read.
        if stopped(&self.queue, child) {
            Self::unmake(&spawn.workspace);
            return Ok(());
        }
        // A landing happens at the end of the child's last round. Naming that
        // round is what places the line in the child's report, where the
        // rounds above it already say what the landing concluded.
        let round = self.queue.get(child).map_or(0, |n| n.bills.len());
        match ended {
            Ok(Ending::Answered(text)) => {
                match self.land(spawn) {
                    Ok(Some(said)) => {
                        let _ = self.noticed(child, round, said);
                    }
                    Ok(None) => {}
                    Err(why) => {
                        let _ = self
                            .noticed(child, round, format!("not landed: {why}"));
                    }
                }
                self.queue.complete(child, text)?;
                // Its work has landed in the trunk, so the copy is a second
                // workspace that belongs to nobody. A copy left behind is not
                // free: it is the whole tree, one per child, for as long as
                // the machine keeps it.
                Self::unmake(&spawn.workspace);
            }
            Ok(Ending::OutOfRounds) => {
                // The copy is the only place its writes are, and the log the
                // only place its rounds are. Both stay, because the key that
                // goes on is a key that goes on from here.
                let rounds = self.settings.rounds();
                self.queue.note(child, a_child_out_of_rounds(rounds))?;
                self.queue.hold(child, "")?;
            }
            Err(why) => {
                // A child that failed has not landed, so what it wrote is
                // still only in its copy -- and that copy is the only record
                // of the attempt. It is named and kept, and the human throws
                // it away when they are done with it.
                let kept = (!spawn.workspace.as_os_str().is_empty())
                    .then(|| spawn.workspace.display().to_string());
                let said = match kept {
                    Some(dir) => format!("{why} (its work is in {dir})"),
                    None => why,
                };
                self.queue.fail(child, said)?;
            }
        }
        Ok(())
    }

    /// Go on with a child the human gave another stretch.
    ///
    /// A child that spent its rounds stopped with its work in hand: a log of
    /// every round and a copy holding what it wrote. Both are still there, and
    /// the key that goes on with a row goes on with this one -- the same log,
    /// the same copy, and the same before-image, so the second stretch reads
    /// the first as work in progress and what it writes lands as its own.
    async fn resume_child(&mut self, id: TaskId) -> Result<Option<TaskId>, RunnerError> {
        let title = self
            .queue
            .get(id)
            .map(|n| n.title.clone())
            .unwrap_or_default();
        let log = child_log(&self.store.dir(), id);
        let base = read_base(&log).unwrap_or_default();
        let workspace = self
            .tools
            .as_ref()
            .map(|tools| child_copy(tools.root(), id))
            .filter(|copy| copy.is_dir())
            .unwrap_or_default();
        self.queue.start(id)?;
        let store = Store::open(&log)?;
        let tools = child_tools(
            self.tools.as_ref(),
            &self.settings,
            &self.queue,
            &workspace,
            &log,
            id,
        );
        let ended = run_child(
            &self.provider,
            &self.settings,
            title,
            store,
            tools,
            self.queue.clone(),
            id,
            self.gauge.clone(),
        )
        .await;
        self.settle_child(
            &Spawned {
                child: id,
                log,
                workspace,
                base,
            },
            ended,
        )?;
        Ok(Some(id))
    }

    /// Throw a child's copy away, and the shelf it stood on if it is the last.
    ///
    /// Only ever called on a path this run made, and only once nothing reads
    /// it: a copy is the whole workspace, and a fan-out of ten leaves ten of
    /// them beside the parent if nobody puts them back.
    fn unmake(workspace: &std::path::Path) {
        if workspace.as_os_str().is_empty() || !workspace.exists() {
            return;
        }
        let _ = std::fs::remove_dir_all(workspace);
        if let Some(shelf) = workspace.parent() {
            // Fails while another child is still in it, which is the answer
            // wanted: the shelf goes when the last copy does.
            let _ = std::fs::remove_dir(shelf);
        }
    }

    /// Put a child's files into the trunk as one op. What differs from the
    /// copy the child was handed is what it changed, and a path the trunk has
    /// moved on from since is refused whole rather than overwritten (ADR 48).
    fn land(&self, spawned: &Spawned) -> Result<Option<String>, String> {
        let Some(tools) = &self.tools else {
            return Ok(None);
        };
        if spawned.workspace.as_os_str().is_empty() {
            return Ok(None);
        }
        let title = self
            .queue
            .get(spawned.child)
            .map(|n| n.title.clone())
            .unwrap_or_default();
        let now = Baseline::images_of_scoped(&spawned.workspace, tools.own(), &tools.scope())
            .map_err(|e| e.to_string())?;
        let mut changed: Vec<(std::path::PathBuf, Option<Vec<u8>>)> = Vec::new();
        for (rel, image) in &now {
            let untouched = spawned
                .base
                .iter()
                .any(|(had, old)| had == rel && old == image);
            if !untouched {
                let bytes =
                    std::fs::read(spawned.workspace.join(rel)).map_err(|e| e.to_string())?;
                changed.push((rel.clone(), Some(bytes)));
            }
        }
        for (rel, _) in &spawned.base {
            if !now.iter().any(|(has, _)| has == rel) {
                changed.push((rel.clone(), None));
            }
        }
        if changed.is_empty() {
            return Ok(None);
        }
        let root = tools.root();
        let mut files = Vec::with_capacity(changed.len());
        for (rel, after) in &changed {
            let path = root.join(rel);
            let before = std::fs::read(&path).ok();
            let expected: Option<&Image> = spawned
                .base
                .iter()
                .find(|(had, _)| had == rel)
                .map(|(_, image)| image);
            let same = match (expected, &before) {
                (Some(old), Some(bytes)) => old.matches(bytes),
                (None, None) => true,
                _ => false,
            };
            if !same {
                return Err(format!(
                    "{} changed in the trunk after that child started, so nothing landed",
                    rel.display()
                ));
            }
            files.push((path, before, after.clone()));
        }
        let landed = files.len();
        for (path, _, after) in &files {
            match after {
                Some(bytes) => {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
                }
                None => {
                    std::fs::remove_file(path).map_err(|e| e.to_string())?;
                }
            }
        }
        if let Some(suite) = self.settings.tests() {
            if let Err(why) = run_suite(root, &suite) {
                for (path, before, _) in &files {
                    match before {
                        Some(bytes) => {
                            let _ = std::fs::write(path, bytes);
                        }
                        None => {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
                return Err(why);
            }
        }
        let ops = tools.ledger();
        let op = ops.next_op();
        ops.record_landing(
            op,
            spawned.child.to_string(),
            format!("land {title}"),
            files,
        );
        Ok(Some(format!("landed {landed} file(s) from {title}")))
    }
}

/// Run one child to completion in its own log and workspace copy, and
/// return its final text. A child that fails returns its reason, which settles
/// the node as failed rather than touching its siblings' trees.
async fn run_child<P: Provider>(
    provider: &P,
    settings: &Settings,
    title: String,
    mut store: Store,
    mut tools: Option<ToolRegistry>,
    queue: Queue,
    id: TaskId,
    gauge: pearl_core::Gauge,
) -> Result<Ending, String> {
    // A child's entries belong to the child, so its own log says whose they
    // are: that is how the report is read back for that row.
    store.in_task(Some(id.to_string()));
    // A child going on is not a child being born. Its log already holds the
    // words it was given and every round it spent, and the round that stopped
    // it is the work this stretch starts from: appending the ground and the
    // title again would ask a fresh question and throw that away -- and the
    // copy would still hold the writes nobody could name.
    let already = store
        .read_view(None, &Default::default())
        .map_err(|e| e.to_string())?;
    if already.is_empty() {
        // A child is a task, and was born without the words a task is born
        // with: neither the rule about putting the reads in one message nor the
        // one about answering and stopping ever reached it, so the tasks that
        // re-read the most were the ones nobody had told.
        if let Some(hands) = &tools {
            store
                .append(
                    EntryRole::System,
                    crate::ground::child_words(hands.root(), hands.policy()),
                )
                .map_err(|e| e.to_string())?;
        }
        store
            .append(EntryRole::User, title)
            .map_err(|e| e.to_string())?;
    } else {
        store
            .append(
                EntryRole::User,
                format!(
                    "[going on: the human gave this task another {} rounds; the rounds \
                     above are work in progress, not an answer]",
                    settings.rounds()
                ),
            )
            .map_err(|e| e.to_string())?;
    }
    let messages = store
        .read_view(None, &Default::default())
        .map_err(|e| e.to_string())?;
    let mut messages = replay(&messages);
    let specs = tools.as_ref().map(|t| t.specs()).unwrap_or_default();
    let mut rounds = 0;
    // What the child's last request was billed for, so its rows say what a
    // round added rather than the whole conversation it re-read.
    let mut read: Option<u32> = None;
    // The line the child's older outputs were folded at, so it is told once
    // per seam and not once per round.
    let mut stubbed = 0;
    loop {
        // A child whose row has been taken away is a child nobody is going to
        // read. The parent's cancel walks the tree, so the row is already
        // settled by the time the next round comes round -- and without this
        // it kept asking the model, and paying for it, until its rounds ran
        // out, which made a cancelled fan-out the most expensive kind there
        // was. The rounds it did are in its own log, which is where the row is
        // read from, so the log also says why they stop.
        if stopped(&queue, id) {
            let _ = store.append(
                EntryRole::User,
                "[the human took this task away: the rounds above are work in progress, not an answer]",
            );
            return Err(TAKEN_AWAY.into());
        }
        rounds += 1;
        if rounds > settings.rounds() {
            // The work so far is in this log and in the copy it wrote to.
            // Stopping is not failing: the row says so and space buys another
            // stretch of the same length, from here.
            return Ok(Ending::OutOfRounds);
        }
        // A child's conversation is its work, and its older outputs are worth
        // as little to it as they are to the parent: the same line as the
        // newest few are the work in hand. Without this a child that reads
        // forty files re-sent all forty on every round, and the fan-out that
        // exists to spend less spent more.
        let folded = pearl_log::fold_results(
            &mut messages,
            |m| m.tool_call_id.is_some(),
            |m| &mut m.content,
            KEEP_RESULTS,
            RESULT_STEP,
        );
        if folded > stubbed {
            // A child going on is born into a conversation that already holds
            // folds, and the notice that announced them is still on the row;
            // the stretch's first round sets the baseline and says nothing.
            stubbed = folded;
            if rounds > 1 {
                let said = queue.get(id).map(|n| n.cost.rounds as usize + 1).unwrap_or(rounds);
                let _ = queue.notice_at(
                    id,
                    &clock(),
                    said,
                    format!(
                        "results: folded {folded} older tool outputs to a line each; \
                         the log keeps them whole"
                    ),
                );
            }
        }
        let _ = queue.note(id, "asking the model");
        let request = CompletionRequest {
            model: settings.model(),
            reasoning_effort: pearl_provider::wire::effort_word(
                settings.dialect(),
                settings.effort(),
            ),
            extra: pearl_provider::wire::thinking_fields(
                settings.dialect(),
                settings.effort(),
                settings.window(),
            ),
            messages: messages.clone(),
            stream: false,
            tools: specs.clone(),
        };
        let began = std::time::Instant::now();
        let completion = provider
            .complete(request)
            .await
            .map_err(|e| e.to_string())?;
        let mut cost = pearl_core::Cost::round(
            completion.usage.prompt_tokens,
            completion.usage.completion_tokens,
            began.elapsed().as_millis() as u64,
        );
        // What the endpoint served from its cache is half of what the round
        // cost. A child's row is read in the same window as its parent's, and
        // a bill that forgets the saving makes the fan-out the expensive part
        // of the night when it was the cheap one.
        cost.cached = completion.usage.cached_tokens;
        let added = read.map(|was| completion.usage.prompt_tokens.saturating_sub(was));
        read = Some(completion.usage.prompt_tokens);
        let root = tools.as_ref().map(|tools| tools.root().to_path_buf());
        let note = work(&completion, root.as_deref());
        let bill = match added {
            Some(added) => pearl_core::Bill::reading(cost, added, note),
            None => pearl_core::Bill::doing(cost, note),
        };
        queue.charge(id, bill.clone());
        // The round's bill, written where the round happened. A child asks
        // for no tools of its own here, so the wait is the whole round.
        if let Ok(text) = serde_json::to_string(&bill) {
            store
                .append(EntryRole::Bill, text)
                .map_err(|e| e.to_string())?;
        }
        gauge.charge(cost);
        gauge.spent_with_cache(
            completion.usage.prompt_tokens,
            completion.usage.cached_tokens,
        );
        if completion.wants_tools() {
            if let Some(hands) = &mut tools {
                messages.push(ChatMessage::assistant_calls(completion.tool_calls.clone()));
                store
                    .append(
                        EntryRole::Assistant,
                        format!("[calling {} tool(s)]", completion.tool_calls.len()),
                    )
                    .map_err(|e| e.to_string())?;
                for call in &completion.tool_calls {
                    let args: Value =
                        serde_json::from_str(&call.function.arguments).unwrap_or(Value::Null);
                    let _ = queue.note(id, act(&call.function.name, &args, Some(hands.root())));
                    let output = hands.call(&call.function.name, args).await;
                    if let Some(notice) = output.notice.clone() {
                        let _ = queue.notice(id, rounds, notice);
                    }
                    store
                        .append_answered(call.id.clone(), output.content.clone())
                        .map_err(|e| e.to_string())?;
                    messages.push(ChatMessage::tool_result(
                        call.id.clone(),
                        format!(
                            "{}\n[round {rounds} of {}]",
                            output.content,
                            settings.rounds()
                        ),
                    ));
                }
                continue;
            }
        }
        store
            .append(EntryRole::Assistant, completion.content.clone())
            .map_err(|e| e.to_string())?;
        return Ok(Ending::Answered(completion.content));
    }
}

/// The hands a child works with: its own copy, its own log kept out of its own
/// reads, and whatever the parent counts as pearl's own state. A child's
/// command is the human's to take away too: cancelling the fan-out settles
/// this child's row, and a command it was in the middle of has to stop with
/// it, not run on for the bound.
fn child_tools(
    parent: Option<&ToolRegistry>,
    settings: &Settings,
    queue: &Queue,
    workspace: &Path,
    log: &Path,
    child: TaskId,
) -> Option<ToolRegistry> {
    if workspace.as_os_str().is_empty() {
        return None;
    }
    let policy = parent.map(|t| t.policy()).unwrap_or(Policy::ReadOnly);
    let mut tools = ToolRegistry::new(workspace, policy).with_limit(settings.timeout());
    tools.for_row(queue.clone(), child);
    tools.own().add(log);
    tools.own().add(log.with_extension("lock"));
    if let Some(parent) = parent {
        for path in parent.own().paths() {
            tools.own().add(path);
        }
    }
    Some(tools)
}

/// Map log entries onto the wire conversation.
/// Name the act in the words the human would use: the tool and the thing it
/// touches. An argument that is not a path or a command is left out rather than
/// guessed at; what it did is kept whole, and the pane, which knows its width,
/// is what shortens the line to fit.
/// What a round was doing, in the words a bill line carries. One call says
/// what it touched; a round of several says its shape, because six `read`
/// lines are not what the reader of a bill is asking for.
fn work(completion: &Completion, root: Option<&Path>) -> String {
    if !completion.wants_tools() {
        return String::from("answer");
    }
    // Every call says what it asked for, not only the name of the tool: a
    // round that read two files and a round that read one are different rounds
    // with the same word, and the report is the only place the difference was
    // ever going to show. Past two calls the tail is counted, because a note
    // that is a paragraph is a note the pane clips in the middle of a path.
    const NAMED: usize = 2;
    let mut said: Vec<String> = completion
        .tool_calls
        .iter()
        .take(NAMED)
        .map(|call| {
            let args: Value = serde_json::from_str(&call.function.arguments).unwrap_or(Value::Null);
            act(&call.function.name, &args, root)
        })
        .collect();
    let rest = completion.tool_calls.len().saturating_sub(said.len());
    if rest > 0 {
        said.push(format!("+{rest}"));
    }
    // The row this note is drawn on is laid out as one line, and the arguments
    // are whatever the model wrote: a heredoc's body, a script, the text of a
    // file being saved. A note carrying breaks was drawn as a row shorter than
    // its neighbours, so the bill at the end stood in a column of its own.
    pearl_core::one_line(&said.join(", "))
}

fn act(tool: &str, args: &Value, root: Option<&Path>) -> String {
    const TELLING: [&str; 5] = ["command", "text", "path", "pattern", "query"];
    for key in TELLING {
        if let Some(value) = args.get(key).and_then(Value::as_str) {
            let named = if key == "command" {
                without_own_cd(value, root)
            } else if key == "path" {
                from_root(value, root)
            } else {
                value.to_string()
            };
            // A read of a range says which range: `read src/x.rs` and
            // `read src/x.rs:1200-1400` are different acts, and the row is the
            // only place the human sees which part was looked at.
            let range = match (
                args.get("offset").and_then(Value::as_u64),
                args.get("limit").and_then(Value::as_u64),
            ) {
                (Some(from), Some(count)) if key == "path" => {
                    format!(":{from}-{}", from + count.saturating_sub(1))
                }
                (Some(from), None) if key == "path" => format!(":{from}-"),
                _ => String::new(),
            };
            return format!("{tool} {}{range}", named);
        }
    }
    // A fan-out names its width: one round that sends four children out is
    // four tasks and four bills, and `subagent` alone reads like one.
    if let Some(titles) = args.get("titles").and_then(Value::as_array) {
        return format!("{tool} +{}", titles.len());
    }
    tool.to_string()
}

/// A command as a model writes it usually opens with the workspace's own
/// `cd ... && `, which is the same forty characters in every round and says
/// what the status line already says. It is dropped when it names the
/// workspace and shortened to its last name when it names somewhere else, so
/// the room goes to the command that the line is about.
fn without_own_cd(command: &str, root: Option<&Path>) -> String {
    let Some(rest) = command.strip_prefix("cd ") else {
        return command.to_string();
    };
    let Some((dir, tail)) = rest.split_once(" && ") else {
        return command.to_string();
    };
    let dir = dir.trim().trim_matches(['"', '\'']);
    let here = match root {
        // The model writes the directory it was told about, which is not always
        // the path this process was handed (`/var` and `/private/var` are the
        // same place on a Mac), so both are resolved before they are compared.
        Some(root) => {
            let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
            root == Path::new(dir)
                || std::fs::canonicalize(dir)
                    .map(|was| was == root)
                    .unwrap_or(false)
        }
        None => false,
    };
    if here {
        return tail.to_string();
    }
    format!("cd {} && {tail}", last_name(dir))
}

/// A path as the row shows it: from the workspace root when it points inside.
///
/// The model learns the tree's real name from `pwd` and from every compiler
/// error it reads, so the name it writes is often eighty characters of
/// directory the human already knows and the pane already counts -- the row
/// elides it in the middle of the name the reader wanted. Every other line
/// that speaks of a file, the log and the baseline and the `cd` rule above,
/// names it from the root. This makes the row the last of them.
fn from_root(path: &str, root: Option<&Path>) -> String {
    let Some(root) = root else {
        return path.to_string();
    };
    let name = Path::new(path);
    if !name.has_root() {
        return path.to_string();
    }
    // The model writes the directory it was told about, which is not always the
    // path this process was handed, so both ends are resolved before they are
    // compared -- and the name is cut as written first, so a symlinked root
    // still names the file the model named.
    let roots = [
        root.to_path_buf(),
        std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
    ];
    let names = [
        name.to_path_buf(),
        std::fs::canonicalize(name).unwrap_or_else(|_| name.to_path_buf()),
    ];
    for under in &roots {
        for it in &names {
            if let Ok(inside) = it.strip_prefix(under) {
                if !inside.as_os_str().is_empty() {
                    return inside.display().to_string();
                }
            }
        }
    }
    path.to_string()
}

/// The last name of a path, for a note that has no room for the whole of it.
fn last_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

/// The log as the request it came from. A message that asked for tools comes
/// back as a message that asked for tools, and a tool message comes back
/// answering the call it named -- a tool result with no id is not a message the
/// model can answer, and an endpoint says so out loud rather than guessing.
/// A log written before calls were recorded has neither: its announcement is
/// plain text and its tool messages name nothing, so those messages are
/// dropped. Replaying them would be sending an unanswered question and calling
/// it a conversation.
pub fn replay(entries: &[Entry]) -> Vec<ChatMessage> {
    entries
        .iter()
        // Thinking is the human's record, not a message the model had: an
        // endpoint that returns it rejects it as input on the next request.
        .filter(|e| e.role != EntryRole::Reasoning)
        // The queue is the surface's state, not a message: it is replayed into
        // the human's list, never into the model's conversation.
        .filter(|e| e.role != EntryRole::Queue)
        .filter_map(|e| match (e.role, e.call.as_deref()) {
            (EntryRole::Tool, Some(call)) => {
                Some(ChatMessage::tool_result(call, e.content.clone()))
            }
            // A tool message that names no call, or a call that names nothing
            // to send, is not a message.
            (EntryRole::Tool, None) => None,
            (_, _) => match e
                .calls
                .as_deref()
                .map(serde_json::from_str::<Vec<ToolCall>>)
            {
                Some(Ok(calls)) if !calls.is_empty() => Some(ChatMessage::assistant_calls(calls)),
                _ => Some(ChatMessage::new(provider_role(e.role), e.content.clone())),
            },
        })
        .collect()
}

fn provider_role(role: EntryRole) -> Role {
    match role {
        EntryRole::System => Role::System,
        EntryRole::User => Role::User,
        EntryRole::Assistant => Role::Assistant,
        EntryRole::Reasoning => Role::Assistant,
        EntryRole::Tool => Role::Tool,
        // A launch mark is where the view begins, so it is never on the wire.
        EntryRole::Launch => Role::System,
        // A summary is context the model reads, not a message it had -- and it
        // is put on the human's side of the wire, because a fold that takes
        // the task's opening message must still leave the conversation starting
        // with a user, which every endpoint requires.
        EntryRole::Fold => Role::User,
        // Filtered out before this is asked; a queue snapshot is the human's
        // list and has no place on the wire.
        EntryRole::Queue | EntryRole::Bill | EntryRole::Usage => Role::System,
    }
}

/// Whether a refusal is about the thinking field rather than about the
/// request as a whole. The words are the houses' own names for it; a refusal
/// that mentions none of them is not evidence about the dialect.
/// Whether a refusal is the endpoint saying the prompt does not fit. Each
/// dialect says it differently, and none of them says it with a status code
/// of its own: a 400 for length is a 400 for anything else.
fn names_overflow(message: &str) -> bool {
    const SAID: [&str; 6] = [
        "context length",
        "context_length_exceeded",
        "context window",
        "prompt is too long",
        "too many tokens",
        "exceeds the maximum number of tokens",
    ];
    SAID.iter().any(|s| message.contains(s))
}

fn names_thinking(message: &str) -> bool {
    const FIELDS: [&str; 5] = [
        "reasoning_effort",
        "enable_thinking",
        "thinking_budget",
        "budget_tokens",
        "thinking",
    ];
    FIELDS.iter().any(|f| message.contains(f))
}

/// Run the suite the human named, in the trunk, and say what it said when it
/// refuses. The suite is the only check a landing gets without a reader
/// (ADR 48), so its own last words are what the child's report carries.
fn run_suite(root: &std::path::Path, command: &str) -> Result<(), String> {
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(root)
        .output()
        .map_err(|e| format!("the suite `{command}` could not start: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let words: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .chain(String::from_utf8_lossy(&out.stderr).lines())
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
        .collect();
    let said = if words.is_empty() {
        format!("exit {:?}", out.status.code())
    } else {
        words[words.len().saturating_sub(3)..].join(" | ")
    };
    Err(format!("the suite `{command}` refused it: {said}"))
}
