//! The catalog, read by Forge's own parser.
//!
//! `catalog.rs` embeds the file and a test asserts it names the elements. That is a
//! test about this crate's text. This one is about Forge's opinion: the compiler
//! parses the same bytes, and a prop or a `type:` it refuses would be a document that
//! no compiler accepts. `forge-spec` is a dev-dependency, so the workspace gate runs
//! this on every pass without linking a graphics stack.

use acpilot_widgets::catalog::{ALIAS, CATALOG};

#[test]
fn forge_parses_the_catalog_this_crate_ships() {
    let catalog = match forge_spec::catalog::from_yaml(CATALOG) {
        Ok(catalog) => catalog,
        Err(diagnostics) => panic!("the shipped catalog does not parse: {diagnostics:?}"),
    };
    assert_eq!(catalog.library, "acpilot-widgets");
    for element in ["Transcript", "Terminal"] {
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
