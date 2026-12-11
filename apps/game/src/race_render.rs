// SPDX-License-Identifier: GPL-3.0-or-later
//! What a race shows: the track, the cars, their trails and the views' 3-D, then the HUD.

use anyhow::Result;
use open_pod_formats::AssetVariant;
use open_pod_formats::common::{Mesh, TextureChapter};
use open_pod_formats::track::Track;
use open_pod_frame::ScreenLayout;
use open_pod_hud::TextSize;
use open_pod_menu::Split;
use open_pod_mesh::chrome::ChromeMap;
use open_pod_mesh::coords::from_pod_f32;
use open_pod_mesh::light::{PLAIN_FACTOR, RenderProfile, repair_glow, repair_tint};
use open_pod_mesh::{
    BodyDamage, CarLighting, CarPose, CarRig, Headlight, LightMode, LitPoint, PartKind,
    SceneOptions, SignPlace, SignPlayer, TextureAtlas, TrackScene, VehicleScene, build_lit_mesh,
    build_tinted_mesh, sign_frame, trail_mesh, trail_positions, trail_white,
};
use open_pod_physics::{AnimationPlayer, Car, PLUME_QUADS, RIBBON_QUADS, WHEELS};
use open_pod_render::{
    CarLook, FlareView, GpuScene, GpuSkidMarks, GpuSky, GpuSmoke, GpuTrack, LensFlare, Occluders,
    Viewport,
};
use raylib::prelude::*;

use crate::cheats::Labels;
use crate::frame_stats::{FrameStats, Phase, Scene};
use crate::headlights::Headlights;
use crate::hud::{GameHud, Label};
use crate::look;
use crate::rear_view::RearView;
use crate::session::{PLAYER, Session};

/// What is on screen.
pub(crate) struct Graphics<'a> {
    scene: TrackScene,
    track: GpuTrack,
    sky: GpuSky,
    /// The humans' cars, by human.
    humans: Vec<CarGraphics<'a>>,
    /// The computer drivers' cars, by rival.
    rivals: Vec<CarGraphics<'a>>,
    /// The ghosts' cars, by ghost.
    ghosts: Vec<CarGraphics<'a>>,
    /// The humans' skid marks and smoke, by human.
    trails: Vec<(GpuSkidMarks, GpuSmoke)>,
    /// The tick the skid marks and smoke were last moved for.
    trails_tick: Option<u32>,
    lighting: CarLighting,
    profile: RenderProfile,
    /// The tick and the human whose view the cars were last lit for.
    lit_for: Option<(u32, usize)>,
    /// By human, the sector their view was last drawn from; kept while the car is in none.
    viewed: Vec<Option<usize>>,
    /// How two humans' views share the screen.
    split: Split,
    /// The track animations' playback: per machine, out of the race's lockstep.
    animations: AnimationPlayer,
    /// The time the animations were last advanced to.
    clock_seconds: f32,
    /// By human, their view's wrong-way sign.
    signs: Vec<SignPlayer>,
    /// `RETRO`'s mirror, for one view.
    pub(crate) rear: RearView,
    /// `FOX`'s headlights.
    pub(crate) headlights: Headlights,
}

/// One car on screen: its scene, how its parts sit, and what its vertex light is built from.
struct CarGraphics<'a> {
    scene: GpuScene,
    rig: CarRig,
    meshes: Vec<(PartKind, &'a Mesh)>,
    atlas: TextureAtlas,
    /// `DURAL`'s chrome.
    chrome: Option<ChromeMap>,
}

/// Where a view looks from, in renderer space: the eye and the view direction.
#[derive(Clone, Copy)]
struct Look {
    eye: glam::Vec3,
    forward: glam::Vec3,
}

/// What lights every car of a frame.
#[derive(Clone, Copy)]
struct SceneLight<'a> {
    lighting: &'a CarLighting,
    profile: RenderProfile,
    /// The camera's forward direction.
    view: glam::Vec3,
    /// The headlights burning, by racer.
    headlights: &'a [(usize, Headlight)],
}

impl<'a> CarGraphics<'a> {
    fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        car: &'a open_pod_formats::car::Car,
        profile: RenderProfile,
        look: CarLook,
        chrome: Option<&TextureChapter>,
    ) -> Result<Self> {
        let vehicle = match chrome {
            Some(page) => VehicleScene::from_car_chromed(car, profile, page),
            None => VehicleScene::from_car(car, profile),
        };
        let chrome = ChromeMap::of(&vehicle);
        Ok(Self {
            scene: GpuScene::upload(rl, thread, &vehicle, profile, look)?,
            rig: CarRig::new(car),
            meshes: CarRig::close_meshes(car),
            atlas: vehicle.atlas,
            chrome,
        })
    }

    /// Lights the car as the game does, per vertex where it stands. In a repair zone it is lit flat
    /// in its racer's colour, by `number`: the 3dfx build adds the colour (`repair_glow`), PODMMX
    /// takes its tinted rows (`repair_tint`).
    fn light(
        &mut self,
        scene_light: &SceneLight<'_>,
        car: &Car,
        pose: &CarPose,
        body: BodyDamage,
        number: u8,
    ) {
        let SceneLight {
            lighting,
            profile,
            view,
            headlights,
        } = *scene_light;
        let level = car.damage.pulse.level();
        let (glow, tint) = match (car.damage.repairing, profile) {
            (false, _) => ([0.0; 3], None),
            (true, RenderProfile::Glide) => (repair_glow(level, number), Some([PLAIN_FACTOR; 3])),
            // The software look: unused, as the game renders only in the 3dfx look.
            (true, RenderProfile::Software) => ([0.0; 3], Some(repair_tint(level, number))),
        };
        self.scene.set_glow(glow);
        let mode = if car.in_tunnel {
            LightMode::Tunnel
        } else {
            LightMode::Open
        };
        // The sector the draw loop reads: stored from the rear right wheel's.
        let sources = lighting.sources(car.parts[1].sector);
        // A lamp sits on its car's nose: it lights the others.
        let lamps = |at| -> i32 {
            let others = headlights
                .iter()
                .filter(|(of, _)| racer_number(*of) != number);
            others.map(|(_, lamp)| lamp.index_at(at)).sum()
        };
        // Only the body pieces in their current state are drawn, so only they are lit.
        let shown = SceneOptions {
            body: Some(body),
            ..SceneOptions::default()
        };
        for (kind, mesh) in self.meshes.iter().filter(|(kind, _)| shown.shows(*kind)) {
            let transform = self.rig.transform(*kind, pose);
            let lit = match tint {
                Some(factors) => build_tinted_mesh(mesh, &self.atlas, profile, factors),
                None => build_lit_mesh(mesh, &self.atlas, profile, |corner| {
                    let point = LitPoint {
                        position: transform.transform_point3(corner.position),
                        normal: transform
                            .transform_vector3(corner.normal)
                            .normalize_or_zero(),
                    };
                    lighting.index(mode, &sources, point, view) + lamps(point.position)
                }),
            };
            self.scene.recolor(*kind, &lit.colors);
        }
    }

    /// Draws the car as a ghost: see-through by `opacity`, no shadow.
    fn draw_ghost(&mut self, d3: &mut impl RaylibDraw3D, pose: &CarPose, opacity: u8) {
        let rig = self.rig;
        self.scene.place(|kind| rig.transform(kind, pose));
        let options = SceneOptions {
            body: Some(BodyDamage::default()),
            ..SceneOptions::default()
        };
        self.scene.draw_ghost(d3, &options, opacity);
    }

    fn draw(&mut self, d3: &mut impl RaylibDraw3D, pose: &CarPose, body: BodyDamage, look: Look) {
        let rig = self.rig;
        self.scene.place(|kind| rig.transform(kind, pose));
        let options = SceneOptions {
            shadow: pose.shadow.is_some(),
            body: Some(body),
            ..SceneOptions::default()
        };
        self.map_chrome(&options, pose, look);
        self.scene.draw(d3, &options, open_pod_render::Fill::Solid);
    }

    /// `DURAL`'s chrome for this view: each shown chromed part's textured corners on the chrome
    /// page, as the view's reflection off them falls.
    fn map_chrome(&mut self, options: &SceneOptions, pose: &CarPose, look: Look) {
        let Some(chrome) = &self.chrome else {
            return;
        };
        let rig = self.rig;
        let view = (look.eye, look.forward);
        let mapped = chrome.map(
            &self.atlas,
            |kind| options.shows(kind),
            |kind| rig.transform(kind, pose),
            view,
        );
        for (kind, uvs) in mapped {
            self.scene.set_uvs(kind, &uvs);
        }
    }
}

/// The chrome file of a car's pages: `.CH4` for 128 texels, else `.CH3`.
pub(crate) fn chrome_variant(car: &open_pod_formats::car::Car) -> AssetVariant {
    match car.models.textures.as_ref().map(|t| t.page_size) {
        Some(size) if size == AssetVariant::Voodoo.object_page_size() => AssetVariant::Voodoo,
        _ => AssetVariant::Software,
    }
}

/// A ghost fades as the camera comes near: 30 at the camera, 255 from 35 away.
fn ghost_opacity(distance: f32) -> u8 {
    const FADE: f32 = 35.0;
    const NEAREST: f32 = 30.0;
    const RANGE: f32 = 225.0;
    if distance > FADE {
        u8::MAX
    } else {
        (distance / FADE * RANGE + NEAREST) as u8
    }
}

impl<'a> Graphics<'a> {
    /// Builds and uploads the track and the cars in the style's look: the humans' first.
    pub(crate) fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        track: &Track,
        cars: Cars<'_, 'a>,
        split: Split,
        style: open_pod_menu::Style,
    ) -> Result<Self> {
        let profile = look::profile(style);
        let scene = TrackScene::from_track(track, profile);
        let mut gpu_track = GpuTrack::upload(rl, thread, &scene, profile)?;
        gpu_track.set_view(open_pod_render::TrackView::Game);
        let sky = GpuSky::upload(rl, thread, &scene.sky, profile, look::sky_style(style))?;
        // The first car may be chromed: player 1's.
        let mut upload = |cars: &[&'a open_pod_formats::car::Car], look, first: Option<_>| {
            cars.iter()
                .enumerate()
                .map(|(k, car)| {
                    let chrome = first.filter(|_| k == PLAYER);
                    CarGraphics::upload(rl, thread, car, profile, look, chrome)
                })
                .collect::<Result<Vec<_>>>()
        };
        let humans = upload(cars.humans, CarLook::Solid, cars.chrome)?;
        let rivals = upload(cars.rivals, CarLook::Solid, None)?;
        let ghosts = upload(cars.ghosts, CarLook::Ghost, None)?;
        let trails = humans
            .iter()
            .map(|_| {
                Ok((
                    GpuSkidMarks::upload(rl, thread, &trail_mesh(RIBBON_QUADS * WHEELS))?,
                    GpuSmoke::upload(rl, thread, &trail_mesh(PLUME_QUADS * WHEELS))?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            viewed: vec![None; humans.len()],
            signs: vec![SignPlayer::default(); humans.len()],
            rear: RearView::default(),
            headlights: Headlights::new(cars.humans.iter().chain(cars.rivals).copied()),
            humans,
            rivals,
            ghosts,
            scene,
            track: gpu_track,
            sky,
            trails,
            trails_tick: None,
            lighting: CarLighting::new(track),
            profile,
            lit_for: None,
            split,
            animations: AnimationPlayer::new(track),
            clock_seconds: 0.0,
        })
    }

    /// Lights the cars for the newest tick, seen by `human`: the game does it per vertex as they
    /// move, for each view. The light of a tick is drawn until the next, which is too small a
    /// step to blend.
    fn light_cars(&mut self, session: &Session, human: usize) {
        if self.lit_for == Some((session.ticks, human)) {
            return;
        }
        self.lit_for = Some((session.ticks, human));
        let headlights = self.headlights.burning(session.latest_poses());
        let light = SceneLight {
            headlights: &headlights,
            lighting: &self.lighting,
            profile: self.profile,
            view: from_pod_f32(session.latest_view_forward(human)),
        };
        for (human, graphics) in self.humans.iter_mut().enumerate() {
            graphics.light(
                &light,
                &session.cars[human],
                &session.latest_car_pose(human),
                session.body_damage(human),
                racer_number(human),
            );
        }
        let first_rival = session.humans.len();
        for (k, ((graphics, (pose, body)), car)) in self
            .rivals
            .iter_mut()
            .zip(session.latest_rival_poses())
            .zip(&session.cars[first_rival..])
            .enumerate()
        {
            let number = racer_number(first_rival + k);
            graphics.light(&light, car, &pose, body, number);
        }
        for (graphics, ghost) in self.ghosts.iter_mut().zip(&session.ghosts.cars) {
            let pose = ghost.latest_pose();
            graphics.light(
                &light,
                ghost.car(),
                &pose,
                BodyDamage::default(),
                racer_number(PLAYER),
            );
        }
    }

    /// Moves the humans' skid marks and smoke to the state of the session's tick.
    pub(crate) fn update_trails(&mut self, session: &Session) {
        if self.trails_tick == Some(session.ticks) {
            return;
        }
        self.trails_tick = Some(session.ticks);

        for (human, (skid_marks, smoke)) in self.trails.iter_mut().enumerate() {
            let marks = session.skid_mark_quads(human).iter().copied();
            skid_marks.set_positions(&trail_positions(marks));

            let quads = session.smoke_quads(human);
            let positions = trail_positions(quads.iter().map(|quad| quad.map(|(at, _)| at)));
            let colors = trail_white(quads.iter().map(|quad| quad.map(|(_, alpha)| alpha)));
            smoke.update(&positions, &colors);
        }
    }

    /// Draws a frame at the current blend of the last two ticks: each human's view, then the HUD.
    /// Moves the scene to `seconds`; the time since the last frame. Only the viewed sectors and
    /// those they see are drawn, and only their animations run.
    fn animate(&mut self, session: &Session, seconds: f32) -> f32 {
        for (viewed, &human) in self.viewed.iter_mut().zip(&session.views) {
            *viewed = session.viewed_sector(human).or(*viewed);
        }
        let (scene, viewed) = (&self.scene, &self.viewed);
        let seen_by = |v: Option<usize>, s| v.is_none_or(|v| scene.draws(v, s));
        let dt = seconds - self.clock_seconds;
        (self.animations).advance(dt, |s| viewed.iter().any(|&v| seen_by(v, s)));
        self.clock_seconds = seconds;
        let animations = &self.animations;
        (self.track).animate(&self.scene, |k| animations.shown(k), seconds);
        let sectors = session.object_sectors();
        for (k, at) in session.object_transforms().enumerate() {
            self.track
                .place_object(k, at, sectors.get(k).copied().flatten());
        }
        dt
    }

    pub(crate) fn draw(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        session: &Session,
        seconds: f32,
        overlays: Overlays<'_>,
        stats: &mut FrameStats,
    ) {
        let Overlays { hud, labels } = overlays;
        stats.mark(Scene::Race, Phase::Update);
        let screen = (rl.get_screen_width(), rl.get_screen_height());
        let layout = ScreenLayout::of(session.views.len(), self.split);
        let viewports = open_pod_render::views(layout, screen);

        let dt = self.animate(session, seconds);
        let headlights = self.headlights.burning(session.shown_poses().into_iter());
        let lamps: Vec<Headlight> = headlights.into_iter().map(|(_, lamp)| lamp).collect();
        self.track.set_headlights(&lamps);

        let fov = open_pod_render::game_fov_degrees(self.profile);
        // The sign stands for a view of the screen's height or half of it.
        let place = match (session.views.len(), self.split) {
            (1, _) | (_, Split::Vertical) => SignPlace::Alone,
            (_, Split::Horizontal) => SignPlace::Split,
        };
        let timing = self.scene.wrong_way.as_ref().map(|sign| sign.timing);
        let signs = &mut self.signs;
        let shots: Vec<Shot> = viewports
            .iter()
            .zip(&session.views)
            .enumerate()
            .map(|(k, (&viewport, &human))| {
                let view = session.view(human);
                let eye = from_pod_f32(view.pos.to_array());
                let forward = from_pod_f32(view.forward.to_array());
                let axes = [view.right, view.up, view.forward].map(|v| from_pod_f32(v.to_array()));
                let sign = timing
                    .and_then(|t| signs[k].frame(t, session.heading(human), dt))
                    .map(|frame| (place, (sign_frame(eye, axes, place), frame)));
                let camera = Camera3D::perspective(
                    open_pod_render::convert::vec3(eye),
                    open_pod_render::convert::vec3(eye + forward),
                    open_pod_render::convert::vec3(from_pod_f32(view.up.to_array())),
                    viewport.fov_degrees(fov, screen.1),
                );
                let flare = LensFlare::find(
                    rl,
                    FlareView {
                        camera,
                        size: viewport.size(),
                        forward,
                    },
                    &self.scene,
                    &self.sky,
                    self.profile,
                    Occluders::Track,
                );
                let own_car = if session.shows_car(human) {
                    OwnCar::Shown
                } else {
                    OwnCar::Hidden
                };
                Shot {
                    viewport,
                    frustum: Frustum::View,
                    camera,
                    eye,
                    position: view.pos,
                    own_car,
                    flare,
                    sign,
                }
            })
            .collect();
        let rear = self.rear_shot(session, screen, fov);
        let names = match labels {
            Labels::On if shots.len() == 1 => label_points(rl, session, &shots[0]),
            _ => Vec::new(),
        };

        let clear = open_pod_render::convert::color(self.scene.sky.clear);
        let mut d = rl.begin_drawing(thread);
        d.clear_background(clear);
        for (k, (shot, &human)) in shots.iter().zip(&session.views).enumerate() {
            // Cars and objects in this view's light (their highlight follows its camera).
            self.light_cars(session, human);
            let forward = from_pod_f32(session.latest_view_forward(human));
            self.track.relight(&self.scene, forward);
            self.draw_view(
                &mut d,
                session,
                Viewer { human, view: k },
                shot,
                screen,
                seconds,
            );
        }
        if let Some((frame, shot)) = &rear {
            d.draw_rectangle(frame.x, frame.y, frame.width, frame.height, Color::BLACK);
            self.draw_view(
                &mut d,
                session,
                Viewer {
                    human: session.views[0],
                    view: 0,
                },
                shot,
                screen,
                seconds,
            );
        }
        hud.draw(&mut d, &viewports, session, &names);
        stats.mark(Scene::Race, Phase::Draw);
    }

    /// `RETRO`'s mirror with one view: the whole screen's picture squeezed into its box, the car
    /// hidden as on the bonnet; with the box's frame.
    fn rear_shot(
        &self,
        session: &Session,
        screen: (i32, i32),
        fov: f32,
    ) -> Option<(Viewport, Shot)> {
        let mirror = (session.views.len() == 1)
            .then(|| self.rear.mirror(screen))
            .flatten()?;
        let view = session.rear_view(session.views[0]);
        let eye = from_pod_f32(view.pos.to_array());
        let forward = from_pod_f32(view.forward.to_array());
        let camera = Camera3D::perspective(
            open_pod_render::convert::vec3(eye),
            open_pod_render::convert::vec3(eye + forward),
            open_pod_render::convert::vec3(from_pod_f32(view.up.to_array())),
            fov,
        );
        let shot = Shot {
            viewport: mirror.view,
            frustum: Frustum::Squeezed(screen.0 as f32 / screen.1.max(1) as f32),
            camera,
            eye,
            position: view.pos,
            own_car: OwnCar::Hidden,
            flare: None,
            sign: None,
        };
        Some((mirror.frame, shot))
    }

    /// One human's view, the `view`th: the world, then the flare over it.
    fn draw_view(
        &mut self,
        d: &mut RaylibDrawHandle<'_>,
        session: &Session,
        follow: Viewer,
        shot: &Shot,
        screen: (i32, i32),
        seconds: f32,
    ) {
        let Viewer { human, view } = follow;
        let (scene, viewed) = (&self.scene, self.viewed[view]);
        let drawn = |s| viewed.is_none_or(|v| scene.draws(v, s));
        let camera = shot.camera;
        let look = Look {
            eye: shot.eye,
            forward: glam::Vec3::new(
                camera.target.x - camera.position.x,
                camera.target.y - camera.position.y,
                camera.target.z - camera.position.z,
            )
            .normalize_or_zero(),
        };
        {
            let mut d3 = d.begin_mode3D(shot.camera);
            match shot.frustum {
                Frustum::View => shot.viewport.project(&shot.camera, screen.1),
                Frustum::Squeezed(aspect) => {
                    shot.viewport
                        .project_squeezed(&shot.camera, aspect, screen.1);
                }
            }
            self.sky.draw(&mut d3, shot.eye, seconds);
            self.track
                .draw(&mut d3, |_| true, drawn, open_pod_render::Fill::Solid);
            for (skid_marks, _) in &mut self.trails {
                skid_marks.draw(&mut d3);
            }
            // A bonnet camera hides the car it watches.
            let hidden = (shot.own_car == OwnCar::Hidden).then(|| session.watched(human));
            for (car, graphics) in self.humans.iter_mut().enumerate() {
                if Some(car) != hidden {
                    graphics.draw(
                        &mut d3,
                        &session.car_pose(car),
                        session.body_damage(car),
                        look,
                    );
                }
            }
            let first_rival = session.humans.len();
            for (k, (graphics, (pose, body))) in self
                .rivals
                .iter_mut()
                .zip(session.rival_poses())
                .enumerate()
            {
                if Some(first_rival + k) != hidden {
                    graphics.draw(&mut d3, &pose, body, look);
                }
            }
            for (graphics, pose) in self.ghosts.iter_mut().zip(session.ghost_poses()) {
                let near = glam::Vec3::from(pose.chassis).distance(shot.position);
                graphics.draw_ghost(&mut d3, &pose, ghost_opacity(near));
            }
            for (_, smoke) in &mut self.trails {
                smoke.draw(&mut d3);
            }
            if let Some((place, sign)) = shot.sign {
                self.track.draw_wrong_way(&mut d3, &self.scene, place, sign);
            }
        }
        Viewport::restore(screen);
        if let Some(flare) = &shot.flare {
            let at = shot.viewport;
            let mut clipped = d.begin_scissor_mode(at.x, at.y, at.width, at.height);
            let mut d2 = clipped.begin_mode2D(at.camera_2d());
            flare.draw(&mut d2, &mut self.sky);
        }
    }
}

/// What a frame draws over the views.
pub(crate) struct Overlays<'h> {
    pub(crate) hud: &'h mut GameHud,
    pub(crate) labels: Labels,
}

/// A view and the human it follows.
#[derive(Clone, Copy)]
struct Viewer {
    human: usize,
    /// Its place among the views.
    view: usize,
}

/// How a view's picture fills it.
#[derive(Clone, Copy, PartialEq)]
enum Frustum {
    /// Square pixels.
    View,
    /// A view of this width over height squeezed in.
    Squeezed(f32),
}

/// Whether a view shows the car it follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnCar {
    Shown,
    Hidden,
}

/// Beyond this depth a label is half size (the cars' detail drops at 70).
const LABEL_HALF_DEPTH: f32 = 70.0;

/// Nearer than this, no label (`z > 1.0`).
const LABEL_NEAREST: f32 = 1.0;

/// `LABEL`'s names: every other racer in front of the camera, at its chassis' place on the screen.
fn label_points<'s>(rl: &RaylibHandle, session: &'s Session, shot: &Shot) -> Vec<Label<'s>> {
    let viewer = session.views[0];
    let view = session.view(viewer);
    let (width, height) = shot.viewport.size();
    session
        .others(viewer)
        .into_iter()
        .filter_map(|(name, place)| {
            let depth = (place - view.pos).dot(view.forward);
            if depth <= LABEL_NEAREST {
                return None;
            }
            let at = open_pod_render::convert::vec3(from_pod_f32(place.to_array()));
            let point = rl.get_world_to_screen_ex(at, shot.camera, width, height);
            let size = if depth > LABEL_HALF_DEPTH {
                TextSize::Half
            } else {
                TextSize::Full
            };
            Some(Label {
                name,
                at: (point.x, point.y),
                size,
            })
        })
        .collect()
}

/// A view as this frame draws it.
struct Shot {
    viewport: Viewport,
    frustum: Frustum,
    camera: Camera3D,
    /// The camera's place, in raylib axes and in POD axes.
    eye: glam::Vec3,
    position: glam::Vec3,
    own_car: OwnCar,
    flare: Option<LensFlare>,
    /// The wrong-way sign's place, its transform there and its frame, if shown.
    sign: Option<(SignPlace, (glam::Mat4, usize))>,
}

/// The cars a race shows, by kind.
#[derive(Clone, Copy)]
pub(crate) struct Cars<'s, 'a> {
    pub(crate) humans: &'s [&'a open_pod_formats::car::Car],
    pub(crate) rivals: &'s [&'a open_pod_formats::car::Car],
    pub(crate) ghosts: &'s [&'a open_pod_formats::car::Car],
    /// The chrome page, when `DURAL` chromed player 1's car.
    pub(crate) chrome: Option<&'s TextureChapter>,
}

/// A racer's number, 1 up: its colour on the HUD and in a repair zone.
fn racer_number(racer: usize) -> u8 {
    racer as u8 + 1
}
