// Ground-truth ambient occlusion, temporal anti-aliasing, bloom with lens
// ghosts, eye adaptation, and the final picture (tone map, grade, motion
// blur, grain).

struct Exposure {
    value: f32,
    avg: f32,
    pad0: f32,
    pad1: f32,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var samp_clamp: sampler;
@group(0) @binding(2) var depth_t: texture_depth_2d;
@group(0) @binding(3) var normal_t: texture_2d<f32>;
@group(0) @binding(4) var motion_t: texture_2d<f32>;
@group(0) @binding(5) var ao_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var cur_t: texture_2d<f32>;
@group(0) @binding(7) var hist_t: texture_2d<f32>;
@group(0) @binding(8) var taa_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(9) var src_t: texture_2d<f32>;
@group(0) @binding(10) var dst_t: texture_storage_2d<rgba16float, write>;
@group(0) @binding(11) var add_t: texture_2d<f32>;
@group(0) @binding(12) var<storage, read_write> expo: Exposure;
@group(0) @binding(13) var bloom_t: texture_2d<f32>;
@group(0) @binding(14) var ghost_t: texture_2d<f32>;
@group(0) @binding(15) var<storage, read> expo_r: Exposure;

// ============================================================ GTAO

fn view_pos(px: vec2f) -> vec3f {
    let d = textureLoad(depth_t, vec2i(px), 0);
    let uv = (px + 0.5) * F.screen.zw;
    let p = F.inv_proj * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, max(d, 1e-7), 1.0);
    return p.xyz / p.w;
}

fn fast_acos(x: f32) -> f32 {
    let a = abs(x);
    var r = -0.156583 * a + PI * 0.5;
    r *= sqrt(1.0 - a);
    return select(PI - r, r, x >= 0.0);
}

@compute @workgroup_size(8, 8)
fn gtao(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let pxf = vec2f(id.xy);
    let d = textureLoad(depth_t, vec2i(id.xy), 0);
    if (d <= 0.0 || !has(F_AO)) {
        textureStore(ao_out, id.xy, vec4f(1.0));
        return;
    }
    let P = view_pos(pxf);
    let nw = textureLoad(normal_t, vec2i(id.xy), 0).xyz;
    let N = normalize((F.view * vec4f(nw, 0.0)).xyz);
    let V = normalize(-P);
    let radius = F.params2.w;
    let proj_scale = F.proj[1][1] * 0.5 * F.screen.y;
    let r_px = clamp(radius * proj_scale / max(-P.z, 0.01), 3.0, 96.0);
    let falloff_range = 0.6 * radius;
    let falloff_mul = -1.0 / falloff_range;
    let falloff_add = (radius - falloff_range) / falloff_range + 1.0;
    let noise = ign(pxf, F.params.z);
    let noise2 = ign(pxf + vec2f(17.0, 31.0), F.params.z);
    let slices = 2;
    let steps = 6;
    var vis = 0.0;
    for (var sl = 0; sl < slices; sl++) {
        let phi = (f32(sl) + noise) * PI / f32(slices);
        let omega = vec2f(cos(phi), sin(phi));
        let dir_v = vec3f(omega.x, -omega.y, 0.0);
        let ortho = dir_v - dot(dir_v, V) * V;
        let axis = normalize(cross(ortho, V));
        let pn = N - axis * dot(N, axis);
        let pn_len = length(pn);
        let sign_n = sign(dot(ortho, pn));
        let cos_n = clamp(dot(pn, V) / max(pn_len, 1e-4), 0.0, 1.0);
        let nang = sign_n * fast_acos(cos_n);
        let low0 = cos(nang + PI * 0.5);
        let low1 = cos(nang - PI * 0.5);
        var hc0 = low0;
        var hc1 = low1;
        for (var st = 0; st < steps; st++) {
            let t = (f32(st) + noise2) / f32(steps);
            let off = omega * max(t * t * r_px, f32(st) + 1.0);
            let s0 = view_pos(clamp(pxf + off, vec2f(0.0), F.screen.xy - 1.0));
            let s1 = view_pos(clamp(pxf - off, vec2f(0.0), F.screen.xy - 1.0));
            let d0 = s0 - P;
            let d1 = s1 - P;
            let l0 = length(d0);
            let l1 = length(d1);
            let h0 = dot(d0 / max(l0, 1e-4), V);
            let h1 = dot(d1 / max(l1, 1e-4), V);
            let w0 = clamp(l0 * falloff_mul + falloff_add, 0.0, 1.0);
            let w1 = clamp(l1 * falloff_mul + falloff_add, 0.0, 1.0);
            hc0 = max(hc0, mix(low0, h0, w0));
            hc1 = max(hc1, mix(low1, h1, w1));
        }
        var a0 = -fast_acos(hc1);
        var a1 = fast_acos(hc0);
        a0 = nang + clamp(a0 - nang, -PI * 0.5, PI * 0.5);
        a1 = nang + clamp(a1 - nang, -PI * 0.5, PI * 0.5);
        let i0 = (cos_n + 2.0 * a0 * sin(nang) - cos(2.0 * a0 - nang)) * 0.25;
        let i1 = (cos_n + 2.0 * a1 * sin(nang) - cos(2.0 * a1 - nang)) * 0.25;
        vis += pn_len * (i0 + i1);
    }
    vis = clamp(vis / f32(slices), 0.0, 1.0);
    // Soften a touch: grass and leaves are thin.
    vis = pow(vis, 0.85);
    textureStore(ao_out, id.xy, vec4f(vis, vis, vis, 1.0));
}

// ============================================================ TAA

fn rgb_to_ycocg(c: vec3f) -> vec3f {
    return vec3f(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * c.r - 0.5 * c.b,
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b,
    );
}

fn ycocg_to_rgb(c: vec3f) -> vec3f {
    return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

fn tm(c: vec3f) -> vec3f {
    return c / (1.0 + luminance(c));
}

fn tm_inv(c: vec3f) -> vec3f {
    return c / max(1.0 - luminance(c), 1e-4);
}

fn history_catmull(uv: vec2f) -> vec3f {
    let size = F.screen.xy;
    let pos = uv * size;
    let c = floor(pos - 0.5) + 0.5;
    let f = pos - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let o12 = w2 / w12;
    let t0 = (c - 1.0) / size;
    let t3 = (c + 2.0) / size;
    let t12 = (c + o12) / size;
    var r = vec3f(0.0);
    r += textureSampleLevel(hist_t, samp_clamp, vec2f(t12.x, t0.y), 0.0).rgb * w12.x * w0.y;
    r += textureSampleLevel(hist_t, samp_clamp, vec2f(t0.x, t12.y), 0.0).rgb * w0.x * w12.y;
    r += textureSampleLevel(hist_t, samp_clamp, vec2f(t12.x, t12.y), 0.0).rgb * w12.x * w12.y;
    r += textureSampleLevel(hist_t, samp_clamp, vec2f(t3.x, t12.y), 0.0).rgb * w3.x * w12.y;
    r += textureSampleLevel(hist_t, samp_clamp, vec2f(t12.x, t3.y), 0.0).rgb * w12.x * w3.y;
    let wsum = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(r / wsum, vec3f(0.0));
}

@compute @workgroup_size(8, 8)
fn taa(@builtin(global_invocation_id) id: vec3u) {
    if (any(vec2f(id.xy) >= F.screen.xy)) {
        return;
    }
    let px = vec2i(id.xy);
    let cur = textureLoad(cur_t, px, 0).rgb;
    if (!has(F_TAA) || F.params.z < 1.0) {
        textureStore(taa_out, px, vec4f(cur, 1.0));
        return;
    }
    let maxp = vec2i(F.screen.xy) - 1;
    // Motion of the nearest surface around, so edges move with the front.
    var best_d = -1.0;
    var best = px;
    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = clamp(px + vec2i(x, y), vec2i(0), maxp);
            let dd = textureLoad(depth_t, q, 0);
            if (dd > best_d) {
                best_d = dd;
                best = q;
            }
            let s = rgb_to_ycocg(tm(textureLoad(cur_t, q, 0).rgb));
            m1 += s;
            m2 += s * s;
        }
    }
    let mv = textureLoad(motion_t, best, 0).xy;
    let uv = (vec2f(id.xy) + 0.5) * F.screen.zw;
    let prev_uv = uv - mv;
    let mean = m1 / 9.0;
    let sigma = sqrt(max(m2 / 9.0 - mean * mean, vec3f(0.0)));
    let lo = mean - sigma * 1.25;
    let hi = mean + sigma * 1.25;
    var hist = rgb_to_ycocg(tm(history_catmull(prev_uv)));
    // Clip toward the mean, not just clamp: fewer smears.
    let cdir = hist - mean;
    let ext = max(abs(cdir) / max(hi - mean, vec3f(1e-5)), vec3f(1.0));
    hist = mean + cdir / max(ext.x, max(ext.y, ext.z));
    var alpha = 0.09;
    if (any(prev_uv < vec2f(0.0)) || any(prev_uv > vec2f(1.0))) {
        alpha = 1.0;
    }
    // Fast movers keep less history.
    alpha = max(alpha, clamp(length(mv * F.screen.xy) * 0.006, 0.0, 0.3));
    let res = mix(hist, rgb_to_ycocg(tm(cur)), alpha);
    textureStore(taa_out, px, vec4f(tm_inv(max(ycocg_to_rgb(res), vec3f(0.0))), 1.0));
}

// ============================================================ bloom

@compute @workgroup_size(8, 8)
fn down(@builtin(global_invocation_id) id: vec3u) {
    let dims = textureDimensions(dst_t);
    if (any(id.xy >= dims)) {
        return;
    }
    let sdim = vec2f(textureDimensions(src_t));
    let uv = (vec2f(id.xy) + 0.5) / vec2f(dims);
    let t = 1.0 / sdim;
    // 13-tap filter, with partial Karis averages to tame fireflies.
    let a = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-2.0, -2.0), 0.0).rgb;
    let b = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(0.0, -2.0), 0.0).rgb;
    let c = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(2.0, -2.0), 0.0).rgb;
    let d = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-2.0, 0.0), 0.0).rgb;
    let e = textureSampleLevel(src_t, samp_clamp, uv, 0.0).rgb;
    let f = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(2.0, 0.0), 0.0).rgb;
    let g = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-2.0, 2.0), 0.0).rgb;
    let h = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(0.0, 2.0), 0.0).rgb;
    let i = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(2.0, 2.0), 0.0).rgb;
    let j = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-1.0, -1.0), 0.0).rgb;
    let k = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(1.0, -1.0), 0.0).rgb;
    let l = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-1.0, 1.0), 0.0).rgb;
    let m = textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(1.0, 1.0), 0.0).rgb;
    let g0 = (j + k + l + m) * 0.25;
    let g1 = (a + b + d + e) * 0.25;
    let g2 = (b + c + e + f) * 0.25;
    let g3 = (d + e + g + h) * 0.25;
    let g4 = (e + f + h + i) * 0.25;
    let kw = vec4f(1.0 / (1.0 + luminance(g1)), 1.0 / (1.0 + luminance(g2)), 1.0 / (1.0 + luminance(g3)), 1.0 / (1.0 + luminance(g4)));
    let k0 = 1.0 / (1.0 + luminance(g0));
    var res = (g0 * k0 * 0.5 + (g1 * kw.x + g2 * kw.y + g3 * kw.z + g4 * kw.w) * 0.125)
        / (k0 * 0.5 + (kw.x + kw.y + kw.z + kw.w) * 0.125);
    textureStore(dst_t, id.xy, vec4f(min(res, vec3f(60000.0)), 1.0));
}

@compute @workgroup_size(8, 8)
fn up(@builtin(global_invocation_id) id: vec3u) {
    let dims = textureDimensions(dst_t);
    if (any(id.xy >= dims)) {
        return;
    }
    let uv = (vec2f(id.xy) + 0.5) / vec2f(dims);
    let t = 1.0 / vec2f(textureDimensions(src_t));
    var s = vec3f(0.0);
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-1.0, -1.0), 0.0).rgb;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(0.0, -1.0), 0.0).rgb * 2.0;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(1.0, -1.0), 0.0).rgb;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-1.0, 0.0), 0.0).rgb * 2.0;
    s += textureSampleLevel(src_t, samp_clamp, uv, 0.0).rgb * 4.0;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(1.0, 0.0), 0.0).rgb * 2.0;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(-1.0, 1.0), 0.0).rgb;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(0.0, 1.0), 0.0).rgb * 2.0;
    s += textureSampleLevel(src_t, samp_clamp, uv + t * vec2f(1.0, 1.0), 0.0).rgb;
    s /= 16.0;
    let base = textureLoad(add_t, vec2i(id.xy), 0).rgb;
    textureStore(dst_t, id.xy, vec4f(base + s * 0.85, 1.0));
}

var<workgroup> lum_acc: array<f32, 256>;
var<workgroup> w_acc: array<f32, 256>;

@compute @workgroup_size(256)
fn exposure(@builtin(local_invocation_index) li: u32) {
    let dims = textureDimensions(src_t);
    var s = 0.0;
    var w = 0.0;
    let n = dims.x * dims.y;
    for (var i = li; i < n; i += 256u) {
        let p = vec2u(i % dims.x, i / dims.x);
        let uv = (vec2f(p) + 0.5) / vec2f(dims);
        // Centre-weighted metering, like a camera.
        let cw = 1.0 - 0.6 * length(uv - vec2f(0.5, 0.55));
        let l = luminance(textureLoad(src_t, vec2i(p), 0).rgb);
        s += log2(max(l, 1e-5)) * cw;
        w += cw;
    }
    lum_acc[li] = s;
    w_acc[li] = w;
    workgroupBarrier();
    if (li == 0u) {
        var ts = 0.0;
        var tw = 0.0;
        for (var i = 0u; i < 256u; i++) {
            ts += lum_acc[i];
            tw += w_acc[i];
        }
        let avg = exp2(ts / max(tw, 1e-5));
        let target_ = 0.14 / max(avg, 1e-5);
        let dt = F.cam_fwd.w;
        var v = expo.value;
        if (v <= 0.0 || F.params.z < 2.0) {
            v = target_;
        }
        // Adapt in log space, about a second to settle.
        let k = 1.0 - exp(-dt * 1.6);
        v = exp2(mix(log2(v), log2(target_), k));
        expo.value = v;
        expo.avg = avg;
    }
}

// ============================================================ final picture

struct FsIn {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn fullscreen_vs(@builtin(vertex_index) vi: u32) -> FsIn {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: FsIn;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

fn aces(x: vec3f) -> vec3f {
    // Hill's fit of the ACES reference rendering transform.
    let m1 = mat3x3f(0.59719, 0.07600, 0.02840, 0.35458, 0.90834, 0.13383, 0.04823, 0.01566, 0.83777);
    let m2 = mat3x3f(1.60475, -0.10208, -0.00327, -0.53108, 1.10813, -0.07276, -0.07367, -0.00605, 1.07602);
    let v = m1 * x;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(m2 * (a / b), vec3f(0.0), vec3f(1.0));
}

@fragment
fn final_fs(i: FsIn) -> @location(0) vec4f {
    let uv = i.uv;
    var c = textureSampleLevel(cur_t, samp_clamp, uv, 0.0).rgb;
    if (has(F_MOTION_BLUR)) {
        // Camera blur: strongest on the near verge, as on a fast descent.
        let mv = textureSampleLevel(motion_t, samp_clamp, uv, 0.0).xy;
        let len_px = length(mv * F.screen.xy);
        if (len_px > 1.0) {
            let n = 8;
            var acc = c;
            let jit = ign(i.pos.xy, F.params.z);
            for (var k = 1; k <= n; k++) {
                let t = ((f32(k) + jit) / f32(n) - 0.5) * 0.6;
                acc += textureSampleLevel(cur_t, samp_clamp, uv - mv * t, 0.0).rgb;
            }
            c = acc / f32(n + 1);
        }
    }
    let ex = expo_r.value * exp2(F.sun_color.w);
    if (has(F_BLOOM)) {
        let b = textureSampleLevel(bloom_t, samp_clamp, uv, 0.0).rgb;
        c = mix(c, b, 0.055);
    }
    if (has(F_FLARE)) {
        // Lens ghosts: round discs strung along the line from the sun through
        // the centre, as bright as the sun is where it shows (trees hide them).
        let sc = F.view_proj_nj * vec4f(F.sun_dir.xyz, 0.0);
        var fl = vec3f(0.0);
        if (sc.w > 0.0) {
            let sun_uv = sc.xy / sc.w * vec2f(0.5, -0.5) + 0.5;
            let src = textureSampleLevel(ghost_t, samp_clamp, sun_uv, 0.0).rgb;
            let on = 1.0 - smoothstep(0.45, 0.75, length(sun_uv - 0.5));
            let asp = vec2f(F.screen.x / F.screen.y, 1.0);
            let ts = array<f32, 5>(-0.32, -0.68, -1.05, 0.42, -1.5);
            let rs = array<f32, 5>(0.022, 0.055, 0.03, 0.014, 0.085);
            let ks = array<f32, 5>(1.0, 0.45, 0.8, 1.2, 0.25);
            for (var k = 0; k < 5; k++) {
                let g = vec2f(0.5) + (sun_uv - 0.5) * ts[k];
                let d = length((uv - g) * asp);
                let r = rs[k];
                let disc = smoothstep(r, r * 0.8, d) * (0.55 + 0.45 * smoothstep(r * 0.3, r, d));
                let tint = select(vec3f(0.55, 0.8, 1.0), vec3f(1.0, 0.72, 0.42), (k & 1) == 0);
                fl += src * disc * tint * ks[k];
            }
            fl *= on;
        }
        c += fl * 0.00005;
    }
    c *= ex;
    // Warm grade: a touch of lift in the shadows, gold in the highlights.
    c = pow(max(c, vec3f(0.0)), vec3f(1.0)) * vec3f(1.04, 1.0, 0.94);
    var o = aces(c * 1.1);
    o = pow(o, vec3f(1.0 / 1.03));
    let l = luminance(o);
    o = mix(vec3f(l), o, 1.06);
    o += vec3f(0.006, 0.004, 0.0) * (1.0 - l);
    // Vignette and fine grain.
    let vg = 1.0 - 0.28 * pow(length((uv - 0.5) * vec2f(1.0, 0.8)) * 1.3, 2.6);
    o *= vg;
    o += (ign(i.pos.xy, F.params.z * 3.0) - 0.5) * 0.012;
    return vec4f(clamp(o, vec3f(0.0), vec3f(1.0)), 1.0);
}
