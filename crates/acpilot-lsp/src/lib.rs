//! Language servers, owned by the daemon rather than by any UI.
//!
//! Empty in the foundation phase (P1). The language-intelligence phase (P7) adds supervision over the same `Host` trait the agents use, so
//! a server can run on the SSH host or inside WSL and still feed the TUI, GUI and
//! browser. Wire types stay isolated behind a `wire` module so a crate swap does
//! not leak outward, and position encoding is negotiated rather than assumed.
//!
//! The design phase's P0-7 probe lives here rather than in `probes/` because the two pieces
//! worth keeping — [`position`] and [`wire`] — are exactly the pieces the language-intelligence phase (P7) would
//! otherwise rewrite. They are tested against real servers, and the probe
//! (`examples/lsp_probe.rs`) is the evidence behind `site/src/content/docs/developers/measurements/lsp-servers.md`.

pub mod client;
pub mod install;
pub mod position;
pub mod session;
pub mod wire;

pub use client::{CancelToken, ClientError, Server};
pub use position::{LineIndex, Position, PositionEncoding};
pub use session::{CompletionItem, Location, Session, SessionError};
