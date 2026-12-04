// SPDX-License-Identifier: GPL-3.0-or-later
//! Team play: the lobby's team numbers make teams when they fit a pattern; a championship then
//! ranks the teams too, by the sums of their racers' points and times.
//!
//! ```text
//!  humans 4: 1 1 2 2            humans 6: 1 1 1 2 2 2 | 1 1 2 2 3 3
//!  humans 8: 1 1 1 1 2 2 2 2 | 1 1 2 2 3 3 4 4             (any order)
//!  teams: by points then time (or time then points), the order before; racers by race rank
//! ```

use open_pod_math::Fixed;

use crate::championship::{Ranking, Score, Standing};

/// The patterns: humans, the team numbers' sum and product, the teams.
const PATTERNS: [(usize, u32, u32, usize); 5] = [
    (4, 6, 4, 2),
    (6, 9, 8, 2),
    (6, 12, 36, 3),
    (8, 12, 16, 2),
    (8, 20, 576, 4),
];

/// The team numbers, by racer, when they make teams; else none.
///
/// *Port:* four humans make teams only two against two; the original asks all four numbers to be
/// set, its words giving no other shape.
pub(crate) fn teams(numbers: &[u8]) -> Option<Vec<u8>> {
    let sum: u32 = numbers.iter().map(|&n| u32::from(n)).sum();
    let product: u32 = numbers.iter().map(|&n| u32::from(n)).product();
    PATTERNS
        .iter()
        .any(|&(humans, s, p, _)| humans == numbers.len() && s == sum && p == product)
        .then(|| numbers.to_vec())
}

/// The team numbers from the words, by player; an untyped word is the player's name.
///
/// ```text
///  4  the first pair alike (0–1, 0–2, … 2–3) team 1, the others 2
///  6  shared words 1, 2, … by seat; 2–3 left untyped the next
///  8  shared words; 2 or 4 left untyped: the next to the left typed
///  else none
/// ```
pub(crate) fn numbers(words: &[&str], names: &[&str]) -> Vec<u8> {
    match words.len() {
        4 => pair_of_four(words),
        6 | 8 => shared(words, names),
        n => vec![0; n],
    }
}

/// Four humans' pairs, in the order compared.
const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

fn pair_of_four(words: &[&str]) -> Vec<u8> {
    let Some(&(a, b)) = PAIRS.iter().find(|&&(a, b)| words[a] == words[b]) else {
        return vec![0; words.len()];
    };
    (0..words.len())
        .map(|k| if k == a || k == b { 1 } else { 2 })
        .collect()
}

fn shared(words: &[&str], names: &[&str]) -> Vec<u8> {
    let n = words.len();
    let mut team = vec![0u8; n];
    let mut next = 1;

    // Each word shared, numbered by its first player's seat.
    for i in 0..n {
        if team[i] != 0 {
            continue;
        }
        let alike: Vec<usize> = (i + 1..n).filter(|&j| words[j] == words[i]).collect();
        if alike.is_empty() {
            continue;
        }
        for k in std::iter::once(i).chain(alike) {
            team[k] = next;
        }
        next += 1;
    }

    // The players left whose word is still their name, counted; the next team goes to
    // them (six) or, the test reversed, to the others left (eight).
    let untyped = |k: usize| words[k] == names[k];
    let left: Vec<usize> = (0..n).filter(|&k| team[k] == 0).collect();
    let count = left.iter().filter(|&&k| untyped(k)).count();
    let (sizes, takers_untyped): (&[usize], _) = if n == 6 {
        (&[2, 3], true)
    } else {
        (&[2, 4], false)
    };
    if sizes.contains(&count) {
        for k in left {
            if untyped(k) == takers_untyped {
                team[k] = next;
            }
        }
    }
    team
}

/// A team's line: its number, its racers best first, its sums.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Team {
    pub(crate) number: u8,
    pub(crate) racers: Vec<usize>,
    pub(crate) points: i32,
    pub(crate) time: Fixed,
}

/// The teams ranked: points then time, or time then points; then the order `before`; each team's
/// racers by their race rank (`ranked`, best first).
///
/// `values` gives each racer's points and time: this race's scores or the standings.
pub(crate) fn rank_teams(
    team_of: &[u8],
    values: impl Fn(usize) -> (i32, Fixed),
    ranked: &[usize],
    ranking: Ranking,
    before: &[Team],
) -> Vec<Team> {
    let mut teams: Vec<Team> = Vec::new();
    for &racer in ranked {
        let Some(&number) = team_of.get(racer) else {
            continue;
        };
        let at = teams
            .iter()
            .position(|team| team.number == number)
            .unwrap_or_else(|| {
                teams.push(Team {
                    number,
                    ..Team::default()
                });
                teams.len() - 1
            });
        let (points, time) = values(racer);
        let team = &mut teams[at];
        team.racers.push(racer);
        team.points += points;
        team.time += time;
    }
    let place = |number: u8| {
        before
            .iter()
            .position(|team| team.number == number)
            .unwrap_or(usize::from(number))
    };
    teams.sort_by(|a, b| {
        let points = b.points.cmp(&a.points);
        let time = a.time.cmp(&b.time);
        match ranking {
            Ranking::Points => points.then(time),
            Ranking::Time => time.then(points),
        }
        .then(place(a.number).cmp(&place(b.number)))
    });
    teams
}

/// This race's teams: the scores summed.
pub(crate) fn race_teams(
    team_of: &[u8],
    scores: &[Score],
    ranking: Ranking,
    before: &[Team],
) -> Vec<Team> {
    let ranked: Vec<usize> = scores.iter().map(|s| s.racer).collect();
    let values = |racer: usize| {
        scores
            .iter()
            .find(|s| s.racer == racer)
            .map_or((0, Fixed::ZERO), |s| (s.points, s.time))
    };
    rank_teams(team_of, values, &ranked, ranking, before)
}

/// The championship's teams: the standings summed; racers by this race's rank.
pub(crate) fn overall_teams(
    team_of: &[u8],
    standings: &[Standing],
    scores: &[Score],
    ranking: Ranking,
    before: &[Team],
) -> Vec<Team> {
    let ranked: Vec<usize> = scores.iter().map(|s| s.racer).collect();
    let values = |racer: usize| {
        standings
            .get(racer)
            .map_or((0, Fixed::ZERO), |s| (s.points, s.time))
    };
    rank_teams(team_of, values, &ranked, ranking, before)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two against two, three pairs, two fours, four pairs; nothing else.
    #[test]
    fn team_numbers_make_teams_in_patterns() {
        for numbers in [
            &[1, 2, 2, 1][..],
            &[2, 1, 1, 2, 1, 2],
            &[3, 1, 2, 3, 2, 1],
            &[1, 1, 2, 2, 2, 2, 1, 1],
            &[4, 3, 2, 1, 1, 2, 3, 4],
        ] {
            assert_eq!(teams(numbers).as_deref(), Some(numbers), "{numbers:?}");
        }
        for numbers in [
            &[1, 1][..],
            &[1, 1, 1, 2],
            &[1, 2, 3, 4],
            &[0, 0, 0, 0],
            &[1, 1, 2, 2, 3],
            &[1, 1, 1, 1, 2, 2],
        ] {
            assert_eq!(teams(numbers), None, "{numbers:?}");
        }
    }

    fn score(racer: usize, points: i32, seconds: i32) -> Score {
        Score {
            racer,
            points,
            time: Fixed::from_int(seconds),
        }
    }

    /// Points summed per team, more first; a tie by time, then by the order before; the
    /// racers by their rank in the race.
    #[test]
    fn teams_rank_by_their_sums() {
        let team_of = [1, 2, 1, 2];
        // Racer 1 won, then 2, 0, 3: team 2 has 4 + 1 points in 240 s, team 1 3 + 2 in 230 s.
        let scores = [
            score(1, 4, 100),
            score(2, 3, 110),
            score(0, 2, 120),
            score(3, 1, 140),
        ];
        let teams = race_teams(&team_of, &scores, Ranking::Points, &[]);
        let order: Vec<(u8, Vec<usize>, i32)> = (teams.iter())
            .map(|t| (t.number, t.racers.clone(), t.points))
            .collect();
        assert_eq!(
            order,
            [(1, vec![2, 0], 5), (2, vec![1, 3], 5)],
            "level on points: time"
        );

        let time = race_teams(&team_of, &scores, Ranking::Time, &[]);
        assert_eq!(time[0].time, Fixed::from_int(230));

        let level = [
            score(1, 4, 100),
            score(2, 3, 100),
            score(0, 2, 100),
            score(3, 1, 100),
        ];
        let before = [
            Team {
                number: 2,
                ..Team::default()
            },
            Team {
                number: 1,
                ..Team::default()
            },
        ];
        let teams = race_teams(&team_of, &level, Ranking::Points, &before);
        assert_eq!(teams[0].number, 2, "the order before");
    }

    const NAMES: [&str; 8] = ["Al", "Bo", "Cy", "Di", "Ed", "Fy", "Gu", "Hu"];

    fn numbers_of(words: &[&str]) -> Vec<u8> {
        numbers(words, &NAMES[..words.len()])
    }

    /// Four: the first pair alike is team 1, the other two team 2 whatever their words.
    #[test]
    fn four_need_one_pair() {
        assert_eq!(numbers_of(&["red", "red", "Cy", "Di"]), [1, 1, 2, 2]);
        assert_eq!(numbers_of(&["Al", "red", "x", "red"]), [2, 1, 2, 1]);
        assert_eq!(numbers_of(&["Al", "Bo", "Cy", "Di"]), [0, 0, 0, 0]);
    }

    /// Six: shared words by seat, then two or three untyped make the next team.
    #[test]
    fn six_may_leave_the_untyped_a_team() {
        let six = |words: [&str; 6]| numbers_of(&words);
        assert_eq!(
            six(["Al", "red", "Cy", "red", "Ed", "red"]),
            [2, 1, 2, 1, 2, 1]
        );
        assert_eq!(six(["a", "b", "c", "a", "b", "c"]), [1, 2, 3, 1, 2, 3]);
        assert_eq!(six(["a", "a", "Cy", "Di", "x", "y"]), [1, 1, 2, 2, 0, 0]);
        assert_eq!(six(["a", "a", "b", "b", "Ed", "y"]), [1, 1, 2, 2, 0, 0]);
    }

    /// Eight: the untyped never make a team; all must type.
    #[test]
    fn eight_must_all_type() {
        let eight = |words: [&str; 8]| numbers_of(&words);
        let words = ["r", "b", "r", "b", "r", "b", "r", "b"];
        assert_eq!(eight(words), [1, 2, 1, 2, 1, 2, 1, 2]);
        let words = ["r", "r", "r", "r", "Ed", "Fy", "Gu", "Hu"];
        assert_eq!(eight(words), [1, 1, 1, 1, 0, 0, 0, 0]);
        let words = ["r", "r", "r", "r", "Ed", "Fy", "x", "y"];
        assert_eq!(
            eight(words),
            [1, 1, 1, 1, 0, 0, 2, 2],
            "two untyped: the typed"
        );
    }

    /// Other counts: none.
    #[test]
    fn other_counts_make_no_teams() {
        assert_eq!(numbers_of(&["red", "red"]), [0, 0]);
        assert_eq!(numbers_of(&["r", "r", "b", "b", "x"]), [0; 5]);
    }
}
