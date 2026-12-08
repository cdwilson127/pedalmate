// GPU-driven vegetation: per frame, cull every tree and wall against the
// camera and the four shadow cascades and pick its level of detail; grow
// grass blades around the camera. Writes indirect draw arguments.

struct Cull {
    planes: array<vec4f, 30>,   // 5 views x 6 planes (a plane of zeros + 1 always passes)
    lod: vec4f,                 // tree full, tree lighter, tree card reach, wall reach
    counts: vec4u,              // things, list capacity, meshes, views
    grass: vec4f,               // tile size, reach, full-density radius, density scale
    grass_origin: vec4f,        // xz of the first tile, tiles per side, blade capacity
};

struct MeshInfo {
    index_count: u32,
    first_index: u32,
    base_vertex: i32,
    pad: u32,
    sphere: vec4f,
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
@group(0) @binding(1) var<uniform> C: Cull;
@group(0) @binding(2) var<storage, read> meshes: array<MeshInfo>;
@group(0) @binding(3) var<storage, read> things: array<Thing>;
@group(0) @binding(4) var<storage, read_write> args: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> visible: array<u32>;
@group(0) @binding(6) var<storage, read_write> blades: array<Blade>;
@group(0) @binding(7) var near_h: texture_2d<f32>;
@group(0) @binding(8) var near_mask: texture_2d<f32>;
@group(0) @binding(9) var samp_clamp: sampler;

fn grass_entry() -> u32 {
    return C.counts.z * C.counts.w;
}

@compute @workgroup_size(64)
fn reset_args(@builtin(global_invocation_id) id: vec3u) {
    let e = id.x;
    let n = grass_entry();
    if (e > n) {
        return;
    }
    let o = e * 5u;
    if (e == n) {
        atomicStore(&args[o + 0u], 15u);
        atomicStore(&args[o + 1u], 0u);
        atomicStore(&args[o + 2u], 0u);
        atomicStore(&args[o + 3u], 0u);
        atomicStore(&args[o + 4u], 0u);
        return;
    }
    let m = meshes[e % C.counts.z];
    atomicStore(&args[o + 0u], m.index_count);
    atomicStore(&args[o + 1u], 0u);
    atomicStore(&args[o + 2u], m.first_index);
    atomicStore(&args[o + 3u], bitcast<u32>(m.base_vertex));
    atomicStore(&args[o + 4u], 0u);
}

fn sphere_in(view: u32, c: vec3f, r: f32) -> bool {
    for (var k = 0u; k < 6u; k++) {
        let p = C.planes[view * 6u + k];
        if (dot(p.xyz, c) + p.w < -r) {
            return false;
        }
    }
    return true;
}

@compute @workgroup_size(64)
fn cull_things(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= C.counts.x) {
        return;
    }
    let th = things[i];
    let cam = F.cam_pos.xyz;
    let d = distance(cam, th.pos);
    var lod = 3u;
    var mesh = 0u;
    if (th.kind < 3u) {
        if (!has(F_TREES)) {
            return;
        }
        if (d < C.lod.x) {
            lod = 0u;
        } else if (d < C.lod.y) {
            lod = 1u;
        } else if (d < C.lod.z) {
            lod = 2u;
        }
        mesh = th.kind * 3u + lod;
    } else {
        if (d < 35.0) {
            lod = 0u;
        } else if (d < 140.0) {
            lod = 1u;
        } else if (d < C.lod.w) {
            lod = 2u;
        }
        mesh = 9u + lod;
    }
    if (lod > 2u) {
        return;
    }
    let sp = meshes[mesh].sphere;
    let c = cos(th.yaw);
    let s = sin(th.yaw);
    let lc = sp.xyz * th.scale;
    let centre = th.pos + vec3f(lc.x * c + lc.z * s, lc.y, -lc.x * s + lc.z * c);
    let r = sp.w * th.scale + 0.6;
    let views = select(1u, C.counts.w, has(F_SHADOWS));
    for (var v = 0u; v < views; v++) {
        // Small walls need not cast into the far cascades.
        if (th.kind == 3u && v >= 3u) {
            continue;
        }
        if (!sphere_in(v, centre, r)) {
            continue;
        }
        let e = v * C.counts.z + mesh;
        let slot = atomicAdd(&args[e * 5u + 1u], 1u);
        if (slot < C.counts.y) {
            visible[e * C.counts.y + slot] = i;
        }
    }
}

@compute @workgroup_size(64)
fn finalize_args(@builtin(global_invocation_id) id: vec3u) {
    let e = id.x;
    let n = grass_entry();
    if (e > n) {
        return;
    }
    let cap = select(C.counts.y, u32(C.grass_origin.w), e == n);
    let k = atomicLoad(&args[e * 5u + 1u]);
    atomicStore(&args[e * 5u + 1u], min(k, cap));
}

// ------------------------------------------------------------ grass

var<workgroup> wg_visible: u32;
var<workgroup> wg_count: atomic<u32>;
var<workgroup> wg_base: u32;

fn land_h(xz: vec2f) -> f32 {
    let nh = F.region.x;
    return textureSampleLevel(near_h, samp_clamp, (xz + nh) / (2.0 * nh), 0.0).r;
}

@compute @workgroup_size(16, 16)
fn grass(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_id) lid: vec3u, @builtin(local_invocation_index) li: u32) {
    let ts = C.grass.x;
    let tile_min = C.grass_origin.xy + vec2f(wg.xy) * ts;
    let cam = F.cam_pos.xyz;
    if (li == 0u) {
        let tc = tile_min + vec2f(ts * 0.5);
        var vis = 1u;
        if (distance(tc, cam.xz) > C.grass.y + ts || any(abs(tc) > vec2f(F.region.x - ts))) {
            vis = 0u;
        } else {
            let h = land_h(tc);
            if (!sphere_in(0u, vec3f(tc.x, h + 0.4, tc.y), ts * 0.75 + 1.5)) {
                vis = 0u;
            }
        }
        wg_visible = vis;
        atomicStore(&wg_count, 0u);
    }
    let vis = workgroupUniformLoad(&wg_visible);
    if (vis == 0u || !has(F_GRASS)) {
        return;
    }
    let cell = ts / 16.0;
    let seed = vec2f(tile_min * 7.31 + vec2f(lid.xy) * 1.37);
    let jit = hash22(seed);
    let p = tile_min + (vec2f(lid.xy) + jit) * cell;
    let d = distance(p, cam.xz);
    let nh = F.region.x;
    let m = textureSampleLevel(near_mask, samp_clamp, (p + nh) / (2.0 * nh), 0.0);
    let road_d = m.r * 64.0;
    let r0 = C.grass.z;
    var keep = min(1.0, (r0 * r0) / max(d * d, 1.0)) * C.grass.w;
    keep *= mix(1.0, 0.45, m.g);
    keep *= smoothstep(4.35, 4.8, road_d);
    keep *= 1.0 - smoothstep(C.grass.y * 0.85, C.grass.y, d);
    let r = hash21(seed + 3.1);
    var mine = 0u;
    var slot = 0u;
    if (r < keep) {
        mine = 1u;
        slot = atomicAdd(&wg_count, 1u);
    }
    workgroupBarrier();
    if (li == 0u) {
        let n = atomicLoad(&wg_count);
        wg_base = atomicAdd(&args[grass_entry() * 5u + 1u], n);
    }
    let base = workgroupUniformLoad(&wg_base);
    if (mine == 0u) {
        return;
    }
    let idx = base + slot;
    if (idx >= u32(C.grass_origin.w)) {
        return;
    }
    let h = land_h(p);
    // Taller meadow grass in patches, a mown strip at the verge.
    let tall = smoothstep(0.35, 0.75, fbm2(p * 0.09, 3));
    var height = mix(0.3, 0.95, tall) * (0.55 + 0.45 * hash21(seed + 8.0));
    height *= mix(0.55, 1.0, smoothstep(4.0, 6.5, road_d));
    // Fewer, wider blades far away, so the cover stays even.
    let widen = clamp(inverseSqrt(max(keep, 0.02)), 1.0, 5.0);
    let width = clamp(0.03 * widen * (0.7 + 0.6 * hash21(seed + 5.0)), 0.0, 0.098);
    let yaw = u32(hash21(seed + 1.7) * 255.0);
    let hb = u32(clamp((height - 0.1) / 0.95, 0.0, 1.0) * 255.0);
    let wb = u32(clamp((width - 0.008) / 0.09, 0.0, 1.0) * 255.0);
    let lean = u32(hash21(seed + 2.9) * 15.0);
    let dry = u32(clamp(m.b * 0.9 + hash21(seed + 4.4) * 0.35 - 0.15, 0.0, 1.0) * 15.0);
    blades[idx] = Blade(vec3f(p.x, h - 0.02, p.y), yaw | (hb << 8u) | (wb << 16u) | (lean << 24u) | (dry << 28u));
}
