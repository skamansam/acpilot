//! `acpilot doctor`: what this machine has, and what is missing.
//!
//! First run is allowed to be empty. The editor opens a directory with no
//! profile, no `agents.toml` and no language server, so this command's job is to
//! say what is there rather than to demand setup. It starts no daemon, writes no
//! file, and asks no keyring for a value: a report is a read. The one process it
//! may start is a declared `acp-stdio` agent, so the report can say whether it
//! speaks ACP rather than merely whether its command exists.
//!
//! The one failure is a thing that is *declared* and cannot run — a profile that
//! exists without a `config.toml`, a manifest that does not parse, an agent whose
//! command is not on `PATH`, or an agent that never answers `initialize`. A
//! machine with none of those but nothing set up is healthy, which is the
//! difference between a doctor and a toll booth.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acpilot_agent::{AgentSpec, KeyringResolver, Registry, Transport};
use acpilot_profile::Profile;
use acpilot_profile::project::Root;
use acpilot_profile::settings::Cascade;
use acpilot_proto::API_PREFIX;

/// Programs a person is likely to have already installed as an agent.
///
/// Detection only: Acpilot never starts one of these because it was found. The
/// list is what `doctor` looks for so a first-time user can see that the agent
/// they already use is one `agents.toml` line away.
pub const AGENT_PROGRAMS: &[&str] = &["claude", "codex", "gemini", "freebuff"];

/// What one declared agent said when asked to `initialize`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake {
    /// Display name from the manifest.
    pub agent: String,
    /// The command that was started.
    pub command: String,
    /// The answer, or why there was none.
    pub outcome: HandshakeOutcome,
}

/// The answer to one ACP `initialize`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandshakeOutcome {
    /// The agent completed the handshake.
    Answered {
        /// The name the agent reports for itself.
        name: Option<String>,
        /// The version the agent reports.
        version: Option<String>,
        /// The protocol version it agreed to.
        protocol: String,
    },
    /// The agent did not complete the handshake.
    Failed {
        /// Why, in the transport's or the agent's words.
        message: String,
    },
}

impl HandshakeOutcome {
    /// An agent that completed the handshake.
    #[must_use]
    pub fn answered(
        name: Option<String>,
        version: Option<String>,
        protocol: impl Into<String>,
    ) -> Self {
        Self::Answered {
            name,
            version,
            protocol: protocol.into(),
        }
    }

    /// An agent that did not complete the handshake.
    #[must_use]
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
        }
    }
}

/// What the health probe found, without starting anything.
///
/// A daemon that is not running is not a failure: the TUI starts one on demand,
/// and a report that called first run broken would be a toll booth. The endpoint
/// is the one `tui` would use, so the line answers the question a person actually
/// has when a launch misbehaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Daemon {
    /// The endpoint that was asked.
    pub endpoint: String,
    /// The answer, or why there was none.
    pub state: DaemonState,
}

/// The answer to `GET /v1/health`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonState {
    /// A daemon answered with its version and, when it serves one, a workspace.
    Running {
        /// The daemon's version.
        version: String,
        /// The workspace id it serves, when it has one.
        workspace: Option<String>,
    },
    /// Something answered, but refused the token.
    ///
    /// Reachability is still proved: the remedy is a token, not a launch.
    Refused {
        /// HTTP status the daemon sent, normally `401`.
        status: u16,
    },
    /// Nothing answered at the endpoint.
    Down {
        /// Why, in the transport's words.
        reason: String,
    },
}

impl Daemon {
    /// The line `Report::render` prints.
    fn render(&self) -> String {
        match &self.state {
            DaemonState::Running { version, workspace } => {
                let mut line = format!("{} · running · {version}", self.endpoint);
                if let Some(workspace) = workspace {
                    line.push_str(&format!(" · workspace {workspace}"));
                }
                line
            }
            DaemonState::Refused { status } => {
                format!(
                    "{} · answered {status} · the token was refused",
                    self.endpoint
                )
            }
            DaemonState::Down { reason } => {
                format!("{} · not reachable · {reason}", self.endpoint)
            }
        }
    }
}

/// What `doctor` found on one machine, as data so a test can read it without a
/// terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Where settings and profiles live.
    pub config: PathBuf,
    /// The profile line, already resolved: a profile need not exist.
    pub profile: String,
    /// The five roots the profile owns, and whether each is there.
    pub roots: Vec<(String, PathBuf, bool)>,
    /// Whether a build from before profiles left files at the roots.
    pub pre_profile: bool,
    /// Keys a settings file set that this build cannot use, with the file that
    /// wrote them. An empty list is the ordinary case.
    pub unknown: Vec<String>,
    /// The directory the launch is about.
    pub workspace: PathBuf,
    /// `.acpilot/config.toml`, when the workspace is a project.
    pub project: Option<PathBuf>,
    /// The daemon probe: reachable, refused, or not running.
    pub daemon: Daemon,
    /// Agents the profile declares, in file order.
    pub declared: Vec<Declared>,
    /// The one declared agent that was asked to `initialize`, if there was one.
    pub handshake: Option<Handshake>,
    /// Candidate agent programs found on `PATH`.
    pub on_path: Vec<&'static str>,
    /// Candidate agent programs not found on `PATH`.
    pub missing: Vec<&'static str>,
    /// Language servers this build knows, and whether each is installed.
    pub servers: Vec<Server>,
    /// Anything that is configured but cannot work.
    pub problems: Vec<String>,
}

/// One agent a profile declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// Display name from the manifest.
    pub name: String,
    /// The command the agent would spawn, when its transport has one.
    pub command: Option<String>,
    /// Whether that command is on `PATH`.
    pub installed: bool,
}

/// One language server the daemon can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// The LSP language id.
    pub language: &'static str,
    /// The program the daemon would spawn.
    pub program: &'static str,
    /// Whether it is on `PATH`.
    pub installed: bool,
}

impl Report {
    /// Whether everything that is configured can actually run.
    ///
    /// A machine with no profile and no agents is healthy: that is the first-run
    /// state, not a broken one. Only a declared thing that cannot work fails.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }

    /// The report as a person reads it.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "acpilot {} · api {API_PREFIX}\n",
            acpilot_core::VERSION
        ));
        out.push_str(&format!("config     {}\n", self.config.display()));
        out.push_str(&format!("profile    {}\n", self.profile));
        for (name, path, present) in &self.roots {
            let state = if *present { "present" } else { "missing" };
            out.push_str(&format!("  {name:<8} {} · {state}\n", path.display()));
        }
        for unknown in &self.unknown {
            out.push_str(&format!("  unknown  {unknown}\n"));
        }
        if self.pre_profile {
            out.push_str(
                "layout     pre-profile files at the roots · acpilot profile adopt moves them into \
                 default\n",
            );
        }
        out.push_str(&format!("workspace  {}\n", self.workspace.display()));
        match &self.project {
            Some(path) => out.push_str(&format!("project    {}\n", path.display())),
            None => out.push_str("project    none · temporary root, nothing is written\n"),
        }
        out.push_str(&format!("daemon     {}\n", self.daemon.render()));

        out.push_str("\nAgents\n");
        if self.declared.is_empty() {
            out.push_str("  declared   none · the editor works without one\n");
        } else {
            for agent in &self.declared {
                match (&agent.command, agent.installed) {
                    (Some(command), true) => {
                        out.push_str(&format!("  declared   {} · {command}\n", agent.name));
                    }
                    (Some(command), false) => {
                        out.push_str(&format!(
                            "  declared   {} · {command} · missing from PATH\n",
                            agent.name
                        ));
                    }
                    (None, _) => {
                        out.push_str(&format!(
                            "  declared   {} · remote, no local command\n",
                            agent.name
                        ));
                    }
                }
            }
        }
        if let Some(handshake) = &self.handshake {
            match &handshake.outcome {
                HandshakeOutcome::Answered {
                    name,
                    version,
                    protocol,
                } => {
                    let identity = name.as_deref().unwrap_or("unnamed");
                    let line = match version {
                        Some(version) => format!("{identity} {version}"),
                        None => identity.to_owned(),
                    };
                    out.push_str(&format!(
                        "  handshake  {} · {line} · ACP {protocol}\n",
                        handshake.agent
                    ));
                }
                HandshakeOutcome::Failed { message } => out.push_str(&format!(
                    "  handshake  {} · no answer: {message}\n",
                    handshake.agent
                )),
            }
        }
        if !self.on_path.is_empty() {
            out.push_str(&format!("  on PATH    {}\n", self.on_path.join(", ")));
        }
        if !self.missing.is_empty() {
            out.push_str(&format!("  missing    {}\n", self.missing.join(", ")));
        }

        out.push_str("\nLanguage servers\n");
        if self.servers.is_empty() {
            out.push_str("  none · this build knows no server\n");
        } else {
            for server in &self.servers {
                let state = if server.installed {
                    "installed"
                } else {
                    "missing"
                };
                out.push_str(&format!(
                    "  {:<12} {:<30} {state}\n",
                    server.language, server.program
                ));
            }
        }

        if !self.problems.is_empty() {
            out.push_str("\nProblems\n");
            for problem in &self.problems {
                out.push_str(&format!("  ! {problem}\n"));
            }
        }
        out
    }
}

/// Collect the report for `path` (or this directory) under `profile_name`.
///
/// `installed` answers whether a program is on `PATH`; the binary passes the
/// daemon's own lookup, and a test passes a table. `probe` answers the one
/// handshake: it is called at most once, for the first declared `acp-stdio`
/// agent whose command is on `PATH`. The binary supplies a runtime; a test
/// supplies a table. `daemon` is the answer the binary already got from
/// `/v1/health`, so this function starts nothing and waits for nothing.
/// Nothing else is injected: the filesystem answers the rest.
///
/// # Errors
///
/// The root cannot be resolved — the current directory is unreadable, or a named
/// path does not exist. Everything after that is a finding in the report rather
/// than an error, because a wrong profile or manifest is what a doctor is for.
pub fn collect(
    path: Option<&Path>,
    profile_name: &str,
    installed: &dyn Fn(&str) -> bool,
    probe: &dyn Fn(&AgentSpec) -> HandshakeOutcome,
    daemon: Daemon,
) -> Result<Report, String> {
    let root = Root::resolve(path).map_err(|error| error.to_string())?;
    let mut problems = Vec::new();
    // A settings file that does not parse is a problem reported, not a reason to
    // stop: the rest of the report is still what someone needs to fix it.
    if let Err(error) = root.settings() {
        problems.push(error.to_string());
    }

    let profile_dir = acpilot_profile::profiles_dir().join(profile_name);
    let mut declared = Vec::new();
    let mut handshake = None;
    let mut roots = Vec::new();
    let mut unknown = Vec::new();
    let profile = if !profile_dir.exists() {
        format!(
            "{profile_name} · {} · not created yet (not required)",
            profile_dir.display()
        )
    } else {
        match Profile::named(profile_name) {
            Ok(profile) => {
                let manifest = profile.agents_path();
                if manifest.is_file() {
                    load_declared(
                        profile_name,
                        &manifest,
                        installed,
                        probe,
                        &mut declared,
                        &mut handshake,
                        &mut problems,
                    );
                }
                if let Some(id) = profile.id() {
                    let owned = acpilot_profile::ProfileRoots::for_id(&id);
                    roots = [
                        ("config".to_owned(), owned.config),
                        ("data".to_owned(), owned.data),
                        ("cache".to_owned(), owned.cache),
                        ("state".to_owned(), owned.state),
                        ("runtime".to_owned(), owned.runtime),
                    ]
                    .into_iter()
                    .map(|(name, path)| {
                        let present = path.exists();
                        (name, path, present)
                    })
                    .collect();
                }
                // The same cascade a launch reads, so a key this build ignores is
                // reported from the file that set it rather than guessed at here.
                let project_config = root
                    .project()
                    .map(acpilot_profile::project::Project::config_path);
                if let Ok(cascade) = Cascade::for_launch(
                    Some(&acpilot_profile::user_config_path()),
                    project_config.as_deref(),
                    Some(&profile),
                ) {
                    for warning in cascade.unknown_keys() {
                        unknown.push(format!("{} · from {}", warning.key, warning.origin));
                    }
                }
                format!("{profile_name} · {}", profile.root().display())
            }
            Err(error) => {
                problems.push(error.to_string());
                format!("{profile_name} · {} · not a profile", profile_dir.display())
            }
        }
    };

    let mut on_path = Vec::new();
    let mut missing = Vec::new();
    for program in AGENT_PROGRAMS {
        if installed(program) {
            on_path.push(*program);
        } else {
            missing.push(*program);
        }
    }

    let servers = acpilotd::SERVERS
        .iter()
        .map(|&(language, program, _)| Server {
            language,
            program,
            installed: installed(program),
        })
        .collect();

    // A machine that ran a build from before profiles keeps its files at the
    // roots, where no command reads them. The report names that and stops there.
    let pre_profile = acpilot_profile::adopt::present();

    Ok(Report {
        config: acpilot_profile::config_dir(),
        profile,
        workspace: root.root().to_path_buf(),
        project: root.project().map(|project| project.config_path()),
        daemon,
        declared,
        handshake,
        roots,
        unknown,
        pre_profile,
        on_path,
        missing,
        servers,
        problems,
    })
}

/// Read the profile's manifest into the report.
///
/// The real resolver is used rather than an empty map: a manifest whose secret
/// is missing is exactly the kind of broken declaration this command exists to
/// name. No secret is read unless the manifest asks for one.
fn load_declared(
    profile_name: &str,
    manifest: &Path,
    installed: &dyn Fn(&str) -> bool,
    probe: &dyn Fn(&AgentSpec) -> HandshakeOutcome,
    declared: &mut Vec<Declared>,
    handshake: &mut Option<Handshake>,
    problems: &mut Vec<String>,
) {
    let resolver = Arc::new(KeyringResolver::new(profile_name));
    match Registry::load(manifest, resolver) {
        Ok(registry) => {
            for spec in registry.agents() {
                let command = spec.command().map(|command| command.program.clone());
                let available = command.as_deref().is_some_and(installed);
                if !available && let Some(command) = &command {
                    problems.push(format!(
                        "agent `{}` runs `{command}`, which is not on PATH",
                        spec.name
                    ));
                }
                declared.push(Declared {
                    name: spec.name.clone(),
                    command: command.clone(),
                    installed: available,
                });
                // One handshake, not a roster of them: the question is whether
                // this machine can start the agent it was told about, and the
                // first declared local ACP agent answers it. A `pty` agent is
                // driven by a screen parser rather than ACP, and a remote one
                // has no local process to ask.
                if handshake.is_none()
                    && available
                    && matches!(&spec.transport, Transport::AcpStdio { .. })
                    && let Some(command) = &command
                {
                    let outcome = probe(spec.as_ref());
                    if let HandshakeOutcome::Failed { message } = &outcome {
                        problems.push(format!(
                            "agent `{}` is on PATH but did not answer the ACP handshake: {message}",
                            spec.name
                        ));
                    }
                    *handshake = Some(Handshake {
                        agent: spec.name.clone(),
                        command: command.clone(),
                        outcome,
                    });
                }
            }
        }
        Err(error) => problems.push(format!("{}: {error}", manifest.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            config: PathBuf::from("/cfg"),
            profile: "default · /cfg/profiles/default · not created yet (not required)".into(),
            roots: Vec::new(),
            pre_profile: false,
            unknown: Vec::new(),
            workspace: PathBuf::from("/work"),
            project: None,
            daemon: Daemon {
                endpoint: "/run/acpilot.sock".into(),
                state: DaemonState::Down {
                    reason: "connection refused".into(),
                },
            },
            declared: Vec::new(),
            handshake: None,
            on_path: vec!["claude"],
            missing: vec!["codex"],
            servers: vec![Server {
                language: "rust",
                program: "rust-analyzer",
                installed: true,
            }],
            problems: Vec::new(),
        }
    }

    #[test]
    fn a_machine_with_nothing_set_up_is_healthy() {
        let report = report();
        assert!(report.ok(), "first run is not a failure");
        let text = report.render();
        assert!(
            text.contains("declared   none · the editor works without one"),
            "{text}"
        );
        assert!(text.contains("not created yet (not required)"), "{text}");
        assert!(
            text.contains("temporary root, nothing is written"),
            "{text}"
        );
        assert!(
            text.contains("daemon     /run/acpilot.sock · not reachable · connection refused"),
            "{text}"
        );
    }

    #[test]
    fn a_pre_profile_layout_is_named_with_the_verb_that_moves_it() {
        let mut report = report();
        report.pre_profile = true;

        let text = report.render();
        assert!(text.contains("pre-profile files at the roots"), "{text}");
        assert!(text.contains("acpilot profile adopt"), "{text}");
        assert!(report.ok(), "a file to move is not a problem");
    }

    #[test]
    fn a_daemon_that_answers_is_reported_not_required() {
        let mut report = report();
        report.daemon = Daemon {
            endpoint: "http://127.0.0.1:7777".into(),
            state: DaemonState::Running {
                version: "0.1.0".into(),
                workspace: Some("thing".into()),
            },
        };

        let text = report.render();
        assert!(
            text.contains("daemon     http://127.0.0.1:7777 · running · 0.1.0 · workspace thing"),
            "{text}"
        );
        assert!(report.ok(), "a daemon is found, not demanded");
    }

    #[test]
    fn a_refused_token_is_reachability_not_absence() {
        let mut report = report();
        report.daemon = Daemon {
            endpoint: "http://127.0.0.1:7777".into(),
            state: DaemonState::Refused { status: 401 },
        };

        let text = report.render();
        assert!(
            text.contains("answered 401 · the token was refused"),
            "{text}"
        );
        assert!(
            report.ok(),
            "the daemon answered; a token is a different question"
        );
    }

    #[test]
    fn a_declared_agent_that_cannot_run_is_the_only_failure() {
        let mut report = report();
        report.declared.push(Declared {
            name: "Claude".into(),
            command: Some("claude".into()),
            installed: false,
        });
        report
            .problems
            .push("agent `Claude` runs `claude`, which is not on PATH".into());

        assert!(!report.ok());
        let text = report.render();
        assert!(text.contains("missing from PATH"), "{text}");
        assert!(text.contains("Problems"), "{text}");
    }

    #[test]
    fn an_agent_with_no_local_command_is_not_missing() {
        let mut report = report();
        report.declared.push(Declared {
            name: "Remote".into(),
            command: None,
            installed: false,
        });

        assert!(
            report.ok(),
            "reachability is a handshake fact, not a PATH fact"
        );
        assert!(report.render().contains("remote, no local command"));
    }

    #[test]
    fn a_handshake_says_who_answered() {
        let mut report = report();
        report.handshake = Some(Handshake {
            agent: "Claude".into(),
            command: "claude".into(),
            outcome: HandshakeOutcome::answered(
                Some("Claude Agent".into()),
                Some("0.94.0".into()),
                "V1",
            ),
        });

        let text = report.render();
        assert!(
            text.contains("handshake  Claude · Claude Agent 0.94.0 · ACP V1"),
            "{text}"
        );
    }

    #[test]
    fn a_handshake_that_failed_says_so_without_a_version() {
        let mut report = report();
        report.handshake = Some(Handshake {
            agent: "Claude".into(),
            command: "claude".into(),
            outcome: HandshakeOutcome::failed("connection closed"),
        });

        let text = report.render();
        assert!(
            text.contains("handshake  Claude · no answer: connection closed"),
            "{text}"
        );
    }
}
