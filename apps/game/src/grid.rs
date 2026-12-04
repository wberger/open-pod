// SPDX-License-Identifier: GPL-3.0-or-later
//! The starting grid: each racer's slot, by racer, the humans first.
//!
//! ```text
//! first race     computer drivers 0 … k−1, humans k …         (file order)
//! later races    slot = racers − last rank: the winner last
//! restart        the race's own grid: rank reset to racers − slot
//! ```

use open_pod_physics::RunKind;

/// Time Attack's grid slot.
pub(crate) const TIME_ATTACK_SLOT: usize = 7;

/// The computer drivers on the first slots in file order, the humans behind them, human `i`
/// on slot `rivals + i`; Time Attack's one human on slot 7.
pub(crate) fn standard(kind: RunKind, humans: usize, rivals: usize) -> Vec<usize> {
    match kind {
        RunKind::Race => (rivals..rivals + humans).chain(0..rivals).collect(),
        RunKind::TimeAttack | RunKind::FreePractice => {
            (TIME_ATTACK_SLOT..TIME_ATTACK_SLOT + humans).collect()
        }
    }
}

/// A championship race after the first: racer `r` on slot `racers − ranks[r]`, so the last race's
/// winner starts last. A slot off the grid or taken already, or a racer without a rank, goes to the
/// first free slot.
pub(crate) fn reversed(ranks: &[Option<u8>]) -> Vec<usize> {
    let racers = ranks.len();
    let mut taken = vec![false; racers];
    let wanted: Vec<Option<usize>> = ranks
        .iter()
        .map(|rank| {
            let slot = rank
                .and_then(|rank| racers.checked_sub(usize::from(rank)))
                .filter(|&slot| slot < racers && !taken[slot])?;
            taken[slot] = true;
            Some(slot)
        })
        .collect();

    // The rest, in racer order, on the free slots from the front.
    wanted
        .into_iter()
        .map(|slot| {
            slot.unwrap_or_else(|| {
                let free = taken.iter().position(|&t| !t).unwrap_or_default();
                taken[free] = true;
                free
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_humans_start_behind_the_computer_drivers() {
        assert_eq!(standard(RunKind::Race, 2, 3), [3, 4, 0, 1, 2]);
        assert_eq!(standard(RunKind::TimeAttack, 1, 0), [7]);
    }

    /// The winner starts last, the last first.
    #[test]
    fn the_last_result_reversed() {
        let ranks = [Some(2), Some(4), Some(1), Some(3)];
        assert_eq!(reversed(&ranks), [2, 0, 3, 1]);
    }

    /// No rank, a rank twice or one off the grid: the first free slot.
    #[test]
    fn a_racer_without_a_place_takes_the_first_free_slot() {
        let ranks = [None, Some(1), Some(1), Some(0), Some(9)];
        assert_eq!(reversed(&ranks), [0, 4, 1, 2, 3]);
    }
}
