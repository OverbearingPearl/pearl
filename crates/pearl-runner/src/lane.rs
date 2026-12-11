//! lane --- one writer of the trunk, shared by every runner in a launch.
//!
//! A work line may read while another writes; it may not write at the same
//! time. The decision is made where the write is about to happen, inside the
//! tool call, rather than before the row starts: a row's intent is not known
//! at dispatch, and a pause there would throw the round away and pay for it
//! again. The lane is a handle like the queue and the ledger, so a runner can
//! fork without losing the one promise that has to be shared.

use pearl_core::{NodeId, NodeState, Queue};
use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The lines a launch has in flight. A runner claims one row at a time, and
/// holds its line until that row settles; another runner can then take a row
/// from a different line without either of them hearing about the other's
/// conversation.
#[derive(Debug, Clone, Default)]
pub struct LineClaims {
    busy: Arc<Mutex<HashSet<Option<NodeId>>>>,
}

impl LineClaims {
    /// Take the first runnable row whose line nobody holds. Selection and the
    /// claim are one act under one lock, so two runners cannot be handed the
    /// same line.
    pub fn take(&self, queue: &Queue) -> Option<NodeId> {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let id = queue.next_queued_except(&busy.iter().copied().collect::<Vec<_>>())?;
        busy.insert(queue.line_of(id));
        Some(id)
    }

    /// Whether some line has work nobody holds. A serving runner uses this to
    /// sleep instead of spinning when the queue is empty or every line is in
    /// flight; it does not claim anything.
    pub fn has_free(&self, queue: &Queue) -> bool {
        let busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        queue
            .next_queued_except(&busy.iter().copied().collect::<Vec<_>>())
            .is_some()
    }

    /// Hand the line back when the row settles or fails.
    pub fn put(&self, line: Option<NodeId>) {
        self.busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&line);
    }
}

/// Why a wait on the lane ended without it. Both are facts the row can read:
/// one says a key ended the wait, the other says how long it waited before
/// giving up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneWait {
    /// The row is no longer running: the human stopped or held it.
    Cancelled,
    /// The writer kept the lane past the bound this row could wait.
    TimedOut(Duration),
}

impl fmt::Display for LaneWait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "the row is no longer running"),
            Self::TimedOut(at) => write!(f, "waited {at:?} for the write lane"),
        }
    }
}

/// The one write lane of a launch. What it holds is the row that has the
/// lane, named so the row waiting can say who it is waiting for.
#[derive(Debug, Clone, Default)]
pub struct WriteLane {
    held: Arc<Mutex<Option<String>>>,
}

/// The lane while a tool call holds it. Dropping the guard hands the lane on;
/// a call that fails before it writes cannot keep the trunk locked.
#[derive(Debug)]
#[must_use = "dropping the guard releases the write lane"]
pub struct WriteGuard {
    lane: WriteLane,
}

impl WriteLane {
    pub fn new() -> Self {
        Self::default()
    }

    /// Who is writing now, if anyone. A row waiting names this in the report;
    /// without a name it would look like a hung runner.
    pub fn holder(&self) -> Option<String> {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Wait for the lane, saying in the row's report that the wait is on, and
    /// leaving as soon as the human takes the row away or the bound runs out.
    /// The row stays `Running` throughout: the round is in its tool call, and
    /// nothing is re-sent when the lane arrives.
    pub async fn acquire(
        &self,
        queue: &Queue,
        id: NodeId,
        who: impl Into<String>,
        bound: Duration,
    ) -> Result<WriteGuard, LaneWait> {
        let who = who.into();
        let began = Instant::now();
        let mut said = false;
        loop {
            {
                let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
                if held.is_none() {
                    *held = Some(who);
                    return Ok(WriteGuard { lane: self.clone() });
                }
                if !said {
                    let by = held.as_deref().unwrap_or("another line");
                    let _ = queue.note(id, format!("waiting for the write lane: {by} is writing"));
                    said = true;
                }
            }
            if !wanted(queue, id) {
                return Err(LaneWait::Cancelled);
            }
            if began.elapsed() >= bound {
                return Err(LaneWait::TimedOut(bound));
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn release(&self) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        self.lane.release();
    }
}

/// A row that is no longer running has been taken away by the human. A wait
/// that kept going would hold the lane for work nobody asked for any more.
fn wanted(queue: &Queue, id: NodeId) -> bool {
    queue.with_task(id, |node| {
        matches!(node.map(|n| n.state), Some(NodeState::Running))
    })
}
