// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat4, Vec3};
use open_pod_formats::car::{Car, CarPart, ChassisPiece, DamageState};
use open_pod_formats::common::TextureChapter;
use open_pod_math::{Fixed, FixedVec3};

use crate::chrome::{ChromeCorner, chrome_corners};
use crate::light::{ObjectLight, RenderProfile};
use crate::{Corner, TextureAtlas, TriMesh, build_lit_mesh, build_shadow_mesh, coords};

/// Which model set to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Detail {
    /// Full-detail chassis pieces and wheels.
    #[default]
    Full,
    /// First simplified model.
    Lod1,
    /// Second simplified model.
    Lod2,
}

impl Detail {
    /// The next level, wrapping around.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Full => Self::Lod1,
            Self::Lod1 => Self::Lod2,
            Self::Lod2 => Self::Full,
        }
    }
}

/// Identifies what a [`ScenePart`] represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// One chassis piece in one damage state.
    Chassis {
        /// Damage state of this mesh.
        damage: DamageState,
        /// Which piece.
        piece: ChassisPiece,
    },
    /// A wheel.
    Wheel(CarPart),
    /// A shadow polygon: the front or rear half, intact or damaged.
    Shadow {
        /// `true` for the damaged-car shadow set.
        wrecked: bool,
        /// `true` for the front half (meshes 0 and 2), else the rear (1 and 3).
        front: bool,
    },
    /// A simplified model.
    Lod(Detail),
}

/// What the user wants to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneOptions {
    /// Damage state of the chassis.
    pub damage: DamageState,
    /// Full model or a simplified one.
    pub detail: Detail,
    /// Draw the wheels.
    pub wheels: bool,
    /// Draw the shadow polygons.
    pub shadow: bool,
    /// A race car's damage, piece by piece; instead of [`Self::damage`].
    pub body: Option<BodyDamage>,
}

/// The state of each chassis piece and of each shadow half, as a race damages them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyDamage {
    /// By [`ChassisPiece`] index.
    pub pieces: [DamageState; 6],
    /// The front shadow half damaged.
    pub front_shadow: bool,
    /// The rear shadow half damaged.
    pub rear_shadow: bool,
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            damage: DamageState::Intact,
            detail: Detail::Full,
            wheels: true,
            shadow: true,
            body: None,
        }
    }
}

impl SceneOptions {
    /// Decides whether a part is visible. Every part is built once per car; toggling options
    /// only changes this filter, so nothing has to be re-uploaded.
    pub fn shows(&self, kind: PartKind) -> bool {
        match kind {
            PartKind::Chassis { damage, piece } => {
                let state = self.body.map_or(self.damage, |b| b.pieces[piece as usize]);
                self.detail == Detail::Full && damage == state
            }
            PartKind::Wheel(_) => self.detail == Detail::Full && self.wheels,
            PartKind::Shadow { wrecked, front } => {
                let damaged = match self.body {
                    Some(b) if front => b.front_shadow,
                    Some(b) => b.rear_shadow,
                    None => self.damage == DamageState::Wrecked,
                };
                self.shadow && wrecked == damaged
            }
            PartKind::Lod(detail) => self.detail == detail,
        }
    }
}

/// One drawable piece of a vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePart {
    /// What this part is.
    pub kind: PartKind,
    /// Model-to-car transform (renderer space).
    pub transform: Mat4,
    /// Geometry in model space.
    pub mesh: TriMesh,
}

/// All drawable pieces of a car plus its texture atlas.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleScene {
    /// Every part in every damage state and detail level.
    pub parts: Vec<ScenePart>,
    /// The texture all parts sample from.
    pub atlas: TextureAtlas,
    /// With `DURAL`'s chrome: its page in the atlas and each chromed part's corners.
    pub chrome: Option<Chrome>,
}

/// A chromed car's page and corners (`crate::chrome`): the chassis pieces and the simplified
/// models, as the original's 20 meshes.
#[derive(Clone, Debug, PartialEq)]
pub struct Chrome {
    /// The chrome page in the atlas.
    pub page: usize,
    /// By part, its chromed corners.
    pub parts: Vec<(PartKind, Vec<ChromeCorner>)>,
}

impl VehicleScene {
    /// Builds the scene of a car, lit by [`ObjectLight::typical`].
    pub fn from_car(car: &Car, profile: RenderProfile) -> Self {
        let atlas = TextureAtlas::from_chapter(car.models.textures.as_ref());
        Self::build(car, profile, atlas)
    }

    /// As [`Self::from_car`], chromed with `page` (`CHROME.CH3`/`.CH4`): the page in the atlas,
    /// the body's and the simplified models' textured corners kept for the view to map.
    pub fn from_car_chromed(car: &Car, profile: RenderProfile, page: &TextureChapter) -> Self {
        let atlas = TextureAtlas::with_page(car.models.textures.as_ref(), page);
        let mut scene = Self::build(car, profile, atlas);
        let body = DamageState::ALL.into_iter().flat_map(|damage| {
            ChassisPiece::ALL.into_iter().map(move |piece| {
                let mesh = &car.models.chassis_piece(damage, piece).mesh;
                (PartKind::Chassis { damage, piece }, chrome_corners(mesh))
            })
        });
        let lods = car
            .lods
            .iter()
            .zip([Detail::Lod1, Detail::Lod2])
            .map(|(lod, detail)| (PartKind::Lod(detail), chrome_corners(&lod.decor.mesh)));
        scene.chrome = scene.atlas.last_page().map(|page| Chrome {
            page,
            parts: body.chain(lods).collect(),
        });
        scene
    }

    fn build(car: &Car, profile: RenderProfile, atlas: TextureAtlas) -> Self {
        let mut parts = Vec::new();

        let object_light = ObjectLight::typical();
        let build = |mesh| {
            build_lit_mesh(mesh, &atlas, profile, |corner: Corner| {
                object_light.index(corner.normal)
            })
        };

        // Chassis pieces are modelled in car space already.
        for damage in DamageState::ALL {
            for piece in ChassisPiece::ALL {
                let mesh = build(&car.models.chassis_piece(damage, piece).mesh);
                parts.push(ScenePart {
                    kind: PartKind::Chassis { damage, piece },
                    transform: Mat4::IDENTITY,
                    mesh,
                });
            }
        }

        // Wheel meshes are local to the wheel centre (axle along POD Y).
        let body = body_origin(car);
        for (wheel, part) in car.models.wheels.iter().zip(CarPart::WHEELS) {
            parts.push(ScenePart {
                kind: PartKind::Wheel(part),
                transform: Mat4::from_translation(coords::to_render(wheel_centre(car, part, body))),
                mesh: build(&wheel.mesh),
            });
        }

        // Shadows are flat polygons at z = 0. Drop them onto the ground under the wheels and
        // lift them slightly to avoid z-fighting with a ground plane.
        let ground = Mat4::from_translation(Vec3::Y * (ground_height(car, body) + 0.01));
        for (i, shadow) in car.models.shadows.iter().enumerate() {
            parts.push(ScenePart {
                kind: PartKind::Shadow {
                    wrecked: i >= 2,
                    front: i % 2 == 0,
                },
                transform: ground,
                mesh: build_shadow_mesh(shadow, &atlas),
            });
        }

        for (lod, detail) in car.lods.iter().zip([Detail::Lod1, Detail::Lod2]) {
            parts.push(ScenePart {
                kind: PartKind::Lod(detail),
                transform: Mat4::IDENTITY,
                mesh: build(&lod.decor.mesh),
            });
        }
        Self {
            parts,
            atlas,
            chrome: None,
        }
    }

    /// Parts visible with the given options.
    pub fn visible<'a>(
        &'a self,
        options: &'a SceneOptions,
    ) -> impl Iterator<Item = &'a ScenePart> + 'a {
        self.parts.iter().filter(|p| options.shows(p.kind))
    }

    /// Bounds of the visible parts in renderer space.
    pub fn bounds(&self, options: &SceneOptions) -> Option<(Vec3, Vec3)> {
        self.visible(options)
            .filter(|p| !matches!(p.kind, PartKind::Shadow { .. }))
            .filter_map(|p| p.mesh.bounds(p.transform))
            .reduce(|(lo1, hi1), (lo2, hi2)| (lo1.min(lo2), hi1.max(hi2)))
    }
}

/// Where the game draws the body models, in the physics frame of the car.
///
/// The render update places the body at the chassis part `pos + R·offset[chassis]`, lowered along
/// the car's Z by half the height of the box around the intact body pieces and the four wheel
/// meshes. The wheels stay at their physics positions `pos + R·offset[wheel]`, so seen from the
/// body they sit at `offset[wheel] − body_origin`.
pub(crate) fn body_origin(car: &Car) -> FixedVec3 {
    let chassis = car.params.part(CarPart::Chassis).offset;
    let body = ChassisPiece::ALL
        .iter()
        .map(|&piece| &car.models.chassis_piece(DamageState::Intact, piece).mesh);
    let wheels = car.models.wheels.iter().map(|wheel| &wheel.mesh);
    let height = half_height(body.chain(wheels).flat_map(|mesh| &mesh.vertices));
    FixedVec3::new(chassis.x, chassis.y, chassis.z - height)
}

/// Half the Z extent of the vertices, as the game computes box extents (`(max − min) >> 1`).
fn half_height<'a>(vertices: impl IntoIterator<Item = &'a FixedVec3>) -> Fixed {
    let (lo, hi) = vertices
        .into_iter()
        .map(|v| v.z.raw())
        .fold((i32::MAX, i32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
    if lo > hi {
        return Fixed::ZERO;
    }
    Fixed::from_raw(hi.wrapping_sub(lo) >> 1)
}

/// Wheel centre relative to the body, for a car standing on the ground.
///
/// The live suspension travel `offset.z` starts at `susp_rest`, but ground contact pushes it up,
/// and the springs are far too weak to carry the car (±7.6 force units per wheel against a chassis
/// weight in the tens of thousands). A car at rest therefore sits on fully compressed suspension,
/// `offset.z = susp_max`, with the excess lifting the chassis.
fn wheel_centre(car: &Car, wheel: CarPart, body: FixedVec3) -> FixedVec3 {
    let p = car.params.part(wheel);
    FixedVec3::new(
        p.offset.x - body.x,
        p.offset.y - body.y,
        p.susp_max - body.z,
    )
}

/// Height (renderer Y) of the lowest wheel contact point.
fn ground_height(car: &Car, body: FixedVec3) -> f32 {
    CarPart::WHEELS
        .iter()
        .map(|&w| (wheel_centre(car, w, body).z - car.params.part(w).radius).to_f32())
        .fold(f32::INFINITY, f32::min)
        .min(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_filter_parts() {
        let opts = SceneOptions::default();
        assert!(opts.shows(PartKind::Chassis {
            damage: DamageState::Intact,
            piece: ChassisPiece::FrontLeft
        }));
        assert!(!opts.shows(PartKind::Chassis {
            damage: DamageState::Wrecked,
            piece: ChassisPiece::FrontLeft
        }));
        assert!(opts.shows(PartKind::Wheel(CarPart::RearLeft)));
        let shadow = |wrecked| PartKind::Shadow {
            wrecked,
            front: true,
        };
        assert!(opts.shows(shadow(false)));
        assert!(!opts.shows(shadow(true)));
        assert!(!opts.shows(PartKind::Lod(Detail::Lod1)));

        let lod = SceneOptions {
            detail: Detail::Lod2,
            ..opts
        };
        assert!(lod.shows(PartKind::Lod(Detail::Lod2)));
        assert!(!lod.shows(PartKind::Wheel(CarPart::FrontRight)));
        assert!(!lod.shows(PartKind::Chassis {
            damage: DamageState::Intact,
            piece: ChassisPiece::SideLeft
        }));

        let no_wheels = SceneOptions {
            wheels: false,
            shadow: false,
            ..opts
        };
        assert!(!no_wheels.shows(PartKind::Wheel(CarPart::FrontRight)));
        assert!(!no_wheels.shows(PartKind::Shadow {
            wrecked: false,
            front: true
        }));
    }

    #[test]
    fn half_height_is_half_the_z_extent() {
        let v = |z: f32| FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::from_f32(z));
        assert_eq!(
            half_height(&[v(-0.5), v(2.0), v(0.25)]),
            Fixed::from_f32(1.25)
        );
        assert_eq!(half_height(&[]), Fixed::ZERO);
    }

    #[test]
    fn detail_cycles() {
        assert_eq!(Detail::Full.next().next().next(), Detail::Full);
    }
}
