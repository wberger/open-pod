// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3, Rand};

use crate::car::{Car, Part, WHEELS};
use crate::trail::Trail;

/// Vertices and quads of a wheel's smoke.
pub const PLUME_VERTICES: usize = 155;
/// See [`PLUME_VERTICES`].
pub const PLUME_QUADS: usize = 50;

/// Velocity of a ring's vertices, in the car's axes. Only the last one shines.
const EMISSION: [FixedVec3; RING_VERTICES] = [
    FixedVec3::from_raw(-2000, 0x5FD8, 0),
    FixedVec3::from_raw(-2000, -0x5FD8, 0),
    FixedVec3::from_raw(-2000, 0, 0xD8F0),
    FixedVec3::from_raw(-2000, 0, 0x2710),
];
const RING_VERTICES: usize = 4;
/// How much of a ring's brightness each vertex gets.
const WEIGHTS: [Fixed; RING_VERTICES] = [
    Fixed::ZERO,
    Fixed::ZERO,
    Fixed::ZERO,
    Fixed::from_raw(0xEC78),
];
/// The quads from a new ring back to the last, as steps back from the newest vertex: a fan of
/// three.
const LINKS: [[usize; 4]; 3] = [[0, 4, 5, 1], [0, 4, 6, 2], [0, 4, 7, 3]];

/// A new ring comes when the wheel is this far from the last.
const RING_SPACING: Fixed = Fixed::from_raw(0x2_7124);
/// Light that shows nothing: its alpha is 0.
const DARK: Fixed = Fixed::from_raw(0x2000);
/// What a tick leaves of the speed and of the light above [`DARK`].
const SPEED_KEPT: Fixed = Fixed::from_raw(0xCF08);
const LIGHT_KEPT: Fixed = Fixed::from_raw(0xEC54);
/// Light to alpha.
const ALPHA_SHIFT: u32 = 5;

/// The game's generator, seeded when the smoke is created.
const RANDOM_SEED: u32 = 1000;
/// Ring brightnesses: this many, `rand % RANGE + LOWEST`.
const BRIGHTNESSES: usize = 255;
const BRIGHTNESS_RANGE: i32 = 0x17CA;
const LOWEST_BRIGHTNESS: i32 = 2000;
/// Draws the game then spends on a table nothing here reads.
const UNUSED_DRAWS: usize = 32;

/// How far a plume has got (`+0x560`, values as in the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PlumeState {
    /// Not smoking.
    Idle = 0,
    /// One ring out, no quads yet.
    Started = 3,
    /// Linked rings are coming out.
    Linked = 1,
}

/// A wheel's smoke: rings of vertices that drift apart and fade.
#[derive(Clone, Debug)]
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
            self.velocities[i] = self.velocities[i].scale(SPEED_KEPT);
            self.trail.vertices[i] += self.velocities[i];
            self.lights[i] = (self.lights[i] - DARK) * LIGHT_KEPT + DARK;
        }
    }
}

/// The smoke of a human's car; the others make none.
#[derive(Clone, Debug)]
pub struct TyreSmoke {
    /// One plume per wheel.
    pub plumes: [Plume; WHEELS],
    brightnesses: Vec<i32>,
    random: Rand,
    /// The sector of the last tick (part `+0x20`).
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
                    let alpha = plume.lights[corner].raw() >> ALPHA_SHIFT;
                    (plume.trail.vertices[corner], alpha as u8)
                })
            })
        })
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
        let Some(smoke) = &mut self.smoke else {
            return;
        };
        for w in 0..WHEELS {
            smoke.update_wheel(w, &self.parts[w], axes);
        }
    }

    /// The smoke moves on once a tick.
    pub(crate) fn drift_smoke(&mut self) {
        if let Some(smoke) = &mut self.smoke {
            for plume in &mut smoke.plumes {
                plume.drift();
            }
        }
    }
}
