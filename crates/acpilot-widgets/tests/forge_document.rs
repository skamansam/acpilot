//! The desktop Forge document, read by Forge's own parser.
//!
//! The document lives in `acpilot-gui`, because the window is what will load it. It is
//! tested here because this crate owns the catalog the document names, and a parse is
//! cheap next to a window.

use forge_spec::{Document, Node, Value};

/// The document the desktop window will load.
const DESKTOP: &str = include_str!("../../acpilot-gui/acpilot.forge.yaml");

fn document() -> Document {
    match forge_spec::yaml::from_str(DESKTOP) {
        Ok(document) => document,
        Err(diagnostics) => panic!("the desktop document does not parse: {diagnostics:?}"),
    }
}

/// The node with this `#id`, anywhere under `node`.
fn find<'a>(node: &'a Node, id: &str) -> Option<&'a Node> {
    if node.id.as_deref() == Some(id) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find(child, id))
}

/// The first node that names this element.
fn element<'a>(node: &'a Node, namespace: &str, name: &str) -> Option<&'a Node> {
    if node.element.namespace.as_deref() == Some(namespace) && node.element.name == name {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| element(child, namespace, name))
}

/// A prop as text.
fn text<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    match node
        .props
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value)
    {
        Some(Value::String(held)) | Some(Value::Enum(held)) => Some(held),
        _ => None,
    }
}

#[test]
fn the_terminal_pane_is_a_streamed_preview_that_forge_paints() {
    let document = document();
    let pane = find(&document.root, "term").expect("the document names the pane `term`");

    assert_eq!(pane.element.namespace.as_deref(), Some("forge"));
    assert_eq!(pane.element.name, "Preview");
    assert_eq!(
        text(pane, "mode"),
        Some("stream"),
        "only a streamed pane paints a grid"
    );
    assert!(
        text(pane, "remote").is_some_and(|label| !label.is_empty()),
        "the card only draws for a remote pane"
    );
}

#[test]
fn the_window_seed_names_the_transcript_and_the_terminal() {
    let document = document();

    assert_eq!(document.base.as_deref(), Some("gpui-kit"));
    assert!(
        element(&document.root, "acpilot", "Transcript").is_some(),
        "a seed with no transcript draws no conversation"
    );
    assert!(find(&document.root, "term").is_some());
}

#[test]
fn the_slot_the_document_names_is_the_slot_the_host_writes() {
    let document = document();
    let pane = find(&document.root, "term").expect("the pane is named");

    // The host writes `preview.panes.<id>.frame`, with the id sanitized. A pane whose
    // id sanitizes to itself is the one a person can find by reading both files.
    let slot = acpilot_widgets::terminal::frame_slot("term");
    assert_eq!(slot, "preview.panes.term.frame");
    assert_eq!(pane.id.as_deref(), Some("term"));
}
