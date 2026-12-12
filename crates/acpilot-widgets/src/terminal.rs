//! The attach side of a Forge terminal pane.
//!
//! `forge-term` is an emulator, not a transport: bytes in, cells out. Everything a
//! reconnecting pane needs around it is here, because the same rules must hold for
//! the TUI, the window and any future host.
//!
//! The daemon replays a screen on attach and then streams the program's output.
//! A pane that reconnects mid-build can therefore receive a frame it already drew,
//! or miss one while its socket was down. Both are worse than a dropped frame: a
//! duplicate redraws a command prompt a second time, and a hole feeds the emulator
//! an escape sequence without the bytes that gave it meaning. So a frame is drawn
//! once, in order, and a gap asks for a new attach instead of guessing.

/// One binary frame from an attached terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The daemon's sequence for this pane, starting at 1 for a new program.
    pub seq: u64,
    /// Columns the frame was drawn at.
    pub cols: u16,
    /// Rows the frame was drawn at.
    pub rows: u16,
    /// The bytes to feed the emulator.
    pub data: Vec<u8>,
}

/// A frame the pane must draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// The frame's sequence, which is the cursor after it is drawn.
    pub seq: u64,
    /// The bytes.
    pub data: Vec<u8>,
    /// The new grid shape, when it differs from the one already drawn.
    pub resized: Option<(u16, u16)>,
}

/// What to do with an arriving frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Draw it, and feed its bytes into the emulator.
    Draw(Delivery),
    /// Already drawn. Nothing to do: a replayed screen is not a second screen.
    Duplicate {
        /// The sequence that was drawn already.
        seq: u64,
    },
    /// A frame is missing. Reattach from [`AttachRelay::resume_query`]. Feeding on
    /// top of the hole would paint a screen neither side can explain.
    Gap {
        /// The sequence the pane expected next.
        expected: u64,
        /// The sequence that arrived instead.
        got: u64,
    },
}

/// The pane's place in a terminal's stream.
#[derive(Debug, Clone, Default)]
pub struct AttachRelay {
    cursor: u64,
    size: Option<(u16, u16)>,
    /// A gap raises this flag and a reattach clears it. While the flag is up,
    /// every frame is a gap. The pane is waiting for the screen, not drawing
    /// around the hole.
    waiting: bool,
}

impl AttachRelay {
    /// A relay for a pane that has not attached yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The sequence the pane drew up to.
    #[must_use]
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// The query a reconnect sends, so the daemon can answer from where the pane
    /// stopped rather than from the beginning of the stream.
    #[must_use]
    pub fn resume_query(&self) -> String {
        format!("since={}", self.cursor)
    }

    /// Take the daemon's `Attached` notice: the replay it is about to send ends at
    /// `cursor`.
    ///
    /// The host draws that replay itself. This call is what makes the live frames
    /// after it line up, and what clears a gap.
    pub fn attached(&mut self, cursor: u64) {
        self.cursor = cursor;
        self.waiting = false;
    }

    /// Take one live frame.
    pub fn accept(&mut self, frame: Frame) -> Step {
        if self.waiting {
            return Step::Gap {
                expected: self.cursor + 1,
                got: frame.seq,
            };
        }
        if frame.seq <= self.cursor {
            return Step::Duplicate { seq: frame.seq };
        }
        let expected = self.cursor + 1;
        if self.cursor != 0 && frame.seq != expected {
            self.waiting = true;
            return Step::Gap {
                expected,
                got: frame.seq,
            };
        }

        let shape = (frame.cols, frame.rows);
        let resized = if self.size == Some(shape) {
            None
        } else {
            self.size = Some(shape);
            Some(shape)
        };
        self.cursor = frame.seq;
        Step::Draw(Delivery {
            seq: frame.seq,
            data: frame.data,
            resized,
        })
    }

    /// The resize control to send, when the pane's shape changed.
    ///
    /// A resize that repeats the size the program already has makes the program
    /// redraw for nothing, which on a full-screen TUI is a flicker.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Option<(u16, u16)> {
        if cols == 0 || rows == 0 {
            return None;
        }
        let shape = (cols, rows);
        if self.size == Some(shape) {
            return None;
        }
        self.size = Some(shape);
        Some(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(seq: u64, cols: u16, rows: u16) -> Frame {
        Frame {
            seq,
            cols,
            rows,
            data: vec![b'a' + u8::try_from(seq % 26).expect("small")],
        }
    }

    #[test]
    fn a_replayed_frame_at_the_cursor_is_not_drawn_twice() {
        let mut relay = AttachRelay::new();
        relay.attached(10);

        assert_eq!(relay.cursor(), 10);
        assert_eq!(
            relay.accept(frame(10, 80, 24)),
            Step::Duplicate { seq: 10 },
            "the replay already drew frame 10"
        );
        assert_eq!(relay.cursor(), 10);
    }

    #[test]
    fn the_next_frame_is_drawn_and_moves_the_cursor() {
        let mut relay = AttachRelay::new();
        relay.attached(10);

        let step = relay.accept(frame(11, 80, 24));
        assert!(matches!(step, Step::Draw(delivery) if delivery.seq == 11));
        assert_eq!(relay.cursor(), 11);
    }

    #[test]
    fn a_lost_frame_asks_for_a_new_attach_instead_of_drawing_a_hole() {
        let mut relay = AttachRelay::new();
        relay.attached(10);
        relay.accept(frame(11, 80, 24));

        assert_eq!(
            relay.accept(frame(13, 80, 24)),
            Step::Gap {
                expected: 12,
                got: 13
            }
        );
        assert_eq!(
            relay.accept(frame(14, 80, 24)),
            Step::Gap {
                expected: 12,
                got: 14
            },
            "nothing is drawn while the pane waits for the screen"
        );
        assert_eq!(relay.cursor(), 11, "the cursor did not move past the hole");
        assert_eq!(relay.resume_query(), "since=11");
    }

    #[test]
    fn a_reattach_names_the_sequence_it_resumed_from_and_draws_again() {
        let mut relay = AttachRelay::new();
        relay.attached(10);
        relay.accept(frame(13, 80, 24));

        relay.attached(13);
        assert_eq!(relay.resume_query(), "since=13");
        let step = relay.accept(frame(14, 80, 24));
        assert!(matches!(step, Step::Draw(delivery) if delivery.seq == 14));
    }

    #[test]
    fn the_first_frame_of_a_fresh_attach_sets_the_cursor() {
        let mut relay = AttachRelay::new();
        let step = relay.accept(frame(7, 100, 30));
        assert!(matches!(step, Step::Draw(delivery) if delivery.seq == 7));
        assert_eq!(relay.cursor(), 7);
    }

    #[test]
    fn a_resize_is_sent_once_for_each_shape() {
        let mut relay = AttachRelay::new();
        assert_eq!(relay.resize(80, 24), Some((80, 24)));
        assert_eq!(relay.resize(80, 24), None, "the program already has it");
        assert_eq!(relay.resize(100, 30), Some((100, 30)));
        assert_eq!(relay.resize(0, 30), None, "no pane has zero columns");
    }

    #[test]
    fn a_frame_with_a_new_grid_reports_the_resize_with_it() {
        let mut relay = AttachRelay::new();
        relay.attached(1);
        let step = relay.accept(frame(2, 120, 40));
        assert!(matches!(
            step,
            Step::Draw(Delivery {
                resized: Some((120, 40)),
                ..
            })
        ));
        let step = relay.accept(frame(3, 120, 40));
        assert!(matches!(step, Step::Draw(Delivery { resized: None, .. })));
    }
}
