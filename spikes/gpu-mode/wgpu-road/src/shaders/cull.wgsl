// GPU-driven vegetation: per frame, cull every tree and wall against the
// camera and the four shadow cascades and pick its level of detail; grow
// grass blades around the camera. Writes indirect draw arguments.

struct Cull {
    planes: array<vec4f, 30>,   // 5 views x 6 planes (a plane of zeros + 1 always passes)
    lod: vec4f,                 // tree full, tree lighter, tree card reach, wall reach
    counts: vec4u,              // things, list capacity, meshes, views
    grass: vec4f,               // tile size, reach, full-density radius, density scale
    grass_origin: vec4f,        // xz of the first tile, tiles per side, blade capacity
    far: vec4f,                 // far trees: xz of the first tile, tiles per side, capacity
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
// Placed things first, then the far trees written here each frame.
@group(0) @binding(3) var<storage, read_write> things: array<Thing>;
@group(0) @binding(4) var<storage, read_write> args: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> visible: array<u32>;
@group(0) @binding(6) var<storage, read_write> blades: array<Blade>;
@group(0) @binding(7) var near_h: texture_2d<f32>;
@group(0) @binding(8) var near_mask: texture_2d<f32>;
@group(0) @binding(9) var samp_clamp: sampler;
@group(0) @binding(10) var far_h: texture_2d<f32>;

fn grass_entry() -> u32 {
    return C.counts.z * C.counts.w;
}

// The word after the grass entry counts the far trees written this frame.
fn far_counter() -> u32 {
    return (grass_entry() + 1u) * 5u;
}

@compute @workgroup_size(64)
fn reset_args(@builtin(global_invocation_id) id: vec3u) {
    let e = id.x;
    let n = grass_entry();
    if (e == n + 1u) {
        atomicStore(&args[far_counter()], 0u);
        return;
    }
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
    } else if (th.kind == 3u) {
        if (d < 35.0) {
            lod = 0u;
        } else if (d < 140.0) {
            lod = 1u;
        } else if (d < C.lod.w) {
            lod = 2u;
        }
        mesh = 9u + lod;
    } else {
        // Undergrowth (4 shrub, 5 fern, 6 boulder): near and far meshes.
        if (!has(F_TREES)) {
            return;
        }
        let k = th.kind - 4u;
        let near_d = select(select(45.0, 30.0, k == 1u), 60.0, k == 0u);
        let far_d = select(select(350.0, 140.0, k == 1u), 450.0, k == 0u);
        if (d < near_d) {
            lod = 0u;
        } else if (d < far_d) {
            lod = 1u;
        }
        mesh = 12u + k * 2u + lod;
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
        if (th.kind >= 3u && v >= 3u) {
            continue;
        }
        // Ray-traced shadows take the placed things near the rider.
        if (v == 1u && has(F_RT_SHADOWS) && F.flags.y != 4u) {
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

// ------------------------------------------------------------ far trees

// Trees beyond the placed square, out to the card reach, grown here each
// frame on a world-fixed grid of 5 m cells (so they never swim) from the
// same woods mask, tree line and slope rule as the placed ones.
const FAR_TILE: f32 = 40.0;
const FAR_CELL: f32 = 5.0;
const TREE_SQUARE: f32 = 1000.0;

var<workgroup> wg_far: u32;

fn land_any(xz: vec2f) -> f32 {
    let nh = F.region.x;
    if (all(abs(xz) < vec2f(nh - 1.0))) {
        return textureSampleLevel(near_h, samp_clamp, (xz + nh) / (2.0 * nh), 0.0).r;
    }
    let fh = F.region.z;
    return textureSampleLevel(far_h, samp_clamp, (xz + fh) / (2.0 * fh), 0.0).r;
}

@compute @workgroup_size(8, 8)
fn far_trees(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_id) lid: vec3u, @builtin(local_invocation_index) li: u32) {
    let cam = F.cam_pos.xyz;
    let reach = C.lod.z;
    let tile_min = C.far.xy + vec2f(wg.xy) * FAR_TILE;
    if (li == 0u) {
        var vis = 1u;
        let tile_max = tile_min + vec2f(FAR_TILE);
        let tc = tile_min + vec2f(FAR_TILE * 0.5);
        if (all(tile_min > vec2f(-TREE_SQUARE)) && all(tile_max < vec2f(TREE_SQUARE))) {
            vis = 0u;
        } else if (distance(tc, cam.xz) > reach + FAR_TILE) {
            vis = 0u;
        } else {
            let h = land_any(tc);
            if (!sphere_in(0u, vec3f(tc.x, h + 12.0, tc.y), FAR_TILE * 0.71 + 45.0)) {
                vis = 0u;
            }
        }
        wg_far = vis;
    }
    let vis = workgroupUniformLoad(&wg_far);
    if (vis == 0u || !has(F_TREES)) {
        return;
    }
    let cell = tile_min + vec2f(lid.xy) * FAR_CELL;
    let p = cell + hash22(cell * 0.731 + 0.5) * FAR_CELL;
    if (all(abs(p) < vec2f(TREE_SQUARE))) {
        return;
    }
    let d = distance(p, cam.xz);
    if (d > reach) {
        return;
    }
    // The placed trees' stocking per 6 m cell, scaled to 5 m cells.
    let forest = forest_at(p);
    let clump = smoothstep(0.35, 0.7, fbm_cpu(p * 0.02 + 3.0, 3u));
    let thick = 0.6 + 0.8 * fbm_cpu(p * 0.045 + 11.0, 2u);
    let dens = min(0.02 + 0.75 * forest * thick + 0.3 * clump, 1.6);
    if (hash21(cell * 1.37 + 0.11) >= dens * (FAR_CELL * FAR_CELL / 36.0)) {
        return;
    }
    let nh = F.region.x;
    if (all(abs(p) < vec2f(nh))) {
        let m = textureSampleLevel(near_mask, samp_clamp, (p + nh) / (2.0 * nh), 0.0);
        if (m.r * 64.0 < 9.5) {
            return;
        }
    }
    let h = land_any(p);
    let hx = land_any(p + vec2f(4.0, 0.0)) - land_any(p - vec2f(4.0, 0.0));
    let hz = land_any(p + vec2f(0.0, 4.0)) - land_any(p - vec2f(0.0, 4.0));
    if (length(vec2f(hx, hz)) / 8.0 > 0.9 || h > 1100.0) {
        return;
    }
    let r = hash22(cell * 0.917 + 4.3);
    let r2 = hash22(cell * 0.613 + 7.9);
    let scale = 0.62 + 0.95 * pow(r.x, 1.6);
    let kind = min(u32(r.y * 3.0), 2u);
    let yaw = r2.x * 6.2831853;
    var lod = 2u;
    if (d < C.lod.x) {
        lod = 0u;
    } else if (d < C.lod.y) {
        lod = 1u;
    }
    let mesh = kind * 3u + lod;
    let pos = vec3f(p.x, h - 0.15, p.y);
    let sp = meshes[mesh].sphere;
    let c = cos(yaw);
    let s = sin(yaw);
    let lc = sp.xyz * scale;
    let centre = pos + vec3f(lc.x * c + lc.z * s, lc.y, -lc.x * s + lc.z * c);
    let rad = sp.w * scale + 0.6;
    if (!sphere_in(0u, centre, rad)) {
        return;
    }
    let ti = atomicAdd(&args[far_counter()], 1u);
    if (ti >= u32(C.far.w)) {
        return;
    }
    let idx = C.counts.x + ti;
    things[idx] = Thing(pos, scale, yaw, kind, r2.y, 0.0);
    let views = select(1u, C.counts.w, has(F_SHADOWS));
    for (var v = 0u; v < views; v++) {
        // A cascade's box runs on toward the sun, but a tree's shadow is
        // never longer than about 200 m: further trees can't reach it.
        if (v > 0u && (d > F.cascade_splits[v - 1u] + 200.0 || !sphere_in(v, centre, rad))) {
            continue;
        }
        let e = v * C.counts.z + mesh;
        let slot = atomicAdd(&args[e * 5u + 1u], 1u);
        if (slot < C.counts.y) {
            visible[e * C.counts.y + slot] = idx;
        }
    }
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
    keep *= mix(1.0, 0.1, smoothstep(0.15, 0.65, m.g));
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
