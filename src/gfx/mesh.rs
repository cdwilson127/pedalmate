//! Procedural low-poly meshes. Vertices are (position, normal, colour,
//! material); negative colour components mark parts tinted per instance.
//! Materials are listed at `OBJECT_FS` in `shaders.rs`.

use super::math::*;

pub const VERTEX_STRIDE: usize = 10;

pub const MAT_MATT: f32 = 0.0;
pub const MAT_WINDOW: f32 = 1.0;
/// Paper screens (shoji): matt by day, lit from inside after dark.
pub const MAT_PAPER: f32 = 1.25;
pub const MAT_LAMP: f32 = 2.0;
pub const MAT_GLOSS: f32 = 3.0;
pub const MAT_REFLECTOR: f32 = 4.0;
pub const MAT_LEAF: f32 = 5.0;
/// Chimney smoke, which the object shader moves (see `OBJECT_VS`).
pub const MAT_SMOKE: f32 = 8.0;

/// A place and three unit directions: forward, up and right.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub pos: V3,
    pub fwd: V3,
    pub up: V3,
    pub right: V3,
}

impl Frame {
    /// A point `x` forward, `y` up and `z` right of `pos`.
    pub fn at(&self, x: f32, y: f32, z: f32) -> V3 {
        add(self.pos, self.dir(x, y, z))
    }
    /// A direction given in this frame's terms.
    pub fn dir(&self, x: f32, y: f32, z: f32) -> V3 {
        add(
            add(scale(self.fwd, x), scale(self.up, y)),
            scale(self.right, z),
        )
    }
    /// Leaned `a` radians to the right about the forward axis through `pos`.
    pub fn rolled(&self, a: f32) -> Frame {
        let (s, c) = a.sin_cos();
        Frame {
            up: add(scale(self.up, c), scale(self.right, s)),
            right: sub(scale(self.right, c), scale(self.up, s)),
            ..*self
        }
    }
    fn axes(&self) -> [V3; 3] {
        [self.fwd, self.up, self.right]
    }
}

#[derive(Default)]
pub struct Mesh {
    pub v: Vec<f32>,
    /// Material given to the vertices pushed from now on.
    pub mat: f32,
}

impl Mesh {
    pub fn vertex_count(&self) -> i32 {
        (self.v.len() / VERTEX_STRIDE) as i32
    }

    pub fn push(&mut self, p: V3, n: V3, c: V3) {
        self.v.extend_from_slice(&[
            p[0], p[1], p[2], n[0], n[1], n[2], c[0], c[1], c[2], self.mat,
        ]);
    }

    pub fn tri(&mut self, a: V3, b: V3, c: V3, col: V3) {
        let n = norm(cross(sub(b, a), sub(c, a)));
        self.push(a, n, col);
        self.push(b, n, col);
        self.push(c, n, col);
    }

    pub fn quad(&mut self, a: V3, b: V3, c: V3, d: V3, col: V3) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }

    /// Axis-aligned box.
    pub fn cuboid(&mut self, min: V3, max: V3, col: V3) {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let p = |x, y, z| [x, y, z];
        self.quad(
            p(x0, y0, z1),
            p(x1, y0, z1),
            p(x1, y1, z1),
            p(x0, y1, z1),
            col,
        ); // +z
        self.quad(
            p(x1, y0, z0),
            p(x0, y0, z0),
            p(x0, y1, z0),
            p(x1, y1, z0),
            col,
        ); // -z
        self.quad(
            p(x1, y0, z1),
            p(x1, y0, z0),
            p(x1, y1, z0),
            p(x1, y1, z1),
            col,
        ); // +x
        self.quad(
            p(x0, y0, z0),
            p(x0, y0, z1),
            p(x0, y1, z1),
            p(x0, y1, z0),
            col,
        ); // -x
        self.quad(
            p(x0, y1, z1),
            p(x1, y1, z1),
            p(x1, y1, z0),
            p(x0, y1, z0),
            col,
        ); // +y
        self.quad(
            p(x0, y0, z0),
            p(x1, y0, z0),
            p(x1, y0, z1),
            p(x0, y0, z1),
            col,
        ); // -y
    }

    /// Tapered tube from `a` to `b` with smooth normals (a cone if `r1` = 0).
    pub fn tube(&mut self, a: V3, b: V3, r0: f32, r1: f32, sides: usize, col: V3) {
        let axis = sub(b, a);
        let l = len(axis);
        if l < 1e-5 {
            return;
        }
        let w = scale(axis, 1.0 / l);
        let helper = if w[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm(cross(w, helper));
        let v = cross(w, u);
        let slope = (r0 - r1) / l;
        let ring = |i: usize| {
            let t = i as f32 / sides as f32 * std::f32::consts::TAU;
            add(scale(u, t.cos()), scale(v, t.sin()))
        };
        for i in 0..sides {
            let (d0, d1) = (ring(i), ring(i + 1));
            let n0 = norm(add(d0, scale(w, slope)));
            let n1 = norm(add(d1, scale(w, slope)));
            let (p0, p1) = (add(a, scale(d0, r0)), add(a, scale(d1, r0)));
            let (q0, q1) = (add(b, scale(d0, r1)), add(b, scale(d1, r1)));
            self.push(p0, n0, col);
            self.push(p1, n1, col);
            self.push(q1, n1, col);
            self.push(p0, n0, col);
            self.push(q1, n1, col);
            self.push(q0, n0, col);
        }
    }

    /// Flat disc facing `n`.
    pub fn disc(&mut self, c: V3, r: f32, n: V3, sides: usize, col: V3) {
        let helper = if n[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm(cross(n, helper));
        let v = cross(n, u);
        for i in 0..sides {
            let t0 = i as f32 / sides as f32 * std::f32::consts::TAU;
            let t1 = (i + 1) as f32 / sides as f32 * std::f32::consts::TAU;
            let p0 = add(c, add(scale(u, t0.cos() * r), scale(v, t0.sin() * r)));
            let p1 = add(c, add(scale(u, t1.cos() * r), scale(v, t1.sin() * r)));
            self.push(c, n, col);
            self.push(p0, n, col);
            self.push(p1, n, col);
        }
    }

    /// Ellipsoid with smooth normals; `jitter` varies the colour per vertex.
    /// Ellipsoid with its radii along `axes` (unit, at right angles; the
    /// second is its top), so it turns with whatever it belongs to.
    pub fn ellipsoid_in(
        &mut self,
        c: V3,
        axes: [V3; 3],
        r: V3,
        rings: usize,
        segs: usize,
        col: V3,
    ) {
        self.ellipsoid_shaded(c, axes, r, rings, segs, col, 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn ellipsoid_shaded(
        &mut self,
        c: V3,
        axes: [V3; 3],
        r: V3,
        rings: usize,
        segs: usize,
        col: V3,
        jitter: f32,
    ) {
        let pt = |i: usize, j: usize| -> (V3, V3) {
            let th = i as f32 / rings as f32 * std::f32::consts::PI;
            let ph = j as f32 / segs as f32 * std::f32::consts::TAU;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            let along = |k: usize, v: f32| scale(axes[k], v);
            let p = add(
                c,
                add(
                    add(along(0, d[0] * r[0]), along(1, d[1] * r[1])),
                    along(2, d[2] * r[2]),
                ),
            );
            let n = norm(add(
                add(along(0, d[0] / r[0]), along(1, d[1] / r[1])),
                along(2, d[2] / r[2]),
            ));
            (p, n)
        };
        let shade = |i: usize, j: usize| {
            let h = ((i * 73 + j * 151) % 97) as f32 / 97.0;
            // Lighter towards the top.
            let k = 1.0 + jitter * (h - 0.5) + 0.25 * (1.0 - i as f32 / rings as f32) - 0.1;
            scale(col, k)
        };
        for i in 0..rings {
            for j in 0..segs {
                let (a, na) = pt(i, j);
                let (b, nb) = pt(i + 1, j);
                let (cc, nc) = pt(i + 1, j + 1);
                let (d, nd) = pt(i, j + 1);
                let (ca, cb, ccc, cd) = (
                    shade(i, j),
                    shade(i + 1, j),
                    shade(i + 1, j + 1),
                    shade(i, j + 1),
                );
                self.push(a, na, ca);
                self.push(b, nb, cb);
                self.push(cc, nc, ccc);
                self.push(a, na, ca);
                self.push(cc, nc, ccc);
                self.push(d, nd, cd);
            }
        }
    }

    /// Torus around `axis` (unit), e.g. a bicycle tyre.
    #[allow(clippy::too_many_arguments)]
    pub fn torus(
        &mut self,
        c: V3,
        axis: V3,
        radius: f32,
        tube: f32,
        segs: usize,
        sides: usize,
        col: V3,
    ) {
        let helper = if axis[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm(cross(axis, helper));
        let v = cross(axis, u);
        let pt = |i: usize, j: usize| -> (V3, V3) {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            let b = j as f32 / sides as f32 * std::f32::consts::TAU;
            let dir = add(scale(u, a.cos()), scale(v, a.sin()));
            let n = add(scale(dir, b.cos()), scale(axis, b.sin()));
            (add(c, add(scale(dir, radius), scale(n, tube))), n)
        };
        for i in 0..segs {
            for j in 0..sides {
                let (a, na) = pt(i, j);
                let (b, nb) = pt(i + 1, j);
                let (cc, nc) = pt(i + 1, j + 1);
                let (d, nd) = pt(i, j + 1);
                self.push(a, na, col);
                self.push(b, nb, col);
                self.push(cc, nc, col);
                self.push(a, na, col);
                self.push(cc, nc, col);
                self.push(d, nd, col);
            }
        }
    }
}

/// Tinted marker: colours are negated so the instance tint applies.
pub(super) fn tinted(c: V3) -> V3 {
    scale(c, -1.0)
}

/// Deterministic pseudo-random number in 0..1.
pub(super) fn rnd(a: u32, b: u32, c: u32) -> f32 {
    let mut h = a
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(b.wrapping_mul(0x85EB_CA77))
        .wrapping_add(c.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// The crown of a tree: where it is and how far it reaches. Foliage is
/// shaded as one soft volume around it.
#[derive(Clone, Copy)]
pub(super) struct Crown {
    pub(super) c: V3,
    pub(super) r: f32,
}

impl Mesh {
    /// A lumpy clump of leaves. Normals lean away from the crown's centre
    /// and colours darken towards its inside and underside.
    #[allow(clippy::too_many_arguments)]
    fn clump(
        &mut self,
        c: V3,
        r: V3,
        rings: usize,
        segs: usize,
        col: V3,
        seed: u32,
        lump: f32,
        crown: Crown,
    ) {
        self.clump_lit(c, r, rings, segs, col, seed, lump, crown, 0.45);
    }

    /// `clump`, with `crown_local` saying how much each clump is lit as a
    /// ball of its own rather than as part of the whole crown.
    #[allow(clippy::too_many_arguments)]
    fn clump_lit(
        &mut self,
        c: V3,
        r: V3,
        rings: usize,
        segs: usize,
        col: V3,
        seed: u32,
        lump: f32,
        crown: Crown,
        crown_local: f32,
    ) {
        let pt = |i: usize, j: usize| -> (V3, V3, V3) {
            let j = if i == 0 || i == rings { 0 } else { j % segs };
            let th = i as f32 / rings as f32 * std::f32::consts::PI;
            let ph = (j as f32 + 0.5 * (i % 2) as f32) / segs as f32 * std::f32::consts::TAU;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            let k = 1.0 + lump * (rnd(seed, i as u32, j as u32) - 0.5) * 2.0;
            let p = add(c, [d[0] * r[0] * k, d[1] * r[1] * k, d[2] * r[2] * k]);
            let local = norm([d[0] / r[0], d[1] / r[1], d[2] / r[2]]);
            let radial = norm(sub(p, crown.c));
            let n = norm(add(
                scale(local, crown_local),
                scale(radial, 1.0 - crown_local),
            ));
            let height = ((p[1] - (crown.c[1] - crown.r)) / (2.0 * crown.r)).clamp(0.0, 1.0);
            let outer = (len(sub(p, crown.c)) / crown.r).clamp(0.0, 1.2);
            let k = (0.45 + 0.6 * height)
                * (0.55 + 0.45 * outer)
                * (1.0 + 0.2 * (rnd(seed + 7, i as u32, j as u32) - 0.5));
            (p, n, scale(col, k))
        };
        for i in 0..rings {
            for j in 0..segs {
                let quad = [pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1)];
                for idx in [0, 1, 2, 0, 2, 3] {
                    let (p, n, c) = quad[idx];
                    self.push(p, n, c);
                }
            }
        }
    }

    /// A trunk or limb: one tube swept along `path` (points and radii), its
    /// rings shared at every bend so it never gaps, with each vertex's
    /// colour from `col(ring, side)`.
    pub(super) fn sweep(
        &mut self,
        path: &[(V3, f32)],
        sides: usize,
        col: impl Fn(usize, usize) -> V3,
    ) {
        if path.len() < 2 {
            return;
        }
        // Directions along the path at each point.
        let n = path.len();
        let tangent = |i: usize| {
            let a = path[i.saturating_sub(1)].0;
            let b = path[(i + 1).min(n - 1)].0;
            norm(sub(b, a))
        };
        // A frame carried along the path without twisting.
        let mut frames = Vec::with_capacity(n);
        let t0 = tangent(0);
        let helper = if t0[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let mut u = norm(cross(t0, helper));
        for i in 0..n {
            let t = tangent(i);
            u = norm(sub(u, scale(t, dot(u, t))));
            frames.push((u, cross(t, u)));
        }
        let ring = |i: usize, j: usize| -> (V3, V3, V3) {
            let (u, v) = frames[i];
            let a = (j % sides) as f32 / sides as f32 * std::f32::consts::TAU;
            let d = add(scale(u, a.cos()), scale(v, a.sin()));
            (add(path[i].0, scale(d, path[i].1)), d, col(i, j % sides))
        };
        for i in 0..n - 1 {
            for j in 0..sides {
                let quad = [
                    ring(i, j),
                    ring(i, j + 1),
                    ring(i + 1, j + 1),
                    ring(i + 1, j),
                ];
                for idx in [0, 2, 1, 0, 3, 2] {
                    let (p, nn, c) = quad[idx];
                    self.push(p, nn, c);
                }
            }
        }
    }

    /// One mass of leaves in a crown: `clumps` clumps over a ball around `c`
    /// (half sizes `r`), one more filling it. Each clump is shaped by its
    /// own mass, so the masses read as separate volumes, and shaded by its
    /// place in the `whole` crown, darker inside and below.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn leaf_mass(
        &mut self,
        c: V3,
        r: V3,
        clumps: usize,
        size: (f32, f32),
        spread: (f32, f32),
        leaf: V3,
        seed: u32,
        whole: Crown,
        (rings, segs): (usize, usize),
    ) {
        let mass = Crown {
            c,
            r: r[0].max(r[1]).max(r[2]),
        };
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        for k in 0..clumps {
            let q = |n: u32| rnd(seed, k as u32, n);
            let (pos, rr) = if k + 1 < clumps {
                // Over the outline, leaving out the bottom.
                let y = 1.0 - (k as f32 + 0.5) / (clumps - 1) as f32 * 1.6;
                let ring = (1.0 - y * y).max(0.0).sqrt();
                let a = k as f32 * golden + q(1) * 6.3;
                let reach = spread.0 + (spread.1 - spread.0) * q(2);
                (
                    [a.cos() * ring * reach, y * reach, a.sin() * ring * reach],
                    size.0 + (size.1 - size.0) * q(4),
                )
            } else {
                ([0.0, 0.1, 0.0], size.1 * 1.15)
            };
            let at = add(c, [pos[0] * r[0], pos[1] * r[1], pos[2] * r[2]]);
            let col = tinted(hued(leaf, 0.35 * (q(5) * 2.0 - 1.0), 0.94 + 0.12 * q(6)));
            let half = [rr * (0.9 + 0.2 * q(7)), rr * 0.8, rr * (0.9 + 0.2 * q(8))];
            let cseed = seed * 97 + k as u32;
            let pt = |i: usize, j: usize| -> (V3, V3, V3) {
                let j = if i == 0 || i == rings { 0 } else { j % segs };
                let th = i as f32 / rings as f32 * std::f32::consts::PI;
                let ph = (j as f32 + 0.5 * (i % 2) as f32) / segs as f32 * std::f32::consts::TAU;
                let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
                let kk = 1.0 + 0.3 * (rnd(cseed, i as u32, j as u32) - 0.5) * 2.0;
                let p = add(
                    at,
                    [
                        d[0] * half[0] * kk,
                        d[1] * half[1] * kk,
                        d[2] * half[2] * kk,
                    ],
                );
                let local = norm([d[0] / half[0], d[1] / half[1], d[2] / half[2]]);
                let n = norm(add(
                    add(scale(local, 0.35), scale(norm(sub(p, mass.c)), 0.4)),
                    scale(norm(sub(p, whole.c)), 0.25),
                ));
                let height = ((p[1] - (whole.c[1] - whole.r)) / (2.0 * whole.r)).clamp(0.0, 1.0);
                let outer = (len(sub(p, whole.c)) / whole.r).clamp(0.0, 1.2);
                let shade = (0.45 + 0.6 * height)
                    * (0.55 + 0.45 * outer)
                    * (1.0 + 0.2 * (rnd(cseed + 7, i as u32, j as u32) - 0.5));
                (p, n, scale(col, shade))
            };
            for i in 0..rings {
                for j in 0..segs {
                    let quad = [pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1)];
                    for idx in [0, 1, 2, 0, 2, 3] {
                        let (p, n, c) = quad[idx];
                        self.push(p, n, c);
                    }
                }
            }
        }
    }

    /// One whorl of conifer branches: a cone with a ragged, drooping rim.
    #[allow(clippy::too_many_arguments)]
    fn whorl(
        &mut self,
        y0: f32,
        y1: f32,
        r: f32,
        sides: usize,
        col: V3,
        seed: u32,
        turn: f32,
        at: [f32; 2],
    ) {
        let rim = |i: usize| -> (V3, V3, V3) {
            let i = i % sides;
            let q = |n: u32| rnd(seed, i as u32, n);
            // Branch tips of uneven length and droop, at uneven angles.
            let a = (i as f32 + 0.35 * (q(2) - 0.5)) / sides as f32 * std::f32::consts::TAU + turn;
            let tip = i & 1 == 0;
            let k = if tip {
                0.9 + 0.2 * q(1)
            } else {
                0.62 + 0.16 * q(1)
            };
            let droop = (y1 - y0) * if tip { 0.12 + 0.2 * q(3) } else { 0.04 };
            let p = [at[0] + a.cos() * r * k, y0 - droop, at[1] + a.sin() * r * k];
            let n = norm([a.cos() * 0.8, 0.6, a.sin() * 0.8]);
            // Paler, yellower new growth at the tips.
            let c = if tip {
                hued(col, 0.2 * q(4), 1.15 + 0.06 * q(4))
            } else {
                scale(col, 0.8)
            };
            (p, n, c)
        };
        let apex = [at[0] * 0.5, y1, at[1] * 0.5];
        let under = [at[0], y0 + (y1 - y0) * 0.22, at[1]];
        for i in 0..sides {
            let (a, na, ca) = rim(i);
            let (b, nb, cb) = rim(i + 1);
            let nt = norm(add(add(na, nb), [0.0, 1.2, 0.0]));
            self.push(apex, nt, scale(col, 0.7));
            self.push(a, na, ca);
            self.push(b, nb, cb);
            // The shaded underside.
            let down = [0.0, -1.0, 0.0];
            self.push(under, down, scale(col, 0.3));
            self.push(b, down, scale(col, 0.45));
            self.push(a, down, scale(col, 0.45));
        }
    }

    /// A faceted lump of stone.
    pub(super) fn boulder(&mut self, c: V3, r: V3, rings: usize, segs: usize, col: V3, seed: u32) {
        let pt = |i: usize, j: usize| -> V3 {
            let j = if i == 0 || i == rings { 0 } else { j % segs };
            let th = i as f32 / rings as f32 * std::f32::consts::PI;
            let ph = j as f32 / segs as f32 * std::f32::consts::TAU;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            let k = 1.0 + 0.5 * (rnd(seed, i as u32, j as u32) - 0.5);
            add(c, [d[0] * r[0] * k, d[1] * r[1] * k, d[2] * r[2] * k])
        };
        for i in 0..rings {
            for j in 0..segs {
                let (a, b, cc, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
                let shade =
                    |k: u32| scale(col, 0.8 + 0.4 * rnd(seed + 3, (i * segs + j) as u32, k));
                if i == 0 {
                    self.tri(a, cc, b, shade(0));
                } else if i + 1 == rings {
                    self.tri(a, d, b, shade(0));
                } else {
                    self.tri(a, cc, b, shade(0));
                    self.tri(a, d, cc, shade(1));
                }
            }
        }
    }
}

const BARK: V3 = [0.115, 0.075, 0.05];
const PINE_GREEN: V3 = [0.026, 0.064, 0.034];
const LEAF_GREEN: V3 = [0.068, 0.142, 0.036];

/// `col` with its hue nudged: towards yellow for `h` > 0, towards blue-green
/// for `h` < 0, and its brightness scaled by `b`.
pub(super) fn hued(col: V3, h: f32, b: f32) -> V3 {
    [
        col[0] * b * (1.0 + 0.35 * h),
        col[1] * b * (1.0 + 0.06 * h),
        col[2] * b * (1.0 - 0.3 * h),
    ]
}

impl Mesh {}

/// Unit-height conifer: tiers of drooping branches, ragged at the tips and
/// uneven from tier to tier, with paler new growth at the tips.
pub fn pine() -> Mesh {
    pine_with(12, 14, 7)
}

fn pine_with(tiers: usize, tips: usize, bark_sides: usize) -> Mesh {
    let mut m = Mesh::default();
    // A bare foot below the lowest branches, the trunk in one piece.
    m.sweep(
        &[
            ([0.0, 0.0, 0.0], 0.05),
            ([0.0, 0.07, 0.0], 0.034),
            ([0.006, 0.3, 0.002], 0.026),
            ([0.004, 0.5, 0.0], 0.018),
        ],
        bark_sides,
        |_, _| BARK,
    );
    m.mat = MAT_LEAF;
    // Many overlapping tiers: the branches of each hang over the next. Each
    // a little off centre and uneven, some fuller than others.
    for k in 0..tiers {
        let t = k as f32 / (tiers - 1) as f32;
        let q = |n: u32| rnd(61, k as u32, n);
        let y0 = 0.18 + 0.69 * t + 0.015 * (q(1) - 0.5);
        // The wide lower tiers set the outline: they vary only a little,
        // so none sticks out; higher up, some are thinner.
        let full = if k >= 3 && q(5) < 0.2 { 0.86 } else { 1.0 };
        let vary = 1.0 + (0.03 + 0.12 * t) * (2.0 * q(2) - 1.0);
        let r = (0.41 * (1.0 - t).powf(0.9) + 0.06) * vary * full;
        // Fewer tiers stand further apart, so the tree keeps its height.
        let gap = 0.16 * 12.0 / tiers as f32;
        let y1 = if k + 1 == tiers {
            1.0
        } else {
            y0 + gap - 0.05 * t
        };
        let lean = q(6) * std::f32::consts::TAU;
        let off = 0.012 * (1.0 - t) * q(7);
        let at = [lean.cos() * off, lean.sin() * off];
        let col = hued(PINE_GREEN, 0.3 * (q(3) - 0.5), 0.75 + 0.5 * t);
        // Each tier turned by the golden angle from the last, so the long
        // tips of neighbouring tiers fill each other's gaps.
        let turn = k as f32 * 2.399_963 + 0.3 * q(4);
        m.whorl(y0, y1, r, tips, tinted(col), 40 + k as u32, turn, at);
    }
    m
}

/// Simplified conifer for distant trees.
pub fn pine_far() -> Mesh {
    let mut m = Mesh::default();
    m.tube([0.0, 0.0, 0.0], [0.0, 0.2, 0.0], 0.04, 0.03, 4, BARK);
    m.mat = MAT_LEAF;
    for (k, (y0, y1, r)) in [(0.15, 0.55, 0.42), (0.4, 0.8, 0.3), (0.65, 1.0, 0.18)]
        .into_iter()
        .enumerate()
    {
        let col = scale(PINE_GREEN, 0.85 + 0.2 * k as f32);
        m.whorl(
            y0,
            y1,
            r,
            7,
            tinted(col),
            70 + k as u32,
            k as f32,
            [0.0, 0.0],
        );
    }
    m
}

/// Unit-height broadleaf tree: a stout trunk forking into five limbs, each
/// carrying its own mass of leaves, with one more on top, so the crown is
/// lumpy and uneven, with gaps between the masses.
pub fn broadleaf() -> Mesh {
    let mut m = Mesh::default();
    // A trunk flaring at the foot and leaning a little, in one piece.
    m.sweep(
        &[
            ([0.0, 0.0, 0.0], 0.085),
            ([0.004, 0.035, 0.0], 0.056),
            ([0.018, 0.17, 0.006], 0.046),
            ([0.016, 0.3, 0.0], 0.04),
            ([0.004, 0.43, -0.004], 0.032),
        ],
        8,
        |_, _| BARK,
    );
    let whole = Crown {
        c: [0.0, 0.7, 0.0],
        r: 0.5,
    };
    let limbs = broadleaf_limbs();
    for &(_, from, mid, end, _, _) in &limbs {
        m.sweep(&[(from, 0.028), (mid, 0.018), (end, 0.009)], 5, |_, _| BARK);
    }
    m.mat = MAT_LEAF;
    broadleaf_crown_masses(&mut m, &limbs, whole, (4, 6));
    m
}

/// The broadleaf's limbs: direction, start (inside the trunk), middle and
/// end, and the centre and half sizes of the leaves each carries.
fn broadleaf_limbs() -> Vec<(f32, V3, V3, V3, V3, V3)> {
    [
        (0.2, 0.22, 0.6, 0.19, 0.19),
        (1.5, 0.21, 0.63, 0.18, 0.2),
        (2.65, 0.19, 0.67, 0.19, 0.2),
        (3.8, 0.22, 0.57, 0.17, 0.18),
        (5.0, 0.2, 0.64, 0.18, 0.19),
    ]
    .iter()
    .enumerate()
    .map(
        |(k, &(a, reach, h, rh, rv)): (usize, &(f32, f32, f32, f32, f32))| {
            let dir = [a.cos(), 0.0, a.sin()];
            let from = [0.004, 0.37 + 0.018 * k as f32, -0.004];
            let end = [dir[0] * reach, h, dir[2] * reach];
            let mid = add(
                from,
                add(scale(dir, reach * 0.45), [0.0, (h - from[1]) * 0.62, 0.0]),
            );
            let c = add(end, add(scale(dir, 0.04), [0.0, 0.05, 0.0]));
            (a, from, mid, end, c, [rh, rv, rh * 0.92])
        },
    )
    .collect()
}

fn broadleaf_crown_masses(
    m: &mut Mesh,
    limbs: &[(f32, V3, V3, V3, V3, V3)],
    whole: Crown,
    detail: (usize, usize),
) {
    for (k, &(_, _, _, _, c, r)) in limbs.iter().enumerate() {
        // Five clumps spread well apart, covering a mass as six did.
        m.leaf_mass(
            c,
            r,
            5,
            (0.09, 0.14),
            (0.68, 0.98),
            LEAF_GREEN,
            11 + k as u32,
            whole,
            detail,
        );
    }
    m.leaf_mass(
        [0.02, 0.86, -0.01],
        [0.2, 0.14, 0.19],
        5,
        (0.09, 0.14),
        (0.68, 0.98),
        LEAF_GREEN,
        19,
        whole,
        detail,
    );
}

/// Simplified broadleaf tree for distant trees.
pub fn broadleaf_far() -> Mesh {
    let mut m = Mesh::default();
    m.tube([0.0, 0.0, 0.0], [0.0, 0.5, 0.0], 0.05, 0.035, 4, BARK);
    m.mat = MAT_LEAF;
    let crown = Crown {
        c: [0.0, 0.68, 0.0],
        r: 0.44,
    };
    for (k, (c, r, h)) in [
        ([0.0, 0.74, 0.0], [0.34, 0.25, 0.32], 0.0),
        ([0.22, 0.62, 0.1], [0.22, 0.18, 0.22], 0.6),
        ([-0.21, 0.63, -0.12], [0.23, 0.18, 0.23], -0.5),
        ([0.03, 0.6, -0.24], [0.2, 0.16, 0.2], 0.3),
        ([-0.06, 0.62, 0.24], [0.2, 0.16, 0.2], -0.2),
    ]
    .into_iter()
    .enumerate()
    {
        let leaf = tinted(hued(LEAF_GREEN, h, 1.0));
        m.clump(c, r, 3, 6, leaf, 5 + k as u32, 0.25, crown);
    }
    m
}

/// Unit-height birch: a slim, slightly bent white trunk with dark marks,
/// thin branches rising and then hanging at their tips, each with a small
/// drooping mass of leaves: a tall, narrow, airy crown.
pub fn birch() -> Mesh {
    let mut m = Mesh::default();
    let white = [0.62, 0.6, 0.55];
    // Rough and darker at the foot.
    let trunk = [
        ([0.0, 0.0, 0.0], 0.03),
        ([0.006, 0.12, 0.0], 0.024),
        ([0.012, 0.35, 0.004], 0.02),
        ([0.008, 0.6, 0.0], 0.014),
        ([0.0, 0.9, 0.002], 0.006),
    ];
    m.sweep(&trunk, 6, |ring, _| match ring {
        0 => [0.17, 0.16, 0.145],
        1 => [0.4, 0.38, 0.34],
        _ => white,
    });
    // Short dark dashes across the bark, each lying on one of the trunk's
    // six flat faces (as `sweep` makes them on an upright trunk).
    let at_height = |y: f32| -> (V3, f32) {
        let i = trunk
            .iter()
            .rposition(|p| p.0[1] <= y)
            .unwrap_or(0)
            .min(trunk.len() - 2);
        let (a, b) = (trunk[i], trunk[i + 1]);
        let t = ((y - a.0[1]) / (b.0[1] - a.0[1])).clamp(0.0, 1.0);
        (add(a.0, scale(sub(b.0, a.0), t)), a.1 + (b.1 - a.1) * t)
    };
    let sixth = std::f32::consts::TAU / 6.0;
    for k in 0..14u32 {
        let q = |n: u32| rnd(73, k, n);
        let y = 0.1 + 0.6 * q(1);
        let face = (q(2) * 6.0) as usize % 6;
        let a = (face as f32 + 0.5) * sixth;
        let out = [-a.sin(), 0.0, -a.cos()];
        let side = [-a.cos(), 0.0, a.sin()];
        let (centre, r) = at_height(y);
        // A face's middle is nearer the axis than its edges; its width is r.
        let at = add(centre, scale(out, r * (sixth / 2.0).cos() + 0.0006));
        let (w, h) = (r * (0.55 + 0.35 * q(3)), 0.004 + 0.004 * q(4));
        let c = [0.04, 0.035, 0.03];
        let p = |s: f32, t: f32| add(at, add(scale(side, s * w * 0.5), [0.0, t * h * 0.5, 0.0]));
        for (s0, t0) in [
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, 1.0),
            (-1.0, -1.0),
            (1.0, 1.0),
            (-1.0, 1.0),
        ] {
            m.push(p(s0, t0), out, c);
        }
    }
    let whole = Crown {
        c: [0.0, 0.62, 0.0],
        r: 0.34,
    };
    let branches = birch_branches();
    for &(from, mid, end, _) in &branches {
        m.sweep(&[(from, 0.009), (mid, 0.006), (end, 0.003)], 3, |_, _| {
            white
        });
    }
    m.mat = MAT_LEAF;
    // Lighter clumps than the broadleaf's: more, smaller and airier.
    birch_crown_masses(&mut m, &branches, whole, (3, 6));
    m
}

/// The birch's branches: start (inside the trunk), middle and end, and the
/// centre of the leaves hanging from each; shorter towards the top.
fn birch_branches() -> Vec<(V3, V3, V3, V3)> {
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    let n = 9;
    (0..n)
        .map(|k| {
            let q = |i: u32| rnd(83, k as u32, i);
            let t = k as f32 / (n - 1) as f32;
            let y = 0.3 + 0.56 * t + 0.025 * q(1);
            let a = k as f32 * golden * 2.0 + q(2);
            let dir = [a.cos(), 0.0, a.sin()];
            let reach = 0.17 - 0.08 * t + 0.03 * q(3);
            let from = [0.008, y, 0.0];
            let mid = add(from, add(scale(dir, reach * 0.55), [0.0, 0.06, 0.0]));
            // Rising, then hanging at the tip.
            let end = add(from, add(scale(dir, reach), [0.0, 0.04, 0.0]));
            let c = add(end, add(scale(dir, -0.01), [0.0, -0.025, 0.0]));
            (from, mid, end, c)
        })
        .collect()
}

fn birch_crown_masses(
    m: &mut Mesh,
    branches: &[(V3, V3, V3, V3)],
    whole: Crown,
    detail: (usize, usize),
) {
    let leaf = [0.1, 0.18, 0.036];
    for (k, &(_, _, _, c)) in branches.iter().enumerate() {
        // Loose and hanging: longer than wide.
        m.leaf_mass(
            c,
            [0.1, 0.13, 0.095],
            3,
            (0.06, 0.09),
            (0.55, 0.85),
            leaf,
            31 + k as u32,
            whole,
            detail,
        );
    }
    // The top of the trunk, in leaves.
    m.leaf_mass(
        [0.0, 0.92, 0.0],
        [0.07, 0.09, 0.07],
        3,
        (0.05, 0.075),
        (0.55, 0.85),
        leaf,
        47,
        whole,
        detail,
    );
}

const OAK_BARK: V3 = [0.088, 0.072, 0.058];
const OAK_GREEN: V3 = [0.05, 0.11, 0.03];
const MAPLE_GREEN: V3 = [0.078, 0.158, 0.036];

/// Bark that is rough: each vertex a little lighter or darker, so the
/// furrows show even from afar.
pub(super) fn rough(col: V3, seed: u32) -> impl Fn(usize, usize) -> V3 {
    move |ring, side| scale(col, 0.78 + 0.4 * rnd(seed, ring as u32, side as u32))
}

/// One of a tree's limbs: the path it sweeps along, the twig it carries,
/// and the centre and half sizes of the leaf masses on each.
struct Limb {
    path: [(V3, f32); 4],
    twig: [(V3, f32); 3],
    leaves: (V3, V3),
    twig_leaves: (V3, V3),
}

/// Unit-height oak: a short, thick trunk that splits low into four
/// crooked limbs reaching out more than up, each with a twig of its own,
/// under a wide, flat-topped, broken crown of dark leaves. Drawn wider than
/// tall (`flora`), it is the big tree that stands alone in the fields.
pub fn oak() -> Mesh {
    let mut m = Mesh::default();
    m.sweep(
        &[
            ([0.0, 0.0, 0.0], 0.1),
            ([0.006, 0.04, 0.004], 0.068),
            ([0.016, 0.13, 0.01], 0.058),
            ([0.008, 0.22, -0.002], 0.055),
            ([0.014, 0.3, 0.004], 0.05),
        ],
        8,
        rough(OAK_BARK, 5),
    );
    let whole = Crown {
        c: [0.0, 0.64, 0.0],
        r: 0.5,
    };
    let limbs = oak_limbs();
    for (k, l) in limbs.iter().enumerate() {
        m.sweep(&l.path, 5, rough(OAK_BARK, 9 + k as u32));
        m.sweep(&l.twig, 4, rough(OAK_BARK, 19 + k as u32));
    }
    m.mat = MAT_LEAF;
    oak_crown_masses(&mut m, &limbs, whole);
    m
}

fn oak_limbs() -> Vec<Limb> {
    [(0.35, 0.29), (1.95, 0.27), (3.45, 0.3), (5.0, 0.28)]
        .iter()
        .enumerate()
        .map(|(k, &(a, y))| {
            let q = |n: u32| rnd(61, k as u32, n);
            let a = a + 0.3 * (q(1) - 0.5);
            let dir = [a.cos(), 0.0, a.sin()];
            let side = [-dir[2], 0.0, dir[0]];
            let bend = 0.04 * (q(2) - 0.5);
            let from = [0.01, y, 0.0];
            // Out at a low angle, a crook, then up towards the light.
            let elbow = add(from, add(scale(dir, 0.11), [0.0, 0.09, 0.0]));
            let knee = add(
                from,
                add(
                    add(scale(dir, 0.19), scale(side, bend)),
                    [0.0, 0.17 + 0.03 * q(3), 0.0],
                ),
            );
            let end = add(from, add(scale(dir, 0.25), [0.0, 0.3 + 0.05 * q(4), 0.0]));
            // A twig from the crook, off to one side and up.
            let turn = if k % 2 == 0 { 0.85 } else { -0.85 };
            let tdir = [(a + turn).cos(), 0.0, (a + turn).sin()];
            let tip = add(
                elbow,
                add(scale(tdir, 0.17), [0.0, 0.26 + 0.04 * q(5), 0.0]),
            );
            let tmid = add(elbow, add(scale(tdir, 0.1), [0.0, 0.1, 0.0]));
            Limb {
                path: [(from, 0.04), (elbow, 0.032), (knee, 0.022), (end, 0.011)],
                twig: [(elbow, 0.016), (tmid, 0.011), (tip, 0.006)],
                leaves: (
                    add(end, add(scale(dir, 0.03), [0.0, 0.03, 0.0])),
                    [0.165, 0.115, 0.155],
                ),
                twig_leaves: (add(tip, [0.0, 0.03, 0.0]), [0.14, 0.1, 0.13]),
            }
        })
        .collect()
}

fn oak_crown_masses(m: &mut Mesh, limbs: &[Limb], whole: Crown) {
    for (k, l) in limbs.iter().enumerate() {
        m.leaf_mass(
            l.leaves.0,
            l.leaves.1,
            5,
            (0.085, 0.13),
            (0.7, 1.0),
            OAK_GREEN,
            101 + k as u32,
            whole,
            (4, 6),
        );
        m.leaf_mass(
            l.twig_leaves.0,
            l.twig_leaves.1,
            4,
            (0.08, 0.12),
            (0.65, 0.95),
            OAK_GREEN,
            111 + k as u32,
            whole,
            (3, 5),
        );
    }
    // The low, flat top.
    m.leaf_mass(
        [0.02, 0.84, 0.01],
        [0.19, 0.1, 0.18],
        4,
        (0.085, 0.12),
        (0.65, 0.95),
        OAK_GREEN,
        121,
        whole,
        (4, 6),
    );
}

/// Unit-height maple: a straight trunk, limbs rising steeply from it in a
/// vase, and a dense, rounded crown of fresh green in two tiers of leaf
/// masses packed close, with one on top: a full dome rather than the
/// broadleaf's loose clouds.
pub fn maple() -> Mesh {
    let mut m = Mesh::default();
    m.sweep(
        &[
            ([0.0, 0.0, 0.0], 0.07),
            ([0.003, 0.04, 0.0], 0.046),
            ([0.006, 0.2, 0.004], 0.038),
            ([0.004, 0.36, 0.0], 0.032),
            ([0.0, 0.52, 0.002], 0.022),
        ],
        8,
        rough([0.12, 0.1, 0.085], 7),
    );
    let whole = Crown {
        c: [0.0, 0.66, 0.0],
        r: 0.42,
    };
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    // Lower tier: four limbs; upper tier: three, each carrying a mass:
    // where the limb starts and ends, and the leaves' centre.
    let masses: Vec<(V3, V3, V3)> = (0..7)
        .map(|k| {
            let q = |n: u32| rnd(67, k as u32, n);
            let upper = k >= 4;
            let a = k as f32 * golden * 2.0 + 0.4 * q(1);
            let dir = [a.cos(), 0.0, a.sin()];
            let from = [0.004, if upper { 0.42 } else { 0.28 } + 0.03 * q(2), 0.0];
            let reach = if upper { 0.13 } else { 0.2 } + 0.025 * q(3);
            let h = if upper { 0.74 } else { 0.5 } + 0.04 * q(4);
            let end = [dir[0] * reach, h, dir[2] * reach];
            let c = add(end, add(scale(dir, 0.03), [0.0, 0.04, 0.0]));
            (from, end, c)
        })
        .collect();
    for (k, &(from, end, _)) in masses.iter().enumerate() {
        let mid = add(scale(add(from, end), 0.5), [0.0, -0.02, 0.0]);
        m.sweep(
            &[(from, 0.022), (mid, 0.015), (end, 0.007)],
            5,
            rough([0.12, 0.1, 0.085], 23 + k as u32),
        );
    }
    m.mat = MAT_LEAF;
    maple_crown_masses(&mut m, &masses, whole);
    m
}

fn maple_crown_masses(m: &mut Mesh, masses: &[(V3, V3, V3)], whole: Crown) {
    for (k, &(_, _, c)) in masses.iter().enumerate() {
        let (r, clumps) = if k >= 4 {
            ([0.18, 0.15, 0.17], 4)
        } else {
            ([0.19, 0.16, 0.18], 5)
        };
        m.leaf_mass(
            c,
            r,
            clumps,
            (0.09, 0.13),
            (0.6, 0.9),
            MAPLE_GREEN,
            131 + k as u32,
            whole,
            (4, 6),
        );
    }
    m.leaf_mass(
        [0.0, 0.9, 0.0],
        [0.17, 0.12, 0.17],
        4,
        (0.085, 0.12),
        (0.6, 0.9),
        MAPLE_GREEN,
        141,
        whole,
        (4, 6),
    );
}

/// Unit-height bush.
pub fn bush() -> Mesh {
    let mut m = Mesh {
        mat: MAT_LEAF,
        ..Default::default()
    };
    let crown = Crown {
        c: [0.0, 0.4, 0.0],
        r: 0.62,
    };
    let leaf = [0.055, 0.125, 0.035];
    m.clump(
        [0.0, 0.48, 0.0],
        [0.42, 0.5, 0.4],
        4,
        7,
        tinted(leaf),
        51,
        0.22,
        crown,
    );
    m.clump(
        [0.3, 0.3, 0.12],
        [0.3, 0.33, 0.3],
        3,
        6,
        tinted(scale(leaf, 1.1)),
        52,
        0.22,
        crown,
    );
    m.clump(
        [-0.26, 0.33, -0.16],
        [0.32, 0.36, 0.3],
        3,
        6,
        tinted(scale(leaf, 0.9)),
        53,
        0.22,
        crown,
    );
    m
}

/// Irregular boulder about one unit across.
pub fn rock() -> Mesh {
    let mut m = Mesh::default();
    m.boulder(
        [0.0, 0.25, 0.0],
        [0.5, 0.45, 0.42],
        4,
        7,
        tinted([0.13, 0.125, 0.12]),
        3,
    );
    m.boulder(
        [0.26, 0.16, 0.14],
        [0.3, 0.28, 0.26],
        3,
        6,
        tinted([0.11, 0.108, 0.105]),
        9,
    );
    m
}

/// Unit box (x and z in [-0.5, 0.5], y in [0, 1]), fully tinted.
pub fn post() -> Mesh {
    let mut m = Mesh::default();
    m.cuboid([-0.5, 0.0, -0.5], [0.5, 1.0, 0.5], tinted([1.0, 1.0, 1.0]));
    m
}

/// The same box as a reflector that lights up in the headlight.
pub fn reflector() -> Mesh {
    let mut m = Mesh {
        mat: MAT_REFLECTOR,
        ..Default::default()
    };
    m.cuboid([-0.5, 0.0, -0.5], [0.5, 1.0, 0.5], tinted([1.0, 1.0, 1.0]));
    m
}

/// Thin board (x in [-0.5, 0.5], y in [0, 1]), fully tinted.
pub fn plank() -> Mesh {
    let mut m = Mesh::default();
    m.cuboid(
        [-0.5, 0.0, -0.03],
        [0.5, 1.0, 0.03],
        tinted([1.0, 1.0, 1.0]),
    );
    m
}

/// Floats per grass vertex: position (3), colour (3).
pub const GRASS_STRIDE: usize = 6;

/// A tuft of grass about one unit tall. Colours below zero take the meadow's
/// colour; `flowers` adds stems with flower heads (colour marker -2), and
/// `seeding` tall stalks with seed heads.
pub fn grass_tuft(blades: usize, flowers: usize, seeding: bool, seed: u32) -> Vec<f32> {
    let mut v = Vec::new();
    let mut tri = |a: V3, b: V3, c: V3, col: V3| {
        for p in [a, b, c] {
            v.extend_from_slice(&[p[0], p[1], p[2], col[0], col[1], col[2]]);
        }
    };
    let green = [-1.0, -1.0, -1.0];
    for k in 0..blades {
        let a = rnd(seed, k as u32, 0) * std::f32::consts::TAU;
        let (dx, dz) = (a.cos(), a.sin());
        let out = 0.1 + 0.5 * rnd(seed, k as u32, 1);
        let h = 0.55 + 0.45 * rnd(seed, k as u32, 2);
        let wd = 0.045 + 0.03 * rnd(seed, k as u32, 3);
        let lean = 0.15 + 0.45 * rnd(seed, k as u32, 4);
        // Root, a bend halfway up, and the tip leaning outwards.
        let root = [dx * out * 0.3, 0.0, dz * out * 0.3];
        let mid = [
            dx * (out * 0.3 + lean * 0.3 * h),
            h * 0.55,
            dz * (out * 0.3 + lean * 0.3 * h),
        ];
        let tip = [dx * (out * 0.3 + lean * h), h, dz * (out * 0.3 + lean * h)];
        let (sx, sz) = (-dz * wd, dx * wd);
        let (r0, r1) = (
            [root[0] - sx, 0.0, root[2] - sz],
            [root[0] + sx, 0.0, root[2] + sz],
        );
        let (m0, m1) = (
            [mid[0] - sx * 0.7, mid[1], mid[2] - sz * 0.7],
            [mid[0] + sx * 0.7, mid[1], mid[2] + sz * 0.7],
        );
        tri(r0, r1, m1, green);
        tri(r0, m1, m0, green);
        tri(m0, m1, tip, green);
    }
    for k in 0..flowers {
        let a = rnd(seed + 5, k as u32, 0) * std::f32::consts::TAU;
        let out = 0.25 * rnd(seed + 5, k as u32, 1);
        let h = 0.75 + 0.35 * rnd(seed + 5, k as u32, 2);
        let base = [a.cos() * out, 0.0, a.sin() * out];
        let top = [base[0] * 1.6, h, base[2] * 1.6];
        let stem = [-0.8, -0.8, -0.8];
        tri(
            [base[0] - 0.012, 0.0, base[2]],
            [base[0] + 0.012, 0.0, base[2]],
            top,
            stem,
        );
        tri(
            [base[0], 0.0, base[2] - 0.012],
            [base[0], 0.0, base[2] + 0.012],
            top,
            stem,
        );
        // The head: a little six-sided disc, tilted to the sky.
        let r = 0.085;
        let head = [-2.0, 0.0, 0.0];
        for i in 0..6 {
            let (a0, a1) = (
                i as f32 / 6.0 * std::f32::consts::TAU,
                (i + 1) as f32 / 6.0 * std::f32::consts::TAU,
            );
            tri(
                [top[0], top[1] + 0.03, top[2]],
                [top[0] + a0.cos() * r, top[1], top[2] + a0.sin() * r],
                [top[0] + a1.cos() * r, top[1], top[2] + a1.sin() * r],
                head,
            );
        }
    }
    if seeding {
        for k in 0..3u32 {
            let a = rnd(seed + 9, k, 0) * std::f32::consts::TAU;
            let lean = 0.12 + 0.2 * rnd(seed + 9, k, 1);
            let h = 1.25 + 0.5 * rnd(seed + 9, k, 2);
            let top = [a.cos() * lean, h, a.sin() * lean];
            let straw = [0.3, 0.26, 0.1];
            tri([-0.01, 0.0, 0.0], [0.01, 0.0, 0.0], top, [-0.9, -0.9, -0.9]);
            let (sx, sz) = (-a.sin() * 0.035, a.cos() * 0.035);
            tri(
                [top[0] * 0.8 - sx, h * 0.8, top[2] * 0.8 - sz],
                [top[0] * 0.8 + sx, h * 0.8, top[2] * 0.8 + sz],
                [top[0] * 1.15, h * 1.08, top[2] * 1.15],
                straw,
            );
        }
    }
    v
}

pub struct RiderPose {
    /// Ground point under the bottom bracket.
    pub pos: V3,
    /// Unit vectors: forward, up and right.
    pub fwd: V3,
    pub up: V3,
    pub right: V3,
    /// The right pedal's angle: 0 at the top, growing as the pedals turn
    /// forward. The left pedal is opposite.
    pub crank: f32,
    /// How far the wheels have turned, in radians.
    pub wheel: f32,
    pub jersey: V3,
    /// 0 seated .. 1 standing on the pedals.
    pub stand: f32,
    /// 0 .. 1 crouched low for a fast descent.
    pub tuck: f32,
    /// Power as a share of FTP: harder work, deeper breaths.
    pub effort: f32,
    /// Seconds, for breathing.
    pub time: f32,
}

/// Two-bone IK: the joint between `a` and `c` with bone lengths `l1`, `l2`,
/// bending towards `hint`.
fn ik(a: V3, c: V3, l1: f32, l2: f32, hint: V3) -> V3 {
    let ac = sub(c, a);
    let d = len(ac).clamp(0.05, l1 + l2 - 1e-3);
    let dir = norm(ac);
    let x = (d * d + l1 * l1 - l2 * l2) / (2.0 * d);
    let h = (l1 * l1 - x * x).max(0.0).sqrt();
    let bend = norm(sub(hint, scale(dir, dot(hint, dir))));
    add(add(a, scale(dir, x)), scale(bend, h))
}

/// The front hub, forward of the bottom bracket's ground point (the rear
/// hub is 0.5 m behind it).
const FRONT_HUB: f32 = 0.57;

/// Bone lengths, in metres.
const THIGH: f32 = 0.41;
const SHIN: f32 = 0.40;
const UPPER_ARM: f32 = 0.29;
const FOREARM: f32 = 0.255;

/// Mix of three poses: seated, standing (`stand`) and tucked (`tuck`).
fn pose3(
    seated: [f32; 2],
    standing: [f32; 2],
    tucked: [f32; 2],
    stand: f32,
    tuck: f32,
) -> [f32; 2] {
    let mix =
        |k: usize| seated[k] + (standing[k] - seated[k]) * stand + (tucked[k] - seated[k]) * tuck;
    [mix(0), mix(1)]
}

/// Where every joint of the rider is, in the world: the whole pose, worked
/// out from the crank angle, standing and tucking. The body is drawn from
/// these by `body`, the bike by `bike`.
#[derive(Debug, Clone, Copy)]
pub struct Joints {
    pub body: Frame,
    /// The bike's frame: the body's, rocked from side to side when standing.
    pub bike: Frame,
    /// Per side, right then left.
    pub hip: [V3; 2],
    pub knee: [V3; 2],
    pub ankle: [V3; 2],
    /// The ball of the foot on the pedal, the heel-to-toe direction, and
    /// the top of the foot.
    pub ball: [V3; 2],
    pub foot_fwd: [V3; 2],
    pub foot_up: [V3; 2],
    /// Between the hip joints.
    pub hips: V3,
    /// The spine's curve: from `pelvis` through `arch_ctrl` to `shoulders`.
    pub pelvis: V3,
    pub arch_ctrl: V3,
    pub shoulders: V3,
    /// Along the back (pelvis to shoulders), and out of it.
    pub back_dir: V3,
    pub arch: V3,
    pub shoulder: [V3; 2],
    pub elbow: [V3; 2],
    pub wrist: [V3; 2],
    /// Where the hand holds the bar: the middle of the bar inside its fist
    /// (on the hoods, the tops or the drops).
    pub grip: [V3; 2],
    /// The hand's sideways direction (index finger towards pinky, for the
    /// right hand; mirrored for the left): with the wrist and grip it turns
    /// the hand to the bar it holds.
    pub hand_side: [V3; 2],
    pub neck_base: V3,
    pub head: V3,
    /// The head's forward, up and right.
    pub head_axes: [V3; 3],
    /// Breathing: how much the chest is filled, about 1.
    pub chest: f32,
}

impl Joints {
    /// A point on the spine, `t` from the pelvis (0) to the shoulders (1).
    pub fn spine(&self, t: f32) -> V3 {
        let a = lerp(self.pelvis, self.arch_ctrl, t);
        let b = lerp(self.arch_ctrl, self.shoulders, t);
        lerp(a, b, t)
    }
}

/// A way of holding the bar, in the bike's terms for the right hand: the
/// middle of the bar inside the fist, and the way the bar runs through the
/// hand (from the index finger towards the little finger). The hand rolls
/// round the bar to follow the forearm, as a rider's does.
#[derive(Clone, Copy)]
struct Grip {
    at: V3,
    bar: V3,
}

/// On the brake hoods: the fingers curl over the front of the hood and
/// round the top of the brake lever, which run across the hand; index
/// finger on the inside by the thumb, the back of the hand up and turned
/// out a little.
const GRIP_HOODS: Grip = Grip {
    at: [0.607, 0.884, 0.2],
    bar: [-0.2, -0.32, 0.93],
};
/// On the tops, either side of the stem: the bar runs across the hand,
/// index finger towards the stem.
const GRIP_TOPS: Grip = Grip {
    at: [0.497, 0.864, 0.11],
    bar: [0.0, 0.0, 1.0],
};
/// In the drops, tucked: round the hook of the drop, where it curves down
/// and back across the hand, index finger at the top (the forearms lie
/// low, and stay in line with the hands).
const GRIP_HOOK: Grip = Grip {
    at: [0.598, 0.764, 0.208],
    bar: [-0.62, -0.78, 0.0],
};
/// In the drops, sprinting out of the saddle: along the bottom of the
/// drop, index finger in front (the arms come down to it from above).
const GRIP_DROPS: Grip = Grip {
    at: [0.565, 0.744, 0.21],
    bar: [-1.0, -0.1, 0.0],
};
/// From the wrist to the middle of the bar in the fist.
pub const HAND_REACH: f32 = 0.058;
/// The furthest the bar comes from a shoulder, as a share of the whole
/// arm (shoulder to the bar in the fist): the elbows always keep a bend.
const REACH_MOST: f32 = 0.94;
/// How far the shoulders go with the bike as it rocks under a standing
/// rider (the share of the bike's own movement at their height).
const SHOULDERS_ROCK: f32 = 0.12;
/// How far the bar runs diagonally across the palm (radians off square to
/// the hand): from the base of the index finger to the heel of the hand,
/// as in any firm grip.
pub const GRIP_SLANT: f32 = 0.35;

/// The rider's pose for `p`.
pub fn joints(p: &RiderPose) -> Joints {
    use std::f32::consts::{PI, TAU};
    let stand = p.stand.clamp(0.0, 1.0);
    let tuck = p.tuck.clamp(0.0, 1.0) * (1.0 - stand);
    let body = Frame {
        pos: p.pos,
        fwd: p.fwd,
        up: p.up,
        right: p.right,
    };
    // Out of the saddle, riders rock the bike away from the pedal they push:
    // about 4 degrees each way climbing steadily, 7 sprinting.
    let rock = (0.07 + 0.06 * smoothstep(1.0, 1.6, p.effort)) * stand;
    let bike = body.rolled(-rock * p.crank.sin());

    // Feet on the pedals. Ankling as measured on riders: the heel is
    // lowest through the downstroke (about 105 degrees) and the toes point
    // furthest down on the upstroke (about 285 degrees).
    let mut ball = [[0.0; 3]; 2];
    let mut ankle = [[0.0; 3]; 2];
    let mut foot_fwd = [[0.0; 3]; 2];
    let mut foot_up = [[0.0; 3]; 2];
    for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
        let th = p.crank + if side > 0.0 { 0.0 } else { PI };
        let spindle = bike.at(-0.02 + 0.17 * th.sin(), 0.28 + 0.17 * th.cos(), side * 0.1);
        let toe_down = (0.3 - 0.25 * (th - 1.83).cos()) * (1.0 - 0.3 * stand);
        let f = bike.dir(toe_down.cos(), -toe_down.sin(), 0.0);
        let n = bike.dir(toe_down.sin(), toe_down.cos(), 0.0);
        ball[k] = add(spindle, scale(n, 0.012));
        ankle[k] = add(ball[k], add(scale(f, -0.135), scale(n, 0.066)));
        foot_fwd[k] = f;
        foot_up[k] = n;
    }

    // Hips: over the saddle, or forward over the pedals when standing,
    // swaying towards the pedal being pushed; the straightening leg's hip
    // dips a little.
    let push = p.crank.sin();
    let hc = pose3([-0.19, 1.02], [-0.02, 1.06], [-0.19, 1.01], stand, tuck);
    let hips = body.at(hc[0], hc[1], (0.006 + 0.012 * stand) * push);
    let dip = 0.01 * p.crank.cos();
    let mut hip = [[0.0; 3]; 2];
    let mut knee = [[0.0; 3]; 2];
    for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
        hip[k] = add(hips, body.dir(0.0, side * dip, side * 0.09));
        knee[k] = ik(
            hip[k],
            ankle[k],
            THIGH,
            SHIN,
            add(body.fwd, scale(body.right, side * 0.1)),
        );
    }

    // Where the hands hold the bar: the drops when tucked for a descent or
    // sprinting out of the saddle, the tops when climbing seated at an easy
    // effort, the hoods otherwise; blended, so they move between them.
    let grade = p.fwd[1] * 100.0;
    // (`tuck` is none when standing, so the two kinds of drops never mix.)
    let sprint = stand * smoothstep(1.3, 1.6, p.effort);
    let drops = tuck + sprint;
    let tops = (1.0 - stand)
        * (1.0 - drops)
        * smoothstep(4.0, 6.5, grade)
        * (1.0 - smoothstep(0.75, 0.95, p.effort));
    let hoods = (1.0 - drops - tops).max(0.0);
    let held = [
        (hoods, GRIP_HOODS),
        (tops, GRIP_TOPS),
        (tuck, GRIP_HOOK),
        (sprint, GRIP_DROPS),
    ];

    // Where each hand holds the bar, in the bike's terms (the right hand's;
    // the left's mirrored), and the way the bar runs through it.
    let mut grip = [[0.0; 3]; 2];
    let mut bars = [[0.0; 3]; 2];
    for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
        let mut at = [0.0f32; 3];
        let mut bar = [0.0f32; 3];
        for (w, g) in held {
            at = add(at, scale(g.at, w));
            bar = add(bar, scale(g.bar, w));
        }
        let mirror = |v: V3| bike.dir(v[0], v[1], side * v[2]);
        grip[k] = add(bike.pos, mirror(at));
        bars[k] = norm(mirror(bar));
    }

    // The back arches from the pelvis to the shoulders; the chest breathes,
    // deeper and faster the harder the effort. Sprinting, the chest drops
    // low over the drops.
    let sc = pose3([0.2, 1.36], [0.33, 1.44], [0.29, 1.2], stand, tuck);
    let sc = [sc[0] + 0.03 * sprint, sc[1] - 0.15 * sprint];
    let steady = body.at(sc[0], sc[1], 0.0);
    let mut shoulders = body.at(sc[0], sc[1], -0.008 * push);
    // Out of the saddle the upper body goes a little way with the bike as
    // it rocks; the rider stays over the bike.
    shoulders = add(
        shoulders,
        scale(sub(bike.at(sc[0], sc[1], 0.0), steady), SHOULDERS_ROCK),
    );
    // Each shoulder sits beside the middle of them, and the arms reach
    // from there to the bar with their elbows bent. As the bike rocks
    // under a standing rider (or the hands go to the drops) the bar can
    // move further off than the arms reach: the shoulders then lean
    // towards it, as a rider's do, rather than the arms stretching.
    let shoulder_at = |c: V3, side: f32| add(c, body.dir(0.01, -0.028, side * 0.168));
    let reach_most = REACH_MOST * (UPPER_ARM + FOREARM + HAND_REACH);
    for _ in 0..6 {
        let mut pull = [0.0f32; 3];
        for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
            let to = sub(grip[k], shoulder_at(shoulders, side));
            let over = len(to) - reach_most;
            if over > 0.0 {
                pull = add(pull, scale(norm(to), over));
            }
        }
        if len(pull) < 1e-5 {
            break;
        }
        shoulders = add(shoulders, pull);
    }
    // The head goes where the shoulders go, a little steadier.
    let lean = scale(sub(shoulders, steady), 0.85);
    let pelvis = add(hips, body.dir(-0.02, 0.0, 0.0));
    let back_dir = norm(sub(shoulders, pelvis));
    let arch = norm(cross(body.right, back_dir));
    let arch_ctrl = add(lerp(pelvis, shoulders, 0.5), scale(arch, 0.06));
    let rate = 0.25 + 0.2 * p.effort.clamp(0.0, 2.0);
    let chest = 1.0 + (0.012 + 0.012 * p.effort.clamp(0.0, 2.0)) * (p.time * rate * TAU).sin();

    // Arms, to the hands on the bar.
    let mut shoulder = [[0.0; 3]; 2];
    let mut elbow = [[0.0; 3]; 2];
    let mut wrist = [[0.0; 3]; 2];
    let mut hand_side = [[0.0; 3]; 2];
    for (k, side) in [1.0f32, -1.0].into_iter().enumerate() {
        shoulder[k] = shoulder_at(shoulders, side);
        let bar = bars[k];
        // The hand rolls round the bar to line up with the forearm as
        // closely as the grip lets it (a rider keeps the wrist straight):
        // its reach from the wrist is square to nothing but the slant of
        // the bar across the palm. The arm then follows the wrist, and the
        // hand the arm, until they agree.
        let (sin, cos) = GRIP_SLANT.sin_cos();
        let mut forearm = norm(sub(grip[k], shoulder[k]));
        for _ in 0..4 {
            let along = norm(sub(forearm, scale(bar, dot(forearm, bar))));
            let reach = add(scale(bar, -sin), scale(along, cos));
            hand_side[k] = scale(add(bar, scale(reach, sin)), side / cos);
            wrist[k] = sub(grip[k], scale(reach, HAND_REACH));
            elbow[k] = ik(
                shoulder[k],
                wrist[k],
                UPPER_ARM,
                FOREARM,
                body.dir(-0.4 + 0.25 * tuck, -0.6, side * 0.25),
            );
            forearm = norm(sub(wrist[k], elbow[k]));
        }
    }

    // The head, held level to look up the road.
    let hd = pose3([0.13, 0.15], [0.13, 0.14], [0.16, 0.12], stand, tuck);
    let head = add(body.at(sc[0] + hd[0], sc[1] + hd[1], 0.0), lean);
    let hf = norm(body.dir(1.0, 0.12, 0.0));
    let hu = cross(body.right, hf);
    Joints {
        body,
        bike,
        hip,
        knee,
        ankle,
        ball,
        foot_fwd,
        foot_up,
        hips,
        pelvis,
        arch_ctrl,
        shoulders,
        back_dir,
        arch,
        shoulder,
        elbow,
        wrist,
        grip,
        hand_side,
        neck_base: add(shoulders, scale(back_dir, 0.02)),
        head,
        head_axes: [hf, hu, body.right],
        chest,
    }
}

/// The bike for the pose `j`: frame, wheels, bars, cranks and pedals (the
/// Model Lab's and the tests'; the app colours the bottle).
#[allow(dead_code)]
pub fn bike(p: &RiderPose, j: &Joints) -> Mesh {
    bike_with(p, j, [0.78, 0.78, 0.78])
}

/// One of the classic bike's wheels (the shallow alloy ones), its hub `x`
/// along the bike `bike`, turned `wheel` radians: tyre, rim, hub and spokes.
/// `far` makes a lighter one for riders further off (no spokes, fewer
/// sides).
pub fn classic_wheel(m: &mut Mesh, bike: &Frame, x: f32, wheel: f32, far: bool) {
    use std::f32::consts::TAU;
    let (round, section) = if far { (24, 4) } else { (28, 6) };
    let at = |x: f32, y: f32, z: f32| bike.at(x, y, z);
    let rubber = [0.012, 0.012, 0.014];
    let metal = [0.22, 0.22, 0.23];
    let hub = at(x, 0.34, 0.0);
    m.mat = MAT_MATT;
    m.torus(hub, bike.right, 0.326, 0.016, round, section, rubber);
    m.mat = MAT_GLOSS;
    m.torus(
        hub,
        bike.right,
        0.296,
        0.013,
        round,
        section.min(5),
        [0.06, 0.06, 0.065],
    );
    if far {
        return;
    }
    m.tube(
        at(x, 0.34, -0.035),
        at(x, 0.34, 0.035),
        0.018,
        0.018,
        6,
        metal,
    );
    for k in 0..10 {
        let a = wheel + k as f32 / 10.0 * TAU;
        let z = if k % 2 == 0 { 0.022 } else { -0.022 };
        let rim = at(x + a.sin() * 0.288, 0.34 + a.cos() * 0.288, 0.0);
        m.tube(
            add(hub, scale(bike.right, z)),
            rim,
            0.0045,
            0.0045,
            3,
            metal,
        );
    }
}

/// The bike for the pose `j`, its bottle coloured `bottle`.
pub fn bike_with(p: &RiderPose, j: &Joints, bottle: V3) -> Mesh {
    bike_with_wheels(p, j, bottle, true)
}

/// The classic bike without its wheels (`wheels` false), for other wheels
/// to be put on (`aero_bike::wheels_only`).
// The app and the Model Lab use it as the Garage arrives.
#[allow(dead_code)]
pub fn bike_with_wheels(p: &RiderPose, j: &Joints, bottle: V3, wheels: bool) -> Mesh {
    use std::f32::consts::PI;
    let mut m = Mesh::default();
    let bike = j.bike;
    let at = |x: f32, y: f32, z: f32| bike.at(x, y, z);
    let rubber = [0.012, 0.012, 0.014];
    let frame = [0.028, 0.03, 0.036];
    let metal = [0.22, 0.22, 0.23];
    let white = bottle;
    let jersey = p.jersey;

    // Wheels: tyre, rim, hub and spokes that turn with the road.
    for x in [-0.5f32, FRONT_HUB].into_iter().filter(|_| wheels) {
        classic_wheel(&mut m, &bike, x, p.wheel, false);
    }
    // Frame, fork and stays.
    m.mat = MAT_GLOSS;
    let bb = at(-0.02, 0.28, 0.0);
    let seat_top = at(-0.17, 0.82, 0.0);
    // The head tube lies along the steering axis (73 degrees), which
    // passes a fork offset behind the front hub; the fork crown and the
    // tubes stay clear of the tyre.
    let steer = |y: f32| at(FRONT_HUB - 0.047 - (y - 0.34) * 0.306, y, 0.0);
    let head_top = steer(0.86);
    let head_bot = steer(0.7);
    let tube = |m: &mut Mesh, a: V3, b: V3, r: f32| m.tube(a, b, r, r, 7, frame);
    tube(&mut m, bb, seat_top, 0.018);
    tube(&mut m, at(-0.155, 0.775, 0.0), steer(0.83), 0.017);
    tube(&mut m, bb, steer(0.74), 0.024);
    tube(&mut m, head_bot, head_top, 0.022);
    for z in [-0.045f32, 0.045] {
        tube(&mut m, bb, at(-0.5, 0.34, z), 0.012);
        tube(&mut m, at(-0.16, 0.76, 0.0), at(-0.5, 0.34, z), 0.009);
        m.tube(
            add(head_bot, scale(bike.right, z * 0.6)),
            at(FRONT_HUB, 0.34, z),
            0.014,
            0.009,
            7,
            frame,
        );
    }
    // Seat post and saddle.
    m.tube(
        seat_top,
        at(-0.19, 0.89, 0.0),
        0.013,
        0.013,
        6,
        [0.02, 0.02, 0.022],
    );
    m.mat = MAT_MATT;
    m.ellipsoid_in(
        at(-0.2, 0.905, 0.0),
        bike.axes(),
        [0.13, 0.02, 0.065],
        3,
        7,
        rubber,
    );
    // Stem and drop handlebar with hoods.
    m.mat = MAT_GLOSS;
    let spacer = add(head_top, scale(bike.up, 0.015));
    m.tube(head_top, spacer, 0.018, 0.018, 7, [0.02, 0.02, 0.022]);
    m.tube(
        spacer,
        at(0.5, 0.86, 0.0),
        0.014,
        0.014,
        6,
        [0.02, 0.02, 0.022],
    );
    m.mat = MAT_MATT;
    let tape = [0.02, 0.02, 0.022];
    m.tube(
        at(0.5, 0.86, -0.2),
        at(0.5, 0.86, 0.2),
        0.012,
        0.012,
        6,
        tape,
    );
    for z in [-0.2f32, 0.2] {
        m.tube(at(0.5, 0.86, z), at(0.585, 0.855, z), 0.012, 0.012, 6, tape);
        m.tube(at(0.585, 0.855, z), at(0.6, 0.78, z), 0.012, 0.012, 6, tape);
        m.tube(at(0.6, 0.78, z), at(0.53, 0.73, z), 0.012, 0.012, 6, tape);
        m.tube(
            at(0.575, 0.855, z),
            at(0.606, 0.9, z),
            0.017,
            0.011,
            6,
            rubber,
        );
    }
    // Bottle, chainring, lights.
    m.tube(
        at(0.1, 0.4, 0.0),
        at(0.21, 0.54, 0.0),
        0.034,
        0.034,
        7,
        white,
    );
    m.tube(
        at(0.21, 0.54, 0.0),
        at(0.235, 0.572, 0.0),
        0.02,
        0.016,
        6,
        jersey,
    );
    m.mat = MAT_GLOSS;
    m.disc(
        add(bb, scale(bike.right, 0.05)),
        0.095,
        bike.right,
        14,
        [0.05, 0.05, 0.055],
    );
    m.mat = MAT_LAMP;
    m.cuboid_at(
        at(-0.2, 0.83, 0.0),
        &bike,
        [0.012, 0.02, 0.02],
        [0.9, 0.03, 0.02],
    );
    m.cuboid_at(
        at(0.53, 0.84, 0.0),
        &bike,
        [0.015, 0.014, 0.02],
        [0.9, 0.85, 0.7],
    );
    m.mat = MAT_MATT;

    // Cranks and pedals (the feet are the body's).
    for side in [1.0f32, -1.0] {
        let th = p.crank + if side > 0.0 { 0.0 } else { PI };
        let spindle = at(-0.02 + 0.17 * th.sin(), 0.28 + 0.17 * th.cos(), side * 0.1);
        m.tube(
            at(-0.02, 0.28, side * 0.07),
            spindle,
            0.011,
            0.009,
            5,
            metal,
        );
        // Clipped in, the pedal tilts with the shoe.
        let k = if side > 0.0 { 0 } else { 1 };
        let pedal = Frame {
            pos: spindle,
            fwd: j.foot_fwd[k],
            up: j.foot_up[k],
            right: bike.right,
        };
        m.cuboid_at(spindle, &pedal, [0.04, 0.008, 0.038], rubber);
    }
    m.mat = MAT_MATT;
    m
}

impl Mesh {
    /// Small box centred on `c`, aligned with `p`.
    fn cuboid_at(&mut self, c: V3, p: &Frame, half: V3, col: V3) {
        let corner = |x: f32, y: f32, z: f32| {
            add(
                c,
                add(
                    add(scale(p.fwd, x * half[0]), scale(p.up, y * half[1])),
                    scale(p.right, z * half[2]),
                ),
            )
        };
        let faces: [[(f32, f32, f32); 4]; 6] = [
            [
                (1.0, -1.0, -1.0),
                (1.0, -1.0, 1.0),
                (1.0, 1.0, 1.0),
                (1.0, 1.0, -1.0),
            ],
            [
                (-1.0, -1.0, 1.0),
                (-1.0, -1.0, -1.0),
                (-1.0, 1.0, -1.0),
                (-1.0, 1.0, 1.0),
            ],
            [
                (-1.0, 1.0, -1.0),
                (1.0, 1.0, -1.0),
                (1.0, 1.0, 1.0),
                (-1.0, 1.0, 1.0),
            ],
            [
                (-1.0, -1.0, 1.0),
                (1.0, -1.0, 1.0),
                (1.0, -1.0, -1.0),
                (-1.0, -1.0, -1.0),
            ],
            [
                (-1.0, -1.0, 1.0),
                (-1.0, 1.0, 1.0),
                (1.0, 1.0, 1.0),
                (1.0, -1.0, 1.0),
            ],
            [
                (1.0, -1.0, -1.0),
                (1.0, 1.0, -1.0),
                (-1.0, 1.0, -1.0),
                (-1.0, -1.0, -1.0),
            ],
        ];
        for f in faces {
            let q: Vec<V3> = f.iter().map(|&(x, y, z)| corner(x, y, z)).collect();
            self.quad(q[0], q[1], q[2], q[3], col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grass tuft pass (`GRASS_TUFT_VS`) leaves out tufts whose bounds
    /// are out of view: every tuft the renderer uses (and many more) must
    /// reach no further than 0.8 sideways and 1.9 up.
    #[test]
    fn grass_tufts_fit_their_bounds() {
        for seed in 1..200 {
            for (blades, flowers, seeding) in [(4, 0, false), (7, 2, true), (5, 0, true)] {
                for v in grass_tuft(blades, flowers, seeding, seed).chunks(GRASS_STRIDE) {
                    assert!(v[0].hypot(v[2]) <= 0.8, "tuft {seed} reaches {v:?}");
                    assert!((0.0..=1.9).contains(&v[1]), "tuft {seed} reaches {v:?}");
                }
            }
        }
    }

    #[test]
    fn meshes_are_well_formed() {
        for m in [
            pine(),
            broadleaf(),
            birch(),
            oak(),
            maple(),
            bush(),
            pine_far(),
            broadleaf_far(),
            rock(),
            super::super::buildings::farmhouse(),
            super::super::buildings::townhouse(),
            super::super::buildings::barn(),
            super::super::buildings::shed(),
            post(),
            reflector(),
            plank(),
        ] {
            assert!(m.vertex_count() > 0);
            assert_eq!(m.v.len() % (VERTEX_STRIDE * 3), 0);
            assert!(m.v.iter().all(|v| v.is_finite()));
        }
        for g in [grass_tuft(6, 0, false, 1), grass_tuft(4, 2, true, 2)] {
            assert!(!g.is_empty());
            assert_eq!(g.len() % (GRASS_STRIDE * 3), 0);
            assert!(g.iter().all(|v| v.is_finite()));
        }
        let pose = RiderPose {
            pos: [0.0; 3],
            fwd: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            crank: 1.0,
            wheel: 0.4,
            jersey: [0.8, 0.2, 0.05],
            stand: 0.0,
            tuck: 0.0,
            effort: 1.0,
            time: 3.0,
        };
        let j = joints(&pose);
        let r = bike(&pose, &j);
        assert!(r.v.iter().all(|v| v.is_finite()));
        // The rider's head is about 1.5 m up: with the helmet, about 1.6 m.
        assert!((1.38..1.55).contains(&j.head[1]), "{:?}", j.head);
    }

    #[test]
    fn trees_keep_their_trunks_still() {
        // Only leaves flutter: trunks must not use the leaf material.
        for m in [pine(), broadleaf(), birch(), oak(), maple()] {
            let first = &m.v[..VERTEX_STRIDE];
            assert_eq!(first[9], MAT_MATT);
            assert!(m.v.chunks(VERTEX_STRIDE).any(|v| v[9] == MAT_LEAF));
        }
    }

    fn pose(crank: f32, stand: f32, tuck: f32) -> RiderPose {
        RiderPose {
            pos: [0.0; 3],
            fwd: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            crank,
            wheel: 0.0,
            jersey: [0.8, 0.2, 0.05],
            stand,
            tuck,
            effort: 1.0,
            time: 0.0,
        }
    }

    /// How far forward of the bottom bracket the right foot is.
    fn right_foot_forward(crank: f32) -> f32 {
        // Forward is -z in `pose`.
        -joints(&pose(crank, 0.0, 0.0)).ball[0][2]
    }

    #[test]
    fn pedals_turn_forwards() {
        // Just past the top the right foot comes forward, and just past
        // the bottom it goes back, as the pedals turn the way the wheels do.
        assert!(right_foot_forward(0.3) > right_foot_forward(0.0));
        assert!(
            right_foot_forward(std::f32::consts::PI + 0.3)
                < right_foot_forward(std::f32::consts::PI)
        );
    }

    #[test]
    fn every_pose_is_well_formed() {
        for (stand, tuck) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.5, 0.5)] {
            for k in 0..8 {
                let p = pose(k as f32, stand, tuck);
                let j = joints(&p);
                let r = bike(&p, &j);
                assert_eq!(r.v.len() % (VERTEX_STRIDE * 3), 0);
                assert!(r.v.iter().all(|v| v.is_finite()), "{stand} {tuck} {k}");
                for m in crate::gfx::body::skinning(&crate::gfx::body::rest_inverse(), &j) {
                    assert!(m.iter().all(|x| x.is_finite()), "{stand} {tuck} {k}");
                }
            }
        }
    }

    #[test]
    fn ellipsoids_turn_with_their_axes() {
        // Long along the first axis, wherever that points.
        let mut m = Mesh::default();
        let axes = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        m.ellipsoid_in([0.0; 3], axes, [0.3, 0.1, 0.05], 6, 12, [1.0; 3]);
        let extent = |k: usize| {
            m.v.chunks(VERTEX_STRIDE)
                .map(|v| v[k].abs())
                .fold(0.0f32, f32::max)
        };
        assert!((extent(2) - 0.3).abs() < 0.01);
        assert!((extent(1) - 0.1).abs() < 0.01);
        assert!((extent(0) - 0.05).abs() < 0.01);
    }

    /// Out of the saddle the bike rocks under the rider, but the body stays
    /// over it: the shoulders sway a few centimetres, and the head goes
    /// with them (a little steadier), not staying still above them.
    #[test]
    fn a_standing_rider_sways_as_one() {
        for effort in [1.0f32, 1.8] {
            let (mut shoulders, mut head) = ([f32::MAX, f32::MIN], [f32::MAX, f32::MIN]);
            for i in 0..64 {
                let mut p = pose(i as f32 / 64.0 * std::f32::consts::TAU, 1.0, 0.0);
                p.fwd = [1.0, 0.0, 0.0];
                p.right = [0.0, 0.0, 1.0];
                p.up = [0.0, 1.0, 0.0];
                p.effort = effort;
                let j = joints(&p);
                for (r, v) in [(&mut shoulders, j.shoulders[2]), (&mut head, j.head[2])] {
                    r[0] = r[0].min(v);
                    r[1] = r[1].max(v);
                }
            }
            let (s, h) = (shoulders[1] - shoulders[0], head[1] - head[0]);
            assert!(
                s < 0.075,
                "effort {effort}: the shoulders sway {:.0} mm",
                s * 1000.0
            );
            assert!(
                h > 0.6 * s && h <= s,
                "effort {effort}: the head sways {:.0} mm with the shoulders' {:.0}",
                h * 1000.0,
                s * 1000.0
            );
        }
    }

    /// The arms reach the bar without stretching, through the whole pedal
    /// stroke, however the bike rocks under a standing rider, wherever the
    /// hands hold the bar.
    #[test]
    fn arms_reach_the_bar_without_stretching() {
        let mut worst = (0.0f32, String::new());
        for grade in [-6.0f32, 0.0, 8.0] {
            for effort in [0.5f32, 1.0, 1.8] {
                for (tuck, stand) in [(0.0, 0.0), (1.0, 0.0), (0.0, 0.5), (0.0, 1.0)] {
                    for i in 0..48 {
                        let crank = i as f32 / 48.0 * std::f32::consts::TAU;
                        let slope = (grade / 100.0).atan();
                        let mut p = pose(crank, stand, tuck);
                        p.fwd = [slope.cos(), slope.sin(), 0.0];
                        p.right = [0.0, 0.0, 1.0];
                        p.up = cross(p.right, p.fwd);
                        p.effort = effort;
                        let j = joints(&p);
                        for k in 0..2 {
                            let stretch = (len(sub(j.wrist[k], j.elbow[k])) - FOREARM)
                                .abs()
                                .max((len(sub(j.elbow[k], j.shoulder[k])) - UPPER_ARM).abs());
                            if stretch > worst.0 {
                                worst = (
                                    stretch,
                                    format!("{grade} %, effort {effort}, tuck {tuck}, stand {stand}, crank {crank:.2}"),
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(
            worst.0 < 0.002,
            "an arm stretched {:.0} mm at {}",
            worst.0 * 1000.0,
            worst.1
        );
    }

    /// Riders keep their wrists near straight: the hand rolls round the
    /// bar to follow the forearm, wherever it holds it (hoods, tops, drops)
    /// and in between.
    #[test]
    fn wrists_stay_near_straight() {
        let mut worst = (0.0f32, String::new());
        for grade in [-6.0f32, 0.0, 4.0, 5.5, 8.0, 12.0] {
            for effort in [0.3f32, 0.8, 0.9, 1.2, 1.45, 1.8] {
                for (tuck, stand) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.0, 0.5), (0.0, 1.0)] {
                    for crank in [0.4f32, 2.0] {
                        let slope = (grade / 100.0).atan();
                        let mut p = pose(crank, stand, tuck);
                        p.fwd = [slope.cos(), slope.sin(), 0.0];
                        p.right = [0.0, 0.0, 1.0];
                        p.up = cross(p.right, p.fwd);
                        p.effort = effort;
                        let j = joints(&p);
                        for k in 0..2 {
                            let fa = norm(sub(j.wrist[k], j.elbow[k]));
                            let hand = norm(sub(j.grip[k], j.wrist[k]));
                            let bend = dot(fa, hand).clamp(-1.0, 1.0).acos().to_degrees();
                            if bend > worst.0 {
                                worst = (
                                    bend,
                                    format!(
                                        "{grade} %, effort {effort}, tuck {tuck}, stand {stand}"
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(
            worst.0 < 40.0,
            "a wrist bent {:.0} degrees at {}",
            worst.0,
            worst.1
        );
    }

    #[test]
    fn knee_ik_keeps_bone_lengths() {
        let k = ik(
            [0.0, 1.0, 0.0],
            [0.1, 0.2, 0.0],
            0.44,
            0.45,
            [1.0, 0.0, 0.0],
        );
        assert!((len(sub(k, [0.0, 1.0, 0.0])) - 0.44).abs() < 1e-3);
        assert!((len(sub(k, [0.1, 0.2, 0.0])) - 0.45).abs() < 1e-3);
        assert!(k[0] > 0.1, "knee bends forward");
    }

    #[test]
    fn pines_are_round_from_above() {
        // The farthest the pine reaches in each of 48 directions...
        let m = pine();
        let mut reach = [0f32; 48];
        for v in m.v.chunks(VERTEX_STRIDE) {
            let a = v[2].atan2(v[0]).rem_euclid(std::f32::consts::TAU);
            let k = (a / std::f32::consts::TAU * 48.0) as usize % 48;
            reach[k] = reach[k].max((v[0] * v[0] + v[2] * v[2]).sqrt());
        }
        // ...averaged over each eighth of the way round: the branch tips
        // are ragged, but no side may reach out further than the others.
        let mean = reach.iter().sum::<f32>() / 48.0;
        for side in 0..8 {
            let r = reach[side * 6..side * 6 + 6].iter().sum::<f32>() / 6.0;
            assert!(
                r < mean * 1.08,
                "side at {} deg sticks out: {r} (mean {mean})",
                side * 45
            );
            assert!(
                r > mean * 0.85,
                "side at {} deg dented: {r} (mean {mean})",
                side * 45
            );
        }
    }

    #[test]
    fn trees_stay_cheap_to_draw() {
        // Close trees are drawn a few hundred at a time, and again for
        // their shadows: keep each model within a budget of triangles.
        for (name, m, budget) in [
            ("pine", pine(), 1000),
            ("broadleaf", broadleaf(), 2000),
            ("birch", birch(), 1500),
            ("oak", oak(), 2000),
            ("maple", maple(), 2000),
            ("pine far", pine_far(), 120),
            ("broadleaf far", broadleaf_far(), 300),
            // Few (a handful in view), but drawn as they are all the way out.
            ("farmhouse", super::super::buildings::farmhouse(), 2600),
            (
                "two-storey house",
                super::super::buildings::townhouse(),
                2600,
            ),
            ("barn", super::super::buildings::barn(), 1600),
            ("shed", super::super::buildings::shed(), 400),
            // Many in view along the fields, though small.
            ("wall piece", super::super::fields::stone_wall(), 1300),
            (
                "wall piece far",
                super::super::fields::stone_wall_far(),
                150,
            ),
            ("bale", super::super::fields::hay_bale(), 700),
        ] {
            let tris = m.vertex_count() / 3;
            println!("{name}: {tris} triangles");
            assert!(tris <= budget, "{name}: {tris} triangles");
        }
    }
}
