// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_audio::{Command, Director, Listener, Music, Source, SourceId};
use open_pod_formats::car::{CarSound, CarSounds};
use open_pod_formats::sound::SoundBank;
use open_pod_physics::{Action, Camera, CameraMode, Car, CarSoundEvent, TrackSound};

use crate::countdown::{self, Beat};
use crate::track_audio::TrackSounds;

/// The sounds of a race: the cars, and what the track's scripts play.
pub(crate) struct RaceAudio {
    director: Director,
    /// The humans' cars' sounds, by human.
    humans: Vec<CarSounds>,
    /// The computer drivers' cars' sounds, by rival.
    rivals: Vec<CarSounds>,
    track: TrackSounds,
    /// Where the beacons' sounds play: the last `Son Source`'s beacon.
    beacon: [f32; 3],
    started: bool,
}

/// The repair sound: `FIX.MEG` event 25 "Réparation voiture".
const REPAIR_SOUND: u16 = 25;

impl RaceAudio {
    /// Reads the fixed bank, which holds all sounds of all cars, and the track's.
    pub(crate) fn new(
        fixed: &SoundBank,
        track_bank: Option<&SoundBank>,
        track: TrackSounds,
    ) -> Self {
        Self {
            director: Director::new(fixed, track_bank),
            humans: Vec::new(),
            rivals: Vec::new(),
            track,
            beacon: [0.0; 3],
            started: false,
        }
    }

    /// The next human's car.
    pub(crate) fn add_human(&mut self, sounds: CarSounds) {
        let from = SourceId::Car(self.humans.len());
        self.director
            .set_engine(from, sounds.get(CarSound::Engine).0);
        self.humans.push(sounds);
    }

    /// A computer driver's car: its engine runs like the player's.
    pub(crate) fn add_rival(&mut self, sounds: CarSounds) {
        let from = SourceId::Rival(self.rivals.len());
        self.director
            .set_engine(from, sounds.get(CarSound::Engine).0);
        self.rivals.push(sounds);
    }

    /// A tick's sounds of the humans' cars and the rivals', each heard from the nearest view's
    /// camera (`views`: its car and camera). The engines and the sounds of the race's start phase
    /// start up with the first tick.
    pub(crate) fn update(&mut self, humans: &[Car], views: &[(&Car, &Camera)], rivals: &[Car]) {
        let listeners: Vec<Listener> = (views.iter())
            .map(|&(car, camera)| listener(car, camera))
            .collect();
        let listeners = &listeners[..];
        let humans = &humans[..humans.len().min(self.humans.len())];
        let rivals = &rivals[..rivals.len().min(self.rivals.len())];
        // The screen's sounds play from player 1's car, the demo's from the first driver's.
        let Some(first) = humans.first().or(rivals.first()) else {
            return;
        };

        if !self.started {
            self.started = true;
            for (from, car) in Self::cars(humans, rivals) {
                self.director.start_engine(from, source(car), listeners);
            }
            for sound in self.track.start.clone() {
                self.script(sound, None, humans, listeners);
            }
        }
        for (from, car) in Self::cars(humans, rivals) {
            self.car_events(from, car, listeners);
        }
        for (human, car) in humans.iter().enumerate() {
            let from = SourceId::Car(human);
            // Each top of the repair pulse, once a second.
            if car.damage.pulse.topped {
                self.director
                    .play(REPAIR_SOUND, from, source(car), listeners);
            }
            for effect in &car.effects {
                if let Action::Sound(sound) = effect.action {
                    let origin = Origin {
                        human,
                        beacon: effect.crossing.beacon,
                    };
                    self.script(sound, Some(origin), humans, listeners);
                }
            }
        }
        for (from, car) in Self::cars(humans, rivals) {
            self.director.update_engine(from, source(car), listeners);
        }

        let (track, beacon) = (&self.track, self.beacon);
        self.director.update_sounds(
            |from| match from {
                SourceId::Car(k) => humans.get(k).map_or_else(Source::default, source),
                SourceId::Rival(k) => rivals.get(k).map_or_else(Source::default, source),
                SourceId::Screen => source(first),
                SourceId::Speaker(index) => speaker_source(track, index),
                SourceId::Beacon => Source {
                    position: beacon,
                    ..Source::default()
                },
                SourceId::Static => Source::default(),
            },
            listeners,
        );
    }

    /// The humans' cars, then the rivals', each with its source.
    fn cars<'a>(
        humans: &'a [Car],
        rivals: &'a [Car],
    ) -> impl Iterator<Item = (SourceId, &'a Car)> + 'a {
        let humans = humans
            .iter()
            .enumerate()
            .map(|(k, car)| (SourceId::Car(k), car));
        let rivals = rivals
            .iter()
            .enumerate()
            .map(|(k, car)| (SourceId::Rival(k), car));
        humans.chain(rivals)
    }

    /// The sounds a car's tick fired, from its own slots.
    fn car_events(&mut self, from: SourceId, car: &Car, listeners: &[Listener]) {
        let sounds = match from {
            SourceId::Rival(k) => &self.rivals[k],
            SourceId::Car(k) => &self.humans[k],
            SourceId::Speaker(_) | SourceId::Screen | SourceId::Beacon | SourceId::Static => return,
        };
        let events: Vec<u16> = car
            .sound_events
            .iter()
            .map(|event| {
                let slot = match event {
                    CarSoundEvent::Brake => CarSound::Brake,
                    CarSoundEvent::BrakeStop => CarSound::BrakeStop,
                    CarSoundEvent::CrashSoft => CarSound::CrashSoft,
                    CarSoundEvent::Shock => CarSound::Shock,
                    CarSoundEvent::Crash => CarSound::Crash,
                    CarSoundEvent::SkidRoof => CarSound::SkidRoof,
                    CarSoundEvent::SkidRoofStop => CarSound::SkidRoofStop,
                    CarSoundEvent::Accelerate => CarSound::Accelerate,
                    CarSoundEvent::AccelerateStop => CarSound::AccelerateStop,
                    CarSoundEvent::Decelerate => CarSound::Decelerate,
                    CarSoundEvent::DecelerateStop => CarSound::DecelerateStop,
                };
                sounds.get(slot).0
            })
            .collect();
        for event in events {
            self.director.play(event, from, source(car), listeners);
        }
    }

    /// A track script's sound. A car's effect plays from the car of the human whose crossing ran
    /// it, else from the first human's.
    fn script(
        &mut self,
        sound: TrackSound,
        origin: Option<Origin>,
        humans: &[Car],
        listeners: &[Listener],
    ) {
        let human = origin.map_or(0, |o| o.human);
        let on_car = |k: usize| {
            (
                SourceId::Car(k),
                humans.get(k).map_or_else(Source::default, source),
            )
        };
        match sound {
            TrackSound::Speaker(index) => {
                let Some(speaker) = self.track.speaker(index) else {
                    return;
                };
                let source = speaker_source(&self.track, index);
                (self.director).play(speaker.sound.0, SourceId::Speaker(index), source, listeners);
            }
            TrackSound::StopSpeaker(index) => self.director.stop_source(SourceId::Speaker(index)),
            TrackSound::AtBeacon(event) => {
                self.beacon = self.track.beacon(origin.map_or(0, |o| o.beacon));
                let place = Source {
                    position: self.beacon,
                    ..Source::default()
                };
                self.director
                    .play(event, SourceId::Beacon, place, listeners);
            }
            TrackSound::Static(event) => {
                (self.director).play(event, SourceId::Static, Source::default(), listeners);
            }
            TrackSound::StopBeacon => self.director.stop_source(SourceId::Beacon),
            TrackSound::StopStatic => self.director.stop_source(SourceId::Static),
            TrackSound::CarEffect(event) => {
                let (from, car) = on_car(human);
                self.director.play(event, from, car, listeners);
            }
            TrackSound::AllCarsEffect(event) => {
                for k in 0..humans.len() {
                    let (from, car) = on_car(k);
                    self.director.play(event, from, car, listeners);
                }
            }
        }
    }

    /// A beat of the start countdown: its sound, with no position (source 1).
    pub(crate) fn countdown(&mut self, beat: Beat) {
        if let Some(event) = countdown::sound_event(beat) {
            let screen = [Listener::default()];
            self.director
                .play(event, SourceId::Screen, Source::default(), &screen);
        }
    }

    /// Takes the commands so far.
    pub(crate) fn drain(&mut self) -> impl Iterator<Item = Command> + '_ {
        self.director.drain()
    }

    /// What the music should do, if the track's scripts changed it.
    pub(crate) fn take_music(&mut self) -> Option<Music> {
        self.director.take_music()
    }
}

/// Where a sound event came from: the human whose crossing ran it, and the beacon.
#[derive(Clone, Copy)]
struct Origin {
    human: usize,
    beacon: usize,
}

/// A speaker stands still.
fn speaker_source(track: &TrackSounds, index: usize) -> Source {
    Source {
        position: track.speaker(index).map_or([0.0; 3], |s| s.position),
        ..Source::default()
    }
}

fn source(car: &Car) -> Source {
    Source {
        position: car.pos.to_f32_array(),
        velocity: car.vel.to_f32_array(),
        rpm: car.rpm.to_f32(),
    }
}

/// From the camera, or the car itself on the bonnet, moving with the car. The game's "right" is the
/// car's Y, which points left, and a stereo flag that is on by default swaps the sides: the true
/// right here comes to the same.
fn listener(car: &Car, camera: &Camera) -> Listener {
    let position = if camera.mode == CameraMode::Bonnet {
        car.pos
    } else {
        camera.pose.pos
    };
    Listener {
        position: position.to_f32_array(),
        right: (-camera.pose.right).to_f32_array(),
        forward: camera.pose.forward.to_f32_array(),
        velocity: car.vel.to_f32_array(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::human::Driving;
    use crate::session::{Session, StartMode};
    use crate::track_audio::TrackSounds;
    use open_pod_audio::Mixer;
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;
    use open_pod_math::{Fixed, FixedVec3};
    use open_pod_physics::{
        Car, CollisionWorld, Difficulty, Input, Setup, SkidMarks, TyreSmoke, box_extents,
        wheel_half_widths,
    };
    use std::fmt::Write as _;

    /// The bank's own rate: the original's output, so that both can be measured alike.
    const RATE: u32 = 22_050;
    const FRAME_MICROS: u64 = 16_807;
    const TICKS: u32 = 3000;
    /// What the detector may find. The engine's own recording has 7.6 per second at this level:
    /// the original's mixer makes 647 of the same drive, by repeating frames at low pitch.
    const CLICKS_PER_SECOND: f32 = 15.0;
    /// When the drive turns, and how long each way: hard enough for the wheels to slide.
    const STEER_FROM: u32 = 170;
    const STEER_TICKS: u32 = 45;

    /// A drive on BELTANE, rendered to memory, with what the director asked for per tick.
    struct Rendered {
        left: Vec<f32>,
        log: String,
    }

    /// AV1 on BELTANE with all its sounds, started where asked, or on the grid.
    fn race(start: Option<(FixedVec3, FixedVec3)>, start_mode: StartMode) -> Option<Session> {
        race_of(&["AV1"], start, start_mode)
    }

    /// These cars' humans on BELTANE with all their sounds, the first started where asked, or
    /// on the grid; the others on the next grid slots.
    fn race_of(
        humans: &[&str],
        start: Option<(FixedVec3, FixedVec3)>,
        start_mode: StartMode,
    ) -> Option<Session> {
        let root = locate_data_dir(None)?;
        let data = GameData::new(DirSource::new(root));
        let cars = data.cars(AssetVariant::Voodoo).ok()?;
        let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
        let track = data
            .load_track(tracks.iter().find(|t| t.id == "BELTANE")?)
            .ok()?;
        let world = CollisionWorld::from_track(&track, Difficulty::Normal);
        let mut humans = humans.iter().map(|id| {
            let car_data = data.load_car(cars.iter().find(|c| c.id == *id)?).ok()?;
            let mut car = Car::new(
                &car_data.params,
                &car_data.motor_curve,
                box_extents(&car_data.models),
            );
            car.apply_setup(&Setup::generate(
                &car_data.params,
                &car_data.settings,
                Difficulty::Normal,
            ));
            car.skid_marks = Some(SkidMarks::new(wheel_half_widths(&car_data.models)));
            car.smoke = Some(TyreSmoke::new());
            Some((car, car_data.sounds))
        });

        let (car, sounds) = humans.next()??;
        let grid = track.forward.grid.first()?;
        let (position, forward) = start.unwrap_or((grid.position, grid.forward));
        let mut session = Session::new(car, world, position, forward, start_mode);
        session.set_script(&track);
        let fixed = data.load_sound_bank(open_pod_data::FIXED_SOUNDS).ok()?;
        let track_bank = data.load_sound_bank("BELTANE").ok()?;
        let places = TrackSounds::new(&track, session.start_sounds());
        let mut audio = RaceAudio::new(&fixed, Some(&track_bank), places);
        audio.add_human(sounds);
        for (human, slot) in humans.zip(&track.forward.grid[1..]) {
            let (car, sounds) = human?;
            session.add_human(car, slot.position, slot.forward);
            audio.add_human(sounds);
        }
        session.audio = Some(audio);
        Some(session)
    }

    /// The demo's race, no human: the computer drivers' engines still start, heard from a view
    /// watching one of them.
    #[test]
    fn a_race_without_humans_starts_the_drivers_engines() {
        let Some(root) = locate_data_dir(None) else {
            return;
        };
        let data = GameData::new(DirSource::new(root));
        let cars = data.cars(AssetVariant::Voodoo).expect("cars");
        let car_data =
            (data.load_car(cars.iter().find(|c| c.id == "AV1").expect("AV1"))).expect("car");
        let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
        let beltane = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
        let track = data.load_track(beltane).expect("track");
        let world = CollisionWorld::from_track(&track, Difficulty::Normal);
        let grid = &track.forward.grid[0];
        let mut car = Car::new(
            &car_data.params,
            &car_data.motor_curve,
            box_extents(&car_data.models),
        );
        car.place(grid.position, grid.forward, &world);
        let camera = Camera::behind(&car);
        let fixed = data
            .load_sound_bank(open_pod_data::FIXED_SOUNDS)
            .expect("bank");
        let places = TrackSounds::new(&track, &[]);
        let mut audio = RaceAudio::new(&fixed, None, places);
        audio.add_rival(car_data.sounds);

        audio.update(&[], &[(&car, &camera)], std::slice::from_ref(&car));

        let starts = (audio.drain())
            .filter(|c| matches!(c, Command::Start { .. }))
            .count();
        assert!(starts > 0, "no engine started");
    }

    /// The sounds the first tick starts.
    fn starts(session: &mut Session) -> usize {
        session.frame(&[], FRAME_MICROS);
        session.audio.as_mut().map_or(0, |audio| {
            audio
                .drain()
                .filter(|c| matches!(c, Command::Start { .. }))
                .count()
        })
    }

    fn render_drive() -> Option<Rendered> {
        let mut session = race(None, StartMode::Countdown)?;
        let mut mixer = Mixer::new(RATE);
        let (mut left, mut log) = (Vec::new(), String::new());
        let frames = (u64::from(RATE) * FRAME_MICROS / crate::MICROS_PER_SECOND) as usize;
        let mut block = vec![0.0; frames * 2];
        for tick in 0..TICKS {
            let mut held = Input::ACCELERATE;
            if tick > STEER_FROM {
                held |= if (tick / STEER_TICKS).is_multiple_of(2) {
                    Input::LEFT
                } else {
                    Input::RIGHT
                };
            }
            session.frame(&[Driving::held(held)], FRAME_MICROS);
            let audio = session.audio.as_mut()?;
            for command in audio.drain() {
                log_command(&mut log, tick, &command);
                mixer.apply(command);
            }
            mixer.mix(&mut block);
            left.extend(block.as_chunks::<2>().0.iter().map(|frame| frame[0]));
        }
        Some(Rendered { left, log })
    }

    /// One line per command, for playing the mix back elsewhere.
    fn log_command(log: &mut String, tick: u32, command: &Command) {
        let _ = match command {
            Command::Start { id, sample, params } => writeln!(
                log,
                "{tick} S {} {} {} {} {}",
                id.0, sample.resource, params.left, params.right, params.rate
            ),
            Command::Update { id, params } => writeln!(
                log,
                "{tick} U {} {} {} {}",
                id.0, params.left, params.right, params.rate
            ),
            Command::Stop(id) => writeln!(log, "{tick} X {}", id.0),
            Command::Effect(level) => writeln!(log, "{tick} E {level}"),
        };
    }

    /// Where the signal jumps by far more than around it: a click. Wider than a block, so that a
    /// run of steps does not hide itself.
    fn clicks(signal: &[f32]) -> usize {
        const WINDOW: usize = 512;
        const RATIO: f32 = 8.0;
        const LEAST_JUMP: f32 = 0.02;

        let steps: Vec<f32> = signal.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        let mut count = 0;
        for chunk in steps.chunks(WINDOW) {
            let mut sorted = chunk.to_vec();
            sorted.sort_by(f32::total_cmp);
            let usual = sorted[sorted.len() / 2];
            count += chunk
                .iter()
                .filter(|&&step| step > LEAST_JUMP && step > usual * RATIO)
                .count();
        }
        count
    }

    #[test]
    fn a_drive_sounds_clean() {
        let Some(rendered) = render_drive() else {
            eprintln!("no game data: skipped");
            return;
        };
        if let Ok(path) = std::env::var("OPEN_POD_AUDIO_DUMP") {
            let bytes: Vec<u8> = rendered
                .left
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            std::fs::write(format!("{path}.raw"), bytes).expect("write");
            std::fs::write(format!("{path}.log"), &rendered.log).expect("write");
        }

        let clicks = clicks(&rendered.left);
        let peak = rendered
            .left
            .iter()
            .copied()
            .fold(0.0, |a: f32, b| a.max(b.abs()));
        println!(
            "{} frames, {clicks} clicks, peak {peak}",
            rendered.left.len()
        );

        assert!(rendered.log.contains(" S "), "the drive must play sounds");
        let per_second = clicks as f32 / (rendered.left.len() as f32 / RATE as f32);
        assert!(per_second < CLICKS_PER_SECOND, "{per_second} per second");
        assert!(peak <= 1.0);
    }

    /// The race starts BELTANE's two ambiences with the engine: its other speakers play the CD or
    /// nothing.
    #[test]
    fn the_race_starts_the_track_ambience() {
        let Some(mut session) = race(None, StartMode::Racing) else {
            return;
        };
        session.frame(&[], FRAME_MICROS);
        let starts = session.audio.as_mut().map(|audio| {
            audio
                .drain()
                .filter(|c| matches!(c, Command::Start { .. }))
                .count()
        });
        assert_eq!(starts, Some(3), "engine and two ambiences");
    }

    /// Split screen: player 2's engine starts beside player 1's, with the track's two
    /// ambiences once.
    #[test]
    fn each_human_has_an_engine() {
        const AMBIENCES: usize = 2;
        let racing = StartMode::Racing;
        let (Some(mut both), Some(mut first), Some(mut second)) = (
            race_of(&["AV1", "SABER"], None, racing),
            race_of(&["AV1"], None, racing),
            race_of(&["SABER"], None, racing),
        ) else {
            eprintln!("no game data: skipped");
            return;
        };
        let (first, second) = (starts(&mut first), starts(&mut second));
        assert_eq!(starts(&mut both), first + second - AMBIENCES);
    }

    /// Speaker 1's "lance sequence CD" (FIX.MEG 20) starts the music with the race.
    #[test]
    fn the_race_starts_the_music() {
        let Some(mut session) = race(None, StartMode::Racing) else {
            return;
        };
        session.frame(&[], FRAME_MICROS);
        let audio = session.audio.as_mut().unwrap();
        assert_eq!(audio.take_music(), Some(Music::Play));
        session.frame(&[], FRAME_MICROS);
        let audio = session.audio.as_mut().unwrap();
        assert_eq!(audio.take_music(), None);
    }

    /// Driving through the tunnel's first beacon starts the long echo, as its script says.
    #[test]
    fn driving_into_the_tunnel_starts_the_echo() {
        /// FIX.MEG event 9, "lance reverb force 2": effect level 2.
        const LONG_ECHO: u8 = 2;
        const APPROACH: i32 = 12;
        let Some(world) = race(None, StartMode::Racing).map(|session| session.world_for_tests())
        else {
            return;
        };
        let beacon = world.beacons.iter().find(|b| b.index == 0).copied();
        let Some(beacon) = beacon else {
            panic!("BELTANE's beacon 0 has a chain");
        };
        let [a, _, c, _] = beacon.corners;
        let centre = FixedVec3::new((a.x + c.x).sar(1), (a.y + c.y).sar(1), (a.z + c.z).sar(1));
        let flat = FixedVec3::new(beacon.normal.x, beacon.normal.y, Fixed::ZERO);
        let before = centre - flat.scale(Fixed::from_int(APPROACH));

        let mut session = race(Some((before, flat)), StartMode::Racing).expect("data");
        let mut effects = Vec::new();
        for _ in 0..240 {
            session.frame(&[Driving::held(Input::ACCELERATE)], FRAME_MICROS);
            let audio = session.audio.as_mut().expect("audio");
            effects.extend(audio.drain().filter_map(|command| match command {
                Command::Effect(level) => Some(level),
                _ => None,
            }));
        }
        assert_eq!(effects, [LONG_ECHO]);
    }

    #[test]
    fn the_click_detector_finds_a_click() {
        let mut signal: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.1).sin() * 0.1).collect();
        assert_eq!(clicks(&signal), 0);
        signal[2000] += 0.5;
        assert!(clicks(&signal) > 0);
    }
}
