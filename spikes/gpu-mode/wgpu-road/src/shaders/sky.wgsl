// Physical sky (after Hillaire 2020): transmittance and multiple-scattering
// look-up tables, a sky-view table and an aerial-perspective volume each
// frame, and the sky's light on the land as spherical harmonics.

struct Atmo {
    sh: array<vec4f, 9>,   // diffuse sky light (irradiance / pi), L2
    sun: vec4f,            // sun illuminance at the camera after the air
    zenith: vec4f,
    horizon: vec4f,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var samp_clamp: sampler;
@group(0) @binding(2) var trans_tex: texture_2d<f32>;
@group(0) @binding(3) var ms_tex: texture_2d<f32>;
@group(0) @binding(4) var sky_tex: texture_2d<f32>;
@group(0) @binding(5) var trans_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var ms_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var sky_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(8) var ap_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(9) var<storage, read_write> atmo: Atmo;

const TRANS_SIZE: vec2u = vec2u(256u, 64u);
const MS_SIZE: u32 = 32u;
const SKY_SIZE: vec2u = vec2u(192u, 108u);
const AP_SIZE: u32 = 32u;
const AP_FAR: f32 = 32.0; // km

fn trans_lookup(r: f32, mu: f32) -> vec3f {
    return textureSampleLevel(trans_tex, samp_clamp, trans_uv(r, mu), 0.0).rgb;
}

fn ms_lookup(r: f32, mu: f32) -> vec3f {
    let uv = vec2f(clamp(mu * 0.5 + 0.5, 0.0, 1.0), clamp((r - R_GROUND) / (R_TOP - R_GROUND), 0.0, 1.0));
    return textureSampleLevel(ms_tex, samp_clamp, uv, 0.0).rgb;
}

@compute @workgroup_size(8, 8)
fn transmittance(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= TRANS_SIZE)) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / vec2f(TRANS_SIZE);
    let H = sqrt(R_TOP * R_TOP - R_GROUND * R_GROUND);
    let rho = H * uv.y;
    let r = sqrt(rho * rho + R_GROUND * R_GROUND);
    let d_min = R_TOP - r;
    let d_max = rho + H;
    let d = d_min + uv.x * (d_max - d_min);
    var mu = 1.0;
    if (d > 0.0) {
        mu = clamp((H * H - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
    }
    let o = vec3f(0.0, r, 0.0);
    let dir = vec3f(sqrt(max(0.0, 1.0 - mu * mu)), mu, 0.0);
    let len = max(ray_sphere(o, dir, R_TOP), 0.0);
    let n = 48;
    let dt = len / f32(n);
    var od = vec3f(0.0);
    for (var i = 0; i < n; i++) {
        let p = o + dir * (f32(i) + 0.5) * dt;
        od += medium(length(p) - R_GROUND).ext * dt;
    }
    textureStore(trans_out, id.xy, vec4f(exp(-od), 1.0));
}

@compute @workgroup_size(8, 8)
fn multiscatter(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(MS_SIZE))) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / f32(MS_SIZE);
    let cs = uv.x * 2.0 - 1.0;
    let sun = vec3f(sqrt(max(0.0, 1.0 - cs * cs)), cs, 0.0);
    let r = R_GROUND + 0.01 + uv.y * (R_TOP - R_GROUND - 0.02);
    let o = vec3f(0.0, r, 0.0);
    var lum = vec3f(0.0);
    var fms = vec3f(0.0);
    for (var a = 0; a < 8; a++) {
        for (var b = 0; b < 8; b++) {
            let u1 = (f32(a) + 0.5) / 8.0;
            let u2 = (f32(b) + 0.5) / 8.0;
            let cz = 1.0 - 2.0 * u1;
            let sz = sqrt(max(0.0, 1.0 - cz * cz));
            let phi = 6.2831853 * u2;
            let dir = vec3f(sz * cos(phi), cz, sz * sin(phi));
            let tg = ray_ground(o, dir);
            let tt = ray_sphere(o, dir, R_TOP);
            let t_max = select(tt, tg, tg > 0.0);
            let n = 20;
            let dt = t_max / f32(n);
            var T = vec3f(1.0);
            var L = vec3f(0.0);
            var f = vec3f(0.0);
            for (var i = 0; i < n; i++) {
                let p = o + dir * (f32(i) + 0.5) * dt;
                let pr = length(p);
                let m = medium(pr - R_GROUND);
                let up = p / pr;
                let mu_s = dot(up, sun);
                var ts = trans_lookup(pr, mu_s);
                if (ray_ground(p, sun) > 0.0) {
                    ts = vec3f(0.0);
                }
                let sc = m.ray + vec3f(m.mie);
                let tstep = exp(-m.ext * dt);
                let s = sc * ts / (4.0 * PI);
                L += T * (s - s * tstep) / max(m.ext, vec3f(1e-7));
                f += T * (sc - sc * tstep) / max(m.ext, vec3f(1e-7));
                T *= tstep;
            }
            if (tg > 0.0) {
                let p = o + dir * tg;
                let up = normalize(p);
                let ts = trans_lookup(length(p), dot(up, sun));
                L += T * ts * max(dot(up, sun), 0.0) * GROUND_ALBEDO / PI;
            }
            lum += L / 64.0;
            fms += f / 64.0;
        }
    }
    let psi = lum / max(vec3f(1.0) - fms, vec3f(1e-3));
    textureStore(ms_out, id.xy, vec4f(psi, 1.0));
}

// March the air from `o` along `dir` for `t_max` km, lit by the sun.
// Returns the light gathered (for unit sun) and the mean transmittance.
fn march_air(o: vec3f, dir: vec3f, t_max: f32, n: i32, sun: vec3f) -> vec4f {
    let c = dot(dir, sun);
    let pr_ = phase_ray(c);
    let pm = phase_mie(c);
    let dt = t_max / f32(n);
    var T = vec3f(1.0);
    var L = vec3f(0.0);
    for (var i = 0; i < n; i++) {
        let p = o + dir * (f32(i) + 0.3) * dt;
        let r = length(p);
        let m = medium(r - R_GROUND);
        let up = p / r;
        let mu_s = dot(up, sun);
        var ts = trans_lookup(r, mu_s);
        if (ray_ground(p, sun) > 0.0) {
            ts = vec3f(0.0);
        }
        let ms = ms_lookup(r, mu_s);
        let s = (m.ray * pr_ + vec3f(m.mie * pm)) * ts + (m.ray + vec3f(m.mie)) * ms;
        let tstep = exp(-m.ext * dt);
        L += T * (s - s * tstep) / max(m.ext, vec3f(1e-7));
        T *= tstep;
    }
    return vec4f(L, dot(T, vec3f(1.0 / 3.0)));
}

@compute @workgroup_size(8, 8)
fn skyview(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= SKY_SIZE)) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / vec2f(SKY_SIZE);
    let r = cam_r();
    let horizon = -sqrt(max(0.0, 1.0 - (R_GROUND * R_GROUND) / (r * r)));
    let ah = acos(horizon);
    var zen: f32;
    if (uv.y < 0.5) {
        let x = (1.0 - 2.0 * uv.y);
        zen = ah * (1.0 - x * x);
    } else {
        let x = 2.0 * uv.y - 1.0;
        zen = ah + x * x * (PI - ah);
    }
    let sun = F.sun_dir.xyz;
    let s2 = normalize(vec2f(sun.x, sun.z) + vec2f(1e-6, 0.0));
    let az = uv.x * PI;
    let d2 = vec2f(s2.x * cos(az) - s2.y * sin(az), s2.x * sin(az) + s2.y * cos(az));
    let dir = vec3f(d2.x * sin(zen), cos(zen), d2.y * sin(zen));
    let o = vec3f(0.0, r, 0.0);
    // Sun as seen at the camera's height: the sky table is in a frame whose
    // up is the camera's.
    let tg = ray_ground(o, dir);
    let tt = ray_sphere(o, dir, R_TOP);
    let t_max = select(tt, tg, tg > 0.0);
    let res = march_air(o, dir, t_max, 32, sun);
    textureStore(sky_out, id.xy, vec4f(res.rgb * F.sun_color.rgb, 1.0));
}

@compute @workgroup_size(8, 8)
fn aerial(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(AP_SIZE))) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / f32(AP_SIZE);
    let dir = view_dir(uv);
    let sun = F.sun_dir.xyz;
    let o = vec3f(0.0, cam_r(), 0.0);
    let c = dot(dir, sun);
    let pr_ = phase_ray(c);
    let pm = phase_mie(c);
    var T = vec3f(1.0);
    var L = vec3f(0.0);
    var t0 = 0.0;
    for (var k = 0u; k < AP_SIZE; k++) {
        let s = (f32(k) + 1.0) / f32(AP_SIZE);
        let t1 = s * s * AP_FAR;
        // Two sub-steps per slice.
        for (var j = 0; j < 2; j++) {
            let a = mix(t0, t1, f32(j) / 2.0);
            let b = mix(t0, t1, f32(j + 1) / 2.0);
            let dt = b - a;
            let p = o + dir * (a + b) * 0.5;
            let r = length(p);
            let m = medium(r - R_GROUND);
            let up = p / r;
            let mu_s = dot(up, sun);
            var ts = trans_lookup(r, mu_s);
            if (ray_ground(p, sun) > 0.0) {
                ts = vec3f(0.0);
            }
            let ms = ms_lookup(r, mu_s);
            let sc = (m.ray * pr_ + vec3f(m.mie * pm)) * ts + (m.ray + vec3f(m.mie)) * ms;
            let tstep = exp(-m.ext * dt);
            L += T * (sc - sc * tstep) / max(m.ext, vec3f(1e-7));
            T *= tstep;
        }
        t0 = t1;
        textureStore(ap_out, vec3u(id.xy, k), vec4f(L * F.sun_color.rgb, dot(T, vec3f(1.0 / 3.0))));
    }
}

// ------------------------------------------------------------ sky light

var<workgroup> acc: array<array<vec3f, 9>, 64>;

fn sky_radiance(dir: vec3f) -> vec3f {
    return textureSampleLevel(sky_tex, samp_clamp, skyview_uv(dir, F.sun_dir.xyz), 0.0).rgb;
}

@compute @workgroup_size(64)
fn ambient(@builtin(local_invocation_index) li: u32) {
    let sun = F.sun_dir.xyz;
    let r = cam_r();
    var sun_e = trans_lookup(r, sun.y) * F.sun_color.rgb;
    // The planet hides the sun a little below the horizon; fade over the disc.
    sun_e *= smoothstep(-0.012, 0.006, sun.y);
    let zen = sky_radiance(vec3f(0.0, 1.0, 0.0));
    var c: array<vec3f, 9>;
    for (var k = 0; k < 9; k++) {
        c[k] = vec3f(0.0);
    }
    let n = 1024u;
    for (var j = 0u; j < 16u; j++) {
        let i = li * 16u + j;
        let y = 1.0 - (f32(i) + 0.5) / f32(n) * 2.0;
        let rr = sqrt(max(0.0, 1.0 - y * y));
        let phi = f32(i) * 2.39996323;
        let d = vec3f(cos(phi) * rr, y, sin(phi) * rr);
        var L: vec3f;
        if (d.y > -0.03) {
            L = sky_radiance(d);
        } else {
            // Land below: green-brown, lit by the sun and the sky.
            L = vec3f(0.09, 0.1, 0.05) / PI * (sun_e * max(sun.y, 0.0) + zen * PI * 0.8);
        }
        let w = 4.0 * PI / f32(n);
        c[0] += L * 0.282095 * w;
        c[1] += L * 0.488603 * d.y * w;
        c[2] += L * 0.488603 * d.z * w;
        c[3] += L * 0.488603 * d.x * w;
        c[4] += L * 1.092548 * d.x * d.y * w;
        c[5] += L * 1.092548 * d.y * d.z * w;
        c[6] += L * 0.315392 * (3.0 * d.z * d.z - 1.0) * w;
        c[7] += L * 1.092548 * d.x * d.z * w;
        c[8] += L * 0.546274 * (d.x * d.x - d.y * d.y) * w;
    }
    for (var k = 0; k < 9; k++) {
        acc[li][k] = c[k];
    }
    workgroupBarrier();
    if (li == 0u) {
        var t: array<vec3f, 9>;
        for (var k = 0; k < 9; k++) {
            t[k] = vec3f(0.0);
        }
        for (var i = 0u; i < 64u; i++) {
            for (var k = 0; k < 9; k++) {
                t[k] += acc[i][k];
            }
        }
        // Cosine-lobe convolution, divided by pi: evaluating gives the
        // light a white diffuse surface sends back.
        let band = array<f32, 9>(1.0, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.25, 0.25, 0.25, 0.25, 0.25);
        for (var k = 0; k < 9; k++) {
            atmo.sh[k] = vec4f(t[k] * band[k], 0.0);
        }
        atmo.sun = vec4f(sun_e, 1.0);
        atmo.zenith = vec4f(zen, 1.0);
        let hz = normalize(vec3f(sun.x, 0.02, sun.z));
        atmo.horizon = vec4f(sky_radiance(hz), 1.0);
    }
}
