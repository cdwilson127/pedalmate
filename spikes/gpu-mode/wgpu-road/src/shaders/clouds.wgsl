// Volumetric clouds: a layer of cumulus 1.9 to 4.3 km up, marched through
// at a fraction of the screen's size and blended over frames. Lit by the
// sun through the cloud above each point (light scattered many times inside
// is approximated by a few weaker, wider lobes) and by the sky. Also a map,
// over the land, of how much sunlight gets through the layer: shadows on the
// ground and shafts in the air read it.

struct Atmo {
    sh: array<vec4f, 9>,
    sun: vec4f,
    zenith: vec4f,
    horizon: vec4f,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var samp3: sampler;
@group(0) @binding(2) var samp_clamp: sampler;
@group(0) @binding(3) var shape_t: texture_3d<f32>;
@group(0) @binding(4) var detail_t: texture_3d<f32>;
@group(0) @binding(5) var weather_t: texture_2d<f32>;
@group(0) @binding(6) var trans_tex: texture_2d<f32>;
@group(0) @binding(8) var<storage, read> atmo: Atmo;
@group(0) @binding(9) var hist_t: texture_2d<f32>;
@group(0) @binding(10) var cloud_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(11) var shape_out: texture_storage_3d<rgba8unorm, write>;
@group(0) @binding(12) var detail_out: texture_storage_3d<rgba8unorm, write>;
@group(0) @binding(13) var shadow_out: texture_storage_2d<rgba16float, write>;

const R_E: f32 = 6360000.0;
const SHAPE_SCALE: f32 = 1.0 / 6500.0;
const DETAIL_SCALE: f32 = 1.0 / 800.0;
const WEATHER_SCALE: f32 = 1.0 / 20000.0;
const SIGMA: f32 = 0.14;
// Lighter extinction toward the sun: light finds its way through a real
// cloud by many scatterings, so its shade is deep but not black.
const SIGMA_L: f32 = 0.05;
const SHADOW_RES: u32 = 512u;
const FADE_M: f32 = 85000.0;
// Light scattered many times inside a cloud brightens it well past what
// the few lobes above carry; this stands in for the rest.
const SUN_GAIN: f32 = 3.0;

// ------------------------------------------------------------ noise baking

fn hash3u(p: vec3u, seed: u32) -> vec3f {
    var h = (p.x * 1597334677u) ^ (p.y * 3812015801u) ^ (p.z * 2798796415u) ^ (seed * 2654435761u);
    h = (h ^ (h >> 15u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    let a = h ^ (h >> 16u);
    let b = (a ^ 0x9e3779b9u) * 2246822519u;
    let c = (b ^ (b >> 15u)) * 3266489917u;
    return vec3f(f32(a & 0xffffu), f32((b >> 8u) & 0xffffu), f32((c >> 4u) & 0xffffu)) / 65535.0;
}

fn wrap3(c: vec3i, period: i32) -> vec3u {
    return vec3u(((c % period) + period) % period);
}

// Tiling cellular noise, 1 at a feature point falling to 0 a cell away.
fn worley(p: vec3f, period: i32, seed: u32) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    var d = 9.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3f(f32(x), f32(y), f32(z));
                let r = hash3u(wrap3(vec3i(cell + o), period), seed);
                let v = o + r - f;
                d = min(d, dot(v, v));
            }
        }
    }
    return 1.0 - clamp(sqrt(d), 0.0, 1.0);
}

fn worley_fbm(uvw: vec3f, freq: i32, seed: u32) -> f32 {
    let f = f32(freq);
    return worley(uvw * f, freq, seed) * 0.625
        + worley(uvw * f * 2.0, freq * 2, seed + 1u) * 0.25
        + worley(uvw * f * 4.0, freq * 4, seed + 2u) * 0.125;
}

fn grad_dot(c: vec3i, period: i32, f: vec3f, o: vec3f, seed: u32) -> f32 {
    let g = hash3u(wrap3(c, period), seed) * 2.0 - 1.0;
    return dot(normalize(g + vec3f(1e-4)), f - o);
}

// Tiling gradient noise, about -1 to 1.
fn perlin(p: vec3f, period: i32, seed: u32) -> f32 {
    let c = floor(p);
    let f = p - c;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let ci = vec3i(c);
    var n: array<f32, 8>;
    for (var k = 0; k < 8; k++) {
        let o = vec3i(k & 1, (k >> 1u) & 1, (k >> 2u) & 1);
        n[k] = grad_dot(ci + o, period, f, vec3f(o), seed);
    }
    let x0 = mix(n[0], n[1], u.x);
    let x1 = mix(n[2], n[3], u.x);
    let x2 = mix(n[4], n[5], u.x);
    let x3 = mix(n[6], n[7], u.x);
    return mix(mix(x0, x1, u.y), mix(x2, x3, u.y), u.z);
}

fn perlin_fbm(uvw: vec3f, freq: i32, seed: u32) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var fr = freq;
    for (var o = 0u; o < 6u; o++) {
        s += perlin(uvw * f32(fr), fr, seed + o) * a;
        a *= 0.5;
        fr *= 2;
    }
    return s;
}

fn remap(v: f32, l0: f32, h0: f32, l1: f32, h1: f32) -> f32 {
    return l1 + (v - l0) * (h1 - l1) / (h0 - l0);
}

// 128³: r Perlin-Worley (the billows), g b a cellular fbm, each finer.
@compute @workgroup_size(4, 4, 4)
fn bake_shape(@builtin(global_invocation_id) id: vec3u) {
    let n = textureDimensions(shape_out);
    if (any(id >= n)) {
        return;
    }
    let uvw = (vec3f(id) + 0.5) / vec3f(n);
    let pf = clamp(perlin_fbm(uvw, 4, 11u) * 0.7 + 0.5, 0.0, 1.0);
    let wf = worley_fbm(uvw, 4, 20u);
    let pw = clamp(remap(pf, wf - 1.0, 1.0, 0.0, 1.0), 0.0, 1.0);
    let g = worley_fbm(uvw, 4, 30u);
    let b = worley_fbm(uvw, 8, 40u);
    let a = worley_fbm(uvw, 16, 50u);
    textureStore(shape_out, id, vec4f(pw, g, b, a));
}

// 64³: cellular fbm at three sizes, for eating into the edges.
@compute @workgroup_size(4, 4, 4)
fn bake_detail(@builtin(global_invocation_id) id: vec3u) {
    let n = textureDimensions(detail_out);
    if (any(id >= n)) {
        return;
    }
    let uvw = (vec3f(id) + 0.5) / vec3f(n);
    textureStore(detail_out, id, vec4f(worley_fbm(uvw, 2, 60u), worley_fbm(uvw, 4, 70u), worley_fbm(uvw, 8, 80u), 1.0));
}

// ------------------------------------------------------------ the layer

fn drift() -> vec3f {
    let t = F.cam_pos.w;
    return vec3f(F.wind.x, 0.0, F.wind.y) * t * 14.0;
}

// x: how much of the sky here may hold cloud; y: how tall the clouds grow.
fn weather(xz: vec2f) -> vec2f {
    let q = (xz + drift().xz * 0.6) * WEATHER_SCALE + vec2f(0.13, 0.58);
    let n = textureSampleLevel(weather_t, samp3, q, 0.0);
    let m = textureSampleLevel(weather_t, samp3, q * 3.1 + vec2f(0.37, 0.71), 0.0);
    let v = n.r * 0.7 + m.g * 0.3;
    let cov = F.params.y;
    let c = clamp((v - 0.6 + cov * 0.38) * 3.6, 0.0, 1.0);
    return vec2f(c, clamp(n.b * 1.6 - 0.25, 0.2, 1.0));
}

fn height_grad(hf: f32, tall: f32) -> f32 {
    // Flat bases (the condensation level), rounded tops.
    let bottom = smoothstep(0.0, 0.035, hf);
    let top = 1.0 - smoothstep(tall * 0.55, tall, hf);
    return bottom * top;
}

fn density(p: vec3f, hf: f32, cheap: bool) -> f32 {
    if (hf <= 0.0 || hf >= 1.0) {
        return 0.0;
    }
    let wv = weather(p.xz);
    // Only well-covered cells grow tall; small ones stay low puffs.
    let tall = wv.y * mix(0.3, 1.0, smoothstep(0.25, 0.85, wv.x));
    let g = height_grad(hf, tall);
    // Narrower toward the top, so each cloud is a heap rather than a pillar.
    let cov = wv.x * (1.0 - 0.55 * smoothstep(0.15, 1.0, hf / max(tall, 0.05)));
    if (cov * g < 0.02) {
        return 0.0;
    }
    // Lean the tops downwind.
    let q = p + drift() + vec3f(F.wind.x, 0.0, F.wind.y) * hf * 600.0;
    let s = textureSampleLevel(shape_t, samp3, q * SHAPE_SCALE, 0.0);
    let low = s.g * 0.625 + s.b * 0.25 + s.a * 0.125;
    let base = clamp(remap(s.r, low - 1.0, 1.0, 0.0, 1.0), 0.0, 1.0) * g;
    var d = clamp(remap(base, 1.0 - cov, 1.0, 0.0, 1.0), 0.0, 1.0) * cov;
    if (d <= 0.0 || cheap) {
        return d;
    }
    let dq = q * DETAIL_SCALE + vec3f(0.0, -F.cam_pos.w * 0.004, 0.0);
    let dt = textureSampleLevel(detail_t, samp3, dq, 0.0);
    let df = dt.r * 0.625 + dt.g * 0.25 + dt.b * 0.125;
    // Wispy underneath, billowing on top.
    let dm = mix(df, 1.0 - df, clamp(hf * 6.0, 0.0, 1.0));
    let e = clamp(remap(d, dm * 0.6, 1.0, 0.0, 1.0), 0.0, 1.0);
    // Thin fringes clear away, so the edges are crisp.
    return e * smoothstep(0.0, 0.12, e);
}

fn sun_through(p: vec3f, sun: vec3f) -> f32 {
    // Short first steps, so each billow shades its own far side.
    var od = 0.0;
    var step = 30.0;
    var q = p;
    for (var k = 0; k < 8; k++) {
        q += sun * step;
        let hf = (q.y - C_BASE) / (C_TOP - C_BASE);
        if (hf >= 1.0) {
            break;
        }
        od += density(q, hf, k > 3) * step;
        step *= 1.7;
    }
    return od * SIGMA_L;
}

// Cloud above a point: where the cloud is thicker overhead, less of the
// sky's light gets down to it, so a base is darker under the tall parts.
fn up_through(p: vec3f) -> f32 {
    var od = 0.0;
    var q = p;
    var step = 120.0;
    for (var k = 0; k < 4; k++) {
        q.y += step;
        let hf = (q.y - C_BASE) / (C_TOP - C_BASE);
        if (hf >= 1.0) {
            break;
        }
        od += density(q, hf, true) * step;
        step *= 2.0;
    }
    return od * SIGMA_L;
}

fn trans_at(h_m: f32, mu: f32) -> vec3f {
    return textureSampleLevel(trans_tex, samp_clamp, trans_uv(R_GROUND + h_m * 0.001, mu), 0.0).rgb;
}

fn shell_far(o: vec3f, d: vec3f, r: f32) -> f32 {
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    let disc = b * b - c;
    if (disc < 0.0) {
        return -1.0;
    }
    return -b + sqrt(disc);
}

// High ice cloud at about 8.5 km: thin wisps drawn out along the wind.
// Light toward the eye, and its cover.
fn cirrus(dir: vec3f, sun_c: vec3f, cs: f32, amb: vec3f) -> vec4f {
    if (dir.y <= 0.0) {
        return vec4f(0.0);
    }
    let o = vec3f(0.0, R_E + F.cam_pos.y, 0.0);
    let t = shell_far(o, dir, R_E + 8500.0);
    let ps = o + dir * t;
    let xz = F.cam_pos.xz + ps.xz + drift().xz * 2.5;
    let wl = length(F.wind.xy);
    let w = select(vec2f(0.8, 0.6), F.wind.xy / wl, wl > 1e-3);
    let a = vec2f(dot(xz, w), dot(xz, vec2f(-w.y, w.x)));
    let warp = textureSampleLevel(weather_t, samp3, a * vec2f(1.0 / 50000.0, 1.0 / 26000.0) + 0.21, 0.0).rg - 0.5;
    let q = a * vec2f(1.0 / 45000.0, 1.0 / 5500.0) + warp * vec2f(0.7, 0.22);
    let n1 = textureSampleLevel(weather_t, samp3, q, 0.0).g;
    let n2 = textureSampleLevel(weather_t, samp3, q * vec2f(2.3, 3.7) + 0.31, 0.0).a;
    // Fine fibres along the streaks.
    let n3 = textureSampleLevel(weather_t, samp3, q * vec2f(3.0, 11.0) + 0.57, 0.0).r;
    let big = textureSampleLevel(weather_t, samp3, xz / 140000.0 + 0.7, 0.0).b;
    let v = n1 * 0.55 + n2 * 0.3 + n3 * 0.15;
    var cover = smoothstep(0.6, 0.8, v) * smoothstep(0.5, 0.68, big) * (0.55 + 0.45 * n3) * 0.22;
    cover *= exp(-t / 110000.0) * smoothstep(0.0, 0.06, dir.y);
    let ph = mix(phase_hg(cs, 0.75), phase_hg(cs, -0.2), 0.35) + 0.06;
    return vec4f((sun_c * ph * SUN_GAIN + amb) * cover, cover);
}

// Premultiplied light scattered toward the eye, and what of the sky shows through.
fn march(dir: vec3f, jit: f32) -> vec4f {
    let sun = F.sun_dir.xyz;
    let o = vec3f(0.0, R_E + F.cam_pos.y, 0.0);
    let cs = dot(dir, sun);
    let mid = (C_BASE + C_TOP) * 0.5;
    let sun_c = F.sun_color.rgb * trans_at(mid, sun.y) * smoothstep(-0.03, 0.02, sun.y);
    // Bases lit only by the sky below and the ground, so grey; tops by the
    // whole sky.
    let amb_lo = atmo.horizon.rgb * 0.1 + atmo.zenith.rgb * 0.1;
    let amb_hi = atmo.zenith.rgb * 0.75 + atmo.horizon.rgb * 0.2;
    let ci = cirrus(dir, F.sun_color.rgb * trans_at(8500.0, sun.y) * smoothstep(-0.03, 0.02, sun.y), cs, amb_hi);
    let t0 = shell_far(o, dir, R_E + C_BASE);
    let t1 = shell_far(o, dir, R_E + C_TOP);
    if (t0 < 0.0 || t0 > 150000.0) {
        return vec4f(ci.rgb, 1.0 - ci.a);
    }
    let len = min(t1 - t0, 24000.0);
    let steps = i32(clamp(len / 45.0, 48.0, 160.0));
    let dt = len / f32(steps);
    // Light scattered once, twice, three times: each weaker, wider, reaching deeper.
    let ph0 = mix(phase_hg(cs, 0.8), phase_hg(cs, -0.25), 0.3);
    let ph1 = mix(phase_hg(cs, 0.45), phase_hg(cs, -0.12), 0.3);
    let ph2 = mix(phase_hg(cs, 0.22), phase_hg(cs, -0.06), 0.3);
    var T = 1.0;
    var L = vec3f(0.0);
    var t = t0 + dt * jit;
    var tw = 0.0;
    var ws = 0.0;
    for (var i = 0; i < steps; i++) {
        let ps = o + dir * t;
        let h = length(ps) - R_E;
        let hf = (h - C_BASE) / (C_TOP - C_BASE);
        let pw = vec3f(F.cam_pos.x + ps.x, h, F.cam_pos.z + ps.z);
        let d = density(pw, hf, false);
        if (d > 0.002) {
            let od = sun_through(pw, sun);
            let powder = 1.0 - exp(-d * 24.0);
            let pw_mix = mix(powder, 1.0, 0.5 + 0.5 * cs);
            let up = exp(-up_through(pw) * 0.35);
            let sl = ph0 * exp(-od) + (0.4 * ph1 * exp(-od * 0.5) + 0.18 * ph2 * exp(-od * 0.25)) * mix(0.35, 1.0, up);
            let amb = mix(amb_lo, amb_hi, smoothstep(0.0, 0.8, hf)) * mix(0.3, 1.0, up);
            let S = (sun_c * sl * pw_mix * SUN_GAIN + amb) * d * SIGMA;
            let ext = max(d * SIGMA, 1e-7);
            let tr = exp(-ext * dt);
            L += T * (S - S * tr) / ext;
            tw += t * T * (1.0 - tr);
            ws += T * (1.0 - tr);
            T *= tr;
            if (T < 0.015) {
                break;
            }
        }
        t += dt;
    }
    // Far clouds sink into the haze of the sky behind them.
    let td = select(t0, tw / max(ws, 1e-5), ws > 1e-4);
    let f = exp(-td / FADE_M);
    let sky = 1.0 - f * (1.0 - T);
    // The cirrus is far above and behind.
    return vec4f(L * f + sky * ci.rgb, sky * (1.0 - ci.a));
}

@compute @workgroup_size(8, 8)
fn march_clouds(@builtin(global_invocation_id) id: vec3u) {
    let dims = textureDimensions(cloud_out);
    if (any(id.xy >= dims)) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / vec2f(dims);
    let dir = view_dir(uv);
    var cur = vec4f(0.0, 0.0, 0.0, 1.0);
    if (has(F_CLOUDS) && dir.y > -0.04) {
        cur = march(dir, ign(vec2f(id.xy), F.params.z));
    }
    var out = cur;
    let pc = F.prev_view_proj_nj * vec4f(dir, 0.0);
    if (F.params.z > 0.5 && pc.w > 1e-5) {
        let puv = pc.xy / pc.w * vec2f(0.5, -0.5) + 0.5;
        if (all(puv > vec2f(0.0)) && all(puv < vec2f(1.0))) {
            let h = textureSampleLevel(hist_t, samp_clamp, puv, 0.0);
            out = mix(h, cur, 0.1);
        }
    }
    textureStore(cloud_out, id.xy, out);
}

// Sunlight left after the layer, on the plane through its middle, centred
// where the camera's own sun ray crosses it.
@compute @workgroup_size(8, 8)
fn cloud_shadow_map(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(SHADOW_RES))) {
        return;
    }
    let sun = F.sun_dir.xyz;
    if (!has(F_CLOUDS) || sun.y < 0.03) {
        textureStore(shadow_out, id.xy, vec4f(1.0));
        return;
    }
    let mid = (C_BASE + C_TOP) * 0.5;
    let centre = F.cam_pos.xz + sun.xz / sun.y * (mid - F.cam_pos.y);
    let q = centre + ((vec2f(id.xy) + 0.5) / f32(SHADOW_RES) - 0.5) * SHADOW_SPAN;
    let a = vec3f(q.x, mid, q.y) - sun * ((mid - C_BASE) / sun.y);
    let len = (C_TOP - C_BASE) / sun.y;
    let n = 16;
    let dt = len / f32(n);
    var od = 0.0;
    for (var i = 0; i < n; i++) {
        let p = a + sun * (dt * (f32(i) + 0.5));
        od += density(p, (p.y - C_BASE) / (C_TOP - C_BASE), true) * dt;
    }
    // Light scattered forward through the cloud still reaches the ground.
    let tr = exp(-od * SIGMA * 0.35);
    textureStore(shadow_out, id.xy, vec4f(mix(0.12, 1.0, tr), 0.0, 0.0, 1.0));
}

// ------------------------------------------------------------ terrain shadow

// Hills and mountains shade the land beyond the shadow cascades too. Per
// 16 m texel of the far height map: march toward the sun and keep the
// height a point must stand above to see it (r), and how far off the
// hill that sets it is (g), which widens the penumbra. Rerun when the sun
// moves.
@group(0) @binding(14) var far_h: texture_2d<f32>;
@group(0) @binding(15) var tshadow_out: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn terrain_shadow_map(@builtin(global_invocation_id) id: vec3u) {
    let dim = textureDimensions(far_h);
    if (any(id.xy >= dim)) {
        return;
    }
    let fh = F.region.z;
    let texel = 2.0 * fh / f32(dim.x);
    let p0 = (vec2f(id.xy) + 0.5) * texel - fh;
    let sun = F.sun_dir.xyz;
    let hl = max(length(sun.xz), 1e-4);
    let dir = sun.xz / hl;
    let rise = sun.y / hl;
    var top = -10000.0;
    var at = 1.0;
    var t = texel;
    for (var k = 0; k < 110; k++) {
        let q = p0 + dir * t;
        if (any(abs(q) > vec2f(fh))) {
            break;
        }
        let h = textureSampleLevel(far_h, samp_clamp, (q + fh) / (2.0 * fh), 0.0).r;
        let need = h - t * rise;
        if (need > top) {
            top = need;
            at = t;
        }
        t += texel * (1.0 + f32(k) * 0.06);
    }
    textureStore(tshadow_out, id.xy, vec4f(top, at, 0.0, 0.0));
}
