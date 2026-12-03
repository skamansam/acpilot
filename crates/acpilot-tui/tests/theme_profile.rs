//! The profile-to-theme path through the default roots, not a store a test named.
//!
//! `theme_for_profile` reads the store `Store::open_default()` resolves, and that
//! root moves with `ACPILOT_HOME`. The variable is process-wide, so a test that set
//! it would race every other test in this binary. The case that needs it therefore
//! runs as a child of this same binary. Nothing is overridden: the child receives
//! one `ACPILOT_HOME` and calls the function a launch calls.

use std::fs;
use std::path::Path;
use std::process::Command;

const CHILD: &str = "the_default_roots_supply_the_profiles_pack_theme";
const PROFILE_ENV: &str = "ACPILOT_TEST_PROFILE";

/// The child half, which the parent runs with one `ACPILOT_HOME`.
///
/// Run by the harness on its own it does nothing. With no `ACPILOT_TEST_PROFILE`
/// it has no profile to resolve, and inventing one would test a root nobody asked
/// for.
#[test]
fn the_default_roots_supply_the_profiles_pack_theme() {
    let Some(profile) = std::env::var_os(PROFILE_ENV) else {
        return;
    };
    let mut preferences = acpilot_profile::settings::Settings::load(None, None)
        .expect("the shipped defaults")
        .preferences;
    preferences.theme_tui = Some("acpilot.test-syntax".to_owned());

    assert!(
        acpilot_tui::theme_for_profile(None, &preferences, None).is_none(),
        "the theme is the pack's, not a built-in"
    );
    let theme = acpilot_tui::theme_for_profile(Some(Path::new(&profile)), &preferences, None)
        .expect("the activated pack's theme resolves through the default store");
    assert_eq!(theme.name(), "Test syntax");
    // The parent reads this, so a child that returned early cannot pass for one
    // that resolved the theme.
    println!("resolved {}", theme.name());
}

#[test]
fn a_pack_theme_resolves_from_the_default_roots() {
    let home = tempfile::tempdir().expect("temp dir");
    let pack = tempfile::tempdir().expect("pack dir");
    write(
        pack.path(),
        "extension.toml",
        "schema_version = 1\nid = \"acpilot.test-pack\"\nname = \"Test pack\"\n\
         version = \"0.1.0\"\npublisher = \"acpilot\"\ndescription = \"A pack with a theme.\"\n\n\
         [[contributes]]\nkind = \"theme\"\npath = \"theme.toml\"\n",
    );
    write(
        pack.path(),
        "theme.toml",
        "schema_version = 1\nid = \"acpilot.test-syntax\"\nname = \"Test syntax\"\n\
         appearance = \"dark\"\nextends = \"acpilot.night-flight\"\n\n\
         [ui]\naccent = \"#ffd98a\"\n",
    );

    // The install the CLI makes, in the root the default resolves: a link, then a
    // profile that activates it. `Store::new` only names where that root put the
    // link. The resolution below reaches it through `ACPILOT_HOME` alone.
    acpilot_extensions::Store::new(home.path().join("extensions"))
        .link_from_dir(pack.path())
        .expect("the pack links");
    let profile = home.path().join("profiles/work");
    fs::create_dir_all(&profile).expect("profile dir");
    fs::write(
        profile.join("extensions.toml"),
        "schema_version = 1\nactive = [\"acpilot.test-pack\"]\n",
    )
    .expect("activation file");

    let child = Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", CHILD, "--nocapture"])
        .env("ACPILOT_HOME", home.path())
        .env(PROFILE_ENV, &profile)
        .output()
        .expect("run the child");
    let stdout = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success(),
        "the child failed:\n{}{}",
        stdout,
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(
        stdout.contains("resolved Test syntax"),
        "the child did not resolve the pack's theme:\n{stdout}"
    );
}

fn write(directory: &Path, name: &str, text: &str) {
    fs::write(directory.join(name), text).expect("pack file");
}
