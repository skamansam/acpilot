//! The native desktop app, on gpui.
//!
//! The GUI is the second UI over the same daemon API, so nothing here is
//! allowed to hold domain logic: if the TUI cannot do something, the GUI should
//! not be able to either. The desktop phase's task P10-2 opens with the shell:
//! a window, the shared theme tokens, and the profiles it launched with.
//!
//! Two layers, and the split is deliberate:
//!
//! * [`theme`], [`profiles`], [`palette`], [`stats`] and [`keymap`] are plain data
//!   and are tested without a window. They are the part that must be right before a
//!   pixel is drawn, and they compile on a machine with no graphics stack at all.
//! * [`app`] is the gpui view, behind the `gui` feature. It is off by default so
//!   `cargo test --workspace` does not compile a renderer (or need
//!   `libxkbcommon-x11` to link) before there is something worth drawing.
//! * [`platform`] is the operating-system seam: today the single-instance
//!   socket that lets a second launch reuse the running process instead of
//!   paying for a device before the first frame. It is not GPU code, so it is
//!   compiled and tested without the feature.
//!
//! Framework decision and the pin: `site/src/content/docs/developers/decisions/0009-gui-framework.md`.

pub mod daemon;
pub mod keymap;
pub mod palette;
pub mod platform;
pub mod profiles;
// The source-control pane's state, away from gpui: the same status and patch the
// TUI draws, and a composer whose confirmation is testable without a window.
pub mod source;
pub mod stats;
pub mod theme;

#[cfg(feature = "gui")]
pub mod app;

#[cfg(feature = "gui")]
pub use app::Shell;
