//! The editor pane: a real document, its parse, and what a key does to it.
//!
//! The design pass drew the editor from a mock (`acpilot_demo::editor`). This is
//! the pane behind that drawing. The shape it draws is unchanged: a tab, a
//! gutter with line numbers and git markers, a current line, a caret. The mock
//! was designed to be replaced by exactly this.
//!
//! What it holds is [`acpilot_text::Document`]: a rope, a caret set and an undo
//! history, the same one the desktop app and the browser will hold. Scrolling,
//! clipping and caret arithmetic are [`acpilot_text::pane`]'s, so this module
//! decides only what a *key* means and what a *frame* looks like.
//!
//! Three separations worth keeping:
//!
//! - **Movement is an intent, not a byte.** [`EditorPane::move_caret`] takes rows
//!   and columns so the Vim layer (P6-5) and the arrow keys reach the same code,
//!   and `h j k l` here is a keymap decision, not an editor one.
//! - **Painting answers in tokens, not colours.** A [`Run`] names a
//!   [`SyntaxToken`] and the pane's theme turns it into a terminal colour, which
//!   is the same rule the highlighter and the theme files already follow.
//! - **The prompt is a mode of the pane, not of the app.** `/` and `Ctrl-G` are
//!   the editor's, and while one is up every key is text: a find box that let `j`
//!   through would move the caret out from under the query being typed.
//!
//! Insert mode is the first half of P6-5 and saving through the daemon is P7-10:
//! the buffer can be typed into and undone in this build, and a save is a notice
//! that names the task which would write it. The pane says which mode it is in,
//! because a keyboard that silently stopped typing is indistinguishable from one
//! that broke.

use acpilot_demo::EditorBuffer;
use acpilot_git::{LineChange, LineChanges};
// The theme's token set, not this crate's. A run names a token, and the theme
// decides the colour. A theme file and the highlighter already agree on that.
// `acpilot-extensions` re-exports the palette's. This is the same type
// `Highlights` answers with.
use acpilot_extensions::theme::SyntaxToken;
use acpilot_text::buffer::Buffer;
use acpilot_text::edit::{Edit, IndentMode, IndentStyle};
use acpilot_text::highlight::{Grammars, Highlights, Span};
use acpilot_text::pane::{Cell, Find, Hit, Row, Viewport, bracket_at, parse_position};
use acpilot_text::{Document, LineColumn, Selection, Selections};
use std::ops::Range;
use std::time::Instant;

/// Which mode the pane's keys are in.
///
/// Three, because one is not enough. A pane that is always insert cannot move
/// with `hjkl`, and one that is always normal cannot be typed into. A pane with
/// no visual mode cannot say which run a command is about. The keymap layer
/// decides which spelling the commands take: Vim's or a modeless editor's. That
/// layer is the half of P6-5 still open. The pane knows only that one mode's
/// keys are text and the others' are commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Keys are commands: motion, search, and the way into the others.
    #[default]
    Normal,
    /// Keys are text.
    Insert,
    /// Motions extend a selection instead of moving a bare caret.
    Visual,
}

impl Mode {
    /// What the status line and the pane's title call it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Insert => "insert",
            Self::Visual => "visual",
        }
    }
}

/// Which prompt is up, and what has been typed into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// `/` — a search, applied as it is typed.
    Find,
    /// `Ctrl-G` — a line and column, applied on Enter.
    Line,
    /// `:` — an ex command, run by the app once Enter is pressed.
    Command,
}

/// The one-line box the editor takes its next question in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    /// What it is asking.
    pub kind: PromptKind,
    /// What has been typed.
    pub text: String,
    /// Where the caret was when the box opened, so `Esc` puts it back.
    origin: LineColumn,
}

/// What a cell is painted on top of, beyond its syntax.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Nothing special.
    #[default]
    Plain,
    /// Part of a search match.
    Match,
    /// Part of the match the caret is on.
    CurrentMatch,
    /// One of the two brackets under the caret.
    Bracket,
    /// Covered by a selection a drag made.
    Selected,
    /// A column a ruler preference marks.
    Ruler,
}

/// One run of characters painted the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The characters, tabs expanded.
    pub text: String,
    /// What they are, syntactically, if the grammar names them.
    pub token: Option<SyntaxToken>,
    /// What they are on top of that.
    pub state: State,
}

/// One line of the buffer as it will be painted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaintedRow {
    /// The line's number in the buffer, zero-based.
    pub line: usize,
    /// Its runs, left to right.
    pub runs: Vec<Run>,
    /// How many cells the runs cover. A pane can paint the rest of the row
    /// with the current-line background instead of stopping at the last glyph.
    pub width: usize,
}

/// One stop of the snippet being filled.
#[derive(Clone, Debug)]
struct SnippetStop {
    range: Range<usize>,
    /// The alternatives a choice offers, including the one in the text.
    choices: Vec<String>,
    /// Which choice the text currently holds.
    selected: usize,
}

/// The tab stops of the snippet being filled.
#[derive(Clone, Debug)]
struct SnippetSession {
    stops: Vec<SnippetStop>,
    current: usize,
}

/// The editor pane: one document, a viewport, and the question it is asking.
pub struct EditorPane {
    path: String,
    language: String,
    document: Document,
    highlights: Option<Highlights>,
    snippet: Option<SnippetSession>,
    viewport: Viewport,
    marks: LineChanges,
    /// What a language server last said is wrong with this file.
    ///
    /// Beside the git marks rather than mixed into them: a change and a problem are
    /// two facts about a line. Either can be true without the other.
    problems: Vec<acpilot_proto::file::Diagnostic>,
    find: Find,
    prompt: Option<Prompt>,
    message: String,
    rows: Vec<Row>,
    bracket: Option<(usize, usize)>,
    /// Where a drag started, while one is in progress.
    ///
    /// Held as an offset rather than as a `Selection`, because the selection
    /// itself lives in the document, where an edit would move it. The anchor is
    /// the one end that must not move. The caret is the other.
    anchor: Option<usize>,
    /// Which mode the keys are in.
    mode: Mode,
    /// Whether the pane is modal at all.
    ///
    /// `Mode` says which set of keys is live. This says whether there is another
    /// set to move to. A modeless pane is always in [`Mode::Insert`], and `Esc`
    /// clears a selection instead of taking the keys away from the text.
    vim_mode: bool,
    /// The column a run of Up and Down keeps trying to reach.
    ///
    /// A property of the key sequence rather than of the caret. Vim and every
    /// pointer editor remember the column you were on. A walk through a short
    /// line does not put you at its end and leave you there. Any horizontal
    /// motion or non-motion command clears it, because the next vertical walk
    /// starts from wherever that put the caret.
    goal: Option<usize>,
    /// A `:` command Enter accepted, waiting for the app to run it.
    ///
    /// The pane parses no commands and sends no requests: `:w` and `:q` are the
    /// app's, because a save goes through the daemon and leaving is the loop's.
    command: Option<String>,
    /// The token the file was read with, so a save can say which version it replaces.
    ///
    /// Absent for a buffer that did not come from the daemon. That covers the
    /// design pass's seed, and a term where the file has been deleted underneath
    /// the pane. A save of one is refused rather than guessed at.
    etag: Option<String>,
    /// The text the file had at `etag`.
    ///
    /// A refused save travels to the daemon with this. A conflict is two edits of one
    /// version. The daemon needs the version both edits started from to offer a text
    /// that keeps both changes.
    baseline: Option<String>,
    /// The editor preferences this pane applies.
    preferences: acpilot_proto::profile::Preferences,
}

/// A pane's debug shape: the file, the caret and the window.
///
/// Hand-written because a parse tree and a query cursor are not printable. The
/// two lines that *are* worth printing in a bug report are the ones here.
impl std::fmt::Debug for EditorPane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorPane")
            .field("path", &self.path)
            .field("language", &self.language)
            .field("caret", &self.caret())
            .field("viewport", &self.viewport)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

impl EditorPane {
    /// A pane over the seeded buffer, with its grammar compiled if this build
    /// ships one.
    ///
    /// The seed is the demo's: the same file, the same lines and the same cursor
    /// the design pass was argued with. What changed is that the text is now a
    /// rope the pane can edit rather than strings the pane drew. The gutter's
    /// markers are passed in because they are git's answer about a diff, not the
    /// buffer's opinion about itself.
    #[must_use]
    pub fn seeded(seed: &EditorBuffer, marks: LineChanges, grammars: &mut Grammars) -> Self {
        let mut pane = Self::from_text(&seed.path, &seed.lines.join("\n"), marks, grammars);
        let at = pane.offset(LineColumn::new(seed.cursor.0, seed.cursor.1));
        pane.document.set_caret(at);
        pane.settle();
        pane
    }

    /// A pane over a file the daemon sent, with the caret at its start.
    ///
    /// The language is read off the path. The caller does not have to know which
    /// grammar a file wants. An extension this build ships no grammar for draws
    /// plain text rather than refusing the file. That is the same answer the
    /// highlighter already gives for an unknown language.
    #[must_use]
    pub fn from_text(path: &str, text: &str, marks: LineChanges, grammars: &mut Grammars) -> Self {
        let language = grammars.language_for_path(path);
        let highlights = grammars.get(&language).map(Highlights::new);
        let label = if highlights.is_none() && grammars.failure(&language).is_some() {
            "grammar missing".to_owned()
        } else {
            language
        };
        let mut pane = Self {
            path: path.to_owned(),
            language: label,
            document: Document::new(Buffer::from_text(text)),
            highlights,
            snippet: None,
            viewport: Viewport::new(0, 0),
            preferences: acpilot_profile::prefs::defaults().expect("the shipped defaults load"),
            marks,
            problems: Vec::new(),
            find: Find::new(),
            prompt: None,
            message: String::new(),
            rows: Vec::new(),
            bracket: None,
            anchor: None,
            mode: Mode::Normal,
            vim_mode: true,
            goal: None,
            command: None,
            etag: None,
            baseline: None,
        };
        pane.document.set_caret(0);
        pane.settle();
        pane
    }

    /// The file's path, as the title and the status line spell it.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The token this buffer was read with, for the save that replaces it.
    #[must_use]
    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    /// Remember the version the buffer now matches.
    ///
    /// Called when a file is opened and again after a save answers with the new
    /// token. The next save has to name the version it is replacing. The one the
    /// read returned is no longer it.
    /// The text this buffer came from: the file's, or the last save's.
    #[must_use]
    pub fn baseline(&self) -> Option<&str> {
        self.baseline.as_deref()
    }

    /// Remember the text this buffer is a version of.
    pub fn set_baseline(&mut self, text: impl Into<String>) {
        self.baseline = Some(text.into());
    }

    pub fn set_etag(&mut self, etag: impl Into<String>) {
        self.etag = Some(etag.into());
    }

    /// Forget the undo history: the buffer and the file agree again.
    pub fn mark_saved(&mut self) {
        self.document.mark_saved();
        self.message = "saved".to_owned();
    }

    /// Replace the gutter's marks, for a diff that changed under the pane.
    pub fn set_marks(&mut self, marks: LineChanges) {
        self.marks = marks;
        self.rebuild();
    }

    /// Replace what the language server says about this file.
    ///
    /// No rebuild: problems are gutter letters and a status line, neither of which is
    /// measured into a row. A frame that repaints is all a fresh answer needs.
    pub fn set_problems(&mut self, problems: Vec<acpilot_proto::file::Diagnostic>) {
        self.problems = problems;
    }

    /// What a language server said about the file, as the status line counts it.
    #[must_use]
    pub fn problems(&self) -> &[acpilot_proto::file::Diagnostic] {
        &self.problems
    }

    /// The worst problem on a line, as the gutter's letter.
    ///
    /// One cell, so one letter — `E`, `W`, `I`, `H` — and the worst problem wins,
    /// because a line with an error and a hint is a line with an error.
    #[must_use]
    pub fn problem(&self, line: usize) -> Option<char> {
        let number = u32::try_from(line + 1).ok()?;
        let floor = rank(self.preferences.diagnostics_min_severity);
        self.problems
            .iter()
            .filter(|problem| problem.line == number && rank(problem.severity) <= floor)
            .map(|problem| rank(problem.severity))
            .min()
            .map(|rank| match rank {
                0 => 'E',
                1 => 'W',
                2 => 'I',
                _ => 'H',
            })
    }

    /// The tab's label: the file's own name.
    #[must_use]
    pub fn tab(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The language the pane highlights with, or a reason it has none.
    #[must_use]
    pub fn language(&self) -> &str {
        if self.language.is_empty() {
            "no grammar"
        } else {
            &self.language
        }
    }

    /// Whether this buffer has a grammar to highlight with.
    #[must_use]
    pub fn has_grammar(&self) -> bool {
        self.highlights.is_some()
    }

    /// Insert a snippet at the caret, or over the selection.
    ///
    /// The first default is selected, so typing replaces it. `$0` is the final
    /// caret. The pane stays in insert mode.
    pub fn insert_snippet(&mut self, body: &str, now: Instant) -> bool {
        let template = acpilot_text::snippet::expand(body);
        let range = self.document.selections().primary().range();
        let start = range.start;
        // An empty template still replaces the run it was asked to cover. The
        // document's insert ignores empty text rather than deleting a selection.
        let edited = if template.text.is_empty() && !range.is_empty() {
            self.document.delete_backward(now)
        } else {
            self.document.insert(&template.text, now)
        };
        let stops = template
            .stops
            .iter()
            .map(|stop| SnippetStop {
                range: (start + stop.range.start)..(start + stop.range.end),
                choices: stop.choices.clone(),
                selected: 0,
            })
            .collect();
        self.snippet = Some(SnippetSession { stops, current: 0 });
        self.set_mode(Mode::Insert);
        if edited {
            self.settle();
        }
        self.select_stop(0);
        let count = self
            .snippet
            .as_ref()
            .map_or(0, |snippet| snippet.stops.len());
        self.message = format!("snippet · 1/{count}");
        edited || !template.text.is_empty()
    }

    /// Insert a snippet over a run the caller named, such as the word a
    /// completion trigger fired on.
    ///
    /// The run is selected first, so one undo step takes back the replacement
    /// as well as the insertion.
    pub fn insert_snippet_over(&mut self, body: &str, range: Range<usize>, now: Instant) -> bool {
        self.document.set_selections(Selections::new(
            vec![Selection::new(range.start, range.end)],
            0,
        ));
        self.insert_snippet(body, now)
    }

    /// The word the caret sits behind: the run a completion trigger replaces.
    ///
    /// A word is what the undo history calls one: a letter, a digit or `_`. The
    /// trigger and a grouped undo therefore agree about where the run starts.
    #[must_use]
    pub fn word_before_caret(&self) -> Option<(Range<usize>, String)> {
        let at = self.caret_offset();
        let buffer = self.document.buffer();
        let mut start = at;
        while start > 0
            && buffer
                .char_at(start - 1)
                .is_some_and(acpilot_text::buffer::is_word)
        {
            start -= 1;
        }
        if start == at {
            return None;
        }
        let word: String = (start..at)
            .filter_map(|index| buffer.char_at(index))
            .collect();
        Some((start..at, word))
    }

    /// Move to the next or previous snippet stop.
    ///
    /// A choice stop holds both keys while it has another answer. Its options are
    /// the smaller steps inside one stop, and this is the key that walks stops.
    /// Returns `false` when no snippet is active, so the caller can indent
    /// instead. A forward move past the last stop ends the snippet.
    pub fn snippet_next(&mut self, forward: bool, now: Instant) -> bool {
        if self.snippet.as_ref().is_some_and(|snippet| {
            snippet.stops.get(snippet.current).is_some_and(|stop| {
                stop.choices.len() > 1
                    && if forward {
                        stop.selected + 1 < stop.choices.len()
                    } else {
                        stop.selected > 0
                    }
            })
        }) {
            self.snippet_choice(forward, now);
            return true;
        }
        let next = match &self.snippet {
            None => return false,
            Some(snippet) if forward && snippet.current + 1 >= snippet.stops.len() => None,
            Some(snippet) if !forward && snippet.current == 0 => return true,
            Some(snippet) => Some(if forward {
                snippet.current + 1
            } else {
                snippet.current - 1
            }),
        };
        let Some(next) = next else {
            self.snippet = None;
            self.message = "snippet done".to_owned();
            return true;
        };
        if let Some(snippet) = &mut self.snippet {
            snippet.current = next;
        }
        self.select_stop(next);
        let count = self
            .snippet
            .as_ref()
            .map_or(0, |snippet| snippet.stops.len());
        self.message = format!("snippet · {}/{count}", next + 1);
        true
    }

    /// Whether a snippet still has stops to walk.
    #[must_use]
    pub fn in_snippet(&self) -> bool {
        self.snippet.is_some()
    }

    /// Select one stop, or put the caret at an empty one.
    fn select_stop(&mut self, index: usize) {
        let Some(range) = self
            .snippet
            .as_ref()
            .and_then(|snippet| snippet.stops.get(index))
            .map(|stop| stop.range.clone())
        else {
            return;
        };
        self.anchor = None;
        if range.is_empty() {
            self.document.set_caret(range.start);
        } else {
            self.document.set_selections(Selections::new(
                vec![Selection::new(range.start, range.end)],
                0,
            ));
        }
        self.rebuild();
    }

    /// Put the next or previous choice of the current stop in the text.
    ///
    /// A stop with fewer than two choices is not offering a choice, so the key
    /// does nothing. The replacement is one edit and every later stop moves with
    /// it, which keeps the walk on the text the template named.
    pub fn snippet_choice(&mut self, forward: bool, now: Instant) -> bool {
        let Some(current) = self.snippet.as_ref().map(|snippet| snippet.current) else {
            return false;
        };
        let Some(stop) = self
            .snippet
            .as_ref()
            .and_then(|snippet| snippet.stops.get(current))
        else {
            return false;
        };
        if stop.choices.len() < 2 {
            return false;
        }
        let count = stop.choices.len();
        let selected = if forward {
            (stop.selected + 1) % count
        } else {
            (stop.selected + count - 1) % count
        };
        let range = stop.range.clone();
        let text = stop.choices[selected].clone();
        let inserted = text.chars().count();
        self.document.set_selections(Selections::new(
            vec![Selection::new(range.start, range.end)],
            0,
        ));
        self.anchor = None;
        let edited = if text.is_empty() {
            self.document.delete_backward(now)
        } else {
            self.document.insert(&text, now)
        };
        if !edited {
            self.select_stop(current);
            return false;
        }
        if let Some(snippet) = self.snippet.as_mut() {
            snippet.stops[current].selected = selected;
        }
        self.adjust_snippet(range.start, range.len(), inserted);
        self.settle();
        self.select_stop(current);
        self.message = format!("choice {}/{count}", selected + 1);
        true
    }

    /// Shift stops after an insertion, and reshape the stop the insertion covered.
    fn adjust_snippet(&mut self, start: usize, removed: usize, inserted: usize) {
        let Some(snippet) = &mut self.snippet else {
            return;
        };
        let end = start + removed;
        for stop in &mut snippet.stops {
            if stop.range.end <= start {
                continue;
            }
            if stop.range.start >= end {
                stop.range.start = stop.range.start - removed + inserted;
                stop.range.end = stop.range.end - removed + inserted;
            } else {
                stop.range.start = start;
                stop.range.end = start + inserted;
            }
        }
    }

    /// Re-resolve the grammar after the active packs change.
    ///
    /// The document, the caret and the marks stay. A new grammar replaces the
    /// highlighter, and the buffer parses again against it.
    pub fn reload_grammar(&mut self, grammars: &mut Grammars) {
        let language = grammars.language_for_path(&self.path);
        self.highlights = grammars.get(&language).map(Highlights::new);
        self.language = if self.highlights.is_none() && grammars.failure(&language).is_some() {
            "grammar missing".to_owned()
        } else {
            language
        };
        self.settle();
    }

    /// The document itself, for reading.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The search, whether or not its box is up.
    #[must_use]
    pub fn find(&self) -> &Find {
        &self.find
    }

    /// The rows on screen, as the viewport last measured them.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Where the window is on the document.
    #[must_use]
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// The box that is asking a question, if one is.
    #[must_use]
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// What the last key did, said in words for the status line.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The caret, zero-based.
    #[must_use]
    pub fn caret(&self) -> LineColumn {
        self.document
            .buffer()
            .line_column(self.document.selections().primary().head.at)
    }

    /// The caret as a person counts it: line 1, column 1.
    #[must_use]
    pub fn position(&self) -> (usize, usize) {
        let caret = self.caret();
        (caret.line + 1, caret.column + 1)
    }

    /// Where the caret is drawn, as `(row of the viewport, cell column)`, or
    /// `None` when it is outside the window.
    #[must_use]
    pub fn cursor(&self) -> Option<(usize, usize)> {
        self.viewport.caret(self.document.buffer(), self.caret())
    }

    /// Apply the editor preferences resolved by a start or a `prefs` frame.
    ///
    /// A width change re-measures the rows, because a tab is a number of cells
    /// rather than a character: the same text occupies a different window.
    pub fn set_preferences(&mut self, preferences: &acpilot_proto::profile::Preferences) {
        let width = usize::from(preferences.tab_width.max(1));
        let changed = width != self.viewport.tab_width()
            || preferences.wrap != self.viewport.wrap()
            || preferences.rulers != self.preferences.rulers;
        if width != self.viewport.tab_width() {
            self.viewport = self.viewport.with_tab_width(width);
        }
        if preferences.wrap != self.viewport.wrap() {
            self.viewport = self.viewport.with_wrap(preferences.wrap);
        }
        self.preferences = preferences.clone();
        if changed {
            self.rebuild();
        }
    }

    /// Replace the whole buffer as one undo step, keeping the pane's other state.
    ///
    /// Used by a save-time rewrite (trailing whitespace): the person can still undo
    /// it, and the buffer the daemon writes is the buffer on screen.
    pub fn replace_all(&mut self, text: &str, now: Instant) -> bool {
        self.snippet = None;
        let len = self.document.buffer().char_len();
        let edited = self.document.apply_at(Edit::replace(0..len, text), now);
        if edited {
            self.settle();
        }
        edited
    }

    /// Strip spaces and tabs at the end of every line, as one undo step.
    ///
    /// A save-time rule, not an editing one: a person watching the buffer change
    /// under the caret before the write would be a surprise. The caller asks
    /// only when it is about to save.
    pub fn trim_trailing_whitespace(&mut self, now: Instant) -> bool {
        let text = self.document.text();
        let trimmed = trim_lines(&text);
        if trimmed == text {
            return false;
        }
        self.replace_all(&trimmed, now)
    }

    /// The two matched brackets under the caret, when there is a pair.
    #[must_use]
    pub fn bracket(&self) -> Option<(usize, usize)> {
        self.bracket
    }

    /// The git marker for a line, or nothing for one that did not change.
    ///
    /// The letters are the gutter's, not git's: `+` for a line that is new, `~`
    /// for one that replaced something, `-` for the line above a gap. A single
    /// letter per column, because the gutter is one cell wide and a word would
    /// push the text out from under the numbers.
    #[must_use]
    pub fn mark(&self, line: usize) -> Option<char> {
        self.marks.get(line).map(|change| match change {
            LineChange::Added => '+',
            LineChange::Modified => '~',
            LineChange::Deleted => '-',
        })
    }

    /// What git says changed about this file, for the title and tests.
    #[must_use]
    pub fn changes(&self) -> &LineChanges {
        &self.marks
    }

    /// How many cells the gutter needs: the widest line number, a space, and the
    /// marker column.
    #[must_use]
    pub fn gutter(&self) -> usize {
        let digits = self.document.buffer().line_count().to_string().len().max(3);
        digits + 3
    }

    /// Tell the pane how much room it has.
    ///
    /// The text width is the pane's width minus the gutter. The gutter is the
    /// pane's own furniture. A long line clipped at the pane's edge rather than
    /// at the gutter's would hide two columns behind the numbers.
    pub fn resize(&mut self, rows: usize, cols: usize) {
        let text = cols.saturating_sub(self.gutter()).max(1);
        let rows = rows.max(1);
        // Every frame calls this. A frame that changed nothing should not
        // rebuild forty rows of cells: the size is the only thing a resize is
        // about. A caret that moved has already built its own.
        if self.viewport.rows() == rows && self.viewport.cols() == text {
            return;
        }
        self.viewport.resize(rows, text);
        self.rebuild();
    }

    /// Reparse and re-measure after the text changed.
    pub fn settle(&mut self) {
        if let Some(highlights) = &mut self.highlights {
            highlights.sync(self.document.buffer());
        }
        self.rebuild();
    }

    /// Re-measure the window and the bracket under the caret.
    fn rebuild(&mut self) {
        self.viewport.reveal(self.document.buffer(), self.caret());
        self.rows = self.viewport.visible(self.document.buffer());
        self.bracket = bracket_at(self.document.buffer(), self.caret_offset());
    }

    /// The char offset a line and column name, clamped to the line.
    fn offset(&self, at: LineColumn) -> usize {
        self.document.buffer().offset(at)
    }

    /// The caret's offset in the buffer.
    ///
    /// The pane moves by line and column. A search that reads the text as one
    /// string needs the offset instead. Asking for both is what keeps the
    /// references search from counting the newlines itself.
    #[must_use]
    pub fn caret_offset(&self) -> usize {
        self.document.selections().primary().head.at
    }

    /// Move the caret, clamped to the text, and scroll the least that shows it.
    ///
    /// A column past the end of the line lands at the line's end. Arrows in a
    /// terminal editor move the caret, they do not add spaces. A vertical move
    /// remembers the column it started from. Walking through a short line and
    /// back out returns to the column the walk began on instead of the short
    /// line's end. A horizontal move forgets it.
    pub fn move_caret(&mut self, rows: i32, cols: i32) {
        let goal = self.goal_for(rows, cols);
        let at = self.moved(rows, cols, goal);
        self.place(at);
    }

    /// The column a vertical move is trying to keep, and whether it is a vertical
    /// move at all.
    fn goal_for(&mut self, rows: i32, cols: i32) -> Option<usize> {
        if rows != 0 && cols == 0 {
            let column = self.caret().column;
            Some(*self.goal.get_or_insert(column))
        } else {
            self.goal = None;
            None
        }
    }

    /// Where a motion lands, with a vertical move clamped to the target line.
    fn moved(&self, rows: i32, cols: i32, goal: Option<usize>) -> LineColumn {
        let caret = self.caret();
        let lines = self.document.buffer().line_count();
        let line = step(caret.line, rows).min(lines.saturating_sub(1));
        let width = self.document.buffer().line_range(line).len();
        let column = if rows != 0 && cols == 0 {
            goal.unwrap_or(caret.column)
        } else {
            step(caret.column, cols)
        }
        .min(width);
        LineColumn::new(line, column)
    }

    /// Move a page at a time, keeping the caret's row on screen.
    pub fn page(&mut self, down: bool) {
        let rows = i32::try_from(self.viewport.rows().saturating_sub(1)).unwrap_or(i32::MAX);
        self.move_caret(if down { rows } else { -rows }, 0);
    }

    /// Scroll the window without moving the caret, which is what a wheel does.
    ///
    /// Answers whether the view moved: the top of a file is a scroll that cannot
    /// happen. A drag held against it should not be redrawing for it.
    pub fn scroll(&mut self, lines: i32) -> bool {
        let moved = self
            .viewport
            .scroll_lines(self.document.buffer(), lines as isize);
        self.rows = self.viewport.visible(self.document.buffer());
        moved
    }

    /// Put the caret where a click landed, and anchor a selection there.
    ///
    /// `row` and `cell` are in the pane's own coordinates: the lines the viewport
    /// is showing and the cells the text was drawn in. The border and the gutter
    /// are the pane's furniture, so a caret placed from the window's coordinates
    /// is off by both. The column is the character under the cell, so a click
    /// inside a tab or a wide glyph lands on its left edge.
    ///
    /// A press is also the anchor a drag grows from. The selection this starts is
    /// empty until the pointer moves: a click that selected nothing leaves no
    /// highlight behind. A drag that wandered off resumes where it began.
    ///
    /// Ignored while a prompt is up: the box has the keyboard. A click that
    /// moved the caret out from under the query being typed would be a pane
    /// arguing with itself.
    pub fn click(&mut self, row: usize, cell: usize) {
        if self.prompt.is_some() {
            return;
        }
        if self.mode == Mode::Visual {
            self.mode = Mode::Normal;
        }
        self.goal = None;
        let at = self.offset_at(row, cell);
        self.anchor = Some(at);
        self.document
            .set_selections(Selections::new(vec![Selection::new(at, at)], 0));
        self.rebuild();
        self.message.clear();
    }

    /// Extend a selection to a Shift-click, anchoring it at the caret when there is
    /// no selection yet.
    ///
    /// The anchor is the existing selection's start rather than its moving end.
    /// Several Shift-clicks grow one run instead of restarting from where the
    /// last one stopped.
    pub fn extend_click(&mut self, row: usize, cell: usize) {
        if self.prompt.is_some() {
            return;
        }
        let anchor = self
            .anchor
            .or_else(|| self.selection().map(|range| range.start))
            .unwrap_or_else(|| self.caret_offset());
        let at = self.offset_at(row, cell);
        self.anchor = Some(anchor);
        self.document
            .set_selections(Selections::new(vec![Selection::new(anchor, at)], 0));
        self.rebuild();
        self.message.clear();
    }

    /// Grow the selection to the cell under the pointer.
    ///
    /// The head follows the pointer, and the anchor stays where the press put it.
    /// A drag can go back and forth over the same line, and the selection follows
    /// it rather than accumulating. A drag that has left the pane is clamped to
    /// the edge it left by. That is what a pointer that has gone somewhere else
    /// should do.
    pub fn extend_to(&mut self, row: usize, cell: usize) {
        let Some(anchor) = self.anchor else {
            return;
        };
        let at = self.offset_at(row, cell);
        self.document
            .set_selections(Selections::new(vec![Selection::new(anchor, at)], 0));
        self.rebuild();
    }

    /// The characters a drag selected, or nothing when it selected none.
    #[must_use]
    pub fn selection(&self) -> Option<Range<usize>> {
        let range = self.document.selections().primary().range();
        (!range.is_empty()).then_some(range)
    }

    /// Whether a drag is holding a run of characters.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    /// How many lines the selection touches, counting both ends.
    #[must_use]
    pub fn selected_lines(&self) -> usize {
        let Some(range) = self.selection() else {
            return 0;
        };
        let buffer = self.document.buffer();
        let start = buffer.line_column(range.start).line;
        let mut end = buffer.line_column(range.end).line;
        // A selection that stops at the very start of a line does not touch that
        // line: the newline before it is the last character selected. A newline
        // belongs to the line above it.
        if end > start && buffer.line_range(end).start == range.end {
            end -= 1;
        }
        end - start + 1
    }

    /// Take the selection off the screen, leaving the caret where the head was.
    pub fn clear_selection(&mut self) {
        if self.anchor.take().is_none() && self.selection().is_none() {
            return;
        }
        let head = self.caret_offset();
        self.document.set_caret(head);
        self.rebuild();
        self.message.clear();
    }

    /// Copy what a drag selected, and say how much went.
    ///
    /// The text is the buffer's own slice, so the characters copied are the ones the
    /// frame painted. There is no cell arithmetic and no reconstruction from tabs
    /// and widths. The selection is dropped afterwards: what was copied is on the
    /// clipboard. A highlight that stays after the copy is a pane still asking a
    /// question.
    pub fn yank(&mut self) -> Option<String> {
        let range = self.selection()?;
        let text = self.document.buffer().slice(range);
        let lines = self.selected_lines();
        self.anchor = None;
        self.goal = None;
        if self.mode == Mode::Visual {
            self.mode = Mode::Normal;
        }
        let head = self.caret_offset();
        self.document.set_caret(head);
        self.rebuild();
        self.message = format!("copied {lines} line(s)");
        Some(text)
    }

    /// Enter visual mode, or leave it when it is already on.
    ///
    /// The anchor is the caret, so the first motion selects from where the person
    /// was standing rather than from the start of the line.
    pub fn toggle_visual(&mut self) {
        if self.mode == Mode::Visual {
            self.leave_visual();
            return;
        }
        self.anchor = Some(self.caret_offset());
        self.mode = Mode::Visual;
        self.message = "visual · motions extend · y copies · d deletes".to_owned();
    }

    /// Leave visual mode, collapsing the selection at its moving end.
    pub fn leave_visual(&mut self) {
        self.anchor = None;
        self.goal = None;
        let head = self.caret_offset();
        self.document.set_caret(head);
        self.mode = Mode::Normal;
        self.rebuild();
        self.message = "normal".to_owned();
    }

    /// Move the caret in visual mode, growing the selection from the anchor.
    pub fn extend_caret(&mut self, rows: i32, cols: i32) {
        let anchor = self.anchor.unwrap_or_else(|| self.caret_offset());
        let goal = self.goal_for(rows, cols);
        let head = self.offset(self.moved(rows, cols, goal));
        self.anchor = Some(anchor);
        self.document
            .set_selections(Selections::new(vec![Selection::new(anchor, head)], 0));
        self.rebuild();
        self.message = format!("{} line(s) selected", self.selected_lines());
    }

    /// Extend the selection a page at a time.
    pub fn extend_page(&mut self, down: bool) {
        let rows = i32::try_from(self.viewport.rows().saturating_sub(1)).unwrap_or(i32::MAX);
        self.extend_caret(if down { rows } else { -rows }, 0);
    }

    /// Extend the selection to the start or end of the caret's line.
    pub fn extend_line_edge(&mut self, end: bool) {
        let anchor = self.anchor.unwrap_or_else(|| self.caret_offset());
        let caret = self.caret();
        let width = self.document.buffer().line_range(caret.line).len();
        let head = self.offset(LineColumn::new(caret.line, if end { width } else { 0 }));
        self.anchor = Some(anchor);
        self.goal = None;
        self.document
            .set_selections(Selections::new(vec![Selection::new(anchor, head)], 0));
        self.rebuild();
        self.message = format!("{} line(s) selected", self.selected_lines());
    }

    /// Delete what visual mode selected, in one undo step.
    pub fn delete_selection(&mut self, now: Instant) -> bool {
        self.snippet = None;
        if !self.has_selection() {
            self.message = "nothing selected".to_owned();
            return false;
        }
        let lines = self.selected_lines();
        let edited = self.document.delete_forward(now);
        if edited {
            self.anchor = None;
            self.goal = None;
            self.mode = Mode::Normal;
            self.settle();
            self.message = format!("deleted {lines} line(s)");
        }
        edited
    }

    /// The character offset a pane cell names.
    ///
    /// One place, because a click and a drag land by the same arithmetic. The row
    /// is counted from the top of the window, and the cell from the left of the
    /// text. The horizontal scroll is the viewport's, not the pane's.
    fn offset_at(&self, row: usize, cell: usize) -> usize {
        let position = self.viewport.position_at(self.document.buffer(), row, cell);
        self.offset(position)
    }

    /// Which mode the keys are in.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the pane is modal.
    #[must_use]
    pub fn vim_mode(&self) -> bool {
        self.vim_mode
    }

    /// Put the pane in the editing model the keymap preset names.
    ///
    /// The mode is the pane's. Whether there is a normal mode at all is the
    /// preset's: a buffer opened under `vscode` starts typing immediately. A
    /// buffer opened under `vim` starts with commands. Called when the keymap is
    /// read and when a file opens. The two cannot disagree about the model.
    pub fn set_vim_mode(&mut self, vim: bool) {
        self.vim_mode = vim;
        if vim {
            if self.mode == Mode::Visual {
                self.leave_visual();
            }
            self.set_mode(Mode::Normal);
        } else {
            if self.mode == Mode::Visual {
                self.leave_visual();
            }
            self.clear_selection();
            self.set_mode(Mode::Insert);
            self.message = "insert · vim mode is off".to_owned();
        }
    }

    /// The Esc key: leave a visual run, or leave the keys to the text when this
    /// pane is modeless.
    pub fn escape(&mut self) {
        self.snippet = None;
        if self.vim_mode {
            self.set_mode(Mode::Normal);
        } else {
            self.clear_selection();
        }
    }

    /// Change mode, and say so.
    ///
    /// Said out loud because the two modes take the same keys differently. A
    /// mode change nobody noticed is a pane whose keyboard appears to have stopped
    /// working: the status line says `insert`, and so does the pane's title.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.message = match mode {
            Mode::Insert => "insert · Esc leaves".to_owned(),
            Mode::Normal => "normal".to_owned(),
            Mode::Visual => "visual · motions extend".to_owned(),
        };
    }

    /// Type text at the caret, replacing whatever is selected.
    ///
    /// The one path every inserted character takes, so the parse and the caret are
    /// brought up to date in one place. An edit that did not settle would paint
    /// yesterday's colours over today's text.
    pub fn type_text(&mut self, text: &str, now: Instant) -> bool {
        self.anchor = None;
        let range = self.document.selections().primary().range();
        let edited = self.document.insert(text, now);
        if edited {
            self.adjust_snippet(range.start, range.len(), text.chars().count());
            self.settle();
        }
        edited
    }

    /// Take the character before the caret out, or the selection covering it.
    pub fn backspace(&mut self, now: Instant) -> bool {
        self.anchor = None;
        self.snippet = None;
        let edited = self.document.delete_backward(now);
        if edited {
            self.settle();
        }
        edited
    }

    /// Take the character after the caret out — `Delete`, and `x` in normal mode.
    pub fn delete_forward(&mut self, now: Instant) -> bool {
        self.anchor = None;
        self.snippet = None;
        let edited = self.document.delete_forward(now);
        if edited {
            self.settle();
        }
        edited
    }

    /// Indent the lines the selection touches, or the caret's line.
    ///
    /// The style is the caller's, not a setting read here: the tab width and the
    /// spaces-or-tabs answer come from the settings cascade (P4-7). A pane that
    /// read a config file would be a pane the browser cannot use.
    pub fn indent(&mut self, mode: IndentMode, style: IndentStyle, now: Instant) -> bool {
        self.snippet = None;
        let edited = self.document.indent(mode, style, now);
        if edited {
            self.settle();
        }
        edited
    }

    /// Put an empty line below the caret's, and leave the caret on it in insert
    /// mode — the whole of what `o` means.
    pub fn open_line_below(&mut self, now: Instant) {
        self.line_edge(true);
        if self.document.insert("\n", now) {
            self.settle();
        }
        self.set_mode(Mode::Insert);
    }

    /// Put an empty line above the caret's line. Leave the caret on *it*: the
    /// newline lands at the line's start, which pushes the old line down. The
    /// caret has to walk back up one to be on the new one.
    pub fn open_line_above(&mut self, now: Instant) {
        self.line_edge(false);
        if self.document.insert("\n", now) {
            self.move_caret(-1, 0);
            self.settle();
        }
        self.set_mode(Mode::Insert);
    }

    /// Take the last step back.
    ///
    /// A motion collapses a selection on the way, the same as any other motion.
    /// An undo that left a highlight behind would be a pane still asking a
    /// question about text that is no longer there.
    pub fn undo(&mut self) -> bool {
        self.snippet = None;
        let undone = self.document.undo();
        if undone {
            self.anchor = None;
            self.settle();
            self.message = format!("undo · {} step(s) left", self.document.undo_depth());
        }
        undone
    }

    /// Put the last undone step back.
    pub fn redo(&mut self) -> bool {
        self.snippet = None;
        let redone = self.document.redo();
        if redone {
            self.anchor = None;
            self.settle();
            self.message = "redo".to_owned();
        }
        redone
    }

    /// Whether the buffer holds edits that are not in the file.
    ///
    /// Read off the history rather than kept as a flag. The history started empty
    /// when the file was opened. "There is a step to take back" means "this text
    /// is not the text that was opened". That stays true after undoing all the
    /// way back to it. A flag would get that wrong.
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.document.can_undo()
    }

    /// Put the caret at the start or the end of its line.
    pub fn line_edge(&mut self, end: bool) {
        let caret = self.caret();
        let width = self.document.buffer().line_range(caret.line).len();
        self.goal = None;
        self.place(LineColumn::new(caret.line, if end { width } else { 0 }));
    }

    /// Put the caret somewhere and show it.
    ///
    /// A motion collapses a selection rather than extending it: a drag and visual
    /// mode are how this pane selects. A bare motion is how a selection is
    /// abandoned. The goal column is the caller's, because a vertical move keeps it
    /// across the `place` calls in a walk.
    fn place(&mut self, at: LineColumn) {
        let offset = self.offset(at);
        self.snippet = None;
        self.anchor = None;
        self.document.set_caret(offset);
        self.rebuild();
    }

    /// Open the search box, seeded with the last query.
    pub fn search(&mut self) {
        let text = self.find.query().to_owned();
        self.open(PromptKind::Find, text);
        if !self.find.is_empty() {
            self.message = matches(&self.find);
        }
    }

    /// Put the caret at the start of a line, counting from one.
    ///
    /// The answer a jump list gives: a row names a line, and the file arrives after
    /// the row was chosen. A line past the end lands on the last one rather than
    /// refusing. The file may have changed since the search read it, and the end of
    /// it is a more useful place to be than nowhere.
    pub fn goto_line(&mut self, line: u32) {
        let last = self.document.buffer().line_count().saturating_sub(1);
        let index = usize::try_from(line.saturating_sub(1))
            .unwrap_or(usize::MAX)
            .min(last);
        self.place(LineColumn::new(index, 0));
        self.message = format!("line {}", index + 1);
    }

    /// Open the go-to-line box.
    pub fn go_to_line(&mut self) {
        self.open(PromptKind::Line, String::new());
        self.message = "line[:column]".to_owned();
    }

    /// Open the ex command box.
    pub fn open_command(&mut self) {
        self.open(PromptKind::Command, String::new());
        self.message = ":".to_owned();
    }

    /// Take the command Enter accepted, if one is waiting for the app.
    pub fn take_command(&mut self) -> Option<String> {
        self.command.take()
    }

    /// Open a prompt, remembering where the caret was.
    fn open(&mut self, kind: PromptKind, text: String) {
        self.prompt = Some(Prompt {
            kind,
            text,
            origin: self.caret(),
        });
    }

    /// Whether a prompt has the keyboard.
    #[must_use]
    pub fn is_prompting(&self) -> bool {
        self.prompt.is_some()
    }

    /// Type a character into the open prompt.
    ///
    /// A find box searches as it is typed, which is the only version of `/` that
    /// is worth having. The matches are on screen before Enter is pressed. A
    /// query that finds nothing says so while it is still being fixed.
    pub fn prompt_insert(&mut self, character: char) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        prompt.text.push(character);
        if prompt.kind == PromptKind::Find {
            let text = prompt.text.clone();
            let from = self.caret_offset();
            self.find.set_query(self.document.buffer(), &text, from);
            self.jump_to_current();
            self.message = matches(&self.find);
        }
    }

    /// Take the last character back out of the open prompt.
    pub fn prompt_backspace(&mut self) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        prompt.text.pop();
        if prompt.kind == PromptKind::Find {
            let text = prompt.text.clone();
            let from = self.caret_offset();
            self.find.set_query(self.document.buffer(), &text, from);
            self.jump_to_current();
            self.message = matches(&self.find);
        }
    }

    /// Run what the prompt asks for. Returns whether it was answered: `false`
    /// means the box is still up, because what was typed was not an answer.
    pub fn prompt_apply(&mut self) -> bool {
        let Some(prompt) = self.prompt.take() else {
            return true;
        };
        match prompt.kind {
            PromptKind::Find => {
                self.message = matches(&self.find);
                true
            }
            PromptKind::Line => match parse_position(&prompt.text) {
                Some(at) => {
                    self.place(at);
                    self.message = format!("line {}", at.line + 1);
                    true
                }
                None => {
                    // Left open on purpose: a typo is fixed in the box, not by
                    // opening it again.
                    self.message = format!("not a line: {}", prompt.text);
                    self.prompt = Some(prompt);
                    false
                }
            },
            PromptKind::Command => {
                let text = prompt.text.trim().to_owned();
                if text.is_empty() {
                    self.message.clear();
                } else {
                    self.message = format!(":{text}");
                    self.command = Some(text);
                }
                true
            }
        }
    }

    /// Close the prompt and undo what it did.
    ///
    /// `Esc` in a find box puts the caret back where it started, because a search
    /// that was abandoned should not have moved anything. The box is a
    /// question, and "no" is an answer.
    pub fn prompt_cancel(&mut self) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        if prompt.kind == PromptKind::Find {
            self.find = Find::new();
            self.place(prompt.origin);
        }
        self.message.clear();
    }

    /// Step to the next or previous match of the current query.
    pub fn step_match(&mut self, forward: bool) {
        if self.find.is_empty() {
            self.message = "no search — press /".to_owned();
            return;
        }
        match self.find.step(forward) {
            Some(at) => {
                let position = self.document.buffer().line_column(at);
                self.place(position);
                self.message = matches(&self.find);
            }
            None => self.message = "no matches".to_owned(),
        }
    }

    /// Put the caret on the current match without re-searching.
    fn jump_to_current(&mut self) {
        if let Some(range) = self.find.current() {
            let position = self.document.buffer().line_column(range.start);
            let offset = self.offset(position);
            self.document.set_caret(offset);
            self.rebuild();
        }
    }

    /// The caret's line, for the current-line highlight.
    #[must_use]
    pub fn current_line(&self) -> usize {
        self.caret().line
    }

    /// Paint the rows on screen.
    ///
    /// The parse is asked for the bytes of the visible lines only. Each cell is
    /// given its token, its match state and its bracket state. Neighbours with
    /// the same answer are joined into one [`Run`]. A frame therefore costs what
    /// the screen costs, not what the file costs.
    pub fn paint(&mut self) -> Vec<PaintedRow> {
        let Some(highlights) = &mut self.highlights else {
            return self.plain();
        };
        let (first, last) = match (self.rows.first(), self.rows.last()) {
            (Some(first), Some(last)) => (first.line, last.line),
            _ => return Vec::new(),
        };
        let buffer = self.document.buffer();
        let range = buffer.line_range(first).start..buffer.line_range(last).end;
        let spans: Vec<Span> = highlights.spans(buffer, range).to_vec();
        let bracket = self.bracket;
        let find = &self.find;
        let selection = self.selection();
        self.rows
            .iter()
            .map(|row| PaintedRow {
                line: row.line,
                runs: runs(
                    row,
                    &spans,
                    bracket,
                    find,
                    selection.as_ref(),
                    &self.preferences.rulers,
                    self.viewport.tab_width(),
                ),
                width: row.width(),
            })
            .collect()
    }

    /// Every row with no token at all: a language this build has no grammar for.
    fn plain(&self) -> Vec<PaintedRow> {
        let bracket = self.bracket;
        let find = &self.find;
        let selection = self.selection();
        self.rows
            .iter()
            .map(|row| PaintedRow {
                line: row.line,
                runs: runs(
                    row,
                    &[],
                    bracket,
                    find,
                    selection.as_ref(),
                    &self.preferences.rulers,
                    self.viewport.tab_width(),
                ),
                width: row.width(),
            })
            .collect()
    }
}

/// The language a path's extension names, as the grammar registry spells it.
///
/// The registry is the authority on which grammars exist. It is in `acpilot-text`
/// rather than here for the reason the grammars are: the daemon's references search
/// reads the same table. Two copies would be two answers about what a `.rs` is. An
/// unknown suffix is `""`, which [`Grammars::get`] answers with `None`.
#[must_use]
pub fn language_for(path: &str) -> &'static str {
    acpilot_text::language_for(path)
}

/// One row's cells, joined into runs of one token and one state.
/// How bad a severity is, as a number a gutter can take the smallest of.
fn rank(severity: acpilot_proto::file::DiagnosticSeverity) -> u8 {
    use acpilot_proto::file::DiagnosticSeverity;
    match severity {
        DiagnosticSeverity::Error => 0,
        DiagnosticSeverity::Warning => 1,
        DiagnosticSeverity::Information => 2,
        DiagnosticSeverity::Hint => 3,
    }
}

/// Strip spaces and tabs at the end of every line, keeping the line endings.
/// The buffer's text is `\n` throughout. The file's own line ending is applied on
/// save, so this only has to strip before the `\n` it sees.
fn trim_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (content, newline) = match line.strip_suffix('\n') {
            Some(content) => (content, "\n"),
            None => (line, ""),
        };
        out.push_str(content.trim_end_matches([' ', '\t']));
        out.push_str(newline);
    }
    out
}

fn runs(
    row: &Row,
    spans: &[Span],
    bracket: Option<(usize, usize)>,
    find: &Find,
    selection: Option<&Range<usize>>,
    rulers: &[u16],
    tab_width: usize,
) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::with_capacity(row.cells.len());
    let mut column = row.start;
    for cell in &row.cells {
        let ruler = rulers.contains(&u16::try_from(column).unwrap_or(u16::MAX));
        let (token, state) = appearance(cell, spans, bracket, find, selection, ruler);
        column += acpilot_text::pane::cells_of(cell.ch, column, tab_width).max(1);
        match runs.last_mut() {
            Some(run) if run.token == token && run.state == state => run.text.push(cell.ch),
            _ => runs.push(Run {
                text: cell.ch.to_string(),
                token,
                state,
            }),
        }
    }
    runs
}

/// The token and the state one cell is painted with.
fn appearance(
    cell: &Cell,
    spans: &[Span],
    bracket: Option<(usize, usize)>,
    find: &Find,
    selection: Option<&Range<usize>>,
    ruler: bool,
) -> (Option<SyntaxToken>, State) {
    // A blank past the end of a line belongs to no character. It cannot be part
    // of a selection: dragging over the end of a line copies the line's text, which
    // is what a selection means.
    let Some(at) = cell.at else {
        return (None, State::Plain);
    };
    let token = {
        let index = spans.partition_point(|span| span.range.end <= at);
        spans
            .get(index)
            .filter(|span| span.range.start <= at)
            .map(|span| span.token)
    };
    let state = if selection.is_some_and(|range| range.contains(&at)) {
        State::Selected
    } else if bracket.is_some_and(|(open, close)| at == open || at == close) {
        State::Bracket
    } else if ruler {
        State::Ruler
    } else {
        match find.hit(at) {
            Hit::Match => State::Match,
            Hit::Current => State::CurrentMatch,
            Hit::No => State::Plain,
        }
    };
    (token, state)
}

/// How a search reads on the status line: `3/7`, or `no matches`.
fn matches(find: &Find) -> String {
    match (find.position(), find.matches().len()) {
        (_, 0) => "no matches".to_owned(),
        (Some(at), total) => format!("{at}/{total}"),
        (None, total) => format!("{total} matches"),
    }
}

/// `value` moved by `delta`, stopping at zero.
fn step(value: usize, delta: i32) -> usize {
    if delta >= 0 {
        value.saturating_add(delta.unsigned_abs() as usize)
    } else {
        value.saturating_sub(delta.unsigned_abs() as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acpilot_git::line_changes;

    /// A patch that replaces line 2 of the test file. That is the line the
    /// helper's gutter has to mark: the marks are the diff's, not the buffer's.
    const PATCH: &str = "--- a/src/main.rs\n+++ b/src/main.rs\n@@ -2,1 +2,1 @@\n-old\n+new\n";

    fn pane(lines: &[&str], cursor: (usize, usize)) -> EditorPane {
        let seed = EditorBuffer {
            path: "src/main.rs".to_owned(),
            language: "rust".to_owned(),
            lines: lines.iter().map(|text| (*text).to_owned()).collect(),
            cursor,
        };
        let mut grammars = Grammars::new();
        let mut pane = EditorPane::seeded(&seed, line_changes(PATCH, "src/main.rs"), &mut grammars);
        pane.resize(10, 60);
        pane
    }

    fn text(pane: &EditorPane) -> String {
        pane.document().text()
    }

    #[test]
    fn a_file_opens_as_a_document_with_the_language_its_path_names() {
        let mut grammars = Grammars::new();
        let pane = EditorPane::from_text(
            "src/main.rs",
            "fn main() {}",
            LineChanges::default(),
            &mut grammars,
        );
        assert_eq!(pane.path(), "src/main.rs");
        assert_eq!(pane.tab(), "main.rs");
        assert_eq!(pane.language(), "rust");
        assert!(pane.has_grammar());
        assert_eq!(pane.document().text(), "fn main() {}");
        assert_eq!(pane.position(), (1, 1), "a file opens at its start");
        assert!(!pane.dirty(), "nothing has been done to it yet");

        let mut grammars = Grammars::new();
        let unknown =
            EditorPane::from_text("NOTES", "prose", LineChanges::default(), &mut grammars);
        assert_eq!(unknown.language(), "no grammar", "and the badge says so");
        assert_eq!(unknown.document().text(), "prose", "and it still opens");
    }

    #[test]
    fn a_snippet_selects_its_default_and_walks_its_stops() {
        let mut grammars = Grammars::new();
        let mut pane =
            EditorPane::from_text("src/main.rs", "", LineChanges::default(), &mut grammars);
        assert!(pane.insert_snippet("fn ${1:name}() {\n    $0\n}", Instant::now()));
        assert_eq!(pane.document().text(), "fn name() {\n    \n}");
        assert_eq!(pane.selection(), Some(3..7));
        assert!(pane.in_snippet());

        pane.type_text("main", Instant::now());
        assert_eq!(pane.document().text(), "fn main() {\n    \n}");
        assert!(pane.snippet_next(true, Instant::now()));
        assert_eq!(pane.caret_offset(), 16);
        assert!(pane.snippet_next(true, Instant::now()));
        assert!(!pane.in_snippet());
    }

    #[test]
    fn a_choice_stop_cycles_its_options_and_moves_what_follows() {
        let mut grammars = Grammars::new();
        let mut pane =
            EditorPane::from_text("src/main.rs", "", LineChanges::default(), &mut grammars);
        pane.insert_snippet("${1|let,const|} x = 1; $0", Instant::now());
        assert_eq!(pane.document().text(), "let x = 1; ");
        assert_eq!(pane.selection(), Some(0..3));

        assert!(
            pane.snippet_next(true, Instant::now()),
            "Tab takes the next choice"
        );
        assert_eq!(pane.document().text(), "const x = 1; ");
        assert_eq!(
            pane.selection(),
            Some(0..5),
            "the longer option is selected"
        );

        assert!(
            pane.snippet_next(true, Instant::now()),
            "the last choice walks on"
        );
        assert_eq!(pane.caret_offset(), 13, "the final caret moved with it");
        assert!(
            !pane.snippet_choice(true, Instant::now()),
            "the final caret offers no choice"
        );
    }

    #[test]
    fn a_shorter_default_moves_the_final_stop() {
        let mut grammars = Grammars::new();
        let mut pane =
            EditorPane::from_text("src/main.rs", "", LineChanges::default(), &mut grammars);
        pane.insert_snippet("${1:name} $0", Instant::now());
        pane.type_text("x", Instant::now());
        assert_eq!(pane.document().text(), "x ");
        pane.snippet_next(true, Instant::now());
        assert_eq!(pane.caret_offset(), 2);
    }

    #[test]
    fn an_extension_maps_to_one_language_and_nothing_else() {
        assert_eq!(language_for("a/b/c.rs"), "rust");
        assert_eq!(language_for("main.py"), "python");
        assert_eq!(language_for("Cargo.toml"), "toml");
        assert_eq!(language_for("package.json"), "json");
        assert_eq!(language_for("Makefile"), "");
        assert_eq!(language_for("dir.d/file"), "");
    }

    #[test]
    fn typing_lands_in_the_document_and_undo_is_the_text_that_was_opened() {
        let mut pane = pane(&["one two"], (0, 0));
        assert_eq!(pane.mode(), Mode::Normal, "keys are commands until asked");
        pane.set_mode(Mode::Insert);
        assert!(pane.type_text("X", Instant::now()));
        assert_eq!(pane.document().text(), "Xone two");
        assert_eq!(pane.position(), (1, 2), "the caret is past what it typed");
        assert!(pane.dirty(), "typing is a step to take back");
        assert!(pane.undo());
        assert_eq!(pane.document().text(), "one two");
        assert!(!pane.dirty(), "the history is how dirty is answered");
        assert!(pane.redo());
        assert_eq!(pane.document().text(), "Xone two");
    }

    #[test]
    fn backspace_and_delete_take_a_character_from_either_side() {
        let mut pane = pane(&["one two"], (0, 4));
        assert!(pane.backspace(Instant::now()));
        assert_eq!(pane.document().text(), "onetwo");
        assert!(pane.delete_forward(Instant::now()));
        assert_eq!(pane.document().text(), "onewo");
    }

    #[test]
    fn opening_a_line_below_and_above_leave_the_caret_on_the_new_one() {
        let mut below = pane(&["one", "two"], (0, 0));
        below.open_line_below(Instant::now());
        assert_eq!(below.document().text(), "one\n\ntwo");
        assert_eq!(below.position(), (2, 1));
        assert_eq!(below.mode(), Mode::Insert, "o leaves you typing on it");

        let mut above = pane(&["one", "two"], (1, 0));
        above.open_line_above(Instant::now());
        assert_eq!(above.document().text(), "one\n\ntwo");
        assert_eq!(above.position(), (2, 1), "the empty line is the one above");
    }

    #[test]
    fn a_tab_is_one_indent_level_and_its_undo_is_one_step() {
        let mut pane = pane(&["one"], (0, 0));
        assert!(pane.indent(IndentMode::In, IndentStyle::Spaces(4), Instant::now()));
        assert_eq!(pane.document().text(), "    one");
        assert!(pane.indent(IndentMode::Out, IndentStyle::Spaces(4), Instant::now()));
        assert_eq!(pane.document().text(), "one");
    }

    #[test]
    fn a_mode_change_says_so_because_a_silent_one_looks_broken() {
        let mut pane = pane(&["one"], (0, 0));
        pane.set_mode(Mode::Insert);
        assert_eq!(pane.mode(), Mode::Insert);
        assert!(pane.message().contains("insert"), "{}", pane.message());
        pane.set_mode(Mode::Normal);
        assert_eq!(pane.message(), "normal");
    }

    #[test]
    fn the_seeded_buffer_is_a_document_with_a_cursor_the_status_line_can_read() {
        let pane = pane(&["fn main() {", "    let x = 1;", "}"], (1, 4));
        assert_eq!(pane.tab(), "main.rs");
        assert_eq!(pane.position(), (2, 5));
        assert_eq!(text(&pane), "fn main() {\n    let x = 1;\n}");
        assert_eq!(pane.mark(1), Some('~'), "the line the patch replaced");
        assert_eq!(pane.mark(0), None);
    }

    #[test]
    fn the_gutter_marks_are_gits_answer_about_the_diff() {
        // A patch that adds two lines and deletes one, read for the file it names.
        // One deletion paired with one addition is a change. The addition left
        // over is new. The file the patch is about is the only one it answers
        // for.
        let patch =
            "--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,2 +1,3 @@\n one\n-two\n+TWO\n+three\n";
        let marks = line_changes(patch, "src/main.rs");
        assert_eq!(marks.get(1), Some(LineChange::Modified), "{marks:?}");
        assert_eq!(marks.get(2), Some(LineChange::Added), "{marks:?}");
        assert!(
            line_changes(patch, "src/other.rs").is_empty(),
            "a patch says which file it is about"
        );
    }

    #[test]
    fn movement_stops_at_the_ends_of_the_text_and_of_the_line() {
        let mut pane = pane(&["one", "three", "x"], (0, 0));
        pane.move_caret(0, 99);
        assert_eq!(pane.caret(), LineColumn::new(0, 3), "no spaces are added");
        pane.move_caret(1, 0);
        assert_eq!(pane.caret(), LineColumn::new(1, 3));
        pane.move_caret(-99, -99);
        assert_eq!(pane.caret(), LineColumn::new(0, 0));
        pane.move_caret(99, 0);
        assert_eq!(pane.caret().line, 2, "the last line, not past it");
    }

    #[test]
    fn a_caret_moved_off_the_right_scrolls_the_view() {
        let long = "x".repeat(120);
        let mut pane = pane(&[long.as_str(), "short"], (0, 0));
        pane.move_caret(0, 100);
        assert!(pane.viewport().left() > 0, "the window followed the caret");
        assert_eq!(pane.cursor().map(|(row, _)| row), Some(0));
        assert_eq!(
            pane.cursor().map(|(_, column)| column),
            Some(pane.viewport().cols() - 1),
            "the caret sits at the right edge"
        );
        assert_eq!(pane.position(), (1, 101));
    }

    #[test]
    fn only_the_visible_rows_are_painted_and_the_current_line_is_known() {
        let lines: Vec<String> = (0..100).map(|line| format!("line {line}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let pane = pane(&refs, (0, 0));
        assert_eq!(pane.rows().len(), 10);
        assert_eq!(pane.current_line(), 0);
        assert_eq!(pane.rows()[3].text(), "line 3");
    }

    #[test]
    fn scrolling_moves_the_window_without_moving_the_caret() {
        let lines: Vec<String> = (0..50).map(|line| format!("l{line}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut pane = pane(&refs, (0, 0));
        pane.scroll(5);
        assert_eq!(pane.viewport().top(), 5);
        assert_eq!(pane.caret().line, 0, "the caret stayed put");
        assert_eq!(pane.rows()[0].text(), "l5");
    }

    #[test]
    fn a_click_puts_the_caret_on_the_cell_it_landed_on() {
        let mut pane = pane(&["\tlet x = 1;", "short"], (0, 0));
        // A cell inside the tab is the tab's own character. The caret lands on
        // its left edge: a click is a cell and a caret is a character.
        pane.click(0, 2);
        assert_eq!(pane.caret(), LineColumn::new(0, 0));
        pane.click(0, 4);
        assert_eq!(pane.caret(), LineColumn::new(0, 1), "the `l` of `let`");
        // Past the end of a line is the end of the line. A row past the last
        // line is the last line: a click is never a panic.
        pane.click(1, 40);
        assert_eq!(pane.caret(), LineColumn::new(1, 5));
        pane.click(99, 0);
        assert_eq!(pane.caret(), LineColumn::new(1, 0));
    }

    #[test]
    fn a_click_is_a_cell_of_the_text_not_of_the_pane() {
        // The pane is scrolled right, so the cells it was given start at the
        // column the window does. A click placed from the window's own column
        // would put the caret two cells left of the glyph under the pointer.
        let long = "0123456789".repeat(12);
        let mut pane = pane(&[long.as_str(), "short"], (0, 0));
        pane.move_caret(0, 100);
        let left = pane.viewport().left();
        assert!(left > 0, "the caret scrolled the window");
        pane.click(0, 2);
        assert_eq!(pane.caret(), LineColumn::new(0, left + 2));
    }

    #[test]
    fn a_drag_selects_the_run_it_covered_and_y_takes_it() {
        let mut pane = pane(&["one two", "three"], (0, 0));
        pane.click(0, 0);
        pane.extend_to(0, 3);
        assert_eq!(pane.selection(), Some(0..3), "one word, no newline");
        assert_eq!(pane.selected_lines(), 1);

        let copied = pane.yank().expect("a selection to copy");
        assert_eq!(copied, "one");
        assert!(!pane.has_selection(), "the copy is the end of the question");
        assert_eq!(pane.message(), "copied 1 line(s)");
        assert_eq!(pane.caret(), LineColumn::new(0, 3), "the caret is the head");
    }

    #[test]
    fn a_selection_across_lines_copies_both_of_them() {
        let mut pane = pane(&["one two", "three"], (0, 0));
        pane.click(0, 4);
        pane.extend_to(1, 2);
        assert_eq!(pane.selection(), Some(4..10));
        assert_eq!(pane.selected_lines(), 2);
        assert_eq!(pane.yank().as_deref(), Some("two\nth"));
        assert_eq!(pane.message(), "copied 2 line(s)");
    }

    #[test]
    fn a_selection_that_stops_at_a_line_start_does_not_count_that_line() {
        let mut pane = pane(&["one", "two", "three"], (0, 0));
        pane.click(0, 0);
        // The end of the first line is the start of the second, and the newline
        // between them is the last character selected.
        pane.extend_to(1, 0);
        assert_eq!(pane.selected_lines(), 1);
        assert_eq!(pane.yank().as_deref(), Some("one\n"));
    }

    #[test]
    fn a_drag_back_up_keeps_the_anchor_and_the_selection_shrinks() {
        // A pointer that goes back over what it just selected deselects it, which is
        // the difference between a selection and a smear.
        let mut pane = pane(&["abcdef"], (0, 0));
        pane.click(0, 4);
        pane.extend_to(0, 1);
        assert_eq!(pane.selection(), Some(1..4));
        assert_eq!(pane.yank().as_deref(), Some("bcd"));
    }

    #[test]
    fn a_click_that_selected_nothing_leaves_no_selection() {
        let mut pane = pane(&["one two"], (0, 0));
        pane.click(0, 2);
        assert!(!pane.has_selection(), "a press is not a selection yet");
        pane.clear_selection();
        assert_eq!(pane.caret(), LineColumn::new(0, 2), "and the caret stays");
    }

    #[test]
    fn a_drag_past_the_end_of_the_pane_selects_to_the_edge() {
        let mut pane = pane(&["one", "two", "three"], (0, 0));
        pane.click(0, 0);
        pane.extend_to(9, 99);
        assert_eq!(
            pane.selection(),
            Some(0..13),
            "the last line's text is the edge"
        );
        assert!(pane.cursor().is_some(), "and the head is on screen");
    }

    #[test]
    fn a_ruler_marks_the_column_without_changing_the_text() {
        let mut pane = pane(&["abcd"], (0, 0));
        let mut preferences = acpilot_profile::prefs::defaults().expect("defaults");
        preferences.rulers = vec![2];
        pane.set_preferences(&preferences);
        let painted = pane.paint();
        let states: Vec<State> = painted[0].runs.iter().map(|run| run.state).collect();
        assert!(states.contains(&State::Ruler), "{states:?}");
        let joined: String = painted[0]
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(joined, "abcd", "a ruler is a decoration, not a character");
    }

    #[test]
    fn a_wrapped_ruler_is_a_column_of_the_line_not_of_the_segment() {
        let long = "x".repeat(70);
        let mut pane = pane(&[long.as_str()], (0, 0));
        let mut preferences = acpilot_profile::prefs::defaults().expect("defaults");
        preferences.wrap = true;
        preferences.rulers = vec![65];
        pane.set_preferences(&preferences);
        let painted = pane.paint();
        assert!(
            !painted[0].runs.iter().any(|run| run.state == State::Ruler),
            "column 65 is not on the first segment"
        );
        assert!(
            painted[1].runs.iter().any(|run| run.state == State::Ruler),
            "the continuation starts at column 60, so 65 is five cells in"
        );
    }

    #[test]
    fn wrap_folds_a_long_line_into_continuation_rows() {
        let long = "x".repeat(70);
        let mut pane = pane(&[long.as_str(), "tail"], (0, 0));
        let mut preferences = acpilot_profile::prefs::defaults().expect("defaults");
        preferences.wrap = true;
        pane.set_preferences(&preferences);
        let painted = pane.paint();
        assert!(painted.len() > 2, "the long line took more than one row");
        assert_eq!(painted[0].line, 0);
        assert_eq!(painted[1].line, 0, "the continuation is the same line");
    }

    #[test]
    fn a_selected_cell_is_painted_as_selected() {
        let mut pane = pane(&["let x = 1;", "more"], (0, 0));
        pane.click(0, 0);
        pane.extend_to(0, 2);
        let painted = pane.paint();
        let first = &painted[0];
        let states: Vec<State> = first.runs.iter().map(|run| run.state).collect();
        assert_eq!(states.first(), Some(&State::Selected), "{states:?}");
        assert!(
            states.contains(&State::Plain),
            "only the selection is marked: {states:?}"
        );
        let joined: String = first.runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(joined, "let x = 1;", "painting never loses a character");
        assert!(
            painted[1].runs.iter().all(|run| run.state == State::Plain),
            "the line after the selection is untouched"
        );
    }

    #[test]
    fn the_gutter_is_wide_enough_for_the_longest_line_number() {
        let lines: Vec<String> = (0..1500).map(|line| format!("l{line}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let pane = pane(&refs, (0, 0));
        assert_eq!(
            pane.gutter(),
            7,
            "four digits, a space and the marker column"
        );
    }

    #[test]
    fn a_search_highlights_its_matches_and_steps_through_them() {
        let mut pane = pane(&["let a = 1;", "let b = 2;", "let a = 3;"], (0, 0));
        pane.search();
        for character in "let".chars() {
            pane.prompt_insert(character);
        }
        assert_eq!(pane.find().matches().len(), 3);
        assert_eq!(pane.message(), "1/3");
        assert_eq!(pane.caret(), LineColumn::new(0, 0));
        pane.prompt_apply();
        assert!(!pane.is_prompting());
        pane.step_match(true);
        assert_eq!(pane.caret().line, 1, "the caret went to the second match");
        assert_eq!(pane.message(), "2/3");
        pane.step_match(true);
        pane.step_match(true);
        assert_eq!(pane.caret().line, 0, "and wrapped");
    }

    #[test]
    fn escapes_puts_the_caret_back_where_the_search_started() {
        let mut pane = pane(&["one", "two", "one"], (2, 0));
        pane.search();
        pane.prompt_insert('t');
        pane.prompt_insert('w');
        assert_eq!(pane.caret().line, 1, "the caret jumped to the match");
        pane.prompt_cancel();
        assert_eq!(pane.caret(), LineColumn::new(2, 0));
        assert!(pane.find().is_empty(), "the abandoned search is gone");
    }

    #[test]
    fn go_to_line_reads_a_position_and_says_so_when_it_cannot() {
        let lines: Vec<String> = (0..40).map(|line| format!("l{line}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut pane = pane(&refs, (0, 0));
        pane.go_to_line();
        for character in "30:3".chars() {
            pane.prompt_insert(character);
        }
        assert!(pane.prompt_apply());
        assert_eq!(pane.position(), (30, 3));
        assert_eq!(pane.viewport().top(), 20, "the line is on screen");

        pane.go_to_line();
        for character in "nope".chars() {
            pane.prompt_insert(character);
        }
        assert!(!pane.prompt_apply(), "the box stays open");
        assert!(pane.is_prompting());
        assert_eq!(pane.message(), "not a line: nope");
    }

    #[test]
    fn the_bracket_under_the_caret_and_its_match_are_both_known() {
        let mut pane = pane(&["fn main() {", "    a(b)", "}"], (0, 10));
        assert_eq!(
            pane.bracket(),
            Some((10, 21)),
            "the braces, from the opener"
        );
        pane.place(LineColumn::new(1, 7));
        assert_eq!(pane.bracket(), Some((17, 19)), "`(b)` seen from the closer");
        pane.place(LineColumn::new(1, 8));
        assert_eq!(
            pane.bracket(),
            Some((17, 19)),
            "the caret just past the closer is still on it"
        );
    }

    #[test]
    fn a_rust_buffer_is_painted_in_tokens_and_every_cell_keeps_its_character() {
        let mut pane = pane(&["fn main() {", "    let x = 1; // hi", "}"], (0, 0));
        let painted = pane.paint();
        assert_eq!(painted.len(), 3);
        let first = &painted[0];
        assert!(
            first
                .runs
                .iter()
                .any(|run| run.text == "fn" && run.token == Some(SyntaxToken::Keyword)),
            "{:?}",
            first.runs
        );
        let joined: String = first.runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(joined, "fn main() {", "painting never loses a character");
        assert!(
            painted[1]
                .runs
                .iter()
                .any(|run| run.token == Some(SyntaxToken::Comment)),
            "{:?}",
            painted[1].runs
        );
    }

    #[test]
    fn a_match_is_painted_as_a_match_and_the_current_one_apart() {
        let mut pane = pane(&["one two", "two one"], (0, 0));
        pane.search();
        for character in "two".chars() {
            pane.prompt_insert(character);
        }
        pane.prompt_apply();
        let painted = pane.paint();
        let states: Vec<State> = painted
            .iter()
            .flat_map(|row| row.runs.iter().map(|run| run.state))
            .collect();
        assert!(states.contains(&State::CurrentMatch), "{states:?}");
        assert!(states.contains(&State::Match), "{states:?}");
    }

    #[test]
    fn visual_mode_extends_with_the_motions_and_the_commands_are_about_the_run() {
        let mut copying = pane(&["one", "two", "three"], (0, 0));
        copying.toggle_visual();
        assert_eq!(copying.mode(), Mode::Visual);
        copying.extend_caret(1, 0);
        assert_eq!(copying.selection(), Some(0..4), "the line and its newline");
        assert_eq!(copying.yank().as_deref(), Some("one\n"));
        assert_eq!(copying.mode(), Mode::Normal, "y ends the run");
        assert!(!copying.has_selection());

        let mut deleting = pane(&["one", "two", "three"], (0, 0));
        deleting.toggle_visual();
        deleting.extend_caret(1, 0);
        assert!(deleting.delete_selection(Instant::now()));
        assert_eq!(text(&deleting), "two\nthree");
        assert_eq!(deleting.mode(), Mode::Normal);
    }

    #[test]
    fn the_goal_column_survives_a_short_line_and_a_horizontal_motion_clears_it() {
        let mut pane = pane(&["abcdef", "x", "abcdef"], (0, 4));
        pane.move_caret(1, 0);
        assert_eq!(
            pane.caret(),
            LineColumn::new(1, 1),
            "clamped to the short line"
        );
        pane.move_caret(1, 0);
        assert_eq!(pane.caret(), LineColumn::new(2, 4), "the column came back");

        pane.move_caret(0, 1);
        pane.move_caret(-1, 0);
        pane.move_caret(-1, 0);
        assert_eq!(
            pane.caret(),
            LineColumn::new(0, 5),
            "a horizontal motion made the new column the goal"
        );
    }

    #[test]
    fn a_shift_click_grows_one_selection_from_its_start() {
        let mut pane = pane(&["abcdef", "ghij"], (0, 1));
        pane.extend_click(1, 2);
        assert_eq!(pane.selection(), Some(1..9));
        pane.extend_click(0, 3);
        assert_eq!(pane.selection(), Some(1..3), "the anchor stayed put");
    }

    #[test]
    fn the_command_box_hands_the_text_to_the_app() {
        let mut pane = pane(&["one"], (0, 0));
        pane.open_command();
        for character in "wq".chars() {
            pane.prompt_insert(character);
        }
        assert!(pane.prompt_apply());
        assert_eq!(pane.take_command().as_deref(), Some("wq"));
        assert!(pane.take_command().is_none(), "one command per Enter");
    }

    #[test]
    fn trimming_whitespace_is_one_undo_step_and_keeps_the_line_endings() {
        let mut buffer = pane(&["one  ", "two\t", "three"], (0, 0));
        assert!(buffer.trim_trailing_whitespace(Instant::now()));
        assert_eq!(text(&buffer), "one\ntwo\nthree");
        assert!(buffer.undo(), "the save-time rewrite is still undoable");
        assert_eq!(text(&buffer), "one  \ntwo\t\nthree");

        // A Windows file keeps its CRLF on disk: the buffer is `\n` throughout and
        // the line ending is applied on save. Trimming must not flatten it.
        let mut grammars = Grammars::new();
        let mut windows = EditorPane::from_text(
            "src/main.rs",
            "one  \r\ntwo\t\r\n",
            LineChanges::default(),
            &mut grammars,
        );
        assert!(windows.trim_trailing_whitespace(Instant::now()));
        assert_eq!(windows.document().to_bytes(), b"one\r\ntwo\r\n");

        // Nothing to trim is not an edit, so a save does not create an undo step.
        let mut without_trailing = pane(&["one", "two"], (0, 0));
        assert!(!without_trailing.trim_trailing_whitespace(Instant::now()));
    }

    #[test]
    fn the_diagnostic_floor_hides_the_severities_below_it() {
        let mut pane = pane(&["one", "two"], (0, 0));
        let problem = |line, severity| acpilot_proto::file::Diagnostic {
            line,
            column: 1,
            end_line: line,
            end_column: 2,
            severity,
            message: "a problem".to_owned(),
            source: None,
            code: None,
        };
        pane.set_problems(vec![
            problem(1, acpilot_proto::file::DiagnosticSeverity::Warning),
            problem(2, acpilot_proto::file::DiagnosticSeverity::Error),
        ]);
        assert_eq!(pane.problem(0), Some('W'));
        assert_eq!(pane.problem(1), Some('E'));

        let mut preferences = acpilot_profile::prefs::defaults().expect("defaults");
        preferences.diagnostics_min_severity = acpilot_proto::file::DiagnosticSeverity::Error;
        pane.set_preferences(&preferences);
        assert_eq!(pane.problem(0), None, "a warning is below an error floor");
        assert_eq!(pane.problem(1), Some('E'));
    }

    #[test]
    fn a_language_with_no_grammar_is_still_drawn() {
        let mut grammars = Grammars::new();
        let seed = EditorBuffer {
            path: "Makefile".to_owned(),
            language: "make".to_owned(),
            lines: vec!["all:\n\techo hi".to_owned()],
            cursor: (0, 0),
        };
        let mut pane = EditorPane::seeded(&seed, LineChanges::default(), &mut grammars);
        assert!(!pane.has_grammar(), "the registry has no make grammar");
        assert_eq!(pane.language(), "no grammar");
        pane.resize(4, 40);
        let painted = pane.paint();
        assert_eq!(painted.len(), 2, "the seeded line held a newline");
        assert!(painted[0].runs.iter().all(|run| run.token.is_none()));
    }
}
