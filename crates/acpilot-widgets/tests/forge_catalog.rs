//! The catalog, read by Forge's own parser.
//!
//! `catalog.rs` embeds the file and a test asserts it names the elements. That is a
//! test about this crate's text. This one is about Forge's opinion: the compiler
//! parses the same bytes, and a prop or a `type:` it refuses would be a document that
//! no compiler accepts. `forge-spec` is a dev-dependency, so the workspace gate runs
//! this on every pass without linking a graphics stack.

use acpilot_widgets::catalog::{ALIAS, CATALOG};
use forge_spec::catalog::{Catalog, Children};

/// The shipped catalog, through the parser that compiles a document.
fn parsed() -> Catalog {
    match forge_spec::catalog::from_yaml(CATALOG) {
        Ok(catalog) => catalog,
        Err(diagnostics) => panic!("the shipped catalog does not parse: {diagnostics:?}"),
    }
}

#[test]
fn forge_parses_the_catalog_this_crate_ships() {
    let catalog = parsed();
    assert_eq!(catalog.library, "acpilot-widgets");
    for element in [
        "Transcript",
        "Terminal",
        "Profiles",
        "Palette",
        "Source",
        "Stats",
        "Header",
        "Footer",
        "About",
        "Composer",
    ] {
        assert!(
            catalog.element(element).is_some(),
            "Forge's parser dropped {element} from the catalog"
        );
    }
}

#[test]
fn the_alias_a_document_writes_is_the_one_the_crate_names() {
    assert_eq!(ALIAS, "acpilot");
    assert!(
        CATALOG.contains("library: acpilot-widgets"),
        "a document writes `use: {ALIAS}: acpilot-widgets`"
    );
}

/// One shell pane, as this test reads it out of the catalog.
struct Pane {
    name: &'static str,
    /// Every prop a document writes, and the type the compiler holds it to.
    props: &'static [(&'static str, &'static str)],
    /// Every event the host may dispatch.
    events: &'static [&'static str],
}

/// The four panes the desktop shell draws, as a document states them.
///
/// A document that names a prop the catalog does not declare does not compile, so
/// this list is the document's vocabulary. This test pins it here rather than leaving
/// it to the YAML, because a prop that quietly disappears would fail in a document
/// instead.
#[test]
fn a_shell_pane_declares_the_props_and_events_that_draw_it() {
    let catalog = parsed();
    let panes = [
        Pane {
            name: "Profiles",
            props: &[("items", "list<map>"), ("selected", "number")],
            events: &["select"],
        },
        Pane {
            name: "Palette",
            props: &[
                ("query", "string"),
                ("placeholder", "string"),
                ("items", "list<map>"),
                ("selected", "number"),
                ("empty", "string"),
            ],
            events: &["choose", "dismiss"],
        },
        Pane {
            name: "Source",
            props: &[
                ("branch", "string"),
                ("paths", "list<map>"),
                ("lines", "list<map>"),
                ("selected", "number"),
                ("staged", "number"),
                ("loading", "bool"),
                ("error", "string"),
            ],
            events: &[
                "select",
                "refresh",
                "stage",
                "unstage",
                "stage_hunk",
                "discard",
                "checkout",
                "confirm",
                "cancel",
            ],
        },
        Pane {
            name: "Stats",
            props: &[
                ("items", "list<map>"),
                ("show_sources", "bool"),
                ("empty", "string"),
            ],
            events: &[],
        },
        Pane {
            name: "Header",
            props: &[("title", "string")],
            events: &[],
        },
        Pane {
            name: "Footer",
            props: &[
                ("profile", "string"),
                ("detail", "string"),
                ("hints", "string"),
            ],
            events: &[],
        },
        Pane {
            name: "About",
            props: &[
                ("items", "list<map>"),
                ("title", "string"),
                ("tagline", "string"),
                ("close", "string"),
            ],
            events: &["close"],
        },
        Pane {
            name: "Composer",
            props: &[
                ("text", "string"),
                ("placeholder", "string"),
                ("session", "string"),
                ("staged", "number"),
                ("note", "string"),
                ("hint", "string"),
            ],
            events: &[
                "draft",
                "review",
                "confirm",
                "cancel",
                "next_session",
                "previous_session",
                "close",
            ],
        },
    ];
    for pane in &panes {
        let element = catalog
            .element(pane.name)
            .unwrap_or_else(|| panic!("Forge's parser dropped {} from the catalog", pane.name));
        assert_eq!(
            element.children,
            Children::None,
            "{} is a pane, not a container a document nests things in",
            pane.name
        );
        for (name, ty) in pane.props {
            let prop = element
                .prop(name)
                .unwrap_or_else(|| panic!("{} no longer declares `{name}`", pane.name));
            assert_eq!(
                prop.ty.to_string(),
                *ty,
                "{} `{name}` changed type",
                pane.name
            );
        }
        for name in pane.events {
            assert!(
                element.event(name).is_some(),
                "{} no longer declares the `{name}` event",
                pane.name
            );
        }
    }
}

/// Every list a pane draws from state, and the pane it belongs to.
///
/// The source pane draws two, because a path list and a diff are different reads.
/// The assertion is the same for each: a list a host holds has to take `bind`, or the
/// document cannot follow the daemon.
#[test]
fn every_list_a_pane_draws_takes_a_binding() {
    let catalog = parsed();
    let lists = [
        ("Profiles", "items"),
        ("Palette", "items"),
        ("Source", "paths"),
        ("Source", "lines"),
        ("Stats", "items"),
    ];
    for (pane, list) in lists {
        let prop = catalog
            .element(pane)
            .and_then(|element| element.prop(list))
            .unwrap_or_else(|| panic!("{pane} no longer declares `{list}`"));
        assert!(
            prop.bindable,
            "{pane}.{list} must take `bind $path`: one state object repaints every pane"
        );
    }
}

/// A prop whose type is a closed set of words.
fn words(catalog: &Catalog, element: &str, prop: &str) -> Vec<String> {
    match catalog
        .element(element)
        .and_then(|held| held.prop(prop))
        .map(|held| held.ty.clone())
    {
        Some(forge_spec::catalog::PropType::Enum(values)) => values,
        other => panic!("{element}.{prop} is not an enum: {other:?}"),
    }
}

/// The words a document may write are the words the shell draws.
///
/// A word the catalog does not list fails a document rather than drawing nothing, so
/// the list is the contract. `confirm` is in both lists on purpose: a transport that
/// is reconnecting and a commit that waits for a yes are different facts.
#[test]
fn the_word_props_name_the_words_the_shell_draws() {
    let catalog = parsed();
    assert_eq!(
        words(&catalog, "Header", "transport"),
        ["connected", "degraded", "disconnected", "reconnecting"],
        "the four transport words the badge draws"
    );
    assert_eq!(
        words(&catalog, "Composer", "state"),
        ["edit", "drafting", "committing", "confirm"],
        "the four composer states the title names"
    );
}

#[test]
fn the_palette_sends_the_command_and_not_the_row() {
    let catalog = parsed();
    let choose = catalog
        .element("Palette")
        .and_then(|element| element.event("choose"))
        .expect("Palette declares `choose`");
    assert_eq!(
        choose.payload.as_deref(),
        Some("command"),
        "a filter that reorders rows must not change what Enter runs"
    );
}

#[test]
fn the_stats_bar_dispatches_nothing() {
    let catalog = parsed();
    let stats = catalog.element("Stats").expect("Stats is in the catalog");
    assert!(
        stats.events.is_empty(),
        "the bar has no action: the palette row and the key binding carry the toggle"
    );
}
