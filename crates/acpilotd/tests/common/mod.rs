//! What the daemon's tests share: the fixture agent, built on demand.
//!
//! One copy because every suite that starts a real session needs the same thing, and
//! a second transcription would drift the way two copies of a path do.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The mock agent, built on demand.
///
/// `acpilot-mock-agent` is a `[[bin]]` with `test = false`, so `nextest` does not
/// guarantee it is built before the tests that need it. Building it here once is what
/// makes a suite work from a clean `cargo nextest run` as well as from
/// `cargo xtask check`, which builds the workspace first.
///
/// The build runs even when the executable exists: a fixture source change would
/// otherwise leave every test talking to the previous binary, and a protocol test
/// that silently tests yesterday's agent is worse than one that rebuilds.
pub fn mock_agent() -> &'static Path {
    static AGENT: OnceLock<PathBuf> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            let exe = std::env::current_exe().expect("the test's own path");
            let debug = exe.parent().and_then(Path::parent).expect("target/debug");
            // One test process owns the build at a time. Concurrent cargo
            // builds can replace the binary while a sibling test spawns it.
            let _lock = BuildLock::acquire(&debug.join("acpilot-mock-agent.lock"));
            let status = std::process::Command::new(env!("CARGO"))
                .args([
                    "build",
                    "-p",
                    "acpilot-agent",
                    "--bin",
                    "acpilot-mock-agent",
                ])
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .status()
                .expect("cargo is on PATH");
            assert!(status.success(), "the mock agent must build");

            // The executable suffix is the platform's: a Windows build is
            // `acpilot-mock-agent.exe`, and a path without it would look like a
            // fixture that was never built.
            let path = debug.join(format!(
                "acpilot-mock-agent{}",
                std::env::consts::EXE_SUFFIX
            ));
            assert!(
                path.exists(),
                "the mock agent binary must exist after build"
            );
            path
        })
        .as_path()
}

/// A cross-process lock around the mock agent build.
struct BuildLock {
    path: PathBuf,
    file: Option<File>,
}

impl BuildLock {
    fn acquire(path: &Path) -> Self {
        let start = Instant::now();
        loop {
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(file) => {
                    return Self {
                        path: path.to_owned(),
                        file: Some(file),
                    };
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(path)
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age > Duration::from_secs(600));
                    if stale {
                        let _ = std::fs::remove_file(path);
                        continue;
                    }
                    assert!(
                        start.elapsed() < Duration::from_secs(600),
                        "timed out waiting for the mock agent build lock"
                    );
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(err) => panic!("cannot lock the mock agent build: {err}"),
            }
        }
    }
}

impl Drop for BuildLock {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}
