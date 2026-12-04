// SPDX-License-Identifier: GPL-3.0-or-later
//! Indeo 4's B-frames in display order. `FFmpeg` gives each picture at its packet's time, as
//! decoded; the intro (from 45 s) is coded `I B B P B B P … null`, where an inter picture shows
//! after the two B-frames stored behind it, and a null frame (whose decoded picture matches
//! nothing) shows the one held. Without this the picture jumps back and forth, in any
//! `FFmpeg`-based player.
//!
//! ```text
//! packets  I  B1 B2 P1 B3 B4 P2 B5 B6 null
//! shown    I  B1 B2 -  B3 B4 P1 B5 B6 P2     each at its packet's time
//! ```
//!
//! The order was measured on the decoded intro: it leaves no picture nearer the one after next
//! than the next *(inferred, the Indeo decoder `ir41_32.dll` not traced)*.

use crate::Picture;

/// The bit stream's picture start code (`0x3FFF8`, 18 bits) and the frame type after it.
const SYNC: u32 = 0x3_FFF8;
const SYNC_BITS: u32 = 18;
const TYPE_MASK: u32 = 7;
const INTRA: u32 = 0;
const INTRA1: u32 = 1;
const INTER: u32 = 2;
const NULL_FIRST: u32 = 5;
const NULL_LAST: u32 = 6;

/// What a packet's picture does to the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// Inter: shows one inter picture later.
    Inter,
    /// Intra: shows at once, after a held inter picture, which it hides.
    Intra,
    /// No picture: the held reference shows here.
    Null,
    /// Bidirectional, or not a reference: shows at once.
    Shown,
}

impl Slot {
    /// The slot of an Indeo 4 packet, from its picture header (32-bit little-endian words read
    /// from the low bit).
    pub(crate) fn of(packet: &[u8]) -> Self {
        let Some(word) = packet.first_chunk::<4>().map(|w| u32::from_le_bytes(*w)) else {
            return Self::Shown;
        };
        if word & ((1 << SYNC_BITS) - 1) != SYNC {
            return Self::Shown;
        }
        match (word >> SYNC_BITS) & TYPE_MASK {
            INTRA | INTRA1 => Self::Intra,
            INTER => Self::Inter,
            NULL_FIRST | NULL_LAST => Self::Null,
            _ => Self::Shown,
        }
    }
}

/// The inter picture waiting for its slot.
#[derive(Debug, Default)]
pub(crate) struct Reorder {
    held: Option<Picture>,
    /// The last slot's time and the one before: the held picture's time at the end.
    last: u32,
    step: u32,
}

impl Reorder {
    /// A decoded picture in its packet's slot; the pictures to show there, the last on top.
    pub(crate) fn place(&mut self, slot: Slot, picture: Picture) -> Vec<Picture> {
        let time = picture.milliseconds;
        self.step = time.saturating_sub(self.last);
        self.last = time;
        let at_slot = |held: Picture| Picture {
            milliseconds: time,
            rgba: held.rgba,
        };
        match slot {
            Slot::Inter => self
                .held
                .replace(picture)
                .map(at_slot)
                .into_iter()
                .collect(),
            Slot::Intra => self
                .held
                .take()
                .map(at_slot)
                .into_iter()
                .chain([picture])
                .collect(),
            Slot::Null => vec![self.held.take().map_or(picture, at_slot)],
            Slot::Shown => vec![picture],
        }
    }

    /// The end: the held picture, a slot after the last.
    pub(crate) fn flush(&mut self) -> Option<Picture> {
        let milliseconds = self.last + self.step;
        self.held.take().map(|held| Picture {
            milliseconds,
            rgba: held.rgba,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(milliseconds: u32, id: u8) -> Picture {
        Picture {
            milliseconds,
            rgba: vec![id],
        }
    }

    fn shown(packets: &[(Slot, u8)]) -> (Vec<Picture>, Option<Picture>) {
        let mut reorder = Reorder::default();
        let shown = packets
            .iter()
            .enumerate()
            .flat_map(|(k, &(slot, id))| reorder.place(slot, picture(k as u32 * 40, id)))
            .collect();
        (shown, reorder.flush())
    }

    /// `I B B P B B P B B null`, 40 ms apart: shown `I B B - B B P B B P`, each at its packet's
    /// time, as the intro's frames 1301–1309 run smoothest.
    #[test]
    fn inter_pictures_show_after_their_b_frames() {
        let (shown, end) = shown(&[
            (Slot::Intra, b'I'),
            (Slot::Shown, b'a'),
            (Slot::Shown, b'b'),
            (Slot::Inter, b'P'),
            (Slot::Shown, b'c'),
            (Slot::Shown, b'd'),
            (Slot::Inter, b'Q'),
            (Slot::Shown, b'e'),
            (Slot::Shown, b'f'),
            (Slot::Null, b'-'),
        ]);
        let expected: Vec<_> = [(0, b'I'), (1, b'a'), (2, b'b'), (4, b'c'), (5, b'd')]
            .into_iter()
            .chain([(6, b'P'), (7, b'e'), (8, b'f'), (9, b'Q')])
            .map(|(k, id)| picture(k * 40, id))
            .collect();
        assert_eq!(shown, expected);
        assert_eq!(end, None);
    }

    /// An intra picture shows at once, a held inter picture before it; one still held at the
    /// end shows a slot after the last.
    #[test]
    fn intra_pictures_show_at_once() {
        let (shown, end) = shown(&[
            (Slot::Inter, b'P'),
            (Slot::Intra, b'I'),
            (Slot::Inter, b'Q'),
        ]);
        assert_eq!(shown, [picture(40, b'P'), picture(40, b'I')]);
        assert_eq!(end, Some(picture(120, b'Q')));
    }

    /// Start code `0x3FFF8`, then the type: 0 intra, 2 inter, 3 bidirectional, 6 null.
    #[test]
    fn the_slot_comes_from_the_header() {
        let header = |kind: u32| (SYNC | kind << SYNC_BITS).to_le_bytes();
        assert_eq!(Slot::of(&header(0)), Slot::Intra);
        assert_eq!(Slot::of(&header(2)), Slot::Inter);
        assert_eq!(Slot::of(&header(3)), Slot::Shown);
        assert_eq!(Slot::of(&header(6)), Slot::Null);
        assert_eq!(Slot::of(&[0; 4]), Slot::Shown);
    }
}
