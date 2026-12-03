//! The signed-index verbs at the process boundary.
//!
//! The index is a local file signed by a throwaway key the test config trusts, and
//! the archive is served by a one-shot HTTP server: the command under test does
//! the signing check, the download, the archive check, and the store install for
//! real, so a change that verifies the index but skips the archive (or the other
//! way round) fails here.

mod support;

use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use serde_json::Value;
use sha2::{Digest, Sha256};

use support::http::read_request;

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("acpilot-registry-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn acpilot(args: &[&str]) -> Output {
    // The archive server is on loopback. A proxy inherited from the machine would
    // turn a local download into a CONNECT it cannot make. `NO_PROXY=*` is the same
    // hermeticity the tests already demand of `PATH`.
    Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(args)
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("all_proxy")
        .env("NO_PROXY", "*")
        .env("no_proxy", "*")
        .output()
        .expect("run acpilot")
}

/// Run the CLI with one directory as the whole of Acpilot's state.
///
/// No `--store` and no `--config`: the default roots are what a portable install
/// uses, so the DoD is proved through them rather than through two test paths.
fn acpilot_under(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(args)
        .env("ACPILOT_HOME", home)
        .env_remove("ACPILOT_PROFILE")
        .env_remove("ACPILOT_API_URL")
        .output()
        .expect("run acpilot")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

/// A deterministic key and its public half, so a test's config can trust it.
fn signing(seed: u8) -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let public = hex(&key.verifying_key().to_bytes());
    (key, public)
}

/// Write `index.json` and a detached signature over exactly those bytes.
fn write_index(directory: &Path, entries: &str, key: &SigningKey, key_id: &str) -> PathBuf {
    let body = format!("{{\n  \"schema_version\": 1,\n  \"extensions\": [{entries}]\n}}\n");
    let path = directory.join("index.json");
    fs::write(&path, &body).expect("write the index");
    let signature = ed25519_dalek::Signer::sign(key, body.as_bytes());
    let detached = serde_json::json!({
        "key": key_id,
        "signature": hex(&signature.to_bytes()),
    });
    fs::write(
        format!("{}.sig", path.display()),
        serde_json::to_vec(&detached).expect("a signature file"),
    )
    .expect("write the signature");
    path
}

/// A config root whose global file trusts one test key.
fn config_trusting(directory: &Path, key_id: &str, public_key: &str) -> PathBuf {
    let config = directory.join("config");
    fs::create_dir_all(&config).expect("config dir");
    fs::write(
        config.join("config.toml"),
        format!("[[registry.trusted_keys]]\nid = {key_id:?}\npublic_key = {public_key:?}\n"),
    )
    .expect("write the config");
    config
}

/// The workspace's night-flight extension, packed the way a release would be.
fn pack_fixture() -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/acpilot.night-flight");
    pack_directory(&root)
}

/// A directory as a gzip tarball with the extension at its root.
fn pack_directory(root: &Path) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    append_tree(&mut builder, root, root);
    builder
        .into_inner()
        .expect("finish tar")
        .finish()
        .expect("finish gzip")
}

/// The pack P4.6-11's DoD names: a theme, a Rust preset and Rust snippets.
fn write_dod_pack(directory: &Path) {
    fs::create_dir_all(directory.join("snippets")).expect("pack directories");
    fs::write(
        directory.join("extension.toml"),
        "schema_version = 1\n\
         id = \"acpilot.night-flight-pack\"\n\
         name = \"Night flight pack\"\n\
         version = \"0.1.0\"\n\
         publisher = \"acpilot\"\n\
         description = \"A theme, a preset and Rust snippets.\"\n\n\
         [[contributes]]\nkind = \"theme\"\npath = \"theme.toml\"\n\n\
         [[contributes]]\nkind = \"language_servers\"\npath = \"lsp.toml\"\n\n\
         [[contributes]]\nkind = \"snippets\"\npath = \"snippets/rust.json\"\n",
    )
    .expect("pack manifest");
    fs::write(
        directory.join("theme.toml"),
        "schema_version = 1\n\
         id = \"acpilot.night-flight-syntax\"\n\
         name = \"Night flight syntax\"\n\
         appearance = \"dark\"\n\
         extends = \"acpilot.night-flight\"\n\n\
         [ui]\naccent = \"#ffd98a\"\n",
    )
    .expect("pack theme");
    fs::write(
        directory.join("lsp.toml"),
        "schema_version = 1\n\n\
         [[servers]]\nid = \"rust-analyzer\"\nname = \"rust-analyzer\"\n\
         command = \"pack-analyzer\"\nargs = []\n\
         languages = [\"rust\"]\nroot_markers = [\"Cargo.toml\"]\n",
    )
    .expect("pack preset");
    fs::write(
        directory.join("snippets/rust.json"),
        r#"{
  "language": "rust",
  "snippets": [
    { "prefix": "fn", "body": ["fn $1() {", "    $0", "}"], "description": "A function." }
  ]
}
"#,
    )
    .expect("pack snippets");
}

fn append_tree<W: Write>(builder: &mut tar::Builder<W>, root: &Path, directory: &Path) {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .expect("the fixture is readable")
        .map(|entry| entry.expect("an entry"))
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let relative = path.strip_prefix(root).expect("inside the fixture");
        if path.is_dir() {
            append_tree(builder, root, &path);
        } else {
            builder
                .append_path_with_name(&path, relative)
                .expect("append a fixture file");
        }
    }
}

/// A listener that answers every request with the same bytes.
struct OneFile {
    url: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl OneFile {
    fn serve(body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the archive server");
        let url = format!(
            "http://{}/night-flight-1.0.0.tar.gz",
            listener.local_addr().expect("address")
        );
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        if read_request(&mut stream).is_none() {
                            continue;
                        }
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.write_all(&body);
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        Self {
            url,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for OneFile {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// P4.6-11's DoD, from a signed listing rather than a checkout.
///
/// The pack arrives as the archive the index names, and the only root the test
/// sets is `ACPILOT_HOME`. Install, approval, the preset lookup and the theme
/// list all go through the default roots. Nothing but the signature and the
/// checksum made this pack visible.
#[test]
fn the_dod_pack_installs_from_a_signed_index_into_the_default_roots() {
    let directory = TempDir::new();
    let home = directory.path().join("portable");
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(home.join("profiles/work")).expect("profile");
    fs::write(
        home.join("profiles/work/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");
    let pack = directory.path().join("pack");
    write_dod_pack(&pack);

    let bytes = pack_directory(&pack);
    let server = OneFile::serve(bytes.clone());
    let (key, public) = signing(21);
    let entry = format!(
        r#"{{ "id": "acpilot.night-flight-pack", "version": "0.1.0", "kind": "theme", "publisher": "acpilot", "checksum": "sha256:{}", "size": {}, "download": {:?} }}"#,
        sha256_hex(&bytes),
        bytes.len(),
        server.url
    );
    let registry = directory.path().join("registry");
    fs::create_dir_all(&registry).expect("registry dir");
    let index = write_index(&registry, &entry, &key, "test-key");
    // The trust root is the global file, which the default config root holds.
    fs::write(
        home.join("config.toml"),
        format!("[[registry.trusted_keys]]\nid = \"test-key\"\npublic_key = {public:?}\n"),
    )
    .expect("the trust root");

    let added = acpilot_under(
        &home,
        &[
            "ext",
            "add",
            "acpilot.night-flight-pack",
            "--index",
            index.to_str().expect("index path"),
            "--activate",
            "work",
        ],
    );
    assert!(
        added.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&added),
        stderr(&added)
    );
    let out = stdout(&added);
    assert!(
        out.contains("installed acpilot.night-flight-pack@0.1.0"),
        "{out}"
    );
    assert!(
        out.contains("activated acpilot.night-flight-pack in profile work"),
        "{out}"
    );

    let version = home.join("extensions/acpilot.night-flight-pack/0.1.0");
    assert!(version.join("theme.toml").is_file(), "the theme unpacked");
    assert!(
        version.join("snippets/rust.json").is_file(),
        "the snippets unpacked"
    );
    assert!(
        home.join("extensions/acpilot.night-flight-pack/0.1.0.sha256")
            .is_file(),
        "a copy with a checksum, not a link to a checkout"
    );
    let activation = fs::read_to_string(home.join("profiles/work/extensions.toml"))
        .expect("the approval was written under ACPILOT_HOME");
    assert!(
        activation.contains("acpilot.night-flight-pack"),
        "{activation}"
    );

    // The preset lookup names the extension and the manifest's own version.
    let why = acpilot_under(&home, &["ext", "why", "rust-analyzer", "--profile", "work"]);
    assert!(why.status.success(), "{}", stderr(&why));
    let why = stdout(&why);
    assert!(
        why.contains("extension acpilot.night-flight-pack 0.1.0"),
        "{why}"
    );
    assert!(why.contains("pack-analyzer"), "{why}");

    // And the theme list resolves the pack's theme through the same roots.
    let themes = acpilot_under(&home, &["ext", "themes", "--profile", "work"]);
    assert!(themes.status.success(), "{}", stderr(&themes));
    let themes = stdout(&themes);
    assert!(
        themes.contains(
            "acpilot.night-flight-syntax  Night flight syntax (from acpilot.night-flight-pack)"
        ),
        "{themes}"
    );

    // The DoD's last line: a tampered extension is refused by name.
    let installed_theme = version.join("theme.toml");
    let mut text = fs::read_to_string(&installed_theme).expect("the installed theme");
    text.push('\n');
    fs::write(&installed_theme, text).expect("tamper with the installed bytes");
    let verified = acpilot_under(&home, &["ext", "verify", "--all"]);
    assert_eq!(verified.status.code(), Some(1), "{}", stdout(&verified));
    let verified = format!("{}{}", stdout(&verified), stderr(&verified));
    assert!(
        verified.contains("blocked acpilot.night-flight-pack@0.1.0: checksum mismatch"),
        "{verified}"
    );
}

#[test]
fn add_downloads_checks_installs_and_activates_an_indexed_archive() {
    let directory = TempDir::new();
    let (key, public) = signing(11);
    let bytes = pack_fixture();
    let server = OneFile::serve(bytes.clone());
    let entry = format!(
        r#"{{ "id": "acpilot.night-flight", "version": "1.0.0", "kind": "theme", "publisher": "acpilot", "checksum": "sha256:{}", "size": {}, "download": {:?} }}"#,
        sha256_hex(&bytes),
        bytes.len(),
        server.url
    );
    let index = write_index(directory.path(), &entry, &key, "test-key");
    let config = config_trusting(directory.path(), "test-key", &public);
    fs::create_dir_all(config.join("profiles/work")).expect("profile");
    fs::write(
        config.join("profiles/work/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");
    let store = directory.path().join("extensions");

    let output = acpilot(&[
        "ext",
        "add",
        "acpilot.night-flight",
        "--activate",
        "work",
        "--index",
        index.to_str().expect("index path"),
        "--store",
        store.to_str().expect("store path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    let out = stdout(&output);
    assert!(
        out.contains("installed acpilot.night-flight@1.0.0"),
        "{out}"
    );
    assert!(
        out.contains("activated acpilot.night-flight in profile work"),
        "{out}"
    );
    assert!(
        store
            .join("acpilot.night-flight/1.0.0/extension.toml")
            .is_file(),
        "the archive was unpacked into the store"
    );
    let activation = fs::read_to_string(config.join("profiles/work/extensions.toml"))
        .expect("the approval was written");
    assert!(activation.contains("acpilot.night-flight"), "{activation}");
}

#[test]
fn an_index_signed_by_an_untrusted_key_is_refused_by_name() {
    let directory = TempDir::new();
    let (key, _) = signing(12);
    let index = write_index(directory.path(), "", &key, "test-key");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config dir");

    let output = acpilot(&[
        "ext",
        "search",
        "--index",
        index.to_str().expect("index path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(!output.status.success(), "an untrusted key is a failure");
    let err = stderr(&output);
    assert!(err.contains("test-key"), "{err}");
    assert!(err.contains("registry.trusted_keys"), "{err}");
}

#[test]
fn an_index_edited_after_signing_is_refused() {
    let directory = TempDir::new();
    let (key, public) = signing(13);
    let index = write_index(directory.path(), "", &key, "test-key");
    let config = config_trusting(directory.path(), "test-key", &public);
    let mut body = fs::read_to_string(&index).expect("read the index");
    body.push('\n');
    fs::write(&index, body).expect("edit the index");

    let output = acpilot(&[
        "ext",
        "search",
        "--index",
        index.to_str().expect("index path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(!output.status.success(), "a tampered index is a failure");
    let err = stderr(&output);
    assert!(err.contains("not signed by \"test-key\""), "{err}");
}

#[test]
fn the_default_index_is_the_one_this_build_ships() {
    let directory = TempDir::new();
    let output = acpilot(&[
        "ext",
        "search",
        "--config",
        directory.path().to_str().expect("config path"),
    ]);
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    assert!(
        stdout(&output).contains("this index lists no extensions"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn show_reports_the_index_beside_the_store() {
    let directory = TempDir::new();
    let (key, public) = signing(14);
    let bytes = b"not downloaded by show".to_vec();
    let entry = format!(
        r#"{{ "id": "acpilot.night-flight", "version": "1.0.0", "kind": "theme", "publisher": "acpilot", "checksum": "sha256:{}", "size": {}, "download": "https://example.invalid/night-flight.tar.gz" }}"#,
        sha256_hex(&bytes),
        bytes.len()
    );
    let index = write_index(directory.path(), &entry, &key, "test-key");
    let config = config_trusting(directory.path(), "test-key", &public);
    let store = directory.path().join("extensions");

    let output = acpilot(&[
        "ext",
        "show",
        "acpilot.night-flight",
        "--index",
        index.to_str().expect("index path"),
        "--store",
        store.to_str().expect("store path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    let out = stdout(&output);
    assert!(out.contains("acpilot.night-flight 1.0.0"), "{out}");
    assert!(out.contains("not installed"), "{out}");
}

#[test]
fn remove_deletes_what_was_installed_from_a_directory() {
    let directory = TempDir::new();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/acpilot.night-flight");
    let store = directory.path().join("extensions");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config dir");

    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        fixture.to_str().expect("fixture path"),
        "--store",
        store.to_str().expect("store path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(
        added.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&added),
        stderr(&added)
    );

    let removed = acpilot(&[
        "ext",
        "remove",
        "acpilot.night-flight",
        "--store",
        store.to_str().expect("store path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(
        removed.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&removed),
        stderr(&removed)
    );
    assert!(
        stdout(&removed).contains("removed acpilot.night-flight@1.0.0"),
        "{}",
        stdout(&removed)
    );

    let listed = acpilot(&[
        "ext",
        "list",
        "--store",
        store.to_str().expect("store path"),
        "--config",
        config.to_str().expect("config path"),
    ]);
    assert!(listed.status.success());
    assert!(
        stdout(&listed).contains("no extensions installed"),
        "{}",
        stdout(&listed)
    );
}

#[test]
fn json_verbs_print_the_document_they_promise() {
    let directory = TempDir::new();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/acpilot.night-flight");
    let store = directory.path().join("extensions");
    let config = directory.path().join("config");
    fs::create_dir_all(&config).expect("config dir");
    let store_arg = store.to_str().expect("store path");
    let config_arg = config.to_str().expect("config path");

    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        fixture.to_str().expect("fixture path"),
        "--store",
        store_arg,
        "--config",
        config_arg,
        "--json",
    ]);
    assert!(
        added.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&added),
        stderr(&added)
    );
    let added: Value = serde_json::from_str(&stdout(&added)).expect("add --json is one document");
    assert_eq!(added["extension"]["id"], "acpilot.night-flight");
    assert_eq!(added["extension"]["status"], "installed");
    assert_eq!(added["extension"]["kinds"][0], "theme");

    let listed = acpilot(&[
        "ext", "list", "--json", "--store", store_arg, "--config", config_arg,
    ]);
    assert!(listed.status.success(), "{}", stderr(&listed));
    let listed: Value = serde_json::from_str(&stdout(&listed)).expect("list --json");
    assert_eq!(listed["extensions"][0]["id"], "acpilot.night-flight");
    assert_eq!(listed["extensions"][0]["version"], "1.0.0");

    let (key, public) = signing(15);
    let bytes = b"not downloaded by show".to_vec();
    let entry = format!(
        r#"{{ "id": "acpilot.night-flight", "version": "1.0.0", "kind": "theme", "publisher": "acpilot", "checksum": "sha256:{}", "size": {}, "download": "https://example.invalid/night-flight.tar.gz" }}"#,
        sha256_hex(&bytes),
        bytes.len()
    );
    let index = write_index(directory.path(), &entry, &key, "test-key");
    let trusted = config_trusting(directory.path(), "test-key", &public);

    let shown = acpilot(&[
        "ext",
        "show",
        "acpilot.night-flight",
        "--json",
        "--index",
        index.to_str().expect("index path"),
        "--store",
        store_arg,
        "--config",
        trusted.to_str().expect("config path"),
    ]);
    assert!(
        shown.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&shown),
        stderr(&shown)
    );
    let shown: Value = serde_json::from_str(&stdout(&shown)).expect("show --json");
    assert_eq!(shown["extension"]["versions"][0]["version"], "1.0.0");
    assert_eq!(
        shown["extension"]["listed"][0]["download"],
        "https://example.invalid/night-flight.tar.gz"
    );
    assert!(
        shown["extension"]["contributions"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()),
        "{shown}"
    );

    fs::create_dir_all(trusted.join("profiles/default")).expect("profile");
    fs::write(
        trusted.join("profiles/default/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");
    let activated = acpilot(&[
        "ext",
        "activate",
        "acpilot.night-flight",
        "--json",
        "--store",
        store_arg,
        "--config",
        trusted.to_str().expect("config path"),
    ]);
    assert!(activated.status.success(), "{}", stderr(&activated));
    let activated: Value = serde_json::from_str(&stdout(&activated)).expect("activate --json");
    assert_eq!(activated["changed"], true);
    assert_eq!(activated["profile"], "default");

    let deactivated = acpilot(&[
        "ext",
        "deactivate",
        "acpilot.night-flight",
        "--json",
        "--store",
        store_arg,
        "--config",
        trusted.to_str().expect("config path"),
    ]);
    assert!(deactivated.status.success(), "{}", stderr(&deactivated));
    let deactivated: Value =
        serde_json::from_str(&stdout(&deactivated)).expect("deactivate --json");
    assert_eq!(deactivated["changed"], true);

    let themes = acpilot(&[
        "ext",
        "themes",
        "--json",
        "--config",
        trusted.to_str().expect("config path"),
    ]);
    assert!(
        themes.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&themes),
        stderr(&themes)
    );
    let themes: Value = serde_json::from_str(&stdout(&themes)).expect("themes --json");
    let night = themes["themes"]
        .as_array()
        .expect("a theme list")
        .iter()
        .find(|theme| theme["id"] == "acpilot.night-flight")
        .expect("the built-in theme is listed");
    assert_eq!(night["ui"]["bg"], "#070d18");
    assert_eq!(night["built_in"], true);
}
