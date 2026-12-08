// SPDX-License-Identifier: GPL-3.0-or-later
//! What a race starts from: its files loaded, the computer drivers chosen, the session with
//! every racer on its grid slot.

use anyhow::{Context, Result};
use open_pod_data::{DirSource, GameData, TrackDirection, TrackRef};
use open_pod_formats::car::CarSettings;
use open_pod_formats::sound::SoundBank;
use open_pod_formats::track::{Competitor, Track};
use open_pod_physics::{
    AiTrack, Car, CollisionWorld, DamageMode, Difficulty, Gearbox, Hull, Race, RunKind, Setup,
    SkidMarks, TyreSmoke, box_extents, wheel_half_widths,
};

use crate::audio::RaceAudio;
use crate::session::{Session, StartMode};
use crate::track_audio::TrackSounds;
use crate::{RaceSetup, ghosts, look, rivals};

/// A car set up for the race from its settings, with the boxes other cars hit and the race's
/// damage.
pub(crate) fn race_car(
    data: &open_pod_formats::car::Car,
    settings: &CarSettings,
    difficulty: Difficulty,
    damage: DamageMode,
) -> Car {
    let mut car = Car::new(&data.params, &data.motor_curve, box_extents(&data.models));
    car.apply_setup(&Setup::generate(&data.params, settings, difficulty));
    car.hull = Hull::of(&data.models);
    car.set_damage_mode(damage);
    car
}

/// A human player's car as chosen.
#[derive(Clone, Copy)]
pub(crate) struct Player<'a> {
    pub(crate) car: &'a open_pod_formats::car::Car,
    pub(crate) settings: &'a CarSettings,
    pub(crate) gearbox: Gearbox,
}

/// A human's car: as every race car, with the player's setup and gearbox, marks and smoke.
pub(crate) fn player_car(player: Player<'_>, difficulty: Difficulty, damage: DamageMode) -> Car {
    let data = player.car;
    let mut car = race_car(data, player.settings, difficulty, damage);
    car.set_gearbox(player.gearbox);
    car.skid_marks = Some(SkidMarks::new(wheel_half_widths(&data.models)));
    car.smoke = Some(TyreSmoke::new());
    car
}

/// The computer drivers, each with its car.
pub(crate) type Drivers<'t> = Vec<(&'t Competitor, open_pod_formats::car::Car)>;

/// The computer drivers of the race: the difficulty's competitors in file order, as many as asked
/// and as the grid has room for beside the humans, each with that car (`min(n, racers − humans)`);
/// and their car slots. `human_cars`: the humans' cars' stems.
pub(crate) fn load_rivals<'t>(
    data: &GameData<DirSource>,
    style: open_pod_menu::Style,
    track: &'t Track,
    difficulty: Difficulty,
    human_cars: &[&str],
    wanted: usize,
) -> Result<(Drivers<'t>, Vec<usize>)> {
    let has_lines = track
        .forward
        .difficulties
        .get(difficulty.track_level())
        .is_some_and(|level| level.driving_lines.is_some());
    let Some(competitors) = track.competitors.get(difficulty.track_level()) else {
        return Ok((Vec::new(), Vec::new()));
    };
    if !has_lines {
        return Ok((Vec::new(), Vec::new()));
    }
    let room = track.forward.grid.len().saturating_sub(human_cars.len());
    let competitors: Vec<&Competitor> = competitors.iter().take(wanted.min(room)).collect();
    let slots_list = data.race_cars(look::variant(style))?;
    let humans: Vec<usize> = human_cars
        .iter()
        .filter_map(|car| {
            slots_list
                .iter()
                .position(|c| c.id.eq_ignore_ascii_case(car))
        })
        .collect();
    let wanted_slots: Vec<Option<i32>> = competitors.iter().map(|c| c.car).collect();
    let slots = rivals::assign_cars(&humans, &wanted_slots, slots_list.len());
    let rivals = competitors
        .into_iter()
        .zip(&slots)
        .map(|(competitor, &slot)| {
            Ok((competitor, look::load_car(data, style, &slots_list[slot])?))
        })
        .collect::<Result<_>>()?;
    Ok((rivals, slots))
}

/// What is run: a race or a Time Attack run, and its laps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) kind: RunKind,
    pub(crate) laps: u8,
    pub(crate) play: Play,
}

/// Who the race is played with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Play {
    /// This machine's humans.
    Alone,
    /// A session's: the computer drivers race with the network's settings.
    Network,
}

#[cfg(test)]
impl Run {
    /// A race of these laps.
    pub(crate) fn race(laps: u8) -> Self {
        Self {
            kind: RunKind::Race,
            laps,
            play: Play::Alone,
        }
    }
}

/// The race on the usual grid: the computer drivers on the first slots, the humans behind
/// them; Time Attack, one human, on slot 7 (`grid::standard`). `humans` is not empty.
#[cfg(test)]
pub(crate) fn start_session(
    track: &Track,
    humans: &[Player<'_>],
    rivals: &[(&Competitor, open_pod_formats::car::Car)],
    difficulty: Difficulty,
    damage: DamageMode,
    run: Run,
) -> Result<Session> {
    let places = crate::grid::standard(run.kind, humans.len(), rivals.len());
    let field = Field {
        humans,
        rivals,
        places: &places,
    };
    start_session_on(track, field, difficulty, damage, run)
}

/// The racers and their grid slots: `places` by racer, the humans first.
#[derive(Clone, Copy)]
pub(crate) struct Field<'f> {
    pub(crate) humans: &'f [Player<'f>],
    pub(crate) rivals: &'f [(&'f Competitor, open_pod_formats::car::Car)],
    pub(crate) places: &'f [usize],
}

/// The race with each racer on its grid slot. `humans` is not empty.
pub(crate) fn start_session_on(
    track: &Track,
    field: Field<'_>,
    difficulty: Difficulty,
    damage: DamageMode,
    run: Run,
) -> Result<Session> {
    let Field {
        humans,
        rivals,
        places,
    } = field;
    let top_speed = difficulty.top_speed_for(run.kind);
    let mut session: Option<Session> = None;
    for (i, &player) in humans.iter().enumerate() {
        let car = player_car(player, top_speed, damage);
        let grid = track
            .forward
            .grid
            .get(places[i])
            .context("track has no grid slot for a player")?;
        match &mut session {
            None => {
                session = Some(Session::new(
                    car,
                    CollisionWorld::from_track(track, difficulty),
                    grid.position,
                    grid.forward,
                    StartMode::Countdown,
                ));
            }
            Some(session) => session.add_human(car, grid.position, grid.forward),
        }
    }
    let mut session = session.context("no player")?;
    for human in &mut session.humans {
        human.race = Race::new(track, run.laps, run.kind);
    }
    // Time Attack has no countdown.
    if run.kind != RunKind::Race {
        session.start_at_once();
    }
    session.set_script(track);
    if let Some(environment) = &track.environment {
        session.add_objects(environment);
    }
    if let Some(lines) = track.forward.difficulties[difficulty.track_level()]
        .driving_lines
        .as_ref()
        .filter(|_| !rivals.is_empty())
    {
        let entries = rivals
            .iter()
            .map(|(competitor, car)| {
                let settings = match run.play {
                    Play::Alone => difficulty.computer_settings(),
                    Play::Network => open_pod_physics::NETWORK_COMPUTER_SETTINGS,
                };
                (race_car(car, &settings, difficulty, damage), *competitor)
            })
            .collect();
        let slots = places[humans.len()..]
            .iter()
            .map(|&k| &track.forward.grid[k]);
        session.add_rivals(
            AiTrack::new(session.script(), lines),
            difficulty,
            entries,
            slots,
        );
    }
    // The start ranks are the slots; Time Attack's one racer has rank 1.
    if run.kind == RunKind::Race {
        session.ranking = open_pod_physics::Ranking::on_grid(places);
    }
    Ok(session)
}

/// The sound banks with the humans' cars (`sounds`, by human) and the rivals', and the track's
/// sound places (`places`); `None` if they cannot be read: the game then runs silent.
pub(crate) fn load_audio(
    data: &GameData<DirSource>,
    places: TrackSounds,
    track_id: &str,
    sounds: &[open_pod_formats::car::CarSounds],
    rivals: &[(&Competitor, open_pod_formats::car::Car)],
) -> Option<RaceAudio> {
    let fixed = match data.load_sound_bank(open_pod_data::FIXED_SOUNDS) {
        Ok(bank) => bank,
        Err(error) => {
            log::warn!("no sounds: {error}");
            return None;
        }
    };
    let track_bank: Option<SoundBank> = data.load_sound_bank(track_id).ok();
    let (&first, others) = sounds.split_first()?;
    let mut audio = RaceAudio::new(&fixed, track_bank.as_ref(), first, places);
    for &sounds in others {
        audio.add_human(sounds);
    }
    for (_, car) in rivals {
        audio.add_rival(car.sounds);
    }
    Some(audio)
}

/// The style a race simulates when it is not its look's: a session's race runs on the 3dfx
/// files whatever this machine's look, the same on every machine, as the network digest
/// checked (`GameData::network_digest`).
pub(crate) fn simulation_style(setup: &RaceSetup) -> Option<open_pod_menu::Style> {
    let voodoo = open_pod_menu::Style::Voodoo;
    (setup.network.is_some() && setup.style != voodoo).then_some(voodoo)
}

/// What a race loads: the track, the humans' cars, the ghosts'.
pub(crate) struct RaceAssets {
    pub(crate) track_entry: open_pod_data::TrackEntry,
    /// The direction raced: mirrored only if the track has a reverse block.
    pub(crate) direction: TrackDirection,
    pub(crate) track: Track,
    /// The humans' cars, by racer.
    pub(crate) human_data: Vec<open_pod_formats::car::Car>,
    pub(crate) ghost_runs: Vec<(
        open_pod_formats::sequence::Sequence,
        open_pod_formats::car::Car,
    )>,
}

impl RaceAssets {
    /// The race's files in `style`: the look's, or the simulation's in a session.
    pub(crate) fn load(
        data: &GameData<DirSource>,
        setup: &RaceSetup,
        style: open_pod_menu::Style,
    ) -> Result<Self> {
        let variant = look::variant(style);
        let track_entry = data
            .tracks(variant)?
            .into_iter()
            .find(|t| t.id.eq_ignore_ascii_case(&setup.track))
            .with_context(|| format!("track {} not found", setup.track))?;
        let mut track = look::load_track(data, style, &track_entry)?;
        // A mirrored track races its reverse block; one without races as built.
        let direction = match (setup.direction, track.reverse.take()) {
            (TrackDirection::Mirrored, Some(reverse)) => {
                track.forward = reverse;
                TrackDirection::Mirrored
            }
            _ => TrackDirection::Forward,
        };
        let cars = data.cars(variant)?;
        let load_car = |id: &str| {
            let entry = cars
                .iter()
                .find(|c| c.id.eq_ignore_ascii_case(id))
                .with_context(|| format!("car {id} not found"))?;
            look::load_car(data, style, entry)
        };
        let human_data = (setup.racers().iter())
            .map(|racer| load_car(racer.car))
            .collect::<Result<Vec<_>>>()?;
        let ghost_runs = ghosts::load(
            data,
            style,
            TrackRef::new(&track_entry.id, direction),
            &setup.ghosts,
        )?;
        Ok(Self {
            track_entry,
            direction,
            track,
            human_data,
            ghost_runs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RaceMode;
    use crate::session::PLAYER;
    use crate::tests::setup;
    use crate::{net_race, net_start};
    use open_pod_formats::AssetVariant;

    /// A mirrored race is the reverse block: its grid, beacons and driving lines. The autopilot
    /// drives a lap of it, the sectors counted the other way.
    #[test]
    fn a_mirrored_track_is_raced_the_other_way() {
        /// A 60 Hz frame.
        const FRAME: u64 = 16_667;
        const MOST_FRAMES: usize = 150 * 60;
        let Some(data) = crate::fixtures::game_data() else {
            return;
        };
        let mut setup = setup(RaceMode::Race, RunKind::TimeAttack);
        setup.track = "BELTANE".into();
        setup.car = "AV1".into();
        setup.direction = TrackDirection::Mirrored;
        let assets = RaceAssets::load(&data, &setup, setup.style).unwrap();
        assert_eq!(assets.direction, TrackDirection::Mirrored);
        let tracks = data.tracks(AssetVariant::Voodoo).unwrap();
        let entry = tracks.iter().find(|t| t.id == "BELTANE").unwrap();
        let reverse = data.load_track(entry).unwrap().reverse.unwrap();
        assert_eq!(assets.track.forward.grid, reverse.grid);

        let player = Player {
            car: &assets.human_data[PLAYER],
            settings: &assets.human_data[PLAYER].settings,
            gearbox: open_pod_physics::Gearbox::Automatic,
        };
        let run = Run {
            kind: RunKind::TimeAttack,
            laps: 3,
            play: Play::Alone,
        };
        let mut session = start_session(
            &assets.track,
            &[player],
            &[],
            Difficulty::Normal,
            DamageMode::Off,
            run,
        )
        .unwrap();
        assert!(session.engage_autopilot(&assets.track, Difficulty::Normal));
        let lapped = |s: &Session| s.race().is_some_and(|r| !r.progress.lap_times.is_empty());
        for _ in 0..MOST_FRAMES {
            if lapped(&session) {
                break;
            }
            session.frame(&[], FRAME);
        }
        assert!(lapped(&session), "no lap of the mirrored track");
    }

    /// A session's race simulates the 3dfx files whatever the look; a race alone its look's.
    #[test]
    fn a_session_simulates_the_3dfx_files() {
        use open_pod_menu::Style;
        let seats = || net_start::NetSeats {
            racers: Vec::new(),
            slots: Vec::new(),
            mine: vec![0],
            route: net_race::Route::Host {
                drivers: vec![None],
            },
            pacers: 1,
        };
        for (style, network, simulated) in [
            (Style::Software, true, Some(Style::Voodoo)),
            (Style::Optimized, true, Some(Style::Voodoo)),
            (Style::Voodoo, true, None),
            (Style::Software, false, None),
            (Style::Optimized, false, None),
        ] {
            let mut setup = setup(RaceMode::Race, RunKind::Race);
            setup.style = style;
            setup.network = network.then(seats);
            assert_eq!(simulation_style(&setup), simulated, "{style:?}");
        }
    }
}
