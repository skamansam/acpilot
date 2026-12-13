//! The acpilot half of a Forge document.
//!
//! Forge owns the mechanisms a native client needs: the window, the keymap, the
//! list that virtualises rows, the batched state update and the theme block. This
//! crate owns the acpilot semantics those mechanisms render, so the TUI, the
//! desktop window and the document they both load cannot disagree about what a
//! turn, a terminal frame or a colour means.
//!
//! Three pieces live here, one per P17 ticket:
//!
//! * [`transcript`] folds [`acpilot_proto::event::SessionEvent`]s into the rows a
//!   `VirtualList` row template draws (P17-2).
//! * [`terminal`] dedupes the byte frames a reattached pane receives and names the
//!   sequence it resumed from (P17-3).
//! * [`theme`] turns an [`acpilot_extensions::theme::AppliedTheme`] into the colour
//!   map a Forge `theme:` block takes, and reports a live change once (P17-4).
//!
//! The data types are the contract. A host that draws them reads this crate.
//! It does not spell the row kinds, the gap rule or the token names a second
//! time.

pub mod catalog;
/// The `ForgeLibrary` a host registers, behind the `forge` feature.
#[cfg(feature = "forge")]
pub mod forge_library;
pub mod terminal;
pub mod theme;
pub mod transcript;
