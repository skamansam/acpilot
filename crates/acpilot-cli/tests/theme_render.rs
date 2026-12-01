#![cfg(unix)]

//! An imported theme reaches the screen.
//!
//! Installing a theme proves the files are well formed. This test proves the TUI
//! reads them: it imports a VS Code folder, names the theme in a profile's
//! `config.toml`, launches the real client on a pty, and looks for the theme's
//! accent in the bytes the terminal was sent. The built-in accent is checked
//! absent, so a launch that quietly fell back cannot pass.
//!
//! Unix only, for the same reason `portable.rs` is. A pty is how this test fakes
//! a terminal, and Windows has no `openpty` this workspace can reach.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// Long enough for a loaded runner, short enough that a disagreement fails
/// rather than hanging the suite.
const WATCHDOG: Duration = Duration::from_secs(20);

/// `#00ff88` as a truecolour foreground. The surrounding escape is not matched
/// whole, because the terminal is sent one SGR with the background beside it.
const ACCENT: &str = "38;2;0;255;136";
/// The built-in night-flight accent, which the imported theme must replace.
const BUILT_IN_ACCENT: &str = "38;2;247;198;92";

const PACKAGE: &str = r##"{
  "name": "hangar-themes",
  "contributes": {
    "themes": [
      { "label": "Hangar Night", "path": "./themes/hangar.json" },
    ],
  },
}"##;

const THEME: &str = r##"{
  "name": "Hangar Night",
  "type": "dark",
  "colors": {
    "editor.background": "#101820",
    "editor.foreground": "#e6edf3",
    "sideBar.background": "#182430",
    "focusBorder": "#00ff88"
  },
  "tokenColors": [
    { "scope": "keyword", "settings": { "foreground": "#ff7b72" } },
  ],
}"##;

#[test]
fn an_imported_vs_code_theme_reaches_the_tui() {
    let directory = tempfile::tempdir().expect("temp dir");
    let home = directory.path().join("home");
    let workspace = directory.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    let package = directory.path().join("hangar-themes");
    fs::create_dir_all(package.join("themes")).expect("package");
    fs::write(package.join("package.json"), PACKAGE).expect("package.json");
    fs::write(package.join("themes/hangar.json"), THEME).expect("theme");

    let imported = Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(["ext", "import-theme", "--from"])
        .arg(&package)
        .args(["--id", "user.hangar", "--activate", "default"])
        .env("ACPILOT_HOME", &home)
        .env_remove("ACPILOT_PROFILE")
        .output()
        .expect("run the import");
    assert!(
        imported.status.success(),
        "{}{}",
        String::from_utf8_lossy(&imported.stdout),
        String::from_utf8_lossy(&imported.stderr)
    );

    // The TUI reads the profile's settings, so the imported theme has to be named
    // there. The import created the profile directory and its activation file.
    let profile = home.join("profiles/default");
    fs::create_dir_all(&profile).expect("profile");
    fs::write(
        profile.join("config.toml"),
        "[preferences]\ntheme = \"user.hangar\"\n",
    )
    .expect("config");

    let seen = launch(&home, &workspace);
    let screen = String::from_utf8_lossy(&seen);
    assert!(
        screen.contains(ACCENT),
        "the imported accent was never drawn; the screen was:\n{}",
        screen.escape_debug()
    );
    // The status line names the theme too, but a daemon that connects during the
    // launch replaces it with its own message. The accent is the durable proof of
    // which palette was drawn.
    assert!(
        !screen.contains(BUILT_IN_ACCENT),
        "the launch fell back to the built-in theme; the screen was:\n{}",
        screen.escape_debug()
    );
}

/// Run `acpilot tui` on a pty and return what the screen was sent.
fn launch(home: &Path, workspace: &Path) -> Vec<u8> {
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
    command.env("ACPILOT_HOME", home);
    command.env("HOME", home.join("unused-home"));
    command.env("TERM", "xterm-256color");
    // A daemon or profile named by the machine's own environment would make this
    // test about that machine rather than about the profile it built.
    for name in [
        "ACPILOT_PROFILE",
        "ACPILOT_API_URL",
        "ACPILOT_TOKEN",
        "ACPILOT_DAEMON",
    ] {
        command.env_remove(name);
    }

    let mut child = pair.slave.spawn_command(command).expect("the TUI launches");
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
        // Leave only once the launch has drawn. A key sent before raw mode is a
        // SIGINT to the terminal, not a key to the client.
        if quit_at.is_none() && String::from_utf8_lossy(&seen).contains("Acpilot") {
            quit_at = Some(Instant::now() + Duration::from_millis(300));
        }
        if quit_at.is_some_and(|at| Instant::now() >= at) {
            // Ctrl-C is the default keymap's quit chord. Repeated, because the
            // first press can close the opening panel instead of leaving.
            let _ = writer.write_all(b"\x03");
            let _ = writer.flush();
            quit_at = Some(Instant::now() + Duration::from_millis(300));
        }
        if let Ok(chunk) = inbox.recv_timeout(Duration::from_millis(50)) {
            seen.extend_from_slice(&chunk);
        }
    }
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
