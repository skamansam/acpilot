#![cfg(unix)]

//! An imported theme reaches the screen.
//!
//! Installing a theme proves the files are well formed. These tests prove the
//! TUI reads them: each imports a theme, names it in a profile's `config.toml`,
//! launches the real client on a pty, and looks for the theme's colour in the
//! bytes the terminal was sent. A built-in colour is checked absent, so a
//! launch that quietly fell back cannot pass. One theme's syntax lives in a
//! file it names, and the file is opened to put that colour on screen.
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
/// A keyword colour that comes from the syntax file the theme names.
const KEYWORD: &str = "38;2;0;255;136";
/// The imported theme's border colour, which proves its interface table drew.
const IMPORTED_BORDER: &str = "38;2;255;0;102";
/// `#dbe9ff` as a truecolour background.
///
/// The editor paints its caret line with the theme's panel background. That is
/// the surface a client can colour itself. The window behind it belongs to the
/// terminal.
const LIGHT_PANEL: &str = "48;2;219;233;255";
/// The built-in paper panel, which the imported light variant must replace.
const BUILT_IN_LIGHT_PANEL: &str = "48;2;236;229;213";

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
    fs::create_dir_all(home.join("profiles/default")).expect("profile");
    fs::write(
        home.join("profiles/default/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");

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

    let seen = launch(&home, &workspace, None, "Acpilot");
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

/// A theme whose syntax colours live in a file it names.
///
/// The file is a bare JSON list of rules. Its keyword colour is the one the TUI
/// must be seen painting, not the accent it inherits from the interface table.
const NAMED_SYNTAX_THEME: &str = r##"{
  "name": "Hangar Named",
  "type": "dark",
  "colors": {
    "editor.background": "#101820",
    "editor.foreground": "#e6edf3",
    "focusBorder": "#ff0066"
  },
  "tokenColors": "./syntax.json"
}"##;

const NAMED_SYNTAX: &str = r##"[
  { "scope": "keyword", "settings": { "foreground": "#00ff88" } },
  { "scope": "comment", "settings": { "foreground": "#778899" } }
]"##;

#[test]
fn a_named_syntax_files_colour_reaches_the_tui() {
    let directory = tempfile::tempdir().expect("temp dir");
    let home = directory.path().join("home");
    let workspace = directory.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    let source = directory.path().join("hangar.json");
    fs::write(&source, NAMED_SYNTAX_THEME).expect("theme");
    fs::write(directory.path().join("syntax.json"), NAMED_SYNTAX).expect("syntax");
    fs::create_dir_all(home.join("profiles/default")).expect("profile");
    fs::write(
        home.join("profiles/default/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");

    let imported = Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(["ext", "import-theme", "--from"])
        .arg(&source)
        .args(["--id", "user.hangar-named", "--activate", "default"])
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

    let profile = home.join("profiles/default");
    fs::create_dir_all(&profile).expect("profile");
    fs::write(
        profile.join("config.toml"),
        "[preferences]\ntheme = \"user.hangar-named\"\n",
    )
    .expect("config");

    let file = workspace.join("main.rs");
    fs::write(&file, "fn main() {\n    // a note\n    let value = 1;\n}\n").expect("source");

    // The comment is one colour run, so its characters arrive together. The
    // status line does not: the daemon replaces it once the session connects.
    let seen = launch(&home, &workspace, Some(&file), "// a note");
    let screen = String::from_utf8_lossy(&seen);
    assert!(
        screen.contains(KEYWORD),
        "the keyword colour from the named syntax file was never drawn; the screen was:\n{}",
        screen.escape_debug()
    );
    assert!(
        screen.contains(IMPORTED_BORDER),
        "the launch did not draw the imported theme; the screen was:\n{}",
        screen.escape_debug()
    );
}

/// A Zed family whose dark variant has an accent of its own.
///
/// The light variant is present so the family installs under `<id>.<name>`, as
/// a real Zed file does. The test names the dark variant in the profile.
const ZED_FAMILY_THEME: &str = r##"{
  "$schema": "zed.dev/schema/themes/v0.2.0.json",
  "name": "Hangar Zed",
  "author": "A test",
  "themes": [
    {
      "name": "Hangar Zed Night",
      "appearance": "dark",
      "style": {
        "background": "#101820ff",
        "text": "#e6edf3ff",
        "accent": "#00ff88ff",
        "syntax": { "keyword": { "color": "#ff7b72ff" } }
      }
    },
    {
      "name": "Hangar Zed Day",
      "appearance": "light",
      "style": {
        "background": "#eaf2ffff",
        "text": "#1a2333ff",
        "panel.background": "#dbe9ffff",
        "accent": "#9a3412ff"
      }
    }
  ]
}"##;

#[test]
fn a_zed_variants_accent_reaches_the_tui() {
    let directory = tempfile::tempdir().expect("temp dir");
    let home = directory.path().join("home");
    let workspace = directory.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    let source = directory.path().join("hangar-zed.json");
    fs::write(&source, ZED_FAMILY_THEME).expect("theme");
    fs::create_dir_all(home.join("profiles/default")).expect("profile");
    fs::write(
        home.join("profiles/default/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");

    let imported = Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(["ext", "import-theme", "--from"])
        .arg(&source)
        .args(["--id", "user.hangar-zed", "--activate", "default"])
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

    // A family of two installs under `<id>.<name>`, so the dark half is named
    // in full. The profile directory comes from the import's activation.
    let profile = home.join("profiles/default");
    fs::create_dir_all(&profile).expect("profile");
    fs::write(
        profile.join("config.toml"),
        "[preferences]\ntheme = \"user.hangar-zed.hangar-zed-night\"\n",
    )
    .expect("config");

    let seen = launch(&home, &workspace, None, "Acpilot");
    let screen = String::from_utf8_lossy(&seen);
    assert!(
        screen.contains(ACCENT),
        "the Zed variant's accent was never drawn; the screen was:\n{}",
        screen.escape_debug()
    );
    assert!(
        !screen.contains(BUILT_IN_ACCENT),
        "the launch fell back to the built-in theme; the screen was:\n{}",
        screen.escape_debug()
    );
}

#[test]
fn a_zed_light_variant_paints_a_light_background() {
    let directory = tempfile::tempdir().expect("temp dir");
    let home = directory.path().join("home");
    let workspace = directory.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    let source = directory.path().join("hangar-zed.json");
    fs::write(&source, ZED_FAMILY_THEME).expect("theme");
    fs::create_dir_all(home.join("profiles/default")).expect("profile");
    fs::write(
        home.join("profiles/default/config.toml"),
        "schema_version = 1\n",
    )
    .expect("profile config");

    let imported = Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(["ext", "import-theme", "--from"])
        .arg(&source)
        .args(["--id", "user.hangar-zed", "--activate", "default"])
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

    let profile = home.join("profiles/default");
    fs::create_dir_all(&profile).expect("profile");
    fs::write(
        profile.join("config.toml"),
        "[preferences]\ntheme = \"user.hangar-zed.hangar-zed-day\"\n",
    )
    .expect("config");

    // A file has to be open for the editor to draw a caret line, and that row is
    // the one the theme's panel background fills.
    let file = workspace.join("main.rs");
    fs::write(&file, "fn main() {\n    // a note\n    let value = 1;\n}\n").expect("source");

    let seen = launch(&home, &workspace, Some(&file), "// a note");
    let screen = String::from_utf8_lossy(&seen);
    assert!(
        screen.contains(LIGHT_PANEL),
        "the light variant's panel background was never drawn; the screen was:\n{}",
        screen.escape_debug()
    );
    assert!(
        !screen.contains(BUILT_IN_LIGHT_PANEL),
        "the launch fell back to the built-in light theme; the screen was:\n{}",
        screen.escape_debug()
    );
}

/// Run `acpilot tui` on a pty and return what the screen was sent.
///
/// `file` is opened in the editor, which is how a syntax colour reaches the
/// screen. The launch leaves once `ready` has been drawn, so a slow file read
/// is a failure rather than a truncated screen.
fn launch(home: &Path, workspace: &Path, file: Option<&Path>, ready: &str) -> Vec<u8> {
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
    if let Some(file) = file {
        command.arg(file);
    }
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
            "the TUI never drew {ready:?} and did not quit on Ctrl-C; it printed:\n{:?}",
            String::from_utf8_lossy(&seen).escape_debug().to_string()
        );
        // Leave only once the launch has drawn. A key sent before raw mode is a
        // SIGINT to the terminal, not a key to the client.
        if quit_at.is_none() && String::from_utf8_lossy(&seen).contains(ready) {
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
