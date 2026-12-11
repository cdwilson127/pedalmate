//! GPU ride view: OpenGL rendering of terrain, road, trees, grass, water,
//! sky and a 3D rider inside an egui paint callback.
//!
//! The scene is drawn into an off-screen HDR target with sun shadows from
//! two cascaded shadow maps, then finished in a post pass (bloom, light
//! shafts, tonemapping, grading) that also frosts the glass behind the HUD.
//! Falls back to the software view in `world.rs` if anything goes wrong
//! (see [`GpuWorld::error`]).

// The aero road bike.
mod aero_bike;
mod body;
mod buildings;
mod climbing_bike;
mod fields;
mod flora;
mod impostor;
mod japanese;
mod lettering;
mod math;
mod mesh;
#[cfg(test)]
mod pinned;
mod preview;
pub use preview::Preview;
pub(crate) mod mountains;
mod shaders;
mod terrain;
mod tiers;

use crate::route::{Route, Scenery};
use eframe::egui::{self, Pos2, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use math::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use terrain::{Built, FarData, Group, TerrainData, Worker, INSTANCE_STRIDE, KINDS, TERRAIN_STRIDE};

use crate::world::{Bike, Scene, Sky, TimeOfDay, Weather};
use tiers::Tier;

/// The bikes built so far for one bottle colour, by frame and wheels: each the
/// full bike and the lighter one.
type BikePieces = HashMap<(aero_bike::Model, aero_bike::Wheels), [aero_bike::Pieces; 2]>;

/// How much the 3D view asks of the graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Quality {
    /// No shadows, grass or anti-aliasing, and the world drawn at a lower
    /// resolution and scaled up.
    Low,
    Medium,
    #[default]
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Medium, Quality::Low];
    pub fn label(self) -> &'static str {
        match self {
            Quality::High => "High",
            Quality::Medium => "Medium",
            Quality::Low => "Low",
        }
    }
    /// How many riders are drawn, and how many of them in full detail.
    /// Past the cap nobody else is drawn.
    fn crowd(self, cap: Option<usize>) -> tiers::Limits {
        let (full, cap_default) = match self {
            Quality::Low => (2, 6),
            Quality::Medium | Quality::High => (6, 20),
        };
        tiers::Limits {
            full,
            range: 150.0,
            cap: cap.unwrap_or(cap_default).max(1),
        }
    }
    /// The settings this level of detail stands for.
    pub fn graphics(self) -> Graphics {
        match self {
            Quality::High => Graphics {
                shadows: Graphics::SHARP,
                grass: Graphics::FULL,
                smoothing: 4,
                trees: Graphics::FAR,
            },
            Quality::Medium => Graphics {
                shadows: Graphics::SOFT,
                grass: Graphics::SOME,
                smoothing: 2,
                trees: Graphics::MIDDLE,
            },
            Quality::Low => Graphics {
                shadows: Graphics::OFF,
                grass: Graphics::OFF,
                smoothing: 0,
                trees: Graphics::NEAR,
            },
        }
    }
    /// The share of the view's width and height the world is drawn at. The
    /// work grows with the number of pixels, so 2/3 is under half of it.
    pub fn render_scale(self) -> f32 {
        match self {
            Quality::High | Quality::Medium => 1.0,
            Quality::Low => 2.0 / 3.0,
        }
    }
    /// Levels of the blur pyramid (bloom and the frosted glass).
    fn blur_levels(self) -> usize {
        match self {
            Quality::High => 6,
            Quality::Medium => 5,
            Quality::Low => 4,
        }
    }
    /// Samples along each light shaft.
    fn ray_samples(self) -> i32 {
        match self {
            Quality::High => 28,
            _ => 16,
        }
    }
}

/// The parts of the level of detail a rider can set on their own (the
/// level sets them all; the glow, light shafts and resolution follow the
/// level).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graphics {
    /// [`Self::OFF`], [`Self::SOFT`] or [`Self::SHARP`].
    pub shadows: u8,
    /// [`Self::OFF`], [`Self::SOME`] or [`Self::FULL`].
    pub grass: u8,
    /// Samples per pixel for smooth edges: 0, 2 or 4.
    pub smoothing: u8,
    /// How far trees stay whole before they become cards: [`Self::NEAR`],
    /// [`Self::MIDDLE`] or [`Self::FAR`].
    pub trees: u8,
}

impl Graphics {
    /// Values of the settings: off, then lesser to greater.
    pub const OFF: u8 = 0;
    pub const SOFT: u8 = 1;
    pub const SHARP: u8 = 2;
    pub const SOME: u8 = 1;
    pub const FULL: u8 = 2;
    pub const NEAR: u8 = 0;
    pub const MIDDLE: u8 = 1;
    pub const FAR: u8 = 2;

    /// Names of each setting's values, in order.
    pub const SHADOWS: [&str; 3] = ["Off", "Soft", "Sharp"];
    pub const GRASS: [&str; 3] = ["Off", "Some", "Full"];
    pub const SMOOTHING: [(u8, &str); 3] = [(0, "Off"), (2, "2×"), (4, "4×")];
    pub const TREES: [&str; 3] = ["Near", "Middle", "Far"];

    /// The settings in a few words, e.g. for the benchmark's report.
    pub fn describe(self) -> String {
        let name = |names: &[&'static str; 3], v: u8| names[(v as usize).min(2)];
        let smooth = Self::SMOOTHING
            .iter()
            .find(|s| s.0 == self.smoothing)
            .map_or("?", |s| s.1);
        format!(
            "shadows {}, grass {}, edge smoothing {smooth}, whole trees {}",
            name(&Self::SHADOWS, self.shadows),
            name(&Self::GRASS, self.grass),
            name(&Self::TREES, self.trees),
        )
    }

    /// The level of detail these settings match, if any.
    pub fn level(self) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.graphics() == self)
    }
    fn msaa(self) -> i32 {
        self.smoothing.min(8) as i32
    }
    fn shadow_res(self) -> i32 {
        match self.shadows {
            Self::OFF => 0,
            Self::SOFT => 1024,
            _ => 2048,
        }
    }
    /// Texels across the close-up shadow map around your rider.
    fn close_shadow_res(self) -> i32 {
        match self.shadows {
            Self::OFF => 0,
            Self::SOFT => 512,
            _ => 1024,
        }
    }
    fn grass(self) -> usize {
        match self.grass {
            Self::OFF => 0,
            Self::SOME => 13_000,
            _ => 30_000,
        }
    }
    /// Where trees change from their full meshes to cards (metres; every
    /// tree's own is shifted by up to `LOD_JITTER` either way).
    /// `VELOFORGE_CARD_AT=metres` overrides it, for trying distances.
    fn tree_lod(self) -> TreeLod {
        static CARD_AT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
        let card_at = *CARD_AT.get_or_init(|| {
            std::env::var("VELOFORGE_CARD_AT")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|m| (20.0..1500.0).contains(m))
        });
        if let Some(card) = card_at {
            return TreeLod { card };
        }
        let card = match self.trees {
            Self::NEAR => 150.0,
            Self::MIDDLE => 200.0,
            _ => 300.0,
        };
        TreeLod { card }
    }
}

/// What the 3D view is asked to draw: the level of detail, the parts of it
/// set on their own, and the share of the view's width and height the world
/// is drawn at.
#[derive(Debug, Clone, Copy)]
pub struct Detail {
    pub level: Quality,
    pub graphics: Graphics,
    pub render_scale: f32,
}

/// A HUD panel the 3D view frosts the glass behind: rectangle and corner
/// radius, in points.
pub type Glass = (Rect, f32);

fn srgb(r: u8, g: u8, b: u8) -> V3 {
    let f = |c: u8| (c as f32 / 255.0).powf(2.2);
    [f(r), f(g), f(b)]
}

#[derive(Debug, Clone, Copy)]
struct Look {
    sky_top: V3,
    sky_hor: V3,
    /// Horizon colour opposite the sun.
    sky_anti: V3,
    sun_col: V3,
    sun_dir: V3,
    fog: f32,
    /// How quickly haze thins with height (fog hugs everything).
    fog_falloff: f32,
    /// Distant mountains visible.
    mountains: bool,
    /// Cloud cover, 0 (fair weather) to 1 (overcast).
    clouds: f32,
    cloud_lit: V3,
    cloud_dark: V3,
    /// Strength of the glow around the sun.
    glow: f32,
    /// Colour of the sun or moon disc.
    disk: V3,
    stars: f32,
    exposure: f32,
    /// Fade colours towards grey (moonlight).
    desat: f32,
    wet: f32,
    /// Bike headlight strength.
    lamp: f32,
    /// How dark and crisp shadows are (0: none).
    shadow: f32,
    night: f32,
    /// How much of the blurred image is mixed back in.
    bloom: f32,
    /// Strength of the shafts of light around the sun.
    rays: f32,
    /// Contrast, saturation and vignette of the final grade.
    grade: V3,
    tint_shadow: V3,
    tint_light: V3,
    /// Meadow colours: lush, pale and dry.
    grass: [V3; 3],
    /// How hard the wind blows through grass and trees.
    wind: f32,
}

fn dir(azimuth: f32, elevation: f32) -> V3 {
    norm([
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        -(azimuth.cos() * elevation.cos()),
    ])
}

fn grey(c: V3, k: f32) -> V3 {
    let l = (0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2]) * k;
    [l, l, l]
}

fn mix3(a: V3, b: V3, t: f32) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn look(s: Scenery, sky: Sky) -> Look {
    let spec = &s.spec().look;
    let [r, g, b] = spec.sky_top;
    let sky_top = srgb(r, g, b);
    let [r, g, b] = spec.sky_horizon;
    let sky_hor = srgb(r, g, b);
    let (sun_col, fog, grass) = (spec.sun, spec.fog, spec.grass);
    let mut l = Look {
        sky_top,
        sky_hor,
        sky_anti: sky_hor,
        sun_col,
        sun_dir: dir(2.3, 0.62),
        fog,
        fog_falloff: 0.003,
        mountains: true,
        clouds: 0.0,
        cloud_lit: [1.1, 1.07, 1.02],
        cloud_dark: [0.5, 0.56, 0.68],
        glow: 1.0,
        disk: scale(sun_col, 40.0),
        stars: 0.0,
        exposure: 1.0,
        desat: 0.0,
        wet: 0.0,
        lamp: 0.0,
        shadow: 1.0,
        night: 0.0,
        bloom: 0.06,
        rays: 0.5,
        grade: [0.3, 1.1, 0.22],
        tint_shadow: [0.97, 0.99, 1.04],
        tint_light: [1.02, 1.0, 0.97],
        grass,
        wind: 0.6,
    };
    match sky.time {
        TimeOfDay::Day => {}
        TimeOfDay::Evening => {
            l.sky_top = srgb(38, 62, 132);
            l.sky_hor = srgb(255, 150, 82);
            l.sky_anti = srgb(150, 118, 160);
            l.sun_col = [1.55, 0.66, 0.24];
            l.sun_dir = dir(2.3, 0.105);
            l.glow = 2.8;
            l.cloud_lit = [1.5, 0.7, 0.42];
            l.cloud_dark = [0.3, 0.22, 0.34];
            l.disk = [60.0, 26.0, 8.0];
            l.fog *= 1.25;
            l.bloom = 0.1;
            l.rays = 1.1;
            l.grade = [0.35, 1.14, 0.3];
            l.tint_shadow = [0.94, 0.96, 1.08];
            l.tint_light = [1.05, 1.0, 0.93];
        }
        TimeOfDay::Night => {
            l.sky_top = srgb(3, 6, 18);
            l.sky_hor = srgb(14, 23, 46);
            l.sky_anti = l.sky_hor;
            l.sun_col = [0.12, 0.17, 0.29];
            l.sun_dir = dir(1.1, 0.7);
            l.glow = 0.55;
            l.cloud_lit = [0.075, 0.09, 0.125];
            l.cloud_dark = [0.02, 0.025, 0.04];
            l.disk = [5.0, 5.3, 5.8];
            l.stars = 1.0;
            l.exposure = 2.5;
            l.desat = 0.35;
            l.lamp = 1.0;
            l.night = 1.0;
            l.shadow = 0.85;
            l.bloom = 0.13;
            l.rays = 0.0;
            l.grade = [0.25, 1.0, 0.36];
            l.tint_shadow = [0.92, 0.97, 1.1];
            l.tint_light = [1.0, 1.0, 1.0];
        }
    }
    match sky.weather {
        Weather::Clear => {}
        Weather::Cloudy | Weather::Rain => {
            let rain = sky.weather == Weather::Rain;
            let dark = if rain { 0.6 } else { 0.85 };
            l.sky_top = mix3(l.sky_top, grey(l.sky_hor, 0.75 * dark), 0.8);
            l.sky_hor = mix3(l.sky_hor, grey(l.sky_hor, 0.9 * dark), 0.65);
            l.sky_anti = l.sky_hor;
            l.cloud_lit = grey(l.sky_hor, 1.2);
            l.cloud_dark = grey(l.sky_hor, 0.5);
            l.clouds = if rain { 1.0 } else { 0.8 };
            l.sun_col = scale(l.sun_col, if rain { 0.3 } else { 0.5 });
            l.glow *= 0.3;
            l.disk = [0.0; 3];
            l.stars = 0.0;
            l.fog *= if rain { 3.2 } else { 1.5 };
            l.wet = if rain { 1.0 } else { 0.0 };
            l.shadow *= if rain { 0.35 } else { 0.6 };
            l.rays *= 0.25;
            l.grade[1] *= 0.92;
            l.wind = if rain { 1.4 } else { 0.9 };
        }
        Weather::Fog => {
            // One even grey: sky, clouds and distance all melt together.
            let g = grey(l.sky_hor, 0.95);
            l.sky_top = g;
            l.sky_hor = g;
            l.sky_anti = g;
            l.cloud_lit = scale(g, 1.0 / 0.85);
            l.cloud_dark = l.cloud_lit;
            l.clouds = 1.0;
            l.sun_col = scale(l.sun_col, 0.4);
            l.glow = 0.0;
            l.disk = scale(l.disk, 0.01);
            l.stars = 0.0;
            l.fog = 0.0085;
            l.fog_falloff = 0.0004;
            l.mountains = false;
            l.wet = 0.3;
            l.shadow *= 0.3;
            l.rays = 0.0;
            l.bloom *= 1.8;
            l.grade[1] *= 0.85;
            l.wind = 0.25;
        }
    }
    l
}

/// The shadow cascades: how far ahead of the camera each is centred, and its
/// half-width (metres).
const CASCADES: [(f32, f32); 2] = [(26.0, 40.0), (185.0, 230.0)];

/// Whether something standing at `foot`, `h` tall and `r` across, casts its
/// shadow into the cascade drawn with `light_vp`: whether, seen from the sun,
/// any of it lies inside the cascade's square (`r_unit`: one metre across in
/// the cascade's units).
fn casts_into(light_vp: &M4, foot: V3, h: f32, r: f32, r_unit: f32) -> bool {
    let a = transform(light_vp, [foot[0], foot[1], foot[2], 1.0]);
    let b = transform(light_vp, [foot[0], foot[1] + h, foot[2], 1.0]);
    let pad = 1.0 + r * r_unit;
    a[0].min(b[0]) <= pad
        && a[0].max(b[0]) >= -pad
        && a[1].min(b[1]) <= pad
        && a[1].max(b[1]) >= -pad
}

/// Whether all of the shadow of something standing at `foot`, `h` tall and
/// `r` across, falls well inside the cascade drawn with `light_vp`: within
/// `lim` of its square's half-width, so no other cascade is read for it.
fn casts_within(light_vp: &M4, foot: V3, h: f32, r: f32, r_unit: f32, lim: f32) -> bool {
    let a = transform(light_vp, [foot[0], foot[1], foot[2], 1.0]);
    let b = transform(light_vp, [foot[0], foot[1] + h, foot[2], 1.0]);
    let edge = lim - r * r_unit;
    [a[0], a[1], b[0], b[1]].iter().all(|v| v.abs() <= edge)
}

/// How many frames the far cascade's map is used for: it is drawn every
/// other frame. Seen from the sun its square moves in whole texels, and the
/// view reads it with the sun's view it was drawn with, so still things cast
/// the same shadow either way; it only lags what moves, by a frame.
const FAR_CASCADE_EVERY: u32 = 2;
/// How far the far cascade's square may lag behind where it should be, as a
/// share of its half-width (2% is 4.6 m), before it is drawn again at once:
/// riding moves it a few tenths of a metre a frame, a jump or a new camera
/// far more.
const FAR_CASCADE_SLIP: f32 = 0.02;

/// What the far cascade's map holds: the sun's view it was drawn with, the
/// sun and world origin of that frame, and how many frames ago it was drawn.
#[derive(Clone, Copy, Debug)]
struct FarCascade {
    vp: M4,
    sun: V3,
    origin: (f64, f64),
    age: u32,
}

/// Whether the far cascade has to be drawn this frame, given what its map
/// holds (`held`) and the sun's view it would be drawn with now (`vp`, around
/// the camera at `cam`). `movers`: something that moves (a pacer or ghost)
/// casts a shadow read from the far cascade, so a frame's lag would show.
fn far_cascade_due(
    held: Option<&FarCascade>,
    vp: &M4,
    cam: V3,
    sun: V3,
    origin: (f64, f64),
    movers: bool,
) -> bool {
    let Some(h) = held else {
        return true;
    };
    if movers || h.age + 1 >= FAR_CASCADE_EVERY || h.sun != sun || h.origin != origin {
        return true;
    }
    let p = [cam[0], cam[1], cam[2], 1.0];
    let (now, then) = (transform(vp, p), transform(&h.vp, p));
    (now[0] - then[0]).abs() > FAR_CASCADE_SLIP || (now[1] - then[1]).abs() > FAR_CASCADE_SLIP
}

/// View-projection matrices of the two shadow cascades around the camera,
/// and the world size of one shadow texel in each.
fn shadow_cascades(eye: V3, fwd: V3, sun: V3, res: f32) -> ([M4; 2], [f32; 2]) {
    let flat = norm([fwd[0], 0.0, fwd[2]]);
    let up = if sun[1].abs() > 0.95 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    // Looking down the sun's rays, from the origin's side.
    let view = look_at(sun, [0.0; 3], up);
    let mut vps = [[0.0; 16]; 2];
    let mut texels = [0.0; 2];
    for (k, (ahead, radius)) in CASCADES.into_iter().enumerate() {
        let c = add(eye, scale(flat, ahead));
        let lc = transform(&view, [c[0], c[1], c[2], 1.0]);
        // Move in whole texels so shadow edges do not crawl as you ride.
        let texel = 2.0 * radius / res.max(1.0);
        let (x, y) = (
            (lc[0] / texel).round() * texel,
            (lc[1] / texel).round() * texel,
        );
        let proj = ortho(
            x - radius,
            x + radius,
            y - radius,
            y + radius,
            -lc[2] - 1600.0,
            -lc[2] + 1600.0,
        );
        vps[k] = mul(&proj, &view);
        texels[k] = texel;
    }
    (vps, texels)
}

/// The riders' vertex lists of frames already drawn, for the next frame to
/// fill again: a crowd's bikes are megabytes, and a new list every frame
/// costs more to get from the system than to fill.
static RIDER_LISTS: Mutex<Vec<Vec<f32>>> = Mutex::new(Vec::new());

impl Drop for FrameData {
    fn drop(&mut self) {
        if let Ok(mut pool) = RIDER_LISTS.lock() {
            for mut list in [
                std::mem::take(&mut self.rider),
                std::mem::take(&mut self.coarse_bikes),
            ] {
                list.clear();
                pool.push(list);
            }
            // Frames in flight at once are few; keep the biggest.
            if pool.len() > 6 {
                pool.sort_by_key(|l| std::cmp::Reverse(l.capacity()));
                pool.truncate(4);
            }
        }
    }
}

/// Half the width of the close-up shadow map around your rider (metres).
/// Seen from the sun a shadow covers the same spot as what casts it, so
/// this only has to hold the rider and bike, whatever the sun's height.
/// Along the rays it reaches 40 m each way, for the long shadows of a low
/// sun.
const CLOSE_RADIUS: f32 = 1.8;
/// How far along the sun's rays the close-up map reaches, each way (metres).
const CLOSE_DEPTH: f32 = 40.0;
/// How much wider a shadow's soft edge grows per metre from what casts it:
/// the sun's own width (half a degree) and a little more, to sit with the
/// softer shadows of the rest of the view.
const SUN_SOFTNESS: f32 = 0.016;

/// The sun's view of the few metres around `centre` (the middle of your
/// rider), for the close-up shadow map, and the size of one of its texels.
fn close_cascade(centre: V3, sun: V3, res: f32) -> (M4, f32) {
    let up = if sun[1].abs() > 0.95 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let view = look_at(add(centre, sun), centre, up);
    let r = CLOSE_RADIUS;
    (
        mul(&ortho(-r, r, -r, r, -CLOSE_DEPTH, CLOSE_DEPTH), &view),
        2.0 * r / res.max(1.0),
    )
}

/// Everything the GPU needs for one frame.
struct FrameData {
    vp: M4,
    inv_vp: M4,
    cam: V3,
    /// Camera viewing direction.
    fwd: V3,
    sun: V3,
    look: Look,
    time: f32,
    origin: (f64, f64),
    /// What the scenery has (`scenery.rs`): farmland, snow.
    fields: bool,
    paddies: bool,
    snowy: bool,
    water: f32,
    snow: f32,
    road: Vec<f32>,
    rider: Vec<f32>,
    /// The bone matrices and kit colours of the riders in full detail and,
    /// separately, of those with the coarse body (no shadow of their own).
    skins: Vec<([M4; body::BONES], body::Kit)>,
    coarse_skins: Vec<([M4; body::BONES], body::Kit)>,
    /// The coarse riders' bikes: drawn after `rider`'s vertices, which are
    /// the only ones to go into the shadow maps (`shadow_verts`, how many).
    coarse_bikes: Vec<f32>,
    shadow_verts: i32,
    posts: Vec<f32>,
    reflectors: Vec<f32>,
    planks: Vec<f32>,
    rider_shadow: Vec<f32>,
    /// Camera velocity, for rain streaks.
    cam_vel: V3,
    quality: Quality,
    graphics: Graphics,
    /// Share of the view's width and height the world is drawn at.
    render_scale: f32,
    /// HUD panels relative to the view's top left corner, in points.
    glass: Vec<([f32; 4], f32)>,
    sea: bool,
    lamp_pos: V3,
    lamp_dir: V3,
    light_vp: [M4; 2],
    shadow_texels: [f32; 2],
    /// Whether another rider's shadow falls where the far cascade is read
    /// (`casts_within`): it is then drawn every frame.
    far_movers: bool,
    /// The close-up shadow map around your rider (`close_cascade`), and
    /// its texel size, or none when you are not drawn.
    close_vp: Option<(M4, f32)>,
    /// How many of `rider`'s vertices are your own bike (it comes first):
    /// your rider casts into the close-up map only.
    own_bike: usize,
    terrain: Option<Arc<TerrainData>>,
    /// New distant land to upload, when there is some.
    far: Option<Arc<FarData>>,
    /// The route drawn: distant land and mountains built for another are
    /// not drawn.
    route_id: String,
}

struct CurrentTerrain {
    ox: f64,
    oz: f64,
    water: Option<f64>,
    snow: f64,
}

/// CPU side, owned by the app.
pub struct GpuWorld {
    gl: Arc<Mutex<GlState>>,
    worker: Worker,
    route: Option<Arc<Route>>,
    terrain: Option<CurrentTerrain>,
    pending: bool,
    yaw: f64,
    pitch: f64,
    initialised: bool,
    time: f64,
    /// Side of the road a lake is on (+1 right, -1 left).
    water_side: f64,
    /// Each rider's standing and tucking, easing between poses.
    stances: Stances,
    /// The bikes' pieces, built once for the bottle colour and each frame
    /// and wheel set asked for: the full bike (yours) and the lighter one
    /// (other riders'). Each rider's frame is painted as it is placed.
    aero: Option<([u8; 3], BikePieces)>,
    /// The body's bones at rest, inverted.
    rest_inverse: [M4; body::BONES],
    /// Milliseconds the last frame took to prepare (for `--bench`).
    prep_ms: f32,
    /// Riders drawn last frame in full detail and with the coarse body.
    drawn: (u8, u8),
    /// The land window drawn now, for standing roadside things on it.
    land: Option<Arc<TerrainData>>,
    /// Frames drawn since the route's first land arrived (see
    /// [`GpuWorld::land_ready`]).
    land_frames: u32,
}

/// Frames the route's land is drawn behind the loading card before it
/// lifts. The first of them does the one-off work (the land's upload, the
/// whole ground map, the driver finishing the land's shaders on their
/// first use), which takes a frame of 50 to 110 ms on the MX250: behind
/// the card, it is not seen as a stutter.
const LAND_SETTLE_FRAMES: u32 = 3;

impl Default for GpuWorld {
    fn default() -> Self {
        GpuWorld {
            gl: Arc::new(Mutex::new(GlState::default())),
            worker: Worker::spawn(),
            route: None,
            terrain: None,
            pending: false,
            yaw: 0.0,
            pitch: 0.0,
            initialised: false,
            time: 0.0,
            water_side: 1.0,
            stances: Stances::default(),
            aero: None,
            rest_inverse: {
                start_sculpting();
                body::rest_inverse()
            },
            prep_ms: 0.0,
            drawn: (0, 0),
            land: None,
            land_frames: 0,
        }
    }
}

/// How a rider sits on the bike, easing from one pose to the next.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stance {
    /// 0 seated .. 1 standing; 0 .. 1 crouched low.
    pub stand: f32,
    pub tuck: f32,
    /// Effort (× FTP) smoothed over a couple of seconds: a trainer's power
    /// swings from one reading to the next, a rider's pose does not.
    pub effort: f32,
    /// Seconds of hard effort, and of steep climbing, so far.
    hard: f32,
    steep: f32,
    /// Seconds since the effort fell below a sprint's, while `hard`.
    easy: f32,
    /// Whether `effort` has had a first reading to start from.
    started: bool,
}

/// Smoothed effort (× FTP) that starts a sprint, and below which it ends.
const SPRINT_START: f32 = 1.5;
const SPRINT_END: f32 = 1.25;
/// Seconds over which effort is smoothed, and that it must stay below
/// `SPRINT_END` before the sprint is over (and another can start).
const EFFORT_SMOOTHING: f32 = 1.5;
const SPRINT_REST: f32 = 2.0;

impl Stance {
    /// Move on `dt` seconds for a rider on a `grade` (a fraction) at
    /// `speed` m/s, riding at `effort` × FTP.
    pub fn update(&mut self, dt: f32, grade: f32, speed: f32, effort: f32, pedalling: bool) {
        let raw = if pedalling { effort.max(0.0) } else { 0.0 };
        if self.started {
            self.effort += (raw - self.effort) * (1.0 - (-dt / EFFORT_SMOOTHING).exp());
        } else {
            // A rider who appears (a pacer, a ghost) rides at their effort
            // from the start.
            self.effort = raw;
            self.started = true;
        }
        // A sprint starts above `SPRINT_START` and lasts until the effort
        // has stayed below `SPRINT_END` for `SPRINT_REST`: power going
        // either side of one line neither ends it nor starts a new one.
        if self.hard > 0.0 {
            self.easy = if self.effort < SPRINT_END {
                self.easy + dt
            } else {
                0.0
            };
            if self.easy >= SPRINT_REST {
                self.hard = 0.0;
                self.easy = 0.0;
            } else {
                self.hard += dt;
            }
        } else if self.effort >= SPRINT_START {
            self.hard = dt;
        }
        self.steep = if pedalling && grade >= 0.08 {
            self.steep + dt
        } else {
            0.0
        };
        // Out of the saddle to launch a sprint, and now and then on a steep
        // climb: 20 seconds up, then a minute and more seated.
        let sprint = self.hard > 0.0 && self.hard < 15.0 && self.easy == 0.0;
        let climb = self.steep > 0.0 && self.steep % 90.0 < 20.0;
        let stand_to = if sprint || climb { 1.0 } else { 0.0 };
        // Low and narrow going fast downhill, or freewheeling fast; not
        // while a sprint lasts, standing or (past its start) seated.
        let fast = smoothstep(10.0, 13.0, speed);
        let tuck_to = if (!pedalling || grade <= -0.03) && self.hard == 0.0 {
            fast * (1.0 - stand_to)
        } else {
            0.0
        };
        let k = 1.0 - (-dt * 2.5).exp();
        self.stand += (stand_to - self.stand) * k;
        self.tuck += (tuck_to - self.tuck) * k;
    }
}

/// Each rider's stance, by `Figure::key`: whoever else comes or goes (a
/// pacer, a ghost) leaves it alone, and a newcomer starts seated.
#[derive(Default)]
struct Stances(HashMap<u32, Stance>);

impl Stances {
    /// Move `key`'s stance on (see `Stance::update`) and return it.
    fn update(
        &mut self,
        key: u32,
        dt: f32,
        grade: f32,
        speed: f32,
        effort: f32,
        pedalling: bool,
    ) -> Stance {
        let stance = self.0.entry(key).or_default();
        stance.update(dt, grade, speed, effort, pedalling);
        *stance
    }

    /// Forget everyone not in `keys`.
    fn keep(&mut self, keys: impl Iterator<Item = u32> + Clone) {
        self.0.retain(|k, _| keys.clone().any(|n| n == *k));
    }
}

/// The rider's sculpted body: made once, on a background thread, as soon as
/// a 3D view exists (it takes a moment), then handed to the graphics card.
static SKIN: std::sync::OnceLock<body::Skin> = std::sync::OnceLock::new();

/// The same body on a coarser grid, for riders further off.
static COARSE_SKIN: std::sync::OnceLock<body::Skin> = std::sync::OnceLock::new();

/// Cell size of the coarse body, metres.
const COARSE_CELL: f32 = 0.03;

/// Pictures of each kind of tree (`TREES`) for distant trees' cards
/// (`impostor.rs`), made on a background thread too.
static CARDS: std::sync::OnceLock<Vec<impostor::Atlas>> = std::sync::OnceLock::new();

fn start_sculpting() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("sculpt-rider".into())
            .spawn(|| {
                let _ = SKIN.set(body::build(0.01));
                let _ = COARSE_SKIN.set(body::build(COARSE_CELL));
            });
        let _ = std::thread::Builder::new()
            .name("bake-trees".into())
            .spawn(|| {
                let atlases = (0..TREE_COUNT)
                    .map(|t| impostor::bake(&tree_mesh(t).v))
                    .collect();
                let _ = CARDS.set(atlases);
            });
    });
}

/// Small deterministic hash for scenery that comes and goes along a route.
fn terrain_hash(a: i64, b: i64, seed: u64) -> u64 {
    let mut h = (a as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 29)
}

/// Which side of the route its inside is on: +1 right of the direction of
/// travel, -1 left (where a lake lies, if the route circles one).
fn inside_of(route: &Route) -> f64 {
    let area: f64 = route
        .points()
        .windows(2)
        .map(|w| w[0].x * w[1].z - w[1].x * w[0].z)
        .sum();
    if area > 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn wrap_angle(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

impl GpuWorld {
    /// Why the GPU renderer gave up, if it did.
    pub fn error(&self) -> Option<String> {
        self.gl.lock().ok().and_then(|g| g.error.clone())
    }

    /// Time the GPU's work on each frame (for `--bench`).
    pub fn set_timing(&self, on: bool) {
        if let Ok(mut g) = self.gl.lock() {
            g.timing = on;
        }
    }

    /// Also count what each stage draws (for `--bench --counts`). Counting
    /// can hold the graphics card up between stages, so frames take longer
    /// while it is on: count and time in separate runs.
    pub fn set_counting(&self, on: bool) {
        if let Ok(mut g) = self.gl.lock() {
            g.counting = on;
        }
    }

    /// Milliseconds the GPU spent on each stage of the last timed frame (see
    /// [`STAGES`]; None if it cannot be measured here).
    pub fn gpu_ms(&self) -> Option<[f32; STAGES]> {
        self.gl.lock().ok().and_then(|g| g.gpu_ms)
    }

    /// What each stage of the last timed frame drew: triangles, pixel
    /// samples and fragment shader runs (None if this driver cannot count).
    pub fn stage_counts(&self) -> Option<[StageCounts; STAGES]> {
        self.gl.lock().ok().and_then(|g| g.counts)
    }

    /// Milliseconds the GPU last spent outside the 3D view: drawing the rest
    /// of the screen, and showing the frame (None if it cannot be measured).
    pub fn other_ms(&self) -> Option<[f32; 2]> {
        self.gl.lock().ok().and_then(|g| g.other_ms)
    }

    /// Mark on the GPU where egui starts drawing the frame (`end` false:
    /// paint into the bottom layer, first) or is done (`end`: the top
    /// layer, last), to time the work around the 3D view (for `--bench`).
    pub fn mark_frame(&self, painter: &egui::Painter, end: bool) {
        let state = self.gl.clone();
        let cb = egui_glow::CallbackFn::new(move |_info, p| {
            if let Ok(mut st) = state.lock() {
                st.mark(p.gl(), if end { MARK_END } else { MARK_BEGIN });
            }
        });
        painter.add(egui::PaintCallback {
            rect: Rect::from_min_size(painter.clip_rect().min, egui::vec2(1.0, 1.0)),
            callback: Arc::new(cb),
        });
    }

    /// Whether the view blurs what lies behind the HUD's glass panels (it
    /// cannot where off-screen rendering is unavailable).
    pub fn frosts_glass(&self) -> bool {
        self.gl.lock().is_ok_and(|g| !g.direct && g.error.is_none())
    }

    /// Riders drawn last frame in full detail and with the coarse body (for
    /// `--bench`).
    pub fn drawn(&self) -> (u8, u8) {
        self.drawn
    }

    /// How many times the land has been uploaded so far (for `--bench`).
    pub fn land_uploads(&self) -> u32 {
        self.gl.lock().map(|g| g.land_uploads).unwrap_or(0)
    }

    /// What arrived on the graphics card since the last call, in plain
    /// words (for `--bench`).
    pub fn take_events(&self) -> Vec<String> {
        self.gl
            .lock()
            .map(|mut g| std::mem::take(&mut g.events))
            .unwrap_or_default()
    }

    /// Milliseconds the computer spent on the last frame: preparing it, and
    /// issuing its drawing commands (for `--bench`).
    pub fn cpu_ms(&self) -> (f32, f32) {
        let paint = self.gl.lock().map(|g| g.paint_ms).unwrap_or(0.0);
        (self.prep_ms, paint)
    }

    /// Ride `route` from here on: what was built for another is let go.
    fn set_route(&mut self, route: &Route) {
        if self
            .route
            .as_ref()
            .is_none_or(|r| r.id != route.id || r.length != route.length)
        {
            self.route = Some(Arc::new(route.clone()));
            self.water_side = inside_of(route);
            self.terrain = None;
            self.land_frames = 0;
            self.pending = false;
            self.initialised = false;
        }
    }

    /// Start building the land for riding `route` from `d` metres along
    /// it, seen from `camera`, before the 3D view shows it (from Home, say),
    /// so it is there sooner. Does nothing once it is built or on its way.
    pub fn start_land(&mut self, route: &Route, d: f64, camera: crate::world::Camera) {
        self.set_route(route);
        if self.terrain.is_some() || self.pending {
            return;
        }
        // Where `draw` would ask for it on the first frame.
        let ([cx, _, cz], target) = camera.rig(route, d, crate::world::LANE, 0.0);
        let ahead = look_ahead(cx, cz, (target[0] - cx).atan2(target[2] - cz));
        if let Some(r) = &self.route {
            self.worker.request(r.clone(), ahead.0, ahead.1, true);
            self.pending = true;
        }
    }

    /// Whether the land of the route last drawn is there to be seen (until
    /// it is, the view shows the previous route's land or none): built,
    /// and drawn for a few frames already, so the slow first frame with it
    /// is over.
    pub fn land_ready(&self) -> bool {
        self.terrain.is_some() && self.land_frames > LAND_SETTLE_FRAMES
    }

    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        scene: &Scene,
        detail: Detail,
        glass: &[Glass],
    ) {
        let t0 = std::time::Instant::now();
        self.prepare(painter, rect, scene, detail, glass);
        self.prep_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    fn prepare(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        scene: &Scene,
        detail: Detail,
        glass: &[Glass],
    ) {
        let Detail {
            level: quality,
            graphics,
            render_scale,
        } = detail;
        let (route, dt) = (scene.route, scene.dt);
        let d = scene.riders.first().map(|r| r.d).unwrap_or(0.0);
        self.time += dt;
        self.set_route(route);
        let route_arc = self.route.clone().unwrap();

        // --- camera (world space: x east, z north) ----------------------
        let lane = |s: f64, lat: f64| {
            let p = route.at(s);
            (
                p.x + lat * p.heading.cos(),
                p.z - lat * p.heading.sin(),
                p.ele,
            )
        };
        let my_lane = scene
            .riders
            .first()
            .map(|r| r.lateral)
            .unwrap_or(crate::world::LANE);
        let ([cx, cy, cz], target) = scene.camera.rig(route, d, my_lane, scene.swing);
        // Which way the camera looks along the route, so what is drawn
        // reaches ahead of it whichever way that is.
        let looks_back = scene.looks_back();
        let (dx, dy, dz) = (target[0] - cx, target[1] - cy, target[2] - cz);
        let yaw_t = dx.atan2(dz);
        let pitch_t = dy.atan2((dx * dx + dz * dz).sqrt()).clamp(-0.5, 0.5);
        if !self.initialised || wrap_angle(yaw_t - self.yaw).abs() > 1.2 {
            self.yaw = yaw_t;
            self.pitch = pitch_t;
            self.initialised = true;
        } else {
            let k = 1.0 - (-dt * 5.0).exp();
            self.yaw = wrap_angle(self.yaw + wrap_angle(yaw_t - self.yaw) * k);
            self.pitch += (pitch_t - self.pitch) * k;
        }

        // --- terrain windows --------------------------------------------
        let ahead = look_ahead(cx, cz, self.yaw);
        let needs = match &self.terrain {
            None => true,
            Some(t) => needs_new_window(ahead, (t.ox, t.oz)),
        };
        if needs && !self.pending {
            let hurry = self.terrain.is_none();
            self.worker
                .request(route_arc.clone(), ahead.0, ahead.1, hurry);
            self.pending = true;
        }
        let mut upload = None;
        let mut far = None;
        while let Ok(built) = self.worker.rx.try_recv() {
            match built {
                Built::Window(t) if t.route_id == route.id => {
                    self.pending = false;
                    upload = Some(Arc::new(*t));
                }
                Built::Far(t) if t.route_id == route.id => far = Some(Arc::new(t)),
                _ => {}
            }
        }
        if let Some(t) = &upload {
            self.land = Some(t.clone());
            self.terrain = Some(CurrentTerrain {
                ox: t.ox,
                oz: t.oz,
                water: t.water_level,
                snow: t.snow_level,
            });
        }
        if self.terrain.is_some() {
            self.land_frames = self.land_frames.saturating_add(1);
        }
        let origin = match &self.terrain {
            Some(t) => (t.ox, t.oz),
            None => ((cx / 100.0).round() * 100.0, (cz / 100.0).round() * 100.0),
        };
        let rp = |x: f64, y: f64, z: f64| -> V3 {
            [(x - origin.0) as f32, y as f32, -(z - origin.1) as f32]
        };

        let eye = rp(cx, cy, cz);
        let fwd = [
            (self.yaw.sin() * self.pitch.cos()) as f32,
            self.pitch.sin() as f32,
            -(self.yaw.cos() * self.pitch.cos()) as f32,
        ];
        let aspect = rect.width() / rect.height().max(1.0);
        let proj = perspective(55f32.to_radians(), aspect, 0.25, 12000.0);
        let view = look_at(eye, add(eye, fwd), [0.0, 1.0, 0.0]);
        let vp = mul(&proj, &view);
        let inv_vp = invert(&vp).unwrap_or([0.0; 16]);

        // --- road ribbon -------------------------------------------------
        let mut road = Vec::with_capacity(20_000);
        let slices = road_slices(d, looks_back, |s| route.at(s).heading);
        let laterals: [(f64, f64); 4] = [(-5.8, -0.25), (-4.6, 0.03), (4.6, 0.03), (5.8, -0.25)];
        let row = |s: f64| -> Vec<(V3, f32)> {
            let p = route.at(s);
            laterals
                .iter()
                .map(|&(l, dy)| {
                    (
                        rp(
                            p.x + l * p.heading.cos(),
                            p.ele + dy,
                            p.z - l * p.heading.sin(),
                        ),
                        l as f32,
                    )
                })
                .collect()
        };
        // Stone walls hold the road up where the land falls away beside it
        // (down from both edges, hidden where the ground meets the road).
        let mut walls = mesh::Mesh::default();
        let land = self.land.clone();
        // How far down from its top a wall must reach between `a` and `b`
        // to meet the land beside it (`out` from the road), a little into
        // it: none where the land covers the wall's top all along, and all
        // the way (`WALL_DEPTH`) where the land is not known.
        let reach_down = |a: V3, b: V3, out: V3| -> f32 {
            let Some(land) = &land else {
                return WALL_DEPTH;
            };
            let mut deepest = f32::MIN;
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let p = add(add(a, scale(sub(b, a), t)), scale(out, 0.15));
                let world = (p[0] as f64 + origin.0, origin.1 - p[2] as f64);
                let Some(ground) = land.ground(world.0, world.1) else {
                    return WALL_DEPTH;
                };
                deepest = deepest.max(p[1] - ground as f32);
            }
            if deepest <= 0.0 {
                0.0
            } else {
                (deepest + 0.3).min(WALL_DEPTH)
            }
        };
        let mut prev = row(slices[0]);
        let mut prev_s = slices[0];
        for &s in &slices[1..] {
            let mut cur = row(s);
            // In a bend tighter than the road is wide its inside edge would
            // fold back on itself: an edge never moves backwards.
            let h = route.at(s).heading;
            let ahead = [h.sin() as f32, 0.0, -h.cos() as f32];
            for k in 0..4 {
                if dot(sub(cur[k].0, prev[k].0), ahead) < 0.01 {
                    cur[k].0 = prev[k].0;
                }
            }
            let right = [h.cos() as f32, 0.0, h.sin() as f32];
            // Masonry: courses of stone under a paler coping, in blocks
            // `WALL_BLOCK` long, each a shade of its own from where it
            // stands along the road, so a block keeps its shade however
            // the road is cut into pieces.
            const COURSES: [(f32, f32); 8] = [
                (0.0, 0.3),
                (0.3, 0.8),
                (0.8, 1.3),
                (1.3, 1.8),
                (1.8, 2.3),
                (2.3, 2.8),
                (2.8, 3.4),
                (3.4, WALL_DEPTH),
            ];
            for (k, out) in [(0usize, scale(right, -1.0)), (3, right)] {
                let (a, b) = (
                    add(prev[k].0, [0.0, -0.03, 0.0]),
                    add(cur[k].0, [0.0, -0.03, 0.0]),
                );
                for (f0, f1, block) in wall_blocks(prev_s, s) {
                    let (a, b) = (add(a, scale(sub(b, a), f0)), add(a, scale(sub(b, a), f1)));
                    // Only as deep as the land beside it: the rest would be
                    // buried, drawn and then hidden by the ground.
                    let depth = reach_down(a, b, out);
                    for (row, &(top, bottom)) in COURSES.iter().enumerate() {
                        if top >= depth {
                            break;
                        }
                        let bottom = bottom.min(depth);
                        let hash = terrain_hash(block * 31 + k as i64, row as i64, route.seed);
                        let shade = 0.7 + 0.6 * (hash % 100) as f32 / 100.0;
                        // Weathered grey stone, darker low down where it is damp.
                        let stone = if row == 0 {
                            scale([0.13, 0.125, 0.115], shade)
                        } else {
                            scale([0.075, 0.072, 0.066], shade * (1.0 - 0.04 * row as f32))
                        };
                        let (t, u) = ([0.0, -top, 0.0], [0.0, -bottom, 0.0]);
                        let quad = [add(a, t), add(b, t), add(b, u), add(a, u)];
                        for i in [0, 1, 2, 0, 2, 3] {
                            walls.push(quad[i], out, stone);
                        }
                    }
                }
            }
            for k in 0..3 {
                let (a, ua) = prev[k];
                let (b, ub) = prev[k + 1];
                let (c, uc) = cur[k + 1];
                let (e, ue) = cur[k];
                let (va, vc) = (prev_s as f32, s as f32);
                for (p, u, v) in [
                    (a, ua, va),
                    (b, ub, va),
                    (c, uc, vc),
                    (a, ua, va),
                    (c, uc, vc),
                    (e, ue, vc),
                ] {
                    road.extend_from_slice(&[p[0], p[1], p[2], u, v]);
                }
            }
            prev = cur;
            prev_s = s;
        }

        // --- riders --------------------------------------------------------
        let mut rider = RIDER_LISTS
            .lock()
            .ok()
            .and_then(|mut pool| pool.pop())
            .unwrap_or_default();
        let mut skins = Vec::with_capacity(scene.riders.len());
        let mut coarse_skins = Vec::with_capacity(scene.riders.len());
        // The coarse riders' bikes, after everything else (no shadows).
        let mut coarse_bikes = RIDER_LISTS
            .lock()
            .ok()
            .and_then(|mut pool| pool.pop())
            .unwrap_or_default();
        let mut rider_shadow = Vec::new();
        let (mut own_bike, mut own_centre) = (0, None);
        // Where the riders with you are (they cast into the cascades).
        let mut companions = Vec::new();
        let mut tags = Vec::new();
        let (mut lamp_pos, mut lamp_dir) = ([0.0; 3], [0.0, 0.0, -1.0]);
        // Who is drawn, and how much of them: you, then the nearest.
        // Companions out of sight behind the camera or far ahead are out.
        let near: Vec<Option<f64>> = scene
            .riders
            .iter()
            .map(|f| {
                let (lo, hi) = road_window(d, looks_back, 8.0, 900.0);
                (lo..hi)
                    .contains(&f.d)
                    .then(|| (f.d - d).hypot(f.lateral - scene.riders[0].lateral))
            })
            .collect();
        let virt: Vec<bool> = scene
            .riders
            .iter()
            .map(|f| crate::group::bots::is_virtual_key(f.key))
            .collect();
        let tiers = tiers::assign(&near, &virt, quality.crowd(scene.cap));
        // The close-up shadow and `own_bike` rely on rider 0 (you) being full.
        debug_assert!(tiers.is_empty() || tiers[0] == Tier::Full);
        let count = |t| tiers.iter().filter(|&&x| x == t).count().min(255) as u8;
        self.drawn = (count(Tier::Full), count(Tier::Coarse));
        for (i, fig) in scene.riders.iter().enumerate() {
            if tiers[i] == Tier::Out {
                continue;
            }
            let coarse = tiers[i] == Tier::Coarse;
            let here = route.at(fig.d);
            // Facing back up the road: the other way round, so the road
            // climbs where it fell and a bend turns the other way.
            let way = if fig.back { -1.0 } else { 1.0 };
            let grade = way * route.grade(fig.d) / 100.0;
            let (h_sin, h_cos) = (
                way as f32 * here.heading.sin() as f32,
                way as f32 * here.heading.cos() as f32,
            );
            let flat_right = [h_cos, 0.0, h_sin];
            let fwd_r = norm([h_sin, grade as f32, -h_cos]);
            let flat_up = cross(flat_right, fwd_r);
            // Lean into bends, and rock a little with each pedal stroke.
            let turn = way
                * wrap_angle(route.at(fig.d + 4.0).heading - route.at(fig.d - 4.0).heading)
                / 8.0;
            let lean = ((fig.speed * fig.speed * turn / 9.81).atan() * 0.8).clamp(-0.5, 0.5) as f32
                + 0.018 * fig.crank.sin();
            let (ls, lc) = lean.sin_cos();
            let up_r = add(scale(flat_up, lc), scale(flat_right, ls));
            let right = sub(scale(flat_right, lc), scale(flat_up, ls));
            let (rx, rz, re) = lane(fig.d, fig.lateral);
            let pos = rp(rx, re + 0.02, rz);
            let stance = self.stances.update(
                fig.key,
                dt as f32,
                grade as f32,
                fig.speed as f32,
                fig.effort,
                fig.pedalling,
            );
            let j = fig.jersey;
            let pose = mesh::RiderPose {
                pos,
                fwd: fwd_r,
                up: up_r,
                right,
                crank: fig.crank,
                wheel: ((way * fig.d / 0.34) % std::f64::consts::TAU) as f32,
                jersey: srgb(j.r(), j.g(), j.b()),
                stand: stance.stand,
                tuck: stance.tuck,
                effort: stance.effort,
                time: (self.time % 3600.0) as f32,
            };
            let joints = mesh::joints(&pose);
            let bikes = if coarse {
                &mut coarse_bikes
            } else {
                &mut rider
            };
            // This rider's own bike, or the scene's, on their wheels or the
            // ones it has always had.
            let (frame, colour) = match fig.bike {
                Some(Bike::Aero) => (
                    Some(aero_bike::Model::Aero),
                    fig.paint.or(scene.bike).unwrap_or([200, 200, 200]),
                ),
                Some(Bike::Climbing) => (
                    Some(aero_bike::Model::Climbing),
                    fig.paint.or(scene.bike).unwrap_or([200, 200, 200]),
                ),
                Some(Bike::Classic) => (None, [0; 3]),
                None => match scene.bike {
                    Some(c) => (Some(aero_bike::Model::Aero), fig.paint.unwrap_or(c)),
                    None => (None, [0; 3]),
                },
            };
            let wheels = aero_bike::Wheels::ridden(fig.look.wheels, frame);
            let far = usize::from(i > 0);
            match frame {
                Some(model) => {
                    let pieces = self.aero_pieces(scene.bottle, model, wheels);
                    pieces[far].place(&pose, &joints, srgb(colour[0], colour[1], colour[2]), bikes);
                }
                None => {
                    let b = scene.bottle;
                    let bottle = srgb(b[0], b[1], b[2]);
                    if wheels == aero_bike::Wheels::Alloy {
                        bikes.extend(mesh::bike_with(&pose, &joints, bottle).v);
                    } else {
                        // The classic frame on other wheels.
                        bikes.extend(mesh::bike_with_wheels(&pose, &joints, bottle, false).v);
                        let pieces = self.aero_pieces(scene.bottle, aero_bike::Model::Aero, wheels);
                        pieces[far].place_wheels(&pose, &joints, bikes);
                    }
                }
            }
            // Each rider's own kit, or the usual one.
            let mut kit = body::DEFAULT_KIT;
            if let Some(worn) = &fig.kit {
                for (slot, c) in worn.iter().enumerate() {
                    kit[slot + 1] = srgb(c[0], c[1], c[2]);
                }
            }
            kit[body::JERSEY] = pose.jersey;
            kit[body::SECOND] = srgb(fig.look.second[0], fig.look.second[1], fig.look.second[2]);
            kit[body::DESIGN] = [f32::from(fig.look.design), 0.0, 0.0];
            let skin = (body::skinning(&self.rest_inverse, &joints), kit);
            if coarse {
                coarse_skins.push(skin);
            } else {
                skins.push(skin);
            }
            if i == 0 && !coarse {
                own_bike = rider.len() / mesh::VERTEX_STRIDE;
                own_centre = Some(add(pos, scale(up_r, 0.9)));
            } else {
                companions.push(pos);
            }
            // An oval along the bike: wheels 1 m apart, 0.66 m across.
            let along = norm([fwd_r[0], 0.0, fwd_r[2]]);
            rider_shadow.extend_from_slice(&[
                pos[0],
                pos[1] + 0.02,
                pos[2],
                0.33,
                along[0] * 0.95,
                along[2] * 0.95,
            ]);
            if i == 0 {
                lamp_pos = add(add(pos, scale(up_r, 1.0)), scale(fwd_r, 0.7));
                lamp_dir = norm(add(scale(fwd_r, 14.0), scale(up_r, -1.1)));
            }
            if fig.tag.is_some() || fig.bubble.is_some() {
                tags.push((
                    add(pos, [0.0, 2.0, 0.0]),
                    fig.tag.clone().unwrap_or_default(),
                    fig.tag_alpha,
                    fig.bubble,
                    fig.workout,
                ));
            }
        }

        self.stances.keep(scene.riders.iter().map(|f| f.key));

        rider.extend(walls.v);

        // --- roadside posts and kilometre banners --------------------------
        let mut posts = Vec::new();
        let mut reflectors = Vec::new();
        let mut planks = Vec::new();
        let mut lettering = mesh::Mesh::default();
        let (post_lo, post_hi) = road_window(d, looks_back, 20.0, 700.0);
        let mut k = (post_lo / 50.0).ceil() as i64;
        while (k as f64) * 50.0 < post_hi {
            let ps = k as f64 * 50.0;
            let p = route.at(ps);
            for side in [-1.0, 1.0] {
                let pos = rp(
                    p.x + side * 4.9 * p.heading.cos(),
                    p.ele,
                    p.z - side * 4.9 * p.heading.sin(),
                );
                posts.extend_from_slice(&[
                    pos[0], pos[1], pos[2], 0.0, 0.11, 1.05, 0.75, 0.75, 0.72,
                ]);
                // A red reflector on the right, white on the left.
                let c = if side > 0.0 {
                    [0.7, 0.03, 0.02]
                } else {
                    [0.7, 0.7, 0.66]
                };
                reflectors.extend_from_slice(&[
                    pos[0],
                    pos[1] + 0.8,
                    pos[2],
                    0.0,
                    0.118,
                    0.15,
                    c[0],
                    c[1],
                    c[2],
                ]);
            }
            k += 1;
        }
        let (ban_lo, ban_hi) = road_window(d, looks_back, 10.0, 500.0);
        for (ks, text) in route.banners(ban_lo, ban_hi) {
            let p = route.at(ks);
            for side in [-1.0, 1.0] {
                // Reaching well into the ground, wherever it lies.
                let pos = rp(
                    p.x + side * 5.4 * p.heading.cos(),
                    p.ele - 3.0,
                    p.z - side * 5.4 * p.heading.sin(),
                );
                posts
                    .extend_from_slice(&[pos[0], pos[1], pos[2], 0.0, 0.3, 8.3, 0.03, 0.03, 0.035]);
            }
            let centre = rp(p.x, p.ele + 3.9, p.z);
            planks.extend_from_slice(&[
                centre[0],
                centre[1],
                centre[2],
                -p.heading as f32,
                11.1,
                1.2,
                0.02,
                0.022,
                0.028,
            ]);
            // An accent stripe along the banner's lower edge.
            planks.extend_from_slice(&[
                centre[0],
                centre[1] - 0.09,
                centre[2],
                -p.heading as f32,
                11.3,
                0.1,
                0.72,
                0.16,
                0.03,
            ]);
            // The lettering on the banner's face, towards the riders coming.
            let right = [p.heading.cos() as f32, 0.0, p.heading.sin() as f32];
            let face = [-(p.heading.sin() as f32), 0.0, p.heading.cos() as f32];
            // (The banner's plank is 0.03 thick before its width scales it.)
            let at = add(
                add(centre, [0.0, 0.6, 0.0]),
                scale(face, 0.03 * 11.1 + 0.02),
            );
            let height = if lettering::width(&text, 0.62) > 10.4 {
                0.5
            } else {
                0.62
            };
            lettering::paint(
                &mut lettering,
                &text,
                at,
                right,
                [0.0, 1.0, 0.0],
                height,
                [0.82, 0.82, 0.8],
            );
        }
        rider.extend(lettering.v);

        // --- fences along the fields -----------------------------------------
        let spec = route.scenery.spec();
        let fence_sides: &[f64] = if spec.fences {
            spec.edge_sides(self.water_side)
        } else {
            &[]
        };
        let wood = [0.17, 0.125, 0.085];
        for &side in fence_sides {
            let spacing = 3.2;
            let mut prev: Option<V3> = None;
            let (fence_lo, fence_hi) = road_window(d, looks_back, 30.0, 320.0);
            let mut k = (fence_lo / spacing).floor() as i64;
            while (k as f64) * spacing < fence_hi {
                let fs = k as f64 * spacing;
                k += 1;
                // Fenced stretches come and go: fields, then open meadow.
                let stretch = (fs / 140.0).floor() as i64;
                let fenced = terrain_hash(stretch, side as i64, route.seed) % 5 < 2;
                if !fenced {
                    prev = None;
                    continue;
                }
                let p = route.at(fs);
                let lateral = side * 8.4;
                let (wx, wz) = (
                    p.x + lateral * p.heading.cos(),
                    p.z - lateral * p.heading.sin(),
                );
                // On the ground as drawn; none on a steep bank beside the road.
                let ground = self
                    .land
                    .as_ref()
                    .and_then(|l| l.ground(wx, wz))
                    .unwrap_or(p.ele - 0.3);
                if (ground - p.ele).abs() > 1.2 {
                    prev = None;
                    continue;
                }
                let pos = rp(wx, ground - 0.3, wz);
                posts.extend_from_slice(&[
                    pos[0],
                    pos[1],
                    pos[2],
                    -p.heading as f32,
                    0.13,
                    1.55,
                    wood[0],
                    wood[1],
                    wood[2],
                ]);
                if let Some(a) = prev {
                    let (dx, dz) = (pos[0] - a[0], pos[2] - a[2]);
                    let span = (dx * dx + dz * dz).sqrt();
                    let rot = (-dz).atan2(dx);
                    for rail in [0.8f32, 1.22] {
                        planks.extend_from_slice(&[
                            (a[0] + pos[0]) / 2.0,
                            (a[1] + pos[1]) / 2.0 + rail,
                            (a[2] + pos[2]) / 2.0,
                            rot,
                            span + 0.1,
                            0.11,
                            wood[0] * 1.15,
                            wood[1] * 1.15,
                            wood[2] * 1.15,
                        ]);
                    }
                }
                prev = Some(pos);
            }
        }

        // --- birds wheeling over the road ahead ------------------------------
        if scene.sky.time != TimeOfDay::Night
            && matches!(scene.sky.weather, Weather::Clear | Weather::Cloudy)
        {
            let block = ((d + if looks_back { -150.0 } else { 150.0 }) / 700.0).floor();
            let centre_s = block * 700.0 + 420.0;
            let c = route.at(centre_s);
            let seed = terrain_hash(block as i64, 7, route.seed);
            let side = if seed & 1 == 0 { 1.0 } else { -1.0 };
            let (bx, bz) = (
                c.x + side * 60.0 * c.heading.cos(),
                c.z - side * 60.0 * c.heading.sin(),
            );
            let t = self.time as f32;
            let dark = [0.02, 0.02, 0.025];
            let mut m = mesh::Mesh::default();
            for b in 0..7 {
                let fb = b as f32;
                let phase = fb * 0.9 + (seed % 100) as f32;
                let radius = 28.0 + 9.0 * fb;
                let a = t * (0.22 - 0.012 * fb) + phase;
                let centre = rp(bx, c.ele + 38.0 + 5.0 * b as f64, bz);
                let pos = add(
                    centre,
                    [
                        a.cos() * radius,
                        (t * 0.4 + fb).sin() * 3.0,
                        a.sin() * radius,
                    ],
                );
                // Flying along the circle, banking into it, wings beating.
                let fwd_b = [-a.sin(), 0.0, a.cos()];
                let out = [a.cos(), 0.0, a.sin()];
                let flap = (t * 7.0 + fb * 1.7).sin() * 0.45;
                let body = scale(fwd_b, 0.35);
                for wing in [-1.0f32, 1.0] {
                    let tip = add(
                        pos,
                        add(scale(out, wing * 0.85), [0.0, flap + 0.12 * wing, 0.0]),
                    );
                    m.tri(add(pos, body), tip, sub(pos, body), dark);
                }
            }
            rider.extend(m.v);
        }

        let shadow_verts = (rider.len() / mesh::VERTEX_STRIDE) as i32;

        let look = look(route.scenery, scene.sky);
        let cam_vel = {
            let h = route.at(d);
            let v = scene.riders.first().map(|r| r.speed).unwrap_or(0.0) as f32;
            let v = if looks_back { -v } else { v };
            [
                h.heading.sin() as f32 * v,
                0.0,
                -(h.heading.cos() as f32) * v,
            ]
        };
        let (water, snow) = match &self.terrain {
            Some(t) => (
                t.water.map(|w| w as f32).unwrap_or(-1.0e9),
                // Only the Alps climb above the snow line.
                if route.scenery.spec().snow {
                    t.snow as f32
                } else {
                    1.0e9
                },
            ),
            None => (-1.0e9, 1.0e9),
        };
        let (light_vp, shadow_texels) =
            shadow_cascades(eye, fwd, look.sun_dir, graphics.shadow_res() as f32);
        let close_vp =
            own_centre.map(|c| close_cascade(c, look.sun_dir, graphics.close_shadow_res() as f32));
        // A rider and bike: 1.8 m tall, 1.7 m long.
        let far_movers = companions
            .iter()
            .any(|&p| !casts_within(&light_vp[0], p, 1.8, 1.0, 1.0 / CASCADES[0].1, 0.88));
        let frame = FrameData {
            light_vp,
            shadow_texels,
            far_movers,
            close_vp,
            own_bike,
            vp,
            inv_vp,
            cam: eye,
            fwd,
            sun: look.sun_dir,
            look,
            time: self.time as f32,
            origin,
            fields: route.scenery.spec().fields,
            paddies: route.scenery.spec().paddies,
            snowy: route.scenery.spec().snow,
            water,
            snow,
            road,
            rider,
            skins,
            coarse_skins,
            coarse_bikes,
            shadow_verts,
            posts,
            reflectors,
            planks,
            rider_shadow,
            cam_vel,
            quality,
            graphics,
            render_scale: render_scale.clamp(0.25, 1.0),
            glass: glass
                .iter()
                .map(|(r, radius)| {
                    (
                        [
                            r.left() - rect.left(),
                            r.top() - rect.top(),
                            r.width(),
                            r.height(),
                        ],
                        *radius,
                    )
                })
                .collect(),
            sea: route.scenery.spec().water == crate::scenery::Water::Sea,
            lamp_pos,
            lamp_dir,
            terrain: upload,
            far,
            route_id: route.id.clone(),
        };

        let state = self.gl.clone();
        let frame = Arc::new(frame);
        let cb = egui_glow::CallbackFn::new(move |info, p| {
            if let Ok(mut st) = state.lock() {
                st.paint(p.gl(), &info, &frame);
            }
        });
        painter.add(egui::PaintCallback {
            rect,
            callback: Arc::new(cb),
        });

        for (p, text, alpha, bubble, workout) in tags {
            if let Some((x, y, w)) = project(&vp, p, rect.width(), rect.height()) {
                let at = Pos2::new(rect.left() + x, rect.top() + y);
                if !text.is_empty() {
                    crate::world::name_tag(painter, at, &text, w as f64, alpha, workout);
                }
                let tag_alpha = if text.is_empty() {
                    0.0
                } else {
                    alpha.unwrap_or(1.0)
                };
                crate::world::tag_bubble(painter, at, tag_alpha, bubble);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// GL side

struct Program {
    id: glow::Program,
    locs: HashMap<&'static str, Option<glow::UniformLocation>>,
}

impl Program {
    unsafe fn loc(
        &mut self,
        gl: &glow::Context,
        name: &'static str,
    ) -> Option<&glow::UniformLocation> {
        let id = self.id;
        self.locs
            .entry(name)
            .or_insert_with(|| unsafe { gl.get_uniform_location(id, name) })
            .as_ref()
    }
    unsafe fn f1(&mut self, gl: &glow::Context, name: &'static str, v: f32) {
        unsafe { gl.uniform_1_f32(self.loc(gl, name), v) }
    }
    unsafe fn i1(&mut self, gl: &glow::Context, name: &'static str, v: i32) {
        unsafe { gl.uniform_1_i32(self.loc(gl, name), v) }
    }
    unsafe fn f2(&mut self, gl: &glow::Context, name: &'static str, x: f32, y: f32) {
        unsafe { gl.uniform_2_f32(self.loc(gl, name), x, y) }
    }
    unsafe fn v3(&mut self, gl: &glow::Context, name: &'static str, v: V3) {
        unsafe { gl.uniform_3_f32(self.loc(gl, name), v[0], v[1], v[2]) }
    }
    unsafe fn m4(&mut self, gl: &glow::Context, name: &'static str, m: &M4) {
        unsafe { gl.uniform_matrix_4_f32_slice(self.loc(gl, name), false, m) }
    }
}

struct Buffers {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    /// Instance buffer, if instanced.
    ibo: Option<glow::Buffer>,
    ebo: Option<glow::Buffer>,
    /// The type of the indices in `ebo` (`UNSIGNED_SHORT` or `UNSIGNED_INT`).
    index_type: u32,
    /// Vertices, or with `ebo` indices, to draw.
    count: i32,
    instances: i32,
    /// How many of the instances (nearest first) cast a shadow into each
    /// cascade, for trees (see `split_scattered`).
    shadowed: [i32; 2],
}

/// One variant of grass tuft and where its tufts grow. Each frame the tuft
/// pass (`GRASS_TUFT_VS`) works out each tuft once from its seed, into
/// `draw`'s instance buffer, which the tuft's vertices then read.
struct Tufts {
    draw: Buffers,
    /// Where each block of the patch (`GRASS_GRID` a side, row by row)
    /// starts among the tufts, and where the last ends: the seeds are
    /// sorted by block, so a block out of view is skipped in one piece.
    blocks: Vec<i32>,
    /// The seeds (position in the patch (2), rotation, random), as points
    /// for the tuft pass.
    seeds_vao: glow::VertexArray,
    seeds: glow::Buffer,
}

/// Floats per tuft out of the tuft pass: foot and size, angle and bend,
/// blade colour.
const TUFT_FLOATS: usize = 12;

/// A texture that can be drawn into.
/// The road map (`ROAD_MAP`): two textures filled together.
struct RoadMap {
    fbo: glow::Framebuffer,
    /// Grain, patches, the patches' finest octaves and wear.
    a: glow::Texture,
    /// The noise the cracks follow.
    b: glow::Texture,
}

struct Target {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: i32,
    h: i32,
}

/// How the scene and its blurred copies keep their colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Colour {
    /// Floating point red, green and blue packed in 32 bits (11, 11 and 10
    /// bits, no alpha, which nothing reads): half the memory traffic of
    /// `Half` for the same range, keeping 6 significant bits of red and
    /// green and 5 of blue (seen through the tonemapping, no banding).
    Packed,
    /// Half floats, red, green, blue and an unused alpha: 64 bits.
    Half,
    /// 8 bits a channel, encoded for the screen by the scene shaders.
    Bytes,
}

impl Colour {
    /// Internal format, format and type for a texture of this colour.
    fn texture(self) -> (u32, u32, u32) {
        match self {
            Colour::Packed => (glow::R11F_G11F_B10F, glow::RGB, glow::HALF_FLOAT),
            Colour::Half => (glow::RGBA16F, glow::RGBA, glow::HALF_FLOAT),
            Colour::Bytes => (glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
        }
    }
}

/// Off-screen buffers the size of the view.
struct Targets {
    w: i32,
    h: i32,
    samples: i32,
    /// The samples asked for when these were made (`samples` may be fewer:
    /// the driver could not do more).
    asked: i32,
    /// Floating point colour; otherwise the scene shaders encode for the
    /// screen themselves.
    hdr: bool,
    /// The scene is drawn here: into multisampled buffers when its edges
    /// are smoothed...
    scene_fbo: glow::Framebuffer,
    /// ...and resolved into textures that later passes read (without
    /// smoothing it is drawn into them, `scene_fbo` being this).
    resolve_fbo: glow::Framebuffer,
    color_tex: glow::Texture,
    depth_tex: glow::Texture,
    /// Without smoothing, a copy of the scene for the water to look into.
    water_copy: Option<SceneCopy>,
    /// Everything above, to delete.
    made: Made,
    /// Progressively smaller and blurrier copies of the scene.
    down: Vec<Target>,
    up: Vec<Target>,
    /// How much of each 4x4 block of the scene is open sky, for the light
    /// shafts: small enough to stay in the graphics card's cache as they
    /// march across it, where the full-size depth image does not.
    sky: Target,
    rays: Target,
}

struct SceneCopy {
    fbo: glow::Framebuffer,
    color: glow::Texture,
    depth: glow::Texture,
}

/// GL objects made together, deleted together.
#[derive(Default)]
struct Made {
    fbos: Vec<glow::Framebuffer>,
    textures: Vec<glow::Texture>,
    renderbuffers: Vec<glow::Renderbuffer>,
}

impl Made {
    unsafe fn delete(&self, gl: &glow::Context) {
        unsafe {
            for &f in &self.fbos {
                gl.delete_framebuffer(f);
            }
            for &t in &self.textures {
                gl.delete_texture(t);
            }
            for &r in &self.renderbuffers {
                gl.delete_renderbuffer(r);
            }
        }
    }
}

struct ShadowMaps {
    res: i32,
    /// The two cascades, then the close-up map around your rider.
    fbo: [glow::Framebuffer; 3],
    tex: [glow::Texture; 3],
    close_res: i32,
    /// What the far cascade's map holds, or none when it has to be drawn
    /// afresh (new maps, new land, shadows turned back on).
    far: Option<FarCascade>,
}

impl ShadowMaps {
    /// The sun's view the view reads the far cascade with: the one its map
    /// was drawn with.
    fn far_vp(&self, f: &FrameData) -> M4 {
        self.far.map_or(f.light_vp[1], |h| h.vp)
    }
}

/// How strong the shafts of light are this frame (0: none drawn), and where
/// the sun is in the picture (0..1 across and up).
/// How many rows of the scene, counted from the bottom of a picture `h`
/// rows high, the water can see through to: those below the horizon, where
/// all of the water lies (seen from above it), and enough above for its
/// refraction to look up into (it looks at most 0.07 of the picture to the
/// side). The rest need not be copied for it.
fn water_rows(inv_vp: &M4, cam: V3, level: Option<f32>, h: i32) -> i32 {
    // From below the water (never when riding), all of it.
    if level.is_none_or(|l| cam[1] <= l) {
        return h;
    }
    // How steeply the view looks up at screen point (x, y), from -1 to 1.
    let up = |x: f32, y: f32| {
        let at = |z: f32| {
            let p = transform(inv_vp, [x, y, z, 1.0]);
            [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
        };
        let d = sub(at(0.0), at(-1.0));
        d[1] / len(d).max(1e-9)
    };
    // The horizon's height at the left and right edges (a straight line
    // between them): the highest point where the view turns from down to up.
    let mut top = -1.0f32;
    for x in [-1.0, 1.0] {
        if up(x, 1.0) <= 0.0 {
            return h; // looking down at the whole picture
        }
        if up(x, -1.0) > 0.0 {
            continue; // all sky at this edge
        }
        let (mut lo, mut hi) = (-1.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if up(x, mid) > 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        top = top.max(hi);
    }
    let rows = ((top * 0.5 + 0.5 + 0.08) * h as f32).ceil() as i32 + 2;
    rows.clamp(0, h)
}

fn sun_rays(f: &FrameData, hdr: bool) -> (f32, [f32; 2]) {
    let sun_clip = transform(
        &f.vp,
        [
            f.cam[0] + f.sun[0] * 1000.0,
            f.cam[1] + f.sun[1] * 1000.0,
            f.cam[2] + f.sun[2] * 1000.0,
            1.0,
        ],
    );
    if sun_clip[3] > 0.0 && hdr && f.quality != Quality::Low {
        let (x, y) = (sun_clip[0] / sun_clip[3], sun_clip[1] / sun_clip[3]);
        let off = x.abs().max(y.abs());
        let rays = f.look.rays * (1.0 - ((off - 0.9) / 0.8).clamp(0.0, 1.0));
        (rays, [x * 0.5 + 0.5, y * 0.5 + 0.5])
    } else {
        (0.0, [0.5, 0.5])
    }
}

/// How far a tree's shadow can reach along the ground with the sun at
/// `sun_y` (the sine of its height): the tallest trees are about 30 m.
fn shadow_reach(sun_y: f32) -> f32 {
    let s = sun_y.clamp(0.05, 1.0);
    (30.0 * (1.0 - s * s).sqrt() / s).min(400.0)
}

/// The noise texture's values: random, evenly spread, one byte per texel.
fn noise_values() -> Vec<u8> {
    (0..NOISE_SIZE * NOISE_SIZE)
        .map(|i| {
            // A well-mixed hash of the texel's index (splitmix64).
            let mut z = (i as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 56) as u8
        })
        .collect()
}

/// The parts of the ground map to work out when the square it holds moves
/// from corner `old` to `new` (world metres; see `ground_pass`): the ground
/// newly inside, as texel rectangles (x, y, width, height) of at most
/// `GROUND_MAP_PIECE` texels each, wrapped round the map. None when it has
/// moved so far that all of it is new.
fn ground_map_todo(old: [i64; 2], new: [i64; 2]) -> Option<Vec<[i32; 4]>> {
    let size = GROUND_MAP_SIZE as i64;
    let (dx, dy) = (new[0] - old[0], new[1] - old[1]);
    if dx.abs() >= size || dy.abs() >= size {
        return None;
    }
    // World spans along one axis newly inside: [start, end).
    let band = |d: i64, old: i64, new: i64| {
        if d > 0 {
            Some((old + size, new + size))
        } else if d < 0 {
            Some((new, old))
        } else {
            None
        }
    };
    let mut world = Vec::new();
    if let Some(xs) = band(dx, old[0], new[0]) {
        world.push((xs, (new[1], new[1] + size)));
    }
    if let Some(ys) = band(dy, old[1], new[1]) {
        world.push(((new[0], new[0] + size), ys));
    }
    // A world span as one or two texel spans, wrapped round the map.
    let wrap = |(a, b): (i64, i64)| -> Vec<(i32, i32)> {
        let start = a.rem_euclid(size);
        let len = b - a;
        if start + len <= size {
            vec![(start as i32, len as i32)]
        } else {
            vec![
                (start as i32, (size - start) as i32),
                (0, (start + len - size) as i32),
            ]
        }
    };
    let mut out = Vec::new();
    for (xs, ys) in world {
        for (x, w) in wrap(xs) {
            for (y, h) in wrap(ys) {
                // In strips small enough to work out in a frame.
                let rows = (GROUND_MAP_PIECE / w as i64).clamp(1, h as i64) as i32;
                let mut y0 = y;
                while y0 < y + h {
                    let hh = rows.min(y + h - y0);
                    out.push([x, y0, w, hh]);
                    y0 += hh;
                }
            }
        }
    }
    Some(out)
}

/// Where the land window is centred: well ahead of the camera, so the
/// road is built far into the distance.
fn look_ahead(cx: f64, cz: f64, yaw: f64) -> (f64, f64) {
    (cx + yaw.sin() * 450.0, cz + yaw.cos() * 450.0)
}

/// Whether the land window centred at `origin` should be rebuilt around
/// `ahead`: once the point it was centred on has moved 320 m away. (The
/// camera itself is 450 m from a fresh window's centre, so measuring from it
/// rebuilt the land as soon as each window arrived.)
fn needs_new_window(ahead: (f64, f64), origin: (f64, f64)) -> bool {
    ((ahead.0 - origin.0).powi(2) + (ahead.1 - origin.1).powi(2)).sqrt() > 320.0
}

#[derive(Default)]
struct GlState {
    ready: bool,
    /// The rider's sculpted body, made on the first frame.
    skin: Option<Buffers>,
    /// The bike in Settings' preview of your rider, refilled each frame.
    preview_bike: Option<Buffers>,
    /// Where the preview is drawn smooth before it goes on the screen.
    preview_target: Option<preview::PreviewTarget>,
    skin_tried: bool,
    /// The coarse body, and whether it has been tried.
    coarse_skin: Option<Buffers>,
    coarse_tried: bool,
    /// Vertices of `rider` that cast a shadow.
    shadow_verts: i32,
    pub error: Option<String>,
    programs: HashMap<&'static str, Program>,
    sky_vao: Option<glow::VertexArray>,
    /// A 1 x 1 picture for [`Self::touch`].
    touch_target: Option<Target>,
    terrain: Option<Buffers>,
    /// The distant land (`FarData`), its vertices moved to the render
    /// origin they were uploaded for.
    far: Option<Buffers>,
    far_data: Option<Arc<FarData>>,
    far_origin: (f64, f64),
    road: Option<Buffers>,
    water: Option<Buffers>,
    /// The water's height, when there is water.
    water_level: Option<f32>,
    /// The mountains beyond the distant land, from its centre (the
    /// triangles are the same for every mesh), and its sectors' boxes
    /// (`mountains::sectors`).
    mountains: Option<Buffers>,
    mountain_sectors: Vec<terrain::Tile>,
    /// Object meshes, indexed by the `OBJ_` constants.
    objects: Vec<Buffers>,
    /// All instances of the current terrain window, per kind; split into
    /// near and far each frame.
    scattered: [Vec<f32>; KINDS],
    blobs: Option<Buffers>,
    rider_blob: Option<Buffers>,
    /// Distant trees' cards (one per kind of tree) and their pictures
    /// (colour and normals), once made.
    cards: Vec<Buffers>,
    /// Random values for the ground's and road's noise (see `NOISE_TEX`).
    noise_tex: Option<glow::Texture>,
    /// Card shadows of trees out of view that would be cards in it.
    shadow_cards: Vec<Buffers>,
    card_tex: Option<Vec<[glow::Texture; 3]>>,
    card_tex_failed: bool,
    /// The cards' textures handed over so far, one a frame.
    card_upload: Vec<glow::Texture>,
    /// Room on the graphics card for every card texture, made before the
    /// pictures are ready (while the land is still being built, out of
    /// sight): the driver finding 150 MB is what stuttered, not the copying.
    card_room: Vec<glow::Texture>,
    /// Each tree's level of detail, by where it stands in the world (in
    /// tenths of a metre), and the frame count for forgetting trees no
    /// longer in view.
    tree_states: HashMap<(i64, i64), TreeState>,
    lod_frame: u64,
    lod_clock: Option<std::time::Instant>,
    /// Grass tuft variants, each with its own share of the instances.
    grass: Vec<Tufts>,
    /// The sparse ring of grass around the dense patch.
    grass_ring: Vec<Tufts>,
    grass_for: Option<usize>,
    rain: Option<Buffers>,
    /// Terrain heights for placing grass: height, road distance, forest.
    height_tex: Option<glow::Texture>,
    /// Half size, cell size and cells per side of the height texture.
    height_map: V3,
    targets: Option<Targets>,
    /// Off-screen rendering is not possible here: draw straight to the screen.
    direct: bool,
    shadow_maps: Option<ShadowMaps>,
    /// Reads a shadow map's depths rather than comparing them.
    depth_sampler: Option<glow::Sampler>,
    /// Cloud shadows for the deck above the view, made once per frame.
    cloud_map: Option<Target>,
    cloud_map_failed: bool,
    /// The road's slowly changing noise near the rider (`road_pass`), the
    /// first row its window holds (rows counted from the route's start,
    /// `ROAD_MAP_PER_M` a metre), and where along the road it can be read.
    road_map: Option<RoadMap>,
    road_map_failed: bool,
    road_g0: Option<i64>,
    road_win: [f32; 2],
    /// The haze's colour each way, worked out once a frame (`haze_pass`).
    haze_map: Option<Target>,
    haze_map_failed: bool,
    /// The final colour pass's tonemap and grade worked out ahead
    /// (`grade_lut_pass`): the 3D texture, and the look it holds.
    grade_lut: Option<glow::Texture>,
    grade_lut_failed: bool,
    grade_lut_look: Option<[f32; 9]>,
    /// The ground's large-scale noise for the terrain window (`GROUND_MAP`),
    /// and the window origin it was worked out for.
    ground_map: Option<Target>,
    ground_map_failed: bool,
    /// The world corner of the square the ground map holds (whole metres),
    /// once it has been filled.
    ground_min: Option<[i64; 2]>,
    /// Parts of the ground map still to work out (texel rectangles: x, y,
    /// width, height), one a frame.
    ground_todo: Vec<[i32; 4]>,
    /// Its centre and half size in cloud-deck coordinates (0: no map).
    cloud_box: V3,
    /// The terrain's tiles, to draw only those in view.
    tiles: Vec<terrain::Tile>,
    /// Timing the passes on the GPU (for `--bench`).
    timing: bool,
    /// Counting what the passes draw as well (`--bench --counts`).
    counting: bool,
    timers: Option<Timers>,
    timers_failed: bool,
    /// Milliseconds the GPU last spent on shadows, the scene and finishing.
    gpu_ms: Option<[f32; STAGES]>,
    /// What each stage of the last timed frame drew (see [`StageCounts`]),
    /// where the driver counts it.
    counts: Option<[StageCounts; STAGES]>,
    /// Milliseconds the last frame's drawing commands took to issue.
    paint_ms: f32,
    /// How many times the land has been uploaded (for `--bench`).
    land_uploads: u32,
    /// What arrived on the graphics card since the benchmark last asked:
    /// uploads and new buffers, to name the cause of a slow frame.
    events: Vec<String>,
    /// Whether the cards of distant trees have been drawn yet.
    cards_drawn: bool,

    /// The land as drawn, for where shadows fall on it.
    land: Option<Arc<TerrainData>>,
    /// GPU timestamps around egui's drawing and the 3D view (for `--bench`).
    marks: Option<Marks>,
    marks_failed: bool,
    /// Milliseconds the GPU last spent outside the 3D view: drawing the
    /// rest of the screen (egui), and showing the frame.
    other_ms: Option<[f32; 2]>,
}

/// GPU timestamps for a few frames in flight: when egui starts drawing a
/// frame, when the 3D view starts and ends, and when egui is done.
struct Marks {
    q: Vec<[glow::Query; 4]>,
    /// Which of each frame's timestamps were recorded.
    issued: Vec<[bool; 4]>,
    frame: usize,
    /// When the last frame read back was done, to time its showing.
    last_end: Option<u64>,
}
const MARK_BEGIN: usize = 0;
const MARK_3D: usize = 1;
const MARK_3D_DONE: usize = 2;
const MARK_END: usize = 3;

/// Stages of a frame timed on the GPU: shadows, trees and objects, ground
/// and road (with the mountains), grass, the rest of the scene (shadow
/// blobs), the sky, the water (with its copy of the scene, and rain), and
/// the finishing pass in four: resolving the smoothed scene, the blur
/// pyramid (glow and frosted glass), the light shafts, and combining it all
/// onto the screen.
pub const STAGES: usize = 11;
pub const STAGE_SKY: usize = 5;
pub const STAGE_WATER: usize = 6;
/// The first of the finishing pass's stages.
pub const STAGE_FINISHING: usize = 7;
const STAGE_BLUR: usize = 8;
const STAGE_RAYS: usize = 9;
const STAGE_COMBINE: usize = 10;

/// GPU timer queries for the stages of a frame, a few frames deep so
/// results are read without waiting for the GPU.
struct Timers {
    q: Vec<[glow::Query; STAGES]>,
    /// Counting queries alongside (none if the driver has none), one for
    /// each of `targets`.
    counted: Option<Vec<[[glow::Query; 4]; STAGES]>>,
    /// What is counted: triangles sent to be drawn, pixel samples that
    /// passed the depth test, and (where the driver has pipeline
    /// statistics) fragment and vertex shader runs.
    targets: Vec<u32>,
    used: Vec<bool>,
    frame: usize,
}

/// What one stage of a frame drew: the triangles it sent, the pixel
/// samples that passed the depth test (including ones later drawn over;
/// with multisampling, each sample counts), and how many times the
/// fragment shader ran (each pixel worked out, whether it was kept, drawn
/// over later or thrown away) and the vertex shader ran. Unlike the times, these are the same on any
/// graphics card.
#[derive(Clone, Copy, Default, Debug)]
pub struct StageCounts {
    pub triangles: u64,
    pub samples: u64,
    /// None where the driver has no pipeline statistics.
    pub fragments: Option<u64>,
    /// Vertex shader runs (None as for `fragments`): a vertex shared by
    /// several triangles of an indexed mesh may run once for them all.
    pub vertices: Option<u64>,
}

/// Index runs of the terrain tiles that `vp` can see, merged where they
/// follow each other: (byte offset, count).
/// With `eye`, the tiles nearest it come first.
fn visible_runs(vp: &M4, tiles: &[terrain::Tile], eye: Option<V3>) -> Vec<(i32, i32)> {
    let mut seen: Vec<&terrain::Tile> = Vec::with_capacity(tiles.len());
    for t in tiles {
        // Outside if all eight corners are beyond the same clip plane.
        let mut out = [true; 6];
        for c in 0..8 {
            let p = [
                if c & 1 == 0 { t.lo[0] } else { t.hi[0] },
                if c & 2 == 0 { t.lo[1] } else { t.hi[1] },
                if c & 4 == 0 { t.lo[2] } else { t.hi[2] },
                1.0,
            ];
            let q = transform(vp, p);
            let tests = [
                q[0] < -q[3],
                q[0] > q[3],
                q[1] < -q[3],
                q[1] > q[3],
                q[2] < -q[3],
                q[2] > q[3],
            ];
            for k in 0..6 {
                out[k] &= tests[k];
            }
        }
        if out.iter().any(|&o| o) {
            continue;
        }
        seen.push(t);
    }
    if let Some(e) = eye {
        // How far the eye is from the nearest point of each tile's box.
        let gap = |t: &terrain::Tile| {
            (0..3)
                .map(|k| (t.lo[k] - e[k]).max(e[k] - t.hi[k]).max(0.0).powi(2))
                .sum::<f32>()
        };
        seen.sort_by(|a, b| gap(a).total_cmp(&gap(b)));
    }
    let mut runs: Vec<(i32, i32)> = Vec::new();
    for t in seen {
        let (first, count) = (t.first as i32 * 4, t.count as i32);
        match runs.last_mut() {
            Some(r) if r.0 + r.1 * 4 == first => r.1 += count,
            _ => runs.push((first, count)),
        }
    }
    runs
}

fn bytes(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no invalid bit patterns and u8 has alignment 1.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

fn bytes_u32(v: &[u32]) -> &[u8] {
    // SAFETY: as above.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// A model's triangles (`N` floats a vertex, three vertices a triangle) as
/// each different vertex once, in the order first met, and the triangles
/// as indices into them. A vertex shared by several triangles (most of a
/// tree's or a grass blade's are) is then worked out once for them all
/// rather than once for each; the triangles and their order are unchanged.
fn weld<const N: usize>(v: &[f32]) -> (Vec<f32>, Vec<u32>) {
    let mut seen: HashMap<[u32; N], u32> = HashMap::new();
    let mut unique = Vec::new();
    let mut indices = Vec::with_capacity(v.len() / N);
    for vert in v.as_chunks::<N>().0 {
        let key = vert.map(f32::to_bits);
        let next = seen.len() as u32;
        let i = *seen.entry(key).or_insert_with(|| {
            unique.extend_from_slice(vert);
            next
        });
        indices.push(i);
    }
    (unique, indices)
}

// The first `KINDS` objects are the scattered kinds in `terrain`
// (`terrain::OBJECTS`), then the renderer's own below.
/// How far a retaining wall reaches below the road's edge at most.
const WALL_DEPTH: f32 = 25.0;
/// The length of a retaining wall's stone blocks along the road.
const WALL_BLOCK: f64 = 2.5;
/// The most the road may turn from one of its pieces to the next.
const ROAD_TURN_PER_PIECE: f64 = 3.0 * std::f64::consts::PI / 180.0;

/// The stretch of road (distances along the route) from `behind` metres
/// back from a rider at `d` to `ahead` metres on, the way they face.
fn road_window(d: f64, back: bool, behind: f64, ahead: f64) -> (f64, f64) {
    if back {
        (d - ahead, d + behind)
    } else {
        (d - behind, d + ahead)
    }
}

/// Where the road ahead of a rider at `d` is cut into pieces (distances
/// along the route): every 2.5 m close by, 5 m from 150 m ahead and 10 m
/// from 400 m, each at whole multiples of its step so the cuts stay where
/// they are on the road as the rider moves; and wherever the road turns
/// more than `ROAD_TURN_PER_PIECE` between two cuts (`heading` at a
/// distance), more cuts between them, one each time it has turned that much
/// again, so a bend is round at any distance.
fn road_slices(d: f64, back: bool, heading: impl Fn(f64) -> f64) -> Vec<f64> {
    // How far ahead of the rider `s` is, the way they face.
    let ahead = |s: f64| if back { d - s } else { s - d };
    let step = |s: f64| {
        if ahead(s) < 150.0 {
            2.5
        } else if ahead(s) < 400.0 {
            5.0
        } else {
            10.0
        }
    };
    let turn = |a: f64, b: f64| {
        let t = (b - a).rem_euclid(std::f64::consts::TAU);
        t.min(std::f64::consts::TAU - t)
    };
    let mut slices = Vec::new();
    let (lo, hi) = road_window(d, back, 25.0, 1100.0);
    let mut s = (lo / 2.5).floor() * 2.5;
    let mut h = heading(s);
    while s < hi {
        slices.push(s);
        let st = step(s);
        let next = ((s / st).floor() + 1.0) * st;
        let (hm, hn) = (heading((s + next) / 2.0), heading(next));
        // Through the middle too, so an S-bend is not taken for straight.
        if turn(h, hm) + turn(hm, hn) > ROAD_TURN_PER_PIECE * 0.5 {
            // How far the road has turned at points along the stretch, and
            // cuts where it has turned each equal share of the whole.
            const SAMPLES: usize = 16;
            let at = |j: usize| s + (next - s) * j as f64 / SAMPLES as f64;
            let mut turned = [0.0f64; SAMPLES + 1];
            let mut last = h;
            for j in 1..=SAMPLES {
                let hj = heading(at(j));
                turned[j] = turned[j - 1] + turn(last, hj);
                last = hj;
            }
            let whole = turned[SAMPLES];
            let pieces = ((whole / ROAD_TURN_PER_PIECE).ceil() as usize).clamp(1, 64);
            let mut j = 0;
            for i in 1..pieces {
                let share = whole * i as f64 / pieces as f64;
                while turned[j + 1] < share {
                    j += 1;
                }
                let part = (share - turned[j]) / (turned[j + 1] - turned[j]).max(1e-12);
                slices.push(s + (next - s) * (j as f64 + part) / SAMPLES as f64);
            }
        }
        s = next;
        h = hn;
    }
    slices
}

/// The retaining wall's stone blocks along the road between distances `s0`
/// and `s1` (one of the road's pieces): for each, where it starts and ends
/// as shares of the piece, and which block it is (its place along the road,
/// `WALL_BLOCK` apart).
fn wall_blocks(s0: f64, s1: f64) -> Vec<(f32, f32, i64)> {
    let len = s1 - s0;
    if len <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut a = s0;
    while a < s1 - 1e-6 {
        let block = (a / WALL_BLOCK + 1e-9).floor();
        let b = ((block + 1.0) * WALL_BLOCK).min(s1);
        out.push((
            ((a - s0) / len) as f32,
            ((b - s0) / len) as f32,
            block as i64,
        ));
        a = b;
    }
    out
}
const OBJ_POST: usize = KINDS;
const OBJ_PLANK: usize = KINDS + 1;
const OBJ_RIDER: usize = KINDS + 2;
const OBJ_PINE_FAR: usize = KINDS + 3;
const OBJ_BROAD_FAR: usize = KINDS + 4;
const OBJ_REFLECTOR: usize = KINDS + 5;
/// Each kind of tree, in the order of its cards, its meshes for trees
/// dissolving between levels and its meshes casting shadows only.
const TREES: [usize; TREE_COUNT] = terrain::kinds_in(&[Group::Tree]);
const TREE_COUNT: usize = terrain::count_in(&[Group::Tree]);
/// The trees' meshes again, for trees dissolving into or out of cards.
const TREE_FADES: [usize; TREE_COUNT] = run(KINDS + 6);
/// Trees out of view whose shadow falls into it: drawn only into the shadows.
const TREE_SHADOWS: [usize; TREE_COUNT] = run(KINDS + 6 + TREE_COUNT);
/// Pieces of dry-stone wall far off, as the far wall (`WALL_FAR_FROM`).
const OBJ_WALL_FAR: usize = KINDS + 6 + 2 * TREE_COUNT;
/// Every tree object casting shadows: the trees, then fading, then
/// shadow-only ones.
const TREE_CASTERS: [usize; 3 * TREE_COUNT] = {
    let mut a = [0; 3 * TREE_COUNT];
    let mut i = 0;
    while i < TREE_COUNT {
        a[i] = TREES[i];
        a[TREE_COUNT + i] = TREE_FADES[i];
        a[2 * TREE_COUNT + i] = TREE_SHADOWS[i];
        i += 1;
    }
    a
};
/// `N` object numbers in a row from `first`.
const fn run<const N: usize>(first: usize) -> [usize; N] {
    let mut a = [0; N];
    let mut i = 0;
    while i < N {
        a[i] = first + i;
        i += 1;
    }
    a
}
/// The full mesh of tree `t` (in the order of `TREES`).
fn tree_mesh(t: usize) -> mesh::Mesh {
    (terrain::OBJECTS[TREES[t]].model)()
}
/// Bushes, swaying with the trees.
const BUSHES: [usize; terrain::count_in(&[Group::Bush])] = terrain::kinds_in(&[Group::Bush]);
/// The farm buildings and houses.
const BUILDINGS: [usize; terrain::count_in(&[Group::Building])] =
    terrain::kinds_in(&[Group::Building]);
/// Small things standing still: rocks, bales, walls.
const STILL: [usize; terrain::count_in(&[Group::Still])] = terrain::kinds_in(&[Group::Still]);
/// Everything standing still, buildings and small things, in kind order.
const STANDING: [usize; terrain::count_in(&[Group::Building, Group::Still])] =
    terrain::kinds_in(&[Group::Building, Group::Still]);
/// Distances where trees change level of detail (`Quality::tree_lod`).
#[derive(Clone, Copy)]
struct TreeLod {
    card: f32,
}
/// How far each tree's own distances are shifted, at most, so trees
/// change level one at a time rather than along a line.
const LOD_JITTER: f32 = 6.0;
/// A tree changes level only this far past its distance, and changes back
/// only this far inside it, so it never flickers between the two.
const LOD_SLACK: f32 = 2.5;
/// Seconds a tree takes to dissolve from one level into the next.
const LOD_FADE_SECS: f32 = 0.45;
/// How far past its share a distant tree must be to be thinned out (or to
/// come back), so it never flickers.
const THIN_SLACK: f32 = 0.02;
/// Floats per instance of a tree changing level, and of a card: an
/// object's instance and the shares faded in and out (`LOD_FS`).
const FADE_STRIDE: usize = INSTANCE_STRIDE + 2;
const CARD_STRIDE: usize = FADE_STRIDE;

/// Which level of detail a tree is drawn at (`FULL`, `CARD` or `THINNED`),
/// the one it is leaving, and since when.
struct TreeState {
    level: u8,
    from: u8,
    since: f32,
    seen: u64,
}

/// A tree's levels of detail: its full mesh, a card, or thinned out of
/// distant forest (not drawn). There is no level between the mesh and the
/// card: a simpler mesh changing places with the full one showed, however
/// alike they were made.
const FULL: u8 = 0;
const CARD: u8 = 1;
const THINNED: u8 = 2;

/// What decides a tree's level of detail: its own distance to becoming a
/// card, how far it is across the ground (`d`) and in all (`dist`), and
/// `thin`: its share against the share of trees kept at that distance
/// (above 0, it is thinned out).
struct Reach {
    to_card: f32,
    thin: f32,
    d: f32,
    dist: f32,
}

/// The share of distant trees kept at `dist` metres: all of them up to
/// `THIN_FROM`, then fewer, down to 40% at the far edge.
fn keep_share(dist: f32) -> f32 {
    1.0 - 0.6 * ((dist - THIN_FROM) / (FAR_CULL - THIN_FROM)).clamp(0.0, 1.0)
}

/// The level of detail for a tree first seen (back in view, or new).
fn first_level(r: &Reach) -> u8 {
    if r.thin > 0.0 || r.dist > FAR_CULL - 60.0 {
        THINNED
    } else if r.d < r.to_card {
        FULL
    } else {
        CARD
    }
}

/// The level a tree at `level` moves to: it moves on only `LOD_SLACK` past
/// its distance and back only as far inside it, and is thinned out (or comes
/// back) only `THIN_SLACK` past its share, so it never flickers.
fn next_level(level: u8, r: &Reach) -> u8 {
    let mut l = level;
    loop {
        l = match l {
            FULL if r.d > r.to_card + LOD_SLACK => CARD,
            CARD if r.d < r.to_card - LOD_SLACK => FULL,
            CARD if r.thin > THIN_SLACK || r.dist > FAR_CULL - 40.0 => THINNED,
            THINNED if r.thin < -THIN_SLACK && r.dist < FAR_CULL - 80.0 => CARD,
            _ => return l,
        };
    }
}

/// A number in 0..1 from where a tree stands.
fn unit_hash(key: (i64, i64)) -> f32 {
    let mut h = (key.0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (key.1 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h >> 40) as f32 / (1u64 << 24) as f32
}
/// Texture units for the cards' pictures.
const UNIT_CARD_ALBEDO: u32 = 9;
const UNIT_CARD_NORMAL: u32 = 10;
const UNIT_CARD_DEPTH: u32 = 11;
const UNIT_NOISE: u32 = 12;
const UNIT_SM2: u32 = 13;
/// The close-up map again, read as depths (through `depth_sampler`) to find
/// how far a shadow lies from what casts it.
const UNIT_SM2_DEPTH: u32 = 14;
/// The haze's colour each way (`haze_pass`).
const UNIT_HAZE: u32 = 15;
/// `VELOFORGE_GRADE_LUT=off`: the tonemap and grade worked out in every
/// pixel of the final colour pass, as before the grade table, to compare.
fn grade_lut_off() -> bool {
    std::env::var("VELOFORGE_GRADE_LUT").is_ok_and(|v| v == "off")
}

/// `VELOFORGE_HAZE_MAP=off`: the haze's colour worked out in every pixel,
/// as before the haze map and `HAZE_VS`, to compare.
fn haze_off() -> bool {
    std::env::var("VELOFORGE_HAZE_MAP").is_ok_and(|v| v == "off")
}

/// Width and height of the noise texture (texels): its pattern repeats
/// every this many cells of the finest noise, 24 m of tarmac grain.
const NOISE_SIZE: usize = 1024;

/// Objects further than this are hidden in the haze anyway.
const FAR_CULL: f32 = 1600.0;
/// Distant forest thins out from here on.
const THIN_FROM: f32 = 400.0;
/// Bushes and rocks are too small to see beyond this.
const SMALL_CULL: f32 = 600.0;
/// Things this close, and further by the length of their shadow, are kept
/// even out of view: their shadows may fall into it.
const KEEP_AROUND: f32 = 150.0;
/// How many times longer than on level ground a shadow may reach down a
/// slope falling away from the sun: with the sun 35 degrees up, 3 times on
/// a 25 degree slope, 6 times on a 30 degree one.
const SLOPE_SHADOW: f32 = 6.0;

/// Side of the square of grass that follows the camera, in metres.
const GRASS_PATCH: f32 = 60.0;
/// The sparse grass that reaches beyond the dense patch (and grows under
/// it): the size of the patch it is spread over (centred with the dense
/// one), and its tufts as a share of the dense patch's. The dense patch
/// gives up `GRASS_DENSE_SHARE` of its tufts to make room for it.
const GRASS_RING: f32 = 104.0;
const GRASS_RING_SHARE: f32 = 0.55;
const GRASS_DENSE_SHARE: f32 = 0.87;

/// Where the grass patch's world grid sits relative to the terrain
/// window's origin: the origin in the grass shader's (x, -z) frame, as
/// whole patches and the remainder.
/// Blocks of grass a side of the patch (`Tufts::blocks`).
const GRASS_GRID: usize = 16;
/// How far a tuft may reach from its seed's place, at most: moved up to
/// 0.8 m each way each time it comes round (`GRASS_TUFT_VS`), plus its
/// blades' reach and bend (under 4.6 m; see `inside` there).
const GRASS_REACH: f32 = 4.5;

/// The block (`Tufts::blocks`) of a seed at (`x`, `z`) in a patch `patch`
/// metres a side.
fn grass_block(x: f32, z: f32, patch: f32) -> usize {
    let cell = |v: f32| ((v / patch * GRASS_GRID as f32) as usize).min(GRASS_GRID - 1);
    cell(x) + GRASS_GRID * cell(z)
}

/// Which blocks of a grass patch may show in view `vp` from `cam`: the
/// patch centred on `centre`, its seeds' layout pinned at `pinned` (the
/// tuft pass's `u_centre + u_shift`). A block is put where the tuft pass
/// wraps its seeds, widened by how far a tuft reaches, from the lowest to
/// the highest its grass can stand (`heights`: the ground's lowest and
/// highest over a box x0, x1, z0, z1, if known; if not, the block is
/// kept), and kept unless it lies wholly beyond one side of the view or
/// behind the camera.
fn grass_blocks_in_view(
    vp: &M4,
    cam: V3,
    fwd: V3,
    centre: (f32, f32),
    pinned: (f32, f32),
    patch: f32,
    heights: impl Fn(f32, f32, f32, f32) -> Option<(f32, f32)>,
) -> Vec<bool> {
    let row = |i: usize| [vp[i], vp[4 + i], vp[8 + i], vp[12 + i]];
    let (r0, r1, r3) = (row(0), row(1), row(3));
    let plane = |r: [f32; 4], k: f32| {
        [
            r3[0] + k * r[0],
            r3[1] + k * r[1],
            r3[2] + k * r[2],
            r3[3] + k * r[3],
        ]
    };
    let planes = [
        plane(r0, 1.0),
        plane(r0, -1.0),
        plane(r1, 1.0),
        plane(r1, -1.0),
        [fwd[0], fwd[1], fwd[2], -dot(fwd, cam)],
    ];
    let side = patch / GRASS_GRID as f32;
    // Where the seeds from `a` to `a + side` along one axis grow, around
    // `c`: one stretch, or two where the patch wraps round within it.
    let spans = |a: f32, pin: f32, c: f32| -> Vec<(f32, f32)> {
        let r = (a - pin).rem_euclid(patch);
        let at = |lo: f32, hi: f32| {
            (
                c + lo - patch * 0.5 - GRASS_REACH,
                c + hi - patch * 0.5 + GRASS_REACH,
            )
        };
        if r + side <= patch {
            vec![at(r, r + side)]
        } else {
            vec![at(r, patch), at(0.0, r + side - patch)]
        }
    };
    let mut seen = vec![false; GRASS_GRID * GRASS_GRID];
    for (k, s) in seen.iter_mut().enumerate() {
        let (i, j) = (k % GRASS_GRID, k / GRASS_GRID);
        let xs = spans(i as f32 * side, pinned.0, centre.0);
        let zs = spans(j as f32 * side, pinned.1, centre.1);
        *s = xs.iter().any(|&(x0, x1)| {
            zs.iter().any(|&(z0, z1)| {
                // Tufts stand on the ground (raised up to 0.27 m beside the
                // road) and reach under 2 m up: a metre to spare each way.
                let Some((lo, hi)) = heights(x0, x1, z0, z1) else {
                    return true;
                };
                let (y0, y1) = (lo - 1.0, hi + 3.5);
                // In view unless all eight corners are beyond one side.
                planes.iter().all(|pl| {
                    [x0, x1].iter().any(|&x| {
                        [y0, y1].iter().any(|&y| {
                            [z0, z1]
                                .iter()
                                .any(|&z| pl[0] * x + pl[1] * y + pl[2] * z + pl[3] >= 0.0)
                        })
                    })
                })
            })
        });
    }
    seen
}

/// The runs of tufts to draw: the blocks `seen`, neighbours in a row
/// joined, as (first tuft, how many).
fn grass_runs(blocks: &[i32], seen: &[bool]) -> Vec<(i32, i32)> {
    let mut runs: Vec<(i32, i32)> = Vec::new();
    for (k, _) in seen.iter().enumerate().filter(|(_, s)| **s) {
        let (a, b) = (blocks[k], blocks[k + 1]);
        if b <= a {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.0 + last.1 == a => last.1 += b - a,
            _ => runs.push((a, b - a)),
        }
    }
    runs
}

fn grass_anchor(origin: (f64, f64), patch: f64) -> ((f32, f32), (f32, f32)) {
    let s = (origin.0, -origin.1);
    let lap = ((s.0 / patch).floor(), (s.1 / patch).floor());
    (
        ((s.0 - lap.0 * patch) as f32, (s.1 - lap.1 * patch) as f32),
        (lap.0 as f32, lap.1 as f32),
    )
}
const RAIN_DROPS: usize = 6000;
/// Texture units.
const UNIT_HEIGHT: u32 = 4;
const UNIT_SM0: u32 = 5;
const UNIT_SM1: u32 = 6;
const UNIT_CLOUD: u32 = 7;
const UNIT_GROUND: u32 = 8;
/// The ground map's texels per side: about a metre each across the 2 km
/// terrain window, finer than the smallest noise it holds (2.2 m).
const GROUND_MAP_SIZE: i32 = 2048;
/// The most of the ground map worked out in one frame (texels).
const GROUND_MAP_PIECE: i64 = 256 * 1024;
/// The cloud shadow map: texels per side, and the half size of the patch of
/// cloud deck it covers, in metres. The finest cloud detail is about 65 m
/// across, several texels.
const CLOUD_MAP_SIZE: i32 = 256;
const CLOUD_MAP_HALF: f32 = 1500.0;
/// The haze map's texels: all the way round, and from straight down to
/// straight up. A texel spans 0.7 degrees round and less than 1 near the
/// horizon, where the haze's colour changes slowly enough that reading
/// between texels matches working it out to within a few thousandths.
/// The road map (`ROAD_MAP` in the shaders): texels across (32 a metre,
/// 12 m) and along (8 a metre, 256 m).
const ROAD_MAP_COLS: i32 = 384;
const ROAD_MAP_ROWS: i64 = 2048;
const ROAD_MAP_PER_M: f64 = 8.0;
/// Units the road reads its map from while it is drawn (the finishing
/// pass binds its own textures there later).
const UNIT_ROAD_A: u32 = 2;
const UNIT_ROAD_B: u32 = 3;
const HAZE_MAP_W: i32 = 512;
const HAZE_MAP_H: i32 = 128;

/// Deterministic random numbers in 0..1 for instance buffers.
fn noise_stream(seed: u64) -> impl FnMut() -> f32 {
    let mut s = seed;
    move || {
        s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = s;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

impl GlState {
    unsafe fn compile(
        &mut self,
        gl: &glow::Context,
        name: &'static str,
        vs: &[&str],
        fs: &[&str],
        attribs: &[&str],
    ) -> Result<(), String> {
        unsafe { self.compile_feedback(gl, name, vs, fs, attribs, &[]) }
    }

    /// `compile`, capturing the vertex shader's `varyings` (interleaved)
    /// by transform feedback.
    unsafe fn compile_feedback(
        &mut self,
        gl: &glow::Context,
        name: &'static str,
        vs: &[&str],
        fs: &[&str],
        attribs: &[&str],
        varyings: &[&str],
    ) -> Result<(), String> {
        unsafe {
            let v = gl.version();
            let header = if v.is_embedded {
                "#version 300 es\nprecision highp float;\nprecision highp int;\n\
                 precision highp sampler2D;\nprecision highp sampler2DShadow;\n"
            } else {
                "#version 330 core\n"
            };
            let program = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, src) in [
                (glow::VERTEX_SHADER, vs.concat()),
                (glow::FRAGMENT_SHADER, fs.concat()),
            ] {
                let sh = gl.create_shader(kind)?;
                gl.shader_source(sh, &format!("{header}{src}"));
                gl.compile_shader(sh);
                if !gl.get_shader_compile_status(sh) {
                    return Err(format!("{name} shader: {}", gl.get_shader_info_log(sh)));
                }
                gl.attach_shader(program, sh);
                shaders.push(sh);
            }
            for (i, a) in attribs.iter().enumerate() {
                gl.bind_attrib_location(program, i as u32, a);
            }
            if !varyings.is_empty() {
                gl.transform_feedback_varyings(program, varyings, glow::INTERLEAVED_ATTRIBS);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(format!(
                    "{name} program: {}",
                    gl.get_program_info_log(program)
                ));
            }
            for sh in shaders {
                gl.detach_shader(program, sh);
                gl.delete_shader(sh);
            }
            self.programs.insert(
                name,
                Program {
                    id: program,
                    locs: HashMap::new(),
                },
            );
            Ok(())
        }
    }

    unsafe fn init(&mut self, gl: &glow::Context) -> Result<(), String> {
        unsafe {
            let v = gl.version();
            if (!v.is_embedded && (v.major, v.minor) < (3, 3)) || (v.is_embedded && v.major < 3) {
                return Err(format!(
                    "OpenGL {}.{} is too old (3.3 needed)",
                    v.major, v.minor
                ));
            }
            use shaders::*;
            let terrain_attribs = ["a_pos", "a_nrm", "a_dist", "a_forest"];
            let object_attribs = [
                "a_pos",
                "a_nrm",
                "a_col",
                "a_mat",
                "i_pos_rot",
                "i_scale",
                "i_tint",
            ];
            // The ground and road, and the clouds (in the sky, mirrored in
            // the water and their shadows), read their noise from a texture.
            let noise_tex = format!("#define NOISE_TEX\n#define NOISE_SIZE {NOISE_SIZE}.0\n");
            // The haze's colour at each vertex of the ground, road, trees,
            // objects and riders (`HAZE_VS`), unless asked to work it out
            // in every pixel as before (`haze_off`).
            let (hn, hl, hv, hf) = if haze_off() {
                ("", "", "", "")
            } else {
                (NOISE, LIGHT, HAZE_VS, "#define HAZE_VERTEX\n")
            };
            self.compile(
                gl,
                "sky",
                &[SCREEN_VS],
                &[&noise_tex, NOISE, LIGHT, SKY_FS],
                &[],
            )?;
            self.compile(
                gl,
                "cloud_map",
                &[SCREEN_VS],
                &[&noise_tex, NOISE, LIGHT, CLOUD_MAP_FS],
                &[],
            )?;
            self.compile(gl, "ground_map", &[SCREEN_VS], &[NOISE, GROUND_MAP_FS], &[])?;
            self.compile(
                gl,
                "road_map",
                &[SCREEN_VS],
                &[&noise_tex, NOISE, GROUND_MAP, ROAD_MAP, ROAD_MAP_FS],
                &[],
            )?;
            self.compile(
                gl,
                "haze_map",
                &[SCREEN_VS],
                &[NOISE, LIGHT, HAZE_MAP_FS],
                &[],
            )?;
            self.compile(gl, "touch", &[SCREEN_VS], &[TOUCH_FS], &[])?;
            self.compile(
                gl,
                "terrain",
                &[hn, hl, hv, TERRAIN_VS],
                &[
                    hf,
                    &noise_tex,
                    NOISE,
                    LIGHT,
                    GROUND_MAP,
                    MOUNTAIN_RIBS,
                    TERRAIN_FS,
                ],
                &terrain_attribs,
            )?;
            self.compile(
                gl,
                "terrain_far",
                &[TERRAIN_VS],
                &[
                    FAR_LAND,
                    &noise_tex,
                    NOISE,
                    LIGHT,
                    GROUND_MAP,
                    MOUNTAIN_RIBS,
                    TERRAIN_FS,
                ],
                &terrain_attribs,
            )?;
            self.compile(
                gl,
                "road",
                &[hn, hl, hv, ROAD_VS],
                &[hf, &noise_tex, NOISE, LIGHT, GROUND_MAP, ROAD_MAP, ROAD_FS],
                &["a_pos", "a_uv"],
            )?;
            self.noise_tex = Some(Self::noise_texture(gl)?);
            self.compile(
                gl,
                "object",
                &[NOISE, hl, hv, WIND, OBJECT_VS],
                &[hf, NOISE, LIGHT, FOLIAGE, OBJECT_FS],
                &object_attribs,
            )?;
            let mut fade_attribs = object_attribs.to_vec();
            fade_attribs.push("i_lod");
            self.compile(
                gl,
                "object_fade",
                &[LOD_FADE, NOISE, hl, hv, WIND, OBJECT_VS],
                &[hf, LOD_FADE, NOISE, LIGHT, FOLIAGE, LOD_FS, OBJECT_FS],
                &fade_attribs,
            )?;
            let card_attribs = ["a_corner", "i_pos_rot", "i_scale", "i_tint", "i_lod"];
            self.compile(
                gl,
                "card",
                &[NOISE, WIND, IMPOSTOR_VS],
                &[NOISE, LIGHT, FOLIAGE, LOD_FS, IMPOSTOR_SURFACE, IMPOSTOR_FS],
                &card_attribs,
            )?;
            self.compile(
                gl,
                "sh_card",
                &[NOISE, WIND, IMPOSTOR_VS],
                &[IMPOSTOR_SURFACE, IMPOSTOR_DEPTH_FS],
                &card_attribs,
            )?;
            self.compile(
                gl,
                "blob",
                &[BLOB_VS],
                &[NOISE, LIGHT, BLOB_FS],
                &["a_corner", "i_shadow", "i_long"],
            )?;
            self.compile(
                gl,
                "grass",
                &[GRASS_VS],
                &[NOISE, LIGHT, GRASS_FS],
                &["a_pos", "a_col", "i_base", "i_turn", "i_blade"],
            )?;
            self.compile_feedback(
                gl,
                "grass_tufts",
                &[NOISE, WIND, GROUND_MAP, GRASS_TUFT_VS],
                &[GRASS_TUFT_FS],
                &["i_seed"],
                &["t_base", "t_turn", "t_blade"],
            )?;
            self.compile(
                gl,
                "rain",
                &[NOISE, RAIN_VS],
                &[NOISE, LIGHT, RAIN_FS],
                &["a_corner", "i_seed"],
            )?;
            self.compile(
                gl,
                "water",
                &[WATER_VS],
                &[&noise_tex, NOISE, LIGHT, WATER_FS],
                &["a_pos"],
            )?;
            self.compile(
                gl,
                "mountain",
                &[MOUNTAIN_VS],
                &[&noise_tex, NOISE, LIGHT, MOUNTAIN_RIBS, MOUNTAIN_FS],
                &["a_pos", "a_nrm", "a_mat", "a_beyond"],
            )?;
            // Depth-only versions for the shadow maps.
            self.compile(
                gl,
                "sh_terrain",
                &[TERRAIN_VS],
                &[DEPTH_FS],
                &terrain_attribs,
            )?;
            self.compile(
                gl,
                "sh_object",
                &[NOISE, WIND, OBJECT_VS],
                &[DEPTH_FS],
                &object_attribs,
            )?;
            let skinned_attribs = ["a_pos", "a_nrm", "a_col", "a_mat", "a_bones", "a_weights"];
            self.compile(
                gl,
                "skinned",
                &[hn, hl, hv, SKINNED_VS],
                &[
                    hf,
                    NOISE,
                    LIGHT,
                    FOLIAGE,
                    JERSEY_MASK,
                    JERSEY_PATTERN,
                    OBJECT_FS,
                ],
                &skinned_attribs,
            )?;
            self.compile(
                gl,
                "sh_skinned",
                &[SKINNED_VS],
                &[DEPTH_FS],
                &skinned_attribs,
            )?;
            // Post-processing.
            self.compile(gl, "down", &[SCREEN_VS], &[DOWN_FS], &[])?;
            self.compile(gl, "up", &[SCREEN_VS], &[UP_FS], &[])?;
            self.compile(gl, "sky_mask", &[SCREEN_VS], &[SKY_MASK_FS], &[])?;
            self.compile(gl, "rays", &[SCREEN_VS], &[RAYS_FS], &[])?;
            self.compile(gl, "composite", &[SCREEN_VS], &[GRADE, COMPOSITE_FS], &[])?;
            self.compile(gl, "grade_lut", &[SCREEN_VS], &[GRADE, GRADE_LUT_FS], &[])?;
            self.sky_vao = Some(gl.create_vertex_array()?);
            // For troubleshooting: draw straight to the screen, no post pass.
            self.direct = std::env::var("VELOFORGE_POST").is_ok_and(|v| v == "0");

            self.road = Some(Self::buffers(gl, &[(3, 0), (2, 3)], 5, &[], None)?);
            self.water = Some(Self::buffers(gl, &[(3, 0)], 3, &[], None)?);
            let mut meshes: Vec<mesh::Mesh> =
                terrain::OBJECTS.iter().map(|k| (k.model)()).collect();
            meshes.extend([
                mesh::post(),
                mesh::plank(),
                mesh::Mesh::default(),
                mesh::pine_far(),
                mesh::broadleaf_far(),
                mesh::reflector(),
            ]);
            meshes.extend((0..TREE_COUNT).map(tree_mesh));
            meshes.extend((0..TREE_COUNT).map(tree_mesh));
            meshes.push(fields::stone_wall_far());
            debug_assert_eq!(meshes.len(), OBJ_WALL_FAR + 1);
            for (i, m) in meshes.iter().enumerate() {
                // Trees changing level carry how far they are through it.
                let fading = TREE_FADES.contains(&i);
                let instance: &[(i32, i32)] = if fading {
                    &[(4, 0), (2, 4), (3, 6), (2, 9)]
                } else {
                    &[(4, 0), (2, 4), (3, 6)]
                };
                // Indexed, but for the riders' bikes, rebuilt every frame
                // and drawn a range of vertices at a time.
                if i == OBJ_RIDER {
                    let mut b = Self::buffers(
                        gl,
                        &[(3, 0), (3, 3), (3, 6), (1, 9)],
                        mesh::VERTEX_STRIDE as i32,
                        &m.v,
                        Some(instance),
                    )?;
                    b.count = m.vertex_count();
                    self.objects.push(b);
                    continue;
                }
                let (unique, indices) = weld::<{ mesh::VERTEX_STRIDE }>(&m.v);
                let mut b = Self::buffers(
                    gl,
                    &[(3, 0), (3, 3), (3, 6), (1, 9)],
                    mesh::VERTEX_STRIDE as i32,
                    &unique,
                    Some(instance),
                )?;
                let ebo = gl.create_buffer()?;
                gl.bind_vertex_array(Some(b.vao));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
                if unique.len() / mesh::VERTEX_STRIDE <= u16::MAX as usize + 1 {
                    let short: Vec<u16> = indices.iter().map(|&i| i as u16).collect();
                    let raw: Vec<u8> = short.iter().flat_map(|i| i.to_ne_bytes()).collect();
                    gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &raw, glow::STATIC_DRAW);
                    b.index_type = glow::UNSIGNED_SHORT;
                } else {
                    gl.buffer_data_u8_slice(
                        glow::ELEMENT_ARRAY_BUFFER,
                        bytes_u32(&indices),
                        glow::STATIC_DRAW,
                    );
                }
                gl.bind_vertex_array(None);
                b.ebo = Some(ebo);
                b.count = indices.len() as i32;
                self.objects.push(b);
            }
            // The rider is drawn once with an identity instance.
            let rider = &mut self.objects[OBJ_RIDER];
            gl.bind_buffer(glow::ARRAY_BUFFER, rider.ibo);
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytes(&[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
                glow::STATIC_DRAW,
            );
            rider.instances = 1;
            let quad = [
                -1.0f32, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
            ];
            let mut sh = Self::buffers(gl, &[(2, 0)], 2, &quad, Some(&[(4, 0)]))?;
            sh.count = 6;
            self.blobs = Some(sh);
            // Cards: a quad from the foot of the tree up, one per tree.
            let card = [
                -1.0f32, 0.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 1.0,
            ];
            for _ in 0..TREE_FADES.len() {
                let mut b = Self::buffers(
                    gl,
                    &[(2, 0)],
                    2,
                    &card,
                    Some(&[(4, 0), (2, 4), (3, 6), (2, 9)]),
                )?;
                b.count = 6;
                self.cards.push(b);
                let mut b = Self::buffers(
                    gl,
                    &[(2, 0)],
                    2,
                    &card,
                    Some(&[(4, 0), (2, 4), (3, 6), (2, 9)]),
                )?;
                b.count = 6;
                self.shadow_cards.push(b);
            }
            let mut rs = Self::buffers(gl, &[(2, 0)], 2, &quad, Some(&[(4, 0), (2, 4)]))?;
            rs.count = 6;
            self.rider_blob = Some(rs);

            // Rain: streaks scattered through a box that follows the camera.
            let streak = [
                -1.0f32, 0.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 1.0,
            ];
            let mut rain = Self::buffers(gl, &[(2, 0)], 2, &streak, Some(&[(4, 0)]))?;
            rain.count = 6;
            let mut next = noise_stream(77);
            let seeds: Vec<f32> = (0..RAIN_DROPS * 4).map(|_| next()).collect();
            Self::set_instances(gl, &mut rain, &seeds, 4);
            self.rain = Some(rain);
            gl.bind_vertex_array(None);
            Ok(())
        }
    }

    /// Grass tufts for the chosen quality: a few variants of the tuft, each
    /// with its share of positions inside the patch.
    unsafe fn ensure_grass(&mut self, gl: &glow::Context, g: Graphics) -> Result<(), String> {
        let total = g.grass();
        if self.grass_for == Some(total) {
            return Ok(());
        }
        self.events.push("the grass".into());
        unsafe {
            for t in self.grass.drain(..).chain(self.grass_ring.drain(..)) {
                let b = t.draw;
                gl.delete_vertex_array(b.vao);
                gl.delete_buffer(b.vbo);
                for i in [b.ibo, b.ebo].into_iter().flatten() {
                    gl.delete_buffer(i);
                }
                gl.delete_vertex_array(t.seeds_vao);
                gl.delete_buffer(t.seeds);
            }
            let mut next = noise_stream(4242);
            // The dense patch, then the sparse grass: fewer tufts of fewer
            // blades, spread over a patch nearly twice the size, under and
            // beyond the dense one.
            let ring = (total as f32 * GRASS_RING_SHARE) as usize;
            let sets = [
                (
                    GRASS_PATCH,
                    total as f32 * GRASS_DENSE_SHARE,
                    vec![
                        (mesh::grass_tuft(6, 0, false, 1), 0.46),
                        (mesh::grass_tuft(7, 0, false, 2), 0.3),
                        (mesh::grass_tuft(5, 0, true, 3), 0.14),
                        (mesh::grass_tuft(4, 2, false, 4), 0.1),
                    ],
                ),
                (
                    GRASS_RING,
                    ring as f32,
                    vec![
                        (mesh::grass_tuft(4, 0, false, 5), 0.65),
                        (mesh::grass_tuft(5, 0, true, 6), 0.35),
                    ],
                ),
            ];
            for (k, (patch, count, variants)) in sets.into_iter().enumerate() {
                for (verts, share) in variants {
                    let n = (count * share) as usize;
                    if n == 0 {
                        continue;
                    }
                    let mut seeds: Vec<[f32; 4]> = (0..n)
                        .map(|_| {
                            [
                                next() * patch,
                                next() * patch,
                                next() * std::f32::consts::TAU,
                                next(),
                            ]
                        })
                        .collect();
                    // In blocks, so those out of view are skipped whole.
                    seeds.sort_by_key(|q| grass_block(q[0], q[1], patch));
                    let mut blocks = vec![0i32; GRASS_GRID * GRASS_GRID + 1];
                    for q in &seeds {
                        blocks[grass_block(q[0], q[1], patch) + 1] += 1;
                    }
                    for k in 1..blocks.len() {
                        blocks[k] += blocks[k - 1];
                    }
                    let mut tufts = Self::tufts(gl, &verts, seeds.as_flattened())?;
                    tufts.blocks = blocks;
                    if k == 0 {
                        self.grass.push(tufts);
                    } else {
                        self.grass_ring.push(tufts);
                    }
                }
            }
            gl.bind_vertex_array(None);
        }
        self.grass_for = Some(total);
        Ok(())
    }

    /// The buffers for one grass tuft variant (`Tufts`): its mesh, its
    /// seeds, and room for what the tuft pass works out for each tuft.
    unsafe fn tufts(gl: &glow::Context, verts: &[f32], seeds: &[f32]) -> Result<Tufts, String> {
        unsafe {
            let n = seeds.len() / 4;
            let f = TUFT_FLOATS as i32;
            // Each blade's five corners worked out once, not nine times
            // (once for each of its three triangles that meets there).
            let (unique, indices) = weld::<{ mesh::GRASS_STRIDE }>(verts);
            let mut draw = Self::buffers(
                gl,
                &[(3, 0), (3, 3)],
                mesh::GRASS_STRIDE as i32,
                &unique,
                Some(&[(4, 0), (4, 4), (4, f - 4)]),
            )?;
            let short: Vec<u16> = indices.iter().map(|&i| i as u16).collect();
            let ebo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(draw.vao));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                &short
                    .iter()
                    .flat_map(|i| i.to_ne_bytes())
                    .collect::<Vec<u8>>(),
                glow::STATIC_DRAW,
            );
            gl.bind_vertex_array(None);
            draw.ebo = Some(ebo);
            draw.index_type = glow::UNSIGNED_SHORT;
            draw.count = indices.len() as i32;
            gl.bind_buffer(glow::ARRAY_BUFFER, draw.ibo);
            gl.buffer_data_size(
                glow::ARRAY_BUFFER,
                (n * TUFT_FLOATS * 4) as i32,
                glow::STREAM_COPY,
            );
            draw.instances = n as i32;
            let seeds_vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(seeds_vao));
            let buf = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buf));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(seeds), glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 4, glow::FLOAT, false, 16, 0);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(Tufts {
                draw,
                blocks: vec![0, n as i32],
                seeds_vao,
                seeds: buf,
            })
        }
    }

    /// Create a VAO with a vertex buffer laid out as `(components, offset)`
    /// floats, and optionally an instance buffer (attributes follow on).
    unsafe fn buffers(
        gl: &glow::Context,
        layout: &[(i32, i32)],
        stride: i32,
        data: &[f32],
        instance: Option<&[(i32, i32)]>,
    ) -> Result<Buffers, String> {
        unsafe {
            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(data), glow::STATIC_DRAW);
            for (i, &(n, off)) in layout.iter().enumerate() {
                gl.enable_vertex_attrib_array(i as u32);
                gl.vertex_attrib_pointer_f32(i as u32, n, glow::FLOAT, false, stride * 4, off * 4);
            }
            let mut ibo = None;
            if let Some(inst) = instance {
                let b = gl.create_buffer()?;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(b));
                let istride: i32 = inst.iter().map(|x| x.0).sum();
                for (k, &(n, off)) in inst.iter().enumerate() {
                    let loc = (layout.len() + k) as u32;
                    gl.enable_vertex_attrib_array(loc);
                    gl.vertex_attrib_pointer_f32(loc, n, glow::FLOAT, false, istride * 4, off * 4);
                    gl.vertex_attrib_divisor(loc, 1);
                }
                ibo = Some(b);
            }
            gl.bind_vertex_array(None);
            Ok(Buffers {
                vao,
                vbo,
                ibo,
                ebo: None,
                index_type: glow::UNSIGNED_INT,
                count: (data.len() as i32) / stride,
                instances: 0,
                shadowed: [0; 2],
            })
        }
    }

    unsafe fn set_instances(gl: &glow::Context, b: &mut Buffers, data: &[f32], stride: usize) {
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, b.ibo);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(data), glow::DYNAMIC_DRAW);
        }
        b.instances = (data.len() / stride) as i32;
    }

    /// Cull scattered objects behind the camera or lost in the haze, and use
    /// simplified meshes for distant trees.
    /// Sort the scattered objects in and around the view into what is drawn
    /// how: trees close by as full meshes, further off as middle ones, far
    /// away as cards, and trees in the middle of changing level as both
    /// (they dissolve, see `LOD_FS`); bushes, rocks and houses as they are.
    unsafe fn split_scattered(&mut self, gl: &glow::Context, f: &FrameData) {
        let fwd = f.fwd;
        // How far a world-space radius reaches in clip x and y, for keeping
        // objects that overlap the edge of the view.
        let m = &f.vp;
        let reach_x = len([m[0], m[4], m[8]]);
        let reach_y = len([m[1], m[5], m[9]]);
        let lod = f.graphics.tree_lod();
        let cards = self.card_tex.is_some();
        // Dissolves take real time, whatever the frame rate.
        let now = self
            .lod_clock
            .get_or_insert_with(std::time::Instant::now)
            .elapsed()
            .as_secs_f32();
        self.lod_frame += 1;
        let frame = self.lod_frame;
        let mut states = std::mem::take(&mut self.tree_states);
        let mut near: [Vec<f32>; KINDS] = Default::default();
        let mut near_fade: [Vec<f32>; TREE_COUNT] = Default::default();
        let mut far: [Vec<f32>; 2] = Default::default();
        let mut far_wall: Vec<f32> = Vec::new();
        let mut card: [Vec<f32>; TREE_COUNT] = Default::default();
        let mut shadow_card: [Vec<f32>; TREE_COUNT] = Default::default();
        let mut shadow_mesh: [Vec<f32>; TREE_COUNT] = Default::default();
        // Whether something of radius `r` at `p` is in view (or partly).
        let in_view = |p: V3, r: f32| {
            if dot(sub(p, f.cam), fwd) < -r {
                return false;
            }
            let q = transform(m, [p[0], p[1], p[2], 1.0]);
            q[0].abs() <= q[3] + r * reach_x && q[1].abs() <= q[3] + r * reach_y
        };
        // Which way and how far shadows fall along the ground, per metre of
        // height.
        let sun_flat = norm([f.sun[0], 0.0, f.sun[2]]);
        let per_metre = shadow_reach(f.sun[1]) / 30.0;
        // How far the shadow of something `h` tall may reach along the
        // ground: on level ground `per_metre` a metre of height, but much
        // further down a slope falling away from the sun.
        let shadow_reach_most = |h: f32| (h * per_metre * SLOPE_SHADOW).min(400.0);
        // How steeply the sun's rays fall: metres down per metre along.
        let fall = f.sun[1].max(0.05) / (f.sun[0].hypot(f.sun[2])).max(1e-3);
        // The height of the land as drawn under `p`, if it is known.
        let land = self.land.clone();
        let ground = |p: V3| -> Option<f32> {
            land.as_ref()?
                .ground(p[0] as f64 + f.origin.0, f.origin.1 - p[2] as f64)
                .map(|y| y as f32)
        };
        // Whether the shadow of something `h` tall and `r` across standing
        // at `p` can fall into view: followed over the land, away from the
        // sun, until the ray past its top is below the ground (its tip),
        // at points no further apart than it is wide.
        let shadow_in_view = |p: V3, h: f32, r: f32| {
            let most = shadow_reach_most(h);
            let away = scale(sun_flat, -1.0);
            // All of it out of view, however far it reaches.
            if !in_view(add(p, scale(away, 0.5 * most)), 0.5 * most + h + r + 2.0) {
                return false;
            }
            let n = ((most / r).ceil() as usize).clamp(1, 256);
            for i in 0..=n {
                let t = most * i as f32 / n as f32;
                let mut q = add(p, scale(away, t));
                let y = ground(q).unwrap_or(p[1]);
                if p[1] + h - t * fall < y - 0.5 {
                    // Past its tip.
                    return false;
                }
                q[1] = y;
                if in_view(q, r) {
                    return true;
                }
            }
            false
        };
        for (kind, list) in self.scattered.iter().enumerate() {
            let tree = TREES.iter().position(|&k| k == kind);
            let object = &terrain::OBJECTS[kind];
            let small = matches!(object.group, Group::Bush | Group::Still);
            let building = object.group == Group::Building;
            for inst in list.as_chunks::<INSTANCE_STRIDE>().0 {
                let rel = sub([inst[0], inst[1], inst[2]], f.cam);
                let dist = len(rel);
                if dist > FAR_CULL
                    || (small && dist > SMALL_CULL)
                    || object.draw_to.is_some_and(|d| dist > d)
                {
                    continue;
                }
                // How far it reaches: trees carry their height, buildings
                // only a scale (they are modelled in metres, up to about
                // 12 m from their middle).
                let r = match object.reach {
                    terrain::Reach::Height => inst[5],
                    terrain::Reach::Scaled(r) => r * inst[4],
                    terrain::Reach::Fixed(r) => r,
                };
                let foot = [inst[0], inst[1], inst[2]];
                // Walls far off as the far wall, each piece at a distance of
                // its own so they change one at a time.
                let wall_far = kind == terrain::WALL && {
                    let key = (
                        ((inst[0] as f64 + f.origin.0) * 10.0).round() as i64,
                        ((f.origin.1 - inst[2] as f64) * 10.0).round() as i64,
                    );
                    dist > fields::WALL_FAR_FROM + (unit_hash(key) - 0.5) * 2.0 * LOD_JITTER
                };
                if !in_view([inst[0], inst[1] + 0.5 * r, inst[2]], r) {
                    // Out of view, only its shadow can show: close by, and
                    // only if it falls into view.
                    let wide = if building { r } else { inst[4].max(1.0) };
                    let tall = r * 1.15;
                    if dist > KEEP_AROUND + shadow_reach_most(tall)
                        || !shadow_in_view(foot, tall, wide)
                    {
                        continue;
                    }
                    // Trees cast it without being drawn in the view: the same
                    // shadow as if they were (full trees close by, a card's
                    // further out), so none changes as it comes into view.
                    let full = (inst[0] - f.cam[0]).hypot(inst[2] - f.cam[2]) < lod.card;
                    match tree {
                        Some(t) if full || !cards => shadow_mesh[t].extend_from_slice(inst),
                        Some(t) => {
                            shadow_card[t].extend_from_slice(inst);
                            shadow_card[t].extend_from_slice(&[1.0, 0.0]);
                        }
                        None if wall_far => far_wall.extend_from_slice(inst),
                        // The few houses and rocks as they are.
                        None => near[kind].extend_from_slice(inst),
                    }
                    continue;
                }
                let Some(t) = tree else {
                    if wall_far {
                        far_wall.extend_from_slice(inst);
                    } else {
                        near[kind].extend_from_slice(inst);
                    }
                    continue;
                };
                // Each tree's level, kept from frame to frame by where it
                // stands in the world, with distances of its own.
                let d = (rel[0] * rel[0] + rel[2] * rel[2]).sqrt();
                let key = (
                    ((inst[0] as f64 + f.origin.0) * 10.0).round() as i64,
                    ((f.origin.1 - inst[2] as f64) * 10.0).round() as i64,
                );
                let shift = (unit_hash(key) - 0.5) * 2.0 * LOD_JITTER;
                let reach = Reach {
                    to_card: lod.card + shift,
                    // Thin distant forest: in the haze fewer, slightly bigger
                    // trees look the same, and masses of tiny trees are slow
                    // to draw. Which trees stay depends only on where they
                    // stand in the world; with some slack, so none flickers.
                    thin: unit_hash((key.1, key.0 ^ 0x5bd1)) - keep_share(dist),
                    d,
                    dist,
                };
                let st = states.entry(key).or_insert_with(|| {
                    let l = first_level(&reach);
                    TreeState {
                        level: l,
                        from: l,
                        since: f32::NEG_INFINITY,
                        seen: 0,
                    }
                });
                st.seen = frame;
                let l = next_level(st.level, &reach);
                if l != st.level {
                    st.from = st.level;
                    st.level = l;
                    st.since = now;
                }
                let progress = ((now - st.since) / LOD_FADE_SECS).clamp(0.0, 1.0);
                // Without cards, distant trees switch to the simple meshes.
                let fading = progress < 1.0 && st.from != st.level && cards;
                let keep = keep_share(dist);
                let mut grown = *inst;
                let g = keep.sqrt().recip();
                for k in [4, 5] {
                    grown[k] *= g;
                }
                let mut place = |level: u8, fin: f32, fout: f32| {
                    let solid = fin >= 1.0 && fout <= 0.0;
                    match level {
                        FULL if solid => near[kind].extend_from_slice(inst),
                        FULL => {
                            near_fade[t].extend_from_slice(inst);
                            near_fade[t].extend_from_slice(&[fin, fout]);
                        }
                        CARD if cards => {
                            card[t].extend_from_slice(&grown);
                            card[t].extend_from_slice(&[fin, fout]);
                        }
                        CARD => {
                            // Conifers far off as the far pine, the rest as the far
                            // broadleaf.
                            let conifer = kind == terrain::PINE || kind == terrain::SUGI;
                            far[if conifer { 0 } else { 1 }].extend_from_slice(&grown)
                        }
                        // Thinned out: not drawn.
                        _ => {}
                    }
                };
                if fading {
                    place(st.from, 1.0, progress);
                    place(st.level, progress, 0.0);
                } else {
                    place(st.level, 1.0, 0.0);
                }
            }
        }
        // Forget trees no longer in view: back in view, they start settled.
        states.retain(|_, s| s.seen == frame);
        self.tree_states = states;
        // Nearest first, so what they hide is not worked out at all. Trees
        // go in two runs, each nearest first: those that cast a shadow into
        // the near cascade, then the rest, so that cascade draws only the
        // first run (see `shadowed`).
        let near_vp = f.light_vp[0];
        let r_unit = 1.0 / CASCADES[0].1;
        // How tall and wide what casts a shadow is, for those split into
        // the two runs: trees carry theirs, a piece of wall is 1.15 m tall
        // and reaches `WALL_PIECE` / 2 along the wall.
        type Size = fn(&[f32]) -> (f32, f32);
        let tree_size: Size = |inst| (inst[5] * 1.15, inst[4]);
        let wall_size: Size = |inst| (1.15 * inst[5], 0.5 * fields::WALL_PIECE * inst[4]);
        let order = |list: &mut Vec<f32>, stride: usize, split: Option<Size>| -> [i32; 2] {
            let mut order: Vec<(bool, f32, usize)> = list
                .chunks_exact(stride)
                .enumerate()
                .map(|(i, inst)| {
                    let foot = [inst[0], inst[1], inst[2]];
                    let rel = sub(foot, f.cam);
                    let far = split.is_some_and(|size| {
                        let (h, r) = size(inst);
                        !casts_into(&near_vp, foot, h, r, r_unit)
                    });
                    (far, dot(rel, rel), i)
                })
                .collect();
            order.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let casters = order.iter().take_while(|o| !o.0).count() as i32;
            let sorted: Vec<f32> = order
                .iter()
                .flat_map(|&(_, _, i)| list[i * stride..(i + 1) * stride].iter().copied())
                .collect();
            *list = sorted;
            [casters, (list.len() / stride) as i32]
        };
        let mut shadowed = [[0i32; 2]; KINDS];
        for (kind, list) in near.iter_mut().enumerate() {
            let split = if TREES.contains(&kind) {
                Some(tree_size)
            } else if kind == terrain::WALL {
                Some(wall_size)
            } else {
                None
            };
            shadowed[kind] = order(list, INSTANCE_STRIDE, split);
        }
        for list in far.iter_mut() {
            order(list, INSTANCE_STRIDE, None);
        }
        let far_wall_shadowed = order(&mut far_wall, INSTANCE_STRIDE, Some(wall_size));
        let fade_shadowed: Vec<[i32; 2]> = near_fade
            .iter_mut()
            .map(|list| order(list, FADE_STRIDE, Some(tree_size)))
            .collect();
        let mesh_shadowed: Vec<[i32; 2]> = shadow_mesh
            .iter_mut()
            .map(|list| order(list, INSTANCE_STRIDE, Some(tree_size)))
            .collect();
        for list in card.iter_mut() {
            order(list, FADE_STRIDE, None);
        }
        unsafe {
            for (kind, list) in near.iter().enumerate() {
                Self::set_instances(gl, &mut self.objects[kind], list, INSTANCE_STRIDE);
                self.objects[kind].shadowed = shadowed[kind];
            }
            for (t, &obj) in TREE_FADES.iter().enumerate() {
                Self::set_instances(gl, &mut self.objects[obj], &near_fade[t], FADE_STRIDE);
                self.objects[obj].shadowed = fade_shadowed[t];
                Self::set_instances(gl, &mut self.cards[t], &card[t], CARD_STRIDE);
                Self::set_instances(gl, &mut self.shadow_cards[t], &shadow_card[t], CARD_STRIDE);
                let obj = TREE_SHADOWS[t];
                Self::set_instances(gl, &mut self.objects[obj], &shadow_mesh[t], INSTANCE_STRIDE);
                self.objects[obj].shadowed = mesh_shadowed[t];
            }
            Self::set_instances(
                gl,
                &mut self.objects[OBJ_PINE_FAR],
                &far[0],
                INSTANCE_STRIDE,
            );
            Self::set_instances(
                gl,
                &mut self.objects[OBJ_BROAD_FAR],
                &far[1],
                INSTANCE_STRIDE,
            );
            Self::set_instances(
                gl,
                &mut self.objects[OBJ_WALL_FAR],
                &far_wall,
                INSTANCE_STRIDE,
            );
            self.objects[OBJ_WALL_FAR].shadowed = far_wall_shadowed;
        }
    }

    /// Hand the cards' pictures to the graphics card once they are made,
    /// with all their mipmap levels: one texture a frame (some 110 MB in
    /// all, which in one frame made a stutter a few seconds into a ride).
    /// Make room for every card texture, at full size with all its smaller
    /// levels, for [`Self::ensure_card_textures`] to fill.
    unsafe fn make_card_room(&mut self, gl: &glow::Context) {
        let t0 = std::time::Instant::now();
        unsafe {
            Self::drain_errors(gl);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for i in 0..3 * TREE_COUNT {
                let Ok(tex) = gl.create_texture() else {
                    self.card_tex_failed = true;
                    break;
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                let (internal, format) = match i % 3 {
                    2 => (glow::R8, glow::RED),
                    _ => (glow::RGBA8, glow::RGBA),
                };
                let mut size = impostor::SIZE;
                let mut level = 0;
                loop {
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        level,
                        internal as i32,
                        size as i32,
                        size as i32,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    if size == 1 {
                        break;
                    }
                    size /= 2;
                    level += 1;
                }
                for (p, v) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, p, v as i32);
                }
                self.card_room.push(tex);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            if gl.get_error() != glow::NO_ERROR {
                self.card_tex_failed = true;
            }
        }
        self.events.push(format!(
            "room for the tree pictures ({:.0} ms)",
            t0.elapsed().as_secs_f32() * 1000.0
        ));
    }

    /// Read one texel of each of `levels` levels of `tex` into a 1 x 1
    /// picture. The NVIDIA driver moves a texture to the graphics card's
    /// memory only when it is first used: without this, all the tree
    /// pictures (150 MB) moved in the frame the distant trees first
    /// appeared, a 55 ms stutter; now each moves in the frame it arrives.
    unsafe fn touch(&mut self, gl: &glow::Context, tex: glow::Texture, levels: usize) {
        unsafe {
            if self.touch_target.is_none() {
                self.touch_target = Self::target(gl, 1, 1, Colour::Bytes).ok();
            }
            let Some(fbo) = self.touch_target.as_ref().map(|t| t.fbo) else {
                return;
            };
            let old_fbo = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let mut view = [0i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut view);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let depth = gl.is_enabled(glow::DEPTH_TEST);
            let blend = gl.is_enabled(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, 1, 1);
            let p = self.programs.get_mut("touch").unwrap();
            gl.use_program(Some(p.id));
            p.i1(gl, "u_tex", 0);
            p.f1(gl, "u_levels", levels as f32);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.bind_vertex_array(self.sky_vao);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, old_fbo);
            let [x, y, w, h] = view;
            gl.viewport(x, y, w, h);
            for (on, cap) in [
                (scissor, glow::SCISSOR_TEST),
                (depth, glow::DEPTH_TEST),
                (blend, glow::BLEND),
            ] {
                if on {
                    gl.enable(cap);
                }
            }
        }
    }

    /// Fill the room made for the cards' textures, one texture a frame.
    unsafe fn ensure_card_textures(&mut self, gl: &glow::Context) {
        if self.card_tex.is_some() || self.card_tex_failed {
            return;
        }
        let Some(atlases) = CARDS.get() else {
            return;
        };
        let t0 = std::time::Instant::now();
        unsafe {
            let i = self.card_upload.len();
            let (a, k) = (&atlases[i / 3], i % 3);
            let Some(&tex) = self.card_room.get(i) else {
                self.card_tex_failed = true;
                return;
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (level, l) in a.levels.iter().enumerate() {
                let (data, format) = match k {
                    0 => (&l.albedo, glow::RGBA),
                    1 => (&l.normal, glow::RGBA),
                    _ => (&l.depth, glow::RED),
                };
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    level as i32,
                    0,
                    0,
                    l.size as i32,
                    l.size as i32,
                    format,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(data)),
                );
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
            self.touch(gl, tex, a.levels.len());
            self.card_upload.push(tex);
            self.events.push(format!(
                "tree picture {} of {} ({:.0} ms)",
                self.card_upload.len(),
                3 * atlases.len(),
                t0.elapsed().as_secs_f32() * 1000.0
            ));
            if self.card_upload.len() < 3 * atlases.len() {
                return;
            }
            if gl.get_error() != glow::NO_ERROR || atlases.len() != TREE_COUNT {
                self.card_tex_failed = true;
                return;
            }
            let made = self
                .card_upload
                .chunks(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect();
            self.card_tex = Some(made);
        }
    }

    /// Draw the cards of distant trees, with `program` ("card", or
    /// "sh_card" facing the sun for shadows).
    unsafe fn draw_cards(&mut self, gl: &glow::Context, program: &'static str, face: V3) {
        let Some(tex) = self.card_tex.clone() else {
            return;
        };
        if !self.cards_drawn {
            self.cards_drawn = true;
            self.events.push("distant trees first drawn".into());
        }
        unsafe {
            let p = self.programs.get_mut(program).unwrap();
            p.v3(gl, "u_face", face);
            p.i1(gl, "u_imp_albedo", UNIT_CARD_ALBEDO as i32);
            p.i1(gl, "u_imp_normal", UNIT_CARD_NORMAL as i32);
            p.i1(gl, "u_imp_depth", UNIT_CARD_DEPTH as i32);
            for (b, set) in self.cards.iter().zip(tex) {
                if b.instances == 0 {
                    continue;
                }
                for (unit, t) in [UNIT_CARD_ALBEDO, UNIT_CARD_NORMAL, UNIT_CARD_DEPTH]
                    .into_iter()
                    .zip(set)
                {
                    gl.active_texture(glow::TEXTURE0 + unit);
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                }
                gl.bind_vertex_array(Some(b.vao));
                gl.draw_arrays_instanced(glow::TRIANGLES, 0, b.count, b.instances);
            }
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// The noise texture: a random value per texel, repeating at its edges.
    unsafe fn noise_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
        unsafe {
            let tex = gl.create_texture()?;
            gl.active_texture(glow::TEXTURE0 + UNIT_NOISE);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R8 as i32,
                NOISE_SIZE as i32,
                NOISE_SIZE as i32,
                0,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&noise_values())),
            );
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::REPEAT),
                (glow::TEXTURE_WRAP_T, glow::REPEAT),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.active_texture(glow::TEXTURE0);
            Ok(tex)
        }
    }

    /// Upload the distant land, its vertices moved to the render `origin`
    /// (the detailed window's centre) and a little lower, so where the two
    /// overlap the detailed land is the one seen.
    /// The mountains' new mesh, from the distant land's centre.
    unsafe fn upload_mountains(&mut self, gl: &glow::Context, v: &[f32]) -> Result<(), String> {
        unsafe {
            if self.mountains.is_none() {
                let mut b = Self::buffers(
                    gl,
                    &[(3, 0), (3, 3), (4, 6), (1, 10)],
                    mountains::STRIDE as i32,
                    &[],
                    None,
                )?;
                let rays = 4 * (terrain::FAR_VERTS - 1) * mountains::RAYS_PER_CELL;
                let indices = mountains::indices(rays);
                let ebo = gl.create_buffer()?;
                gl.bind_vertex_array(Some(b.vao));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    bytes_u32(&indices),
                    glow::STATIC_DRAW,
                );
                gl.bind_vertex_array(None);
                b.ebo = Some(ebo);
                b.count = indices.len() as i32;
                self.mountains = Some(b);
            }
            let b = self.mountains.as_ref().unwrap();
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(v), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        let rays = 4 * (terrain::FAR_VERTS - 1) * mountains::RAYS_PER_CELL;
        self.mountain_sectors = mountains::sectors(v, rays)
            .into_iter()
            .map(|(first, count, lo, hi)| terrain::Tile {
                first,
                count,
                lo,
                hi,
            })
            .collect();
        Ok(())
    }

    unsafe fn upload_far(&mut self, gl: &glow::Context, origin: (f64, f64)) -> Result<(), String> {
        let Some(far) = self.far_data.clone() else {
            return Ok(());
        };
        let (dx, dz) = ((far.ox - origin.0) as f32, -(far.oz - origin.1) as f32);
        let mut verts = far.verts.clone();
        for v in verts.as_chunks_mut::<TERRAIN_STRIDE>().0 {
            v[0] += dx;
            v[1] -= 0.4;
            v[2] += dz;
        }
        unsafe {
            if self.far.is_none() {
                let mut b = Self::buffers(
                    gl,
                    &[(3, 0), (3, 3), (1, 6), (1, 7)],
                    TERRAIN_STRIDE as i32,
                    &[],
                    None,
                )?;
                let ebo = gl.create_buffer()?;
                gl.bind_vertex_array(Some(b.vao));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    bytes_u32(&far.indices),
                    glow::STATIC_DRAW,
                );
                gl.bind_vertex_array(None);
                b.ebo = Some(ebo);
                b.count = far.indices.len() as i32;
                self.far = Some(b);
            }
            let b = self.far.as_ref().unwrap();
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&verts), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        self.far_origin = origin;
        Ok(())
    }

    unsafe fn upload_terrain(&mut self, gl: &glow::Context, t: &TerrainData) -> Result<(), String> {
        unsafe {
            if self.terrain.is_none() {
                let mut b = Self::buffers(
                    gl,
                    &[(3, 0), (3, 3), (1, 6), (1, 7)],
                    TERRAIN_STRIDE as i32,
                    &[],
                    None,
                )?;
                let ebo = gl.create_buffer()?;
                gl.bind_vertex_array(Some(b.vao));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
                gl.bind_vertex_array(None);
                b.ebo = Some(ebo);
                self.terrain = Some(b);
            }
            let b = self.terrain.as_mut().unwrap();
            gl.bind_vertex_array(Some(b.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&t.verts), glow::STATIC_DRAW);
            // Every window has the same triangles: send them once.
            if b.count != t.indices.len() as i32 {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, b.ebo);
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    bytes_u32(&t.indices),
                    glow::STATIC_DRAW,
                );
            }
            gl.bind_vertex_array(None);
            b.count = t.indices.len() as i32;
            self.tiles = t.tiles.clone();
            self.scattered = t.instances.clone();
            Self::set_instances(gl, self.blobs.as_mut().unwrap(), &t.shadows, 4);

            // The same heights as a texture, for planting grass on the GPU.
            let n = ((t.verts.len() / TERRAIN_STRIDE) as f64).sqrt().round() as usize;
            let mut texels = Vec::with_capacity(n * n * 4);
            for v in t.verts.as_chunks::<TERRAIN_STRIDE>().0 {
                texels.extend_from_slice(&[v[1], v[6], v[7], 0.0]);
            }
            if self.height_tex.is_none() {
                self.height_tex = Some(gl.create_texture()?);
            }
            gl.active_texture(glow::TEXTURE0 + UNIT_HEIGHT);
            gl.bind_texture(glow::TEXTURE_2D, self.height_tex);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA32F as i32,
                n as i32,
                n as i32,
                0,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(bytes(&texels))),
            );
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            self.height_map = [
                (t.size / 2.0) as f32,
                (t.size / (n - 1) as f64) as f32,
                n as f32,
            ];

            // Water plane covering the window.
            let w = self.water.as_mut().unwrap();
            self.water_level = t.water_level.map(|l| l as f32);
            if let Some(level) = t.water_level {
                let h = if t.sea {
                    14_000.0
                } else {
                    // Out over the distant land too.
                    (terrain::FAR_SIZE / 2.0) as f32
                };
                let y = level as f32;
                let quad = [-h, y, -h, h, y, -h, h, y, h, -h, y, -h, h, y, h, -h, y, h];
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(w.vbo));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&quad), glow::STATIC_DRAW);
                w.count = 6;
            } else {
                w.count = 0;
            }
            Ok(())
        }
    }

    // --- off-screen targets -------------------------------------------------

    unsafe fn texture(
        gl: &glow::Context,
        w: i32,
        h: i32,
        internal: u32,
        format: u32,
        ty: u32,
        filter: u32,
    ) -> Result<glow::Texture, String> {
        unsafe {
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                internal as i32,
                w,
                h,
                0,
                format,
                ty,
                glow::PixelUnpackData::Slice(None),
            );
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, filter),
                (glow::TEXTURE_MAG_FILTER, filter),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            Ok(tex)
        }
    }

    /// A colour texture with a framebuffer to draw into it.
    unsafe fn target(gl: &glow::Context, w: i32, h: i32, c: Colour) -> Result<Target, String> {
        let (internal, format, ty) = c.texture();
        unsafe { Self::target_as(gl, w, h, internal, format, ty) }
    }

    unsafe fn target_as(
        gl: &glow::Context,
        w: i32,
        h: i32,
        internal: u32,
        format: u32,
        ty: u32,
    ) -> Result<Target, String> {
        unsafe {
            let tex = Self::texture(gl, w, h, internal, format, ty, glow::LINEAR)?;
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(tex);
                return Err("render target not supported".into());
            }
            Ok(Target { fbo, tex, w, h })
        }
    }

    unsafe fn make_targets(
        gl: &glow::Context,
        w: i32,
        h: i32,
        samples: i32,
        colour: Colour,
    ) -> Result<Targets, String> {
        unsafe {
            // What later passes read: the scene's colour and depth as textures.
            let resolved = Self::target(gl, w, h, colour)?;
            let depth_tex = match Self::texture(
                gl,
                w,
                h,
                glow::DEPTH_COMPONENT24,
                glow::DEPTH_COMPONENT,
                glow::UNSIGNED_INT,
                glow::NEAREST,
            ) {
                Ok(d) => d,
                Err(e) => {
                    gl.delete_framebuffer(resolved.fbo);
                    gl.delete_texture(resolved.tex);
                    return Err(e);
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(resolved.fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::DEPTH_ATTACHMENT,
                glow::TEXTURE_2D,
                Some(depth_tex),
                0,
            );
            let mut made = Made {
                fbos: vec![resolved.fbo],
                textures: vec![resolved.tex, depth_tex],
                renderbuffers: Vec::new(),
            };
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                made.delete(gl);
                return Err("resolve buffer not supported".into());
            }
            let (scene_fbo, water_copy) = if samples > 0 {
                // Smoothed edges: drawn into multisampled buffers, resolved
                // into the textures.
                let color_format = colour.texture().0;
                let scene_color = gl.create_renderbuffer()?;
                made.renderbuffers.push(scene_color);
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(scene_color));
                gl.renderbuffer_storage_multisample(
                    glow::RENDERBUFFER,
                    samples,
                    color_format,
                    w,
                    h,
                );
                let scene_depth = gl.create_renderbuffer()?;
                made.renderbuffers.push(scene_depth);
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(scene_depth));
                gl.renderbuffer_storage_multisample(
                    glow::RENDERBUFFER,
                    samples,
                    glow::DEPTH_COMPONENT24,
                    w,
                    h,
                );
                let scene_fbo = gl.create_framebuffer()?;
                made.fbos.push(scene_fbo);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene_fbo));
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::RENDERBUFFER,
                    Some(scene_color),
                );
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(scene_depth),
                );
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    made.delete(gl);
                    return Err("scene buffer not supported".into());
                }
                (scene_fbo, None)
            } else {
                // No smoothing: drawn straight into the textures, with no
                // copy at the end; the water, which sees through to what
                // lies beneath it, reads a copy of its own.
                let copy = match Self::target(gl, w, h, colour) {
                    Ok(c) => c,
                    Err(e) => {
                        made.delete(gl);
                        return Err(e);
                    }
                };
                made.fbos.push(copy.fbo);
                made.textures.push(copy.tex);
                let copy_depth = match Self::texture(
                    gl,
                    w,
                    h,
                    glow::DEPTH_COMPONENT24,
                    glow::DEPTH_COMPONENT,
                    glow::UNSIGNED_INT,
                    glow::NEAREST,
                ) {
                    Ok(d) => d,
                    Err(e) => {
                        made.delete(gl);
                        return Err(e);
                    }
                };
                made.textures.push(copy_depth);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(copy.fbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::TEXTURE_2D,
                    Some(copy_depth),
                    0,
                );
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    made.delete(gl);
                    return Err("water's copy not supported".into());
                }
                (
                    resolved.fbo,
                    Some(SceneCopy {
                        fbo: copy.fbo,
                        color: copy.tex,
                        depth: copy_depth,
                    }),
                )
            };
            let mut t = Targets {
                w,
                h,
                samples,
                asked: samples,
                hdr: colour != Colour::Bytes,
                scene_fbo,
                resolve_fbo: resolved.fbo,
                color_tex: resolved.tex,
                depth_tex,
                water_copy,
                made,
                down: Vec::new(),
                up: Vec::new(),
                sky: Self::target_as(
                    gl,
                    (w / 4).max(1),
                    (h / 4).max(1),
                    glow::R8,
                    glow::RED,
                    glow::UNSIGNED_BYTE,
                )?,
                // Quarter size: the shafts are soft, and look the same as at
                // half size for a quarter of the work.
                // One channel: the composite reads only how much light.
                rays: Self::target_as(
                    gl,
                    (w / 4).max(1),
                    (h / 4).max(1),
                    glow::R8,
                    glow::RED,
                    glow::UNSIGNED_BYTE,
                )?,
            };
            // The blur pyramid: halve until it gets small.
            let (mut lw, mut lh) = (w, h);
            for _ in 0..6 {
                lw = (lw / 2).max(1);
                lh = (lh / 2).max(1);
                t.down.push(Self::target(gl, lw, lh, colour)?);
                if lw.min(lh) <= 8 {
                    break;
                }
            }
            for d in &t.down[..t.down.len() - 1] {
                t.up.push(Self::target(gl, d.w, d.h, colour)?);
            }
            Ok(t)
        }
    }

    unsafe fn delete_targets(gl: &glow::Context, t: Targets) {
        unsafe {
            t.made.delete(gl);
            for x in t.down.into_iter().chain(t.up).chain([t.sky, t.rays]) {
                gl.delete_framebuffer(x.fbo);
                gl.delete_texture(x.tex);
            }
        }
    }

    unsafe fn drain_errors(gl: &glow::Context) {
        // Bounded: a lost context reports an error for ever.
        for _ in 0..32 {
            if unsafe { gl.get_error() } == glow::NO_ERROR {
                break;
            }
        }
    }

    /// Make sure the off-screen buffers match the view's size and quality.
    unsafe fn ensure_targets(&mut self, gl: &glow::Context, w: i32, h: i32, g: Graphics) {
        if self.direct {
            return;
        }
        unsafe {
            let samples = g.msaa().min(gl.get_parameter_i32(glow::MAX_SAMPLES).max(0));
            if let Some(t) = &self.targets {
                // Made for this size and these samples (even if the driver
                // could not do as many, which trying again would not change).
                if t.w == w && t.h == h && t.asked == samples {
                    return;
                }
            }
            if let Some(t) = self.targets.take() {
                Self::delete_targets(gl, t);
            }
            // Best first: floating point with anti-aliasing, down to plain 8
            // bit. `VELOFORGE_HDR=0` skips floating point, `=16` the packed
            // kind (to compare with the wider one).
            let only = std::env::var("VELOFORGE_HDR").unwrap_or_default();
            for (s, colour) in [
                (samples, Colour::Packed),
                (samples, Colour::Half),
                (0, Colour::Packed),
                (0, Colour::Half),
                (samples, Colour::Bytes),
                (0, Colour::Bytes),
            ] {
                let skip = match colour {
                    Colour::Packed => only == "0" || only == "16",
                    Colour::Half => only == "0",
                    Colour::Bytes => false,
                };
                if skip {
                    continue;
                }
                // Drain errors from failed attempts so they are not blamed on egui.
                Self::drain_errors(gl);
                if let Ok(mut t) = Self::make_targets(gl, w, h, s, colour) {
                    t.asked = samples;
                    let kind = match colour {
                        Colour::Packed => "packed floating point",
                        Colour::Half => "half floats",
                        Colour::Bytes => "8 bit",
                    };
                    self.events
                        .push(format!("the {w}x{h} drawing buffers ({kind})"));
                    self.targets = Some(t);
                    break;
                }
            }
            Self::drain_errors(gl);
            if self.targets.is_none() {
                self.direct = true;
            }
        }
    }

    unsafe fn ensure_shadow_maps(&mut self, gl: &glow::Context, g: Graphics) -> Result<(), String> {
        // A tiny stand-in keeps the shadow samplers valid when shadows are off.
        let res = g.shadow_res().max(4);
        let close_res = g.close_shadow_res().max(4);
        if self
            .shadow_maps
            .as_ref()
            .is_some_and(|s| s.res == res && s.close_res == close_res)
        {
            return Ok(());
        }
        self.events.push("the shadow maps".into());
        unsafe {
            if let Some(s) = self.shadow_maps.take() {
                for k in 0..3 {
                    gl.delete_framebuffer(s.fbo[k]);
                    gl.delete_texture(s.tex[k]);
                }
            }
            let mut fbos = Vec::new();
            let mut texs = Vec::new();
            for size in [res, res, close_res] {
                let tex = Self::texture(
                    gl,
                    size,
                    size,
                    glow::DEPTH_COMPONENT24,
                    glow::DEPTH_COMPONENT,
                    glow::UNSIGNED_INT,
                    glow::LINEAR,
                )?;
                gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_COMPARE_MODE,
                    glow::COMPARE_REF_TO_TEXTURE as i32,
                );
                gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_COMPARE_FUNC,
                    glow::LEQUAL as i32,
                );
                let fbo = gl.create_framebuffer()?;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::TEXTURE_2D,
                    Some(tex),
                    0,
                );
                gl.draw_buffers(&[glow::NONE]);
                gl.read_buffer(glow::NONE);
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    return Err("shadow maps not supported".into());
                }
                // Everything is lit until the first shadow pass.
                gl.clear_depth_f32(1.0);
                gl.depth_mask(true);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                fbos.push(fbo);
                texs.push(tex);
            }
            self.shadow_maps = Some(ShadowMaps {
                res,
                fbo: [fbos[0], fbos[1], fbos[2]],
                tex: [texs[0], texs[1], texs[2]],
                close_res,
                far: None,
            });
        }
        Ok(())
    }

    // --- per-pass helpers ---------------------------------------------------

    /// Bind a program and set the uniforms every lit shader shares.
    unsafe fn common(&mut self, gl: &glow::Context, name: &'static str, f: &FrameData) {
        let (texels, inv_res, far_vp) = match &self.shadow_maps {
            Some(s) => (f.shadow_texels, 1.0 / s.res as f32, s.far_vp(f)),
            None => ([0.0; 2], 1.0, f.light_vp[1]),
        };
        let encode = !self.targets.as_ref().is_some_and(|t| t.hdr);
        unsafe {
            let p = self.programs.get_mut(name).unwrap();
            gl.use_program(Some(p.id));
            p.m4(gl, "u_vp", &f.vp);
            p.v3(gl, "u_cam", f.cam);
            p.v3(gl, "u_eye", f.cam);
            p.v3(gl, "u_sun", f.sun);
            let l = &f.look;
            for (name, v) in [
                ("u_sun_col", l.sun_col),
                ("u_sky_top", l.sky_top),
                ("u_sky_hor", l.sky_hor),
                ("u_sky_anti", l.sky_anti),
                ("u_cloud_lit", l.cloud_lit),
                ("u_cloud_dark", l.cloud_dark),
                ("u_disk", l.disk),
                ("u_lamp_pos", f.lamp_pos),
                ("u_lamp_dir", f.lamp_dir),
                ("u_grass0", l.grass[0]),
                ("u_grass1", l.grass[1]),
                ("u_grass2", l.grass[2]),
            ] {
                p.v3(gl, name, v);
            }
            for (name, v) in [
                ("u_fog", l.fog),
                ("u_exposure", l.exposure),
                ("u_desat", l.desat),
                ("u_fog_falloff", l.fog_falloff),
                ("u_glow", l.glow),
                ("u_clouds", l.clouds),
                ("u_stars", l.stars),
                ("u_wet", l.wet),
                ("u_lamp", l.lamp),
                ("u_night", l.night),
                ("u_moon", l.night),
                ("u_time", f.time),
                ("u_encode", if encode { 1.0 } else { 0.0 }),
            ] {
                p.f1(gl, name, v);
            }
            p.f2(gl, "u_origin", f.origin.0 as f32, f.origin.1 as f32);
            p.m4(gl, "u_lvp0", &f.light_vp[0]);
            p.m4(gl, "u_lvp1", &far_vp);
            p.i1(gl, "u_sm0", UNIT_SM0 as i32);
            p.i1(gl, "u_sm1", UNIT_SM1 as i32);
            p.i1(gl, "u_sm2", UNIT_SM2 as i32);
            p.i1(gl, "u_sm2_depth", UNIT_SM2_DEPTH as i32);
            p.i1(gl, "u_cloud_map", UNIT_CLOUD as i32);
            p.v3(gl, "u_cloud_box", self.cloud_box);
            p.i1(gl, "u_haze", UNIT_HAZE as i32);
            let haze = self.haze_map.is_some() && name != "haze_map";
            p.f1(gl, "u_haze_on", if haze { 1.0 } else { 0.0 });
            p.i1(gl, "u_ground", UNIT_GROUND as i32);
            p.i1(gl, "u_noise", UNIT_NOISE as i32);
            let ground = self.ground_map.is_some() && self.ground_min.is_some();
            p.f1(
                gl,
                "u_ground_half",
                if ground { self.height_map[0] } else { 0.0 },
            );
            let strength = if f.graphics.shadows == Graphics::OFF {
                0.0
            } else {
                l.shadow
            };
            gl.uniform_4_f32(p.loc(gl, "u_sm"), strength, texels[0], texels[1], inv_res);
            // The close-up map, where your rider was drawn into it.
            let close = self.shadow_maps.as_ref().map_or(0, |s| s.close_res);
            match f.close_vp.filter(|_| strength > 0.0 && close > 4) {
                Some((vp, texel)) => {
                    p.m4(gl, "u_lvp2", &vp);
                    // How much wider a shadow's soft edge grows per metre
                    // from what casts it, as a share of the map's width.
                    let spread = SUN_SOFTNESS / (2.0 * CLOSE_RADIUS);
                    gl.uniform_4_f32(p.loc(gl, "u_sm2c"), 1.0, texel, 1.0 / close as f32, spread);
                }
                None => gl.uniform_4_f32(p.loc(gl, "u_sm2c"), 0.0, 0.0, 1.0, 0.0),
            }
        }
    }

    /// Draw each rider's body with `program` (bound, its other uniforms
    /// set): the sculpted mesh bent by the rider's bones. The coarse riders
    /// too, unless `shadow` (they cast no shadow but a blob).
    unsafe fn draw_skins(
        &mut self,
        gl: &glow::Context,
        f: &FrameData,
        program: &'static str,
        shadow: bool,
    ) {
        unsafe { self.draw_skins_of(gl, f, program, shadow, 0..f.skins.len()) }
    }

    /// Draw the bodies of the full riders in `which` (see [`Self::draw_skins`]).
    unsafe fn draw_skins_of(
        &mut self,
        gl: &glow::Context,
        f: &FrameData,
        program: &'static str,
        shadow: bool,
        which: std::ops::Range<usize>,
    ) {
        // The coarse body, or the full one while it is still being made.
        let coarse = self.coarse_skin.as_ref().or(self.skin.as_ref());
        let none = Vec::new();
        let sets = [
            (
                self.skin.as_ref(),
                &f.skins[which.start.min(f.skins.len())..which.end.min(f.skins.len())],
            ),
            (coarse, if shadow { &none } else { &f.coarse_skins }),
        ];
        unsafe {
            let p = self.programs.get_mut(program).unwrap();
            let bones_at = p.loc(gl, "u_bones").cloned();
            let kit_at = p.loc(gl, "u_kit").cloned();
            for (mesh, skins) in sets {
                let Some((vao, count)) = mesh.map(|b| (b.vao, b.count)) else {
                    continue;
                };
                gl.bind_vertex_array(Some(vao));
                for (bones, kit) in skins {
                    gl.uniform_matrix_4_f32_slice(bones_at.as_ref(), false, bones.as_flattened());
                    gl.uniform_3_f32_slice(kit_at.as_ref(), kit.as_flattened());
                    gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, 0);
                }
            }
        }
    }

    /// Sculpt the rider's body and hand it to the graphics card.
    unsafe fn upload_skin(gl: &glow::Context, skin: &body::Skin) -> Result<Buffers, String> {
        unsafe {
            let mut b = Self::buffers(
                gl,
                &[(3, 0), (3, 3), (3, 6), (1, 9), (4, 10), (4, 14)],
                body::STRIDE as i32,
                &skin.vertices,
                None,
            )?;
            let ebo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(b.vao));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                bytes_u32(&skin.indices),
                glow::STATIC_DRAW,
            );
            gl.bind_vertex_array(None);
            b.ebo = Some(ebo);
            b.count = skin.indices.len() as i32;
            Ok(b)
        }
    }

    /// Draw instanced objects with the program that is bound.
    /// The terrain tiles `vp` can see (all `count` indices without tiles).
    /// Draw the land's tiles that `vp` can see; with `eye`, nearest first,
    /// so that land behind a nearer hill fails the depth test before it is
    /// worked out.
    unsafe fn draw_terrain(&self, gl: &glow::Context, vp: &M4, count: i32, eye: Option<V3>) {
        unsafe {
            if self.tiles.is_empty() {
                gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, 0);
                return;
            }
            for (offset, n) in visible_runs(vp, &self.tiles, eye) {
                gl.draw_elements(glow::TRIANGLES, n, glow::UNSIGNED_INT, offset);
            }
        }
    }

    /// Start timing stage `k` of this frame (see [`STAGES`]); `k == 0` also
    /// collects the results from a few frames ago.
    unsafe fn time_stage(&mut self, gl: &glow::Context, k: usize) {
        if !self.timing || self.timers_failed {
            return;
        }
        unsafe {
            if self.timers.is_none() {
                let v = gl.version();
                if v.is_embedded || (v.major, v.minor) < (3, 3) {
                    self.timers_failed = true;
                    return;
                }
                let mut q = Vec::new();
                for _ in 0..4 {
                    let mut set = Vec::new();
                    for _ in 0..STAGES {
                        match gl.create_query() {
                            Ok(x) => set.push(x),
                            Err(_) => {
                                self.timers_failed = true;
                                return;
                            }
                        }
                    }
                    q.push(std::array::from_fn(|i| set[i]));
                }
                let mut targets = vec![glow::PRIMITIVES_GENERATED, glow::SAMPLES_PASSED];
                if (v.major, v.minor) >= (4, 6)
                    || gl
                        .supported_extensions()
                        .contains("GL_ARB_pipeline_statistics_query")
                {
                    targets.push(glow::FRAGMENT_SHADER_INVOCATIONS);
                    targets.push(glow::VERTEX_SHADER_INVOCATIONS);
                }
                // Only when asked: counting can hold the card up.
                let counted = if self.counting {
                    Self::counting_queries(gl, q.len())
                } else {
                    None
                };
                self.timers = Some(Timers {
                    used: vec![false; q.len()],
                    q,
                    counted,
                    targets,
                    frame: 0,
                });
            }
            let t = self.timers.as_mut().unwrap();
            if k > 0 {
                gl.end_query(glow::TIME_ELAPSED);
                if t.counted.is_some() {
                    for &target in &t.targets {
                        gl.end_query(target);
                    }
                }
            } else {
                t.frame = (t.frame + 1) % t.q.len();
                let slot = t.frame;
                if t.used[slot] {
                    let set = t.q[slot];
                    if gl.get_query_parameter_u32(set[STAGES - 1], glow::QUERY_RESULT_AVAILABLE)
                        != 0
                    {
                        let ms = set.map(|q| {
                            gl.get_query_parameter_u64(q, glow::QUERY_RESULT) as f32 / 1.0e6
                        });
                        self.gpu_ms = Some(ms);
                        let stats = t.targets.len() > 2;
                        self.counts = t.counted.as_ref().map(|c| {
                            c[slot].map(|[tri, smp, frag, vtx]| StageCounts {
                                triangles: gl.get_query_parameter_u64(tri, glow::QUERY_RESULT),
                                samples: gl.get_query_parameter_u64(smp, glow::QUERY_RESULT),
                                fragments: stats
                                    .then(|| gl.get_query_parameter_u64(frag, glow::QUERY_RESULT)),
                                vertices: stats
                                    .then(|| gl.get_query_parameter_u64(vtx, glow::QUERY_RESULT)),
                            })
                        });
                    }
                }
                t.used[slot] = true;
            }
            let q = self.timers.as_ref().unwrap();
            gl.begin_query(glow::TIME_ELAPSED, q.q[q.frame][k]);
            if let Some(c) = &q.counted {
                for (&target, query) in q.targets.iter().zip(c[q.frame][k]) {
                    gl.begin_query(target, query);
                }
            }
        }
    }

    /// Queries to count each stage's drawing, for `frames` frames in flight
    /// (None if the driver cannot make them).
    unsafe fn counting_queries(
        gl: &glow::Context,
        frames: usize,
    ) -> Option<Vec<[[glow::Query; 4]; STAGES]>> {
        let mut counted = Vec::new();
        for _ in 0..frames {
            let mut set = Vec::new();
            for _ in 0..STAGES * 4 {
                set.push(unsafe { gl.create_query() }.ok()?);
            }
            counted.push(std::array::from_fn(|i| {
                [set[4 * i], set[4 * i + 1], set[4 * i + 2], set[4 * i + 3]]
            }));
        }
        Some(counted)
    }

    /// End the last stage of this frame.
    unsafe fn time_end(&mut self, gl: &glow::Context) {
        if self.timing && !self.timers_failed {
            if let Some(t) = &self.timers {
                unsafe {
                    gl.end_query(glow::TIME_ELAPSED);
                    if t.counted.is_some() {
                        for &target in &t.targets {
                            gl.end_query(target);
                        }
                    }
                }
            }
        }
    }

    unsafe fn draw_instanced(&self, gl: &glow::Context, which: &[usize]) {
        unsafe {
            for &i in which {
                Self::draw_object(gl, &self.objects[i], self.objects[i].instances);
            }
        }
    }

    /// Draw `n` instances of object `b`, from its indices where it has them.
    unsafe fn draw_object(gl: &glow::Context, b: &Buffers, n: i32) {
        if n <= 0 || b.count <= 0 {
            return;
        }
        unsafe {
            gl.bind_vertex_array(Some(b.vao));
            if b.ebo.is_some() {
                gl.draw_elements_instanced(glow::TRIANGLES, b.count, b.index_type, 0, n);
            } else {
                gl.draw_arrays_instanced(glow::TRIANGLES, 0, b.count, n);
            }
        }
    }

    /// Draw the vertices `range` of the riders' bikes (clamped to those
    /// there are).
    unsafe fn draw_rider_bikes(&self, gl: &glow::Context, range: std::ops::Range<usize>) {
        let b = &self.objects[OBJ_RIDER];
        let n = b.count.max(0) as usize;
        let (a, z) = (range.start.min(n), range.end.min(n));
        if b.instances > 0 && z > a {
            unsafe {
                gl.bind_vertex_array(Some(b.vao));
                gl.draw_arrays_instanced(glow::TRIANGLES, a as i32, (z - a) as i32, b.instances);
            }
        }
    }

    /// Draw the instances that cast a shadow into cascade `k`.
    unsafe fn draw_shadowed(&self, gl: &glow::Context, which: &[usize], k: usize) {
        unsafe {
            for &i in which {
                let b = &self.objects[i];
                Self::draw_object(gl, b, b.shadowed[k].min(b.instances));
            }
        }
    }

    /// Render the two shadow cascades from the sun's point of view.
    unsafe fn shadow_pass(&mut self, gl: &glow::Context, f: &FrameData) {
        let Some(maps) = &self.shadow_maps else {
            return;
        };
        let (res, fbos, close_res) = (maps.res, maps.fbo, maps.close_res);
        // The far cascade every other frame (`FAR_CASCADE_EVERY`).
        let far_due = far_cascade_due(
            maps.far.as_ref(),
            &f.light_vp[1],
            f.cam,
            f.sun,
            f.origin,
            f.far_movers,
        );
        let maps = self.shadow_maps.as_mut().unwrap();
        maps.far = Some(match maps.far {
            Some(held) if !far_due => FarCascade {
                age: held.age + 1,
                ..held
            },
            _ => FarCascade {
                vp: f.light_vp[1],
                sun: f.sun,
                origin: f.origin,
                age: 0,
            },
        });
        let cascades = if far_due { 2 } else { 1 };
        let light_vp = [f.light_vp[0], maps.far_vp(f)];
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.color_mask(false, false, false, false);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(2.5, 6.0);
            gl.viewport(0, 0, res, res);
            for (k, fbo) in fbos[..cascades].iter().copied().enumerate() {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.clear_depth_f32(1.0);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                if let Some(t) = &self.terrain {
                    let (vao, count) = (t.vao, t.count);
                    let p = self.programs.get_mut("sh_terrain").unwrap();
                    gl.use_program(Some(p.id));
                    p.m4(gl, "u_vp", &light_vp[k]);
                    gl.bind_vertex_array(Some(vao));
                    self.draw_terrain(gl, &light_vp[k], count, None);
                }
                let p = self.programs.get_mut("sh_object").unwrap();
                gl.use_program(Some(p.id));
                p.m4(gl, "u_vp", &light_vp[k]);
                p.f2(gl, "u_origin", f.origin.0 as f32, f.origin.1 as f32);
                p.f1(gl, "u_obj_time", f.time);
                p.f1(gl, "u_wind", f.look.wind);
                // Trees dissolving between levels cast their shadow with
                // both: the shapes are alike, so it hardly shows. Only the
                // trees whose shadow can fall into this cascade.
                self.draw_shadowed(gl, &TREE_CASTERS, k);
                self.draw_instanced(gl, &BUSHES);
                if k == 1 {
                    self.draw_instanced(gl, &[OBJ_PINE_FAR, OBJ_BROAD_FAR]);
                    // Cards cast their shadow turned towards the sun.
                    let p = self.programs.get_mut("sh_card").unwrap();
                    gl.use_program(Some(p.id));
                    p.m4(gl, "u_vp", &light_vp[k]);
                    p.f2(gl, "u_origin", f.origin.0 as f32, f.origin.1 as f32);
                    p.f1(gl, "u_obj_time", f.time);
                    p.f1(gl, "u_wind", f.look.wind);
                    p.v3(gl, "u_eye", f.cam);
                    self.draw_cards(gl, "sh_card", f.sun);
                    std::mem::swap(&mut self.cards, &mut self.shadow_cards);
                    self.draw_cards(gl, "sh_card", f.sun);
                    std::mem::swap(&mut self.cards, &mut self.shadow_cards);
                }
                // Back to the objects' own program (the far cascade used the
                // cards'), standing still.
                let p = self.programs.get_mut("sh_object").unwrap();
                gl.use_program(Some(p.id));
                p.f1(gl, "u_wind", 0.0);
                // Walls only where their shadow can fall into this cascade:
                // the close-up one has few of the many in view.
                for kind in STILL {
                    if kind != terrain::WALL {
                        self.draw_instanced(gl, &[kind]);
                    }
                }
                self.draw_shadowed(gl, &[terrain::WALL, OBJ_WALL_FAR], k);
                self.draw_instanced(gl, &[OBJ_POST, OBJ_PLANK]);
                // Other riders' bikes, but not the coarse riders' (the last); yours
                // casts into the close-up map instead.
                let own = if f.close_vp.is_some() { f.own_bike } else { 0 };
                self.draw_rider_bikes(gl, own..self.shadow_verts.max(0) as usize);
                self.draw_instanced(gl, &BUILDINGS);
                let p = self.programs.get_mut("sh_skinned").unwrap();
                gl.use_program(Some(p.id));
                p.m4(gl, "u_vp", &light_vp[k]);
                let first = usize::from(f.close_vp.is_some());
                self.draw_skins_of(gl, f, "sh_skinned", true, first..usize::MAX);
            }
            // Your rider alone, close up: fine enough for the wheels and
            // frame, and their shadow reaching the tyres.
            if let Some((vp, _)) = f.close_vp {
                gl.viewport(0, 0, close_res, close_res);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbos[2]));
                gl.clear_depth_f32(1.0);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                gl.polygon_offset(1.5, 2.0);
                let p = self.programs.get_mut("sh_object").unwrap();
                gl.use_program(Some(p.id));
                p.m4(gl, "u_vp", &vp);
                p.f1(gl, "u_wind", 0.0);
                self.draw_rider_bikes(gl, 0..f.own_bike);
                let p = self.programs.get_mut("sh_skinned").unwrap();
                gl.use_program(Some(p.id));
                p.m4(gl, "u_vp", &vp);
                self.draw_skins_of(gl, f, "sh_skinned", true, 0..1);
            }
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.color_mask(true, true, true, true);
        }
    }

    /// Work out the cloud shadows once, for the patch of cloud deck above
    /// the view, instead of for every pixel that is lit (`CLOUD_MAP_FS`).
    /// Without the map, each pixel works them out itself.
    unsafe fn cloud_pass(&mut self, gl: &glow::Context, f: &FrameData) {
        unsafe {
            if self.cloud_map.is_none() && !self.cloud_map_failed {
                Self::drain_errors(gl);
                match Self::target(gl, CLOUD_MAP_SIZE, CLOUD_MAP_SIZE, Colour::Bytes) {
                    Ok(t) => self.cloud_map = Some(t),
                    Err(_) => self.cloud_map_failed = true,
                }
                Self::drain_errors(gl);
            }
            let Some(fbo) = self.cloud_map.as_ref().map(|m| m.fbo) else {
                self.cloud_box = [0.0; 3];
                return;
            };
            // Centred where the line from the camera towards the sun meets
            // the deck (as `cloud_q` in the shaders).
            let t = 1400.0 / f.sun[1].max(0.12);
            self.cloud_box = [
                f.cam[0] + f.sun[0] * t + f.origin.0 as f32 + f.time * 6.0,
                -(f.cam[2] + f.sun[2] * t) + f.origin.1 as f32 + f.time * 2.0,
                CLOUD_MAP_HALF,
            ];
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, CLOUD_MAP_SIZE, CLOUD_MAP_SIZE);
            gl.disable(glow::DEPTH_TEST);
            self.common(gl, "cloud_map", f);
            gl.bind_vertex_array(self.sky_vao);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    /// Work out the final colour pass's tonemap and grade ahead, into a
    /// small 3D table (`GRADE_LUT_FS`), whenever the look changes: the
    /// composite then reads each pixel's colour from it instead of working
    /// the curves out in each of the screen's pixels. False when there is
    /// no table (it can't be drawn to here, or `VELOFORGE_GRADE_LUT=off`).
    unsafe fn grade_lut_pass(&mut self, gl: &glow::Context, f: &FrameData) -> bool {
        unsafe {
            if grade_lut_off() {
                self.grade_lut_failed = true;
            }
            if self.grade_lut_failed {
                return false;
            }
            let n = shaders::GRADE_LUT_SIZE;
            let Some(tex) = self.grade_lut.or_else(|| {
                Self::drain_errors(gl);
                let tex = gl.create_texture().ok()?;
                gl.bind_texture(glow::TEXTURE_3D, Some(tex));
                gl.tex_image_3d(
                    glow::TEXTURE_3D,
                    0,
                    glow::RGB10_A2 as i32,
                    n,
                    n,
                    n,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_INT_2_10_10_10_REV,
                    glow::PixelUnpackData::Slice(None),
                );
                for (k, v) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_R, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_3D, k, v as i32);
                }
                gl.bind_texture(glow::TEXTURE_3D, None);
                if gl.get_error() != glow::NO_ERROR {
                    gl.delete_texture(tex);
                    return None;
                }
                self.grade_lut = Some(tex);
                Some(tex)
            }) else {
                self.grade_lut_failed = true;
                return false;
            };
            let l = &f.look;
            let look = [
                l.desat,
                l.grade[0],
                l.grade[1],
                l.tint_shadow[0],
                l.tint_shadow[1],
                l.tint_shadow[2],
                l.tint_light[0],
                l.tint_light[1],
                l.tint_light[2],
            ];
            if self.grade_lut_look == Some(look) {
                return true;
            }
            let Ok(fbo) = gl.create_framebuffer() else {
                self.grade_lut_failed = true;
                return false;
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, n, n);
            let p = self.programs.get_mut("grade_lut").unwrap();
            gl.use_program(Some(p.id));
            p.f1(gl, "u_desat", l.desat);
            p.v3(gl, "u_grade", l.grade);
            p.v3(gl, "u_tint_shadow", l.tint_shadow);
            p.v3(gl, "u_tint_light", l.tint_light);
            let mut whole = true;
            for b in 0..n {
                gl.framebuffer_texture_layer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    Some(tex),
                    0,
                    b,
                );
                if b == 0
                    && gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE
                {
                    whole = false;
                    break;
                }
                p.f1(gl, "u_slice", b as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.delete_framebuffer(fbo);
            if !whole {
                self.grade_lut_failed = true;
                return false;
            }
            self.grade_lut_look = Some(look);
            true
        }
    }

    /// Work out the haze's colour each way once a frame (`HAZE_MAP_FS`),
    /// instead of in every pixel of the scene that the haze reaches.
    /// Without the map (no half floats to draw to), each pixel works it
    /// out itself.
    unsafe fn haze_pass(&mut self, gl: &glow::Context, f: &FrameData) {
        unsafe {
            if haze_off() {
                self.haze_map_failed = true;
            }
            if self.haze_map.is_none() && !self.haze_map_failed {
                Self::drain_errors(gl);
                match Self::target(gl, HAZE_MAP_W, HAZE_MAP_H, Colour::Half) {
                    Ok(t) => {
                        gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
                        gl.tex_parameter_i32(
                            glow::TEXTURE_2D,
                            glow::TEXTURE_WRAP_S,
                            glow::REPEAT as i32,
                        );
                        gl.bind_texture(glow::TEXTURE_2D, None);
                        self.haze_map = Some(t);
                    }
                    Err(_) => self.haze_map_failed = true,
                }
                Self::drain_errors(gl);
            }
            let Some(fbo) = self.haze_map.as_ref().map(|m| m.fbo) else {
                return;
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, HAZE_MAP_W, HAZE_MAP_H);
            gl.disable(glow::DEPTH_TEST);
            self.common(gl, "haze_map", f);
            gl.bind_vertex_array(self.sky_vao);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.active_texture(glow::TEXTURE0 + UNIT_HAZE);
            gl.bind_texture(glow::TEXTURE_2D, self.haze_map.as_ref().map(|m| m.tex));
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Work out the road's slowly changing noise once (`ROAD_MAP_FS`) for
    /// the 256 m of road around the rider, instead of in every pixel of it,
    /// every frame. The map wraps round along the road, so as the rider
    /// moves on only the rows newly ahead are worked out. Past the map, or
    /// without it, each pixel works the noise out itself.
    unsafe fn road_pass(&mut self, gl: &glow::Context, f: &FrameData) {
        unsafe {
            self.road_win = [1.0, 0.0];
            // `VELOFORGE_ROAD_MAP=off` works it out in every pixel, as
            // before, to compare.
            if std::env::var("VELOFORGE_ROAD_MAP").is_ok_and(|v| v == "off") {
                self.road_map_failed = true;
            }
            if self.road_map.is_none() && !self.road_map_failed {
                self.road_map = Self::make_road_map(gl).ok();
                self.road_map_failed = self.road_map.is_none();
            }
            let Some(fbo) = self.road_map.as_ref().map(|m| m.fbo) else {
                return;
            };
            // From just behind where the road drawn this frame begins.
            let start = f
                .road
                .iter()
                .skip(4)
                .step_by(5)
                .fold(f32::INFINITY, |a, &v| a.min(v));
            if !start.is_finite() {
                return;
            }
            let g0 = (start as f64 * ROAD_MAP_PER_M).floor() as i64 - 16;
            let (from, to) = match self.road_g0 {
                Some(old) if g0 >= old && g0 - old < ROAD_MAP_ROWS => {
                    (old + ROAD_MAP_ROWS, g0 + ROAD_MAP_ROWS)
                }
                _ => (g0, g0 + ROAD_MAP_ROWS),
            };
            self.road_g0 = Some(g0);
            self.road_win = [
                ((g0 + 1) as f64 / ROAD_MAP_PER_M) as f32,
                ((g0 + ROAD_MAP_ROWS - 1) as f64 / ROAD_MAP_PER_M) as f32,
            ];
            if from >= to {
                return;
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, ROAD_MAP_COLS, ROAD_MAP_ROWS as i32);
            let mut egui_box = [0i32; 4];
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut egui_box);
            gl.enable(glow::SCISSOR_TEST);
            gl.disable(glow::DEPTH_TEST);
            self.common(gl, "road_map", f);
            let p = self.programs.get_mut("road_map").unwrap();
            p.f1(gl, "u_g0", g0 as f32);
            gl.active_texture(glow::TEXTURE0 + UNIT_NOISE);
            gl.bind_texture(glow::TEXTURE_2D, self.noise_tex);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(self.sky_vao);
            // The rows wrap round: one stretch, or two either side of the end.
            let mut g = from;
            while g < to {
                let r = g.rem_euclid(ROAD_MAP_ROWS);
                let n = (to - g).min(ROAD_MAP_ROWS - r);
                gl.scissor(0, r as i32, ROAD_MAP_COLS, n as i32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                g += n;
            }
            gl.disable(glow::SCISSOR_TEST);
            let [bx, by, bw, bh] = egui_box;
            gl.scissor(bx, by, bw, bh);
        }
    }

    unsafe fn make_road_map(gl: &glow::Context) -> Result<RoadMap, String> {
        unsafe {
            Self::drain_errors(gl);
            let rows = ROAD_MAP_ROWS as i32;
            let a = Self::texture(
                gl,
                ROAD_MAP_COLS,
                rows,
                glow::RGBA16F,
                glow::RGBA,
                glow::HALF_FLOAT,
                glow::LINEAR,
            )?;
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
            let b = Self::texture(
                gl,
                ROAD_MAP_COLS,
                rows,
                glow::R16F,
                glow::RED,
                glow::HALF_FLOAT,
                glow::LINEAR,
            )?;
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            for (k, t) in [(glow::COLOR_ATTACHMENT0, a), (glow::COLOR_ATTACHMENT1, b)] {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, k, glow::TEXTURE_2D, Some(t), 0);
            }
            gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1]);
            let complete =
                gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if !complete || gl.get_error() != glow::NO_ERROR {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(a);
                gl.delete_texture(b);
                return Err("road map not supported".into());
            }
            Ok(RoadMap { fbo, a, b })
        }
    }

    /// Work out the ground's large-scale noise once (`GROUND_MAP_FS`),
    /// instead of in every ground pixel, every frame. The map is pinned to
    /// the world and wraps round, so as the terrain window moves only the
    /// ground newly inside it is worked out, a piece a frame (it lies at the
    /// far edge of the window, deep in the haze). Without the map, each pixel
    /// works it out itself.
    unsafe fn ground_pass(&mut self, gl: &glow::Context, f: &FrameData) {
        unsafe {
            if self.height_tex.is_none() {
                return;
            }
            if self.ground_map.is_none() && !self.ground_map_failed {
                Self::drain_errors(gl);
                // Half floats where they can be drawn to, bytes otherwise.
                let made = Self::target(gl, GROUND_MAP_SIZE, GROUND_MAP_SIZE, Colour::Half)
                    .or_else(|_| Self::target(gl, GROUND_MAP_SIZE, GROUND_MAP_SIZE, Colour::Bytes));
                match made {
                    Ok(t) => {
                        gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
                        for k in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                            gl.tex_parameter_i32(glow::TEXTURE_2D, k, glow::REPEAT as i32);
                        }
                        gl.bind_texture(glow::TEXTURE_2D, None);
                        self.ground_map = Some(t);
                    }
                    Err(_) => self.ground_map_failed = true,
                }
                Self::drain_errors(gl);
            }
            let Some(fbo) = self.ground_map.as_ref().map(|m| m.fbo) else {
                return;
            };
            let half = (GROUND_MAP_SIZE / 2) as i64;
            let min = [
                f.origin.0.floor() as i64 - half,
                f.origin.1.floor() as i64 - half,
            ];
            let mut all = false;
            if self.ground_min != Some(min) {
                match self.ground_min.and_then(|old| ground_map_todo(old, min)) {
                    Some(parts) => self.ground_todo.extend(parts),
                    // The first map, or a jump beyond it: all of it, now.
                    None => {
                        self.ground_todo.clear();
                        all = true;
                    }
                }
                self.ground_min = Some(min);
            }
            let part = if all {
                Some([0, 0, GROUND_MAP_SIZE, GROUND_MAP_SIZE])
            } else {
                self.ground_todo.pop()
            };
            let Some([x, y, w, h]) = part else {
                return;
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, GROUND_MAP_SIZE, GROUND_MAP_SIZE);
            // The scissor box is egui's for the 3D view, which drawing it to
            // the screen uses later: put it back afterwards.
            let mut egui_box = [0i32; 4];
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut egui_box);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            gl.disable(glow::DEPTH_TEST);
            self.common(gl, "ground_map", f);
            let p = self.programs.get_mut("ground_map").unwrap();
            p.f2(gl, "u_map_min", min[0] as f32, min[1] as f32);
            gl.bind_vertex_array(self.sky_vao);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.disable(glow::SCISSOR_TEST);
            let [bx, by, bw, bh] = egui_box;
            gl.scissor(bx, by, bw, bh);
        }
    }

    /// Copy the scene drawn so far into the textures later passes read.
    /// Copy the smoothed scene into the textures later passes read: its
    /// colour, and its depth if `depth`. (Drawn without smoothing, it is in
    /// them already.)
    unsafe fn resolve(gl: &glow::Context, t: &Targets, depth: bool) {
        if t.scene_fbo == t.resolve_fbo {
            return;
        }
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.scene_fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(t.resolve_fbo));
            gl.blit_framebuffer(
                0,
                0,
                t.w,
                t.h,
                0,
                0,
                t.w,
                t.h,
                if depth {
                    glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT
                } else {
                    glow::COLOR_BUFFER_BIT
                },
                glow::NEAREST,
            );
        }
    }

    /// The scene so far, colour and depth, as textures the water can read
    /// while it is drawn into the scene: only its lowest `rows` (see
    /// `water_rows`), the rest left as it was.
    unsafe fn scene_for_water(
        gl: &glow::Context,
        t: &Targets,
        rows: i32,
    ) -> (glow::Texture, glow::Texture) {
        let rows = rows.clamp(0, t.h);
        unsafe {
            let (fbo, color, depth) = match &t.water_copy {
                Some(c) => (c.fbo, c.color, c.depth),
                None if t.scene_fbo == t.resolve_fbo => return (t.color_tex, t.depth_tex),
                None => (t.resolve_fbo, t.color_tex, t.depth_tex),
            };
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.scene_fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fbo));
            gl.blit_framebuffer(
                0,
                0,
                t.w,
                rows,
                0,
                0,
                t.w,
                rows,
                glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT,
                glow::NEAREST,
            );
            (color, depth)
        }
    }

    fn paint(&mut self, gl: &glow::Context, info: &egui::PaintCallbackInfo, f: &FrameData) {
        let t0 = std::time::Instant::now();
        self.mark(gl, MARK_3D);
        self.paint_frame(gl, info, f);
        self.mark(gl, MARK_3D_DONE);
        self.paint_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// Record GPU timestamp `k` of this frame (see `Marks`). At the start
    /// of a frame, read back the oldest frame in flight if it is done.
    fn mark(&mut self, gl: &glow::Context, k: usize) {
        if !self.timing || self.marks_failed {
            return;
        }
        unsafe {
            if self.marks.is_none() {
                let mut q = Vec::new();
                for _ in 0..4 {
                    let mut set = Vec::new();
                    for _ in 0..4 {
                        match gl.create_query() {
                            Ok(x) => set.push(x),
                            Err(_) => {
                                self.marks_failed = true;
                                return;
                            }
                        }
                    }
                    q.push(std::array::from_fn(|i| set[i]));
                }
                self.marks = Some(Marks {
                    issued: vec![[false; 4]; q.len()],
                    q,
                    frame: 0,
                    last_end: None,
                });
            }
            let m = self.marks.as_mut().unwrap();
            if k == MARK_BEGIN {
                m.frame = (m.frame + 1) % m.q.len();
                let slot = m.frame;
                let set = m.q[slot];
                let complete = m.issued[slot].iter().all(|&i| i);
                if complete
                    && gl.get_query_parameter_u32(set[MARK_END], glow::QUERY_RESULT_AVAILABLE) != 0
                {
                    let t = set.map(|q| gl.get_query_parameter_u64(q, glow::QUERY_RESULT));
                    let ms = |a: u64, b: u64| b.saturating_sub(a) as f32 / 1.0e6;
                    let egui = ms(t[MARK_BEGIN], t[MARK_3D]) + ms(t[MARK_3D_DONE], t[MARK_END]);
                    // Showing the frame read back before this one: from when
                    // it was done to when this one began.
                    if let Some(prev) = m.last_end {
                        self.other_ms = Some([egui, ms(prev, t[MARK_BEGIN])]);
                    }
                    m.last_end = Some(t[MARK_END]);
                } else {
                    m.last_end = None;
                }
                m.issued[slot] = [false; 4];
            } else if !m.issued[m.frame][MARK_BEGIN] {
                // This frame's start was not marked: leave it out.
                return;
            }
            gl.query_counter(m.q[m.frame][k], glow::TIMESTAMP);
            m.issued[m.frame][k] = true;
        }
    }

    fn paint_frame(&mut self, gl: &glow::Context, info: &egui::PaintCallbackInfo, f: &FrameData) {
        if self.error.is_some() {
            return;
        }
        unsafe {
            if !self.ready {
                if let Err(e) = self.init(gl) {
                    self.error = Some(e);
                    return;
                }
                self.ready = true;
                self.make_card_room(gl);
            }
            if !self.skin_tried {
                if let Some(skin) = SKIN.get() {
                    // Without it the bike is still drawn.
                    self.skin_tried = true;
                    self.skin = Self::upload_skin(gl, skin).ok();
                    self.events.push("the rider's body".into());
                }
            }
            if !self.coarse_tried {
                if let Some(skin) = COARSE_SKIN.get() {
                    self.coarse_tried = true;
                    self.coarse_skin = Self::upload_skin(gl, skin).ok();
                }
            }
            if let Some(t) = &f.terrain {
                self.land_uploads += 1;
                // The far cascade holds the land that was.
                if let Some(maps) = &mut self.shadow_maps {
                    maps.far = None;
                }
                self.events.push("the land".into());
                self.land = Some(t.clone());
                if let Err(e) = self.upload_terrain(gl, t) {
                    self.error = Some(e);
                    return;
                }
            }
            if let Some(far) = &f.far {
                self.far_data = Some(far.clone());
                self.far_origin = (f64::NAN, f64::NAN);
                self.events.push("the distant land and mountains".into());
                if let Err(e) = self.upload_mountains(gl, &far.mountains) {
                    self.error = Some(e);
                    return;
                }
            }
            if self.far_data.is_some() && self.far_origin != f.origin {
                self.events.push("the distant land moved".into());
                if let Err(e) = self.upload_far(gl, f.origin) {
                    self.error = Some(e);
                    return;
                }
            }
            // Whatever egui was drawing into is where the finished frame goes.
            let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let view = info.viewport_in_pixels();
            let (w, h) = (view.width_px.max(1), view.height_px.max(1));
            if let Err(e) = self
                .ensure_shadow_maps(gl, f.graphics)
                .and_then(|_| self.ensure_grass(gl, f.graphics))
            {
                self.error = Some(e);
                return;
            }
            let scale = f.render_scale;
            let (rw, rh) = (
                ((w as f32 * scale).round() as i32).max(1),
                ((h as f32 * scale).round() as i32).max(1),
            );
            self.ensure_targets(gl, rw, rh, f.graphics);

            // Per-frame geometry.
            let road = self.road.as_mut().unwrap();
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(road.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.road), glow::STREAM_DRAW);
            road.count = (f.road.len() / 5) as i32;
            let rider = &mut self.objects[OBJ_RIDER];
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(rider.vbo));
            let (near, far) = (bytes(&f.rider), bytes(&f.coarse_bikes));
            gl.buffer_data_size(
                glow::ARRAY_BUFFER,
                (near.len() + far.len()) as i32,
                glow::STREAM_DRAW,
            );
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, near);
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, near.len() as i32, far);
            rider.count = ((f.rider.len() + f.coarse_bikes.len()) / mesh::VERTEX_STRIDE) as i32;
            self.shadow_verts = f.shadow_verts;
            self.ensure_card_textures(gl);
            self.split_scattered(gl, f);
            Self::set_instances(gl, &mut self.objects[OBJ_POST], &f.posts, INSTANCE_STRIDE);
            Self::set_instances(
                gl,
                &mut self.objects[OBJ_REFLECTOR],
                &f.reflectors,
                INSTANCE_STRIDE,
            );
            Self::set_instances(gl, &mut self.objects[OBJ_PLANK], &f.planks, INSTANCE_STRIDE);
            Self::set_instances(gl, self.rider_blob.as_mut().unwrap(), &f.rider_shadow, 6);

            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);

            self.time_stage(gl, 0);
            self.cloud_pass(gl, f);
            self.haze_pass(gl, f);
            self.road_pass(gl, f);
            self.ground_pass(gl, f);
            let shadows = f.graphics.shadows != Graphics::OFF && f.look.shadow > 0.0;
            if shadows {
                self.shadow_pass(gl, f);
            } else if let Some(maps) = &mut self.shadow_maps {
                maps.far = None;
            }
            if let Some(maps) = &self.shadow_maps {
                for (unit, tex) in [
                    (UNIT_SM0, maps.tex[0]),
                    (UNIT_SM1, maps.tex[1]),
                    (UNIT_SM2, maps.tex[2]),
                    (UNIT_SM2_DEPTH, maps.tex[2]),
                ] {
                    gl.active_texture(glow::TEXTURE0 + unit);
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                }
                if self.depth_sampler.is_none() {
                    if let Ok(smp) = gl.create_sampler() {
                        for (k, v) in [
                            (glow::TEXTURE_COMPARE_MODE, glow::NONE),
                            (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                            (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                        ] {
                            gl.sampler_parameter_i32(smp, k, v as i32);
                        }
                        self.depth_sampler = Some(smp);
                    }
                }
                gl.bind_sampler(UNIT_SM2_DEPTH, self.depth_sampler);
            }
            gl.active_texture(glow::TEXTURE0 + UNIT_HEIGHT);
            gl.bind_texture(glow::TEXTURE_2D, self.height_tex);
            gl.active_texture(glow::TEXTURE0 + UNIT_CLOUD);
            gl.bind_texture(glow::TEXTURE_2D, self.cloud_map.as_ref().map(|m| m.tex));
            gl.active_texture(glow::TEXTURE0 + UNIT_GROUND);
            gl.bind_texture(glow::TEXTURE_2D, self.ground_map.as_ref().map(|m| m.tex));
            gl.active_texture(glow::TEXTURE0 + UNIT_NOISE);
            gl.bind_texture(glow::TEXTURE_2D, self.noise_tex);
            gl.active_texture(glow::TEXTURE0);

            // --- the scene ---------------------------------------------------
            self.time_stage(gl, 1);
            let set_view = |gl: &glow::Context| {
                gl.viewport(
                    view.left_px,
                    view.from_bottom_px,
                    view.width_px,
                    view.height_px,
                );
            };
            match &self.targets {
                Some(t) => {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.scene_fbo));
                    gl.viewport(0, 0, t.w, t.h);
                }
                None => {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
                    set_view(gl);
                    gl.enable(glow::SCISSOR_TEST);
                }
            }
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);

            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);

            // Objects first: the ground hidden behind them then fails the
            // depth test and is not worked out at all. Trees and bushes sway
            // in the wind; everything else stands still.
            self.common(gl, "object", f);
            let p = self.programs.get_mut("object").unwrap();
            p.f1(gl, "u_obj_time", f.time);
            p.f1(gl, "u_wind", f.look.wind);
            self.draw_instanced(gl, &TREES);
            self.draw_instanced(gl, &BUSHES);
            self.draw_instanced(gl, &[OBJ_PINE_FAR, OBJ_BROAD_FAR]);
            // Trees changing level: each level in its share of the pixels.
            self.common(gl, "object_fade", f);
            let p = self.programs.get_mut("object_fade").unwrap();
            p.f1(gl, "u_obj_time", f.time);
            p.f1(gl, "u_wind", f.look.wind);
            self.draw_instanced(gl, &TREE_FADES);
            // Distant trees as cards, with edges smoothed by the
            // multisampling where there is some.
            if self.card_tex.is_some() {
                let soft = self.targets.as_ref().is_some_and(|t| t.samples > 1);
                self.common(gl, "card", f);
                let p = self.programs.get_mut("card").unwrap();
                p.f1(gl, "u_obj_time", f.time);
                p.f1(gl, "u_wind", f.look.wind);
                p.f1(gl, "u_a2c", if soft { 1.0 } else { 0.0 });
                if soft {
                    gl.enable(glow::SAMPLE_ALPHA_TO_COVERAGE);
                }
                self.draw_cards(gl, "card", [0.0; 3]);
                gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);
            }
            let p = self.programs.get_mut("object").unwrap();
            gl.use_program(Some(p.id));
            p.f1(gl, "u_wind", 0.0);
            self.draw_instanced(gl, &STANDING);
            self.draw_instanced(
                gl,
                &[OBJ_WALL_FAR, OBJ_POST, OBJ_REFLECTOR, OBJ_PLANK, OBJ_RIDER],
            );
            self.common(gl, "skinned", f);
            self.draw_skins(gl, f, "skinned", false);

            // Grass around the camera, before the ground: the ground behind
            // its blades is then never shaded.
            self.time_stage(gl, 3);
            if !self.grass.is_empty() && self.height_tex.is_some() {
                // First each tuft, once: where it grows, how big, its bend
                // in the wind and colour, and whether it is in view at all.
                self.common(gl, "grass_tufts", f);
                let p = self.programs.get_mut("grass_tufts").unwrap();
                let flat = norm([f.fwd[0], 0.0, f.fwd[2]]);
                let ahead = GRASS_PATCH * 0.3;
                p.f2(
                    gl,
                    "u_centre",
                    f.cam[0] + flat[0] * ahead,
                    f.cam[2] + flat[2] * ahead,
                );
                p.i1(gl, "u_height", UNIT_HEIGHT as i32);
                p.v3(gl, "u_hmap", self.height_map);
                p.f1(gl, "u_water", f.water);
                p.f1(gl, "u_snow", f.snow);
                p.f1(gl, "u_gust", f.look.wind);
                gl.enable(glow::RASTERIZER_DISCARD);
                // Pin the meadow to the world: the window's origin, in the
                // shader's (x, -z) frame, split into whole patches and the
                // rest, so it stays exact in single precision.
                let centre = (f.cam[0] + flat[0] * ahead, f.cam[2] + flat[2] * ahead);
                // Each set's runs of tufts in view (whole blocks out of
                // view are skipped), in the order of the sets' tufts.
                let mut runs: Vec<Vec<(i32, i32)>> = Vec::new();
                for (patch, outer, set) in [
                    (GRASS_PATCH, 0.0, &self.grass),
                    (GRASS_RING, 1.0, &self.grass_ring),
                ] {
                    let (shift, lap) = grass_anchor(f.origin, patch as f64);
                    p.f1(gl, "u_patch", patch);
                    p.f1(gl, "u_outer", outer);
                    p.f2(gl, "u_shift", shift.0, shift.1);
                    p.f2(gl, "u_lap", lap.0, lap.1);
                    let pinned = (centre.0 + shift.0, centre.1 + shift.1);
                    let land = self.land.clone();
                    let heights = |x0: f32, x1: f32, z0: f32, z1: f32| {
                        let (ox, oz) = f.origin;
                        let r = land.as_ref()?.height_range(
                            x0 as f64 + ox,
                            x1 as f64 + ox,
                            oz - z1 as f64,
                            oz - z0 as f64,
                        )?;
                        Some((r.0 as f32, r.1 as f32))
                    };
                    let seen =
                        grass_blocks_in_view(&f.vp, f.cam, f.fwd, centre, pinned, patch, heights);
                    for t in set {
                        // Every tuft, in one go: the pass in pieces (block
                        // by block) cost more than it saved.
                        gl.bind_vertex_array(Some(t.seeds_vao));
                        gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, t.draw.ibo);
                        gl.begin_transform_feedback(glow::POINTS);
                        gl.draw_arrays(glow::POINTS, 0, t.draw.instances);
                        gl.end_transform_feedback();
                        // Only the blades of blocks in view are drawn.
                        let these = grass_runs(&t.blocks, &seen);
                        runs.push(these);
                    }
                }
                gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, None);
                gl.disable(glow::RASTERIZER_DISCARD);
                // Then their blades, each vertex only placing itself.
                self.common(gl, "grass", f);
                let stride = TUFT_FLOATS as i32 * 4;
                for (t, these) in self.grass.iter().chain(&self.grass_ring).zip(&runs) {
                    let b = &t.draw;
                    gl.bind_vertex_array(Some(b.vao));
                    gl.bind_buffer(glow::ARRAY_BUFFER, b.ibo);
                    for &(first, n) in these {
                        // The blades' tufts from this run's first on.
                        for (k, off) in [0, 4, 8].into_iter().enumerate() {
                            gl.vertex_attrib_pointer_f32(
                                2 + k as u32,
                                4,
                                glow::FLOAT,
                                false,
                                stride,
                                (first * TUFT_FLOATS as i32 + off) * 4,
                            );
                        }
                        gl.draw_elements_instanced(glow::TRIANGLES, b.count, b.index_type, 0, n);
                    }
                }
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }

            self.time_stage(gl, 2);
            // Nearest first, so what lies behind is hidden before it is worked
            // out: the road (hiding the land under it), the land nearest first,
            // then the distant mountains behind it all. Road, pulled slightly
            // towards the camera so it never z-fights the ground.
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(-1.0, -4.0);
            let (rvao, rcount) = {
                let r = self.road.as_ref().unwrap();
                (r.vao, r.count)
            };
            self.common(gl, "road", f);
            let p = self.programs.get_mut("road").unwrap();
            p.f1(gl, "u_snow", f.snow);
            p.i1(gl, "u_road_a", UNIT_ROAD_A as i32);
            p.i1(gl, "u_road_b", UNIT_ROAD_B as i32);
            p.f2(gl, "u_road_win", self.road_win[0], self.road_win[1]);
            if let Some(m) = &self.road_map {
                for (unit, t) in [(UNIT_ROAD_A, m.a), (UNIT_ROAD_B, m.b)] {
                    gl.active_texture(glow::TEXTURE0 + unit);
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                }
                gl.active_texture(glow::TEXTURE0);
            }
            gl.bind_vertex_array(Some(rvao));
            gl.draw_arrays(glow::TRIANGLES, 0, rcount);
            gl.disable(glow::POLYGON_OFFSET_FILL);

            // Terrain.
            if let Some(t) = &self.terrain {
                let (vao, count) = (t.vao, t.count);
                self.common(gl, "terrain", f);
                let p = self.programs.get_mut("terrain").unwrap();
                p.i1(gl, "u_fields", f.fields as i32);
                p.i1(gl, "u_paddies", f.paddies as i32);
                p.i1(gl, "u_snowy", f.snowy as i32);
                p.i1(gl, "u_beach", f.sea as i32);
                p.f1(gl, "u_water", f.water);
                p.f1(gl, "u_snow", f.snow);
                gl.bind_vertex_array(Some(vao));
                self.draw_terrain(gl, &f.vp, count, Some(f.cam));
                // The distant land, out to the mountains, where the
                // window does not reach (the shader leaves out the rest).
                let far_here = self
                    .far_data
                    .as_ref()
                    .is_some_and(|d| d.route_id == f.route_id);
                if let Some(far) = self.far.as_ref().filter(|_| far_here) {
                    let (fvao, fcount) = (far.vao, far.count);
                    self.common(gl, "terrain_far", f);
                    let p = self.programs.get_mut("terrain_far").unwrap();
                    p.i1(gl, "u_fields", f.fields as i32);
                    p.i1(gl, "u_paddies", f.paddies as i32);
                    p.i1(gl, "u_snowy", f.snowy as i32);
                    p.i1(gl, "u_beach", f.sea as i32);
                    p.f1(gl, "u_water", f.water);
                    p.f1(gl, "u_snow", f.snow);
                    p.f1(gl, "u_cut", (terrain::WINDOW_SIZE / 2.0) as f32 - 40.0);
                    gl.bind_vertex_array(Some(fvao));
                    gl.draw_elements(glow::TRIANGLES, fcount, glow::UNSIGNED_INT, 0);
                }
            }

            // The mountains beyond the distant land, nearest first.
            let mountains = self
                .mountains
                .as_ref()
                .zip(self.far_data.as_ref().filter(|d| d.route_id == f.route_id));
            if let Some((b, far)) = mountains.filter(|_| f.look.mountains) {
                let vao = b.vao;
                // From the distant land's centre, lowered with it (`upload_far`).
                let anchor = [
                    (far.ox - f.origin.0) as f32,
                    -0.4,
                    -(far.oz - f.origin.1) as f32,
                ];
                // Only the sectors in view.
                let moved: Vec<terrain::Tile> = self
                    .mountain_sectors
                    .iter()
                    .map(|t| terrain::Tile {
                        lo: add(t.lo, anchor),
                        hi: add(t.hi, anchor),
                        ..*t
                    })
                    .collect();
                let runs = visible_runs(&f.vp, &moved, Some(f.cam));
                self.common(gl, "mountain", f);
                let p = self.programs.get_mut("mountain").unwrap();
                p.v3(gl, "u_anchor", anchor);
                gl.bind_vertex_array(Some(vao));
                for (offset, n) in runs {
                    gl.draw_elements(glow::TRIANGLES, n, glow::UNSIGNED_INT, offset);
                }
            }

            // Soft darkening under trees and riders.
            self.time_stage(gl, 4);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(-2.0, -8.0);
            self.common(gl, "blob", f);
            let p = self.programs.get_mut("blob").unwrap();
            // Where the sun casts real shadows, only a hint is needed under
            // trees (the shade of the canopy), and none under riders: their
            // own shadow falls where the sun puts it.
            let sun = if shadows { f.look.shadow } else { 0.0 };
            for (b, strength) in [
                (self.blobs.as_ref(), 0.42 - 0.24 * sun),
                (self.rider_blob.as_ref(), 0.5 * (1.0 - sun)),
            ] {
                if strength <= 0.0 {
                    continue;
                }
                // Trees' patches have no length: round.
                gl.vertex_attrib_2_f32(2, 0.0, 0.0);
                if let Some(b) = b.filter(|b| b.instances > 0) {
                    p.f1(gl, "u_strength", strength);
                    gl.bind_vertex_array(Some(b.vao));
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, b.count, b.instances);
                }
            }
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.disable(glow::BLEND);
            gl.depth_mask(true);

            // Sky: after everything solid, so it is worked out only where it
            // shows. It sits at the far end of the depth range, behind all.
            self.time_stage(gl, STAGE_SKY);
            gl.depth_mask(false);
            self.common(gl, "sky", f);
            let p = self.programs.get_mut("sky").unwrap();
            p.m4(gl, "u_inv_vp", &f.inv_vp);
            gl.bind_vertex_array(self.sky_vao);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.depth_mask(true);

            // Water sees what lies beneath it through a copy of the scene so far.
            self.time_stage(gl, STAGE_WATER);
            let water = self
                .water
                .as_ref()
                .filter(|w| w.count > 0)
                .map(|w| (w.vao, w.count));
            if let Some((vao, count)) = water {
                if let Some(t) = &self.targets {
                    let rows = water_rows(&f.inv_vp, f.cam, self.water_level, t.h);
                    let (color, depth) = Self::scene_for_water(gl, t, rows);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.scene_fbo));
                    gl.active_texture(glow::TEXTURE0 + 1);
                    gl.bind_texture(glow::TEXTURE_2D, Some(depth));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(color));
                }
                let seen = self.targets.as_ref().map(|t| (t.w, t.h));
                self.common(gl, "water", f);
                let p = self.programs.get_mut("water").unwrap();
                p.i1(gl, "u_scene", 0);
                p.i1(gl, "u_depth", 1);
                p.m4(gl, "u_inv_vp", &f.inv_vp);
                p.f1(gl, "u_has_scene", if seen.is_some() { 1.0 } else { 0.0 });
                let (sw, sh) = seen.unwrap_or((1, 1));
                p.f2(gl, "u_res", sw as f32, sh as f32);
                p.f1(gl, "u_sea", if f.sea { 1.0 } else { 0.0 });
                gl.bind_vertex_array(Some(vao));
                gl.draw_arrays(glow::TRIANGLES, 0, count);
            }

            // Rain.
            if f.look.wet >= 1.0 {
                if let Some(r) = self.rain.as_ref().map(|r| (r.vao, r.count, r.instances)) {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                    gl.depth_mask(false);
                    self.common(gl, "rain", f);
                    let p = self.programs.get_mut("rain").unwrap();
                    p.v3(gl, "u_cam_vel", f.cam_vel);
                    gl.bind_vertex_array(Some(r.0));
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, r.1, r.2);
                    gl.disable(glow::BLEND);
                    gl.depth_mask(true);
                }
            }

            // --- finishing ---------------------------------------------------
            self.time_stage(gl, STAGE_FINISHING);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
            if let Some(t) = self.targets.take() {
                // Depth only for the light shafts, when they are drawn.
                Self::resolve(gl, &t, sun_rays(f, t.hdr).0 > 0.0);
                self.post(gl, &t, f, info.pixels_per_point, [w, h]);
                self.time_stage(gl, STAGE_COMBINE);
                gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
                set_view(gl);
                gl.enable(glow::SCISSOR_TEST);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                self.targets = Some(t);
            } else {
                // Drawn straight to the screen: nothing more to time.
                for k in STAGE_BLUR..STAGES {
                    self.time_stage(gl, k);
                }
            }
            self.time_end(gl);
            for unit in [
                1,
                2,
                3,
                UNIT_HEIGHT,
                UNIT_SM0,
                UNIT_SM1,
                UNIT_SM2,
                UNIT_SM2_DEPTH,
                UNIT_CLOUD,
                UNIT_HAZE,
            ] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            gl.bind_sampler(UNIT_SM2_DEPTH, None);
            // The grade table (`grade_lut_pass`).
            gl.active_texture(glow::TEXTURE0 + 4);
            gl.bind_texture(glow::TEXTURE_3D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.depth_mask(true);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// Blur pyramid, light shafts, and the final composite left bound and
    /// ready to draw to the screen, which is `screen` pixels (the scene may
    /// have been drawn smaller).
    unsafe fn post(
        &mut self,
        gl: &glow::Context,
        t: &Targets,
        f: &FrameData,
        ppp: f32,
        screen: [i32; 2],
    ) {
        unsafe {
            self.time_stage(gl, STAGE_BLUR);
            gl.bind_vertex_array(self.sky_vao);
            gl.active_texture(glow::TEXTURE0);
            // Down: each level half the size of the last.
            let p = self.programs.get_mut("down").unwrap();
            gl.use_program(Some(p.id));
            p.i1(gl, "u_tex", 0);
            let levels = f.quality.blur_levels().min(t.down.len()).max(2);
            p.f1(
                gl,
                "u_cheap",
                if f.quality == Quality::High { 0.0 } else { 1.0 },
            );
            let (mut src, mut sw, mut sh) = (t.color_tex, t.w, t.h);
            for (i, d) in t.down.iter().take(levels).enumerate() {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(d.fbo));
                gl.viewport(0, 0, d.w, d.h);
                gl.bind_texture(glow::TEXTURE_2D, Some(src));
                p.f2(gl, "u_texel", 1.0 / sw as f32, 1.0 / sh as f32);
                p.f1(gl, "u_first", if i == 0 && t.hdr { 1.0 } else { 0.0 });
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                (src, sw, sh) = (d.tex, d.w, d.h);
            }
            // Up: fold each blurrier level back into the sharper one above it.
            let p = self.programs.get_mut("up").unwrap();
            gl.use_program(Some(p.id));
            p.i1(gl, "u_tex", 0);
            p.i1(gl, "u_base", 1);
            p.f1(gl, "u_mix", 0.62);
            let ups = (levels - 1).min(t.up.len());
            for i in (0..ups).rev() {
                let small = if i + 1 < ups {
                    &t.up[i + 1]
                } else {
                    &t.down[i + 1]
                };
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.up[i].fbo));
                gl.viewport(0, 0, t.up[i].w, t.up[i].h);
                gl.active_texture(glow::TEXTURE0 + 1);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.down[i].tex));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(small.tex));
                p.f2(gl, "u_texel", 1.0 / small.w as f32, 1.0 / small.h as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            // Shafts of light, if the sun is in or near the picture.
            self.time_stage(gl, STAGE_RAYS);
            let (rays, sun_uv) = sun_rays(f, t.hdr);
            if rays > 0.0 {
                let p = self.programs.get_mut("sky_mask").unwrap();
                gl.use_program(Some(p.id));
                p.i1(gl, "u_depth", 0);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.sky.fbo));
                gl.viewport(0, 0, t.sky.w, t.sky.h);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.depth_tex));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.rays.fbo));
            gl.viewport(0, 0, t.rays.w, t.rays.h);
            if rays > 0.0 {
                let p = self.programs.get_mut("rays").unwrap();
                gl.use_program(Some(p.id));
                p.i1(gl, "u_sky", 0);
                p.f2(gl, "u_sun_uv", sun_uv[0], sun_uv[1]);
                p.i1(gl, "u_samples", f.quality.ray_samples());
                p.f1(gl, "u_aspect", t.w as f32 / t.h as f32);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.sky.tex));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            } else {
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }

            // Composite.
            let lut = t.hdr && self.grade_lut_pass(gl, f);
            let l = &f.look;
            let bloom = t.up.first().unwrap_or(&t.down[0]);
            let blur = t.up.get(1).unwrap_or(bloom);
            if lut {
                gl.active_texture(glow::TEXTURE0 + 4);
                gl.bind_texture(glow::TEXTURE_3D, self.grade_lut);
            }
            for (unit, tex) in [
                (3, t.rays.tex),
                (2, blur.tex),
                (1, bloom.tex),
                (0, t.color_tex),
            ] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            }
            let p = self.programs.get_mut("composite").unwrap();
            gl.use_program(Some(p.id));
            p.i1(gl, "u_scene", 0);
            p.i1(gl, "u_bloom", 1);
            p.i1(gl, "u_blur", 2);
            p.i1(gl, "u_rays", 3);
            p.i1(gl, "u_lut", 4);
            p.f1(gl, "u_lut_on", if lut { 1.0 } else { 0.0 });
            p.f1(gl, "u_hdr", if t.hdr { 1.0 } else { 0.0 });
            p.f1(gl, "u_exposure", l.exposure);
            p.f1(gl, "u_desat", l.desat);
            p.f1(gl, "u_bloom_k", l.bloom);
            p.v3(gl, "u_ray_col", scale(l.sun_col, rays * 0.55));
            // The glass panels are placed in screen pixels.
            p.f2(gl, "u_res", screen[0] as f32, screen[1] as f32);
            p.v3(gl, "u_grade", l.grade);
            p.v3(gl, "u_tint_shadow", l.tint_shadow);
            p.v3(gl, "u_tint_light", l.tint_light);
            p.f1(gl, "u_time", f.time);
            let n = f.glass.len().min(16);
            let mut rects = [0.0f32; 64];
            let mut radii = [0.0f32; 16];
            for (i, (r, radius)) in f.glass.iter().take(n).enumerate() {
                for k in 0..4 {
                    rects[i * 4 + k] = r[k] * ppp;
                }
                radii[i] = radius * ppp;
            }
            p.i1(gl, "u_glass_n", n as i32);
            p.f2(gl, "u_scene_texel", 1.0 / t.w as f32, 1.0 / t.h as f32);
            let smaller = t.w + 1 < screen[0] || t.h + 1 < screen[1];
            p.f1(gl, "u_upscale", if smaller { 1.0 } else { 0.0 });
            gl.uniform_4_f32_slice(p.loc(gl, "u_glass[0]"), &rects);
            gl.uniform_1_f32_slice(p.loc(gl, "u_glass_r[0]"), &radii);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{COMPANION, YOU};

    /// The water's copy of the scene stops a little above the horizon,
    /// which rises as the view tips down, and takes everything when the
    /// view can't see the horizon or there is no water.
    #[test]
    fn water_copy_stops_above_the_horizon() {
        let inv = |pitch: f32| {
            let eye = [0.0, 10.0, 0.0];
            let fwd = [0.0, pitch.sin(), -pitch.cos()];
            let proj = perspective(55f32.to_radians(), 2.0, 0.25, 12000.0);
            let vp = mul(&proj, &look_at(eye, add(eye, fwd), [0.0, 1.0, 0.0]));
            invert(&vp).unwrap()
        };
        let h = 1000;
        let rows = |pitch: f32, level| water_rows(&inv(pitch), [0.0, 10.0, 0.0], level, h);
        // Level: the horizon across the middle, plus the refraction's reach.
        let level = rows(0.0, Some(0.0));
        assert!((580..=584).contains(&level), "{level}");
        // Tipped down 10 degrees: the horizon rises.
        let down = rows(-10f32.to_radians(), Some(0.0));
        assert!(down > level + 100 && down < h, "{down}");
        // Looking up: less to copy.
        assert!(rows(10f32.to_radians(), Some(0.0)) < level - 100);
        // Steeply down (horizon out of the picture), no water, under water.
        assert_eq!(rows(-60f32.to_radians(), Some(0.0)), h);
        assert_eq!(rows(0.0, None), h);
        assert_eq!(rows(0.0, Some(20.0)), h);
    }

    /// Your stance is yours: a pacer who appears, sprints out of the saddle
    /// and leaves doesn't change how you sit, and a ghost arriving in the
    /// pacer's place starts seated rather than in the pacer's pose.
    #[test]
    fn each_rider_keeps_their_own_stance() {
        // One frame for a rider, riding steadily (seated) or sprinting.
        let (steady, sprint) = (
            |s: &mut Stances, k| s.update(k, 0.1, 0.0, 8.0, 0.8, true),
            |s: &mut Stances, k| s.update(k, 0.1, 0.0, 8.0, 2.0, true),
        );
        let mut alone = Stances::default();
        let mut shared = Stances::default();
        for frame in 0..200 {
            // The pacer is there from frame 40 to 120, sprinting.
            let pacer = (40..120).contains(&frame);
            let me = steady(&mut alone, YOU);
            let mine = steady(&mut shared, YOU);
            if pacer {
                let theirs = sprint(&mut shared, COMPANION);
                if frame > 60 {
                    assert!(theirs.stand > 0.9, "the pacer is out of the saddle");
                }
                shared.keep([YOU, COMPANION].into_iter());
            } else {
                shared.keep([YOU].into_iter());
            }
            assert_eq!(mine.stand, me.stand, "frame {frame}");
            assert_eq!(mine.tuck, me.tuck, "frame {frame}");
        }
        // A ghost takes the pacer's place: seated, not left standing.
        sprint(&mut shared, COMPANION);
        sprint(&mut shared, COMPANION);
        shared.keep([YOU].into_iter());
        let ghost = steady(&mut shared, COMPANION);
        assert!(ghost.stand < 0.01, "a newcomer starts seated");
    }

    /// Each quality's number of riders, and `--cap` over it.
    #[test]
    fn each_quality_draws_its_own_number_of_riders() {
        let low = Quality::Low.crowd(None);
        assert_eq!((low.full, low.cap), (2, 6));
        for q in [Quality::Medium, Quality::High] {
            let l = q.crowd(None);
            assert_eq!((l.full, l.cap, l.range), (6, 20, 150.0));
        }
        assert_eq!(Quality::Medium.crowd(Some(9)).cap, 9);
        assert_eq!(Quality::Low.crowd(Some(0)).cap, 1, "you are always drawn");
    }

    /// The coarse body is the same body with far fewer triangles.
    #[test]
    fn the_coarse_body_is_a_fraction_of_the_full_one() {
        let (full, coarse) = (body::build(0.01), body::build(COARSE_CELL));
        let (full, coarse) = (full.indices.len() / 3, coarse.indices.len() / 3);
        println!("body triangles: full {full}, coarse {coarse}");
        assert!(coarse > 1_000, "{coarse} triangles is not a rider");
        assert!(coarse * 4 < full, "{coarse} against {full}");
    }

    /// A pacer set to sprint power gets out of the saddle for its first 15
    /// seconds. Take it away and add another at the same power: the new one
    /// gets out of the saddle too, rather than carrying on the first one's
    /// sprint clock and staying seated.
    #[test]
    fn a_new_pacer_starts_its_own_sprint() {
        let mut s = Stances::default();
        let frame = |s: &mut Stances, pacer: bool| {
            s.update(YOU, 0.1, 0.0, 8.0, 0.8, true);
            if pacer {
                let theirs = s.update(COMPANION, 0.1, 0.0, 8.0, 2.0, true);
                s.keep([YOU, COMPANION].into_iter());
                Some(theirs)
            } else {
                s.keep([YOU].into_iter());
                None
            }
        };
        // The first pacer: up for its sprint, seated again after 15 s.
        let mut first = Vec::new();
        for _ in 0..400 {
            first.extend(frame(&mut s, true));
        }
        assert!(first[50].stand > 0.9, "the first pacer gets up");
        assert!(first[399].stand < 0.01, "and sits down after 15 s");
        // Ten seconds alone, then a second pacer at the same power.
        for _ in 0..100 {
            frame(&mut s, false);
        }
        let second: Vec<Stance> = (0..50).filter_map(|_| frame(&mut s, true)).collect();
        assert!(second[49].stand > 0.9, "the second pacer gets up too");
    }

    /// Scenes for the Model Lab's Mountains tab (`tools/model-lab/build.sh`
    /// runs this): for each, the app's own distant land and the land under
    /// the mountains' mesh beyond it, with the camera, the light of a clear
    /// day and the road. `VELOFORGE_LAB_OUT=<dir>` writes `scenes.json`
    /// and `scenes.bin` there.
    #[test]
    #[ignore]
    fn lab_scenes() {
        use crate::world::{Camera, Sky, TimeOfDay, Weather};
        let out = std::env::var("VELOFORGE_LAB_OUT").expect("VELOFORGE_LAB_OUT");
        let xml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/alpe_d_huez.gpx"
        ))
        .unwrap();
        let mut g = crate::route::parse_gpx(&xml, "alpe", "Alpe d'Huez").unwrap();
        g.scenery = Some(Scenery::Alpine);
        let alpe = g.to_route();
        let builtin = |id: &str| {
            crate::route::builtin()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap()
        };
        let random = crate::routegen::RandomRoute {
            seed: 101,
            scenery: Scenery::Alpine,
            km: 15,
            hills: crate::routegen::Hills::Hilly,
            shape: crate::route::Shape::PointToPoint,
        }
        .route();
        let scenes = [
            ("Alpe d'Huez, 2.5 km", alpe.clone(), 2.5),
            ("Alpe d'Huez, 7 km", alpe.clone(), 7.0),
            ("Alpe d'Huez, near the top", alpe.clone(), 12.6),
            ("Col loop (alpine)", builtin("col-loop"), 3.0),
            ("Random alpine route", random, 5.0),
            ("Lakeside", builtin("lakeside"), 2.0),
            ("Valley loop (hills)", builtin("valley-loop"), 3.0),
            ("Island coast", builtin("island-coast"), 2.0),
        ];
        let mut bin: Vec<u8> = Vec::new();
        let mut meta = Vec::new();
        let f32s = |bin: &mut Vec<u8>, v: &[f32]| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let at = bin.len();
            for x in v {
                bin.extend_from_slice(&x.to_le_bytes());
            }
            at
        };
        for (name, r, km) in scenes {
            let geo = terrain::RouteGeo::new(&r);
            let d = km * 1000.0;
            let (eye, target) = Camera::default().rig(&r, d, crate::world::LANE, 0.0);
            let yaw = (target[0] - eye[0]).atan2(target[2] - eye[2]);
            let ahead = look_ahead(eye[0], eye[2], yaw);
            let far = geo.build_far(ahead.0, ahead.1);
            let (_, ground, edge) = geo.mountain_input(far.ox, far.oz, &far.verts);
            // The window of near land (more coarsely than the app's, to keep
            // the page small); everything from its centre, as the app draws.
            const WIN: usize = 129;
            let win = geo.build_window(ahead.0, ahead.1, terrain::WINDOW_SIZE, WIN);
            let rel = |p: [f64; 3]| [(p[0] - win.ox) as f32, p[1] as f32, -(p[2] - win.oz) as f32];
            let road: Vec<f32> = r
                .points()
                .iter()
                .filter(|p| (p.x - eye[0]).hypot(p.z - eye[2]) < 6000.0)
                .flat_map(|p| rel([p.x, p.ele, p.z]))
                .collect();
            let l = look(
                r.scenery,
                Sky {
                    time: TimeOfDay::Day,
                    weather: Weather::Clear,
                },
            );
            // Packed small: heights to 0.1 m in 16 bits, normals and
            // shares in 8.
            let height =
                |h: f64| (((h + 200.0) * 10.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes();
            let unit = |v: f32| ((v * 127.0).round() as i8) as u8;
            let share = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let mut land = |verts: &[f32]| {
                let at = bin.len();
                let fv = verts.chunks(TERRAIN_STRIDE);
                for v in fv.clone() {
                    bin.extend_from_slice(&height(v[1] as f64));
                }
                for v in fv.clone() {
                    bin.extend_from_slice(&[unit(v[3]), unit(v[4]), unit(v[5])]);
                }
                for v in fv.clone() {
                    bin.extend_from_slice(&(v[6].round().clamp(0.0, 65535.0) as u16).to_le_bytes());
                }
                for v in fv {
                    bin.push(share(v[7] as f64));
                }
                at
            };
            let far_at = land(&far.verts);
            let win_at = land(&win.verts);
            let ground_at = bin.len();
            for g in &ground {
                bin.extend_from_slice(&height(g.h));
            }
            for g in &ground {
                bin.push(share(g.forest));
            }
            let edge_at = bin.len();
            for e in &edge {
                bin.extend_from_slice(&[unit(e[0]), unit(e[1]), unit(e[2])]);
            }
            let road_at = f32s(&mut bin, &road);
            let m = geo.mountains;
            meta.push(serde_json::json!({
                "name": name,
                "route": r.id,
                "km": km,
                // Its place in the list, for the released land shader the
                // lab compares with; this build's takes the three below.
                "scenery": Scenery::ALL.iter().position(|&s| s == r.scenery),
                "fields": r.scenery.spec().fields,
                "paddies": r.scenery.spec().paddies,
                "snowy": r.scenery.spec().snow,
                "origin": [win.ox, win.oz],
                "eye": rel(eye),
                "target": rel(target),
                "snow": geo.snow_level(),
                "water": geo.water_level.unwrap_or(-1.0e4),
                "sea": r.scenery.spec().water == crate::scenery::Water::Sea,
                "mountains": {
                    "kind": m.kind as u32,
                    "seed": m.seed.to_string(),
                    "min_ele": m.min_ele,
                    "max_ele": m.max_ele,
                    "water": m.water.unwrap_or(f64::NAN).to_string(),
                    "snow": m.snow,
                },
                "far": {
                    "at": far_at, "n": terrain::FAR_VERTS, "size": terrain::FAR_SIZE,
                    "offset": [far.ox - win.ox, -(far.oz - win.oz)],
                },
                "window": { "at": win_at, "n": WIN, "size": terrain::WINDOW_SIZE },
                "ground": { "at": ground_at, "count": ground.len() },
                "edge": { "at": edge_at, "count": edge.len() },
                "road": { "at": road_at, "floats": road.len() },
                "look": {
                    "sky_top": l.sky_top, "sky_hor": l.sky_hor, "sky_anti": l.sky_anti,
                    "sun_col": l.sun_col, "sun_dir": l.sun_dir, "fog": l.fog,
                    "fog_falloff": l.fog_falloff, "glow": l.glow, "clouds": l.clouds,
                    "exposure": l.exposure, "desat": l.desat, "grass": l.grass,
                    "disk": l.disk, "cloud_lit": l.cloud_lit, "cloud_dark": l.cloud_dark,
                },
            }));
        }
        std::fs::write(format!("{out}/scenes.bin"), &bin).unwrap();
        std::fs::write(
            format!("{out}/scenes.json"),
            serde_json::to_string(&serde_json::json!({ "scenes": meta, "bytes": bin.len() }))
                .unwrap(),
        )
        .unwrap();
        println!("{} scenes, {} bytes", meta.len(), bin.len());
    }

    #[test]
    fn the_ground_map_works_out_only_the_ground_newly_in_it() {
        let size = GROUND_MAP_SIZE as i64;
        // Which world place each texel holds for the square at `min`.
        let place = |min: [i64; 2], tx: i64, ty: i64| {
            [
                min[0] + (tx - min[0]).rem_euclid(size),
                min[1] + (ty - min[1]).rem_euclid(size),
            ]
        };
        let old = [-1000, 3000];
        for new in [
            [-680, 3000],
            [-1000, 2600],
            [-1300, 3330],
            [700, 1500],
            [-1000 - 2047, 3000],
        ] {
            let parts = ground_map_todo(old, new).unwrap();
            let mut todo = vec![false; (size * size) as usize];
            for [x, y, w, h] in parts {
                assert!(x >= 0 && y >= 0 && x + w <= size as i32 && y + h <= size as i32);
                assert!((w * h) as i64 <= GROUND_MAP_PIECE.max(w as i64));
                for ty in y..y + h {
                    for tx in x..x + w {
                        todo[(ty as i64 * size + tx as i64) as usize] = true;
                    }
                }
            }
            // Every texel whose place changed is worked out; the others,
            // still right, are left alone.
            for ty in 0..size {
                for tx in 0..size {
                    let changed = place(old, tx, ty) != place(new, tx, ty);
                    let done = todo[(ty * size + tx) as usize];
                    assert!(done || !changed, "{new:?}: texel {tx},{ty} missed");
                    assert!(changed || !done, "{new:?}: texel {tx},{ty} needlessly");
                }
            }
        }
        // Too far to keep any of it.
        assert!(ground_map_todo(old, [old[0] + size, old[1]]).is_none());
    }

    #[test]
    fn welded_models_draw_the_same_triangles_from_fewer_vertices() {
        let mut before = 0;
        let mut after = 0;
        for kind in &terrain::OBJECTS {
            let m = (kind.model)();
            let (unique, indices) = weld::<{ mesh::VERTEX_STRIDE }>(&m.v);
            let s = mesh::VERTEX_STRIDE;
            let again: Vec<f32> = indices
                .iter()
                .flat_map(|&i| unique[i as usize * s..(i as usize + 1) * s].to_vec())
                .collect();
            assert_eq!(again, m.v);
            before += m.v.len() / s;
            after += unique.len() / s;
        }
        // Most of a tree's vertices are shared by several triangles.
        assert!(after * 2 < before, "{after} of {before}");
    }

    #[test]
    fn grass_blocks_out_of_view_hold_no_tuft_in_view() {
        let mut next = noise_stream(7);
        let mut skipped = 0;
        let mut blocks = 0;
        for _ in 0..40 {
            let cam = [
                next() * 2000.0 - 1000.0,
                next() * 300.0,
                next() * 2000.0 - 1000.0,
            ];
            let a = next() * std::f32::consts::TAU;
            let fwd = norm([a.cos(), -0.1 - 0.2 * next(), a.sin()]);
            let vp = mul(
                &perspective(0.9, 2540.0 / 1287.0, 0.3, 4000.0),
                &look_at(cam, add(cam, fwd), [0.0, 1.0, 0.0]),
            );
            for patch in [GRASS_PATCH, GRASS_RING] {
                let flat = norm([fwd[0], 0.0, fwd[2]]);
                let centre = (cam[0] + flat[0] * 18.0, cam[2] + flat[2] * 18.0);
                let pinned = (centre.0 + next() * patch, centre.1 + next() * patch);
                // Rolling land, from 6 to 2 m below the camera.
                let ground =
                    |x: f32, z: f32| cam[1] - 4.0 + 2.0 * (x * 0.05).sin() * (z * 0.07).cos();
                let heights = |_: f32, _: f32, _: f32, _: f32| Some((cam[1] - 6.0, cam[1] - 2.0));
                let seen = grass_blocks_in_view(&vp, cam, fwd, centre, pinned, patch, heights);
                blocks += seen.len();
                skipped += seen.iter().filter(|s| !**s).count();
                for _ in 0..4000 {
                    let seed = (next() * patch, next() * patch);
                    // Where the tuft pass puts it, give or take its jitter.
                    let jx = (next() - 0.5) * 1.6;
                    let jz = (next() - 0.5) * 1.6;
                    let x = centre.0 + (seed.0 - pinned.0).rem_euclid(patch) - patch * 0.5 + jx;
                    let z = centre.1 + (seed.1 - pinned.1).rem_euclid(patch) - patch * 0.5 + jz;
                    let y = ground(x, z) + 2.2 * next();
                    let q = transform(&vp, [x, y, z, 1.0]);
                    let inside = q[3] > 0.0 && q[0].abs() <= q[3] && q[1].abs() <= q[3];
                    if inside {
                        assert!(
                            seen[grass_block(seed.0, seed.1, patch)],
                            "tuft at {x} {y} {z} skipped"
                        );
                    }
                }
            }
        }
        // Nearly a third of the blocks are skipped.
        assert!(skipped * 4 > blocks, "{skipped} of {blocks}");
    }

    #[test]
    fn grass_runs_join_neighbouring_blocks() {
        let blocks = [0, 3, 5, 5, 9];
        assert_eq!(
            grass_runs(&blocks, &[true, true, false, true]),
            vec![(0, 9)]
        );
        assert_eq!(
            grass_runs(&blocks, &[true, false, true, true]),
            vec![(0, 3), (5, 4)]
        );
        assert_eq!(
            grass_runs(&blocks, &[false, true, true, true]),
            vec![(3, 6)]
        );
        assert_eq!(grass_runs(&blocks, &[false; 4]), vec![]);
    }

    #[test]
    fn welded_grass_draws_the_same_blades_from_fewer_vertices() {
        let s = mesh::GRASS_STRIDE;
        for (blades, flowers, seeding, seed) in
            [(6, 0, false, 1), (5, 0, true, 3), (4, 2, false, 4)]
        {
            let v = mesh::grass_tuft(blades, flowers, seeding, seed);
            let (unique, indices) = weld::<{ mesh::GRASS_STRIDE }>(&v);
            let again: Vec<f32> = indices
                .iter()
                .flat_map(|&i| unique[i as usize * s..(i as usize + 1) * s].to_vec())
                .collect();
            assert_eq!(again, v);
            assert!(unique.len() / s <= u16::MAX as usize);
            // A blade's three triangles share its five corners.
            assert!(
                unique.len() * 3 < v.len() * 2,
                "{} of {}",
                unique.len() / s,
                v.len() / s
            );
        }
    }

    #[test]
    fn the_noise_texture_is_evenly_random() {
        let v = noise_values();
        assert_eq!(v.len(), NOISE_SIZE * NOISE_SIZE);
        let mut counts = [0usize; 256];
        for &b in &v {
            counts[b as usize] += 1;
        }
        // Every value turns up about equally often...
        let even = v.len() / 256;
        assert!(counts
            .iter()
            .all(|&c| c > even * 9 / 10 && c < even * 11 / 10));
        // ...and neighbours are unrelated.
        let corr: f64 = v
            .windows(2)
            .map(|w| (w[0] as f64 - 127.5) * (w[1] as f64 - 127.5))
            .sum::<f64>()
            / (v.len() as f64 * 127.5 * 127.5 / 3.0);
        assert!(corr.abs() < 0.01, "{corr}");
    }

    #[test]
    fn trees_cast_into_the_near_cascade_only_where_their_shadow_falls_in_it() {
        let eye = [0.0, 1.6, 0.0];
        let fwd = [0.0, 0.0, 1.0];
        let r_unit = 1.0 / CASCADES[0].1;
        let tree = |sun: V3, at: V3| {
            let (vps, _) = shadow_cascades(eye, fwd, norm(sun), 2048.0);
            casts_into(&vps[0], at, 26.0, 8.0, r_unit)
        };
        // Overhead sun: only trees around the rider.
        let noon = [0.1, 1.0, 0.05];
        assert!(tree(noon, [0.0, 0.0, 26.0]));
        assert!(tree(noon, [-30.0, 0.0, 40.0]));
        assert!(!tree(noon, [0.0, 0.0, 150.0]));
        assert!(!tree(noon, [200.0, 0.0, 0.0]));
        // The sun 30 degrees up, ahead: a tree 150 m up the road throws its
        // shadow back towards the rider, into the near cascade's stretch of
        // ground. (Measuring from the camera, as before, missed it.)
        let ahead = [0.0, 0.5, 0.866];
        assert!(tree(ahead, [0.0, 0.0, 150.0]));
        // With the sun behind, that shadow falls away, out of it.
        let behind = [0.0, 0.5, -0.866];
        assert!(!tree(behind, [0.0, 0.0, 150.0]));
        // Far off to the side it never reaches.
        assert!(!tree(ahead, [400.0, 0.0, 100.0]));
    }

    #[test]
    fn tree_shadows_reach_further_with_the_sun_low() {
        // Overhead, a shadow falls at the tree's foot.
        assert!(shadow_reach(1.0) < 1.0);
        // At 45 degrees, as long as the tree is tall.
        assert!((shadow_reach(std::f32::consts::FRAC_1_SQRT_2) - 30.0).abs() < 0.1);
        // Low in the sky, much longer, but never without end.
        assert!(shadow_reach(0.2) > 140.0);
        assert_eq!(shadow_reach(0.0), 400.0);
    }

    #[test]
    fn the_land_is_rebuilt_once_every_few_hundred_metres() {
        // Riding 2 km north, a new window is asked for each time the
        // previous one arrives (as the worker does, centred ahead).
        let mut origin: Option<(f64, f64)> = None;
        let mut builds = 0;
        for step in 0..=2000 {
            let ahead = look_ahead(0.0, step as f64, 0.0);
            if origin.is_none_or(|o| needs_new_window(ahead, o)) {
                origin = Some(ahead);
                builds += 1;
            }
            // The camera always stays well inside the 2 km window.
            let o = origin.unwrap();
            assert!((step as f64 - o.1).abs() < 800.0);
        }
        // The first window, then one every 320 m.
        assert_eq!(builds, 7);
        // A window that has just arrived is never out of date at once.
        let a = look_ahead(100.0, 200.0, 0.7);
        assert!(!needs_new_window(a, a));
    }

    #[test]
    fn trees_change_level_with_slack_and_never_flicker() {
        let at = |d: f32, thin: f32| Reach {
            to_card: 100.0,
            thin,
            d,
            dist: d,
        };
        assert_eq!(first_level(&at(30.0, -0.5)), FULL);
        assert_eq!(first_level(&at(200.0, -0.5)), CARD);
        // Riding away: a tree becomes a card only past its distance and the
        // slack...
        assert_eq!(next_level(FULL, &at(101.0, -0.5)), FULL);
        assert_eq!(next_level(FULL, &at(103.0, -0.5)), CARD);
        // ...and comes back only well inside it, so hovering at 100 m changes
        // nothing.
        assert_eq!(next_level(CARD, &at(99.0, -0.5)), CARD);
        assert_eq!(next_level(CARD, &at(97.0, -0.5)), FULL);
        // A jump (the view turned, a new window) settles in one go.
        assert_eq!(next_level(FULL, &at(900.0, 0.1)), THINNED);
        assert_eq!(next_level(THINNED, &at(10.0, -0.5)), FULL);
        // Thinned out of distant forest only clearly past its share, and back
        // only clearly inside it.
        assert_eq!(next_level(CARD, &at(800.0, 0.01)), CARD);
        assert_eq!(next_level(CARD, &at(800.0, 0.03)), THINNED);
        assert_eq!(next_level(THINNED, &at(800.0, -0.01)), THINNED);
        assert_eq!(next_level(THINNED, &at(800.0, -0.03)), CARD);
        // At the far edge of the forest, trees fade out, and in a little closer.
        assert_eq!(next_level(CARD, &at(FAR_CULL - 30.0, -0.5)), THINNED);
        assert_eq!(next_level(THINNED, &at(FAR_CULL - 60.0, -0.5)), THINNED);
        assert_eq!(next_level(THINNED, &at(FAR_CULL - 90.0, -0.5)), CARD);
        // Distances and which trees are thinned are shifted per tree, evenly.
        let shifts: Vec<f32> = (0..1000)
            .map(|i| unit_hash((i * 37, i * 11 - 500)))
            .collect();
        assert!(shifts.iter().all(|&h| (0.0..1.0).contains(&h)));
        let mean = shifts.iter().sum::<f32>() / shifts.len() as f32;
        assert!((mean - 0.5).abs() < 0.05, "mean {mean}");
        assert!((keep_share(100.0) - 1.0).abs() < 1e-6);
        assert!((keep_share(FAR_CULL) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn cards_and_their_pictures_agree() {
        // The card shader places and picks views as `impostor.rs` drew them.
        for (name, v) in [
            ("IMP_FRAMES", impostor::FRAMES as f32),
            ("IMP_GRID", impostor::GRID as f32),
            ("IMP_HALF", impostor::HALF_WIDTH),
            ("IMP_BOTTOM", impostor::BOTTOM),
            ("IMP_TOP", impostor::TOP),
        ] {
            let decl = format!("const float {name} = {v:?};");
            assert!(
                shaders::IMPOSTOR_VS.contains(&decl),
                "IMPOSTOR_VS should declare {decl}"
            );
        }
        let decl = format!("const float IMP_DEPTH_HALF = {:?};", impostor::HALF_WIDTH);
        assert!(
            shaders::IMPOSTOR_SURFACE.contains(&decl),
            "IMPOSTOR_SURFACE: {decl}"
        );
    }

    /// The grass shader's layout, in f32 as on the GPU: a tuft's world
    /// spot (x, -z) and its per-lap random value.
    fn tuft(seed: (f32, f32), cam_world: (f64, f64), origin: (f64, f64)) -> (f64, f64, f32) {
        let patch = GRASS_PATCH;
        let fract = |v: f32| v - v.floor();
        let hash12 = |x: f32, y: f32| {
            let mut p = [fract(x * 0.1031), fract(y * 0.1031), fract(x * 0.1031)];
            let d = p[0] * (p[1] + 33.33) + p[1] * (p[2] + 33.33) + p[2] * (p[0] + 33.33);
            p = [p[0] + d, p[1] + d, p[2] + d];
            fract((p[0] + p[1]) * p[2])
        };
        let md = |a: f32| a - patch * (a / patch).floor();
        // The camera in window coordinates, as the app passes it.
        let centre = (
            (cam_world.0 - origin.0) as f32,
            -(cam_world.1 - origin.1) as f32,
        );
        let (shift, lap) = grass_anchor(origin, patch as f64);
        let c = (centre.0 + shift.0, centre.1 + shift.1);
        let l = (
            ((seed.0 - c.0) / patch).floor() - lap.0,
            ((seed.1 - c.1) / patch).floor() - lap.1,
        );
        let again = hash12(l.0 * 1.618 + seed.0 * 0.37, l.1 * 1.618 + seed.1 * 0.37);
        let rel = (
            md(seed.0 - c.0) - patch * 0.5,
            md(seed.1 - c.1) - patch * 0.5,
        );
        let xz = (centre.0 + rel.0, centre.1 + rel.1);
        (xz.0 as f64 + origin.0, xz.1 as f64 - origin.1, again)
    }

    #[test]
    fn grass_stays_put_when_the_terrain_window_moves() {
        // Before and after the window recentres (by a multiple of its
        // 7.8125 m cell, not of the patch), every tuft keeps its place and
        // its look.
        let cam = (12_345.6, -2_718.3);
        for (i, seed) in [(0.5f32, 59.0f32), (17.3, 3.1), (44.0, 28.8), (59.9, 0.2)]
            .into_iter()
            .enumerate()
        {
            let a = tuft(seed, cam, (12_000.0, -2_500.0));
            let b = tuft(
                seed,
                cam,
                (12_000.0 + 7.8125 * 97.0, -2_500.0 - 7.8125 * 41.0),
            );
            assert!(
                (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                "tuft {i} moved: {a:?} {b:?}"
            );
            assert_eq!(a.2, b.2, "tuft {i} changed its look");
        }
    }

    /// Ride `secs` seconds in the same conditions.
    fn hold(s: &mut Stance, secs: f32, grade: f32, speed: f32, effort: f32, pedalling: bool) {
        for _ in 0..(secs * 10.0) as usize {
            s.update(0.1, grade, speed, effort, pedalling);
        }
    }

    #[test]
    fn riders_stand_now_and_then_on_steep_climbs() {
        let mut s = Stance::default();
        hold(&mut s, 10.0, 0.1, 4.0, 0.9, true);
        assert!(s.stand > 0.9, "up out of the saddle: {}", s.stand);
        hold(&mut s, 30.0, 0.1, 4.0, 0.9, true);
        assert!(s.stand < 0.1, "then seated again: {}", s.stand);
        // A gentle climb: seated throughout.
        let mut s = Stance::default();
        hold(&mut s, 60.0, 0.05, 6.0, 0.9, true);
        assert!(s.stand < 0.01);
    }

    #[test]
    fn hard_efforts_stand_only_at_the_start() {
        let mut s = Stance::default();
        hold(&mut s, 8.0, 0.0, 12.0, 2.2, true);
        assert!(s.stand > 0.9, "sprinting: {}", s.stand);
        // Holding a lot of power for long is done seated.
        hold(&mut s, 30.0, 0.0, 12.0, 2.2, true);
        assert!(s.stand < 0.1, "{}", s.stand);
    }

    /// How many times `f` (going 0 .. 1) crosses a half, after `s` has
    /// been through `ticks` updates of `step(tick)`.
    fn swings(
        s: &mut Stance,
        ticks: usize,
        mut step: impl FnMut(&mut Stance, usize),
        f: impl Fn(&Stance) -> f32,
    ) -> usize {
        let mut crossings = 0;
        let mut above = f(s) > 0.5;
        for t in 0..ticks {
            step(s, t);
            if (f(s) > 0.5) != above {
                above = !above;
                crossings += 1;
            }
        }
        crossings
    }

    #[test]
    fn a_sprint_with_power_going_up_and_down_holds_one_pose() {
        // Sprinting down a descent at 60 readings a second, power swinging
        // between 1.1 and 2 × FTP a few times a second, then easing off.
        let wobble = |t: usize| 1.55 + 0.35 * (t as f32 * 0.4).sin() + 0.1 * (t as f32 * 1.7).sin();
        let mut s = Stance::default();
        hold(&mut s, 5.0, -0.05, 14.0, 0.8, true);
        assert!(s.tuck > 0.9, "tucked before the sprint: {}", s.tuck);
        let ride = |s: &mut Stance, t: usize| {
            let effort = if t < 60 * 30 { wobble(t) } else { 0.8 };
            s.update(1.0 / 60.0, -0.05, 14.0, effort, true);
        };
        let mut a = s;
        let stand = swings(&mut a, 60 * 40, ride, |s| s.stand);
        let mut b = s;
        let tuck = swings(&mut b, 60 * 40, ride, |s| s.tuck);
        // Up out of the saddle once and back down once; out of the tuck
        // once and back into it once, after the sprint.
        assert_eq!(stand, 2, "stood up and sat down {stand} times");
        assert_eq!(tuck, 2, "left the tuck and went back {tuck} times");
        assert!(b.tuck > 0.9, "tucked again after: {}", b.tuck);
        // The hands follow the smoothed effort, not each reading.
        let mut c = s;
        hold(&mut c, 2.0, -0.05, 14.0, 1.6, true);
        let sprint = |s: &Stance| s.stand * smoothstep(1.3, 1.6, s.effort);
        let drops = swings(
            &mut c,
            60 * 10,
            |s, t| s.update(1.0 / 60.0, -0.05, 14.0, wobble(t), true),
            sprint,
        );
        assert!(
            drops <= 1,
            "the hands went to the drops and back {drops} times"
        );
        // Once a long sprint has sat down, a dip in power doesn't stand the
        // rider up again.
        let mut d = Stance::default();
        hold(&mut d, 20.0, 0.0, 12.0, 1.8, true);
        hold(&mut d, 0.5, 0.0, 12.0, 0.9, true);
        hold(&mut d, 5.0, 0.0, 12.0, 1.8, true);
        assert!(d.stand < 0.1, "stood up again: {}", d.stand);
    }

    #[test]
    fn fast_descents_are_ridden_low() {
        let mut s = Stance::default();
        hold(&mut s, 5.0, -0.06, 15.0, 1.0, true);
        assert!(s.tuck > 0.9, "pedalling downhill fast: {}", s.tuck);
        let mut s = Stance::default();
        hold(&mut s, 5.0, 0.0, 14.0, 0.0, false);
        assert!(s.tuck > 0.9, "freewheeling fast: {}", s.tuck);
        // Fast on the flat while pedalling: upright.
        let mut s = Stance::default();
        hold(&mut s, 5.0, 0.0, 14.0, 1.0, true);
        assert!(s.tuck < 0.01);
    }

    #[test]
    fn terrain_tiles_behind_the_camera_are_skipped() {
        let tile = |x: f32, z: f32, first: u32| terrain::Tile {
            first,
            count: 6,
            lo: [x - 10.0, -2.0, z - 10.0],
            hi: [x + 10.0, 2.0, z + 10.0],
        };
        // Looking along -z from 2 m up.
        let view = look_at([0.0, 2.0, 0.0], [0.0, 2.0, -10.0], [0.0, 1.0, 0.0]);
        let vp = mul(&perspective(1.0, 1.6, 0.5, 3000.0), &view);
        let tiles = [
            tile(0.0, -50.0, 0),
            tile(0.0, 50.0, 6),
            tile(0.0, -100.0, 12),
            tile(900.0, -20.0, 18),
        ];
        let runs = visible_runs(&vp, &tiles, None);
        // Ahead: drawn; behind and far off to the side: skipped.
        assert_eq!(runs, vec![(0, 6), (48, 6)]);
    }

    #[test]
    fn facing_back_the_road_is_cut_ahead_of_the_rider_the_other_way() {
        let straight = |_: f64| 0.3;
        let fwd = road_slices(5000.0, false, straight);
        let back = road_slices(5000.0, true, straight);
        let (f0, f1) = (fwd[0], *fwd.last().unwrap());
        let (b0, b1) = (back[0], *back.last().unwrap());
        assert!(f0 > 4970.0 && f1 > 6050.0, "{f0} {f1}");
        assert!(b0 < 3950.0 && b1 < 5030.0 && b1 > 5000.0, "{b0} {b1}");
        // Fine cuts close in, in front of the rider whichever way they face.
        let near = |v: &[f64], lo: f64, hi: f64| v.iter().filter(|&&s| s >= lo && s < hi).count();
        assert_eq!(near(&fwd, 5000.0, 5100.0), near(&back, 4900.0, 5000.0));
        assert!(back.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn the_road_is_cut_where_it_was_as_the_rider_moves() {
        let straight = |_: f64| 0.3;
        let a = road_slices(1000.0, false, straight);
        let b = road_slices(1003.7, false, straight);
        // Every cut of the later frame that lies in the same band in both
        // (each band's cuts are whole multiples of its step) was there before.
        for s in b.iter().filter(|&&s| {
            s < 1000.0 + 140.0
                || (s > 1003.7 + 160.0 && s < 1000.0 + 390.0)
                || s > 1003.7 + 410.0 && s < 2090.0
        }) {
            assert!(
                a.iter().any(|&t| (t - s).abs() < 1e-9),
                "{s} was not cut before"
            );
        }
        assert!(a.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn bends_are_round_at_any_distance() {
        // A hairpin of 9 m radius 600 m ahead (in the 10 m band), and one
        // close by: 180 degrees in 28 m.
        let hairpin = |at: f64| {
            move |s: f64| {
                ((s - at) / (9.0 * std::f64::consts::PI)).clamp(0.0, 1.0) * std::f64::consts::PI
            }
        };
        for at in [40.0, 600.0] {
            let h = hairpin(at);
            let cuts = road_slices(0.0, false, h);
            for w in cuts.windows(2) {
                let turn = (h(w[1]) - h(w[0])).abs();
                assert!(
                    turn <= ROAD_TURN_PER_PIECE + 1e-9,
                    "{:.1} deg at {}",
                    turn.to_degrees(),
                    w[0]
                );
            }
        }
    }

    #[test]
    fn wall_blocks_keep_their_place_along_the_road() {
        // A piece of road from 98.3 m to 104.1 m: blocks from 97.5, 100 and
        // 102.5 m, cut where the piece starts and ends.
        let b = wall_blocks(98.3, 104.1);
        assert_eq!(b.iter().map(|x| x.2).collect::<Vec<_>>(), vec![39, 40, 41]);
        assert!((b[0].0 - 0.0).abs() < 1e-6 && (b[2].1 - 1.0).abs() < 1e-6);
        assert!((b[0].1 - b[1].0).abs() < 1e-6 && (b[1].1 - b[2].0).abs() < 1e-6);
        // The same block, whichever pieces the road is cut into.
        assert_eq!(wall_blocks(100.4, 100.9)[0].2, 40);
    }

    #[test]
    fn terrain_tiles_nearest_the_eye_come_first() {
        let tile = |z: f32, first: u32| terrain::Tile {
            first,
            count: 6,
            lo: [-10.0, -2.0, z - 10.0],
            hi: [10.0, 2.0, z + 10.0],
        };
        let eye = [0.0, 2.0, 0.0];
        let view = look_at(eye, [0.0, 2.0, -10.0], [0.0, 1.0, 0.0]);
        let vp = mul(&perspective(1.0, 1.6, 0.5, 3000.0), &view);
        // Stored far to near, with the two nearest next to each other.
        let tiles = [tile(-300.0, 0), tile(-60.0, 6), tile(-40.0, 12)];
        assert_eq!(
            visible_runs(&vp, &tiles, None),
            vec![(0, 18)],
            "in storage order, merged"
        );
        assert_eq!(
            visible_runs(&vp, &tiles, Some(eye)),
            vec![(48, 6), (24, 6), (0, 6)],
            "nearest first"
        );
    }

    #[test]
    fn the_close_up_shadow_holds_your_rider_and_their_shadow() {
        let pos = [3.0, 1.0, -7.0];
        let centre = add(pos, [0.0, 0.9, 0.0]);
        let along = norm([0.4, 0.0, -1.0]);
        let side = [-along[2], 0.0, along[0]];
        for sun in [dir(2.3, 0.62), dir(2.3, 0.12), dir(0.4, 1.3), dir(4.0, 0.3)] {
            let (vp, texel) = close_cascade(centre, sun, 1024.0);
            assert!(texel < 0.004);
            // The corners of the rider and bike, and where the sun casts
            // each onto the road, are inside the map.
            for x in [-1.0, 1.0] {
                for y in [0.0, 1.9] {
                    for z in [-0.4, 0.4] {
                        let p = add(
                            add(pos, scale(along, x)),
                            add(scale(side, z), [0.0, y, 0.0]),
                        );
                        let ground = add(p, scale(sun, -y / sun[1]));
                        for q in [p, ground] {
                            let c = transform(&vp, [q[0], q[1], q[2], 1.0]);
                            assert!(c.iter().take(3).all(|v| v.abs() < 1.0), "{sun:?} {c:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shadow_cascades_cover_the_road_ahead() {
        let eye = [10.0, 3.0, -20.0];
        let fwd = norm([0.3, -0.1, -1.0]);
        for sun in [dir(2.3, 0.62), dir(2.3, 0.105), dir(1.1, 0.7)] {
            let (vps, texels) = shadow_cascades(eye, fwd, sun, 2048.0);
            assert!(texels[0] < texels[1]);
            // A point on the road 20 m ahead is inside the near cascade, one
            // 250 m ahead inside the far one.
            for (k, ahead) in [(0, 20.0), (1, 250.0)] {
                let p = add(eye, scale(norm([fwd[0], 0.0, fwd[2]]), ahead));
                let c = transform(&vps[k], [p[0], 0.0, p[2], 1.0]);
                assert!(c.iter().take(3).all(|v| v.abs() < 1.0), "{c:?}");
            }
            // Towards the sun is nearer the light: smaller depth.
            let a = transform(&vps[0], [eye[0], 0.0, eye[2], 1.0]);
            let b = add([eye[0], 0.0, eye[2]], scale(sun, 50.0));
            let b = transform(&vps[0], [b[0], b[1], b[2], 1.0]);
            assert!(b[2] < a[2]);
        }
    }

    /// Ride along a bend at `speed` m/s, `fps` frames a second, the way
    /// `shadow_pass` keeps the far cascade: which frames draw it, and the
    /// share of the near cascade's square the far map in use leaves out.
    fn ride_far_cascade(speed: f32, fps: f32, sun: V3) -> (Vec<bool>, f32) {
        let mut held: Option<FarCascade> = None;
        let mut drawn = Vec::new();
        let mut missed = 0.0f32;
        for i in 0..360 {
            let t = i as f32 / fps;
            // A gentle bend: the heading turns 0.03 rad a second.
            let heading = 0.03 * t;
            let fwd = [heading.sin(), -0.1, -heading.cos()];
            let eye = [speed * t * heading.sin(), 3.0, -speed * t * heading.cos()];
            let (vps, _) = shadow_cascades(eye, norm(fwd), sun, 2048.0);
            let due = far_cascade_due(held.as_ref(), &vps[1], eye, sun, (0.0, 0.0), false);
            held = Some(match held {
                Some(h) if !due => FarCascade {
                    age: h.age + 1,
                    ..h
                },
                _ => FarCascade {
                    vp: vps[1],
                    sun,
                    origin: (0.0, 0.0),
                    age: 0,
                },
            });
            drawn.push(due);
            // The corners of the near cascade's square, on the ground, must
            // lie inside the far map the view reads, short of its faded edge.
            let inv = invert(&vps[0]).unwrap();
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                for z in [-0.2, 0.2] {
                    let w = transform(&inv, [x, y, z, 1.0]);
                    let c = transform(&held.unwrap().vp, w);
                    missed = missed.max(c[0].abs().max(c[1].abs()) - 0.85);
                }
            }
        }
        (drawn, missed)
    }

    #[test]
    fn far_cascade_is_drawn_every_other_frame_and_still_covers_the_view() {
        for sun in [dir(2.3, 0.62), dir(2.3, 0.105), dir(1.1, 0.7)] {
            for (speed, fps) in [(8.0, 30.0), (20.0, 30.0), (25.0, 60.0)] {
                let (drawn, missed) = ride_far_cascade(speed, fps, sun);
                let n = drawn.iter().filter(|&&d| d).count();
                assert_eq!(n, drawn.len() / 2, "{speed} m/s at {fps} fps");
                assert!(drawn.windows(2).all(|w| w[0] != w[1]));
                assert!(missed <= 0.0, "{missed}");
            }
        }
    }

    #[test]
    fn far_cascade_is_drawn_at_once_when_its_map_would_be_wrong() {
        let sun = dir(2.3, 0.62);
        let eye = [0.0, 3.0, 0.0];
        let fwd = norm([0.0, -0.1, -1.0]);
        let (vps, _) = shadow_cascades(eye, fwd, sun, 2048.0);
        let held = FarCascade {
            vp: vps[1],
            sun,
            origin: (100.0, 200.0),
            age: 0,
        };
        let due = |vp: &M4, cam: V3, sun: V3, origin: (f64, f64), movers: bool| {
            far_cascade_due(Some(&held), vp, cam, sun, origin, movers)
        };
        // Drawn last frame, nothing changed: it waits.
        assert!(!due(&vps[1], eye, sun, held.origin, false));
        assert!(far_cascade_due(None, &vps[1], eye, sun, held.origin, false));
        // A pacer or ghost casting into it, a new sun or world origin.
        assert!(due(&vps[1], eye, sun, held.origin, true));
        assert!(due(&vps[1], eye, dir(2.4, 0.62), held.origin, false));
        assert!(due(&vps[1], eye, sun, (100.0, 300.0), false));
        // The camera jumping 30 m, or turning round.
        let ahead = [0.0, 3.0, -30.0];
        let (moved, _) = shadow_cascades(ahead, fwd, sun, 2048.0);
        assert!(due(&moved[1], ahead, sun, held.origin, false));
        let back = norm([0.0, -0.1, 1.0]);
        let (turned, _) = shadow_cascades(eye, back, sun, 2048.0);
        assert!(due(&turned[1], eye, sun, held.origin, false));
        // Riding on 30 cm: it waits.
        let near = [0.0, 3.0, -0.3];
        let (rode, _) = shadow_cascades(near, fwd, sun, 2048.0);
        assert!(!due(&rode[1], near, sun, held.origin, false));
    }

    #[test]
    fn a_rider_close_by_casts_into_the_near_cascade_only() {
        let sun = dir(2.3, 0.4);
        let eye = [0.0, 3.0, 0.0];
        let fwd = norm([0.0, -0.1, -1.0]);
        let (vps, _) = shadow_cascades(eye, fwd, sun, 2048.0);
        let r_unit = 1.0 / CASCADES[0].1;
        let at = |ahead: f32| [0.0, 0.0, -ahead];
        assert!(casts_within(&vps[0], at(10.0), 1.8, 1.0, r_unit, 0.88));
        assert!(casts_within(&vps[0], at(30.0), 1.8, 1.0, r_unit, 0.88));
        assert!(!casts_within(&vps[0], at(150.0), 1.8, 1.0, r_unit, 0.88));
        // Anything within is also cast into the square at all.
        assert!(casts_into(&vps[0], at(30.0), 1.8, 1.0, r_unit));
    }

    #[test]
    fn every_look_is_sane() {
        for s in Scenery::ALL {
            for time in TimeOfDay::ALL {
                for weather in Weather::ALL {
                    let l = look(s, Sky { time, weather });
                    assert!((len(l.sun_dir) - 1.0).abs() < 1e-4);
                    assert!(l.sun_dir[1] > 0.0, "the light is above the horizon");
                    assert!((0.0..=1.0).contains(&l.shadow));
                    assert!(l.fog > 0.0 && l.exposure > 0.0);
                }
            }
        }
    }
}
