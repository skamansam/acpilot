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
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use gpui_forge_runtime_ratatui::check;
use gpui_forge_runtime_ratatui::forge_spec::{Document, Node};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

/// The names the document's root overlays, in draw order.
const OVERLAYS: [&str; 19] = [
    "About",
    "TransportLog",
    "AgentPin",
    "AgentPicker",
    "SkillPicker",
    "LspPin",
    "LspPicker",
    "TerminalPicker",
    "KeyHints",
    "Palette",
    "Snippets",
    "Grep",
    "Held",
    "Permission",
    "Review",
    "CommitComposer",
    "Lab",
    "FirstRun",
    "Toast",
];

/// The overlays drawn with native ratatui-base layers instead of an alias.
///
/// Each needs two root layers: one clears the card rect and the next draws the
/// `Block` and its `Text` rows.
const NATIVE_OVERLAYS: [&str; 17] = [
    "About",
    "TransportLog",
    "AgentPin",
    "AgentPicker",
    "SkillPicker",
    "LspPin",
    "LspPicker",
    "TerminalPicker",
    "KeyHints",
    "Palette",
    "Snippets",
    "Grep",
    "Held",
    "Permission",
    "Review",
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
fn the_document_uses_native_elements_for_the_menu() {
    let document = document();
    let names = element_names(&document.root);
    assert!(
        !names.contains(&"Menubar") && !names.contains(&"MenuList"),
        "the menu is defined with native ratatui-base elements"
    );
    assert!(
        forge::DOCUMENT.contains("for: $menubar.spans")
            && forge::DOCUMENT.contains("for: $menu.rows"),
        "the document renders the menu bar and open menu from state"
    );
}

#[test]
fn the_document_names_the_shell_layers_and_the_overlay_order() {
    let document = document();
    assert!(
        document.root.control.is_some(),
        "the root is a control block, so each layer gets the full frame"
    );
    let placed = children(&document.root);
    assert_eq!(
        placed.len(),
        3 + OVERLAYS.len() + NATIVE_OVERLAYS.len(),
        "each native card adds one extra clear layer"
    );
    assert_eq!(placed[0].element.name, "VStack");
    assert_eq!(placed[1].element.name, "HStack");
    assert_eq!(placed[2].element.name, "HStack");
    for layer in &placed[..3] {
        assert!(
            layer.element.namespace.is_none(),
            "the shell and menu layers are native Forge elements"
        );
    }
    assert!(
        placed[1].control.is_some() && placed[2].control.is_some(),
        "the menu layers are conditional on the menu state"
    );
    let mut layers = placed[3..].iter();
    for name in OVERLAYS {
        if NATIVE_OVERLAYS.contains(&name) {
            for _ in 0..2 {
                let layer = layers.next().expect("a clear layer and a card layer");
                assert!(
                    layer.element.namespace.is_none(),
                    "{name} is drawn with native Forge elements"
                );
                assert!(
                    layer.control.is_some(),
                    "{name} must be conditional on its overlay state"
                );
            }
            continue;
        }
        let overlay = layers.next().expect("one layer per custom overlay");
        assert_eq!(overlay.element.namespace.as_deref(), Some(forge::ALIAS));
        assert_eq!(overlay.element.name, name);
        assert!(
            overlay.control.is_some(),
            "{name} must be conditional on its overlay state"
        );
    }
    assert!(layers.next().is_none(), "no layer is unaccounted for");
}

/// Apply one key to the hand-drawn app and to the Forge app.
fn press_both(hand: &mut App, host: &mut ForgeHost, event: KeyEvent) {
    let _ = hand.handle_key(event);
    let _ = host.app_mut().handle_key(event);
}

#[test]
fn the_forge_shell_matches_with_a_menu_open() {
    let mut hand = demo_app();
    let mut host = ForgeHost::new(demo_app());
    for event in [key(KeyCode::F(9)), key(KeyCode::Down), key(KeyCode::Down)] {
        press_both(&mut hand, &mut host, event);
    }
    assert_eq!(
        host.app().menu.map(|state| state.items),
        Some(true),
        "the menu list is open"
    );
    let expected = hand_drawn_at(&mut hand, 120, 34);
    let actual = forge_rendered_at(&mut host, 120, 34);
    assert_eq!(
        text_of(&actual),
        text_of(&expected),
        "the native Forge menu must draw the same cells as the hand-drawn menu"
    );
    assert_eq!(
        actual, expected,
        "the native Forge menu must match cell for cell, styles included"
    );
    assert!(
        host.take_errors().is_empty(),
        "the Forge view reported errors"
    );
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
        "SourceControl",
        "Outline",
        "References",
        "ProjectMap",
        "Agents",
        "Editor",
        "Terminal",
    ] {
        assert!(names.contains(&name), "the document places `{name}`");
    }
    for name in [
        "Menubar",
        "MenuList",
        "TabStrip",
        "Status",
        "Stats",
        "LspPin",
        "LspPicker",
        "About",
        "TransportLog",
        "AgentPin",
        "AgentPicker",
        "SkillPicker",
        "TerminalPicker",
        "KeyHints",
        "Palette",
        "Snippets",
        "Grep",
        "Held",
        "Permission",
        "Review",
        "FirstRun",
        "Toast",
    ] {
        assert!(
            !names.contains(&name),
            "`{name}` is defined with native ratatui-base elements"
        );
    }
    assert!(
        forge::DOCUMENT.contains("for: $status.spans")
            && forge::DOCUMENT.contains("for: $stats.spans")
            && forge::DOCUMENT.contains("for: $tab_strip.spans")
            && forge::DOCUMENT.contains("spans: $about.spans")
            && forge::DOCUMENT.contains("spans: $palette.spans")
            && forge::DOCUMENT.contains("for: $lsp_pin.rows")
            && forge::DOCUMENT.contains("for: $lsp_picker.rows"),
        "the document renders the status line, stats bar, tab strip and cards from state"
    );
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
        app.buffer_tabs.clear();
        app.active_buffer = None;
    });
    assert_parity_with(120, 34, |app| {
        app.handle_key(key(KeyCode::F(6)));
    });
    assert_parity_with(120, 34, |app| {
        app.handle_key(key(KeyCode::F(6)));
        app.handle_key(key(KeyCode::Char('t')));
    });
    assert_parity_with(120, 34, |app| {
        app.lsp_servers = vec![acpilot_proto::lsp::LspServerSummary {
            id: "rust-analyzer".to_owned(),
            languages: vec!["rust".to_owned()],
            command: "rust-analyzer".to_owned(),
            status: acpilot_proto::lsp::LspServerStatus::Untrusted,
            installed: true,
            encoding: None,
            extension: Some("acpilot.rust-pack".to_owned()),
            round_trip_ms: None,
        }];
        app.lsp_pin = Some("rust".to_owned());
    });
    assert_parity_with(120, 34, |app| {
        app.lsp_picker = Some(acpilot_tui::app::LspPicker {
            language: "rust".to_owned(),
            loading: false,
            error: None,
            selected: 0,
            rows: vec![
                acpilot_tui::app::LspChoice {
                    id: "rust-analyzer".to_owned(),
                    name: "rust-analyzer".to_owned(),
                    languages: vec!["rust".to_owned()],
                    version: Some("1.0.0".to_owned()),
                    installed: false,
                },
                acpilot_tui::app::LspChoice {
                    id: "rust-analyzer-nightly".to_owned(),
                    name: "rust-analyzer nightly".to_owned(),
                    languages: vec!["rust".to_owned()],
                    version: None,
                    installed: true,
                },
            ],
        });
    });
}

#[test]
fn the_forge_shell_renders_a_changed_file_as_a_native_diff_tab() {
    let mut host = ForgeHost::new(demo_app());
    let _ = host.app_mut().handle_key(key(KeyCode::F(6)));
    let _ = host.app_mut().handle_key(key(KeyCode::Enter));
    assert!(
        host.app().active_diff().is_some(),
        "Enter on a changed file opens a diff tab"
    );
    let actual = forge_rendered_at(&mut host, 120, 34);
    let text = text_of(&actual);
    assert!(
        text.contains("app.rs diff"),
        "the tab strip names the diff: {text}"
    );
    assert!(text.contains("Unified"), "the mode button is drawn: {text}");
    assert!(
        text.contains("diff --git"),
        "the native Diff draws the hunks: {text}"
    );
    assert!(
        host.take_errors().is_empty(),
        "the Forge view reported errors"
    );

    let button = host
        .app()
        .diff_button_area
        .expect("the mode button is drawn");
    let _ = host.app_mut().handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: button.x,
        row: button.y,
        modifiers: KeyModifiers::NONE,
    });
    assert!(
        host.app().active_diff().is_some_and(|tab| tab.split),
        "the button switches the diff to split"
    );
    let actual = forge_rendered_at(&mut host, 120, 34);
    let text = text_of(&actual);
    assert!(
        text.contains("Split"),
        "the button names the split view: {text}"
    );
    assert!(
        host.take_errors().is_empty(),
        "the Forge view reported errors"
    );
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

#[test]
fn the_forge_shell_matches_for_native_overlay_cards() {
    assert_parity_with(120, 34, |app| {
        app.about = true;
    });
    assert_parity_with(120, 34, |app| {
        app.transport_log = Some(acpilot_proto::log::LogTail {
            path: "/tmp/acpilot.log".to_owned(),
            lines: vec!["line one".to_owned(), "line two".to_owned()],
            truncated: true,
        });
    });
    assert_parity_with(120, 34, |app| {
        app.agent_picker = true;
    });
    assert_parity_with(120, 34, |app| {
        app.agent_pin = Some("mock".to_owned());
    });
    assert_parity_with(120, 34, |app| {
        app.skills = vec![acpilot_proto::skills::SkillSummary {
            name: "review".to_owned(),
            description: "Review a change".to_owned(),
            instructions: String::new(),
            source: acpilot_proto::skills::SkillSource::Workspace,
            path: "/tmp/skills/review".to_owned(),
        }];
        app.skill_picker = Some(acpilot_tui::app::SkillPicker {
            agent: "claude".to_owned(),
            selected: 0,
            chosen: std::collections::BTreeSet::from(["review".to_owned()]),
        });
    });
    assert_parity_with(120, 34, |app| {
        app.terminal_picker = true;
    });
    assert_parity_with(120, 34, |app| {
        app.snippet_picker = Some(acpilot_tui::app::SnippetPicker {
            query: "for".to_owned(),
            selected: 0,
            replace: None,
        });
    });
    assert_parity_with(120, 34, |app| {
        app.grep = Some(acpilot_tui::app::GrepSearch {
            query: "term".to_owned(),
            matches: vec![acpilot_proto::file::GrepMatch {
                path: "src/app.rs".to_owned(),
                line: 12,
                text: "let term = 1;".to_owned(),
            }],
            selected: 0,
        });
    });
    assert_parity_with(120, 34, |app| {
        app.held = Some(acpilot_tui::app::HeldConflict {
            path: "src/app.rs".to_owned(),
            disk: "old".to_owned(),
            queued: "new".to_owned(),
            etag: "x".to_owned(),
            merged: None,
            rows: vec!["-old".to_owned(), "+new".to_owned()],
            scroll: 0,
        });
    });
    assert_parity_with(120, 34, |app| {
        app.permission_card = true;
    });
    assert_parity_with(120, 34, |app| {
        let diff = acpilot_demo::demo().diff;
        app.review = Some(acpilot_tui::app::Review {
            accepted: vec![true; diff.hunks.len()],
            diff,
            cursor: 0,
            split: false,
        });
    });
    assert_parity_with(120, 34, |app| {
        app.first_run = true;
    });
    assert_parity_with(120, 34, |app| {
        app.toast = Some(acpilot_tui::app::Toast {
            task: "P6-6",
            feature: "Open file".to_owned(),
        });
    });
}
