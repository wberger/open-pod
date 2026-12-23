// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3, Rand};

use crate::car::{Car, PARTS, Part, WHEELS};
use crate::trail::Trail;

/// Vertices and quads of a wheel's smoke.
pub const PLUME_VERTICES: usize = 155;
/// See [`PLUME_VERTICES`].
pub const PLUME_QUADS: usize = 50;

/// Velocity of a ring's vertices, in the car's axes. Only the last one shines.
const EMISSION: [FixedVec3; RING_VERTICES] = [
    FixedVec3::from_raw(-2000, 24_536, 0),
    FixedVec3::from_raw(-2000, -24_536, 0),
    FixedVec3::from_raw(-2000, 0, 55_536),
    FixedVec3::from_raw(-2000, 0, 10_000),
];
const RING_VERTICES: usize = 4;
/// How much of a ring's brightness each vertex gets.
const WEIGHTS: [Fixed; RING_VERTICES] = [
    Fixed::ZERO,
    Fixed::ZERO,
    Fixed::ZERO,
    Fixed::from_raw(60_536),
];
/// The quads from a new ring back to the last, as steps back from the newest vertex: a fan of
/// three.
const LINKS: [[usize; 4]; 3] = [[0, 4, 5, 1], [0, 4, 6, 2], [0, 4, 7, 3]];

/// A new ring comes when the wheel is this far from the last.
const RING_SPACING: Fixed = Fixed::from_raw(160_036);
/// Light that shows nothing: its alpha is 0.
const DARK: Fixed = Fixed::from_raw(8192);
/// What a tick leaves of the speed and of the light above [`DARK`].
const SPEED_KEPT: Fixed = Fixed::from_raw(53_000);
const LIGHT_KEPT: Fixed = Fixed::from_raw(60_500);
/// The largest raw speed component [`SPEED_KEPT`] leaves as it is: the scaling rounds to nearest,
/// so 1 · 0.81 → 1, 2 · 0.81 = 1.62 → 2. Speeds never reach zero; they settle here.
const SETTLED_SPEED: i32 = 2;
/// Light to alpha.
const ALPHA_SHIFT: u32 = 5;
/// The least light that shows. Unused vertices come up to [`DARK`] from below.
const FAINTEST: Fixed = Fixed::from_raw(DARK.raw() + (1 << ALPHA_SHIFT));

/// The game's generator, seeded when the smoke is created.
const RANDOM_SEED: u32 = 1000;
/// Ring brightnesses: this many, `rand % RANGE + LOWEST`.
const BRIGHTNESSES: usize = 255;
const BRIGHTNESS_RANGE: i32 = 6090;
const LOWEST_BRIGHTNESS: i32 = 2000;
/// Draws the game then spends on a table nothing here reads.
const UNUSED_DRAWS: usize = 32;

/// A vertex's alpha: the light's low byte, 0 at [`DARK`].
fn alpha(light: Fixed) -> u8 {
    (light.raw() >> ALPHA_SHIFT) as u8
}

/// How far a plume has got (values as in the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PlumeState {
    /// Not smoking.
    Idle = 0,
    /// One ring out, no quads yet.
    Started = 3,
    /// Linked rings are coming out.
    Linked = 1,
}

/// Whether [`SPEED_KEPT`] leaves the speed as it is ([`SETTLED_SPEED`]).
fn is_settled(velocity: FixedVec3) -> bool {
    [velocity.x, velocity.y, velocity.z]
        .iter()
        .all(|component| component.raw().abs() <= SETTLED_SPEED)
}

/// A wheel's smoke: rings of vertices that drift apart and fade.
#[derive(Clone, Debug, Hash)]
pub struct Plume {
    /// Where its vertices and quads are.
    pub trail: Trail,
    /// Per vertex.
    pub velocities: Vec<FixedVec3>,
    /// Per vertex.
    pub lights: Vec<Fixed>,
    /// How far it has got.
    pub state: PlumeState,
}

impl Plume {
    fn new() -> Self {
        Self {
            trail: Trail::new(PLUME_VERTICES, PLUME_QUADS),
            velocities: vec![FixedVec3::ZERO; PLUME_VERTICES],
            lights: vec![Fixed::ZERO; PLUME_VERTICES],
            state: PlumeState::Idle,
        }
    }

    /// A ring at the wheel: all four vertices start at one point.
    fn emit(&mut self, contact: FixedVec3, axes: &[FixedVec3; 3], brightness: Fixed) {
        let [x, y, z] = axes;
        for (emission, weight) in EMISSION.iter().zip(WEIGHTS) {
            let index = usize::from(self.trail.push(contact));
            self.velocities[index] = FixedVec3::new(
                x.x * emission.x + y.x * emission.y + z.x * emission.z,
                x.y * emission.x + y.y * emission.y + z.y * emission.z,
                x.z * emission.x + y.z * emission.y + z.z * emission.z,
            );
            self.lights[index] = brightness * weight + DARK;
        }
    }

    /// The ring takes back its vertices if nothing links to it.
    fn end(&mut self) {
        if self.state == PlumeState::Started {
            self.trail.next_vertex = self.trail.back(RING_VERTICES - 1);
        }
        self.state = PlumeState::Idle;
    }

    /// One tick's drift and fade. Accelerations are all zero in the game.
    fn drift(&mut self) {
        for i in 0..PLUME_VERTICES {
            // A settled speed stays as it is: skipping the costly x87 scaling gives the same bits.
            // Every vertex settles about 40 ticks after its ring came out, unused ones start so.
            if !is_settled(self.velocities[i]) {
                self.velocities[i] = self.velocities[i].scale(SPEED_KEPT);
            }
            self.trail.vertices[i] += self.velocities[i];
            self.lights[i] = (self.lights[i] - DARK) * LIGHT_KEPT + DARK;
        }
    }
}

/// A car's smoke: in the race a human's, for the display a computer driver's too
/// ([`crate::FollowedTrails`]).
#[derive(Clone, Debug, Hash)]
pub struct TyreSmoke {
    /// One plume per wheel.
    pub plumes: [Plume; WHEELS],
    brightnesses: Vec<i32>,
    random: Rand,
    /// The sector of the last tick.
    last_sector: [Option<usize>; WHEELS],
}

impl Default for TyreSmoke {
    fn default() -> Self {
        Self::new()
    }
}

impl TyreSmoke {
    /// No smoke yet.
    #[must_use]
    pub fn new() -> Self {
        let mut random = Rand::seeded(RANDOM_SEED);
        let brightnesses = (0..BRIGHTNESSES)
            .map(|_| random.draw() as i32 % BRIGHTNESS_RANGE + LOWEST_BRIGHTNESS)
            .collect();
        for _ in 0..UNUSED_DRAWS {
            random.draw();
        }
        Self {
            plumes: std::array::from_fn(|_| Plume::new()),
            brightnesses,
            random,
            last_sector: [None; WHEELS],
        }
    }

    /// The corners of every quad with their alpha, 0 to 255.
    pub fn quads(&self) -> impl Iterator<Item = [(FixedVec3, u8); 4]> + '_ {
        self.plumes.iter().flat_map(|plume| {
            plume.trail.quads.iter().map(|quad| {
                quad.map(|corner| {
                    let corner = usize::from(corner);
                    (plume.trail.vertices[corner], alpha(plume.lights[corner]))
                })
            })
        })
    }

    /// Whether any of it still shines.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        (self.plumes.iter().flat_map(|plume| &plume.lights)).any(|&light| light >= FAINTEST)
    }

    /// Smokes the wheels of a tick. `axes` are the car's as drawn, so as of the last tick.
    pub(crate) fn emit(&mut self, parts: &[Part; PARTS], axes: &[FixedVec3; 3]) {
        for (w, part) in parts[..WHEELS].iter().enumerate() {
            self.update_wheel(w, part, axes);
        }
    }

    /// One tick's drift and fade.
    pub(crate) fn drift(&mut self) {
        for plume in &mut self.plumes {
            plume.drift();
        }
    }

    fn update_wheel(&mut self, w: usize, part: &Part, axes: &[FixedVec3; 3]) {
        let sector_changed = self.last_sector[w] != part.sector;
        self.last_sector[w] = part.sector;

        // In the air a plume stays as it is, so it can go on after the landing.
        if !part.on_ground {
            return;
        }
        if sector_changed {
            self.plumes[w].end();
        }
        if !part.skid_hard {
            self.plumes[w].end();
            return;
        }

        let contact = part.pos + part.normal.scale(-part.radius);
        match self.plumes[w].state {
            PlumeState::Idle => {
                let brightness = self.next_brightness();
                self.plumes[w].emit(contact, axes, brightness);
                self.plumes[w].state = PlumeState::Started;
            }
            PlumeState::Started | PlumeState::Linked => {
                let trail = &self.plumes[w].trail;
                let last_ring = trail.vertices[trail.back(RING_VERTICES)];
                if (last_ring - contact).length() >= RING_SPACING {
                    let brightness = self.next_brightness();
                    let plume = &mut self.plumes[w];
                    plume.state = PlumeState::Linked;
                    plume.emit(contact, axes, brightness);
                    for link in LINKS {
                        let quad = plume.trail.take_quad();
                        plume.trail.quads[quad] = link.map(|steps| plume.trail.back(steps) as u16);
                    }
                }
            }
        }
    }

    fn next_brightness(&mut self) -> Fixed {
        let index = self.random.draw() as usize % BRIGHTNESSES;
        Fixed::from_raw(self.brightnesses[index])
    }
}

impl Car {
    /// Smokes the wheels of this tick. `axes` are the car's as drawn, so as of the last tick.
    pub(crate) fn emit_smoke(&mut self, axes: &[FixedVec3; 3]) {
        if let Some(smoke) = &mut self.smoke {
            smoke.emit(&self.parts, axes);
        }
    }

    /// The smoke moves on once a tick.
    pub(crate) fn drift_smoke(&mut self) {
        if let Some(smoke) = &mut self.smoke {
            smoke.drift();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two seconds: longer than the brightest ring shines.
    const FADED: usize = 120;

    #[test]
    fn smoke_shows_until_it_has_faded() {
        let mut smoke = TyreSmoke::new();
        smoke.drift();
        assert!(!smoke.is_visible(), "unused vertices show nothing");

        let axes = [FixedVec3::ZERO; 3];
        let brightness = smoke.next_brightness();
        smoke.plumes[0].emit(FixedVec3::ZERO, &axes, brightness);
        assert!(smoke.is_visible());

        for _ in 0..FADED {
            smoke.drift();
        }
        assert!(!smoke.is_visible());
    }

    #[test]
    fn settled_speeds_stay() {
        let scaled = |raw| FixedVec3::from_raw(raw, raw, raw).scale(SPEED_KEPT).x.raw();

        for raw in -SETTLED_SPEED..=SETTLED_SPEED {
            assert_eq!(scaled(raw), raw, "settled at {raw}");
        }
        for raw in [-SETTLED_SPEED - 1, SETTLED_SPEED + 1] {
            assert_ne!(scaled(raw), raw, "still slowing at {raw}");
        }
    }
}
