//! A session's events, folded into the rows a Forge `VirtualList` draws.
//!
//! One ACP turn is thousands of updates: a text delta per token, a tool call that
//! announces itself and then patches its status twice, a plan that replaces the
//! one before it. A list that drew one row per event would scroll past the
//! answer. A list that folded by position would renumber every row when a tool
//! call patched. The row a person scrolled to would then move.
//!
//! So the first event that made a row keys it — the event's sequence, or the tool
//! call's id. Later events *change* that row rather than adding one. Text deltas
//! append to the open row of the same kind, which is why a turn arrives as one
//! growing paragraph instead of one word per line.
//!
//! The same fold runs for a live stream and for a transcript replay, because a
//! client that reconnected is reading the same events in the same order.

use std::collections::BTreeMap;

use acpilot_proto::event::{SessionEvent, SessionEventKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How the row looks and which part of the transcript it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    /// A prompt the person wrote.
    You,
    /// Assistant text.
    Agent,
    /// The agent's reasoning, folded to one line until a person opens it.
    Thought,
    /// A tool call, updated in place by its patches.
    Tool,
    /// A notice from the agent or the daemon.
    Notice,
    /// The agent's plan.
    Plan,
    /// The session's mode changed.
    Mode,
}

/// One drawn row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// Stable across a patch, a replay and a scroll. A Forge row template binds
    /// its `key` to this so the list can keep the row it is looking at.
    pub key: String,
    /// How the row is drawn.
    pub kind: RowKind,
    /// The one line a folded row shows.
    pub title: String,
    /// The body an open row shows. Empty when the row has nothing more to say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    /// The tool call's status, when the row is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl Row {
    /// The text a yank copies: the title, then the body when it is open.
    #[must_use]
    pub fn text(&self) -> String {
        if self.body.is_empty() {
            self.title.clone()
        } else {
            format!("{}\n{}", self.title, self.body)
        }
    }
}

/// The folded transcript.
#[derive(Debug, Clone, Default)]
pub struct Transcript {
    rows: Vec<Row>,
    /// The row the next delta of the same kind appends to. Cleared by a row of a
    /// different kind, so two turns cannot merge into one paragraph.
    open: Option<usize>,
    /// Tool-call id to its row, so a patch changes the call it names.
    tools: BTreeMap<String, usize>,
}

impl Transcript {
    /// An empty transcript.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every row, in the order it came.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// How many rows the list has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the transcript has nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The last `count` rows, which is what a list pinned to the bottom draws.
    #[must_use]
    pub fn tail(&self, count: usize) -> &[Row] {
        let start = self.rows.len().saturating_sub(count);
        &self.rows[start..]
    }

    /// Fold one event in.
    ///
    /// Returns whether a row changed. A delta on a closed row still changes it:
    /// the caller repaints the row, not the list.
    pub fn apply(&mut self, event: &SessionEvent) -> bool {
        match event.kind {
            SessionEventKind::MessageChunk => {
                let assistant =
                    event.payload.get("role").and_then(Value::as_str) == Some("assistant");
                let kind = if assistant {
                    RowKind::Agent
                } else {
                    RowKind::You
                };
                let title = if assistant { "Acpilot" } else { "You" };
                let Some(text) = content_text(&event.payload) else {
                    return false;
                };
                self.append_text(kind, title, &event_key(event), &text);
                true
            }
            SessionEventKind::Thought => {
                let Some(text) = content_text(&event.payload) else {
                    return false;
                };
                self.append_text(RowKind::Thought, "thinking", &event_key(event), &text);
                true
            }
            SessionEventKind::ToolCall => self.tool_call(event),
            SessionEventKind::Plan => {
                let Some(entries) = event.payload.get("entries").and_then(Value::as_array) else {
                    return false;
                };
                let body = entries
                    .iter()
                    .filter_map(|entry| entry.get("content").and_then(Value::as_str))
                    .map(|line| format!("• {line}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let row = Row {
                    key: event_key(event),
                    kind: RowKind::Plan,
                    title: "plan".to_owned(),
                    body,
                    status: None,
                };
                self.push(row);
                true
            }
            SessionEventKind::ModeChanged => {
                let Some(mode) = event.payload.get("mode_id").and_then(Value::as_str) else {
                    return false;
                };
                self.push(Row {
                    key: event_key(event),
                    kind: RowKind::Mode,
                    title: format!("mode · {mode}"),
                    body: String::new(),
                    status: None,
                });
                true
            }
            SessionEventKind::Notice => {
                let title = event
                    .payload
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("notice")
                    .to_owned();
                let body = event
                    .payload
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                self.push(Row {
                    key: event_key(event),
                    kind: RowKind::Notice,
                    title,
                    body,
                    status: None,
                });
                true
            }
            SessionEventKind::Compaction => {
                let title = event
                    .payload
                    .get("summary")
                    .and_then(Value::as_str)
                    .map_or_else(
                        || "context compacted".to_owned(),
                        |summary| format!("context compacted · {summary}"),
                    );
                self.push(Row {
                    key: event_key(event),
                    kind: RowKind::Notice,
                    title,
                    body: String::new(),
                    status: None,
                });
                true
            }
            // A changed command list is an input to the composer, not a line in
            // the conversation. Drawing it would put a settings change between two
            // turns.
            SessionEventKind::CommandsChanged => false,
        }
    }

    /// The state a document binds: one `rows` array, in draw order.
    #[must_use]
    pub fn state(&self) -> Value {
        json!({ "rows": self.rows })
    }

    /// The text of every row, which is what a yank of the whole transcript copies.
    #[must_use]
    pub fn text(&self) -> String {
        self.rows
            .iter()
            .map(Row::text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Append a delta to the open row of this kind, or start one.
    fn append_text(&mut self, kind: RowKind, title: &str, key: &str, text: &str) {
        if let Some(index) = self.open {
            let row = &mut self.rows[index];
            if row.kind == kind {
                row.body.push_str(text);
                return;
            }
        }
        let row = Row {
            key: key.to_owned(),
            kind,
            title: title.to_owned(),
            body: text.to_owned(),
            status: None,
        };
        self.open = Some(self.rows.len());
        self.rows.push(row);
    }

    /// A tool call's announcement, or the patch that updates it.
    fn tool_call(&mut self, event: &SessionEvent) -> bool {
        let Some(id) = event.payload.get("tool_call_id").and_then(Value::as_str) else {
            return false;
        };
        let patch = event.payload.get("patch").and_then(Value::as_bool) == Some(true);
        let title = event
            .payload
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let status = event
            .payload
            .get("status")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let detail = content_text(&event.payload);

        if let Some(&index) = self.tools.get(id) {
            let row = &mut self.rows[index];
            if let Some(title) = title {
                row.title = title;
            }
            if let Some(status) = status {
                row.status = Some(status);
            }
            if let Some(detail) = detail
                && !detail.is_empty()
            {
                if !row.body.is_empty() {
                    row.body.push('\n');
                }
                row.body.push_str(&detail);
            }
            self.open = None;
            return true;
        }

        if patch && title.is_none() {
            // A patch for a call this transcript never saw announce itself: a
            // replay started in the middle. There is no row to change and no name
            // to draw, so it is not a row. The next full call makes one.
            return false;
        }

        let index = self.rows.len();
        self.rows.push(Row {
            key: format!("tool-{id}"),
            kind: RowKind::Tool,
            title: title.unwrap_or_else(|| id.to_owned()),
            body: detail.unwrap_or_default(),
            status,
        });
        self.tools.insert(id.to_owned(), index);
        self.open = None;
        true
    }

    fn push(&mut self, row: Row) {
        self.open = None;
        self.rows.push(row);
    }
}

/// A row key that survives a replay. The daemon owns the event's sequence, not the
/// client, so two readers of the same transcript draw the same keys.
fn event_key(event: &SessionEvent) -> String {
    format!("e{}", event.seq)
}

/// The text a payload carries, from any of the shapes ACP uses for one.
///
/// A message chunk is `{"content":{"type":"text","text":…}}`. A tool call's
/// content is a list of blocks, where a text block sits one level deeper. Reading
/// only the message shape loses every tool result, which is the part a person
/// opens the row to read.
fn content_text(payload: &Value) -> Option<String> {
    let mut parts = Vec::new();
    collect_text(payload.get("content")?, &mut parts);
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn collect_text(value: &Value, parts: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_text(item, parts);
            }
        }
        Value::Object(map) => {
            // A content block wraps another block. A diff has a path and two
            // texts. Naming the path is the honest one-line summary, and the full
            // hunks stay the diff pane's job.
            if let Some(inner) = map.get("content") {
                collect_text(inner, parts);
            }
            if let Some(text) = map.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                parts.push(text.to_owned());
            }
            if map.get("type").and_then(Value::as_str) == Some("diff")
                && let Some(path) = map.get("path").and_then(Value::as_str)
            {
                parts.push(path.to_owned());
            }
        }
        Value::String(text) => parts.push(text.clone()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(seq: u64, kind: SessionEventKind, payload: Value) -> SessionEvent {
        SessionEvent {
            seq,
            session_id: "s1".to_owned(),
            kind,
            at: "2026-12-12T00:00:00Z".to_owned(),
            payload,
        }
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    #[test]
    fn a_turn_is_one_row_that_grows_rather_than_one_row_per_delta() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::MessageChunk,
            json!({ "role": "assistant", "content": text("Hel") }),
        ));
        transcript.apply(&event(
            2,
            SessionEventKind::MessageChunk,
            json!({ "role": "assistant", "content": text("lo") }),
        ));

        assert_eq!(transcript.len(), 1);
        assert_eq!(transcript.rows()[0].kind, RowKind::Agent);
        assert_eq!(transcript.rows()[0].body, "Hello");
        assert_eq!(
            transcript.rows()[0].key,
            "e1",
            "the first event owns the row"
        );
    }

    #[test]
    fn a_prompt_and_a_reply_are_two_rows_not_one() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::MessageChunk,
            json!({ "role": "user", "content": text("fix it") }),
        ));
        transcript.apply(&event(
            2,
            SessionEventKind::MessageChunk,
            json!({ "role": "assistant", "content": text("done") }),
        ));

        assert_eq!(transcript.len(), 2);
        assert_eq!(transcript.rows()[0].kind, RowKind::You);
        assert_eq!(transcript.rows()[1].kind, RowKind::Agent);
    }

    #[test]
    fn a_tool_call_patch_changes_its_row_instead_of_adding_one() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::ToolCall,
            json!({
                "tool_call_id": "call-1",
                "title": "Read src/main.rs",
                "status": "pending",
            }),
        ));
        transcript.apply(&event(
            2,
            SessionEventKind::ToolCall,
            json!({
                "tool_call_id": "call-1",
                "patch": true,
                "status": "completed",
            }),
        ));

        assert_eq!(transcript.len(), 1, "the patch changed the row it named");
        assert_eq!(transcript.rows()[0].title, "Read src/main.rs");
        assert_eq!(transcript.rows()[0].status.as_deref(), Some("completed"));
        assert_eq!(transcript.rows()[0].key, "tool-call-1");
    }

    #[test]
    fn a_patch_with_no_announcement_is_not_a_nameless_row() {
        let mut transcript = Transcript::new();
        assert!(!transcript.apply(&event(
            7,
            SessionEventKind::ToolCall,
            json!({ "tool_call_id": "call-9", "patch": true, "status": "completed" }),
        )));
        assert!(transcript.is_empty());
    }

    #[test]
    fn a_tool_result_is_read_from_the_block_shape_acp_sends() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::ToolCall,
            json!({
                "tool_call_id": "call-1",
                "title": "Run the tests",
                "content": [
                    { "type": "content", "content": text("all 35 pass") },
                    { "type": "diff", "path": "src/lib.rs", "oldText": "a", "newText": "b" }
                ],
            }),
        ));

        assert_eq!(transcript.rows()[0].body, "all 35 pass\nsrc/lib.rs");
    }

    #[test]
    fn a_plan_is_one_row_of_its_entries() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::Plan,
            json!({
                "entries": [
                    { "content": "read the file" },
                    { "content": "change the line" }
                ]
            }),
        ));

        assert_eq!(transcript.rows()[0].kind, RowKind::Plan);
        assert_eq!(
            transcript.rows()[0].body,
            "• read the file\n• change the line"
        );
    }

    #[test]
    fn a_changed_command_list_is_not_a_line_in_the_conversation() {
        let mut transcript = Transcript::new();
        assert!(!transcript.apply(&event(
            1,
            SessionEventKind::CommandsChanged,
            json!({ "commands": [] }),
        )));
        assert!(transcript.is_empty());
    }

    #[test]
    fn the_state_a_document_binds_carries_the_rows_in_draw_order() {
        let mut transcript = Transcript::new();
        transcript.apply(&event(
            1,
            SessionEventKind::MessageChunk,
            json!({ "role": "assistant", "content": text("hi") }),
        ));

        let state = transcript.state();
        assert_eq!(state["rows"][0]["kind"], "agent");
        assert_eq!(state["rows"][0]["key"], "e1");
        assert_eq!(state["rows"][0]["title"], "Acpilot");
    }

    #[test]
    fn tail_is_the_last_rows_without_moving_the_list() {
        let mut transcript = Transcript::new();
        for seq in 1..=5 {
            transcript.apply(&event(
                seq,
                SessionEventKind::Notice,
                json!({ "title": format!("note {seq}") }),
            ));
        }

        assert_eq!(transcript.tail(2).len(), 2);
        assert_eq!(transcript.tail(2)[0].title, "note 4");
        assert_eq!(transcript.rows().len(), 5);
    }
}
