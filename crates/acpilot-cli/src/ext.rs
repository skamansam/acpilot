//! `acpilot ext` — the verbs that work without a daemon.
//!
//! Installing, verifying, and approving are filesystem operations. Routing them
//! through `acpilotd` would mean an editor cannot be repaired when its daemon is
//! the thing that is broken. Everything here calls the same library the daemon
//! will, so there is one implementation, not a CLI copy of it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use acpilot_extensions::Activation;
use acpilot_extensions::ThemeAppearance;
use acpilot_extensions::activation::{
    ACTIVATION_FILE, ProfileExtensions, config_root, profile_dir_in,
};
use acpilot_extensions::error::ExtensionError;
use acpilot_extensions::manifest::{validate_contribution_path, validate_segment};
use acpilot_extensions::store::{Store, StoreStatus, StoredExtension};
use acpilot_extensions::theme_import::{
    ImportedTheme, ThemeFormat, VscodeSources, from_tmtheme, from_vscode_with_sources, from_zed,
    id_segment, syntax_reference, theme_format, token_colors_reference, vscode_theme_entries,
};

/// Where the store and profiles live for one command.
#[derive(Debug, Clone)]
pub struct Paths {
    /// Extension store root.
    pub store_root: PathBuf,
    /// Acpilot config root. Profiles live under `<config>/profiles`.
    pub config_root: PathBuf,
}

impl Paths {
    /// Use explicit paths when given, the platform defaults otherwise.
    pub fn resolve(
        store: Option<PathBuf>,
        config: Option<PathBuf>,
    ) -> Result<Self, ExtensionError> {
        let store_root = match store {
            Some(path) => path,
            None => Store::default_root()?,
        };
        let config_root = match config {
            Some(path) => path,
            None => config_root()?,
        };
        Ok(Self {
            store_root,
            config_root,
        })
    }

    /// The store this command operates on.
    #[must_use]
    pub fn store(&self) -> Store {
        Store::new(self.store_root.clone())
    }

    /// One profile directory under this config root.
    pub fn profile(&self, name: &str) -> Result<PathBuf, ExtensionError> {
        profile_dir_in(&self.config_root, name)
    }
}

/// Link a checkout, returning what landed.
///
/// The store names the checkout instead of copying it, so the next reader loads the
/// checkout as the developer left it.
pub fn add(paths: &Paths, from: &Path) -> Result<StoredExtension, ExtensionError> {
    paths.store().link_from_dir(from)
}

/// Rehash every installed version. Returns whether all of them are ready, the
/// rows a `--json` caller wants, and the lines a terminal prints.
pub fn verify_all(
    paths: &Paths,
) -> Result<
    (
        bool,
        Vec<acpilot_proto::extension::ExtensionSummary>,
        Vec<String>,
    ),
    ExtensionError,
> {
    let scan = paths.store().scan()?;
    if scan.is_empty() {
        return Ok((true, Vec::new(), vec!["no extensions installed".to_owned()]));
    }

    let mut lines = Vec::new();
    let mut all_ready = true;
    let mut blocked = 0;
    for stored in &scan {
        match &stored.status {
            StoreStatus::Ready => lines.push(if stored.is_linked() {
                format!("ok      {} (linked)", stored.label())
            } else {
                format!("ok      {}", stored.label())
            }),
            StoreStatus::Blocked(reason) => {
                all_ready = false;
                blocked += 1;
                lines.push(format!("blocked {}: {reason}", stored.label()));
            }
        }
    }
    if blocked > 0 {
        lines.push(format!(
            "{blocked} of {} version{} blocked",
            scan.len(),
            if scan.len() == 1 { "" } else { "s" }
        ));
    }
    let rows = scan.iter().map(|stored| stored.summary(&[])).collect();
    Ok((all_ready, rows, lines))
}

/// Remove versions no profile activates. With `dry_run`, only report them.
pub fn prune(paths: &Paths, dry_run: bool) -> Result<Vec<(String, String)>, ExtensionError> {
    let keep = keep_set(paths)?;
    let store = paths.store();
    if dry_run {
        store.plan_prune(&keep)
    } else {
        store.prune(&keep)
    }
}

/// Approve an extension for one profile. Returns whether the file changed.
///
/// The profile has to be there already. An activation writes `extensions.toml`
/// into the profile directory, so a mistyped name used to make that directory
/// and report success while `profile ls` still listed nothing. A profile is a
/// directory holding `config.toml`, the file the launcher opens.
pub fn activate(paths: &Paths, profile: &str, id: &str) -> Result<bool, ExtensionError> {
    validate_segment("profile", profile)?;
    let directory = paths.profile(profile)?;
    if !directory.join(acpilot_profile::CONFIG_FILE).is_file() {
        return Err(ExtensionError::NotFound {
            what: format!("profile `{profile}`; create it with `acpilot profile new {profile}`"),
        });
    }
    let mut extensions = ProfileExtensions::open(paths.store(), directory)?;
    extensions.activate(id)
}

/// Withdraw approval from one profile. Returns whether the file changed.
pub fn deactivate(paths: &Paths, profile: &str, id: &str) -> Result<bool, ExtensionError> {
    validate_segment("profile", profile)?;
    let mut extensions = ProfileExtensions::open(paths.store(), paths.profile(profile)?)?;
    extensions.deactivate(id)
}

/// Explain how a preset resolves for one profile.
pub fn why(paths: &Paths, profile: &str, id: &str) -> Result<String, ExtensionError> {
    validate_segment("profile", profile)?;
    let extensions = ProfileExtensions::open(paths.store(), paths.profile(profile)?)?;
    let resolution = extensions.effective().map_err(first_error)?;
    let mut out = resolution
        .registry
        .explain(id)
        .ok_or_else(|| ExtensionError::NotFound {
            what: format!("a preset or agent named {id}"),
        })?;
    for stored in &resolution.blocked {
        out.push_str(&format!(
            "warning: {} is active but blocked; it is not contributing\n",
            stored.label()
        ));
    }
    for missing in &resolution.missing {
        out.push_str(&format!(
            "warning: {missing} is active but not installed; it is not contributing\n"
        ));
    }
    Ok(out)
}

/// What one import installed, for a terminal and for `--json`.
#[derive(Debug, Clone)]
pub struct ImportReport {
    /// Every theme id installed, in install order.
    pub ids: Vec<String>,
    /// Lines a terminal prints.
    pub lines: Vec<String>,
}

/// Convert a theme from another editor into a theme extension and install it.
///
/// The path may be one theme file or a folder. A file is read by its own
/// format, not by its name: a `<` opens a TextMate plist and a `{` a JSON theme.
/// A folder with a `package.json` is a VS Code package, read through its
/// `contributes.themes`. Any other folder is a set of theme files, which is the
/// shape of a Zed theme folder. Except for a syntax document another theme
/// names, every JSON and `.tmTheme` file under it imports by the format it
/// declares.
///
/// The files go to a temporary directory and are installed through the same
/// path as any other extension. An imported theme is checksummed and can be
/// blocked like anything else.
pub fn import_theme(
    paths: &Paths,
    from: &Path,
    id: &str,
    version: &str,
    activate: Option<&str>,
) -> Result<ImportReport, ExtensionError> {
    let (themes, mut lines) = if from.is_dir() {
        if from.join("package.json").is_file() {
            import_vscode_folder(paths, from, id, version)?
        } else {
            import_theme_set(paths, from, id, version)?
        }
    } else {
        import_theme_file(paths, from, id, version)?
    };
    let ids: Vec<String> = themes.iter().map(|theme| theme.id.clone()).collect();

    match activate {
        Some(profile) => {
            validate_segment("profile", profile)?;
            let mut extensions = ProfileExtensions::open(paths.store(), paths.profile(profile)?)?;
            for theme_id in &ids {
                extensions.activate(theme_id)?;
            }
            lines.push(if ids.len() == 1 {
                format!("activated {} in profile {profile}", ids[0])
            } else {
                format!("activated {} in profile {profile}", ids.join(", "))
            });
        }
        None if ids.len() == 1 => lines.push(format!(
            "approve it with `acpilot ext activate {} --profile <name>`",
            ids[0]
        )),
        None => lines.push(format!(
            "approve each with `acpilot ext activate <id> --profile <name>`; ids: {}",
            ids.join(", ")
        )),
    }

    Ok(ImportReport { ids, lines })
}

/// One theme file, converted and installed.
fn import_theme_file(
    paths: &Paths,
    from: &Path,
    id: &str,
    version: &str,
) -> Result<(Vec<ImportedTheme>, Vec<String>), ExtensionError> {
    let imported = convert_file(from, id, version)?;
    install_all(paths, &imported)
}

/// Convert one theme file without installing it.
///
/// A Zed family can hold more than one variant, so this returns every theme
/// the file produced rather than one. The caller installs them together with
/// the rest of a folder.
fn convert_file(
    from: &Path,
    id: &str,
    version: &str,
) -> Result<Vec<ImportedTheme>, ExtensionError> {
    let text = fs::read_to_string(from).map_err(|source| ExtensionError::Io {
        path: from.display().to_string(),
        source,
    })?;
    let format = match theme_format(&text) {
        Ok(format) => format,
        Err(message) => {
            return Err(ExtensionError::Import {
                path: from.display().to_string(),
                message,
            });
        }
    };
    let imported = match format {
        Some(ThemeFormat::TextMate) => vec![from_tmtheme(id, version, &text)?],
        Some(ThemeFormat::VsCode) => {
            let syntax = read_syntax_file(from, &text)?;
            vec![from_vscode_with_sources(
                id,
                version,
                &text,
                VscodeSources {
                    ui_theme: None,
                    syntax: syntax.as_deref(),
                },
            )?]
        }
        Some(ThemeFormat::Zed) => from_zed(id, version, &text)?,
        None => {
            return Err(ExtensionError::Import {
                path: from.display().to_string(),
                message: "expected a TextMate `.tmTheme` plist, a VS Code JSON theme, or a Zed \
                          theme JSON file"
                    .to_owned(),
            });
        }
    };
    Ok(imported)
}

/// Install every theme one source produced, in order.
fn install_all(
    paths: &Paths,
    themes: &[ImportedTheme],
) -> Result<(Vec<ImportedTheme>, Vec<String>), ExtensionError> {
    let mut lines = Vec::new();
    for theme in themes {
        let installed = install_theme(paths, theme)?;
        lines.extend(describe(&installed, theme));
    }
    Ok((themes.to_vec(), lines))
}

/// A VS Code theme folder, read through the `package.json` it carries.
///
/// One theme keeps the id the caller gave. Several themes are each installed
/// under `<id>.<label>`, because one extension id cannot name two themes. A
/// label becomes a lowercase id segment, and a collision is refused before
/// anything is written.
///
/// Each file is converted with the `uiTheme` the package names for it, so a
/// theme that omits its own `type` still lands on the right built-in.
fn import_vscode_folder(
    paths: &Paths,
    from: &Path,
    id: &str,
    version: &str,
) -> Result<(Vec<ImportedTheme>, Vec<String>), ExtensionError> {
    let package = from.join("package.json");
    let text = fs::read_to_string(&package).map_err(|source| ExtensionError::Io {
        path: package.display().to_string(),
        source,
    })?;
    let entries = vscode_theme_entries(&text)?;
    let single = entries.len() == 1;
    let declared: Vec<PathBuf> = entries.iter().map(|entry| from.join(&entry.path)).collect();

    let mut seen = BTreeSet::new();
    let mut themes = Vec::new();
    let mut lines = Vec::new();
    for entry in &entries {
        let theme_id = if single {
            id.to_owned()
        } else {
            format!("{id}.{}", id_segment(&entry.label))
        };
        if !seen.insert(theme_id.clone()) {
            return Err(ExtensionError::Import {
                path: package.display().to_string(),
                message: format!(
                    "two themes in this package both want the id {theme_id}; give them different labels"
                ),
            });
        }

        let theme_path = from.join(&entry.path);
        let text = fs::read_to_string(&theme_path).map_err(|source| ExtensionError::Io {
            path: theme_path.display().to_string(),
            source,
        })?;
        let syntax = read_syntax_file(&theme_path, &text)?;
        let theme = from_vscode_with_sources(
            &theme_id,
            version,
            &text,
            VscodeSources {
                ui_theme: entry.ui_theme.as_deref(),
                syntax: syntax.as_deref(),
            },
        )?;
        let installed = install_theme(paths, &theme)?;
        lines.extend(describe(&installed, &theme));
        themes.push(theme);
    }

    let mut used: BTreeSet<PathBuf> = declared.iter().map(|path| resolved(path)).collect();
    used.extend(named_syntax_files(&declared));
    let (theme_files, _) = theme_files(from)?;
    let skipped: Vec<PathBuf> = theme_files
        .into_iter()
        .filter(|path| !used.contains(&resolved(path)))
        .collect();
    lines.extend(package_skipped_lines(from, &skipped));

    Ok((themes, lines))
}

/// One warning per theme file a package folder holds and does not import.
///
/// A package names the themes it contributes, so a theme file it leaves out is
/// an undeclared theme, not a broken import. Naming it is still worth a line: a
/// theme that never installed cannot hide among the ones that did. The folder
/// also holds a README, a licence and an icon. Those are not themes, so no line
/// names them.
fn package_skipped_lines(from: &Path, skipped: &[PathBuf]) -> Vec<String> {
    skipped
        .iter()
        .map(|path| {
            let name = path.strip_prefix(from).unwrap_or(path);
            format!(
                "warning: skipped {}: a VS Code package imports the files its `contributes.themes` names",
                name.display()
            )
        })
        .collect()
}

/// A path with `.` and symlinks resolved, when the file is there.
///
/// The walk and a syntax reference can spell the same file two ways. This
/// compares what the file system says, not the strings.
fn resolved(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A folder of theme files, such as a Zed theme folder.
///
/// There is no package to name the files. Every JSON and `.tmTheme` file under
/// the folder is a theme, read by the format it declares. One exception: a
/// syntax document named by a theme in the same folder is part of that theme.
/// It neither installs alone nor reads as skipped. One file
/// keeps the id the caller gave. Several are each installed under
/// `<id>.<file name>`, because one extension id cannot name two themes. A
/// collision is refused before anything is written. Every other file is named in
/// a warning, so a theme that failed to import cannot hide among the ones that
/// did.
fn import_theme_set(
    paths: &Paths,
    from: &Path,
    id: &str,
    version: &str,
) -> Result<(Vec<ImportedTheme>, Vec<String>), ExtensionError> {
    let (files, skipped) = theme_files(from)?;
    if files.is_empty() {
        return Err(ExtensionError::Import {
            path: from.display().to_string(),
            message: "no theme files: a folder holds a `package.json` for a VS Code package, \
                      or JSON theme files of its own"
                .to_owned(),
        });
    }

    let named = named_syntax_files(&files);
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|file| !named.contains(&resolved(file)))
        .collect();
    if files.is_empty() {
        return Err(ExtensionError::Import {
            path: from.display().to_string(),
            message: "no theme files: every file in this folder is another theme's syntax \
                      document"
                .to_owned(),
        });
    }
    let single = files.len() == 1;

    let mut themes = Vec::new();
    for file in &files {
        let theme_id = if single {
            id.to_owned()
        } else {
            let stem = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            format!("{id}.{}", id_segment(stem))
        };
        themes.extend(convert_file(file, &theme_id, version)?);
    }

    let mut seen = BTreeSet::new();
    for theme in &themes {
        if !seen.insert(theme.id.clone()) {
            return Err(ExtensionError::Import {
                path: from.display().to_string(),
                message: format!(
                    "two themes in this folder both want the id {}; rename the files or import \
                     them one at a time",
                    theme.id
                ),
            });
        }
    }
    let (themes, mut lines) = install_all(paths, &themes)?;
    lines.extend(skipped_lines(from, &skipped));
    Ok((themes, lines))
}

/// One warning per file a folder import left out.
///
/// A silent skip reads as a theme that never imported. The path is shown
/// relative to the folder, because the absolute prefix would repeat on every
/// line and hide the part that differs.
fn skipped_lines(from: &Path, skipped: &[PathBuf]) -> Vec<String> {
    skipped
        .iter()
        .map(|path| {
            let name = path.strip_prefix(from).unwrap_or(path);
            format!(
                "warning: skipped {}: a folder imports JSON and .tmTheme theme files",
                name.display()
            )
        })
        .collect()
}

/// The syntax files a theme names, resolved.
///
/// VS Code lets `tokenColors` name a `.tmTheme` file, and a folder import can
/// meet that file on its own walk. It is part of the theme that named it, not a
/// second theme: it holds grammar scopes and no interface colours. A chain the
/// importer would refuse names nothing here, because importing the theme that
/// names it reports that failure.
fn named_syntax_files(themes: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut named = BTreeSet::new();
    for theme in themes {
        let Ok(text) = fs::read_to_string(theme) else {
            continue;
        };
        if !matches!(theme_format(&text), Ok(Some(ThemeFormat::VsCode))) {
            continue;
        }
        let Ok(Some(chain)) = syntax_chain(theme, &text) else {
            continue;
        };
        named.extend(
            chain
                .into_iter()
                .filter_map(|(path, _)| fs::canonicalize(path).ok()),
        );
    }
    named
}

/// Every theme file under a folder, in path order, and every file it leaves out.
///
/// Only real directories are walked, so a link that points back up the tree
/// cannot make this read forever. `package.json` is skipped by name: it
/// describes a package, and is not a theme even when it sits beside one. A
/// hidden entry is editor state or repository bookkeeping, so it is neither read
/// nor reported.
fn theme_files(from: &Path) -> Result<(Vec<PathBuf>, Vec<PathBuf>), ExtensionError> {
    let mut themes = Vec::new();
    let mut skipped = Vec::new();
    collect_theme_files(from, &mut themes, &mut skipped)?;
    themes.sort();
    skipped.sort();
    Ok((themes, skipped))
}

fn collect_theme_files(
    directory: &Path,
    themes: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<(), ExtensionError> {
    let entries = fs::read_dir(directory).map_err(|source| ExtensionError::Io {
        path: directory.display().to_string(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| ExtensionError::Io {
            path: directory.display().to_string(),
            source,
        })?;
        let path = entry.path();
        let hidden = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        let file_type = entry.file_type().map_err(|source| ExtensionError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if file_type.is_dir() {
            collect_theme_files(&path, themes, skipped)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let is_theme = path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("json") || extension.eq_ignore_ascii_case("tmtheme")
        });
        let is_package = path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("package.json"));
        if is_theme && !is_package {
            themes.push(path);
        } else {
            skipped.push(path);
        }
    }
    Ok(())
}

/// How many syntax files one theme may name in a chain.
///
/// Real themes nest one level, at most two. This limit is what a loop looks
/// like from the outside, and it bounds the reading rather than trusting it.
const MAX_SYNTAX_FILES: usize = 8;

/// The syntax document a VS Code theme names, read beside the theme file.
///
/// VS Code lets `tokenColors` be the rules themselves or the path of a file
/// that holds them. That file may name another in the same way. Each path is
/// resolved against the directory of the file that named it. A path that leaves
/// that directory is refused: a theme naming `../../id_rsa` is not asking for
/// its syntax colours.
///
/// A file that is absent, at any depth, comes back as `None`. A theme copied
/// out of its folder still imports its interface colours, and the importer says
/// what was inherited. A chain that loops or nests too deeply is refused by
/// name. No file is missing there, and importing half a theme would be a silent
/// surprise. The walk itself lives in `syntax_chain`.
fn read_syntax_file(theme_path: &Path, text: &str) -> Result<Option<String>, ExtensionError> {
    Ok(syntax_chain(theme_path, text)?.and_then(|mut chain| chain.pop().map(|(_, text)| text)))
}

/// The syntax files a theme names, in order, with the text of each.
///
/// A folder import needs the paths to tell a syntax file from a theme of its
/// own. The reader needs only the last one's text.
fn syntax_chain(
    theme_path: &Path,
    text: &str,
) -> Result<Option<Vec<(PathBuf, String)>>, ExtensionError> {
    let Some(reference) = token_colors_reference(text)? else {
        return Ok(None);
    };
    let mut directory = theme_path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut reference = reference;
    let mut seen = BTreeSet::new();
    let mut chain = Vec::new();

    for _ in 0..MAX_SYNTAX_FILES {
        validate_contribution_path(&reference)?;
        let path = directory.join(&reference);
        if !seen.insert(path.clone()) {
            return Err(ExtensionError::Import {
                path: path.display().to_string(),
                message: "this file is named twice in the syntax chain, which is a loop".to_owned(),
            });
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        let next = syntax_reference(&text);
        chain.push((path.clone(), text));
        let Some(next) = next else {
            return Ok(Some(chain));
        };
        directory = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        reference = next;
    }

    Err(ExtensionError::Import {
        path: theme_path.display().to_string(),
        message: format!(
            "the syntax files nest deeper than {MAX_SYNTAX_FILES}, which is what a loop looks like"
        ),
    })
}

/// Write one converted theme into the store.
fn install_theme(paths: &Paths, theme: &ImportedTheme) -> Result<StoredExtension, ExtensionError> {
    let staging = StagingSource::create()?;
    staging.write("extension.toml", &theme.manifest_toml)?;
    staging.write("theme.toml", &theme.theme_toml)?;
    let installed = paths.store().install_from_dir(staging.path())?;
    drop(staging);
    Ok(installed)
}

/// What a terminal says about one installed theme.
fn describe(installed: &StoredExtension, theme: &ImportedTheme) -> Vec<String> {
    let appearance = match theme.appearance {
        ThemeAppearance::Dark => "dark",
        ThemeAppearance::Light => "light",
    };
    let mut lines = vec![format!(
        "installed {} as a {appearance} theme ({})",
        installed.label(),
        installed.path.display()
    )];
    lines.extend(
        theme
            .warnings
            .iter()
            .map(|warning| format!("warning: {warning}")),
    );
    lines
}

/// A throwaway directory for files that are about to be installed.
struct StagingSource {
    path: PathBuf,
}

static STAGING: AtomicU32 = AtomicU32::new(0);

impl StagingSource {
    fn create() -> Result<Self, ExtensionError> {
        let n = STAGING.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("acpilot-import-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).map_err(|source| ExtensionError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), ExtensionError> {
        let path = self.path.join(name);
        fs::write(&path, contents).map_err(|source| ExtensionError::Io {
            path: path.display().to_string(),
            source,
        })
    }
}

impl Drop for StagingSource {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The newest ready version of every id any profile activates.
fn keep_set(paths: &Paths) -> Result<BTreeSet<(String, String)>, ExtensionError> {
    let store = paths.store();
    let scan = store.scan()?;
    let newest = store.newest_ready(&scan);

    let mut keep = BTreeSet::new();
    let profiles = paths.config_root.join("profiles");
    let entries = match fs::read_dir(&profiles) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(keep),
        Err(source) => {
            return Err(ExtensionError::Io {
                path: profiles.display().to_string(),
                source,
            });
        }
    };
    for entry in entries {
        let entry = entry.map_err(|source| ExtensionError::Io {
            path: profiles.display().to_string(),
            source,
        })?;
        if !entry.path().is_dir() {
            continue;
        }
        let activation = Activation::load(&entry.path().join(ACTIVATION_FILE))?;
        for id in &activation.active {
            if let Some(stored) = newest.get(id) {
                keep.insert((stored.id.clone(), stored.version.clone()));
            }
        }
    }
    Ok(keep)
}

fn first_error(errors: Vec<ExtensionError>) -> ExtensionError {
    errors
        .into_iter()
        .next()
        .unwrap_or_else(|| ExtensionError::NotFound {
            what: "a loadable extension set".to_owned(),
        })
}
