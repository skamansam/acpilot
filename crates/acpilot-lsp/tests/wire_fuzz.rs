//! Hostile bytes at the `Content-Length` reader.
//!
//! [`wire::read_message`] reads a stream another program writes. A language server
//! that a workspace's tooling wrote, or a transport something else shares, decides
//! every header and every byte count. So the properties here are about bad input
//! rather than about the happy path: the reader must end, must not allocate past
//! its ceiling, and must never hand a short body to the JSON parser as a message.

use acpilot_lsp::wire::{self, FramingError, MAX_CONTENT_LENGTH};
use proptest::prelude::*;
use tokio::io::{AsyncWriteExt, BufReader, duplex};

/// What one read of the parser produced, flattened so a property can match on it.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// One message, with the bytes the parser handed back.
    Message(Vec<u8>),
    /// A clean end: the peer closed between messages.
    End,
    /// The framing failed, by kind rather than by message text.
    Failed(&'static str),
}

fn kind(error: &FramingError) -> &'static str {
    match error {
        FramingError::Io(_) => "io",
        FramingError::MissingContentLength => "missing",
        FramingError::InvalidContentLength(_) => "invalid",
        FramingError::TooLarge(_) => "too-large",
        FramingError::Truncated(..) => "truncated",
        FramingError::InvalidHeader => "header",
    }
}

/// Read messages from `bytes` until the stream ends or the reader refuses.
///
/// The cap is a test guard, not a parser limit. A stream that keeps producing
/// zero-length messages consumes bytes each time and ends. A loop with no bound
/// hangs a suite rather than failing it, though.
fn parse(bytes: &[u8]) -> Vec<Outcome> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime");
    runtime.block_on(async {
        let mut reader = BufReader::new(bytes);
        let mut outcomes = Vec::new();
        for _ in 0..64 {
            match wire::read_message(&mut reader).await {
                Ok(Some(body)) => outcomes.push(Outcome::Message(body)),
                Ok(None) => {
                    outcomes.push(Outcome::End);
                    break;
                }
                Err(error) => {
                    outcomes.push(Outcome::Failed(kind(&error)));
                    break;
                }
            }
        }
        outcomes
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    /// Any byte stream at all ends in one of three ways, and a returned body is
    /// never larger than the ceiling the reader advertises.
    #[test]
    fn arbitrary_bytes_end_in_a_message_a_clean_end_or_a_refusal(
        bytes in prop::collection::vec(any::<u8>(), 0..4096)
    ) {
        let outcomes = parse(&bytes);
        prop_assert!(!outcomes.is_empty(), "the parser must decide something");
        let last = outcomes.last().expect("non-empty");
        prop_assert!(
            matches!(last, Outcome::Message(_) | Outcome::End | Outcome::Failed(_)),
            "{last:?}"
        );
        for outcome in &outcomes {
            if let Outcome::Message(body) = outcome {
                prop_assert!(body.len() <= MAX_CONTENT_LENGTH);
            }
        }
    }

    /// The reader refuses a header over the ceiling before a body exists. A
    /// `usize` overflow is an invalid value rather than a huge allocation.
    #[test]
    fn a_declared_length_over_the_ceiling_is_refused(
        length in any::<u64>(),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut raw = format!("Content-Length: {length}\r\n\r\n").into_bytes();
        raw.extend_from_slice(&body);
        let outcomes = parse(&raw);
        match outcomes.first().expect("one outcome") {
            Outcome::Failed("too-large") | Outcome::Failed("invalid") => {}
            other => prop_assert!(false, "length {length} produced {other:?}"),
        }
    }

    /// The reader returns a message only for the bytes the header promised. A
    /// count larger than the stream is a truncation, never a short message.
    #[test]
    fn a_body_shorter_than_its_length_is_a_truncation(
        body in prop::collection::vec(any::<u8>(), 0..2048),
        extra in 1usize..64,
    ) {
        let length = body.len() + extra;
        let mut raw = format!("Content-Length: {length}\r\n\r\n").into_bytes();
        raw.extend_from_slice(&body);
        let outcomes = parse(&raw);
        prop_assert_eq!(
            outcomes.first(),
            Some(&Outcome::Failed("truncated")),
            "a {}-byte stream claimed {} bytes",
            body.len(),
            length
        );
    }

    /// A length that fits the stream returns exactly that prefix, whatever bytes
    /// follow. The header decides framing, not what the body looks like.
    #[test]
    fn a_length_that_fits_returns_exactly_that_many_bytes(
        body in prop::collection::vec(any::<u8>(), 0..2048),
        tail in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let length = body.len();
        let mut raw = format!("Content-Length: {length}\r\n\r\n").into_bytes();
        raw.extend_from_slice(&body);
        raw.extend_from_slice(&tail);
        let outcomes = parse(&raw);
        prop_assert_eq!(
            outcomes.first(),
            Some(&Outcome::Message(body)),
            "the first message is the declared prefix"
        );
    }

    /// Anything the writer accepts the reader gives back unchanged, including
    /// bytes that spell a header or a body delimiter.
    #[test]
    fn any_written_body_reads_back_identically(
        body in prop::collection::vec(any::<u8>(), 0..4096)
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime");
        let read = runtime.block_on(async {
            let (mut writer, reader) = duplex(8192);
            wire::write_message(&mut writer, &body).await.expect("a small body writes");
            writer.shutdown().await.expect("close");
            let mut reader = BufReader::new(reader);
            wire::read_message(&mut reader).await.expect("framing")
        });
        prop_assert_eq!(read, Some(body));
    }
}
