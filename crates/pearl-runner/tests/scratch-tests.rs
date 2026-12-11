//! Stories for a line's private scratch: a line that does not hold the write
//! lane can still run a command, and it cannot write the shared tree by
//! mistake.

use pearl_gwt::gwt;
use pearl_runner::{Policy, ToolRegistry};
use rstest::rstest;
use serde_json::json;
use tempfile::TempDir;

#[rstest]
#[tokio::test]
async fn given_a_scratch_only_policy_when_a_row_writes_a_workspace_file_then_the_report_names_the_boundary()
 {
    let dir = TempDir::new().unwrap();
    let scratch = dir.path().join("line-scratch");
    let mut tools = ToolRegistry::new(dir.path(), Policy::ScratchOnly).with_scratch(scratch);
    let out = tools
        .call("write", json!({"path":"a.txt","content":"hello"}))
        .await;
    assert!(out.is_error, "a scratch-only line wrote the trunk");
    assert!(
        out.content.contains("scratch"),
        "the refusal did not say where this line may write: {}",
        out.content
    );
    assert!(!dir.path().join("a.txt").exists());
}

gwt! {
    given "two forks of one tool registry"
    when "each line is given its scratch"
    then "the two scratch roots are different" {
        let dir = TempDir::new().unwrap();
        let tools = ToolRegistry::new(dir.path(), Policy::ScratchOnly);
        let a = tools.fork().with_scratch(dir.path().join("a"));
        let b = tools.fork().with_scratch(dir.path().join("b"));
        assert_ne!(a.scratch(), b.scratch());
    }
}
