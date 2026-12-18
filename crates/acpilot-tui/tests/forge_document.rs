//! The TUI shell on Forge's ratatui base (P17-5, ADR 0018).
//!
//! Run with `cargo test -p acpilot-tui --features forge`. These tests prove three
//! things. The document parses and validates. It names the shell regions and the
//! overlay order. A Forge-rendered frame matches the hand-drawn frame cell for
//! cell.

#![cfg(feature = "forge")]

use acpilot_tui::app::App;
use acpilot_tui::forge::{self, ForgeHost};
use acpilot_tui::ui;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gpui_forge_runtime_ratatui::check;
use gpui_forge_runtime_ratatui::forge_spec::{Document, Node};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

/// The names the document's root places, in draw order.
const ELEMENTS: [&str; 23] = [
    "Menubar",
    "HStack",
    "Status",
    "Stats",
    "MenuList",
    "About",
    "AgentPin",
    "AgentPicker",
    "SkillPicker",
    "LspPin",
    "TerminalPicker",
    "KeyHints",
    "Palette",
    "Snippets",
    "Grep",
    "SourceControl",
    "Held",
    "Permission",
    "Review",
    "CommitComposer",
    "Lab",
    "FirstRun",
    "Toast",
];

fn demo_app() -> App {
    App::demo(&acpilot_demo::demo())
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(letter: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL)
}

fn document() -> Document {
    match gpui_forge_runtime_ratatui::forge_spec::yaml::from_str(forge::DOCUMENT) {
        Ok(document) => document,
        Err(diagnostics) => panic!("the TUI document does not parse: {diagnostics:?}"),
    }
}

fn children(node: &Node) -> &[Node] {
    &node.children
}

#[test]
fn the_document_parses_and_validates_against_the_ratatui_base() {
    let catalogs = forge::document_catalogs();
    let (document, diagnostics) = check::check(
        forge::DOCUMENT,
        gpui_forge_runtime_ratatui::base::BASE_ID,
        &catalogs,
    );
    assert!(
        document.is_some(),
        "the TUI document does not parse: {diagnostics:?}"
    );
    assert!(
        diagnostics.is_empty(),
        "the TUI document has diagnostics: {diagnostics:?}"
    );
    assert_eq!(
        document.unwrap().base.as_deref(),
        Some("ratatui"),
        "the TUI document must name the ratatui base"
    );
}

#[test]
fn the_document_names_the_shell_regions_and_the_overlay_order() {
    let document = document();
    let placed = children(&document.root);
    let names: Vec<&str> = placed
        .iter()
        .map(|node| node.element.name.as_str())
        .collect();
    assert_eq!(names, ELEMENTS);
    for node in placed {
        if node.element.name == "HStack" {
            assert!(
                node.element.namespace.is_none(),
                "the body HStack is a Forge layout primitive"
            );
            continue;
        }
        assert_eq!(
            node.element.namespace.as_deref(),
            Some(forge::ALIAS),
            "every shell element belongs to the acpilot-tui library"
        );
    }
    for (overlay, name) in placed.iter().skip(4).zip(ELEMENTS.iter().skip(4)) {
        assert!(
            overlay.control.is_some(),
            "{name} must be conditional on its overlay state"
        );
    }
}

fn element_names(node: &Node) -> Vec<&str> {
    let mut names = Vec::new();
    if node.element.namespace.as_deref() == Some(forge::ALIAS) {
        names.push(node.element.name.as_str());
    }
    for child in children(node) {
        names.extend(element_names(child));
    }
    if let Some(control) = &node.control {
        for child in control.otherwise() {
            names.extend(element_names(child));
        }
    }
    names
}

#[test]
fn the_document_places_the_pane_and_tab_elements() {
    let document = document();
    let names = element_names(&document.root);
    for name in [
        "Files",
        "Outline",
        "References",
        "ProjectMap",
        "Agents",
        "TabStrip",
        "Editor",
        "Terminal",
    ] {
        assert!(names.contains(&name), "the document places `{name}`");
    }
    assert!(
        forge::DOCUMENT.contains("width: $layout.left_width")
            && forge::DOCUMENT.contains("width: $layout.right_width"),
        "the document reads the dynamic column widths from state"
    );
}

fn text_of(buffer: &ratatui::buffer::Buffer) -> String {
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

fn hand_drawn_at(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    let viewports = std::cell::Cell::new(None);
    terminal
        .draw(|frame| viewports.set(Some(ui::draw(frame, app))))
        .expect("draw");
    app.set_viewports(viewports.get().expect("a frame"));
    terminal.backend().buffer().clone()
}

fn forge_rendered_at(host: &mut ForgeHost, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    let viewports = std::cell::Cell::new(None);
    terminal
        .draw(|frame| viewports.set(Some(host.draw(frame))))
        .expect("draw");
    host.app_mut()
        .set_viewports(viewports.get().expect("a frame"));
    terminal.backend().buffer().clone()
}

fn assert_parity() -> (ForgeHost, App) {
    let mut hand = demo_app();
    let mut host = ForgeHost::new(demo_app());
    let expected = hand_drawn_at(&mut hand, 120, 34);
    let actual = forge_rendered_at(&mut host, 120, 34);
    assert_eq!(
        text_of(&actual),
        text_of(&expected),
        "the Forge shell must draw the same cells as the hand-drawn shell"
    );
    assert_eq!(
        actual, expected,
        "the Forge shell must match the hand-drawn shell cell for cell, styles included"
    );
    assert!(
        host.take_errors().is_empty(),
        "the Forge view reported errors"
    );
    (host, hand)
}

#[test]
fn the_forge_shell_matches_the_hand_drawn_shell() {
    let _ = assert_parity();
}

fn assert_parity_with(width: u16, height: u16, setup: impl Fn(&mut App)) {
    let mut hand = demo_app();
    let mut host = ForgeHost::new(demo_app());
    setup(&mut hand);
    {
        let mut app = host.app_mut();
        setup(&mut app);
    }
    let expected = hand_drawn_at(&mut hand, width, height);
    let actual = forge_rendered_at(&mut host, width, height);
    assert_eq!(
        text_of(&actual),
        text_of(&expected),
        "the Forge shell must match the hand-drawn shell at {width}x{height}"
    );
    assert_eq!(
        actual, expected,
        "the Forge shell must match the hand-drawn shell cell for cell at {width}x{height}"
    );
    assert!(
        host.take_errors().is_empty(),
        "the Forge view reported errors"
    );
}

#[test]
fn the_forge_shell_matches_at_other_sizes_and_panel_arrangements() {
    use acpilot_tui::app::{Panel, Side};

    for (width, height) in [(80, 24), (100, 30), (140, 45)] {
        assert_parity_with(width, height, |_| {});
    }
    assert_parity_with(120, 34, |app| {
        app.files_width = 40;
        app.sidebar_width = 60;
    });
    assert_parity_with(120, 34, |app| {
        app.show_outline = true;
        app.show_references = true;
        app.show_map = true;
    });
    assert_parity_with(120, 34, |app| {
        app.panels.move_to(Panel::FileManager, Side::Right);
        app.panels.move_to(Panel::Assistant, Side::Left);
        app.show_outline = true;
        app.panels.move_to(Panel::Outline, Side::Right);
    });
    assert_parity_with(120, 34, |app| {
        app.editor = None;
    });
}

#[test]
fn the_forge_shell_matches_after_keys_that_open_overlays() {
    let _ = assert_parity();
    for (done, opened) in [(ctrl('p'), "Commands"), (key(KeyCode::Char('?')), "Keys")] {
        let mut hand = demo_app();
        let mut host = ForgeHost::new(demo_app());
        let _ = hand.handle_key(done);
        let _ = host.app_mut().handle_key(done);
        let expected = hand_drawn_at(&mut hand, 120, 34);
        let actual = forge_rendered_at(&mut host, 120, 34);
        let text = text_of(&actual);
        assert_eq!(
            actual, expected,
            "the overlay `{opened}` must match the hand-drawn shell"
        );
        assert!(text.contains(opened), "`{opened}` is drawn");
    }
}
