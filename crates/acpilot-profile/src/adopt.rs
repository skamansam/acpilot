//! The layout before profiles, and the verb that moves a machine onto the
//! profile layout.
//!
//! A build from before profiles kept the settings at the config root and the
//! state at the data root. Profiles moved the settings to
//! `<config>/profiles/<name>` and the state to `<data>/profiles/<name>`.
//! Nothing reads the old places any more, so an upgrade leaves yesterday's
//! conversations and policy where no command looks.
//!
//! Detection is a read: [`Layout::detect`] answers what a root holds and where
//! each piece belongs. Adoption is a verb a person runs: [`Layout::adopt`] moves
//! the pieces and never over a file the profile already has. A copy in both
//! places is a decision that belongs to the person who made it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::catalog::{ProfileId, ProfileRoots};

/// The profile a pre-profile layout becomes.
///
/// It is the name a launch already falls back to, so the adopted files are the
/// ones the next launch reads. A second name would need a marker to find it.
pub const ADOPTED_PROFILE: &str = "default";

/// The directory the pre-profile build wrote transcripts into, at the data root.
pub const SESSIONS_DIR: &str = "sessions";

/// The same directory under the name `v0.2.4` gave it.
///
/// That release shipped one day of `transcripts`, and the name changed in
/// `v0.2.5`. A machine that skipped a release can still hold the older name.
pub const TRANSCRIPTS_DIR: &str = "transcripts";

/// The tables of the root `config.toml` that belong to a profile now.
///
/// The root file is the global layer of the settings cascade, so a table here is
/// either global or left over. These three are the profile's: permission policy,
/// per-host identities and language servers.
pub const PROFILE_TABLES: &[&str] = &["policy", "hosts", "lsp"];

/// Whether the platform's own roots still hold the layout from before profiles.
///
/// A read. `acpilot doctor` names the files and `acpilot profile adopt` moves
/// them, so this answer never changes anything.
#[must_use]
pub fn present() -> bool {
    let Ok(id) = ProfileId::parse(ADOPTED_PROFILE) else {
        return false;
    };
    Layout::detect(
        &crate::config_dir(),
        &crate::data_dir(),
        ProfileRoots::for_id(&id),
    )
    .is_ok_and(|layout| layout.is_some())
}

/// One file in the old layout, and the file that replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Where the old layout put it.
    pub from: PathBuf,
    /// Where the profile keeps it.
    pub to: PathBuf,
}

/// What a pre-profile root holds, and where each piece goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The profile the files become.
    pub roots: ProfileRoots,
    /// The tables the root `config.toml` holds that the profile should set.
    pub tables: BTreeMap<String, toml::Value>,
    /// The database and the journal files beside it.
    ///
    /// One unit, because a write-ahead log moved away from its database is a
    /// journal applied to the wrong file. Either the whole unit moves or none of
    /// it does.
    pub database: Vec<Entry>,
    /// Single files to move.
    pub files: Vec<Entry>,
    /// Directories to move, one child at a time.
    pub directories: Vec<Entry>,
    /// Whether the transcripts came from the name `v0.2.4` used.
    pub old_transcripts: bool,
}

impl Layout {
    /// Read `config` and `data` and answer what the old layout left behind.
    ///
    /// `roots` is where the pieces belong, so a caller with `--config` and a
    /// caller with the platform's own roots share one decision. `Ok(None)` is an
    /// ordinary machine: nothing sits at the roots that a profile should own.
    ///
    /// # Errors
    ///
    /// The root `config.toml` cannot be read or is not TOML. A file that exists
    /// and does not parse is a decision a person has to make, not one to skip
    /// silently.
    pub fn detect(
        config: &Path,
        data: &Path,
        roots: ProfileRoots,
    ) -> Result<Option<Self>, AdoptError> {
        let database = database_entries(data, &roots);
        let mut files = Vec::new();
        let manifest = config.join(acpilot_agent::MANIFEST_FILE);
        if manifest.is_file() {
            files.push(Entry {
                from: manifest,
                to: roots.config.join(acpilot_agent::MANIFEST_FILE),
            });
        }

        let mut directories = Vec::new();
        let mut old_transcripts = false;
        for name in [SESSIONS_DIR, TRANSCRIPTS_DIR] {
            let from = data.join(name);
            if !from.is_dir() || !is_populated(&from) {
                continue;
            }
            old_transcripts |= name == TRANSCRIPTS_DIR;
            directories.push(Entry {
                from,
                to: roots.sessions_dir(),
            });
        }

        // A table the profile sets is not work left to do. A second run after an
        // adoption therefore finds nothing, though the root file keeps its copy.
        let set = profile_tables(&roots.config_file())?;
        let mut tables = root_tables(config)?;
        tables.retain(|key, _| !set.contains_key(key));
        if database.is_empty() && files.is_empty() && directories.is_empty() && tables.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            roots,
            tables,
            database,
            files,
            directories,
            old_transcripts,
        }))
    }

    /// Whether the plan would do nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.database.is_empty()
            && self.files.is_empty()
            && self.directories.is_empty()
            && self.tables.is_empty()
    }

    /// Move the plan into the profile.
    ///
    /// A file the profile already has stays where it is, and so does the root
    /// copy: replacing one would lose the newer of the two. The settings file is
    /// created when the profile has none, because a profile without a
    /// `config.toml` is not a profile this crate opens.
    ///
    /// # Errors
    ///
    /// A directory, a move or a write failed, or the profile's settings file is
    /// not TOML. The message names the path, and a failure part way through
    /// leaves the pieces it already moved in the profile.
    pub fn adopt(&self) -> Result<Adopted, AdoptError> {
        self.roots.create().map_err(|source| AdoptError::Write {
            path: self.roots.config.clone(),
            source,
        })?;
        let mut adopted = Adopted::default();

        // One conflict keeps the whole unit: a main file the profile has and a
        // journal it does not are two halves of one database.
        if self.database.iter().any(|entry| entry.to.exists()) {
            adopted.kept.extend(self.database.iter().cloned());
        } else {
            for entry in &self.database {
                if entry.from.exists() {
                    move_entry(entry, &mut adopted)?;
                }
            }
        }
        for entry in &self.files {
            if entry.to.exists() {
                adopted.kept.push(entry.clone());
                continue;
            }
            if !entry.from.exists() {
                continue;
            }
            move_entry(entry, &mut adopted)?;
        }

        for entry in &self.directories {
            // The profile may have no partition of this directory yet: a profile
            // a launch made holds a database and nothing else.
            fs::create_dir_all(&entry.to).map_err(|source| AdoptError::Write {
                path: entry.to.clone(),
                source,
            })?;
            let children = fs::read_dir(&entry.from).map_err(|source| AdoptError::Read {
                path: entry.from.clone(),
                source,
            })?;
            let mut children: Vec<PathBuf> = children
                .filter_map(Result::ok)
                .map(|child| child.path())
                .collect();
            children.sort();
            for from in children {
                let Some(name) = from.file_name() else {
                    continue;
                };
                let to = entry.to.join(name);
                if to.exists() {
                    adopted.kept.push(Entry {
                        from: from.clone(),
                        to,
                    });
                    continue;
                }
                move_entry(&Entry { from, to }, &mut adopted)?;
            }
        }

        adopted.carried = write_tables(&self.roots.config_file(), &self.tables)?;
        adopted.without_rows = self.old_transcripts && self.database.is_empty();
        Ok(adopted)
    }
}

/// What [`Layout::adopt`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Adopted {
    /// Files and session directories now in the profile.
    pub moved: Vec<Entry>,
    /// Pieces the profile already had, left at the root.
    pub kept: Vec<Entry>,
    /// Settings tables written into the profile's `config.toml`.
    pub carried: Vec<String>,
    /// Whether transcripts arrived from a build that kept no database rows.
    ///
    /// `v0.2.4` wrote transcripts and no records, so the files survive and no
    /// listing can name them until something reads them again.
    pub without_rows: bool,
}

/// Why a layout could not be read or adopted.
#[derive(Debug, Error)]
pub enum AdoptError {
    /// A directory could not be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// The path that failed.
        path: PathBuf,
        /// The read failure.
        source: io::Error,
    },

    /// The root `config.toml` exists and is not TOML.
    #[error("{} is not usable TOML: {message}", path.display())]
    Config {
        /// The file that failed.
        path: PathBuf,
        /// TOML's message, which names the line.
        message: String,
    },

    /// A move failed.
    #[error("cannot move {} to {}: {source}", from.display(), to.display())]
    Move {
        /// Where the file was.
        from: PathBuf,
        /// Where it was going.
        to: PathBuf,
        /// The rename failure.
        source: io::Error,
    },

    /// A directory or a file could not be written.
    #[error("cannot write {}: {source}", path.display())]
    Write {
        /// The path that failed.
        path: PathBuf,
        /// The write failure.
        source: io::Error,
    },
}

fn move_entry(entry: &Entry, adopted: &mut Adopted) -> Result<(), AdoptError> {
    fs::rename(&entry.from, &entry.to).map_err(|source| AdoptError::Move {
        from: entry.from.clone(),
        to: entry.to.clone(),
        source,
    })?;
    adopted.moved.push(entry.clone());
    Ok(())
}

/// The database at the data root, with its journal.
///
/// `profile.sqlite` is the name the state root used after `acpilot.db`, so it
/// wins when a machine holds both. The journal and the shared-memory file are
/// part of the same database and travel with it.
fn database_entries(data: &Path, roots: &ProfileRoots) -> Vec<Entry> {
    let source = [acpilot_store::FILE_NAME, acpilot_store::LEGACY_FILE_NAME]
        .iter()
        .map(|name| data.join(name))
        .find(|path| path.is_file());
    let Some(source) = source else {
        return Vec::new();
    };
    let target = roots.database_path();
    ["", "-wal", "-shm"]
        .iter()
        .map(|suffix| Entry {
            from: with_suffix(&source, suffix),
            to: with_suffix(&target, suffix),
        })
        .filter(|entry| entry.from.is_file())
        .collect()
}

/// The profile tables the root `config.toml` sets.
fn root_tables(config: &Path) -> Result<BTreeMap<String, toml::Value>, AdoptError> {
    profile_tables(&config.join(crate::CONFIG_FILE))
}

/// The profile tables one settings file sets.
fn profile_tables(path: &Path) -> Result<BTreeMap<String, toml::Value>, AdoptError> {
    let path = path.to_path_buf();
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(source) => return Err(AdoptError::Read { path, source }),
    };
    let document: toml::Value = toml::from_str(&text).map_err(|error| AdoptError::Config {
        path: path.clone(),
        message: error.to_string(),
    })?;
    let Some(table) = document.as_table() else {
        return Ok(BTreeMap::new());
    };
    Ok(PROFILE_TABLES
        .iter()
        .filter_map(|key| {
            table
                .get(*key)
                .map(|value| ((*key).to_owned(), value.clone()))
        })
        .collect())
}

/// Write the profile tables into `path`, creating the file when the profile has
/// none.
///
/// The new text goes to a sibling first, and a rename replaces the settings. A
/// write that fails part way through therefore leaves the profile's old settings
/// readable, which matters because a launch parses them.
fn write_tables(
    path: &Path,
    tables: &BTreeMap<String, toml::Value>,
) -> Result<Vec<String>, AdoptError> {
    let existed = path.exists();
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(AdoptError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let mut document: toml::Value = if text.trim().is_empty() {
        toml::Value::Table(toml::map::Map::new())
    } else {
        toml::from_str(&text).map_err(|error| AdoptError::Config {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?
    };
    let Some(table) = document.as_table_mut() else {
        return Err(AdoptError::Config {
            path: path.to_path_buf(),
            message: "the file is not a table".to_owned(),
        });
    };

    let mut carried = Vec::new();
    for (key, value) in tables {
        if table.contains_key(key) {
            continue;
        }
        table.insert(key.clone(), value.clone());
        carried.push(key.clone());
    }
    if !existed {
        table.insert(
            "schema_version".to_owned(),
            toml::Value::Integer(i64::from(crate::catalog::REGISTRY_SCHEMA)),
        );
    }
    if !existed || !carried.is_empty() {
        let written = toml::to_string_pretty(&document).map_err(|error| AdoptError::Config {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        replace_file(path, &written)?;
    }
    Ok(carried)
}

/// Write `text` beside `path`, then rename it over `path`.
fn replace_file(path: &Path, text: &str) -> Result<(), AdoptError> {
    let temporary = with_suffix(path, ".adopt");
    fs::write(&temporary, text).map_err(|source| AdoptError::Write {
        path: temporary.clone(),
        source,
    })?;
    fs::rename(&temporary, path).map_err(|source| {
        let _ = fs::remove_file(&temporary);
        AdoptError::Write {
            path: path.to_path_buf(),
            source,
        }
    })
}

fn is_populated(directory: &Path) -> bool {
    fs::read_dir(directory).is_ok_and(|mut entries| entries.next().is_some())
}

/// `path` with `suffix` appended, the way SQLite names its journal.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ProfileId;

    fn id(name: &str) -> ProfileId {
        ProfileId::parse(name).expect("a valid profile name")
    }

    /// A home with one profile's roots, which is also the two global roots.
    fn home() -> (tempfile::TempDir, PathBuf, PathBuf, ProfileRoots) {
        let directory = tempfile::tempdir().expect("temp dir");
        let home = directory.path().to_path_buf();
        let roots = ProfileRoots::under(&home, &id(ADOPTED_PROFILE));
        (directory, home.clone(), home, roots)
    }

    fn pre_profile(home: &Path) {
        fs::write(
            home.join(crate::CONFIG_FILE),
            "schema_version = 1\n\n[policy]\nmode = \"ask\"\n\n[preferences]\ntab_width = 2\n",
        )
        .expect("root config");
        fs::write(home.join(acpilot_agent::MANIFEST_FILE), "version = 1\n").expect("manifest");
        fs::write(home.join(acpilot_store::LEGACY_FILE_NAME), "db").expect("database");
        fs::write(home.join("acpilot.db-wal"), "wal").expect("journal");
        let session = home.join(SESSIONS_DIR).join("s1");
        fs::create_dir_all(&session).expect("session");
        fs::write(session.join("session.jsonl"), "{}\n").expect("transcript");
    }

    #[test]
    fn a_machine_without_the_old_layout_has_nothing_to_adopt() {
        let (_directory, config, data, roots) = home();
        fs::write(config.join(crate::CONFIG_FILE), "schema_version = 1\n").expect("config");
        let layout = Layout::detect(&config, &data, roots).expect("detect");
        assert!(layout.is_none(), "a fresh root is not a pre-profile one");
    }

    #[test]
    fn the_old_layout_moves_into_the_default_profile() {
        let (_directory, config, data, roots) = home();
        pre_profile(&config);

        let layout = Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("the old layout is there");
        assert!(!layout.is_empty());
        assert_eq!(layout.tables.keys().collect::<Vec<_>>(), ["policy"]);

        let adopted = layout.adopt().expect("adopt");
        assert_eq!(
            adopted.moved.len(),
            4,
            "the database, its journal, the manifest and one session"
        );
        assert!(adopted.kept.is_empty());
        assert_eq!(adopted.carried, ["policy"]);
        assert!(!adopted.without_rows);

        assert_eq!(
            fs::read_to_string(roots.database_path()).expect("the database"),
            "db"
        );
        assert_eq!(
            fs::read_to_string(with_suffix(&roots.database_path(), "-wal")).expect("the journal"),
            "wal"
        );
        assert!(
            roots.config.join(acpilot_agent::MANIFEST_FILE).is_file(),
            "the manifest followed its profile"
        );
        assert!(
            roots
                .sessions_dir()
                .join("s1")
                .join("session.jsonl")
                .is_file(),
            "the transcript followed its profile"
        );
        assert!(!config.join(acpilot_store::LEGACY_FILE_NAME).exists());

        let settings = fs::read_to_string(roots.config_file()).expect("the profile settings");
        assert!(settings.contains("[policy]"), "{settings}");
        assert!(settings.contains("schema_version = 1"), "{settings}");
        assert!(
            !settings.contains("[preferences]"),
            "a global table stays global: {settings}"
        );
        assert!(
            !with_suffix(&roots.config_file(), ".adopt").exists(),
            "the staged write leaves no file behind"
        );
    }

    #[test]
    fn a_second_run_finds_nothing_and_moves_nothing() {
        let (_directory, config, data, roots) = home();
        pre_profile(&config);
        Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("the old layout")
            .adopt()
            .expect("adopt");

        let layout = Layout::detect(&config, &data, roots).expect("detect again");
        assert!(layout.is_none(), "nothing is left at the roots");
    }

    #[test]
    fn a_file_the_profile_already_has_is_kept_at_the_root() {
        let (_directory, config, data, roots) = home();
        pre_profile(&config);
        roots.create().expect("the profile exists");
        fs::write(roots.database_path(), "newer").expect("the profile's database");
        fs::write(
            roots.config_file(),
            "schema_version = 1\n\n[policy]\nmode = \"deny\"\n",
        )
        .expect("the profile's settings");

        let layout = Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("the old layout");
        assert!(
            layout.tables.is_empty(),
            "a table the profile sets is not work to do"
        );
        let adopted = layout.adopt().expect("adopt");

        assert_eq!(
            fs::read_to_string(roots.database_path()).expect("the database"),
            "newer",
            "the profile's database is not replaced"
        );
        assert!(
            config.join(acpilot_store::LEGACY_FILE_NAME).is_file(),
            "the root copy stays for a person to decide about"
        );
        assert!(
            !with_suffix(&roots.database_path(), "-wal").exists(),
            "the journal stays with the database it belongs to"
        );
        assert!(
            config.join("acpilot.db-wal").is_file(),
            "the journal is not split off from its database"
        );
        assert!(adopted.carried.is_empty());
        assert!(
            fs::read_to_string(roots.config_file())
                .expect("settings")
                .contains("deny"),
            "the profile's own policy wins"
        );
    }

    #[test]
    fn a_session_the_profile_already_has_is_kept_at_the_root() {
        let (_directory, config, data, roots) = home();
        pre_profile(&config);
        let theirs = roots.sessions_dir().join("s1");
        fs::create_dir_all(&theirs).expect("the profile's session");
        fs::write(theirs.join("session.jsonl"), "theirs\n").expect("their transcript");

        let adopted = Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("the old layout")
            .adopt()
            .expect("adopt");

        assert_eq!(adopted.kept.len(), 1, "the one session id in both places");
        assert_eq!(
            fs::read_to_string(theirs.join("session.jsonl")).expect("theirs"),
            "theirs\n"
        );
    }

    #[test]
    fn the_newer_database_name_wins_when_a_root_holds_both() {
        let (_directory, config, data, roots) = home();
        fs::write(config.join(crate::CONFIG_FILE), "schema_version = 1\n").expect("config");
        fs::write(data.join(acpilot_store::LEGACY_FILE_NAME), "old").expect("the old name");
        fs::write(data.join(acpilot_store::FILE_NAME), "new").expect("the new name");

        let layout = Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("a database at the root");
        assert_eq!(layout.database.len(), 1, "the main file");
        assert_eq!(
            layout.database[0].from,
            data.join(acpilot_store::FILE_NAME),
            "`profile.sqlite` is the later name"
        );

        layout.adopt().expect("adopt");
        assert_eq!(
            fs::read_to_string(roots.database_path()).expect("the profile's database"),
            "new"
        );
        assert!(
            data.join(acpilot_store::LEGACY_FILE_NAME).is_file(),
            "the older name stays for a person to decide about"
        );
    }

    #[test]
    fn the_old_transcripts_name_is_adopted_and_says_it_has_no_rows() {
        let (_directory, config, data, roots) = home();
        fs::write(config.join(crate::CONFIG_FILE), "schema_version = 1\n").expect("config");
        let session = data.join(TRANSCRIPTS_DIR).join("s1");
        fs::create_dir_all(&session).expect("the 0.2.4 transcript");
        fs::write(session.join("session.jsonl"), "{}\n").expect("transcript");

        let layout = Layout::detect(&config, &data, roots.clone())
            .expect("detect")
            .expect("the old layout");
        assert!(layout.old_transcripts);

        let adopted = layout.adopt().expect("adopt");
        assert!(adopted.without_rows, "one day of 0.2.4 kept no rows");
        assert!(
            roots
                .sessions_dir()
                .join("s1")
                .join("session.jsonl")
                .is_file(),
            "the transcript is in the profile"
        );
    }

    #[test]
    fn a_root_config_that_does_not_parse_is_named() {
        let (_directory, config, data, roots) = home();
        fs::write(config.join(crate::CONFIG_FILE), "not = [ toml").expect("broken config");
        let error = Layout::detect(&config, &data, roots).expect_err("a broken root is an error");
        assert!(
            error.to_string().contains(crate::CONFIG_FILE),
            "the message names the file: {error}"
        );
    }
}
