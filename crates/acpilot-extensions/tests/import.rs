//! Theme import: what maps, what is inherited, and what the importer refuses.
//!
//! A TextMate plist and a VS Code JSON theme differ only in where their colours
//! are written, so the same expectations hold for both.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use acpilot_extensions::builtin;
use acpilot_extensions::loader::load_dir;
use acpilot_extensions::manifest::Manifest;
use acpilot_extensions::theme::{SyntaxToken, Theme, UiToken};
use acpilot_extensions::theme_import::{
    ThemeFormat, VscodeSources, from_tmtheme, from_vscode, from_vscode_with_hint,
    from_vscode_with_sources, from_zed, syntax_reference, theme_format, token_colors_reference,
    vscode_theme_entries,
};
use acpilot_extensions::{Registry, ThemeAppearance};

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("acpilot-tm-{}-{n}", std::process::id()));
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
        fs::write(path, contents).expect("write");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn theme(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>name</key><string>Hangar</string>
  <key>settings</key>
  <array>
    <dict>
      <key>settings</key>
      <dict>
        <key>background</key><string>{background}</string>
        <key>foreground</key><string>#e6edf3</string>
        <key>caret</key><string>#ffcc66</string>
        <key>gutterForeground</key><string>#7d8590</string>
        <key>lineHighlight</key><string>#161b22</string>
      </dict>
    </dict>
    {body}
  </array>
</dict>
</plist>
"#,
        background = "#0b0f14"
    )
}

const RULES: &str = r#"
    <dict><key>scope</key><string>comment</string><key>settings</key><dict><key>foreground</key><string>#8b949e</string></dict></dict>
    <dict><key>scope</key><string>keyword, storage</string><key>settings</key><dict><key>foreground</key><string>#ff7b72</string></dict></dict>
    <dict><key>scope</key><string>string</string><key>settings</key><dict><key>foreground</key><string>#a5d6ff</string></dict></dict>
    <dict><key>scope</key><string>entity.name.function</string><key>settings</key><dict><key>foreground</key><string>#d2a8ff</string></dict></dict>
    <dict><key>scope</key><string>constant.numeric</string><key>settings</key><dict><key>foreground</key><string>#79c0ff</string></dict></dict>
"#;

#[test]
fn imports_a_dark_theme_and_inherits_the_rest() {
    let imported = from_tmtheme("acpilot.hangar", "1.0.0", &theme(RULES)).expect("imports");

    assert_eq!(imported.id, "acpilot.hangar");
    assert_eq!(imported.name, "Hangar");
    assert_eq!(imported.appearance, ThemeAppearance::Dark);

    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("theme is valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.night-flight"));
    assert_eq!(
        parsed.ui.get(&UiToken::Accent).unwrap().to_string(),
        "#ffcc66"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Comment)
            .unwrap()
            .to_string(),
        "#8b949e"
    );

    let manifest = Manifest::parse("extension.toml", &imported.manifest_toml).expect("valid");
    assert_eq!(manifest.id, "acpilot.hangar");
    assert_eq!(manifest.publisher, "acpilot");
    assert_eq!(manifest.version, "1.0.0");
    assert_eq!(manifest.contributes.len(), 1);
    assert_eq!(manifest.contributes[0].path, "theme.toml");
}

#[test]
fn the_imported_theme_resolves_against_the_built_in_base() {
    let imported = from_tmtheme("acpilot.hangar", "1.0.0", &theme(RULES)).expect("imports");

    let dir = TempDir::new();
    dir.write("extension.toml", &imported.manifest_toml);
    dir.write("theme.toml", &imported.theme_toml);
    let extension = load_dir(dir.path()).expect("generated extension loads");

    let mut extensions = builtin::load_all().expect("built-ins load");
    extensions.push(extension);
    let registry = Registry::new(extensions).expect("no collisions");

    let resolved = registry.theme("acpilot.hangar").expect("theme registered");
    assert_eq!(resolved.appearance, ThemeAppearance::Dark);
    assert!(!resolved.built_in);
    assert_eq!(resolved.extension_id, "acpilot.hangar");
    assert_eq!(
        resolved
            .palette
            .syntax(SyntaxToken::Punctuation)
            .unwrap()
            .to_string(),
        "#97a5b8",
        "punctuation was not in the file, so it comes from night-flight"
    );
    assert_eq!(
        resolved.palette.ui(UiToken::Text).unwrap().to_string(),
        "#e6edf3"
    );
}

#[test]
fn a_light_background_inherits_the_paper_theme() {
    let mut body = theme(RULES);
    body = body
        .replace("#0b0f14", "#fbf7ef")
        .replace("#e6edf3", "#1a2333");
    let imported = from_tmtheme("acpilot.daylight", "1.0.0", &body).expect("imports");

    assert_eq!(imported.appearance, ThemeAppearance::Light);
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.paper"));
}

#[test]
fn later_scope_rules_win() {
    let body = r#"
    <dict><key>scope</key><string>comment</string><key>settings</key><dict><key>foreground</key><string>#8b949e</string></dict></dict>
    <dict><key>scope</key><string>comment.line</string><key>settings</key><dict><key>foreground</key><string>#aaaaaa</string></dict></dict>
"#;
    let imported = from_tmtheme("acpilot.hangar", "1.0.0", &theme(body)).expect("imports");
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Comment)
            .unwrap()
            .to_string(),
        "#aaaaaa"
    );
}

#[test]
fn short_and_alpha_colours_are_understood() {
    let body = r#"
    <dict><key>scope</key><string>string</string><key>settings</key><dict><key>foreground</key><string>#ABC</string></dict></dict>
    <dict><key>scope</key><string>keyword</string><key>settings</key><dict><key>foreground</key><string>#ff7b7280</string></dict></dict>
"#;
    let imported = from_tmtheme("acpilot.hangar", "1.0.0", &theme(body)).expect("imports");
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(
        parsed.syntax.get(&SyntaxToken::String).unwrap().to_string(),
        "#aabbcc"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Keyword)
            .unwrap()
            .to_string(),
        "#ff7b72"
    );
    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("alpha")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_below_aa_pair_is_reported_not_hidden() {
    let body = r#"
    <dict><key>scope</key><string>comment</string><key>settings</key><dict><key>foreground</key><string>#151a1f</string></dict></dict>
"#;
    let imported = from_tmtheme("acpilot.hangar", "1.0.0", &theme(body)).expect("imports");
    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("comment on bg") && warning.contains("below AA")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_built_in_id_is_refused() {
    let error = from_tmtheme("acpilot.night-flight", "1.0.0", &theme(RULES))
        .expect_err("built-in ids are reserved");
    assert!(error.to_string().contains("built-in"), "{error}");
}

#[test]
fn a_bare_id_is_refused() {
    let error = from_tmtheme("hangar", "1.0.0", &theme(RULES)).expect_err("must be namespaced");
    assert!(error.to_string().contains("publisher.name"), "{error}");
}

const VSCODE: &str = r##"{
  // VS Code accepts comments, and its themes use them.
  "$schema": "vscode://schemas/color-theme",
  "name": "Hangar Night",
  "type": "dark",
  "colors": {
    "editor.background": "#0b0f14",
    "editor.foreground": "#e6edf3",
    "editorLineNumber.foreground": "#7d8590",
    "sideBar.background": "#121a24",
    "focusBorder": "#ffcc66",
    "activityBarBadge.background": "#4fc1ff",
    "editorGroup.border": "#1f2937",
    "terminal.ansiGreen": "#3fb950",
    "terminal.ansiYellow": "#d29922",
    "terminal.ansiRed": "#f85149",
    "editorWidget.background": "#161b22",
  },
  "tokenColors": [
    { "scope": "comment", "settings": { "foreground": "#8b949e" } },
    { "scope": ["keyword", "storage"], "settings": { "foreground": "#ff7b72" } },
    { "scope": "entity.name.function", "settings": { "foreground": "#d2a8ff" } },
  ],
}
"##;

#[test]
fn a_vs_code_theme_maps_its_colours_and_scopes() {
    let imported = from_vscode("acpilot.hangar-night", "1.0.0", VSCODE).expect("imports");

    assert_eq!(imported.name, "Hangar Night");
    assert_eq!(imported.appearance, ThemeAppearance::Dark);
    assert!(
        imported.manifest_toml.contains("VS Code theme"),
        "{}",
        imported.manifest_toml
    );

    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.night-flight"));
    assert_eq!(parsed.ui.get(&UiToken::Bg).unwrap().to_string(), "#0b0f14");
    assert_eq!(
        parsed.ui.get(&UiToken::BgPanel).unwrap().to_string(),
        "#121a24"
    );
    assert_eq!(
        parsed.ui.get(&UiToken::Accent).unwrap().to_string(),
        "#ffcc66"
    );
    assert_eq!(
        parsed.ui.get(&UiToken::AccentHigh).unwrap().to_string(),
        "#4fc1ff"
    );
    assert_eq!(
        parsed.ui.get(&UiToken::Border).unwrap().to_string(),
        "#1f2937"
    );
    assert_eq!(
        parsed.ui.get(&UiToken::Danger).unwrap().to_string(),
        "#f85149"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Comment)
            .unwrap()
            .to_string(),
        "#8b949e"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Keyword)
            .unwrap()
            .to_string(),
        "#ff7b72",
        "an array scope fills every token it names"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Function)
            .unwrap()
            .to_string(),
        "#d2a8ff"
    );
}

#[test]
fn a_vs_code_light_theme_is_light_because_it_says_so() {
    let text = VSCODE
        .replace(r#""type": "dark""#, r#""type": "light""#)
        .replace("#0b0f14", "#0c0c0c");
    let imported = from_vscode("acpilot.hangar-day", "1.0.0", &text).expect("imports");

    assert_eq!(imported.appearance, ThemeAppearance::Light);
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.paper"));
}

#[test]
fn a_vs_code_theme_without_a_type_reads_its_background() {
    let text = r##"{
        "name": "Hangar Day",
        "colors": { "editor.background": "#fbf7ef", "editor.foreground": "#1a2333" }
    }"##;
    let imported = from_vscode("acpilot.hangar-day", "1.0.0", text).expect("imports");

    assert_eq!(imported.appearance, ThemeAppearance::Light);
    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("no `tokenColors`")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_package_ui_theme_decides_when_the_file_is_silent() {
    let text = r##"{
        "name": "Hangar Day",
        "colors": { "editor.background": "#0b0f14", "editor.foreground": "#e6edf3" }
    }"##;
    let imported =
        from_vscode_with_hint("acpilot.hangar-day", "1.0.0", text, Some("vs")).expect("imports");

    assert_eq!(
        imported.appearance,
        ThemeAppearance::Light,
        "the package says light, so the dark background does not decide"
    );
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.paper"));
}

#[test]
fn the_files_type_wins_over_the_packages_ui_theme() {
    let text = r##"{
        "type": "dark",
        "colors": { "editor.background": "#0b0f14" }
    }"##;
    let imported =
        from_vscode_with_hint("acpilot.hangar", "1.0.0", text, Some("vs")).expect("imports");

    assert_eq!(imported.appearance, ThemeAppearance::Dark);
    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("uiTheme") && warning.contains("dark")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_ui_theme_that_names_no_appearance_leaves_the_background_to_decide() {
    let text = r##"{
        "colors": { "editor.background": "#fbf7ef" }
    }"##;
    let imported = from_vscode_with_hint("acpilot.hangar-day", "1.0.0", text, Some("solarized"))
        .expect("imports");

    assert_eq!(imported.appearance, ThemeAppearance::Light);
    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("`uiTheme` is \"solarized\"")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_vs_code_theme_naming_a_file_for_token_colors_inherits_syntax() {
    let text = r##"{
        "type": "dark",
        "colors": { "editor.background": "#0b0f14" },
        "tokenColors": "./base-color-theme.json"
    }"##;
    let imported = from_vscode("acpilot.hangar", "1.0.0", text).expect("imports");

    assert!(
        imported
            .warnings
            .iter()
            .any(|warning| warning.contains("could not be read")
                && warning.contains("base-color-theme.json")),
        "{:?}",
        imported.warnings
    );
    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert!(parsed.syntax.is_empty());
}

const NAMED_SYNTAX: &str = r##"{
  // A syntax list that a theme names instead of carrying.
  "tokenColors": [
    { "scope": "comment", "settings": { "foreground": "#8b949e" } },
    { "scope": ["keyword", "storage"], "settings": { "foreground": "#ff7b72" } },
  ],
}"##;

#[test]
fn a_vs_code_theme_follows_the_syntax_file_it_names() {
    let text = r##"{
        "type": "dark",
        "colors": { "editor.background": "#0b0f14" },
        "tokenColors": "./syntax.json"
    }"##;
    let imported = from_vscode_with_sources(
        "acpilot.hangar",
        "1.0.0",
        text,
        VscodeSources {
            ui_theme: None,
            syntax: Some(NAMED_SYNTAX),
        },
    )
    .expect("imports");

    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Comment)
            .expect("the named file's comment rule")
            .to_string(),
        "#8b949e"
    );
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Keyword)
            .expect("the named file's keyword rule")
            .to_string(),
        "#ff7b72",
        "the named file's rules are read like an inline list"
    );
}

#[test]
fn a_named_syntax_file_may_be_a_textmate_theme() {
    let text = r##"{
        "type": "dark",
        "colors": { "editor.background": "#0b0f14" },
        "tokenColors": "./base.tmTheme"
    }"##;
    let syntax = theme(RULES);
    let imported = from_vscode_with_sources(
        "acpilot.hangar",
        "1.0.0",
        text,
        VscodeSources {
            ui_theme: None,
            syntax: Some(&syntax),
        },
    )
    .expect("imports");

    let parsed = Theme::parse("theme.toml", &imported.theme_toml).expect("valid");
    assert_eq!(
        parsed
            .syntax
            .get(&SyntaxToken::Comment)
            .expect("the named theme's comment rule")
            .to_string(),
        "#8b949e"
    );
    assert!(
        !parsed.ui.contains_key(&UiToken::Accent),
        "the named theme's globals do not become this theme's interface colours"
    );
}

#[test]
fn a_named_syntax_file_that_is_not_syntax_is_refused() {
    let text = r##"{
        "colors": { "editor.background": "#0b0f14" },
        "tokenColors": "./syntax.json"
    }"##;
    let error = from_vscode_with_sources(
        "acpilot.hangar",
        "1.0.0",
        text,
        VscodeSources {
            ui_theme: None,
            syntax: Some("no syntax here\n"),
        },
    )
    .expect_err("a named file that is here and wrong is refused");

    assert!(error.to_string().contains("syntax.json"), "{error}");
}

#[test]
fn a_syntax_reference_comes_back_without_its_leading_dot() {
    let reference = token_colors_reference(r#"{"tokenColors": "./themes/base.json"}"#)
        .expect("the theme is read");
    assert_eq!(reference.as_deref(), Some("themes/base.json"));

    assert!(
        token_colors_reference(r#"{"tokenColors": []}"#)
            .expect("the theme is read")
            .is_none(),
        "an inline list names no file"
    );
}

const NESTED_SYNTAX: &str = r##"{
  // A syntax file that names the file that holds its rules.
  "tokenColors": "./deeper/syntax.json",
}"##;

#[test]
fn a_syntax_reference_comes_from_any_document_that_names_one() {
    assert_eq!(
        syntax_reference(NESTED_SYNTAX).as_deref(),
        Some("deeper/syntax.json"),
        "a named path loses its leading ./"
    );
    assert_eq!(
        syntax_reference(NAMED_SYNTAX),
        None,
        "a file that holds the rules names nothing"
    );
    assert_eq!(
        syntax_reference(&theme(RULES)),
        None,
        "a TextMate theme holds its rules"
    );
}

#[test]
fn a_document_is_read_as_the_format_it_is() {
    assert_eq!(
        theme_format(&theme(RULES)).expect("text is not JSON"),
        Some(ThemeFormat::TextMate)
    );
    assert_eq!(
        theme_format(VSCODE).expect("VS Code is JSON"),
        Some(ThemeFormat::VsCode)
    );
    assert_eq!(
        theme_format(ZED).expect("Zed is JSON"),
        Some(ThemeFormat::Zed)
    );
    assert_eq!(
        theme_format("no theme here\n").expect("a note opens nothing"),
        None,
        "a note is not a theme"
    );
    assert!(
        theme_format("{\n  broken").is_err(),
        "a document that opens as JSON and does not parse keeps its error"
    );
}

const ZED: &str = r##"{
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
        "text.muted": "#7d8590ff",
        "panel.background": "#121a24ff",
        "border": "#1f2937ff",
        "accent": "#ffcc66ff",
        "text.accent": "#4fc1ffff",
        "success": "#3fb950ff",
        "warning": "#d29922ff",
        "error": "#f85149ff",
        "syntax": {
          "comment": { "color": "#8b949eff", "font_style": "italic" },
          "keyword": { "color": "#ff7b72ff" },
          "string": { "color": "#a5d6ff" },
          "punctuation.bracket": { "color": "#97a5b8ff" },
          "unknown.thing": { "color": "#ffffff" },
        },
      },
    },
    {
      "name": "Hangar Day",
      "appearance": "light",
      "style": {
        "background": "#fbf7ef",
        "text": "#1a2333",
        "syntax": { "comment": { "color": "#6b6357" } },
      },
    },
  ],
}"##;

#[test]
fn a_zed_family_imports_one_theme_per_variant() {
    let imported = from_zed("acpilot.hangar", "1.0.0", ZED).expect("the family imports");

    assert_eq!(imported.len(), 2, "a family is two themes");
    assert_eq!(imported[0].id, "acpilot.hangar.hangar-night");
    assert_eq!(imported[0].name, "Hangar Night");
    assert_eq!(imported[0].appearance, ThemeAppearance::Dark);
    assert!(imported[0].manifest_toml.contains("Zed theme"));
    assert_eq!(imported[1].id, "acpilot.hangar.hangar-day");
    assert_eq!(imported[1].appearance, ThemeAppearance::Light);
    assert!(
        !imported[0]
            .warnings
            .iter()
            .any(|warning| warning.contains("alpha")),
        "a #rrggbbaa colour with an opaque alpha loses nothing: {:?}",
        imported[0].warnings
    );

    let dark = Theme::parse("theme.toml", &imported[0].theme_toml).expect("valid");
    assert_eq!(dark.extends.as_deref(), Some("acpilot.night-flight"));
    assert_eq!(dark.ui.get(&UiToken::Bg).unwrap().to_string(), "#0b0f14");
    assert_eq!(
        dark.ui.get(&UiToken::TextMuted).unwrap().to_string(),
        "#7d8590"
    );
    assert_eq!(
        dark.ui.get(&UiToken::BgPanel).unwrap().to_string(),
        "#121a24"
    );
    assert_eq!(
        dark.ui.get(&UiToken::Accent).unwrap().to_string(),
        "#ffcc66"
    );
    assert_eq!(
        dark.ui.get(&UiToken::AccentHigh).unwrap().to_string(),
        "#4fc1ff"
    );
    assert_eq!(
        dark.ui.get(&UiToken::Danger).unwrap().to_string(),
        "#f85149"
    );
    assert_eq!(
        dark.syntax.get(&SyntaxToken::Comment).unwrap().to_string(),
        "#8b949e"
    );
    assert_eq!(
        dark.syntax.get(&SyntaxToken::Keyword).unwrap().to_string(),
        "#ff7b72"
    );
    assert_eq!(
        dark.syntax
            .get(&SyntaxToken::Punctuation)
            .unwrap()
            .to_string(),
        "#97a5b8",
        "a name under punctuation fills the punctuation token"
    );
    assert!(
        !dark.syntax.contains_key(&SyntaxToken::Type),
        "a name the importer does not know is not guessed at"
    );

    let light = Theme::parse("theme.toml", &imported[1].theme_toml).expect("valid");
    assert_eq!(light.extends.as_deref(), Some("acpilot.paper"));
}

#[test]
fn a_zed_theme_with_one_variant_keeps_the_id_it_was_given() {
    let single = r##"{
        "name": "Hangar",
        "themes": [
            { "name": "Hangar", "appearance": "dark", "style": { "background": "#0b0f14" } }
        ]
    }"##;

    let imported = from_zed("acpilot.hangar", "1.0.0", single).expect("imports");
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0].id, "acpilot.hangar");
    assert_eq!(imported[0].name, "Hangar");
}

#[test]
fn a_zed_variant_without_an_appearance_reads_its_background() {
    let text = r##"{
        "name": "Hangar",
        "themes": [
            { "name": "Hangar", "style": { "background": "#fbf7ef", "text": "#1a2333" } }
        ]
    }"##;
    let imported = from_zed("acpilot.hangar", "1.0.0", text).expect("imports");

    assert_eq!(imported[0].appearance, ThemeAppearance::Light);
    let parsed = Theme::parse("theme.toml", &imported[0].theme_toml).expect("valid");
    assert_eq!(parsed.extends.as_deref(), Some("acpilot.paper"));
}

#[test]
fn a_zed_appearance_that_names_neither_half_is_reported() {
    let text = r##"{
        "name": "Hangar",
        "themes": [
            { "name": "Hangar", "appearance": "solarized", "style": { "background": "#0b0f14" } }
        ]
    }"##;
    let imported = from_zed("acpilot.hangar", "1.0.0", text).expect("imports");

    assert_eq!(imported[0].appearance, ThemeAppearance::Dark);
    assert!(
        imported[0]
            .warnings
            .iter()
            .any(|warning| warning.contains("`appearance` is \"solarized\"")),
        "{:?}",
        imported[0].warnings
    );
}

#[test]
fn a_zed_document_with_no_themes_is_refused() {
    let error = from_zed(
        "acpilot.hangar",
        "1.0.0",
        r#"{ "name": "Hangar", "author": "A test" }"#,
    )
    .expect_err("no themes");

    assert!(error.to_string().contains("themes"), "{error}");
}

#[test]
fn two_zed_variants_with_one_name_are_refused() {
    let text = r##"{
        "name": "Hangar",
        "themes": [
            { "name": "Hangar", "appearance": "dark", "style": { "background": "#0b0f14" } },
            { "name": "Hangar", "appearance": "light", "style": { "background": "#fbf7ef" } }
        ]
    }"##;
    let error =
        from_zed("acpilot.hangar", "1.0.0", text).expect_err("one id cannot name two variants");

    assert!(
        error.to_string().contains("both want the id") && error.to_string().contains("hangar"),
        "{error}"
    );
}

#[test]
fn a_vs_code_document_that_names_no_known_colour_is_refused() {
    let error = from_vscode("acpilot.hangar", "1.0.0", r#"{ "name": "Nothing" }"#)
        .expect_err("no colours to import");
    assert!(error.to_string().contains("neither"), "{error}");
}

#[test]
fn a_document_that_is_not_a_theme_is_refused() {
    let error = from_tmtheme("acpilot.hangar", "1.0.0", "<plist><dict></dict></plist>")
        .expect_err("no settings");
    assert!(error.to_string().contains("settings"), "{error}");

    let error = from_tmtheme("acpilot.hangar", "1.0.0", "<plist><dict><key>a</key>")
        .expect_err("truncated");
    assert!(error.to_string().contains("ended"), "{error}");
}

const PACKAGE: &str = r##"{
  // A real VS Code package writes comments and trailing commas.
  "name": "hangar-themes",
  "contributes": {
    "themes": [
      { "label": "Hangar Night", "uiTheme": "vs-dark", "path": "./themes/hangar-night.json" },
      { "label": "Hangar Day", "uiTheme": "vs", "path": "./themes/hangar-day.json" },
    ],
  },
}"##;

#[test]
fn a_package_names_the_themes_it_contributes() {
    let entries = vscode_theme_entries(PACKAGE).expect("the package is read");

    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].label, "Hangar Night");
    assert_eq!(
        entries[0].path, "themes/hangar-night.json",
        "the leading ./ is normalized away"
    );
    assert_eq!(entries[1].label, "Hangar Day");
    assert_eq!(entries[0].ui_theme.as_deref(), Some("vs-dark"));
    assert_eq!(entries[1].ui_theme.as_deref(), Some("vs"));
}

#[test]
fn a_theme_without_a_label_takes_its_file_name() {
    let entries = vscode_theme_entries(
        r#"{"contributes": {"themes": [{"path": "themes/quiet-night.json"}]}}"#,
    )
    .expect("the package is read");

    assert_eq!(entries[0].label, "quiet-night");
}

#[test]
fn a_package_path_that_leaves_the_folder_is_refused() {
    let error =
        vscode_theme_entries(r#"{"contributes": {"themes": [{"path": "../outside.json"}]}}"#)
            .expect_err("a path outside the package is refused");

    assert!(error.to_string().contains("escape"), "{error}");
}

#[test]
fn a_package_with_no_themes_is_refused() {
    let error = vscode_theme_entries(r#"{"contributes": {}}"#).expect_err("no themes");

    assert!(error.to_string().contains("contributes.themes"), "{error}");
}
