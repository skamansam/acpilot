//! `GET /v1/logs`: the daemon's newest log lines, for Inspect logs.

use acpilotd::{AppState, router_with};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn call(state: &AppState, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = router_with(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("router is infallible");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn the_log_route_answers_the_newest_lines_and_says_when_it_truncated() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("acpilotd.jsonl");
    std::fs::write(&path, "one\ntwo\nthree\n").expect("write log");
    let state = AppState::new().with_log_file(&path);

    let (status, answer) = call(&state, "/v1/logs?lines=2").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["path"], path.display().to_string());
    assert_eq!(answer["lines"], serde_json::json!(["two", "three"]));
    assert_eq!(answer["truncated"], true);
}

#[tokio::test]
async fn a_daemon_with_no_log_file_answers_an_empty_tail_with_the_path() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("absent.jsonl");
    let state = AppState::new().with_log_file(&path);

    let (status, answer) = call(&state, "/v1/logs").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["lines"], serde_json::json!([]));
    assert_eq!(answer["truncated"], false);
    assert!(
        answer["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("absent.jsonl"))
    );
}
