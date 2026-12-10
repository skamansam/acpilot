//! Hosts: the machine whose filesystem and processes a workspace lives on.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Opaque host identifier, assigned by the daemon.
pub type HostId = String;

/// How the daemon reaches a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HostKind {
    /// The machine the daemon runs on.
    Local,
    /// A remote machine over SSH.
    Ssh,
    /// A WSL distribution on a Windows host.
    Wsl,
}

/// What a host can actually do.
///
/// Capabilities are discovered rather than assumed: a host that cannot spawn
/// processes still edits files. The UIs need to know that before offering an
/// agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct HostCapabilities {
    /// Can the daemon read and write files here?
    pub filesystem: bool,
    /// Can the daemon allocate a PTY here?
    pub pty: bool,
    /// Can the daemon spawn agent processes here?
    pub spawn: bool,
    /// Can the daemon run language servers here?
    pub lsp: bool,
}

/// What the daemon last observed of a host's transport.
///
/// The four states exist because "no answer" is not "dead" ([issue
/// #405](https://github.com/skamansam/acpilot/issues/405)). A host under a build can
/// leave a pipe silent for seconds while its process table is intact. A client that
/// treats that silence as a disconnect throws a workspace away. Only `Disconnected`
/// means the pipe ended or the helper exited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransportState {
    /// The last call answered, or a liveness probe did.
    Connected,
    /// The transport is alive and did not answer a probe in time. The host is busy.
    Degraded,
    /// The pipe ended, the helper exited, or the transport refused the connection.
    Disconnected,
    /// The daemon is establishing a replacement transport after one of the above.
    Reconciling,
}

impl TransportState {
    /// The state a set of hosts adds up to: the worst one.
    ///
    /// One badge stands for the daemon, and a healthy local host does not cancel a
    /// stalled remote one. `None` when the daemon has no host state yet, which is
    /// not the same as every host connected.
    #[must_use]
    pub fn worst(states: impl IntoIterator<Item = Self>) -> Option<Self> {
        states.into_iter().max_by_key(|state| match state {
            Self::Connected => 0,
            Self::Reconciling => 1,
            Self::Degraded => 2,
            Self::Disconnected => 3,
        })
    }
}

/// The body of `POST /v1/hosts`.
///
/// The kind decides what `address` means: `user@machine` or `machine` for `ssh`,
/// a distribution name for `wsl`, and nothing for `local`, which is always listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CreateHostRequest {
    /// How the daemon would reach the host.
    pub kind: HostKind,
    /// What the transport needs to name it, absent for the local host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// A host as returned by `GET /v1/hosts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct HostSummary {
    /// Host identifier.
    pub id: HostId,
    /// Human-readable label.
    pub label: String,
    /// Transport used to reach the host.
    pub kind: HostKind,
    /// Whether the last connection attempt succeeded.
    pub connected: bool,
    /// What the daemon last observed of the transport. Absent until the daemon
    /// reaches the host once. `degraded` is a live host that is too busy to answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<TransportState>,
    /// Negotiated capabilities, absent until the host has been reached once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<HostCapabilities>,
}

#[cfg(test)]
mod tests {
    use super::TransportState;

    #[test]
    fn the_worst_host_is_the_one_the_badge_reports() {
        assert_eq!(
            TransportState::worst(std::iter::empty()),
            None,
            "no host observed is not every host being connected"
        );
        assert_eq!(
            TransportState::worst([TransportState::Connected, TransportState::Connected]),
            Some(TransportState::Connected)
        );
        assert_eq!(
            TransportState::worst([
                TransportState::Connected,
                TransportState::Reconciling,
                TransportState::Degraded,
            ]),
            Some(TransportState::Degraded),
            "a healthy host does not cancel a stalled one"
        );
        assert_eq!(
            TransportState::worst([TransportState::Degraded, TransportState::Disconnected]),
            Some(TransportState::Disconnected)
        );
    }
}
