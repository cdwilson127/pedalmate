// Shared by every shader: prepended when the modules are built.

struct Frame {
    view_proj: mat4x4f,          // jittered
    view_proj_nj: mat4x4f,       // unjittered
    prev_view_proj_nj: mat4x4f,
    inv_view_proj: mat4x4f,      // inverse of the jittered one
    view: mat4x4f,
    inv_proj: mat4x4f,
    proj: mat4x4f,
    cascade_vp: array<mat4x4f, 4>,
    cam_pos: vec4f,       // w: time (s)
    cam_fwd: vec4f,       // w: dt
    sun_dir: vec4f,       // toward the sun
    sun_color: vec4f,     // top-of-atmosphere illuminance; w: exposure compensation (EV)
    cascade_splits: vec4f,
    cascade_texel: vec4f,
    screen: vec4f,        // w, h, 1/w, 1/h
    jitter: vec4f,        // xy now, zw last frame (NDC)
    wind: vec4f,          // xy direction, z strength, w gusts
    fog: vec4f,           // x density at base (1/m), y falloff (1/m), z base height, w phase g
    params: vec4f,        // x wetness, y cloud cover, z frame index, w volumetric reach (m)
    params2: vec4f,       // x near plane, y grass density, z grass reach, w ao radius
    flags: vec4u,         // x feature bits
    region: vec4f,        // x near half size, y near texel, z far half size, w far texel
};

const F_SHADOWS: u32 = 1u;
const F_AO: u32 = 2u;
const F_VOLUMETRIC: u32 = 4u;
const F_SSR: u32 = 8u;
const F_TAA: u32 = 16u;
const F_CLOUDS: u32 = 32u;
const F_GRASS: u32 = 64u;
const F_TREES: u32 = 128u;
const F_BLOOM: u32 = 256u;
const F_MOTION_BLUR: u32 = 512u;
const F_FLARE: u32 = 1024u;
const F_RT_LIGHT: u32 = 2048u;
const F_RT_SHADOWS: u32 = 4096u;
const F_RT_REFLECT: u32 = 8192u;

const PI: f32 = 3.14159265;

// The cloud layer (m above the land's zero) and the span of its sunlight map.
const C_BASE: f32 = 1500.0;
const C_TOP: f32 = 3900.0;
const SHADOW_SPAN: f32 = 32000.0;

// Per-vertex material word (see assets.rs).
const M_ALPHA: u32 = 256u;
const M_FOLIAGE: u32 = 512u;
// Normal baked to the crown's (never flipped); bits 24..31 baked shade.
const M_BAKED: u32 = 2048u;
// Faces the camera; normal and shade come from the normal layer.
const M_CARD: u32 = 4096u;
const M_TRIPLANAR: u32 = 1024u;

// Low mist lying in the hollows below the road, in banks that drift with
// the wind. The spike puts its top 6 m below the eye.
const MIST_K: f32 = 32.0;
const MIST_H: f32 = 4.0;

fn mist_top() -> f32 {
    return F.fog.z + 19.0;
}

fn mist_bank(xz: vec2f, tt: f32) -> f32 {
    let drift = F.wind.xy * tt * 1.2;
    return 0.12 + 0.88 * smoothstep(0.32, 0.56, fbm2((xz + drift) * 0.005, 3));
}

fn has(f: u32) -> bool {
    return (F.flags.x & f) != 0u;
}

// ------------------------------------------------------------ hashing / noise

fn hash11(p: f32) -> f32 {
    var x = fract(p * 0.1031);
    x *= x + 33.33;
    x *= x + x;
    return fract(x);
}

fn hash21(p: vec2f) -> f32 {
    var p3 = fract(vec3f(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash22(p: vec2f) -> vec2f {
    var p3 = fract(vec3f(p.x, p.y, p.x) * vec3f(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

fn hash_u(x: u32) -> u32 {
    var h = x;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return h;
}

fn u01(h: u32) -> f32 {
    return f32(h & 0xffffffu) / 16777215.0;
}

fn vnoise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2f(1.0, 0.0));
    let c = hash21(i + vec2f(0.0, 1.0));
    let d = hash21(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2f, oct: i32) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < oct; i++) {
        s += a * vnoise(q);
        q = mat2x2f(1.6, 1.2, -1.2, 1.6) * q + 17.3;
        a *= 0.5;
    }
    return s;
}

// The CPU side's value noise and fbm (scene.rs) bit for bit, so masks
// worked out here match the ones baked into the near textures.
fn hash2_cpu(p: vec2f) -> f32 {
    var h = (bitcast<u32>(i32(p.x)) * 0x8da6b343u) ^ (bitcast<u32>(i32(p.y)) * 0xd8163841u);
    h ^= (h >> 13u);
    h *= 0x85ebca6bu;
    h ^= (h >> 16u);
    return f32(h & 0xffffffu) / 16777215.0;
}

fn vnoise_cpu(p: vec2f) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2_cpu(i);
    let b = hash2_cpu(i + vec2f(1.0, 0.0));
    let c = hash2_cpu(i + vec2f(0.0, 1.0));
    let d = hash2_cpu(i + vec2f(1.0, 1.0));
    let x1 = a + (b - a) * u.x;
    let x2 = c + (d - c) * u.x;
    return (x1 + (x2 - x1) * u.y) * 2.0 - 1.0;
}

fn fbm_cpu(p: vec2f, oct: u32) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var q = p;
    for (var k = 0u; k < oct; k++) {
        s += a * vnoise_cpu(q);
        q = vec2f(q.x * 1.6 - q.y * 1.2, q.x * 1.2 + q.y * 1.6) + 17.3;
        a *= 0.5;
    }
    return s;
}

// Where the woods are (scene.rs, the near mask's green).
fn forest_at(p: vec2f) -> f32 {
    return smoothstep(0.05, 0.25, fbm_cpu(p * 0.0032 + 9.0, 4u));
}

// Interleaved gradient noise, moved each frame for TAA to average.
fn ign(px: vec2f, frame: f32) -> f32 {
    let p = px + 5.588238 * (frame % 64.0);
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

fn luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// ------------------------------------------------------------ wind

// Gust strength at a place: rolling waves that travel with the wind.
fn gust(xz: vec2f, t: f32) -> f32 {
    let d = F.wind.xy;
    let along = dot(xz, d);
    let w = sin(along * 0.11 - t * 1.7) * 0.5 + 0.5;
    let n = vnoise(xz * 0.045 - d * t * 1.3);
    return mix(0.35, 1.0, w * 0.4 + n * 0.6) * F.wind.z;
}

// ------------------------------------------------------------ depth helpers

fn view_depth(d: f32) -> f32 {
    // Infinite reverse-Z: d = near / z.
    return F.params2.x / max(d, 1e-7);
}

fn world_from_depth(uv: vec2f, d: f32) -> vec3f {
    let ndc = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let p = F.inv_view_proj * ndc;
    return p.xyz / p.w;
}

fn view_dir(uv: vec2f) -> vec3f {
    let p = F.inv_view_proj * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1e-4, 1.0);
    return normalize(p.xyz / p.w - F.cam_pos.xyz);
}

// ------------------------------------------------------------ atmosphere (km)

const R_GROUND: f32 = 6360.0;
const R_TOP: f32 = 6460.0;
const RAY_SCAT: vec3f = vec3f(5.802e-3, 13.558e-3, 33.1e-3);
const RAY_H: f32 = 8.0;
// Hazy late-summer air: about three times the standard aerosol load.
const MIE_SCAT: f32 = 3.996e-3 * 1.8;
const MIE_EXT: f32 = 4.40e-3 * 1.8;
const MIE_H: f32 = 1.2;
const MIE_G: f32 = 0.8;
const OZONE_ABS: vec3f = vec3f(0.650e-3, 1.881e-3, 0.085e-3);
const GROUND_ALBEDO: vec3f = vec3f(0.12, 0.13, 0.08);

struct Medium {
    ray: vec3f,
    mie: f32,
    ext: vec3f,
};

fn medium(h: f32) -> Medium {
    var m: Medium;
    let rd = exp(-h / RAY_H);
    let md = exp(-h / MIE_H);
    let od = max(0.0, 1.0 - abs(h - 25.0) / 15.0);
    m.ray = RAY_SCAT * rd;
    m.mie = MIE_SCAT * md;
    m.ext = m.ray + vec3f(MIE_EXT * md) + OZONE_ABS * od;
    return m;
}

fn ray_sphere(o: vec3f, d: vec3f, r: f32) -> f32 {
    // Distance to the far hit of a sphere at the origin, or -1.
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    let disc = b * b - c;
    if (disc < 0.0) {
        return -1.0;
    }
    let s = sqrt(disc);
    let t0 = -b - s;
    let t1 = -b + s;
    if (t0 > 0.0) {
        return t0;
    }
    if (t1 > 0.0) {
        return t1;
    }
    return -1.0;
}

fn ray_ground(o: vec3f, d: vec3f) -> f32 {
    let b = dot(o, d);
    let c = dot(o, o) - R_GROUND * R_GROUND;
    let disc = b * b - c;
    if (disc < 0.0 || b > 0.0) {
        return -1.0;
    }
    let t = -b - sqrt(disc);
    return select(-1.0, t, t > 0.0);
}

fn phase_ray(c: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + c * c);
}

fn phase_hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// Cornette-Shanks, as the sky model uses.
fn phase_mie(c: f32) -> f32 {
    let g = MIE_G;
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    return k * (1.0 + c * c) / pow(max(1.0 + g * g - 2.0 * g * c, 1e-4), 1.5);
}

fn trans_uv(r: f32, mu: f32) -> vec2f {
    let H = sqrt(R_TOP * R_TOP - R_GROUND * R_GROUND);
    let rho = sqrt(max(0.0, r * r - R_GROUND * R_GROUND));
    let disc = r * r * (mu * mu - 1.0) + R_TOP * R_TOP;
    let d = max(0.0, -r * mu + sqrt(max(disc, 0.0)));
    let d_min = R_TOP - r;
    let d_max = rho + H;
    return vec2f((d - d_min) / (d_max - d_min), rho / H);
}

// Camera height in km above the planet's centre.
fn cam_r() -> f32 {
    return R_GROUND + 0.25 + max(F.cam_pos.y, 0.0) * 0.001;
}

// Sky-view LUT mapping: u = azimuth from the sun, v = zenith with the
// horizon given more texels.
fn skyview_uv(dir: vec3f, sun: vec3f) -> vec2f {
    let r = cam_r();
    let horizon = -sqrt(max(0.0, 1.0 - (R_GROUND * R_GROUND) / (r * r)));
    let cz = clamp(dir.y, -1.0, 1.0);
    var v: f32;
    if (cz > horizon) {
        let a = acos(cz);
        let ah = acos(horizon);
        let x = clamp(1.0 - a / ah, 0.0, 1.0);
        v = 0.5 - 0.5 * sqrt(x);
    } else {
        let a = acos(cz);
        let ah = acos(horizon);
        let x = clamp((a - ah) / (PI - ah), 0.0, 1.0);
        v = 0.5 + 0.5 * sqrt(x);
    }
    let s2 = normalize(vec2f(sun.x, sun.z) + vec2f(1e-6, 0.0));
    let d2 = vec2f(dir.x, dir.z);
    let len = length(d2);
    var u = 0.0;
    if (len > 1e-5) {
        let dn = d2 / len;
        let c = clamp(dot(dn, s2), -1.0, 1.0);
        u = acos(c) / PI; // 0 toward the sun, 1 away; the sky is symmetric
    }
    return vec2f(u, v);
}
