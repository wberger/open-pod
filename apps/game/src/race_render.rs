// SPDX-License-Identifier: GPL-3.0-or-later
//! What a race shows: the track, the cars, their trails and the views' 3-D, then the HUD.

use anyhow::Result;
use open_pod_formats::AssetVariant;
use open_pod_formats::common::TextureChapter;
use open_pod_formats::track::Track;
use open_pod_frame::ScreenLayout;
use open_pod_hud::TextSize;
use open_pod_menu::Split;
use open_pod_mesh::chrome::ChromeMap;
use open_pod_mesh::coords::from_pod_f32;
use open_pod_mesh::light::{PLAIN_FACTOR, RenderProfile, repair_emissive, repair_tint};
use open_pod_mesh::{
    BodyDamage, CarLighting, CarPose, CarRig, Headlight, LayerKind, LightMode, LitVertex, PartKind,
    SceneOptions, SignPlace, SignPlayer, TextureAtlas, TrackScene, VehicleScene,
    build_lit_vertices, sign_frame, trail_mesh, trail_positions, trail_white,
};
use open_pod_physics::{
    AnimationPlayer, Car, PLUME_QUADS, RIBBON_QUADS, SkidMarks, TyreSmoke, WHEELS,
};
use open_pod_render::{
    CarLight, CarLook, ClipPlanes, Culling, FlareView, Frustum, GpuScene, GpuSkidMarks, GpuSky,
    GpuSmoke, GpuTrack, LensFlare, Occluders, PartLight, RenderTarget, SpecularView, Viewport,
};
use raylib::prelude::*;

use crate::cheats::Labels;
use crate::frame_stats::{FrameStats, Phase, Scene};
use crate::headlights::Headlights;
use crate::hud::{GameHud, Label};
use crate::look;
use crate::rear_view::RearView;
use crate::session::{PLAYER, Session};
use crate::trails::{VisibleTrails, mark_quads, refresh_cache, smoke_quads};

/// A car's skid marks and smoke on the GPU, with what was last uploaded.
struct GpuTrails {
    skid_marks: GpuSkidMarks,
    smoke: GpuSmoke,
    uploaded: (Option<SkidMarks>, Option<TyreSmoke>),
}

impl GpuTrails {
    fn new(rl: &mut RaylibHandle, thread: &RaylibThread) -> Result<Self> {
        Ok(Self {
            skid_marks: GpuSkidMarks::upload(rl, thread, &trail_mesh(RIBBON_QUADS * WHEELS))?,
            smoke: GpuSmoke::upload(rl, thread, &trail_mesh(PLUME_QUADS * WHEELS))?,
            uploaded: (None, None),
        })
    }

    /// Uploads `trails` when they changed: comparing is far cheaper than converting, and most
    /// marks lie still. What shows nothing is not drawn and needs none.
    fn update(&mut self, trails: VisibleTrails<'_>) {
        let (marks, smoke) = &mut self.uploaded;
        if refresh_cache(marks, trails.marks)
            && let Some(marks) = marks
        {
            self.skid_marks
                .set_positions(&trail_positions(mark_quads(marks)));
        }

        if refresh_cache(smoke, trails.smoke)
            && let Some(smoke) = smoke
        {
            let positions = smoke_quads(smoke).map(|quad| quad.map(|(at, _)| at));
            let colors = smoke_quads(smoke).map(|quad| quad.map(|(_, alpha)| alpha));
            let (positions, colors) = (trail_positions(positions), trail_white(colors));
            self.smoke.update(&positions, &colors);
        }
    }

    fn draw_marks(&self, d: &mut impl RaylibDraw3D) {
        if self.uploaded.0.is_some() {
            self.skid_marks.draw(d);
        }
    }

    fn draw_smoke(&self, d: &mut impl RaylibDraw3D) {
        if self.uploaded.1.is_some() {
            self.smoke.draw(d);
        }
    }
}

/// What is on screen.
pub(crate) struct RaceRenderer {
    scene: TrackScene,
    track: GpuTrack,
    sky: GpuSky,
    /// The humans' cars, by human.
    humans: Vec<CarGraphics>,
    /// The computer drivers' cars, by rival.
    rivals: Vec<CarGraphics>,
    /// The ghosts' cars, by ghost.
    ghosts: Vec<CarGraphics>,
    /// The cars' skid marks and smoke, by racer.
    trails: Vec<GpuTrails>,
    /// The tick they were last moved for.
    trails_tick: Option<u32>,
    lighting: CarLighting,
    profile: RenderProfile,
    /// By view, the sector it was last drawn from; kept while the car is in none.
    viewed: Vec<Option<usize>>,
    /// How two humans' views share the screen.
    split: Split,
    /// The track animations' playback: per machine, out of the race's lockstep.
    animations: AnimationPlayer,
    /// The time the animations were last advanced to.
    clock_seconds: f32,
    /// By view, its wrong-way sign.
    signs: Vec<SignPlayer>,
    /// `RETRO`'s mirror, for one view.
    pub(crate) rear: RearView,
    /// `FOX`'s headlights.
    pub(crate) headlights: Headlights,
    /// The views' picture, copied to the window under the HUD.
    target: Option<RenderTarget>,
}

/// One car on screen: its scene, lit by the light shader, and how its parts sit.
struct CarGraphics {
    scene: GpuScene,
    rig: CarRig,
    atlas: TextureAtlas,
    /// `DURAL`'s chrome.
    chrome: Option<ChromeMap>,
}

/// Where a view looks from, in renderer space: the eye and the view direction; its frustum.
#[derive(Clone, Copy)]
struct ViewParams {
    eye: glam::Vec3,
    forward: glam::Vec3,
    frustum: Frustum,
}

/// What lights every car of a frame.
#[derive(Clone, Copy)]
struct LightingContext<'a> {
    lighting: &'a CarLighting,
    profile: RenderProfile,
    /// The headlights burning, by racer.
    headlights: &'a [(usize, Headlight)],
}

impl CarGraphics {
    fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        car: &open_pod_formats::car::Car,
        profile: RenderProfile,
        look: CarLook,
        chrome: Option<&TextureChapter>,
    ) -> Result<Self> {
        let vehicle = match chrome {
            Some(page) => VehicleScene::from_car_chromed(car, profile, page),
            None => VehicleScene::from_car(car, profile),
        };
        let chrome = ChromeMap::of(&vehicle);
        // The light shader lights the body pieces and wheels; the shadows keep their colour.
        let vertices: Vec<(PartKind, Vec<LitVertex>)> = (CarRig::close_meshes(car).into_iter())
            .map(|(kind, mesh)| (kind, build_lit_vertices(mesh, &vehicle.atlas, profile)))
            .collect();
        let light = PartLight::Shader(&vertices);
        Ok(Self {
            scene: GpuScene::upload(rl, thread, &vehicle, (profile, look), light)?,
            rig: CarRig::new(car),
            atlas: vehicle.atlas,
            chrome,
        })
    }

    /// Lights the car as the game does, per vertex where it stands, for its next draws. In a
    /// repair zone it is lit flat in its racer's colour, by `number`: the 3dfx build adds the
    /// colour (`repair_emissive`), PODMMX takes its tinted rows (`repair_tint`).
    fn light(&mut self, context: &LightingContext<'_>, car: &Car, number: u8) {
        let LightingContext {
            lighting,
            profile,
            headlights,
        } = *context;
        let level = car.damage.pulse.level();
        let (emissive, tint) = match (car.damage.repairing, profile) {
            (false, _) => ([0.0; 3], None),
            (true, RenderProfile::Glide) => {
                (repair_emissive(level, number), Some([PLAIN_FACTOR; 3]))
            }
            // The software look: unused, as the game renders only in the 3dfx look.
            (true, RenderProfile::Software) => ([0.0; 3], Some(repair_tint(level, number))),
        };
        self.scene.set_emissive(emissive);
        let mode = if car.in_tunnel {
            LightMode::Tunnel
        } else {
            LightMode::Open
        };
        // The sector the draw loop reads: stored from the rear right wheel's.
        let sources = lighting.sources(car.parts[1].sector);
        // A lamp sits on its car's nose: it lights the others.
        let lamps: Vec<Headlight> = (headlights.iter())
            .filter(|(of, _)| racer_number(*of) != number)
            .map(|&(_, lamp)| lamp)
            .collect();
        self.scene.set_light(&CarLight {
            lighting,
            mode,
            sources: &sources,
            lamps: &lamps,
            tint,
        });
    }

    /// Moves the car's parts to `pose`, then through `reflection`; the identity for the car itself.
    fn place(&mut self, pose: &CarPose, reflection: glam::Mat4) {
        let rig = self.rig;
        self.scene
            .place(|kind| reflection * rig.transform(kind, pose));
        self.scene.set_wheels(&rig.wheel_matrices(pose));
    }

    /// Draws the car as a ghost: alpha-blended by `opacity`, no shadow.
    fn draw_ghost(
        &mut self,
        d3: &mut impl RaylibDraw3D,
        pose: &CarPose,
        opacity: u8,
        params: ViewParams,
    ) {
        self.place(pose, glam::Mat4::IDENTITY);
        let options = SceneOptions {
            body: Some(BodyDamage::default()),
            ..SceneOptions::default()
        };
        let culling = Culling::Frustum(&params.frustum);
        self.scene.draw_ghost(d3, &options, opacity, culling);
    }

    fn draw(
        &mut self,
        d3: &mut impl RaylibDraw3D,
        pose: &CarPose,
        body: BodyDamage,
        params: ViewParams,
    ) {
        self.place(pose, glam::Mat4::IDENTITY);
        let options = car_options(pose, body);
        self.map_chrome(&options, pose, glam::Mat4::IDENTITY, params);
        let culling = Culling::Frustum(&params.frustum);
        (self.scene).draw(d3, &options, open_pod_render::FillMode::Solid, culling);
    }

    /// Draws the car as a mirror plane reflects it, no shadow. In full detail: the original
    /// takes the car's simpler model, which the port shows nowhere in a race.
    fn draw_reflected(
        &mut self,
        d3: &mut impl RaylibDraw3D,
        pose: &CarPose,
        body: BodyDamage,
        reflection: glam::Mat4,
        params: ViewParams,
    ) {
        self.place(pose, reflection);
        let options = car_options(pose, body);
        self.map_chrome(&options, pose, reflection, params);
        let culling = Culling::Frustum(&params.frustum);
        self.scene.draw_reflected(d3, &options, culling);
    }

    /// `DURAL`'s chrome for this view: each shown chromed part's textured vertices on the chrome
    /// page, as the view's reflection off them falls.
    fn map_chrome(
        &mut self,
        options: &SceneOptions,
        pose: &CarPose,
        reflection: glam::Mat4,
        params: ViewParams,
    ) {
        let Some(chrome) = &self.chrome else {
            return;
        };
        let rig = self.rig;
        let view = (params.eye, params.forward);
        let mapped = chrome.map(
            &self.atlas,
            |kind| options.shows(kind),
            |kind| reflection * rig.transform(kind, pose),
            view,
        );
        for (kind, uvs) in mapped {
            self.scene.set_uvs(kind, &uvs);
        }
    }
}

/// The parts of a car shown at `pose`: with its damage, and its shadow if a face lies below.
fn car_options(pose: &CarPose, body: BodyDamage) -> SceneOptions {
    SceneOptions {
        shadow: pose.shadow.is_some(),
        body: Some(body),
        ..SceneOptions::default()
    }
}

/// The chrome file of a car's pages: `.CH4` for 128 texels, else `.CH3`.
pub(crate) fn chrome_variant(car: &open_pod_formats::car::Car) -> AssetVariant {
    match car.models.textures.as_ref().map(|t| t.page_size) {
        Some(size) if size == AssetVariant::Voodoo.object_page_size() => AssetVariant::Voodoo,
        _ => AssetVariant::Software,
    }
}

/// The near clip plane: raylib's 0.01 leaves a 24-bit depth buffer some 20 units coarse at 1800,
/// where the furthest visible sectors end; 0.1, some 2. The original's 1.305 cuts walls the chase camera
/// passes.
const NEAR_PLANE: f64 = 0.1;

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

impl RaceRenderer {
    /// Builds and uploads the track and the cars in the style's look: the humans' first.
    pub(crate) fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        track: &Track,
        cars: Cars<'_, '_>,
        split: Split,
        style: open_pod_menu::Style,
    ) -> Result<Self> {
        let profile = look::profile(style);
        let scene = TrackScene::from_track(track, profile);
        let mut gpu_track = GpuTrack::upload(rl, thread, &scene, profile)?;
        gpu_track.set_view(open_pod_render::TrackView::Game);
        let sky = GpuSky::upload(rl, thread, &scene.sky, profile, look::sky_style(style))?;
        // The first car may be chromed: player 1's.
        let mut upload = |cars: &[&open_pod_formats::car::Car], look, first: Option<_>| {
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
        let trails = (0..humans.len() + rivals.len())
            .map(|_| GpuTrails::new(rl, thread))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            viewed: Vec::new(),
            signs: Vec::new(),
            rear: RearView::default(),
            headlights: Headlights::new(cars.humans.iter().chain(cars.rivals).copied()),
            target: None,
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
            split,
            animations: AnimationPlayer::new(track),
            clock_seconds: 0.0,
        })
    }

    /// Lights the cars for this frame, as they are drawn, with the `headlights` burning.
    fn light_cars(&mut self, session: &Session, headlights: &[(usize, Headlight)]) {
        let light = LightingContext {
            headlights,
            lighting: &self.lighting,
            profile: self.profile,
        };
        let first_rival = session.humans.len();
        for (racer, (graphics, car)) in self.humans.iter_mut().zip(&session.cars).enumerate() {
            graphics.light(&light, car, racer_number(racer));
        }
        let rivals = self.rivals.iter_mut().zip(&session.cars[first_rival..]);
        for (k, (graphics, car)) in rivals.enumerate() {
            graphics.light(&light, car, racer_number(first_rival + k));
        }
        for (graphics, ghost) in self.ghosts.iter_mut().zip(&session.ghosts.cars) {
            graphics.light(&light, ghost.car(), racer_number(PLAYER));
        }
    }

    /// The cars' highlight for a camera looking along `forward`, for the next draws.
    fn view_cars(&mut self, forward: glam::Vec3) {
        let cars = self
            .humans
            .iter_mut()
            .chain(&mut self.rivals)
            .chain(&mut self.ghosts);
        for graphics in cars {
            graphics.scene.set_view(SpecularView::Along(forward));
        }
    }

    /// Moves the cars' skid marks and smoke to the state of the session's tick.
    pub(crate) fn update_trails(&mut self, session: &Session) {
        if self.trails_tick == Some(session.ticks) {
            return;
        }
        self.trails_tick = Some(session.ticks);

        for (trails, shown) in self.trails.iter_mut().zip(session.trails()) {
            trails.update(shown);
        }
    }

    /// Draws a frame at the current blend of the last two ticks: each human's view, then the HUD.
    /// Moves the scene to `seconds`; the time since the last frame. Only the viewed sectors and
    /// those they see are drawn, and only their animations run.
    fn animate(&mut self, session: &Session, seconds: f32) -> f32 {
        // One of each per view: the demo's views watch no human's car.
        let views = session.viewers.len();
        self.viewed.resize(views, None);
        self.signs.resize(views, SignPlayer::default());
        for (view, viewed) in self.viewed.iter_mut().enumerate() {
            *viewed = session.viewed_sector(view).or(*viewed);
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
        // The views in the render target's pixels; the HUD in the window's, over the picture.
        let window = (rl.get_screen_width(), rl.get_screen_height());
        let render = crate::display::render_size(window);
        let target = match RenderTarget::sized(self.target.take(), rl, thread, render) {
            Ok(target) => Some(target),
            Err(error) => {
                log::warn!("render target: {error}");
                None
            }
        };
        // Without a render target, the views go straight to the window.
        let screen = target.as_ref().map_or(window, RenderTarget::size);
        let area = open_pod_render::picture_area(screen, window);
        let layout = ScreenLayout::of(session.viewers.len(), self.split);
        let viewports = open_pod_render::views(layout, screen);
        let hud_viewports: Vec<Viewport> =
            (open_pod_render::views(layout, (area.width, area.height)))
                .into_iter()
                .map(|view| Viewport {
                    x: view.x + area.x,
                    y: view.y + area.y,
                    ..view
                })
                .collect();

        let dt = self.animate(session, seconds);
        let headlights = self.headlights.burning(session.shown_poses().into_iter());
        let lamps: Vec<Headlight> = headlights.iter().map(|&(_, lamp)| lamp).collect();
        self.track.set_headlights(&lamps);
        self.light_cars(session, &headlights);

        let fov = open_pod_render::game_fov_degrees(self.profile);
        let shots: Vec<Shot> = (viewports.iter().enumerate())
            .map(|(k, &viewport)| self.view_shot(rl, session, k, viewport, screen.1, dt))
            .collect();
        let rear = self.rear_shot(session, screen, fov);
        let names = match labels {
            Labels::On if shots.len() == 1 => {
                let scale = area.width as f32 / screen.0.max(1) as f32;
                label_points(rl, session, &shots[0], scale)
            }
            _ => Vec::new(),
        };

        let clear = open_pod_render::convert::color(self.scene.sky.clear);
        let mut d = rl.begin_drawing(thread);
        if let Some(target) = &target {
            target.begin();
        }
        d.clear_background(clear);
        for (k, shot) in shots.iter().enumerate() {
            // Cars and objects in this view's light (their highlight follows its camera).
            let forward = camera_forward(&shot.camera);
            self.view_cars(forward);
            self.track.set_object_view(SpecularView::Along(forward));
            self.draw_view(&mut d, session, k, shot, screen, seconds);
        }
        if let Some((frame, shot)) = &rear {
            // The box: black, and its depth cleared, so the views' depth does not hide the
            // mirror's picture (a scissored clear).
            d.begin_scissor_mode(frame.x, frame.y, frame.width, frame.height)
                .clear_background(Color::BLACK);
            self.draw_view(&mut d, session, 0, shot, screen, seconds);
        }
        if let Some(target) = &target {
            target.end();
            d.clear_background(Color::BLACK);
            target.present(&mut d, area);
        }
        self.target = target;
        hud.draw(&mut d, &hud_viewports, session, &names);
        stats.mark(Scene::Race, Phase::Draw);
    }

    /// A view's shot: its camera, lens flare, wrong-way sign and whether its own car shows.
    fn view_shot(
        &mut self,
        rl: &mut RaylibHandle,
        session: &Session,
        k: usize,
        viewport: Viewport,
        screen_height: i32,
        dt: f32,
    ) -> Shot {
        let fov = open_pod_render::game_fov_degrees(self.profile);
        // The sign stands for a view of the screen's height or half of it.
        let place = match (session.viewers.len(), self.split) {
            (1, _) | (_, Split::Vertical) => SignPlace::Alone,
            (_, Split::Horizontal) => SignPlace::Split,
        };
        let timing = self.scene.wrong_way.as_ref().map(|sign| sign.timing);
        let view = session.view(k);
        let eye = from_pod_f32(view.pos.to_array());
        let forward = from_pod_f32(view.forward.to_array());
        let axes = [view.right, view.up, view.forward].map(|v| from_pod_f32(v.to_array()));
        let sign = timing
            .and_then(|t| self.signs[k].frame(t, session.heading(k), dt))
            .map(|frame| (place, (sign_frame(eye, axes, place), frame)));
        let camera = Camera3D::perspective(
            open_pod_render::convert::vec3(eye),
            open_pod_render::convert::vec3(eye + forward),
            open_pod_render::convert::vec3(from_pod_f32(view.up.to_array())),
            viewport.fov_degrees(fov, screen_height),
        );
        // Only what this view draws hides the sun; all of it before a sector is known.
        let occluders =
            (self.viewed.get(k).copied().flatten()).map_or(Occluders::Track, Occluders::SeenFrom);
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
            occluders,
        );
        let own_car = if session.shows_car(k) {
            OwnCar::Shown
        } else {
            OwnCar::Hidden
        };
        Shot {
            viewport,
            projection: Projection::View,
            camera,
            eye,
            position: view.pos,
            own_car,
            flare,
            sign,
        }
    }

    /// `RETRO`'s mirror with one view: the whole screen's picture squeezed into its box, the car
    /// hidden as on the bonnet; with the box's frame.
    fn rear_shot(
        &self,
        session: &Session,
        screen: (i32, i32),
        fov: f32,
    ) -> Option<(Viewport, Shot)> {
        let mirror = (session.viewers.len() == 1)
            .then(|| self.rear.mirror(screen))
            .flatten()?;
        let view = session.rear_view(0);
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
            projection: Projection::Squeezed(screen.0 as f32 / screen.1.max(1) as f32),
            camera,
            eye,
            position: view.pos,
            own_car: OwnCar::Hidden,
            flare: None,
            sign: None,
        };
        Some((mirror.frame, shot))
    }

    /// The `view`th view: the world, then the flare over it.
    fn draw_view(
        &mut self,
        d: &mut RaylibDrawHandle<'_>,
        session: &Session,
        view: usize,
        shot: &Shot,
        screen: (i32, i32),
        seconds: f32,
    ) {
        let (scene, viewed) = (&self.scene, self.viewed[view]);
        let drawn = |s| viewed.is_none_or(|v| scene.draws(v, s));
        let camera = shot.camera;
        let aspect = match shot.projection {
            Projection::View => shot.viewport.aspect(),
            Projection::Squeezed(aspect) => aspect,
        };
        let params = ViewParams {
            eye: shot.eye,
            forward: camera_forward(&camera),
            frustum: Frustum::new(&camera, aspect),
        };
        {
            let mut d3 = d.begin_mode3D(shot.camera);
            let clip = ClipPlanes {
                near: NEAR_PLANE,
                far: ClipPlanes::raylib().far.max(f64::from(scene.draw_distance)),
            };
            (shot.viewport).project_squeezed(&shot.camera, aspect, screen.1, clip);
            self.sky.draw(&mut d3, shot.eye, seconds);
            self.track.draw(
                &mut d3,
                |kind| kind != LayerKind::Mirror,
                drawn,
                open_pod_render::FillMode::Solid,
                Culling::Frustum(&params.frustum),
            );
            // The cars in the mirror faces: also the one a bonnet camera hides, but no ghosts.
            let poses = (session.humans.iter().enumerate())
                .map(|(car, _)| (session.car_pose(car), session.body_damage(car)))
                .chain(session.rival_poses());
            let cars = self.humans.iter_mut().chain(&mut self.rivals).zip(poses);
            self.track.draw_mirrors(
                &mut d3,
                drawn,
                open_pod_render::FillMode::Solid,
                Culling::Frustum(&params.frustum),
                |d3| {
                    for (graphics, (pose, body)) in cars {
                        let at = from_pod_f32(pose.chassis);
                        for reflection in scene.mirrors.reflections(params.eye, at, drawn) {
                            graphics.draw_reflected(d3, &pose, body, reflection, params);
                        }
                    }
                },
            );
            for trails in &self.trails {
                trails.draw_marks(&mut d3);
            }
            // A bonnet camera hides the car it watches.
            let hidden = (shot.own_car == OwnCar::Hidden).then(|| session.watched(view));
            for (car, graphics) in self.humans.iter_mut().enumerate() {
                if Some(car) != hidden {
                    graphics.draw(
                        &mut d3,
                        &session.car_pose(car),
                        session.body_damage(car),
                        params,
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
                    graphics.draw(&mut d3, &pose, body, params);
                }
            }
            for (graphics, pose) in self.ghosts.iter_mut().zip(session.ghost_poses()) {
                let near = glam::Vec3::from(pose.chassis).distance(shot.position);
                graphics.draw_ghost(&mut d3, &pose, ghost_opacity(near), params);
            }
            for trails in &self.trails {
                trails.draw_smoke(&mut d3);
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

/// Where `camera` looks, unit length.
fn camera_forward(camera: &Camera3D) -> glam::Vec3 {
    let (to, from) = (camera.target, camera.position);
    glam::Vec3::new(to.x - from.x, to.y - from.y, to.z - from.z).normalize_or_zero()
}

/// What a frame draws over the views.
pub(crate) struct Overlays<'h> {
    pub(crate) hud: &'h mut GameHud,
    pub(crate) labels: Labels,
}

/// How a view's picture fills it.
#[derive(Clone, Copy, PartialEq)]
enum Projection {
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
/// The labels in the view's pixels times `scale`: the window's, where the HUD is drawn.
fn label_points<'s>(
    rl: &RaylibHandle,
    session: &'s Session,
    shot: &Shot,
    scale: f32,
) -> Vec<Label<'s>> {
    let view = session.view(0);
    let (width, height) = shot.viewport.size();
    session
        .others(session.watched(0))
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
                at: (point.x * scale, point.y * scale),
                size,
            })
        })
        .collect()
}

/// A view as this frame draws it.
struct Shot {
    viewport: Viewport,
    projection: Projection,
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
