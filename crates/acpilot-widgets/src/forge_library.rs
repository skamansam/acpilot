//! The library a Forge document registers for `acpilot.*`.
//!
//! A document names `use: acpilot: acpilot-widgets` and then writes
//! `acpilot.Transcript`. This module is the other half: the alias the host
//! registers, the catalog the compiler reads, and the element that draws the rows.
//!
//! It is behind the `forge` feature, because it links a graphics stack. The rows,
//! the relay and the theme map do not, and they are what `cargo test --workspace`
//! covers.
//!
//! # What draws, and what waits
//!
//! `acpilot.Transcript` draws today, from the rows the host folds into the state.
//!
//! The catalog declares `Profiles`, `Palette`, `Source` and `Stats` for the document
//! a window will load. Each returns [`None`] for now, and the shell draws those panes
//! itself. Their arms land with the root swap. The plan and the parts
//! that still have no element are in
//! `site/src/content/docs/developers/architecture/window-on-forge-view.md`.
//!
//! `acpilot.Terminal` also returns [`None`], so the document draws the placeholder. The
//! bytes arrive correctly, through the relay and the host's `feed_term_frame`. What
//! is missing is a handle to the view's emulator: `ForgeView` keeps it in a private
//! map. gpui-forge#194 asks for that accessor, and ADR 0017 §4 records why. A shim
//! that guessed at it would not compile, and one that drew its own grid would be a
//! second terminal.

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
            "Transcript" => {
                let open = prop_str(node, "open").unwrap_or_default();
                let rows = rows_from_state(view.state());
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(rows.into_iter().map(move |row| {
                            // An open row shows its body. Every other row shows the one
                            // line the fold kept, which is what a person scans.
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
                        .into_any_element(),
                )
            }
            // Two reasons, one answer. A pane the shell still draws has no arm yet,
            // and `Terminal` has no public handle to the view's emulator
            // (gpui-forge#194).
            _ => None,
        }
    }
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

/// A prop as text, whether the document wrote a string or an enum.
fn prop_str(node: &Node, name: &str) -> Option<String> {
    node.props
        .iter()
        .find(|(held, _)| held == name)
        .and_then(|(_, value)| match value {
            PropValue::String(held) => Some(held.clone()),
            _ => None,
        })
}

// The tests for `rows_from_state` live in `tests/forge_rows.rs`. They are not here
// because the unit-test target re-expands this module under `#[test]`, and gpui's
// element macros overflow the compiler's stack at that depth. An integration test
// compiles the library once, without that path.
