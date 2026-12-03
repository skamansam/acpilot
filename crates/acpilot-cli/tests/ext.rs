//! The `ext` verbs through the process boundary, because that is the interface
//! scripts and humans actually use.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("acpilot-cli-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.path.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, contents).expect("write file");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn acpilot(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(args)
        .output()
        .expect("run acpilot")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Run the CLI with one directory as the whole of Acpilot's state.
///
/// No `--store` and no `--config`: the point is what the default roots resolve
/// to when only `ACPILOT_HOME` names them.
fn acpilot_under(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acpilot"))
        .args(args)
        .env("ACPILOT_HOME", home)
        .env_remove("ACPILOT_PROFILE")
        .output()
        .expect("run acpilot")
}

fn install_server_pack(dir: &TempDir, version: &str, server: &str, command: &str) {
    dir.write(
        "extension.toml",
        &format!(
            "schema_version = 1\nid = \"acpilot.pack\"\nname = \"Pack\"\nversion = \"{version}\"\npublisher = \"acpilot\"\ndescription = \"Test pack.\"\n\n[[contributes]]\nkind = \"language_servers\"\npath = \"lsp.toml\"\n"
        ),
    );
    dir.write(
        "lsp.toml",
        &format!(
            "schema_version = 1\n\n[[servers]]\nid = \"{server}\"\nname = \"{server}\"\ncommand = \"{command}\"\nargs = []\nlanguages = [\"rust\"]\nroot_markers = [\"Cargo.toml\"]\n"
        ),
    );
}

/// Make `name` a profile. Activation requires one, and this is the file that
/// test looks for.
fn create_profile(root: &Path, name: &str) {
    let directory = root.join("profiles").join(name);
    fs::create_dir_all(&directory).expect("create profile");
    fs::write(directory.join("config.toml"), "schema_version = 1\n").expect("profile config");
}

#[test]
fn help_lists_the_ext_verbs() {
    let top = acpilot(&["--help"]);
    assert!(top.status.success());
    let top = text(&top);
    assert!(top.contains("ext"), "{top}");

    let ext = acpilot(&["ext", "--help"]);
    assert!(ext.status.success());
    let ext = text(&ext);
    for verb in ["add", "verify", "prune", "activate", "deactivate", "why"] {
        assert!(ext.contains(verb), "{verb} missing from:\n{ext}");
    }
}

#[test]
fn add_verify_activate_why_deactivate_round_trip() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    create_profile(config.path(), "work");

    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();

    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--store",
        store_arg,
    ]);
    assert!(added.status.success(), "{}", text(&added));
    assert!(text(&added).contains("linked acpilot.pack@1.0.0"));

    let verified = acpilot(&["ext", "verify", "--all", "--store", store_arg]);
    assert!(verified.status.success(), "{}", text(&verified));
    assert!(text(&verified).contains("ok      acpilot.pack@1.0.0"));
    assert!(text(&verified).contains("(linked)"), "{}", text(&verified));

    let before = acpilot(&[
        "ext",
        "why",
        "rust-analyzer",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(before.status.success(), "{}", text(&before));
    assert!(text(&before).contains("built-in acpilot.language-servers 1.0.0"));
    assert!(!text(&before).contains("acpilot.pack"), "{}", text(&before));

    let activated = acpilot(&[
        "ext",
        "activate",
        "acpilot.pack",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(activated.status.success(), "{}", text(&activated));
    assert!(text(&activated).contains("activated acpilot.pack in profile work"));

    let after = acpilot(&[
        "ext",
        "why",
        "rust-analyzer",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(after.status.success(), "{}", text(&after));
    let after = text(&after);
    assert!(after.contains("extension acpilot.pack 1.0.0"), "{after}");
    assert!(after.contains("pack-analyzer"), "{after}");
    assert!(after.contains("(wins)"), "{after}");

    let activation_file = config.path().join("profiles/work/extensions.toml");
    let contents = fs::read_to_string(&activation_file).expect("activation written");
    assert!(contents.contains("acpilot.pack"), "{contents}");

    let deactivated = acpilot(&[
        "ext",
        "deactivate",
        "acpilot.pack",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(deactivated.status.success(), "{}", text(&deactivated));

    let restored = acpilot(&[
        "ext",
        "why",
        "rust-analyzer",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(restored.status.success(), "{}", text(&restored));
    assert!(!text(&restored).contains("extension acpilot.pack"));
    assert!(text(&restored).contains("built-in acpilot.language-servers 1.0.0"));
}

#[test]
fn the_default_roots_follow_acpilot_home() {
    let home = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    create_profile(home.path(), "work");

    let added = acpilot_under(
        home.path(),
        &["ext", "add", "--from", source.path().to_str().unwrap()],
    );
    assert!(added.status.success(), "{}", text(&added));
    let record = home.path().join("extensions/acpilot.pack/1.0.0.sha256");
    assert!(
        record.is_file(),
        "the store did not follow ACPILOT_HOME: {}",
        text(&added)
    );
    let linked = fs::read_to_string(&record).expect("link record");
    assert!(
        linked.contains(source.path().to_str().unwrap()),
        "the link names the checkout: {linked}"
    );

    let activated = acpilot_under(
        home.path(),
        &["ext", "activate", "acpilot.pack", "--profile", "work"],
    );
    assert!(activated.status.success(), "{}", text(&activated));
    assert!(
        home.path().join("profiles/work/extensions.toml").is_file(),
        "the profile did not follow ACPILOT_HOME: {}",
        text(&activated)
    );

    // Reading resolves the same roots. The preset comes from the pack only if the
    // store and the activation file were both found under the one variable.
    let why = acpilot_under(
        home.path(),
        &["ext", "why", "rust-analyzer", "--profile", "work"],
    );
    assert!(why.status.success(), "{}", text(&why));
    assert!(
        text(&why).contains("extension acpilot.pack 1.0.0"),
        "{}",
        text(&why)
    );
}

#[test]
fn add_activates_in_the_same_command() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    create_profile(config.path(), "work");
    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();
    let json = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--activate",
        "work",
        "--json",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(json.status.success(), "{}", text(&json));
    let out = String::from_utf8_lossy(&json.stdout).into_owned();
    assert!(out.contains("\"activated_in\": \"work\""), "{out}");
    assert!(out.contains("\"status\": \"active\""), "{out}");

    // A second version, so the terminal lines are read on an install rather than
    // on the refusal that adding 1.0.0 twice would be.
    install_server_pack(&source, "1.1.0", "rust-analyzer", "pack-analyzer");
    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--activate",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(added.status.success(), "{}", text(&added));
    let out = text(&added);
    assert!(out.contains("linked acpilot.pack@1.1.0"), "{out}");
    assert!(
        out.contains("activated acpilot.pack in profile work"),
        "{out}"
    );
    assert!(!out.contains("approve it for a profile"), "{out}");

    let activation_file = config.path().join("profiles/work/extensions.toml");
    let contents = fs::read_to_string(&activation_file).expect("activation written");
    assert!(contents.contains("acpilot.pack"), "{contents}");

    let why = acpilot(&[
        "ext",
        "why",
        "rust-analyzer",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(why.status.success(), "{}", text(&why));
    assert!(text(&why).contains("pack-analyzer"), "{}", text(&why));
}

#[test]
fn edits_in_a_linked_checkout_apply_without_adding_it_again() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    create_profile(config.path(), "work");

    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();
    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--store",
        store_arg,
    ]);
    assert!(added.status.success(), "{}", text(&added));
    assert!(
        text(&added).contains("linked acpilot.pack@1.0.0"),
        "{}",
        text(&added)
    );

    // A link, not a copy: the bytes stay in the checkout.
    let version_dir = store.path().join("acpilot.pack/1.0.0");
    assert!(version_dir.is_dir());
    assert!(!version_dir.join("lsp.toml").exists());

    let activated = acpilot(&[
        "ext",
        "activate",
        "acpilot.pack",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(activated.status.success(), "{}", text(&activated));

    let lsp = source.path().join("lsp.toml");
    let before = fs::read_to_string(&lsp).unwrap();
    fs::write(&lsp, before.replace("pack-analyzer", "edited-analyzer")).unwrap();

    let why = acpilot(&[
        "ext",
        "why",
        "rust-analyzer",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(why.status.success(), "{}", text(&why));
    assert!(text(&why).contains("edited-analyzer"), "{}", text(&why));
}

#[test]
fn verify_reports_a_link_whose_checkout_is_gone() {
    let store = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    let store_arg = store.path().to_str().unwrap();

    assert!(
        acpilot(&[
            "ext",
            "add",
            "--from",
            source.path().to_str().unwrap(),
            "--store",
            store_arg
        ])
        .status
        .success()
    );

    fs::remove_dir_all(source.path()).unwrap();

    let verified = acpilot(&["ext", "verify", "--all", "--store", store_arg]);
    assert_eq!(verified.status.code(), Some(1), "{}", text(&verified));
    let verified = text(&verified);
    assert!(
        verified.contains("blocked acpilot.pack@1.0.0"),
        "{verified}"
    );
    assert!(verified.contains("gone"), "{verified}");
}

#[test]
fn verify_without_all_is_a_usage_error() {
    let store = TempDir::new();
    let output = acpilot(&["ext", "verify", "--store", store.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output));
    assert!(text(&output).contains("--all"));
}

#[test]
fn why_for_an_unknown_preset_is_not_found() {
    let store = TempDir::new();
    let config = TempDir::new();
    let output = acpilot(&[
        "ext",
        "why",
        "no-such-preset",
        "--profile",
        "work",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(3), "{}", text(&output));
}

#[test]
fn activating_a_blocked_extension_is_refused() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    create_profile(config.path(), "work");
    let store_arg = store.path().to_str().unwrap();
    assert!(
        acpilot(&[
            "ext",
            "add",
            "--from",
            source.path().to_str().unwrap(),
            "--store",
            store_arg
        ])
        .status
        .success()
    );

    fs::remove_dir_all(source.path()).unwrap();

    let output = acpilot(&[
        "ext",
        "activate",
        "acpilot.pack",
        "--profile",
        "work",
        "--store",
        store_arg,
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("cannot activate acpilot.pack"));
    assert!(!config.path().join("profiles/work/extensions.toml").exists());
}

#[test]
fn prune_reports_then_removes_superseded_versions() {
    let store = TempDir::new();
    let config = TempDir::new();
    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();

    for version in ["1.0.0", "1.1.0"] {
        let source = TempDir::new();
        install_server_pack(&source, version, "rust-analyzer", "pack-analyzer");
        let added = acpilot(&[
            "ext",
            "add",
            "--from",
            source.path().to_str().unwrap(),
            "--store",
            store_arg,
        ]);
        assert!(added.status.success(), "{}", text(&added));
    }

    let dry = acpilot(&[
        "ext",
        "prune",
        "--dry-run",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert!(dry.status.success(), "{}", text(&dry));
    assert!(text(&dry).contains("would remove acpilot.pack@1.0.0"));
    assert!(store.path().join("acpilot.pack/1.0.0").exists());

    let pruned = acpilot(&["ext", "prune", "--store", store_arg, "--config", config_arg]);
    assert!(pruned.status.success(), "{}", text(&pruned));
    assert!(text(&pruned).contains("removed acpilot.pack@1.0.0"));
    assert!(!store.path().join("acpilot.pack/1.0.0").exists());
    assert!(store.path().join("acpilot.pack/1.1.0").exists());
}

#[test]
fn prune_never_removes_the_only_installed_version() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    let store_arg = store.path().to_str().unwrap();
    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--store",
        store_arg,
    ]);
    assert!(added.status.success(), "{}", text(&added));

    let pruned = acpilot(&[
        "ext",
        "prune",
        "--store",
        store_arg,
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(pruned.status.success(), "{}", text(&pruned));
    assert!(text(&pruned).contains("nothing to prune"));
    assert!(store.path().join("acpilot.pack/1.0.0").exists());
}

const TMTHEME: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>name</key><string>Hangar</string>
  <key>settings</key>
  <array>
    <dict><key>settings</key><dict>
      <key>background</key><string>#0b0f14</string>
      <key>foreground</key><string>#e6edf3</string>
      <key>caret</key><string>#ffcc66</string>
      <key>gutterForeground</key><string>#7d8590</string>
      <key>lineHighlight</key><string>#161b22</string>
    </dict></dict>
    <dict><key>scope</key><string>comment</string><key>settings</key><dict><key>foreground</key><string>#151a1f</string></dict></dict>
    <dict><key>scope</key><string>keyword, storage</string><key>settings</key><dict><key>foreground</key><string>#ff7b72</string></dict></dict>
    <dict><key>scope</key><string>string</string><key>settings</key><dict><key>foreground</key><string>#a5d6ff</string></dict></dict>
  </array>
</dict>
</plist>
"#;

#[test]
fn import_theme_installs_a_converted_theme_with_warnings() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.tmTheme", TMTHEME);
    create_profile(config.path(), "work");
    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("hangar.tmTheme").to_str().unwrap(),
        "--id",
        "acpilot.hangar",
        "--store",
        store_arg,
        "--config",
        config_arg,
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let imported_text = text(&imported);
    assert!(
        imported_text.contains("installed acpilot.hangar@1.0.0"),
        "{imported_text}"
    );
    assert!(
        imported_text.contains("activated acpilot.hangar in profile work"),
        "{imported_text}"
    );
    assert!(imported_text.contains("warning:"), "{imported_text}");
    assert!(imported_text.contains("below AA"), "{imported_text}");

    let theme = fs::read_to_string(store.path().join("acpilot.hangar/1.0.0/theme.toml")).unwrap();
    assert!(
        theme.contains("extends = \"acpilot.night-flight\""),
        "{theme}"
    );
    assert!(theme.contains("appearance = \"dark\""), "{theme}");

    let verified = acpilot(&["ext", "verify", "--all", "--store", store_arg]);
    assert!(verified.status.success(), "{}", text(&verified));
    assert!(text(&verified).contains("ok      acpilot.hangar@1.0.0"));
}

const VSCODE_THEME: &str = r##"{
  // VS Code themes are JSON with comments and trailing commas.
  "name": "Hangar JSON",
  "type": "light",
  "colors": {
    "editor.background": "#fbf7ef",
    "editor.foreground": "#1a2333",
    "editorLineNumber.foreground": "#6b6357",
    "terminal.ansiRed": "#b42318",
  },
  "tokenColors": [
    { "scope": "comment", "settings": { "foreground": "#6b6357" } },
    { "scope": ["keyword", "storage"], "settings": { "foreground": "#9a3412" } },
  ],
}
"##;

#[test]
fn import_theme_reads_a_vs_code_json_theme() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.json", VSCODE_THEME);
    create_profile(config.path(), "work");
    let store_arg = store.path().to_str().unwrap();

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("hangar.json").to_str().unwrap(),
        "--id",
        "acpilot.hangar-json",
        "--store",
        store_arg,
        "--config",
        config.path().to_str().unwrap(),
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        text(&imported).contains("installed acpilot.hangar-json@1.0.0 as a light theme"),
        "{}",
        text(&imported)
    );

    let theme =
        fs::read_to_string(store.path().join("acpilot.hangar-json/1.0.0/theme.toml")).unwrap();
    assert!(theme.contains("extends = \"acpilot.paper\""), "{theme}");
    assert!(theme.contains("appearance = \"light\""), "{theme}");
}

#[test]
fn import_theme_refuses_a_file_that_is_neither_format() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("notes.txt", "no theme here\n");

    let refused = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("notes.txt").to_str().unwrap(),
        "--id",
        "acpilot.notes",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let refused_text = text(&refused);
    assert!(refused_text.contains("TextMate"), "{refused_text}");
    assert!(refused_text.contains("VS Code"), "{refused_text}");
}

const THEME_PACKAGE: &str = r##"{
  // VS Code writes comments and trailing commas in its own package files.
  "name": "hangar-themes",
  "contributes": {
    "themes": [
      { "label": "Hangar Night", "uiTheme": "vs-dark", "path": "./themes/night.json" },
      { "label": "Hangar Day", "uiTheme": "vs", "path": "./themes/day.json" },
    ],
  },
}"##;

const PACKAGE_NIGHT: &str = r##"{
  "name": "Hangar Night",
  "type": "dark",
  "colors": { "editor.background": "#0b0f14", "focusBorder": "#ffcc66" }
}"##;

const PACKAGE_DAY: &str = r##"{
  "name": "Hangar Day",
  "type": "light",
  "colors": { "editor.background": "#fbf7ef", "focusBorder": "#9a3412" }
}"##;

const SYNTAX_PACKAGE: &str = r##"{
  "name": "hangar-syntax-themes",
  "contributes": {
    "themes": [
      { "label": "Hangar Syntax", "uiTheme": "vs-dark", "path": "./themes/night.json" }
    ],
  },
}"##;

const SYNTAX_THEME: &str = r##"{
  // The rules live beside the theme, under a path the theme names.
  "name": "Hangar Syntax",
  "colors": { "editor.background": "#0b0f14", "focusBorder": "#ffcc66" },
  "tokenColors": "./night-syntax.tmTheme"
}"##;

#[test]
fn import_theme_follows_a_syntax_file_beside_the_theme() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("package.json", SYNTAX_PACKAGE);
    source.write("themes/night.json", SYNTAX_THEME);
    source.write("themes/night-syntax.tmTheme", TMTHEME);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar-syntax",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        !text(&imported).contains("could not be read"),
        "{}",
        text(&imported)
    );
    assert!(
        !text(&imported).contains("skipped"),
        "the syntax file is part of the theme it serves: {}",
        text(&imported)
    );

    let theme = fs::read_to_string(store.path().join("user.hangar-syntax/1.0.0/theme.toml"))
        .expect("the theme is installed");
    assert!(
        theme.contains("#151a1f"),
        "the comment colour from the file the theme names: {theme}"
    );
}

const NESTED_THEME: &str = r##"{
  "name": "Hangar Nested",
  "colors": { "editor.background": "#0b0f14", "focusBorder": "#ffcc66" },
  "tokenColors": "./syntax/first.json"
}"##;

const NESTED_FIRST: &str = r##"{
  // This file holds no rules of its own; it names the one that does.
  "tokenColors": "./second.json"
}"##;

#[test]
fn import_theme_follows_a_nested_syntax_file() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.json", NESTED_THEME);
    source.write("syntax/first.json", NESTED_FIRST);
    source.write("syntax/second.json", TMTHEME);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("hangar.json").to_str().unwrap(),
        "--id",
        "user.hangar-nested",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        !text(&imported).contains("could not be read"),
        "{}",
        text(&imported)
    );

    let theme = fs::read_to_string(store.path().join("user.hangar-nested/1.0.0/theme.toml"))
        .expect("the theme is installed");
    assert!(
        theme.contains("#151a1f"),
        "the comment colour from the file the named file names: {theme}"
    );
}

#[test]
fn import_theme_refuses_a_loop_of_syntax_files() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write(
        "hangar.json",
        r##"{
            "colors": { "editor.background": "#0b0f14" },
            "tokenColors": "./syntax.json"
        }"##,
    );
    source.write("syntax.json", r#"{ "tokenColors": "./syntax.json" }"#);

    let refused = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("hangar.json").to_str().unwrap(),
        "--id",
        "user.hangar-nested",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert!(text(&refused).contains("loop"), "{}", text(&refused));
    assert!(
        !store.path().join("user.hangar-nested").exists(),
        "nothing is installed when the chain does not resolve"
    );
}

#[test]
fn a_package_reports_the_theme_files_it_does_not_declare() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("package.json", SYNTAX_PACKAGE);
    source.write("themes/night.json", SYNTAX_THEME);
    source.write("themes/night-syntax.tmTheme", TMTHEME);
    source.write("themes/day.json", PACKAGE_DAY);
    source.write("README.md", "# Hangar\n");
    source.write("LICENSE.txt", "A test licence\n");
    source.write("icon.png", "not really a png\n");

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar-syntax",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("warning: skipped themes") && out.contains("day.json"),
        "{out}"
    );
    assert!(
        out.contains("a VS Code package imports the files its `contributes.themes` names"),
        "{out}"
    );
    assert!(!out.contains("night-syntax.tmTheme"), "{out}");
    assert!(!out.contains("package.json"), "{out}");
    for quiet in ["README.md", "LICENSE.txt", "icon.png"] {
        assert!(
            !out.contains(quiet),
            "a file that is not a theme is not a skipped import: {out}"
        );
    }
    assert!(
        !store.path().join("user.hangar-syntax.day").exists(),
        "an undeclared theme does not install: {out}"
    );
}

const ZED_FAMILY: &str = r##"{
  "$schema": "zed.dev/schema/themes/v0.2.0.json",
  "name": "Hangar",
  "author": "A test",
  "themes": [
    {
      "name": "Hangar Night",
      "appearance": "dark",
      "style": {
        "background": "#0b0f14ff",
        "text": "#e6edf3ff",
        "accent": "#ffcc66ff",
        "syntax": { "keyword": { "color": "#ff7b72ff" } }
      }
    },
    {
      "name": "Hangar Day",
      "appearance": "light",
      "style": {
        "background": "#fbf7ef",
        "text": "#1a2333",
        "syntax": { "keyword": { "color": "#9a3412" } }
      }
    }
  ]
}"##;

#[test]
fn import_theme_installs_every_variant_of_a_zed_family() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.json", ZED_FAMILY);
    create_profile(config.path(), "work");

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().join("hangar.json").to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("installed user.hangar.hangar-night@1.0.0 as a dark theme"),
        "{out}"
    );
    assert!(
        out.contains("installed user.hangar.hangar-day@1.0.0 as a light theme"),
        "{out}"
    );
    assert!(
        out.contains("activated user.hangar.hangar-night, user.hangar.hangar-day in profile work"),
        "{out}"
    );

    let night = fs::read_to_string(
        store
            .path()
            .join("user.hangar.hangar-night/1.0.0/theme.toml"),
    )
    .expect("the dark variant is installed");
    assert!(
        night.contains("extends = \"acpilot.night-flight\""),
        "{night}"
    );
    let day = fs::read_to_string(store.path().join("user.hangar.hangar-day/1.0.0/theme.toml"))
        .expect("the light variant is installed");
    assert!(day.contains("extends = \"acpilot.paper\""), "{day}");
}

#[test]
fn import_theme_installs_every_theme_a_folder_contributes() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("package.json", THEME_PACKAGE);
    source.write("themes/night.json", PACKAGE_NIGHT);
    source.write("themes/day.json", PACKAGE_DAY);
    create_profile(config.path(), "work");

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("installed user.hangar.hangar-night@1.0.0 as a dark theme"),
        "{out}"
    );
    assert!(
        out.contains("installed user.hangar.hangar-day@1.0.0 as a light theme"),
        "{out}"
    );
    assert!(
        out.contains("activated user.hangar.hangar-night, user.hangar.hangar-day in profile work"),
        "{out}"
    );

    for (id, base) in [
        ("user.hangar.hangar-night", "acpilot.night-flight"),
        ("user.hangar.hangar-day", "acpilot.paper"),
    ] {
        let theme = fs::read_to_string(store.path().join(id).join("1.0.0/theme.toml")).unwrap();
        assert!(
            theme.contains(&format!("extends = \"{base}\"")),
            "{id}: {theme}"
        );
    }

    let activation = fs::read_to_string(config.path().join("profiles/work/extensions.toml"))
        .expect("both themes were activated");
    assert!(
        activation.contains("user.hangar.hangar-night"),
        "{activation}"
    );
    assert!(
        activation.contains("user.hangar.hangar-day"),
        "{activation}"
    );
}

#[test]
fn a_folder_with_one_theme_keeps_the_id_it_was_given() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write(
        "package.json",
        r#"{"contributes": {"themes": [{"label": "Hangar", "path": "hangar.json"}]}}"#,
    );
    source.write("hangar.json", PACKAGE_NIGHT);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        text(&imported).contains("installed user.hangar@1.0.0 as a dark theme"),
        "{}",
        text(&imported)
    );
    assert!(store.path().join("user.hangar/1.0.0/theme.toml").is_file());
}

#[test]
fn a_folder_theme_takes_its_appearance_from_the_package_ui_theme() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write(
        "package.json",
        r#"{"contributes": {"themes": [
            {"label": "Hangar Day", "uiTheme": "vs", "path": "day.json"}
        ]}}"#,
    );
    // No `type`: only the package says this is a light theme, and it paints a
    // dark background, so the background alone would file it under night-flight.
    source.write(
        "day.json",
        r##"{
            "name": "Hangar Day",
            "colors": { "editor.background": "#0b0f14", "editor.foreground": "#e6edf3" }
        }"##,
    );

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar-day",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        text(&imported).contains("installed user.hangar-day@1.0.0 as a light theme"),
        "{}",
        text(&imported)
    );

    let theme = fs::read_to_string(store.path().join("user.hangar-day/1.0.0/theme.toml")).unwrap();
    assert!(theme.contains("extends = \"acpilot.paper\""), "{theme}");
}

const ZED_NIGHT_FILE: &str = r##"{
  "name": "Hangar Night",
  "themes": [
    {
      "name": "Hangar Night",
      "appearance": "dark",
      "style": { "background": "#0b0f14ff", "accent": "#ffcc66ff" }
    }
  ]
}"##;

const ZED_DAY_FILE: &str = r##"{
  "name": "Hangar Day",
  "themes": [
    {
      "name": "Hangar Day",
      "appearance": "light",
      "style": { "background": "#fbf7efff", "accent": "#9a3412ff" }
    }
  ]
}"##;

#[test]
fn import_theme_installs_every_theme_in_a_folder() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("themes/night.json", ZED_NIGHT_FILE);
    source.write("themes/day.json", ZED_DAY_FILE);
    create_profile(config.path(), "work");

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("installed user.hangar.night@1.0.0 as a dark theme"),
        "{out}"
    );
    assert!(
        out.contains("installed user.hangar.day@1.0.0 as a light theme"),
        "{out}"
    );
    assert!(
        out.contains("activated user.hangar.day, user.hangar.night in profile work"),
        "{out}"
    );
    assert!(
        store
            .path()
            .join("user.hangar.night/1.0.0/theme.toml")
            .is_file(),
        "the dark file is installed"
    );
    assert!(
        store
            .path()
            .join("user.hangar.day/1.0.0/theme.toml")
            .is_file(),
        "the light file is installed"
    );
}

#[test]
fn a_folder_imports_tmtheme_files_beside_json_themes() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("night.json", ZED_NIGHT_FILE);
    source.write("hangar.tmTheme", TMTHEME);
    create_profile(config.path(), "work");

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
        "--activate",
        "work",
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("installed user.hangar.hangar@1.0.0 as a dark theme"),
        "{out}"
    );
    assert!(
        out.contains("installed user.hangar.night@1.0.0 as a dark theme"),
        "{out}"
    );

    let theme = fs::read_to_string(store.path().join("user.hangar.hangar/1.0.0/theme.toml"))
        .expect("the TextMate file is installed");
    assert!(
        theme.contains("extends = \"acpilot.night-flight\""),
        "{theme}"
    );
}

#[test]
fn a_folder_does_not_import_a_file_another_theme_names_as_syntax() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("night.json", SYNTAX_THEME);
    source.write("night-syntax.tmTheme", TMTHEME);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("installed user.hangar@1.0.0 as a dark theme"),
        "{out}"
    );
    assert!(!out.contains("skipped"), "{out}");
    assert!(
        !store.path().join("user.hangar.night").exists(),
        "the syntax file is part of the theme that named it: {out}"
    );

    let theme = fs::read_to_string(store.path().join("user.hangar/1.0.0/theme.toml"))
        .expect("the theme is installed");
    assert!(
        theme.contains("#151a1f"),
        "the named file's syntax colours are in the one theme: {theme}"
    );
}

#[test]
fn a_folder_reports_the_files_it_does_not_import() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.json", ZED_NIGHT_FILE);
    source.write("README.md", "# Hangar\n");
    source.write(".hidden.json", ZED_NIGHT_FILE);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    let out = text(&imported);
    assert!(
        out.contains("warning: skipped README.md: a folder imports JSON and .tmTheme theme files"),
        "{out}"
    );
    assert!(!out.contains(".hidden.json"), "{out}");
    assert!(
        store.path().join("user.hangar/1.0.0/theme.toml").is_file(),
        "the hidden file was not counted as a second theme: {out}"
    );
}

#[test]
fn a_folder_with_one_theme_file_keeps_the_id_it_was_given() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("hangar.json", ZED_NIGHT_FILE);

    let imported = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(imported.status.success(), "{}", text(&imported));
    assert!(
        text(&imported).contains("installed user.hangar@1.0.0 as a dark theme"),
        "{}",
        text(&imported)
    );
    assert!(store.path().join("user.hangar/1.0.0/theme.toml").is_file());
}

#[test]
fn a_folder_with_a_broken_theme_installs_none_of_the_others() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    source.write("a-good.json", ZED_NIGHT_FILE);
    source.write(
        "z-broken.json",
        "{ \"name\": \"Broken\", \"colors\": { \"editor.background\": ",
    );

    let refused = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert!(
        text(&refused).contains("z-broken.json"),
        "the file that did not parse is named: {}",
        text(&refused)
    );
    let installed = fs::read_dir(store.path()).expect("read the store").count();
    assert_eq!(
        installed, 0,
        "a folder installs all of its themes or none of them"
    );
}

#[test]
fn activating_in_a_profile_that_is_not_there_is_refused() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();
    install_server_pack(&source, "1.0.0", "rust-analyzer", "pack-analyzer");
    let store_arg = store.path().to_str().unwrap();
    let config_arg = config.path().to_str().unwrap();

    let added = acpilot(&[
        "ext",
        "add",
        "--from",
        source.path().to_str().unwrap(),
        "--store",
        store_arg,
    ]);
    assert!(added.status.success(), "{}", text(&added));

    let refused = acpilot(&[
        "ext",
        "activate",
        "acpilot.pack",
        "--profile",
        "ghost",
        "--store",
        store_arg,
        "--config",
        config_arg,
    ]);
    assert_eq!(
        refused.status.code(),
        Some(3),
        "a profile that is not there is not found: {}",
        text(&refused)
    );
    let refused = text(&refused);
    assert!(
        refused.contains("acpilot profile new ghost"),
        "the fix is named: {refused}"
    );
    assert!(
        !config.path().join("profiles/ghost").exists(),
        "a refused activation writes nothing: {refused}"
    );
}

#[test]
fn a_folder_with_no_theme_files_is_refused() {
    let store = TempDir::new();
    let config = TempDir::new();
    let source = TempDir::new();

    let refused = acpilot(&[
        "ext",
        "import-theme",
        "--from",
        source.path().to_str().unwrap(),
        "--id",
        "user.hangar",
        "--store",
        store.path().to_str().unwrap(),
        "--config",
        config.path().to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert!(
        text(&refused).contains("no theme files"),
        "{}",
        text(&refused)
    );
}
