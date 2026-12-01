#![cfg(unix)]

//! A portable install: one directory, and nothing written outside it.
//!
//! This test runs the real TUI on a real pty rather than calling the resolver,
//! because a launch is what resolves the theme, the profile and the layout file.
//! The client gets one `ACPILOT_HOME`. `HOME` and every `XDG_*` directory point
//! at a second tree, and a file in that tree is a write a portable install cannot
//! have.
//!
//! Unix only, for the same reason `terminal_colours` is. A pty is how this test
//! fakes a terminal, and Windows has no `openpty` this workspace can reach.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// Long enough for a loaded runner, short enough that a disagreement fails rather
/// than hanging the suite.
const WATCHDOG: Duration = Duration::from_secs(20);

#[test]
fn the_tui_writes_nothing_outside_its_portable_directory() {
    let directory = tempfile::tempdir().expect("temp dir");
    let portable = directory.path().join("acpilot");
    let workspace = portable.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let elsewhere = directory.path().join("elsewhere");
    for name in ["home", "data", "config", "cache", "state", "run", "tmp"] {
        fs::create_dir_all(elsewhere.join(name)).expect("an outside directory");
    }

    let before = tree(&elsewhere);
    let seen = launch(&portable, &workspace, &elsewhere);
    let printed = String::from_utf8_lossy(&seen).to_lowercase();
    assert!(
        printed.contains("acpilot"),
        "the TUI never drew; it printed:\n{printed:?}"
    );

    let after = tree(&elsewhere);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "a launch wrote outside ACPILOT_HOME:\n{}",
        describe(&after)
    );
    for (path, contents) in &before {
        assert_eq!(
            Some(contents),
            after.get(path),
            "a launch changed {} outside ACPILOT_HOME",
            path.display()
        );
    }

    // The launch has to have written something. Otherwise the empty tree outside
    // is a launch that did nothing, not one that kept to its directory.
    assert!(
        portable.join("profiles/default/config.toml").is_file(),
        "the launch wrote no profile, so there is nothing to account for:\n{}",
        describe(&tree(&portable))
    );
    assert!(
        portable.join("profiles/default/profile.sqlite").is_file(),
        "the launch wrote no session store:\n{}",
        describe(&tree(&portable))
    );
}

/// Run `acpilot tui` on a pty with the whole environment inside two directories,
/// and return what the screen was sent.
fn launch(portable: &Path, workspace: &Path, elsewhere: &Path) -> Vec<u8> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("a pty");

    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_acpilot"));
    command.arg("tui");
    command.cwd(workspace);
    command.env("ACPILOT_HOME", portable);
    // The defaults a portable install must not fall back to: a home directory and
    // each XDG root, all outside. A write to any of them shows up as a new file.
    command.env("HOME", elsewhere.join("home"));
    command.env("XDG_DATA_HOME", elsewhere.join("data"));
    command.env("XDG_CONFIG_HOME", elsewhere.join("config"));
    command.env("XDG_CACHE_HOME", elsewhere.join("cache"));
    command.env("XDG_STATE_HOME", elsewhere.join("state"));
    command.env("XDG_RUNTIME_DIR", elsewhere.join("run"));
    command.env("TMPDIR", elsewhere.join("tmp"));
    command.env("TERM", "xterm-256color");
    // A daemon or profile named by the machine's own environment would make this
    // test about that machine rather than about the directory it built.
    for name in [
        "ACPILOT_PROFILE",
        "ACPILOT_API_URL",
        "ACPILOT_TOKEN",
        "ACPILOT_DAEMON",
    ] {
        command.env_remove(name);
    }

    let mut child = pair.slave.spawn_command(command).expect("the TUI starts");
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .expect("a reader on the master side");
    let mut writer = pair
        .master
        .take_writer()
        .expect("a writer on the master side");

    // Drain the screen on a thread of its own. A pty whose output nobody reads
    // blocks the client mid-draw, and that turns a failure into a hang.
    let (sender, inbox) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(read) = reader.read(&mut chunk) {
            if read == 0 || sender.send(chunk[..read].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut seen = Vec::new();
    let deadline = Instant::now() + WATCHDOG;
    let mut quit_at: Option<Instant> = None;
    let mut status = None;
    loop {
        if status.is_none() {
            status = child.try_wait().expect("ask whether the TUI exited");
        }
        if status.is_some() {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            !left.is_zero(),
            "the TUI did not quit on Ctrl-C; it printed:\n{:?}",
            String::from_utf8_lossy(&seen).escape_debug().to_string()
        );
        // Leave only once the launch has drawn and written its profile. A key sent
        // before raw mode is a SIGINT to the terminal, not a key to the client.
        // A quit that lands first would prove an empty directory.
        if quit_at.is_none()
            && String::from_utf8_lossy(&seen).contains("Acpilot")
            && portable.join("profiles/default/config.toml").is_file()
        {
            quit_at = Some(Instant::now() + Duration::from_millis(300));
        }
        if quit_at.is_some_and(|at| Instant::now() >= at) {
            // Ctrl-C is the default keymap's quit chord. Repeated, because the first
            // press can close the opening panel instead of leaving.
            let _ = writer.write_all(b"\x03");
            let _ = writer.flush();
            quit_at = Some(Instant::now() + Duration::from_millis(300));
        }
        if let Ok(chunk) = inbox.recv_timeout(Duration::from_millis(50)) {
            seen.extend_from_slice(&chunk);
        }
    }
    // Whatever the thread was holding when the child exited.
    while let Ok(chunk) = inbox.recv_timeout(Duration::from_millis(50)) {
        seen.extend_from_slice(&chunk);
    }

    let status = status.expect("the loop only ends on an exit");
    assert!(
        status.success(),
        "the TUI exited {}:\n{:?}",
        status.exit_code(),
        String::from_utf8_lossy(&seen).escape_debug().to_string()
    );
    seen
}

/// Every path under `root`, and every file's bytes.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

fn walk(root: &Path, directory: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(directory).expect("read a directory") {
        let entry = entry.expect("an entry");
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .expect("inside the tree")
            .to_path_buf();
        if path.is_dir() {
            found.insert(relative, Vec::new());
            walk(root, &path, found);
        } else {
            found.insert(relative, fs::read(&path).expect("read a file"));
        }
    }
}

/// The tree as paths with their lengths, for a failure that names what appeared.
fn describe(tree: &BTreeMap<PathBuf, Vec<u8>>) -> String {
    tree.iter()
        .map(|(path, contents)| format!("{} ({} bytes)", path.display(), contents.len()))
        .collect::<Vec<_>>()
        .join("\n")
}
