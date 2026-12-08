// SPDX-License-Identifier: GPL-3.0-or-later
//! The computer drivers of a race: their cars, drivers, races and poses.

use open_pod_mesh::CarPose;
use open_pod_physics::{AiDriver, AiShared, AiTrack, Difficulty, Race, WHEELS};

/// A computer driver's car beside the humans'.
#[derive(Clone)]
pub(crate) struct Rival {
    /// Its name in the ranking.
    pub(crate) name: String,
    pub(crate) driver: AiDriver,
    pub(crate) race: Option<Race>,
    pub(crate) roll: [f32; WHEELS],
    /// The last two ticks, as for the player's car.
    pub(crate) pose: (CarPose, CarPose),
    /// How many of the tick's crossing effects its driver has answered: a collision's push can add
    /// more.
    pub(crate) answered: usize,
}

/// What the drivers share.
pub(crate) struct AiState {
    pub(crate) track: AiTrack,
    pub(crate) shared: AiShared,
    pub(crate) difficulty: Difficulty,
}

/// The car slots of the competitors: each the slot its entry names (0 when it names none) while
/// that is free, else the first free one from slot 1 up, wrapping; slot 1 when none is. The humans'
/// cars hold their slots, those of the list's.
#[must_use]
pub(crate) fn assign_cars(humans: &[usize], wanted: &[Option<i32>], slots: usize) -> Vec<usize> {
    let mut used = vec![false; slots];
    for &human in humans {
        if let Some(u) = used.get_mut(human) {
            *u = true;
        }
    }
    wanted
        .iter()
        .map(|&want| {
            let want = want
                .and_then(|w| usize::try_from(w).ok())
                .filter(|&w| w < slots)
                .unwrap_or(0);
            let slot = if used[want] {
                (1..=slots)
                    .map(|k| k % slots)
                    .find(|&k| !used[k])
                    .unwrap_or(1)
            } else {
                want
            };
            used[slot] = true;
            slot
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn competitors_get_their_car_unless_taken() {
        // The player drives slot 1; the second competitor wants it too and gets slot 2, the
        // first free one from 1 up. An entry without a number wants slot 0.
        assert_eq!(assign_cars(&[1], &[Some(3), Some(1), None], 16), [3, 2, 0]);
        // Out of range counts as slot 0.
        assert_eq!(assign_cars(&[0], &[Some(99)], 4), [1]);
    }

    #[test]
    fn beltane_normal_gives_the_original_grid() {
        // The player drives AV1, slot 4 of GAMMA SABER SCORP SHIVAN AV1 DOPPLE BAKAR ARC. Luigi
        // wants 4 and gets DOPPLE (5); Chris wants 5 and wraps to GAMMA (0), as in the original.
        let wanted = [1, 3, 2, 6, 4, 7, 5].map(Some);
        assert_eq!(assign_cars(&[4], &wanted, 8), [1, 3, 2, 6, 5, 7, 0]);
    }

    #[test]
    fn both_humans_cars_are_taken() {
        // The humans drive slots 1 and 3: the competitors wanting them get the next free ones.
        assert_eq!(assign_cars(&[1, 3], &[Some(1), Some(3)], 8), [2, 4]);
    }
}
