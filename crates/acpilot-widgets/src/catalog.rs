//! The catalog a Forge document imports.
//!
//! The file is the contract between a document and this crate: the element names,
//! their props and the events a host may dispatch. This crate embeds the file, so
//! a host registers the library without shipping a second copy. The compiler reads
//! the same bytes, so the document's validation and the host's rendering cannot
//! name different shapes.
//!
//! `catalog.library` is `acpilot-widgets`, which is what `use: acpilot:
//! acpilot-widgets` imports. The alias `acpilot` is the document's choice, not this
//! file's.

/// The catalog manifest, as the Forge compiler validates it.
pub const CATALOG: &str = include_str!("../catalogs/acpilot-widgets.catalog.yaml");

/// The `use:` alias a document gives this library: `use: acpilot:
/// acpilot-widgets`.
///
/// It is a constant here because the document and the host have to agree on it. A
/// host that spells it itself can spell it wrong.
pub const ALIAS: &str = "acpilot";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_names_the_library_a_document_imports() {
        assert!(CATALOG.contains("library: acpilot-widgets"));
        assert!(CATALOG.contains("catalog: \"1.0\""));
    }

    #[test]
    fn every_element_the_host_renders_is_in_the_catalog() {
        for element in [
            "  Transcript:",
            "  Terminal:",
            "  Profiles:",
            "  Palette:",
            "  Source:",
            "  Stats:",
            "  Header:",
            "  Footer:",
            "  About:",
            "  Composer:",
        ] {
            assert!(
                CATALOG.contains(element),
                "the catalog no longer declares {element}"
            );
        }
    }

    #[test]
    fn the_alias_the_document_imports_is_the_one_a_host_registers() {
        assert_eq!(ALIAS, "acpilot");
    }
}
