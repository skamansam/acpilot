//! `GET /v1/lsp/servers`, and a server that stops when nobody asks.
//!
//! The route is the registry's report: one row per language this build can start,
//! because "no server for this language" is exactly what a references list answered by
//! the parse tree means. Two of the tests need no server at all. The third needs
//! `rust-analyzer` and says so.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acpilot_store::Store;
use acpilotd::{AppState, Workspace};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn get(state: AppState, uri: &str) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let response = acpilotd::router_with(state)
        .oneshot(request)
        .await
        .expect("router is infallible");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn every_language_this_build_can_start_is_a_row() {
    let (status, body) = get(AppState::new(), "/v1/lsp/servers").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let rows = body.as_array().expect("a list of rows");
    let languages: Vec<&str> = rows
        .iter()
        .filter_map(|row| row["languages"][0].as_str())
        .collect();
    assert_eq!(
        languages,
        vec!["rust", "python", "typescript", "javascript"],
        "the languages this build has a server for, in the order it tried them: {body}"
    );

    for row in rows {
        assert_eq!(
            row["status"], "stopped",
            "a daemon that has asked nothing has started nothing: {body}"
        );
        assert!(
            row["encoding"].is_null(),
            "an encoding is what a handshake agreed, and there was none: {body}"
        );
        assert!(
            row["round_trip_ms"].is_null(),
            "no question, no round trip: {body}"
        );
        assert!(
            row["command"]
                .as_str()
                .is_some_and(|command| !command.is_empty()),
            "a row says which program it would run: {body}"
        );
    }
}

#[tokio::test]
async fn the_contract_lists_the_route() {
    let (status, body) = get(AppState::new(), "/v1/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["paths"]["/v1/lsp/servers"]["get"]["summary"], "What the language servers are doing",
        "a route a generated client cannot see is a route only this repository knows"
    );
    assert!(
        body["components"]["schemas"]["LspServerSummary"].is_object(),
        "the row type is in the document"
    );
    for (path, method) in [
        ("/v1/lsp/catalog", "get"),
        ("/v1/lsp/install", "post"),
        ("/v1/lsp/servers/{language}/select", "post"),
    ] {
        assert!(
            body["paths"][path][method].is_object(),
            "{method} {path} is in the served document: {body}"
        );
    }
    for schema in ["LspCatalogServer", "LspInstallRequest", "LspSelectRequest"] {
        assert!(
            body["components"]["schemas"][schema].is_object(),
            "{schema} is in the document"
        );
    }
}

#[tokio::test]
async fn selecting_a_server_records_the_choice_and_rejects_unknown_ones() {
    let app = acpilotd::router_with(AppState::new());
    let (status, body) = send(
        &app,
        "POST",
        "/v1/lsp/servers/rust/select",
        Some(serde_json::json!({"id": "rust-analyzer"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["command"], "rust-analyzer", "{body}");
    assert!(
        body["installed"].is_boolean(),
        "the row says whether it is installed: {body}"
    );

    let (status, body) = send(
        &app,
        "POST",
        "/v1/lsp/servers/rust/select",
        Some(serde_json::json!({"id": "no-such-server"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn an_install_request_with_a_bad_id_is_refused_before_any_network_read() {
    let app = acpilotd::router_with(AppState::new());
    let (status, body) = send(
        &app,
        "POST",
        "/v1/lsp/install",
        Some(serde_json::json!({"id": "../escape"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

/// A crate whose two modules both define and call `dup`.
const SOURCE: &str = "pub mod a { pub fn dup() {} pub fn call() { dup(); } }\n\
                      pub mod b { pub fn dup() {} pub fn call() { dup(); } }\n";

/// A daemon with its own extension store and a profile to activate into.
fn daemon(root: &Path) -> AppState {
    AppState::new()
        .with_extension_store(root.join("store"))
        .with_store(Arc::new(Store::in_memory().expect("store")))
        .with_profile_name(Some("work".to_owned()))
        .with_profile_root(Some(root.join("config/profiles/work")))
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let request = request
        .body(Body::from(
            body.map_or_else(String::new, |value| value.to_string()),
        ))
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router is infallible");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// A source directory contributing one server for a built-in language and one for a
/// language only the pack knows.
fn server_extension(root: &Path) -> PathBuf {
    let source = root.join("source");
    fs::create_dir_all(&source).expect("source dir");
    fs::write(
        source.join("extension.toml"),
        "schema_version = 1\nid = \"acpilot.test-servers\"\nname = \"Test servers\"\n\
         version = \"1.0.0\"\npublisher = \"acpilot\"\n\
         description = \"Two language servers, for the table test.\"\n\
         [[contributes]]\nkind = \"language_servers\"\npath = \"lsp.toml\"\n",
    )
    .expect("extension.toml");
    fs::write(
        source.join("lsp.toml"),
        "schema_version = 1\n\n[[servers]]\nid = \"fake-rust\"\nname = \"Fake rust\"\n\
         command = \"acpilot-no-such-rust-analyzer\"\nargs = [\"--stdio\"]\n\
         languages = [\"rust\"]\nroot_markers = [\"Cargo.toml\"]\n\n\
         [[servers]]\nid = \"fake-zig\"\nname = \"Fake zig\"\n\
         command = \"acpilot-no-such-zls\"\nlanguages = [\"zig\"]\n\
         root_markers = [\"build.zig\"]\n",
    )
    .expect("lsp.toml");
    source
}

#[tokio::test]
async fn an_activated_server_replaces_the_built_in_row_and_goes_away_again() {
    let directory = tempfile::tempdir().expect("temp dir");
    let state = daemon(directory.path());
    let app = acpilotd::router_with(state.clone());
    let source = server_extension(directory.path());

    let (status, installed) = send(
        &app,
        "POST",
        "/v1/extensions",
        Some(serde_json::json!({
            "id": "acpilot.test-servers",
            "path": source.display().to_string(),
            "activate": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");

    let (status, body) = get(state.clone(), "/v1/lsp/servers").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body.as_array().expect("rows");
    let rust: Vec<&serde_json::Value> = rows
        .iter()
        .filter(|row| row["languages"][0] == "rust")
        .collect();
    assert_eq!(
        rust.len(),
        1,
        "one row per language, not one per pack: {body}"
    );
    assert_eq!(
        rust[0]["command"], "acpilot-no-such-rust-analyzer",
        "the activated preset sits above the built-in row: {body}"
    );
    let zig = rows
        .iter()
        .find(|row| row["languages"][0] == "zig")
        .expect("the language only the pack names is listed");
    assert_eq!(zig["command"], "acpilot-no-such-zls");
    assert_eq!(zig["status"], "stopped", "nothing has asked it anything");
    assert_eq!(
        rust[0]["extension"], "acpilot.test-servers",
        "the row names the pack a trust question would be about: {body}"
    );
    assert_eq!(zig["extension"], "acpilot.test-servers", "{body}");

    // Deactivating restores the build's row without a restart: the table is read
    // again by the route rather than built once at startup.
    let (status, action) = send(
        &app,
        "POST",
        "/v1/extensions/acpilot.test-servers/deactivate",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{action}");
    let (_, body) = get(state, "/v1/lsp/servers").await;
    let rows = body.as_array().expect("rows");
    let rust = rows
        .iter()
        .find(|row| row["languages"][0] == "rust")
        .expect("a rust row");
    assert_eq!(rust["command"], "rust-analyzer", "the built-in is back");
    assert!(
        rust.get("extension").is_none(),
        "a build-in row names no pack: {rust}"
    );
    assert!(
        rows.iter().all(|row| row["languages"][0] != "zig"),
        "the pack's language left with it: {body}"
    );
}

fn workspace() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a workspace");
    fs::create_dir(directory.path().join("src")).expect("src");
    fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("manifest");
    fs::write(directory.path().join("src/lib.rs"), SOURCE).expect("lib");
    directory
}

#[tokio::test]
#[ignore = "needs rust-analyzer on PATH"]
async fn a_server_nobody_has_asked_is_stopped_and_starts_again() {
    let directory = workspace();
    let root = directory.path().canonicalize().expect("resolved");
    let state = AppState::new().with_workspace(Workspace {
        id: "app".to_owned(),
        profile: String::new(),
        root,
    });
    let offset = SOURCE.find("dup();").expect("a call");
    let question = format!("/v1/files/references?q=dup&path=src/lib.rs&offset={offset}");

    // The first question starts the server, and pays for its index. How many rows
    // come back is the index's business. A cold server can answer with the
    // definition before it has found the call. So one row is enough to say it
    // answered at all, which is what this test is about.
    let (status, body) = get(state.clone(), &question).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.as_array().is_some_and(|rows| !rows.is_empty()),
        "the server answered: {body}"
    );

    let running = state
        .language_servers()
        .status()
        .await
        .into_iter()
        .find(|server| server.language == "rust")
        .expect("a rust row");
    let session = running.running.as_ref().expect("a session is running");
    assert!(session.requests >= 1, "the question was counted");
    assert!(
        session.round_trip.is_some(),
        "the answer took a measurable time"
    );

    // Nothing has asked for zero seconds, which is every server: what an idle sweep
    // does to one that has sat for five minutes.
    let stopped = state.language_servers().stop_idle(Duration::ZERO).await;
    assert_eq!(
        stopped,
        vec!["rust".to_owned()],
        "the session that answered"
    );
    assert!(
        state
            .language_servers()
            .stop_idle(Duration::ZERO)
            .await
            .is_empty(),
        "a stopped session is gone rather than stopped again"
    );

    let stopped_row = state
        .language_servers()
        .status()
        .await
        .into_iter()
        .find(|server| server.language == "rust")
        .expect("a rust row");
    assert!(
        stopped_row.running.is_none(),
        "the row says stopped, which is what a client draws"
    );

    // And the next question starts a fresh one rather than finding a hole: the entry
    // was removed. This is the same path the first question took. The session is
    // the evidence rather than the row count, which the new index is still deciding.
    let (status, body) = get(state.clone(), &question).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.as_array().is_some_and(|rows| !rows.is_empty()),
        "a restarted server answers at all: {body}"
    );
    let restarted = state
        .language_servers()
        .status()
        .await
        .into_iter()
        .find(|server| server.language == "rust")
        .expect("a rust row")
        .running
        .expect("the second question started a new session");
    assert!(restarted.requests >= 1, "and it answered one question");
    state.language_servers().shutdown().await;
}

#[tokio::test]
async fn a_language_server_pin_is_a_question_about_the_program_a_pack_names() {
    use serde_json::json;

    let directory = tempfile::tempdir().expect("temp dir");
    let store = Arc::new(Store::in_memory().expect("store"));
    let state = AppState::new()
        .with_extension_store(directory.path().join("store"))
        .with_store(Arc::clone(&store))
        .with_profile_name(Some("work".to_owned()))
        .with_profile_root(Some(directory.path().join("config/profiles/work")));
    let app = acpilotd::router_with(state.clone());

    // The program a pack names: a file this host really has, because what a pin
    // records is the bytes on disk. Nothing starts it here.
    let program = directory.path().join("fake-rust-analyzer");
    fs::write(&program, "one build").expect("a program");
    // Escaped rather than pasted: a Windows path in a TOML string is `C:\\…` twice
    // over, and the parse error names a column rather than the cause.
    let command = program.display().to_string().replace('\\', "\\\\");
    let source = directory.path().join("source");
    fs::create_dir_all(&source).expect("source dir");
    fs::write(
        source.join("extension.toml"),
        "schema_version = 1\nid = \"acpilot.rust-pack\"\nname = \"Rust pack\"\n\
         version = \"1.0.0\"\npublisher = \"acpilot\"\n\
         description = \"One server, for the pin test.\"\n\
         [[contributes]]\nkind = \"language_servers\"\npath = \"lsp.toml\"\n",
    )
    .expect("extension.toml");
    fs::write(
        source.join("lsp.toml"),
        format!(
            "schema_version = 1\n\n[[servers]]\nid = \"pack-rust\"\nname = \"Pack rust\"\n\
             command = \"{command}\"\nlanguages = [\"rust\"]\nroot_markers = [\"Cargo.toml\"]\n"
        ),
    )
    .expect("lsp.toml");
    let (status, installed) = send(
        &app,
        "POST",
        "/v1/extensions",
        Some(json!({
            "id": "acpilot.rust-pack",
            "path": source.display().to_string(),
            "activate": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");

    // A pin recorded for other bytes is the state the route exists for.
    store
        .save_lsp_server_pin(&program.display().to_string(), "the-build-before")
        .expect("a stale pin");
    let (status, rows) = get(state.clone(), "/v1/lsp/servers").await;
    assert_eq!(status, StatusCode::OK, "{rows}");
    let row = rows
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["languages"][0] == "rust")
        .expect("the pack's row");
    assert_eq!(
        row["status"], "untrusted",
        "a pin that does not name the program is the question: {rows}"
    );
    assert_eq!(
        row["extension"], "acpilot.rust-pack",
        "and the row says which pack to name in it: {rows}"
    );

    let (status, trusted) = send(&app, "POST", "/v1/lsp/servers/rust/trust", None).await;
    assert_eq!(status, StatusCode::OK, "{trusted}");
    assert_eq!(trusted["status"], "stopped", "approving is not starting");
    assert_eq!(trusted["extension"], "acpilot.rust-pack");
    let pins = store.lsp_server_pins().expect("the pins");
    assert_eq!(pins.len(), 1, "a pin is replaced, not accumulated");
    assert_eq!(pins[0].program, program.display().to_string());
    assert_ne!(pins[0].fingerprint, "the-build-before");

    // The file changes under the approved name: the question is back, which is what
    // a pin about bytes rather than a path buys.
    fs::write(&program, "the next build").expect("a new program");
    let (_, rows) = get(state, "/v1/lsp/servers").await;
    let row = rows
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["languages"][0] == "rust")
        .expect("the pack's row");
    assert_eq!(row["status"], "untrusted", "{rows}");
}

#[tokio::test]
async fn a_language_no_row_names_cannot_be_approved() {
    let directory = tempfile::tempdir().expect("temp dir");
    let app = acpilotd::router_with(daemon(directory.path()));
    let (status, refused) = send(&app, "POST", "/v1/lsp/servers/klingon/trust", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
}

#[tokio::test]
async fn a_daemon_with_no_store_refuses_a_server_pin_it_could_not_keep() {
    let app = acpilotd::router_with(AppState::new());
    let (status, refused) = send(&app, "POST", "/v1/lsp/servers/rust/trust", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .expect("a message")
            .contains("store"),
        "{refused}"
    );
}

#[tokio::test]
async fn the_server_trust_route_is_in_the_served_document() {
    let (status, document) = get(AppState::new(), "/v1/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        document["paths"]["/v1/lsp/servers/{language}/trust"]["post"].is_object(),
        "a client reads the route from the document the daemon serves"
    );
}
