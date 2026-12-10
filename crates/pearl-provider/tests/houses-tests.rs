//! Stories for choosing where a request goes, and who pays for it.
//!
//! The endpoint is part of the model choice, so it has to be read per request:
//! a client built at launch would send the new model's name to the old model's
//! server. A local endpoint that wants no key is a normal answer, not a reason
//! to refuse to run.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

use pearl_provider::types::{ChatMessage, CompletionRequest, Role};
use pearl_provider::{Houses, Provider};
use rstest::rstest;

fn request() -> CompletionRequest {
    CompletionRequest {
        model: String::from("m"),
        messages: vec![ChatMessage::new(Role::User, "hi")],
        stream: false,
        tools: vec![],
        reasoning_effort: None,
        extra: None,
    }
}

/// One request answered with a fixed body; returns what the client sent.
fn serve_once(body: &'static str) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let n = sock.read(&mut buf).unwrap();
        let seen = String::from_utf8_lossy(&buf[..n]).to_string();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        sock.write_all(reply.as_bytes()).unwrap();
        seen
    });
    (url, handle)
}

#[rstest]
fn given_a_candidate_that_names_no_endpoint_when_it_is_chosen_then_the_launch_endpoint_stands() {
    let h = Houses::new("https://api.deepseek.com/v1", String::new);
    assert_eq!(h.endpoint(), "https://api.deepseek.com/v1");
}

#[rstest]
fn given_a_chosen_endpoint_when_the_choice_changes_then_the_next_request_goes_elsewhere() {
    let chosen = std::sync::Arc::new(std::sync::Mutex::new(String::from("http://a:1/v1")));
    let read = chosen.clone();
    let h = Houses::new("https://api.deepseek.com/v1", move || {
        read.lock().unwrap().clone()
    });
    assert_eq!(h.endpoint(), "http://a:1/v1");
    *chosen.lock().unwrap() = String::from("http://b:2/v1");
    assert_eq!(
        h.endpoint(),
        "http://b:2/v1",
        "the endpoint was decided once and never read again"
    );
}

#[rstest]
fn given_an_endpoint_with_no_key_anywhere_when_it_is_asked_then_nothing_is_borrowed() {
    let h = Houses::new("http://127.0.0.1:11434/v1", String::new).with_authinfo(None);
    assert!(
        h.credential().is_none(),
        "a keyless endpoint was handed somebody else's key"
    );
}

#[tokio::test]
async fn given_a_keyless_local_endpoint_when_a_request_is_sent_then_it_arrives_with_no_authorization()
 {
    let (url, handle) = serve_once(r#"{"model":"m","choices":[{"message":{"content":"ok"}}]}"#);
    let h = Houses::new(url, String::new).with_authinfo(None);
    let done = h.complete(request()).await.unwrap();
    assert_eq!(done.content, "ok");
    let seen = handle.join().unwrap();
    assert!(
        !seen.to_lowercase().contains("authorization"),
        "a keyless endpoint was sent a header: {seen}"
    );
}

#[tokio::test]
async fn given_a_launch_address_copied_with_a_trailing_line_break_when_the_answer_is_asked_for_then_the_request_reaches_the_host()
 {
    let (url, handle) = serve_once(r#"{"model":"m","choices":[{"message":{"content":"ok"}}]}"#);
    let h = Houses::new(format!("{url}\n"), String::new).with_authinfo(None);
    let done = h.complete(request()).await.unwrap();
    assert_eq!(
        done.content, "ok",
        "the pasted line break broke the address"
    );
    let _ = handle.join().unwrap();
}

#[tokio::test]
async fn given_two_endpoints_when_the_choice_moves_then_the_request_follows_it() {
    let (url, handle) = serve_once(r#"{"model":"m","choices":[{"message":{"content":"second"}}]}"#);
    let h = Houses::new("http://127.0.0.1:1/v1", move || url.clone()).with_authinfo(None);
    let done = h.complete(request()).await.unwrap();
    assert_eq!(
        done.content, "second",
        "the request went to the launch endpoint instead"
    );
    let _ = handle.join().unwrap();
}

/// The environment is a key set for this run, so it wins over a file that
/// serves every tool on the machine -- and it is read under the house's own
/// name, so the surface and the request cannot spell the lookup differently.
static ENV_LOCK: Mutex<()> = Mutex::new(());

#[rstest]
fn given_a_key_in_the_environment_and_one_in_the_file_when_the_credential_is_asked_for_then_the_environment_serves_it()
 {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("authinfo");
    std::fs::write(
        &path,
        "machine api.deepseek.com login me password sk-from-the-file\n",
    )
    .unwrap();
    let _held = ENV_LOCK.lock().unwrap();
    let old = std::env::var("DEEPSEEK_API_KEY").ok();
    // Edition 2024 marks env mutation unsafe; the lock is what makes it sound.
    unsafe { std::env::set_var("DEEPSEEK_API_KEY", "sk-from-the-shell") };
    let h = Houses::new("https://api.deepseek.com", String::new).with_authinfo(Some(path));
    let got = h
        .credential()
        .expect("the key in the environment was not found");
    assert_eq!(
        got.key, "sk-from-the-shell",
        "the file's key shadowed the one set for this run"
    );
    assert_eq!(
        got.provider, "deepseek",
        "the house the key belongs to was not named"
    );
    match old {
        Some(v) => unsafe { std::env::set_var("DEEPSEEK_API_KEY", v) },
        None => unsafe { std::env::remove_var("DEEPSEEK_API_KEY") },
    }
}
