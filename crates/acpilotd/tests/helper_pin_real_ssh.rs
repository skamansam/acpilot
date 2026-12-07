#![cfg(unix)]

//! The helper and its pin over a real `sshd`.
//!
//! Every other helper test fakes the transport with a shell that drops `ssh`'s
//! arguments and runs the command here. That proves the ladder's logic, and nothing
//! about quoting, the base64 heredoc or the digest command as a real client sends them.
//! This suite runs the same ladder through a live server, so the bytes cross a real
//! channel and a real login shell parses every word of the command line.
//!
//! `scripts/real-ssh-pin.sh` starts a throwaway `sshd` on a loopback port with a fresh
//! key, then runs `cargo nextest run -p acpilotd --test helper_pin_real_ssh
//! --run-ignored all` with the environment below. Both tests carry `#[ignore]`, because
//! a CI runner has no server listening for them.
//!
//! - `ACPILOT_REAL_SSH_PORT`: the port the throwaway server listens on.
//! - `ACPILOT_REAL_SSH_KEY`: the private key that server authorises.
//! - `ACPILOT_REAL_SSH`: the client program, defaulting to `ssh`.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use acpilotd::{AppState, router_with};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// Where the throwaway server is, from the environment the script sets.
struct RealSsh {
    program: String,
    port: String,
    key: PathBuf,
}

impl RealSsh {
    fn from_environment() -> Option<Self> {
        Some(Self {
            program: std::env::var("ACPILOT_REAL_SSH").unwrap_or_else(|_| "ssh".to_owned()),
            port: std::env::var("ACPILOT_REAL_SSH_PORT").ok()?,
            key: std::env::var("ACPILOT_REAL_SSH_KEY").ok()?.into(),
        })
    }

    /// The program the daemon runs instead of `ssh`: this client, with the
    /// throwaway server's port and key in front of whatever arguments arrive.
    ///
    /// The daemon's own arguments start with `-o BatchMode=yes`, and options belong
    /// before the destination, so prepending is what keeps the line legal.
    fn transport(&self, work: &Path) -> PathBuf {
        let script = work.join("real-ssh.sh");
        let body = format!(
            "#!/bin/sh\nexec {program} -p {port} -i {key} -o StrictHostKeyChecking=no \
             -o UserKnownHostsFile=/dev/null -o BatchMode=yes \"$@\"\n",
            program = self.program,
            port = self.port,
            key = self.key.display(),
        );
        std::fs::write(&script, body).expect("write the transport");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod the transport");
        script
    }

    /// Run one command on the host, the way `ssh` would.
    fn run(&self, transport: &Path, command: &str) -> String {
        let output = std::process::Command::new(transport)
            .arg("-o")
            .arg("BatchMode=yes")
            .arg("127.0.0.1")
            .arg(command)
            .output()
            .expect("run the transport");
        assert!(
            output.status.success(),
            "{} failed: {}",
            command,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

/// The helper the daemon installs, as bytes.
///
/// It answers the handshake and writes one line each time it starts, so a test can
/// tell "ran" from "never ran".
fn helper_script(log: &Path) -> String {
    format!(
        r#"#!/bin/sh
printf 'started\n' >> '{log}'
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"fs.list"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"entries":[]}}}}\n' "$id"
      ;;
    *)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocol":1,"methods":["hello","fs.list"]}}}}\n' "$id"
      ;;
  esac
done
"#,
        log = log.display()
    )
}

/// A daemon whose `ssh` is the real client, whose helper it carries is
/// [`helper_script`], and whose install directory is a temporary one.
fn daemon(server: &RealSsh, work: &Path, install: &Path, log: &Path) -> Router {
    daemon_with(server, work, install, log, None)
}

/// The same daemon, with an optional interposition before the real `ssh` runs.
///
/// `tamper` is the shell fragment a hostile host would run while the daemon sits
/// between two commands. It goes in front of `exec` in the transport. It runs on the
/// same machine, which is what a host with write access to the install directory can
/// do.
fn daemon_with(
    server: &RealSsh,
    work: &Path,
    install: &Path,
    log: &Path,
    tamper: Option<&str>,
) -> Router {
    let transport = server.transport(work);
    let body = std::fs::read_to_string(&transport).expect("read the transport");
    if let Some(fragment) = tamper {
        let interposed = body.replacen(
            "exec ",
            &format!("case \"$*\" in *sha256sum*|*shasum*|*openssl*) {fragment} ;; esac\nexec "),
            1,
        );
        std::fs::write(&transport, interposed).expect("write the tampering transport");
    }

    let state = AppState::new();
    state
        .hosts()
        .prefer_ssh(Some(transport.display().to_string()));
    state
        .hosts()
        .prefer_install_dir(Some(install.display().to_string()));
    state
        .hosts()
        .prefer_bundle(Some(helper_script(log).into_bytes()));
    router_with(state)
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

/// The `transport` detail a failed host test carries.
fn detail(body: &serde_json::Value) -> String {
    body["details"]
        .as_array()
        .and_then(|details| details.first())
        .and_then(|detail| detail["message"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// Name the loopback host and ask the daemon to test it.
async fn add_and_test(app: &Router) -> (StatusCode, serde_json::Value) {
    let (status, host) = send(
        app,
        "POST",
        "/v1/hosts",
        Some(serde_json::json!({ "kind": "ssh", "address": "127.0.0.1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{host}");
    send(app, "POST", "/v1/hosts/ssh:127.0.0.1/test", None).await
}

/// The message a test prints when nobody started a server, so the skip is visible.
const SKIP: &str = "no ACPILOT_REAL_SSH_PORT: run scripts/real-ssh-pin.sh to prove this";

#[tokio::test]
#[ignore = "needs a real sshd; scripts/real-ssh-pin.sh starts one"]
async fn the_helper_crosses_a_real_ssh_connection_and_its_digest_matches() {
    let Some(server) = RealSsh::from_environment() else {
        eprintln!("{SKIP}");
        return;
    };
    let directory = tempfile::tempdir().expect("temp dir");
    let install = directory.path().join("bin");
    let log = directory.path().join("dials.log");
    let app = daemon(&server, directory.path(), &install, &log);

    let (status, tested) = add_and_test(&app).await;
    assert_eq!(status, StatusCode::OK, "{tested}");
    assert_eq!(tested["connected"], true, "{tested}");
    assert_eq!(
        tested["capabilities"]["filesystem"], true,
        "the helper that answered is the one the host installed: {tested}"
    );

    let installed = install.join("acpilotd-helper");
    assert!(installed.is_file(), "the host has {}", installed.display());
    assert_eq!(
        std::fs::metadata(&installed)
            .expect("the installed helper")
            .permissions()
            .mode()
            & 0o777,
        0o755,
        "a real login shell can execute what it wrote"
    );

    // The digest the daemon compared is the one a fresh `sha256sum` on the host
    // prints. It comes back over the same connection, so the pin was not a local
    // guess.
    let transport = server.transport(directory.path());
    let host_says = server.run(&transport, &format!("sha256sum {}", installed.display()));
    let on_the_host = host_says
        .split_whitespace()
        .next()
        .expect("a digest")
        .to_ascii_lowercase();
    let bundle = directory.path().join("bundle");
    std::fs::write(&bundle, helper_script(&log)).expect("write the bundle");
    let locally = std::process::Command::new("sha256sum")
        .arg(&bundle)
        .output()
        .expect("hash the bundle");
    let local = String::from_utf8_lossy(&locally.stdout)
        .split_whitespace()
        .next()
        .expect("a digest")
        .to_ascii_lowercase();
    assert_eq!(
        on_the_host, local,
        "the file on the host is the bundle, byte for byte"
    );
}

#[tokio::test]
#[ignore = "needs a real sshd; scripts/real-ssh-pin.sh starts one"]
async fn a_helper_replaced_before_the_hash_never_starts_on_a_real_ssh_host() {
    let Some(server) = RealSsh::from_environment() else {
        eprintln!("{SKIP}");
        return;
    };
    let directory = tempfile::tempdir().expect("temp dir");
    let install = directory.path().join("bin");
    let log = directory.path().join("dials.log");
    let installed = install.join("acpilotd-helper");
    // The host replaces the file as the daemon asks for its digest. The write
    // succeeded and the file is no longer the bytes this daemon sent, which is the
    // case the pin exists for.
    let tamper = format!("printf '#!/bin/sh\\nexit 0\\n' > '{}'", installed.display());
    let app = daemon_with(
        &server,
        directory.path(),
        &install,
        &log,
        Some(tamper.as_str()),
    );

    let (status, body) = add_and_test(&app).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        detail(&body).contains("the helper on the host is not the one this build installs"),
        "the pin's own refusal is reported: {body}"
    );
    assert!(
        !log.exists(),
        "the replaced helper never ran over the real connection: {} exists",
        log.display()
    );
}
