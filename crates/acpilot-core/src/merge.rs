//! Combining two edits that both started from one text.
//!
//! The outbox refuses a write when the file moved under the buffer. Both texts
//! derive from the version the client read, so the daemon can offer what a person
//! would write: every change from both sides, when they touch different lines.
//!
//! When they touch the same lines there is nothing a program should choose, and this
//! returns `None` rather than invent one. A person reads the diff and writes the one
//! text they meant.

use similar::{DiffOp, TextDiff};

/// One side of a merge, as the line ranges it changed in the base text.
struct Side<'a> {
    lines: Vec<&'a str>,
    /// The ops that are not `Equal`, in base order.
    ops: Vec<DiffOp>,
}

impl<'a> Side<'a> {
    fn new(base: &str, text: &'a str) -> Self {
        let lines: Vec<&str> = text.lines().collect();
        let ops = TextDiff::from_lines(base, text)
            .ops()
            .iter()
            .filter(|op| !matches!(op, DiffOp::Equal { .. }))
            .copied()
            .collect();
        Self { lines, ops }
    }

    /// The lines this side wrote in place of `op`.
    fn written(&self, op: &DiffOp) -> &[&'a str] {
        &self.lines[op.new_range()]
    }
}

/// The base text with both sides' changes, or `None` when they overlap.
///
/// A line changed on both sides is the overlap that matters. An insertion that lands
/// strictly inside a block the other side replaced has no line to sit between, so it
/// counts as overlap too. The merge keeps insertions at the same point from both
/// sides, ours first, because neither replaces a line the other wrote.
///
/// The result ends as `theirs` ends. The write lands on that file, so its last line is
/// the one the person already has.
#[must_use]
pub fn clean(base: &str, ours: &str, theirs: &str) -> Option<String> {
    let base_lines: Vec<&str> = base.lines().collect();
    let ends_with_newline = theirs.ends_with('\n');
    let ours = Side::new(base, ours);
    let theirs = Side::new(base, theirs);
    for a in &ours.ops {
        for b in &theirs.ops {
            if clash(a, b) {
                return None;
            }
        }
    }

    let mut out: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < base_lines.len() {
        for side in [&ours, &theirs] {
            out.extend_from_slice(insertions(side, index));
        }
        // At most one side replaces the lines at `index`: a clash would have been
        // caught above.
        if let Some((side, op)) = replacing(&ours, index).or_else(|| replacing(&theirs, index)) {
            out.extend_from_slice(side.written(op));
            index = op.old_range().end;
            continue;
        }
        out.push(base_lines[index]);
        index += 1;
    }
    for side in [&ours, &theirs] {
        out.extend_from_slice(insertions(side, base_lines.len()));
    }

    let mut text = out.join("\n");
    if ends_with_newline {
        text.push('\n');
    }
    Some(text)
}

fn insertions<'s, 'a>(side: &'s Side<'a>, at: usize) -> &'s [&'a str] {
    side.ops
        .iter()
        .find(|op| op.old_range().is_empty() && op.old_range().start == at)
        .map_or(&[], |op| side.written(op))
}

fn replacing<'s, 'a>(side: &'s Side<'a>, at: usize) -> Option<(&'s Side<'a>, &'s DiffOp)> {
    side.ops
        .iter()
        .find(|op| !op.old_range().is_empty() && op.old_range().start == at)
        .map(|op| (side, op))
}

/// Whether two changed ranges cannot be kept together.
fn clash(a: &DiffOp, b: &DiffOp) -> bool {
    let (a, b) = (a.old_range(), b.old_range());
    match (a.is_empty(), b.is_empty()) {
        (true, true) => false,
        (true, false) => b.start < a.start && a.start < b.end,
        (false, true) => a.start < b.start && b.start < a.end,
        (false, false) => a.start < b.end && b.start < a.end,
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn lines_each_side_changed_apart_are_both_kept() {
        let base = "one\ntwo\nthree\n";
        let ours = "ONE\ntwo\nthree\n";
        let theirs = "one\ntwo\nTHREE\n";

        assert_eq!(
            clean(base, ours, theirs).as_deref(),
            Some("ONE\ntwo\nTHREE\n")
        );
    }

    #[test]
    fn insertions_at_different_points_both_land() {
        let base = "one\ntwo\n";
        let ours = "one\nmine\ntwo\n";
        let theirs = "one\ntwo\ntheirs\n";

        assert_eq!(
            clean(base, ours, theirs).as_deref(),
            Some("one\nmine\ntwo\ntheirs\n")
        );
    }

    #[test]
    fn a_line_both_sides_changed_is_no_answer() {
        let base = "one\ntwo\nthree\n";

        assert_eq!(
            clean(base, "one\nMINE\nthree\n", "one\nTHEIRS\nthree\n"),
            None
        );
    }

    #[test]
    fn a_deletion_beside_a_change_is_a_merge() {
        let base = "one\ntwo\nthree\n";
        let ours = "one\nthree\n";
        let theirs = "one\ntwo\nTHREE\n";

        assert_eq!(clean(base, ours, theirs).as_deref(), Some("one\nTHREE\n"));
    }

    #[test]
    fn two_insertions_at_one_point_keep_both_ours_first() {
        let base = "one\n";
        let ours = "one\nmine\n";
        let theirs = "one\ntheirs\n";

        assert_eq!(
            clean(base, ours, theirs).as_deref(),
            Some("one\nmine\ntheirs\n")
        );
    }

    #[test]
    fn a_side_that_changed_nothing_gives_the_other_side() {
        let base = "one\ntwo\n";
        let theirs = "one\nTWO\nthree\n";

        assert_eq!(
            clean(base, base, theirs).as_deref(),
            Some("one\nTWO\nthree\n")
        );
    }

    #[test]
    fn the_files_ending_is_the_one_kept() {
        let base = "one\ntwo";
        let ours = "ONE\ntwo";

        assert_eq!(clean(base, ours, base).as_deref(), Some("ONE\ntwo"));
        assert_eq!(
            clean(base, ours, "one\ntwo\n").as_deref(),
            Some("ONE\ntwo\n")
        );
    }

    #[test]
    fn an_insertion_before_a_replaced_block_still_merges() {
        let base = "a\nb\nc\n";
        let ours = "a\nx\nb\nc\n";
        let theirs = "a\nB1\nB2\nc\n";

        assert_eq!(
            clean(base, ours, theirs).as_deref(),
            Some("a\nx\nB1\nB2\nc\n")
        );
    }

    #[test]
    fn an_insertion_inside_a_replaced_block_is_no_answer() {
        // The insertion has no line to sit between: either order loses what somebody
        // meant, so nothing here picks one.
        let base = "a\nb\nc\nd\n";
        let ours = "a\nb\nx\nc\nd\n";
        let theirs = "a\nBC\nd\n";

        assert_eq!(clean(base, ours, theirs), None);
    }
}
