//! The TUI's Forge host: the shell as a `base: ratatui` Forge document (P17-5,
//! ADR 0018).
//!
//! `App` stays the state machine. The host writes the shell's renderable pane
//! layout, chrome runs, menu card and card state into Forge state each frame,
//! then renders `acpilot.tui.forge.yaml` through `ForgeView`. The document defines
//! the menu bar, open menu, status line, stats bar, tab strip and overlay cards
//! with native ratatui-base elements, owns the pane columns and the overlay order,
//! and draws the remaining panes through `ForgeLibrary::render`, which dispatches
//! into [`crate::ui`] so the Forge path and the hand-drawn path share one drawing
//! for each region.
//!
//! The feature is on by default. `base-ratatui` links `gpui-forge-runtime` on
//! ratatui 0.30 and its widget set. That feature set is mutually exclusive with
//! `base-gpui-kit` in one build, which is why the workspace declares it under a
//! second dependency key. `--no-default-features` keeps the hand-drawn fallback.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;
use std::sync::OnceLock;

use gpui_forge_runtime_ratatui::check;
use gpui_forge_runtime_ratatui::forge_spec::Node;
use gpui_forge_runtime_ratatui::forge_spec::catalog::{self, Catalog};
use gpui_forge_runtime_ratatui::render::{ForgeLibrary, ForgeView};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use serde_json::{Map, Value, json};

use crate::app::{App, Dividers, MenuAreas, Panel, Viewports};
use crate::ui;

/// The Forge document the TUI shell renders from.
pub const DOCUMENT: &str = include_str!("../acpilot.tui.forge.yaml");

/// The catalog that declares the `acpilot.*` elements the document names.
pub const CATALOG: &str = include_str!("../catalogs/acpilot-tui.catalog.yaml");

/// The `use:` alias the document gives this library: `use: acpilot: acpilot-tui`.
pub const ALIAS: &str = "acpilot";

/// The parsed catalog, built once per process.
fn library_catalog() -> &'static Catalog {
    static PARSED: OnceLock<Catalog> = OnceLock::new();
    PARSED.get_or_init(|| match catalog::from_yaml(CATALOG) {
        Ok(parsed) => parsed,
        Err(diagnostics) => panic!("the acpilot-tui catalog does not parse: {diagnostics:?}"),
    })
}

/// The catalogs the document validates against: the ratatui base, the Forge
/// intrinsics, and this crate's element catalog.
pub fn document_catalogs() -> Vec<Catalog> {
    let mut catalogs = check::catalogs();
    catalogs.push(library_catalog().clone());
    catalogs
}

/// The library that draws the `acpilot.*` elements of the TUI document.
pub struct TuiLibrary {
    app: Rc<RefCell<App>>,
    viewports: Rc<Cell<Viewports>>,
}

impl ForgeLibrary for TuiLibrary {
    fn alias(&self) -> &'static str {
        ALIAS
    }

    fn catalog(&self) -> Option<&Catalog> {
        Some(library_catalog())
    }

    fn render(&self, node: &Node, area: Rect, _view: &mut ForgeView, frame: &mut Frame) -> bool {
        let mut app = self.app.borrow_mut();
        ui::draw_forge_element(frame, &mut app, &node.element.name, area, &self.viewports);
        true
    }
}

/// The TUI shell on the Forge ratatui base.
pub struct ForgeHost {
    app: Rc<RefCell<App>>,
    viewports: Rc<Cell<Viewports>>,
    view: ForgeView,
    area: Rect,
}

impl ForgeHost {
    /// Build a host that owns `app`.
    pub fn new(app: App) -> Self {
        Self::with_shared(Rc::new(RefCell::new(app)))
    }

    /// Build a host over an app the event loop also holds.
    pub fn with_shared(app: Rc<RefCell<App>>) -> Self {
        let viewports = Rc::new(Cell::new(empty_viewports()));
        let mut view = ForgeView::new(check::catalogs());
        view.register_library(TuiLibrary {
            app: app.clone(),
            viewports: viewports.clone(),
        });
        let (document, diagnostics) = check::check(
            DOCUMENT,
            gpui_forge_runtime_ratatui::base::BASE_ID,
            &view.catalogs,
        );
        assert!(
            diagnostics.is_empty(),
            "the TUI Forge document has diagnostics: {diagnostics:?}"
        );
        let document = document
            .unwrap_or_else(|| panic!("the TUI Forge document does not parse: {diagnostics:?}"));
        view.set_document(document);
        Self {
            app,
            viewports,
            view,
            area: Rect::new(0, 0, 80, 24),
        }
    }

    /// The app the host draws, for events and updates.
    pub fn app(&self) -> Ref<'_, App> {
        self.app.borrow()
    }

    /// The app the host draws, mutably, for events and updates.
    pub fn app_mut(&self) -> RefMut<'_, App> {
        self.app.borrow_mut()
    }

    /// Project the state the document reads from `App`.
    pub fn sync_state(&mut self) {
        let state = projection(&self.app.borrow(), self.area);
        self.view.set_state(state);
    }

    /// Draw one frame through the Forge document.
    pub fn draw(&mut self, frame: &mut Frame) -> Viewports {
        let area = frame.area();
        self.area = area;
        self.sync_state();
        self.app.borrow_mut().diff_button_area = None;
        let tab_strip = ui::tab_strip_area(&self.app.borrow(), area);
        self.app.borrow_mut().tab_strip_area = tab_strip;
        let lsb = ui::lsb_area(&self.app.borrow(), ui::status_area(area));
        self.app.borrow_mut().lsb_area = lsb;
        self.viewports
            .set(ui::base_viewports(&self.app.borrow(), area));
        let cursor = {
            let app = self.app.borrow();
            ui::prompt_cursor(&app, area).or_else(|| ui::card_cursor(&app, area))
        };
        self.view.render(frame);
        if let Some((x, y)) = cursor {
            frame.set_cursor_position((x, y));
        }
        self.viewports.get()
    }

    /// The render-time problems the view recorded, drained.
    pub fn take_errors(&mut self) -> Vec<String> {
        self.view.take_errors()
    }
}

/// The shell's visible panes and overlays, as the document's bindings and `if:`
/// conditions read them.
///
/// The document owns the pane order, the widths and the overlay order. This
/// projection says which panes are on each side and how wide a column is.
/// `agent_picker` is false while a pin is up, because the hand-drawn shell draws
/// the pin instead of the picker.
fn projection(app: &App, area: Rect) -> Value {
    let plan = ui::body_plan(app, area);
    let spans = project_runs(&ui::menubar_spans(app), area.width);
    let status = project_runs(&ui::status_runs(app, area.width), area.width);
    let stats = project_runs(&ui::stats_runs(app, area.width), area.width);
    let centre = ui::editor_centre(app, area);
    let tab_strip = project_runs(&ui::tab_strip_runs(app), centre.width);
    let diff = match app.active_diff() {
        Some(tab) => json!({
            "open": true,
            "patch": tab.patch,
            "mode": if tab.split { "split" } else { "unified" },
            "offset": tab.offset,
        }),
        None => json!({
            "open": false,
            "patch": "",
            "mode": "unified",
            "offset": 0,
        }),
    };
    let menu = match ui::menu_card(app, area) {
        Some(card) => json!({
            "open": true,
            "x": card.rect.x,
            "y": card.rect.y,
            "width": card.rect.width,
            "height": card.rect.height,
            "title": card.title,
            "border": color_json(app.theme.accent()),
            "muted": color_json(app.theme.text_muted()),
            "rows": card.rows.iter().map(|row| json!({
                "label": row.label,
                "keys": row.keys,
                "label_width": row.label.chars().count(),
                "keys_width": row.keys.chars().count(),
                "fg": color_json(if row.chosen { app.theme.accent_high() } else { Color::Reset }),
                "bg": color_json(if row.chosen { app.theme.bg_panel() } else { Color::Reset }),
                "weight": if row.chosen { "bold" } else { "normal" },
            })).collect::<Vec<_>>(),
        }),
        None => json!({
            "open": false,
            "x": 0,
            "y": 0,
            "width": 0,
            "height": 0,
            "title": "",
            "border": Value::Null,
            "muted": Value::Null,
            "rows": [],
        }),
    };
    let body = ui::body_area(area);
    let lsp_pin = card_json(ui::lsp_pin_card(app, body));
    let lsp_picker = card_json(ui::lsp_picker_card(app, body));
    let about = native_card_json(ui::card_about(app, body));
    let transport_log = native_card_json(ui::card_transport_log(app, body));
    let agent_pin = native_card_json(ui::card_agent_pin(app, body));
    let agent_picker = native_card_json(ui::card_agent_picker(app, body));
    let skill_picker = native_card_json(ui::card_skill_picker(app, body));
    let terminal_picker = native_card_json(ui::card_terminal_picker(app, body));
    let key_hints = native_card_json(ui::card_key_list(app, body));
    let palette = native_card_json(ui::card_palette(app, body));
    let snippets = native_card_json(ui::card_snippets(app, body));
    let grep = native_card_json(ui::card_grep(app, body));
    let held = native_card_json(ui::card_held(app, body));
    let permission = native_card_json(ui::card_permission(app, body));
    let review = native_card_json(ui::card_review(app, body));
    let first_run = native_card_json(ui::card_first_run(app, body));
    let toast = native_card_json(ui::card_toast(app, body));
    json!({
        "shell": {"ready": true},
        "menubar": {"spans": spans},
        "status": {"spans": status},
        "stats": {"spans": stats},
        "tab_strip": {"spans": tab_strip},
        "diff": diff,
        "menu": menu,
        "lsp_pin": lsp_pin,
        "lsp_picker": lsp_picker,
        "about": about,
        "transport_log": transport_log,
        "agent_pin": agent_pin,
        "agent_picker": agent_picker,
        "skill_picker": skill_picker,
        "terminal_picker": terminal_picker,
        "key_hints": key_hints,
        "palette": palette,
        "snippets": snippets,
        "grep": grep,
        "held": held,
        "permission": permission,
        "review": review,
        "first_run": first_run,
        "toast": toast,
        "layout": {
            "left": plan.left_width > 0,
            "left_width": plan.left_width,
            "right": plan.right_width > 0,
            "right_width": plan.right_width,
            "terminal": app.terminal.is_some(),
            "editor": !app.buffer_tabs.is_empty(),
            "centre": !app.buffer_tabs.is_empty() || !app.diff_tabs.is_empty(),
            "left_files": plan.left(Panel::FileManager),
            "left_source": plan.left(Panel::SourceControl),
            "left_outline": plan.left(Panel::Outline),
            "left_references": plan.left(Panel::References),
            "left_project_map": plan.left(Panel::ProjectMap),
            "left_assistant": plan.left(Panel::Assistant),
            "right_files": plan.right(Panel::FileManager),
            "right_source": plan.right(Panel::SourceControl),
            "right_outline": plan.right(Panel::Outline),
            "right_references": plan.right(Panel::References),
            "right_project_map": plan.right(Panel::ProjectMap),
            "right_assistant": plan.right(Panel::Assistant),
        },
        "overlay": {
            "lsp_pin": app.lsp_pin.is_some(),
            "lsp_picker": app.lsp_picker.is_some(),
            "commit_composer": app.commit.is_some(),
            "lab": app.lab.is_some(),
        }
    })
}

/// One shared card as native Forge state, or a closed placeholder.
fn native_card_json(card: Option<ui::Card>) -> Value {
    match card {
        Some(card) => json!({
            "open": true,
            "x": card.rect.x,
            "y": card.rect.y,
            "width": card.rect.width,
            "height": card.rect.height,
            "title": card.title,
            "border": color_json(card.border),
            "spans": card_spans(&card.lines),
        }),
        None => json!({
            "open": false,
            "x": 0,
            "y": 0,
            "width": 0,
            "height": 0,
            "title": "",
            "border": Value::Null,
            "spans": [],
        }),
    }
}

/// Styled lines as a flat list of Forge span maps.
///
/// Each line ends its last span with a newline. The runtime splits a span on
/// newlines into lines, so the flat list keeps the exact line breaks and styles.
fn card_spans(lines: &[Line<'_>]) -> Vec<Value> {
    let mut runs = Vec::new();
    for line in lines {
        let mut line_runs = Vec::new();
        for span in &line.spans {
            let mut parts = span.content.split('\n').peekable();
            while let Some(part) = parts.next() {
                if !part.is_empty() {
                    line_runs.push(span_json(part, span.style));
                }
                if parts.peek().is_some() {
                    flush_line(&mut runs, &mut line_runs);
                }
            }
        }
        flush_line(&mut runs, &mut line_runs);
    }
    runs
}

/// End one line: put a newline on its last span, or emit an empty line.
fn flush_line(runs: &mut Vec<Value>, line_runs: &mut Vec<Value>) {
    if line_runs.is_empty() {
        runs.push(json!({"text": "\n"}));
        return;
    }
    if let Some(last) = line_runs.last_mut()
        && let Some(map) = last.as_object_mut()
    {
        let text = map.get("text").and_then(Value::as_str).unwrap_or("");
        map.insert("text".to_owned(), Value::String(format!("{text}\n")));
    }
    runs.append(line_runs);
}

/// One styled run as a Forge span map.
fn span_json(text: &str, style: Style) -> Value {
    let mut map = Map::new();
    map.insert("text".to_owned(), Value::String(text.to_owned()));
    if let Some(fg) = style.fg {
        let color = color_json(fg);
        if !color.is_null() {
            map.insert("color".to_owned(), color);
        }
    }
    if let Some(bg) = style.bg {
        let color = color_json(bg);
        if !color.is_null() {
            map.insert("background".to_owned(), color);
        }
    }
    if style.add_modifier.contains(Modifier::BOLD) {
        map.insert("weight".to_owned(), json!("bold"));
    }
    if style.add_modifier.contains(Modifier::ITALIC) {
        map.insert("italic".to_owned(), json!(true));
    }
    if style.add_modifier.contains(Modifier::UNDERLINED) {
        map.insert("underline".to_owned(), json!(true));
    }
    if style.add_modifier.contains(Modifier::DIM) {
        map.insert("dim".to_owned(), json!(true));
    }
    if style.add_modifier.contains(Modifier::REVERSED) {
        map.insert("reverse".to_owned(), json!(true));
    }
    Value::Object(map)
}

/// One shared overlay card as Forge state, or a closed placeholder.
fn card_json(card: Option<(Rect, ui::OverlayCard)>) -> Value {
    match card {
        Some((rect, card)) => json!({
            "open": true,
            "x": rect.x,
            "y": rect.y,
            "width": rect.width,
            "height": rect.height,
            "title": format!(" {} ", card.title),
            "border": color_json(card.border),
            "rows": card.rows.iter().map(|row| json!({
                "text": row.text,
                "fg": color_json(row.fg),
                "weight": if row.bold { "bold" } else { "normal" },
            })).collect::<Vec<_>>(),
        }),
        None => json!({
            "open": false,
            "x": 0,
            "y": 0,
            "width": 0,
            "height": 0,
            "title": "",
            "border": Value::Null,
            "rows": [],
        }),
    }
}

/// Styled runs as native Forge `Text` items, clipped at the frame edge.
///
/// A Forge `Text` holds one style, so a row of styled spans is an `HStack` of
/// `Text` runs. Clip the runs here so the `HStack` never squeezes its chunks.
fn project_runs(runs: &[ui::ShellSpan], width: u16) -> Vec<Value> {
    let mut remaining = usize::from(width);
    runs.iter()
        .filter_map(|run| {
            if remaining == 0 || run.text.is_empty() {
                return None;
            }
            let mut text = run.text.clone();
            let count = text.chars().count();
            if count > remaining {
                text = text.chars().take(remaining).collect();
            }
            let width = text.chars().count();
            remaining -= width;
            Some(json!({
                "text": text,
                "width": width,
                "fg": color_json(run.fg),
                "bg": color_json(run.bg),
                "weight": if run.bold { "bold" } else { "normal" },
                "italic": run.italic,
                "underline": run.underline,
            }))
        })
        .collect()
}

/// A ratatui colour as a Forge style value. `Reset` becomes null so the style
/// entry leaves the terminal default in place.
fn color_json(color: Color) -> Value {
    match color {
        Color::Reset => Value::Null,
        Color::Rgb(red, green, blue) => Value::String(format!("#{red:02x}{green:02x}{blue:02x}")),
        Color::Black => json!("black"),
        Color::White => json!("white"),
        Color::Red => json!("red"),
        Color::Green => json!("green"),
        Color::Yellow => json!("yellow"),
        Color::Blue => json!("blue"),
        Color::Magenta => json!("magenta"),
        Color::Cyan => json!("cyan"),
        Color::Gray => json!("gray"),
        Color::DarkGray => json!("darkgray"),
        Color::LightRed => json!("orange"),
        Color::LightMagenta => json!("pink"),
        // Forge names no bright green, yellow, blue or cyan. A hex value keeps
        // the exact tone for those colours.
        Color::LightGreen => json!("#90ee90"),
        Color::LightYellow => json!("#ffffe0"),
        Color::LightBlue => json!("#add8e6"),
        Color::LightCyan => json!("#e0ffff"),
        Color::Indexed(index) => Value::String(format!("#{index:02x}{index:02x}{index:02x}")),
    }
}

/// The viewports before the first frame draws.
fn empty_viewports() -> Viewports {
    Viewports {
        terminal: acpilot_proto::terminal::TerminalSize { cols: 1, rows: 1 },
        transcript: None,
        dividers: Dividers {
            tree: None,
            sidebar: None,
            left: 0,
            right: 0,
        },
        menu: MenuAreas::default(),
        editor: None,
        files: None,
        sessions: None,
        terminal_area: None,
    }
}
