// SPDX-License-Identifier: GPL-3.0-or-later
//! A race without a window: the cars, their drivers and what the views show. One tick:
//!
//! ```text
//! start ─▶ drive cars ─▶ collide ─▶ race ─▶ cameras ─▶ poses
//! (countdown) (humans, drivers) (+ decorations) (laps, ranks) (views)
//! ```
//!
//! The struct is one rollback unit ([`Snapshot`]); its parts live in the submodules.

use glam::{Mat4, Vec3};
mod decorations;
mod drivers;
mod hud_view;
mod race;
mod start;
mod views;

use open_pod_formats::track::{Environment, Track};
use open_pod_hud::GapRequests;
use open_pod_math::{Fixed, FixedVec3};
use open_pod_mesh::{CarPose, ShadowPose, WheelPose};
use open_pod_physics::{
    Action, AiShared, CHASSIS, Camera, Car, CollisionWorld, Collisions, FollowedTrails, FrameClock,
    GraphPosition, RaceMessage, Racer, RacerKind, Ranking, START_PHASE, Script, ScriptState,
    Scripting, TICK_DT, TrackObjects, TrackSound, WHEELS, collide_all,
};

use crate::audio::RaceAudio;
use crate::bench::{self, Section};
use crate::correction::Correction;
use crate::countdown::Beat;
use crate::ghosts::Ghosts;
use crate::human::{Driving, Human};
use crate::rivals::{AiState, Rival};
use crate::rumble::RaceRumble;
use crate::viewer::Viewer;
use decorations::Decorations;
use drivers::Drivers;
use open_pod_formats::records::Records;
use start::Start;

/// Player 1: the first human, the first racer and car. Ghosts and the autopilot are theirs.
pub(crate) const PLAYER: usize = 0;
/// What the race start simulates of the camera before showing it: 2 s in steps of 3 ticks.
pub(crate) const SETTLE_STEPS: u32 = 40;
pub(crate) const SETTLE_DT: Fixed = Fixed::from_raw(TICK_DT.raw() * 3);

/// What a network race tells the views, beside the race messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// These humans left, together: one machine's (`PQUIT1`, `PQUIT2`).
    Left(Vec<String>),
    /// A human of another machine finished, at this rank (`PRANKED`).
    Arrived { name: String, rank: u8 },
}

/// How the race ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Each human's 3 s after their finish; over when all are.
    #[default]
    Alone,
    /// 60 s after the first human's finish, for everyone: the seconds left.
    Network(Option<Fixed>),
}

/// A tick run for the first time, or resimulated after a rollback (`net_race.rs`): then silent, and
/// what it tells is dropped, as its first run told it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TickRun {
    First,
    Resimulated,
}

/// A car's place on the track graph as the rank update last saw it, and where it was checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GraphSeen {
    place: GraphPosition,
    checked_at: FixedVec3,
}

/// The race as of a tick, for a rollback to restore. The rest of the session stays: the race's
/// for good (track, world, scripts, AI lines) or the display's (sound, ghosts, frame clock, and
/// what the views have still to take).
#[derive(Clone)]
pub(crate) struct Snapshot {
    cars: Vec<Car>,
    humans: Vec<Human>,
    viewers: Vec<Viewer>,
    retired: Vec<usize>,
    ending: Ending,
    rivals: Vec<Rival>,
    ai: Option<AiShared>,
    ranking: Ranking,
    graph_places: Vec<Option<GraphSeen>>,
    decorations: Decorations,
    ticks: u32,
    start: Start,
    race_time: Fixed,
    records: Records,
    ceilings: Vec<Option<Fixed>>,
    script_state: ScriptState,
}

impl Snapshot {
    /// As [`Session::checksum`].
    pub(crate) fn checksum(&self) -> u64 {
        digest(
            &self.cars,
            &self.decorations.objects,
            &self.ranking,
            &self.script_state,
            self.race_time,
            self.ticks,
        )
    }
}

/// What the views have still to take: a rollback keeps it.
struct Outbox {
    notices: Vec<Notice>,
    new_bests: Vec<NewBest>,
    /// By human: the announcements and gap requests.
    humans: Vec<(Vec<RaceMessage>, GapRequests)>,
}

/// The simulation's digest: the cars, the moving objects, the order, the chains' state and the
/// clock. Their `Hash` is derived, so it takes every field: nothing is left out by mistake.
fn digest(
    cars: &[Car],
    objects: &TrackObjects,
    ranking: &Ranking,
    script_state: &ScriptState,
    race_time: Fixed,
    ticks: u32,
) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (cars, objects, ranking, script_state, race_time, ticks).hash(&mut hasher);
    hasher.finish()
}

/// Who sits in a racer's car. Racers are numbered humans first: with 2 humans, racer 3 is
/// `Rival(1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seat {
    Human(usize),
    Rival(usize),
}

impl Seat {
    fn of(racer: usize, humans: usize) -> Self {
        racer
            .checked_sub(humans)
            .map_or(Self::Human(racer), Self::Rival)
    }

    fn is_human(self) -> bool {
        matches!(self, Self::Human(_))
    }
}

/// Whether a race's times are saved to the records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordsLock {
    Open,
    /// The `RACE` cheat's: nothing is saved.
    Locked,
}

/// A record or best that fell, and whose name blinks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NewBest {
    Sector(String),
    Lap(String),
    /// The player's best lap of the session.
    Session(String),
    Total(String),
}

/// Whether one of `viewers` is `racer`'s own.
fn owns_view(viewers: &[Viewer], racer: usize) -> bool {
    viewers.iter().any(|v| v.owner == Some(racer))
}

/// Where a camera is, as floats in POD axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) pos: Vec3,
    pub(crate) right: Vec3,
    pub(crate) forward: Vec3,
    pub(crate) up: Vec3,
}

impl View {
    fn lerp(&self, next: &Self, blend: f32) -> Self {
        Self {
            pos: self.pos.lerp(next.pos, blend),
            right: self.right.lerp(next.right, blend).normalize_or_zero(),
            forward: self.forward.lerp(next.forward, blend).normalize_or_zero(),
            up: self.up.lerp(next.up, blend).normalize_or_zero(),
        }
    }
}

/// Cars driving on a track. Time comes in as frame durations, so everything here runs
/// without a window.
///
/// ```text
///  racer  0 … humans−1        humans … cars−1
///  cars   humans' cars         computer drivers' cars
///         humans[racer]        rivals[racer − humans]
/// ```
pub(crate) struct Session {
    /// Every car of the race: the humans' first, then the computer drivers' in racer order.
    pub(crate) cars: Vec<Car>,
    /// The human players, by car from the first.
    pub(crate) humans: Vec<Human>,
    /// What this machine shows, by view: every human's, but in a network race its own.
    pub(crate) viewers: Vec<Viewer>,
    /// The humans the computer drivers pace on, the first: in a network race the host's;
    /// else every one.
    pacers: Option<usize>,
    /// The humans who left a network race: shown as `-------`.
    pub(crate) retired: Vec<usize>,
    /// What the views have still to tell.
    notices: Vec<Notice>,
    ending: Ending,
    /// The computer drivers, by car after the humans'.
    pub(crate) rivals: Vec<Rival>,
    ai: Option<AiState>,
    /// The race order.
    pub(crate) ranking: Ranking,
    /// Each car's place on the track graph at the last rank update.
    graph_places: Vec<Option<GraphSeen>>,
    /// The decorations that move when hit.
    decorations: Decorations,
    /// The track's event chains, the simulated track's.
    script: Script,
    /// What running them changed.
    script_state: ScriptState,
    /// The sounds of the race's start phase, for the audio to play with the first tick.
    start_sounds: Vec<TrackSound>,
    world: CollisionWorld,
    clock: FrameClock,
    pub(crate) ticks: u32,
    start: Start,
    /// The car's sounds, if there are any to play.
    pub(crate) audio: Option<RaceAudio>,
    /// The views' players' rumble.
    pub(crate) rumble: RaceRumble,
    /// The race clock since the start: the HUD's without beacons.
    race_time: Fixed,
    /// The track's records for the race's difficulty, every racer's laps entered as they are run.
    pub(crate) records: Records,
    /// Whether the race's times are saved to the records: the `RACE` cheat locks them.
    pub(crate) records_lock: RecordsLock,
    /// The `CRASH` code's: off, no collisions and no damage, for this race.
    collisions: Collisions,
    /// The records and bests that fell since the HUD last took them.
    new_bests: Vec<NewBest>,
    /// A ghost run's ghosts and recording.
    pub(crate) ghosts: Ghosts,
    /// One player, or two taking turns: the HUD lowers its lap list.
    pub(crate) players: open_pod_hud::Players,
    /// Each car's camera ceiling from the track's events.
    ceilings: Vec<Option<Fixed>>,
    /// The lone view's camera moved per tick by its keys, distance and height (Ctrl+F / V,
    /// Ctrl+G / B).
    nudge: (Fixed, Fixed),
    /// By racer, the steps a rollback moved the cars by, fading as they are drawn
    /// (`correction.rs`): the display's, kept over a restore.
    corrections: Vec<Option<Correction>>,
    /// By rival, its skid marks and smoke: the display's, neither saved nor resimulated.
    rival_trails: Vec<FollowedTrails>,
}

/// How a view takes another racer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewSwitch {
    /// Ctrl+E: the camera takes the new car's ceiling.
    ByCar,
    /// Ctrl+R: the racer written straight, the camera left as it is.
    Direct,
}

/// How a session begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StartMode {
    /// With the start countdown, the car held until "GO!".
    Countdown,
    /// Racing at once.
    Racing,
}

impl Session {
    /// Player 1's car on its grid place: the session's first.
    #[cfg(test)]
    pub(crate) fn new(
        car: Car,
        world: CollisionWorld,
        grid: FixedVec3,
        forward: FixedVec3,
        start: StartMode,
    ) -> Self {
        let mut session = Self::without_humans(world, start);
        session.add_human(car, grid, forward);
        session
    }

    /// No car yet: the humans' and the computer drivers' come next. The demo's race has none of
    /// the humans'.
    pub(crate) fn without_humans(world: CollisionWorld, start: StartMode) -> Self {
        Self {
            cars: Vec::new(),
            humans: Vec::new(),
            viewers: Vec::new(),
            pacers: None,
            retired: Vec::new(),
            notices: Vec::new(),
            ending: Ending::Alone,
            rivals: Vec::new(),
            ai: None,
            ranking: Ranking::new(1),
            graph_places: Vec::new(),
            decorations: Decorations::default(),
            script: Script::default(),
            script_state: ScriptState::default(),
            start_sounds: Vec::new(),
            world,
            clock: FrameClock::default(),
            ticks: 0,
            start: Start::new(start),
            audio: None,
            rumble: RaceRumble::default(),
            race_time: Fixed::ZERO,
            records: Records::default(),
            records_lock: RecordsLock::Open,
            collisions: Collisions::On,
            new_bests: Vec::new(),
            ghosts: Ghosts::default(),
            players: open_pod_hud::Players::One,
            ceilings: Vec::new(),
            nudge: (Fixed::ZERO, Fixed::ZERO),
            corrections: Vec::new(),
            rival_trails: Vec::new(),
        }
    }

    /// Another human's car on its grid place, before the computer drivers are added.
    pub(crate) fn add_human(&mut self, mut car: Car, grid: FixedVec3, forward: FixedVec3) {
        debug_assert!(self.rivals.is_empty(), "humans come first");
        car.place(grid, forward, &self.world);
        if self.start.counting_down() {
            car.hold_for_countdown();
        }
        let human = self.humans.len();
        (self.viewers).push(Viewer::new(Some(human), human, &car, &self.world));
        self.humans.push(Human::new(&car, &self.world));
        self.cars.push(car);
    }

    /// The first computer driver's racer.
    fn first_rival(&self) -> usize {
        self.humans.len()
    }

    fn seat(&self, racer: usize) -> Seat {
        Seat::of(racer, self.humans.len())
    }

    /// The humans this machine drives, by view.
    pub(crate) fn locals(&self) -> Vec<usize> {
        self.viewers.iter().filter_map(|v| v.owner).collect()
    }

    /// Whether this machine drives `racer`.
    fn is_local(&self, racer: usize) -> bool {
        owns_view(&self.viewers, racer)
    }

    /// Takes this frame's controls, by view, and duration, and runs the ticks that are due.
    pub(crate) fn frame(&mut self, driving: &[Driving], frame_micros: u64) {
        for (human, &driving) in self.locals().into_iter().zip(driving) {
            self.humans[human].drive(driving);
        }
        for _ in 0..self.clock.advance(frame_micros) {
            self.tick(TickRun::First);
        }
    }

    /// A network race's frame: how many ticks its duration makes due. The lockstep runs them
    /// with [`Self::step_tick`] once every human's controls are in.
    pub(crate) fn due_ticks(&mut self, frame_micros: u64) -> u32 {
        self.clock.advance(frame_micros)
    }

    /// One tick from every human's controls, by racer, after `leaving` retire.
    pub(crate) fn step_tick(&mut self, driving: &[Driving], leaving: &[usize], run: TickRun) {
        let told = (run == TickRun::Resimulated).then(|| self.take_outbox());
        self.retire(leaving);
        for (human, &driving) in self.humans.iter_mut().zip(driving) {
            human.drive(driving);
        }
        self.tick(run);
        if let Some(told) = told {
            self.put_outbox(told);
        }
    }

    /// The race as of now.
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            cars: self.cars.clone(),
            humans: self.humans.clone(),
            viewers: self.viewers.clone(),
            retired: self.retired.clone(),
            ending: self.ending,
            rivals: self.rivals.clone(),
            ai: self.ai.as_ref().map(|ai| ai.shared),
            ranking: self.ranking.clone(),
            graph_places: self.graph_places.clone(),
            decorations: self.decorations.clone(),
            ticks: self.ticks,
            start: self.start,
            race_time: self.race_time,
            records: self.records.clone(),
            ceilings: self.ceilings.clone(),
            script_state: self.script_state.clone(),
        }
    }

    /// The race back as of `snapshot`; what the views have still to take is kept.
    pub(crate) fn restore(&mut self, snapshot: &Snapshot) {
        let told = self.take_outbox();
        let snapshot = snapshot.clone();
        self.cars = snapshot.cars;
        self.humans = snapshot.humans;
        self.viewers = snapshot.viewers;
        self.retired = snapshot.retired;
        self.ending = snapshot.ending;
        self.rivals = snapshot.rivals;
        if let (Some(ai), Some(shared)) = (&mut self.ai, snapshot.ai) {
            ai.shared = shared;
        }
        self.ranking = snapshot.ranking;
        self.graph_places = snapshot.graph_places;
        self.decorations = snapshot.decorations;
        self.ticks = snapshot.ticks;
        self.start = snapshot.start;
        self.race_time = snapshot.race_time;
        self.records = snapshot.records;
        self.ceilings = snapshot.ceilings;
        self.script_state = snapshot.script_state;
        self.put_outbox(told);
    }

    fn take_outbox(&mut self) -> Outbox {
        Outbox {
            notices: std::mem::take(&mut self.notices),
            new_bests: std::mem::take(&mut self.new_bests),
            humans: (self.humans.iter_mut())
                .map(|h| {
                    let told = std::mem::take(&mut h.announcements);
                    (told, std::mem::take(&mut h.gap_requests))
                })
                .collect(),
        }
    }

    fn put_outbox(&mut self, told: Outbox) {
        self.notices = told.notices;
        self.new_bests = told.new_bests;
        for (human, (announcements, gaps)) in self.humans.iter_mut().zip(told.humans) {
            human.announcements = announcements;
            human.gap_requests = gaps;
        }
    }

    /// A digest of the simulation ([`digest`]): two machines in lockstep agree on it, tick for
    /// tick.
    #[cfg(test)]
    pub(crate) fn checksum(&self) -> u64 {
        digest(
            &self.cars,
            &self.decorations.objects,
            &self.ranking,
            &self.script_state,
            self.race_time,
            self.ticks,
        )
    }

    /// One tick of the race, in the game's order: the countdown, the cars, the camera
    /// events, the cameras, the sounds, the poses drawn.
    fn tick(&mut self, run: TickRun) {
        // The countdown runs on ticks, not on the PC's clock as the game's: the same start
        // everywhere.
        self.tick_countdown();
        for (human, car) in self.humans.iter_mut().zip(&self.cars) {
            human.trails.update_from_car(car);
        }
        // A resimulated tick's are laid already.
        if run == TickRun::First {
            self.follow_rivals();
        }

        self.drive_cars();
        self.camera_events();
        self.update_cameras();
        if run == TickRun::First {
            self.update_audio();
            self.update_rumble();
        }
        self.advance_poses(run);
        self.decorations.place();
        self.ticks += 1;
    }

    /// The race frame's order: every racer's tick, the repairs, the collisions, the humans'
    /// wrong-way checks; then the race's state.
    fn drive_cars(&mut self) {
        let humans = self.humans.len();
        let before: Vec<FixedVec3> = (self.cars[..humans].iter())
            .map(|car| car.parts[CHASSIS].pos)
            .collect();
        let steered = self.pilot_controls();
        bench::time(Section::Humans, || {
            for (racer, steered) in steered.into_iter().enumerate() {
                let human = &mut self.humans[racer];
                let (input, analog) = (human.latch.take(), human.latch.analog());
                match steered {
                    Some(controls) => {
                        self.cars[racer].tick_steered(controls, &self.world, TICK_DT);
                    }
                    None => self.cars[racer].tick_with(input, analog, &self.world, TICK_DT),
                }
                self.run_crossings(racer);
            }
            self.pilots_follow(&before);
        });
        bench::time(Section::Rivals, || self.drive_rivals(Drivers::All));
        for car in &mut self.cars {
            let _ = car.repair(&self.world, TICK_DT);
        }
        // `CRASH` leaves out the cars' and the objects' collisions.
        if self.collisions == Collisions::On {
            collide_all(&mut self.cars, &self.world, TICK_DT);
            self.decorations.update(&mut self.cars, &self.world);
        }
        // The beacons the collisions pushed cars over: their chains run too.
        for racer in 0..self.cars.len() {
            self.run_crossings(racer);
        }
        self.answer_pushes();
        // After the whole step, for the humans only, a pilot's too, as the game's.
        for car in &mut self.cars[..humans] {
            car.check_wrong_way(&self.world);
        }
        self.hand_overs();
        self.update_race();
    }

    /// The track's event chains, and the start phase's (`Depart`) run for the first racer: its
    /// sounds play with the first tick. The game runs it right after the start sound.
    pub(crate) fn set_script(&mut self, track: &Track) {
        self.script = Script::new(track);
        self.script_state = ScriptState::new(&self.script);
        let racer = Racer {
            kind: RacerKind::Human,
            lap: 0,
        };
        let start = (self.script).phase(START_PHASE, racer, &mut self.script_state);
        self.start_sounds = (start.into_iter())
            .filter_map(|action| match action {
                Action::Sound(sound) => Some(sound),
                _ => None,
            })
            .collect();
    }

    /// The sounds of the race's start phase.
    pub(crate) fn start_sounds(&self) -> &[TrackSound] {
        &self.start_sounds
    }

    /// The track's event chains: what the computer drivers' lines are wired to.
    pub(crate) fn script(&self) -> &Script {
        &self.script
    }

    /// The chains of a racer's crossings not run yet, as that racer.
    fn run_crossings(&mut self, racer: usize) {
        let as_racer = self.racer(racer);
        let mut scripting = Scripting {
            script: &self.script,
            state: &mut self.script_state,
        };
        let graph = self.world.graph.as_ref();
        scripting.run_crossings(&mut self.cars[racer], as_racer, graph);
    }

    /// A racer as the chains' conditions read it: human or not, and its lap.
    fn racer(&self, racer: usize) -> Racer {
        let kind = if self.seat(racer).is_human() {
            RacerKind::Human
        } else {
            RacerKind::Computer
        };
        let lap = self.race_of(racer).map_or(0, |race| race.progress.lap);
        Racer { kind, lap }
    }

    /// The sounds, heard from the views' cameras: on a tick's first run only.
    fn update_audio(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            let (humans, rivals) = self.cars.split_at(self.humans.len());
            let listeners: Vec<(&Car, &Camera)> = (self.viewers.iter())
                .map(|viewer| (&self.cars[viewer.watched], &viewer.camera))
                .collect();
            audio.update(humans, &listeners, rivals);
        }
    }

    /// The rumble of the views' players, unless a computer drives: on a tick's first run only.
    fn update_rumble(&mut self) {
        let cars = (self.viewers.iter()).map(|viewer| {
            let human = viewer.owner?;
            let driven = self.humans[human].pilot.is_none();
            driven.then(|| &self.cars[human])
        });
        self.rumble.update(self.ticks, cars);
    }

    /// The track's decorations that move when hit, at rest where they stand.
    pub(crate) fn add_objects(&mut self, environment: &Environment) {
        self.decorations = Decorations::new(environment, &self.world);
    }

    /// Where the picture lies between the last two ticks, 0 to 1.
    pub(crate) fn interpolation_alpha(&self) -> f32 {
        self.clock.interpolation_alpha()
    }

    /// The moving decorations to draw now, by placement: between the last two ticks, or
    /// `None` once off the track.
    pub(crate) fn object_transforms(&self) -> impl Iterator<Item = Option<Mat4>> + '_ {
        self.decorations
            .transforms(self.clock.interpolation_alpha())
    }

    /// The sector each moving decoration is drawn with, by placement; `None` once gone.
    pub(crate) fn object_sectors(&self) -> &[Option<usize>] {
        self.decorations.sectors()
    }

    /// The world, for tests that need its beacons.
    #[cfg(test)]
    pub(crate) fn world_for_tests(&self) -> CollisionWorld {
        self.world.clone()
    }

    fn tick_countdown(&mut self) {
        if !self.start.counting_down() {
            return;
        }
        self.clear_stuck_timers();

        let Some(beat) = self.start.tick() else {
            return;
        };
        if let Some(audio) = &mut self.audio {
            audio.countdown(beat);
        }
        if beat == Beat::Go {
            self.go();
        }
    }

    /// "GO!": the cars are free, their stuck timers and the drivers' cleared, and the race clock
    /// starts.
    fn go(&mut self) {
        self.start.go();
        for car in &mut self.cars {
            car.go();
        }
        self.clear_stuck_timers();
    }

    /// The test drive's start: racing at once, without countdown and "GO!".
    pub(crate) fn start_at_once(&mut self) {
        self.go();
        self.start.at_once();
    }

    /// A human's car back on the track. The display does not blend across the jump.
    pub(crate) fn respawn(&mut self, human: usize) {
        self.cars[human].respawn(&self.world);
        let player = &mut self.humans[human];
        let pose = car_pose(&self.cars[human], &self.world, &player.roll);
        player.pose = (pose, pose);
    }
}

impl Session {
    /// A network race: the racers this machine drives, by view, the host's `pacers` humans
    /// first; it ends as the network says.
    pub(crate) fn join_network(&mut self, mine: &[usize], pacers: usize) {
        self.show(mine);
        self.pacers = Some(pacers);
        self.ending = Ending::Network(None);
    }

    /// The `CRASH` code: collisions and damage off, or on again.
    pub(crate) fn toggle_collisions(&mut self) {
        self.collisions = match self.collisions {
            Collisions::On => Collisions::Off,
            Collisions::Off => Collisions::On,
        };
        for car in &mut self.cars {
            car.damage.collisions = self.collisions;
        }
    }

    /// The `HOLIGAN` code: every racer's car wrecked.
    pub(crate) fn wreck_all(&mut self) {
        self.cars.iter_mut().for_each(Car::wreck);
    }

    /// The `GARAG` code: every racer's car as new.
    pub(crate) fn mend_all(&mut self) {
        self.cars.iter_mut().for_each(Car::mend);
    }
}

pub(crate) fn car_pose(car: &Car, world: &CollisionWorld, roll: &[f32; WHEELS]) -> CarPose {
    CarPose {
        shadow: car.shadow(world).map(|shadow| ShadowPose {
            position: shadow.position.to_f32_array(),
            rows: [shadow.forward, shadow.left, shadow.up].map(FixedVec3::to_f32_array),
        }),
        ..shadowless_pose(car, roll)
    }
}

/// A car's pose without its shadow.
pub(crate) fn shadowless_pose(car: &Car, roll: &[f32; WHEELS]) -> CarPose {
    CarPose {
        shadow: None,
        chassis: car.parts[CHASSIS].pos.to_f32_array(),
        rows: car.rot.map(FixedVec3::to_f32_array),
        wheels: std::array::from_fn(|i| WheelPose {
            travel: car.parts[i].offset.z.to_f32(),
            steer: car.parts[i].steer.to_f32(),
            roll: roll[i],
        }),
    }
}

pub(crate) fn camera_view(camera: &Camera) -> View {
    pose_view(&camera.pose)
}

/// A camera's place and axes as the display takes them.
pub(crate) fn pose_view(pose: &open_pod_physics::CameraPose) -> View {
    View {
        pos: Vec3::from(pose.pos.to_f32_array()),
        right: Vec3::from(pose.right.to_f32_array()),
        forward: Vec3::from(pose.forward.to_f32_array()),
        up: Vec3::from(pose.up.to_f32_array()),
    }
}

#[cfg(test)]
pub(crate) mod tests;
