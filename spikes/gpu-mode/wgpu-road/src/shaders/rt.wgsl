// Ray-traced sky and bounce light. For each pixel (at half size) one ray
// leaves the surface in a cosine-weighted direction. If it escapes, it
// brings the sky's light from that direction; if it hits a tree, wall,
// shrub or the land, the hit point is lit by the sun (a second ray says
// whether it sees the sun) and the sky, and sends its colour back. The
// noisy result is settled over frames (rt_accum), and the lighting pass
// uses it in place of the sky light and screen-space AO.

struct Atmo {
    sh: array<vec4f, 9>,
    sun: vec4f,
    zenith: vec4f,
    horizon: vec4f,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var acc: acceleration_structure;
@group(0) @binding(2) var<storage, read> rt_vb: array<f32>;
@group(0) @binding(3) var<storage, read> rt_ib: array<u32>;
@group(0) @binding(4) var<storage, read> rt_mesh: array<vec4u>;
@group(0) @binding(5) var albedo_arr: texture_2d_array<f32>;
@group(0) @binding(6) var samp: sampler;
@group(0) @binding(7) var depth_t: texture_depth_2d;
@group(0) @binding(8) var normal_t: texture_2d<f32>;
@group(0) @binding(9) var sky_tex: texture_2d<f32>;
@group(0) @binding(10) var<storage, read> atmo: Atmo;
@group(0) @binding(11) var samp_clamp: sampler;
@group(0) @binding(12) var raw_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(13) var raw_in: texture_2d<f32>;
@group(0) @binding(14) var hist_in: texture_2d<f32>;
@group(0) @binding(15) var acc_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(16) var motion_t: texture_2d<f32>;
@group(0) @binding(17) var mat_t: texture_2d<f32>;
@group(0) @binding(18) var sh_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(19) var refl_out: texture_storage_2d<rgba16float, write>;

// Floats per vertex: pos 3, normal 3, uv 2, material 1.
const VW: u32 = 9u;
const MASK_THINGS: u32 = 1u;
const MASK_LAND: u32 = 2u;
// The bounce rays' reach: beyond it the sky is taken as seen.
const REACH: f32 = 80.0;

fn sh_eval(n: vec3f) -> vec3f {
    let s = atmo.sh;
    let r = s[0].rgb * 0.282095
        + s[1].rgb * 0.488603 * n.y + s[2].rgb * 0.488603 * n.z + s[3].rgb * 0.488603 * n.x
        + s[4].rgb * 1.092548 * n.x * n.y + s[5].rgb * 1.092548 * n.y * n.z
        + s[6].rgb * 0.315392 * (3.0 * n.z * n.z - 1.0)
        + s[7].rgb * 1.092548 * n.x * n.z + s[8].rgb * 0.546274 * (n.x * n.x - n.y * n.y);
    return max(r, vec3f(0.0));
}

fn sky_radiance(dir: vec3f) -> vec3f {
    if (dir.y < -0.03) {
        // Below the horizon and out of reach: land lit by sun and sky, as
        // the sky light's own projection takes it.
        let sun = F.sun_dir.xyz;
        return vec3f(0.09, 0.1, 0.05) / PI * (atmo.sun.rgb * max(sun.y, 0.0) + atmo.zenith.rgb * PI * 0.8);
    }
    return textureSampleLevel(sky_tex, samp_clamp, skyview_uv(dir, F.sun_dir.xyz), 0.0).rgb;
}

fn vtx(i: u32, k: u32) -> f32 {
    return rt_vb[i * VW + k];
}

struct Tri {
    i0: u32,
    i1: u32,
    i2: u32,
};

fn tri_of(mesh: u32, geom: u32, prim: u32) -> Tri {
    let m = rt_mesh[mesh];
    let first = select(m.y, m.z, geom == 1u);
    let t = first + prim * 3u;
    return Tri(m.x + rt_ib[t], m.x + rt_ib[t + 1u], m.x + rt_ib[t + 2u]);
}

fn uv_of(t: Tri, b: vec2f) -> vec2f {
    let w = 1.0 - b.x - b.y;
    let u = vtx(t.i0, 6u) * w + vtx(t.i1, 6u) * b.x + vtx(t.i2, 6u) * b.y;
    let v = vtx(t.i0, 7u) * w + vtx(t.i1, 7u) * b.x + vtx(t.i2, 7u) * b.y;
    return vec2f(u, v);
}

// Cut-out leaves: a candidate hit counts only where the leaf texture is
// solid, as the G-buffer pass cuts them.
fn solid(c: RayIntersection) -> bool {
    let t = tri_of(c.instance_custom_data, c.geometry_index, c.primitive_index);
    let mat = bitcast<u32>(vtx(t.i0, 8u));
    let a = textureSampleLevel(albedo_arr, samp, uv_of(t, c.barycentrics), i32(mat & 255u), 2.0).a;
    return a >= 0.5;
}

fn trace(o: vec3f, d: vec3f, tmax: f32, mask: u32, any_hit: bool) -> RayIntersection {
    var rq: ray_query;
    let flags = select(0u, RAY_FLAG_TERMINATE_ON_FIRST_HIT, any_hit);
    rayQueryInitialize(&rq, acc, RayDesc(flags, mask, 0.0, tmax, o, d));
    while (rayQueryProceed(&rq)) {
        let c = rayQueryGetCandidateIntersection(&rq);
        if (c.kind == RAY_QUERY_INTERSECTION_TRIANGLE && solid(c)) {
            rayQueryConfirmIntersection(&rq);
        }
    }
    return rayQueryGetCommittedIntersection(&rq);
}

// The light a hit point sends back along the ray.
fn hit_light(h: RayIntersection, o: vec3f, d: vec3f) -> vec3f {
    let p = o + d * h.t;
    let land = rt_mesh[h.instance_custom_data].w == 1u;
    let t = tri_of(h.instance_custom_data, h.geometry_index, h.primitive_index);
    let b = h.barycentrics;
    let w = 1.0 - b.x - b.y;
    let nl = vec3f(vtx(t.i0, 3u), vtx(t.i0, 4u), vtx(t.i0, 5u)) * w
        + vec3f(vtx(t.i1, 3u), vtx(t.i1, 4u), vtx(t.i1, 5u)) * b.x
        + vec3f(vtx(t.i2, 3u), vtx(t.i2, 4u), vtx(t.i2, 5u)) * b.y;
    var n = normalize((h.object_to_world * vec4f(nl, 0.0)).xyz);
    if (dot(n, d) > 0.0) {
        n = -n;
    }
    let mat = bitcast<u32>(vtx(t.i0, 8u));
    var albedo = vec3f(0.08, 0.1, 0.045);
    if (!land) {
        albedo = textureSampleLevel(albedo_arr, samp, uv_of(t, b), i32(mat & 255u), 3.0).rgb;
    }
    let sun = F.sun_dir.xyz;
    let sun_e = atmo.sun.rgb;
    var lit = 0.0;
    let ndl = dot(n, sun);
    let foliage = (mat & M_FOLIAGE) != 0u;
    if (ndl > 0.0 || foliage) {
        let s = trace(p + n * 0.05, sun, 3000.0, MASK_THINGS | MASK_LAND, true);
        if (s.kind == RAY_QUERY_INTERSECTION_NONE) {
            lit = max(ndl, 0.0) + select(0.0, 0.35 * max(-ndl, 0.0), foliage);
        }
    }
    return albedo * (sun_e * lit / PI + sh_eval(n) * 0.75);
}

fn rand2(px: vec2u, frame: u32) -> vec2f {
    let h0 = hash_u(px.x * 1973u + px.y * 9277u + frame * 26699u);
    let h1 = hash_u(h0 ^ 0x9e3779b9u);
    return vec2f(f32(h0 & 0xffffffu), f32(h1 & 0xffffffu)) / 16777216.0;
}

fn cosine_dir(n: vec3f, r: vec2f) -> vec3f {
    let up = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    let tx = normalize(cross(up, n));
    let ty = cross(n, tx);
    let a = 2.0 * PI * r.x;
    let s = sqrt(r.y);
    return normalize(tx * (cos(a) * s) + ty * (sin(a) * s) + n * sqrt(max(1.0 - r.y, 0.0)));
}

@compute @workgroup_size(8, 8)
fn rt_trace(@builtin(global_invocation_id) id: vec3u) {
    let hs = vec2u(ceil(F.screen.xy * 0.5));
    if (any(id.xy >= hs)) {
        return;
    }
    let full = vec2i(min(id.xy * 2u, vec2u(F.screen.xy) - 1u));
    let d = textureLoad(depth_t, full, 0);
    if (d <= 0.0) {
        textureStore(raw_out, id.xy, vec4f(sh_eval(vec3f(0.0, 1.0, 0.0)), 1.0));
        return;
    }
    let uv = (vec2f(full) + 0.5) * F.screen.zw;
    let world = world_from_depth(uv, d);
    var n = normalize(textureLoad(normal_t, full, 0).xyz);
    let v = normalize(F.cam_pos.xyz - world);
    if (dot(n, v) < 0.0) {
        n = -n;
    }
    let dist = length(F.cam_pos.xyz - world);
    let o = world + n * (0.06 + dist * 0.0015);
    let dir = cosine_dir(n, rand2(id.xy, u32(F.params.z)));
    let h = trace(o, dir, REACH, MASK_THINGS | MASK_LAND, false);
    var light: vec3f;
    var open = 1.0;
    if (h.kind == RAY_QUERY_INTERSECTION_NONE) {
        light = sky_radiance(dir);
    } else {
        light = hit_light(h, o, dir);
        open = smoothstep(0.5, 6.0, h.t);
    }
    textureStore(raw_out, id.xy, vec4f(min(light, vec3f(60000.0)), open));
}

// Settle the one-ray-a-pixel result over frames: reproject last frame's,
// clip it to this frame's neighbourhood (so it can't smear) and blend.
@compute @workgroup_size(8, 8)
fn rt_accum(@builtin(global_invocation_id) id: vec3u) {
    let size = vec2i(textureDimensions(raw_in));
    let p = vec2i(id.xy);
    if (any(p >= size)) {
        return;
    }
    var m1 = vec4f(0.0);
    var m2 = vec4f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let s = textureLoad(raw_in, clamp(p + vec2i(x, y), vec2i(0), size - 1), 0);
            m1 += s;
            m2 += s * s;
        }
    }
    m1 /= 9.0;
    let sd = sqrt(max(m2 / 9.0 - m1 * m1, vec4f(0.0)));
    let cur = textureLoad(raw_in, p, 0);
    let full = vec2i(min(id.xy * 2u, vec2u(F.screen.xy) - 1u));
    let mv = textureLoad(motion_t, full, 0).xy;
    let uv = (vec2f(p) + 0.5) / vec2f(size);
    let prev_uv = uv - mv;
    var out = mix(m1, cur, 0.5);
    if (all(prev_uv > vec2f(0.0)) && all(prev_uv < vec2f(1.0))) {
        let hist = textureSampleLevel(hist_in, samp_clamp, prev_uv, 0.0);
        let lo = m1 - sd * 1.5;
        let hi = m1 + sd * 1.5;
        out = mix(clamp(hist, lo, hi), cur, 0.1);
    }
    textureStore(acc_out, p, out);
}

fn basis(n: vec3f) -> mat3x3f {
    let up = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    let tx = normalize(cross(up, n));
    return mat3x3f(tx, cross(n, tx), n);
}

// Sun shadows near the rider, one ray a pixel toward a random point of the
// sun's disc, so shadows sharpen where they touch and soften with distance
// like real ones. Only within the first shadow cascade, which in this mode
// leaves the trees, walls and undergrowth to these rays.
@compute @workgroup_size(8, 8)
fn rt_shadow(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let px = vec2i(id.xy);
    let d = textureLoad(depth_t, px, 0);
    if (d <= 0.0) {
        textureStore(sh_out, px, vec4f(1.0));
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) * F.screen.zw;
    let world = world_from_depth(uv, d);
    let vd = dot(world - F.cam_pos.xyz, F.cam_fwd.xyz);
    let mt = textureLoad(mat_t, px, 0);
    var n = normalize(textureLoad(normal_t, px, 0).xyz);
    let sun = F.sun_dir.xyz;
    // RT_DEBUG=5: does a camera ray in the traced scene stop where the
    // G-buffer did? (green yes, blue later, red sooner, black no hit)
    if (F.flags.y == 5u) {
        let to = world - F.cam_pos.xyz;
        let dist = length(to);
        let h0 = trace(F.cam_pos.xyz, to / dist, dist + 5.0, MASK_THINGS | MASK_LAND, false);
        var v = 0.0;
        if (h0.kind != RAY_QUERY_INTERSECTION_NONE) {
            v = select(select(0.25, 0.75, h0.t > dist), 1.0, abs(h0.t - dist) < 0.15);
        }
        textureStore(sh_out, px, vec4f(v));
        return;
    }
    if (vd > F.cascade_splits.x || (dot(n, sun) <= 0.0 && mt.a <= 0.0)) {
        textureStore(sh_out, px, vec4f(1.0));
        return;
    }
    let r = rand2(id.xy, u32(F.params.z) + 7919u);
    let b = basis(sun);
    let a = 2.0 * PI * r.x;
    // The sun's disc is 0.0047 rad across its radius.
    let off = vec2f(cos(a), sin(a)) * sqrt(r.y) * 0.0047;
    let dir = normalize(sun + b[0] * off.x + b[1] * off.y);
    let o = world + n * (0.02 + vd * 0.0008) + sun * select(0.03, 0.2, mt.a > 0.0);
    let h = trace(o, dir, 500.0, MASK_THINGS, true);
    let vis = select(0.0, 1.0, h.kind == RAY_QUERY_INTERSECTION_NONE);
    textureStore(sh_out, px, vec4f(vis));
}

// The height fog and mist along a reflected ray, worked out as the
// volumetric pass does beyond its reach, with the sun's share scaled by
// vis: without it a far puddle shows the trees ahead black, where the eye
// sees them through haze.
fn through_fog(L: vec3f, o: vec3f, r: vec3f, len: f32, vis: f32) -> vec3f {
    let sun = F.sun_dir.xyz;
    let k = F.fog.y;
    let a = F.fog.x * exp(-max(o.y - F.fog.z, 0.0) * k);
    let dy = r.y * k;
    var od = a * len;
    if (abs(dy) > 1e-5) {
        od = a * (1.0 - exp(-max(dy * len, -6.0))) / dy;
    }
    let k2 = 1.0 / MIST_H;
    let a2 = F.fog.x * MIST_K * exp(-max(o.y - mist_top(), 0.0) * k2);
    let dy2 = r.y * k2;
    var od2 = a2 * len;
    if (abs(dy2) > 1e-5) {
        od2 = a2 * (1.0 - exp(-max(dy2 * len, -6.0))) / dy2;
    }
    od = max(od, 0.0);
    od2 = max(od2, 0.0) * mist_bank((o + r * min(len, 2000.0)).xz, F.cam_pos.w);
    let ph = mix(phase_hg(dot(r, sun), F.fog.w), phase_hg(dot(r, sun), 0.2), 0.25);
    let amb = atmo.sh[0].rgb * 0.282095 * 0.8;
    let sun_e = atmo.sun.rgb * vis;
    let t = exp(-(od + od2) * 1.05);
    let lin = (sun_e * ph + amb) * od + (sun_e * (0.2 + ph) + amb * 1.6) * od2;
    return L * t + lin / max(od + od2, 1e-7) * (1.0 - t) / 1.05;
}

// Reflections on the wet road: a ray along the mirror direction (spread by
// the surface's roughness) finds what is really there, on screen or not.
@compute @workgroup_size(8, 8)
fn rt_reflect(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let px = vec2i(id.xy);
    let d = textureLoad(depth_t, px, 0);
    let mt = textureLoad(mat_t, px, 0);
    if (d <= 0.0 || mt.g <= 0.02) {
        textureStore(refl_out, px, vec4f(0.0));
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) * F.screen.zw;
    let world = world_from_depth(uv, d);
    let nr = textureLoad(normal_t, px, 0);
    let n = normalize(nr.xyz);
    let rough = clamp(nr.w, 0.03, 1.0);
    let v = normalize(F.cam_pos.xyz - world);
    var r = reflect(-v, n);
    let rn = rand2(id.xy, u32(F.params.z) + 104729u);
    let b = basis(r);
    let a = 2.0 * PI * rn.x;
    let spread = rough * rough * 0.6 * sqrt(rn.y);
    r = normalize(r + (b[0] * cos(a) + b[1] * sin(a)) * spread);
    if (r.y < -0.05) {
        textureStore(refl_out, px, vec4f(0.0));
        return;
    }
    let o = world + n * 0.03;
    let h = trace(o, r, 600.0, MASK_THINGS | MASK_LAND, false);
    var L = sky_radiance(r);
    var len = 9000.0;
    if (h.kind != RAY_QUERY_INTERSECTION_NONE) {
        L = hit_light(h, o, r);
        len = h.t;
    }
    // The sun's light on the haze along the way: one point a frame, the
    // nearer stretch (where the haze shows) sampled most.
    let rv = rand2(id.xy, u32(F.params.z) + 31337u);
    let tv = min(len, 300.0) * rv.x * rv.x;
    let sv = trace(o + r * tv, F.sun_dir.xyz, 3000.0, MASK_THINGS | MASK_LAND, true);
    let vis = select(0.0, 1.0, sv.kind == RAY_QUERY_INTERSECTION_NONE);
    L = through_fog(L, o, r, len, vis);
    textureStore(refl_out, px, vec4f(min(L, vec3f(2000.0)), 1.0));
}
