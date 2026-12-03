//! A postcard of a route for Home, painted in its scenery's colours: the
//! sky at this time of day, distant mountains, water where the scenery has
//! it, wooded hills, and in front the route's own climbs with the road
//! traced along them.

use super::*;
use crate::route::Route;
use crate::scenery::Water;

/// The light the postcard is painted in, from the clock.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Light {
    Day,
    Evening,
    Night,
}

impl Light {
    pub(super) fn at_hour(hour: u32) -> Light {
        match hour {
            6..=17 => Light::Day,
            18..=20 => Light::Evening,
            _ => Light::Night,
        }
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// `a` to `b` by `t`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// A little hash noise in 0..1.
fn hash(i: u64, seed: u64) -> f32 {
    let mut x = i
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(seed.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// A smooth ridge in 0..1 across `t` (0..1), different for each seed.
fn ridge(t: f32, seed: u64, waves: f32) -> f32 {
    let ph = |k: u64| hash(k, seed) * std::f32::consts::TAU;
    let s = (t * waves + ph(1)).sin() * 0.5
        + (t * waves * 2.3 + ph(2)).sin() * 0.28
        + (t * waves * 5.1 + ph(3)).sin() * 0.14
        + (t * waves * 11.7 + ph(4)).sin() * 0.08;
    0.5 + 0.5 * s
}

/// Sharp mountain tops in 0..1 across `t`, different for each seed.
fn peaks(t: f32, seed: u64) -> f32 {
    let ph = |k: u64| hash(k, seed) * std::f32::consts::TAU;
    let sharp = |f: f32, k: u64| (1.0 - (t * f + ph(k)).sin().abs()).powi(2);
    0.55 * sharp(4.0, 5) + 0.3 * sharp(9.0, 6) + 0.15 * ridge(t, seed, 14.0)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A band filled from a ridge (`top`, y for each x) down to `bottom`, its
/// colour going from `c_top` at the ridge to `c_bottom` at the foot.
fn band(
    p: &egui::Painter,
    xs: &[f32],
    top: &[f32],
    bottom: f32,
    c_top: Color32,
    c_bottom: Color32,
) {
    band_to(p, xs, top, &vec![bottom; xs.len()], c_top, c_bottom);
}

/// `band`, its foot following `bottom` (y for each x).
fn band_to(
    p: &egui::Painter,
    xs: &[f32],
    top: &[f32],
    bottom: &[f32],
    c_top: Color32,
    c_bottom: Color32,
) {
    let mut m = egui::Mesh::default();
    for (i, ((&x, &y), &b)) in xs.iter().zip(top).zip(bottom).enumerate() {
        m.colored_vertex(Pos2::new(x, y), c_top);
        m.colored_vertex(Pos2::new(x, b.max(y)), c_bottom);
        if i > 0 {
            let k = (i as u32) * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(egui::Shape::mesh(m));
}

/// A rectangle shading from `top` to `bottom`, or from `top` on the left to
/// `bottom` on the right when `across`.
pub(super) fn gradient(p: &egui::Painter, r: Rect, top: Color32, bottom: Color32, across: bool) {
    let mut m = egui::Mesh::default();
    let (a, b, c, d) = if across {
        (top, bottom, bottom, top)
    } else {
        (top, top, bottom, bottom)
    };
    m.colored_vertex(r.left_top(), a);
    m.colored_vertex(r.right_top(), b);
    m.colored_vertex(r.right_bottom(), c);
    m.colored_vertex(r.left_bottom(), d);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
}

/// Round off a painted rectangle's corners by painting the background
/// colour over what lies outside them.
pub(super) fn round_corners(p: &egui::Painter, r: Rect, radius: f32, bg: Color32) {
    let steps = 8;
    for (corner, centre, a0) in [
        (r.left_top(), r.left_top() + Vec2::splat(radius), 180.0f32),
        (
            r.right_top(),
            r.right_top() + Vec2::new(-radius, radius),
            270.0,
        ),
        (
            r.right_bottom(),
            r.right_bottom() - Vec2::splat(radius),
            0.0,
        ),
        (
            r.left_bottom(),
            r.left_bottom() + Vec2::new(radius, -radius),
            90.0,
        ),
    ] {
        let mut m = egui::Mesh::default();
        m.colored_vertex(corner, bg);
        for i in 0..=steps {
            let a = (a0 + 90.0 * i as f32 / steps as f32).to_radians();
            m.colored_vertex(centre + Vec2::new(a.cos(), a.sin()) * radius, bg);
            if i > 0 {
                m.add_triangle(0, i, i + 1);
            }
        }
        p.add(egui::Shape::mesh(m));
    }
}

/// Paint `route` into `rect` in `light`. `bg` is what lies around the
/// card, for its rounded corners.
pub(super) fn paint(p: &egui::Painter, rect: Rect, route: &Route, light: Light, bg: Color32) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let spec = route.scenery.spec();
    let s = &spec.simple;
    let (w, h) = (rect.width(), rect.height());
    let horizon = rect.top() + h * 0.6;

    // The sky.
    let (sky_top, sky_low) = match light {
        Light::Day => (rgb(s.sky_top), rgb(s.sky_horizon)),
        Light::Evening => (
            mix(rgb(s.sky_top), Color32::from_rgb(52, 46, 104), 0.75),
            Color32::from_rgb(246, 156, 98),
        ),
        Light::Night => (Color32::from_rgb(7, 10, 24), Color32::from_rgb(30, 40, 74)),
    };
    gradient(
        &p,
        Rect::from_min_max(rect.min, Pos2::new(rect.right(), horizon)),
        sky_top,
        sky_low,
        false,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left(), horizon), rect.max),
        0.0,
        sky_low,
    );
    // The land in this light: dimmer and warmer at evening, dark and blue
    // at night, and fading into the haze the further away it is.
    let lit = |c: [u8; 3], far: f32| -> Color32 {
        let c = rgb(c);
        let c = match light {
            Light::Day => c,
            Light::Evening => mix(
                c,
                Color32::from_rgb(c.r() / 2 + 40, c.g() / 3 + 14, c.b() / 3 + 22),
                0.55,
            ),
            Light::Night => mix(
                c,
                Color32::from_rgb(c.r() / 6, c.g() / 6 + 4, c.b() / 5 + 14),
                0.85,
            ),
        };
        mix(c, sky_low, far)
    };

    // The sun, low sun or moon, with a glow round it; stars at night.
    let glow = |c: Pos2, r: f32, col: Color32| {
        for k in (1..=6).rev() {
            let t = k as f32 / 6.0;
            p.circle_filled(
                c,
                r * (1.0 + 2.6 * t),
                col.gamma_multiply(0.05 * (1.0 - t) + 0.02),
            );
        }
        p.circle_filled(c, r, col);
    };
    match light {
        Light::Day => glow(
            Pos2::new(rect.left() + w * 0.8, rect.top() + h * 0.2),
            h * 0.07,
            Color32::from_rgb(255, 250, 230),
        ),
        Light::Evening => glow(
            Pos2::new(rect.left() + w * 0.74, horizon - h * 0.08),
            h * 0.1,
            Color32::from_rgb(255, 196, 120),
        ),
        Light::Night => {
            for i in 0..90 {
                let x = rect.left() + hash(i, 7) * w;
                let y = rect.top() + hash(i, 8).powf(1.4) * (horizon - rect.top());
                let a = 0.25 + 0.75 * hash(i, 9);
                p.circle_filled(
                    Pos2::new(x, y),
                    0.6 + 0.8 * hash(i, 10),
                    Color32::WHITE.gamma_multiply(a * (1.0 - (y - rect.top()) / h)),
                );
            }
            glow(
                Pos2::new(rect.left() + w * 0.82, rect.top() + h * 0.2),
                h * 0.05,
                Color32::from_rgb(236, 238, 250),
            );
        }
    }

    // Columns the hills are drawn in.
    let n = 160;
    let xs: Vec<f32> = (0..=n)
        .map(|i| rect.left() + w * i as f32 / n as f32)
        .collect();
    let ts: Vec<f32> = (0..=n).map(|i| i as f32 / n as f32).collect();
    let seed = route.seed;

    // Distant mountains: rounded hills, or sharp peaks where the scenery
    // has mountains, Japan's volcano among them, snow on the high tops.
    let japan = route.scenery == crate::route::Scenery::Japan;
    let craggy = spec.snow || japan;
    let tall = h * (0.12 + 0.12 * s.mountains.min(2.2) as f32);
    let far: Vec<f32> = ts
        .iter()
        .map(|&t| {
            let mut r = if spec.snow {
                0.2 + 1.15 * peaks(t, seed ^ 11)
            } else if craggy {
                0.25 + 0.75 * peaks(t, seed ^ 11)
            } else {
                0.35 + 0.65 * ridge(t, seed ^ 11, 3.2)
            };
            if japan {
                // A lone cone, its sides curving in to a flat top.
                let d = ((t - 0.6) / 0.24).abs();
                r = r.max(1.75 * (1.0 - d.min(1.0)).powf(1.6).min(0.93));
            }
            horizon - tall * r
        })
        .collect();
    band(
        &p,
        &xs,
        &far,
        horizon + 2.0,
        lit(s.mtn_far, 0.22),
        lit(s.mtn_far, 0.5),
    );
    if craggy {
        let line = horizon - tall * if japan { 1.25 } else { 0.68 };
        let foot: Vec<f32> = far
            .iter()
            .zip(&ts)
            .map(|(&y, &t)| {
                if y < line {
                    y + (line - y) * 0.6 + h * 0.012 * (t * 90.0 + seed as f32).sin()
                } else {
                    y
                }
            })
            .collect();
        let snow = lit(s.mtn_top, 0.1);
        band_to(
            &p,
            &xs,
            &far,
            &foot,
            snow,
            mix(snow, lit(s.mtn_far, 0.22), 0.35),
        );
    }

    // Water before them where the scenery has a lake or the sea.
    let shore = horizon + h * 0.1;
    if !matches!(spec.water, Water::None) {
        let water = lit(s.water, 0.2);
        gradient(
            &p,
            Rect::from_min_max(
                Pos2::new(rect.left(), horizon),
                Pos2::new(rect.right(), shore),
            ),
            mix(water, sky_low, 0.45),
            water,
            false,
        );
        for i in 0..14 {
            let y = horizon + (shore - horizon) * (0.2 + 0.75 * hash(i, 21));
            let x = rect.left() + w * hash(i, 22);
            let len = w * (0.03 + 0.06 * hash(i, 23));
            p.line_segment(
                [Pos2::new(x, y), Pos2::new(x + len, y)],
                Stroke::new(1.0, sky_low.gamma_multiply(0.35)),
            );
        }
    }

    // Wooded hills between.
    let base = if matches!(spec.water, Water::None) {
        horizon + h * 0.03
    } else {
        shore
    };
    // By water the hills end at a shore, leaving it open to the right.
    let wet = !matches!(spec.water, Water::None);
    let land = |t: f32| {
        if wet {
            1.0 - smoothstep(0.34, 0.5, t)
        } else {
            1.0
        }
    };
    let mid: Vec<f32> = ts
        .iter()
        .map(|&t| base + 3.0 - (h * (0.04 + 0.1 * ridge(t, seed ^ 23, 5.0)) + 3.0) * land(t))
        .collect();
    band(
        &p,
        &xs,
        &mid,
        rect.bottom(),
        lit(s.mtn_near, 0.3),
        lit(s.grass_a, 0.3),
    );
    let pines = matches!(
        route.scenery,
        crate::route::Scenery::Alpine | crate::route::Scenery::Japan
    );
    for i in 0..70u64 {
        let t = hash(i, seed ^ 31);
        if land(t) < 0.7 {
            continue;
        }
        let k = ((t * n as f32) as usize).min(n);
        let (x, y) = (xs[k], mid[k] + 1.5);
        let size = h * (0.03 + 0.035 * hash(i, seed ^ 32));
        let col = lit(if i % 3 == 0 { s.tree_b } else { s.tree_a }, 0.28);
        if pines || hash(i, seed ^ 33) < 0.3 {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(x, y - size * 1.9),
                    Pos2::new(x + size * 0.55, y),
                    Pos2::new(x - size * 0.55, y),
                ],
                col,
                Stroke::NONE,
            ));
        } else {
            p.circle_filled(Pos2::new(x, y - size * 0.7), size * 0.75, col);
        }
    }

    // The route's own climbs in front, the road traced along their top.
    let prof = route.profile(n);
    let (lo, hi) = prof
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &(_, e)| (a.min(e), b.max(e)));
    let range = (hi - lo).max(90.0);
    let near: Vec<f32> = prof
        .iter()
        .map(|&(_, e)| rect.bottom() - h * (0.12 + 0.26 * ((e - lo) / range) as f32))
        .collect();
    band(
        &p,
        &xs,
        &near,
        rect.bottom(),
        lit(s.grass_b, 0.0),
        lit(s.grass_a, 0.0),
    );
    let road: Vec<Pos2> = xs
        .iter()
        .zip(&near)
        .map(|(&x, &y)| Pos2::new(x, y + 2.0))
        .collect();
    p.add(egui::Shape::line(
        road,
        Stroke::new(2.5, Color32::from_white_alpha(170)),
    ));

    // Shade the left and the foot so the words on the card read clearly.
    gradient(
        &p,
        Rect::from_min_max(rect.min, Pos2::new(rect.left() + w * 0.7, rect.bottom())),
        Color32::from_black_alpha(150),
        Color32::TRANSPARENT,
        true,
    );
    gradient(
        &p,
        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - h * 0.4), rect.max),
        Color32::TRANSPARENT,
        Color32::from_black_alpha(110),
        false,
    );
    round_corners(&p, rect, 16.0, bg);
}
