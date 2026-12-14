//! The library a Forge document registers for `acpilot.*`.
//!
//! A document names `use: acpilot: acpilot-widgets` and then writes
//! `acpilot.Transcript`. This module is the other half: the alias the host
//! registers, the catalog the compiler reads, and the elements that draw.
//!
//! It is behind the `forge` feature, because it links a graphics stack. The rows,
//! the relay and the theme map do not, and they are what `cargo test --workspace`
//! covers.
//!
//! # What draws, and what waits
//!
//! Nine elements draw from the document's props. `Transcript`, `Profiles`, `Palette`,
//! `Source` and `Stats` read a list. `Header`, `Footer`, `About` and `Composer` read
//! the shell's single values. So one state object repaints every pane.
//!
//! `acpilot.Terminal` returns [`None`] for now. Its bytes arrive correctly through the
//! relay, and the surface that paints them is a `forge.Preview` pane in stream mode.
//! A host writes that pane's slot with [`feed_frame`], and the pinned runtime draws
//! it. gpui-forge#194 offers an accessor for an arm that owns the grid itself.
//! `crates/acpilot-widgets/TERMINAL.md` records both routes.

use std::sync::OnceLock;

use gpui_forge_runtime::base::kit::*;
use gpui_forge_runtime::forge_spec::Node;
use gpui_forge_runtime::forge_spec::Value as PropValue;
use gpui_forge_runtime::forge_spec::catalog::{self, Catalog};
use gpui_forge_runtime::render::{ForgeLibrary, ForgeView};
use serde_json::Value;

use crate::catalog::{ALIAS, CATALOG};
use crate::transcript::Row;

/// `acpilot.*` — register with `view.register_library(AcpilotLibrary)`.
pub struct AcpilotLibrary;

impl ForgeLibrary for AcpilotLibrary {
    fn alias(&self) -> &'static str {
        ALIAS
    }

    fn catalog(&self) -> Option<&Catalog> {
        static PARSED: OnceLock<Catalog> = OnceLock::new();
        Some(PARSED.get_or_init(|| match catalog::from_yaml(CATALOG) {
            Ok(catalog) => catalog,
            Err(diagnostics) => panic!("the shipped catalog does not parse: {diagnostics:?}"),
        }))
    }

    fn render(
        &self,
        node: &Node,
        key: &str,
        view: &ForgeView,
        _window: &mut Window,
        _cx: &mut Context<ForgeView>,
    ) -> Option<AnyElement> {
        match node.element.name.as_str() {
            "Transcript" => Some(transcript(node, key, view)),
            "Profiles" => Some(profiles(node, key)),
            "Palette" => Some(palette(node, key)),
            "Source" => Some(source(node, key)),
            "Stats" => Some(stats(node, key)),
            "Header" => Some(header(node, key)),
            "Footer" => Some(footer(node, key)),
            "About" => Some(about(node, key)),
            "Composer" => Some(composer(node, key)),
            // gpui-forge#194: no public handle to the view's emulator.
            _ => None,
        }
    }
}

/// The transcript rows, read from the state the host folds.
///
/// A row's key comes from the state rather than from the prop, because the prop only
/// states the order. An open row shows its body. Every other row shows the one line
/// the fold kept, which is what a person scans.
fn transcript(node: &Node, key: &str, view: &ForgeView) -> AnyElement {
    let open = prop_str(node, "open").unwrap_or_default();
    let rows = rows_from_state(view.state());
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(rows.into_iter().map(move |row| {
            let shown = if row.key == open {
                row.text()
            } else {
                row.title.clone()
            };
            div()
                .id(format!("{key}-{}", row.key))
                .text_sm()
                .child(shown)
                .into_any_element()
        }))
        .into_any_element()
}

/// The profile sidebar: one row per profile, with the current row marked.
fn profiles(node: &Node, key: &str) -> AnyElement {
    let items = rows_prop(node, "items");
    let selected = prop_index(node, "selected");
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(items.iter().enumerate().map(|(index, item)| {
            let marker = if index == selected { "▸ " } else { "  " };
            div()
                .id(format!("{key}-profile-{index}"))
                .flex()
                .flex_col()
                .child(format!("{marker}{}", entry_str(item, "name")))
                .child(div().text_sm().child(entry_str(item, "detail").to_owned()))
                .into_any_element()
        }))
        .into_any_element()
}

/// The palette: the query line, its matches, or the sentence for no match.
fn palette(node: &Node, key: &str) -> AnyElement {
    let query = prop_str(node, "query").unwrap_or_default();
    let line = if query.is_empty() {
        prop_str(node, "placeholder").unwrap_or_else(|| "Type to filter commands".to_owned())
    } else {
        format!("> {query}")
    };
    let items = rows_prop(node, "items");
    let selected = prop_index(node, "selected");
    let mut parts: Vec<AnyElement> = vec![div().child(line).into_any_element()];
    if items.is_empty() {
        let empty =
            prop_str(node, "empty").unwrap_or_else(|| "No command matches that.".to_owned());
        parts.push(div().text_sm().child(empty).into_any_element());
    }
    parts.extend(items.iter().enumerate().map(|(row, item)| {
        let marker = if row == selected { "▸ " } else { "  " };
        div()
            .id(format!("{key}-command-{row}"))
            .flex()
            .flex_col()
            .child(format!("{marker}{}", entry_str(item, "label")))
            .child(div().text_sm().child(entry_str(item, "detail").to_owned()))
            .into_any_element()
    }));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(parts)
        .into_any_element()
}

/// The source-control pane: the heading, the changed paths and the diff.
///
/// A heading line and the selected hunk carry a mark. A diff with no markers reads as
/// one wall of text, and a person cannot see what a stage would act on.
fn source(node: &Node, key: &str) -> AnyElement {
    let branch = prop_str(node, "branch").unwrap_or_default();
    let branch = if branch.is_empty() {
        "(detached)"
    } else {
        branch.as_str()
    };
    let paths = rows_prop(node, "paths");
    let lines = rows_prop(node, "lines");
    let staged = prop_number(node, "staged").unwrap_or(0.0);
    let selected = prop_index(node, "selected");
    let mut parts: Vec<AnyElement> = vec![
        div()
            .child(format!(
                "Source control · {branch} · {} changed · {staged} staged",
                paths.len()
            ))
            .into_any_element(),
    ];
    if prop_bool(node, "loading") {
        parts.push(
            div()
                .text_sm()
                .child("reading the index…")
                .into_any_element(),
        );
    }
    if let Some(error) = prop_str(node, "error").filter(|text| !text.is_empty()) {
        parts.push(div().text_sm().child(error).into_any_element());
    }
    parts.push(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(paths.iter().enumerate().map(|(index, item)| {
                let marker = if index == selected { "▸ " } else { "  " };
                div()
                    .id(format!("{key}-path-{index}"))
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(format!("{marker}{}", entry_str(item, "path")))
                    .child(div().text_sm().child(entry_str(item, "status").to_owned()))
                    .into_any_element()
            }))
            .into_any_element(),
    );
    parts.push(
        div()
            .flex()
            .flex_col()
            .children(lines.iter().map(|item| {
                let prefix = if entry_bool(item, "heading") {
                    "§ "
                } else if entry_bool(item, "hunk") {
                    "@ "
                } else {
                    ""
                };
                div()
                    .text_sm()
                    .child(format!("{prefix}{}", entry_str(item, "text")))
                    .into_any_element()
            }))
            .into_any_element(),
    );
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(parts)
        .into_any_element()
}

/// The integration bar: a row of segments, each with its glyph and its figures.
fn stats(node: &Node, key: &str) -> AnyElement {
    let items = rows_prop(node, "items");
    let show_sources = prop_bool(node, "show_sources");
    let segments: Vec<AnyElement> = if items.is_empty() {
        let empty = prop_str(node, "empty").unwrap_or_else(|| "stats · no integrations".to_owned());
        vec![div().text_sm().child(empty).into_any_element()]
    } else {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let mut row = div()
                    .id(format!("{key}-segment-{index}"))
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(entry_str(item, "marker").to_owned())
                    .child(entry_str(item, "label").to_owned());
                if show_sources {
                    row = row.child(div().text_sm().child(entry_str(item, "sources").to_owned()));
                } else {
                    // A row with no figures says so. Two empty strips would read as
                    // two zeros.
                    let context = entry_map(item, "context");
                    let credits = entry_map(item, "credits");
                    row = row.child(div().text_sm().child(entry_str(context, "text").to_owned()));
                    row = row.child(div().text_sm().child(entry_str(credits, "text").to_owned()));
                }
                if entry_bool(item, "stale") {
                    row = row.child(div().text_sm().child("old"));
                }
                row.into_any_element()
            })
            .collect()
    };
    div()
        .flex()
        .flex_row()
        .gap_1()
        .children(segments)
        .into_any_element()
}

/// The title strip: the window's name, and the transport word when it is not healthy.
///
/// A connected window draws one line. A badge that said `connected` on every healthy
/// frame would draw attention to the normal case, and a person learns to ignore it.
fn header(node: &Node, key: &str) -> AnyElement {
    let title = prop_str(node, "title").unwrap_or_else(|| "Acpilot".to_owned());
    let transport = prop_str(node, "transport").unwrap_or_else(|| "connected".to_owned());
    let mut strip = div()
        .id(format!("{key}-header"))
        .flex()
        .flex_row()
        .gap_1()
        .child(title);
    if transport != "connected" {
        strip = strip.child(div().text_sm().child(transport));
    }
    strip.into_any_element()
}

/// The footer: the profile the window opened on, its detail, and the key hints.
///
/// A launch with no profile says so. An empty string would look like a profile whose
/// name failed to load, and the two need different fixes.
fn footer(node: &Node, key: &str) -> AnyElement {
    let profile = prop_str(node, "profile").unwrap_or_default();
    let detail = prop_str(node, "detail").unwrap_or_default();
    let hints = prop_str(node, "hints").unwrap_or_default();
    let path = if profile.is_empty() {
        "no profile".to_owned()
    } else {
        profile
    };
    div()
        .id(format!("{key}-footer"))
        .flex()
        .flex_row()
        .gap_1()
        .child(path)
        .child(div().text_sm().child(detail))
        .child(div().text_sm().child(hints))
        .into_any_element()
}

/// The About panel: a title, the four facts, and the way out.
///
/// The facts come from the state, not from this crate. A version baked into the shim
/// would report the shim's version after a release that changed only the daemon.
fn about(node: &Node, key: &str) -> AnyElement {
    let title = prop_str(node, "title").unwrap_or_else(|| "Acpilot".to_owned());
    let tagline = prop_str(node, "tagline").unwrap_or_else(|| {
        "A code editor that flies your agents. You keep the controls.".to_owned()
    });
    let close = prop_str(node, "close").unwrap_or_else(|| "Close (escape)".to_owned());
    let items = rows_prop(node, "items");
    div()
        .id(format!("{key}-about"))
        .flex()
        .flex_col()
        .gap_1()
        .child(title)
        .child(div().text_sm().child(tagline))
        .children(items.iter().map(|item| {
            div()
                .flex()
                .flex_row()
                .gap_1()
                .child(entry_str(item, "label").to_owned())
                .child(div().text_sm().child(entry_str(item, "value").to_owned()))
                .into_any_element()
        }))
        .child(div().text_sm().child(close))
        .into_any_element()
}

/// The composer: the message, what is writing it, and the step it waits on.
///
/// The state word and the note go on one line, because the note is the sentence for
/// the state. A drafting composer with no session says so rather than drawing a blank.
fn composer(node: &Node, key: &str) -> AnyElement {
    let text = prop_str(node, "text").unwrap_or_default();
    let placeholder = prop_str(node, "placeholder")
        .unwrap_or_else(|| "Type the message, or ctrl-g to draft one".to_owned());
    let session = prop_str(node, "session").unwrap_or_default();
    let state = prop_str(node, "state").unwrap_or_else(|| "edit".to_owned());
    let staged = prop_number(node, "staged").unwrap_or(0.0) as u64;
    let note = prop_str(node, "note").unwrap_or_default();
    let hint = prop_str(node, "hint").unwrap_or_default();
    let field = if text.is_empty() { placeholder } else { text };
    let session = if session.is_empty() {
        "no session".to_owned()
    } else {
        session
    };
    div()
        .id(format!("{key}-composer"))
        .flex()
        .flex_col()
        .gap_1()
        .child(field)
        .child(
            div()
                .text_sm()
                .child(format!("{session} · {state} · {staged} staged")),
        )
        .child(div().text_sm().child(note))
        .child(div().text_sm().child(hint))
        .into_any_element()
}

/// The rows a document's state holds.
///
/// A host merges [`crate::transcript::Transcript::state`] into the document state,
/// at the root or under `transcript`. This function reads both, because a document's
/// state is one object. A host that namespaces it should not need a second element
/// to draw it.
#[must_use]
pub fn rows_from_state(state: &Value) -> Vec<Row> {
    let held = state.get("transcript").unwrap_or(state);
    let Some(rows) = held.get("rows").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect()
}

/// Write one frame into the slot a `forge.Preview` pane paints from.
///
/// The host feeds the same bytes through [`ForgeView::feed_term_frame`] on the event
/// path, because a drain batch keeps only the last event in state. The slot is what
/// the card re-reads on every render.
pub fn feed_frame(
    view: &mut ForgeView,
    pane: &str,
    frame: &crate::terminal::Frame,
    cx: &mut Context<ForgeView>,
) {
    let path = gpui_forge_runtime::render::pane_state_path(pane, "frame");
    view.update_state(&path, crate::terminal::frame_value(frame), cx);
}

/// A prop's value, whether the document wrote a string or an enum.
fn prop<'a>(node: &'a Node, name: &str) -> Option<&'a PropValue> {
    node.props
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value)
}

/// A prop as text, for the props a document writes as a string.
fn prop_str(node: &Node, name: &str) -> Option<String> {
    match prop(node, name) {
        Some(PropValue::String(held)) | Some(PropValue::Enum(held)) => Some(held.clone()),
        _ => None,
    }
}

/// A prop as a number.
fn prop_number(node: &Node, name: &str) -> Option<f64> {
    match prop(node, name) {
        Some(PropValue::Number { value, .. }) => Some(*value),
        _ => None,
    }
}

/// A prop as an index, for the selection props.
fn prop_index(node: &Node, name: &str) -> usize {
    prop_number(node, name).unwrap_or(0.0) as usize
}

/// A prop as a flag. A missing prop is false, which is what a default of `false`
/// means to a document that did not write one.
fn prop_bool(node: &Node, name: &str) -> bool {
    matches!(prop(node, name), Some(PropValue::Bool(true)))
}

/// The maps a `list<map>` prop holds, in the document's order.
fn rows_prop<'a>(node: &'a Node, name: &str) -> Vec<&'a [(String, PropValue)]> {
    match prop(node, name) {
        Some(PropValue::List(items)) => items.iter().map(entries).collect(),
        _ => Vec::new(),
    }
}

/// A map's entries, or none when the prop is not a map.
fn entries(value: &PropValue) -> &[(String, PropValue)] {
    match value {
        PropValue::Map(held) => held.as_slice(),
        _ => &[],
    }
}

/// A field of one `list<map>` row, as text.
fn entry_str<'a>(item: &'a [(String, PropValue)], name: &str) -> &'a str {
    match item
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value)
    {
        Some(PropValue::String(held)) | Some(PropValue::Enum(held)) => held,
        _ => "",
    }
}

/// A field of one row as a flag.
fn entry_bool(item: &[(String, PropValue)], name: &str) -> bool {
    matches!(
        item.iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value),
        Some(PropValue::Bool(true))
    )
}

/// A nested map inside one row, or none when it is absent.
fn entry_map<'a>(item: &'a [(String, PropValue)], name: &str) -> &'a [(String, PropValue)] {
    item.iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| entries(value))
        .unwrap_or(&[])
}

// The tests for `rows_from_state` live in `tests/forge_rows.rs`. They are not here
// because the unit-test target re-expands this module under `#[test]`, and gpui's
// element macros overflow the compiler's stack at that depth. An integration test
// compiles the library once, without that path.
