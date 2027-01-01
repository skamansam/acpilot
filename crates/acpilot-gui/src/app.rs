//! The window.
//!
//! A themed shell that lists the profiles it was launched with, a menu bar, and a
//! command palette driven from the keymap table in [`crate::keymap`]. Panes and
//! the editor come next; what is here is the frame they will hang on.
//!
//! The shell owns no domain logic. Tokens come from the shared `theme.toml`
//! ([`crate::theme`]), profiles from [`acpilot_profile`] ([`crate::profiles`]),
//! and the commands the palette offers are built from those two, not invented
//! here.

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, Menu, MenuItem, ParentElement, Render, SharedString,
    Size as GpuiSize, StatefulInteractiveElement, Styled, Window, WindowBounds, WindowOptions,
    actions, div, point, px, rgb,
};

use acpilot_extensions::UiToken;
use acpilot_proto::host::TransportState;
use acpilot_stats::{Row, Track};

use crate::daemon::{GitCommand, GitUpdate};
use crate::keymap::{self, Action as KeyAction, Context as KeyContext};
use crate::palette::{self, Command, CommandId};
use crate::profiles::ShellProfile;
use crate::source::{self, Composer, Restore, Source};
use crate::stats;
use crate::theme::GuiTheme;

actions!(
    shell,
    [
        TogglePalette,
        PaletteUp,
        PaletteDown,
        PaletteConfirm,
        PaletteDismiss,
        NextProfile,
        PreviousProfile,
        ShowAbout,
        DismissAbout,
        ToggleStatsSources,
        ToggleSource,
        SourceNext,
        SourcePrevious,
        SourceNextHunk,
        SourcePreviousHunk,
        SourcePageDown,
        SourcePageUp,
        SourceRefresh,
        SourceStage,
        SourceStageHunk,
        SourceUnstage,
        SourceDiscard,
        SourceCheckout,
        SourceConfirm,
        SourceCancel,
        SourceCompose,
        SourceGenerate,
        CloseSource,
        ComposerNextSession,
        ComposerPreviousSession,
        CloseComposer,
        Quit,
    ]
);

/// The keymap as gpui bindings, one table entry per binding it names.
///
/// The match is the only place a [`KeyAction`] becomes a gpui action, so a new
/// verb is a compile error here until it is handled — which is the property the
/// `actions!` list and the table would otherwise lose track of.
#[must_use]
pub fn key_bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for binding in keymap::DEFAULT {
        for context in binding.contexts {
            bindings.push(to_binding(binding.keys, binding.action, context.name()));
        }
    }
    // Escape closes About in the shell context. It is not in the keymap table
    // because it is not a command: the table is the list a user can read, and
    // "close the thing that is open" belongs with the thing, not with the Verbs.
    bindings.push(KeyBinding::new(
        "escape",
        DismissAbout,
        Some(KeyContext::Shell.name()),
    ));
    bindings
}

fn to_binding(keys: &str, action: KeyAction, context: &'static str) -> KeyBinding {
    match action {
        KeyAction::TogglePalette => KeyBinding::new(keys, TogglePalette, Some(context)),
        KeyAction::PaletteUp => KeyBinding::new(keys, PaletteUp, Some(context)),
        KeyAction::PaletteDown => KeyBinding::new(keys, PaletteDown, Some(context)),
        KeyAction::PaletteConfirm => KeyBinding::new(keys, PaletteConfirm, Some(context)),
        KeyAction::PaletteDismiss => KeyBinding::new(keys, PaletteDismiss, Some(context)),
        KeyAction::NextProfile => KeyBinding::new(keys, NextProfile, Some(context)),
        KeyAction::PreviousProfile => KeyBinding::new(keys, PreviousProfile, Some(context)),
        KeyAction::ToggleStatsSources => KeyBinding::new(keys, ToggleStatsSources, Some(context)),
        KeyAction::ToggleSource => KeyBinding::new(keys, ToggleSource, Some(context)),
        KeyAction::SourceNext => KeyBinding::new(keys, SourceNext, Some(context)),
        KeyAction::SourcePrevious => KeyBinding::new(keys, SourcePrevious, Some(context)),
        KeyAction::SourceNextHunk => KeyBinding::new(keys, SourceNextHunk, Some(context)),
        KeyAction::SourcePreviousHunk => KeyBinding::new(keys, SourcePreviousHunk, Some(context)),
        KeyAction::SourcePageDown => KeyBinding::new(keys, SourcePageDown, Some(context)),
        KeyAction::SourcePageUp => KeyBinding::new(keys, SourcePageUp, Some(context)),
        KeyAction::SourceRefresh => KeyBinding::new(keys, SourceRefresh, Some(context)),
        KeyAction::SourceStage => KeyBinding::new(keys, SourceStage, Some(context)),
        KeyAction::SourceStageHunk => KeyBinding::new(keys, SourceStageHunk, Some(context)),
        KeyAction::SourceUnstage => KeyBinding::new(keys, SourceUnstage, Some(context)),
        KeyAction::SourceDiscard => KeyBinding::new(keys, SourceDiscard, Some(context)),
        KeyAction::SourceCheckout => KeyBinding::new(keys, SourceCheckout, Some(context)),
        KeyAction::SourceConfirm => KeyBinding::new(keys, SourceConfirm, Some(context)),
        KeyAction::SourceCancel => KeyBinding::new(keys, SourceCancel, Some(context)),
        KeyAction::SourceCompose => KeyBinding::new(keys, SourceCompose, Some(context)),
        KeyAction::SourceGenerate => KeyBinding::new(keys, SourceGenerate, Some(context)),
        KeyAction::CloseSource => KeyBinding::new(keys, CloseSource, Some(context)),
        KeyAction::ComposerNextSession => KeyBinding::new(keys, ComposerNextSession, Some(context)),
        KeyAction::ComposerPreviousSession => {
            KeyBinding::new(keys, ComposerPreviousSession, Some(context))
        }
        KeyAction::CloseComposer => KeyBinding::new(keys, CloseComposer, Some(context)),
        KeyAction::Quit => KeyBinding::new(keys, Quit, Some(context)),
    }
}

/// The version this window reports in About.
///
/// The same constant the CLI and the daemon report, rather than a string written
/// here: a window that says 0.1.0 while the tarball says 0.4.2 is a bug report.
pub const VERSION: &str = acpilot_core::VERSION;

/// Everything the About view says, in one place a test can read.
#[must_use]
pub fn about_lines() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Version", VERSION),
        ("License", "MIT OR Apache-2.0"),
        ("Field manual", "rudeboy.dev/acpilot"),
        ("Built with", "Freebuff — freebuff.com"),
    ]
}

/// The application menu.
///
/// Native menus are labels the OS draws, so they are not a second keymap: the
/// keystroke a user sees beside an item comes from the binding, and the item only
/// names the action. macOS is the platform that draws these; on Linux and Windows
/// gpui 0.2.2 has no native menu bar, which is why the palette is the path that
/// works everywhere.
#[must_use]
pub fn menus() -> Vec<Menu> {
    vec![
        Menu {
            name: "Acpilot".into(),
            items: vec![
                MenuItem::action("About Acpilot", ShowAbout),
                MenuItem::separator(),
                MenuItem::action("Command Palette…", TogglePalette),
                MenuItem::separator(),
                MenuItem::action("Quit Acpilot", Quit),
            ],
        },
        Menu {
            name: "Profile".into(),
            items: vec![
                MenuItem::action("Next Profile", NextProfile),
                MenuItem::action("Previous Profile", PreviousProfile),
                MenuItem::separator(),
                MenuItem::action("Source Control…", ToggleSource),
            ],
        },
    ]
}

/// The palette's transient state. `None` means it is closed.
struct PaletteState {
    query: String,
    selected: usize,
}

/// The shell: what is on screen, which profile is current, and whether the
/// palette is open.
pub struct Shell {
    profiles: Vec<ShellProfile>,
    selected: usize,
    theme: GuiTheme,
    commands: Vec<Command>,
    palette: Option<PaletteState>,
    /// Whether the About view is showing.
    about: bool,
    /// The stats bar's rows, as the shared crate measured them.
    integrations: Vec<Row>,
    /// The daemon's transport state, as one badge. `None` means the daemon gave no
    /// host state yet, which is not the same as every host connected.
    transport: Option<TransportState>,
    /// Every host row the daemon last listed, so Retry can name the stalled host.
    hosts: Vec<acpilot_proto::host::HostSummary>,
    /// A person chose Keep editing offline for this stall.
    transport_offline: bool,
    /// The daemon's log tail, while Inspect logs shows it.
    logs: Option<acpilot_proto::log::LogTail>,
    /// Whether that log panel is showing.
    logs_open: bool,
    /// The last answer from a transport choice, for the window to show.
    notice: Option<String>,
    /// Where the transport choices send a Retry or an Inspect logs request.
    host_command: Option<std::sync::mpsc::Sender<crate::daemon::HostCommand>>,
    /// Whether the bar shows each figure's source instead of its numbers.
    stats_sources: bool,
    /// The source-control pane, when it is up.
    source: Option<Source>,
    /// The commit composer, when it is over the pane.
    commit: Option<Composer>,
    /// Where git requests go. Absent in a window with no daemon, which is the same
    /// state as a daemon that does not answer.
    git: Option<std::sync::mpsc::Sender<GitCommand>>,
    focus: FocusHandle,
    focused: bool,
}

impl Shell {
    /// Build the view from what `main` resolved.
    pub fn new(profiles: Vec<ShellProfile>, theme: GuiTheme, cx: &mut Context<Self>) -> Self {
        Self {
            commands: palette::commands(&profiles),
            profiles,
            selected: 0,
            theme,
            palette: None,
            about: false,
            integrations: Vec::new(),
            transport: None,
            hosts: Vec::new(),
            transport_offline: false,
            logs: None,
            logs_open: false,
            notice: None,
            host_command: None,
            stats_sources: false,
            source: None,
            commit: None,
            git: None,
            focus: cx.focus_handle(),
            focused: false,
        }
    }

    /// The profile currently shown, if any.
    #[must_use]
    pub fn current(&self) -> Option<&ShellProfile> {
        self.profiles.get(self.selected)
    }

    /// The theme the window is drawing with.
    #[must_use]
    pub fn theme(&self) -> &GuiTheme {
        &self.theme
    }

    /// Recolour the window.
    ///
    /// Called when the daemon announces the settings changed. A theme that is the
    /// one already on screen is not a repaint: the frame that opens a connection
    /// carries the same preferences the window launched with, and every window
    /// would flicker once at startup for a change that did not happen.
    pub fn set_theme(&mut self, theme: GuiTheme, cx: &mut Context<Self>) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        cx.notify();
    }

    /// Replace the stats bar's rows.
    ///
    /// The rows arrive already measured by `acpilot_stats`, so there is no
    /// arithmetic here. A snapshot equal to the one on screen is not a repaint: the
    /// poll asks every fifteen seconds and most answers carry the same figures, so
    /// comparing first keeps a window that is sitting still from drawing.
    pub fn set_stats(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        if self.integrations == rows {
            return;
        }
        self.integrations = rows;
        cx.notify();
    }

    /// The rows the bar is drawing.
    #[must_use]
    pub fn integrations(&self) -> &[Row] {
        &self.integrations
    }

    /// Where this window's transport choices send a Retry or an Inspect logs request.
    pub fn set_host_sender(&mut self, sender: std::sync::mpsc::Sender<crate::daemon::HostCommand>) {
        self.host_command = Some(sender);
    }

    /// Apply one answer from the host worker: rows, a log tail, or a failure.
    pub fn apply_host_update(&mut self, update: crate::daemon::HostUpdate, cx: &mut Context<Self>) {
        match update {
            crate::daemon::HostUpdate::Rows(rows) => {
                let transport =
                    TransportState::worst(rows.iter().filter_map(|host| host.transport));
                if self.hosts == rows && self.transport == transport {
                    return;
                }
                self.hosts = rows;
                self.transport = transport;
                if transport == Some(TransportState::Connected) {
                    self.transport_offline = false;
                    self.logs_open = false;
                }
            }
            crate::daemon::HostUpdate::Logs(tail) => {
                self.logs = Some(tail);
                self.logs_open = true;
                self.notice = None;
            }
            crate::daemon::HostUpdate::Failed(message) => {
                self.notice = Some(message);
            }
        }
        cx.notify();
    }

    /// The worst host the daemon currently reports, when one is not connected.
    fn stalled_host(&self) -> Option<&acpilot_proto::host::HostSummary> {
        self.hosts.iter().find(|host| {
            matches!(
                host.transport,
                Some(
                    TransportState::Disconnected
                        | TransportState::Degraded
                        | TransportState::Reconciling
                )
            )
        })
    }

    /// The Retry choice: ask the daemon to test the worst stalled host again.
    pub fn retry_transport_now(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.stalled_host().cloned() else {
            self.notice = Some(if self.transport == Some(TransportState::Connected) {
                "Every host is connected.".to_owned()
            } else {
                "No host is stalled.".to_owned()
            });
            cx.notify();
            return;
        };
        if let Some(command) = &self.host_command {
            let _ = command.send(crate::daemon::HostCommand::Retry(host.id.clone()));
            self.notice = Some(format!("Testing {}…", host.label));
        } else {
            self.notice = Some("This window has no host connection.".to_owned());
        }
        cx.notify();
    }

    /// The Keep editing offline choice: the outbox already keeps saves.
    pub fn keep_editing_offline_now(&mut self, cx: &mut Context<Self>) {
        if self.transport == Some(TransportState::Connected) {
            self.notice = Some("Every host is connected.".to_owned());
        } else {
            self.transport_offline = true;
            self.notice = Some(
                "Editing offline: saves wait in the daemon outbox and flush when the host answers."
                    .to_owned(),
            );
        }
        cx.notify();
    }

    /// The Inspect logs choice: read the daemon's newest log lines.
    pub fn inspect_logs_now(&mut self, cx: &mut Context<Self>) {
        if let Some(command) = &self.host_command {
            let _ = command.send(crate::daemon::HostCommand::Logs);
            self.notice = Some("Reading the daemon log…".to_owned());
        } else {
            self.notice = Some("This window has no host connection.".to_owned());
        }
        cx.notify();
    }

    /// The state the badge is drawing.
    #[must_use]
    pub fn transport(&self) -> Option<TransportState> {
        self.transport
    }

    /// Whether the log panel is showing, for tests and callers drawing ahead.
    #[must_use]
    pub fn showing_logs(&self) -> bool {
        self.logs_open && self.logs.is_some()
    }

    /// The last answer from a transport choice, for tests drawing ahead.
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Whether the bar is showing provenance instead of figures.
    #[must_use]
    pub fn showing_stats_sources(&self) -> bool {
        self.stats_sources
    }

    /// Where this window's git requests go.
    pub fn set_git_sender(&mut self, sender: std::sync::mpsc::Sender<GitCommand>) {
        self.git = Some(sender);
    }

    /// Whether source control is up, for a test or a caller drawing ahead of time.
    #[must_use]
    pub fn showing_source(&self) -> bool {
        self.source.is_some()
    }

    /// Whether the composer is over it.
    #[must_use]
    pub fn showing_composer(&self) -> bool {
        self.commit.is_some()
    }

    /// The pane, as the daemon last answered it.
    #[must_use]
    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    /// The composer, while it is up.
    #[must_use]
    pub fn composer(&self) -> Option<&Composer> {
        self.commit.as_ref()
    }

    /// Apply an answer from the git worker.
    pub fn apply_git(&mut self, update: GitUpdate, cx: &mut Context<Self>) {
        match update {
            GitUpdate::Loaded {
                status,
                unstaged,
                staged,
                sessions,
            } => {
                if let Some(source) = &mut self.source {
                    source.apply(status, unstaged, staged, sessions);
                }
            }
            GitUpdate::LoadFailed(message) => {
                if let Some(source) = &mut self.source {
                    source.failed(message);
                }
            }
            GitUpdate::Draft(draft) => {
                if let Some(composer) = &mut self.commit {
                    composer.draft(&draft);
                }
            }
            GitUpdate::GenerateFailed(message) | GitUpdate::CommitFailed(message) => {
                if let Some(composer) = &mut self.commit {
                    composer.failed(message);
                }
            }
            GitUpdate::Committed(commit) => {
                if let Some(composer) = &mut self.commit {
                    composer.committed(&commit);
                }
                self.commit = None;
                // The index just moved under the pane. Ask for the new one rather
                // than leave a path on screen that is already in history.
                self.request_git(GitCommand::Load);
            }
        }
        cx.notify();
    }

    fn request_git(&self, command: GitCommand) {
        if let Some(git) = &self.git {
            let _ = git.send(command);
        }
    }

    fn toggle_source(&mut self, _: &ToggleSource, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_source_now(cx);
    }

    fn toggle_source_now(&mut self, cx: &mut Context<Self>) {
        if self.source.take().is_some() {
            self.commit = None;
        } else {
            self.commit = None;
            self.source = Some(Source::loading());
            self.request_git(GitCommand::Load);
        }
        cx.notify();
    }

    fn close_source(&mut self, _: &CloseSource, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.source
            && source.pending.take().is_some()
        {
            cx.notify();
            return;
        }
        if self.source.take().is_some() {
            self.commit = None;
            cx.notify();
        }
    }

    fn source_next(&mut self, _: &SourceNext, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.source {
            source.step(1);
            cx.notify();
        }
    }

    fn source_previous(
        &mut self,
        _: &SourcePrevious,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = &mut self.source {
            source.step(-1);
            cx.notify();
        }
    }

    fn source_next_hunk(
        &mut self,
        _: &SourceNextHunk,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = &mut self.source {
            source.step_hunk(1);
            cx.notify();
        }
    }

    fn source_previous_hunk(
        &mut self,
        _: &SourcePreviousHunk,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = &mut self.source {
            source.step_hunk(-1);
            cx.notify();
        }
    }

    fn source_page_down(
        &mut self,
        _: &SourcePageDown,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = &mut self.source {
            source.page(10);
            cx.notify();
        }
    }

    fn source_page_up(&mut self, _: &SourcePageUp, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.source {
            source.page(-10);
            cx.notify();
        }
    }

    fn source_refresh(&mut self, _: &SourceRefresh, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.source {
            source.loading = true;
            source.error = None;
            source.pending = None;
            self.request_git(GitCommand::Load);
            cx.notify();
        }
    }

    fn source_stage(&mut self, _: &SourceStage, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_selected_staged(true, cx);
    }

    fn source_stage_hunk(
        &mut self,
        _: &SourceStageHunk,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stage_selected_hunk(cx);
    }

    fn source_unstage(&mut self, _: &SourceUnstage, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_selected_staged(false, cx);
    }

    fn source_discard(&mut self, _: &SourceDiscard, _window: &mut Window, cx: &mut Context<Self>) {
        self.arm_restore(Restore::Discard, cx);
    }

    fn source_checkout(
        &mut self,
        _: &SourceCheckout,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.arm_restore(Restore::Checkout, cx);
    }

    /// Arm a destructive restore. It writes only after `y`, and the armed path is
    /// held with the request so moving the selection cannot change what `y` means.
    fn arm_restore(&mut self, restore: Restore, cx: &mut Context<Self>) {
        let Some(source) = &mut self.source else {
            return;
        };
        if let Err(message) = source.arm(restore) {
            source.error = Some(message);
        }
        cx.notify();
    }

    fn source_confirm(&mut self, _: &SourceConfirm, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(pending) = source.confirm() else {
            return;
        };
        source.loading = true;
        source.error = None;
        self.request_git(match pending.restore {
            Restore::Discard => GitCommand::Discard(pending.path),
            Restore::Checkout => GitCommand::Checkout(pending.path),
        });
        cx.notify();
    }

    fn source_cancel(&mut self, _: &SourceCancel, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.source {
            source.cancel();
            source.error = None;
            cx.notify();
        }
    }

    /// Ask the daemon to put the selected unstaged hunk in the index.
    ///
    /// Like `s`, a path with nothing on that side is a message rather than a
    /// request. The request names a zero-based hunk and lets the daemon cut git's
    /// own patch; the window never sends patch text.
    fn stage_selected_hunk(&mut self, cx: &mut Context<Self>) {
        let Some(source) = &self.source else {
            return;
        };
        if source.pending.is_some() {
            if let Some(source) = &mut self.source {
                source.error = Some("confirm or cancel the restore first".to_owned());
            }
            cx.notify();
            return;
        }
        let Some(path) = source.selected_path().map(str::to_owned) else {
            if let Some(source) = &mut self.source {
                source.error = Some("no changed file is selected".to_owned());
            }
            cx.notify();
            return;
        };
        if !source.can_stage_hunk() {
            if let Some(source) = &mut self.source {
                source.error = Some(format!("{path} has no unstaged hunk to stage"));
            }
            cx.notify();
            return;
        }
        let hunk = source.selected_hunk();
        if let Some(source) = &mut self.source {
            source.loading = true;
            source.error = None;
        }
        self.request_git(GitCommand::StageHunk { path, hunk });
        cx.notify();
    }

    /// Ask the daemon to move the selected path across the index.
    ///
    /// A path with nothing on that side of the index is a message in the pane, not
    /// a request: pressing `s` twice should say why the second press did nothing.
    fn set_selected_staged(&mut self, staged: bool, cx: &mut Context<Self>) {
        let Some(source) = &self.source else {
            return;
        };
        if source.pending.is_some() {
            if let Some(source) = &mut self.source {
                source.error = Some("confirm or cancel the restore first".to_owned());
            }
            cx.notify();
            return;
        }
        let Some(path) = source.selected_path().map(str::to_owned) else {
            if let Some(source) = &mut self.source {
                source.error = Some("no changed file is selected".to_owned());
            }
            cx.notify();
            return;
        };
        let available = if staged {
            source.can_stage_selected()
        } else {
            source.can_unstage_selected()
        };
        if !available {
            if let Some(source) = &mut self.source {
                source.error = Some(if staged {
                    format!("{path} has no working-tree change to stage")
                } else {
                    format!("{path} is not in the index")
                });
            }
            cx.notify();
            return;
        }
        if let Some(source) = &mut self.source {
            source.loading = true;
            source.error = None;
        }
        self.request_git(if staged {
            GitCommand::Stage(path)
        } else {
            GitCommand::Unstage(path)
        });
        cx.notify();
    }

    fn source_compose(&mut self, _: &SourceCompose, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_composer(false, cx);
    }

    fn source_generate(
        &mut self,
        _: &SourceGenerate,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_composer(true, cx);
    }

    /// Open the composer, refusing before the index is empty: a message describes
    /// the next commit, and there is nothing for a model to read with nothing staged.
    fn open_composer(&mut self, generate: bool, cx: &mut Context<Self>) {
        let staged = self.source.as_ref().map_or(0, Source::staged);
        if staged == 0 {
            if let Some(source) = &mut self.source {
                source.error = Some("nothing is staged · stage a path with s first".to_owned());
            }
            cx.notify();
            return;
        }
        self.commit = Some(Composer::default());
        if generate {
            self.generate_draft(cx);
        } else {
            cx.notify();
        }
    }

    fn generate_draft(&mut self, cx: &mut Context<Self>) {
        // Resolve the composer's choice before borrowing it again: the first
        // session is only the default, and Tab may have named another.
        let chosen = self
            .commit
            .as_ref()
            .and_then(|composer| composer.session_id.clone());
        let session = self
            .source
            .as_ref()
            .and_then(|source| source.session(chosen.as_deref()))
            .map(|session| session.id.clone());
        let Some(session) = session else {
            if let Some(composer) = &mut self.commit {
                composer.failed("no session is open · start one to generate a message");
            }
            cx.notify();
            return;
        };
        if let Some(composer) = &mut self.commit {
            composer.generating = true;
            composer.error = None;
        }
        self.request_git(GitCommand::Generate(session));
        cx.notify();
    }

    fn composer_next_session(
        &mut self,
        _: &ComposerNextSession,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_composer_session(1, cx);
    }

    fn composer_previous_session(
        &mut self,
        _: &ComposerPreviousSession,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_composer_session(-1, cx);
    }

    /// Tab and Shift-Tab choose which session a draft is asked of.
    ///
    /// A draft already in flight is not silently repointed at another session:
    /// its answer would land under a name that did not write it.
    fn step_composer_session(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(source) = self.source.as_ref() else {
            return;
        };
        let Some(composer) = self.commit.as_mut() else {
            return;
        };
        if composer.generating {
            composer.error = Some("the session is still drafting · wait for its draft".to_owned());
            cx.notify();
            return;
        }
        composer.step_session(source, delta);
        composer.error = None;
        cx.notify();
    }

    fn close_composer(&mut self, _: &CloseComposer, _window: &mut Window, cx: &mut Context<Self>) {
        if self
            .commit
            .as_ref()
            .is_some_and(|composer| composer.committing)
        {
            return;
        }
        if let Some(composer) = &mut self.commit
            && composer.confirming
        {
            composer.confirming = false;
            cx.notify();
            return;
        }
        self.commit = None;
        cx.notify();
    }

    /// Run a palette command.
    fn run(&mut self, command: CommandId, cx: &mut Context<Self>) {
        match command {
            CommandId::SelectProfile(index) if index < self.profiles.len() => {
                self.selected = index;
                self.palette = None;
                cx.notify();
            }
            // A profile that vanished between building the list and choosing it.
            // Impossible while the list is fixed for the window's life, and not
            // worth a panic when the list becomes live.
            CommandId::SelectProfile(_) => {}
            // The same pair of facts `show_about` sets: About showing, palette
            // closed, so one Escape does not have to dismiss both.
            CommandId::About => {
                self.palette = None;
                self.about = true;
                cx.notify();
            }
            // A toggle that acts on the bar behind the palette, so the palette
            // closes: every command in this list leaves the palette closed.
            CommandId::StatsSources => {
                self.palette = None;
                self.stats_sources = !self.stats_sources;
                cx.notify();
            }
            CommandId::SourceControl => {
                self.palette = None;
                self.toggle_source_now(cx);
            }
            CommandId::RetryHost => {
                self.palette = None;
                self.retry_transport_now(cx);
            }
            CommandId::KeepEditingOffline => {
                self.palette = None;
                self.keep_editing_offline_now(cx);
            }
            CommandId::InspectLogs => {
                self.palette = None;
                self.inspect_logs_now(cx);
            }
            CommandId::Quit => cx.quit(),
        }
    }

    fn toggle_palette(&mut self, _: &TogglePalette, _window: &mut Window, cx: &mut Context<Self>) {
        self.palette = match self.palette {
            Some(_) => None,
            None => Some(PaletteState {
                query: String::new(),
                selected: 0,
            }),
        };
        cx.notify();
    }

    fn dismiss_palette(
        &mut self,
        _: &PaletteDismiss,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.take().is_some() {
            cx.notify();
        }
    }

    /// Open About, and close the palette: two overlays competing for the same
    /// escape key is how a window ends up needing a second escape.
    fn show_about(&mut self, _: &ShowAbout, _window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.about = true;
        cx.notify();
    }

    fn dismiss_about(&mut self, _: &DismissAbout, _window: &mut Window, cx: &mut Context<Self>) {
        if self.about {
            self.about = false;
            cx.notify();
        }
        if self.logs_open {
            self.logs_open = false;
            cx.notify();
        }
    }

    /// `F4`: swap every figure for the source behind it, and back.
    fn toggle_stats_sources(
        &mut self,
        _: &ToggleStatsSources,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stats_sources = !self.stats_sources;
        cx.notify();
    }

    /// Whether About is showing, for a caller that needs to know before drawing.
    #[must_use]
    pub fn showing_about(&self) -> bool {
        self.about
    }

    /// Whether the palette is open, for the same reason.
    #[must_use]
    pub fn showing_palette(&self) -> bool {
        self.palette.is_some()
    }

    fn move_palette(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Self {
            palette, commands, ..
        } = self;
        let Some(palette) = palette.as_mut() else {
            return;
        };
        let len = palette::filter(commands, &palette.query).len();
        palette.selected = palette::move_selection(palette.selected, len, delta);
        cx.notify();
    }

    fn palette_down(&mut self, _: &PaletteDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_palette(1, cx);
    }

    fn palette_up(&mut self, _: &PaletteUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_palette(-1, cx);
    }

    fn confirm_palette(
        &mut self,
        _: &PaletteConfirm,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = self.palette.as_ref() else {
            return;
        };
        let matched = palette::filter(&self.commands, &palette.query);
        let Some(command) = matched
            .get(palette.selected)
            .map(|index| self.commands[*index].id)
        else {
            return;
        };
        self.run(command, cx);
    }

    fn move_profile(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.selected = palette::move_selection(self.selected, self.profiles.len(), delta);
        cx.notify();
    }

    fn next_profile(&mut self, _: &NextProfile, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_profile(1, cx);
    }

    fn previous_profile(
        &mut self,
        _: &PreviousProfile,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_profile(-1, cx);
    }

    fn quit(&mut self, _: &Quit, _window: &mut Window, cx: &mut Context<Self>) {
        cx.quit();
    }

    /// Text entry for the palette, which gpui 0.2.2 does not give us: the
    /// framework has no text field, so the focused element reads its own
    /// keystrokes. Only characters are appended here — `down`, `enter` and
    /// `escape` arrive as bound actions, and handling them twice would move the
    /// selection twice per key.
    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.commit.is_some() {
            self.composer_key(event, cx);
            return;
        }
        if self.palette.is_none() {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }

        let Some(palette) = self.palette.as_mut() else {
            return;
        };
        let changed = if keystroke.key == "backspace" {
            palette.query.pop().is_some()
        } else if keystroke.key == "space" {
            palette.query.push(' ');
            true
        } else if let Some(text) = keystroke.key_char.as_deref() {
            if text.is_empty() {
                false
            } else {
                palette.query.push_str(text);
                true
            }
        } else {
            false
        };

        if changed {
            // A new query means a new best row: keeping the old index would run
            // whatever happens to sit third in a list the user just narrowed.
            palette.selected = 0;
            cx.notify();
        }
    }

    /// The composer's keys. Text is edited locally; `ctrl-s` then `y` is the only
    /// path to a write, and the second key is the confirmation.
    fn composer_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let Some(composer) = self.commit.as_mut() else {
            return;
        };
        if composer.committing {
            return;
        }
        if composer.confirming {
            match keystroke.key.as_str() {
                "y" | "enter" => {
                    let Some(message) = composer.message().map(str::to_owned) else {
                        composer.confirming = false;
                        composer.error = Some("a commit needs a message".to_owned());
                        cx.notify();
                        return;
                    };
                    composer.confirming = false;
                    composer.committing = true;
                    composer.error = None;
                    self.request_git(GitCommand::Commit(message));
                }
                "n" => composer.confirming = false,
                _ => return,
            }
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.platform {
            match keystroke.key.as_str() {
                "g" => self.generate_draft(cx),
                "s" => {
                    let Some(composer) = &mut self.commit else {
                        return;
                    };
                    if composer.message().is_none() {
                        composer.error = Some("write a message, or ctrl-g to draft one".to_owned());
                    } else {
                        composer.confirming = true;
                        composer.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            }
            return;
        }
        if keystroke.modifiers.alt {
            return;
        }
        let changed = if keystroke.key == "backspace" {
            composer.text.pop().is_some()
        } else if keystroke.key == "enter" {
            composer.text.push('\n');
            true
        } else if keystroke.key == "space" {
            composer.text.push(' ');
            true
        } else if keystroke.key == "tab" {
            // Tab cycles the draft's session through a bound action; it is not
            // text in a commit message.
            false
        } else if let Some(text) = keystroke.key_char.as_deref() {
            if text.is_empty() {
                false
            } else {
                composer.text.push_str(text);
                true
            }
        } else {
            false
        };
        if changed {
            composer.error = None;
            cx.notify();
        }
    }
}

/// Open a shell window on these profiles and this theme.
///
/// Every window is its own view with its own command palette; the keymap and the
/// theme are already on the app, so a second window costs a view and nothing
/// else. That is what makes the activation path cheap — see [`crate::platform`].
///
/// The view is returned because the theme is now live: the daemon announces a
/// save, and every open window has to be recoloured without being reopened.
pub fn open_window(
    cx: &mut App,
    profiles: Vec<ShellProfile>,
    theme: GuiTheme,
) -> anyhow::Result<Entity<Shell>> {
    let handle = cx.open_window(window_options(), move |_window, cx| {
        cx.new(|cx| Shell::new(profiles, theme, cx))
    })?;
    handle.entity(cx)
}

/// The window the app opens with.
///
/// One window, restored later; the size here is the size a person asked for the
/// first time they ran a code editor, not a preference system.
#[must_use]
pub fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(80.0), px(60.0)),
            size: GpuiSize {
                width: px(1_100.0),
                height: px(720.0),
            },
        })),
        focus: true,
        show: true,
        ..Default::default()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // gpui dispatches key events to the focused node. The shell is the only
        // focusable thing in the window, so it takes focus once rather than
        // every frame (which would fight the palette's own clicks).
        if !self.focused {
            window.focus(&self.focus);
            self.focused = true;
        }

        // Read what the frame needs before building elements: element trees are
        // 'static, so a closure cannot borrow `self`.
        let theme = self.theme.clone();
        let heading = SharedString::from(format!("Acpilot · {}", theme.name()));
        let palette_open = self.palette.is_some();
        let source_open = self.source.is_some();
        let composer_open = self.commit.is_some();
        let context = if composer_open {
            KeyContext::Commit.name()
        } else if source_open {
            KeyContext::Source.name()
        } else if palette_open {
            KeyContext::Palette.name()
        } else {
            KeyContext::Shell.name()
        };

        let profiles: Vec<(usize, String, String, bool)> = self
            .profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                (
                    index,
                    profile.name().to_owned(),
                    profile.summary(),
                    index == self.selected,
                )
            })
            .collect();

        let segments: Vec<Segment> = self
            .integrations
            .iter()
            .map(|row| Segment::of(row, self.stats_sources))
            .collect();

        // The daemon's reading of its transports, as one word and three choices.
        // Never a dialog: a stalled host does not take the keyboard away from the
        // window (P19-7). The palette carries the same three choices from the
        // keyboard.
        let stalled = matches!(
            self.transport,
            Some(
                TransportState::Degraded
                    | TransportState::Disconnected
                    | TransportState::Reconciling
            )
        );
        let transport_badge: Option<AnyElement> = if stalled {
            let state = self.transport.unwrap_or(TransportState::Connected);
            let (label, colour) = match state {
                TransportState::Connected => ("connected", theme.ui(UiToken::TextMuted)),
                TransportState::Degraded => ("degraded", theme.ui(UiToken::Warning)),
                TransportState::Disconnected => ("disconnected", theme.ui(UiToken::Danger)),
                TransportState::Reconciling => ("reconnecting", theme.ui(UiToken::AccentHigh)),
            };
            let mut row = div().flex().flex_row().items_center().gap(px(8.0)).child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(colour))
                    .child(SharedString::from(label)),
            );
            if self.transport_offline {
                row = row.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme.ui(UiToken::TextMuted)))
                        .child(SharedString::from("editing offline")),
                );
            } else {
                let choice = |id: &'static str, label: &'static str| {
                    div()
                        .id(id)
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .border(px(1.0))
                        .border_color(rgb(theme.ui(UiToken::Border)))
                        .text_size(px(11.0))
                        .text_color(rgb(theme.ui(UiToken::AccentHigh)))
                        .child(SharedString::from(label))
                };
                row = row
                    .child(choice("transport-retry", "Retry").on_click(
                        cx.listener(|this, _event, _window, cx| this.retry_transport_now(cx)),
                    ))
                    .child(
                        choice("transport-offline", "Keep editing offline").on_click(cx.listener(
                            |this, _event, _window, cx| {
                                this.keep_editing_offline_now(cx);
                            },
                        )),
                    )
                    .child(choice("transport-logs", "Inspect logs").on_click(
                        cx.listener(|this, _event, _window, cx| this.inspect_logs_now(cx)),
                    ));
            }
            Some(row.into_any_element())
        } else {
            None
        };

        let palette_rows: Vec<(usize, CommandId, String, String, bool)> = self
            .palette
            .as_ref()
            .map(|palette_state| {
                let matched = palette::filter(&self.commands, &palette_state.query);
                matched
                    .iter()
                    .enumerate()
                    .map(|(row, index)| {
                        let command = &self.commands[*index];
                        (
                            row,
                            command.id,
                            command.label.clone(),
                            command.detail.clone(),
                            row == palette_state.selected,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let footer = self.current().map_or_else(
            || "No profile was passed on the command line.".to_owned(),
            |profile| format!("{} — {}", profile.root().display(), profile.summary()),
        );
        let empty_palette = palette_open && palette_rows.is_empty();
        let about_open = self.about;
        let source_view = self.source.clone();
        let composer_view = self.commit.clone();

        let header = div()
            .h(px(40.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .p(px(12.0))
            .bg(rgb(theme.ui(UiToken::BgPanel)))
            .border_b(px(1.0))
            .border_color(rgb(theme.ui(UiToken::Border)))
            .text_color(rgb(theme.ui(UiToken::TextMuted)))
            .child(heading)
            .children(transport_badge);

        let palette_panel = self.palette.as_ref().map(|palette_state| {
            let query = if palette_state.query.is_empty() {
                SharedString::from("Type to filter commands")
            } else {
                SharedString::from(format!("> {}", palette_state.query))
            };
            let query_color = if palette_state.query.is_empty() {
                theme.ui(UiToken::TextMuted)
            } else {
                theme.ui(UiToken::AccentHigh)
            };

            div()
                .p(px(12.0))
                .bg(rgb(theme.ui(UiToken::Bg)))
                .border_b(px(1.0))
                .border_color(rgb(theme.ui(UiToken::Accent)))
                .text_color(rgb(query_color))
                .child(div().text_size(px(15.0)).child(query))
                .children(
                    palette_rows
                        .iter()
                        .map(|(row, command, label, detail, selected)| {
                            let (background, label_color) = if *selected {
                                (theme.ui(UiToken::Accent), theme.ui(UiToken::Bg))
                            } else {
                                (theme.ui(UiToken::Bg), theme.ui(UiToken::Text))
                            };
                            let detail_color = if *selected {
                                theme.ui(UiToken::Bg)
                            } else {
                                theme.ui(UiToken::TextMuted)
                            };
                            let command = *command;
                            let row = *row;
                            div()
                                .id(("palette-row", row))
                                .p(px(8.0))
                                .bg(rgb(background))
                                .text_color(rgb(label_color))
                                .child(SharedString::from(label.clone()))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(detail_color))
                                        .child(SharedString::from(detail.clone())),
                                )
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.run(command, cx);
                                }))
                        }),
                )
        });

        let list = div().children(
            profiles
                .into_iter()
                .map(|(index, name, summary, selected)| {
                    let background = if selected {
                        theme.ui(UiToken::Accent)
                    } else {
                        theme.ui(UiToken::BgPanel)
                    };
                    let (name_color, summary_color) = if selected {
                        (theme.ui(UiToken::Bg), theme.ui(UiToken::Bg))
                    } else {
                        (theme.ui(UiToken::Text), theme.ui(UiToken::TextMuted))
                    };

                    div()
                        .id(("profile", index))
                        .h(px(48.0))
                        .p(px(12.0))
                        .bg(rgb(background))
                        .border_b(px(1.0))
                        .border_color(rgb(theme.ui(UiToken::Border)))
                        .text_color(rgb(name_color))
                        .child(SharedString::from(name))
                        .child(
                            div()
                                .text_color(rgb(summary_color))
                                .text_size(px(11.0))
                                .child(SharedString::from(summary)),
                        )
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.selected = index;
                            this.palette = None;
                            cx.notify();
                        }))
                }),
        );

        // An empty bar says why it is empty rather than drawing nothing: a footer
        // that vanishes and a footer with no integrations are the same picture
        // otherwise.
        let stats_children: Vec<AnyElement> = if segments.is_empty() {
            vec![
                div()
                    .text_color(rgb(theme.ui(UiToken::TextMuted)))
                    .child(SharedString::from("stats · no integrations"))
                    .into_any_element(),
            ]
        } else {
            segments
                .iter()
                .map(|segment| segment_element(&theme, segment))
                .collect()
        };

        let stats_bar = div()
            .id("stats")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .h(px(28.0))
            .px(px(12.0))
            .overflow_hidden()
            .bg(rgb(theme.ui(UiToken::BgPanel)))
            .border_t(px(1.0))
            .border_color(rgb(theme.ui(UiToken::Border)))
            .text_size(px(11.0))
            .children(stats_children);

        let source_panel = source_view.map(|source| {
            let branch = source.status.branch.as_deref().unwrap_or("(detached)");
            let title = format!(
                "Source control · {branch} · {} changed · {} staged",
                source.status.files.len(),
                source.staged()
            );
            let rows: Vec<(usize, String, bool)> = source
                .status
                .files
                .iter()
                .enumerate()
                .map(|(index, entry)| (index, source::row(entry), index == source.selected))
                .collect();
            let lines: Vec<(usize, String, bool, bool)> = source
                .source_lines()
                .into_iter()
                .skip(source.scroll)
                .take(40)
                .enumerate()
                .map(|(offset, line)| (offset, line.text, line.heading, line.selected_hunk))
                .collect();
            let mut panel = div()
                .id("source")
                .p(px(16.0))
                .bg(rgb(theme.ui(UiToken::BgPanel)))
                .border(px(1.0))
                .border_color(rgb(theme.ui(UiToken::Accent)))
                .text_color(rgb(theme.ui(UiToken::Text)))
                .child(div().text_size(px(18.0)).child(SharedString::from(title)))
                .child(muted(
                    &theme,
                    source.pending.as_ref().map_or_else(
                        || "j/k file · h/l hunk · shift-s stage hunk · s/u path · d discard · x checkout · c compose · g draft · r refresh · esc close".to_owned(),
                        |pending| format!(
                            "{} {}? y confirms · n cancels",
                            pending.restore.verb(),
                            pending.path
                        ),
                    ),
                ));
            if source.loading {
                panel = panel.child(muted(&theme, "reading the index…"));
            } else if let Some(error) = &source.error {
                panel = panel.child(
                    div()
                        .text_color(rgb(theme.ui(UiToken::Danger)))
                        .child(SharedString::from(error.clone())),
                );
            }
            let stage_bg = if source.can_stage_selected() {
                theme.ui(UiToken::Accent)
            } else {
                theme.ui(UiToken::Border)
            };
            let unstage_bg = if source.can_unstage_selected() {
                theme.ui(UiToken::Accent)
            } else {
                theme.ui(UiToken::Border)
            };
            panel = panel
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .pt(px(8.0))
                        .child(
                            div()
                                .id("source-stage")
                                .px(px(8.0))
                                .py(px(4.0))
                                .bg(rgb(stage_bg))
                                .text_color(rgb(theme.ui(UiToken::Bg)))
                                .child(SharedString::from("Stage (s)"))
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.source_stage(&SourceStage, window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("source-unstage")
                                .px(px(8.0))
                                .py(px(4.0))
                                .bg(rgb(unstage_bg))
                                .text_color(rgb(theme.ui(UiToken::Bg)))
                                .child(SharedString::from("Unstage (u)"))
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.source_unstage(&SourceUnstage, window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("source-discard")
                                .px(px(8.0))
                                .py(px(4.0))
                                .bg(rgb(if source.can_discard_selected() {
                                    theme.ui(UiToken::Warning)
                                } else {
                                    theme.ui(UiToken::Border)
                                }))
                                .text_color(rgb(theme.ui(UiToken::Bg)))
                                .child(SharedString::from("Discard (d)"))
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.source_discard(&SourceDiscard, window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("source-checkout")
                                .px(px(8.0))
                                .py(px(4.0))
                                .bg(rgb(if source.can_checkout_selected() {
                                    theme.ui(UiToken::Danger)
                                } else {
                                    theme.ui(UiToken::Border)
                                }))
                                .text_color(rgb(theme.ui(UiToken::Bg)))
                                .child(SharedString::from("Checkout (x)"))
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.source_checkout(&SourceCheckout, window, cx);
                                })),
                        ),
                )
                .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(260.0))
                            .flex()
                            .flex_col()
                            .children(rows.into_iter().map(|(index, label, chosen)| {
                                let background = if chosen {
                                    theme.ui(UiToken::Accent)
                                } else {
                                    theme.ui(UiToken::Bg)
                                };
                                let colour = if chosen {
                                    theme.ui(UiToken::Bg)
                                } else {
                                    theme.ui(UiToken::Text)
                                };
                                div()
                                    .id(("source-file", index))
                                    .p(px(5.0))
                                    .bg(rgb(background))
                                    .text_color(rgb(colour))
                                    .child(SharedString::from(label))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        if let Some(source) = &mut this.source {
                                            source.selected = index;
                                            source.scroll = 0;
                                            cx.notify();
                                        }
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .children(lines.into_iter().map(
                                |(index, line, heading, selected_hunk)| {
                                    let colour = if heading || selected_hunk {
                                        theme.ui(UiToken::Bg)
                                    } else if line.starts_with('+') {
                                        theme.ui(UiToken::Success)
                                    } else if line.starts_with('-') {
                                        theme.ui(UiToken::Danger)
                                    } else if line.starts_with('@') || line.starts_with("diff ") {
                                        theme.ui(UiToken::Accent)
                                    } else {
                                        theme.ui(UiToken::TextMuted)
                                    };
                                    let background = if heading || selected_hunk {
                                        theme.ui(UiToken::Accent)
                                    } else {
                                        theme.ui(UiToken::BgPanel)
                                    };
                                    div()
                                        .id(("source-diff", index))
                                        .text_size(px(11.0))
                                        .bg(rgb(background))
                                        .text_color(rgb(colour))
                                        .child(SharedString::from(line))
                                },
                            )),
                    ),
            );
            panel.into_any_element()
        });

        let composer_panel = composer_view.map(|composer| {
            let staged = self.source.as_ref().map_or(0, Source::staged);
            let session = self.source.as_ref().and_then(|source| {
                let index = source.session_index(composer.session_id.as_deref())?;
                Some((index, source.sessions.len(), source.sessions.get(index)?))
            });
            let session_colour = if session.is_some() {
                theme.ui(UiToken::TextMuted)
            } else {
                theme.ui(UiToken::Warning)
            };
            let session_line = match session {
                Some((index, count, session)) if count > 1 => format!(
                    "Draft session · {} · {} · {} of {} · tab/shift-tab chooses",
                    session.agent_id,
                    session.title,
                    index + 1,
                    count
                ),
                Some((_, _, session)) => {
                    format!("Draft session · {} · {}", session.agent_id, session.title)
                }
                None => "No session is open · start one to draft".to_owned(),
            };
            let state = if composer.generating {
                "drafting"
            } else if composer.committing {
                "committing"
            } else if composer.confirming {
                "confirm"
            } else {
                "edit"
            };
            let footer = if let Some(error) = &composer.error {
                (error.clone(), theme.ui(UiToken::Danger))
            } else if composer.generating {
                (
                    "the session is drafting from the staged diff…".to_owned(),
                    theme.ui(UiToken::Warning),
                )
            } else if composer.committing {
                (
                    "committing the staged index…".to_owned(),
                    theme.ui(UiToken::Warning),
                )
            } else if composer.confirming {
                (
                    format!("commit {staged} staged? y confirms · n cancels"),
                    theme.ui(UiToken::Warning),
                )
            } else {
                (
                    "tab/shift-tab chooses the session · ctrl-g drafts from it · ctrl-s reviews the commit · esc closes"
                        .to_owned(),
                    theme.ui(UiToken::TextMuted),
                )
            };
            div()
                .id("composer")
                .p(px(16.0))
                .bg(rgb(theme.ui(UiToken::BgPanel)))
                .border(px(1.0))
                .border_color(rgb(if composer.confirming {
                    theme.ui(UiToken::Warning)
                } else {
                    theme.ui(UiToken::Accent)
                }))
                .text_color(rgb(theme.ui(UiToken::Text)))
                .child(
                    div()
                        .text_size(px(18.0))
                        .child(SharedString::from(format!(
                            "Commit message · {staged} staged · {state}"
                        ))),
                )
                .child(
                    div()
                        .pt(px(4.0))
                        .text_size(px(11.0))
                        .text_color(rgb(session_colour))
                        .child(SharedString::from(session_line)),
                )
                .child(
                    div()
                        .p(px(8.0))
                        .bg(rgb(theme.ui(UiToken::Bg)))
                        .text_size(px(13.0))
                        .child(SharedString::from(if composer.text.is_empty() {
                            "Type the message, or ctrl-g to draft one".to_owned()
                        } else {
                            composer.text.clone()
                        })),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .text_color(rgb(footer.1))
                        .child(SharedString::from(footer.0)),
                )
                .into_any_element()
        });

        let notice_panel = self.notice.clone().map(|text| {
            div()
                .px(px(12.0))
                .py(px(6.0))
                .text_size(px(11.0))
                .text_color(rgb(theme.ui(UiToken::TextMuted)))
                .child(SharedString::from(text))
                .into_any_element()
        });

        let logs_view = if self.logs_open {
            self.logs.clone()
        } else {
            None
        };
        let logs_panel = logs_view.map(|tail| {
            let shown: Vec<String> = tail
                .lines
                .iter()
                .rev()
                .take(32)
                .cloned()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            div()
                .id("transport-log")
                .p(px(16.0))
                .bg(rgb(theme.ui(UiToken::BgPanel)))
                .border(px(1.0))
                .border_color(rgb(theme.ui(UiToken::Accent)))
                .text_color(rgb(theme.ui(UiToken::Text)))
                .child(
                    div()
                        .text_size(px(16.0))
                        .child(SharedString::from("Daemon log")),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme.ui(UiToken::TextMuted)))
                        .child(SharedString::from(tail.path)),
                )
                .children(
                    shown
                        .into_iter()
                        .map(|line| div().text_size(px(11.0)).child(SharedString::from(line))),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme.ui(UiToken::TextMuted)))
                        .child(SharedString::from(if tail.truncated {
                            "newer lines only · escape closes"
                        } else {
                            "escape closes"
                        })),
                )
                .child(
                    div()
                        .id("transport-log-close")
                        .mt(px(12.0))
                        .p(px(8.0))
                        .bg(rgb(theme.ui(UiToken::Accent)))
                        .text_color(rgb(theme.ui(UiToken::Bg)))
                        .child(SharedString::from("Close (escape)"))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.logs_open = false;
                            cx.notify();
                        })),
                )
                .into_any_element()
        });

        let about_panel = about_open.then(|| {
            let lines: Vec<(usize, String, String)> = about_lines()
                .into_iter()
                .enumerate()
                .map(|(row, (label, value))| (row, label.to_owned(), value.to_owned()))
                .collect();
            div()
                .id("about")
                .p(px(20.0))
                .bg(rgb(theme.ui(UiToken::BgPanel)))
                .border(px(1.0))
                .border_color(rgb(theme.ui(UiToken::Accent)))
                .text_color(rgb(theme.ui(UiToken::Text)))
                .child(
                    div()
                        .text_size(px(20.0))
                        .child(SharedString::from("Acpilot")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(theme.ui(UiToken::TextMuted)))
                        .child(SharedString::from(
                            "A code editor that flies your agents. You keep the controls.",
                        )),
                )
                .children(lines.into_iter().map(|(row, label, value)| {
                    div()
                        .id(("about-row", row))
                        .pt(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(theme.ui(UiToken::TextMuted)))
                                .child(SharedString::from(label)),
                        )
                        .child(div().text_size(px(13.0)).child(SharedString::from(value)))
                }))
                .child(
                    div()
                        .id("about-close")
                        .mt(px(16.0))
                        .p(px(8.0))
                        .bg(rgb(theme.ui(UiToken::Accent)))
                        .text_color(rgb(theme.ui(UiToken::Bg)))
                        .child(SharedString::from("Close (escape)"))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.about = false;
                            cx.notify();
                        })),
                )
                .into_any_element()
        });

        div()
            .id("shell")
            .size_full()
            .track_focus(&self.focus)
            .key_context(context)
            .bg(rgb(theme.ui(UiToken::Bg)))
            .text_color(rgb(theme.ui(UiToken::Text)))
            .text_size(px(13.0))
            .on_action(cx.listener(Self::toggle_palette))
            .on_action(cx.listener(Self::palette_up))
            .on_action(cx.listener(Self::palette_down))
            .on_action(cx.listener(Self::confirm_palette))
            .on_action(cx.listener(Self::dismiss_palette))
            .on_action(cx.listener(Self::next_profile))
            .on_action(cx.listener(Self::previous_profile))
            .on_action(cx.listener(Self::show_about))
            .on_action(cx.listener(Self::dismiss_about))
            .on_action(cx.listener(Self::toggle_stats_sources))
            .on_action(cx.listener(Self::toggle_source))
            .on_action(cx.listener(Self::source_next))
            .on_action(cx.listener(Self::source_previous))
            .on_action(cx.listener(Self::source_next_hunk))
            .on_action(cx.listener(Self::source_previous_hunk))
            .on_action(cx.listener(Self::source_page_down))
            .on_action(cx.listener(Self::source_page_up))
            .on_action(cx.listener(Self::source_refresh))
            .on_action(cx.listener(Self::source_stage))
            .on_action(cx.listener(Self::source_stage_hunk))
            .on_action(cx.listener(Self::source_unstage))
            .on_action(cx.listener(Self::source_discard))
            .on_action(cx.listener(Self::source_checkout))
            .on_action(cx.listener(Self::source_confirm))
            .on_action(cx.listener(Self::source_cancel))
            .on_action(cx.listener(Self::source_compose))
            .on_action(cx.listener(Self::source_generate))
            .on_action(cx.listener(Self::close_source))
            .on_action(cx.listener(Self::composer_next_session))
            .on_action(cx.listener(Self::composer_previous_session))
            .on_action(cx.listener(Self::close_composer))
            .on_action(cx.listener(Self::quit))
            .on_key_down(cx.listener(Self::key_down))
            .child(header)
            .children(notice_panel)
            .children(palette_panel)
            .child(if let Some(logs) = logs_panel {
                logs
            } else if let Some(composer) = composer_panel {
                composer
            } else if let Some(source) = source_panel {
                source
            } else if let Some(about) = about_panel {
                about
            } else if empty_palette {
                div()
                    .p(px(12.0))
                    .text_color(rgb(theme.ui(UiToken::TextMuted)))
                    .child(SharedString::from("No command matches that."))
                    .into_any_element()
            } else {
                list.into_any_element()
            })
            .child(stats_bar)
            .child(
                div()
                    .p(px(12.0))
                    .text_color(rgb(theme.ui(UiToken::TextMuted)))
                    .text_size(px(11.0))
                    .child(SharedString::from(footer))
                    .child(SharedString::from(
                        "secondary-shift-p — command palette · down/up — profile · f4 — where the stats came from · f6 — source control · escape — close · secondary-q — quit",
                    )),
            )
    }
}

/// One integration, as the bar draws it.
///
/// A projection of [`acpilot_stats::Row`], not a second measurement: the words are
/// the crate's, and what is added here is what only a window can answer — the
/// glyph, the theme tokens and the pixel lengths.
struct Segment {
    marker: &'static str,
    label: String,
    stale: bool,
    quiet: bool,
    /// The provenance line, when the bar is showing sources instead of figures.
    sources: Option<String>,
    context: Option<TrackView>,
    credits: Option<TrackView>,
}

/// One measured quantity, ready to draw.
struct TrackView {
    /// The filled length in pixels, or `None` for a figure with no denominator.
    width: Option<f32>,
    colour: UiToken,
    figure: UiToken,
    text: String,
}

impl Segment {
    fn of(row: &Row, sources: bool) -> Self {
        Self {
            marker: stats::marker(row.kind),
            label: row.label.clone(),
            stale: row.stale,
            quiet: row.is_quiet(),
            sources: sources.then(|| row.sources()),
            context: row.context.as_ref().map(TrackView::of),
            credits: row.credits.as_ref().map(TrackView::of),
        }
    }
}

impl TrackView {
    fn of(track: &Track) -> Self {
        Self {
            width: stats::fill_width(track),
            colour: stats::source_token(track.source),
            figure: stats::figure_token(track.source),
            text: track.text.clone(),
        }
    }
}

/// One integration's place on the bar: a glyph, a name, and what it costs.
///
/// A row with nothing reported says so instead of drawing two empty strips, which
/// would be read as two zeros.
fn segment_element(theme: &GuiTheme, segment: &Segment) -> AnyElement {
    let label = if segment.stale {
        theme.ui(UiToken::TextMuted)
    } else {
        theme.ui(UiToken::Text)
    };
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .text_color(rgb(theme.ui(UiToken::TextMuted)))
                .child(SharedString::from(segment.marker)),
        )
        .child(
            div()
                .text_color(rgb(label))
                .child(SharedString::from(segment.label.clone())),
        );
    // A stale reading keeps its label and loses its emphasis: the number is still
    // the last one somebody reported, and when is enough to read it right.
    if segment.stale {
        row = row.child(muted(theme, "old"));
    }
    if let Some(sources) = &segment.sources {
        row = row.child(muted(theme, sources.clone()));
    } else if segment.quiet {
        row = row.child(muted(theme, "nothing reported"));
    } else {
        if let Some(context) = &segment.context {
            row = row.child(measured(theme, context));
        }
        if let Some(credits) = &segment.credits {
            row = row.child(muted(theme, "cr"));
            row = row.child(measured(theme, credits));
        }
    }
    row.into_any_element()
}

/// A track and the figures beside it, kept together so a length and its number
/// cannot drift apart when the bar is reflowed.
fn measured(theme: &GuiTheme, view: &TrackView) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(track_strip(theme, view))
        .child(
            div()
                .text_color(rgb(theme.ui(view.figure)))
                .child(SharedString::from(view.text.clone())),
        )
        .into_any_element()
}

/// The strip itself: a filled length over a track-coloured bed.
///
/// A figure with no denominator is a hairline instead of a full or an empty strip,
/// so "nobody reported a window" cannot be read as "the window is nearly empty" or
/// as "there is no conversation".
fn track_strip(theme: &GuiTheme, view: &TrackView) -> AnyElement {
    let Some(width) = view.width else {
        return div()
            .w(px(stats::TRACK_WIDTH))
            .h(px(stats::INDETERMINATE_HEIGHT))
            .bg(rgb(theme.ui(UiToken::TextMuted)))
            .into_any_element();
    };
    div()
        .w(px(stats::TRACK_WIDTH))
        .h(px(stats::TRACK_HEIGHT))
        .bg(rgb(theme.ui(UiToken::Border)))
        .child(
            div()
                .w(px(width))
                .h(px(stats::TRACK_HEIGHT))
                .bg(rgb(theme.ui(view.colour))),
        )
        .into_any_element()
}

/// Secondary text on the bar.
fn muted(theme: &GuiTheme, text: impl Into<SharedString>) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .text_color(rgb(theme.ui(UiToken::TextMuted)))
        .child(text)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keystroke_in_the_keymap_parses() {
        // `KeyBinding::new` panics on a malformed keystroke, so building the whole
        // table is the test: a typo in "secondary-shift-p" fails here rather than
        // at somebody's first keypress.
        let expected: usize = keymap::DEFAULT
            .iter()
            .map(|binding| binding.contexts.len())
            .sum();
        // Plus the one binding that is deliberately not in the table: Escape
        // closes About. `key_bindings` appends it, so counting only the table
        // is off by one.
        assert_eq!(key_bindings().len(), expected + 1);
    }

    #[test]
    fn about_says_which_build_this_is() {
        // The panel draws these rows in this order, so the four facts a bug report
        // asks for are pinned here rather than in a screenshot: which build, under
        // what licence, where the manual is, what built it.
        let lines = about_lines();
        assert_eq!(lines.len(), 4, "four rows, no more and no fewer");
        let value = |label: &str| {
            lines
                .iter()
                .find(|(name, _)| *name == label)
                .map(|(_, value)| *value)
        };
        // The same constant `acpilot --version` and the daemon report: a window
        // that says 0.1.0 while its tarball says 0.4.2 is a bug report about a
        // build nobody has.
        assert_eq!(value("Version"), Some(acpilot_core::VERSION));
        assert_eq!(value("License"), Some("MIT OR Apache-2.0"));
        assert_eq!(value("Field manual"), Some("rudeboy.dev/acpilot"));
        assert_eq!(value("Built with"), Some("Freebuff — freebuff.com"));
    }

    #[test]
    fn the_menu_carries_the_palette_and_a_way_out() {
        let menus = menus();
        assert_eq!(menus.len(), 2);
        assert_eq!(menus[0].name.to_string(), "Acpilot");
        assert_eq!(
            menus[0].items.len(),
            5,
            "about, palette and quit, each separated: the three things a window with one pane needs"
        );
        assert_eq!(menus[1].name.to_string(), "Profile");
    }
}

/// The shell in a window, driven the way a person drives it.
///
/// `gui-tests` is gpui's own headless harness — a platform with no screen and a
/// real `Context` — because the things worth testing here are inside the view.
/// That means which overlay is on top, and what a command does to it. A copy of
/// that logic in a test would test the copy. It is a feature of its own so that the plain
/// workspace gate still compiles neither gpui nor a graphics stack.
#[cfg(all(test, feature = "gui-tests"))]
mod drawn {
    use super::*;

    fn theme() -> GuiTheme {
        let extensions = acpilot_extensions::builtin::load_all().expect("the built-ins load");
        GuiTheme::from_extensions(&extensions, "acpilot.night-flight")
            .expect("night-flight resolves")
    }

    /// A row as the daemon would report it: half a window the server measured, and
    /// no credit bar, because a local server owes nothing.
    fn rows() -> Vec<Row> {
        use acpilot_proto::stats::{IntegrationKind, StatSource};

        vec![Row {
            id: "lmstudio".to_owned(),
            kind: IntegrationKind::Provider,
            label: "lmstudio".to_owned(),
            context: Some(Track {
                fill: Some(0.5),
                text: "16.4k / 32.8k".to_owned(),
                source: StatSource::Server,
            }),
            credits: None,
            updated_at: "2026-10-30T12:00:00Z".to_owned(),
            stale: false,
        }]
    }

    fn session_summary(id: &str, title: &str) -> acpilot_proto::session::SessionSummary {
        acpilot_proto::session::SessionSummary {
            id: id.to_owned(),
            profile: "acpilot".to_owned(),
            workspace_id: "acpilot".to_owned(),
            agent_id: "mock".to_owned(),
            title: title.to_owned(),
            status: acpilot_proto::session::SessionStatus::Idle,
            driver_id: None,
            created_at: "2026-11-07T12:00:00Z".to_owned(),
            updated_at: "2026-11-07T12:00:00Z".to_owned(),
        }
    }

    /// A repository with one staged path and two sessions to choose between.
    fn staged_source() -> Source {
        let mut source = Source::loading();
        source.apply(
            acpilot_proto::git::GitStatus {
                branch: Some("main".to_owned()),
                upstream: None,
                ahead: 0,
                behind: 0,
                head: None,
                files: vec![acpilot_proto::git::GitStatusEntry {
                    path: "src/main.rs".to_owned(),
                    old_path: None,
                    index: acpilot_proto::git::GitChangeKind::Modified,
                    worktree: acpilot_proto::git::GitChangeKind::Unmodified,
                }],
            },
            acpilot_proto::git::GitDiff::default(),
            acpilot_proto::git::GitDiff::default(),
            vec![session_summary("s1", "one"), session_summary("s2", "two")],
        );
        source
    }

    #[gpui::test]
    async fn the_composer_drafts_from_the_session_it_shows(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));
        let (requests, sent) = std::sync::mpsc::channel();

        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_git_sender(requests);
                shell.source = Some(staged_source());
                shell.open_composer(false, cx);
            });
        });
        assert!(
            visual.update(|_window, cx| shell
                .read(cx)
                .composer()
                .is_some_and(|composer| composer.session_id.is_none())),
            "the first listed session is the default"
        );

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.composer_next_session(&ComposerNextSession, window, cx);
            });
        });
        assert_eq!(
            visual.update(|_window, cx| shell
                .read(cx)
                .composer()
                .and_then(|composer| composer.session_id.clone())),
            Some("s2".to_owned()),
            "tab chooses the second session"
        );

        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| shell.generate_draft(cx));
        });
        assert_eq!(
            sent.try_recv().expect("a generate request"),
            GitCommand::Generate("s2".to_owned()),
            "ctrl-g asks the session the composer is showing"
        );
    }

    #[gpui::test]
    async fn restore_actions_are_armed_and_confirmed(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));
        let (requests, sent) = std::sync::mpsc::channel();

        visual.update(|_window, cx| {
            shell.update(cx, |shell, _cx| {
                shell.set_git_sender(requests);
                let mut source = staged_source();
                source.status.head = Some("0123456789abcdef".to_owned());
                source.status.files[0].worktree = acpilot_proto::git::GitChangeKind::Modified;
                shell.source = Some(source);
            });
        });

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_discard(&SourceDiscard, window, cx);
            });
        });
        assert_eq!(
            visual.update(|_window, cx| shell
                .read(cx)
                .source()
                .and_then(|source| source.pending.clone())),
            Some(source::PendingRestore {
                restore: Restore::Discard,
                path: "src/main.rs".to_owned(),
            }),
            "d arms the selected path instead of writing it"
        );
        assert!(sent.try_recv().is_err(), "arming sends no request");

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_confirm(&SourceConfirm, window, cx);
            });
        });
        assert_eq!(
            sent.try_recv().expect("a discard request"),
            GitCommand::Discard("src/main.rs".to_owned())
        );

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_checkout(&SourceCheckout, window, cx);
            });
        });
        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_confirm(&SourceConfirm, window, cx);
            });
        });
        assert_eq!(
            sent.try_recv().expect("a checkout request"),
            GitCommand::Checkout("src/main.rs".to_owned())
        );
    }

    #[gpui::test]
    async fn hunk_actions_choose_and_stage_one_unstaged_hunk(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));
        let (requests, sent) = std::sync::mpsc::channel();

        visual.update(|_window, cx| {
            shell.update(cx, |shell, _cx| {
                shell.set_git_sender(requests);
                let mut source = staged_source();
                source.status.files[0].index = acpilot_proto::git::GitChangeKind::Unmodified;
                source.status.files[0].worktree = acpilot_proto::git::GitChangeKind::Modified;
                source.unstaged_diff.patch = "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1 @@\n-a\n+b\n@@ -20 +20 @@\n-c\n+d\n".to_owned();
                shell.source = Some(source);
            });
        });

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_next_hunk(&SourceNextHunk, window, cx);
            });
        });
        assert_eq!(
            visual.update(|_window, cx| shell.read(cx).source().map(Source::selected_hunk)),
            Some(1),
            "l chooses the second unstaged hunk"
        );

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.source_stage_hunk(&SourceStageHunk, window, cx);
            });
        });
        assert_eq!(
            sent.try_recv().expect("a stage-hunk request"),
            GitCommand::StageHunk {
                path: "src/main.rs".to_owned(),
                hunk: 1,
            },
            "shift-s sends the selected hunk, not the path"
        );
    }

    /// The path that works on Linux and Windows, where gpui 0.2.2 draws no menu
    /// bar: the palette row is the only way in.
    #[gpui::test]
    async fn the_palette_row_opens_about_and_escape_closes_it(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));

        assert!(
            !visual.update(|_window, cx| shell.read(cx).showing_about()),
            "a window does not start with About on top of it"
        );

        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| {
                shell.run(CommandId::About, cx);
            });
        });
        assert!(
            visual.update(|_window, cx| shell.read(cx).showing_about()),
            "the palette row shows About where there is no menu bar"
        );

        // Escape, as the keymap binds it: the same action the binding names.
        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.dismiss_about(&DismissAbout, window, cx);
            });
        });
        assert!(
            !visual.update(|_window, cx| shell.read(cx).showing_about()),
            "escape closes it again"
        );
    }

    /// The bar draws what the daemon measured: a row arrives already measured, and
    /// the window only lays it out. `F4` swaps every figure for its source, and the
    /// same key puts them back.
    #[gpui::test]
    async fn the_stats_bar_takes_the_daemons_rows_and_f4_shows_their_sources(
        cx: &mut gpui::TestAppContext,
    ) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));
        assert!(
            visual.update(|_window, cx| shell.read(cx).integrations().is_empty()),
            "a window with no daemon behind it starts with an empty bar"
        );

        let rows = rows();
        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| shell.set_stats(rows.clone(), cx));
        });
        assert_eq!(
            visual.update(|_window, cx| shell.read(cx).integrations().len()),
            1,
            "the row the daemon reported is on the bar"
        );
        assert!(
            !visual.update(|_window, cx| shell.read(cx).showing_stats_sources()),
            "and it is drawn as figures to begin with"
        );

        let segment = Segment::of(&rows[0], false);
        let context = segment.context.expect("a context track");
        assert_eq!(
            context.width,
            Some(stats::TRACK_WIDTH / 2.0),
            "half a window is half a track, in pixels"
        );
        assert_eq!(
            context.text, "16.4k / 32.8k",
            "the sentence is the shared crate's, not the window's"
        );
        assert!(
            segment.credits.is_none() && !segment.quiet,
            "a local server owes nothing, which is not the same as reporting nothing"
        );

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_stats_sources(&ToggleStatsSources, window, cx);
            });
        });
        let shown = visual.update(|_window, cx| {
            let shell = shell.read(cx);
            (
                shell.showing_stats_sources(),
                Segment::of(&rows[0], true).sources,
            )
        });
        assert!(shown.0, "F4 puts the provenance on the bar");
        assert_eq!(
            shown.1.as_deref(),
            Some("context server · credits —"),
            "which is the row's own words, including the credits nobody reported"
        );

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_stats_sources(&ToggleStatsSources, window, cx);
            });
        });
        assert!(
            !visual.update(|_window, cx| shell.read(cx).showing_stats_sources()),
            "and the same key puts the numbers back"
        );
    }

    /// The bar is painted, not just stored: the shell is the window's root view
    /// here, so drawing it lays the profile list, the bar and the footer out. A
    /// track that cannot be laid out or a colour token the theme does not have
    /// fails here rather than at somebody's first launch.
    #[gpui::test]
    async fn the_window_draws_with_the_stats_bar(cx: &mut gpui::TestAppContext) {
        let (shell, visual) = cx.add_window_view(|_window, cx| Shell::new(Vec::new(), theme(), cx));

        // Once with nothing reported, once with a measured row, and once in the
        // provenance view: the three shapes the bar has.
        let _ = visual.update(|window, cx| window.draw(cx));
        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| shell.set_stats(rows(), cx));
        });
        let _ = visual.update(|window, cx| window.draw(cx));
        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_stats_sources(&ToggleStatsSources, window, cx);
            });
        });
        let _ = visual.update(|window, cx| window.draw(cx));
    }

    /// About and the palette share one escape key, so opening About has to close
    /// the palette — otherwise one key would have to dismiss two overlays.
    #[gpui::test]
    async fn opening_about_closes_the_palette(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));

        let opened = visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_palette(&TogglePalette, window, cx);
                shell.showing_palette()
            })
        });
        assert!(opened, "the palette opens to begin with");

        visual.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_about(&ShowAbout, window, cx);
            });
        });

        let state = visual.update(|_window, cx| {
            shell.update(cx, |shell, _cx| {
                (shell.showing_about(), shell.showing_palette())
            })
        });
        assert_eq!(state, (true, false), "About on top, palette closed");
    }

    /// The three transport choices send the requests they name, and the log answer
    /// opens a panel instead of a modal.
    #[gpui::test]
    async fn the_transport_choices_do_what_they_say(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let shell = visual.update(|_window, cx| cx.new(|cx| Shell::new(Vec::new(), theme(), cx)));
        let (commands, sent) = std::sync::mpsc::channel();

        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_host_sender(commands);
                shell.apply_host_update(
                    crate::daemon::HostUpdate::Rows(vec![acpilot_proto::host::HostSummary {
                        id: "ssh:box".to_owned(),
                        label: "box".to_owned(),
                        kind: acpilot_proto::host::HostKind::Ssh,
                        connected: true,
                        transport: Some(TransportState::Degraded),
                        capabilities: None,
                    }]),
                    cx,
                );
                shell.retry_transport_now(cx);
                shell.keep_editing_offline_now(cx);
                shell.inspect_logs_now(cx);
            });
        });

        assert_eq!(
            sent.try_recv().ok(),
            Some(crate::daemon::HostCommand::Retry("ssh:box".to_owned())),
            "Retry names the stalled host"
        );
        assert_eq!(
            sent.try_recv().ok(),
            Some(crate::daemon::HostCommand::Logs),
            "Inspect logs asks for the daemon log"
        );
        assert!(visual.update(|_window, cx| shell.read(cx).notice().is_some()));

        visual.update(|_window, cx| {
            shell.update(cx, |shell, cx| {
                shell.apply_host_update(
                    crate::daemon::HostUpdate::Logs(acpilot_proto::log::LogTail {
                        path: "/tmp/acpilotd.jsonl".to_owned(),
                        lines: vec!["a stalled helper".to_owned()],
                        truncated: false,
                    }),
                    cx,
                );
            });
        });
        assert!(
            visual.update(|_window, cx| shell.read(cx).showing_logs()),
            "the log tail opens the panel"
        );
    }
}
