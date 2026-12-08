//! The stretch of road, worked out on the CPU: land heights, the road, trees,
//! walls and the camera's path. Engine-neutral: the wgpu and Bevy spikes both
//! build from this, so they draw exactly the same content.

use glam::{Vec2, Vec3};

/// Near land: 2 km square at 1 m, centred on the origin.
pub const NEAR_SIZE: f32 = 2048.0;
pub const NEAR_RES: usize = 2048;
/// Far land: 16 km square at 16 m, out to the mountains.
pub const FAR_SIZE: f32 = 16384.0;
pub const FAR_RES: usize = 1024;
/// Half the sealed width (two 3.5 m lanes plus a little).
pub const ROAD_HALF: f32 = 3.6;
/// Gravel shoulder past the sealed edge.
pub const SHOULDER: f32 = 0.9;
/// Height of the eye above the road.
pub const EYE: f32 = 1.45;

// ---------------------------------------------------------------- noise

fn hash2(p: Vec2) -> f32 {
    let mut h = (p.x as i32 as u32).wrapping_mul(0x8da6_b343)
        ^ (p.y as i32 as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise(p: Vec2) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + Vec2::X);
    let c = hash2(i + Vec2::Y);
    let d = hash2(i + Vec2::ONE);
    let x1 = a + (b - a) * u.x;
    let x2 = c + (d - c) * u.x;
    (x1 + (x2 - x1) * u.y) * 2.0 - 1.0
}

pub fn fbm(p: Vec2, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut q = p;
    for _ in 0..octaves {
        sum += amp * value_noise(q);
        q = Vec2::new(q.x * 1.6 - q.y * 1.2, q.x * 1.2 + q.y * 1.6) + Vec2::splat(17.3);
        amp *= 0.5;
    }
    sum
}

fn ridged(p: Vec2, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.55;
    let mut q = p;
    let mut prev = 1.0;
    for _ in 0..octaves {
        let n = 1.0 - value_noise(q).abs();
        let n = n * n;
        sum += amp * n * prev;
        prev = n.clamp(0.0, 1.0);
        q = Vec2::new(q.x * 1.9 - q.y * 0.9, q.x * 0.9 + q.y * 1.9) + Vec2::splat(31.7);
        amp *= 0.5;
    }
    sum
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A small, fast, repeatable random stream.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

// ---------------------------------------------------------------- road

pub struct Road {
    /// Centre line every metre: position, unit tangent, unit right.
    pub pts: Vec<Vec3>,
    pub tan: Vec<Vec3>,
    pub right: Vec<Vec3>,
}

/// Road height along its length: a steady climb with rolls.
fn road_height(s: f32) -> f32 {
    0.032 * s + 5.0 * (s / 150.0).sin() + 2.0 * (s / 61.0).sin()
}

impl Road {
    pub fn new() -> Self {
        let ctrl: [(f32, f32); 13] = [
            (0.0, -990.0),
            (30.0, -820.0),
            (105.0, -650.0),
            (95.0, -480.0),
            (-5.0, -330.0),
            (-85.0, -170.0),
            (-70.0, 0.0),
            (15.0, 150.0),
            (115.0, 300.0),
            (145.0, 460.0),
            (85.0, 620.0),
            (-15.0, 780.0),
            (-40.0, 990.0),
        ];
        let c: Vec<Vec2> = ctrl.iter().map(|&(x, z)| Vec2::new(x, z)).collect();
        // Dense Catmull-Rom samples, then even 1 m steps by arc length.
        let mut dense = Vec::new();
        for i in 0..c.len() - 1 {
            let p0 = if i == 0 { c[0] * 2.0 - c[1] } else { c[i - 1] };
            let p1 = c[i];
            let p2 = c[i + 1];
            let p3 = if i + 2 < c.len() {
                c[i + 2]
            } else {
                c[i + 1] * 2.0 - c[i]
            };
            for k in 0..400 {
                let t = k as f32 / 400.0;
                let t2 = t * t;
                let t3 = t2 * t;
                let p = 0.5
                    * ((2.0 * p1)
                        + (-p0 + p2) * t
                        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
                dense.push(p);
            }
        }
        dense.push(*c.last().unwrap());
        let mut pts2 = vec![dense[0]];
        let mut acc = 0.0;
        for w in dense.windows(2) {
            let seg = w[0].distance(w[1]);
            acc += seg;
            while acc >= 1.0 {
                acc -= 1.0;
                let t = 1.0 - acc / seg;
                pts2.push(w[0].lerp(w[1], t));
            }
        }
        let n = pts2.len();
        let pts: Vec<Vec3> = pts2
            .iter()
            .enumerate()
            .map(|(i, p)| Vec3::new(p.x, road_height(i as f32), p.y))
            .collect();
        let mut tan = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        for i in 0..n {
            let a = pts[i.saturating_sub(2)];
            let b = pts[(i + 2).min(n - 1)];
            let t = (b - a).normalize();
            let r = t.cross(Vec3::Y).normalize();
            tan.push(t);
            right.push(r);
        }
        Road { pts, tan, right }
    }

    pub fn len(&self) -> f32 {
        (self.pts.len() - 1) as f32
    }

    /// Position, tangent and right at `s` metres along.
    pub fn at(&self, s: f32) -> (Vec3, Vec3, Vec3) {
        let s = s.clamp(0.0, self.len() - 0.001);
        let i = s as usize;
        let f = s - i as f32;
        let j = (i + 1).min(self.pts.len() - 1);
        (
            self.pts[i].lerp(self.pts[j], f),
            self.tan[i].lerp(self.tan[j], f).normalize(),
            self.right[i].lerp(self.right[j], f).normalize(),
        )
    }
}

impl Default for Road {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- land

pub struct Land {
    pub near_h: Vec<f32>,
    /// Per near texel: road distance / 64 (0..1), forest, dryness, meadow-flowers.
    pub near_mask: Vec<[u8; 4]>,
    pub far_h: Vec<f32>,
}

fn natural_height(x: f32, z: f32, d: f32, ry: f32) -> f32 {
    let p = Vec2::new(x, z);
    let rolling = 7.0 * fbm(p * 0.004, 4) + 2.5 * fbm(p * 0.021, 3);
    // The valley sides rise, then level out into upland (no bowl at the edge).
    let valley = (d - 14.0).clamp(0.0, 700.0) * 0.05
        + ((d - 120.0).max(0.0) / 400.0).powf(1.6).min(2.6) * 60.0;
    let mount_w = smoothstep(900.0, 3000.0, d);
    let mountains = ridged(p * 0.00055 + Vec2::new(3.1, 7.7), 6) * 1250.0 * mount_w
        + fbm(p * 0.0021, 5) * 120.0 * mount_w;
    ry + valley + rolling * smoothstep(8.0, 70.0, d) + mountains
}

fn land_height(x: f32, z: f32, d: f32, ry: f32) -> f32 {
    let bed = ry - 0.10;
    let t = smoothstep(ROAD_HALF + SHOULDER, ROAD_HALF + SHOULDER + 9.0, d);
    bed + (natural_height(x, z, d, ry) - bed) * t
}

/// A smooth regional height: road heights weighted by a Gaussian of their
/// distance. Away from the road the land rises from this, not from the
/// nearest point's height, which jumps where two stretches are equally near.
fn road_base(road: &Road, p: Vec2) -> f32 {
    let two_s2 = 2.0 * 260.0 * 260.0;
    let mut segs = [(0.0f32, 0.0f32); 128];
    let mut m = 0;
    let mut dmin = f32::MAX;
    let n = road.pts.len();
    let mut i = 0;
    while i + 1 < n && m < segs.len() {
        let j = (i + 32).min(n - 1);
        let a = road.pts[i];
        let b = road.pts[j];
        let a2 = Vec2::new(a.x, a.z);
        let ab = Vec2::new(b.x, b.z) - a2;
        let t = ((p - a2).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        let d2 = (a2 + ab * t).distance_squared(p);
        dmin = dmin.min(d2);
        segs[m] = (d2, a.y + (b.y - a.y) * t);
        m += 1;
        i = j;
    }
    let (mut ws, mut wy) = (0.0f32, 0.0f32);
    for &(d2, ry) in &segs[..m] {
        let w = (-(d2 - dmin) / two_s2).exp();
        ws += w;
        wy += w * ry;
    }
    wy / ws
}

/// Distance to the road and the road's height there, by projecting on
/// segments `step` metres long (exact for the near grid with step 8).
fn road_dist(road: &Road, p: Vec2, step: usize) -> (f32, f32) {
    let mut best = f32::MAX;
    let mut ry = 0.0;
    let n = road.pts.len();
    let mut i = 0;
    while i + 1 < n {
        let j = (i + step).min(n - 1);
        let a = road.pts[i];
        let b = road.pts[j];
        let a2 = Vec2::new(a.x, a.z);
        let ab = Vec2::new(b.x, b.z) - a2;
        let t = ((p - a2).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        let d = (a2 + ab * t).distance_squared(p);
        if d < best {
            best = d;
            ry = a.y + (b.y - a.y) * t;
        }
        i = j;
    }
    (best.sqrt(), ry)
}

impl Land {
    pub fn new(road: &Road) -> Self {
        let t0 = std::time::Instant::now();
        let nr = NEAR_RES;
        let texel = NEAR_SIZE / nr as f32;
        // Exact distance near the road by splatting short segments.
        let mut dist = vec![f32::MAX; nr * nr];
        let mut ryv = vec![0.0f32; nr * nr];
        let reach = 220.0;
        let n = road.pts.len();
        let step = 8;
        let mut i = 0;
        while i + 1 < n {
            let j = (i + step).min(n - 1);
            let a = road.pts[i];
            let b = road.pts[j];
            let a2 = Vec2::new(a.x, a.z);
            let b2 = Vec2::new(b.x, b.z);
            let ab = b2 - a2;
            let lo = a2.min(b2) - Vec2::splat(reach);
            let hi = a2.max(b2) + Vec2::splat(reach);
            let to_i = |v: f32| (((v + NEAR_SIZE * 0.5) / texel) - 0.5).floor() as i64;
            let (x0, x1) = (to_i(lo.x).max(0), to_i(hi.x).min(nr as i64 - 1));
            let (z0, z1) = (to_i(lo.y).max(0), to_i(hi.y).min(nr as i64 - 1));
            for zi in z0..=z1 {
                for xi in x0..=x1 {
                    let p = Vec2::new(
                        (xi as f32 + 0.5) * texel - NEAR_SIZE * 0.5,
                        (zi as f32 + 0.5) * texel - NEAR_SIZE * 0.5,
                    );
                    let t = ((p - a2).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
                    let d = (a2 + ab * t).distance(p);
                    let k = zi as usize * nr + xi as usize;
                    if d < dist[k] {
                        dist[k] = d;
                        ryv[k] = a.y + (b.y - a.y) * t;
                    }
                }
            }
            i = j;
        }
        let fr = FAR_RES;
        let ftex = FAR_SIZE / fr as f32;
        let mut base = vec![0.0f32; fr * fr];
        for zi in 0..fr {
            for xi in 0..fr {
                let x = (xi as f32 + 0.5) * ftex - FAR_SIZE * 0.5;
                let z = (zi as f32 + 0.5) * ftex - FAR_SIZE * 0.5;
                base[zi * fr + xi] = road_base(road, Vec2::new(x, z));
            }
        }
        // Near the road its own height; further out the smooth base.
        let ground = |x: f32, z: f32, d: f32, ry: f32| {
            let b = Self::sample(&base, fr, FAR_SIZE, x, z);
            ry + (b - ry) * smoothstep(10.0, 120.0, d)
        };
        let mut near_h = vec![0.0f32; nr * nr];
        let mut near_mask = vec![[0u8; 4]; nr * nr];
        for zi in 0..nr {
            for xi in 0..nr {
                let k = zi * nr + xi;
                let x = (xi as f32 + 0.5) * texel - NEAR_SIZE * 0.5;
                let z = (zi as f32 + 0.5) * texel - NEAR_SIZE * 0.5;
                if dist[k] > reach * 0.9 {
                    let (d, ry) = road_dist(road, Vec2::new(x, z), 32);
                    dist[k] = d;
                    ryv[k] = ry;
                }
                near_h[k] = land_height(x, z, dist[k], ground(x, z, dist[k], ryv[k]));
                let p = Vec2::new(x, z);
                let forest = smoothstep(0.05, 0.25, fbm(p * 0.0032 + Vec2::splat(9.0), 4));
                let dry = smoothstep(-0.25, 0.35, fbm(p * 0.011 + Vec2::splat(41.0), 3));
                let flowers = smoothstep(0.3, 0.6, fbm(p * 0.05 + Vec2::splat(5.0), 2));
                near_mask[k] = [
                    ((dist[k] / 64.0).min(1.0) * 255.0) as u8,
                    (forest * 255.0) as u8,
                    (dry * 255.0) as u8,
                    (flowers * 255.0) as u8,
                ];
            }
        }
        let mut far_h = vec![0.0f32; fr * fr];
        for zi in 0..fr {
            for xi in 0..fr {
                // Far texels sit on texel centres too.
                let x = (xi as f32 + 0.5) * ftex - FAR_SIZE * 0.5;
                let z = (zi as f32 + 0.5) * ftex - FAR_SIZE * 0.5;
                let (d, ry) = road_dist(road, Vec2::new(x, z), 32);
                far_h[zi * fr + xi] = land_height(x, z, d, ground(x, z, d, ry));
            }
        }
        eprintln!("land built in {:.2} s", t0.elapsed().as_secs_f32());
        Land {
            near_h,
            near_mask,
            far_h,
        }
    }

    fn sample(h: &[f32], res: usize, size: f32, x: f32, z: f32) -> f32 {
        let tex = size / res as f32;
        let fx = ((x + size * 0.5) / tex - 0.5).clamp(0.0, res as f32 - 1.001);
        let fz = ((z + size * 0.5) / tex - 0.5).clamp(0.0, res as f32 - 1.001);
        let (ix, iz) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - ix as f32, fz - iz as f32);
        let a = h[iz * res + ix];
        let b = h[iz * res + ix + 1];
        let c = h[(iz + 1) * res + ix];
        let d = h[(iz + 1) * res + ix + 1];
        let top = a + (b - a) * tx;
        let bot = c + (d - c) * tx;
        top + (bot - top) * tz
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let half = NEAR_SIZE * 0.5 - 1.0;
        if x.abs() < half && z.abs() < half {
            Self::sample(&self.near_h, NEAR_RES, NEAR_SIZE, x, z)
        } else {
            Self::sample(&self.far_h, FAR_RES, FAR_SIZE, x, z)
        }
    }

    pub fn mask(&self, x: f32, z: f32) -> [u8; 4] {
        let texel = NEAR_SIZE / NEAR_RES as f32;
        let xi = ((x + NEAR_SIZE * 0.5) / texel) as i64;
        let zi = ((z + NEAR_SIZE * 0.5) / texel) as i64;
        if xi < 0 || zi < 0 || xi >= NEAR_RES as i64 || zi >= NEAR_RES as i64 {
            let p = Vec2::new(x, z);
            let forest = smoothstep(0.05, 0.25, fbm(p * 0.0032 + Vec2::splat(9.0), 4));
            return [255, (forest * 255.0) as u8, 0, 0];
        }
        self.near_mask[zi as usize * NEAR_RES + xi as usize]
    }
}

// ---------------------------------------------------------------- things

/// One placed object. `kind` 0..=2 are the three tree species, 3 is a wall.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Thing {
    pub pos: [f32; 3],
    pub scale: f32,
    pub yaw: f32,
    pub kind: u32,
    pub seed: f32,
    pub _pad: f32,
}

pub fn place_trees(land: &Land, extent: f32) -> Vec<Thing> {
    let mut rng = Rng::new(7);
    let mut out = Vec::new();
    let cell = 6.0;
    let n = (extent * 2.0 / cell) as i32;
    let try_at = |x: f32, z: f32, scale: f32, rng: &mut Rng, out: &mut Vec<Thing>| {
        let m = land.mask(x, z);
        if (m[0] as f32 / 255.0 * 64.0) < 9.5 {
            return;
        }
        let h = land.height(x, z);
        // Slope and tree line.
        let hx = land.height(x + 2.0, z) - land.height(x - 2.0, z);
        let hz = land.height(x, z + 2.0) - land.height(x, z - 2.0);
        if (hx * hx + hz * hz).sqrt() / 4.0 > 0.9 || h > 1100.0 {
            return;
        }
        out.push(Thing {
            pos: [x, h - 0.15, z],
            scale,
            yaw: rng.next() * std::f32::consts::TAU,
            kind: (rng.next() * 2.999) as u32,
            seed: rng.next(),
            _pad: 0.0,
        });
    };
    for zi in 0..n {
        for xi in 0..n {
            let cx = -extent + xi as f32 * cell;
            let cz = -extent + zi as f32 * cell;
            let m = land.mask(cx, cz);
            let forest = m[1] as f32 / 255.0;
            // Clumps along the meadows, dense woods where the mask says,
            // thinner and thicker patches inside the woods.
            let clump = smoothstep(
                0.35,
                0.7,
                fbm(Vec2::new(cx, cz) * 0.02 + Vec2::splat(3.0), 3),
            );
            let thick = 0.6 + 0.8 * fbm(Vec2::new(cx, cz) * 0.045 + Vec2::splat(11.0), 2);
            let p = (0.02 + 0.75 * forest * thick + 0.3 * clump).min(1.6);
            // Up to two trees a cell, anywhere in it: no rows.
            let count = (p + rng.next() * 0.999) as i32;
            for _ in 0..count {
                let x = cx + rng.next() * cell;
                let z = cz + rng.next() * cell;
                // Mostly middling, a few old giants.
                let scale = 0.62 + 0.95 * rng.next().powf(1.6);
                try_at(x, z, scale, &mut rng, &mut out);
            }
            // Saplings and young trees under the canopy.
            if forest > 0.3 && rng.next() < 0.45 * forest {
                let x = cx + rng.next() * cell;
                let z = cz + rng.next() * cell;
                let scale = 0.2 + 0.28 * rng.next();
                try_at(x, z, scale, &mut rng, &mut out);
            }
        }
    }
    out
}

/// Shrubs, ferns and boulders in the band either side of the road (the
/// only place they show): shrubs along the edges of the woods and in
/// clumps, ferns under the trees, boulders scattered, more on steep ground.
/// Kinds 4, 5 and 6.
pub fn place_undergrowth(land: &Land, extent: f32) -> Vec<Thing> {
    let mut rng = Rng::new(23);
    let mut out = Vec::new();
    let cell = 3.0;
    let n = (extent * 2.0 / cell) as i32;
    for zi in 0..n {
        for xi in 0..n {
            let x = -extent + (xi as f32 + rng.next()) * cell;
            let z = -extent + (zi as f32 + rng.next()) * cell;
            let m = land.mask(x, z);
            let road_d = m[0] as f32 / 255.0 * 64.0;
            if !(4.0..62.0).contains(&road_d) {
                continue;
            }
            let forest = m[1] as f32 / 255.0;
            let h = land.height(x, z);
            let hx = land.height(x + 1.5, z) - land.height(x - 1.5, z);
            let hz = land.height(x, z + 1.5) - land.height(x, z - 1.5);
            let slope = (hx * hx + hz * hz).sqrt() / 3.0;
            if slope > 1.2 || h > 1150.0 {
                continue;
            }
            let clump = smoothstep(
                0.45,
                0.75,
                fbm(Vec2::new(x, z) * 0.03 + Vec2::splat(5.0), 3),
            );
            let edge = smoothstep(0.08, 0.45, forest) * (1.0 - smoothstep(0.75, 1.0, forest));
            let p_bush = if road_d > 5.5 {
                0.015 + 0.2 * edge + 0.1 * clump
            } else {
                0.0
            };
            let p_fern = if road_d > 4.5 {
                0.6 * smoothstep(0.2, 0.65, forest)
            } else {
                0.0
            };
            let p_rock = 0.008 + 0.12 * smoothstep(0.3, 0.9, slope);
            let r = rng.next();
            let (kind, scale, sink) = if r < p_bush {
                (4, 0.6 + 0.7 * rng.next(), 0.1)
            } else if r < p_bush + p_fern {
                (5, 0.9 + 0.7 * rng.next(), 0.02)
            } else if r < p_bush + p_fern + p_rock {
                (6, 0.25 + 1.3 * rng.next().powf(2.5), 0.0)
            } else {
                continue;
            };
            out.push(Thing {
                pos: [x, h - sink, z],
                scale,
                yaw: rng.next() * std::f32::consts::TAU,
                kind,
                seed: rng.next(),
                _pad: 0.0,
            });
        }
    }
    out
}

/// Dry-stone walls along stretches of both sides of the road.
pub fn place_walls(land: &Land, road: &Road) -> Vec<Thing> {
    let mut out = Vec::new();
    let seg = 4.15;
    for side in [-1.0f32, 1.0] {
        let mut s = 20.0;
        while s < road.len() - 10.0 {
            let on = fbm(Vec2::new(s * 0.004, side * 3.0), 2) > -0.08;
            if on {
                let (p, t, r) = road.at(s);
                let off = ROAD_HALF + SHOULDER + 1.6;
                let q = p + r * side * off;
                let yaw = (-t.z).atan2(t.x);
                out.push(Thing {
                    pos: [q.x, land.height(q.x, q.z) - 0.12, q.z],
                    scale: 1.0,
                    yaw,
                    kind: 3,
                    seed: s * 0.37 % 1.0,
                    _pad: 0.0,
                });
            }
            s += seg;
        }
    }
    out
}

// ---------------------------------------------------------------- road mesh

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RoadVertex {
    pub pos: [f32; 3],
    /// Across in metres from the centre, along in metres.
    pub uv: [f32; 2],
}

pub fn road_mesh(road: &Road) -> (Vec<RoadVertex>, Vec<u32>) {
    // Cross-section: shoulder lip, sealed road, shoulder lip.
    let across = [
        -(ROAD_HALF + SHOULDER),
        -ROAD_HALF,
        -ROAD_HALF * 0.5,
        0.0,
        ROAD_HALF * 0.5,
        ROAD_HALF,
        ROAD_HALF + SHOULDER,
    ];
    let drop = [-0.06, 0.0, 0.0, 0.0, 0.0, 0.0, -0.06];
    let mut v = Vec::new();
    let mut idx = Vec::new();
    let cols = across.len() as u32;
    for (i, (p, r)) in road.pts.iter().zip(&road.right).enumerate() {
        for (a, d) in across.iter().zip(drop) {
            let q = *p + *r * *a + Vec3::Y * (0.02 + d);
            v.push(RoadVertex {
                pos: q.to_array(),
                uv: [*a, i as f32],
            });
        }
    }
    let rows = road.pts.len() as u32;
    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            let a = r * cols + c;
            let b = a + 1;
            let d = a + cols;
            let e = d + 1;
            idx.extend_from_slice(&[a, d, b, b, d, e]);
        }
    }
    (v, idx)
}

/// Where the eye is `s` metres along: position and a point to look at.
pub fn camera_at(road: &Road, s: f32, lane: f32) -> (Vec3, Vec3) {
    let (p, _, r) = road.at(s);
    let (ahead, _, ra) = road.at(s + 40.0);
    let eye = p + r * lane + Vec3::Y * EYE;
    let look = ahead + ra * lane + Vec3::Y * (EYE * 1.1);
    (eye, look)
}
