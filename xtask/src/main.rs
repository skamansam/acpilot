//! Development tasks, reachable as `cargo xtask <command>`.
//!
//! The point is that CI and a developer's shell run the *same* commands, so
//! "works for me" means something. Commands that belong to phases which have not
//! shipped yet fail loudly rather than pretending to succeed.

mod resources;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "Acpilot development tasks")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Everything CI enforces that can run locally. That covers formatting, lints,
    /// the workspace tests, and the desktop shell behind its `gui` feature. It also
    /// covers the web UI's types, tests and embedded-page drift. The design phase's
    /// P0-5 probe.
    /// `wsl-bench` needs a WSL2 runner and stays out.
    Check {
        /// Leave the web UI out. The Rust-only loop: fmt, clippy, nextest, the
        /// shell build and the probe, without Node or a browser test.
        #[arg(long)]
        no_web: bool,
    },
    /// The checks of the design phase's P0-5 probe alone. CI's `probes` job runs this, so the six
    /// steps are written once — here — and cannot drift from what a developer
    /// runs locally.
    Probe,
    /// The web UI's half of the gate alone: types, both test runs, and the embedded
    /// page compared with its source.
    ///
    /// CI's `web` job runs this, and `cargo xtask check` runs it last, so the
    /// commands are written once, here. A runner cannot check something a
    /// developer's shell does not. It is the mirror of `check --no-web`, which is
    /// everything except this.
    WebCheck,
    /// Check a branch's history against the branch it will merge into.
    ///
    /// CI's `history` job runs this, and it is the mechanical half of CONTRIBUTING's
    /// "Git history" rules. Every rule is a state this repository has been in: a merge
    /// that kept one side's tree, a pull request that could not merge. The same
    /// patch twice under two hashes.
    HistoryCheck {
        /// The ref this branch will merge into. `origin/main` locally. CI passes the
        /// pull request's base branch.
        #[arg(long, value_name = "REF", default_value = "origin/main")]
        base: String,
    },
    /// Write the web client's copy of the daemon's OpenAPI document, or compare it
    /// with the committed one.
    ///
    /// The document is committed because the TypeScript generated from it is
    /// committed. A generator that asked a running daemon would be a build step
    /// that only works on the machine that has one. `web-check` runs the compare.
    WebSchema {
        /// Compare instead of writing. A difference fails.
        #[arg(long)]
        check: bool,
    },
    /// The desktop shell's half of the gate alone: its lint, its link, and its
    /// tests.
    ///
    /// CI's `gui` job runs this, and `cargo xtask check` builds the shell but stops
    /// there. `gui-tests` is a second gpui build, and the lint wants it too, since
    /// the harness changes what `cfg(test)` compiles under `--all-targets`. Before
    /// this task, three of that job's steps were raw cargo lines. Now the feature
    /// pair and the order are written once.
    GuiCheck,
    /// The Forge-dependent code alone: `acpilot-widgets`' `forge` feature
    /// (gpui-kit base) and `acpilot-tui`'s `forge` feature (ratatui base).
    ///
    /// CI's `forge` job runs this. The workspace gate cannot, because the `forge`
    /// features are off by default, so a plain `cargo test` compiles no Forge
    /// runtime. ADR 0017 and ADR 0018 keep the renderers behind those features,
    /// and this task is what stops them from rotting unwatched. The two runs are
    /// separate cargo calls because the Forge base features are mutually
    /// exclusive in one build.
    ForgeCheck,
    /// Build a client, or the daemon it talks to, without running anything.
    ///
    /// `build` rather than `cargo build` for two reasons a newcomer pays for
    /// once each: the TUI is a library inside the `acpilot` binary *and* spawns
    /// `acpilotd` as a sibling. Building it means building two packages. And
    /// the desktop app sits behind a `gui` feature that a plain `cargo run`
    /// forgets. Both facts live here instead of in a wiki page.
    Build {
        /// What to build: `tui`, `gui`, `daemon`, or `all`.
        #[arg(value_enum)]
        app: App,
        /// An optimised build. Off by default: a debug build is what a
        /// development loop wants, and it is several times faster to produce.
        #[arg(long)]
        release: bool,
    },
    /// Run a client, or the daemon, in the foreground as a debug build.
    ///
    /// Arguments after `--` go to the program, so the flags are the program's
    /// own: `cargo xtask run tui -- .` opens this directory, and
    /// `cargo xtask run daemon -- --profile DIR` is the daemon's flag, not this
    /// task's.
    Run {
        /// What to run: `tui`, `gui`, or `daemon`.
        #[arg(value_enum)]
        app: App,
        /// Arguments for the program, verbatim.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run one app's tests.
    ///
    /// `test gui` is the reason this exists: the shell's tests need the `gui`
    /// feature *and* gpui's headless `test-support` harness, a pair the
    /// workspace gate deliberately does not compile. `test tui` and `test
    /// daemon` are the same packages the build task names, so a change to one
    /// frontend has a single command that covers it and its daemon.
    Test {
        /// What to test: `tui`, `gui`, `daemon`, or `all`.
        #[arg(value_enum)]
        app: App,
    },
    /// Regenerate the theme data the documentation site renders.
    DocsData,
    /// Regenerate the site's showcase: the screens the TUI paints, the desktop
    /// shell's tables, and the WebAssembly build of the palette solver.
    ///
    /// The frames come from the client itself (`acpilot-showcase` drives `App` and
    /// paints through `ui::draw`). This is the command to run after touching a
    /// pane, a key or a token. The drift test that runs in `cargo test` fails until
    /// it has.
    Showcase,
    /// Write the published `agents.toml` JSON Schema.
    Schema,
    /// Generate and sign the language-server catalog (ADR 0014).
    ///
    /// The input is the reviewed `lsp/*.toml`. The output is
    /// `marketplace/lsp/index-v1.json` and its detached `.sig`. The signing key is
    /// a 64-hex ed25519 seed, never read from a file in this repository.
    LspIndex {
        /// A 64-hex ed25519 seed. The same value the release job keeps as a secret.
        #[arg(long, env = "ACPILOT_LSP_SIGNING_KEY")]
        signing_key: Option<String>,
        /// The directory of reviewed `<id>.toml` files.
        #[arg(long, default_value = "lsp")]
        input: PathBuf,
        /// The generated JSON. Its `.sig` is written beside it.
        #[arg(long, default_value = "marketplace/lsp/index-v1.json")]
        output: PathBuf,
    },
    /// Sign the marketplace index with the maintainer key (P4.6-4).
    ///
    /// `marketplace/index.json` is reviewed JSON, and every build compiles it in with
    /// exactly one trusted key. Editing it means signing it again, and the signature
    /// covers the file's exact bytes: a listing edited after its signature is refused
    /// by every client. This is that step as one command rather than an ad-hoc ed25519
    /// exercise. The signing key is a 64-hex seed, never read from a file here.
    ExtIndex {
        /// A 64-hex ed25519 seed. The same value the release job keeps as a secret.
        #[arg(long, env = "ACPILOT_MAINTAINER_SIGNING_KEY")]
        signing_key: Option<String>,
        /// The reviewed index to sign.
        #[arg(long, default_value = "marketplace/index.json")]
        input: PathBuf,
        /// The detached signature to write beside it.
        #[arg(long, default_value = "marketplace/index.json.sig")]
        output: PathBuf,
    },
    /// Run the daemon and the web dev server together, watching `web/` for edits.
    ///
    /// The page comes from Vite rather than from the daemon's embedded copy: the
    /// point of this task is editing a `.svelte` file and seeing it. Nothing is
    /// built and nothing has to be committed before it can be looked at.
    Dev,
    /// Build the web UI into `crates/acpilot-web/assets/`, where the daemon embeds it.
    ///
    /// `npm run build` under a name a newcomer can find without reading the
    /// workflow. The output is committed — `cargo build` needs no Node — and CI
    /// fails when it drifts from `web/`, which is why the task ends by saying
    /// whether it did.
    WebBuild,
    /// Package a release: the tarballs, checksums, installers and SBOM cargo-dist
    /// produces from `dist-workspace.toml`.
    ///
    /// The artifacts are the ones a release uploads, built locally. A change to the
    /// config, or to what a binary reports, can be looked at without pushing a tag
    /// and waiting for a runner. Only the host's target is built unless `--target`
    /// says
    /// otherwise, because the other six need a cross toolchain this task does not
    /// pretend to have.
    Dist {
        /// Target triples to build for. The host's own target when none are given.
        #[arg(long, value_name = "TRIPLE")]
        target: Vec<String>,
        /// Which half of the release to build.
        ///
        /// `local` is the archives for the named targets, which is what a runner can
        /// build for itself. `global` is the installers, the formula and the SBOMs,
        /// which are made once for the whole release. The release workflow runs the
        /// two halves on different machines, and running both on each of them would
        /// upload the same installer three times.
        #[arg(long, value_enum, default_value_t = DistArtifacts::All)]
        artifacts: DistArtifacts,
        /// The version this release is published as, when it differs from the one in
        /// `Cargo.toml`.
        ///
        /// dist names a release after the workspace manifest and refuses a `--tag`
        /// that disagrees with it. This repository's version comes from the merged
        /// pull request's labels (`.github/scripts/next_version.py`). The task
        /// writes this version into the generated installers and formulae. They
        /// name the tag the release will actually create.
        #[arg(long, value_name = "X.Y.Z")]
        release_version: Option<String>,
    },
    /// Measure the CPU and memory of the programs a release ships (XT-4).
    ///
    /// Starts a built binary against a temporary profile. It drives one scripted load.
    /// It samples the whole process tree every 100 ms. The figures go to
    /// `site/src/content/docs/developers/measurements/resources.md`, with the window and the machine they came from.
    /// A number without its load and its hardware measures the machine.
    ///
    /// The rows a phase has not reached yet are named at the end of the run, not
    /// skipped silently. A language server needs one installed (P7), the window
    /// needs a display (P10), and the page needs a browser (P11). `acpilotd-helper`
    /// has no build until P9.
    Resources {
        /// Measure the debug build. Release is what an archive carries. This is only
        /// for a fast loop, and the note records which profile it measured.
        #[arg(long)]
        debug: bool,
        /// How many times each row is measured. The median is reported.
        #[arg(long, default_value_t = 3, value_name = "N")]
        repeats: u32,
        /// Compare the medians with the budgets and exit non-zero when one is past
        /// its margin, instead of writing the note. What CI runs: release only, and
        /// never fewer than three runs.
        #[arg(long)]
        gate: bool,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Task::Check { no_web } => run_check(no_web),
        Task::WebCheck => {
            if check_web() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::HistoryCheck { base } => {
            if check_history(&base) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::WebSchema { check } => {
            if write_web_schema(check) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::GuiCheck => {
            if check_gui() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::ForgeCheck => {
            if check_forge() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::Probe => {
            if check_probe() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::Build { app, release } => {
            if build(app, release) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::Run { app, args } => run_app(app, &args),
        Task::Test { app } => {
            if test(app) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Task::DocsData => run_docs_data(),
        Task::Showcase => run_showcase(),
        Task::Schema => run_schema(),
        Task::LspIndex {
            signing_key,
            input,
            output,
        } => run_lsp_index(signing_key.as_deref(), &input, &output),
        Task::ExtIndex {
            signing_key,
            input,
            output,
        } => run_ext_index(signing_key.as_deref(), &input, &output),
        Task::Dev => run_dev(),
        Task::WebBuild => run_web_build(),
        Task::Dist {
            target,
            artifacts,
            release_version,
        } => run_dist(&target, artifacts, release_version.as_deref()),
        Task::Resources {
            debug,
            repeats,
            gate,
        } => {
            if resources::run(debug, repeats, gate) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

/// The programs a developer builds and runs, named the way they are talked
/// about: the TUI, the desktop shell, the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum App {
    /// The terminal UI: the `acpilot` binary's `tui` subcommand.
    Tui,
    /// The desktop shell, which only compiles behind `--features gui`.
    Gui,
    /// The daemon on its own, for a client to attach to or a debugger to hold.
    Daemon,
    /// Both clients and the daemon they talk to. A build target, not something
    /// to run: there is one foreground process per terminal.
    All,
}

impl App {
    fn label(self) -> &'static str {
        match self {
            Self::Tui => "tui",
            Self::Gui => "gui",
            Self::Daemon => "daemon",
            Self::All => "all",
        }
    }
}

/// The cargo invocations that produce `app`.
///
/// Two facts that a plain `cargo build -p acpilot` hides. Each one cost a
/// newcomer an afternoon:
///
/// * the TUI is a library inside the `acpilot` binary, and `acpilot tui` starts
///   `acpilotd` as a *sibling binary* rather than linking it. Building the
///   TUI means building two packages. A client whose daemon is missing only
///   finds that out when the client runs.
/// * the desktop app is behind a `gui` feature that is off by default. That
///   the workspace gate never compiles a renderer or needs a graphics stack.
fn build_commands(app: App) -> Vec<Vec<&'static str>> {
    match app {
        App::Tui => vec![vec!["-p", "acpilot-cli", "-p", "acpilotd"]],
        App::Gui => vec![vec!["-p", "acpilot-gui", "--features", "gui"]],
        App::Daemon => vec![vec!["-p", "acpilotd"]],
        // One invocation per feature set: `--features gui` applies to every
        // selected package, and the CLI does not have that feature.
        App::All => vec![
            vec!["-p", "acpilot-cli", "-p", "acpilotd"],
            vec!["-p", "acpilot-gui", "--features", "gui"],
        ],
    }
}

/// Build every package `app` needs, stopping at the first failure.
fn build(app: App, release: bool) -> bool {
    for arguments in build_commands(app) {
        let mut command = Command::new(env!("CARGO"));
        command.arg("build").args(&arguments);
        if release {
            command.arg("--release");
        }
        if !run_step(&format!("build ({})", app.label()), command) {
            warn_about_graphics(app);
            return false;
        }
    }
    true
}

/// The cargo invocations that test `app`.
///
/// `gui` is the one that is not the workspace gate. The shell's tests need the
/// `gui` feature and gpui's headless `test-support` harness, a pair the plain
/// gate does not compile on purpose. The TUI's own tests live in its crate, not
/// in the `acpilot` binary that links it. The TUI set names that crate too.
fn test_commands(app: App) -> Vec<Vec<&'static str>> {
    match app {
        App::Tui => vec![vec![
            "-p",
            "acpilot-cli",
            "-p",
            "acpilot-tui",
            "-p",
            "acpilotd",
        ]],
        // `--no-fail-fast` for the same reason the workspace run has it. A
        // second failing test is another thing to fix in the same edit, and
        // CI's gui job has always run this way.
        App::Gui => vec![vec![
            "-p",
            "acpilot-gui",
            "--features",
            "gui,gui-tests",
            "--no-fail-fast",
        ]],
        App::Daemon => vec![vec!["-p", "acpilotd"]],
        // The workspace first — the same run the gate does — and then the shell,
        // which the gate left out.
        App::All => vec![
            vec!["--workspace", "--no-fail-fast"],
            vec![
                "-p",
                "acpilot-gui",
                "--features",
                "gui,gui-tests",
                "--no-fail-fast",
            ],
        ],
    }
}

fn test(app: App) -> bool {
    for arguments in test_commands(app) {
        let mut command = Command::new(env!("CARGO"));
        command.args(["nextest", "run"]).args(&arguments);
        if !run_step(&format!("test ({})", app.label()), command) {
            warn_about_graphics(app);
            return false;
        }
    }
    true
}

/// Say where gpui's Linux libraries come from when a build or a test links it.
///
/// The failure is almost never the code: gpui links a dev symlink that is its
/// own package on Debian/Ubuntu. `Unable to find library -lxkbcommon-x11`
/// does not say where to get it. The list is in `crates/acpilot-gui/Cargo.toml`
/// and ADR 0009 §5. Naming it here is the afternoon it saves.
fn warn_about_graphics(app: App) {
    if cfg!(target_os = "linux") && matches!(app, App::Gui | App::All) {
        eprintln!(
            "==> the desktop shell needs gpui's system libraries — on Debian/Ubuntu: \
             libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libwayland-dev \
             libfreetype-dev libfontconfig1-dev pkg-config clang"
        );
    }
}

/// What `cargo run` needs for `app`: the package, its features, and the
/// subcommand that reaches the program when the package ships several.
///
/// [`None`] for [`App::All`], which is a build target.
fn run_package(app: App) -> Option<&'static [&'static str]> {
    match app {
        App::Tui => Some(&["-p", "acpilot-cli"]),
        App::Gui => Some(&["-p", "acpilot-gui", "--features", "gui"]),
        App::Daemon => Some(&["-p", "acpilotd"]),
        App::All => None,
    }
}

fn run_entry(app: App) -> &'static [&'static str] {
    match app {
        App::Tui => &["tui"],
        App::Gui | App::Daemon | App::All => &[],
    }
}

fn run_app(app: App, args: &[String]) -> ExitCode {
    let Some(package) = run_package(app) else {
        eprintln!("xtask run: name one of tui, gui or daemon — `all` is a build target");
        return ExitCode::from(2);
    };

    // Built before `cargo run` rather than left to it: the TUI starts `acpilotd`
    // as the sibling of its own executable. Running the client alone would
    // start a daemon only if one had been built at some point before. Cargo
    // makes the second build of the same target a no-op.
    if !build(app, false) {
        return ExitCode::FAILURE;
    }

    let mut command = Command::new(env!("CARGO"));
    command.arg("run").args(package).arg("--");
    command.args(run_entry(app)).args(args);
    if run_step(&format!("run ({})", app.label()), command) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Write — or with `check`, compare — the OpenAPI document the web client is
/// generated from.
///
/// Sorted by key because the same document must produce the same bytes from two
/// builds. `serde_json`'s map order depends on whether the `preserve_order`
/// feature was unified into the build. That differs between `cargo test -p` and a
/// workspace build. Key order is not a wire property.
fn write_web_schema(check: bool) -> bool {
    let document =
        serde_json::to_value(acpilotd::openapi_document()).expect("an OpenAPI document is JSON");
    let rendered = format!(
        "{}\n",
        serde_json::to_string_pretty(&canonical_document(document)).expect("valid JSON serialises")
    );
    let path = path_in_repo(WEB_OPENAPI);

    if check {
        if fs::read_to_string(&path).unwrap_or_default() != rendered {
            eprintln!(
                "==> drift (web): {} is not the document this build serves; run `cargo xtask web-schema` and commit it",
                path.display()
            );
            return false;
        }
        return true;
    }

    match fs::write(&path, rendered) {
        Ok(()) => {
            println!("==> wrote {WEB_OPENAPI}");
            true
        }
        Err(error) => {
            eprintln!("==> schema (web): cannot write {}: {error}", path.display());
            false
        }
    }
}

/// Sort every object key, recursively, so the committed document is byte-stable.
fn canonical_document(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<(String, serde_json::Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            serde_json::Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, canonical_document(value)))
                    .collect(),
            )
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(canonical_document).collect())
        }
        other => other,
    }
}

/// The address `cargo xtask dev` binds the daemon to.
///
/// `web/vite.config.ts` proxies `/v1` to exactly this address. The fact is
/// written in two languages and a change to either is a dev loop where every
/// request misses. [`tests::the_dev_server_proxies_to_the_address_the_dev_task_binds`]
/// is what keeps the halves together.
const DEV_ADDR: &str = "127.0.0.1:7777";

/// The web UI's source: `web/`, beside the workspace.
fn web_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../web")
}

/// A file of the repository, as the repository knows it: relative to the root.
fn path_in_repo(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative)
}

/// `npm`, under the name Windows gives it: the launcher there is a `.cmd`, and
/// `Command` does not resolve a bare name to one.
fn npm() -> &'static str {
    if cfg!(windows) { "npm.cmd" } else { "npm" }
}

/// What `cargo run` needs to start the daemon the dev server proxies to.
fn dev_daemon_arguments() -> [&'static str; 6] {
    ["run", "-p", "acpilotd", "--", "--addr", DEV_ADDR]
}

/// Install `web/`'s dependencies when they are not there yet.
///
/// `npm ci` rather than `npm install`: the lockfile is the dependency list, and a
/// task that quietly rewrote it would change what CI installs. Only when there is
/// no `node_modules`. A rebuild after a `.svelte` edit should not pay for the
/// install again — so a changed lockfile is the one case this does not cover. That
/// is `npm install` in `web/`, run once by the person who changed it.
fn install_web_dependencies() -> bool {
    let dir = web_dir();
    if dir.join("node_modules").is_dir() {
        return true;
    }

    let mut install = Command::new(npm());
    install.args(["ci"]).current_dir(&dir);
    if run_step("install (web)", install) {
        return true;
    }
    eprintln!(
        "    the web UI needs Node 22 and npm; `web/package.json` is the list of what it \
         installs, and `web/package-lock.json` is the versions"
    );
    false
}

/// The desktop shell's half of the gate: the lint that compiles it, the link, and
/// the tests that need gpui's headless harness.
///
/// This is the whole of CI's `gui` job, which is why it is a task. The workspace
/// gate cannot cover the shell at all, because `gui` is off by default so a plain
/// `cargo test` needs no graphics stack. The job is the only place the shell is
/// checked. Before this, its steps were three raw cargo lines that a
/// developer had to reproduce by hand. A build rather than a `check` between the
/// two. The Linux link is exactly where gpui's missing `xkbcommon-x11` symlink
/// appears, and a `check` neither links nor tests the binary.
fn check_gui() -> bool {
    let mut clippy = Command::new(env!("CARGO"));
    clippy.args(GUI_CLIPPY);
    if !run_step("clippy (gui)", clippy) {
        warn_about_graphics(App::Gui);
        return false;
    }

    if !build(App::Gui, false) {
        return false;
    }

    test(App::Gui)
}

/// The clippy run for the shell.
///
/// Both features, because `gui-tests` decides what the test targets compile and
/// `--all-targets` lints them. Linting `gui` alone would miss the harness code, and
/// linting `gui-tests` alone would not be the shell a release builds.
const GUI_CLIPPY: [&str; 9] = [
    "clippy",
    "-p",
    "acpilot-gui",
    "--features",
    "gui,gui-tests",
    "--all-targets",
    "--",
    "-D",
    "warnings",
];

/// The `forge` features' half of the gate: the lint that compiles them, and the
/// tests beside them.
///
/// This is the whole of CI's `forge` job. The workspace gate never builds these
/// features: both are off by default. The two crates run in separate cargo calls
/// because `base-gpui-kit` and `base-ratatui` are mutually exclusive in one build.
/// The catalog tests outside the features run in the workspace gate already.
fn check_forge() -> bool {
    let mut clippy = Command::new(env!("CARGO"));
    clippy.args(FORGE_CLIPPY);
    if !run_step("clippy (forge)", clippy) {
        return false;
    }

    let mut tui_clippy = Command::new(env!("CARGO"));
    tui_clippy.args(FORGE_TUI_CLIPPY);
    if !run_step("clippy (forge tui)", tui_clippy) {
        return false;
    }

    let mut tests = Command::new(env!("CARGO"));
    tests.args(["test", "-p", "acpilot-widgets", "--features", "forge"]);
    if !run_step("test (forge)", tests) {
        return false;
    }

    let mut tui_tests = Command::new(env!("CARGO"));
    tui_tests.args(["test", "-p", "acpilot-tui", "--features", "forge"]);
    if !run_step("test (forge tui)", tui_tests) {
        return false;
    }

    let mut showcase = Command::new(env!("CARGO"));
    showcase.args(["test", "-p", "acpilot-showcase", "--features", "forge"]);
    run_step("test (forge showcase)", showcase)
}

/// The clippy run for the `forge` feature, in the shape of `GUI_CLIPPY`.
const FORGE_CLIPPY: [&str; 9] = [
    "clippy",
    "-p",
    "acpilot-widgets",
    "--features",
    "forge",
    "--all-targets",
    "--",
    "-D",
    "warnings",
];

/// The clippy run for the TUI's `forge` feature on the ratatui base.
const FORGE_TUI_CLIPPY: [&str; 9] = [
    "clippy",
    "-p",
    "acpilot-tui",
    "--features",
    "forge",
    "--all-targets",
    "--",
    "-D",
    "warnings",
];

/// The branch rules from CONTRIBUTING's "Git history" section, checked against one
/// base.
///
/// Three questions about `<base>..HEAD`, each of them a state this repository has
/// been in rather than a hypothetical:
///
/// - does the branch still merge into its base? A pull request that cannot is a
///   review nobody can finish, and the merge button is a day late to learn it.
/// - did a merge keep one parent's tree? `git merge -s ours` records the base as
///   merged and drops its work. The base is then an ancestor, so no later merge can
///   conflict over what went missing. That is how 1,457 lines of `main` vanished
///   from a branch that then merged cleanly.
/// - is a commit's patch already on the base? A squash merge leaves the same change
///   under a second hash, and the next merge carries it twice.
fn check_history(base: &str) -> bool {
    let mut ok = true;

    match run_git(&["merge-tree", "--write-tree", "--name-only", base, "HEAD"]) {
        Some((0, _)) => println!("==> history: this branch merges into {base}"),
        Some((_, conflicted)) => {
            eprintln!("==> history: this branch does not merge into {base}:");
            for line in conflicted.lines().take(20) {
                eprintln!("    {line}");
            }
            eprintln!(
                "    merge {base} into this branch and resolve it now; never rebase a branch \
                 you have pushed"
            );
            ok = false;
        }
        None => {
            eprintln!("==> history: git cannot be asked; is this a checkout of the repository?");
            return false;
        }
    }

    let Some((0, merges)) = run_git(&["rev-list", "--merges", &format!("{base}..HEAD")]) else {
        eprintln!("==> history: cannot list the merges in {base}..HEAD");
        return false;
    };
    for merge in merges
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Some((0, parents)) = run_git(&["rev-list", "--parents", "-n", "1", merge]) else {
            eprintln!("==> history: cannot read the parents of {merge}");
            return false;
        };
        let mut fields = parents.split_whitespace();
        let (Some(_), Some(first), Some(second)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if let Some(dropped) =
            discarded_side(merge, first, second, trees_match, is_ancestor, merge_base)
        {
            eprintln!(
                "==> history: merge {merge} kept one parent's tree whole, so the {dropped} \
                 side's changes are gone"
            );
            eprintln!(
                "    that records {base} as merged while its changes are gone, and no later merge \
                 can conflict over them"
            );
            eprintln!("    merge {base} again and resolve the conflicts as they are");
            ok = false;
        }
    }

    match run_git(&["cherry", base, "HEAD"]) {
        Some((0, out)) => {
            let already: Vec<&str> = out.lines().filter(|line| line.starts_with('-')).collect();
            if !already.is_empty() {
                eprintln!(
                    "==> history: {} commit(s) here are already in {base} under another hash:",
                    already.len()
                );
                for line in already.iter().take(10) {
                    eprintln!("    {line}");
                }
                eprintln!(
                    "    a squash leaves the same patch twice; start the branch from {base} \
                     instead of merging the duplicate"
                );
                ok = false;
            }
        }
        Some((_, complaint)) => {
            eprintln!("==> history: git cherry failed: {complaint}");
            return false;
        }
        None => return false,
    }

    if ok {
        println!("==> history: {base} is merged, both parents kept, and nothing is duplicated");
    }
    ok
}

/// Which parent's changes a merge dropped, when it kept the other parent's tree.
///
/// `git merge -s ours` produces this shape, and so does a hand resolution that threw
/// one side away. History cannot tell the difference afterwards: both parents are
/// ancestors and every later merge is clean. `same` answers whether two commits hold
/// the same content.
///
/// Two shapes that look identical and lose nothing. The first is the ordinary merge
/// of a branch back into the base it started from: the base had no commits of its
/// own. The merge's tree *is* the branch's, and nothing on the other side could be
/// dropped. `ancestor` answers whether one commit is already reachable from the
/// other, which is what separates "there was nothing to merge" from "the work was
/// thrown away".
///
/// The second is a merge into a branch whose only commits since the fork change no
/// files. The phase-start commit, say, which carries the phase's name and nothing
/// else. Its tree matches the merge's because it had nothing to contribute, so failing
/// here would refuse the first merge of every phase. `base` names the fork, and the
/// dropped side is compared with it.
fn discarded_side(
    merge: &str,
    first: &str,
    second: &str,
    same: impl Fn(&str, &str) -> Option<bool>,
    ancestor: impl Fn(&str, &str) -> Option<bool>,
    base: impl Fn(&str, &str) -> Option<String>,
) -> Option<&'static str> {
    if same(first, second) == Some(true) {
        // Both parents already agreed, so the merge had nothing to drop.
        return None;
    }
    let dropped = if same(merge, first) == Some(true) {
        "second"
    } else if same(merge, second) == Some(true) {
        "first"
    } else {
        return None;
    };
    let (dropped_commit, kept_commit) = if dropped == "second" {
        (second, first)
    } else {
        (first, second)
    };
    if ancestor(dropped_commit, kept_commit) == Some(true) {
        // The side whose tree the merge took already contained the other side, so
        // there was no work in it to lose. Failing here would refuse every merge of
        // a branch into the base it was cut from.
        return None;
    }
    if let Some(fork) = base(first, second)
        && same(&fork, dropped_commit) == Some(true)
    {
        // The side that disappeared did not change a file since the two branches
        // parted. There was no work in it to drop, and an empty commit is not a lost
        // change.
        return None;
    }
    Some(dropped)
}

/// Whether `old` is already reachable from `new`. `git merge-base --is-ancestor`
/// answers 0 for yes and 1 for no. Anything else is "cannot tell". That is treated
/// as not an ancestor, so an unreadable history still fails loudly.
fn is_ancestor(old: &str, new: &str) -> Option<bool> {
    match run_git(&["merge-base", "--is-ancestor", old, new])?.0 {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// The commit two branches parted from, when git can name it.
fn merge_base(first: &str, second: &str) -> Option<String> {
    match run_git(&["merge-base", first, second])? {
        (0, out) if !out.trim().is_empty() => Some(out.trim().to_owned()),
        _ => None,
    }
}

/// Whether two commits have identical trees. `git diff --quiet` answers 0 or 1.
fn trees_match(first: &str, second: &str) -> Option<bool> {
    match run_git(&["diff", "--quiet", first, second])?.0 {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// Run git in the repository, returning its exit code with whatever it printed.
///
/// The code is kept rather than folded into a `bool` because these commands use it as
/// an answer: `diff --quiet` says "different" with 1. `merge-tree` says "conflicts"
/// with 1. Stdout is preferred and stderr is the fallback, because `merge-tree` names
/// the conflicted paths on one and `cherry` explains itself on the other.
fn run_git(args: &[&str]) -> Option<(i32, String)> {
    let output = Command::new("git").args(args).output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let text = if stdout.trim().is_empty() {
        String::from_utf8_lossy(&output.stderr).into_owned()
    } else {
        stdout
    };
    Some((output.status.code().unwrap_or(-1), text))
}

/// The web UI's half of the gate: types, both test runs, and the built page.
///
/// Commands that CI's `web` job does not repeat: the job runs this task. There
/// is one list of what the web UI is checked with rather than two that agree until
/// somebody edits one. The page is built last and then compared with the
/// committed copy: the daemon embeds that file. A `web/` change that was never
/// built is a daemon serving yesterday's page.
fn check_web() -> bool {
    if !install_web_dependencies() {
        return false;
    }
    if !write_web_schema(true) {
        return false;
    }

    // Read before the scripts and again after: `schema` regenerates the types. A
    // change is a committed file that is behind the document it was generated from.
    let types = web_dir().join(WEB_TYPES);
    let types_before = fs::read(&types).unwrap_or_default();
    for (label, args) in WEB_UNIT_STEPS {
        let mut command = Command::new(npm());
        command.args(args).current_dir(web_dir());
        if !run_step(label, command) {
            return false;
        }
    }
    if fs::read(&types).unwrap_or_default() != types_before {
        eprintln!(
            "==> drift (web): {WEB_TYPES} is not what `npm run schema` writes; commit the regenerated file"
        );
        return false;
    }

    // `npm run test:live` spawns the daemon this checkout built. One has to
    // exist. CI keeps the build in a step of its own for the same reason, and
    // neither the test nor this task runs `cargo` from JavaScript.
    let mut daemon = Command::new(env!("CARGO"));
    daemon.args(WEB_LIVE_DAEMON_BUILD);
    if !run_step("build (daemon, for the live web test)", daemon) {
        return false;
    }

    let (label, args) = WEB_LIVE_STEP;
    let mut live = Command::new(npm());
    live.args(args).current_dir(web_dir());
    if !run_step(label, live) {
        return false;
    }

    // The page before the binaries: `acpilot` embeds the built page, so an e2e
    // run against a binary built first would drive the previous page from `web/`
    //. The exact drift this task exists to catch, hidden inside the test that is
    // supposed to catch it.
    let mut build = Command::new(npm());
    build.args(WEB_PAGE_BUILD).current_dir(web_dir());
    if !run_step("build (web, for the embedded page)", build) {
        return false;
    }

    // The e2e test drives a real browser against `acpilot serve`. Both binaries
    // it starts have to exist: the CLI that hosts the daemon and the fixture agent
    // the profile names. Built here for the same reason as the daemon above. A
    // test that runs `cargo` turns a failure into a build error.
    let mut binaries = Command::new(env!("CARGO"));
    binaries.args(WEB_E2E_BINARIES);
    if !run_step("build (binaries, for the web e2e test)", binaries) {
        return false;
    }

    let (label, args) = WEB_E2E_STEP;
    let mut e2e = Command::new(npm());
    e2e.args(args).current_dir(web_dir());
    if !run_step(label, e2e) {
        return false;
    }

    check_embedded_page()
}

/// The npm scripts the gate runs before the live one, in order.
///
/// Named here rather than written out at each call so a test can hold them against
/// `web/package.json`. A renamed script would otherwise fail as `Missing script`,
/// which reads like a broken checkout.
const WEB_UNIT_STEPS: [(&str, &[&str]); 3] = [
    // First, because the type check is what reads the generated file.
    ("schema (web)", &["run", "schema"]),
    ("types (web)", &["run", "check"]),
    ("test (web)", &["test"]),
];

/// The generated TypeScript, relative to `web/`.
const WEB_TYPES: &str = "src/api/schema.d.ts";

/// The committed document, relative to the repository root.
const WEB_OPENAPI: &str = "web/src/api/openapi.json";

/// The live test, after the daemon build it needs. Separate from the pair above
/// because of that build step, not because of the command.
const WEB_LIVE_STEP: (&str, &[&str]) = ("test (web, live)", &["run", "test:live"]);

/// What the live web test needs beside it: the daemon, from this checkout.
const WEB_LIVE_DAEMON_BUILD: [&str; 3] = ["build", "-p", "acpilotd"];

/// The e2e test, after the two processes it spawns have been built.
const WEB_E2E_STEP: (&str, &[&str]) = ("test (web, e2e)", &["run", "test:e2e"]);

/// The binary `acpilot serve` lives in, and the crate whose default build includes
/// `acpilot-mock-agent`.
const WEB_E2E_BINARIES: [&str; 5] = ["build", "-p", "acpilot-cli", "-p", "acpilot-agent"];

/// The build that writes the page the daemon embeds.
const WEB_PAGE_BUILD: [&str; 2] = ["run", "build"];

/// Fail when the committed page is not what `web/` builds.
///
/// The page is committed so `cargo build` needs no Node, and CI fails when a
/// rebuild changes it. Answering the same question here is the whole point of
/// putting the web's checks in the gate. A `.svelte` edit is caught before a push,
/// and the rebuilt file is already in the working tree to commit.
fn check_embedded_page() -> bool {
    let page = embedded_page_path();
    if !page.is_file() {
        eprintln!(
            "==> drift (web): {} does not exist after a successful build",
            page.display()
        );
        return false;
    }

    match embedded_page_drift() {
        Some(false) => {
            eprintln!(
                "==> drift (web): the committed page no longer matches `web/`; the build \
                 rewrote it, so commit crates/acpilot-web/assets/index.html"
            );
            false
        }
        Some(true) => {
            println!("    the committed page matches what `web/` builds");
            true
        }
        // A directory without git cannot answer the question, and failing a check
        // for that would be failing it for where the clone lives.
        None => {
            println!("    not a git checkout: the committed page cannot be compared");
            true
        }
    }
}

/// Rebuild the page the daemon embeds.
fn run_web_build() -> ExitCode {
    if !install_web_dependencies() {
        return ExitCode::FAILURE;
    }

    let mut build = Command::new(npm());
    build.args(["run", "build"]).current_dir(web_dir());
    if !run_step("build (web)", build) {
        return ExitCode::FAILURE;
    }

    report_embedded_page();
    ExitCode::SUCCESS
}

/// Say what the build wrote and whether git still has to be told.
///
/// The built page is committed so `cargo build` needs no Node, and CI fails when it
/// no longer matches `web/`. This is the moment that difference exists. It is the
/// moment to name it rather than to read it out of a red job later.
fn report_embedded_page() {
    let page = embedded_page_path();
    // Canonicalised for the message only: `xtask/../crates/...` is a path nobody
    // types, and the same file is written by `npm run build` in `web/`.
    let shown = fs::canonicalize(&page).unwrap_or_else(|_| page.clone());
    match fs::metadata(&page) {
        Ok(metadata) => println!("wrote {} ({} bytes)", shown.display(), metadata.len()),
        Err(error) => {
            eprintln!(
                "{}: {error} — the build reported success without writing the page",
                shown.display()
            );
            return;
        }
    }

    match embedded_page_drift() {
        Some(true) => println!("    the committed page is unchanged"),
        Some(false) => {
            println!("    the committed page changed — commit it: CI fails on drift");
        }
        // Not a checkout, or no git: the reminder still holds, it just cannot be
        // answered here.
        None => println!(
            "    commit {} when it changes: CI rebuilds it and fails on drift",
            EMBEDDED_PAGE
        ),
    }
}

/// The built page, in the crate that `include_str!`s it.
fn embedded_page_path() -> PathBuf {
    path_in_repo(EMBEDDED_PAGE)
}

/// The page, as the repository knows it: `web/`'s source path, relative to the root.
const EMBEDDED_PAGE: &str = "crates/acpilot-web/assets/index.html";

/// Whether the committed page still matches a fresh build. `None` when there is no
/// git to ask.
///
/// `git status` rather than a byte comparison against a saved copy: whether the file
/// differs from the index is the question the next commit answers.
fn embedded_page_drift() -> Option<bool> {
    let output = Command::new("git")
        .args(["status", "--porcelain", "--", EMBEDDED_PAGE])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().is_empty())
}

/// Which half of a release [`run_dist`] builds.
///
/// The split is cargo-dist's own: archives (and the MSI/NSIS installers it makes per
/// target) are `local`, made by a machine that can build for that target. The shell
/// and PowerShell scripts, the Homebrew formula and the per-program SBOMs are
/// `global`, made once. `all` is a developer's run, which wants everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum DistArtifacts {
    Local,
    Global,
    All,
}

impl DistArtifacts {
    fn builds_local(self) -> bool {
        matches!(self, Self::Local | Self::All)
    }

    fn builds_global(self) -> bool {
        matches!(self, Self::Global | Self::All)
    }
}

/// Build the artifacts a release uploads, with cargo-dist.
///
/// Two prerequisites are checked rather than assumed, because both fail in a way
/// whose error does not say what to do: `dist` itself. The tool the configured
/// SBOM needs. Naming the install command here is the whole difference between a
/// five-minute fix and a walk through cargo-dist's changelog.
///
/// The version is pinned in `dist-workspace.toml` and CI installs that one. A local
/// `dist` of another version is refused rather than used: generated archives,
/// installer scripts and manifests are the output of a specific dist. "the
/// release built on the runner" and "the release built here" have to be the same
/// thing for `xtask dist` to mean anything.
fn run_dist(
    targets: &[String],
    artifacts: DistArtifacts,
    release_version: Option<&str>,
) -> ExitCode {
    let release = match release_version {
        Some(text) => match parse_release_version(text) {
            Ok(version) => Some(version.to_owned()),
            Err(why) => {
                eprintln!("==> dist: {why}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let Some(pinned) = configured_dist_version() else {
        eprintln!(
            "==> dist: dist-workspace.toml has no `cargo-dist-version`; the version is \
             what makes CI and a local build agree"
        );
        return ExitCode::FAILURE;
    };

    match installed_dist_version() {
        Some(found) if found == pinned => {}
        Some(found) => {
            eprintln!(
                "==> dist: cargo-dist {found} is installed and dist-workspace.toml pins \
                 {pinned}; install the pinned one:\n    {}",
                dist_install_hint(&pinned)
            );
            return ExitCode::FAILURE;
        }
        None => {
            eprintln!(
                "==> dist: cargo-dist is not on PATH; it is what builds these artifacts:\n    {}",
                dist_install_hint(&pinned)
            );
            return ExitCode::FAILURE;
        }
    }

    // `cargo-cyclonedx = true` in the config, so every build runs the tool: dist's
    // own error for a missing one is the tool's, not the task's.
    if !cyclonedx_installed() {
        eprintln!(
            "==> dist: cargo-cyclonedx is not on PATH, and dist-workspace.toml asks for an \
             SBOM per release:\n    cargo install cargo-cyclonedx --locked"
        );
        return ExitCode::FAILURE;
    }

    // Two runs, because they make different things and the second one is seconds of
    // work. The archives belong to a target and are built by the machine that names
    // it. The installer scripts, the formula and the checksum file are made once per
    // program. `host` mode alone builds only the installers for *this*
    // machine's OS, which would leave the PowerShell script out of a run on Linux.
    if artifacts.builds_local() {
        // A local run with no `--target` builds the host. Naming it changes nothing
        // dist does, and it is what the manifest filter needs: the file this run
        // writes may hold this target's archives only.
        let built: Vec<String> = if targets.is_empty() {
            match host_target() {
                Some(target) => vec![target],
                None => {
                    eprintln!(
                        "==> dist: cannot ask rustc for the host target, so the archive \
                         manifest cannot name the only target it should hold"
                    );
                    return ExitCode::FAILURE;
                }
            }
        } else {
            targets.to_vec()
        };
        let mut local = Command::new("dist");
        // `--artifacts=local` is not implied by `--target`: without it dist also
        // writes the global installers and the formula. A release that built
        // those on three runners would upload three files with one name.
        // `--output-format=json` is the build's manifest. It is the only place a
        // later build on another machine can read these archives' checksums from.
        // see `local_manifest_path`.
        local.args(["build", "--artifacts=local", "--output-format=json"]);
        for target in &built {
            local.args(["--target", target]);
        }
        if !run_local_build(
            "build (dist, archives)",
            local,
            &local_manifest_path(&built),
            &built,
        ) {
            return ExitCode::FAILURE;
        }
    }

    if artifacts.builds_global() {
        let mut global = Command::new("dist");
        global.args(["build", "--artifacts=global"]);
        if !run_step("build (dist, installers)", global) {
            return ExitCode::FAILURE;
        }

        if !build_sboms() {
            return ExitCode::FAILURE;
        }

        // After dist, because dist will not write another version: `--tag` is checked
        // against the manifest rather than overriding it. Only text changes here — the
        // archives, their checksums and the signature over them are what must not.
        if let Some(version) = &release
            && !retag_for_release(version)
        {
            return ExitCode::FAILURE;
        }

        if !mark_homebrew_formulas() {
            return ExitCode::FAILURE;
        }

        if !mark_installers() {
            return ExitCode::FAILURE;
        }
    }

    report_dist_artifacts();
    ExitCode::SUCCESS
}

/// The manifest dist writes for the archives this machine built.
///
/// An installer does not hash the archives it names. It renders the checksums from the
/// `*-dist-manifest.json` files dist finds in `target/distrib` when the build starts
/// (`manifest::load_and_merge_manifests`), and a global build on a fresh checkout has
/// none. `release.yml` therefore uploads this file beside each target's archives and
/// `installers` downloads both into `target/distrib` before the global build. Without
/// it every shell installer warns that it has no checksums. That is what v0.2.7
/// shipped, and what the digest guard below refuses.
///
/// The name is the target list, as cargo-dist's own CI names the file. Only the
/// `-dist-manifest.json` suffix is load-bearing: it is what dist looks for. One file
/// per target list is also the unit `keep_target_artifacts` narrows. A rebuild of
/// that target replaces it rather than adding a second copy of the same digest.
fn local_manifest_path(targets: &[String]) -> PathBuf {
    dist_dir().join(format!("{}-dist-manifest.json", targets.join("-")))
}

/// Run a local dist build and keep the manifest it writes to stdout.
///
/// `--output-format=json` puts the manifest on stdout. Dist's progress goes to stderr,
/// so the file is the document and nothing else. It is written to a `.part` path and
/// renamed on success: dist reads every `*dist-manifest.json` beside it as input. A
/// file created empty before the build would be a parse error rather than a build.
fn run_local_build(name: &str, mut command: Command, manifest: &Path, targets: &[String]) -> bool {
    println!("==> {name}");
    let dir = manifest.parent().unwrap_or_else(|| Path::new("."));
    if let Err(error) = fs::create_dir_all(dir) {
        eprintln!("{}: {error}", dir.display());
        return false;
    }
    let partial = manifest.with_extension("json.part");
    let file = match fs::File::create(&partial) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("{}: {error}", partial.display());
            return false;
        }
    };
    let status = command.stdout(Stdio::from(file)).status();
    let built = match status {
        Ok(status) if status.success() => true,
        Ok(status) => {
            eprintln!("==> {name} failed ({status})");
            false
        }
        Err(error) => {
            eprintln!("==> {name}: {error}");
            false
        }
    };
    if !built {
        let _ = fs::remove_file(&partial);
        return false;
    }
    // Before the rename, so the file dist reads next time is already the narrow one.
    if let Err(error) = keep_built_targets(&partial, targets) {
        eprintln!("==> dist: {error}");
        let _ = fs::remove_file(&partial);
        return false;
    }
    if let Err(error) = fs::rename(&partial, manifest) {
        eprintln!("{}: {error}", manifest.display());
        return false;
    }
    true
}

/// The triple this machine builds for, as rustc names it.
///
/// dist resolves the host the same way. A local run with no `--target` builds that
/// target, and the manifest filter has to name it to keep only its archives.
fn host_target() -> Option<String> {
    let output = Command::new("rustc").args(["-vV"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            line.strip_prefix("host: ")
                .map(|host| host.trim().to_owned())
        })
}

/// Reduce the manifest dist wrote to the artifacts these targets produce.
///
/// A local build merges every `*dist-manifest.json` already beside it into the one it
/// writes. A manifest named for one target could therefore carry another target's
/// digest. The global build reads all of them: whichever file it reads last wins
/// for a shared artifact. A rebuilt archive could then be checked against the digest
/// from before the rebuild, and the installer would reject the archive beside it.
///
/// One file per target, holding only that target, gives each archive one
/// authoritative digest. Rebuilding the target replaces its file. The stale digest
/// of anything else it used to carry goes with it.
fn keep_target_artifacts(manifest: &mut serde_json::Value, targets: &[String]) -> usize {
    let Some(artifacts) = manifest
        .get_mut("artifacts")
        .and_then(|value| value.as_object_mut())
    else {
        return 0;
    };
    artifacts.retain(|_, artifact| {
        artifact
            .get("target_triples")
            .and_then(|triples| triples.as_array())
            .is_some_and(|triples| {
                triples.iter().any(|triple| {
                    triple
                        .as_str()
                        .is_some_and(|triple| targets.iter().any(|target| target == triple))
                })
            })
    });
    artifacts.len()
}

/// Read a manifest, keep the built targets' artifacts, and write it back.
fn keep_built_targets(path: &Path, targets: &[String]) -> Result<usize, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut manifest: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    let kept = keep_target_artifacts(&mut manifest, targets);
    let text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(kept)
}

/// The line a formula needs so a Homebrew copy reports itself as `brew`.
///
/// dist generates the formula from the same archive the tarball users download, and
/// that archive's `install.json` says `tarball`. That is true of the bytes and false
/// of the installation. The formula is the package that put them in the Cellar. It
/// writes its own marker in the same directory as the binary, through `version`,
/// which the formula already declares. Without it `acpilot update` would treat a
/// `brew` copy as the user's own and write inside a keg that `brew upgrade` will
/// discard.
///
/// The marker is JSON in a Ruby string: `\"` is how a double quote is written inside
/// one, and `#{version}` is the formula's own version. The two cannot drift.
const BREW_MARKER: &str = "(bin/\"install.json\").write(\"{\\\"method\\\":\\\"brew\\\",\\\"version\\\":\\\"#{version}\\\"}\")";

/// The fragment that says a formula has already been marked.
const BREW_MARKED: &str = "\\\"method\\\":\\\"brew\\\"";

/// Write the marker into the formula that installs `acpilot`, in each `def install`
/// block.
///
/// The aliases dist writes (`bin.install_symlink`) are skipped. A symlink is not the
/// copy that answers `current_exe`. A formula whose only install line was an alias
/// would otherwise get a marker in a keg that holds no binary of ours.
///
/// Only the client's formula writes it: `bin/install.json` is one path in the prefix,
/// so two formulae that both write it cannot be installed together. Homebrew refuses
/// to link one path out of two kegs. The daemon's formula has no question to
/// answer that the client's marker does not. A run that finds no formula installing
/// `acpilot` is a failure rather than a pass, because then nothing can say `brew`.
///
/// One per platform block rather than once per file: the formula has a separate
/// `install` for each `on_macos`/`on_linux` branch. Whichever branch runs is the
/// one whose binary answers `current_exe`.
fn mark_homebrew_formulas() -> bool {
    let dir = dist_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("{}: {error}", dir.display());
            return false;
        }
    };
    let mut formulas: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rb"))
        .collect();
    formulas.sort();
    if formulas.is_empty() {
        eprintln!(
            "==> homebrew: dist wrote no formula and the config asks for one, so no \
             installation can say `brew`"
        );
        return false;
    }
    let mut marked_client = false;
    for path in formulas {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let formula = match fs::read_to_string(&path) {
            Ok(formula) => formula,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                return false;
            }
        };
        if !installs_program(&formula, CLIENT_PROGRAM) {
            continue;
        }
        marked_client = true;
        let marked = match with_brew_marker(&formula) {
            Ok(marked) => marked,
            Err(why) => {
                eprintln!("==> homebrew: {name}: {why}");
                return false;
            }
        };
        if marked == formula {
            continue;
        }
        if let Err(error) = fs::write(&path, &marked) {
            eprintln!("{}: {error}", path.display());
            return false;
        }
        println!("    {name} says `brew` beside its binary");
    }
    if !marked_client {
        eprintln!(
            "==> homebrew: no formula installs `{CLIENT_PROGRAM}`, so no installation can \
             say `brew`"
        );
        return false;
    }
    true
}

/// Insert the marker after every `bin.install` line of one formula, and only those.
///
/// Indentation is copied from the line it follows. The generated formula indents by
/// platform nesting, and a marker at the wrong depth is a syntax error in Ruby rather
/// than a cosmetic difference. A formula that already says `brew` is left
/// exactly as it is. Running the task twice is not two markers.
fn with_brew_marker(formula: &str) -> Result<String, String> {
    if formula.contains(BREW_MARKED) {
        return Ok(formula.to_owned());
    }
    let mut marked = String::with_capacity(formula.len() + BREW_MARKER.len() * 4 + 64);
    let mut inserted = 0;
    for line in formula.lines() {
        marked.push_str(line);
        marked.push('\n');
        let trimmed = line.trim_start();
        if installs_a_file(trimmed) {
            marked.push_str(&line[..line.len() - trimmed.len()]);
            marked.push_str(BREW_MARKER);
            marked.push('\n');
            inserted += 1;
        }
    }
    if inserted == 0 {
        return Err(
            "the formula has no `bin.install` line, so there is nowhere to write the marker"
                .to_owned(),
        );
    }
    Ok(marked)
}

/// Whether a formula line installs a file, rather than a symlink to one.
///
/// `bin.install_symlink` shares the prefix, and dist writes it for every alias a
/// package declares. The two are one character apart in a file nobody reads
/// closely.
fn installs_a_file(line: &str) -> bool {
    line.strip_prefix("bin.install")
        .is_some_and(|rest| !rest.starts_with('_'))
}

/// The program whose formula writes the marker: `acpilot` is the copy that answers
/// `acpilot update`.
const CLIENT_PROGRAM: &str = "acpilot";

/// Whether a formula's `install` puts the named program in the prefix.
///
/// The name is quoted, so `bin.install "acpilot"` matches while `"acpilotd"`,
/// `"acpilot-gui"` and `bin.install_symlink` do not. dist writes one `bin.install`
/// per file. A line that names more than one matches on its first name.
fn installs_program(formula: &str, program: &str) -> bool {
    let start = format!("bin.install \"{program}\"");
    formula.lines().map(str::trim).any(|line| {
        line.strip_prefix(start.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(','))
    })
}

/// `X.Y.Z`, the form a release version takes, with or without the tag's `v`.
fn parse_release_version(text: &str) -> Result<&str, String> {
    let trimmed = text.trim();
    let version = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let parts: Vec<&str> = version.split('.').collect();
    let numeric = parts
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if parts.len() != 3 || !numeric {
        return Err(format!(
            "`{text}` is not a release version; it is X.Y.Z, and the tag adds the `v`"
        ));
    }
    Ok(version)
}

/// The same text with dist's version replaced, or [`None`] when it names none.
///
/// Split from the file walk so the substitution has a test without a dist run. Those
/// files write the version three ways. `Releases/download/v0.1.0`, `version "0.1.0"`
/// and `"version":"0.1.0"` — which is why the bare number is what changes, bounded so
/// that a longer version is left alone.
fn retagged(text: &str, manifest: &str, version: &str) -> Option<String> {
    let rewritten = replace_version(text, manifest, version);
    (rewritten != text).then_some(rewritten)
}

/// Replace a bare version wherever it is a whole number of its own.
///
/// `0.1.0` becomes `0.2.7` inside a URL, a `version` line and a JSON field alike.
/// `10.1.0` and `0.1.0-rc1` are left as they are. A substring replacement would
/// rewrite a different version, which is a bug that waits for the one release with a
/// `10` in it.
fn replace_version(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find(from) {
        let (before, matched) = rest.split_at(index);
        out.push_str(before);
        let after = &matched[from.len()..];
        let starts_here = before
            .chars()
            .next_back()
            .is_none_or(|character| !character.is_ascii_digit() && character != '.');
        let ends_here = after.chars().next().is_none_or(|character| {
            !character.is_ascii_digit() && character != '.' && character != '-'
        });
        if starts_here && ends_here {
            out.push_str(to);
            rest = after;
        } else {
            // Not this version: keep it and look again one character later.
            out.push_str(&matched[..1]);
            rest = &matched[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The line a shell installer prints when every program is in place.
const INSTALLER_INSTALLED: &str = "\n    say \"everything's installed!\"";

/// The marker a shell installer writes, so its own copy may replace itself.
///
/// The archive holds `install.json`. The installer unpacks that archive into a
/// temporary tree and deletes the tree. One program in `bin` then remains, and that
/// copy cannot say how it arrived, so `acpilot update` refuses it.
///
/// ADR 0010 gives the installer's answer as a marker under the user data directory.
/// `acpilot_host::install` reads that path last. A copy that the script installed may
/// then update itself, and a binary that somebody copied by hand still may not.
///
/// `$INFERRED_HOME` comes from dist and is `$HOME`, unless the script runs under
/// `sudo`. `$XDG_DATA_HOME` wins when it exists, because `acpilot_host::install`
/// follows the same rule.
const INSTALLER_MARKER: &str =
    "\n    # acpilot: say how this copy arrived (ADR 0010). The archive's
    # install.json is unpacked into a temporary tree and deleted with it.
    _acpilot_state=\"${XDG_DATA_HOME:-$INFERRED_HOME/.local/share}/acpilot\"
    ensure mkdir -p \"$_acpilot_state\"
    printf '{\"method\":\"tarball\"}\\n' > \"$_acpilot_state/install.json\"";

/// Mark every installer the release ships, and refuse one that verifies no archive.
///
/// dist writes a checksum into a shell installer for every archive whose checksum it
/// can find in `target/distrib`'s `*-dist-manifest.json` files. The `installers` job
/// starts on an empty checkout. A run that downloads only the archives, and not the
/// manifests the archives jobs upload beside them, is that case. It ships a script
/// that trusts the transport and nothing else. v0.2.7 printed a warning that it had no checksums,
/// and no step
/// noticed. The guard compares against the archives this job was given, not against the
/// target list. A target dist plans but no runner builds is a name the installer
/// already could not download.
///
/// The PowerShell template in dist 0.32 has no checksum branch at all. v0.2.13 shipped
/// three `.ps1` files that unpacked whatever arrived. [`mark_windows_installer`] writes
/// the table and the check they do not have, from the same `.sha256` files.
///
/// The marker is the other half of the promise. A script that leaves no record of
/// itself leaves a copy that cannot say whether it may update.
///
/// All of this is text, as [`retag_for_release`] is. None of it touches an archive, so
/// this runs after dist packaged everything.
fn mark_installers() -> bool {
    let dir = dist_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("{}: {error}", dir.display());
            return false;
        }
    };
    let mut installers: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "sh" || ext == "ps1")
        })
        .collect();
    installers.sort();
    if installers.is_empty() {
        eprintln!(
            "==> dist: no shell or PowerShell installer was written and the config asks \
             for one, so an installed copy cannot say how it arrived"
        );
        return false;
    }
    for path in installers {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                return false;
            }
        };
        let Some(program) = installer_program(&name) else {
            eprintln!(
                "==> dist: {name} is not named `<program>-installer.sh` or \
                 `<program>-installer.ps1`, so which archives it should verify cannot be \
                 counted"
            );
            return false;
        };
        let marked = if name.ends_with(".ps1") {
            mark_windows_installer(&dir, &name, program, &text)
        } else {
            mark_shell_installer(&dir, &name, program, &text)
        };
        let Some(marked) = marked else {
            return false;
        };
        if marked != text
            && let Err(error) = fs::write(&path, marked)
        {
            eprintln!("{}: {error}", path.display());
            return false;
        }
        println!("    {name} verifies every archive and leaves a marker for update");
    }
    true
}

/// Add the marker to a shell installer, and refuse one that hashes no archive.
fn mark_shell_installer(dir: &Path, name: &str, program: &str, text: &str) -> Option<String> {
    let (named, verified) = installer_checksum_counts(text);
    let present = archives_for_program(dir, program);
    if verified == 0 || verified != present {
        eprintln!(
            "==> dist: {name} names {named} archive(s) and verifies {verified}, but this \
             build has {present} archive(s) for {program}, so it hands `tar` a download \
             nothing checked. dist reads those checksums from the `*-dist-manifest.json` \
             files in target/distrib. `release.yml`'s archives jobs upload theirs beside \
             the archives, and `installers` downloads both: without the manifest a \
             global build has the archives and no checksums."
        );
        return None;
    }
    let Some(marked) = marked_installer(text) else {
        eprintln!(
            "==> dist: {name} does not print `everything's installed!`, so there is no \
             place to name the installation it made"
        );
        return None;
    };
    Some(marked)
}

/// Add the digest of every archive, and the marker, to a PowerShell installer.
///
/// dist's PowerShell template downloads an archive and hands it to `Expand-Archive`
/// with nothing in between: a truncated or substituted download becomes a program.
/// The table below holds each archive's digest from its `.sha256` file in
/// `target/distrib`, and the release signs those files. The check that compares them
/// runs before the unpack. That is the same guard the shell installer gets from dist's
/// template.
///
/// A run with no sidecar for an archive it would ship fails here. It does not install
/// an unverified download, for the reason v0.2.7 exists. An installer that verifies
/// nothing looks exactly like one that verifies everything until it matters.
fn mark_windows_installer(dir: &Path, name: &str, program: &str, text: &str) -> Option<String> {
    let digests = archive_digests(dir, program);
    let present = archives_for_program(dir, program);
    if digests.is_empty() || digests.len() != present {
        eprintln!(
            "==> dist: {name} can verify {} of this build's {present} archive(s) for \
             {program}, so it would hand `Expand-Archive` a download nothing checked. \
             The digest is read from `<archive>.sha256` beside the archive in \
             target/distrib; `release.yml`'s archives jobs upload those sidecars.",
            digests.len()
        );
        return None;
    }
    let marked = windows_marked(text, &digests)?;
    Some(marked)
}

/// The program an installer installs, from dist's name for the script.
///
/// dist writes `<package>-installer.sh` or `<package>-installer.ps1`, and the archives
/// the script names are `<package>-<triple>.tar.gz` or `.zip`. Reading the program back
/// from the name is what makes the count below one installer's, not the whole
/// directory's. Every installer names all seven targets, but only the three every
/// program has.
fn installer_program(name: &str) -> Option<&str> {
    name.strip_suffix("-installer.sh")
        .or_else(|| name.strip_suffix("-installer.ps1"))
}

/// The digest each archive of `program` publishes, from its `.sha256` sidecar.
///
/// dist writes `<archive>.sha256` beside the archive in `sha256sum` form. That is the
/// hex digest, two spaces, then the name, so the digest is the first 64 characters. A
/// sidecar that is not a digest is left out rather than embedded. That omission makes
/// the count in [`mark_windows_installer`] fail instead of shipping a bad table.
fn archive_digests(dir: &Path, program: &str) -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut digests: Vec<(String, String)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_archive_of(program, &name) {
                return None;
            }
            let sidecar = fs::read_to_string(dir.join(format!("{name}.sha256"))).ok()?;
            let digest = sidecar.trim().get(..64)?.to_ascii_lowercase();
            digest
                .chars()
                .all(|character| character.is_ascii_hexdigit())
                .then_some((name, digest))
        })
        .collect();
    digests.sort();
    digests
}

/// The fragment that says a PowerShell installer is already marked.
const WINDOWS_MARKED: &str = "$acpilot_archive_checksums";

/// The check PowerShell runs on a download, before `Expand-Archive` sees it.
const WINDOWS_CHECKSUM_CHECK: &str = "
  # acpilot: refuse a download that is not the archive this release published.
  $expected = $acpilot_archive_checksums[$artifact_name]
  if (-not $expected) {
    throw \"no published checksum for $artifact_name, so this installer cannot verify it\"
  }
  $actual = (Get-FileHash -Path $dir_path -Algorithm SHA256).Hash.ToLower()
  if ($actual -ne $expected) {
    throw \"checksum mismatch for ${artifact_name}: expected $expected, got $actual\"
  }
";

/// The marker a PowerShell installer writes, so its own copy may replace itself.
///
/// The archive's `install.json` is unpacked into a temporary tree and deleted with it,
/// and Windows has no `$XDG_DATA_HOME`. `%LOCALAPPDATA%\acpilot` is where
/// `acpilot_host::install` looks on this platform, so the two agree on the one path.
const WINDOWS_INSTALLER_MARKER: &str = "
  # acpilot: say how this copy arrived (ADR 0010). The archive's install.json is
  # unpacked into a temporary tree and deleted with it.
  $acpilot_state = Join-Path $env:LOCALAPPDATA \"acpilot\"
  New-Item -ItemType Directory -Force -Path $acpilot_state | Out-Null
  Set-Content -Path (Join-Path $acpilot_state \"install.json\") -Value '{\"method\":\"tarball\"}' -Encoding Ascii";

/// The installer with the digest table, the check and the marker added.
///
/// Returns `None` when the text has no `Download` function, no download to check or no
/// place to name the installation. All three are dist template changes, and an
/// installer this cannot mark is one this refuses to ship. A second pass returns the
/// text unchanged, because a marker written twice is a file rewritten on every run.
fn windows_marked(text: &str, digests: &[(String, String)]) -> Option<String> {
    if text.contains(WINDOWS_MARKED) {
        return Some(text.to_owned());
    }
    let download = "\nfunction Download(";
    let at = text.find(download)?;
    let mut marked = String::with_capacity(text.len() + 2048);
    marked.push_str(&text[..at]);
    marked.push_str("\n# acpilot: the digest each archive publishes (P12-1). dist's PowerShell\n");
    marked.push_str("# template unpacks the download without hashing it, so this table is the\n");
    marked.push_str("# only thing between a truncated transfer and a program. The values are\n");
    marked.push_str("# the contents of the `.sha256` files the release signs.\n");
    marked.push_str("$acpilot_archive_checksums = @{\n");
    for (name, digest) in digests {
        marked.push_str(&format!("  \"{name}\" = \"{digest}\"\n"));
    }
    marked.push_str("}\n");
    marked.push_str(&text[at..]);

    let download = "  Invoke-DownloadFile -client $wc -url $url -path $dir_path\n";
    let at = marked.find(download)? + download.len();
    marked.insert_str(at, WINDOWS_CHECKSUM_CHECK);

    let installed = "\n}\n\nfunction Get-TargetTriple(";
    let at = marked.find(installed)?;
    marked.insert_str(at, WINDOWS_INSTALLER_MARKER);
    Some(marked)
}

/// How many of a program's archives this build was given. Each must be verified.
///
/// The source tarball is not a program's archive: it is made by the global build and
/// has its own checksum. Counting it would demand a checksum the installer never
/// names. `.tar.gz` is unix and `.zip` is Windows, the two formats
/// `dist-workspace.toml` declares.
fn archives_for_program(dir: &Path, program: &str) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| is_archive_of(program, &entry.file_name().to_string_lossy()))
        .count()
}

fn is_archive_of(program: &str, name: &str) -> bool {
    name.starts_with(&format!("{program}-"))
        && name != "source.tar.gz"
        && (name.ends_with(".tar.gz") || name.ends_with(".zip"))
}

/// How many archives a shell installer names, and how many it checksums.
///
/// dist writes one `case` branch per archive, with `_zip_ext` and, when it had the
/// archive to hash, `_checksum_style`. A branch without the second line hands `tar` a
/// download with no check.
fn installer_checksum_counts(text: &str) -> (usize, usize) {
    let named = text
        .lines()
        .filter(|line| line.trim_start().starts_with("_zip_ext="))
        .count();
    let verified = text
        .lines()
        .filter(|line| line.trim_start().starts_with("_checksum_style="))
        .count();
    (named, verified)
}

/// The installer with the marker block added, or `None` when there is nowhere to add it.
///
/// A second pass returns the text unchanged. `cargo xtask dist` runs again over the same
/// `target/distrib` often, and a marker appended twice writes the file twice.
fn marked_installer(text: &str) -> Option<String> {
    if text.contains("_acpilot_state") {
        return Some(text.to_owned());
    }
    let at = text.find(INSTALLER_INSTALLED)?;
    let mut marked = String::with_capacity(text.len() + INSTALLER_MARKER.len());
    marked.push_str(&text[..at]);
    marked.push_str(INSTALLER_MARKER);
    marked.push_str(&text[at..]);
    Some(marked)
}

/// Write the release tag into the installers and formulae dist just generated.
///
/// dist names a release after the workspace manifest, and `dist build --tag` is checked
/// against that rather than overriding it. A release whose version comes from a
/// merged pull request's labels would otherwise ship a formula and two installers
/// pointing at a tag nobody creates. The tag is text: no archive, checksum or signature
/// is touched, which is why this can run after dist has packaged everything.
///
/// A file with nothing to rewrite is a failure rather than a skip. It would mean dist
/// stopped writing the tag where this expects it, and the alternative is publishing an
/// installer that downloads a 404.
fn retag_for_release(version: &str) -> bool {
    let manifest = env!("CARGO_PKG_VERSION");
    if manifest == version {
        return true;
    }
    let dir = dist_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("{}: {error}", dir.display());
            return false;
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "sh" || ext == "ps1" || ext == "rb")
        })
        .collect();
    files.sort();
    if files.is_empty() {
        eprintln!("==> dist: no installers or formula were written to retag");
        return false;
    }
    for path in files {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                return false;
            }
        };
        let Some(rewritten) = retagged(&text, manifest, version) else {
            eprintln!("==> dist: {name} names no `v{manifest}`, so it cannot be retagged");
            return false;
        };
        if let Err(error) = fs::write(&path, rewritten) {
            eprintln!("{}: {error}", path.display());
            return false;
        }
        println!("    {name} points at v{version}");
    }
    true
}

/// Generate the SBOMs the config asks for, and put them where dist declares them.
///
/// `cargo-cyclonedx = true` makes dist *attach* a `.cdx.xml` per program to the
/// release and marks the artifact as already generated. Generating it is a step in
/// the CI job cargo-dist writes, not something `dist build` does. This repeats that
/// step locally, so a run here has the same files a run on a runner would.
fn build_sboms() -> bool {
    let mut command = Command::new(env!("CARGO"));
    command.args(["cyclonedx", "-q"]);
    if !run_step("sbom (cargo cyclonedx)", command) {
        return false;
    }

    // cargo-cyclonedx writes beside each crate's manifest, and dist expects every
    // artifact under `target/distrib/`. Moved rather than copied: a `.cdx.xml` left
    // in a crate directory is a file that appears in `git status` and, eventually,
    // in a commit.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    collect_sboms(&root, &mut found);
    if found.is_empty() {
        eprintln!(
            "==> sbom: cargo cyclonedx wrote no .cdx.xml, and the config asks for one \
             per program"
        );
        return false;
    }
    let dir = dist_dir();
    if let Err(error) = fs::create_dir_all(&dir) {
        eprintln!("{}: {error}", dir.display());
        return false;
    }
    // `cargo cyclonedx` writes one per workspace member, and the release attaches
    // the three declared ones. The libraries' SBOMs are neither attached nor useful
    // here. They are deleted rather than left beside a manifest for `git status`
    // to find, or moved into a directory that is supposed to be a release's files.
    let mut kept = 0;
    for source in &found {
        let Some(name) = source.file_name() else {
            continue;
        };
        let name = name.to_string_lossy();
        let shipped = name
            .strip_suffix(".cdx.xml")
            .is_some_and(|package| SHIPPED_PACKAGES.contains(&package));
        let result = if shipped {
            kept += 1;
            fs::rename(source, dir.join(name.as_ref()))
        } else {
            fs::remove_file(source)
        };
        if let Err(error) = result {
            eprintln!("{}: {error}", source.display());
            return false;
        }
    }
    if kept != SHIPPED_PACKAGES.len() {
        eprintln!(
            "==> sbom: {kept} of {} declared SBOMs were written; the names cargo-cyclonedx \
             uses and the package names dist declares have to agree",
            SHIPPED_PACKAGES.len()
        );
        return false;
    }
    // Canonicalised for the message: the directory is reached through `xtask/..`,
    // which is not a path anyone types.
    let shown = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
    println!("    {kept} SBOMs moved into {}", shown.display());
    true
}

/// Every `.cdx.xml` under `dir`, skipping the directories that hold build output.
fn collect_sboms(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name == "target" || name == "node_modules" || name == ".git" {
                continue;
            }
            collect_sboms(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "xml")
            && name.to_string_lossy().ends_with(".cdx.xml")
        {
            out.push(path);
        }
    }
}

/// The packages a release ships: the CLI/TUI, the daemon it spawns, and the desktop
/// shell. Named here as well as in each manifest because two things depend on the
/// list agreeing — the unit test below, and which SBOMs are kept.
const SHIPPED_PACKAGES: [&str; 3] = ["acpilot-cli", "acpilotd", "acpilot-gui"];

/// The cargo-dist version `dist-workspace.toml` pins, read from the file itself.
///
/// Parsed by line rather than by a TOML parser: `xtask` needs one key from one file
/// it also reads comments out of. A dependency for that would be a dependency in
/// every developer's build.
fn configured_dist_version() -> Option<String> {
    let text = fs::read_to_string(dist_config_path()).ok()?;
    let value = text.lines().map(str::trim).find_map(|line| {
        // `cargo-dist-version = "0.32.0"`, minus the key and the quotes. Trimmed
        // before the `=`, or the space before it makes the remainder start with one.
        let rest = line.strip_prefix("cargo-dist-version")?.trim();
        Some(rest.strip_prefix('=')?.trim().trim_matches('"'))
    })?;
    Some(value.to_owned())
}

/// The version `dist --version` reports, if it is on PATH.
fn installed_dist_version() -> Option<String> {
    let output = Command::new("dist").arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    // `cargo-dist 0.32.0` — the version is the last word, because the program's own
    // name has a hyphen in it and splitting on the first would keep it.
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .last()
        .map(str::to_owned)
}

/// The command that installs the pinned dist, printed whenever it is missing or of
/// the wrong version.
fn dist_install_hint(pinned: &str) -> String {
    format!("cargo install cargo-dist --locked --version {pinned}")
}

fn cyclonedx_installed() -> bool {
    Command::new(env!("CARGO"))
        .args(["cyclonedx", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Where dist writes, relative to the workspace root.
fn dist_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/distrib")
}

fn dist_config_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../dist-workspace.toml")
}

/// List what the build produced, so the next step is a `scp`, not a search.
fn report_dist_artifacts() {
    let dir = dist_dir();
    let mut entries: Vec<(String, u64)> = match fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            // The per-archive staging directories (the unpacked tree an archive is
            // made from) are dist's workspace, not artifacts.
            .filter(|entry| !entry.path().is_dir())
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let size = entry.metadata().ok()?.len();
                Some((name, size))
            })
            .collect(),
        Err(error) => {
            eprintln!(
                "{}: {error} — dist reported success without writing an artifact",
                dir.display()
            );
            return;
        }
    };
    entries.sort();
    if entries.is_empty() {
        eprintln!(
            "{} is empty — dist reported success without writing an artifact",
            dir.display()
        );
        return;
    }
    let shown = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
    println!("{} artifacts in {}", entries.len(), shown.display());
    for (name, size) in entries {
        println!("    {name} ({size} bytes)");
    }
    println!("    the archives, checksums and SBOMs are what a release uploads; the scripts");
    println!("    and the formula are what a person runs to install it");
}

/// Run the daemon and the Vite dev server together until one of them stops.
///
/// Neither is useful alone: the page is served from `web/` by Vite, and every call
/// it makes is proxied to the daemon on [`DEV_ADDR`]. They are spawned instead of
/// being handed to a shell so that stopping one stops both. A dev loop left with a
/// stray daemon holding a port is the failure that costs an afternoon.
fn run_dev() -> ExitCode {
    // Built before anything is spawned. Twenty seconds of cargo output printed over a
    // page that answers no route until it finishes is the moment people abandon.
    if !build(App::Daemon, false) || !install_web_dependencies() {
        return ExitCode::FAILURE;
    }

    let mut daemon_command = Command::new(env!("CARGO"));
    daemon_command.args(dev_daemon_arguments());
    let mut daemon = match daemon_command.spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("==> dev: cannot start the daemon: {error}");
            return ExitCode::FAILURE;
        }
    };

    let mut web_command = Command::new(npm());
    web_command.args(["run", "dev"]).current_dir(web_dir());
    let mut web = match web_command.spawn() {
        Ok(child) => child,
        Err(error) => {
            stop(&mut daemon);
            eprintln!("==> dev: cannot start the web dev server: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("==> dev");
    println!("    page     the address Vite prints below (http://localhost:5173 unless taken)");
    println!("    daemon   http://{DEV_ADDR} — every request needs the token it logs");
    println!("    Ctrl-C stops both");

    let ended = match supervise(&mut daemon, &mut web) {
        Ok(ended) => ended,
        Err(error) => {
            eprintln!("==> dev: {error}");
            stop(&mut daemon);
            stop(&mut web);
            return ExitCode::FAILURE;
        }
    };
    let (name, status) = ended;
    println!("==> dev: the {name} exited ({status})");
    stop(&mut daemon);
    stop(&mut web);

    // A signal is how this task is meant to end: Ctrl-C reaches both children
    // because they share the terminal's process group. `Code()` is `None` for a
    // process that was closed rather than one that returned.
    if status.success() || status.code().is_none() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Wait until one of the two children exits, and say which.
///
/// Polled rather than blocking on one of them. A daemon that cannot bind its port
/// (already in use, a token file it may not read) leaves a page whose every request
/// misses. That is worth stopping for instead of debugging in two terminals.
fn supervise(daemon: &mut Child, web: &mut Child) -> std::io::Result<(&'static str, ExitStatus)> {
    loop {
        if let Some(status) = web.try_wait()? {
            return Ok(("web dev server", status));
        }
        if let Some(status) = daemon.try_wait()? {
            return Ok(("daemon", status));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Stop a child that is still running, and reap it either way.
///
/// `wait` matters as much as `kill`. A child that is not reaped is a zombie holding
/// the port it bound, which is the next run's "address already in use".
fn stop(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn run_check(no_web: bool) -> ExitCode {
    let steps: [(&str, Vec<&str>); 3] = [
        ("fmt", vec!["fmt", "--all", "--", "--check"]),
        (
            "clippy",
            vec![
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
        // Same command as `.github/workflows/ci.yml`, not `cargo test`: a local
        // run that differs from CI is a place for "works for me" to hide.
        // nextest runs each test in its own process and does not run doctests,
        // which is also what CI does today.
        (
            "test",
            vec!["nextest", "run", "--workspace", "--no-fail-fast"],
        ),
    ];

    for (name, args) in steps {
        println!("==> cargo {}", args.join(" "));
        let status = Command::new(env!("CARGO"))
            .args(&args)
            .status()
            .unwrap_or_else(|error| {
                eprintln!("failed to run cargo for step {name}: {error}");
                std::process::exit(1);
            });
        if !status.success() {
            eprintln!("==> {name} failed");
            return ExitCode::FAILURE;
        }
    }

    // The site's phase pills and route lists are claims about `TODO.md` and the
    // daemon's router, and no compiler reads them. The same script CI runs is run
    // here, before the build steps, because it is the cheapest failure in the gate.
    // `--no-web` still checks it: the sources are Rust and Markdown, not Node.
    if !check_docs_facts() {
        return ExitCode::FAILURE;
    }

    // The shell sits behind a `gui` feature that is off by default. Neither the
    // clippy nor the test run above compiles it. Without this step, a refactor that
    // breaks the desktop build is found by CI's `gui` job and nowhere else.
    // A build rather than a `check`, because linking is where gpui's missing
    // Linux symlink appears. It is the same call `cargo xtask build gui`
    // makes. The shell's *tests* stay out of the gate: they need `gui-tests` on
    // top. `Cargo xtask test gui` is that run.
    if !build(App::Gui, false) {
        return ExitCode::FAILURE;
    }

    // The web UI is a second toolchain. Its checks are a task of their own so
    // that CI's `web` job runs exactly these. A `check` that stopped at `cargo` would
    // be one that says yes while the page the daemon serves no longer matches its
    // source. `--no-web` is the Rust-only loop. It says so rather
    // than pretending the Node steps passed.
    if no_web {
        println!("==> web skipped (--no-web): types, tests and the embedded page were not checked");
    } else if !check_web() {
        eprintln!("==> web failed");
        return ExitCode::FAILURE;
    }

    // The workspace is not the whole gate: the design phase's P0-5 probe is deliberately not a
    // member, so `--workspace` never reaches it. Checking it here keeps one
    // command for "everything CI enforces".
    if !check_platforms() {
        return ExitCode::FAILURE;
    }

    if !check_probe() {
        return ExitCode::FAILURE;
    }

    println!("==> all checks passed");
    ExitCode::SUCCESS
}

/// The site's phase pills and route lists, checked against their sources.
///
/// A pill names a phase or a ticket, and `TODO.md` says how far it has got. A
/// route list names an endpoint, and `crates/acpilotd` says which routes exist.
/// Both are read as promises, and neither has a compiler. This runs the script
/// CI's `facts` job runs rather than a second implementation of the same rule.
fn check_docs_facts() -> bool {
    // The path comes from this crate's own location rather than the caller's
    // directory, so `cargo xtask check` works from a subdirectory as well.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace root");
    println!("==> python3 scripts/docs-facts.py");
    match Command::new("python3")
        .arg(root.join("scripts/docs-facts.py"))
        .current_dir(root)
        .status()
    {
        Ok(status) if status.success() => true,
        Ok(_) => {
            eprintln!("==> docs facts failed");
            false
        }
        Err(error) => {
            eprintln!("failed to run python3 for the docs check: {error}");
            false
        }
    }
}

/// The other half of each platform pair, type-checked from here.
///
/// Unix and macOS are built first and Windows last. Otherwise a Windows-only module
/// can stop compiling without anyone finding out until a CI runner says so.
/// `cargo check` type-checks `cfg`'d code for another target
/// without linking. The unix machine everyone is sitting at can catch it.
///
/// This is a convenience, not the authority: CI's matrix builds every platform
/// natively (`cargo clippy --all-targets` on windows-latest and macos-latest), and
/// that is what actually protects `main`. A target whose std is not installed is
/// skipped with a printed note. A developer is not expected to carry all three.
fn check_platforms() -> bool {
    const TARGETS: [&str; 3] = [
        "x86_64-pc-windows-msvc",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ];

    let installed = installed_targets();
    let mut ok = true;
    for target in TARGETS {
        if !installed.iter().any(|installed| installed == target) {
            println!("==> check (platform, {target}): skipped, target not installed");
            continue;
        }
        let mut command = Command::new(env!("CARGO"));
        command.args([
            "check",
            // The platform crate holds the only `cfg` branches, so it is the one
            // that has to compile everywhere. `--all-targets` includes the
            // Windows-only test module, which a plain check would skip.
            "-p",
            "acpilot-host",
            "--all-targets",
            // Optional transports are off: `russh`'s crypto backend compiles C
            // for the target, which needs that target's toolchain, and the SSH
            // module has no `cfg` in it. There is nothing platform-specific to
            // learn by cross-checking it. CI builds it natively on each OS.
            "--no-default-features",
            "--target",
            target,
        ]);
        ok &= run_step(&format!("check (platform, {target})"), command);
    }

    if installed.is_empty() {
        println!("==> check (platform): skipped, rustup did not list any targets");
    }
    ok
}

fn installed_targets() -> Vec<String> {
    let Ok(output) = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// The design phase's P0-5 probe: a standalone crate plus a helper that cargo never compiles.
///
/// Same commands as the `p0-5 probe` job in `.github/workflows/ci.yml`, spawned
/// directly rather than through a shell. A bash bundled with an editor is not
/// part of the toolchain, and several agents may run this.
fn check_probe() -> bool {
    let dir = probe_dir();
    let manifest = dir.join("Cargo.toml");
    let target = probe_target_dir(&dir);
    if let Some(target) = &target {
        println!("==> probe target dir: {}", target.display());
    }

    let cargo = env!("CARGO");
    let mut ok = true;

    let mut fmt = probe_command(cargo, target.as_deref());
    fmt.args(["fmt", "--manifest-path"])
        .arg(&manifest)
        .args(["--", "--check"]);
    ok &= run_step("fmt (probe)", fmt);

    // Cargo never sees the helper: on the Linux side it is deliberately not a
    // cargo project, so rustfmt is invoked directly, as CI does.
    let mut rustfmt = probe_command("rustfmt", None);
    rustfmt.args(["--check", "helper/acpilotd-helper.rs"]);
    ok &= run_step("rustfmt (helper)", rustfmt);

    let mut clippy = probe_command(cargo, target.as_deref());
    clippy
        .args(["clippy", "--manifest-path"])
        .arg(&manifest)
        .args(["--all-targets", "--", "-D", "warnings"]);
    ok &= run_step("clippy (probe)", clippy);

    let mut test = probe_command(cargo, target.as_deref());
    test.args(["test", "--manifest-path"]).arg(&manifest);
    ok &= run_step("test (probe)", test);

    let exe = if cfg!(windows) { ".exe" } else { "" };
    let helper_test = std::env::temp_dir().join(format!("acpilot-helper-test{exe}"));
    let mut build_test = probe_command("rustc", None);
    build_test
        .args(["helper/acpilotd-helper.rs", "--test", "-o"])
        .arg(&helper_test);
    if run_step("test (helper, build)", build_test) {
        ok &= run_step("test (helper, run)", Command::new(&helper_test));
    } else {
        ok = false;
    }

    match python() {
        None => println!("==> helper protocol: skipped (no python3 or python on PATH)"),
        Some(python) => {
            let helper = std::env::temp_dir().join(format!("acpilotd-helper{exe}"));
            let mut build = probe_command("rustc", None);
            build
                .args(["-O", "helper/acpilotd-helper.rs", "-o"])
                .arg(&helper);
            if run_step("build helper", build) {
                let mut protocol = probe_command(python, None);
                protocol.arg("helper/check_protocol.py").arg(&helper);
                ok &= run_step("helper protocol", protocol);
            } else {
                ok = false;
            }
        }
    }

    ok
}

fn probe_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../probes/wsl-helper")
}

fn probe_command(program: &str, target: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    command.current_dir(probe_dir());
    if let Some(target) = target {
        command.env("CARGO_TARGET_DIR", target);
    }
    command
}

/// A checkout reached over `\\wsl.localhost` would otherwise build the probe into the
/// `target/` the Linux toolchain also owns. The Windows build then fails on files it
/// cannot replace. An explicit `CARGO_TARGET_DIR` wins.
fn probe_target_dir(dir: &Path) -> Option<PathBuf> {
    if std::env::var_os("CARGO_TARGET_DIR").is_some() {
        return None;
    }
    dir.to_string_lossy()
        .starts_with(r"\\")
        .then(|| std::env::temp_dir().join("acpilot-wsl-helper-target"))
}

fn run_step(name: &str, mut command: Command) -> bool {
    println!("==> {name}");
    match command.status() {
        Ok(status) if status.success() => true,
        Ok(status) => {
            eprintln!("==> {name} failed ({status})");
            false
        }
        Err(error) => {
            eprintln!("==> {name}: {error}");
            false
        }
    }
}

/// `python3` on Unix, `python` on Windows. Whichever answers `--version`.
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|candidate| {
        Command::new(candidate)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// Write `site/src/data/themes.json` from the built-in extensions.
///
/// The site does not parse TOML at build time and does not reimplement contrast:
/// it renders the palettes and ratios the binary actually ships. A gallery
/// image cannot disagree with the gate that enforces it.
fn run_docs_data() -> ExitCode {
    let registry = match acpilot_extensions::Registry::built_in() {
        Ok(registry) => registry,
        Err(errors) => {
            for error in errors {
                eprintln!("{error}");
            }
            return ExitCode::FAILURE;
        }
    };

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site/src/data/themes.json");
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("{}: {error}", parent.display());
        return ExitCode::FAILURE;
    }
    if let Err(error) = fs::write(&path, acpilot_extensions::docs::themes_json(&registry)) {
        eprintln!("{}: {error}", path.display());
        return ExitCode::FAILURE;
    }

    println!("wrote {}", path.display());
    ExitCode::SUCCESS
}

/// Write the showcase's data and the wasm solver the page runs.
///
/// Two kinds of artefact, one command: the JSON documents are captured from the
/// running client. The `.wasm` module is the product's solver compiled for a
/// browser. They are regenerated together because they are shown together. A page
/// whose frames are current but whose palette solver is not would be a demo that is
/// half the build it claims to be.
fn run_showcase() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");

    for (relative, text) in acpilot_showcase::documents() {
        let path = root.join(relative);
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("{}: {error}", parent.display());
            return ExitCode::FAILURE;
        }
        if let Err(error) = fs::write(&path, &text) {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {} ({} bytes)", path.display(), text.len());
    }

    if !write_wasm(&root) {
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

/// Build the palette solver for `wasm32-unknown-unknown` and copy it into the site.
///
/// Not committed: a `.wasm` binary is a build output, and the one thing worse than
/// committing one is committing one that no longer matches its source. The docs
/// workflow builds it the same way, so the deployed page and a local preview are the
/// same artefact from the same command.
fn write_wasm(root: &Path) -> bool {
    let mut build = Command::new(env!("CARGO"));
    build.args([
        "build",
        "-p",
        "acpilot-palette-wasm",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
    ]);
    if !run_step("wasm", build) {
        eprintln!("    install the target with `rustup target add wasm32-unknown-unknown`");
        return false;
    }

    let built = root.join("target/wasm32-unknown-unknown/release/acpilot_palette_wasm.wasm");
    let published = root.join("site/public/showcase/acpilot-palette.wasm");
    if let Some(parent) = published.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("{}: {error}", parent.display());
        return false;
    }
    match fs::copy(&built, &published) {
        Ok(bytes) => {
            println!("wrote {} ({bytes} bytes)", published.display());
            true
        }
        Err(error) => {
            eprintln!(
                "{}: {error} (build {} first)",
                published.display(),
                built.display()
            );
            false
        }
    }
}

/// Write every published JSON Schema under `site/public/schema/`.
///
/// The files are in `public/` because that is where the docs site serves them
/// from. Each schema's `$id` is that URL: publishing the docs publishes the
/// schema. Generated rather than hand-edited. An artifact cannot describe a
/// file the loader refuses. A drift test in each crate compares this output with
/// the committed copy.
fn run_schema() -> ExitCode {
    let schemas = [
        (
            acpilot_agent::SCHEMA_PATH,
            acpilot_agent::schema_json_text(),
        ),
        (
            acpilot_extensions::SCHEMA_PATH,
            acpilot_extensions::schema_json_text(),
        ),
    ];

    for (relative, text) in schemas {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(relative);
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("{}: {error}", parent.display());
            return ExitCode::FAILURE;
        }
        if let Err(error) = fs::write(&path, &text) {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {} ({} bytes)", path.display(), text.len());
    }

    ExitCode::SUCCESS
}

/// One reviewed `lsp/<id>.toml`.
#[derive(Debug, serde::Deserialize)]
struct LspSource {
    schema_version: u32,
    id: String,
    name: String,
    languages: Vec<String>,
    license: String,
    redistributable: bool,
    #[allow(dead_code)]
    source: String,
    versions: Vec<LspSourceVersion>,
}

#[derive(Debug, serde::Deserialize)]
struct LspSourceVersion {
    version: String,
    targets: std::collections::BTreeMap<String, LspSourceArtifact>,
}

#[derive(Debug, serde::Deserialize)]
struct LspSourceArtifact {
    url: String,
    sha256: String,
    size: u64,
    executable: String,
    #[serde(default)]
    archive: String,
    #[serde(default)]
    args: Vec<String>,
}

/// Generate and sign the language-server catalog (ADR 0014).
fn run_lsp_index(signing_key: Option<&str>, input: &Path, output: &Path) -> ExitCode {
    let Some(signing_key) = signing_key else {
        eprintln!(
            "lsp-index: set ACPILOT_LSP_SIGNING_KEY to the catalog's 64-hex ed25519 seed; an \
             unsigned catalog is not a published catalog"
        );
        return ExitCode::FAILURE;
    };
    let seed = match decode_hex(signing_key, 32) {
        Ok(seed) => seed,
        Err(error) => {
            eprintln!("lsp-index: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut seed_bytes = [0u8; 32];
    seed_bytes.copy_from_slice(&seed);
    let key = ed25519_dalek::SigningKey::from_bytes(&seed_bytes);

    let mut sources = Vec::new();
    let entries = match fs::read_dir(input) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("lsp-index: cannot read {}: {error}", input.display());
            return ExitCode::FAILURE;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("toml") {
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("lsp-index: cannot read {}: {error}", path.display());
                return ExitCode::FAILURE;
            }
        };
        let source: LspSource = match toml::from_str(&text) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("lsp-index: {}: {error}", path.display());
                return ExitCode::FAILURE;
            }
        };
        if source.schema_version != 1 {
            eprintln!(
                "lsp-index: {}: schema_version is {} and this generator writes 1",
                path.display(),
                source.schema_version
            );
            return ExitCode::FAILURE;
        }
        sources.push(source);
    }
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    if sources.is_empty() {
        eprintln!(
            "lsp-index: no `*.toml` catalog sources in {}",
            input.display()
        );
        return ExitCode::FAILURE;
    }

    let servers: Vec<serde_json::Value> = sources
        .into_iter()
        .map(|source| {
            let mut versions: Vec<LspSourceVersion> = source.versions;
            versions.sort_by(|left, right| left.version.cmp(&right.version));
            serde_json::json!({
                "id": source.id,
                "name": source.name,
                "languages": source.languages,
                "license": source.license,
                "redistributable": source.redistributable,
                "versions": versions.into_iter().map(|version| {
                    serde_json::json!({
                        "version": version.version,
                        "targets": version.targets.into_iter().map(|(target, artifact)| {
                            (target, serde_json::json!({
                                "url": artifact.url,
                                "sha256": artifact.sha256,
                                "size": artifact.size,
                                "executable": artifact.executable,
                                "archive": if artifact.archive.is_empty() { "tar.gz".to_owned() } else { artifact.archive },
                                "args": artifact.args,
                            }))
                        }).collect::<std::collections::BTreeMap<_, _>>(),
                    })
                }).collect::<Vec<_>>(),
            })
        })
        .collect();
    let document = serde_json::json!({
        "schema": 1,
        "generated_at": jiff::Timestamp::now().to_string(),
        "servers": servers,
    });
    let mut bytes = match serde_json::to_vec_pretty(&document) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("lsp-index: cannot encode the catalog: {error}");
            return ExitCode::FAILURE;
        }
    };
    bytes.push(b'\n');

    let signature = {
        use ed25519_dalek::Signer as _;
        key.sign(&bytes)
    };
    let detached = serde_json::json!({
        "key": "acpilot-lsp",
        "signature": encode_hex(&signature.to_bytes()),
    });
    let detached = match serde_json::to_vec_pretty(&detached) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("lsp-index: cannot encode the signature: {error}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(parent) = output.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("lsp-index: cannot create {}: {error}", parent.display());
        return ExitCode::FAILURE;
    }
    if let Err(error) = fs::write(output, &bytes) {
        eprintln!("lsp-index: cannot write {}: {error}", output.display());
        return ExitCode::FAILURE;
    }
    let signature_path = output.with_extension("json.sig");
    if let Err(error) = fs::write(&signature_path, detached) {
        eprintln!(
            "lsp-index: cannot write {}: {error}",
            signature_path.display()
        );
        return ExitCode::FAILURE;
    }
    println!(
        "wrote {} ({} bytes) and {}",
        output.display(),
        bytes.len(),
        signature_path.display()
    );
    ExitCode::SUCCESS
}

/// Sign the reviewed marketplace index, and prove the result the way a client reads it.
///
/// The order matters. The index is parsed first, because signing a listing this build
/// would refuse publishes a signature over something no client can use. The key is then
/// checked against the public half every build trusts: a signature by any other key
/// verifies nowhere. Finding that out at signing time is better than after a release.
/// Finally the bytes written are verified through `acpilot_extensions::index::verify`, so
/// the command cannot emit a pair that disagrees with itself.
fn run_ext_index(signing_key: Option<&str>, input: &Path, output: &Path) -> ExitCode {
    let Some(signing_key) = signing_key else {
        eprintln!(
            "ext-index: set ACPILOT_MAINTAINER_SIGNING_KEY to the maintainer key's 64-hex \
             ed25519 seed; an unsigned index is refused by every build"
        );
        return ExitCode::FAILURE;
    };
    let seed = match decode_hex(signing_key, 32) {
        Ok(seed) => seed,
        Err(error) => {
            eprintln!("ext-index: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut seed_bytes = [0u8; 32];
    seed_bytes.copy_from_slice(&seed);
    let key = ed25519_dalek::SigningKey::from_bytes(&seed_bytes);
    if !signs_as_maintainer(&key) {
        eprintln!(
            "ext-index: this key's public half is {}, and every build trusts {} ({}); \
             sign with the release key",
            encode_hex(key.verifying_key().as_bytes()),
            acpilot_extensions::index::MAINTAINER_PUBLIC_KEY,
            acpilot_extensions::index::MAINTAINER_KEY_ID,
        );
        return ExitCode::FAILURE;
    }

    let bytes = match fs::read(input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("ext-index: cannot read {}: {error}", input.display());
            return ExitCode::FAILURE;
        }
    };
    let name = input.to_string_lossy();
    let index = match acpilot_extensions::index::Index::parse(&name, &bytes) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("ext-index: {name}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let detached = detached_signature(&key, &bytes);
    let encoded = match serde_json::to_vec_pretty(&detached) {
        Ok(encoded) => encoded,
        Err(error) => {
            eprintln!("ext-index: cannot encode the signature: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = acpilot_extensions::index::verify(&name, &bytes, &encoded, &[]) {
        eprintln!("ext-index: the signature this command made does not verify: {error}");
        return ExitCode::FAILURE;
    }

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("ext-index: cannot create {}: {error}", parent.display());
        return ExitCode::FAILURE;
    }
    if let Err(error) = fs::write(output, &encoded) {
        eprintln!("ext-index: cannot write {}: {error}", output.display());
        return ExitCode::FAILURE;
    }
    println!(
        "signed {name} ({} listing(s)) as {}, wrote {}",
        index.extensions.len(),
        acpilot_extensions::index::MAINTAINER_KEY_ID,
        output.display()
    );
    ExitCode::SUCCESS
}

/// Whether this key's public half is the one every build trusts.
///
/// The id is the same for every registry. The key is the identity: a signature that
/// names `acpilot-release` but was made by another key would be refused by every client.
fn signs_as_maintainer(key: &ed25519_dalek::SigningKey) -> bool {
    encode_hex(key.verifying_key().as_bytes())
        .eq_ignore_ascii_case(acpilot_extensions::index::MAINTAINER_PUBLIC_KEY)
}

/// The detached signature file for `bytes`, in the shape a client parses.
fn detached_signature(
    key: &ed25519_dalek::SigningKey,
    bytes: &[u8],
) -> acpilot_extensions::index::DetachedSignature {
    acpilot_extensions::index::DetachedSignature {
        key: acpilot_extensions::index::MAINTAINER_KEY_ID.to_owned(),
        signature: encode_hex(&acpilot_extensions::index::sign(key, bytes).to_bytes()),
    }
}

fn decode_hex(hex: &str, length: usize) -> Result<Vec<u8>, String> {
    let hex = hex.trim();
    if hex.len() != length * 2 {
        return Err(format!(
            "expected {} hex characters and got {}",
            length * 2,
            hex.len()
        ));
    }
    let mut bytes = Vec::with_capacity(length);
    for pair in hex.as_bytes().chunks(2) {
        let pair = std::str::from_utf8(pair).map_err(|error| format!("not hex: {error}"))?;
        bytes.push(u8::from_str_radix(pair, 16).map_err(|error| format!("not hex: {error}"))?);
    }
    Ok(bytes)
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marketplace_signature_verifies_with_the_key_that_made_it() {
        let key = ed25519_dalek::SigningKey::from_bytes(&[3u8; 32]);
        let bytes = br#"{"schema_version":1,"extensions":[]}"#;
        let detached = detached_signature(&key, bytes);
        // `verify` refuses to let any key call itself `acpilot-release`. The test
        // signature names its own key and proves the bytes rather than the id the
        // maintainer's key owns.
        let detached = acpilot_extensions::index::DetachedSignature {
            key: "test-key".to_owned(),
            ..detached
        };
        let trusted = acpilot_extensions::index::TrustedKey {
            id: "test-key".to_owned(),
            public_key: encode_hex(key.verifying_key().as_bytes()),
        };
        let encoded = serde_json::to_vec(&detached).expect("signature JSON");
        let id = acpilot_extensions::index::verify("test", bytes, &encoded, &[trusted])
            .expect("the signature this command wrote verifies");
        assert_eq!(id, "test-key");
    }

    #[test]
    fn only_the_release_key_signs_the_marketplace() {
        // The signature file names `acpilot-release` for every kit, so the key is the
        // identity. A command that accepted another key would write a file every build
        // refuses.
        let other = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        assert!(!signs_as_maintainer(&other));
    }

    #[test]
    fn a_shell_installer_says_how_its_copy_arrived() {
        let installer = "\n    say \"everything's installed!\"\n";
        let marked = marked_installer(installer).expect("the installer has a place for the marker");
        assert!(
            marked.contains("XDG_DATA_HOME") && marked.contains("install.json"),
            "a copy with no marker is a copy `acpilot update` refuses: {marked}"
        );
        assert_eq!(
            marked_installer(&marked).as_deref(),
            Some(marked.as_str()),
            "a second pass writes the marker once"
        );
    }

    #[test]
    fn a_windows_installer_checksums_every_archive_before_unpacking_it() {
        // The shape dist 0.32 writes, trimmed to the parts the marker needs. v0.2.13
        // shipped this with no digest anywhere: the download went straight to
        // `Expand-Archive`.
        let installer = "\n$app_version = '0.2.13'\n\nfunction Download($download_url, $platforms, $arch) {\n  $url = \"$download_url/$artifact_name\"\n  Invoke-DownloadFile -client $wc -url $url -path $dir_path\n  Expand-Archive -Path $dir_path -DestinationPath \"$tmp\";\n}\n\nfunction Invoke-Installer($artifacts, $platforms) {\n  try {\n    Invoke-Installer -artifacts $fetched\n  } catch {\n    throw 'failed'\n  }\n}\n\nfunction Get-TargetTriple($platforms) {\n";
        let digests = vec![(
            "acpilot-cli-x86_64-pc-windows-msvc.zip".to_owned(),
            "f50170833cea5590a87ff0582248394bc9f1296754ebeddbe7936282099ea8f4".to_owned(),
        )];
        let marked = windows_marked(installer, &digests).expect("the template has both places");
        assert!(
            marked.contains("$acpilot_archive_checksums = @{")
                && marked.contains("\"acpilot-cli-x86_64-pc-windows-msvc.zip\" = \"f501"),
            "a table without the archive's digest verifies nothing: {marked}"
        );
        let check = marked.find("Get-FileHash").expect("the download is hashed");
        let unpack = marked.find("Expand-Archive").expect("the template unpacks");
        assert!(
            check < unpack,
            "the digest is checked after the unpack, which is no check: {marked}"
        );
        assert!(
            marked.contains("$env:LOCALAPPDATA") && marked.contains("install.json"),
            "a copy with no marker is a copy `acpilot update` refuses: {marked}"
        );
        assert_eq!(
            windows_marked(&marked, &digests).as_deref(),
            Some(marked.as_str()),
            "a second pass writes the table and the marker once"
        );
    }

    #[test]
    fn an_installer_that_checksums_no_archive_is_refused() {
        // The shape dist 0.32 writes for one archive, as v0.2.7 shipped it. The branch
        // has `_zip_ext` and no `_checksum_style`, which is the "no checksums" line a
        // real install printed.
        let blind = r#"        "acpilot-cli-x86_64-unknown-linux-gnu.tar.gz")
            _arch="x86_64-unknown-linux-gnu"
            _zip_ext=".tar.gz"
            _bins="acpilot"
            ;;"#;
        assert_eq!(installer_checksum_counts(blind), (1, 0));

        let checked = r#"        "acpilot-cli-x86_64-unknown-linux-gnu.tar.gz")
            _checksum_style="sha256"
            _checksum_value="6f1e"
            _zip_ext=".tar.gz"
            _bins="acpilot"
            ;;"#;
        assert_eq!(installer_checksum_counts(checked), (1, 1));
    }

    #[test]
    fn an_installer_counts_only_its_own_programs_archives() {
        assert_eq!(
            installer_program("acpilot-cli-installer.sh"),
            Some("acpilot-cli")
        );
        assert_eq!(installer_program("acpilotd-installer.sh"), Some("acpilotd"));
        assert_eq!(
            installer_program("acpilot-cli-installer.ps1"),
            Some("acpilot-cli")
        );
        assert_eq!(installer_program("install.sh"), None);

        assert!(is_archive_of(
            "acpilot-cli",
            "acpilot-cli-x86_64-unknown-linux-gnu.tar.gz"
        ));
        assert!(is_archive_of(
            "acpilot-cli",
            "acpilot-cli-x86_64-pc-windows-msvc.zip"
        ));
        // The daemon's archive is not the client's: counting it would make the
        // client's installer look unchecked.
        assert!(!is_archive_of(
            "acpilot-cli",
            "acpilotd-x86_64-unknown-linux-gnu.tar.gz"
        ));
        // The global build makes this beside the archives, with its own checksum.
        assert!(!is_archive_of("acpilot", "source.tar.gz"));
        assert!(!is_archive_of(
            "acpilot-cli",
            "acpilot-cli-x86_64-unknown-linux-gnu.tar.gz.sha256"
        ));
        // The manifest that carries the checksums is not itself an archive.
        assert!(!is_archive_of(
            "acpilot-cli",
            "x86_64-unknown-linux-gnu-dist-manifest.json"
        ));
    }

    #[test]
    fn the_local_manifest_is_named_so_a_global_build_loads_it() {
        let one = local_manifest_path(&["x86_64-unknown-linux-gnu".to_owned()]);
        assert!(one.ends_with("x86_64-unknown-linux-gnu-dist-manifest.json"));
        let two = local_manifest_path(&[
            "x86_64-unknown-linux-gnu".to_owned(),
            "aarch64-apple-darwin".to_owned(),
        ]);
        assert!(two.ends_with("x86_64-unknown-linux-gnu-aarch64-apple-darwin-dist-manifest.json"));
    }

    #[test]
    fn a_targets_manifest_holds_only_that_targets_archives() {
        // The shape a second local build starts from: its own archive, and the digest
        // of another target's archive that the first build's manifest merged in. The
        // global build reads every manifest. That digest could win for an archive
        // this run rebuilt, and the installer would reject the archive beside it.
        let mut manifest = serde_json::json!({
            "artifacts": {
                "acpilot-cli-aarch64-apple-darwin.tar.gz": {
                    "target_triples": ["aarch64-apple-darwin"],
                    "checksums": {"sha256": "aa"}
                },
                "acpilot-cli-x86_64-unknown-linux-gnu.tar.gz": {
                    "target_triples": ["x86_64-unknown-linux-gnu"],
                    "checksums": {"sha256": "bb"}
                },
                "acpilot-cli-installer.sh": {
                    "target_triples": ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu"]
                }
            },
            "releases": []
        });

        let kept = keep_target_artifacts(&mut manifest, &["aarch64-apple-darwin".to_owned()]);

        // The installer names both targets and stays: it is not an archive, and it has
        // no digest to go stale.
        assert_eq!(kept, 2);
        assert!(
            manifest["artifacts"]
                .get("acpilot-cli-aarch64-apple-darwin.tar.gz")
                .is_some()
        );
        assert!(
            manifest["artifacts"]
                .get("acpilot-cli-x86_64-unknown-linux-gnu.tar.gz")
                .is_none()
        );
    }

    /// One job's text: from its key to the next sibling job key.
    ///
    /// Text and not YAML, for the same reason the other workflow tests read text: an
    /// xtask is a build script. A parser here would be a dependency to answer one
    /// question. A job key is exactly two spaces and no space after them. A comment
    /// is not. A comment mentioning a job cannot move the boundary.
    fn job_block<'a>(workflow: &'a str, job: &str) -> &'a str {
        let start = workflow
            .find(&format!("\n  {job}:"))
            .unwrap_or_else(|| panic!("CI has no `{job}` job"));
        let rest = &workflow[start + 1..];
        let mut offset = 0;
        for line in rest.lines() {
            if offset > 0
                && line.strip_prefix("  ").is_some_and(|tail| {
                    !tail.is_empty() && !tail.contains(' ') && tail.ends_with(':')
                })
            {
                return &rest[..offset];
            }
            offset += line.len() + 1;
        }
        rest
    }

    #[test]
    fn no_push_can_publish_the_required_checks_name() {
        // A push run and the pull request run of one branch share a concurrency group.
        // Opening the pull request therefore cancels the push a minute in. GitHub records
        // a check run for every job of the cancelled run. A `cancelled` entry under a
        // name the ruleset requires counts as not-success: #302 read `BLOCKED` with
        // all thirteen jobs green, twice. Deleting the cancelled push run is what
        // moved it to `clean` each time.
        //
        // Two attempts that did not help are the reason this test reads the triggers
        // and not only the job: `!cancelled()` still left the entry. An `if:` that
        // excludes push events still published the name, because a job that is in the
        // run at all publishes it. Only the run's absence fixes it.
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");

        let on = workflow
            .split_once("\non:\n")
            .map(|(_, rest)| rest)
            .expect("CI declares its triggers");
        let on = on.split("\nconcurrency:").next().expect("the on: block");
        let triggers = format!("\n{on}");
        let push = job_block(&triggers, "push");
        let push_branches: Vec<&str> = push
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        assert_eq!(
            push_branches,
            ["push:", "branches: [main]"],
            "a push to a branch is a run whose cancelled jobs publish the required name; \
             `main` is the only branch a push may start, because a merge landing green \
             is what that run is for"
        );

        let jobs = format!("\n{workflow}");
        let required = job_block(&jobs, "required");
        assert!(
            required.contains("\n    name: required checks\n"),
            "no job is named `required checks`, so the ruleset's one context never appears"
        );
        assert!(
            required.contains("github.event_name == 'pull_request'"),
            "the job that publishes `required checks` must be a pull request's; on a push \
             its entry is at best skipped, which is not success"
        );
    }

    #[test]
    fn a_formula_says_brew_beside_the_binary_it_installs() {
        let formula = r#"class Acpilot < Formula
  version "0.2.0"
  on_macos do
    def install
      bin.install "acpilot"
    end
  end

  on_linux do
    def install
      bin.install "acpilot"
    end
  end
end
"#;
        let marked = with_brew_marker(formula).expect("the formula is markable");
        assert_eq!(
            marked.matches(BREW_MARKED).count(),
            2,
            "both platform installs write the marker: {marked}"
        );
        assert!(
            marked.contains(&format!("      {BREW_MARKER}")),
            "the marker is indented like the line it follows: {marked}"
        );
        assert!(
            marked.contains("(bin/\"install.json\").write(\"{"),
            "the marker lands beside the binary, in the keg's bin: {marked}"
        );
        assert!(
            marked.contains("#{version}"),
            "the version is the formula's own, not a number written twice: {marked}"
        );
        assert_eq!(
            with_brew_marker(&marked).expect("a marked formula stays valid"),
            marked,
            "marking twice is not two markers"
        );
    }

    #[test]
    fn the_marker_belongs_to_the_recipe_that_installs_the_client() {
        let client =
            "class AcpilotCli < Formula\n  def install\n    bin.install \"acpilot\"\n  end\nend\n";
        let daemon =
            "class Acpilotd < Formula\n  def install\n    bin.install \"acpilotd\"\n  end\nend\n";
        let gui = "class AcpilotGui < Formula\n  def install\n    bin.install \"acpilot-gui\"\n  end\nend\n";
        assert!(
            installs_program(client, CLIENT_PROGRAM),
            "the recipe that installs `acpilot` is the one that carries the marker"
        );
        assert!(
            !installs_program(daemon, CLIENT_PROGRAM),
            "`acpilotd` is not `acpilot`, or two kegs would write one path"
        );
        assert!(
            !installs_program(gui, CLIENT_PROGRAM),
            "`acpilot-gui` is neither"
        );
        assert!(
            !installs_program(client, "acpilotd"),
            "the check is the whole name, not a prefix"
        );
        assert!(
            installs_program(
                "    bin.install \"acpilot\", \"install.json\"\n",
                CLIENT_PROGRAM
            ),
            "a line that puts two files in the prefix still installs the client"
        );
        assert!(
            !installs_program(
                "    bin.install_symlink bin/source.to_s => dest\n",
                CLIENT_PROGRAM
            ),
            "an alias is not an install of the client"
        );
    }

    #[test]
    fn a_release_version_is_three_numbers_with_or_without_the_tag() {
        assert_eq!(parse_release_version("9.9.9"), Ok("9.9.9"));
        assert_eq!(parse_release_version("v0.2.7"), Ok("0.2.7"));
        assert_eq!(parse_release_version(" 1.0.0 "), Ok("1.0.0"));
        assert!(parse_release_version("").is_err(), "no version");
        assert!(parse_release_version("1.2").is_err(), "two parts");
        assert!(parse_release_version("1.2.3.4").is_err(), "four parts");
        assert!(
            parse_release_version("0.2.7-rc1").is_err(),
            "a prerelease is not what a release tag labels"
        );
        assert!(parse_release_version("nightly").is_err(), "not a number");
    }

    #[test]
    fn the_generated_installer_and_formula_are_retagged() {
        let installer = "ARTIFACT_DOWNLOAD_URLS=\"https://github.com/skamansam/acpilot/releases/download/v0.1.0\"\n";
        let rewritten = retagged(installer, "0.1.0", "0.2.7").expect("the tag is there");
        assert!(rewritten.contains("download/v0.2.7\""), "{rewritten}");
        assert!(!rewritten.contains("v0.1.0"), "{rewritten}");

        let formula = "class AcpilotCli < Formula\n  version \"0.1.0\"\n      url \"https://github.com/skamansam/acpilot/releases/download/v0.1.0/acpilot-cli-aarch64-apple-darwin.tar.gz\"\nend\n";
        let rewritten = retagged(formula, "0.1.0", "0.2.7").expect("it names the version");
        assert!(rewritten.contains("version \"0.2.7\""), "{rewritten}");
        assert!(rewritten.contains("download/v0.2.7/"), "{rewritten}");
        assert!(!rewritten.contains("v0.1.0"), "{rewritten}");

        assert_eq!(
            retagged("nothing dist would write", "0.1.0", "0.2.7"),
            None,
            "a file with no version is a failure to report, not a silent pass"
        );
        assert_eq!(
            retagged("10.1.0 and 0.1.0-rc1 stay", "0.1.0", "0.2.7"),
            None,
            "a longer version and a prerelease are not this one"
        );
        assert_eq!(
            retagged("APP_VERSION=\"0.1.0\"", "0.1.0", "0.2.7").as_deref(),
            Some("APP_VERSION=\"0.2.7\""),
            "the installer's own version changes too"
        );
    }

    #[test]
    fn an_alias_beside_the_binary_is_not_marked() {
        let formula = "class AcpilotCli < Formula\n  def install_binary_aliases!\n    dests.each do |dest|\n      bin.install_symlink bin/source.to_s => dest\n    end\n  end\n\n  def install\n    bin.install \"acpilot\"\n  end\nend\n";
        let marked = with_brew_marker(formula).expect("the real install is markable");
        assert_eq!(
            marked.matches(BREW_MARKED).count(),
            1,
            "one marker, for the file and not for the alias: {marked}"
        );
    }

    #[test]
    fn a_formula_that_only_makes_aliases_is_a_failure() {
        let formula = "class AcpilotCli < Formula\n  def install_binary_aliases!\n    bin.install_symlink bin/source.to_s => \"acpilot-cli\"\n  end\nend\n";
        let refused =
            with_brew_marker(formula).expect_err("a symlink is not a copy of ours to mark");
        assert!(refused.contains("bin.install"), "{refused}");
    }

    #[test]
    fn a_formula_with_nothing_to_mark_is_a_failure_not_a_silent_skip() {
        let refused = with_brew_marker("class Acpilot < Formula\nend\n")
            .expect_err("there is no install line");
        assert!(refused.contains("bin.install"), "{refused}");
    }

    #[test]
    fn building_the_tui_builds_the_daemon_it_spawns() {
        // `acpilot tui` looks for `acpilotd` beside its own executable, so a TUI
        // build that left the daemon behind would start and then fail.
        assert_eq!(
            build_commands(App::Tui),
            vec![vec!["-p", "acpilot-cli", "-p", "acpilotd"]]
        );
    }

    #[test]
    fn the_gui_is_built_and_run_behind_its_feature() {
        assert_eq!(
            build_commands(App::Gui),
            vec![vec!["-p", "acpilot-gui", "--features", "gui"]]
        );
        assert_eq!(
            run_package(App::Gui),
            Some(&["-p", "acpilot-gui", "--features", "gui"][..])
        );
    }

    #[test]
    fn all_builds_both_clients_and_is_not_something_to_run() {
        assert_eq!(build_commands(App::All).len(), 2);
        assert_eq!(run_package(App::All), None);
    }

    #[test]
    fn testing_the_gui_asks_for_the_harness_the_gate_leaves_out() {
        assert_eq!(
            test_commands(App::Gui),
            vec![vec![
                "-p",
                "acpilot-gui",
                "--features",
                "gui,gui-tests",
                "--no-fail-fast",
            ]]
        );
        // `all` is the gate plus the shell: two runs, in that order.
        let all = test_commands(App::All);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], vec!["--workspace", "--no-fail-fast"]);
        assert!(all[1].contains(&"gui,gui-tests"));
    }

    #[test]
    fn testing_the_tui_covers_its_own_crate_and_the_daemon() {
        let commands = test_commands(App::Tui);
        assert_eq!(commands.len(), 1);
        assert!(commands[0].contains(&"acpilot-tui"));
        assert!(commands[0].contains(&"acpilotd"));
    }

    #[test]
    fn the_dev_server_proxies_to_the_address_the_dev_task_binds() {
        // The address is one fact in two languages: here, where the daemon binds,
        // and in `web/vite.config.ts`, where Vite forwards `/v1`. A task that binds
        // somewhere else is a page whose every request misses. The failure
        // looks like a broken API rather than a mistyped port.
        let vite =
            fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/vite.config.ts"))
                .expect("web/vite.config.ts configures the dev server");
        assert!(
            vite.contains(&format!("http://{DEV_ADDR}")),
            "vite.config.ts does not proxy to {DEV_ADDR}"
        );
        assert_eq!(dev_daemon_arguments().last(), Some(&DEV_ADDR));
    }

    #[test]
    fn the_web_build_writes_where_the_daemon_looks_for_the_page() {
        // `acpilot_web` reads `assets/index.html` through `include_str!`. A build
        // pointed anywhere else is a page the daemon never serves.
        let source = web_dir().join("vite.config.ts");
        let vite = fs::read_to_string(&source).expect("web/vite.config.ts");
        assert!(
            vite.contains("../crates/acpilot-web/assets"),
            "the build no longer lands in the crate that embeds it"
        );
    }

    #[test]
    fn running_the_tui_asks_the_cli_for_its_tui_subcommand() {
        assert_eq!(run_package(App::Tui), Some(&["-p", "acpilot-cli"][..]));
        assert_eq!(run_entry(App::Tui), &["tui"]);
        // The daemon and the GUI are their own binaries. Nothing goes between
        // `--` and the caller's arguments.
        assert!(run_entry(App::Daemon).is_empty());
        assert!(run_entry(App::Gui).is_empty());
    }

    #[test]
    fn the_shipped_programs_are_the_ones_a_release_installs() {
        // cargo-dist ships a package only when its manifest says so, and the three
        // that do are the three a person ends up running. Stated as an exact set
        // because the failure this guards against is an addition. A test fixture that
        // grew a binary (`acpilot-mock-agent`), or a developer tool
        // (`acpilot-terminal-colours`), could join a release because nobody looked.
        let mut shipped = Vec::new();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
        for entry in fs::read_dir(&crates).expect("crates/ is a directory") {
            let manifest = entry.expect("a readable entry").path().join("Cargo.toml");
            let Ok(text) = fs::read_to_string(&manifest) else {
                continue;
            };
            let ships = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.starts_with('#'))
                .collect::<Vec<_>>()
                .windows(2)
                .any(|pair| pair == ["[package.metadata.dist]", "dist = true"]);
            if ships {
                let name = text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("name = "))
                    .expect("every manifest names its package")
                    .trim_matches('"')
                    .to_owned();
                shipped.push(name);
            }
        }
        shipped.sort();
        let mut expected = SHIPPED_PACKAGES.to_vec();
        expected.sort_unstable();
        assert_eq!(
            shipped, expected,
            "a release ships the CLI, the daemon and the desktop shell, and nothing else"
        );
    }

    #[test]
    fn the_web_check_runs_scripts_the_web_package_declares() {
        // A renamed npm script is a `check` that fails with `Missing script`, which
        // reads like a broken checkout rather than a stale command name.
        let manifest = fs::read_to_string(web_dir().join("package.json"))
            .expect("web/package.json lists the scripts");
        for (_, args) in WEB_UNIT_STEPS
            .into_iter()
            .chain([WEB_LIVE_STEP, WEB_E2E_STEP])
        {
            // `npm test` is the bare script. `Npm run <name>` names one.
            let script = if args[0] == "run" { args[1] } else { "test" };
            assert!(
                manifest.contains(&format!("\"{script}\":")),
                "web/package.json no longer declares `{script}`"
            );
        }
        assert!(
            manifest.contains("\"build\":"),
            "web/package.json no longer builds"
        );
    }

    #[test]
    fn the_web_job_runs_the_task_that_checks_the_web_ui() {
        // The job is one `cargo xtask` line now. The subcommand's name is the
        // only thing holding the two together. Renaming it without the workflow is a
        // red runner that says `unrecognized subcommand`, not a smaller gate.
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");
        assert!(
            workflow.contains("run: cargo xtask web-check"),
            "CI's web job no longer runs `cargo xtask web-check`"
        );
        Cli::try_parse_from(["xtask", "web-check"]).expect("`web-check` is a task");
    }

    #[test]
    fn the_web_job_needs_no_package_mirror() {
        // The job installed the browser with `--with-deps`, whose first act is
        // `apt-get update`. On a runner that could not resolve `security.ubuntu.com`
        // that step failed before a test ran, and the log read like a font problem.
        // The runner image already has Chromium's libraries and fonts, so the browser
        // alone is enough. A missing library now fails inside the e2e run, where
        // the browser names it. The Playwright image is not the alternative it looks
        // like: it carries no C toolchain, and this job compiles Rust.
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");
        let start = workflow.find("\n  web:").expect("CI has a web job");
        let rest = &workflow[start + 1..];
        let end = rest
            .find("\n  gui:")
            .expect("the gui job follows the web job");
        // The commands, not the prose: the comment above the step names the flag it
        // refuses to pass. A whole-block search would fail against its own
        // explanation.
        let runs: Vec<&str> = rest[..end]
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("run:"))
            .collect();
        assert!(
            runs.iter()
                .any(|line| line.contains("playwright install chromium")),
            "CI's web job no longer installs the browser the e2e test drives"
        );
        assert!(
            runs.iter()
                .all(|line| !line.contains("apt-get") && !line.contains("--with-deps")),
            "CI's web job must install no system package: a package mirror is one more \
             thing between a push and the page's tests"
        );
    }

    #[test]
    fn a_merge_that_keeps_one_parents_tree_dropped_the_other_side() {
        // The shape `git merge -s ours` makes: the merge's tree is one parent's, so the
        // other side's changes are absent while history records the base as merged.
        // Comparing the merge with both parents is what catches it. Comparing it with
        // the merge base does not, because the base is already an ancestor.
        // A commit named after the side it matches is a commit whose tree *is* that
        // side's: `discarded_side` is handed ids, and `same` is identity here.
        let same = |a: &str, b: &str| Some(a == b);
        let apart = |_: &str, _: &str| Some(false);
        let no_fork = |_: &str, _: &str| None;
        assert_eq!(
            discarded_side("branch", "branch", "main", same, apart, no_fork),
            Some("second"),
            "the merge is the branch's tree, so main's work is gone"
        );
        assert_eq!(
            discarded_side("main", "branch", "main", same, apart, no_fork),
            Some("first"),
            "the merge is main's tree, so the branch's work is gone"
        );
        assert_eq!(
            discarded_side("merged", "branch", "main", same, apart, no_fork),
            None,
            "a real merge differs from both parents"
        );
        assert_eq!(
            discarded_side("twin", "twin", "twin", same, apart, no_fork),
            None,
            "two parents that already agreed drop nothing"
        );
        assert_eq!(
            discarded_side("branch", "branch", "main", |_, _| None, apart, no_fork),
            None,
            "no answer from git is not a finding"
        );
    }

    #[test]
    fn a_merge_into_the_base_it_started_from_drops_nothing() {
        // The shape a pull request makes when its base has no commits of its own:
        // the merge's tree is the branch's. The base is already an ancestor of
        // the branch. There was no work there to lose. Every phase branch starts
        // this way. Failing here would refuse the normal workflow.
        let same = |a: &str, b: &str| Some(a == b);
        let base_behind = |old: &str, new: &str| Some(old == "main" && new == "branch");
        let no_fork = |_: &str, _: &str| None;
        assert_eq!(
            discarded_side("branch", "branch", "main", same, base_behind, no_fork),
            None,
            "the base is an ancestor of the branch, so its changes are present in it"
        );
        let branch_behind = |old: &str, new: &str| Some(old == "branch" && new == "main");
        assert_eq!(
            discarded_side("main", "branch", "main", same, branch_behind, no_fork),
            None,
            "the same shape with the parents the other way round"
        );
    }

    #[test]
    fn a_side_that_changed_nothing_since_the_fork_drops_nothing() {
        // A phase branch starts with a commit that carries the phase's name and
        // changes no file. Merging main into it then yields main's tree, which looks
        // exactly like `-s ours` until the dropped side is compared with the fork.
        let same = |a: &str, b: &str| {
            Some(a == b || (a == "empty" && b == "fork") || (a == "fork" && b == "empty"))
        };
        let apart = |_: &str, _: &str| Some(false);
        let fork = |_: &str, _: &str| Some("fork".to_owned());
        assert_eq!(
            discarded_side("main", "empty", "main", same, apart, fork),
            None,
            "the branch side holds the fork's tree, so it lost nothing"
        );
        // The same merge where the branch side did change a file is still a finding.
        let different = |a: &str, b: &str| Some(a == b);
        let unchanged_fork = |_: &str, _: &str| Some("unchanged".to_owned());
        assert_eq!(
            discarded_side("main", "work", "main", different, apart, unchanged_fork),
            Some("first"),
            "a side with real work that vanished is still a dropped merge"
        );
    }

    #[test]
    fn the_history_job_checks_the_branch_and_fetches_both_parents() {
        // The check compares a merge with both of its parents. A shallow clone has
        // nothing to compare: `fetch-depth: 0` is the other half of the job's promise.
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");
        assert!(
            workflow.contains("run: cargo xtask history-check"),
            "CI no longer runs `cargo xtask history-check`, so the branch rules are unenforced"
        );
        assert!(
            workflow.contains("fetch-depth: 0"),
            "the history job needs both parents of every merge, which a shallow clone lacks"
        );
        assert!(
            workflow.contains("github.event.pull_request.head.sha"),
            "the history job must check the branch's own tip; GitHub's merge commit for a pull \
             request has one parent's tree whenever the branch already contains the base"
        );
        Cli::try_parse_from(["xtask", "history-check"]).expect("`history-check` is a task");
    }

    #[test]
    fn the_gui_job_runs_the_task_that_checks_the_shell() {
        // Same reason as the web job: one `cargo xtask` line means a renamed
        // subcommand is a red runner rather than a job that quietly checks less.
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");
        assert!(
            workflow.contains("run: cargo xtask gui-check"),
            "CI's gui job no longer runs `cargo xtask gui-check`"
        );
        let cli = Cli::try_parse_from(["xtask", "gui-check"]).expect("`gui-check` is a task");
        assert!(matches!(cli.command, Task::GuiCheck));
    }

    #[test]
    fn the_forge_check_is_the_task_ci_runs() {
        let workflow = fs::read_to_string(path_in_repo(".github/workflows/ci.yml"))
            .expect("CI is a workflow file");
        assert!(
            workflow.contains("run: cargo xtask forge-check"),
            "CI's forge job no longer runs `cargo xtask forge-check`"
        );
        let cli = Cli::try_parse_from(["xtask", "forge-check"]).expect("`forge-check` is a task");
        assert!(matches!(cli.command, Task::ForgeCheck));
        assert!(
            FORGE_CLIPPY.contains(&"forge") && FORGE_CLIPPY.contains(&"--all-targets"),
            "the lint sees the feature and every target"
        );
        assert!(
            FORGE_TUI_CLIPPY.contains(&"forge") && FORGE_TUI_CLIPPY.contains(&"--all-targets"),
            "the TUI lint sees the feature and every target"
        );
        assert_eq!(
            FORGE_TUI_CLIPPY[1..3],
            ["-p", "acpilot-tui"],
            "the TUI lint is the TUI's"
        );
    }

    #[test]
    fn the_gui_check_lints_the_shell_with_the_harness_it_tests_with() {
        // `test gui` runs with `gui,gui-tests`, so the lint has to see the same
        // feature set or the test code is never linted at all.
        assert!(GUI_CLIPPY.contains(&"--all-targets"));
        assert!(GUI_CLIPPY.contains(&"gui,gui-tests"));
        assert_eq!(
            GUI_CLIPPY[1..3],
            ["-p", "acpilot-gui"],
            "the lint is the shell's, not the workspace's"
        );
        assert_eq!(GUI_CLIPPY.last(), Some(&"warnings"));
        // The run it is paired with is the one the tests use.
        assert!(test_commands(App::Gui)[0].contains(&"gui,gui-tests"));
    }

    #[test]
    fn check_can_leave_the_web_ui_out() {
        // The Rust-only loop: the Node steps are a second toolchain. A check
        // that always paid for it is one people work around instead of running.
        let cli = Cli::try_parse_from(["xtask", "check", "--no-web"]).expect("--no-web parses");
        assert!(matches!(cli.command, Task::Check { no_web: true }));
        let cli = Cli::try_parse_from(["xtask", "check"]).expect("check needs no flag");
        assert!(matches!(cli.command, Task::Check { no_web: false }));
    }

    #[test]
    fn the_live_web_test_gets_the_daemon_it_expects() {
        // The test spawns `target/debug/acpilotd` from this checkout and never runs
        // cargo itself, so the build step is the only thing that can put it there.
        assert_eq!(WEB_LIVE_DAEMON_BUILD, ["build", "-p", "acpilotd"]);
        let test = fs::read_to_string(web_dir().join("src/App.live.test.ts"))
            .expect("the live test names the daemon it runs");
        assert!(
            test.contains("'target', 'debug'") && test.contains("acpilotd"),
            "the live test no longer looks in target/debug for acpilotd"
        );
    }

    #[test]
    fn the_pinned_dist_version_is_what_the_install_hint_asks_for() {
        // The pin is the reproducibility claim: CI installs this version, so a local
        // build of another one is a different release with the same name.
        let pinned = configured_dist_version().expect("dist-workspace.toml pins cargo-dist");
        // A full version, not a requirement: `0.32` and `^0.32.0` cannot be
        // installed by the hint, and a pin nobody can install is not a pin.
        assert!(
            pinned
                .split('.')
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())),
            "the pin is a full version, not a requirement: {pinned}"
        );
        assert!(
            dist_install_hint(&pinned).ends_with(&pinned),
            "the hint installs the pinned version"
        );
    }
}
