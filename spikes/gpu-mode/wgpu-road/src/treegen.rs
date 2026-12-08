//! Trees grown in code rather than loaded: a spreading oak, a tall oval
//! broadleaf and a spruce. Each grows a branching frame (trunk, limbs,
//! branches, twigs) and hangs leaf sprigs or needle sprays on it, then gives
//! three meshes: the full tree, a lighter one for the middle distance and a
//! card for far away, painted from the full tree. The crown's shade (sky
//! light through the leaves) is worked out once here and baked into the
//! vertices and the card, so the inside and underside of a crown are dark.

use crate::assets::{ALPHA, FOLIAGE, Mesh, MeshVertex, Mipped, TEX, finish, mips, mips_cutout};
use glam::{Vec2, Vec3};
use image::RgbaImage;
use std::f32::consts::{PI, TAU};

/// The normal is the crown's (not flipped on back faces) and bits 24..31
/// hold the baked ambient occlusion.
pub const BAKED: u32 = 1 << 11;
/// Turns to face the camera; its normal and occlusion are in the normal layer.
pub const CARD: u32 = 1 << 12;
/// Bits 16..17: the species, for the bark's colour.
const SPECIES_SHIFT: u32 = 16;
const AO_SHIFT: u32 = 24;

const BARK: u32 = 3;
const LEAVES: u32 = 4;
const CARD_LAYER: u32 = 5;
pub const NEEDLES: u32 = 8;

/// Bark colour per species (multiplies the bark texture), as the shader has it.
const BARK_TINT: [[f32; 3]; 3] = [[0.36, 0.31, 0.27], [0.5, 0.49, 0.46], [0.4, 0.29, 0.23]];

struct Rng(u64);

impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn r(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    fn unit(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.r(-1.0, 1.0), self.r(-1.0, 1.0), self.r(-1.0, 1.0));
            let l = v.length_squared();
            if l > 1e-3 && l <= 1.0 {
                return v / l.sqrt();
            }
        }
    }
}

/// A limb's centre line, in even steps.
struct Limb {
    pts: Vec<Vec3>,
    rad: Vec<f32>,
    level: u8,
}

impl Limb {
    /// Point, direction and radius at fraction `s` of the way along.
    fn at(&self, s: f32) -> (Vec3, Vec3, f32) {
        let n = (self.pts.len() - 1) as f32;
        let x = (s.clamp(0.0, 1.0) * n).min(n - 1e-4);
        let i = x as usize;
        let f = x - i as f32;
        let p = self.pts[i].lerp(self.pts[i + 1], f);
        let d = (self.pts[i + 1] - self.pts[i]).normalize();
        (p, d, self.rad[i] + (self.rad[i + 1] - self.rad[i]) * f)
    }
}

/// One leaf sprig or needle spray: a card from its stem outward.
struct Leaf {
    pos: Vec3,
    dir: Vec3,
    side: Vec3,
    size: f32,
    fold: f32,
}

struct Tree {
    kind: u32,
    limbs: Vec<Limb>,
    leaves: Vec<Leaf>,
    leaf_layer: u32,
    /// Crown normals: a cone about the trunk (spruce) or an ellipsoid.
    cone: bool,
}

/// Grows a limb from `p` along `d`, bending toward `pull` per metre and
/// wandering a little.
#[allow(clippy::too_many_arguments)]
fn grow(
    p: Vec3,
    d: Vec3,
    len: f32,
    r0: f32,
    r1: f32,
    segs: usize,
    pull: Vec3,
    wander: f32,
    rng: &mut Rng,
    level: u8,
) -> Limb {
    let step = len / segs as f32;
    let (mut p, mut d) = (p, d.normalize());
    let mut pts = vec![p];
    let mut rad = vec![r0];
    for i in 1..=segs {
        d = (d + pull * step + rng.unit() * wander * step.sqrt()).normalize();
        p += d * step;
        pts.push(p);
        let t = i as f32 / segs as f32;
        rad.push(r1 + (r0 - r1) * (1.0 - t).powf(1.2));
    }
    Limb { pts, rad, level }
}

/// A direction `angle` away from `d`, turned `az` around it.
fn spread(d: Vec3, angle: f32, az: f32) -> Vec3 {
    let a = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = d.cross(a).normalize();
    let v = d.cross(u);
    (d * angle.cos() + (u * az.cos() + v * az.sin()) * angle.sin()).normalize()
}

/// A leaf card at `p` pointing along `d`, its face turned to the sky and
/// rolled a little.
fn leaf(t: &mut Tree, rng: &mut Rng, p: Vec3, d: Vec3, size: f32, roll: f32) {
    let mut side = d.cross(Vec3::Y);
    if side.length_squared() < 1e-4 {
        side = Vec3::X;
    }
    let side = side.normalize();
    let up = side.cross(d);
    let a = rng.r(-roll, roll);
    t.leaves.push(Leaf {
        pos: p,
        dir: d,
        side: side * a.cos() + up * a.sin(),
        size,
        fold: rng.r(0.12, 0.32),
    });
}

/// Twigs along a branch, each with a few sprigs.
fn twigs(t: &mut Tree, rng: &mut Rng, br: &Limb, len: f32, per_m: f32, size: f32) {
    let n = (len * per_m) as usize + 1;
    for k in 0..n {
        let s = 0.3 + 0.7 * (k as f32 + rng.r(0.0, 0.9)) / n as f32;
        let (p, d, r) = br.at(s);
        let dir = spread(d, rng.r(30.0, 70.0).to_radians(), rng.r(0.0, TAU));
        let tl = rng.r(0.45, 1.0);
        let twig = grow(
            p,
            dir,
            tl,
            r.min(0.014) * 0.8,
            0.004,
            1,
            Vec3::Y * 0.2,
            0.2,
            rng,
            3,
        );
        for j in 0..3 {
            let s2 = 0.3 + 0.3 * j as f32 + rng.r(0.0, 0.15);
            let (lp, ld, _) = twig.at(s2);
            let d = (spread(ld, rng.r(15.0, 55.0).to_radians(), rng.r(0.0, TAU)) + Vec3::Y * 0.25)
                .normalize();
            let sz = size * rng.r(0.8, 1.15);
            leaf(t, rng, lp, d, sz, 0.7);
        }
        t.limbs.push(twig);
    }
}

/// A big limb with its branches and their twigs.
#[allow(clippy::too_many_arguments)]
fn scaffold(
    t: &mut Tree,
    rng: &mut Rng,
    p: Vec3,
    dir: Vec3,
    len: f32,
    r0: f32,
    pull: f32,
    size: f32,
) {
    let limb = grow(p, dir, len, r0, 0.03, 8, Vec3::Y * pull, 0.1, rng, 1);
    let nb = (len * 2.3) as usize;
    let mut az = rng.r(0.0, TAU);
    for b in 0..nb {
        let s = 0.2 + 0.8 * (b as f32 + rng.r(0.0, 0.8)) / nb as f32;
        let (bp, bd, br) = limb.at(s);
        az += 2.4;
        let d = spread(bd, rng.r(35.0, 65.0).to_radians(), az);
        let blen = rng.r(1.6, 3.0) * (1.2 - 0.55 * s);
        let branch = grow(bp, d, blen, br * 0.6, 0.01, 4, Vec3::Y * 0.08, 0.25, rng, 2);
        twigs(t, rng, &branch, blen, 3.0, size);
        t.limbs.push(branch);
    }
    let (tp, td, _) = limb.at(1.0);
    for _ in 0..3 {
        let d = spread(td, rng.r(10.0, 50.0).to_radians(), rng.r(0.0, TAU));
        leaf(t, rng, tp, (d + Vec3::Y * 0.2).normalize(), size, 0.7);
    }
    t.limbs.push(limb);
}

/// A spreading oak: a short trunk that forks into big limbs, about 12 m.
fn oak() -> Tree {
    let mut rng = Rng(0x0a4c_5eed_1234_5678);
    let mut t = Tree {
        kind: 0,
        limbs: Vec::new(),
        leaves: Vec::new(),
        leaf_layer: LEAVES,
        cone: false,
    };
    let trunk = grow(
        Vec3::new(0.0, -0.6, 0.0),
        Vec3::new(0.04, 1.0, -0.03),
        5.4,
        0.4,
        0.25,
        9,
        Vec3::ZERO,
        0.03,
        &mut rng,
        0,
    );
    let mut az = rng.r(0.0, TAU);
    for _ in 0..3 {
        let (p, d, r) = trunk.at(rng.r(0.5, 0.8));
        az += 2.4;
        let dir = spread(d, rng.r(58.0, 72.0).to_radians(), az);
        let len = rng.r(5.0, 6.2);
        scaffold(&mut t, &mut rng, p, dir, len, r * 0.55, 0.04, 0.82);
    }
    let (tp, td, tr) = trunk.at(1.0);
    for k in 0..4 {
        let a = az + k as f32 * TAU / 4.0 + rng.r(-0.4, 0.4);
        let dir = spread(td, rng.r(24.0, 42.0).to_radians(), a);
        let len = rng.r(5.6, 7.0);
        scaffold(&mut t, &mut rng, tp, dir, len, tr * 0.72, 0.02, 0.82);
    }
    t.limbs.push(trunk);
    t
}

/// A tall broadleaf with an oval crown (beech or lime), about 14 m.
fn broadleaf() -> Tree {
    let mut rng = Rng(0x0b3e_ec41_9abc_def0);
    let mut t = Tree {
        kind: 1,
        limbs: Vec::new(),
        leaves: Vec::new(),
        leaf_layer: LEAVES,
        cone: false,
    };
    let trunk = grow(
        Vec3::new(0.0, -0.6, 0.0),
        Vec3::new(-0.02, 1.0, 0.03),
        13.6,
        0.33,
        0.04,
        14,
        Vec3::ZERO,
        0.025,
        &mut rng,
        0,
    );
    let n = 17;
    let mut az = rng.r(0.0, TAU);
    for k in 0..n {
        let s = 0.24 + 0.7 * (k as f32 + rng.r(0.0, 0.7)) / n as f32;
        let (p, d, r) = trunk.at(s);
        let tt = (s - 0.24) / 0.7;
        let shape = (PI * (0.12 + 0.88 * tt)).sin().max(0.0).powf(0.7);
        let len = (1.1 + 4.0 * shape) * rng.r(0.85, 1.1);
        az += 2.39996;
        let dir = spread(d, (62.0 - 28.0 * tt + rng.r(-6.0, 6.0)).to_radians(), az);
        scaffold(&mut t, &mut rng, p, dir, len, r * 0.5, 0.05, 0.72);
    }
    let (tp, td, _) = trunk.at(1.0);
    for _ in 0..6 {
        let d = spread(td, rng.r(10.0, 50.0).to_radians(), rng.r(0.0, TAU));
        leaf(&mut t, &mut rng, tp, d, 0.72, 0.7);
    }
    t.limbs.push(trunk);
    t
}

/// A spruce branch's needles: sprays along it, tilted every way so the
/// branch is thick from the side too, and a curtain hanging beneath.
fn sprays(t: &mut Tree, rng: &mut Rng, br: &Limb, len: f32, rel: f32) {
    let size = (len * 0.8).clamp(0.45, 1.3);
    let ns = ((len - 0.25 * size) / (0.42 * size)).ceil().max(1.0) as usize;
    let side = |d: Vec3| d.cross(Vec3::Y).normalize_or(Vec3::X);
    for j in 0..ns {
        let s = (j as f32 / ns as f32).min(0.85);
        let (sp, sd, _) = br.at(s);
        for layer in 0..2 {
            let turn = if layer == 0 {
                rng.r(-0.3, 0.3)
            } else {
                rng.r(0.35, 0.9) * if rng.f() < 0.5 { -1.0 } else { 1.0 }
            };
            let (c, sn) = (turn.cos(), turn.sin());
            let d = Vec3::new(
                sd.x * c - sd.z * sn,
                sd.y * 0.5 + rng.r(-0.05, 0.2),
                sd.x * sn + sd.z * c,
            )
            .normalize();
            let sz = size * rng.r(0.8, 1.1);
            let off = Vec3::Y * if layer == 0 { 0.03 } else { -0.07 };
            leaf(t, rng, sp + off, d, sz, 0.75);
        }
        if rel > 0.12 && rng.f() < 0.8 {
            let d = (sd * rng.r(0.25, 0.6) - Vec3::Y).normalize();
            let a = rng.r(-0.5, 0.5);
            let sd2 = side(sd);
            let nrm = sd2.cross(d);
            t.leaves.push(Leaf {
                pos: sp - Vec3::Y * 0.04,
                dir: d,
                side: sd2 * a.cos() + nrm * a.sin(),
                size: size * rng.r(0.6, 0.85),
                fold: rng.r(0.1, 0.3),
            });
        }
    }
}

/// A spruce: whorls of level branches that droop, then turn up at the
/// tips, getting shorter toward the top; about 17 m.
fn spruce() -> Tree {
    let mut rng = Rng(0x05b2_0ce0_1357_9bdf);
    let mut t = Tree {
        kind: 2,
        limbs: Vec::new(),
        leaves: Vec::new(),
        leaf_layer: NEEDLES,
        cone: true,
    };
    let h = 17.0;
    let trunk = grow(
        Vec3::new(0.0, -0.6, 0.0),
        Vec3::Y,
        h + 0.6,
        0.32,
        0.015,
        18,
        Vec3::ZERO,
        0.01,
        &mut rng,
        0,
    );
    let mut y = 1.4;
    let mut az = rng.r(0.0, TAU);
    while y < h - 0.5 {
        let rel = (h - y) / (h - 1.4);
        // A whorl, then a couple of shorter branches before the next.
        let whorl = 4 + (rng.f() * 2.0) as usize;
        az += 0.9;
        for w in 0..whorl + 2 {
            let inter = w >= whorl;
            let yy = if inter { y + rng.r(0.12, 0.3) } else { y };
            let (p, _, r) = trunk.at((yy + 0.6) / (h + 0.6));
            let a = if inter {
                rng.r(0.0, TAU)
            } else {
                az + w as f32 * TAU / whorl as f32 + rng.r(-0.3, 0.3)
            };
            let mut len = (0.35 + 3.2 * rel.powf(0.95)) * rng.r(0.8, 1.15);
            if inter {
                len *= rng.r(0.45, 0.7);
            }
            // Down at the bottom, near level at the top.
            let down = (6.0 + 18.0 * rel + rng.r(-5.0, 5.0)).to_radians();
            let dir = Vec3::new(a.cos() * down.cos(), -down.sin(), a.sin() * down.cos());
            let br = grow(
                p,
                dir,
                len,
                (r * 0.5).min(0.06),
                0.008,
                4,
                Vec3::Y * 0.14,
                0.1,
                &mut rng,
                1,
            );
            sprays(&mut t, &mut rng, &br, len, rel);
            t.limbs.push(br);
        }
        y += rng.r(0.38, 0.52);
    }
    // The leader.
    let (tp, _, _) = trunk.at(1.0);
    for k in 0..5 {
        let a = k as f32 * TAU / 5.0;
        let d = Vec3::new(a.cos() * 0.35, 1.0, a.sin() * 0.35).normalize();
        leaf(&mut t, &mut rng, tp - Vec3::Y * 0.9, d, 0.9, 0.3);
    }
    t.limbs.push(trunk);
    t
}

// ------------------------------------------------------------------ meshes

struct Build {
    v: Vec<MeshVertex>,
    i: Vec<u32>,
}

impl Build {
    fn push(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], mat: u32) -> u32 {
        self.v.push(MeshVertex {
            pos: p.into(),
            normal: n.into(),
            uv,
            mat,
        });
        self.v.len() as u32 - 1
    }
}

/// A tapered tube along a limb, every `step`-th point, with `sides` sides.
fn tube(b: &mut Build, limb: &Limb, sides: u32, step: usize, mat: u32) {
    let mut idx: Vec<usize> = (0..limb.pts.len()).step_by(step).collect();
    if *idx.last().unwrap() != limb.pts.len() - 1 {
        idx.push(limb.pts.len() - 1);
    }
    let tangent = |i: usize| -> Vec3 {
        let a = limb.pts[i.saturating_sub(1)];
        let c = limb.pts[(i + 1).min(limb.pts.len() - 1)];
        (c - a).normalize()
    };
    let d0 = tangent(0);
    let mut u = d0
        .cross(if d0.y.abs() < 0.9 { Vec3::Y } else { Vec3::X })
        .normalize();
    // Bark texture across about 0.8 m on thick limbs, once round on thin ones.
    let circ0 = TAU * limb.rad[0];
    let urep = (circ0 / 0.8).round().max(1.0);
    let mut v_acc = 0.0;
    let first = b.v.len() as u32;
    for (k, &i) in idx.iter().enumerate() {
        let d = tangent(i);
        u = (u - d * u.dot(d)).normalize();
        let w = d.cross(u);
        if k > 0 {
            let seg = limb.pts[i].distance(limb.pts[idx[k - 1]]);
            let circ = TAU * limb.rad[i].max(0.004);
            v_acc += seg * urep / circ.max(0.05);
        }
        let p = limb.pts[i];
        for s in 0..=sides {
            let a = s as f32 / sides as f32 * TAU;
            let radial = u * a.cos() + w * a.sin();
            let mut r = limb.rad[i];
            if limb.level == 0 {
                // Roots: the trunk flares into lobes where it meets the ground.
                let y = (p.y + 0.6).max(0.0);
                r *= 1.0 + 0.7 * (-y / 0.45).exp() * (0.7 + 0.3 * (5.0 * a + 0.7).cos());
            }
            b.push(
                p + radial * r,
                radial,
                [s as f32 / sides as f32 * urep, v_acc],
                mat,
            );
        }
    }
    let ring = sides + 1;
    for k in 0..idx.len() as u32 - 1 {
        for s in 0..sides {
            let a = first + k * ring + s;
            b.i.extend_from_slice(&[a, a + ring, a + 1, a + 1, a + ring, a + ring + 1]);
        }
    }
}

/// A leaf card, folded along its stem for some depth (4 triangles), or flat
/// (2) for the lighter tree.
fn card(b: &mut Build, l: &Leaf, size_k: f32, mat: u32, flat: bool) {
    let s = l.size * size_k;
    let up = l.side.cross(l.dir);
    let first = b.v.len() as u32;
    let us: &[f32] = if flat { &[0.0, 1.0] } else { &[0.0, 0.5, 1.0] };
    for v in [0.0f32, 1.0] {
        for &u in us {
            let x = (u - 0.5) * s;
            let y = (0.975 - v) * s;
            let z = -(x.abs() / s) * l.fold * s;
            let p = l.pos + l.side * x + l.dir * y + up * z;
            b.push(p, up, [u, v], mat);
        }
    }
    let tris: &[(u32, u32, u32)] = if flat {
        &[(0, 2, 1), (1, 2, 3)]
    } else {
        &[(0, 3, 1), (1, 3, 4), (1, 4, 2), (2, 4, 5)]
    };
    for &(a, c, d) in tris {
        b.i.extend_from_slice(&[first + a, first + c, first + d]);
    }
}

/// The crown's own shape, for leaf normals: centre and half extents.
struct Crown {
    c: Vec3,
    r: Vec3,
    cone: bool,
}

impl Crown {
    fn of(t: &Tree) -> Crown {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for l in &t.leaves {
            let p = l.pos + l.dir * l.size * 0.5;
            lo = lo.min(p);
            hi = hi.max(p);
        }
        Crown {
            c: (lo + hi) * 0.5,
            r: ((hi - lo) * 0.5).max(Vec3::splat(0.5)),
            cone: t.cone,
        }
    }
    fn normal(&self, p: Vec3) -> Vec3 {
        if self.cone {
            let rad = Vec2::new(p.x, p.z);
            let rl = rad.length().max(0.05);
            let slope = self.r.x / (self.r.y * 2.0);
            Vec3::new(rad.x / rl, slope + 0.25, rad.y / rl).normalize()
        } else {
            ((p - self.c) / (self.r * self.r)).normalize_or(Vec3::Y)
        }
    }
}

/// Leaf area per cubic metre, on a grid over the tree, for the baked shade.
struct Density {
    lo: Vec3,
    cell: f32,
    n: [usize; 3],
    d: Vec<f32>,
}

impl Density {
    fn of(t: &Tree) -> Density {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for l in &t.leaves {
            lo = lo.min(l.pos - l.size);
            hi = hi.max(l.pos + l.size);
        }
        for limb in &t.limbs {
            for p in &limb.pts {
                lo = lo.min(*p - 1.0);
                hi = hi.max(*p + 1.0);
            }
        }
        let cell = (hi - lo).max_element() / 40.0;
        let n = ((hi - lo) / cell).ceil().as_uvec3() + 1;
        let n = [n.x as usize, n.y as usize, n.z as usize];
        let mut d = vec![0.0f32; n[0] * n[1] * n[2]];
        let vol = cell * cell * cell;
        for l in &t.leaves {
            // A card's area over the cells along it (about half is leaf).
            for k in 0..3 {
                let p = l.pos + l.dir * l.size * (0.25 + 0.3 * k as f32);
                let q = ((p - lo) / cell).as_uvec3();
                let i = (q.z as usize * n[1] + q.y as usize) * n[0] + q.x as usize;
                d[i] += l.size * l.size * 0.5 / 3.0 / vol;
            }
        }
        // One box blur, so the shade is smooth.
        let mut out = d.clone();
        for z in 1..n[2] - 1 {
            for y in 1..n[1] - 1 {
                for x in 1..n[0] - 1 {
                    let mut s = 0.0;
                    for dz in 0..3 {
                        for dy in 0..3 {
                            for dx in 0..3 {
                                s += d[((z + dz - 1) * n[1] + y + dy - 1) * n[0] + x + dx - 1];
                            }
                        }
                    }
                    out[(z * n[1] + y) * n[0] + x] = s / 27.0;
                }
            }
        }
        Density {
            lo,
            cell,
            n,
            d: out,
        }
    }

    /// Light from the sky reaching `p` with normal `nrm`, 0..1.
    fn sky(&self, p: Vec3, nrm: Vec3, dirs: &[Vec3]) -> f32 {
        let (mut sum, mut wsum) = (0.0, 0.0);
        for &dir in dirs {
            let w = (0.25 + dir.y) * (0.35 + 0.65 * dir.dot(nrm).max(0.0));
            let mut q = p + dir * self.cell;
            let mut tau = 0.0;
            loop {
                let g = (q - self.lo) / self.cell;
                if g.min_element() < 0.0
                    || g.x >= self.n[0] as f32
                    || g.y >= self.n[1] as f32
                    || g.z >= self.n[2] as f32
                {
                    break;
                }
                let i = (g.z as usize * self.n[1] + g.y as usize) * self.n[0] + g.x as usize;
                tau += self.d[i] * 0.5 * self.cell;
                q += dir * self.cell;
            }
            sum += w * (-tau).exp();
            wsum += w;
        }
        sum / wsum
    }
}

/// Directions over the sky for the baked shade.
fn sky_dirs() -> Vec<Vec3> {
    let mut out = vec![Vec3::Y];
    for (el, n) in [(12.0f32, 6), (40.0, 6), (68.0, 4)] {
        let e = el.to_radians();
        for k in 0..n {
            let a = (k as f32 + el / 30.0) / n as f32 * TAU;
            out.push(Vec3::new(a.cos() * e.cos(), e.sin(), a.sin() * e.cos()));
        }
    }
    out
}

/// The full tree (`lod` 0) or the lighter one (1), shade baked in.
fn mesh(t: &Tree, lod: u32, crown: &Crown, dens: &Density, dirs: &[Vec3]) -> Mesh {
    let mut b = Build {
        v: Vec::new(),
        i: Vec::new(),
    };
    let species = t.kind << SPECIES_SHIFT;
    for limb in &t.limbs {
        let conifer = t.leaf_layer == NEEDLES;
        let (sides, step) = match (lod, limb.level) {
            (0, 0) => (12, 1),
            (0, 1) if conifer => (4, 2),
            (0, 1) => (7, 1),
            (0, 2) => (4, 2),
            (0, _) => (3, 1),
            (_, 0) => (6, 2),
            (_, 1) if conifer => continue,
            (_, 1) => (4, 2),
            _ => continue,
        };
        tube(&mut b, limb, sides, step, BARK | BAKED | species);
    }
    let leaf_mat = t.leaf_layer | ALPHA | FOLIAGE | BAKED | species;
    // The lighter tree keeps every k-th card, larger, for the same cover.
    let k = if lod == 0 {
        1
    } else {
        t.leaves.len().div_ceil(600).max(1)
    };
    let mut rng = Rng(0x51ce_d0c5 + t.kind as u64);
    for l in &t.leaves {
        if k > 1 && rng.f() * k as f32 >= 1.0 {
            continue;
        }
        card(&mut b, l, (k as f32).sqrt().min(2.0), leaf_mat, lod > 0);
    }
    // Bake: leaf normals lean to the crown's, and every vertex its shade.
    for v in &mut b.v {
        let p = Vec3::from(v.pos);
        let mut n = Vec3::from(v.normal);
        if v.mat & FOLIAGE != 0 {
            let cn = crown.normal(p);
            if n.dot(cn) < 0.0 {
                n = -n;
            }
            n = (n * 0.3 + cn * 0.7).normalize();
            v.normal = n.into();
        }
        let ao = dens.sky(p, n, dirs).powf(0.8);
        v.mat |= ((ao * 255.0).round() as u32) << AO_SHIFT;
    }
    finish(b.v, b.i)
}

// ------------------------------------------------------------------ cards

fn texel(m: &Mipped, level: usize, u: f32, v: f32) -> [u8; 4] {
    let level = level.min(m.levels.len() - 1);
    let size = (TEX >> level).max(1) as i32;
    let x = ((u.rem_euclid(1.0) * size as f32) as i32).clamp(0, size - 1);
    let y = ((v.rem_euclid(1.0) * size as f32) as i32).clamp(0, size - 1);
    let i = ((y * size + x) * 4) as usize;
    let l = &m.levels[level];
    [l[i], l[i + 1], l[i + 2], l[i + 3]]
}

/// Paints the full tree, seen from the side, into a card: albedo with alpha,
/// and the card-space normal with the baked shade in alpha. Returns the
/// card's mesh as well.
fn bake_card(full: &Mesh, kind: u32, tex: &Textures) -> (Mesh, RgbaImage, RgbaImage) {
    let mut xm: f32 = 0.0;
    let mut ytop: f32 = 0.0;
    for v in &full.vertices {
        xm = xm.max(v.pos[0].abs());
        ytop = ytop.max(v.pos[1]);
    }
    let (x0, x1, y0, y1) = (-xm * 1.01, xm * 1.01, -0.3, ytop + 0.05);
    const N: usize = 2048;
    let mut zbuf = vec![f32::MIN; N * N];
    let mut col = vec![[0u8; 4]; N * N];
    let mut nrm = vec![[0u8; 4]; N * N];
    let sx = |p: [f32; 3]| -> Vec2 {
        Vec2::new(
            (p[0] - x0) / (x1 - x0) * N as f32,
            (y1 - p[1]) / (y1 - y0) * N as f32,
        )
    };
    for tri in full.indices.chunks(3) {
        let vs = [
            &full.vertices[tri[0] as usize],
            &full.vertices[tri[1] as usize],
            &full.vertices[tri[2] as usize],
        ];
        let s = [sx(vs[0].pos), sx(vs[1].pos), sx(vs[2].pos)];
        let area = (s[1] - s[0]).perp_dot(s[2] - s[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let layer = vs[0].mat & 255;
        let m = match layer {
            BARK => &tex.bark,
            NEEDLES => &tex.needles,
            _ => &tex.leaves,
        };
        let uv = [
            Vec2::from(vs[0].uv),
            Vec2::from(vs[1].uv),
            Vec2::from(vs[2].uv),
        ];
        let uv_area = ((uv[1] - uv[0]).perp_dot(uv[2] - uv[0]) * (TEX * TEX) as f32).abs();
        let level = (0.5 * (uv_area / area.abs()).max(1.0).log2()).round() as usize;
        let lo = s[0].min(s[1]).min(s[2]).floor().max(Vec2::ZERO);
        let hi = s[0]
            .max(s[1])
            .max(s[2])
            .ceil()
            .min(Vec2::splat(N as f32 - 1.0));
        let tint = if layer == BARK {
            BARK_TINT[kind as usize]
        } else {
            [1.0; 3]
        };
        for py in lo.y as usize..=hi.y as usize {
            for px in lo.x as usize..=hi.x as usize {
                let q = Vec2::new(px as f32 + 0.5, py as f32 + 0.5);
                let w0 = (s[1] - q).perp_dot(s[2] - q) / area;
                let w1 = (s[2] - q).perp_dot(s[0] - q) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * vs[0].pos[2] + w1 * vs[1].pos[2] + w2 * vs[2].pos[2];
                let i = py * N + px;
                if z <= zbuf[i] {
                    continue;
                }
                let t = uv[0] * w0 + uv[1] * w1 + uv[2] * w2;
                let c = texel(m, level, t.x, t.y);
                if layer != BARK && c[3] < 128 {
                    continue;
                }
                zbuf[i] = z;
                col[i] = [
                    (c[0] as f32 * tint[0]) as u8,
                    (c[1] as f32 * tint[1]) as u8,
                    (c[2] as f32 * tint[2]) as u8,
                    255,
                ];
                let n = (Vec3::from(vs[0].normal) * w0
                    + Vec3::from(vs[1].normal) * w1
                    + Vec3::from(vs[2].normal) * w2)
                    .normalize_or(Vec3::Z);
                let ao = (w0 * (vs[0].mat >> AO_SHIFT) as f32
                    + w1 * (vs[1].mat >> AO_SHIFT) as f32
                    + w2 * (vs[2].mat >> AO_SHIFT) as f32) as u8;
                let e = n * 0.5 + 0.5;
                nrm[i] = [
                    (e.x * 255.0) as u8,
                    (e.y * 255.0) as u8,
                    (e.z * 255.0) as u8,
                    ao,
                ];
            }
        }
    }
    // Down to the layer size, averaging only the covered samples.
    let h = N / 2;
    let mut albedo = RgbaImage::new(h as u32, h as u32);
    let mut normal = RgbaImage::from_pixel(h as u32, h as u32, image::Rgba([128, 128, 255, 170]));
    for y in 0..h {
        for x in 0..h {
            let mut a = [0u32; 4];
            let mut nn = [0u32; 4];
            let mut cnt = 0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (y * 2 + dy) * N + x * 2 + dx;
                if col[i][3] > 0 {
                    cnt += 1;
                    for k in 0..3 {
                        a[k] += col[i][k] as u32;
                    }
                    for k in 0..4 {
                        nn[k] += nrm[i][k] as u32;
                    }
                }
            }
            if let Some(c) = std::num::NonZeroU32::new(cnt) {
                albedo.put_pixel(
                    x as u32,
                    y as u32,
                    image::Rgba([
                        (a[0] / c) as u8,
                        (a[1] / c) as u8,
                        (a[2] / c) as u8,
                        (cnt * 255 / 4) as u8,
                    ]),
                );
                normal.put_pixel(x as u32, y as u32, image::Rgba(nn.map(|v| (v / cnt) as u8)));
            }
        }
    }
    let mat = (CARD_LAYER + kind) | ALPHA | FOLIAGE | CARD;
    let mut b = Build {
        v: Vec::new(),
        i: vec![0, 1, 2, 0, 2, 3],
    };
    for (x, y, u, v) in [
        (x0, y0, 0.0, 1.0),
        (x1, y0, 1.0, 1.0),
        (x1, y1, 1.0, 0.0),
        (x0, y1, 0.0, 0.0),
    ] {
        b.push(Vec3::new(x, y, 0.0), Vec3::Z, [u, v], mat);
    }
    (finish(b.v, b.i), albedo, normal)
}

// --------------------------------------------------------------- textures

/// The oak sprig turned so its stem is at the bottom middle and the sprig
/// points straight up, so a card folds along it.
fn upright_sprig(src: &RgbaImage) -> RgbaImage {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let mut pts = Vec::new();
    for (x, y, p) in src.enumerate_pixels() {
        if p[3] > 128 {
            pts.push(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
        }
    }
    let c = pts.iter().fold(Vec2::ZERO, |a, p| a + *p) / pts.len() as f32;
    let stem = *pts
        .iter()
        .max_by(|a, b| a.distance(c).total_cmp(&b.distance(c)))
        .unwrap();
    let axis = (c - stem).normalize();
    let across = Vec2::new(-axis.y, axis.x);
    let (mut along, mut wide) = (0.0f32, 0.0f32);
    for p in &pts {
        along = along.max((*p - stem).dot(axis));
        wide = wide.max((*p - stem).dot(across).abs());
    }
    let n = TEX as f32;
    let scale = (0.96 * n / along).min(0.485 * n / wide);
    let stem_out = Vec2::new(0.5 * n, 0.975 * n);
    RgbaImage::from_fn(TEX, TEX, |x, y| {
        let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - stem_out;
        // Output up (-y) is the sprig's axis; output x is across.
        let a = (-q.y) / scale;
        let b = q.x / scale;
        let s = stem + axis * a + across * b;
        let (sx, sy) = (s.x - 0.5, s.y - 0.5);
        if sx < 0.0 || sy < 0.0 || sx >= w - 1.0 || sy >= h - 1.0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        let (ix, iy) = (sx as u32, sy as u32);
        let (fx, fy) = (sx.fract(), sy.fract());
        let mut out = [0.0f32; 4];
        for (dx, dy, wt) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let p = src.get_pixel(ix + dx, iy + dy);
            for k in 0..4 {
                out[k] += p[k] as f32 * wt;
            }
        }
        image::Rgba(out.map(|v| v.round() as u8))
    })
}

/// A spruce spray: a stem with side shoots, all thick with short needles,
/// the new growth at the tips lighter.
fn needle_spray() -> RgbaImage {
    const N: usize = 2048;
    let mut px = vec![[0u8; 4]; N * N];
    let mut rng = Rng(0x0dee_d1e5_2468_ace0);
    let mut paint = |a: Vec2, b: Vec2, w: f32, c: [u8; 3]| {
        let (a, b) = (a * N as f32, b * N as f32);
        let w = w * N as f32;
        let lo = (a.min(b) - w).floor().max(Vec2::ZERO);
        let hi = (a.max(b) + w).ceil().min(Vec2::splat(N as f32 - 1.0));
        let ab = b - a;
        let l2 = ab.length_squared().max(1e-6);
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((q - a).dot(ab) / l2).clamp(0.0, 1.0);
                // Needles taper to a point.
                let r = w * (1.0 - 0.6 * t);
                if q.distance(a + ab * t) < r {
                    px[y * N + x] = [c[0], c[1], c[2], 255];
                }
            }
        }
    };
    let base = Vec2::new(0.5, 0.975);
    let tip = Vec2::new(0.5, 0.03);
    let rot =
        |d: Vec2, a: f32| Vec2::new(d.x * a.cos() - d.y * a.sin(), d.x * a.sin() + d.y * a.cos());
    let inside = |e: Vec2| Vec2::new(e.x.clamp(0.04, 0.96), e.y.clamp(0.03, 0.97));
    // (start, end, is the newest growth)
    let mut shoots = vec![(base, tip)];
    for i in 0..14 {
        let t = 0.05 + i as f32 * 0.062;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let p = base.lerp(tip, t);
        let ang = rng.r(42.0f32, 56.0).to_radians();
        let len = 0.5 * (1.0 - t * 0.8) * rng.r(0.85, 1.05);
        let d = Vec2::new(side * ang.sin(), -ang.cos());
        let e = inside(p + d * len);
        shoots.push((p, e));
        // Short shoots off each side shoot.
        let n = (len / 0.07) as usize;
        for k in 0..n {
            let s = 0.2 + 0.75 * k as f32 / n.max(1) as f32;
            let q = p.lerp(e, s);
            let sd = if k % 2 == 0 { 1.0 } else { -1.0 };
            let d2 = rot((e - p).normalize(), sd * rng.r(0.6, 0.95));
            let l2 = len * (1.0 - s) * rng.r(0.3, 0.5) + 0.02;
            shoots.push((q, inside(q + d2 * l2)));
        }
    }
    for (a, b) in &shoots {
        paint(*a, *b, 0.0026, [92, 70, 50]);
    }
    let dark = Vec3::new(28.0, 50.0, 32.0);
    let fresh = Vec3::new(80.0, 116.0, 54.0);
    for (a, b) in &shoots {
        let ab = *b - *a;
        let len = ab.length();
        if len < 1e-4 {
            continue;
        }
        let d = ab / len;
        let steps = (len / 0.0036) as usize + 1;
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            let p = *a + ab * t;
            for side in [-1.0f32, 1.0, 0.0, 0.0] {
                let ang = if side == 0.0 {
                    rng.r(-0.6, 0.6)
                } else {
                    side * rng.r(40.0f32, 85.0).to_radians()
                };
                let nd = rot(d, ang);
                let nl = 0.04 * rng.r(0.7, 1.15) * (0.6 + 0.4 * (1.0 - t * 0.5));
                // The tips of the shoots are this year's lighter growth.
                let c = dark.lerp(fresh, ((t - 0.6) / 0.4).clamp(0.0, 1.0) * rng.r(0.6, 1.0))
                    * rng.r(0.8, 1.15);
                paint(
                    p,
                    p + nd * nl,
                    0.0023,
                    [
                        c.x.min(255.0) as u8,
                        c.y.min(255.0) as u8,
                        c.z.min(255.0) as u8,
                    ],
                );
            }
        }
    }
    let h = N / 2;
    RgbaImage::from_fn(h as u32, h as u32, |x, y| {
        let (mut a, mut cnt) = ([0u32; 3], 0u32);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = px[(y as usize * 2 + dy) * N + x as usize * 2 + dx];
            if p[3] > 0 {
                cnt += 1;
                for k in 0..3 {
                    a[k] += p[k] as u32;
                }
            }
        }
        if cnt == 0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        image::Rgba([
            (a[0] / cnt) as u8,
            (a[1] / cnt) as u8,
            (a[2] / cnt) as u8,
            (cnt * 255 / 4) as u8,
        ])
    })
}

// ------------------------------------------------------------ undergrowth

pub const FERN: u32 = 9;

/// A shrub (hazel or hawthorn): a few stems from the ground, leafy all over,
/// about 2 m.
fn bush() -> Tree {
    let mut rng = Rng(0x0b05_4b05_1111_2222);
    let mut t = Tree {
        kind: 0,
        limbs: Vec::new(),
        leaves: Vec::new(),
        leaf_layer: LEAVES,
        cone: false,
    };
    let stems = 7;
    for k in 0..stems {
        let az = k as f32 / stems as f32 * TAU + rng.r(-0.3, 0.3);
        let p = Vec3::new(az.cos() * 0.15, -0.2, az.sin() * 0.15);
        let dir = spread(Vec3::Y, rng.r(15.0, 48.0).to_radians(), az);
        let len = rng.r(1.4, 2.2);
        let stem = grow(
            p,
            dir,
            len,
            0.035,
            0.006,
            5,
            Vec3::Y * 0.02,
            0.25,
            &mut rng,
            1,
        );
        let nb = 5;
        for b in 0..nb {
            let s = 0.3 + 0.7 * (b as f32 + rng.r(0.0, 0.8)) / nb as f32;
            let (bp, bd, br) = stem.at(s);
            let d = spread(bd, rng.r(35.0, 70.0).to_radians(), rng.r(0.0, TAU));
            let blen = rng.r(0.45, 0.9) * (1.2 - 0.5 * s);
            let shoot = grow(
                bp,
                d,
                blen,
                br * 0.7,
                0.004,
                2,
                Vec3::Y * 0.1,
                0.3,
                &mut rng,
                2,
            );
            for j in 0..4 {
                let (lp, ld, _) = shoot.at(0.2 + 0.27 * j as f32);
                let d = (spread(ld, rng.r(15.0, 60.0).to_radians(), rng.r(0.0, TAU))
                    + Vec3::Y * 0.3)
                    .normalize();
                let sz = rng.r(0.4, 0.55);
                leaf(&mut t, &mut rng, lp, d, sz, 0.8);
            }
            t.limbs.push(shoot);
        }
        let (tp, td, _) = stem.at(1.0);
        for _ in 0..4 {
            let d = spread(td, rng.r(10.0, 60.0).to_radians(), rng.r(0.0, TAU));
            leaf(&mut t, &mut rng, tp, d, 0.5, 0.8);
        }
        t.limbs.push(stem);
    }
    t
}

/// A fern: fronds rising from the middle and arching over, `n` of them.
fn fern(n: usize, segs: usize) -> Mesh {
    let mut rng = Rng(0x0fe2_0fe2_3333_4444);
    let mut b = Build {
        v: Vec::new(),
        i: Vec::new(),
    };
    for k in 0..n {
        let az = k as f32 / n as f32 * TAU + rng.r(-0.25, 0.25);
        let len = rng.r(0.75, 1.15);
        let w = len * 0.5;
        let e0 = rng.r(55.0f32, 78.0).to_radians();
        let arch = rng.r(70.0f32, 110.0).to_radians();
        let out = Vec3::new(az.cos(), 0.0, az.sin());
        let side = Vec3::new(-az.sin(), 0.0, az.cos());
        let mut p = Vec3::new(0.0, 0.02, 0.0) + out * 0.04;
        let first = b.v.len() as u32;
        for s in 0..=segs {
            let f = s as f32 / segs as f32;
            let e = e0 - arch * f;
            let d = out * e.cos() + Vec3::Y * e.sin();
            if s > 0 {
                p += d * (len / segs as f32);
            }
            let up = side.cross(d).normalize();
            // Shade: dark at the heart of the plant, light at the tips.
            let ao = ((0.35 + 0.65 * f) * 255.0) as u32;
            let n = (up + Vec3::Y * 0.6).normalize();
            let mat = FERN | ALPHA | FOLIAGE | BAKED | (ao << AO_SHIFT);
            // A slight V across the frond.
            let dip = -up * w * 0.12;
            b.push(p - side * w * 0.5 + dip, n, [0.0, 1.0 - f], mat);
            b.push(p, n, [0.5, 1.0 - f], mat);
            b.push(p + side * w * 0.5 + dip, n, [1.0, 1.0 - f], mat);
        }
        for s in 0..segs as u32 {
            let a = first + s * 3;
            for c in 0..2 {
                b.i.extend_from_slice(&[
                    a + c,
                    a + c + 3,
                    a + c + 1,
                    a + c + 1,
                    a + c + 3,
                    a + c + 4,
                ]);
            }
        }
    }
    finish(b.v, b.i)
}

fn hash3(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 13;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    h as f32 / u32::MAX as f32
}

fn vnoise3(p: Vec3, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let mut acc = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = (if dx == 1 { u.x } else { 1.0 - u.x })
                    * (if dy == 1 { u.y } else { 1.0 - u.y })
                    * (if dz == 1 { u.z } else { 1.0 - u.z });
                acc += w * hash3(x + dx, y + dy, z + dz, seed);
            }
        }
    }
    acc
}

/// A boulder: a lumpy, flattened ball, sunk a little into the ground.
fn rock(subdiv: u32) -> Mesh {
    // Icosphere.
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut pts: Vec<Vec3> = [
        (-1.0, t, 0.0),
        (1.0, t, 0.0),
        (-1.0, -t, 0.0),
        (1.0, -t, 0.0),
        (0.0, -1.0, t),
        (0.0, 1.0, t),
        (0.0, -1.0, -t),
        (0.0, 1.0, -t),
        (t, 0.0, -1.0),
        (t, 0.0, 1.0),
        (-t, 0.0, -1.0),
        (-t, 0.0, 1.0),
    ]
    .iter()
    .map(|&(x, y, z)| Vec3::new(x, y, z).normalize())
    .collect();
    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..subdiv {
        let mut mids = std::collections::HashMap::new();
        let mut mid = |a: u32, b: u32, pts: &mut Vec<Vec3>| -> u32 {
            let key = (a.min(b), a.max(b));
            *mids.entry(key).or_insert_with(|| {
                pts.push(((pts[a as usize] + pts[b as usize]) * 0.5).normalize());
                pts.len() as u32 - 1
            })
        };
        let mut next = Vec::new();
        for [a, b, c] in tris {
            let ab = mid(a, b, &mut pts);
            let bc = mid(b, c, &mut pts);
            let ca = mid(c, a, &mut pts);
            next.extend_from_slice(&[[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        tris = next;
    }
    // Split faces: the sphere cut by a dozen planes, so it breaks into flat
    // facets and sharp edges like a weathered block, then rounded a little
    // and roughened.
    let mut rng = Rng(0x0b01_d3e5_7a11_0c4b);
    let cuts: Vec<(Vec3, f32)> = (0..13)
        .map(|i| {
            let n = if i == 0 {
                Vec3::Y
            } else {
                let y = rng.r(-0.55, 0.9);
                let a = rng.r(0.0, TAU);
                Vec3::new(
                    a.cos() * (1.0 - y * y).sqrt(),
                    y,
                    a.sin() * (1.0 - y * y).sqrt(),
                )
            };
            (n, if i == 0 { 0.62 } else { rng.r(0.6, 0.84) })
        })
        .collect();
    let pos: Vec<Vec3> = pts
        .iter()
        .map(|&v| {
            let r = 1.0 + 0.12 * (vnoise3(v * 1.6, 1) - 0.5) * 2.0;
            let mut p = v * r;
            for (n, d) in &cuts {
                let over = p.dot(*n) - d;
                if over > 0.0 {
                    // Leave a little of the bulge: worn edges, not sawn.
                    p -= *n * (over * 0.88);
                }
            }
            p *= 1.0 + 0.035 * (vnoise3(v * 6.0, 3) - 0.5) * 2.0;
            let p = p * Vec3::new(1.35, 0.85, 1.05);
            Vec3::new(p.x, p.y - 0.12, p.z)
        })
        .collect();
    let mut nrm = vec![Vec3::ZERO; pos.len()];
    for [a, b, c] in &tris {
        let n = (pos[*b as usize] - pos[*a as usize]).cross(pos[*c as usize] - pos[*a as usize]);
        for i in [a, b, c] {
            nrm[*i as usize] += n;
        }
    }
    let v = pos
        .iter()
        .zip(&nrm)
        .map(|(p, n)| MeshVertex {
            pos: (*p).into(),
            normal: n.normalize_or(Vec3::Y).into(),
            uv: [0.0, 0.0],
            mat: 1 | crate::assets::TRIPLANAR,
        })
        .collect();
    finish(v, tris.iter().flatten().copied().collect())
}

/// A fern frond: a stem with leaflets in pairs, each cut into lobes, longest
/// a third of the way up.
fn fern_frond() -> RgbaImage {
    const N: usize = 2048;
    let mut px = vec![[0u8; 4]; N * N];
    let mut rng = Rng(0x0f20_0d00_5555_6666);
    let base = Vec2::new(0.5, 0.985);
    let tip = Vec2::new(0.5, 0.02);
    let rot =
        |d: Vec2, a: f32| Vec2::new(d.x * a.cos() - d.y * a.sin(), d.x * a.sin() + d.y * a.cos());
    let axis = (tip - base).normalize();
    for i in 0..26 {
        let t = 0.06 + i as f32 * 0.036;
        let p = base.lerp(tip, t);
        let reach = (PI * (0.12 + 0.88 * t)).sin().max(0.0).powf(0.8) * (1.0 - 0.25 * t);
        for side in [-1.0f32, 1.0] {
            let d = rot(axis, side * rng.r(1.0, 1.2));
            let len = 0.44 * reach * rng.r(0.9, 1.05);
            let e = p + d * len;
            let g = Vec3::new(56.0, 98.0, 34.0) * rng.r(0.85, 1.12);
            let c = [g.x as u8, g.y as u8, g.z as u8];
            capsule(&mut px, N, p, e, 0.006 * reach.max(0.3), c);
            // Lobes along the leaflet, smaller toward its tip.
            let lobes = (len / 0.016) as usize + 1;
            for k in 0..lobes {
                let u = k as f32 / lobes as f32;
                let q = p.lerp(e, u);
                let l = 0.024 * reach.max(0.35) * (1.0 - 0.75 * u);
                for s2 in [-1.0f32, 1.0] {
                    let dl = rot(d, s2 * 1.25);
                    let c2 = (g * rng.r(0.9, 1.1)).min(Vec3::splat(255.0));
                    capsule(
                        &mut px,
                        N,
                        q,
                        q + dl * l,
                        0.0075 * (1.0 - 0.6 * u),
                        [c2.x as u8, c2.y as u8, c2.z as u8],
                    );
                }
            }
        }
    }
    capsule(&mut px, N, base, tip, 0.004, [96, 112, 52]);
    downsample(&px, N)
}

/// A capsule from `a` to `b` (0..1 coordinates), tapering, painted over.
fn capsule(px: &mut [[u8; 4]], n: usize, a: Vec2, b: Vec2, w: f32, c: [u8; 3]) {
    let (a, b) = (a * n as f32, b * n as f32);
    let w = w * n as f32;
    let lo = (a.min(b) - w).floor().max(Vec2::ZERO);
    let hi = (a.max(b) + w).ceil().min(Vec2::splat(n as f32 - 1.0));
    let ab = b - a;
    let l2 = ab.length_squared().max(1e-6);
    for y in lo.y as usize..=hi.y as usize {
        for x in lo.x as usize..=hi.x as usize {
            let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let t = ((q - a).dot(ab) / l2).clamp(0.0, 1.0);
            if q.distance(a + ab * t) < w * (1.0 - 0.5 * t) {
                px[y * n + x] = [c[0], c[1], c[2], 255];
            }
        }
    }
}

/// Halves a painted image, averaging only the painted samples.
fn downsample(px: &[[u8; 4]], n: usize) -> RgbaImage {
    let h = n / 2;
    RgbaImage::from_fn(h as u32, h as u32, |x, y| {
        let (mut a, mut cnt) = ([0u32; 3], 0u32);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = px[(y as usize * 2 + dy) * n + x as usize * 2 + dx];
            if p[3] > 0 {
                cnt += 1;
                for k in 0..3 {
                    a[k] += p[k] as u32;
                }
            }
        }
        if cnt == 0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        image::Rgba([
            (a[0] / cnt) as u8,
            (a[1] / cnt) as u8,
            (a[2] / cnt) as u8,
            (cnt * 255 / 4) as u8,
        ])
    })
}

struct Textures {
    leaves: Mipped,
    needles: Mipped,
    bark: Mipped,
}

/// Everything the renderer needs for the trees.
pub struct Grown {
    /// Per species: full, lighter, card.
    pub meshes: Vec<Mesh>,
    /// Albedo for layers 4 (leaves), 5..7 (cards), 8 (needles).
    pub albedo: Vec<Mipped>,
    /// Normal layers for the same.
    pub normal: Vec<Mipped>,
    /// Bush, fern and boulder, near and far each (kinds 4, 5, 6).
    pub under: Vec<Mesh>,
}

/// Grows the three trees. `sprig` is the leaf texture, `bark` the bark's.
pub fn grow_all(sprig: &RgbaImage, bark: RgbaImage, dump: Option<&std::path::Path>) -> Grown {
    let t0 = std::time::Instant::now();
    let sprig = upright_sprig(sprig);
    let needles = needle_spray();
    if let Some(d) = dump {
        sprig.save(d.join("sprig-upright.png")).ok();
        needles.save(d.join("needles.png")).ok();
    }
    let tex = Textures {
        leaves: mips_cutout(sprig),
        needles: mips_cutout(needles),
        bark: mips(bark),
    };
    let dirs = sky_dirs();
    let mut meshes = Vec::new();
    let mut cards_a = Vec::new();
    let mut cards_n = Vec::new();
    let mut heights = [0.0; 3];
    for t in [oak(), broadleaf(), spruce()] {
        let crown = Crown::of(&t);
        let dens = Density::of(&t);
        let full = mesh(&t, 0, &crown, &dens, &dirs);
        let light = mesh(&t, 1, &crown, &dens, &dirs);
        let (card_m, ca, cn) = bake_card(&full, t.kind, &tex);
        heights[t.kind as usize] = full.vertices.iter().fold(0.0f32, |a, v| a.max(v.pos[1]));
        eprintln!(
            "tree {}: {} limbs, {} cards; full {} tris, lighter {} tris, {:.1} m tall",
            t.kind,
            t.limbs.len(),
            t.leaves.len(),
            full.indices.len() / 3,
            light.indices.len() / 3,
            heights[t.kind as usize]
        );
        if let Some(d) = dump {
            ca.save(d.join(format!("card{}-albedo.png", t.kind))).ok();
            cn.save(d.join(format!("card{}-normal.png", t.kind))).ok();
        }
        meshes.extend([full, light, card_m]);
        cards_a.push(mips_cutout(ca));
        cards_n.push(mips(cn));
    }
    let flat = || {
        mips(RgbaImage::from_pixel(
            TEX,
            TEX,
            image::Rgba([128, 128, 255, 150]),
        ))
    };
    let mut albedo = vec![tex.leaves];
    albedo.extend(cards_a);
    albedo.push(tex.needles);
    let mut normal = vec![flat()];
    normal.extend(cards_n);
    normal.push(flat());
    // Undergrowth.
    let frond = fern_frond();
    if let Some(d) = dump {
        frond.save(d.join("fern.png")).ok();
    }
    albedo.push(mips_cutout(frond));
    normal.push(flat());
    let b = bush();
    let (bc, bd) = (Crown::of(&b), Density::of(&b));
    let under = vec![
        mesh(&b, 0, &bc, &bd, &dirs),
        mesh(&b, 1, &bc, &bd, &dirs),
        fern(11, 4),
        fern(6, 2),
        rock(3),
        rock(1),
    ];
    eprintln!(
        "undergrowth: bush {}/{} tris, fern {}/{}, boulder {}/{}",
        under[0].indices.len() / 3,
        under[1].indices.len() / 3,
        under[2].indices.len() / 3,
        under[3].indices.len() / 3,
        under[4].indices.len() / 3,
        under[5].indices.len() / 3
    );
    eprintln!(
        "trees grown in {:.0} ms",
        t0.elapsed().as_secs_f32() * 1000.0
    );
    Grown {
        meshes,
        albedo,
        normal,
        under,
    }
}
