//! `acpilot-gui` — the window, opened on the profile a path implies.
//!
//! ```bash
//! cargo run -p acpilot-gui --features gui                    # this directory
//! cargo run -p acpilot-gui --features gui -- src/main.rs     # its project
//! cargo run -p acpilot-gui --features gui -- --profile work
//! cargo run -p acpilot-gui --features gui -- --profile ~/.config/acpilot/profiles/work
//! ```
//!
//! The path is the whole argument surface for the usual launch: a directory is the
//! project, a file climbs to the one it is in, and the profile follows from that
//! project's settings. `--profile` remains for the case a directory cannot express —
//! two profiles of the same tree — and it wins when it is given.
//!
//! A launch that finds another instance running hands it the request and exits
//! instead of starting a second process. That is what first paint costs: gpui
//! creates its device before the first frame, 320–411 ms of Direct3D on the
//! machines we measured, and nothing at the pin lets a caller defer or overlap it
//! (`site/src/content/docs/developers/measurements/gui-bench.md`). A reused process opens the next window in 30–55
//! ms, because the device is already there.

use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use acpilot_gui::app;
use acpilot_gui::platform::{self, Claim};
use acpilot_gui::profiles;
use acpilot_gui::theme::GuiTheme;
use acpilot_gui::{Shell, daemon};
use acpilot_stats::Row;
use clap::Parser;
use futures::StreamExt as _;
use gpui::{App, Application, Entity};

/// The Acpilot desktop app.
#[derive(Debug, Parser)]
#[command(name = "acpilot-gui", version, about)]
struct Cli {
    /// A directory, or a file inside one. Defaults to this directory.
    ///
    /// A directory is the workspace. A file climbs its parents until it finds
    /// `.acpilot/config.toml`, and the profile comes from that project's settings.
    #[arg(value_name = "PATH")]
    path: Option<std::path::PathBuf>,

    /// A profile name, or a profile directory, to open. Repeat for more than one.
    ///
    /// Wins over the profile a project implies, for the case a path cannot express.
    #[arg(long, value_name = "NAME|DIR")]
    profile: Vec<std::path::PathBuf>,

    /// Theme id to draw with, overriding the one the settings name.
    ///
    /// The theme is a setting: `[preferences] theme_gui` in the user's config, or
    /// in the project's `.acpilot/config.toml`, and this flag is only for looking
    /// at another one without editing either.
    #[arg(long, value_name = "ID")]
    theme: Option<String>,

    /// Endpoint of the daemon: a URL, or a unix socket path.
    ///
    /// Defaults to `ACPILOT_API_URL`, then the per-user socket (or loopback HTTP
    /// on Windows). The same string `acpilot tui` uses, so a window and a terminal
    /// started together reach one daemon.
    #[arg(long, env = "ACPILOT_API_URL", value_name = "URL|PATH")]
    api_url: Option<String>,

    /// Bearer token for a daemon on a TCP endpoint.
    ///
    /// Without it the token a local daemon wrote is read, so a window against
    /// `acpilot serve` needs only its URL. A socket needs none.
    #[arg(long, env = "ACPILOT_TOKEN", value_name = "TOKEN")]
    token: Option<String>,
}

/// Recolour every open window when the daemon announces new settings.
///
/// A poll on the app's own timer rather than an `await` on the channel: the
/// receiver is a blocking one filled by a plain thread, and the window's executor
/// has to stay free to draw. 120 ms is under the threshold where a recolour reads
/// as a missed frame and far above a busy loop. Only the newest theme is applied —
/// two saves inside one tick are one repaint, not two flickers.
fn recolour_on_settings(
    cx: &mut App,
    shells: Arc<Mutex<Vec<Entity<Shell>>>>,
    changed: std::sync::mpsc::Receiver<GuiTheme>,
    latest: Arc<Mutex<GuiTheme>>,
) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let mut newest: Option<GuiTheme> = None;
            while let Ok(theme) = changed.try_recv() {
                newest = Some(theme);
            }
            let Some(theme) = newest else {
                continue;
            };
            // A window opened from now on starts with this theme, not the one the
            // process launched with: opening a window is not a reason to undo a
            // save that already recoloured the others.
            *latest.lock().unwrap_or_else(PoisonError::into_inner) = theme.clone();
            let windows = shells
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            for shell in windows {
                let theme = theme.clone();
                // The app is shutting down when this fails, which is the one
                // reason to stop asking.
                if cx
                    .update(|cx| shell.update(cx, |shell, cx| shell.set_theme(theme, cx)))
                    .is_err()
                {
                    return;
                }
            }
        }
    })
    .detach();
}

/// Push the daemon's stats at every open window when a new answer arrives.
///
/// The same shape as `recolour_on_settings`: a poll on the app's own timer, because
/// the receiver is a blocking channel filled by a plain thread. The newest answer
/// wins inside one tick — the rows are a snapshot, so an older one is not news.
fn measure_on_stats(
    cx: &mut App,
    shells: Arc<Mutex<Vec<Entity<Shell>>>>,
    changed: std::sync::mpsc::Receiver<Vec<Row>>,
) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let mut latest: Option<Vec<Row>> = None;
            while let Ok(rows) = changed.try_recv() {
                latest = Some(rows);
            }
            let Some(rows) = latest else {
                continue;
            };
            let windows = shells
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            for shell in windows {
                let rows = rows.clone();
                // The app is shutting down when this fails, which is the one reason
                // to stop asking.
                if cx
                    .update(|cx| shell.update(cx, |shell, cx| shell.set_stats(rows, cx)))
                    .is_err()
                {
                    return;
                }
            }
        }
    })
    .detach();
}

/// Push the daemon's transport state at every open window.
///
/// The badge is one word, so the window keeps only the worst host, with the same
/// ranking the terminal uses. Equal states are not a repaint: the window compares
/// first.
fn watch_transport(
    cx: &mut App,
    shells: Arc<Mutex<Vec<Entity<Shell>>>>,
    changed: std::sync::mpsc::Receiver<acpilot_gui::daemon::HostUpdate>,
) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let mut updates = Vec::new();
            while let Ok(update) = changed.try_recv() {
                updates.push(update);
            }
            if updates.is_empty() {
                continue;
            }
            let windows = shells
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            for shell in windows {
                for update in updates.clone() {
                    if cx
                        .update(|cx| {
                            shell.update(cx, |shell, cx| shell.apply_host_update(update, cx))
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
        }
    })
    .detach();
}

/// Push git answers at every open window, the same shape as the other two polls.
/// A source read, a draft and a commit are commands rather than a clock, but the
/// window still applies them on its own timer so the worker never touches gpui.
fn apply_git_updates(
    cx: &mut App,
    shells: Arc<Mutex<Vec<Entity<Shell>>>>,
    changed: std::sync::mpsc::Receiver<acpilot_gui::daemon::GitUpdate>,
) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let mut updates = Vec::new();
            while let Ok(update) = changed.try_recv() {
                updates.push(update);
            }
            if updates.is_empty() {
                continue;
            }
            let windows = shells
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            for shell in windows {
                for update in updates.clone() {
                    if cx
                        .update(|cx| shell.update(cx, |shell, cx| shell.apply_git(update, cx)))
                        .is_err()
                    {
                        return;
                    }
                }
            }
        }
    })
    .detach();
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let endpoint = cli.api_url.clone().unwrap_or_else(daemon::endpoint);
    let token = cli.token.clone().or_else(daemon::token);

    let profiles = match profiles::open_for(cli.path.as_deref(), &cli.profile) {
        Ok(profiles) => profiles,
        Err(error) => {
            eprintln!("acpilot-gui: {error}");
            return ExitCode::FAILURE;
        }
    };

    let extensions = match acpilot_extensions::builtin::load_all() {
        Ok(extensions) => extensions,
        Err(errors) => {
            // Our own files failing is a build-time bug that `include_str!`
            // cannot catch (a schema mistake, not a missing file), so say all of
            // them rather than the first.
            for error in errors {
                eprintln!("acpilot-gui: built-in extension: {error}");
            }
            return ExitCode::FAILURE;
        }
    };

    // The settings are the ground truth: the theme is a preference, and this flag
    // is the override. A launch whose settings do not parse should say so rather
    // than draw in a theme nobody chose.
    let theme_id = match cli.theme.clone() {
        Some(id) => id,
        None => match profiles::theme_id(cli.path.as_deref()) {
            Ok(id) => id,
            Err(error) => {
                eprintln!("acpilot-gui: {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    let theme = match GuiTheme::from_extensions(&extensions, &theme_id) {
        Ok(theme) => theme,
        Err(error) => {
            eprintln!("acpilot-gui: theme: {error}");
            return ExitCode::FAILURE;
        }
    };
    // The newest theme any window should open with. A forwarded launch is a new
    // window in this process, not a new process, so it reads this rather than the
    // launch theme.
    let latest_theme = Arc::new(Mutex::new(theme.clone()));

    // The daemon's answer is the live one: the launch theme above is what the
    // window opens with, and a `prefs` frame replaces it. A daemon that is not
    // running costs this thread one failed request, not a window.
    let (settings, changed) = std::sync::mpsc::channel::<GuiTheme>();
    daemon::follow(
        endpoint.clone(),
        token.clone(),
        extensions.clone(),
        move |theme| {
            let _ = settings.send(theme);
        },
    );

    // The stats bar is a second, slower question to the same daemon: the roster and
    // what each integration costs. A window with no daemon behind it keeps an empty
    // bar that says so, rather than failing a launch over a footer.
    let (stats, stats_changed) = std::sync::mpsc::channel::<Vec<Row>>();
    daemon::follow_stats(endpoint.clone(), token.clone(), move |rows| {
        let _ = stats.send(rows);
    });

    // The transport badge is the daemon's reading, polled rather than inferred. A
    // window that timed out on its own would disagree with the terminal about the
    // same host (P19-7). The same worker serves the three choices from the header
    // and the palette.
    let (hosts, hosts_changed) = std::sync::mpsc::channel::<acpilot_gui::daemon::HostUpdate>();
    let (host_commands, host_command_rx) =
        std::sync::mpsc::channel::<acpilot_gui::daemon::HostCommand>();
    {
        let hosts = hosts.clone();
        daemon::follow_hosts(endpoint.clone(), token.clone(), move |update| {
            let _ = hosts.send(update);
        });
    }
    {
        let hosts = hosts.clone();
        daemon::follow_host_commands(
            endpoint.clone(),
            token.clone(),
            host_command_rx,
            move |update| {
                let _ = hosts.send(update);
            },
        );
    }

    // The source-control pane's worker: one thread, commands in, answers out. The
    // sender reaches every window; the receiver is the worker's.
    let (git_requests, git_commands) = std::sync::mpsc::channel();
    let (git_updates, git_changed) = std::sync::mpsc::channel();
    daemon::follow_git(endpoint, token, git_commands, move |update| {
        let _ = git_updates.send(update);
    });

    // The claim is taken before the runtime starts, so a launch that is only
    // handing over never pays for a renderer. It is also taken after the profiles
    // and theme are validated: a second instance with a typo in `--profile`
    // should fail loudly here rather than be silently forwarded to a window the
    // user cannot see.
    let requests = match platform::claim() {
        Claim::Secondary => {
            println!("acpilot-gui: asked the running instance to open a window");
            return ExitCode::SUCCESS;
        }
        Claim::Primary(instance) => Some(instance.requests()),
        Claim::Unavailable => None,
    };

    Application::new().run(move |cx: &mut App| {
        // Native menus, where the platform draws them (macOS). The palette is
        // the path that works everywhere, which is why the same actions are
        // bound to keys as well as listed here.
        cx.set_menus(app::menus());
        // Once, on the app: a second window shares this keymap, and binding it
        // again per window would append a duplicate for every launch.
        cx.bind_keys(app::key_bindings());
        // Every window, so a settings change reaches all of them. A forwarded
        // launch opens one more while the app is running; it joins the list.
        let shells: Arc<Mutex<Vec<Entity<Shell>>>> = Arc::default();
        let opened = app::open_window(cx, profiles.clone(), theme.clone())
            .expect("the platform accepted a window");
        opened.update(cx, |shell, _cx| {
            shell.set_git_sender(git_requests.clone());
            shell.set_host_sender(host_commands.clone());
        });
        shells
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(opened);
        recolour_on_settings(cx, Arc::clone(&shells), changed, Arc::clone(&latest_theme));
        measure_on_stats(cx, Arc::clone(&shells), stats_changed);
        watch_transport(cx, Arc::clone(&shells), hosts_changed);
        apply_git_updates(cx, Arc::clone(&shells), git_changed);

        let Some(mut requests) = requests else {
            return;
        };
        let trace = std::env::var_os("ACPILOT_GUI_TRACE").is_some();
        cx.spawn(async move |cx| {
            while requests.next().await.is_some() {
                let profiles = profiles.clone();
                let theme = latest_theme
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                // `activate` matters: a forwarded launch is a person asking for
                // the window *now*, and opening it behind a terminal would look
                // like the second launch did nothing.
                let opened = cx.update(|cx| {
                    let started = std::time::Instant::now();
                    let opened = app::open_window(cx, profiles, theme);
                    cx.activate(true);
                    if let Ok(shell) = &opened {
                        let git = git_requests.clone();
                        let commands = host_commands.clone();
                        shell.update(cx, |shell, _cx| {
                            shell.set_git_sender(git);
                            shell.set_host_sender(commands);
                        });
                        shells
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(shell.clone());
                    }
                    opened.map(|_| (cx.windows().len(), started.elapsed()))
                });
                match opened {
                    // The app is shutting down; the channel's sender is dropped
                    // with the listener when this task ends.
                    Err(_) => break,
                    Ok(Err(error)) => {
                        eprintln!(
                            "acpilot-gui: the running instance could not open a window: {error:#}"
                        );
                    }
                    Ok(Ok((windows, took))) if trace => {
                        eprintln!(
                            "acpilot-gui: opened a window in {} ms, {windows} now open",
                            took.as_millis()
                        );
                    }
                    Ok(Ok(_)) => (),
                }
            }
        })
        .detach();
    });

    ExitCode::SUCCESS
}
