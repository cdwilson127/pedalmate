//! Every pass of the spike renderer and the resources they share.

use crate::assets::{self, Mesh, MeshVertex};

/// The meshes the culling shader knows: 3 tree species x (full, lighter,
/// card), the wall at three levels, then shrub, fern and boulder x 2.
pub const MESH_COUNT: usize = 18;
use crate::scene::{self, Land, Road, Thing};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::path::Path;
use wgpu::util::DeviceExt;

pub const VIEWS: usize = 5;
pub const LIST_CAP: u32 = 131_072;
pub const GRASS_CAP: u32 = 4_000_000;
/// Most far trees grown on the GPU in one frame.
pub const FAR_CAP: u32 = 262_144;
const CHUNK: f32 = 64.0;
const NEAR_CHUNKS: i32 = 32;

// Feature bits (match common.wgsl).
pub const F_SHADOWS: u32 = 1;
pub const F_AO: u32 = 2;
pub const F_VOLUMETRIC: u32 = 4;
pub const F_SSR: u32 = 8;
pub const F_TAA: u32 = 16;
pub const F_CLOUDS: u32 = 32;
pub const F_GRASS: u32 = 64;
pub const F_TREES: u32 = 128;
pub const F_BLOOM: u32 = 256;
pub const F_MOTION_BLUR: u32 = 512;
pub const F_FLARE: u32 = 1024;
pub const F_ALL: u32 = 2047;
/// Ray-traced light, three switches of its own; not in any preset (`--rt 1`
/// turns on all three). Each needs a card with ray queries.
/// Sky and bounce light from traced rays, in place of the SH sky and GTAO.
pub const F_RT_LIGHT: u32 = 2048;
/// Soft sun shadows traced near the rider, in place of the first cascade.
pub const F_RT_SHADOWS: u32 = 4096;
/// Traced reflections on the wet road, in place of screen-space ones.
pub const F_RT_REFLECT: u32 = 8192;
pub const F_RT: u32 = F_RT_LIGHT | F_RT_SHADOWS | F_RT_REFLECT;

/// The quality knobs. Each preset is one of these; Light mode would be the
/// bottom rung.
#[derive(Clone, Debug)]
pub struct Settings {
    pub name: &'static str,
    pub scale: f32,
    pub shadow_res: u32,
    pub shadow_dist: f32,
    pub grass_reach: f32,
    pub grass_full: f32,
    pub grass_density: f32,
    pub tree_lod: [f32; 4],
    pub vol_reach: f32,
    pub ao_radius: f32,
    /// Clouds are marched at 1/cloud_div of the width and height.
    pub cloud_div: u32,
    pub features: u32,
}

impl Settings {
    pub fn preset(name: &str) -> Settings {
        match name {
            "low" => Settings {
                name: "low",
                scale: 0.75,
                shadow_res: 1024,
                shadow_dist: 250.0,
                grass_reach: 45.0,
                grass_full: 12.0,
                grass_density: 0.5,
                tree_lod: [20.0, 120.0, 1500.0, 250.0],
                vol_reach: 0.0,
                ao_radius: 1.0,
                cloud_div: 2,
                features: F_SHADOWS | F_TAA | F_GRASS | F_TREES | F_BLOOM,
            },
            "medium" => Settings {
                name: "medium",
                scale: 1.0,
                shadow_res: 2048,
                shadow_dist: 400.0,
                grass_reach: 100.0,
                grass_full: 26.0,
                grass_density: 0.75,
                tree_lod: [30.0, 180.0, 2500.0, 400.0],
                vol_reach: 160.0,
                ao_radius: 1.2,
                cloud_div: 2,
                features: F_ALL & !F_SSR & !F_MOTION_BLUR,
            },
            // Above Ultra, for the fastest cards: clouds marched at full
            // size, trees and shadows further out, grass to 300 m.
            "epic" => Settings {
                name: "epic",
                scale: 1.0,
                shadow_res: 4096,
                shadow_dist: 1000.0,
                grass_reach: 300.0,
                grass_full: 90.0,
                grass_density: 1.0,
                tree_lod: [90.0, 700.0, 6000.0, 900.0],
                vol_reach: 500.0,
                ao_radius: 1.8,
                cloud_div: 1,
                features: F_ALL,
            },
            "ultra" => Settings {
                name: "ultra",
                scale: 1.0,
                shadow_res: 4096,
                shadow_dist: 700.0,
                grass_reach: 220.0,
                grass_full: 64.0,
                grass_density: 1.0,
                tree_lod: [60.0, 450.0, 4500.0, 700.0],
                vol_reach: 380.0,
                ao_radius: 1.6,
                cloud_div: 2,
                features: F_ALL,
            },
            _ => Settings {
                name: "high",
                scale: 1.0,
                shadow_res: 2048,
                shadow_dist: 550.0,
                grass_reach: 150.0,
                grass_full: 42.0,
                grass_density: 1.0,
                tree_lod: [45.0, 250.0, 3500.0, 550.0],
                vol_reach: 300.0,
                ao_radius: 1.4,
                cloud_div: 2,
                features: F_ALL,
            },
        }
    }
}

/// The look of one moment: sun, wind, weather.
#[derive(Clone, Debug)]
pub struct Look {
    pub sun_elev: f32,
    pub sun_az: f32,
    pub wetness: f32,
    pub clouds: f32,
    pub fog: f32,
    pub exposure_ev: f32,
    pub wind: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            sun_elev: 9.0,
            sun_az: 14.0,
            wetness: 0.0,
            clouds: 0.45,
            fog: 0.3,
            exposure_ev: 0.35,
            wind: 0.7,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameU {
    view_proj: [[f32; 4]; 4],
    view_proj_nj: [[f32; 4]; 4],
    prev_view_proj_nj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    inv_proj: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
    cascade_vp: [[[f32; 4]; 4]; 4],
    cam_pos: [f32; 4],
    cam_fwd: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    cascade_splits: [f32; 4],
    cascade_texel: [f32; 4],
    screen: [f32; 4],
    jitter: [f32; 4],
    wind: [f32; 4],
    fog: [f32; 4],
    params: [f32; 4],
    params2: [f32; 4],
    flags: [u32; 4],
    region: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewU {
    vp: [[f32; 4]; 4],
    eye: [f32; 4],
    info: [f32; 4],
    _pad: [f32; 40],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CullU {
    planes: [[f32; 4]; 30],
    lod: [f32; 4],
    counts: [u32; 4],
    grass: [f32; 4],
    grass_origin: [f32; 4],
    far: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshInfo {
    index_count: u32,
    first_index: u32,
    base_vertex: i32,
    pad: u32,
    sphere: [f32; 4],
}

/// GPU time per part of the frame, in milliseconds.
pub const PARTS: [&str; 13] = [
    "sky",
    "cull+grass",
    "shadows",
    "gbuffer",
    "ao",
    "lighting",
    "volumetric",
    "ssr+fog",
    "taa",
    "bloom+exposure",
    "final",
    "clouds",
    "rt",
];

struct Grid {
    index_start: u32,
    index_count: u32,
    base_vertex: i32,
}

pub struct Camera {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov_y: f32,
}

struct SizeDependent {
    w: u32,
    h: u32,
    albedo: wgpu::TextureView,
    normal: wgpu::TextureView,
    motion: wgpu::TextureView,
    mat: wgpu::TextureView,
    depth: wgpu::TextureView,
    ao: wgpu::TextureView,
    lit: wgpu::TextureView,
    vol: wgpu::TextureView,
    comp: wgpu::TextureView,
    taa: [wgpu::TextureView; 2],
    cloud_tex: wgpu::Texture,
    cloud: wgpu::TextureView,
    cloud_hist_tex: wgpu::Texture,
    cloud_hist: wgpu::TextureView,
    cloud_size: (u32, u32),
    down: Vec<wgpu::TextureView>,
    upv: Vec<wgpu::TextureView>,
}

pub struct Renderer {
    pub settings: Settings,
    pub look: Look,
    out_format: wgpu::TextureFormat,
    frame_buf: wgpu::Buffer,
    view_buf: wgpu::Buffer,
    cull_buf: wgpu::Buffer,
    atmo_buf: wgpu::Buffer,
    expo_buf: wgpu::Buffer,
    args_buf: wgpu::Buffer,
    visible_buf: wgpu::Buffer,
    blade_buf: wgpu::Buffer,
    things_buf: wgpu::Buffer,
    mesh_info_buf: wgpu::Buffer,
    mesh_vb: wgpu::Buffer,
    mesh_ib: wgpu::Buffer,
    grid_vb: wgpu::Buffer,
    grid_ib: wgpu::Buffer,
    grids: [Grid; 3],
    chunk_buf: wgpu::Buffer,
    road_vb: wgpu::Buffer,
    road_ib: wgpu::Buffer,
    road_count: u32,
    grass_ib: wgpu::Buffer,
    thing_count: u32,
    chunk_heights: Vec<(f32, f32)>,
    // Textures that never change size.
    shadow_tex: wgpu::Texture,
    shadow_layers: Vec<wgpu::TextureView>,
    shadow_view: wgpu::TextureView,
    trans: wgpu::TextureView,
    ms: wgpu::TextureView,
    sky: wgpu::TextureView,
    ap: wgpu::TextureView,
    near_h: wgpu::TextureView,
    near_mask: wgpu::TextureView,
    far_h: wgpu::TextureView,
    albedo_arr: wgpu::TextureView,
    nrm_arr: wgpu::TextureView,
    noise: wgpu::TextureView,
    cloud_shape: wgpu::TextureView,
    cloud_detail: wgpu::TextureView,
    cloud_shadow: wgpu::TextureView,
    terrain_shadow: wgpu::TextureView,
    samp3: wgpu::Sampler,
    samp: wgpu::Sampler,
    samp_clamp: wgpu::Sampler,
    cmp_samp: wgpu::Sampler,
    // Pipelines.
    scene_bgl: wgpu::BindGroupLayout,
    scene_bg: wgpu::BindGroup,
    p_land: wgpu::RenderPipeline,
    p_land_sh: wgpu::RenderPipeline,
    p_road: wgpu::RenderPipeline,
    p_mesh: wgpu::RenderPipeline,
    p_mesh_sh: wgpu::RenderPipeline,
    p_grass: wgpu::RenderPipeline,
    p_grass_sh: wgpu::RenderPipeline,
    p_final: wgpu::RenderPipeline,
    c_trans: wgpu::ComputePipeline,
    c_ms: wgpu::ComputePipeline,
    c_sky: wgpu::ComputePipeline,
    c_ap: wgpu::ComputePipeline,
    c_amb: wgpu::ComputePipeline,
    c_reset: wgpu::ComputePipeline,
    c_cull: wgpu::ComputePipeline,
    c_final_args: wgpu::ComputePipeline,
    c_grass: wgpu::ComputePipeline,
    c_far: wgpu::ComputePipeline,
    c_light: wgpu::ComputePipeline,
    c_vol: wgpu::ComputePipeline,
    c_comp: wgpu::ComputePipeline,
    c_gtao: wgpu::ComputePipeline,
    c_taa: wgpu::ComputePipeline,
    c_down: wgpu::ComputePipeline,
    c_up: wgpu::ComputePipeline,
    c_expo: wgpu::ComputePipeline,
    c_cloud_shape: wgpu::ComputePipeline,
    c_cloud_detail: wgpu::ComputePipeline,
    c_cloud_shadow: wgpu::ComputePipeline,
    c_cloud_march: wgpu::ComputePipeline,
    c_terrain_shadow: wgpu::ComputePipeline,
    /// The sun the terrain shadow map was made for.
    terrain_sun: [f32; 3],
    cloud_bgs: Vec<wgpu::BindGroup>,
    clouds_ready: bool,
    sky_bgs: Vec<wgpu::BindGroup>,
    cull_bgs: Vec<wgpu::BindGroup>,
    sized: Option<SizeDependent>,
    sized_bgs: Vec<wgpu::BindGroup>,
    luts_ready: bool,
    // Timing.
    queries: Option<wgpu::QuerySet>,
    query_resolve: wgpu::Buffer,
    query_read: Vec<wgpu::Buffer>,
    query_pending: Vec<bool>,
    pub timestamp_period: f32,
    pub last_times: Option<[f64; PARTS.len()]>,
    // Frame state.
    pub frame: u64,
    prev_vp: Mat4,
    pub time: f32,
    pub stats_blades: u32,
    /// Ray tracing, where the card has ray queries.
    rt: Option<crate::rt::Rt>,
    /// Stands in for the ray-traced light where there is none.
    rt_none: wgpu::TextureView,
}

fn tex2d(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn upload_2d(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    bpp: u32,
    data: &[u8],
) -> wgpu::TextureView {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &t,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * bpp),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    t.create_view(&Default::default())
}

fn upload_array(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    layers: &[assets::Mipped],
) -> wgpu::TextureView {
    let mips = layers[0].levels.len() as u32;
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: assets::TEX,
            height: assets::TEX,
            depth_or_array_layers: layers.len() as u32,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (li, layer) in layers.iter().enumerate() {
        let mut size = assets::TEX;
        for (mi, lvl) in layer.levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &t,
                    mip_level: mi as u32,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: li as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                lvl,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size * 4),
                    rows_per_image: Some(size),
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
            size = (size / 2).max(1);
        }
    }
    t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// Tiling value-noise fbm, one octave set per channel, for the clouds.
fn noise_texture() -> Vec<u8> {
    let n = 256usize;
    let mut out = vec![0u8; n * n * 4];
    for ch in 0..4 {
        let base = 4 << (ch % 2);
        let lattice = |x: i32, y: i32, period: i32, seed: u32| -> f32 {
            let x = x.rem_euclid(period) as u32;
            let y = y.rem_euclid(period) as u32;
            let mut h = x.wrapping_mul(374_761_393)
                ^ y.wrapping_mul(668_265_263)
                ^ seed.wrapping_mul(2_246_822_519);
            h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
            ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
        };
        for y in 0..n {
            for x in 0..n {
                let mut s = 0.0;
                let mut a = 0.5;
                let mut period = base;
                let mut wsum = 0.0;
                for o in 0..5 {
                    let fx = x as f32 / n as f32 * period as f32;
                    let fy = y as f32 / n as f32 * period as f32;
                    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
                    let (tx, ty) = (fx - ix as f32, fy - iy as f32);
                    let (ux, uy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
                    let seed = (ch * 16 + o) as u32;
                    let v00 = lattice(ix, iy, period, seed);
                    let v10 = lattice(ix + 1, iy, period, seed);
                    let v01 = lattice(ix, iy + 1, period, seed);
                    let v11 = lattice(ix + 1, iy + 1, period, seed);
                    let v = (v00 + (v10 - v00) * ux)
                        + ((v01 + (v11 - v01) * ux) - (v00 + (v10 - v00) * ux)) * uy;
                    s += v * a;
                    wsum += a;
                    a *= 0.5;
                    period *= 2;
                }
                out[(y * n + x) * 4 + ch] = ((s / wsum).clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }
    out
}

/// A square grid of `n` quads per side, plus a skirt round its edge.
fn grid(n: u32, skirt: bool, verts: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>) -> Grid {
    let base = verts.len() as i32;
    let start = idx.len() as u32;
    for z in 0..=n {
        for x in 0..=n {
            verts.push([x as f32 / n as f32, z as f32 / n as f32, 0.0]);
        }
    }
    let at = |x: u32, z: u32| z * (n + 1) + x;
    for z in 0..n {
        for x in 0..n {
            let (a, b, c, d) = (at(x, z), at(x + 1, z), at(x, z + 1), at(x + 1, z + 1));
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    if skirt {
        let mut edge = Vec::new();
        for x in 0..n {
            edge.push(at(x, 0));
        }
        for z in 0..n {
            edge.push(at(n, z));
        }
        for x in (1..=n).rev() {
            edge.push(at(x, n));
        }
        for z in (1..=n).rev() {
            edge.push(at(0, z));
        }
        let first = (verts.len() as i32 - base) as u32;
        for &e in &edge {
            let v = verts[(base as u32 + e) as usize];
            verts.push([v[0], v[1], 1.0]);
        }
        let m = edge.len() as u32;
        for i in 0..m {
            let j = (i + 1) % m;
            let (a, b) = (edge[i as usize], edge[j as usize]);
            let (c, d) = (first + i, first + j);
            idx.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    Grid {
        index_start: start,
        index_count: idx.len() as u32 - start,
        base_vertex: base,
    }
}

fn shader(device: &wgpu::Device, name: &str, src: &str) -> wgpu::ShaderModule {
    let common = include_str!("shaders/common.wgsl");
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(name),
        source: wgpu::ShaderSource::Wgsl(format!("{common}\n{src}").into()),
    })
}

fn compute(device: &wgpu::Device, m: &wgpu::ShaderModule, entry: &str) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: None,
        module: m,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

fn bg(
    device: &wgpu::Device,
    p: &wgpu::ComputePipeline,
    entries: &[(u32, wgpu::BindingResource)],
) -> wgpu::BindGroup {
    let e: Vec<wgpu::BindGroupEntry> = entries
        .iter()
        .map(|(b, r)| wgpu::BindGroupEntry {
            binding: *b,
            resource: r.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &p.get_bind_group_layout(0),
        entries: &e,
    })
}

fn planes_of(m: Mat4) -> [[f32; 4]; 6] {
    let r0 = m.row(0);
    let r1 = m.row(1);
    let r2 = m.row(2);
    let r3 = m.row(3);
    let ps = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2];
    ps.map(|p| {
        let l = p.truncate().length();
        (p / l).to_array()
    })
}

fn clear(v: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view: v,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        },
    })
}

fn halton(i: u32, b: u32) -> f32 {
    let mut f = 1.0;
    let mut r = 0.0;
    let mut i = i;
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        out_format: wgpu::TextureFormat,
        art: &Path,
        settings: Settings,
        look: Look,
        road: &Road,
        land: &Land,
        things: &[Thing],
        timestamps: bool,
    ) -> Renderer {
        let t0 = std::time::Instant::now();
        let usage_rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        // ---------------------------------------------------- content
        // Trees grown in code (full, lighter, card per species), then walls.
        let dump = std::env::var_os("TREEGEN_DUMP").map(std::path::PathBuf::from);
        let grown = crate::treegen::grow_all(
            &assets::png(&art.join("leaves-real-albedo.png")),
            assets::png(&art.join("bark-real-albedo.png")),
            dump.as_deref(),
        );
        let mut meshes: Vec<Mesh> = grown.meshes;
        meshes.extend(assets::load_walls(art));
        meshes.extend(grown.under);
        assert_eq!(meshes.len(), MESH_COUNT);
        let mut mv: Vec<MeshVertex> = Vec::new();
        let mut mi: Vec<u32> = Vec::new();
        let mut infos = Vec::new();
        for m in &meshes {
            infos.push(MeshInfo {
                index_count: m.indices.len() as u32,
                first_index: mi.len() as u32,
                base_vertex: mv.len() as i32,
                pad: 0,
                sphere: m.sphere,
            });
            mv.extend_from_slice(&m.vertices);
            mi.extend_from_slice(&m.indices);
        }
        // Layers 0..3 from files, 4 leaves, 5..7 the cards, 8 needles.
        let (mut albedo_l, mut nrm_l) = assets::load_base_textures(art);
        albedo_l.extend(grown.albedo);
        nrm_l.extend(grown.normal);
        let mesh_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vb"),
            contents: bytemuck::cast_slice(&mv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mesh_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh ib"),
            contents: bytemuck::cast_slice(&mi),
            usage: wgpu::BufferUsages::INDEX,
        });
        let mesh_info_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh info"),
            contents: bytemuck::cast_slice(&infos),
            usage: wgpu::BufferUsages::STORAGE,
        });
        // Room after the placed things for the far trees the cull pass grows.
        let mut all_things = things.to_vec();
        all_things.resize(
            things.len() + FAR_CAP as usize,
            bytemuck::Zeroable::zeroed(),
        );
        let things_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("things"),
            contents: bytemuck::cast_slice(&all_things),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let mut gv = Vec::new();
        let mut gi = Vec::new();
        let grids = [
            grid(64, true, &mut gv, &mut gi),
            grid(16, true, &mut gv, &mut gi),
            grid(512, false, &mut gv, &mut gi),
        ];
        let grid_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid vb"),
            contents: bytemuck::cast_slice(&gv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let grid_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid ib"),
            contents: bytemuck::cast_slice(&gi),
            usage: wgpu::BufferUsages::INDEX,
        });
        let chunk_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chunks"),
            size: 16 * 4096,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Height range per near chunk, for culling.
        let mut chunk_heights = Vec::new();
        for cz in 0..NEAR_CHUNKS {
            for cx in 0..NEAR_CHUNKS {
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for k in 0..=8 {
                    for j in 0..=8 {
                        let x = -1024.0 + cx as f32 * CHUNK + j as f32 * 8.0;
                        let z = -1024.0 + cz as f32 * CHUNK + k as f32 * 8.0;
                        let h = land.height(x, z);
                        lo = lo.min(h);
                        hi = hi.max(h);
                    }
                }
                chunk_heights.push((lo - 4.0, hi + 4.0));
            }
        }
        let (rv, ri) = scene::road_mesh(road);
        let road_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("road vb"),
            contents: bytemuck::cast_slice(&rv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let road_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("road ib"),
            contents: bytemuck::cast_slice(&ri),
            usage: wgpu::BufferUsages::INDEX,
        });
        let grass_idx: [u32; 15] = [0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5, 4, 5, 6];
        let grass_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grass ib"),
            contents: bytemuck::cast_slice(&grass_idx),
            usage: wgpu::BufferUsages::INDEX,
        });

        let near_h = upload_2d(
            device,
            queue,
            "near h",
            scene::NEAR_RES as u32,
            scene::NEAR_RES as u32,
            wgpu::TextureFormat::R32Float,
            4,
            bytemuck::cast_slice(&land.near_h),
        );
        let near_mask = upload_2d(
            device,
            queue,
            "near mask",
            scene::NEAR_RES as u32,
            scene::NEAR_RES as u32,
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            bytemuck::cast_slice(&land.near_mask),
        );
        let far_h = upload_2d(
            device,
            queue,
            "far h",
            scene::FAR_RES as u32,
            scene::FAR_RES as u32,
            wgpu::TextureFormat::R32Float,
            4,
            bytemuck::cast_slice(&land.far_h),
        );
        let albedo_arr = upload_array(
            device,
            queue,
            "albedo",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &albedo_l,
        );
        let nrm_arr = upload_array(
            device,
            queue,
            "normal+rough",
            wgpu::TextureFormat::Rgba8Unorm,
            &nrm_l,
        );
        let noise = upload_2d(
            device,
            queue,
            "noise",
            256,
            256,
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            &noise_texture(),
        );

        let samp = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let samp_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let samp3 = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let cmp_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        // ---------------------------------------------------- GPU-side buffers
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: std::mem::size_of::<FrameU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("views"),
            size: (256 * VIEWS) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cull_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cull"),
            size: std::mem::size_of::<CullU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atmo_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atmo"),
            size: 16 * 12,
            usage: usage_rw,
            mapped_at_creation: false,
        });
        let expo_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure"),
            size: 16,
            usage: usage_rw,
            mapped_at_creation: false,
        });
        let entries = (VIEWS * MESH_COUNT + 1) as u64;
        let args_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indirect args"),
            // One more entry: its first word counts the far trees.
            size: (entries + 1) * 20,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let visible_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("visible"),
            size: (VIEWS * MESH_COUNT) as u64 * LIST_CAP as u64 * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let blade_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blades"),
            size: GRASS_CAP as u64 * 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });

        // ---------------------------------------------------- fixed textures
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow"),
            size: wgpu::Extent3d {
                width: settings.shadow_res,
                height: settings.shadow_res,
                depth_or_array_layers: 4,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_layers = (0..4)
            .map(|i| {
                shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let st = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let trans = tex2d(device, "transmittance", 256, 64, f16, st);
        let ms = tex2d(device, "multiscatter", 32, 32, f16, st);
        let sky = tex2d(device, "skyview", 192, 108, f16, st);
        let ap = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("aerial"),
                size: wgpu::Extent3d {
                    width: 32,
                    height: 32,
                    depth_or_array_layers: 32,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: f16,
                usage: st,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let tex3 = |label: &str, n: u32| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: n,
                        height: n,
                        depth_or_array_layers: n,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: st,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let cloud_shape = tex3("cloud shape", 128);
        let cloud_detail = tex3("cloud detail", 64);
        let cloud_shadow = tex2d(device, "cloud shadow", 512, 512, f16, st);
        let terrain_shadow = tex2d(
            device,
            "terrain shadow",
            scene::FAR_RES as u32,
            scene::FAR_RES as u32,
            f16,
            st,
        );

        // ---------------------------------------------------- scene pipelines
        let tex_entry = |b: u32, dim: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: dim,
                multisampled: false,
            },
            count: None,
        };
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let buf_entry =
            |b: u32, ty: wgpu::BufferBindingType, dynamic: bool| wgpu::BindGroupLayoutEntry {
                binding: b,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: dynamic,
                    min_binding_size: None,
                },
                count: None,
            };
        let samp_entry = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vf,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let d2 = wgpu::TextureViewDimension::D2;
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[
                buf_entry(0, wgpu::BufferBindingType::Uniform, false),
                buf_entry(1, wgpu::BufferBindingType::Uniform, true),
                samp_entry(2),
                samp_entry(3),
                tex_entry(4, d2),
                tex_entry(5, d2),
                tex_entry(6, d2),
                tex_entry(7, wgpu::TextureViewDimension::D2Array),
                tex_entry(8, wgpu::TextureViewDimension::D2Array),
                buf_entry(9, ro, false),
                buf_entry(10, ro, true),
                buf_entry(11, ro, false),
            ],
        });
        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(96),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&samp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&samp_clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&near_h),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&near_mask),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&far_h),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&albedo_arr),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&nrm_arr),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: things_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &visible_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(LIST_CAP as u64 * 4),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: blade_buf.as_entire_binding(),
                },
            ],
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&scene_bgl)],
            immediate_size: 0,
        });
        let sm = shader(device, "scene", include_str!("shaders/scene.wgsl"));
        let gtargets = [
            Some(wgpu::ColorTargetState::from(
                wgpu::TextureFormat::Rgba8UnormSrgb,
            )),
            Some(wgpu::ColorTargetState::from(
                wgpu::TextureFormat::Rgba16Float,
            )),
            Some(wgpu::ColorTargetState::from(wgpu::TextureFormat::Rg16Float)),
            Some(wgpu::ColorTargetState::from(
                wgpu::TextureFormat::Rgba8Unorm,
            )),
        ];
        let gdepth = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        });
        let sdepth = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 0,
                slope_scale: 1.5,
                clamp: 0.0,
            },
        });
        let land_bufs = [
            Some(wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3],
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![1 => Float32x4],
            }),
        ];
        let road_bufs = [Some(wgpu::VertexBufferLayout {
            array_stride: 20,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
        })];
        let mesh_bufs = [Some(wgpu::VertexBufferLayout {
            array_stride: 36,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32],
        })];
        let make = |label: &str,
                    vs: &str,
                    fs: Option<&str>,
                    bufs: &[Option<wgpu::VertexBufferLayout>],
                    shadow: bool| {
            let targets: &[Option<wgpu::ColorTargetState>] = if shadow { &[] } else { &gtargets };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &sm,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: bufs,
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: if shadow {
                    sdepth.clone()
                } else {
                    gdepth.clone()
                },
                multisample: Default::default(),
                fragment: fs.map(|f| wgpu::FragmentState {
                    module: &sm,
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let p_land = make("land", "land_vs", Some("land_fs"), &land_bufs, false);
        let p_land_sh = make("land shadow", "land_shadow_vs", None, &land_bufs, true);
        let p_road = make("road", "road_vs", Some("road_fs"), &road_bufs, false);
        let p_mesh = make("mesh", "mesh_vs", Some("mesh_fs"), &mesh_bufs, false);
        let p_mesh_sh = make(
            "mesh shadow",
            "mesh_shadow_vs",
            Some("mesh_shadow_fs"),
            &mesh_bufs,
            true,
        );
        let p_grass = make("grass", "grass_vs", Some("grass_fs"), &[], false);
        let p_grass_sh = make("grass shadow", "grass_shadow_vs", None, &[], true);

        // ---------------------------------------------------- compute pipelines
        let sky_m = shader(device, "sky", include_str!("shaders/sky.wgsl"));
        let cull_m = shader(device, "cull", include_str!("shaders/cull.wgsl"));
        let def_m = shader(device, "deferred", include_str!("shaders/deferred.wgsl"));
        let post_m = shader(device, "post", include_str!("shaders/post.wgsl"));
        let c_trans = compute(device, &sky_m, "transmittance");
        let c_ms = compute(device, &sky_m, "multiscatter");
        let c_sky = compute(device, &sky_m, "skyview");
        let c_ap = compute(device, &sky_m, "aerial");
        let c_amb = compute(device, &sky_m, "ambient");
        let c_reset = compute(device, &cull_m, "reset_args");
        let c_cull = compute(device, &cull_m, "cull_things");
        let c_final_args = compute(device, &cull_m, "finalize_args");
        let c_grass = compute(device, &cull_m, "grass");
        let c_far = compute(device, &cull_m, "far_trees");
        let c_light = compute(device, &def_m, "lighting");
        let c_vol = compute(device, &def_m, "volumetric");
        let c_comp = compute(device, &def_m, "composite");
        let c_gtao = compute(device, &post_m, "gtao");
        let c_taa = compute(device, &post_m, "taa");
        let c_down = compute(device, &post_m, "down");
        let c_up = compute(device, &post_m, "up");
        let c_expo = compute(device, &post_m, "exposure");
        let cld_m = shader(device, "clouds", include_str!("shaders/clouds.wgsl"));
        let c_cloud_shape = compute(device, &cld_m, "bake_shape");
        let c_cloud_detail = compute(device, &cld_m, "bake_detail");
        let c_cloud_shadow = compute(device, &cld_m, "cloud_shadow_map");
        let c_cloud_march = compute(device, &cld_m, "march_clouds");
        let c_terrain_shadow = compute(device, &cld_m, "terrain_shadow_map");
        let p_final = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("final"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &post_m,
                entry_point: Some("fullscreen_vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &post_m,
                entry_point: Some("final_fs"),
                compilation_options: Default::default(),
                targets: &[Some(out_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });

        let tv = wgpu::BindingResource::TextureView;
        let sky_bgs = vec![
            bg(device, &c_trans, &[(5, tv(&trans))]),
            bg(
                device,
                &c_ms,
                &[
                    (1, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (2, tv(&trans)),
                    (6, tv(&ms)),
                ],
            ),
            bg(
                device,
                &c_sky,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (2, tv(&trans)),
                    (3, tv(&ms)),
                    (7, tv(&sky)),
                ],
            ),
            bg(
                device,
                &c_ap,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (2, tv(&trans)),
                    (3, tv(&ms)),
                    (8, tv(&ap)),
                ],
            ),
            bg(
                device,
                &c_amb,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (2, tv(&trans)),
                    (4, tv(&sky)),
                    (9, atmo_buf.as_entire_binding()),
                ],
            ),
        ];
        let cloud_bgs = vec![
            bg(device, &c_cloud_shape, &[(11, tv(&cloud_shape))]),
            bg(device, &c_cloud_detail, &[(12, tv(&cloud_detail))]),
            bg(
                device,
                &c_cloud_shadow,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, wgpu::BindingResource::Sampler(&samp3)),
                    (3, tv(&cloud_shape)),
                    (4, tv(&cloud_detail)),
                    (5, tv(&noise)),
                    (13, tv(&cloud_shadow)),
                ],
            ),
            bg(
                device,
                &c_terrain_shadow,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (2, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (14, tv(&far_h)),
                    (15, tv(&terrain_shadow)),
                ],
            ),
        ];
        let cull_bgs = vec![
            bg(
                device,
                &c_reset,
                &[
                    (1, cull_buf.as_entire_binding()),
                    (2, mesh_info_buf.as_entire_binding()),
                    (4, args_buf.as_entire_binding()),
                ],
            ),
            bg(
                device,
                &c_cull,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, cull_buf.as_entire_binding()),
                    (2, mesh_info_buf.as_entire_binding()),
                    (3, things_buf.as_entire_binding()),
                    (4, args_buf.as_entire_binding()),
                    (5, visible_buf.as_entire_binding()),
                ],
            ),
            bg(
                device,
                &c_final_args,
                &[
                    (1, cull_buf.as_entire_binding()),
                    (4, args_buf.as_entire_binding()),
                ],
            ),
            bg(
                device,
                &c_grass,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, cull_buf.as_entire_binding()),
                    (4, args_buf.as_entire_binding()),
                    (6, blade_buf.as_entire_binding()),
                    (7, tv(&near_h)),
                    (8, tv(&near_mask)),
                    (9, wgpu::BindingResource::Sampler(&samp_clamp)),
                ],
            ),
            bg(
                device,
                &c_far,
                &[
                    (0, frame_buf.as_entire_binding()),
                    (1, cull_buf.as_entire_binding()),
                    (2, mesh_info_buf.as_entire_binding()),
                    (3, things_buf.as_entire_binding()),
                    (4, args_buf.as_entire_binding()),
                    (5, visible_buf.as_entire_binding()),
                    (7, tv(&near_h)),
                    (8, tv(&near_mask)),
                    (9, wgpu::BindingResource::Sampler(&samp_clamp)),
                    (10, tv(&far_h)),
                ],
            ),
        ];

        let (queries, query_resolve, query_read) = {
            let n = (PARTS.len() * 2) as u32;
            let q = timestamps.then(|| {
                device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: n,
                })
            });
            let res = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("query resolve"),
                size: n as u64 * 8,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let reads = (0..3)
                .map(|_| {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("query read"),
                        size: n as u64 * 8,
                        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })
                .collect();
            (q, res, reads)
        };
        let mut settings = settings;
        let rt = device
            .features()
            .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
            .then(|| {
                let common = include_str!("shaders/common.wgsl");
                let src = include_str!("shaders/rt.wgsl");
                let m = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("rt"),
                    source: wgpu::ShaderSource::Wgsl(
                        format!(
                            "enable wgpu_ray_query;
{common}
{src}"
                        )
                        .into(),
                    ),
                });
                crate::rt::Rt::new(device, queue, &meshes, things, land, &m)
            });
        if rt.is_none() {
            settings.features &= !F_RT;
        }
        let rt_none = tex2d(
            device,
            "rt none",
            1,
            1,
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        eprintln!(
            "renderer ready in {:.2} s ({} things, {} mesh triangles)",
            t0.elapsed().as_secs_f32(),
            things.len(),
            mi.len() / 3
        );

        Renderer {
            settings,
            look,
            out_format,
            frame_buf,
            view_buf,
            cull_buf,
            atmo_buf,
            expo_buf,
            args_buf,
            visible_buf,
            blade_buf,
            things_buf,
            mesh_info_buf,
            mesh_vb,
            mesh_ib,
            grid_vb,
            grid_ib,
            grids,
            chunk_buf,
            road_vb,
            road_ib,
            road_count: ri.len() as u32,
            grass_ib,
            thing_count: things.len() as u32,
            chunk_heights,
            shadow_tex,
            shadow_layers,
            shadow_view,
            trans,
            ms,
            sky,
            ap,
            near_h,
            near_mask,
            far_h,
            albedo_arr,
            nrm_arr,
            noise,
            samp,
            samp_clamp,
            cmp_samp,
            scene_bgl,
            scene_bg,
            p_land,
            p_land_sh,
            p_road,
            p_mesh,
            p_mesh_sh,
            p_grass,
            p_grass_sh,
            p_final,
            c_trans,
            c_ms,
            c_sky,
            c_ap,
            c_amb,
            c_cloud_shape,
            c_cloud_detail,
            c_cloud_shadow,
            c_terrain_shadow,
            terrain_sun: [0.0; 3],
            c_cloud_march,
            cloud_bgs,
            clouds_ready: false,
            cloud_shape,
            cloud_detail,
            cloud_shadow,
            terrain_shadow,
            samp3,
            c_reset,
            c_cull,
            c_final_args,
            c_grass,
            c_far,
            c_light,
            c_vol,
            c_comp,
            c_gtao,
            c_taa,
            c_down,
            c_up,
            c_expo,
            sky_bgs,
            cull_bgs,
            sized: None,
            sized_bgs: Vec::new(),
            rt,
            rt_none,
            luts_ready: false,
            queries,
            query_resolve,
            query_read,
            query_pending: vec![false; 3],
            timestamp_period: 1.0,
            last_times: None,
            frame: 0,
            prev_vp: Mat4::IDENTITY,
            time: 0.0,
            stats_blades: 0,
        }
    }

    /// (Re)make everything sized to the picture.
    pub fn resize(&mut self, device: &wgpu::Device, out_w: u32, out_h: u32) {
        let w = ((out_w as f32 * self.settings.scale) as u32).max(64);
        let h = ((out_h as f32 * self.settings.scale) as u32).max(64);
        if let Some(s) = &self.sized
            && s.w == w
            && s.h == h
        {
            return;
        }
        let ra = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let st = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let mut down = Vec::new();
        let mut upv = Vec::new();
        for i in 0..6 {
            let (dw, dh) = ((w >> (i + 1)).max(1), (h >> (i + 1)).max(1));
            down.push(tex2d(device, "bloom down", dw, dh, f16, st));
            if i < 5 {
                upv.push(tex2d(device, "bloom up", dw, dh, f16, st));
            }
        }
        let div = self.settings.cloud_div.max(1);
        let (cw, ch) = (w.div_ceil(div), h.div_ceil(div));
        let cloud_tex = |label: &str, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: cw,
                    height: ch,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: f16,
                usage,
                view_formats: &[],
            })
        };
        let cloud_t = cloud_tex("clouds", st | wgpu::TextureUsages::COPY_SRC);
        let cloud_h = cloud_tex(
            "cloud history",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let s = SizeDependent {
            w,
            h,
            albedo: tex2d(
                device,
                "albedo",
                w,
                h,
                wgpu::TextureFormat::Rgba8UnormSrgb,
                ra,
            ),
            normal: tex2d(device, "normal", w, h, f16, ra),
            motion: tex2d(device, "motion", w, h, wgpu::TextureFormat::Rg16Float, ra),
            mat: tex2d(
                device,
                "material",
                w,
                h,
                wgpu::TextureFormat::Rgba8Unorm,
                ra,
            ),
            depth: tex2d(device, "depth", w, h, wgpu::TextureFormat::Depth32Float, ra),
            ao: tex2d(device, "ao", w, h, wgpu::TextureFormat::Rgba8Unorm, st),
            lit: tex2d(device, "lit", w, h, f16, st),
            vol: tex2d(device, "volumetric", w.div_ceil(2), h.div_ceil(2), f16, st),
            comp: tex2d(device, "composite", w, h, f16, st),
            taa: [
                tex2d(device, "taa a", w, h, f16, st),
                tex2d(device, "taa b", w, h, f16, st),
            ],
            cloud: cloud_t.create_view(&Default::default()),
            cloud_hist: cloud_h.create_view(&Default::default()),
            cloud_tex: cloud_t,
            cloud_hist_tex: cloud_h,
            cloud_size: (cw, ch),
            down,
            upv,
        };
        if let Some(rt) = &mut self.rt {
            rt.resize(
                device,
                w,
                h,
                &self.frame_buf,
                &self.albedo_arr,
                &self.samp,
                &self.samp_clamp,
                &s.depth,
                &s.normal,
                &s.motion,
                &s.mat,
                &self.sky,
                &self.atmo_buf,
            );
        }
        let rt_out = self.rt.as_ref().map_or(&self.rt_none, |r| r.output());
        let rt_sh = self.rt.as_ref().map_or(&self.rt_none, |r| r.shadow());
        let rt_refl = self.rt.as_ref().map_or(&self.rt_none, |r| r.reflection());
        let tv = wgpu::BindingResource::TextureView;
        let sa = wgpu::BindingResource::Sampler;
        let fb = self.frame_buf.as_entire_binding();
        let mut bgs = vec![
            // 0: gtao
            bg(
                device,
                &self.c_gtao,
                &[
                    (0, fb.clone()),
                    (2, tv(&s.depth)),
                    (3, tv(&s.normal)),
                    (5, tv(&s.ao)),
                ],
            ),
            // 1: lighting
            bg(
                device,
                &self.c_light,
                &[
                    (0, fb.clone()),
                    (2, sa(&self.samp_clamp)),
                    (3, sa(&self.cmp_samp)),
                    (4, tv(&s.albedo)),
                    (5, tv(&s.normal)),
                    (6, tv(&s.mat)),
                    (7, tv(&s.depth)),
                    (8, tv(&s.ao)),
                    (9, tv(&self.shadow_view)),
                    (11, tv(&self.sky)),
                    (12, tv(&self.ap)),
                    (13, self.atmo_buf.as_entire_binding()),
                    (15, tv(&s.lit)),
                    (20, tv(&s.cloud)),
                    (21, tv(&self.cloud_shadow)),
                    (22, tv(&self.terrain_shadow)),
                    (23, tv(rt_out)),
                    (24, tv(rt_sh)),
                ],
            ),
            // 2: volumetric
            bg(
                device,
                &self.c_vol,
                &[
                    (0, fb.clone()),
                    (2, sa(&self.samp_clamp)),
                    (3, sa(&self.cmp_samp)),
                    (7, tv(&s.depth)),
                    (9, tv(&self.shadow_view)),
                    (13, self.atmo_buf.as_entire_binding()),
                    (16, tv(&s.vol)),
                    (21, tv(&self.cloud_shadow)),
                    (22, tv(&self.terrain_shadow)),
                ],
            ),
            // 3: composite
            bg(
                device,
                &self.c_comp,
                &[
                    (0, fb.clone()),
                    (2, sa(&self.samp_clamp)),
                    (5, tv(&s.normal)),
                    (6, tv(&s.mat)),
                    (7, tv(&s.depth)),
                    (11, tv(&self.sky)),
                    (12, tv(&self.ap)),
                    (13, self.atmo_buf.as_entire_binding()),
                    (17, tv(&s.lit)),
                    (18, tv(&s.vol)),
                    (19, tv(&s.comp)),
                    (25, tv(rt_refl)),
                ],
            ),
        ];
        // 4, 5: taa writing a (reading b) and writing b (reading a)
        for k in 0..2 {
            bgs.push(bg(
                device,
                &self.c_taa,
                &[
                    (0, fb.clone()),
                    (1, sa(&self.samp_clamp)),
                    (2, tv(&s.depth)),
                    (4, tv(&s.motion)),
                    (6, tv(&s.comp)),
                    (7, tv(&s.taa[1 - k])),
                    (8, tv(&s.taa[k])),
                ],
            ));
        }
        // 6, 7: bloom first down from taa a / taa b
        for k in 0..2 {
            bgs.push(bg(
                device,
                &self.c_down,
                &[
                    (1, sa(&self.samp_clamp)),
                    (9, tv(&s.taa[k])),
                    (10, tv(&s.down[0])),
                ],
            ));
        }
        // 8..12: the rest of the way down
        for i in 1..6 {
            bgs.push(bg(
                device,
                &self.c_down,
                &[
                    (1, sa(&self.samp_clamp)),
                    (9, tv(&s.down[i - 1])),
                    (10, tv(&s.down[i])),
                ],
            ));
        }
        // 13..17: up, from the bottom: up[4] = down[4] + down[5], up[i] = down[i] + up[i+1]
        for i in (0..5).rev() {
            let src = if i == 4 { &s.down[5] } else { &s.upv[i + 1] };
            bgs.push(bg(
                device,
                &self.c_up,
                &[
                    (1, sa(&self.samp_clamp)),
                    (9, tv(src)),
                    (10, tv(&s.upv[i])),
                    (11, tv(&s.down[i])),
                ],
            ));
        }
        // 18: exposure from the 1/32 level
        bgs.push(bg(
            device,
            &self.c_expo,
            &[
                (0, fb.clone()),
                (9, tv(&s.down[4])),
                (12, self.expo_buf.as_entire_binding()),
            ],
        ));
        // 19, 20: final from taa a / taa b
        for k in 0..2 {
            let layout = self.p_final.get_bind_group_layout(0);
            bgs.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("final"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: fb.clone(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: sa(&self.samp_clamp),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: tv(&s.motion),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: tv(&s.taa[k]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 13,
                        resource: tv(&s.upv[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 14,
                        resource: tv(&s.down[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 15,
                        resource: self.expo_buf.as_entire_binding(),
                    },
                ],
            }));
        }
        // 21: clouds, marched over last frame's
        bgs.push(bg(
            device,
            &self.c_cloud_march,
            &[
                (0, fb.clone()),
                (1, sa(&self.samp3)),
                (2, sa(&self.samp_clamp)),
                (3, tv(&self.cloud_shape)),
                (4, tv(&self.cloud_detail)),
                (5, tv(&self.noise)),
                (6, tv(&self.trans)),
                (8, self.atmo_buf.as_entire_binding()),
                (9, tv(&s.cloud_hist)),
                (10, tv(&s.cloud)),
            ],
        ));
        self.sized = Some(s);
        self.sized_bgs = bgs;
        self.frame = 0;
    }

    fn sun_dir(&self, road: &Road) -> Vec3 {
        let (_, t, _) = road.at(250.0);
        let base = (-t.z).atan2(t.x);
        let az = base - self.look.sun_az.to_radians();
        let el = self.look.sun_elev.to_radians();
        Vec3::new(az.cos() * el.cos(), el.sin(), -az.sin() * el.cos()).normalize()
    }

    /// Record and submit one frame. `target` is the output picture.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        cam: &Camera,
        road: &Road,
        dt: f32,
    ) -> wgpu::SubmissionIndex {
        self.time += dt;
        if self.rt.is_none() {
            // No ray queries on this card: the traced switches stay off.
            self.settings.features &= !F_RT;
        }
        let (w, h) = {
            let s = self.sized.as_ref().expect("resize first");
            (s.w, s.h)
        };
        let set = self.settings.clone();
        let aspect = w as f32 / h as f32;
        let near = 0.1;
        let view = Mat4::look_at_rh(cam.eye, cam.look, Vec3::Y);
        let proj_nj = Mat4::perspective_infinite_reverse_rh(cam.fov_y, aspect, near);
        let taa = set.features & F_TAA != 0;
        let jit = if taa {
            let k = (self.frame % 16) as u32 + 1;
            Vec2::new(halton(k, 2) - 0.5, halton(k, 3) - 0.5)
                * Vec2::new(2.0 / w as f32, 2.0 / h as f32)
        } else {
            Vec2::ZERO
        };
        let mut proj = proj_nj;
        proj.z_axis.x -= jit.x;
        proj.z_axis.y -= jit.y;
        let vp = proj * view;
        let vp_nj = proj_nj * view;
        if self.frame == 0 {
            self.prev_vp = vp_nj;
        }
        let sun = self.sun_dir(road);
        let fwd = (cam.look - cam.eye).normalize();

        // Cascades: split the view, fit a sphere to each slice, snap to texels.
        let splits = {
            let (n, f) = (0.5f32, set.shadow_dist);
            let mut s = [0.0f32; 4];
            for (i, si) in s.iter_mut().enumerate() {
                let p = (i + 1) as f32 / 4.0;
                *si = 0.82 * n * (f / n).powf(p) + 0.18 * (n + (f - n) * p);
            }
            s
        };
        let inv_vp_cull =
            (Mat4::perspective_rh(cam.fov_y, aspect, near, 20_000.0) * view).inverse();
        let mut cascade_vp = [Mat4::IDENTITY; 4];
        let mut texel = [0.0f32; 4];
        let mut prev_split = near;
        let tan_y = (cam.fov_y * 0.5).tan();
        let tan_x = tan_y * aspect;
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);
        for c in 0..4 {
            // With ray-traced shadows near the rider, the second cascade
            // also covers the first's slice: the light shafts read it there.
            let a = if c == 1 && set.features & F_RT_SHADOWS != 0 {
                near
            } else {
                prev_split
            };
            let b = splits[c];
            let mut corners = Vec::new();
            for d in [a, b] {
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    corners
                        .push(cam.eye + fwd * d + right * (sx * tan_x * d) + up * (sy * tan_y * d));
                }
            }
            let centre = corners.iter().fold(Vec3::ZERO, |s, p| s + *p) / 8.0;
            let radius = corners
                .iter()
                .map(|p| p.distance(centre))
                .fold(0.0, f32::max)
                .ceil();
            let back = 700.0;
            let lv = Mat4::look_at_rh(
                centre + sun * (radius + back),
                centre,
                if sun.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y },
            );
            let lp =
                Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, radius * 2.0 + back);
            let mut m = lp * lv;
            // Snap the origin to whole texels so edges don't crawl.
            let res = set.shadow_res as f32;
            let o = m * Vec4::new(0.0, 0.0, 0.0, 1.0);
            let half = res * 0.5;
            let sx = (o.x * half).round() / half - o.x;
            let sy = (o.y * half).round() / half - o.y;
            m = Mat4::from_translation(Vec3::new(sx, sy, 0.0)) * m;
            cascade_vp[c] = m;
            texel[c] = 2.0 * radius / res;
            prev_split = b;
        }
        let _ = inv_vp_cull;

        let lk = &self.look;
        let wind_dir = Vec2::new(0.8, 0.6).normalize();
        let fu = FrameU {
            view_proj: vp.to_cols_array_2d(),
            view_proj_nj: vp_nj.to_cols_array_2d(),
            prev_view_proj_nj: self.prev_vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            inv_proj: proj.inverse().to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            cascade_vp: cascade_vp.map(|m| m.to_cols_array_2d()),
            cam_pos: [cam.eye.x, cam.eye.y, cam.eye.z, self.time],
            cam_fwd: [fwd.x, fwd.y, fwd.z, dt.max(1e-4)],
            sun_dir: [sun.x, sun.y, sun.z, 0.0],
            sun_color: [6.0, 6.0, 6.0, lk.exposure_ev],
            cascade_splits: splits,
            cascade_texel: texel,
            screen: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            jitter: [jit.x, jit.y, 0.0, 0.0],
            wind: [wind_dir.x, wind_dir.y, lk.wind, 0.5],
            fog: [0.0011 * lk.fog, 0.008, cam.eye.y - 25.0, 0.72],
            params: [lk.wetness, lk.clouds, self.frame as f32, set.vol_reach],
            params2: [near, set.grass_density, set.grass_reach, set.ao_radius],
            flags: [
                set.features,
                std::env::var("RT_DEBUG")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
                0,
                0,
            ],
            region: [
                scene::NEAR_SIZE * 0.5,
                1.0,
                scene::FAR_SIZE * 0.5,
                scene::FAR_SIZE / scene::FAR_RES as f32,
            ],
        };
        queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&fu));
        let mut views = [ViewU {
            vp: vp.to_cols_array_2d(),
            eye: [cam.eye.x, cam.eye.y, cam.eye.z, 0.0],
            info: [0.0; 4],
            _pad: [0.0; 40],
        }; VIEWS];
        for c in 0..4 {
            views[c + 1].vp = cascade_vp[c].to_cols_array_2d();
            views[c + 1].info = [1.0, 0.0, 0.0, 0.0];
        }
        queue.write_buffer(&self.view_buf, 0, bytemuck::cast_slice(&views));

        // Culling planes: the camera with a far plane, then each cascade.
        let mut planes = [[0.0f32; 4]; 30];
        let cam_planes = planes_of(Mat4::perspective_rh(cam.fov_y, aspect, near, 20_000.0) * view);
        planes[..6].copy_from_slice(&cam_planes);
        for c in 0..4 {
            let p = planes_of(cascade_vp[c]);
            planes[(c + 1) * 6..(c + 2) * 6].copy_from_slice(&p);
            // Casters between the sun and the box still count.
            planes[(c + 1) * 6 + 4] = [0.0, 0.0, 0.0, 1.0];
        }
        let ts = 2.0f32;
        let tiles = (2.0 * set.grass_reach / ts).ceil() + 2.0;
        let origin =
            (Vec2::new(cam.eye.x, cam.eye.z) / ts).floor() * ts - Vec2::splat(tiles * 0.5 * ts);
        // Far trees: a world-fixed grid of 40 m tiles round the camera.
        let far_tile = 40.0f32;
        let far_tiles = (2.0 * set.tree_lod[2] / far_tile).ceil() + 2.0;
        let far_origin = (Vec2::new(cam.eye.x, cam.eye.z) / far_tile).floor() * far_tile
            - Vec2::splat((far_tiles * 0.5).floor() * far_tile);
        let cu = CullU {
            planes,
            lod: set.tree_lod,
            counts: [self.thing_count, LIST_CAP, MESH_COUNT as u32, VIEWS as u32],
            grass: [ts, set.grass_reach, set.grass_full, set.grass_density],
            grass_origin: [origin.x, origin.y, tiles, GRASS_CAP as f32],
            far: [far_origin.x, far_origin.y, far_tiles, FAR_CAP as f32],
        };
        queue.write_buffer(&self.cull_buf, 0, bytemuck::bytes_of(&cu));

        // Land chunks: near grid at two levels by distance, culled on the CPU.
        let mut cam_l0 = Vec::new();
        let mut cam_l1 = Vec::new();
        let mut sh_l0 = Vec::new();
        let mut sh_l1 = Vec::new();
        let inside = |p: &[[f32; 4]; 6], c: Vec3, r: f32| {
            p.iter()
                .all(|pl| Vec3::from_slice(&pl[..3]).dot(c) + pl[3] >= -r)
        };
        for cz in 0..NEAR_CHUNKS {
            for cx in 0..NEAR_CHUNKS {
                let ox = -1024.0 + cx as f32 * CHUNK;
                let oz = -1024.0 + cz as f32 * CHUNK;
                let (lo, hi) = self.chunk_heights[(cz * NEAR_CHUNKS + cx) as usize];
                let c = Vec3::new(ox + CHUNK * 0.5, (lo + hi) * 0.5, oz + CHUNK * 0.5);
                let r = (CHUNK * CHUNK * 0.5 + (hi - lo) * (hi - lo) * 0.25).sqrt();
                let d = Vec2::new(c.x - cam.eye.x, c.z - cam.eye.z).length();
                let lod0 = d < 260.0;
                let inst = [ox, oz, CHUNK, if lod0 { 1.0 } else { 4.0 }];
                if inside(&cam_planes, c, r) {
                    if lod0 {
                        cam_l0.push(inst)
                    } else {
                        cam_l1.push(inst)
                    }
                }
                if d < set.shadow_dist + CHUNK {
                    if lod0 {
                        sh_l0.push(inst)
                    } else {
                        sh_l1.push(inst)
                    }
                }
            }
        }
        let far = [[
            -scene::FAR_SIZE * 0.5 + 8.0,
            -scene::FAR_SIZE * 0.5 + 8.0,
            scene::FAR_SIZE - 16.0,
            32.0,
        ]];
        let mut all: Vec<[f32; 4]> = Vec::new();
        let ranges = [cam_l0.len(), cam_l1.len(), 1, sh_l0.len(), sh_l1.len()];
        for v in [&cam_l0, &cam_l1, &far.to_vec(), &sh_l0, &sh_l1] {
            all.extend_from_slice(v);
        }
        queue.write_buffer(&self.chunk_buf, 0, bytemuck::cast_slice(&all));
        let mut starts = [0u32; 5];
        let mut acc = 0;
        for i in 0..5 {
            starts[i] = acc;
            acc += ranges[i] as u32;
        }

        let s = self.sized.as_ref().unwrap();
        let bgs = &self.sized_bgs;
        let cur = (self.frame % 2) as usize;
        let mut enc = device.create_command_encoder(&Default::default());
        let tsw = |i: usize| {
            self.queries
                .as_ref()
                .map(|q| wgpu::ComputePassTimestampWrites {
                    query_set: q,
                    beginning_of_pass_write_index: Some(i as u32 * 2),
                    end_of_pass_write_index: Some(i as u32 * 2 + 1),
                })
        };
        let rtsw = |i: usize, begin: bool, end: bool| {
            self.queries.as_ref().filter(|_| begin || end).map(|q| {
                wgpu::RenderPassTimestampWrites {
                    query_set: q,
                    beginning_of_pass_write_index: begin.then_some(i as u32 * 2),
                    end_of_pass_write_index: end.then_some(i as u32 * 2 + 1),
                }
            })
        };
        let groups = |x: u32, y: u32| (x.div_ceil(8), y.div_ceil(8));

        // ---- sky
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("sky"),
                timestamp_writes: tsw(0),
            });
            if !self.luts_ready {
                p.set_pipeline(&self.c_trans);
                p.set_bind_group(0, &self.sky_bgs[0], &[]);
                p.dispatch_workgroups(32, 8, 1);
                p.set_pipeline(&self.c_ms);
                p.set_bind_group(0, &self.sky_bgs[1], &[]);
                p.dispatch_workgroups(4, 4, 1);
                self.luts_ready = true;
            }
            p.set_pipeline(&self.c_sky);
            p.set_bind_group(0, &self.sky_bgs[2], &[]);
            p.dispatch_workgroups(24, 14, 1);
            p.set_pipeline(&self.c_ap);
            p.set_bind_group(0, &self.sky_bgs[3], &[]);
            p.dispatch_workgroups(4, 4, 1);
            p.set_pipeline(&self.c_amb);
            p.set_bind_group(0, &self.sky_bgs[4], &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        // ---- clouds
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("clouds"),
                timestamp_writes: tsw(11),
            });
            if !self.clouds_ready {
                p.set_pipeline(&self.c_cloud_shape);
                p.set_bind_group(0, &self.cloud_bgs[0], &[]);
                p.dispatch_workgroups(32, 32, 32);
                p.set_pipeline(&self.c_cloud_detail);
                p.set_bind_group(0, &self.cloud_bgs[1], &[]);
                p.dispatch_workgroups(16, 16, 16);
                self.clouds_ready = true;
            }
            let sun = [sun.x, sun.y, sun.z];
            if sun != self.terrain_sun {
                p.set_pipeline(&self.c_terrain_shadow);
                p.set_bind_group(0, &self.cloud_bgs[3], &[]);
                let g = (scene::FAR_RES as u32).div_ceil(8);
                p.dispatch_workgroups(g, g, 1);
                self.terrain_sun = sun;
            }
            p.set_pipeline(&self.c_cloud_shadow);
            p.set_bind_group(0, &self.cloud_bgs[2], &[]);
            p.dispatch_workgroups(64, 64, 1);
            p.set_pipeline(&self.c_cloud_march);
            p.set_bind_group(0, &bgs[21], &[]);
            let (cx, cy) = groups(s.cloud_size.0, s.cloud_size.1);
            p.dispatch_workgroups(cx, cy, 1);
        }
        enc.copy_texture_to_texture(
            s.cloud_tex.as_image_copy(),
            s.cloud_hist_tex.as_image_copy(),
            wgpu::Extent3d {
                width: s.cloud_size.0,
                height: s.cloud_size.1,
                depth_or_array_layers: 1,
            },
        );
        // ---- cull and grass
        let entries = (VIEWS * MESH_COUNT + 1) as u32;
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("cull"),
                timestamp_writes: tsw(1),
            });
            p.set_pipeline(&self.c_reset);
            p.set_bind_group(0, &self.cull_bgs[0], &[]);
            p.dispatch_workgroups((entries + 1).div_ceil(64), 1, 1);
            p.set_pipeline(&self.c_cull);
            p.set_bind_group(0, &self.cull_bgs[1], &[]);
            p.dispatch_workgroups(self.thing_count.div_ceil(64), 1, 1);
            p.set_pipeline(&self.c_far);
            p.set_bind_group(0, &self.cull_bgs[4], &[]);
            p.dispatch_workgroups(far_tiles as u32, far_tiles as u32, 1);
            p.set_pipeline(&self.c_grass);
            p.set_bind_group(0, &self.cull_bgs[3], &[]);
            p.dispatch_workgroups(tiles as u32, tiles as u32, 1);
            p.set_pipeline(&self.c_final_args);
            p.set_bind_group(0, &self.cull_bgs[2], &[]);
            p.dispatch_workgroups(entries.div_ceil(64), 1, 1);
        }
        let shadows_on = set.features & F_SHADOWS != 0;
        let trees_on = set.features & F_TREES != 0;
        let grass_on = set.features & F_GRASS != 0;
        let grass_args = (VIEWS * MESH_COUNT) as u64 * 20;
        // ---- shadows
        for c in 0..4 {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_layers[c],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: rtsw(2, c == 0, c == 3),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !shadows_on {
                continue;
            }
            let voff = ((c + 1) * 256) as u32;
            p.set_pipeline(&self.p_land_sh);
            p.set_bind_group(0, &self.scene_bg, &[voff, 0]);
            p.set_vertex_buffer(0, self.grid_vb.slice(..));
            p.set_vertex_buffer(1, self.chunk_buf.slice(..));
            p.set_index_buffer(self.grid_ib.slice(..), wgpu::IndexFormat::Uint32);
            for (g, k) in [(0usize, 3usize), (1, 4)] {
                let gr = &self.grids[g];
                if ranges[k] > 0 {
                    p.draw_indexed(
                        gr.index_start..gr.index_start + gr.index_count,
                        gr.base_vertex,
                        starts[k]..starts[k] + ranges[k] as u32,
                    );
                }
            }
            if trees_on {
                p.set_pipeline(&self.p_mesh_sh);
                p.set_vertex_buffer(0, self.mesh_vb.slice(..));
                p.set_index_buffer(self.mesh_ib.slice(..), wgpu::IndexFormat::Uint32);
                for m in 0..MESH_COUNT {
                    let e = ((c + 1) * MESH_COUNT + m) as u64;
                    p.set_bind_group(0, &self.scene_bg, &[voff, (e * LIST_CAP as u64 * 4) as u32]);
                    p.draw_indexed_indirect(&self.args_buf, e * 20);
                }
            }
            if grass_on && c == 0 {
                p.set_pipeline(&self.p_grass_sh);
                p.set_bind_group(0, &self.scene_bg, &[voff, 0]);
                p.set_index_buffer(self.grass_ib.slice(..), wgpu::IndexFormat::Uint32);
                p.draw_indexed_indirect(&self.args_buf, grass_args);
            }
        }
        // ---- G-buffer
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gbuffer"),
                color_attachments: &[
                    clear(&s.albedo),
                    clear(&s.normal),
                    clear(&s.motion),
                    clear(&s.mat),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &s.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: rtsw(3, true, true),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // Near things first so the land behind them is skipped.
            p.set_bind_group(0, &self.scene_bg, &[0, 0]);
            p.set_pipeline(&self.p_road);
            p.set_vertex_buffer(0, self.road_vb.slice(..));
            p.set_index_buffer(self.road_ib.slice(..), wgpu::IndexFormat::Uint32);
            p.draw_indexed(0..self.road_count, 0, 0..1);
            if grass_on {
                p.set_pipeline(&self.p_grass);
                p.set_index_buffer(self.grass_ib.slice(..), wgpu::IndexFormat::Uint32);
                p.draw_indexed_indirect(&self.args_buf, grass_args);
            }
            if trees_on {
                p.set_pipeline(&self.p_mesh);
                p.set_vertex_buffer(0, self.mesh_vb.slice(..));
                p.set_index_buffer(self.mesh_ib.slice(..), wgpu::IndexFormat::Uint32);
                for m in 0..MESH_COUNT {
                    let e = m as u64;
                    p.set_bind_group(0, &self.scene_bg, &[0, (e * LIST_CAP as u64 * 4) as u32]);
                    p.draw_indexed_indirect(&self.args_buf, e * 20);
                }
                p.set_bind_group(0, &self.scene_bg, &[0, 0]);
            }
            p.set_pipeline(&self.p_land);
            p.set_vertex_buffer(0, self.grid_vb.slice(..));
            p.set_vertex_buffer(1, self.chunk_buf.slice(..));
            p.set_index_buffer(self.grid_ib.slice(..), wgpu::IndexFormat::Uint32);
            for (g, k) in [(0usize, 0usize), (1, 1), (2, 2)] {
                let gr = &self.grids[g];
                if ranges[k] > 0 {
                    p.draw_indexed(
                        gr.index_start..gr.index_start + gr.index_count,
                        gr.base_vertex,
                        starts[k]..starts[k] + ranges[k] as u32,
                    );
                }
            }
        }
        let (gx, gy) = groups(w, h);
        // ---- ray-traced sky and bounce light
        if self.settings.features & F_RT != 0
            && let Some(rt) = &self.rt
        {
            let f = self.settings.features;
            rt.dispatch(
                &mut enc,
                tsw(12),
                f & F_RT_LIGHT != 0,
                f & F_RT_SHADOWS != 0,
                f & F_RT_REFLECT != 0 && self.look.wetness > 0.0,
            );
        }
        // ---- AO
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("ao"),
                timestamp_writes: tsw(4),
            });
            // Traced light finds the occlusion itself; GTAO is not read then.
            if self.settings.features & F_RT_LIGHT == 0 {
                p.set_pipeline(&self.c_gtao);
                p.set_bind_group(0, &bgs[0], &[]);
                p.dispatch_workgroups(gx, gy, 1);
            }
        }
        // ---- lighting
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("lighting"),
                timestamp_writes: tsw(5),
            });
            p.set_pipeline(&self.c_light);
            p.set_bind_group(0, &bgs[1], &[]);
            p.dispatch_workgroups(gx, gy, 1);
        }
        // ---- volumetric
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("volumetric"),
                timestamp_writes: tsw(6),
            });
            p.set_pipeline(&self.c_vol);
            p.set_bind_group(0, &bgs[2], &[]);
            let (vx, vy) = groups(w.div_ceil(2), h.div_ceil(2));
            p.dispatch_workgroups(vx, vy, 1);
        }
        // ---- reflections and fog
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("composite"),
                timestamp_writes: tsw(7),
            });
            p.set_pipeline(&self.c_comp);
            p.set_bind_group(0, &bgs[3], &[]);
            p.dispatch_workgroups(gx, gy, 1);
        }
        // ---- TAA
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("taa"),
                timestamp_writes: tsw(8),
            });
            p.set_pipeline(&self.c_taa);
            p.set_bind_group(0, &bgs[4 + cur], &[]);
            p.dispatch_workgroups(gx, gy, 1);
        }
        // ---- bloom and exposure
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("bloom"),
                timestamp_writes: tsw(9),
            });
            p.set_pipeline(&self.c_down);
            for i in 0..6 {
                let b = if i == 0 { &bgs[6 + cur] } else { &bgs[7 + i] };
                p.set_bind_group(0, b, &[]);
                let (dw, dh) = ((w >> (i + 1)).max(1), (h >> (i + 1)).max(1));
                let (x, y) = groups(dw, dh);
                p.dispatch_workgroups(x, y, 1);
            }
            p.set_pipeline(&self.c_up);
            for (k, i) in (0..5).rev().enumerate() {
                p.set_bind_group(0, &bgs[13 + k], &[]);
                let (dw, dh) = ((w >> (i + 1)).max(1), (h >> (i + 1)).max(1));
                let (x, y) = groups(dw, dh);
                p.dispatch_workgroups(x, y, 1);
            }
            p.set_pipeline(&self.c_expo);
            p.set_bind_group(0, &bgs[18], &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        // ---- final picture
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("final"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: rtsw(10, true, true),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&self.p_final);
            p.set_bind_group(0, &bgs[19 + cur], &[]);
            p.draw(0..3, 0..1);
        }
        // ---- timings
        let slot = (self.frame % 3) as usize;
        let mut read_slot = None;
        if let Some(q) = &self.queries
            && !self.query_pending[slot]
        {
            enc.resolve_query_set(q, 0..(PARTS.len() * 2) as u32, &self.query_resolve, 0);
            enc.copy_buffer_to_buffer(
                &self.query_resolve,
                0,
                &self.query_read[slot],
                0,
                (PARTS.len() * 16) as u64,
            );
            read_slot = Some(slot);
        }
        let idx = queue.submit([enc.finish()]);
        if let Some(sl) = read_slot {
            self.query_pending[sl] = true;
            self.query_read[sl]
                .slice(..)
                .map_async(wgpu::MapMode::Read, |_| {});
        }
        // Collect whichever readbacks are done.
        let _ = device.poll(wgpu::PollType::Poll);
        for sl in 0..3 {
            if !self.query_pending[sl] {
                continue;
            }
            let b = &self.query_read[sl];
            let ready = b.slice(..).get_mapped_range().ok().map(|v| {
                let t: &[u64] = bytemuck::cast_slice(&v);
                let mut out = [0f64; PARTS.len()];
                for (i, o) in out.iter_mut().enumerate() {
                    let (a, bb) = (t[i * 2], t[i * 2 + 1]);
                    *o = if bb > a {
                        (bb - a) as f64 * self.timestamp_period as f64 / 1e6
                    } else {
                        0.0
                    };
                }
                out
            });
            if let Some(times) = ready {
                b.unmap();
                self.query_pending[sl] = false;
                self.last_times = Some(times);
            }
        }
        self.prev_vp = vp_nj;
        self.frame += 1;
        idx
    }

    pub fn output_format(&self) -> wgpu::TextureFormat {
        self.out_format
    }

    /// Read back how many grass blades the last frame drew (slow: tests only).
    pub fn count_blades(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> [u32; 2] {
        let b = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (VIEWS * MESH_COUNT + 1) as u64 * 20,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.args_buf, 0, &b, 0, b.size());
        queue.submit([enc.finish()]);
        b.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let v = b.slice(..).get_mapped_range().unwrap();
        let a: &[u32] = bytemuck::cast_slice(&v);
        let grass = a[VIEWS * MESH_COUNT * 5 + 1];
        let mut tris = 0u64;
        let _ = &mut tris;
        let mut trees = 0;
        for m in 0..MESH_COUNT {
            trees += a[m * 5 + 1];
        }
        self.stats_blades = grass;
        [grass, trees]
    }
}
