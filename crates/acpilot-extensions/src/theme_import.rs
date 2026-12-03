//! Importing themes from other editors.
//!
//! TextMate `.tmTheme` files are XML plists: a global colour dict, then a list of
//! `{ scope, settings }` rules. That maps onto our token set well enough to be
//! useful, and badly enough that the importer is honest about it: whatever the
//! file does not define is inherited from the built-in theme with the same
//! appearance, and any pair that lands below WCAG AA comes back as a warning
//! rather than pretending the import is perfect.
//!
//! The parser is deliberately small: `dict`, `array`, `string`, `integer`,
//! `real`, `true`, `false`. No DTDs, no external entities — the file is read as
//! text and nothing in it is fetched or executed.
//!
//! A VS Code theme is JSON instead: a `colors` table that names interface
//! surfaces by VS Code's own keys, a `tokenColors` list of the same
//! `{ scope, settings }` rules, and a `type` that says what its author meant.
//! A theme inside a package may also be labelled by the package's `uiTheme`,
//! which is used when the file itself is silent. `tokenColors` may name a file
//! instead of carrying the rules. That file is read in either format when the
//! caller passes its text to `from_vscode_with_sources`.
//! A Zed theme family is JSON too: one document holding a dark and a light
//! variant, each with a `style` table of interface colours and a `syntax` table.
//! `from_zed` converts every variant beside the others.
//! The syntax half reuses the TextMate mapping, so every import ends in the same
//! validation and inherits from the built-in theme with the same appearance.

use std::collections::BTreeMap;
use std::str::FromStr;

use acpilot_proto::extension::ThemeAppearance;
use serde_json::Value as Json;

use crate::builtin;
use crate::contrast::{AA_NORMAL_TEXT, audit};
use crate::error::ExtensionError;
use crate::manifest::{
    Contribution, Manifest, SCHEMA_VERSION, validate_contribution_path, validate_namespaced_id,
};
use crate::theme::{Color, SyntaxToken, Theme, UiToken};

/// A theme converted from another editor, with the two files it needs.
#[derive(Debug, Clone)]
pub struct ImportedTheme {
    /// `extension.toml`, validated.
    pub manifest_toml: String,
    /// The theme file, validated.
    pub theme_toml: String,
    /// Id the extension will be installed under.
    pub id: String,
    /// Display name taken from the source, or the id.
    pub name: String,
    /// Dark or light, from the source when it says, else from its background.
    pub appearance: ThemeAppearance,
    /// Things worth saying out loud: ignored colours, below-AA pairs.
    pub warnings: Vec<String>,
}

/// The editor format a theme document is written in, judged by the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeFormat {
    /// A TextMate `.tmTheme` XML plist.
    TextMate,
    /// A VS Code JSON theme, with `colors` and `tokenColors`.
    VsCode,
    /// A Zed JSON theme family, with a `themes` array.
    Zed,
}

/// The format a theme document is written in, or `None` when it is no theme.
///
/// The file's name decides nothing: a converted theme is routinely saved as
/// `.json`, and a `.tmTheme` is still a plist whatever it is called. A JSON
/// object with a `themes` array, or a root `style`, is a Zed family. Anything
/// else that is an object is a VS Code theme. `None` leaves the error to the
/// caller, which can name the path it tried. An `Err` is a document that opens
/// as JSON and does not parse, and carries the parser's own message.
pub fn theme_format(text: &str) -> Result<Option<ThemeFormat>, String> {
    let document = text.trim_start_matches('\u{feff}').trim_start();
    match document.chars().next() {
        Some('<') => Ok(Some(ThemeFormat::TextMate)),
        Some('{') => parse_jsonc(document).map(|root| {
            Some(
                if root.contains_key("themes") || root.get("style").is_some_and(Json::is_object) {
                    ThemeFormat::Zed
                } else {
                    ThemeFormat::VsCode
                },
            )
        }),
        _ => Ok(None),
    }
}

/// Convert a `.tmTheme` document into an installable theme extension.
///
/// `id` must be namespaced and must differ from the base it inherits, or the
/// extension would collide with a built-in.
pub fn from_tmtheme(id: &str, version: &str, text: &str) -> Result<ImportedTheme, ExtensionError> {
    validate_namespaced_id("theme id", id)?;

    let parsed = parse_plist(text).map_err(|message| ExtensionError::Import {
        path: "tmTheme".to_owned(),
        message,
    })?;
    let root = parsed.as_dict().ok_or_else(|| ExtensionError::Import {
        path: "tmTheme".to_owned(),
        message: "the document root is not a <dict>".to_owned(),
    })?;

    let mut warnings = Vec::new();
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id)
        .to_owned();

    let mut ui: BTreeMap<UiToken, Color> = BTreeMap::new();
    let mut syntax: BTreeMap<SyntaxToken, Color> = BTreeMap::new();

    let entries = root
        .get("settings")
        .and_then(Value::as_array)
        .ok_or_else(|| ExtensionError::Import {
            path: "tmTheme".to_owned(),
            message: "no `settings` array: this is not a TextMate theme".to_owned(),
        })?;

    apply_plist_settings(entries, Some(&mut ui), &mut syntax, &mut warnings);

    let appearance = appearance_from_background(&ui);
    finish(Conversion {
        id: id.to_owned(),
        version: version.to_owned(),
        name,
        appearance,
        ui,
        syntax,
        warnings,
        source: "TextMate",
        path: "tmTheme",
    })
}

/// Convert a VS Code JSON theme into an installable theme extension.
///
/// The `colors` table is interface tokens under VS Code's names, and `type` is
/// the author's own statement of dark or light. Both are carried across rather
/// than guessed. A theme that says `"type": "light"` over one dark panel is
/// still a light theme, and reading the background would move it into the wrong
/// built-in.
pub fn from_vscode(id: &str, version: &str, text: &str) -> Result<ImportedTheme, ExtensionError> {
    from_vscode_with_hint(id, version, text, None)
}

/// Convert a VS Code JSON theme that a package labelled with `uiTheme`.
///
/// `uiTheme` is the `vs-dark`, `vs`, `hc` or `hc-light` a `package.json` names
/// for a theme it contributes. It is a hint, not an override: the file's own
/// `type` wins when both are present, because the theme is saying it about
/// itself. A package naming one appearance over a file naming the other comes
/// back as a warning, because one of the two is wrong. The importer cannot tell
/// which. When neither exists, the background's luminance decides.
pub fn from_vscode_with_hint(
    id: &str,
    version: &str,
    text: &str,
    hint: Option<&str>,
) -> Result<ImportedTheme, ExtensionError> {
    from_vscode_with_sources(
        id,
        version,
        text,
        VscodeSources {
            ui_theme: hint,
            syntax: None,
        },
    )
}

/// What a VS Code theme names but does not contain.
///
/// A theme's syntax colours may live in a sibling file that `tokenColors`
/// names. A package may also label the theme with a `uiTheme`. Neither is part
/// of the theme document, so the caller reads them and hands them in.
#[derive(Debug, Clone, Copy, Default)]
pub struct VscodeSources<'a> {
    /// `uiTheme` from the package, when it names one.
    pub ui_theme: Option<&'a str>,
    /// The text of the file `tokenColors` names, when it names one.
    pub syntax: Option<&'a str>,
}

/// Convert a VS Code theme together with what it names.
///
/// A `tokenColors` that names a file is read from `sources.syntax`. When that
/// text is absent the import still succeeds. A theme copied out of its folder
/// keeps its interface colours, and the missing syntax comes back as a warning.
pub fn from_vscode_with_sources(
    id: &str,
    version: &str,
    text: &str,
    sources: VscodeSources<'_>,
) -> Result<ImportedTheme, ExtensionError> {
    validate_namespaced_id("theme id", id)?;
    let refuse = |message: String| ExtensionError::Import {
        path: "vs code theme".to_owned(),
        message,
    };

    let root = parse_vscode(text).map_err(refuse)?;
    let mut warnings = Vec::new();
    let name = root
        .get("name")
        .and_then(Json::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id)
        .to_owned();

    let mut ui: BTreeMap<UiToken, Color> = BTreeMap::new();
    let mut syntax: BTreeMap<SyntaxToken, Color> = BTreeMap::new();

    if let Some(colors) = root.get("colors") {
        let colors = colors
            .as_object()
            .ok_or_else(|| refuse("`colors` is not an object".to_owned()))?;
        apply_vscode_colors(colors, &mut ui, &mut warnings);
    }

    match root.get("tokenColors") {
        None => warnings
            .push("no `tokenColors`: syntax colours are inherited from the base theme".to_owned()),
        Some(Json::String(file)) => match sources.syntax {
            Some(text) => apply_syntax_file(file, text, &mut syntax, &mut warnings)?,
            None => warnings.push(format!(
                "`tokenColors` names {file:?}; that syntax could not be read, so the syntax \
                 colours are inherited from the base theme"
            )),
        },
        Some(Json::Array(rules)) => apply_vscode_rules(rules, &mut syntax, &mut warnings),
        Some(_) => {
            return Err(refuse(
                "`tokenColors` is neither an array of rules nor a file name".to_owned(),
            ));
        }
    }

    if ui.is_empty() && syntax.is_empty() {
        return Err(refuse(
            "neither `colors` nor `tokenColors` names a colour this importer knows".to_owned(),
        ));
    }

    let appearance = appearance_of(
        root.get("type").and_then(Json::as_str),
        "`type`",
        sources.ui_theme,
        &ui,
        &mut warnings,
    );

    finish(Conversion {
        id: id.to_owned(),
        version: version.to_owned(),
        name,
        appearance,
        ui,
        syntax,
        warnings,
        source: "VS Code",
        path: "vs code theme",
    })
}

/// Convert a Zed theme family into one installable theme per variant.
///
/// A Zed file is a family: a dark and a light variant usually share one file,
/// so one import can install two themes. One variant keeps the id it was given.
/// Several install under `<id>.<name>`, because one extension id cannot name
/// two themes. The name is reduced to a lowercase id segment, and a collision
/// is refused before anything is written.
///
/// A Zed style names interface colours at the top level and syntax colours in
/// a `syntax` table. Both are maps, and a variant's `appearance` is its own
/// statement of light or dark, so the background is only consulted when it is
/// absent.
pub fn from_zed(id: &str, version: &str, text: &str) -> Result<Vec<ImportedTheme>, ExtensionError> {
    validate_namespaced_id("theme id", id)?;
    let refuse = |message: String| ExtensionError::Import {
        path: "zed theme".to_owned(),
        message,
    };

    let root = parse_jsonc(text).map_err(refuse)?;
    let family = root
        .get("name")
        .and_then(Json::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id)
        .to_owned();
    let entries: Vec<Json> = match root.get("themes") {
        Some(Json::Array(themes)) => themes.clone(),
        Some(_) => return Err(refuse("`themes` is not an array".to_owned())),
        None if root.get("style").is_some_and(Json::is_object) => {
            vec![Json::Object(root.clone())]
        }
        None => {
            return Err(refuse(
                "no `themes` array: this is not a Zed theme family".to_owned(),
            ));
        }
    };
    if entries.is_empty() {
        return Err(refuse("`themes` is empty".to_owned()));
    }

    let single = entries.len() == 1;
    let mut seen = std::collections::BTreeSet::new();
    let mut imported = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let entry = entry
            .as_object()
            .ok_or_else(|| refuse(format!("themes[{index}] is not an object")))?;
        let name = entry
            .get("name")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(if single { family.as_str() } else { "" });
        // A family with unnamed variants still needs two different ids.
        let fallback = format!("{family} {}", index + 1);
        let name = if name.is_empty() {
            fallback.as_str()
        } else {
            name
        };
        let theme_id = if single {
            id.to_owned()
        } else {
            format!("{id}.{}", id_segment(name))
        };
        if !seen.insert(theme_id.clone()) {
            return Err(refuse(format!(
                "two themes in this family both want the id {theme_id}; give them different names"
            )));
        }

        let style = entry
            .get("style")
            .and_then(Json::as_object)
            .ok_or_else(|| refuse(format!("themes[{index}] has no `style` object")))?;
        let mut warnings = Vec::new();
        let mut ui = BTreeMap::new();
        let mut syntax = BTreeMap::new();
        apply_zed_colors(style, &mut ui, &mut warnings);
        if let Some(table) = style.get("syntax") {
            let table = table
                .as_object()
                .ok_or_else(|| refuse(format!("themes[{index}].style.syntax is not an object")))?;
            apply_zed_syntax(table, &mut syntax, &mut warnings);
        }
        if ui.is_empty() && syntax.is_empty() {
            return Err(refuse(format!(
                "themes[{index}] names no colour this importer knows"
            )));
        }

        let appearance = appearance_of(
            entry.get("appearance").and_then(Json::as_str),
            "`appearance`",
            None,
            &ui,
            &mut warnings,
        );
        imported.push(finish(Conversion {
            id: theme_id,
            version: version.to_owned(),
            name: name.to_owned(),
            appearance,
            ui,
            syntax,
            warnings,
            source: "Zed",
            path: "zed theme",
        })?);
    }

    Ok(imported)
}

/// The file a VS Code theme names for its syntax colours, when it names one.
///
/// `tokenColors` is either the rules themselves or the path of a file that
/// holds them. The path comes back with the `./` a package writes in front of
/// it stripped, ready to be joined to the theme file's directory. A caller that
/// can read the file passes its text in `VscodeSources::syntax`. One that cannot
/// leaves that field empty, and the import says which file it could not read.
pub fn token_colors_reference(text: &str) -> Result<Option<String>, ExtensionError> {
    let root = parse_vscode(text).map_err(|message| ExtensionError::Import {
        path: "vs code theme".to_owned(),
        message,
    })?;
    Ok(root
        .get("tokenColors")
        .and_then(Json::as_str)
        .map(|file| package_path(file.trim()).to_owned()))
}

/// The file a syntax document names for its own syntax colours.
///
/// A file that a theme's `tokenColors` names may be a theme in turn, with a
/// `tokenColors` of its own. The caller follows that reference, reading each
/// file in the directory of the one that named it. A TextMate plist carries its
/// rules, so it names nothing. A file that does not parse names nothing either.
/// The importer reports it by name when it is read.
pub fn syntax_reference(text: &str) -> Option<String> {
    let document = text.trim_start_matches('\u{feff}').trim_start();
    if !document.starts_with('{') {
        return None;
    }
    let root = parse_jsonc(document).ok()?;
    root.get("tokenColors")
        .and_then(Json::as_str)
        .map(|file| package_path(file.trim()).to_owned())
}

/// One theme a VS Code extension's `package.json` contributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VscodeThemeEntry {
    /// `label` from the package, or the file's stem when it has none.
    pub label: String,
    /// `path` relative to the package root, normalized of a leading `./`.
    pub path: String,
    /// `uiTheme` from the package, when it names one.
    pub ui_theme: Option<String>,
}

/// The themes a VS Code extension's `package.json` contributes.
///
/// A theme folder is a package, not a theme. `contributes.themes` names one or
/// more JSON files, and each is imported beside the others. Every path is
/// validated here, before a file is opened, so a package cannot name
/// `../../id_rsa` and have it read.
pub fn vscode_theme_entries(package_json: &str) -> Result<Vec<VscodeThemeEntry>, ExtensionError> {
    let refuse = |message: String| ExtensionError::Import {
        path: "package.json".to_owned(),
        message,
    };

    let root = parse_jsonc(package_json).map_err(refuse)?;
    let themes = root
        .get("contributes")
        .and_then(|contributes| contributes.get("themes"))
        .ok_or_else(|| {
            refuse("no `contributes.themes`: this package contributes no theme".to_owned())
        })?;
    let themes = themes
        .as_array()
        .ok_or_else(|| refuse("`contributes.themes` is not an array".to_owned()))?;
    if themes.is_empty() {
        return Err(refuse("`contributes.themes` is empty".to_owned()));
    }

    let mut entries = Vec::with_capacity(themes.len());
    for (index, entry) in themes.iter().enumerate() {
        let entry = entry
            .as_object()
            .ok_or_else(|| refuse(format!("contributes.themes[{index}] is not an object")))?;
        let path = entry
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| refuse(format!("contributes.themes[{index}] has no `path`")))?;
        let path = package_path(path);
        validate_contribution_path(path)?;
        let label = entry
            .get("label")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| file_stem(path));
        entries.push(VscodeThemeEntry {
            label,
            path: path.to_owned(),
            ui_theme: entry
                .get("uiTheme")
                .and_then(Json::as_str)
                .map(str::trim)
                .filter(|ui_theme| !ui_theme.is_empty())
                .map(str::to_owned),
        });
    }
    Ok(entries)
}

/// A package path without the `./` a real package writes in front of it.
///
/// The manifest rule refuses `.` segments. A VS Code package writes `./themes/`
/// by habit, and refusing that would refuse the file format's own examples.
fn package_path(path: &str) -> &str {
    let mut path = path;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    path
}

/// One id segment from a theme label: lowercase letters, digits, `-`.
pub fn id_segment(label: &str) -> String {
    let mut segment = String::new();
    let mut dash = false;
    for character in label.chars() {
        if character.is_ascii_alphanumeric() {
            segment.push(character.to_ascii_lowercase());
            dash = false;
        } else if !dash && !segment.is_empty() {
            segment.push('-');
            dash = true;
        }
        if segment.len() >= 40 {
            break;
        }
    }
    while segment.ends_with('-') {
        segment.pop();
    }
    if segment.is_empty() {
        "theme".to_owned()
    } else {
        segment
    }
}

/// A file's name without its directories or its extension.
fn file_stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".json")
        .or_else(|| name.rsplit_once('.').map(|(stem, _)| stem))
        .unwrap_or(name)
        .to_owned()
}

/// What an importer hands to the shared validation and manifest step.
struct Conversion {
    id: String,
    version: String,
    name: String,
    appearance: ThemeAppearance,
    ui: BTreeMap<UiToken, Color>,
    syntax: BTreeMap<SyntaxToken, Color>,
    warnings: Vec<String>,
    /// The editor the file came from, as the manifest's description names it.
    source: &'static str,
    /// What errors call the format that was read.
    path: &'static str,
}

/// Inherit from the built-in theme of the same appearance, then write the two
/// files.
///
/// Every importer ends here, so a rule that holds for one format holds for all.
/// The id may not shadow a built-in, and a pair below AA comes back as a warning
/// instead of a refusal.
fn finish(conversion: Conversion) -> Result<ImportedTheme, ExtensionError> {
    let Conversion {
        id,
        version,
        name,
        appearance,
        ui,
        syntax,
        mut warnings,
        source,
        path,
    } = conversion;

    let base = match appearance {
        ThemeAppearance::Dark => "acpilot.night-flight",
        ThemeAppearance::Light => "acpilot.paper",
    };
    if id == base {
        return Err(ExtensionError::Import {
            path: path.to_owned(),
            message: format!("{id} is a built-in theme id; import it under your own publisher"),
        });
    }

    let theme = Theme {
        schema_version: SCHEMA_VERSION,
        id: id.clone(),
        name: name.clone(),
        appearance,
        extends: Some(base.to_owned()),
        ui,
        syntax,
    };
    theme.validate("theme.toml")?;

    let publisher = id
        .split('.')
        .next()
        .expect("a namespaced id has a publisher");
    let manifest = Manifest {
        schema: None,
        schema_version: SCHEMA_VERSION,
        id: id.clone(),
        name: name.clone(),
        version,
        publisher: publisher.to_owned(),
        description: format!("Imported from a {source} theme ({name})."),
        homepage: None,
        min_acpilot: None,
        contributes: vec![Contribution {
            kind: acpilot_proto::extension::ExtensionKind::Theme,
            path: "theme.toml".to_owned(),
        }],
    };
    manifest.validate("extension.toml")?;

    warnings.extend(contrast_warnings(&theme, base));

    let manifest_toml = toml::to_string(&manifest).map_err(|error| ExtensionError::Import {
        path: "extension.toml".to_owned(),
        message: error.to_string(),
    })?;
    let theme_toml = toml::to_string(&theme).map_err(|error| ExtensionError::Import {
        path: "theme.toml".to_owned(),
        message: error.to_string(),
    })?;

    Ok(ImportedTheme {
        manifest_toml,
        theme_toml,
        id,
        name,
        appearance,
        warnings,
    })
}

/// Dark or light, from what the theme says about itself, then from its package,
/// then from the background it paints.
///
/// The order matters. A `type` is the theme's own statement, so a package's
/// `uiTheme` cannot contradict it. When it does, the importer names both in a
/// warning rather than prefer one silently. A `uiTheme` is the next best
/// evidence, because the author chose it for this file. The background is the
/// last resort, and it is the only answer for a file with no background at all.
fn appearance_of(
    declared: Option<&str>,
    declared_key: &str,
    hint: Option<&str>,
    ui: &BTreeMap<UiToken, Color>,
    warnings: &mut Vec<String>,
) -> ThemeAppearance {
    let declared = match declared {
        Some("dark") | Some("hc") => Some(ThemeAppearance::Dark),
        Some("light") | Some("hc-light") => Some(ThemeAppearance::Light),
        Some(other) => {
            warnings.push(format!(
                "{declared_key} is {other:?}, which is neither dark nor light; the package \
                 and the background decide"
            ));
            None
        }
        None => None,
    };
    let hinted = hint.and_then(ui_theme_appearance);
    if declared.is_none()
        && let (Some(hint), None) = (hint, hinted)
    {
        warnings.push(format!(
            "`uiTheme` is {hint:?}, which names neither a light nor a dark theme; the \
             background decides"
        ));
    }

    match (declared, hinted) {
        (Some(declared), Some(hinted)) => {
            if declared != hinted {
                warnings.push(format!(
                    "{declared_key} says {} and the package's `uiTheme` says {}; the theme file \
                     decides",
                    appearance_name(declared),
                    appearance_name(hinted)
                ));
            }
            declared
        }
        (Some(declared), None) => declared,
        (None, Some(hinted)) => hinted,
        (None, None) => appearance_from_background(ui),
    }
}

/// Dark or light, from a VS Code `uiTheme` value.
///
/// The four values VS Code defines, plus `hc-black`, which packages write for
/// the dark high-contrast theme often enough to accept.
fn ui_theme_appearance(ui_theme: &str) -> Option<ThemeAppearance> {
    match ui_theme {
        "vs-dark" | "hc" | "hc-black" => Some(ThemeAppearance::Dark),
        "vs" | "hc-light" => Some(ThemeAppearance::Light),
        _ => None,
    }
}

/// The word a warning uses for an appearance.
fn appearance_name(appearance: ThemeAppearance) -> &'static str {
    match appearance {
        ThemeAppearance::Dark => "dark",
        ThemeAppearance::Light => "light",
    }
}

/// Dark or light, from the background the file sets.
///
/// A file that sets no background inherits the dark built-in, which is the only
/// answer available without a colour to look at.
fn appearance_from_background(ui: &BTreeMap<UiToken, Color>) -> ThemeAppearance {
    match ui.get(&UiToken::Bg) {
        Some(background) if background.relative_luminance() > 0.5 => ThemeAppearance::Light,
        _ => ThemeAppearance::Dark,
    }
}

/// Which interface token a VS Code colour key fills.
///
/// Theme authors set these keys on purpose: the editor's own two colours, the
/// line numbers, the sidebar, the focus ring and the activity badge. The panel
/// border comes next, and then the three terminal colours that a status line
/// reads.
const VSCODE_COLORS: [(&str, UiToken); 10] = [
    ("editor.background", UiToken::Bg),
    ("editor.foreground", UiToken::Text),
    ("editorLineNumber.foreground", UiToken::TextMuted),
    ("sideBar.background", UiToken::BgPanel),
    ("focusBorder", UiToken::Accent),
    ("activityBarBadge.background", UiToken::AccentHigh),
    ("editorGroup.border", UiToken::Border),
    ("terminal.ansiGreen", UiToken::Success),
    ("terminal.ansiYellow", UiToken::Warning),
    ("terminal.ansiRed", UiToken::Danger),
];

fn apply_vscode_colors(
    colors: &serde_json::Map<String, Json>,
    ui: &mut BTreeMap<UiToken, Color>,
    warnings: &mut Vec<String>,
) {
    for (key, token) in VSCODE_COLORS {
        let Some(raw) = colors.get(key) else {
            continue;
        };
        apply_ui_color(key, token, raw, ui, warnings);
    }
}

/// Which interface token a Zed style key fills.
///
/// The order is precedence: a later key wins over an earlier one. A panel's own
/// background is more specific than the surface under it, and the primary
/// border is more specific than the variant meant for dividers.
const ZED_COLORS: [(&str, UiToken); 12] = [
    ("background", UiToken::Bg),
    ("text", UiToken::Text),
    ("text.muted", UiToken::TextMuted),
    ("surface.background", UiToken::BgPanel),
    ("panel.background", UiToken::BgPanel),
    ("border.variant", UiToken::Border),
    ("border", UiToken::Border),
    ("accent", UiToken::Accent),
    ("text.accent", UiToken::AccentHigh),
    ("success", UiToken::Success),
    ("warning", UiToken::Warning),
    ("error", UiToken::Danger),
];

fn apply_zed_colors(
    style: &serde_json::Map<String, Json>,
    ui: &mut BTreeMap<UiToken, Color>,
    warnings: &mut Vec<String>,
) {
    for (key, token) in ZED_COLORS {
        let Some(raw) = style.get(key) else {
            continue;
        };
        // A null is the schema's way of saying the base theme decides.
        if raw.is_null() {
            continue;
        }
        apply_ui_color(key, token, raw, ui, warnings);
    }
}

fn apply_ui_color(
    key: &str,
    token: UiToken,
    raw: &Json,
    ui: &mut BTreeMap<UiToken, Color>,
    warnings: &mut Vec<String>,
) {
    let Some(raw) = raw.as_str() else {
        warnings.push(format!("{token}: {key} is not a colour string; ignored"));
        return;
    };
    match color(raw) {
        Ok((color, alpha)) => {
            ui.insert(token, color);
            if alpha {
                warnings.push(format!("{token}: colour {raw:?} has alpha; RGB used"));
            }
        }
        Err(message) => warnings.push(format!("{token}: {message}")),
    }
}

/// Apply a Zed variant's `syntax` table.
///
/// The table is a map from Zed's own names to `{ color, font_style }`. Keys are
/// visited in sorted order so a more specific name wins: `string.escape` paints
/// over `string`, and `punctuation.bracket` over `punctuation`. A key this
/// importer does not map is silent, because Zed's table is open-ended and most
/// of its entries are beyond our ten tokens.
fn apply_zed_syntax(
    table: &serde_json::Map<String, Json>,
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) {
    let mut keys: Vec<&String> = table.keys().collect();
    keys.sort();
    for key in keys {
        let Some(token) = token_for_zed_syntax(key) else {
            continue;
        };
        let Some(entry) = table.get(key) else {
            continue;
        };
        let raw = match entry {
            Json::String(raw) => raw.as_str(),
            Json::Object(style) => match style.get("color") {
                None | Some(Json::Null) => continue,
                Some(Json::String(raw)) => raw.as_str(),
                Some(_) => {
                    warnings.push(format!("{key}: `color` is not a colour string; ignored"));
                    continue;
                }
            },
            Json::Null => continue,
            _ => {
                warnings.push(format!("{key} is not a style object; ignored"));
                continue;
            }
        };
        match color(raw) {
            Ok((color, alpha)) => {
                syntax.insert(token, color);
                if alpha {
                    warnings.push(format!("{key}: colour {raw:?} has alpha; RGB used"));
                }
            }
            Err(message) => warnings.push(format!("{key}: {message}")),
        }
    }
}

/// Which token a Zed syntax key fills.
fn token_for_zed_syntax(key: &str) -> Option<SyntaxToken> {
    let exact = match key {
        "comment" => SyntaxToken::Comment,
        "keyword" => SyntaxToken::Keyword,
        "string" => SyntaxToken::String,
        "number" => SyntaxToken::Number,
        "type" | "enum" | "tag" => SyntaxToken::Type,
        "function" | "constructor" => SyntaxToken::Function,
        "variable" | "property" | "attribute" => SyntaxToken::Variable,
        "constant" | "variant" | "boolean" => SyntaxToken::Constant,
        "operator" => SyntaxToken::Operator,
        "punctuation" => SyntaxToken::Punctuation,
        _ => {
            return [
                ("comment", SyntaxToken::Comment),
                ("keyword", SyntaxToken::Keyword),
                ("string", SyntaxToken::String),
                ("number", SyntaxToken::Number),
                ("type", SyntaxToken::Type),
                ("function", SyntaxToken::Function),
                ("variable", SyntaxToken::Variable),
                ("constant", SyntaxToken::Constant),
                ("operator", SyntaxToken::Operator),
                ("punctuation", SyntaxToken::Punctuation),
            ]
            .into_iter()
            .find(|(prefix, _)| key.starts_with(&format!("{prefix}.")))
            .map(|(_, token)| token);
        }
    };
    Some(exact)
}

/// One rule from a theme's `tokenColors` list.
///
/// The scope may be one string, a comma-separated string, or an array of either
/// — VS Code itself treats the three the same way. A rule with no scope sets the
/// editor's default text colour, which `colors` already carries.
fn apply_vscode_rule(
    index: usize,
    rule: &Json,
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) {
    let Some(rule) = rule.as_object() else {
        warnings.push(format!("tokenColors[{index}] is not an object; ignored"));
        return;
    };
    let Some(settings) = rule.get("settings").and_then(Json::as_object) else {
        warnings.push(format!("tokenColors[{index}] has no settings; ignored"));
        return;
    };

    let scopes = match rule.get("scope") {
        None => String::new(),
        Some(Json::String(scope)) => scope.clone(),
        Some(Json::Array(items)) => {
            let mut named = Vec::new();
            for item in items {
                match item.as_str() {
                    Some(scope) => named.push(scope),
                    None => warnings.push(format!(
                        "tokenColors[{index}] has a scope that is not a string; ignored"
                    )),
                }
            }
            named.join(",")
        }
        Some(_) => {
            warnings.push(format!(
                "tokenColors[{index}] has a scope that is neither a string nor an array; ignored"
            ));
            return;
        }
    };

    if scopes.trim().is_empty() {
        return;
    }
    apply_scope(
        &scopes,
        settings.get("foreground").and_then(Json::as_str),
        syntax,
        warnings,
    );
}

/// Apply every rule in a `tokenColors` list.
fn apply_vscode_rules(
    rules: &[Json],
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) {
    for (index, rule) in rules.iter().enumerate() {
        apply_vscode_rule(index, rule, syntax, warnings);
    }
}

/// Apply the syntax colours of a file that a theme's `tokenColors` named.
///
/// The file is a syntax list in any format this module reads. It may be a
/// TextMate plist, a JSON array of rules, or an object holding a `tokenColors`
/// array. A file that is here and does not parse is refused by name. Importing
/// half a theme in silence is worse than saying which file is wrong.
fn apply_syntax_file(
    file: &str,
    text: &str,
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) -> Result<(), ExtensionError> {
    let refuse = |message: String| ExtensionError::Import {
        path: file.to_owned(),
        message,
    };
    let document = text.trim_start_matches('\u{feff}').trim_start();

    match document.chars().next() {
        Some('<') => {
            let parsed = parse_plist(document).map_err(refuse)?;
            let root = parsed
                .as_dict()
                .ok_or_else(|| refuse("the document root is not a <dict>".to_owned()))?;
            let entries = root
                .get("settings")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    refuse("no `settings` array: this is not a TextMate theme".to_owned())
                })?;
            apply_plist_settings(entries, None, syntax, warnings);
        }
        Some('{') | Some('[') => match parse_jsonc_value(document).map_err(refuse)? {
            Json::Array(rules) => apply_vscode_rules(&rules, syntax, warnings),
            Json::Object(root) => match root.get("tokenColors") {
                Some(Json::Array(rules)) => apply_vscode_rules(rules, syntax, warnings),
                Some(Json::String(nested)) => warnings.push(format!(
                    "{file:?} names {nested:?} for its own syntax colours, which this importer \
                     cannot read on its own; syntax colours are inherited from the base theme"
                )),
                _ => warnings.push(format!(
                    "{file:?} names no `tokenColors`; syntax colours are inherited from the \
                     base theme"
                )),
            },
            _ => {
                return Err(refuse(
                    "neither a list of rules nor a document with `tokenColors`".to_owned(),
                ));
            }
        },
        _ => {
            return Err(refuse(
                "neither a TextMate theme nor a JSON syntax list".to_owned(),
            ));
        }
    }
    Ok(())
}

/// Read a VS Code theme as JSON.
///
/// VS Code accepts comments and trailing commas, and real themes contain both,
/// so refusing them would refuse files the editor itself opens. Nothing else is
/// relaxed: unknown keys are ignored, and a syntax error is still an error.
fn parse_vscode(text: &str) -> Result<serde_json::Map<String, Json>, String> {
    parse_jsonc(text)
}

/// Read a JSON-with-comments document into an object.
///
/// A theme and a `package.json` are read by the same rule, because both are
/// edited in an editor that writes comments.
fn parse_jsonc(text: &str) -> Result<serde_json::Map<String, Json>, String> {
    match parse_jsonc_value(text)? {
        Json::Object(root) => Ok(root),
        _ => Err("the document root is not an object".to_owned()),
    }
}

/// Read a JSON-with-comments document of any shape.
///
/// A named syntax file may be a bare list of rules. A theme is always an
/// object, so this reader keeps the root instead of requiring one.
fn parse_jsonc_value(text: &str) -> Result<Json, String> {
    let stripped = strip_trailing_commas(&strip_jsonc_comments(text));
    serde_json::from_str(&stripped).map_err(|error| format!("this is not JSON: {error}"))
}

/// Drop `//` and `/* */` comments, leaving string contents alone.
fn strip_jsonc_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;

    while let Some(character) = chars.next() {
        if in_string {
            out.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        match character {
            '"' => {
                in_string = true;
                out.push(character);
            }
            '/' if chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|next| *next != '\n') {
                    chars.next();
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = ' ';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => out.push(character),
        }
    }
    out
}

/// Drop a comma that sits before a closing brace or bracket, leaving strings
/// alone.
fn strip_trailing_commas(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;

    for (at, character) in characters.iter().copied().enumerate() {
        if in_string {
            out.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        if character == '"' {
            in_string = true;
        } else if character == ',' {
            let closes = characters[at + 1..]
                .iter()
                .find(|next| !next.is_whitespace())
                .is_some_and(|next| matches!(next, '}' | ']'));
            if closes {
                continue;
            }
        }
        out.push(character);
    }
    out
}

/// Walk a plist theme's `settings` array.
///
/// A rule with no scope carries the theme's globals. A syntax file that another
/// theme names has globals too, but they are not this theme's interface colours.
/// That caller passes no `ui`, and the rule is skipped.
fn apply_plist_settings(
    entries: &[Value],
    mut ui: Option<&mut BTreeMap<UiToken, Color>>,
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) {
    for (index, entry) in entries.iter().enumerate() {
        let Some(entry) = entry.as_dict() else {
            warnings.push(format!("settings[{index}] is not a <dict>; ignored"));
            continue;
        };
        let Some(settings) = entry.get("settings").and_then(Value::as_dict) else {
            warnings.push(format!("settings[{index}] has no settings; ignored"));
            continue;
        };

        match entry.get("scope").and_then(Value::as_str) {
            None | Some("") => {
                if let Some(ui) = ui.as_deref_mut() {
                    apply_globals(settings, ui, warnings);
                }
            }
            Some(scopes) => apply_scope(
                scopes,
                settings.get("foreground").and_then(Value::as_str),
                syntax,
                warnings,
            ),
        }
    }
}

fn apply_globals(
    settings: &BTreeMap<String, Value>,
    ui: &mut BTreeMap<UiToken, Color>,
    warnings: &mut Vec<String>,
) {
    for (key, token) in [
        ("background", UiToken::Bg),
        ("foreground", UiToken::Text),
        ("caret", UiToken::Accent),
        ("gutterForeground", UiToken::TextMuted),
        ("lineHighlight", UiToken::BgPanel),
        ("invisibles", UiToken::Border),
    ] {
        let Some(raw) = settings.get(key).and_then(Value::as_str) else {
            continue;
        };
        match color(raw) {
            Ok((color, alpha)) => {
                ui.insert(token, color);
                if alpha {
                    warnings.push(format!("{token}: colour {raw:?} has alpha; RGB used"));
                }
            }
            Err(message) => warnings.push(format!("{token}: {message}")),
        }
    }
}

fn apply_scope(
    scopes: &str,
    foreground: Option<&str>,
    syntax: &mut BTreeMap<SyntaxToken, Color>,
    warnings: &mut Vec<String>,
) {
    let Some(raw) = foreground else {
        return;
    };
    let color = match color(raw) {
        Ok((color, alpha)) => {
            if alpha {
                warnings.push(format!("{scopes}: colour {raw:?} has alpha; RGB used"));
            }
            color
        }
        Err(message) => {
            warnings.push(format!("{scopes}: {message}"));
            return;
        }
    };

    for selector in scopes.split(',') {
        let selector = selector.trim();
        if let Some(token) = token_for_scope(selector) {
            // Later rules override earlier ones, which is how TextMate resolves
            // specificity too.
            syntax.insert(token, color);
        }
    }
}

/// Which token a TextMate scope selector fills.
fn token_for_scope(scope: &str) -> Option<SyntaxToken> {
    const MAP: [(&str, SyntaxToken); 10] = [
        ("comment", SyntaxToken::Comment),
        ("keyword.operator", SyntaxToken::Operator),
        ("keyword", SyntaxToken::Keyword),
        ("string", SyntaxToken::String),
        ("constant.numeric", SyntaxToken::Number),
        ("constant", SyntaxToken::Constant),
        ("entity.name.type", SyntaxToken::Type),
        ("entity.name.class", SyntaxToken::Type),
        ("support.type", SyntaxToken::Type),
        ("support.class", SyntaxToken::Type),
    ];
    if let Some((_, token)) = MAP
        .iter()
        .find(|(prefix, _)| scope == *prefix || scope.starts_with(&format!("{prefix}.")))
    {
        return Some(*token);
    }

    for (prefix, token) in [
        ("entity.name.function", SyntaxToken::Function),
        ("support.function", SyntaxToken::Function),
        ("variable", SyntaxToken::Variable),
        ("punctuation", SyntaxToken::Punctuation),
        ("storage.type", SyntaxToken::Type),
    ] {
        if scope == prefix || scope.starts_with(&format!("{prefix}.")) {
            return Some(token);
        }
    }
    None
}

fn contrast_warnings(theme: &Theme, base_id: &str) -> Vec<String> {
    let Ok(built_ins) = builtin::load_all() else {
        return Vec::new();
    };
    let mut base = None;
    for extension in &built_ins {
        for contribution in &extension.contributions {
            if let crate::loader::Contribution::Theme(candidate) = contribution
                && candidate.id == base_id
            {
                base = Some(candidate.resolve(None, &extension.manifest.id, true));
            }
        }
    }
    let Some(base) = base else {
        return Vec::new();
    };

    let resolved = theme.resolve(Some(&base.palette), &theme.id, false);
    audit(&resolved)
        .failures(AA_NORMAL_TEXT)
        .into_iter()
        .map(|pair| {
            format!(
                "{} on {} is {:.2}:1, below AA {AA_NORMAL_TEXT:.2}:1",
                pair.foreground.as_str(),
                pair.surface.as_str(),
                pair.ratio
            )
        })
        .collect()
}

/// Parse `#rgb`, `#rrggbb`, or `#rrggbbaa`.
///
/// The flag is `true` when a partial alpha was dropped, so the caller can say so
/// rather than silently changing how a colour looks. A fully opaque `ff` loses
/// nothing, and Zed writes it on every colour it names.
fn color(raw: &str) -> Result<(Color, bool), String> {
    let digits = raw
        .trim()
        .strip_prefix('#')
        .ok_or_else(|| format!("expected a #rrggbb colour, got {raw:?}"))?;
    let digits = digits.to_ascii_lowercase();
    match digits.len() {
        3 => {
            let expand: String = digits.chars().flat_map(|c| [c, c]).collect();
            Color::from_str(&format!("#{expand}"))
                .map(|color| (color, false))
                .map_err(|error| error.to_string())
        }
        6 => Color::from_str(&format!("#{digits}"))
            .map(|color| (color, false))
            .map_err(|error| error.to_string()),
        8 => composite_rgb(raw)
            .map(|color| (color, &digits[6..8] != "ff"))
            .ok_or_else(|| format!("expected a #rrggbb or #rrggbbaa colour, got {raw:?}")),
        _ => Err(format!("expected a #rrggbb colour, got {raw:?}")),
    }
}

/// RGB half of an eight-digit colour, ignoring alpha.
fn composite_rgb(raw: &str) -> Option<Color> {
    let digits = raw.trim().strip_prefix('#')?;
    if digits.len() != 8 {
        return None;
    }
    Color::from_str(&format!("#{}", &digits[..6])).ok()
}

// --- A very small plist reader -------------------------------------------

/// The plist values a theme can contain.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    String(String),
    Dict(BTreeMap<String, Value>),
    Array(Vec<Value>),
    Bool(bool),
    Integer(i64),
    Real(f64),
}

impl Value {
    fn as_dict(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Self::Dict(dict) => Some(dict),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Open(String),
    Close(String),
    Empty(String),
    Text(String),
}

fn parse_plist(text: &str) -> Result<Value, String> {
    let tokens = tokenize(text)?;
    let mut parser = Parser { tokens, at: 0 };
    let value = parser.value()?;
    Ok(value)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn value(&mut self) -> Result<Value, String> {
        loop {
            let Some(token) = self.tokens.get(self.at).cloned() else {
                return Err("the document ended before a value".to_owned());
            };
            self.at += 1;
            match token {
                Token::Text(text) if text.trim().is_empty() => continue,
                Token::Text(text) => return Err(format!("unexpected text {text:?}")),
                Token::Open(name) => return self.open(&name),
                Token::Empty(name) => return Self::empty(&name),
                Token::Close(name) => return Err(format!("unexpected </{name}>")),
            }
        }
    }

    fn open(&mut self, name: &str) -> Result<Value, String> {
        match name {
            "plist" => {
                let value = self.value()?;
                self.expect_close("plist")?;
                Ok(value)
            }
            "dict" => {
                let mut dict = BTreeMap::new();
                loop {
                    match self.tokens.get(self.at) {
                        Some(Token::Text(text)) if text.trim().is_empty() => self.at += 1,
                        Some(Token::Close(close)) if close == "dict" => {
                            self.at += 1;
                            return Ok(Value::Dict(dict));
                        }
                        Some(Token::Open(open)) if open == "key" => {
                            self.at += 1;
                            let key = self.text_until("key")?;
                            let value = self.value()?;
                            dict.insert(key, value);
                        }
                        other => return Err(format!("unexpected {other:?} in <dict>")),
                    }
                }
            }
            "array" => {
                let mut items = Vec::new();
                loop {
                    match self.tokens.get(self.at) {
                        Some(Token::Text(text)) if text.trim().is_empty() => self.at += 1,
                        Some(Token::Close(close)) if close == "array" => {
                            self.at += 1;
                            return Ok(Value::Array(items));
                        }
                        None => return Err("unterminated <array>".to_owned()),
                        _ => items.push(self.value()?),
                    }
                }
            }
            "string" => Ok(Value::String(self.text_until("string")?)),
            "integer" => Ok(Value::Integer(
                self.text_until("integer")?
                    .trim()
                    .parse()
                    .map_err(|_| "an <integer> is not a number".to_owned())?,
            )),
            "real" => Ok(Value::Real(
                self.text_until("real")?
                    .trim()
                    .parse()
                    .map_err(|_| "a <real> is not a number".to_owned())?,
            )),
            "date" | "data" => {
                self.text_until(name)?;
                Ok(Value::String(String::new()))
            }
            other => Err(format!("unsupported plist element <{other}>")),
        }
    }

    fn empty(name: &str) -> Result<Value, String> {
        match name {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            other => Err(format!("unsupported empty plist element <{other}/>")),
        }
    }

    fn text_until(&mut self, name: &str) -> Result<String, String> {
        let mut text = String::new();
        loop {
            match self.tokens.get(self.at) {
                Some(Token::Text(chunk)) => {
                    text.push_str(chunk);
                    self.at += 1;
                }
                Some(Token::Close(close)) if close == name => {
                    self.at += 1;
                    return Ok(text);
                }
                other => return Err(format!("unexpected {other:?} inside <{name}>")),
            }
        }
    }

    fn expect_close(&mut self, name: &str) -> Result<(), String> {
        loop {
            match self.tokens.get(self.at) {
                Some(Token::Text(text)) if text.trim().is_empty() => self.at += 1,
                Some(Token::Close(close)) if close == name => {
                    self.at += 1;
                    return Ok(());
                }
                other => return Err(format!("expected </{name}>, found {other:?}")),
            }
        }
    }
}

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let text = strip_comments(text)?;
    let mut tokens = Vec::new();
    let mut rest = text.as_str();

    while let Some(start) = rest.find('<') {
        let chunk = &rest[..start];
        if !chunk.trim().is_empty() {
            tokens.push(Token::Text(unescape(chunk)?));
        } else if !chunk.is_empty() {
            tokens.push(Token::Text(chunk.to_owned()));
        }
        let end = rest[start..]
            .find('>')
            .ok_or_else(|| "unterminated tag".to_owned())?
            + start;
        let inner = rest[start + 1..end].trim();
        rest = &rest[end + 1..];

        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        if let Some(name) = inner.strip_prefix('/') {
            tokens.push(Token::Close(tag_name(name).to_owned()));
        } else if let Some(name) = inner.strip_suffix('/') {
            tokens.push(Token::Empty(tag_name(name).to_owned()));
        } else if inner.is_empty() {
            return Err("empty tag".to_owned());
        } else {
            tokens.push(Token::Open(tag_name(inner).to_owned()));
        }
    }

    if !rest.trim().is_empty() {
        return Err(format!("trailing text {rest:?}"));
    }
    Ok(tokens)
}

/// The element name, without attributes such as `<plist version="1.0">`.
fn tag_name(tag: &str) -> &str {
    tag.split_whitespace().next().unwrap_or("")
}

fn strip_comments(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        let end = after
            .find("-->")
            .ok_or_else(|| "unterminated comment".to_owned())?;
        rest = &after[end + 3..];
    }
    out.push_str(rest);
    Ok(out)
}

fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after
            .find(';')
            .ok_or_else(|| "unterminated entity".to_owned())?;
        let entity = &after[..end];
        let character = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            other => {
                if let Some(hex) = other
                    .strip_prefix("#x")
                    .or_else(|| other.strip_prefix("#X"))
                {
                    let code = u32::from_str_radix(hex, 16)
                        .map_err(|_| format!("bad character reference &{other};"))?;
                    char::from_u32(code)
                        .ok_or_else(|| format!("bad character reference &{other};"))?
                } else if let Some(decimal) = other.strip_prefix('#') {
                    let code = decimal
                        .parse::<u32>()
                        .map_err(|_| format!("bad character reference &{other};"))?;
                    char::from_u32(code)
                        .ok_or_else(|| format!("bad character reference &{other};"))?
                } else {
                    return Err(format!("unknown entity &{other};"));
                }
            }
        };
        out.push(character);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plist_reader_handles_the_shapes_a_theme_uses() {
        let value = parse_plist(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <!-- a comment with > inside -->
            <plist version="1.0"><dict>
              <key>name</key><string>A &amp; B &#65;</string>
              <key>list</key><array><integer>1</integer><real>1.5</real><true/><false/></array>
            </dict></plist>"#,
        )
        .expect("parses");
        let root = value.as_dict().expect("root dict");
        assert_eq!(root.get("name").and_then(Value::as_str), Some("A & B A"));
        assert_eq!(
            root.get("list")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(4)
        );
    }

    #[test]
    fn truncated_documents_are_errors() {
        assert!(parse_plist("<plist><dict><key>a</key>").is_err());
        assert!(parse_plist("<plist><dict></plist></dict>").is_err());
    }

    #[test]
    fn colours_accept_the_three_common_forms() {
        assert_eq!(color("#fff").unwrap().0.to_string(), "#ffffff");
        assert_eq!(color("#0A0B0C").unwrap().0.to_string(), "#0a0b0c");
        assert_eq!(color("#0a0b0cff").unwrap().0.to_string(), "#0a0b0c");
        assert!(
            !color("#0a0b0cff").unwrap().1,
            "an opaque alpha loses nothing"
        );
        assert!(color("#0a0b0c80").unwrap().1, "a partial alpha is reported");
        assert!(!color("#0a0b0c").unwrap().1);
        assert!(color("red").is_err());
        assert!(color("#12345").is_err());
    }

    #[test]
    fn scopes_map_to_the_nearest_token() {
        assert_eq!(
            token_for_scope("comment.line.double-slash"),
            Some(SyntaxToken::Comment)
        );
        assert_eq!(
            token_for_scope("constant.numeric.integer"),
            Some(SyntaxToken::Number)
        );
        assert_eq!(
            token_for_scope("entity.name.function"),
            Some(SyntaxToken::Function)
        );
        assert_eq!(
            token_for_scope("keyword.operator.assignment"),
            Some(SyntaxToken::Operator)
        );
        assert_eq!(token_for_scope("meta.block"), None);
    }

    #[test]
    fn a_vs_code_document_is_read_through_comments_and_trailing_commas() {
        let root = parse_vscode(
            r##"{
                // a comment with a "quote" in it
                "name": "Hangar // Night",
                "colors": { "editor.background": "#0b0f14", },
                "tokenColors": [ /* a block comment */ ],
            }"##,
        )
        .expect("JSONC parses");
        assert_eq!(
            root.get("name").and_then(Json::as_str),
            Some("Hangar // Night")
        );
        assert!(root.contains_key("colors"));
    }

    #[test]
    fn a_document_that_is_not_an_object_is_refused() {
        assert!(parse_vscode("[1, 2, 3]").is_err());
        assert!(parse_vscode("not json").is_err());
    }
}
