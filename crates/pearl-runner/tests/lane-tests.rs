//! Stories for the write lane: one row writes the trunk at a time, and a row
//! that wants to write waits in place where the human can see the wait.

use pearl_core::{NodeId, Queue};
use pearl_runner::WriteLane;
use rstest::rstest;
use std::time::Duration;

fn running(q: &Queue, title: &str) -> NodeId {
    let (id, _) = q.append(title);
    q.start(id).unwrap();
    id
}

#[rstest]
#[tokio::test]
async fn given_another_row_is_writing_when_this_row_asks_for_the_write_lane_then_it_waits_and_reports_why()
 {
    let q = Queue::new();
    let a = running(&q, "writer");
    let b = running(&q, "waiter");
    let lane = WriteLane::new();
    let held = lane
        .acquire(&q, a, "writer", Duration::from_secs(5))
        .await
        .unwrap();
    let waiting = lane.clone();
    let q2 = q.clone();
    let mut asked = tokio::spawn(async move {
        waiting
            .acquire(&q2, b, "waiter", Duration::from_secs(5))
            .await
            .map(|_| ())
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(
        q.get(b)
            .unwrap()
            .activity
            .as_deref()
            .is_some_and(|s| s.contains("waiting for the write lane"))
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut asked)
            .await
            .is_err()
    );
    drop(held);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), asked)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[rstest]
#[tokio::test]
async fn given_a_row_waiting_for_the_write_lane_when_the_human_stops_it_then_the_wait_ends_without_the_lane()
 {
    let q = Queue::new();
    let a = running(&q, "writer");
    let b = running(&q, "waiter");
    let lane = WriteLane::new();
    let held = lane
        .acquire(&q, a, "writer", Duration::from_secs(5))
        .await
        .unwrap();
    let waiting = lane.clone();
    let q2 = q.clone();
    let asked = tokio::spawn(async move {
        waiting
            .acquire(&q2, b, "waiter", Duration::from_secs(5))
            .await
            .map(|_| ())
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    q.hold(b, "paused by hand").unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(1), asked)
        .await
        .unwrap()
        .unwrap();
    assert!(ended.is_err(), "a row taken away still held the wait open");
    drop(held);
    let c = running(&q, "another waiter");
    assert!(
        lane.acquire(&q, c, "another waiter", Duration::from_millis(100))
            .await
            .is_ok(),
        "a cancelled wait left the lane held"
    );
}

#[rstest]
#[tokio::test]
async fn given_a_writer_that_never_lets_go_when_the_wait_runs_past_its_bound_then_the_row_is_told_it_waited_for_the_lane()
 {
    let q = Queue::new();
    let a = running(&q, "writer");
    let b = running(&q, "waiter");
    let lane = WriteLane::new();
    let _held = lane
        .acquire(&q, a, "writer", Duration::from_secs(5))
        .await
        .unwrap();
    let ended = lane
        .acquire(&q, b, "waiter", Duration::from_millis(40))
        .await;
    assert!(
        ended.is_err(),
        "a stuck writer was allowed to hold every row"
    );
    assert_eq!(
        ended.unwrap_err().to_string(),
        "waited 40ms for the write lane"
    );
}
