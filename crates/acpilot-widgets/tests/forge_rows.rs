//! The rows the `acpilot.Transcript` element draws, read from document state.
//!
//! An integration suite on purpose. The library's own unit-test target re-expands
//! gpui's element macros under `#[test]`, and the compiler's stack does not survive
//! that depth. This file compiles the library once and tests the one function the
//! element calls, which is the part worth testing without a window.

#![cfg(feature = "forge")]

use acpilot_widgets::forge_library::rows_from_state;

/// The state a host holds, in the shape [`acpilot_widgets::transcript::Transcript`]
/// produces.
fn state() -> serde_json::Value {
    serde_json::json!({
        "rows": [
            { "key": "e1", "kind": "agent", "title": "Hi", "body": "there" },
            { "key": "tool-1", "kind": "tool", "title": "bash" }
        ]
    })
}

#[test]
fn rows_are_read_from_the_root_of_the_state() {
    let rows = rows_from_state(&state());
    assert_eq!(rows.len(), 2, "both rows reached the element");
    assert_eq!(rows[0].key, "e1");
    assert_eq!(rows[0].text(), "Hi\nthere", "an open row shows its body");
    assert_eq!(
        rows[1].body, "",
        "a row with nothing more to say has no body"
    );
}

#[test]
fn rows_are_read_when_a_host_namespaces_them() {
    let rows = rows_from_state(&serde_json::json!({ "transcript": state() }));
    assert_eq!(rows.len(), 2, "the same state under `transcript` is found");
}

/// The slot the host writes is the slot the pane reads.
///
/// The id sanitizes in both places, and a host that sanitized it differently would
/// write a slot no pane ever reads. This test is the one place the two copies meet.
#[test]
fn the_frame_slot_is_the_path_forge_panes_read() {
    for pane in ["term", "term-1", "pane_2"] {
        let mine = forge_spec::value::parse_path(&acpilot_widgets::terminal::frame_slot(pane))
            .expect("the slot is a binding path");
        assert_eq!(
            mine,
            gpui_forge_runtime::render::pane_state_path(pane, "frame"),
            "the host and the pane disagree about {pane}"
        );
    }
}

#[test]
fn state_with_no_rows_draws_no_rows() {
    assert!(rows_from_state(&serde_json::json!({})).is_empty());
    assert!(rows_from_state(&serde_json::json!({ "rows": "not a list" })).is_empty());
}
