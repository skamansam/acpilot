//! The edit outbox: a save the daemon holds when the file cannot be written now.
//!
//! These run through the router, as `http.rs` does, because the contract is what a
//! client reads: queue, see, flush, conflict, restart. The queue holds text a person
//! typed, so every test here is about which of those keeps it.

use std::path::Path;

use acpilotd::{AppState, router_with};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = router_with(state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(body)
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

/// A daemon over `workspace`, holding its queue in `outbox`.
fn state(workspace: &Path, outbox: &Path) -> AppState {
    acpilotd::state_for(None, workspace)
        .expect("state")
        .with_outbox(outbox.to_path_buf())
}

/// The `etag` a client would have opened the buffer from.
async fn etag_of(state: &AppState, path: &str) -> String {
    let (status, file) = call(state, "GET", &format!("/v1/files?path={path}"), None).await;
    assert_eq!(status, StatusCode::OK, "{file}");
    file["etag"].as_str().expect("an etag").to_owned()
}

#[tokio::test]
async fn a_queued_edit_flushes_when_the_file_never_moved() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(workspace.path().join("notes.md"), "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    let (status, entry) = call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({ "path": "notes.md", "text": "two\n", "base_etag": base })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{entry}");
    assert_eq!(entry["state"], "queued");
    assert_eq!(entry["revision"], 1);

    // The mirror the design asks for: a second window reads the daemon's queue.
    let (status, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["entries"][0]["path"], "notes.md");
    assert_eq!(list["entries"][0]["text"], "two\n");

    let (status, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flush}");
    assert_eq!(flush["written"].as_array().expect("written").len(), 1);
    assert_eq!(flush["conflicts"].as_array().expect("conflicts").len(), 0);
    assert_eq!(flush["remaining"].as_array().expect("remaining").len(), 0);
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("notes.md")).expect("read"),
        "two\n",
        "the flush wrote the buffer"
    );
}

#[tokio::test]
async fn an_external_edit_becomes_a_conflict_and_the_disk_wins() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    let file = workspace.path().join("notes.md");
    std::fs::write(&file, "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({ "path": "notes.md", "text": "mine\n", "base_etag": base })),
    )
    .await;
    // Somebody else saved while the buffer waited.
    std::fs::write(&file, "theirs\n").expect("external");

    let (status, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flush}");
    let conflicts = flush["conflicts"].as_array().expect("conflicts");
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["text"], "theirs\n", "the diff's disk side");
    assert_eq!(conflicts[0]["queued"], "mine\n", "and the buffer's side");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "theirs\n",
        "a conflict never overwrites the disk"
    );

    // The entry stays a conflict, and a second flush does not touch it.
    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    assert_eq!(list["entries"][0]["state"], "conflict");
    let (_, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(flush["written"].as_array().expect("written").len(), 0);
    assert_eq!(flush["conflicts"].as_array().expect("conflicts").len(), 0);

    // Discarding it is the only thing that throws the text away.
    let (status, _) = call(&state, "DELETE", "/v1/files/outbox?path=notes.md", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    assert_eq!(list["entries"].as_array().expect("entries").len(), 0);
}

#[tokio::test]
async fn a_second_save_of_one_buffer_replaces_the_first() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(workspace.path().join("notes.md"), "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    for text in ["two\n", "three\n"] {
        let (status, _) = call(
            &state,
            "POST",
            "/v1/files/outbox",
            Some(serde_json::json!({
                "path": "notes.md",
                "text": text,
                "base_etag": base,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1, "one buffer is one entry");
    assert_eq!(entries[0]["text"], "three\n", "the newest text wins");
    assert_eq!(entries[0]["revision"], 2);
    assert_eq!(entries[0]["edits"], 2);
}

#[tokio::test]
async fn a_daemon_that_restarts_reports_the_queue_as_unsent() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    {
        let first = state(workspace.path(), queue.path());
        let (status, entry) = call(
            &first,
            "POST",
            "/v1/files/outbox",
            // No base: the buffer is a file that does not exist yet.
            Some(serde_json::json!({ "path": "draft.md", "text": "typed\n" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{entry}");
    }

    let second = state(workspace.path(), queue.path());
    let (status, list) = call(&second, "GET", "/v1/files/outbox", None).await;
    assert_eq!(status, StatusCode::OK);
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1, "the queue survived the restart");
    assert_eq!(
        entries[0]["state"], "unsent",
        "a queue nobody flushed is unsent, not silent"
    );
    assert_eq!(entries[0]["text"], "typed\n");

    // And it is still a write somebody can make, not a replay on startup.
    assert!(!workspace.path().join("draft.md").exists());
    let (_, flush) = call(
        &second,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(flush["written"].as_array().expect("written").len(), 1);
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("draft.md")).expect("read"),
        "typed\n"
    );
}

#[tokio::test]
async fn the_queue_refuses_an_edit_it_cannot_hold() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    let state = state(workspace.path(), queue.path());

    for index in 0..acpilotd::files::MAX_QUEUED_FILES {
        let (status, answer) = call(
            &state,
            "POST",
            "/v1/files/outbox",
            Some(serde_json::json!({
                "path": format!("buffer-{index}.md"),
                "text": "x",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{answer}");
    }
    let (status, answer) = call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({ "path": "one-too-many.md", "text": "x" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a full outbox refuses rather than evicting somebody's buffer: {answer}"
    );
}

#[tokio::test]
async fn a_path_that_leaves_the_workspace_is_refused_before_it_is_queued() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    let state = state(workspace.path(), queue.path());

    let (status, answer) = call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({ "path": "../outside.md", "text": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    assert_eq!(list["entries"].as_array().expect("entries").len(), 0);
}

/// A queue outlives the workspace that filled it. The profile data directory does
/// not move when the profile opens on another directory. An entry has to remember
/// its own root, or a flush writes it into the wrong tree.
#[tokio::test]
async fn a_buffer_queued_in_another_workspace_is_not_written() {
    let first = tempfile::tempdir().expect("first workspace");
    let second = tempfile::tempdir().expect("second workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(first.path().join("notes.md"), "one\n").expect("seed");
    std::fs::write(second.path().join("notes.md"), "theirs\n").expect("seed");

    let mine = state(first.path(), queue.path());
    let base = etag_of(&mine, "notes.md").await;
    let (status, entry) = call(
        &mine,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({ "path": "notes.md", "text": "mine\n", "base_etag": base })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{entry}");

    // The same daemon, opened on another workspace, reads the same queue.
    let other = state(second.path(), queue.path());
    let (status, flush) = call(
        &other,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flush}");
    assert_eq!(
        flush["written"].as_array().expect("written").len(),
        0,
        "the buffer belongs to the workspace it was typed in"
    );
    assert_eq!(
        std::fs::read_to_string(second.path().join("notes.md")).expect("read"),
        "theirs\n",
        "and the other workspace's file is untouched"
    );
    let (_, list) = call(&other, "GET", "/v1/files/outbox", None).await;
    assert_eq!(
        list["entries"].as_array().expect("entries").len(),
        1,
        "it stays queued for the workspace it was typed in"
    );

    // The workspace that queued it still flushes it.
    let (_, flush) = call(
        &mine,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(flush["written"].as_array().expect("written").len(), 1);
    assert_eq!(
        std::fs::read_to_string(first.path().join("notes.md")).expect("read"),
        "mine\n"
    );
}

/// One file the daemon cannot read is one entry's problem. A flush that stopped at
/// it would hold every later buffer hostage, and the answer would say nothing
/// about the writes that did land.
#[tokio::test]
async fn a_file_that_became_a_directory_does_not_stop_the_rest() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(workspace.path().join("draft.md"), "held\n").expect("seed");
    std::fs::write(workspace.path().join("notes.md"), "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let draft_base = etag_of(&state, "draft.md").await;
    let notes_base = etag_of(&state, "notes.md").await;
    for (path, text, base) in [
        ("draft.md", "held\n", draft_base),
        ("notes.md", "two\n", notes_base),
    ] {
        let (status, entry) = call(
            &state,
            "POST",
            "/v1/files/outbox",
            Some(serde_json::json!({ "path": path, "text": text, "base_etag": base })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{entry}");
    }
    // The first buffer's file is now a directory.
    std::fs::remove_file(workspace.path().join("draft.md")).expect("clear the file");
    std::fs::create_dir(workspace.path().join("draft.md")).expect("replace with a directory");

    let (status, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flush}");
    assert_eq!(
        flush["written"][0]["path"], "notes.md",
        "the buffer after the unreadable one still flushes: {flush}"
    );
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("notes.md")).expect("read"),
        "two\n"
    );
    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["path"], "draft.md");
    assert_eq!(
        entries[0]["state"], "conflict",
        "a file nobody can read is a decision for a person"
    );
}

/// A path names a file. Two windows that open it hold two texts, and a queue keyed
/// by path would keep only the second. Each window names its buffer, so both
/// survive: the flush writes one and reports the other as a conflict.
#[tokio::test]
async fn two_windows_on_one_file_keep_both_texts() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(workspace.path().join("notes.md"), "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    for (buffer, text) in [("window-a", "a\n"), ("window-b", "b\n")] {
        let (status, entry) = call(
            &state,
            "POST",
            "/v1/files/outbox",
            Some(serde_json::json!({
                "path": "notes.md",
                "text": text,
                "buffer": buffer,
                "base_etag": base,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{entry}");
        assert_eq!(entry["buffer"], buffer);
    }

    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2, "one entry per buffer, not per path");
    assert_eq!(entries[0]["text"], "a\n");
    assert_eq!(entries[1]["text"], "b\n");

    let (status, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flush}");
    assert_eq!(
        flush["written"][0]["path"], "notes.md",
        "the first buffer reaches the file: {flush}"
    );
    let conflicts = flush["conflicts"].as_array().expect("conflicts");
    assert_eq!(conflicts.len(), 1, "the second cannot: {flush}");
    assert_eq!(
        conflicts[0]["queued"], "b\n",
        "and its text is in the answer"
    );
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("notes.md")).expect("read"),
        "a\n"
    );

    // The second window's text is still held, and it is the entry that remains.
    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["buffer"], "window-b");
    assert_eq!(entries[0]["text"], "b\n");
    assert_eq!(entries[0]["state"], "conflict");
}

/// A save of one buffer replaces that buffer's text and leaves the other window's
/// entry alone.
#[tokio::test]
async fn a_second_save_of_one_buffer_leaves_the_other_window_queued() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    std::fs::write(workspace.path().join("notes.md"), "one\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    for (buffer, text) in [
        ("window-a", "a\n"),
        ("window-b", "b\n"),
        ("window-a", "a again\n"),
    ] {
        let (status, entry) = call(
            &state,
            "POST",
            "/v1/files/outbox",
            Some(serde_json::json!({
                "path": "notes.md",
                "text": text,
                "buffer": buffer,
                "base_etag": base,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{entry}");
    }

    let (_, list) = call(&state, "GET", "/v1/files/outbox", None).await;
    let entries = list["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    let texts: Vec<&str> = entries
        .iter()
        .map(|entry| entry["text"].as_str().expect("text"))
        .collect();
    assert_eq!(texts, ["a again\n", "b\n"]);
}

#[tokio::test]
async fn a_conflict_comes_with_the_merge_when_the_two_sides_took_different_lines() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    let file = workspace.path().join("notes.md");
    std::fs::write(&file, "one\ntwo\nthree\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({
            "path": "notes.md",
            "text": "ONE\ntwo\nthree\n",
            "base_etag": base,
            "base_text": "one\ntwo\nthree\n",
        })),
    )
    .await;
    std::fs::write(&file, "one\ntwo\nTHREE\n").expect("external");

    let (_, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    let conflict = &flush["conflicts"][0];
    assert_eq!(
        conflict["merged"], "ONE\ntwo\nTHREE\n",
        "both changes, and neither side's line lost"
    );
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "one\ntwo\nTHREE\n",
        "offering a merge writes nothing"
    );
}

#[tokio::test]
async fn a_conflict_on_one_line_offers_no_merge() {
    let workspace = tempfile::tempdir().expect("workspace");
    let queue = tempfile::tempdir().expect("queue");
    let file = workspace.path().join("notes.md");
    std::fs::write(&file, "one\ntwo\nthree\n").expect("seed");
    let state = state(workspace.path(), queue.path());
    let base = etag_of(&state, "notes.md").await;

    call(
        &state,
        "POST",
        "/v1/files/outbox",
        Some(serde_json::json!({
            "path": "notes.md",
            "text": "one\nMINE\nthree\n",
            "base_etag": base,
            "base_text": "one\ntwo\nthree\n",
        })),
    )
    .await;
    std::fs::write(&file, "one\nTHEIRS\nthree\n").expect("external");

    let (_, flush) = call(
        &state,
        "POST",
        "/v1/files/outbox/flush",
        Some(serde_json::json!({})),
    )
    .await;
    let conflict = &flush["conflicts"][0];
    assert!(
        conflict.get("merged").is_none(),
        "two texts for one line is a person's choice: {conflict}"
    );
}
