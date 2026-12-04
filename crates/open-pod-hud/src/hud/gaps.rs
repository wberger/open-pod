// SPDX-License-Identifier: GPL-3.0-or-later
//! The ranking's gap column and the gap messages: each racer's gap text, cached as the game does,
//! never less than the row above's.

use open_pod_math::Fixed;

use super::{HudTexts, latin1};
use crate::message::TimedMessage;
use crate::state::Racer;
use crate::time;

/// A gap as the panel words it: `+ 1 Lap`, `+ 2 Laps`, or the time.
pub(super) fn gap_text(gap: crate::state::RacerGap, texts: &HudTexts) -> Vec<u8> {
    let mut text = match gap.laps {
        0 => latin1(&time::gap(gap.time)),
        1 => latin1(&format!("+ 1 {}", texts.lap)),
        laps => {
            let mut text = b"+ 0 ".to_vec();
            text[2] = text[2].wrapping_add(laps as u8);
            text.extend(latin1(&texts.laps));
            text
        }
    };
    if text.len() < 3 {
        text = latin1(&time::gap(Fixed::ZERO));
    }
    text
}

/// The ranking shows this much of a gap.
pub(super) const GAP_SHOWN: usize = 7;

/// A lap down counts as 300 s against the times below.
const SECONDS_PER_LAP_DOWN: i32 = 0x12C_0000;

/// A finished racer's cached lap, once its total is formatted.
const FINISHED_MARK: u8 = 200;

/// The leader's checkpoints after which a racer's unchanged gap goes.
const STALE_CHECKPOINTS: u8 = 3;

/// A retired racer's gap.
const RETIRED: &[u8] = b"-------";

/// The ranking keeps each racer's gap text until its lap or sector changes, or the leader's does.
#[derive(Clone, Debug, Default)]
pub(super) struct Gaps {
    racers: Vec<GapCache>,
    /// The leader the gaps were last refreshed for.
    leader: usize,
}

/// One racer's gap as shown.
#[derive(Clone, Debug, Default)]
struct GapCache {
    lap: u8,
    sector: u8,
    text: Vec<u8>,
    value: i32,
    /// The leader's checkpoints passed while this racer stayed in `stale_sector`.
    stale: u8,
    stale_sector: u8,
}

/// A gap message: asked for by the race, running until its time is up.
#[derive(Clone, Debug, Default)]
pub(super) struct GapMessage {
    pub(super) due: bool,
    pub(super) message: Option<TimedMessage>,
}

/// What the rows above have shown: the gap below may not be smaller.
#[derive(Default)]
pub(super) struct Shown {
    largest: Option<i32>,
    text: Vec<u8>,
}

/// A gap row's place in the ranking: the first shown, or one below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    First,
    Later,
}

impl Gaps {
    fn of(&mut self, racer: &Racer) -> &mut GapCache {
        let index = usize::from(racer.number.max(1) - 1);
        if self.racers.len() <= index {
            self.racers.resize_with(index + 1, GapCache::default);
        }
        &mut self.racers[index]
    }

    /// When the leader reaches a new lap or sector: a new leader refreshes the shown rows'
    /// gaps; the same one marks the gaps of racers that stay put, and clears them after three.
    pub(super) fn leader_moved(
        &mut self,
        ranking: &[Racer],
        first: usize,
        end: usize,
        texts: &HudTexts,
    ) {
        let Some(leader) = ranking.first() else {
            return;
        };
        if leader.finished {
            return;
        }
        let index = usize::from(leader.number.max(1) - 1);
        let cache = self.of(leader);
        if (cache.lap, cache.sector) == (leader.lap, leader.sector) {
            return;
        }
        cache.lap = leader.lap;
        cache.sector = leader.sector;
        cache.stale = 0;
        cache.stale_sector = leader.sector;
        if self.leader == index {
            let mut by_index: Vec<&Racer> = ranking.iter().collect();
            by_index.sort_by_key(|r| r.number);
            for racer in by_index.into_iter().filter(|r| !r.finished) {
                let cache = self.of(racer);
                if cache.sector == cache.stale_sector {
                    cache.stale = cache.stale.saturating_add(1);
                    if cache.stale >= STALE_CHECKPOINTS {
                        cache.text.clear();
                    }
                }
            }
        } else {
            for racer in ranking
                .iter()
                .take(end.saturating_sub(1))
                .skip(first.max(2) - 1)
                .filter(|r| !r.finished)
            {
                self.of(racer).take_gap(racer, texts);
            }
        }
        self.leader = index;
    }

    /// A row's gap text: retired, the total at the finish, the leader's lap and sector, or the gap,
    /// never less than the row above's.
    pub(super) fn row(
        &mut self,
        racer: &Racer,
        rank: usize,
        row: Row,
        shown: &mut Shown,
        texts: &HudTexts,
    ) -> Vec<u8> {
        if racer.retired {
            return RETIRED.to_vec();
        }
        let cache = self.of(racer);
        if racer.finished {
            if cache.lap != FINISHED_MARK {
                cache.text = latin1(&time::total(racer.lap_start));
                cache.lap = FINISHED_MARK;
            }
            return cache.text.clone();
        }
        if rank == 1 {
            if racer.lap == 0 {
                return Vec::new();
            }
            let part = texts.part.chars().next().unwrap_or('P');
            let lap = &texts.lap_short;
            return latin1(&format!("{lap}{} {part}{}", racer.lap, racer.sector + 1));
        }
        if (cache.lap, cache.sector) != (racer.lap, racer.sector) {
            cache.stale = 0;
            cache.stale_sector = racer.sector;
            cache.sector = racer.sector;
            cache.lap = racer.lap;
            cache.take_gap(racer, texts);
        }
        let mut text = cache.text.clone();
        text.truncate(GAP_SHOWN);
        if row == Row::Later
            && shown.largest.is_some_and(|l| l > cache.value)
            && !cache.text.is_empty()
        {
            cache.text.clone_from(&shown.text);
            cache.value = shown.largest.unwrap_or_default();
            return shown.text.clone();
        }
        if cache.text.is_empty() {
            return text;
        }
        shown.largest = Some(cache.value);
        shown.text.clone_from(&text);
        text
    }
}

impl GapCache {
    /// The racer's gap as text: `+ 1 Lap` and 300 s a lap, or the time.
    fn take_gap(&mut self, racer: &Racer, texts: &HudTexts) {
        let gap = racer.gap;
        if gap.laps > 0 {
            let mut text = b"+ 0 ".to_vec();
            text[2] = text[2].wrapping_add(gap.laps as u8);
            text.extend(latin1(&texts.lap_short));
            self.text = text;
            self.value = gap.laps.wrapping_mul(SECONDS_PER_LAP_DOWN);
        } else if gap.time > Fixed::ZERO {
            self.text = latin1(&time::gap(gap.time));
            self.value = gap.time.raw();
        }
    }
}
