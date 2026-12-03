//! How this copy of Acpilot was installed, and who may therefore replace it.
//!
//! Every method except a bare binary drop leaves `install.json` beside the program or
//! under a shared prefix saying which method it was (ADR 0010). The marker is shipped by
//! the package rather than written by the program: the installations that matter are the
//! ones a package manager owns, and a binary cannot tell that from its own directory.
//!
//! Nothing here decides whether an update happens. It decides *who is asked*: a package
//! manager's files are the package manager's, so the answer there is a command; a tarball
//! or a `cargo install` is somebody's own copy, so the answer is bytes to download.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file an installation leaves behind.
pub const MARKER: &str = "install.json";

/// Who may replace the binary an installation put here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Replaces {
    /// A package manager owns the files; it is asked, not bypassed.
    #[serde(rename = "package-manager")]
    PackageManager,
    /// The running user may download a release and replace the binary in place.
    #[serde(rename = "self")]
    SelfOwned,
    /// Nobody knows how this copy arrived, so nobody touches it.
    #[serde(rename = "nobody")]
    Nobody,
}

/// A marker file, as the installation wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Install {
    /// How it was installed: `apt`, `brew`, `cargo`, `script`, …
    pub method: String,
    /// The version the installer put there, when it said.
    #[serde(default)]
    pub version: Option<String>,
}

impl Install {
    /// Who may replace this installation's binary.
    #[must_use]
    pub fn replaces(&self) -> Replaces {
        replaces(&self.method)
    }

    /// The command that reconciles a version, for the methods somebody else owns.
    ///
    /// `None` means the installation is the program's own to replace; a command for an
    /// unknown method would be a guess about somebody else's filesystem.
    #[must_use]
    pub fn update_command(&self) -> Option<&'static str> {
        match self.method.as_str() {
            "apt" => Some("sudo apt install --only-upgrade acpilot"),
            "dnf" => Some("sudo dnf upgrade acpilot"),
            "pacman" => Some("sudo pacman -Syu acpilot"),
            "brew" => Some("brew upgrade acpilot"),
            "msi" => Some("winget upgrade acpilot"),
            _ => None,
        }
    }
}

/// Which methods a package manager owns, and which the program may replace itself.
///
/// An unknown method is [`Replaces::Nobody`] rather than a benefit of the doubt: the
/// failure of guessing wrong is a binary rewritten behind a package manager's back.
#[must_use]
pub fn replaces(method: &str) -> Replaces {
    match method {
        "apt" | "dnf" | "pacman" | "brew" | "msi" => Replaces::PackageManager,
        "script" | "tarball" | "appimage" | "cargo" => Replaces::SelfOwned,
        _ => Replaces::Nobody,
    }
}

/// The installation `exe` came from, if it left a marker where this looks.
///
/// Order matters and is the ADR's: beside the program first (a tarball, an AppImage, a
/// `cargo install`), then the shared prefixes a system package uses, then per-user state.
/// The first marker wins; two markers is two installations disagreeing about one binary,
/// and merging them is how a daemon edits a file `dpkg` will overwrite on the next
/// upgrade.
#[must_use]
pub fn install_of(exe: &Path) -> Option<Install> {
    install_at(exe).map(|(_, install)| install)
}

/// The same, with the file the answer came from.
///
/// An update has to write the version it installed back into the marker that decided
/// it might: that file, and not a second one beside the program, is the installation
/// this copy already has.
#[must_use]
pub fn install_at(exe: &Path) -> Option<(PathBuf, Install)> {
    install_at_with(exe, &Roots::system())
}

/// The same, searching only the roots the caller names.
///
/// A test binary sits in `target/debug/deps/`, but the machine under it may hold
/// an installation of acpilot in `/usr/share` or the user's data directory. The
/// production search is right to find that — a shell installer puts the marker
/// there and the binary elsewhere — and a test that means "this path has no
/// installation" has to be able to say so without lying about the machine.
#[must_use]
pub fn install_at_with(exe: &Path, roots: &Roots) -> Option<(PathBuf, Install)> {
    markers_with(exe, roots)
        .into_iter()
        .find_map(|path| read(path.clone()).map(|install| (path, install)))
}

/// The places an installation may have left a marker, beyond the program itself.
///
/// Separated from [`markers`] so the machine-wide answer and the answer about one
/// directory are two questions. [`Roots::system`] is ADR 0010's list;
/// [`Roots::beside`] is what a test or an embedded caller means when it asks about
/// a binary it just wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// Shared prefixes a system package writes under, in order.
    pub shared: Vec<PathBuf>,
    /// The per-user state directory that holds a marker, when there is one.
    pub state: Option<PathBuf>,
}

impl Roots {
    /// The machine-wide places ADR 0010 names.
    #[must_use]
    pub fn system() -> Self {
        Self {
            shared: vec![
                PathBuf::from("/usr/local/share/acpilot"),
                PathBuf::from("/usr/share/acpilot"),
            ],
            state: user_state(),
        }
    }

    /// Only the directory the program is in.
    #[must_use]
    pub fn beside() -> Self {
        Self::default()
    }
}

/// The places [`install_at`] looks, in order.
#[must_use]
pub fn markers(exe: &Path) -> Vec<PathBuf> {
    markers_with(exe, &Roots::system())
}

/// The places [`install_at_with`] looks, in order: beside the program first, then
/// the caller's shared prefixes, then its per-user state.
#[must_use]
pub fn markers_with(exe: &Path, roots: &Roots) -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Some(directory) = exe.parent() {
        places.push(directory.join(MARKER));
    }
    places.extend(roots.shared.iter().map(|prefix| prefix.join(MARKER)));
    if let Some(state) = &roots.state {
        places.push(state.join(MARKER));
    }
    places
}

/// `$XDG_DATA_HOME/acpilot`, else `~/.local/share/acpilot`.
fn user_state() -> Option<PathBuf> {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(data).join("acpilot"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share").join("acpilot"))
}

/// One marker, or nothing when it is absent or does not parse.
///
/// A broken marker is not an error to report at startup: the answer it would have given
/// is "unknown", and that is the answer its absence gives too.
fn read(path: PathBuf) -> Option<Install> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Install, Replaces, Roots, install_at_with, replaces};

    fn write_marker(directory: &Path, body: &str) -> PathBuf {
        let marker = directory.join(super::MARKER);
        std::fs::write(&marker, body).expect("the marker is written");
        marker
    }

    /// The answer about one directory, not about the machine running the test.
    fn beside(exe: &Path) -> Option<Install> {
        install_at_with(exe, &Roots::beside()).map(|(_, install)| install)
    }

    #[test]
    fn a_marker_beside_the_program_is_the_installation() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_marker(
            directory.path(),
            r#"{ "method": "cargo", "version": "0.4.0" }"#,
        );
        let exe = directory.path().join("acpilotd");
        let install = beside(&exe).expect("the marker is found");
        assert_eq!(install.method, "cargo");
        assert_eq!(install.version.as_deref(), Some("0.4.0"));
        assert_eq!(install.replaces(), Replaces::SelfOwned);
        assert_eq!(install.update_command(), None, "it replaces itself");
    }

    #[test]
    fn a_package_manager_is_the_one_asked() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_marker(directory.path(), r#"{ "method": "apt" }"#);
        let install = beside(&directory.path().join("acpilot")).expect("the marker");
        assert_eq!(install.replaces(), Replaces::PackageManager);
        assert_eq!(
            install.update_command(),
            Some("sudo apt install --only-upgrade acpilot")
        );
    }

    #[test]
    fn a_method_nobody_recognises_is_nobody_s_to_replace() {
        assert_eq!(replaces("snap"), Replaces::Nobody);
        assert_eq!(replaces(""), Replaces::Nobody);
        let unknown = Install {
            method: "snap".to_owned(),
            version: None,
        };
        assert_eq!(unknown.update_command(), None);
    }

    #[test]
    fn every_documented_method_is_in_the_table() {
        for method in ["apt", "dnf", "pacman", "brew", "msi"] {
            assert_eq!(replaces(method), Replaces::PackageManager, "{method}");
        }
        for method in ["script", "tarball", "appimage", "cargo"] {
            assert_eq!(replaces(method), Replaces::SelfOwned, "{method}");
        }
    }

    #[test]
    fn the_marker_is_named_where_it_was_found() {
        let directory = tempfile::tempdir().expect("temp dir");
        let marker = write_marker(directory.path(), r#"{ "method": "script" }"#);
        let (path, install) =
            super::install_at_with(&directory.path().join("acpilot"), &Roots::beside())
                .expect("the marker");
        assert_eq!(path, marker);
        assert_eq!(install.method, "script");
    }

    #[test]
    fn no_marker_and_a_broken_marker_both_answer_nothing() {
        let directory = tempfile::tempdir().expect("temp dir");
        let exe = directory.path().join("acpilotd");
        // Beside the program only: the machine this test runs on may have a real
        // installation, and the question is what this directory says.
        assert_eq!(beside(&exe), None, "nothing has been written yet");
        write_marker(directory.path(), "{ not json");
        assert_eq!(beside(&exe), None, "a broken marker is not an answer");
    }
}
