//! The signed language-server catalog and its verified installer (ADR 0014).
//!
//! One implementation for the CLI and the daemon. The catalog's detached
//! signature says which bytes the maintainers published. A checksum in that
//! signed document says which archive those bytes name. The installer checks
//! the archive before it unpacks it. The unpacker refuses a path that leaves its
//! directory.

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The largest archive an install will unpack.
pub const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;

/// Where the maintainers publish the reviewed catalog.
pub const DEFAULT_INDEX: &str = "https://rudeboy.dev/acpilot/lsp/index-v1.json";

/// The environment variable that names an index.
const INDEX_ENV: &str = "ACPILOT_LSP_INDEX";

/// The environment variable that carries the catalog's public key.
const KEY_ENV: &str = "ACPILOT_LSP_INDEX_PUBKEY";

/// The published catalog's ed25519 public key, as 64 hex characters.
pub const MAINTAINER_PUBLIC_KEY: &str =
    "19d3f6a87b2ea858b2e3024f1dd4fc3648c74f69d5cf052efb1743656a02bddf";

/// One published catalog.
#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    /// Schema version. Only 1 is understood.
    pub schema: u32,
    /// The servers the catalog knows, sorted by id as published.
    pub servers: Vec<Server>,
}

/// One server in the catalog.
#[derive(Debug, Clone, Deserialize)]
pub struct Server {
    /// Stable id, the argument to `lsp install`.
    pub id: String,
    /// Human name.
    pub name: String,
    /// LSP language ids this server answers.
    pub languages: Vec<String>,
    /// SPDX expression or a short licence name.
    pub license: String,
    /// Whether the project's licence permits redistributing a build.
    pub redistributable: bool,
    /// Published versions, newest last.
    pub versions: Vec<Version>,
}

/// One version of one server.
#[derive(Debug, Clone, Deserialize)]
pub struct Version {
    /// The version string, as the project spells it.
    pub version: String,
    /// One entry per target triple.
    pub targets: BTreeMap<String, Artifact>,
}

/// One downloadable build.
#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    /// Where the installer downloads the archive from.
    pub url: String,
    /// `sha256:<64 hex>` over the archive.
    pub sha256: String,
    /// The archive's exact length.
    pub size: u64,
    /// The executable to find inside the archive.
    pub executable: String,
    /// `tar.gz`, `zip` or `gz`. Absent is `tar.gz`.
    #[serde(default)]
    pub archive: String,
    /// Arguments the server needs, in order.
    #[serde(default)]
    pub args: Vec<String>,
}

/// What an install wrote beside the executable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Installed {
    /// Schema version.
    pub schema: u32,
    /// Catalog id.
    pub id: String,
    /// Human name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// Target triple.
    pub target: String,
    /// Absolute path to the executable.
    pub executable: String,
    /// Arguments.
    pub args: Vec<String>,
    /// Languages this server answers.
    pub languages: Vec<String>,
    /// `sha256:<64 hex>` of the executable at install time.
    pub sha256: String,
}

/// This machine's target triple, or `None` when the release builds nothing for it.
#[must_use]
pub fn target_triple() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

/// Read and check the published catalog.
///
/// # Errors
///
/// The installer cannot read the index, the signature check fails, or the
/// catalog is not a valid schema-1 catalog.
pub async fn fetch_catalog() -> Result<Catalog, String> {
    let url = std::env::var(INDEX_ENV).unwrap_or_else(|_| DEFAULT_INDEX.to_owned());
    let bytes = get(&url).await?;
    let signature = get(&format!("{url}.sig")).await?;
    let extra = std::env::var(KEY_ENV).ok();
    let mut keys = vec![MAINTAINER_PUBLIC_KEY];
    if let Some(extra) = extra.as_deref()
        && extra != MAINTAINER_PUBLIC_KEY
    {
        keys.push(extra);
    }
    let mut last_error = None;
    let mut trusted = false;
    for key in keys {
        match verify(&bytes, &signature, key) {
            Ok(()) => {
                trusted = true;
                break;
            }
            Err(error) => last_error = Some(error),
        }
    }
    if !trusted {
        return Err(last_error.unwrap_or_else(|| "the catalog has no trusted signature".to_owned()));
    }
    let catalog: Catalog = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{url} is not a language-server catalog: {error}"))?;
    validate(&catalog)?;
    Ok(catalog)
}

/// One HTTPS request.
async fn get(url: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("acpilot-lsp/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("no HTTP client: {error}"))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("{url}: {}", described(&error)))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{url}: HTTP {status}"));
    }
    response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|error| format!("{url}: {}", described(&error)))
}

/// An error and every cause under it, one sentence.
fn described(error: &dyn std::error::Error) -> String {
    let mut out = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        out.push_str(": ");
        out.push_str(&inner.to_string());
        cause = inner.source();
    }
    out
}

/// Check a detached ed25519 signature over the exact catalog bytes.
///
/// # Errors
///
/// A malformed signature, a key that is not 32 bytes of hex, or a signature
/// that is not this key's over these bytes.
pub fn verify(bytes: &[u8], signature: &[u8], key_hex: &str) -> Result<(), String> {
    let key = parse_key(key_hex)?;
    let file: SignatureFile = serde_json::from_slice(signature)
        .map_err(|error| format!("the catalog signature is not JSON: {error}"))?;
    let raw = decode_hex(&file.signature, 64).map_err(|error| {
        format!("the catalog signature is not a 64-byte ed25519 signature: {error}")
    })?;
    let mut signature = [0u8; 64];
    signature.copy_from_slice(&raw);
    key.verify_strict(bytes, &Signature::from_bytes(&signature))
        .map_err(|_| "the catalog is not signed by the key this command was given".to_owned())
}

/// The published signature envelope.
#[derive(Debug, Deserialize)]
struct SignatureFile {
    #[allow(dead_code)]
    key: String,
    signature: String,
}

/// Parse a 64-hex public key.
fn parse_key(hex: &str) -> Result<VerifyingKey, String> {
    let bytes = decode_hex(hex.trim(), 32)?;
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    VerifyingKey::from_bytes(&key).map_err(|error| format!("not an ed25519 public key: {error}"))
}

/// Hex into exactly `length` bytes.
fn decode_hex(hex: &str, length: usize) -> Result<Vec<u8>, String> {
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

/// Check the parts of a catalog that would make an install unsafe.
///
/// # Errors
///
/// The schema is not 1, an id or target is invalid, a checksum is missing, or a
/// downloadable entry does not use HTTPS.
pub fn validate(catalog: &Catalog) -> Result<(), String> {
    if catalog.schema != 1 {
        return Err(format!(
            "the catalog schema is {} and this build understands 1",
            catalog.schema
        ));
    }
    for server in &catalog.servers {
        if !valid_id(&server.id) {
            return Err(format!("`{}` is not a catalog id", server.id));
        }
        for version in &server.versions {
            if version.version.is_empty() || version.version.contains('/') {
                return Err(format!("{} has an invalid version", server.id));
            }
            for (target, artifact) in &version.targets {
                if !valid_id(target) {
                    return Err(format!("{} names an invalid target `{target}`", server.id));
                }
                if artifact.size > MAX_ARCHIVE {
                    return Err(format!(
                        "{} {} is {} bytes, past the {} byte ceiling",
                        server.id, version.version, artifact.size, MAX_ARCHIVE
                    ));
                }
                if !matches!(artifact.archive.as_str(), "" | "tar.gz" | "zip" | "gz") {
                    return Err(format!(
                        "{} {} names an archive `{}`; expected tar.gz, zip or gz",
                        server.id, version.version, artifact.archive
                    ));
                }
                if artifact.archive == "gz" && artifact.executable.contains(['/', '\\']) {
                    return Err(format!(
                        "{} {} is a single gzip stream but names a path as its executable",
                        server.id, version.version
                    ));
                }
                if !artifact.sha256.starts_with("sha256:")
                    || artifact.sha256.len() != "sha256:".len() + 64
                    || !artifact.sha256["sha256:".len()..]
                        .chars()
                        .all(|character| character.is_ascii_hexdigit())
                {
                    return Err(format!(
                        "{} {} has no `sha256:<64 hex>` checksum",
                        server.id, version.version
                    ));
                }
                if server.redistributable && !artifact.url.starts_with("https://") {
                    return Err(format!(
                        "{} {} is downloadable but its URL is not https",
                        server.id, version.version
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Whether `id` is one path segment of lower-case letters, digits, `-` or `_`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || "-_".contains(character)
        })
}

/// Install one server version under `root`.
///
/// # Errors
///
/// The catalog cannot be read, the server is missing or not redistributable,
/// or the catalog has no build for the target. The download fails verification,
/// or the archive cannot be unpacked safely.
pub async fn install_server(
    root: &Path,
    id: &str,
    version: Option<&str>,
) -> Result<Installed, String> {
    let catalog = fetch_catalog().await?;
    install_from_catalog(root, &catalog, id, version).await
}

/// Install one server version from a catalog already verified.
///
/// # Errors
///
/// The server is missing or not redistributable, or the catalog has no build
/// for the target. The download fails verification, or the archive cannot be
/// unpacked safely.
pub async fn install_from_catalog(
    root: &Path,
    catalog: &Catalog,
    id: &str,
    version: Option<&str>,
) -> Result<Installed, String> {
    let server = catalog
        .servers
        .iter()
        .find(|server| server.id == id)
        .ok_or_else(|| format!("no `{id}` in the catalog; `acpilot lsp search` lists ids"))?;
    if !server.redistributable {
        return Err(format!(
            "{} is {} and its licence does not permit redistribution; install it with the project's own package manager",
            server.name, server.license
        ));
    }
    let triple = target_triple().ok_or_else(|| {
        format!(
            "this build has no target triple for {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;
    let selected = version.map_or_else(
        || server.versions.last(),
        |wanted| {
            server
                .versions
                .iter()
                .find(|version| version.version == wanted)
        },
    );
    let version = selected.ok_or_else(|| {
        format!(
            "{} has no {} build",
            server.id,
            version.unwrap_or("published")
        )
    })?;
    let artifact = version.targets.get(triple).ok_or_else(|| {
        format!(
            "{} {} does not publish a {triple} build",
            server.id, version.version
        )
    })?;
    if artifact.size > MAX_ARCHIVE {
        return Err("the archive is past the size ceiling".to_owned());
    }
    let bytes = get(&artifact.url).await?;
    if bytes.len() as u64 > MAX_ARCHIVE {
        return Err(format!(
            "the download is {} bytes, past the {} byte ceiling; nothing was written",
            bytes.len(),
            MAX_ARCHIVE
        ));
    }
    if bytes.len() as u64 != artifact.size {
        return Err(format!(
            "the catalog says {} bytes and the download is {}; nothing was written",
            artifact.size,
            bytes.len()
        ));
    }
    verify_checksum(&bytes, artifact.sha256.trim_start_matches("sha256:"))?;
    std::fs::create_dir_all(root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let destination = root.join(&server.id).join(&version.version).join(triple);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let staging = root.join(format!(".staging-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&staging)
        .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
    let installed = (|| {
        let executable = extract(&bytes, &staging, &artifact.executable, &artifact.archive)?;
        acpilot_host::make_executable(&executable)
            .map_err(|error| format!("cannot make {} executable: {error}", executable.display()))?;
        let digest = Sha256::digest(
            std::fs::read(&executable)
                .map_err(|error| format!("cannot read {}: {error}", executable.display()))?,
        );
        let digest = format!(
            "sha256:{}",
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        if destination.exists() {
            std::fs::remove_dir_all(&destination)
                .map_err(|error| format!("cannot replace {}: {error}", destination.display()))?;
        }
        std::fs::rename(&staging, &destination).map_err(|error| {
            format!(
                "cannot move {} to {}: {error}",
                staging.display(),
                destination.display()
            )
        })?;
        let installed = Installed {
            schema: 1,
            id: server.id.clone(),
            name: server.name.clone(),
            version: version.version.clone(),
            target: triple.to_owned(),
            executable: destination
                .join(executable.strip_prefix(&staging).unwrap_or(&executable))
                .to_string_lossy()
                .into_owned(),
            args: artifact.args.clone(),
            languages: server.languages.clone(),
            sha256: digest,
        };
        let manifest = serde_json::to_vec_pretty(&installed)
            .map_err(|error| format!("cannot encode the install record: {error}"))?;
        std::fs::write(destination.join("install.json"), manifest)
            .map_err(|error| format!("cannot write the install record: {error}"))?;
        Ok::<Installed, String>(installed)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    installed
}

/// The newest managed install of `id` that answers `language`.
#[must_use]
pub fn installed_for(root: &Path, id: &str, language: &str) -> Option<Installed> {
    let server = root.join(id);
    let versions = std::fs::read_dir(server).ok()?;
    let mut newest: Option<(String, Installed)> = None;
    for version in versions.flatten() {
        let targets = std::fs::read_dir(version.path()).ok();
        for target in targets.into_iter().flatten().flatten() {
            let manifest = target.path().join("install.json");
            let Ok(text) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            let Ok(record) = serde_json::from_str::<Installed>(&text) else {
                continue;
            };
            if record.id != id || !record.languages.iter().any(|named| named == language) {
                continue;
            }
            if newest
                .as_ref()
                .is_none_or(|(known, _)| record.version > *known)
            {
                newest = Some((record.version.clone(), record));
            }
        }
    }
    newest.map(|(_, record)| record)
}

/// Check bytes against a lowercase hex sha256 digest.
fn verify_checksum(bytes: &[u8], expected: &str) -> Result<(), String> {
    let digest = Sha256::digest(bytes);
    let actual: String = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual == expected.to_ascii_lowercase() {
        Ok(())
    } else {
        Err(format!(
            "the download's sha256 is {actual} and the catalog says {expected}; nothing was written"
        ))
    }
}

/// Unpack `bytes` and return the executable's path inside `directory`.
fn extract(
    bytes: &[u8],
    directory: &Path,
    executable: &str,
    archive: &str,
) -> Result<PathBuf, String> {
    match archive {
        "gz" => gunzip(bytes, directory, executable)?,
        "zip" => unzip(bytes, directory)?,
        "" | "tar.gz" => untar(bytes, directory)?,
        other => return Err(format!("the catalog names an unknown archive `{other}`")),
    }
    find_executable(directory, executable)
        .ok_or_else(|| format!("the archive holds no `{executable}`"))
}

/// Decompress one gzip stream into the executable the catalog names.
fn gunzip(bytes: &[u8], directory: &Path, executable: &str) -> Result<(), String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("the download is not a gzip stream".to_owned());
    }
    let path = directory.join(executable);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let mut file = std::fs::File::create(&path)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    std::io::copy(
        &mut flate2::read::GzDecoder::new(Cursor::new(bytes)),
        &mut file,
    )
    .map_err(|error| format!("cannot decompress the executable: {error}"))?;
    file.flush()
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(())
}

/// Unpack a gzip tarball, refusing any entry that is not a regular file inside.
fn untar(bytes: &[u8], directory: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(Cursor::new(bytes)));
    for entry in archive
        .entries()
        .map_err(|error| format!("the tarball cannot be read: {error}"))?
    {
        let mut entry = entry.map_err(|error| format!("the tarball cannot be read: {error}"))?;
        if !entry.header().entry_type().is_file() {
            return Err("the tarball holds something that is not a regular file".to_owned());
        }
        let path = entry
            .path()
            .map_err(|error| format!("the tarball has an unreadable path: {error}"))?;
        if !safe(&path) {
            return Err(format!(
                "the tarball holds an unsafe path: {}",
                path.display()
            ));
        }
        entry
            .unpack_in(directory)
            .map_err(|error| format!("the tarball cannot be unpacked: {error}"))?;
    }
    Ok(())
}

/// Unpack a zip, refusing a name that leaves the directory.
fn unzip(bytes: &[u8], directory: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("the zip cannot be read: {error}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("the zip cannot be read: {error}"))?;
        let Some(name) = entry.enclosed_name() else {
            return Err("the zip holds an unsafe or unreadable path".to_owned());
        };
        if !safe(&name) {
            return Err(format!("the zip holds an unsafe path: {}", name.display()));
        }
        let path = directory.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)
                .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let mut file = std::fs::File::create(&path)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        std::io::copy(&mut entry, &mut file)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        file.flush()
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}

/// Whether an archive path is relative and has no `..` component.
fn safe(path: &Path) -> bool {
    path.components().all(|component| {
        matches!(
            component,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    })
}

/// Find a file named `executable` under `directory`.
fn find_executable(directory: &Path, executable: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(directory).ok()?;
    let mut directories = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|name| name == executable)
        {
            return Some(path);
        }
        if path.is_dir() {
            directories.push(path);
        }
    }
    directories
        .into_iter()
        .find_map(|directory| find_executable(&directory, executable))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;

    fn key(seed: u8) -> (ed25519_dalek::SigningKey, String) {
        let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
        let hex = key
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        (key, hex)
    }

    fn sign(key: &ed25519_dalek::SigningKey, bytes: &[u8]) -> Vec<u8> {
        let signature = key.sign(bytes);
        serde_json::to_vec(&serde_json::json!({
            "key": "test",
            "signature": signature.to_bytes().iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        }))
        .expect("json")
    }

    const CATALOG: &str = r#"{
        "schema": 1,
        "servers": [{
            "id": "rust-analyzer",
            "name": "rust-analyzer",
            "languages": ["rust"],
            "license": "MIT OR Apache-2.0",
            "redistributable": true,
            "versions": [{
                "version": "2025-11-01",
                "targets": {
                    "x86_64-unknown-linux-gnu": {
                        "url": "https://example.com/rust-analyzer.gz",
                        "sha256": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "size": 10,
                        "executable": "rust-analyzer",
                        "args": []
                    }
                }
            }]
        }]
    }"#;

    #[test]
    fn the_published_catalog_is_signed_by_the_built_in_key() {
        let catalog = include_bytes!("../../../marketplace/lsp/index-v1.json");
        let signature = include_bytes!("../../../marketplace/lsp/index-v1.json.sig");
        verify(catalog, signature, MAINTAINER_PUBLIC_KEY).expect("the published signature");
        let parsed: Catalog = serde_json::from_slice(catalog).expect("the published catalog");
        validate(&parsed).expect("the published catalog validates");
    }

    #[test]
    fn a_single_gzip_stream_becomes_the_named_executable() {
        use std::io::Write as _;
        let directory = tempfile::tempdir().expect("temp dir");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"the server").expect("compress");
        let bytes = encoder.finish().expect("gzip bytes");
        let executable = extract(&bytes, directory.path(), "rust-analyzer", "gz")
            .expect("the gzip stream is the executable");
        assert_eq!(std::fs::read(executable).expect("read"), b"the server");
    }

    #[test]
    fn a_signed_catalog_verifies_and_a_changed_one_does_not() {
        let (key, hex) = key(7);
        let signature = sign(&key, CATALOG.as_bytes());
        verify(CATALOG.as_bytes(), &signature, &hex).expect("signed");
        let mut changed = CATALOG.as_bytes().to_vec();
        changed[0] = b' ';
        assert!(verify(&changed, &signature, &hex).is_err());
    }

    #[test]
    fn a_catalog_id_is_one_safe_segment() {
        assert!(valid_id("rust-analyzer"));
        assert!(!valid_id("../rust"));
        assert!(!valid_id("Rust"));
        assert!(!valid_id(""));
    }

    #[test]
    fn an_archive_path_may_not_leave_its_directory() {
        assert!(safe(Path::new("bin/server")));
        assert!(!safe(Path::new("../server")));
        assert!(!safe(Path::new("/etc/passwd")));
    }

    #[test]
    fn a_catalog_without_a_checksum_is_refused() {
        let catalog = Catalog {
            schema: 1,
            servers: vec![Server {
                id: "x".to_owned(),
                name: "x".to_owned(),
                languages: vec!["rust".to_owned()],
                license: "MIT".to_owned(),
                redistributable: true,
                versions: vec![Version {
                    version: "1".to_owned(),
                    targets: BTreeMap::from([(
                        "x86_64-unknown-linux-gnu".to_owned(),
                        Artifact {
                            url: "https://example.com/x.gz".to_owned(),
                            sha256: "nope".to_owned(),
                            size: 1,
                            executable: "x".to_owned(),
                            archive: "gz".to_owned(),
                            args: Vec::new(),
                        },
                    )]),
                }],
            }],
        };
        assert!(validate(&catalog).is_err());
    }

    #[test]
    fn an_executable_is_found_under_a_leading_directory() {
        let directory = tempfile::tempdir().expect("temp dir");
        let bin = directory.path().join("rust-analyzer-2025/bin");
        std::fs::create_dir_all(&bin).expect("dirs");
        let program = bin.join("rust-analyzer");
        std::fs::write(&program, b"binary").expect("write");
        assert_eq!(
            find_executable(directory.path(), "rust-analyzer"),
            Some(program)
        );
    }
}
