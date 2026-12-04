// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;

use crate::echo::Echo;
use crate::ramp::Ramp;
use crate::sample::{LoopPass, Sample};
use crate::surround::{Encoder, Surround};

/// Voices at once, as in the game. When full, the quietest makes room with a fade.
const MAX_VOICES: usize = 64;
/// Seconds over which a new voice comes up, and a stopped one goes away: a jump in level is a click.
const START_FADE: f32 = 0.002;
const STOP_FADE: f32 = 0.010;
/// Seconds over which a change of level, pan or pitch spreads: a tick of the game, so that changes
/// join up instead of stepping once per block.
const PARAM_RAMP: f32 = 1.0 / 59.5;
/// Where the limiter starts to bend the signal. Up to here, sound is left alone.
const LIMITER_KNEE: f32 = 0.8;
/// Output channels.
const CHANNELS: usize = 2;
/// The rear value's scale (`128 − rear`).
const REAR_SCALE: f32 = 128.0;
/// The surround's share of a voice's `left + right`: `vol·rear·2 >> 16` against `vol·128·4 >> 16`
/// for both sides.
const SURROUND_SCALE: f32 = 256.0;

/// Names a voice for as long as the program runs. As numbers are never reused, a stop that comes
/// late finds nothing, where the game's voice indices could hit whatever played there next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceId(pub u64);

/// How a voice sounds now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceParams {
    /// Left output gain.
    pub left: f32,
    /// Right output gain.
    pub right: f32,
    /// Playback rate: 1 is the sample's own.
    pub rate: f32,
    /// How far behind the listener, 0 to 127 (`spatial::rear_of`): only the Dolby mix hears it.
    pub rear: f32,
}

/// What the game asks of the mixer.
#[derive(Clone, Debug)]
pub enum Command {
    /// Starts a sound.
    Start {
        /// What to call it.
        id: VoiceId,
        /// What to play.
        sample: Arc<Sample>,
        /// How.
        params: VoiceParams,
    },
    /// Changes a sound, if it still plays.
    Update {
        /// Which.
        id: VoiceId,
        /// How it sounds from now on.
        params: VoiceParams,
    },
    /// Ends a sound, if it still plays.
    Stop(VoiceId),
    /// Sets the global effect.
    Effect(u8),
}

struct Voice {
    id: VoiceId,
    sample: Arc<Sample>,
    /// Position in the sample's frames.
    position: f64,
    pass: LoopPass,
    left: Ramp,
    right: Ramp,
    rate: Ramp,
    rear: Ramp,
    stopping: bool,
}

impl Voice {
    fn loudness(&self) -> f32 {
        self.left.value.abs() + self.right.value.abs()
    }

    fn finished(&self) -> bool {
        self.stopping && self.left.remaining == 0 && self.right.remaining == 0
    }

    /// Catmull-Rom between the frames around the position: smooth where the game's nearest frame
    /// adds a harsh edge at every pitch but the sample's own.
    fn interpolated(&self) -> f32 {
        let whole = self.position.floor();
        let along = (self.position - whole) as f32;
        let index = whole as isize;
        let at = |offset: isize| self.sample.at(index + offset, self.pass);
        // The frames before, at, after and after that.
        let (p0, p1, p2, p3) = (at(-1), at(0), at(1), at(2));
        p1 + 0.5
            * along
            * (p2 - p0
                + along
                    * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + along * (3.0 * (p1 - p2) + p3 - p0)))
    }

    /// Moves on by a frame. `false` when a one-shot has played out.
    fn advance(&mut self, ratio: f64) -> bool {
        self.position += f64::from(self.rate.advance()) * ratio;
        match &self.sample.loop_range {
            Some(range) => {
                if self.position >= range.end as f64 {
                    // Keeps what went past the end: the game's 1:1 mixer drops it.
                    let length = range.len() as f64;
                    let past = self.position - range.start as f64;
                    self.position = range.start as f64 + past % length;
                    self.pass = LoopPass::Again;
                }
                true
            }
            None => self.position < self.sample.frames.len() as f64,
        }
    }
}

/// Mixes voices to interleaved stereo.
pub struct Mixer {
    voices: Vec<Voice>,
    echo: Echo,
    output_rate: f32,
    surround: Surround,
    encoder: Encoder,
    /// The block's surround track, a value per frame.
    rear_track: Vec<f32>,
}

impl Mixer {
    /// A mixer for this output rate in Hz.
    #[must_use]
    pub fn new(output_rate: u32) -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            echo: Echo::new(output_rate),
            output_rate: output_rate as f32,
            surround: Surround::Off,
            encoder: Encoder::new(output_rate as f32),
            rear_track: Vec::new(),
        }
    }

    /// Plain stereo, or Dolby Surround.
    pub fn set_surround(&mut self, surround: Surround) {
        self.surround = surround;
    }

    fn frames(&self, seconds: f32) -> u32 {
        (seconds * self.output_rate) as u32
    }

    /// Carries out a command.
    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Start { id, sample, params } => self.start(id, sample, params),
            Command::Update { id, params } => {
                let ramp = self.frames(PARAM_RAMP);
                if let Some(voice) = self.find(id) {
                    voice.left.to(params.left, ramp);
                    voice.right.to(params.right, ramp);
                    voice.rate.to(params.rate, ramp);
                    voice.rear.to(params.rear, ramp);
                }
            }
            Command::Stop(id) => {
                let fade = self.frames(STOP_FADE);
                if let Some(voice) = self.find(id) {
                    Self::fade_out(voice, fade);
                }
            }
            Command::Effect(level) => self.echo.set(level),
        }
    }

    fn find(&mut self, id: VoiceId) -> Option<&mut Voice> {
        self.voices
            .iter_mut()
            .find(|voice| voice.id == id && !voice.stopping)
    }

    fn fade_out(voice: &mut Voice, frames: u32) {
        voice.stopping = true;
        voice.left.to(0.0, frames);
        voice.right.to(0.0, frames);
    }

    fn start(&mut self, id: VoiceId, sample: Arc<Sample>, params: VoiceParams) {
        // The game drops a sound when full. Here the quietest goes, and the new one always plays.
        if self.voices.len() >= MAX_VOICES {
            let fade = self.frames(STOP_FADE);
            let quietest = self
                .voices
                .iter_mut()
                .filter(|voice| !voice.stopping)
                .min_by(|a, b| a.loudness().total_cmp(&b.loudness()));
            if let Some(voice) = quietest {
                Self::fade_out(voice, fade);
            }
        }

        let fade = self.frames(START_FADE);
        let mut voice = Voice {
            id,
            sample,
            position: 0.0,
            pass: LoopPass::First,
            left: Ramp::at(0.0),
            right: Ramp::at(0.0),
            rate: Ramp::at(params.rate),
            rear: Ramp::at(params.rear),
            stopping: false,
        };
        voice.left.to(params.left, fade);
        voice.right.to(params.right, fade);
        self.voices.push(voice);
    }

    /// Fills `out`, interleaved left and right, and applies the limiter. With Dolby, a voice's rear
    /// part leaves its front (`· (128 − rear)/128`) for the surround track, which is folded in
    /// after the effect, as the game does.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let output_rate = self.output_rate;
        let dolby = self.surround == Surround::On;
        let rear_track = &mut self.rear_track;
        rear_track.clear();
        rear_track.resize(out.len() / CHANNELS, 0.0);
        self.voices.retain_mut(|voice| {
            let ratio = f64::from(voice.sample.rate / output_rate);
            for (frame, surround) in out
                .as_chunks_mut::<CHANNELS>()
                .0
                .iter_mut()
                .zip(rear_track.iter_mut())
            {
                let value = voice.interpolated();
                let (left, right, rear) = (
                    voice.left.advance(),
                    voice.right.advance(),
                    voice.rear.advance(),
                );
                let front = if dolby { 1.0 - rear / REAR_SCALE } else { 1.0 };
                frame[0] += value * left * front;
                frame[1] += value * right * front;
                if dolby {
                    *surround += value * (left + right) * rear / SURROUND_SCALE;
                }
                if !voice.advance(ratio) {
                    return false;
                }
                if voice.finished() {
                    return false;
                }
            }
            true
        });
        self.echo.process(out);
        if dolby {
            self.encoder.fold(&self.rear_track, out);
        }
        for sample in out.iter_mut() {
            *sample = limit(*sample);
        }
    }

    /// Voices now playing or fading.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }
}

/// Leaves the signal alone up to the knee and bends the rest smoothly below full scale, where the
/// game's saturating add cuts peaks off with a corner: its crackle in crowded moments.
fn limit(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= LIMITER_KNEE {
        return sample;
    }
    let room = 1.0 - LIMITER_KNEE;
    sample.signum() * (LIMITER_KNEE + room * ((size - LIMITER_KNEE) / room).tanh())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const CENTRE: VoiceParams = VoiceParams {
        left: 0.5,
        right: 0.5,
        rate: 1.0,
        rear: 0.0,
    };

    /// A loud constant: the worst case for a click, as any jump in level shows at once.
    fn steady(length: usize, looping: bool) -> Arc<Sample> {
        Arc::new(Sample {
            resource: 0,
            frames: vec![0.9; length],
            loop_range: looping.then_some(0..length),
            rate: RATE as f32,
            volume: 1.0,
        })
    }

    fn start(mixer: &mut Mixer, id: u64, sample: Arc<Sample>, params: VoiceParams) {
        mixer.apply(Command::Start {
            id: VoiceId(id),
            sample,
            params,
        });
    }

    fn render(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * CHANNELS];
        mixer.mix(&mut out);
        out
    }

    /// The largest jump in a block, counting from where the sound was before it: a jump at the
    /// very start of a block is as audible as any other.
    fn largest_step(before: f32, out: &[f32]) -> f32 {
        let mut last = before;
        let mut largest: f32 = 0.0;
        for frame in out.as_chunks::<CHANNELS>().0 {
            largest = largest.max((frame[0] - last).abs());
            last = frame[0];
        }
        largest
    }

    fn last_left(out: &[f32]) -> f32 {
        out[out.len() - CHANNELS]
    }

    /// Larger than a step of the gentlest fade here, far below what could be heard as a click.
    const NO_CLICK: f32 = 0.02;

    #[test]
    fn a_sound_starts_without_a_click() {
        let mut mixer = Mixer::new(RATE);
        start(&mut mixer, 1, steady(48_000, true), CENTRE);
        let out = render(&mut mixer, 1000);
        let step = largest_step(0.0, &out);
        assert!(step < NO_CLICK, "{step}");
    }

    #[test]
    fn a_sound_stops_without_a_click_and_then_is_gone() {
        let mut mixer = Mixer::new(RATE);
        start(&mut mixer, 1, steady(48_000, true), CENTRE);
        let before = render(&mut mixer, 1000);

        mixer.apply(Command::Stop(VoiceId(1)));
        let out = render(&mut mixer, 2000);

        let step = largest_step(last_left(&before), &out);
        assert!(step < NO_CLICK, "{step}");
        assert_eq!(mixer.voice_count(), 0);
    }

    #[test]
    fn a_change_of_level_does_not_step() {
        let mut mixer = Mixer::new(RATE);
        start(&mut mixer, 1, steady(48_000, true), CENTRE);
        let before = render(&mut mixer, 1000);

        mixer.apply(Command::Update {
            id: VoiceId(1),
            params: VoiceParams {
                left: 0.0,
                right: 0.0,
                rate: 1.0,
                rear: 0.0,
            },
        });
        let out = render(&mut mixer, 2000);

        let step = largest_step(last_left(&before), &out);
        assert!(step < NO_CLICK, "{step}");
    }

    #[test]
    fn a_late_stop_cannot_hit_a_newer_sound() {
        let mut mixer = Mixer::new(RATE);
        // Plays out by itself; a new sound takes its place in the voice list.
        start(&mut mixer, 1, steady(100, false), CENTRE);
        render(&mut mixer, 200);
        assert_eq!(mixer.voice_count(), 0);
        start(&mut mixer, 2, steady(48_000, true), CENTRE);

        mixer.apply(Command::Stop(VoiceId(1)));
        render(&mut mixer, 2000);

        assert_eq!(mixer.voice_count(), 1, "the newer sound must play on");
    }

    #[test]
    fn a_new_sound_plays_even_with_all_voices_taken() {
        let mut mixer = Mixer::new(RATE);
        let quiet = VoiceParams {
            left: 0.001,
            right: 0.001,
            rate: 1.0,
            rear: 0.0,
        };
        for id in 0..MAX_VOICES as u64 {
            start(&mut mixer, id, steady(48_000, true), quiet);
        }
        render(&mut mixer, 500);

        start(&mut mixer, 1000, steady(48_000, true), CENTRE);
        render(&mut mixer, 500);

        assert!(mixer.find(VoiceId(1000)).is_some());
        assert_eq!(mixer.voice_count(), MAX_VOICES);
    }

    #[test]
    fn a_one_shot_ends_by_itself() {
        let mut mixer = Mixer::new(RATE);
        start(&mut mixer, 1, steady(100, false), CENTRE);
        render(&mut mixer, 200);
        assert_eq!(mixer.voice_count(), 0);
    }

    #[test]
    fn the_rate_sets_how_fast_a_sound_plays() {
        let mut mixer = Mixer::new(RATE);
        let doubled = VoiceParams {
            rate: 2.0,
            ..CENTRE
        };
        start(&mut mixer, 1, steady(1000, false), doubled);
        render(&mut mixer, 499);
        assert_eq!(mixer.voice_count(), 1);
        render(&mut mixer, 2);
        assert_eq!(mixer.voice_count(), 0);
    }

    /// What goes past a loop's end counts on from its start, or the pitch would drift at each pass.
    #[test]
    fn a_loop_keeps_what_went_past_its_end() {
        let mut mixer = Mixer::new(RATE);
        let faster = VoiceParams {
            rate: 1.5,
            ..CENTRE
        };
        start(&mut mixer, 1, steady(100, true), faster);
        render(&mut mixer, 101);
        // 101 frames at 1.5 are 151.5 frames on, less the 100 of the loop.
        assert!((mixer.voices[0].position - 51.5).abs() < 1e-3);
    }

    #[test]
    fn a_looping_sound_does_not_end() {
        let mut mixer = Mixer::new(RATE);
        start(&mut mixer, 1, steady(100, true), CENTRE);
        let out = render(&mut mixer, 10_000);
        assert_eq!(mixer.voice_count(), 1);
        assert!(out[10_000].abs() > 0.1);
    }

    /// Dolby: a sound behind the listener leaves the front for the surround, which comes out in
    /// antiphase; without Dolby the rear value counts for nothing.
    #[test]
    fn dolby_sends_what_is_behind_to_the_surround() {
        let tone = Arc::new(Sample {
            resource: 0,
            frames: (0..RATE)
                .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / RATE as f32).sin())
                .collect(),
            loop_range: Some(0..RATE as usize),
            rate: RATE as f32,
            volume: 1.0,
        });
        let behind = VoiceParams {
            left: 0.25,
            right: 0.25,
            rate: 1.0,
            rear: 127.0,
        };
        let sum_and_difference = |surround: Surround| {
            let mut mixer = Mixer::new(RATE);
            mixer.set_surround(surround);
            start(&mut mixer, 1, tone.clone(), behind);
            render(&mut mixer, 2000);
            let out = render(&mut mixer, 2000);
            let frames = out.as_chunks::<CHANNELS>().0;
            let largest = |f: fn(&[f32; CHANNELS]) -> f32| {
                frames
                    .iter()
                    .map(|frame| f(frame).abs())
                    .fold(0.0, f32::max)
            };
            (largest(|[l, r]| l + r), largest(|[l, r]| l - r))
        };

        let (sum, difference) = sum_and_difference(Surround::Off);
        assert!(sum > 0.45 && difference < 1e-6, "{sum} {difference}");
        let (sum, difference) = sum_and_difference(Surround::On);
        assert!(sum < 0.01 && difference > 0.2, "{sum} {difference}");
    }

    #[test]
    fn crowded_sound_bends_to_full_scale_without_a_corner() {
        assert_eq!(limit(0.5), 0.5);
        // Bends well before full scale: a hard clip only starts there.
        assert!(limit(1.0) < 0.98, "{}", limit(1.0));
        assert!(limit(5.0) <= 1.0);
        assert!(limit(-5.0) >= -1.0);

        // No corner at the knee, where a hard clip has one.
        let (below, above) = (limit(LIMITER_KNEE - 0.001), limit(LIMITER_KNEE + 0.001));
        assert!((above - below - 0.002).abs() < 0.0002, "{}", above - below);
    }
}
