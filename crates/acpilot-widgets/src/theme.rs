//! The bridge from acpilot's theme cascade to the colours a Forge host draws.
//!
//! acpilot has one theme file per look and ten UI tokens every surface reads
//! through [`AppliedTheme`]. Forge carries its own colour vocabulary, because the
//! components it wraps came from a different product. A second theme file would
//! drift the first time somebody edited one. So the mapping lives here: one table,
//! one answer, and the same word for the same colour in the terminal, the window
//! and a document.
//!
//! [`Bridge::observe`] is the live path. It reports a theme once, when the one the
//! daemon resolved differs from the one already drawn, so a `prefs` frame that
//! changed nothing does not repaint every bound prop.

use std::collections::BTreeMap;

use acpilot_extensions::theme::AppliedTheme;
use acpilot_palette::UiToken;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One colour map in Forge's theme vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeTheme {
    /// The theme's display name, for the host's theme picker.
    pub name: String,
    /// `dark` or `light`, which the host uses for native chrome.
    pub mode: String,
    /// Forge colour key to `#rrggbb`.
    pub colors: BTreeMap<String, String>,
}

impl ForgeTheme {
    /// Translate an applied acpilot theme.
    #[must_use]
    pub fn from_applied(theme: &AppliedTheme) -> Self {
        let colors = MAPPING
            .iter()
            .map(|(key, token)| ((*key).to_owned(), hex(theme.color(*token))))
            .collect();
        Self {
            name: theme.name().to_owned(),
            mode: if theme.is_dark() { "dark" } else { "light" }.to_owned(),
            colors,
        }
    }

    /// The theme as the object a Forge host takes.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!(self)
    }

    /// The control message that repaints a running host.
    ///
    /// One shape, `{"type":"theme","theme":…}`, so a host reads a theme the same
    /// way whether it arrived on connect or after a save.
    #[must_use]
    pub fn update_message(&self) -> Value {
        json!({ "type": "theme", "theme": self })
    }

    /// A colour by its Forge key.
    #[must_use]
    pub fn color(&self, key: &str) -> Option<&str> {
        self.colors.get(key).map(String::as_str)
    }
}

/// The tokens every surface agrees on, and the Forge key each one paints.
///
/// The list is deliberately short. A Forge key with no acpilot token behind it
/// keeps the host's own default. Inventing a colour would make one component
/// disagree with the theme a person chose.
pub const MAPPING: [(&str, UiToken); 25] = [
    ("background", UiToken::Bg),
    ("foreground", UiToken::Text),
    ("border", UiToken::Border),
    ("muted.foreground", UiToken::TextMuted),
    ("muted.background", UiToken::BgPanel),
    ("panel.background", UiToken::BgPanel),
    ("title_bar.background", UiToken::BgPanel),
    ("title_bar.border", UiToken::Border),
    ("primary.background", UiToken::Accent),
    ("primary.foreground", UiToken::Text),
    ("primary.hover.background", UiToken::AccentHigh),
    ("primary.active.background", UiToken::AccentHigh),
    ("accent.background", UiToken::Accent),
    ("accent.foreground", UiToken::Text),
    ("danger.background", UiToken::Danger),
    ("success.background", UiToken::Success),
    ("warning.background", UiToken::Warning),
    ("base.red", UiToken::Danger),
    ("base.green", UiToken::Success),
    ("base.yellow", UiToken::Warning),
    ("tab.active.foreground", UiToken::Accent),
    ("tab.foreground", UiToken::TextMuted),
    ("list.active.background", UiToken::Accent),
    ("list.active.border", UiToken::Accent),
    ("scrollbar.thumb.background", UiToken::Border),
];

/// Reports the theme a host should draw, once per change.
///
/// A client keeps one of these for the life of its window. The first `observe`
/// always reports, because the host starts with no theme at all.
#[derive(Debug, Default)]
pub struct Bridge {
    seen: Option<Signature>,
}

/// What the last report contained, cheap enough to compare on every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Signature {
    id: String,
    colors: Vec<u32>,
}

impl Bridge {
    /// A bridge that reported nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The theme a host should draw, or `None` when the last one still stands.
    pub fn observe(&mut self, theme: &AppliedTheme) -> Option<ForgeTheme> {
        let signature = Signature {
            id: theme.id().to_owned(),
            colors: UiToken::ALL.iter().map(|token| theme.ui(*token)).collect(),
        };
        if self.seen.as_ref() == Some(&signature) {
            return None;
        }
        self.seen = Some(signature);
        Some(ForgeTheme::from_applied(theme))
    }

    /// Forget the last report, so the next observation reports again.
    ///
    /// A host that reloaded a document has no theme until it receives one, even
    /// when the theme did not change.
    pub fn forget(&mut self) {
        self.seen = None;
    }
}

/// `#rrggbb`, the spelling both a Forge theme file and CSS take.
fn hex(color: acpilot_palette::Color) -> String {
    color.to_string()
}

#[cfg(test)]
mod tests {
    use acpilot_extensions::{builtin, loader::LoadedExtension};

    use super::*;

    fn theme() -> AppliedTheme {
        let extensions: Vec<LoadedExtension> =
            builtin::load_all().expect("the built-in extensions load");
        AppliedTheme::from_extensions(&extensions, "acpilot.night-flight")
            .expect("night-flight resolves")
    }

    #[test]
    fn the_theme_name_and_mode_come_from_the_one_acpilot_resolved() {
        let applied = theme();
        let forge = ForgeTheme::from_applied(&applied);

        assert_eq!(forge.name, "Night flight");
        assert_eq!(forge.mode, "dark");
    }

    #[test]
    fn every_ui_token_reaches_the_forge_key_that_paints_it() {
        let applied = theme();
        let forge = ForgeTheme::from_applied(&applied);

        assert_eq!(forge.color("background"), Some("#070d18"));
        assert_eq!(forge.color("foreground"), Some("#e8edf6"));
        assert_eq!(forge.color("panel.background"), Some("#141e33"));
        assert_eq!(forge.color("primary.background"), Some("#f7c65c"));
        assert_eq!(forge.color("danger.background"), Some("#ff7a7a"));
    }

    #[test]
    fn a_theme_is_reported_once_per_change() {
        let applied = theme();
        let mut bridge = Bridge::new();

        assert!(
            bridge.observe(&applied).is_some(),
            "the host starts with none"
        );
        assert!(
            bridge.observe(&applied).is_none(),
            "a frame that changed nothing repaints nothing"
        );
    }

    #[test]
    fn a_reloaded_document_is_sent_the_theme_again() {
        let applied = theme();
        let mut bridge = Bridge::new();
        bridge.observe(&applied);
        bridge.forget();

        assert!(bridge.observe(&applied).is_some());
    }

    #[test]
    fn the_live_path_is_one_message_shape() {
        let forge = ForgeTheme::from_applied(&theme());
        let message = forge.update_message();

        assert_eq!(message["type"], "theme");
        assert_eq!(message["theme"]["colors"]["background"], "#070d18");
    }
}
