// Deferred lighting (sun with cascaded shadows, sky light, foliage that
// glows when the sun is behind it, aerial perspective, sky and clouds),
// volumetric light through the shadow maps, and screen-space reflections
// on the wet road.

struct Atmo {
    sh: array<vec4f, 9>,
    sun: vec4f,
    zenith: vec4f,
    horizon: vec4f,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(2) var samp_clamp: sampler;
@group(0) @binding(3) var cmp_samp: sampler_comparison;
@group(0) @binding(4) var albedo_t: texture_2d<f32>;
@group(0) @binding(5) var normal_t: texture_2d<f32>;
@group(0) @binding(6) var mat_t: texture_2d<f32>;
@group(0) @binding(7) var depth_t: texture_depth_2d;
@group(0) @binding(8) var ao_t: texture_2d<f32>;
@group(0) @binding(9) var shadow_t: texture_depth_2d_array;
@group(0) @binding(10) var trans_tex: texture_2d<f32>;
@group(0) @binding(11) var sky_tex: texture_2d<f32>;
@group(0) @binding(12) var ap_tex: texture_3d<f32>;
@group(0) @binding(13) var<storage, read> atmo: Atmo;
@group(0) @binding(15) var lit_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(16) var vol_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(17) var lit_in: texture_2d<f32>;
@group(0) @binding(18) var vol_in: texture_2d<f32>;
@group(0) @binding(19) var comp_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(20) var cloud_t: texture_2d<f32>;
@group(0) @binding(21) var cshadow_t: texture_2d<f32>;
@group(0) @binding(22) var tshadow_t: texture_2d<f32>;
// Ray-traced sky and bounce light (rgb) and openness (a), at half size.
@group(0) @binding(23) var rt_t: texture_2d<f32>;
// Ray-traced sun visibility near the rider, and the wet road's reflection.
@group(0) @binding(24) var rtsh_t: texture_2d<f32>;
@group(0) @binding(25) var rtrefl_t: texture_2d<f32>;

const AP_FAR: f32 = 32.0;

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
    return textureSampleLevel(sky_tex, samp_clamp, skyview_uv(dir, F.sun_dir.xyz), 0.0).rgb;
}

fn env_spec(r: vec3f, rough: f32) -> vec3f {
    var rr = r;
    rr.y = max(rr.y, 0.02);
    let sky = sky_radiance(normalize(rr));
    let below = sh_eval(vec3f(0.0, -1.0, 0.0));
    let s = mix(sky, below, smoothstep(0.0, -0.2, r.y));
    return mix(s, sh_eval(r), smoothstep(0.25, 0.75, rough));
}

// ------------------------------------------------------------ clouds

// Marched in clouds.wgsl at a fraction of the screen: light from the clouds
// (premultiplied) and how much of the sky behind still shows.
fn clouds(uv: vec2f) -> vec4f {
    if (!has(F_CLOUDS)) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    return textureSampleLevel(cloud_t, samp_clamp, uv, 0.0);
}

// Sunlight left after the cloud layer, from the map clouds.wgsl makes.
fn cloud_shadow(world: vec3f) -> f32 {
    let sun = F.sun_dir.xyz;
    if (!has(F_CLOUDS) || sun.y < 0.03) {
        return 1.0;
    }
    let mid = (C_BASE + C_TOP) * 0.5;
    let centre = F.cam_pos.xz + sun.xz / sun.y * (mid - F.cam_pos.y);
    let q = world.xz + sun.xz / sun.y * (mid - world.y);
    let uv = (q - centre) / SHADOW_SPAN + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return 1.0;
    }
    return textureSampleLevel(cshadow_t, samp_clamp, uv, 0.0).r;
}

// Hills between a point and the sun, from the map clouds.wgsl makes over
// the far height map. Inside the cascades only big hills count (the
// cascades draw the near ones finer); beyond them, every hill.
fn terrain_shadow(world: vec3f, vd: f32) -> f32 {
    let fh = F.region.z;
    if (!has(F_SHADOWS) || any(abs(world.xz) > vec2f(fh))) {
        return 1.0;
    }
    let s = textureSampleLevel(tshadow_t, samp_clamp, (world.xz + fh) / (2.0 * fh), 0.0);
    let near = 1.0 - smoothstep(F.cascade_splits.w * 0.7, F.cascade_splits.w, vd);
    let bias = mix(2.5, 14.0, near);
    let soft = s.g * 0.01 + 3.0;
    return smoothstep(-soft, soft, world.y - s.r + bias);
}

// ------------------------------------------------------------ shadows

fn cascade_of(vd: f32) -> i32 {
    for (var i = 0; i < 4; i++) {
        if (vd < F.cascade_splits[i]) {
            return i;
        }
    }
    return 4;
}

fn shadow_coord(world: vec3f, c: i32) -> vec3f {
    let p = F.cascade_vp[c] * vec4f(world, 1.0);
    return vec3f(p.xy * vec2f(0.5, -0.5) + 0.5, p.z);
}

const POISSON: array<vec2f, 12> = array<vec2f, 12>(
    vec2f(-0.326, -0.406), vec2f(-0.840, -0.074), vec2f(-0.696, 0.457),
    vec2f(-0.203, 0.621), vec2f(0.962, -0.195), vec2f(0.473, -0.480),
    vec2f(0.519, 0.767), vec2f(0.185, -0.893), vec2f(0.507, 0.064),
    vec2f(0.896, 0.412), vec2f(-0.322, -0.933), vec2f(-0.792, -0.598),
);

fn shadow_pcf(world: vec3f, n: vec3f, vd: f32, px: vec2f) -> f32 {
    if (!has(F_SHADOWS)) {
        return 1.0;
    }
    var c = cascade_of(vd);
    if (c >= 4) {
        return 1.0;
    }
    let lo = select(0.0, F.cascade_splits[max(c - 1, 0)], c > 0);
    let f = (vd - lo) / (F.cascade_splits[c] - lo);
    if (f > 0.85 && ign(px, F.params.z + 7.0) < (f - 0.85) / 0.15) {
        c += 1;
        if (c >= 4) {
            return 1.0;
        }
    }
    let texel = F.cascade_texel[c];
    let wp = world + n * texel * 1.8 + F.sun_dir.xyz * texel * 0.5;
    let sc = shadow_coord(wp, c);
    if (any(sc.xy < vec2f(0.0)) || any(sc.xy > vec2f(1.0)) || sc.z > 1.0) {
        return 1.0;
    }
    let ang = ign(px, F.params.z) * 6.2831853;
    let rot = mat2x2f(cos(ang), sin(ang), -sin(ang), cos(ang));
    let dim = f32(textureDimensions(shadow_t).x);
    let radius = 1.7 / dim;
    var s = 0.0;
    for (var i = 0; i < 12; i++) {
        let o = rot * POISSON[i] * radius;
        s += textureSampleCompareLevel(shadow_t, cmp_samp, sc.xy + o, c, sc.z - 0.0002);
    }
    return s / 12.0;
}

fn shadow_tap(world: vec3f, vd: f32) -> f32 {
    if (!has(F_SHADOWS)) {
        return 1.0;
    }
    var c = cascade_of(vd);
    if (has(F_RT_SHADOWS)) {
        // The first cascade has no trees in this mode; the second covers it.
        c = max(c, 1);
    }
    if (c >= 4) {
        return 1.0;
    }
    let sc = shadow_coord(world, c);
    if (any(sc.xy < vec2f(0.0)) || any(sc.xy > vec2f(1.0)) || sc.z > 1.0) {
        return 1.0;
    }
    return textureSampleCompareLevel(shadow_t, cmp_samp, sc.xy, c, sc.z - 0.0004);
}

// ------------------------------------------------------------ shading

fn d_ggx(ndh: f32, a: f32) -> f32 {
    let a2 = a * a;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

fn v_smith(ndv: f32, ndl: f32, a: f32) -> f32 {
    let a2 = a * a;
    let gv = ndl * sqrt(ndv * ndv * (1.0 - a2) + a2);
    let gl = ndv * sqrt(ndl * ndl * (1.0 - a2) + a2);
    return 0.5 / max(gv + gl, 1e-5);
}

fn f_env(f0: vec3f, ndv: f32, rough: f32) -> vec3f {
    return f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(1.0 - ndv, 5.0);
}

fn aerial(uv: vec2f, dist_m: f32) -> vec4f {
    let s = sqrt(dist_m * 0.001 / AP_FAR);
    let w = s - 0.5 / 32.0;
    var ap = textureSampleLevel(ap_tex, samp_clamp, vec3f(uv, clamp(w, 0.0, 1.0)), 0.0);
    let k = clamp(s * 32.0, 0.0, 1.0);
    return mix(vec4f(0.0, 0.0, 0.0, 1.0), ap, k);
}

@compute @workgroup_size(8, 8)
fn lighting(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let px = vec2i(id.xy);
    let uv = (vec2f(id.xy) + 0.5) * F.screen.zw;
    let d = textureLoad(depth_t, px, 0);
    let dir = view_dir(uv);
    let sun = F.sun_dir.xyz;
    let sun_e = atmo.sun.rgb;
    if (d <= 0.0) {
        var c = sky_radiance(dir);
        let cs = dot(dir, sun);
        let disc = cos(0.0047 * 1.6);
        if (cs > disc - 0.00004) {
            let edge = smoothstep(disc - 0.00004, disc + 0.00002, cs);
            let limb = 0.55 + 0.45 * sqrt(clamp((cs - disc) / (1.0 - disc), 0.0, 1.0));
            c += sun_e * 2600.0 * edge * limb;
        }
        let cl = clouds(uv);
        c = c * cl.a + cl.rgb;
        textureStore(lit_out, px, vec4f(min(c, vec3f(30000.0)), 1.0));
        return;
    }
    let world = world_from_depth(uv, d);
    let a = textureLoad(albedo_t, px, 0);
    let nr = textureLoad(normal_t, px, 0);
    let mt = textureLoad(mat_t, px, 0);
    let albedo = a.rgb;
    let n = normalize(nr.xyz);
    let rough = clamp(nr.w, 0.03, 1.0);
    let ar = rough * rough;
    let v = normalize(F.cam_pos.xyz - world);
    let vd = dot(world - F.cam_pos.xyz, F.cam_fwd.xyz);
    var sh = min(shadow_pcf(world, n, vd, vec2f(id.xy)), terrain_shadow(world, vd));
    if (has(F_RT_SHADOWS) && vd <= F.cascade_splits.x) {
        sh = min(sh, textureLoad(rtsh_t, px, 0).r);
    }
    sh *= cloud_shadow(world);
    var ao = mt.r;
    var sky_light = sh_eval(n);
    if (has(F_RT_LIGHT)) {
        // Traced: the sky each pixel really sees, and the light the trees,
        // walls and land around it send back. The baked crown shading
        // already counts some of the same leaves, so only half of it stays.
        let g = textureSampleLevel(rt_t, samp_clamp, uv, 0.0);
        sky_light = g.rgb * sqrt(mt.r);
        ao *= g.a;
    } else {
        if (has(F_AO)) {
            ao *= textureSampleLevel(ao_t, samp_clamp, uv + 0.5 * F.screen.zw, 0.0).r;
        }
        sky_light *= ao;
    }
    let f0 = vec3f(0.04 * mt.b * 2.0);
    let ndl = max(dot(n, sun), 0.0);
    let ndv = max(dot(n, v), 1e-3);
    let h = normalize(sun + v);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);
    let fr = f0 + (1.0 - f0) * pow(1.0 - vdh, 5.0);
    let spec = d_ggx(ndh, ar) * v_smith(ndv, ndl, ar) * fr;
    var c = (albedo / PI * (1.0 - fr) + spec) * sun_e * ndl * sh;

    // Light through leaves and blades: strongest looking into the sun.
    if (mt.a > 0.0) {
        let back = pow(clamp(dot(-v, sun), 0.0, 1.0), 5.0);
        let through = clamp(dot(-n, sun) * 0.5 + 0.5, 0.0, 1.0);
        let tint = albedo * vec3f(1.05, 1.2, 0.6) + vec3f(0.01, 0.02, 0.0);
        c += tint * mt.a * sun_e * sh * (0.18 * through + 1.9 * back) / PI;
    }

    let amb = sky_light * albedo;
    let r = reflect(-v, n);
    let spec_occ = clamp(pow(ndv + ao, exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
    c += amb + env_spec(r, rough) * f_env(f0, ndv, rough) * spec_occ;

    let ap = aerial(uv, length(world - F.cam_pos.xyz));
    c = c * ap.a + ap.rgb;
    // RT_DEBUG views (spike only): 1 traced shadow, 2 traced sky and bounce
    // light, 4 cascade shadow with the placed things, 5 traced scene check.
    if (F.flags.y == 1u) {
        c = vec3f(textureLoad(rtsh_t, px, 0).r * 3.0);
    } else if (F.flags.y == 2u) {
        c = textureSampleLevel(rt_t, samp_clamp, uv, 0.0).rgb;
    } else if (F.flags.y == 4u) {
        c = vec3f(shadow_pcf(world, n, vd, vec2f(id.xy)) * 3.0);
    } else if (F.flags.y == 5u) {
        let v = textureLoad(rtsh_t, px, 0).r;
        c = select(select(select(vec3f(0.0), vec3f(3.0, 0.0, 0.0), v > 0.1), vec3f(0.0, 0.0, 3.0), v > 0.5), vec3f(0.0, 3.0, 0.0), v > 0.9);
    }
    textureStore(lit_out, px, vec4f(c, 1.0));
}

// ------------------------------------------------------------ volumetric light

fn mist(p: vec3f, tt: f32) -> f32 {
    let h = p.y - mist_top();
    if (h > 45.0) {
        return 0.0;
    }
    return F.fog.x * MIST_K * exp(-max(h, 0.0) / MIST_H) * mist_bank(p.xz, tt);
}

@compute @workgroup_size(8, 8)
fn volumetric(@builtin(global_invocation_id) id: vec3u) {
    let hs = vec2u(ceil(F.screen.xy * 0.5));
    if (any(id.xy >= hs)) {
        return;
    }
    if (!has(F_VOLUMETRIC)) {
        textureStore(vol_out, id.xy, vec4f(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let full = vec2i(min(id.xy * 2u, vec2u(F.screen.xy) - 1u));
    let uv = (vec2f(id.xy) + 0.5) / vec2f(hs);
    let d = textureLoad(depth_t, full, 0);
    let dir = view_dir(uv);
    let cam = F.cam_pos.xyz;
    var dist = 1e7;
    if (d > 0.0) {
        dist = length(world_from_depth(uv, d) - cam);
    }
    let reach = F.params.w;
    let t_end = min(dist, reach);
    let sun = F.sun_dir.xyz;
    let sun_e = atmo.sun.rgb;
    let g = F.fog.w;
    let ph = mix(phase_hg(dot(dir, sun), g), phase_hg(dot(dir, sun), 0.2), 0.25);
    let amb = atmo.sh[0].rgb * 0.282095 * 0.8;
    let fwd_dot = dot(dir, F.cam_fwd.xyz);
    let jit = ign(vec2f(id.xy), F.params.z);
    let n = 28;
    var T = 1.0;
    var L = vec3f(0.0);
    let tt = F.cam_pos.w;
    for (var i = 0; i < n; i++) {
        let s0 = (f32(i) + jit) / f32(n);
        let s1 = (f32(i) + 1.0 + jit) / f32(n);
        let t0 = s0 * s0 * reach;
        if (t0 >= t_end) {
            break;
        }
        let t1 = min(s1 * s1 * reach, t_end);
        let dt = t1 - t0;
        let tm = (t0 + t1) * 0.5;
        let p = cam + dir * tm;
        var dens = F.fog.x * exp(-max(p.y - F.fog.z, 0.0) * F.fog.y);
        dens *= 0.55 + 0.9 * vnoise(p.xz * 0.035 + F.wind.xy * tt * 0.6);
        let dm = mist(p, tt);
        let vis = min(shadow_tap(p, tm * fwd_dot), terrain_shadow(p, tm * fwd_dot)) * cloud_shadow(p);
        let lin = sun_e * ph * vis + amb;
        // Dense mist scatters light many times over, so it glows almost evenly.
        let lin_m = sun_e * (0.2 + ph) * vis + amb * 1.6;
        let ext = (dens + dm) * 1.05;
        let ts = exp(-ext * dt);
        L += T * (lin * dens + lin_m * dm) * (1.0 - ts) / max(ext, 1e-7);
        T *= ts;
    }
    // Beyond the marched reach: height fog without shadows, worked out exactly.
    if (dist > reach) {
        let far_end = min(dist, 9000.0);
        let len = far_end - reach;
        let y0 = cam.y + dir.y * reach - F.fog.z;
        let k = F.fog.y;
        let a = F.fog.x * exp(-max(y0, 0.0) * k);
        let dy = dir.y * k;
        var od = a * len;
        if (abs(dy) > 1e-5) {
            od = a * (1.0 - exp(-dy * len)) / dy;
        }
        // The mist layer the same way, as thick as its bank where the ray ends.
        let k2 = 1.0 / MIST_H;
        let y2 = cam.y + dir.y * reach - mist_top();
        let a2 = F.fog.x * MIST_K * exp(-max(y2, 0.0) * k2);
        let dy2 = dir.y * k2;
        var od2 = a2 * len;
        if (abs(dy2) > 1e-5) {
            od2 = a2 * (1.0 - exp(-max(dy2 * len, -6.0))) / dy2;
        }
        od = max(od, 0.0);
        od2 = max(od2, 0.0) * mist_bank((cam + dir * far_end).xz, tt);
        let t2 = exp(-(od + od2) * 1.05);
        let lin = (sun_e * ph + amb) * od + (sun_e * (0.2 + ph) + amb * 1.6) * od2;
        L += T * lin / max(od + od2, 1e-7) * (1.0 - t2) / 1.05;
        T *= t2;
    }
    textureStore(vol_out, id.xy, vec4f(L, T));
}

// ------------------------------------------------------------ reflections and fog

fn ssr(px: vec2i, uv: vec2f, d: f32, mt: vec4f) -> vec3f {
    let world = world_from_depth(uv, d);
    let nr = textureLoad(normal_t, px, 0);
    let n = normalize(nr.xyz);
    let rough = clamp(nr.w, 0.03, 1.0);
    let v = normalize(F.cam_pos.xyz - world);
    let r = reflect(-v, n);
    let smooth_ = 1.0 - smoothstep(0.12, 0.42, rough);
    if (r.y < -0.05 || smooth_ <= 0.0) {
        return vec3f(0.0);
    }
    let f0 = vec3f(0.04 * mt.b * 2.0);
    let ndv = max(dot(n, v), 1e-3);
    let fe = f_env(f0, ndv, rough);
    let p0 = world + n * 0.03;
    let p1 = p0 + r * 90.0;
    let c0 = F.view_proj * vec4f(p0, 1.0);
    var c1 = F.view_proj * vec4f(p1, 1.0);
    if (c1.w < 0.1) {
        let k = (c0.w - 0.1) / (c0.w - c1.w);
        c1 = mix(c0, c1, k);
    }
    let s0 = vec3f(c0.xy / c0.w * vec2f(0.5, -0.5) + 0.5, 1.0 / c0.w);
    let s1 = vec3f(c1.xy / c1.w * vec2f(0.5, -0.5) + 0.5, 1.0 / c1.w);
    let jit = ign(vec2f(px), F.params.z);
    let steps = 56;
    var hit = false;
    var lo = 0.0;
    var hi = 0.0;
    for (var i = 1; i <= steps; i++) {
        let t = pow((f32(i) - 1.0 + jit) / f32(steps), 1.6);
        let s = mix(s0, s1, t);
        if (any(s.xy < vec2f(0.0)) || any(s.xy > vec2f(1.0))) {
            break;
        }
        let ray_vd = 1.0 / s.z;
        let sd = textureLoad(depth_t, vec2i(s.xy * F.screen.xy), 0);
        let scene_vd = select(1e9, view_depth(sd), sd > 0.0);
        let diff = ray_vd - scene_vd;
        if (diff > 0.0 && diff < 0.6 + ray_vd * 0.03) {
            hit = true;
            hi = t;
            break;
        }
        lo = t;
    }
    if (!hit) {
        return vec3f(0.0);
    }
    for (var k = 0; k < 6; k++) {
        let mid = (lo + hi) * 0.5;
        let s = mix(s0, s1, mid);
        let sd = textureLoad(depth_t, vec2i(s.xy * F.screen.xy), 0);
        let scene_vd = select(1e9, view_depth(sd), sd > 0.0);
        if (1.0 / s.z > scene_vd) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let s = mix(s0, s1, hi);
    let hp = vec2i(s.xy * F.screen.xy);
    let col = textureLoad(lit_in, hp, 0).rgb;
    let edge = smoothstep(0.0, 0.08, s.x) * smoothstep(1.0, 0.92, s.x) * smoothstep(0.0, 0.08, s.y) * smoothstep(1.0, 0.9, s.y);
    let conf = edge * (1.0 - smoothstep(0.7, 1.0, hi));
    return fe * smooth_ * conf * (min(col, vec3f(2000.0)) - env_spec(r, rough));
}

fn rt_reflection(px: vec2i, uv: vec2f, d: f32, mt: vec4f) -> vec3f {
    let world = world_from_depth(uv, d);
    let nr = textureLoad(normal_t, px, 0);
    let n = normalize(nr.xyz);
    let rough = clamp(nr.w, 0.03, 1.0);
    let v = normalize(F.cam_pos.xyz - world);
    let r = reflect(-v, n);
    let smooth_ = 1.0 - smoothstep(0.12, 0.42, rough);
    let refl = textureLoad(rtrefl_t, px, 0);
    if (r.y < -0.05 || smooth_ <= 0.0 || refl.a <= 0.0) {
        return vec3f(0.0);
    }
    let f0 = vec3f(0.04 * mt.b * 2.0);
    let fe = f_env(f0, max(dot(n, v), 1e-3), rough);
    let ap = aerial(uv, length(world - F.cam_pos.xyz) * 2.0);
    return fe * smooth_ * ((refl.rgb * ap.a + ap.rgb) - env_spec(r, rough));
}

@compute @workgroup_size(8, 8)
fn composite(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let px = vec2i(id.xy);
    let uv = (vec2f(id.xy) + 0.5) * F.screen.zw;
    var c = textureLoad(lit_in, px, 0).rgb;
    let d = textureLoad(depth_t, px, 0);
    if (has(F_SSR) && d > 0.0) {
        let mt = textureLoad(mat_t, px, 0);
        if (mt.g > 0.02) {
            if (has(F_RT_REFLECT)) {
                c += rt_reflection(px, uv, d, mt);
            } else {
                c += ssr(px, uv, d, mt);
            }
        }
    }
    if (has(F_VOLUMETRIC)) {
        let v = textureSampleLevel(vol_in, samp_clamp, uv, 0.0);
        c = c * v.a + v.rgb;
    }
    textureStore(comp_out, px, vec4f(max(c, vec3f(0.0)), 1.0));
}
