// SPDX-License-Identifier: GPL-3.0-or-later
//! The 3-D views the menus ask for (`open_pod_menu::ModelView`): the look screen's style preview,
//! shots of tracks in the style chosen, one after the other; the car choice's model, turning, a
//! new car cross-faded in. Each is loaded once and kept while it is asked for.

use std::time::{Duration, Instant};

use anyhow::Result;
use open_pod_data::{AssetSource, GameData};
use open_pod_menu::{CarFinish, ModelKind, ModelView, Style};
use open_pod_mesh::TextureAtlas;
use open_pod_mesh::chrome::ChromeMap;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{SceneOptions, TrackMarkers, TrackScene, VehicleScene};
use open_pod_render::{
    CarLook, CrossFadePass, Culling, FlareView, GpuScene, GpuSky, GpuTrack, LensFlare, Occluders,
    OrbitCamera, PartLight, Viewport, menu_viewport,
};
use raylib::prelude::*;

use crate::cross_fade::CrossFade;
use crate::{bench, look};

/// A shot of the preview: a track, and where it is seen from.
struct Shot {
    track: &'static str,
    view: ShotView,
}

/// Where a shot's camera stands, in renderer space.
enum ShotView {
    /// Behind the first grid slot and above it, looking past it.
    BehindGrid,
    /// Here, looking there.
    From { eye: glam::Vec3, target: glam::Vec3 },
}

/// The preview's shots, each showing what differs most between the styles:
/// * POMPEII: the sky, which the 3dfx build cuts off hard, and its hazy panorama;
/// * DOWNTOWN: the skyline down a street, painted in BL3's panorama, blue sky in BL4's;
/// * VEITLAND: the lens flare, facing the sun over the red rocks.
const SHOTS: [Shot; 3] = [
    Shot {
        track: "POMPEII",
        view: ShotView::BehindGrid,
    },
    Shot {
        track: "DOWNTOWN",
        view: ShotView::From {
            eye: glam::Vec3::new(-130.0, 30.0, -100.0),
            target: glam::Vec3::new(-400.0, 45.0, -30.0),
        },
    },
    Shot {
        track: "VEITLAND",
        view: ShotView::From {
            eye: glam::Vec3::new(60.0, 62.0, 30.0),
            target: glam::Vec3::new(148.0, 80.0, -4.0),
        },
    },
];
/// How long each shot shows.
const SHOT_SECONDS: f32 = 6.0;
/// The grid shot's camera: behind the first grid slot and above it, looking past it.
const BEHIND: f32 = 25.0;
const ABOVE: f32 = 14.0;
const AHEAD: f32 = 60.0;
const TARGET_ABOVE: f32 = 14.0;
/// The model's turn: once in 5 s.
const TURN_SECONDS: f32 = 5.0;
const TURN: f32 = std::f32::consts::TAU / TURN_SECONDS;

/// A shot drawn in a style.
struct StylePreview {
    /// The track's scene, which hides the sun from the flare.
    scene: TrackScene,
    gpu: GpuTrack,
    sky: GpuSky,
    profile: RenderProfile,
    eye: glam::Vec3,
    target: glam::Vec3,
    fov: f32,
}

/// The preview's shots loaded, in one style.
struct Previews {
    style: Style,
    /// By shot; loaded when first shown.
    shots: Vec<Option<StylePreview>>,
}

/// A car's model.
struct CarModel {
    file: String,
    style: Style,
    finish: CarFinish,
    gpu: GpuScene,
    camera: OrbitCamera,
    /// `DURAL`'s chrome, with the atlas it maps into.
    chrome: Option<(ChromeMap, TextureAtlas)>,
}

/// The views loaded.
pub(crate) struct MenuViews {
    previews: Option<Previews>,
    car: CrossFade<CarModel>,
    started: Instant,
    /// The last frame drawn, or the end of a car's load, which stalls a frame: the fade
    /// starts after it. By [`Self::now`].
    last_frame: Duration,
}

impl MenuViews {
    pub(crate) fn new() -> Self {
        Self {
            previews: None,
            car: CrossFade::new(),
            started: Instant::now(),
            last_frame: Duration::ZERO,
        }
    }

    /// The views' time: a benchmark's, the same every run, else the clock's.
    fn now(&self) -> Duration {
        bench::elapsed().unwrap_or_else(|| self.started.elapsed())
    }

    /// Loads what `views` ask for and is not loaded: the preview's current shot, the cars in
    /// `style`. A view that fails to load is left out, logged.
    pub(crate) fn prepare<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        views: &[ModelView],
        style: Style,
    ) {
        let shot = self.shot();
        for view in views {
            let loaded = match &view.kind {
                ModelKind::StylePreview(wanted) => {
                    let previews = self.previews.get_or_insert_with(|| Previews::new(*wanted));
                    if previews.style != *wanted {
                        *previews = Previews::new(*wanted);
                    }
                    if previews.shots[shot].is_some() {
                        continue;
                    }
                    preview(rl, thread, data, *wanted, &SHOTS[shot])
                        .map(|p| previews.shots[shot] = Some(p))
                }
                ModelKind::Car(file, finish) => {
                    let newest = self.car.newest();
                    if newest
                        .is_some_and(|c| (&c.file, c.style, c.finish) == (file, style, *finish))
                    {
                        continue;
                    }
                    let same_car = newest.is_some_and(|c| c.file == *file);
                    let loaded = car_model(rl, thread, data, file, style, *finish);
                    self.last_frame = self.now();
                    // Only a change of car fades; a new look of the same car replaces it.
                    loaded.map(|c| {
                        if same_car {
                            self.car.restyle(c);
                        } else {
                            self.car.change(c);
                        }
                    })
                }
            };
            if let Err(error) = loaded {
                log::warn!("menu view not shown: {error:#}");
            }
        }
    }

    /// The preview's shot shown now: each in turn, for [`SHOT_SECONDS`].
    fn shot(&self) -> usize {
        let turn = (self.now().as_secs_f32() / SHOT_SECONDS) as usize;
        turn % SHOTS.len()
    }

    /// Draws the views over the menu, on a screen of `screen` pixels.
    pub(crate) fn draw(
        &mut self,
        d: &mut RaylibDrawHandle<'_>,
        screen: (i32, i32),
        views: &[ModelView],
    ) {
        let seconds = self.now().as_secs_f32();
        for view in views {
            let viewport = menu_viewport(screen, &view.frame);
            match &view.kind {
                ModelKind::StylePreview(_) => {
                    let shot = self.shot();
                    let shown = (self.previews.as_mut()).and_then(|p| p.shots[shot].as_mut());
                    if let Some(preview) = shown {
                        draw_preview(d, preview, viewport, screen, seconds);
                    }
                }
                ModelKind::Car(..) => {
                    let yaw = seconds * TURN;
                    let alpha = self.car.alpha();
                    match self.car.models_mut() {
                        (Some(shown), None) => draw_car(d, shown, viewport, screen, yaw, None),
                        (Some(shown), Some(incoming)) => {
                            let outgoing = Some((CrossFadePass::Outgoing, alpha));
                            draw_car(d, shown, viewport, screen, yaw, outgoing);
                            let incoming_pass = Some((CrossFadePass::Incoming, alpha));
                            draw_car(d, incoming, viewport, screen, yaw, incoming_pass);
                        }
                        (None, _) => {}
                    }
                    let now = self.now();
                    self.car
                        .advance(now.saturating_sub(self.last_frame).as_secs_f32());
                    self.last_frame = now;
                }
            }
        }
    }
}

impl Previews {
    fn new(style: Style) -> Self {
        Self {
            style,
            shots: SHOTS.iter().map(|_| None).collect(),
        }
    }
}

/// `shot` in `style`.
fn preview<S: AssetSource>(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<S>,
    style: Style,
    shot: &Shot,
) -> Result<StylePreview> {
    let name = shot.track;
    let entry = data
        .tracks(look::variant(style))?
        .into_iter()
        .find(|t| t.id.eq_ignore_ascii_case(name))
        .ok_or_else(|| anyhow::anyhow!("track {name} not found"))?;
    let track = look::load_track(data, style, &entry)?;
    let profile = look::profile(style);
    let scene = TrackScene::from_track(&track, profile);
    let mut gpu = GpuTrack::upload(rl, thread, &scene, profile)?;
    gpu.set_view(open_pod_render::TrackView::Game);
    let sky = GpuSky::upload(rl, thread, &scene.sky, profile, look::sky_style(style))?;
    let (eye, target) = match shot.view {
        ShotView::BehindGrid => {
            let start = TrackMarkers::new(&track, &track.forward, 0)
                .start
                .ok_or_else(|| anyhow::anyhow!("track {name} has no grid"))?;
            (
                start.position - start.forward * BEHIND + glam::Vec3::Y * ABOVE,
                start.position + start.forward * AHEAD + glam::Vec3::Y * TARGET_ABOVE,
            )
        }
        ShotView::From { eye, target } => (eye, target),
    };
    Ok(StylePreview {
        scene,
        gpu,
        sky,
        profile,
        eye,
        target,
        fov: open_pod_render::game_fov_degrees(profile),
    })
}

/// A shot: the sky, the track, then the lens flare over them, as a race draws them.
fn draw_preview(
    d: &mut RaylibDrawHandle<'_>,
    preview: &mut StylePreview,
    viewport: Viewport,
    screen: (i32, i32),
    seconds: f32,
) {
    let vector = |v: glam::Vec3| Vector3::new(v.x, v.y, v.z);
    let camera = Camera3D::perspective(
        vector(preview.eye),
        vector(preview.target),
        Vector3::new(0.0, 1.0, 0.0),
        viewport.fov_degrees(preview.fov, screen.1),
    );
    let flare_view = FlareView {
        camera,
        size: viewport.size(),
        forward: (preview.target - preview.eye).normalize_or_zero(),
    };
    let (scene, sky, profile) = (&preview.scene, &preview.sky, preview.profile);
    let flare = LensFlare::find(d, flare_view, scene, sky, profile, Occluders::Track);
    {
        let mut d3 = d.begin_mode3D(camera);
        viewport.project(&camera, screen.1);
        preview.sky.draw(&mut d3, preview.eye, seconds);
        preview.gpu.draw(
            &mut d3,
            |_| true,
            |_| true,
            open_pod_render::FillMode::Solid,
            Culling::Off,
        );
    }
    Viewport::restore(screen);
    if let Some(flare) = flare {
        let at = viewport;
        let mut clipped = d.begin_scissor_mode(at.x, at.y, at.width, at.height);
        let mut d2 = clipped.begin_mode2D(at.camera_2d());
        flare.draw(&mut d2, &mut preview.sky);
    }
}

/// Draws `car` turned by `yaw`: solid, or as one side of the cross-fade.
fn draw_car(
    d: &mut RaylibDrawHandle<'_>,
    car: &mut CarModel,
    viewport: Viewport,
    screen: (i32, i32),
    yaw: f32,
    fade: Option<(CrossFadePass, u8)>,
) {
    car.camera.yaw = yaw;
    let camera = car.camera.to_camera3d();
    car.map_chrome(&camera);
    {
        let mut d3 = d.begin_mode3D(camera);
        viewport.project(&camera, screen.1);
        let options = SceneOptions::default();
        match fade {
            None => car.gpu.draw(
                &mut d3,
                &options,
                open_pod_render::FillMode::Solid,
                Culling::Off,
            ),
            Some((pass, alpha)) => car.gpu.draw_cross_fade(&mut d3, &options, pass, alpha),
        }
    }
    Viewport::restore(screen);
}

impl CarModel {
    /// The chrome as the camera sees the model: its parts stand where built.
    fn map_chrome(&mut self, camera: &Camera3D) {
        let Some((chrome, atlas)) = &self.chrome else {
            return;
        };
        let vector = |v: Vector3| glam::Vec3::new(v.x, v.y, v.z);
        let eye = vector(camera.position);
        let forward = (vector(camera.target) - eye).normalize_or_zero();
        let options = SceneOptions::default();
        let mapped = chrome.map(
            atlas,
            |kind| options.shows(kind),
            |_| glam::Mat4::IDENTITY,
            (eye, forward),
        );
        for (kind, uvs) in mapped {
            self.gpu.set_uvs(kind, &uvs);
        }
    }
}

/// The car's model in `style`, framed whole; chromed and welded as `DURAL` leaves it.
fn car_model<S: AssetSource>(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<S>,
    file: &str,
    style: Style,
    finish: CarFinish,
) -> Result<CarModel> {
    let entry = data
        .cars(look::variant(style))?
        .into_iter()
        .find(|c| c.id.eq_ignore_ascii_case(file))
        .ok_or_else(|| anyhow::anyhow!("car {file} not found"))?;
    let mut car = look::load_car(data, style, &entry)?;
    let profile = look::profile(style);
    let scene = match finish {
        CarFinish::Chrome => {
            open_pod_mesh::chrome::weld_normals(&mut car.models);
            let page = data.load_chrome(crate::chrome_variant(&car))?;
            VehicleScene::from_car_chromed(&car, profile, &page)
        }
        CarFinish::Plain => VehicleScene::from_car(&car, profile),
    };
    let (lo, hi) = scene
        .bounds(&SceneOptions::default())
        .ok_or_else(|| anyhow::anyhow!("car {file} has no geometry"))?;
    Ok(CarModel {
        file: file.to_owned(),
        style,
        finish,
        gpu: GpuScene::upload(
            rl,
            thread,
            &scene,
            (profile, CarLook::Solid),
            PartLight::Baked,
        )?,
        camera: OrbitCamera::framing(lo, hi),
        chrome: ChromeMap::of(&scene).map(|map| (map, scene.atlas.clone())),
    })
}
