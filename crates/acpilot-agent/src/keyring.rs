//! The OS keyring backend, and the one place the namespace is decided.
//!
//! A manifest says `keyring:anthropic`. The keyring on the machine has to have
//! an account that means the same thing. This module owns that translation, so no
//! other code needs to know whether it is a service, an account prefix, or both:
//!
//! ```text
//! service  acpilot
//! account  <profile>/<name>          for keyring:<name>
//! account  <profile>/<name>          for keyring:<profile>/<name>
//! ```
//!
//! Both reference forms land on the same `<profile>/<name>` account, which is why
//! the docs can say copying a profile directory does not copy credentials and
//! that the same manifest line means different secrets in two profiles. The
//! cross-profile form is accepted here without a second decision: the manifest
//! already refused it unless the agent wrote `allow_cross_profile = true`.
//!
//! The store is behind [`CredentialStore`] rather than called directly. That is
//! not ceremony: it lets the namespace and every error path be tested on a
//! machine with no Secret Service, no Keychain, and no logged-in desktop, which
//! includes every CI runner the project builds on.

use std::fmt;

use ::keyring::Entry;

use crate::secret::{Secret, SecretError, SecretRef, SecretResolver};

/// Service name every Acpilot entry is filed under.
pub const SERVICE: &str = "acpilot";

/// The profile legacy unscoped entries are adopted into.
///
/// Before profiles, an entry was filed under its bare name. Only the fallback
/// profile may claim one. Adopting it into `work` would turn a personal key into
/// a work key by accident. That is the failure the namespace exists to prevent.
const LEGACY_PROFILE: &str = "default";

/// Reads and writes credentials in a platform store.
///
/// `Ok(None)` is "this account has no entry", which is a different fact from
/// "the store could not be read". The first is a missing secret the user can
/// add. The second is a keyring that is locked or absent. Both fail the manifest
/// load, but only one of them is fixed by setting a secret.
pub trait CredentialStore: Send + Sync + fmt::Debug {
    /// Read `account` from `service`, if it is there.
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, String>;

    /// Write `value` to `account`, replacing any previous entry.
    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), String>;

    /// Remove `account`. `Ok(false)` means there was nothing to remove, which is
    /// not a failure for a verb that asks the entry not to exist.
    fn delete(&self, service: &str, account: &str) -> Result<bool, String>;
}

/// The platform store: Keychain on macOS, Credential Manager on Windows, Secret
/// Service on unix.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyring;

impl CredentialStore for OsKeyring {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, String> {
        let entry = Entry::new(service, account)
            .map_err(|error| format!("cannot open the OS keyring entry: {error}"))?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(::keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("cannot read the OS keyring: {error}")),
        }
    }

    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), String> {
        let entry = Entry::new(service, account)
            .map_err(|error| format!("cannot open the OS keyring entry: {error}"))?;
        entry
            .set_password(value)
            .map_err(|error| format!("cannot write the OS keyring: {error}"))
    }

    fn delete(&self, service: &str, account: &str) -> Result<bool, String> {
        let entry = Entry::new(service, account)
            .map_err(|error| format!("cannot open the OS keyring entry: {error}"))?;
        match entry.delete_credential() {
            Ok(()) => Ok(true),
            Err(::keyring::Error::NoEntry) => Ok(false),
            Err(error) => Err(format!("cannot remove from the OS keyring: {error}")),
        }
    }
}

/// A [`SecretResolver`] backed by the OS keyring of one profile.
///
/// The profile is the directory the manifest lives in, and it is the namespace.
/// Both `work` and `personal` can hold `anthropic`. The same reference returns
/// two values.
pub struct KeyringResolver {
    profile: String,
    store: Box<dyn CredentialStore>,
}

impl fmt::Debug for KeyringResolver {
    /// The profile is safe to print. The store is not asked to describe its
    /// contents.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyringResolver")
            .field("profile", &self.profile)
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl KeyringResolver {
    /// Resolve against the platform store for `profile`.
    pub fn new(profile: impl Into<String>) -> Self {
        Self::with_store(profile, OsKeyring)
    }

    /// Resolve against an injected store. Tests use this. A caller that selects a
    /// different backend can use it too, such as a headless Linux box with a
    /// file store.
    pub fn with_store(profile: impl Into<String>, store: impl CredentialStore + 'static) -> Self {
        Self {
            profile: profile.into(),
            store: Box::new(store),
        }
    }

    /// The profile this resolver speaks for.
    pub fn profile(&self) -> &str {
        &self.profile
    }

    /// The keyring account a reference names.
    ///
    /// Public so a status line or an error can say which entry to add without
    /// duplicating the rule.
    pub fn account(&self, reference: &SecretRef) -> String {
        match reference.profile() {
            Some(profile) => format!("{profile}/{}", reference.name()),
            None => format!("{}/{}", self.profile, reference.name()),
        }
    }

    /// Write `value` for `reference`, returning the account it was stored under.
    ///
    /// This is the write side of [`SecretResolver::resolve`], and it uses the
    /// same namespace rule. The CLI cannot store a secret in an account the
    /// resolver would not read.
    pub fn set(&self, reference: &SecretRef, value: &str) -> Result<String, SecretError> {
        let account = self.account(reference);
        self.store
            .set(SERVICE, &account, value)
            .map_err(|message| store_error(reference, &account, message))?;
        Ok(account)
    }

    /// Whether `reference` has a value in this store.
    ///
    /// Only presence is reported: the CLI's `list` can say "set" or "missing"
    /// without ever reading a value into its own output.
    pub fn has(&self, reference: &SecretRef) -> Result<bool, SecretError> {
        self.read(reference).map(|found| found.is_some())
    }

    /// Remove `reference`. `Ok(false)` means it was already absent.
    pub fn remove(&self, reference: &SecretRef) -> Result<bool, SecretError> {
        // Adopt a legacy entry before deleting it, so `rm anthropic` after an
        // upgrade removes the value `list` just reported rather than saying it
        // was already gone.
        self.read(reference)?;
        let account = self.account(reference);
        self.store
            .delete(SERVICE, &account)
            .map_err(|message| store_error(reference, &account, message))
    }

    /// Remove every entry `references` names, returning the accounts that held
    /// one.
    ///
    /// A reference to another profile is left alone. A manifest may read a
    /// neighbour's secret with `allow_cross_profile`. Deleting that entry would
    /// take a credential its owner still wants. The keyring cannot enumerate an
    /// account list, so an entry the manifest does not name is invisible here.
    /// That is why a caller reads the manifest before it removes the directory
    /// the manifest lives in.
    pub fn remove_all(&self, references: &[SecretRef]) -> Result<Vec<String>, SecretError> {
        let mut removed = Vec::new();
        for reference in references {
            if reference
                .profile()
                .is_some_and(|profile| profile != self.profile)
            {
                continue;
            }
            if self.remove(reference)? {
                removed.push(self.account(reference));
            }
        }
        Ok(removed)
    }
}

/// Wrap a store failure with the account that was being written, so the user
/// knows which entry to inspect when the keyring is locked.
fn store_error(reference: &SecretRef, account: &str, message: String) -> SecretError {
    SecretError {
        reference: reference.reference().to_owned(),
        message: format!("{account}: {message}"),
    }
}

impl KeyringResolver {
    /// Read one value, adopting a legacy unscoped entry for `default`.
    ///
    /// The old account was the bare name. A default profile that finds one copies
    /// it to `default/<name>`. It removes the old entry only after the copy
    /// succeeds. A failed write therefore leaves the only copy in place, and the
    /// next read retries. Other profiles never look at the old account.
    fn read(&self, reference: &SecretRef) -> Result<Option<String>, SecretError> {
        if reference.cross_profile() {
            tracing::warn!(
                profile = %self.profile,
                reference = reference.reference(),
                "resolving a cross-profile secret"
            );
        }

        let account = self.account(reference);
        if let Some(value) = self
            .store
            .get(SERVICE, &account)
            .map_err(|message| store_error(reference, &account, message))?
        {
            return Ok(Some(value));
        }

        if self.profile != LEGACY_PROFILE || reference.cross_profile() {
            return Ok(None);
        }
        let legacy = reference.name();
        let Some(value) = self
            .store
            .get(SERVICE, legacy)
            .map_err(|message| store_error(reference, legacy, message))?
        else {
            return Ok(None);
        };
        self.store
            .set(SERVICE, &account, &value)
            .map_err(|message| store_error(reference, &account, message))?;
        self.store
            .delete(SERVICE, legacy)
            .map_err(|message| store_error(reference, legacy, message))?;
        Ok(Some(value))
    }
}

impl SecretResolver for KeyringResolver {
    fn resolve(&self, reference: &SecretRef) -> Result<Secret, SecretError> {
        let account = self.account(reference);
        self.read(reference)?
            .map(Secret::new)
            .ok_or_else(|| SecretError {
                reference: reference.reference().to_owned(),
                message: format!(
                    "no entry for account {account:?} in the {SERVICE} keyring service"
                ),
            })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A store that answers from a map and remembers what it was asked for.
    #[derive(Debug, Default, Clone)]
    struct MemoryStore {
        entries: Arc<Mutex<BTreeMap<(String, String), String>>>,
        asked: Arc<Mutex<Vec<(String, String)>>>,
        broken: Option<String>,
    }

    impl MemoryStore {
        fn with(service: &str, account: &str, value: &str) -> Self {
            let store = Self::default();
            store
                .entries
                .lock()
                .expect("entries")
                .insert((service.to_owned(), account.to_owned()), value.to_owned());
            store
        }

        fn broken(message: &str) -> Self {
            Self {
                broken: Some(message.to_owned()),
                ..Self::default()
            }
        }

        fn asked(&self) -> Vec<(String, String)> {
            self.asked.lock().expect("asked").clone()
        }

        fn entry(&self, service: &str, account: &str) -> Option<String> {
            self.entries
                .lock()
                .expect("entries")
                .get(&(service.to_owned(), account.to_owned()))
                .cloned()
        }
    }

    impl CredentialStore for MemoryStore {
        fn get(&self, service: &str, account: &str) -> Result<Option<String>, String> {
            self.asked
                .lock()
                .expect("asked")
                .push((service.to_owned(), account.to_owned()));
            if let Some(message) = &self.broken {
                return Err(message.clone());
            }
            Ok(self.entry(service, account))
        }

        fn set(&self, service: &str, account: &str, value: &str) -> Result<(), String> {
            if let Some(message) = &self.broken {
                return Err(message.clone());
            }
            self.entries
                .lock()
                .expect("entries")
                .insert((service.to_owned(), account.to_owned()), value.to_owned());
            Ok(())
        }

        fn delete(&self, service: &str, account: &str) -> Result<bool, String> {
            if let Some(message) = &self.broken {
                return Err(message.clone());
            }
            Ok(self
                .entries
                .lock()
                .expect("entries")
                .remove(&(service.to_owned(), account.to_owned()))
                .is_some())
        }
    }

    fn reference(raw: &str) -> SecretRef {
        SecretRef::parse(raw).expect("valid reference")
    }

    #[test]
    fn a_local_reference_lands_in_the_profiles_namespace() {
        let store = MemoryStore::with(SERVICE, "work/anthropic", "sk-work");
        let resolver = KeyringResolver::with_store("work", store.clone());

        let secret = resolver
            .resolve(&reference("keyring:anthropic"))
            .expect("resolved");
        assert_eq!(secret.expose(), "sk-work");
        assert_eq!(
            store.asked(),
            [(SERVICE.to_owned(), "work/anthropic".to_owned())]
        );
    }

    #[test]
    fn the_same_line_means_different_secrets_in_two_profiles() {
        let store = MemoryStore::with(SERVICE, "work/anthropic", "sk-work");
        store
            .set(SERVICE, "personal/anthropic", "sk-personal")
            .expect("set personal");

        let work = KeyringResolver::with_store("work", store.clone());
        let personal = KeyringResolver::with_store("personal", store);
        assert_eq!(
            work.resolve(&reference("keyring:anthropic"))
                .expect("work")
                .expose(),
            "sk-work"
        );
        assert_eq!(
            personal
                .resolve(&reference("keyring:anthropic"))
                .expect("personal")
                .expose(),
            "sk-personal"
        );
    }

    #[test]
    fn a_cross_profile_reference_names_its_own_profile() {
        let store = MemoryStore::with(SERVICE, "personal/anthropic", "sk-personal");
        let resolver = KeyringResolver::with_store("work", store.clone());

        let secret = resolver
            .resolve(&reference("keyring:personal/anthropic"))
            .expect("resolved");
        assert_eq!(secret.expose(), "sk-personal");
        assert_eq!(
            store.asked(),
            [(SERVICE.to_owned(), "personal/anthropic".to_owned())]
        );
        assert_eq!(
            resolver.account(&reference("keyring:personal/anthropic")),
            "personal/anthropic"
        );
    }

    #[test]
    fn a_legacy_entry_is_adopted_only_by_default() {
        let store = MemoryStore::with(SERVICE, "anthropic", "sk-legacy");
        let default = KeyringResolver::with_store("default", store.clone());

        let secret = default
            .resolve(&reference("keyring:anthropic"))
            .expect("the legacy entry is adopted");
        assert_eq!(secret.expose(), "sk-legacy");
        assert_eq!(
            store.entry(SERVICE, "default/anthropic").as_deref(),
            Some("sk-legacy")
        );
        assert_eq!(store.entry(SERVICE, "anthropic"), None);

        let store = MemoryStore::with(SERVICE, "anthropic", "sk-legacy");
        let work = KeyringResolver::with_store("work", store.clone());
        assert!(
            work.resolve(&reference("keyring:anthropic")).is_err(),
            "a work profile must not inherit a legacy personal entry"
        );
        assert_eq!(
            store.entry(SERVICE, "anthropic").as_deref(),
            Some("sk-legacy")
        );
        assert_eq!(store.entry(SERVICE, "work/anthropic"), None);
    }

    #[test]
    fn a_missing_entry_says_which_account_to_add() {
        let resolver = KeyringResolver::with_store("work", MemoryStore::default());
        let error = resolver
            .resolve(&reference("keyring:anthropic"))
            .expect_err("nothing stored");

        assert_eq!(error.reference, "keyring:anthropic");
        assert!(error.message.contains("work/anthropic"), "{error}");
        assert!(error.message.contains("acpilot"), "{error}");
    }

    #[test]
    fn a_store_failure_is_reported_as_a_store_failure() {
        let resolver =
            KeyringResolver::with_store("work", MemoryStore::broken("keyring is locked"));
        let error = resolver
            .resolve(&reference("keyring:anthropic"))
            .expect_err("store failed");

        assert!(error.message.contains("keyring is locked"), "{error}");
        assert!(!error.to_string().contains("sk-"), "{error}");
    }

    #[test]
    fn setting_and_removing_use_the_same_account_as_reading() {
        let store = MemoryStore::default();
        let resolver = KeyringResolver::with_store("work", store.clone());
        let reference = reference("keyring:anthropic");

        let account = resolver.set(&reference, "sk-work").expect("set");
        assert_eq!(account, "work/anthropic");
        assert_eq!(
            store.entry(SERVICE, "work/anthropic").as_deref(),
            Some("sk-work")
        );
        assert!(resolver.has(&reference).expect("has"));
        assert_eq!(
            resolver.resolve(&reference).expect("resolved").expose(),
            "sk-work",
            "a value written by the CLI is the value the manifest load reads"
        );

        assert!(resolver.remove(&reference).expect("remove"));
        assert!(!resolver.has(&reference).expect("has"));
    }

    #[test]
    fn removing_an_absent_secret_reports_it_instead_of_failing() {
        let resolver = KeyringResolver::with_store("work", MemoryStore::default());
        assert!(
            !resolver
                .remove(&reference("keyring:anthropic"))
                .expect("remove")
        );
    }

    #[test]
    fn remove_all_takes_this_profiles_entries_and_leaves_anothers() {
        let store = MemoryStore::default();
        for (account, value) in [
            ("work/anthropic", "sk-work"),
            ("work/openai", "sk-openai"),
            ("personal/anthropic", "sk-personal"),
        ] {
            store.set(SERVICE, account, value).expect("seed");
        }
        let resolver = KeyringResolver::with_store("work", store.clone());

        let removed = resolver
            .remove_all(&[
                reference("keyring:anthropic"),
                reference("keyring:openai"),
                reference("keyring:personal/anthropic"),
                reference("keyring:absent"),
            ])
            .expect("remove all");

        assert_eq!(removed, vec!["work/anthropic", "work/openai"]);
        assert_eq!(store.entry(SERVICE, "work/anthropic"), None);
        assert_eq!(store.entry(SERVICE, "work/openai"), None);
        assert_eq!(
            store.entry(SERVICE, "personal/anthropic").as_deref(),
            Some("sk-personal"),
            "a cross-profile reference is its owner's secret, not this profile's"
        );
    }

    #[test]
    fn a_write_failure_names_the_account_it_tried() {
        let resolver =
            KeyringResolver::with_store("work", MemoryStore::broken("keyring is locked"));
        let error = resolver
            .set(&reference("keyring:anthropic"), "sk-work")
            .expect_err("store failed");
        assert!(error.message.contains("work/anthropic"), "{error}");
        assert!(error.message.contains("keyring is locked"), "{error}");
        assert!(!error.to_string().contains("sk-work"), "{error}");
    }

    #[test]
    fn the_resolver_travels_between_threads_like_the_registry_needs() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<KeyringResolver>();
    }
}
