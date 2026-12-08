// Land, road, trees and walls, grass: G-buffer and shadow-map passes.

struct View {
    vp: mat4x4f,
    eye: vec4f,
    info: vec4f,   // x: 1 for a shadow view
};

struct Thing {
    pos: vec3f,
    scale: f32,
    yaw: f32,
    kind: u32,
    seed: f32,
    pad: f32,
};

struct Blade {
    pos: vec3f,
    packed: u32,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var<uniform> V: View;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var samp_clamp: sampler;
@group(0) @binding(4) var near_h: texture_2d<f32>;
@group(0) @binding(5) var near_mask: texture_2d<f32>;
@group(0) @binding(6) var far_h: texture_2d<f32>;
@group(0) @binding(7) var albedo_tex: texture_2d_array<f32>;
@group(0) @binding(8) var nrm_tex: texture_2d_array<f32>;
@group(0) @binding(9) var<storage, read> things: array<Thing>;
@group(0) @binding(10) var<storage, read> visible: array<u32>;
@group(0) @binding(11) var<storage, read> blades: array<Blade>;

struct GOut {
    @location(0) albedo: vec4f,
    @location(1) normal: vec4f,
    @location(2) motion: vec2f,
    @location(3) mat: vec4f,   // r ao, g wet (reflective), b specular, a translucency
};

fn motion(cur: vec4f, prev: vec4f) -> vec2f {
    let a = cur.xy / cur.w;
    let b = prev.xy / prev.w;
    return (a - b) * vec2f(0.5, -0.5);
}

fn land_height(xz: vec2f) -> f32 {
    let nh = F.region.x;
    if (all(abs(xz) < vec2f(nh - 1.0))) {
        return textureSampleLevel(near_h, samp_clamp, (xz + nh) / (2.0 * nh), 0.0).r;
    }
    let fh = F.region.z;
    return textureSampleLevel(far_h, samp_clamp, (xz + fh) / (2.0 * fh), 0.0).r;
}

// Unpack a tangent-space normal and lay it on a surface whose tangent
// frame is (t, b, n).
fn tnormal(s: vec4f, t: vec3f, b: vec3f, n: vec3f, k: f32) -> vec3f {
    let m = s.xyz * 2.0 - 1.0;
    return normalize(n * m.z + (t * m.x + b * m.y) * k);
}

// ============================================================ land

struct LandIn {
    @location(0) local: vec3f,   // u, v in the chunk, 1 on the skirt
    @location(1) chunk: vec4f,   // origin x, z, size, vertex spacing
};

struct LandOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) cur: vec4f,
    @location(3) prev: vec4f,
    @location(4) far: f32,
};

@vertex
fn land_vs(v: LandIn) -> LandOut {
    let xz = v.chunk.xy + v.local.xy * v.chunk.z;
    let e = v.chunk.w;
    var h = land_height(xz) - v.local.z * max(e * 1.5, 3.0);
    let hx = land_height(xz + vec2f(e, 0.0)) - land_height(xz - vec2f(e, 0.0));
    let hz = land_height(xz + vec2f(0.0, e)) - land_height(xz - vec2f(0.0, e));
    let world = vec3f(xz.x, h, xz.y);
    var o: LandOut;
    o.clip = V.vp * vec4f(world, 1.0);
    o.world = world;
    o.normal = normalize(vec3f(-hx, 2.0 * e, -hz));
    o.cur = F.view_proj_nj * vec4f(world, 1.0);
    o.prev = F.prev_view_proj_nj * vec4f(world, 1.0);
    o.far = select(0.0, 1.0, e > 16.0);
    return o;
}

fn triplanar(layer: i32, p: vec3f, n: vec3f, scale: f32) -> vec4f {
    var w = pow(abs(n), vec3f(4.0));
    w /= (w.x + w.y + w.z);
    let a = textureSample(albedo_tex, samp, p.zy * scale, layer);
    let b = textureSample(albedo_tex, samp, p.xz * scale, layer);
    let c = textureSample(albedo_tex, samp, p.xy * scale, layer);
    return a * w.x + b * w.y + c * w.z;
}

fn triplanar_n(layer: i32, p: vec3f, n: vec3f, scale: f32) -> vec4f {
    var w = pow(abs(n), vec3f(4.0));
    w /= (w.x + w.y + w.z);
    let a = textureSample(nrm_tex, samp, p.zy * scale, layer);
    let b = textureSample(nrm_tex, samp, p.xz * scale, layer);
    let c = textureSample(nrm_tex, samp, p.xy * scale, layer);
    // Whiteout blend of each projection's normal into world space.
    let na = a.xyz * 2.0 - 1.0;
    let nb = b.xyz * 2.0 - 1.0;
    let nc = c.xyz * 2.0 - 1.0;
    let wa = vec3f(0.0, na.y, na.x) * 0.8;
    let wb = vec3f(nb.x, 0.0, nb.y) * 0.8;
    let wc = vec3f(nc.x, nc.y, 0.0) * 0.8;
    let nn = normalize(n + wa * w.x + wb * w.y + wc * w.z);
    return vec4f(nn, a.w * w.x + b.w * w.y + c.w * w.z);
}

@fragment
fn land_fs(i: LandOut) -> GOut {
    let xz = i.world.xz;
    let nh = F.region.x;
    let inside = all(abs(xz) < vec2f(nh));
    let m = textureSampleLevel(near_mask, samp_clamp, (xz + nh) / (2.0 * nh), 0.0);
    let road_d = select(64.0, m.r * 64.0, inside);
    var forest = m.g;
    if (!inside) {
        forest = forest_at(xz);
    }
    let dry = select(0.35 + 0.3 * vnoise(xz * 0.004), m.b, inside);
    let dist = length(i.world - F.cam_pos.xyz);
    // Normal per pixel from the height maps: the far grid's vertices are
    // 32 m apart, too coarse to light a ridge by.
    let e = select(1.5, 20.0, i.far > 0.5 || dist > 1200.0);
    let phx = land_height(xz + vec2f(e, 0.0)) - land_height(xz - vec2f(e, 0.0));
    let phz = land_height(xz + vec2f(0.0, e)) - land_height(xz - vec2f(0.0, e));
    let gn = normalize(vec3f(-phx, 2.0 * e, -phz));

    let macro_a = fbm2(xz * 0.013, 3);
    let macro_b = vnoise(xz * 0.0021);
    // Ground at two scales, the second turned, to break the tiling.
    let uv2 = mat2x2f(0.8, 0.6, -0.6, 0.8) * xz;
    let g1 = textureSample(albedo_tex, samp, xz / 2.6, 0);
    let g2 = textureSample(albedo_tex, samp, uv2 / 9.0, 0);
    var ground = mix(g1.rgb, g2.rgb, 0.45);
    ground *= mix(vec3f(1.0), vec3f(1.35, 1.1, 0.55), dry * 0.75);
    ground *= 0.75 + 0.5 * macro_a;
    // Leaf litter under the woods.
    ground = mix(ground, ground * vec3f(0.5, 0.38, 0.26), forest * 0.85);
    ground = mix(ground, vec3f(0.12, 0.15, 0.05), smoothstep(250.0, 1600.0, dist) * 0.45);
    // Far off, woods read as their canopy: dark between the cards, and on
    // past the trees' reach.
    let canopy = forest * (1.0 - smoothstep(1050.0, 1150.0, i.world.y)) * (1.0 - smoothstep(0.35, 0.5, 1.0 - gn.y));
    ground = mix(ground, vec3f(0.045, 0.07, 0.03), canopy * smoothstep(500.0, 2000.0, dist) * 0.85);

    // Alpine grass above the trees, thinner and straw coloured.
    ground *= mix(vec3f(1.0), vec3f(1.12, 1.0, 0.72), smoothstep(950.0, 1150.0, i.world.y));

    let slope = 1.0 - gn.y;
    let rock_w = smoothstep(0.30, 0.52, slope + (macro_a - 0.5) * 0.2 + smoothstep(900.0, 1500.0, i.world.y) * 0.4);
    // Rock at three sizes, so cliffs far off keep the ledges and gullies a
    // 16 m height map can't hold: 4.5 m tiles near, 70 m and 400 m far.
    let mid_r = smoothstep(120.0, 500.0, dist);
    let big_r = smoothstep(1200.0, 4500.0, dist);
    let rn0 = triplanar_n(1, i.world, gn, 0.22);
    let rn1 = triplanar_n(1, i.world, gn, 0.22 / 16.0);
    let rn2 = triplanar_n(1, i.world, gn, 0.22 / 90.0);
    let nr = normalize(gn + (rn0.xyz - gn) * (1.0 - mid_r) + (rn1.xyz - gn) * 1.7 * mid_r * (1.0 - 0.5 * big_r) + (rn2.xyz - gn) * 2.2 * big_r);
    let ra0 = triplanar(1, i.world, gn, 0.22).rgb;
    let ra1 = triplanar(1, i.world, gn, 0.22 / 16.0).rgb;
    let ra2 = triplanar(1, i.world, gn, 0.22 / 90.0).rgb;
    let ra = mix(mix(ra0, ra1, mid_r * 0.7), ra2, big_r * 0.6);
    // Strata: bands of harder and softer stone, warped along the hill.
    let warp = fbm2(xz * 0.0013, 3) * 110.0;
    let st1 = sin((i.world.y + warp) * 0.11) * 0.5 + 0.5;
    let st2 = sin((i.world.y + warp * 0.6) * 0.37 + 1.7) * 0.5 + 0.5;
    let band = mix(0.74, 1.12, st1) * mix(0.9, 1.06, st2);
    let rock_tint = mix(vec3f(1.0, 0.97, 0.92), vec3f(1.1, 0.93, 0.78), smoothstep(0.55, 0.9, st2) * 0.7);
    // Gullies the detail normal leans away from sit darker.
    let cavity = smoothstep(0.55, 0.97, dot(nr, gn));
    let rock = ra * mix(0.9, 1.2, macro_b) * band * rock_tint * mix(0.62, 1.0, cavity);
    // Snow above about 1150 m, lying on the ledges, off the steep faces.
    let snow_slope = 1.0 - nr.y;
    let snow_w = smoothstep(1120.0, 1240.0, i.world.y + macro_a * 160.0 + (st1 - 0.5) * 50.0) * (1.0 - smoothstep(0.42, 0.7, snow_slope));

    // Gravel just off the seal.
    let gravel_w = 1.0 - smoothstep(3.6 + 0.9, 3.6 + 1.6, road_d + (vnoise(xz * 1.7) - 0.5) * 0.7);
    let gravel = textureSample(albedo_tex, samp, xz / 1.4, 1).rgb * vec3f(0.95, 0.88, 0.78);

    var albedo = mix(ground, rock, rock_w);
    albedo = mix(albedo, gravel, gravel_w);
    albedo = mix(albedo, vec3f(0.86, 0.88, 0.92), snow_w);

    let nt = textureSample(nrm_tex, samp, xz / 2.6, 0);
    var n = tnormal(nt, vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, 1.0), gn, 0.6);
    n = normalize(mix(n, nr, rock_w));
    n = normalize(mix(n, normalize(mix(gn, nr, 0.35)), snow_w));
    let rough = mix(mix(mix(0.9, mix(rn0.w, 0.85, mid_r), rock_w), 0.75, gravel_w), 0.6, snow_w);

    var o: GOut;
    o.albedo = vec4f(albedo, 1.0);
    o.normal = vec4f(n, rough);
    o.motion = motion(i.cur, i.prev);
    // Ground under grass sits in the blades' shade.
    let under = select(0.0, 1.0 - smoothstep(F.params2.z * 0.7, F.params2.z, dist), has(F_GRASS) && road_d > 4.0);
    o.mat = vec4f(mix(1.0, 0.6, under * (1.0 - gravel_w)), 0.0, 0.5, 0.0);
    if (i.far > 0.5 && inside) {
        discard;
    }
    return o;
}

@vertex
fn land_shadow_vs(v: LandIn) -> @builtin(position) vec4f {
    let xz = v.chunk.xy + v.local.xy * v.chunk.z;
    let h = land_height(xz) - v.local.z * max(v.chunk.w * 1.5, 3.0);
    return V.vp * vec4f(xz.x, h, xz.y, 1.0);
}

// ============================================================ road

struct RoadIn {
    @location(0) pos: vec3f,
    @location(1) uv: vec2f,
};

struct RoadOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) uv: vec2f,
    @location(2) cur: vec4f,
    @location(3) prev: vec4f,
};

@vertex
fn road_vs(v: RoadIn) -> RoadOut {
    var o: RoadOut;
    o.clip = V.vp * vec4f(v.pos, 1.0);
    o.world = v.pos;
    o.uv = v.uv;
    o.cur = F.view_proj_nj * vec4f(v.pos, 1.0);
    o.prev = F.prev_view_proj_nj * vec4f(v.pos, 1.0);
    return o;
}

@fragment
fn road_fs(i: RoadOut) -> GOut {
    let across = i.uv.x;
    let along = i.uv.y;
    let half = 3.6;
    // Road frame from screen derivatives of the world position and uv.
    let dpx = dpdx(i.world);
    let dpy = dpdy(i.world);
    let dux = dpdx(i.uv);
    let duy = dpdy(i.uv);
    let gn = normalize(cross(dpy, dpx));
    let n0 = select(gn, -gn, gn.y < 0.0);
    let det = dux.x * duy.y - dux.y * duy.x;
    var t = normalize((dpx * duy.y - dpy * dux.y) * sign(det));
    t = normalize(t - n0 * dot(t, n0));
    let b = cross(n0, t);

    let uv1 = vec2f(across, along) / 3.2;
    let uv2 = mat2x2f(0.8, 0.6, -0.6, 0.8) * vec2f(across, along) / 10.0;
    let a1 = textureSample(albedo_tex, samp, uv1, 2);
    let a2 = textureSample(albedo_tex, samp, uv2, 2);
    let nt = textureSample(nrm_tex, samp, uv1, 2);
    var albedo = mix(a1.rgb, a2.rgb, 0.4) * 0.45;
    albedo *= 0.85 + 0.3 * fbm2(vec2f(across, along) * 0.08, 3);
    var rough = mix(0.78, nt.w, 0.5);
    // Polished wheel paths catch the low sun.
    let wheel = exp(-pow((abs(across) - 1.75) / 0.45, 2.0)) + 0.6 * exp(-pow((abs(across) - 0.4) / 0.35, 2.0));
    rough = mix(rough, 0.42, clamp(wheel, 0.0, 1.0) * 0.7);
    albedo *= 1.0 - 0.12 * clamp(wheel, 0.0, 1.0);

    // Paint: edge lines and a dashed centre line, a little worn.
    let wear = smoothstep(0.25, 0.6, fbm2(vec2f(across, along) * vec2f(6.0, 1.3), 3));
    let edge = 1.0 - smoothstep(0.0, 0.015, abs(abs(across) - (half - 0.25)) - 0.06);
    let dash = step(fract(along / 9.0), 0.36) * (1.0 - smoothstep(0.0, 0.015, abs(across) - 0.06));
    let paint = max(edge, dash) * wear;
    albedo = mix(albedo, vec3f(0.78, 0.78, 0.74), paint);
    rough = mix(rough, 0.55, paint);

    // Gravel lip past the seal.
    let lip = smoothstep(half, half + 0.08, abs(across));
    let gravel = textureSample(albedo_tex, samp, vec2f(across, along) / 1.4, 1).rgb * vec3f(0.95, 0.88, 0.78);
    albedo = mix(albedo, gravel, lip);
    rough = mix(rough, 0.85, lip);

    var n = tnormal(nt, t, b, n0, 0.8);

    // Rain: the whole road darkens and turns glossy; puddles sit in the
    // wheel ruts and the dips.
    let wet = F.params.x;
    let p = i.world.xz;
    let puddle_noise = fbm2(p * 0.42, 4) + 0.25 * clamp(wheel, 0.0, 1.0) - 0.1 * lip;
    let puddle = smoothstep(0.52, 0.6, puddle_noise) * smoothstep(0.15, 0.6, wet) * (1.0 - paint * 0.7);
    let damp = wet * (1.0 - lip * 0.6);
    albedo *= mix(1.0, 0.55, damp);
    rough = mix(rough, mix(0.32, 0.22, clamp(wheel, 0.0, 1.0)), damp);
    rough = mix(rough, 0.02, puddle);
    n = normalize(mix(n, n0, max(puddle, damp * 0.6)));
    albedo *= mix(1.0, 0.75, puddle);

    var o: GOut;
    o.albedo = vec4f(albedo, 1.0);
    o.normal = vec4f(n, rough);
    o.motion = motion(i.cur, i.prev);
    o.mat = vec4f(1.0, max(puddle, damp * 0.75), 0.5 + 0.5 * puddle, 0.0);
    return o;
}

// ============================================================ trees and walls

struct MeshIn {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) mat: u32,
};

struct MeshOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) mat: u32,
    @location(4) cur: vec4f,
    @location(5) prev: vec4f,
    @location(6) centre: vec3f,
    @location(7) @interpolate(flat) seed: f32,
};

// Each tree its own height and a slight lean, the same in every pass.
fn shape_local(p: vec3f, th: Thing, mat: u32) -> vec3f {
    var q = p;
    if (th.kind < 3u) {
        q.y *= 0.86 + 0.34 * fract(th.seed * 7.13);
        if ((mat & M_CARD) == 0u) {
            let lean = (vec2f(fract(th.seed * 3.71), fract(th.seed * 5.37)) - 0.5) * 0.09;
            q.x += q.y * lean.x;
            q.z += q.y * lean.y;
        }
    }
    return q * th.scale;
}

fn yaw_rot(p: vec3f, c: f32, s: f32) -> vec3f {
    return vec3f(p.x * c + p.z * s, p.y, -p.x * s + p.z * c);
}

// Each grown species' height at scale 1 (treegen prints them).
fn tree_h(kind: u32) -> f32 {
    return select(select(select(select(1.0, 2.0, kind == 4u), 17.0, kind == 2u), 15.9, kind == 1u), 13.0, kind == 0u);
}

// Bark colour per species, as treegen's BARK_TINT.
fn bark_tint(kind: u32) -> vec3f {
    return select(
        select(vec3f(0.4, 0.29, 0.23), vec3f(0.5, 0.49, 0.46), kind == 1u),
        vec3f(0.36, 0.31, 0.27),
        kind == 0u,
    );
}

fn tree_wind(local: vec3f, n: vec3f, mat: u32, th: Thing, t: f32) -> vec3f {
    if (th.kind == 3u || th.kind == 6u) {
        return vec3f(0.0);
    }
    let height = tree_h(th.kind) * th.scale;
    let hf = clamp(local.y / height, 0.0, 1.2);
    let g = gust(th.pos.xz, t);
    let dir = vec3f(F.wind.x, 0.0, F.wind.y);
    let side = vec3f(-F.wind.y, 0.0, F.wind.x);
    var off = dir * hf * hf * g * 0.32 * height / 10.0;
    off += side * hf * hf * sin(t * 1.1 + th.seed * 6.28) * 0.06 * g;
    // Branches sway more out toward their tips.
    let reach = length(local.xz) / (0.45 * height);
    off += dir * reach * reach * sin(t * 1.7 + th.seed * 9.0 + local.y * 0.3) * 0.08 * g;
    if ((mat & M_FOLIAGE) != 0u && (mat & M_CARD) == 0u) {
        let ph = dot(local, vec3f(1.3, 0.7, 1.1)) + th.seed * 40.0;
        off += n * sin(t * 6.3 + ph) * 0.035 * (0.3 + g);
        off += dir * sin(t * 2.1 + ph * 0.3) * 0.05 * g;
    }
    return off;
}

// Far cards turn to face the camera, so the crown never shows edge-on.
fn thing_yaw(th: Thing, mat: u32) -> f32 {
    if ((mat & M_CARD) != 0u) {
        let d = F.cam_pos.xz - th.pos.xz;
        return atan2(d.x, d.y);
    }
    return th.yaw;
}

@vertex
fn mesh_vs(v: MeshIn, @builtin(instance_index) ii: u32) -> MeshOut {
    let th = things[visible[ii]];
    let yaw = thing_yaw(th, v.mat);
    let c = cos(yaw);
    let s = sin(yaw);
    let local = shape_local(v.pos, th, v.mat);
    let t = F.cam_pos.w;
    let dt = F.cam_fwd.w;
    let wn = yaw_rot(v.normal, c, s);
    let base = yaw_rot(local, c, s) + th.pos;
    let world = base + tree_wind(local, wn, v.mat, th, t);
    let prev = base + tree_wind(local, wn, v.mat, th, t - dt);
    var o: MeshOut;
    o.clip = V.vp * vec4f(world, 1.0);
    o.world = world;
    o.normal = wn;
    o.uv = v.uv;
    o.mat = v.mat;
    o.cur = F.view_proj_nj * vec4f(world, 1.0);
    o.prev = F.prev_view_proj_nj * vec4f(prev, 1.0);
    o.centre = th.pos + vec3f(0.0, 6.5 * th.scale, 0.0);
    o.seed = th.seed;
    return o;
}

fn cut_alpha(a: f32, uv: vec2f) -> f32 {
    // Keep thin leaves crisp at a distance: sharpen the edge to one pixel.
    return (a - 0.5) / max(fwidth(a), 1e-4) + 0.5;
}

@fragment
fn mesh_fs(i: MeshOut, @builtin(front_facing) ff: bool) -> GOut {
    let layer = i32(i.mat & 255u);
    let baked = (i.mat & M_BAKED) != 0u;
    let bao = f32(i.mat >> 24u) / 255.0;
    var gn = normalize(i.normal);
    if (!ff && !baked) {
        gn = -gn;
    }
    let tex = textureSample(albedo_tex, samp, i.uv, layer);
    let ntex = textureSample(nrm_tex, samp, i.uv, layer);
    let tri = triplanar(1, i.world, gn, 0.45);
    let trin = triplanar_n(1, i.world, gn, 0.45);
    let cut = cut_alpha(tex.a, i.uv);
    // Bark frame from screen derivatives (worked out here, in uniform flow).
    let dpx = dpdx(i.world);
    let dpy = dpdy(i.world);
    let dux = dpdx(i.uv);
    let duy = dpdy(i.uv);
    var albedo = tex.rgb;
    var n = gn;
    var rough = ntex.w;
    var trans = 0.0;
    var ao = 1.0;
    if ((i.mat & M_TRIPLANAR) != 0u) {
        albedo = tri.rgb * 0.9;
        n = trin.xyz;
        rough = trin.w;
        // Stones darken toward the ground.
        ao = mix(0.55, 1.0, smoothstep(0.0, 0.9, i.world.y - land_height(i.world.xz)));
    } else if ((i.mat & M_CARD) != 0u) {
        // A far card: the full tree's normals and shade, painted in.
        let t = normalize(vec3f(gn.z, 0.0, -gn.x));
        let nl = ntex.xyz * 2.0 - 1.0;
        n = normalize(t * nl.x + vec3f(0.0, nl.y, 0.0) + gn * nl.z);
        rough = 0.6;
        trans = 0.85;
        ao = ntex.w;
        let hue = fract(i.seed * 13.7);
        let val = 0.78 + 0.4 * fract(i.seed * 29.1);
        albedo *= mix(vec3f(0.72, 0.92, 0.66), vec3f(1.0, 1.0, 0.62), hue) * val;
    } else if ((i.mat & M_FOLIAGE) != 0u) {
        if (baked) {
            // Grown trees: the normal already leans to the crown's.
            n = gn;
            ao = bao;
        } else {
            // Foliage shades as a soft ball, so the crown reads as one shape.
            let sph = normalize(i.world - i.centre + vec3f(0.0, 1.0, 0.0));
            n = normalize(mix(gn, sph, 0.65));
            ao = mix(0.45, 1.0, clamp(dot(sph, vec3f(0.0, 1.0, 0.0)) * 0.5 + 0.6, 0.0, 1.0));
        }
        rough = 0.6;
        trans = 0.85;
        // No two crowns quite the same green.
        let hue = fract(i.seed * 13.7);
        let val = 0.78 + 0.4 * fract(i.seed * 29.1);
        albedo *= mix(vec3f(0.72, 0.92, 0.66), vec3f(1.0, 1.0, 0.62), hue) * val;
    } else {
        let det = dux.x * duy.y - dux.y * duy.x;
        var t = (dpx * duy.y - dpy * dux.y) * sign(det);
        t = normalize(t - gn * dot(t, gn) + vec3f(1e-5));
        let b = cross(gn, t);
        n = tnormal(ntex, t, b, gn, 1.0);
        // The bark material's own tint (baseColorFactor in the glb).
        albedo *= bark_tint((i.mat >> 16u) & 3u) * (0.8 + 0.4 * fract(i.seed * 17.3));
        ao = mix(0.5, 1.0, smoothstep(0.0, 3.0, i.world.y - land_height(i.world.xz)));
        if (baked) {
            ao *= bao;
        }
    }
    var o: GOut;
    o.albedo = vec4f(albedo, 1.0);
    o.normal = vec4f(n, rough);
    o.motion = motion(i.cur, i.prev);
    o.mat = vec4f(ao, 0.0, 0.5, trans);
    if ((i.mat & M_ALPHA) != 0u && cut < 0.5) {
        discard;
    }
    return o;
}

struct MeshShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) mat: u32,
};

@vertex
fn mesh_shadow_vs(v: MeshIn, @builtin(instance_index) ii: u32) -> MeshShadowOut {
    let th = things[visible[ii]];
    let yaw = thing_yaw(th, v.mat);
    let c = cos(yaw);
    let s = sin(yaw);
    let local = shape_local(v.pos, th, v.mat);
    let wn = yaw_rot(v.normal, c, s);
    let world = yaw_rot(local, c, s) + th.pos + tree_wind(local, wn, v.mat, th, F.cam_pos.w);
    var o: MeshShadowOut;
    o.clip = V.vp * vec4f(world, 1.0);
    o.uv = v.uv;
    o.mat = v.mat;
    return o;
}

@fragment
fn mesh_shadow_fs(i: MeshShadowOut) {
    let a = textureSample(albedo_tex, samp, i.uv, i32(i.mat & 255u)).a;
    if ((i.mat & M_ALPHA) != 0u && a < 0.5) {
        discard;
    }
}

// ============================================================ grass

struct GrassOut {
    @builtin(position) clip: vec4f,
    @location(0) normal: vec3f,
    @location(1) colour: vec3f,
    @location(2) t: f32,
    @location(3) cur: vec4f,
    @location(4) prev: vec4f,
};

struct BladeShape {
    pos: vec3f,
    normal: vec3f,
    t: f32,
};

fn blade_shape(b: Blade, vi: u32, time: f32) -> BladeShape {
    let yaw = f32(b.packed & 255u) / 255.0 * 6.2831853;
    let h = 0.1 + f32((b.packed >> 8u) & 255u) / 255.0 * 0.95;
    let w = 0.008 + f32((b.packed >> 16u) & 255u) / 255.0 * 0.09;
    let lean = f32((b.packed >> 24u) & 15u) / 15.0;
    let seg = vi / 2u;
    var t = f32(seg) / 3.0;
    t = t * (1.4 - 0.4 * t);
    var side = select(-1.0, 1.0, (vi & 1u) == 1u);
    if (vi >= 6u) {
        t = 1.0;
        side = 0.0;
    }
    let facing = vec2f(cos(yaw), sin(yaw));
    let g = gust(b.pos.xz, time);
    let sway = sin(time * 2.3 + b.pos.x * 0.7 + b.pos.z * 0.9) * 0.15;
    let bend_dir = normalize(facing * lean * 0.6 + F.wind.xy * (g + sway) + vec2f(1e-4, 0.0));
    let bend = clamp(lean * 0.45 + (g + sway) * 0.8, 0.0, 1.2);
    let up = vec3f(0.0, 1.0, 0.0);
    let p0 = b.pos;
    let p1 = p0 + up * h * 0.55;
    let p2 = p0 + up * h * (1.0 - 0.38 * bend * bend) + vec3f(bend_dir.x, 0.0, bend_dir.y) * h * 0.6 * bend;
    let u = 1.0 - t;
    let pos = u * u * p0 + 2.0 * u * t * p1 + t * t * p2;
    let d = normalize(2.0 * u * (p1 - p0) + 2.0 * t * (p2 - p1));
    let sidev = vec3f(-facing.y, 0.0, facing.x);
    var o: BladeShape;
    o.pos = pos + sidev * side * w * 0.5 * pow(1.0 - t, 0.6);
    let nn = normalize(cross(sidev, d));
    o.normal = normalize(nn + sidev * side * 0.5);
    o.t = t;
    return o;
}

@vertex
fn grass_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> GrassOut {
    let b = blades[ii];
    let t = F.cam_pos.w;
    let s = blade_shape(b, vi, t);
    let p = blade_shape(b, vi, t - F.cam_fwd.w);
    let dry = f32((b.packed >> 28u) & 15u) / 15.0;
    let hv = hash21(b.pos.xz * 13.7);
    let base = mix(vec3f(0.03, 0.075, 0.012), vec3f(0.07, 0.065, 0.025), dry * 0.6);
    let tip = mix(mix(vec3f(0.12, 0.30, 0.035), vec3f(0.22, 0.37, 0.06), hv), vec3f(0.36, 0.33, 0.12), dry * 0.6);
    var o: GrassOut;
    o.clip = V.vp * vec4f(s.pos, 1.0);
    o.normal = s.normal;
    o.colour = mix(base, tip, s.t) * (0.85 + 0.3 * hash21(b.pos.zx * 7.1));
    o.t = s.t;
    o.cur = F.view_proj_nj * vec4f(s.pos, 1.0);
    o.prev = F.prev_view_proj_nj * vec4f(p.pos, 1.0);
    return o;
}

@fragment
fn grass_fs(i: GrassOut, @builtin(front_facing) ff: bool) -> GOut {
    var n = normalize(i.normal);
    if (!ff) {
        n = -n;
    }
    // Lean the normal up a little: a field of blades reads as a surface.
    n = normalize(n + vec3f(0.0, 0.6, 0.0));
    var o: GOut;
    o.albedo = vec4f(i.colour, 1.0);
    o.normal = vec4f(n, 0.55);
    o.motion = motion(i.cur, i.prev);
    o.mat = vec4f(mix(0.3, 1.0, i.t * i.t), 0.0, 0.45, 0.9);
    return o;
}

@vertex
fn grass_shadow_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> @builtin(position) vec4f {
    let s = blade_shape(blades[ii], vi, F.cam_pos.w);
    return V.vp * vec4f(s.pos, 1.0);
}
