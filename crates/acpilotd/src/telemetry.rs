//! Crash reports: none by default, and this build asks before it sends one.
//!
//! P12-5 asks for no telemetry unless a person turns some on. It also asks for a
//! documented payload when they do. This module holds both halves. [`Consent`] reads
//! the `[telemetry]` table, [`crash_report`] builds the record, and [`install`]
//! answers what a panic in this process would do.
//!
//! A report leaves the process only when three things hold. The build carries the
//! `crash-reports` feature, a profile sets `crash_reports = true`, and `[telemetry]
//! dsn` names a destination. A default build reports [`REPORTER`] as false, so no
//! setting can turn one on, and the log says so instead of pretending.
//!
//! The field list is the contract the sender inherits, and the test beside it fails
//! when a field arrives without a row in the reference page.

use serde::Serialize;

/// Whether this build carries a crash reporter.
///
/// `true` only with the `crash-reports` feature, which adds the `sentry` client. The
/// constant is a fact about the binary rather than a setting. A default build has no
/// code path that opens a connection on its own.
pub const REPORTER: bool = cfg!(feature = "crash-reports");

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

    /// Whether a profile asked for reports at all.
    #[must_use]
    pub fn asked(self) -> bool {
        self.asked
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
    /// A profile asked, and `[telemetry] dsn` names no destination, so a report
    /// would go nowhere.
    NoDsn,
    /// The client sends one report to the named project when this process panics.
    Armed,
}

/// The decision, and the client that keeps it armed.
///
/// A caller holds this value for the life of the process. [`install`] returns it
/// rather than a bare [`Reporting`] because dropping it disarms the client.
#[must_use = "dropping this disarms crash reporting"]
pub struct Installed {
    reporting: Reporting,
    /// Held for its drop, which disarms the client. The name says the field is not
    /// read on purpose.
    #[cfg(feature = "crash-reports")]
    _guard: Option<sentry::ClientInitGuard>,
}

impl Installed {
    fn new(reporting: Reporting) -> Self {
        Self {
            reporting,
            #[cfg(feature = "crash-reports")]
            _guard: None,
        }
    }

    #[cfg(feature = "crash-reports")]
    fn armed(guard: sentry::ClientInitGuard) -> Self {
        Self {
            reporting: Reporting::Armed,
            _guard: Some(guard),
        }
    }

    /// What this process will do if it panics.
    #[must_use]
    pub fn reporting(&self) -> Reporting {
        self.reporting
    }
}

/// Arm crash reporting for this process, or say why no report can follow.
///
/// `dsn` is `[telemetry] dsn`, and it is the destination rather than the switch: a
/// report needs both the ask and a project to send it to.
pub fn install(consent: Consent, dsn: Option<&str>) -> Installed {
    if !consent.asked() {
        return Installed::new(Reporting::Off);
    }
    if !REPORTER {
        tracing::warn!(
            "`[telemetry] crash_reports = true` asks for reports this build cannot send: \
             no reporter is compiled in, so nothing left this process"
        );
        return Installed::new(Reporting::Refused);
    }
    let Some(dsn) = dsn else {
        tracing::warn!(
            "`[telemetry] crash_reports = true` and `[telemetry] dsn` is unset: \
             there is no project to send a report to, so nothing left this process"
        );
        return Installed::new(Reporting::NoDsn);
    };
    #[cfg(feature = "crash-reports")]
    {
        match sender::arm(dsn) {
            Ok(guard) => Installed::armed(guard),
            Err(refusal) => {
                tracing::warn!(
                    reason = refusal.message(),
                    "no report can be sent, so nothing left this process"
                );
                Installed::new(Reporting::NoDsn)
            }
        }
    }
    #[cfg(not(feature = "crash-reports"))]
    {
        let _ = dsn;
        Installed::new(Reporting::Refused)
    }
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

/// The `sentry` client the `crash-reports` feature adds.
///
/// Three choices keep the payload to the documented fields. The client keeps no
/// default integrations, so no session, log or context integration observes this
/// process. A hook built here reads the panic itself rather than a stack trace. The
/// event carries the message and four tags, and nothing else.
#[cfg(feature = "crash-reports")]
mod sender {
    use std::net::IpAddr;
    use std::sync::Arc;
    use std::time::Duration;

    use sentry::protocol::{Event, Level};
    use sentry::transports::ReqwestHttpTransportOptions;
    use sentry::types::Scheme;
    use sentry::{ClientInitGuard, ClientOptions, TransportOptions};

    use super::{CrashReport, crash_report};

    /// The most time a panic may spend flushing its one report.
    const FLUSH: Duration = Duration::from_secs(2);

    /// The most time one upload may take, response body included.
    ///
    /// A receiver that stops halfway through a response would otherwise hold the
    /// transport's worker open, and the guard's drop waits for that worker.
    const UPLOAD: Duration = Duration::from_secs(10);

    /// The most time a connection may take to open.
    const CONNECT: Duration = Duration::from_secs(5);

    /// Why a destination cannot be used.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Refusal {
        /// The text is not a Sentry DSN.
        NotADsn,
        /// The DSN sends over plaintext to a host this machine cannot vouch for.
        Plaintext,
    }

    impl Refusal {
        /// The sentence the daemon logs.
        pub(super) fn message(self) -> &'static str {
            match self {
                Self::NotADsn => "`[telemetry] dsn` is not a Sentry DSN",
                Self::Plaintext => {
                    "`[telemetry] dsn` names `http://` for a host that is not this machine, \
                     so the report would travel in the clear"
                }
            }
        }
    }

    /// Whether `host` names this machine.
    fn loopback(host: &str) -> bool {
        host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    }

    /// Start a client for `dsn` and arm the panic hook.
    ///
    /// A refusal names the problem rather than arming a client that would silently
    /// drop every event.
    pub(super) fn arm(dsn: &str) -> Result<ClientInitGuard, Refusal> {
        let parsed: sentry::types::Dsn = dsn.parse().map_err(|_| Refusal::NotADsn)?;
        if parsed.scheme() == Scheme::Http && !loopback(parsed.host()) {
            return Err(Refusal::Plaintext);
        }
        // This code builds the client rather than the SDK. It keeps the system proxy
        // rules, and their exclusions. It refuses an invalid certificate whatever
        // `SSL_VERIFY` says. It bounds each upload.
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT)
            .timeout(UPLOAD)
            .danger_accept_invalid_certs(false)
            .build()
            .map_err(|_| Refusal::NotADsn)?;
        let transport_client = client;
        let mut options = ClientOptions::default()
            .dsn(dsn)
            .maybe_release(Some(acpilot_core::VERSION))
            // The SDK defaults to `development`, which is a guess this build can
            // make correctly: a debug build is not a release archive.
            .environment(if cfg!(debug_assertions) {
                "development"
            } else {
                "production"
            })
            .send_default_pii(false)
            .attach_stacktrace(false)
            .default_integrations(false);
        // This closure builds the transport, so the process environment cannot decide
        // it, and the client above is the one it uses.
        options.transport = Some(Arc::new(move |options: &ClientOptions| {
            // The client asks for a transport only when its options carry a DSN, and
            // these always do.
            let transport_options = TransportOptions::try_from_client_options(options)
                .expect("a client with a DSN has transport options");
            let transport = ReqwestHttpTransportOptions::from(transport_options)
                .with_client(transport_client.clone())
                .build();
            Arc::new(transport) as Arc<dyn sentry::Transport>
        }));
        let guard = sentry::init(options);
        // The client rather than the hub: a panic can happen on any thread, and a
        // thread's hub has no client of its own.
        let Some(client) = sentry::Hub::current().client() else {
            return Err(Refusal::NotADsn);
        };
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(location) = info.location() {
                client.capture_event(event(crash_report(&message(info), location)), None);
                // The process may end as soon as this hook returns, so the report is
                // flushed here rather than left to the guard's drop.
                client.flush(Some(FLUSH));
            }
            previous(info);
        }));
        Ok(guard)
    }

    /// The panic's own words, for the `message` field.
    fn message(info: &std::panic::PanicHookInfo<'_>) -> String {
        let payload = info.payload();
        if let Some(text) = payload.downcast_ref::<&str>() {
            return (*text).to_owned();
        }
        if let Some(text) = payload.downcast_ref::<String>() {
            return text.clone();
        }
        "a panic with no message".to_owned()
    }

    /// One event: the message, and the four tags the reference page lists.
    pub(super) fn event(report: CrashReport) -> Event<'static> {
        let mut event = Event {
            level: Level::Fatal,
            message: Some(report.message),
            ..Event::default()
        };
        event
            .tags
            .insert("version".to_owned(), report.version.to_owned());
        event.tags.insert("os".to_owned(), report.os.to_owned());
        event.tags.insert("arch".to_owned(), report.arch.to_owned());
        event.tags.insert("at".to_owned(), report.at);
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panic location from this file, so the trimming has a directory to drop.
    #[track_caller]
    fn here() -> &'static std::panic::Location<'static> {
        std::panic::Location::caller()
    }

    /// One hook at a time.
    ///
    /// A client and its panic hook are process-wide. Two tests that arm one at the
    /// same time would race, and the loser's panic would go to the winner's
    /// destination.
    #[cfg(feature = "crash-reports")]
    static HOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Hold the hook for the length of one test, poisoned or not.
    #[cfg(feature = "crash-reports")]
    fn hook() -> std::sync::MutexGuard<'static, ()> {
        HOOK.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn a_profile_that_says_nothing_collects_nothing() {
        let consent = Consent::from_ask(None);
        assert!(!consent.asked());
        assert!(!consent.collects());
        assert!(!consent.refused());
        assert_eq!(install(consent, None).reporting(), Reporting::Off);
    }

    #[test]
    fn turning_reports_off_is_the_same_off() {
        let consent = Consent::from_ask(Some(false));
        assert!(!consent.asked());
        assert!(!consent.collects());
        assert!(!consent.refused());
        assert_eq!(
            install(consent, Some("https://key@sentry.invalid/1")).reporting(),
            Reporting::Off,
            "a DSN is a destination, not a switch"
        );
    }

    #[test]
    fn asking_for_reports_is_answered_rather_than_ignored() {
        let consent = Consent::from_ask(Some(true));
        assert!(consent.asked());
        assert_eq!(consent.collects(), REPORTER);
        assert_eq!(consent.refused(), !REPORTER);
        let reporting = install(consent, None).reporting();
        if REPORTER {
            assert_eq!(
                reporting,
                Reporting::NoDsn,
                "an armed client with no destination sends nothing"
            );
        } else {
            assert_eq!(reporting, Reporting::Refused);
        }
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

    #[cfg(feature = "crash-reports")]
    #[test]
    fn the_event_carries_the_documented_fields() {
        let event = sender::event(crash_report("boom", here()));
        let mut keys: Vec<String> = event.tags.keys().cloned().collect();
        if event.message.is_some() {
            keys.push("message".to_owned());
        }
        keys.sort_unstable();
        let mut documented: Vec<String> = FIELDS.iter().map(|name| (*name).to_owned()).collect();
        documented.sort_unstable();
        assert_eq!(keys, documented, "the page and the event disagree");
        assert_eq!(event.level, sentry::protocol::Level::Fatal);
    }

    #[cfg(feature = "crash-reports")]
    #[test]
    fn text_that_is_not_a_dsn_arms_nothing() {
        let _hook = hook();
        assert_eq!(
            sender::arm("not a dsn").err(),
            Some(sender::Refusal::NotADsn)
        );
        assert!(sender::arm("https://key@sentry.invalid/1").is_ok());
    }

    /// The sender refuses a plaintext destination unless it names this machine.
    #[cfg(feature = "crash-reports")]
    #[test]
    fn a_plaintext_destination_needs_a_loopback_host() {
        let _hook = hook();
        assert_eq!(
            sender::arm("http://key@sentry.invalid/1").err(),
            Some(sender::Refusal::Plaintext)
        );
        assert!(sender::arm("http://key@127.0.0.1:9/1").is_ok());
        assert!(sender::arm("http://key@localhost:9/1").is_ok());
    }

    /// A panic reaches the store endpoint the DSN names, with the documented fields.
    ///
    /// The listener is this test's own, so the report never leaves the machine. It
    /// proves the hook, the client and the wire request agree, which a test of the
    /// event alone cannot.
    #[cfg(feature = "crash-reports")]
    #[test]
    fn a_panic_reaches_the_destination_the_dsn_names() {
        let _hook = hook();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().expect("the bound address").port();
        let dsn = format!("http://key@127.0.0.1:{port}/7");
        // The listener answers on its own thread. The sender may write the request
        // from inside the panic hook, so a reader that waited until after the panic
        // would meet itself.
        let reader = std::thread::spawn(move || accept_one(listener));
        let guard = sender::arm(&dsn).expect("a DSN this test wrote");

        let _ = std::panic::catch_unwind(|| panic!("the sender says boom"));

        let request = reader
            .join()
            .expect("the reader thread")
            .expect("the client connects within the deadline");
        drop(guard);

        assert!(
            request.starts_with("POST /api/7/envelope/ HTTP/1.1\r\n"),
            "the DSN's project is the path: {request}"
        );
        assert!(
            request.to_ascii_lowercase().contains("sentry_key=key"),
            "the public key travels in the auth header: {request}"
        );
        assert!(
            request.contains("\"message\":\"the sender says boom\""),
            "{request}"
        );
        assert!(request.contains("\"at\":\"telemetry.rs:"), "{request}");
        assert!(request.contains("\"os\":\""), "{request}");
        assert!(request.contains("\"arch\":\""), "{request}");
        assert!(request.contains("\"version\":\""), "{request}");
    }

    /// The first request to arrive, or `None` once the deadline passes.
    ///
    /// A deadline rather than a blocking `accept`: a report that never arrives must
    /// fail this test instead of holding CI open.
    #[cfg(feature = "crash-reports")]
    fn accept_one(listener: std::net::TcpListener) -> Option<String> {
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).expect("a blocking stream");
                    return Some(read_request(&mut stream));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(error) => panic!("the listener failed: {error}"),
            }
        }
    }

    /// Read one HTTP request, then answer it so the client stops waiting.
    #[cfg(feature = "crash-reports")]
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        use std::io::{Read, Write};

        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .expect("a read timeout");
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 1024];
        loop {
            if let Some(start) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buffer[..start]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buffer.len() >= start + 4 + length {
                    break;
                }
            }
            let read = stream.read(&mut chunk).expect("a request");
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
            .expect("an answer");
        String::from_utf8_lossy(&buffer).into_owned()
    }
}
