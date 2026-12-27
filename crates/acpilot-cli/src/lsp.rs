//! `acpilot lsp` — the signed catalog and the explicit installer (ADR 0014).
//!
//! The catalog and the verified downloader live in `acpilot-lsp::install`, so
//! the CLI and the daemon share one implementation. This module is the command
//! surface: search, install, list and remove.

use std::path::PathBuf;

use acpilot_lsp::install::{self, Installed};

use crate::cli::LspCommand;

/// Run one `acpilot lsp` verb.
pub fn run(command: LspCommand) -> u8 {
    match command {
        LspCommand::Search { query } => search(query.as_deref()),
        LspCommand::Install { id, version } => install(&id, version.as_deref()),
        LspCommand::List => list(),
        LspCommand::Remove { id } => remove(&id),
    }
}

/// Run one future on a private current-thread runtime.
fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the language-server catalog");
    runtime.block_on(future)
}

/// Print the servers that match `query`.
fn search(query: Option<&str>) -> u8 {
    let catalog = match block_on(install::fetch_catalog()) {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("acpilot lsp search: {error}");
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let needle = query.unwrap_or("").to_ascii_lowercase();
    let mut found = 0;
    for server in &catalog.servers {
        let matches = needle.is_empty()
            || server.id.to_ascii_lowercase().contains(&needle)
            || server.name.to_ascii_lowercase().contains(&needle)
            || server
                .languages
                .iter()
                .any(|language| language.to_ascii_lowercase().contains(&needle));
        if !matches {
            continue;
        }
        found += 1;
        let version = server
            .versions
            .last()
            .map_or("no build", |version| version.version.as_str());
        let fetch = if server.redistributable {
            "installable"
        } else {
            "no redistribution; bring your own"
        };
        println!(
            "{}  {} — {} [{}] {} ({version})",
            server.id,
            server.name,
            server.languages.join(", "),
            server.license,
            fetch
        );
    }
    if found == 0 {
        println!("no server matches {needle:?}");
    }
    acpilot_core::error::exit::SUCCESS
}

/// Install one server version for this machine.
fn install(id: &str, version: Option<&str>) -> u8 {
    let catalog = match block_on(install::fetch_catalog()) {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("acpilot lsp install: {error}");
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let server = match catalog.servers.iter().find(|server| server.id == id) {
        Some(server) => server,
        None => {
            eprintln!(
                "acpilot lsp install: no `{id}` in the catalog; `acpilot lsp search` lists ids"
            );
            return acpilot_core::error::exit::NOT_FOUND;
        }
    };
    if !server.redistributable {
        eprintln!(
            "acpilot lsp install: {} is {} and its licence does not permit redistribution; \
             install it with the project's own package manager",
            server.name, server.license
        );
        return acpilot_core::error::exit::FAILURE;
    }
    let triple = match install::target_triple() {
        Some(triple) => triple,
        None => {
            eprintln!(
                "acpilot lsp install: this build has no target triple for {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let selected = version.map_or_else(
        || server.versions.last(),
        |wanted| {
            server
                .versions
                .iter()
                .find(|version| version.version == wanted)
        },
    );
    let Some(version) = selected else {
        eprintln!(
            "acpilot lsp install: {} has no {} build",
            server.id,
            version.unwrap_or("published")
        );
        return acpilot_core::error::exit::NOT_FOUND;
    };
    let Some(artifact) = version.targets.get(triple) else {
        eprintln!(
            "acpilot lsp install: {} {} does not publish a {triple} build",
            server.id, version.version
        );
        return acpilot_core::error::exit::FAILURE;
    };
    println!(
        "installing {} {} for {triple} ({}, {:.1} MiB)",
        server.name,
        version.version,
        server.license,
        artifact.size as f64 / (1024.0 * 1024.0)
    );
    let root = match install_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("acpilot lsp install: {error}");
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let requested = version.version.as_str();
    match block_on(install::install_from_catalog(
        &root,
        &catalog,
        id,
        Some(requested),
    )) {
        Ok(installed) => {
            println!("installed {} {}", installed.id, installed.version);
            println!("{}", installed.executable);
            println!(
                "the daemon prefers this over `PATH`; remove it with `acpilot lsp remove {}`",
                installed.id
            );
            acpilot_core::error::exit::SUCCESS
        }
        Err(error) => {
            eprintln!("acpilot lsp install: {error}");
            acpilot_core::error::exit::FAILURE
        }
    }
}

/// The directory managed installs live under: `<data>/lsp`.
fn install_root() -> Result<PathBuf, String> {
    let root = acpilot_profile::data_dir().join("lsp");
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    Ok(root)
}

/// Print every managed install.
fn list() -> u8 {
    let root = match install_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("acpilot lsp list: {error}");
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let mut rows = Vec::new();
    if let Ok(servers) = std::fs::read_dir(&root) {
        for server in servers.flatten() {
            if !server.path().is_dir() {
                continue;
            }
            if let Ok(versions) = std::fs::read_dir(server.path()) {
                for version in versions.flatten() {
                    if let Ok(targets) = std::fs::read_dir(version.path()) {
                        for target in targets.flatten() {
                            let manifest = target.path().join("install.json");
                            if let Ok(text) = std::fs::read_to_string(&manifest)
                                && let Ok(installed) = serde_json::from_str::<Installed>(&text)
                            {
                                rows.push((installed, target.path()));
                            }
                        }
                    }
                }
            }
        }
    }
    rows.sort_by(|left, right| {
        left.0
            .id
            .cmp(&right.0.id)
            .then_with(|| left.0.version.cmp(&right.0.version))
    });
    if rows.is_empty() {
        println!("no managed language servers; `acpilot lsp search` lists the catalog");
        return acpilot_core::error::exit::SUCCESS;
    }
    for (installed, directory) in rows {
        println!(
            "{} {} ({}, {})",
            installed.id,
            installed.version,
            installed.target,
            directory.display()
        );
        println!("  {}", installed.executable);
        println!("  languages: {}", installed.languages.join(", "));
    }
    acpilot_core::error::exit::SUCCESS
}

/// Remove every version of one managed server.
fn remove(id: &str) -> u8 {
    if !install::valid_id(id) {
        eprintln!("acpilot lsp remove: `{id}` is not a catalog id");
        return acpilot_core::error::exit::USAGE;
    }
    let root = match install_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("acpilot lsp remove: {error}");
            return acpilot_core::error::exit::FAILURE;
        }
    };
    let directory = root.join(id);
    if !directory.exists() {
        eprintln!("acpilot lsp remove: {id} is not installed");
        return acpilot_core::error::exit::NOT_FOUND;
    }
    match std::fs::remove_dir_all(&directory) {
        Ok(()) => {
            println!("removed {id}");
            acpilot_core::error::exit::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "acpilot lsp remove: cannot remove {}: {error}",
                directory.display()
            );
            acpilot_core::error::exit::FAILURE
        }
    }
}
