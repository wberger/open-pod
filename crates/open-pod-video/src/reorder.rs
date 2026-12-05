// SPDX-License-Identifier: GPL-3.0-or-later
//! Indeo 4's B-frames in display order. `FFmpeg` gives each picture at its packet's time, as
//! decoded; the intro (from 45 s) is coded `I B B P B B P … null`, where an inter picture shows
//! after the two B-frames stored behind it. The intra packet carries an inter picture too (P0),
//! which `FFmpeg` gives at the null frame; it belongs in the first inter slot. Without this the
//! picture jumps back and forth, in any `FFmpeg`-based player.
//!
//! ```text
//! packets  I  B1 B2 P1 B3 B4 P2 B5 B6 null
//! decoded  I  B1 B2 P1 B3 B4 P2 B5 B6 P0
//! shown    I  B1 B2 P0 B3 B4 P1 B5 B6 P2     each at its packet's time
//! ```
//!
//! The pictures after P0's slot wait for it. The order was measured on the decoded intro: every
//! step is as smooth as between B-frames *(inferred, the Indeo decoder `ir41_32.dll` not traced)*.

use std::mem;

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

/// Whether an intra picture's packed inter picture (P0) is still to find its slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Packed {
    /// An intra picture came: the next inter slot is P0's.
    Expected,
    #[default]
    Placed,
}

/// The pictures waiting for their slots.
#[derive(Debug, Default)]
pub(crate) struct Reorder {
    /// The inter picture waiting for the next inter slot.
    held: Option<Picture>,
    packed: Packed,
    /// P0's slot time, while it is not decoded yet, and the pictures shown after it.
    gap: Option<u32>,
    behind: Vec<Picture>,
    /// The last slot's time and the one before: the held picture's time at the end.
    last: u32,
    step: u32,
}

impl Reorder {
    /// A decoded picture in its packet's slot; the pictures to show now, in order.
    pub(crate) fn place(&mut self, slot: Slot, picture: Picture) -> Vec<Picture> {
        let time = picture.milliseconds;
        self.step = time.saturating_sub(self.last);
        self.last = time;
        let at_slot = |held: Picture| Picture {
            milliseconds: time,
            rgba: held.rgba,
        };

        let mut shown = Vec::new();
        match slot {
            Slot::Inter => match self.held.replace(picture) {
                Some(held) => shown.push(at_slot(held)),
                None if self.packed == Packed::Expected => self.gap = Some(time),
                None => {}
            },
            Slot::Intra => {
                // A P0 never given leaves its slot empty.
                shown = self.release();
                shown.extend(self.held.take().map(at_slot));
                shown.push(picture);
            }
            Slot::Null => match self.gap.take() {
                Some(milliseconds) => {
                    shown.push(Picture {
                        milliseconds,
                        rgba: picture.rgba,
                    });
                    shown.append(&mut self.behind);
                    shown.extend(self.held.take().map(at_slot));
                }
                None => shown.push(self.held.take().map_or(picture, at_slot)),
            },
            Slot::Shown => shown.push(picture),
        }
        self.packed = match slot {
            Slot::Intra => Packed::Expected,
            Slot::Inter | Slot::Null => Packed::Placed,
            Slot::Shown => self.packed,
        };

        // Behind P0's slot, pictures wait.
        if self.gap.is_some() {
            self.behind.append(&mut shown);
        }
        shown
    }

    /// The end: the waiting pictures, then the held one a slot after the last.
    pub(crate) fn flush(&mut self) -> Vec<Picture> {
        let milliseconds = self.last + self.step;
        let mut shown = self.release();
        shown.extend(self.held.take().map(|held| Picture {
            milliseconds,
            rgba: held.rgba,
        }));
        shown
    }

    /// The pictures behind P0's slot, the slot left empty.
    fn release(&mut self) -> Vec<Picture> {
        self.gap = None;
        mem::take(&mut self.behind)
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

    fn shown(packets: &[(Slot, u8)]) -> (Vec<Picture>, Vec<Picture>) {
        let mut reorder = Reorder::default();
        let shown = packets
            .iter()
            .enumerate()
            .flat_map(|(k, &(slot, id))| reorder.place(slot, picture(k as u32 * 40, id)))
            .collect();
        (shown, reorder.flush())
    }

    /// `I B B P B B P B B null`, 40 ms apart, the null frame giving the inter picture packed
    /// with the intra one (`0`): shown `I B B 0 B B P B B Q`, each at its packet's time.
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
            (Slot::Null, b'0'),
        ]);
        let expected: Vec<_> = [(0, b'I'), (1, b'a'), (2, b'b'), (3, b'0'), (4, b'c')]
            .into_iter()
            .chain([(5, b'd'), (6, b'P'), (7, b'e'), (8, b'f'), (9, b'Q')])
            .map(|(k, id)| picture(k * 40, id))
            .collect();
        assert_eq!(shown, expected);
        assert_eq!(end, []);
    }

    /// Without inter pictures between, the packed one shows in the null frame's slot.
    #[test]
    fn a_packed_inter_picture_alone_shows_in_its_null_slot() {
        let (shown, _) = shown(&[
            (Slot::Intra, b'I'),
            (Slot::Shown, b'a'),
            (Slot::Null, b'0'),
            (Slot::Shown, b'b'),
        ]);
        assert_eq!(
            shown,
            [
                picture(0, b'I'),
                picture(40, b'a'),
                picture(80, b'0'),
                picture(120, b'b')
            ]
        );
    }

    /// An intra picture with no inter picture packed: its slot stays empty, the pictures behind
    /// it show at the next intra one.
    #[test]
    fn a_missing_packed_picture_leaves_its_slot_empty() {
        let (shown, _) = shown(&[
            (Slot::Intra, b'I'),
            (Slot::Inter, b'P'),
            (Slot::Shown, b'a'),
            (Slot::Intra, b'J'),
        ]);
        assert_eq!(
            shown,
            [
                picture(0, b'I'),
                picture(80, b'a'),
                picture(120, b'P'),
                picture(120, b'J')
            ]
        );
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
        assert_eq!(end, [picture(120, b'Q')]);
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
