//! Crash reports: none by default, and this build sends none at all.
//!
//! P12-5 asks for no telemetry unless a person turns some on. It also asks for a
//! documented payload when they do. This module holds both halves. [`Consent`] reads
//! the `[telemetry]` table, [`crash_report`] builds the record, and [`install`]
//! answers what a panic in this process would do.
//!
//! The sender is the one piece this build does not carry. [`REPORTER`] is `false`,
//! so a profile that asks for crash reports gets a log line saying nothing left the
//! process.
//! The field list is the contract a build with a sender inherits, and the test
//! beside it fails when a field arrives without a row in the reference page.

use serde::Serialize;

/// Whether this build carries a crash reporter.
///
/// `false` is a fact about the binary rather than a setting. No dependency opens a
/// connection on this build's behalf, so no file can turn one on.
pub const REPORTER: bool = false;

/// The field names a report carries, in the order the reference page lists them.
pub const FIELDS: [&str; 5] = ["version", "os", "arch", "message", "at"];

/// Whether a profile asked for crash reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Consent {
    asked: bool,
}

impl Consent {
    /// Read the `[telemetry]` table's answer.
    #[must_use]
    pub fn from_ask(ask: Option<bool>) -> Self {
        Self {
            asked: ask == Some(true),
        }
    }

    /// Whether a panic in this process would send anything.
    #[must_use]
    pub fn collects(self) -> bool {
        self.asked && REPORTER
    }

    /// Whether a profile asked for reports this build cannot send.
    #[must_use]
    pub fn refused(self) -> bool {
        self.asked && !REPORTER
    }
}

/// What [`install`] decided for this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reporting {
    /// No reporter, and nobody asked for one.
    Off,
    /// A profile asked, and this build said so instead of pretending.
    Refused,
}

/// Arm crash reporting for this process, or say why no report can follow.
pub fn install(consent: Consent) -> Reporting {
    if consent.refused() {
        tracing::warn!(
            "`[telemetry] crash_reports = true` asks for reports this build cannot send: \
             no reporter is compiled in, so nothing left this process"
        );
        return Reporting::Refused;
    }
    Reporting::Off
}

/// One crash report, field by field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CrashReport {
    /// The release tag this build reports, `acpilot_core::VERSION`.
    pub version: &'static str,
    /// The operating system, `std::env::consts::OS`.
    pub os: &'static str,
    /// The processor architecture, `std::env::consts::ARCH`.
    pub arch: &'static str,
    /// The panic message, as the panic wrote it.
    pub message: String,
    /// `file:line` of the panic, with every directory dropped.
    pub at: String,
}

/// The record a report would carry, and nothing else.
///
/// The location keeps the file's name and not its directory, because an absolute
/// path names the machine and the account that built the binary.
#[must_use]
pub fn crash_report(message: &str, location: &std::panic::Location<'_>) -> CrashReport {
    CrashReport {
        version: acpilot_core::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        message: message.to_owned(),
        at: format!("{}:{}", file_name(location.file()), location.line()),
    }
}

/// The last segment of a path, on either separator.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panic location from this file, so the trimming has a directory to drop.
    #[track_caller]
    fn here() -> &'static std::panic::Location<'static> {
        std::panic::Location::caller()
    }

    #[test]
    fn a_profile_that_says_nothing_collects_nothing() {
        let consent = Consent::from_ask(None);
        assert!(!consent.collects());
        assert!(!consent.refused());
        assert_eq!(install(consent), Reporting::Off);
    }

    #[test]
    fn turning_reports_off_is_the_same_off() {
        let consent = Consent::from_ask(Some(false));
        assert!(!consent.collects());
        assert!(!consent.refused());
        assert_eq!(install(consent), Reporting::Off);
    }

    #[test]
    fn asking_for_reports_gets_a_refusal_rather_than_a_silent_promise() {
        let consent = Consent::from_ask(Some(true));
        assert!(!consent.collects(), "no reporter is compiled in");
        assert!(consent.refused());
        assert_eq!(install(consent), Reporting::Refused);
    }

    #[test]
    fn the_report_carries_exactly_the_documented_fields() {
        let report = crash_report("boom", here());
        let value = serde_json::to_value(&report).expect("a report serialises");
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("a report is an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut documented = FIELDS.to_vec();
        documented.sort_unstable();
        assert_eq!(keys, documented, "the page and the payload disagree");
    }

    #[test]
    fn a_location_keeps_no_directory() {
        let report = crash_report("boom", here());
        let (file, line) = report.at.rsplit_once(':').expect("file:line");
        assert_eq!(file, "telemetry.rs");
        assert!(!line.is_empty(), "{}", report.at);
        assert!(
            !report.at.contains('/') && !report.at.contains('\\'),
            "a directory names the machine that built the binary: {}",
            report.at
        );
    }
}
