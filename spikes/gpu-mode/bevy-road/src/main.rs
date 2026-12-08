//! GPU mode spike, Bevy half: the same stretch of country road as
//! `../wgpu-road`, built on Bevy 0.20's own renderer.
//!
//! bevy-road                                   window, riding along the road
//! bevy-road --shot out.png --at 300 [--size 1600x900]
//!                                             offscreen (no window), one settled picture
//! bevy-road --bench 15 --size 2560x1440 --at 200 [--headless]
//!                                             ride, print frame times as JSON
//! --off ssao,ssr,...                          features off: shadows ssao taa ssr
//!                                             volumetric bloom atmosphere fog grass trees wind
//!
//! Art: --art <dir> (default C:/dev/_scratch/gpu-spike-assets).

#[allow(dead_code)]
#[path = "../../wgpu-road/src/assets.rs"]
mod assets;
#[path = "../../wgpu-road/src/scene.rs"]
mod scene;

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    asset::{RenderAssetUsages, uuid_handle},
    camera::{Exposure, Hdr, RenderTarget, visibility::VisibilityRange},
    core_pipeline::{
        prepass::{DeferredPrepass, DepthPrepass},
        tonemapping::Tonemapping,
    },
    diagnostic::DiagnosticsStore,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder,
        DirectionalLightShadowMap, FogVolume, NotShadowCaster, SunDisk, VolumetricFog,
        VolumetricLight, atmosphere::ScatteringMedium, light_consts::lux,
    },
    math::Affine2,
    mesh::{Indices, PrimitiveTopology},
    pbr::{
        AtmosphereSettings, DefaultOpaqueRendererMethod, DistanceFog, ExtendedMaterial, FogFalloff,
        MaterialExtension, ScreenSpaceAmbientOcclusion, ScreenSpaceReflections,
    },
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        RenderPlugin,
        diagnostic::RenderDiagnosticsPlugin,
        render_resource::{AsBindGroup, Extent3d, PollType, TextureDimension, TextureFormat},
        renderer::{RenderAdapterInfo, RenderDevice},
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
    shader::ShaderRef,
    tasks::{AsyncComputeTaskPool, Task, block_on, futures::check_ready},
    window::{ExitCondition, PresentMode, WindowPosition, WindowResolution},
    winit::WinitPlugin,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

// ------------------------------------------------------------------ arguments

#[derive(Resource, Clone)]
struct Args {
    bench: Option<f32>,
    shot: Option<PathBuf>,
    at: f32,
    size: (u32, u32),
    art: PathBuf,
    speed: f32,
    lane: f32,
    frames: u32,
    headless: bool,
    naive_trees: bool,
    off: Vec<String>,
}

impl Args {
    fn on(&self, f: &str) -> bool {
        !self.off.iter().any(|o| o == f)
    }
}

fn parse() -> Args {
    let mut a = Args {
        bench: None,
        shot: None,
        at: 300.0,
        size: (1600, 900),
        art: PathBuf::from("C:/dev/_scratch/gpu-spike-assets"),
        speed: 9.0,
        lane: 1.6,
        frames: 120,
        headless: false,
        naive_trees: false,
        off: Vec::new(),
    };
    let v: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < v.len() {
        let next = |i: usize| v.get(i + 1).cloned().unwrap_or_default();
        match v[i].as_str() {
            "--bench" => a.bench = Some(next(i).parse().unwrap_or(15.0)),
            "--shot" => a.shot = Some(next(i).into()),
            "--at" => a.at = next(i).parse().unwrap(),
            "--size" => {
                let s = next(i);
                let (w, h) = s.split_once('x').expect("--size WxH");
                a.size = (w.parse().unwrap(), h.parse().unwrap());
            }
            "--art" => a.art = next(i).into(),
            "--speed" => a.speed = next(i).parse().unwrap(),
            "--lane" => a.lane = next(i).parse().unwrap(),
            "--frames" => a.frames = next(i).parse().unwrap(),
            "--off" => a.off = next(i).split(',').map(str::to_owned).collect(),
            "--headless" => {
                a.headless = true;
                i += 1;
                continue;
            }
            "--naive-trees" => {
                a.naive_trees = true;
                i += 1;
                continue;
            }
            f => panic!("unknown argument {f}"),
        }
        i += 2;
    }
    a
}

// ------------------------------------------------------------------ world

#[derive(Resource, Clone)]
struct Land {
    road: Arc<scene::Road>,
    land: Arc<scene::Land>,
}

/// Placed things, used once at startup.
#[derive(Resource, Default)]
struct Things {
    trees: Vec<scene::Thing>,
    walls: Vec<scene::Thing>,
}

fn v3(v: glam::Vec3) -> Vec3 {
    Vec3::from_array(v.to_array())
}

/// What an entity is, for counting what is drawn.
#[derive(Component, Clone, Copy, PartialEq)]
enum Part {
    /// A tree at this level of detail (0 full, 1 lighter, 2 card): counted once per tree.
    Tree(u8),
    /// Leaves of a full or lighter tree: not counted again.
    Leaves,
    /// One cell's merged cards for this many trees.
    Cards(u32),
    Wall,
}

#[derive(Component)]
struct GrassChunk(u32);

#[derive(Component)]
struct Rider;

// ------------------------------------------------------------------ wind material

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
struct Wind {
    /// x strength, y mode (0 tree, 1 grass). Time comes from Bevy's globals:
    /// writing it here each frame cost ~7 ms of CPU (every material change
    /// re-prepares the material).
    #[uniform(100)]
    params: Vec4,
}

const WIND_SHADER: Handle<Shader> = uuid_handle!("6c1f3e1a-58f4-4c55-9a43-2f4b1b7f0a11");

impl MaterialExtension for Wind {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(WIND_SHADER)
    }
    fn prepass_vertex_shader() -> ShaderRef {
        ShaderRef::Handle(WIND_SHADER)
    }
    fn deferred_vertex_shader() -> ShaderRef {
        ShaderRef::Handle(WIND_SHADER)
    }
}

type WindMat = ExtendedMaterial<StandardMaterial, Wind>;

#[derive(Resource)]
struct Mats {
    grass: Handle<WindMat>,
}

// ------------------------------------------------------------------ main

fn main() {
    let args = parse();
    let t = Instant::now();
    let road = scene::Road::new();
    let land = scene::Land::new(&road);
    let trees = if args.on("trees") {
        scene::place_trees(&land, 1000.0)
    } else {
        Vec::new()
    };
    let walls = scene::place_walls(&land, &road);
    eprintln!(
        "world built in {:.2} s: road {:.0} m, {} trees, {} wall pieces",
        t.elapsed().as_secs_f32(),
        road.len(),
        trees.len(),
        walls.len()
    );

    let headless = args.shot.is_some() || args.headless;
    let (w, h) = args.size;
    let window = (!headless).then(|| Window {
        title: "bevy road".into(),
        resolution: WindowResolution::new(w, h).with_scale_factor_override(1.0),
        present_mode: if args.bench.is_some() {
            PresentMode::AutoNoVsync
        } else {
            PresentMode::AutoVsync
        },
        // The benchmark window fills the screen, so no frame around it.
        decorations: args.bench.is_none(),
        position: if args.bench.is_some() {
            WindowPosition::At(IVec2::ZERO)
        } else {
            WindowPosition::Automatic
        },
        ..default()
    });
    let plugins = DefaultPlugins
        .set(WindowPlugin {
            primary_window: window,
            exit_condition: if headless {
                ExitCondition::DontExit
            } else {
                ExitCondition::OnPrimaryClosed
            },
            ..default()
        })
        .set(RenderPlugin {
            // Shots and benchmarks: compile every pipeline before drawing,
            // so nothing pops in late.
            synchronous_pipeline_compilation: args.bench.is_some() || args.shot.is_some(),
            ..default()
        });
    let plugins = if headless {
        plugins.disable::<WinitPlugin>()
    } else {
        plugins
    };

    let mut app = App::new();
    app.add_plugins(plugins)
        .add_plugins(RenderDiagnosticsPlugin)
        .add_plugins(MaterialPlugin::<WindMat>::default());
    // Bevy's embedded_asset! path did not resolve on Windows here: put the
    // shader in under a fixed handle instead.
    let _ = app.world_mut().resource_mut::<Assets<Shader>>().insert(
        &WIND_SHADER,
        Shader::from_wesl(include_str!("wind.wesl"), "bevy_road/wind.wesl"),
    );
    app.insert_resource(DefaultOpaqueRendererMethod::deferred())
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(GlobalAmbientLight::NONE)
        .insert_resource(DirectionalLightShadowMap { size: 2048 })
        .insert_resource(Land {
            road: Arc::new(road),
            land: Arc::new(land),
        })
        .insert_resource(Things { trees, walls })
        .insert_resource(args.clone())
        .init_resource::<Ride>()
        .init_resource::<Grass>()
        .init_resource::<Stats>()
        .add_systems(Startup, setup)
        .add_systems(Update, (ride, grass_stream, tree_stream).chain())
        .add_systems(
            PostUpdate,
            (count_visible, stats)
                .chain()
                .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        );

    if headless {
        app.finish();
        app.cleanup();
        loop {
            app.update();
            if app.should_exit().is_some() {
                break;
            }
            // Wait for the frame on the graphics card, as presenting would.
            let _ = app
                .world()
                .resource::<RenderDevice>()
                .wgpu_device()
                .poll(PollType::Wait {
                    submission_index: None,
                    timeout: None,
                });
        }
    } else {
        app.run();
    }
}

// ------------------------------------------------------------------ textures

const TEX: u32 = assets::TEX;

fn image(m: &assets::Mipped, format: TextureFormat, clamp: bool, f: impl Fn(&mut [u8])) -> Image {
    let mut data = Vec::new();
    for l in &m.levels {
        let mut l = l.clone();
        f(&mut l);
        data.extend_from_slice(&l);
    }
    let mut img = Image::new_uninit(
        Extent3d {
            width: TEX,
            height: TEX,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = m.levels.len() as u32;
    let mode = if clamp {
        ImageAddressMode::ClampToEdge
    } else {
        ImageAddressMode::Repeat
    };
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    img
}

/// Albedo, normal and metal-rough images for one texture layer.
struct Layer {
    albedo: Handle<Image>,
    normal: Handle<Image>,
    mr: Handle<Image>,
}

fn layers(dir: &std::path::Path, images: &mut Assets<Image>) -> Vec<Layer> {
    let t = Instant::now();
    let (albedo, nrm) = assets::load_textures(dir);
    let out = albedo
        .iter()
        .zip(&nrm)
        .enumerate()
        .map(|(i, (a, n))| {
            let clamp = i >= 5;
            Layer {
                albedo: images.add(image(a, TextureFormat::Rgba8UnormSrgb, clamp, |_| {})),
                normal: images.add(image(n, TextureFormat::Rgba8Unorm, clamp, |l| {
                    for p in l.chunks_mut(4) {
                        p[3] = 255;
                    }
                })),
                // Bevy reads roughness from green and metalness from blue.
                mr: images.add(image(n, TextureFormat::Rgba8Unorm, clamp, |l| {
                    for p in l.chunks_mut(4) {
                        let r = p[3];
                        p.copy_from_slice(&[0, r, 0, 255]);
                    }
                })),
            }
        })
        .collect();
    eprintln!("textures in {:.2} s", t.elapsed().as_secs_f32());
    out
}

// ------------------------------------------------------------------ meshes

fn new_mesh() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Splits one art mesh into one Bevy mesh per material word. Walls and bark
/// get UVs projected along the normal's main axis (`project` metres a tile).
fn split(m: &assets::Mesh, project: Option<f32>) -> Vec<(u32, Mesh)> {
    let mut by_mat: Vec<(u32, Vec<u32>)> = Vec::new();
    for tri in m.indices.chunks(3) {
        let mat = m.vertices[tri[0] as usize].mat;
        match by_mat.iter_mut().find(|(k, _)| *k == mat) {
            Some((_, v)) => v.extend_from_slice(tri),
            None => by_mat.push((mat, tri.to_vec())),
        }
    }
    by_mat
        .into_iter()
        .map(|(mat, idx)| {
            let mut remap = HashMap::new();
            let (mut pos, mut nor, mut uv, mut out) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for i in idx {
                let j = *remap.entry(i).or_insert_with(|| {
                    let v = &m.vertices[i as usize];
                    pos.push(v.pos);
                    nor.push(v.normal);
                    // The wall art has no UVs and every bark UV is (0, 1):
                    // project those textures along the normal's main axis.
                    let project = project.filter(|_| m.vertices[i as usize].mat & 0xff != 4);
                    uv.push(if let Some(tile) = project {
                        let n = v.normal.map(f32::abs);
                        let s = 1.0 / tile;
                        if n[0] >= n[1] && n[0] >= n[2] {
                            [v.pos[2] * s, v.pos[1] * s]
                        } else if n[1] >= n[2] {
                            [v.pos[0] * s, v.pos[2] * s]
                        } else {
                            [v.pos[0] * s, v.pos[1] * s]
                        }
                    } else {
                        v.uv
                    });
                    pos.len() as u32 - 1
                });
                out.push(j);
            }
            let mesh = new_mesh()
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
                .with_inserted_indices(Indices::U32(out));
            (mat, mesh)
        })
        .collect()
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One square of land: `n` x `n` quads of `step` metres from (x0, z0), with
/// a skirt hanging down round the edge to hide cracks against coarser land.
fn terrain_chunk(land: &scene::Land, x0: f32, z0: f32, n: usize, step: f32) -> Mesh {
    let mut pos = Vec::new();
    let mut nor = Vec::new();
    let mut uv = Vec::new();
    let mut tan = Vec::new();
    let mut col = Vec::new();
    let e = step.max(1.0);
    for k in 0..=n {
        for i in 0..=n {
            let x = x0 + i as f32 * step;
            let z = z0 + k as f32 * step;
            let h = land.height(x, z);
            let dx = land.height(x + e, z) - land.height(x - e, z);
            let dz = land.height(x, z + e) - land.height(x, z - e);
            let nm = Vec3::new(-dx, 2.0 * e, -dz).normalize();
            let t = Vec3::new(2.0 * e, dx, 0.0).normalize();
            pos.push([i as f32 * step, h, k as f32 * step]);
            nor.push(nm.to_array());
            tan.push([t.x, t.y, t.z, -1.0]);
            uv.push([x, z]);
            // Tint the grass texture by the land's masks: dark under
            // woods, straw where it is dry, grey rock on steep ground.
            let m = land.mask(x, z);
            let forest = m[1] as f32 / 255.0;
            let dry = m[2] as f32 / 255.0;
            let rock = smoothstep(0.55, 0.8, 1.0 - nm.y) + smoothstep(700.0, 1100.0, h);
            let mut c = Vec3::ONE;
            c = c.lerp(Vec3::new(0.72, 0.8, 0.62), forest * 0.8);
            c = c.lerp(Vec3::new(1.35, 1.1, 0.62), dry * 0.55);
            c = c.lerp(Vec3::new(1.15, 1.05, 1.25), rock.min(1.0) * 0.9);
            col.push([c.x, c.y, c.z, 1.0]);
        }
    }
    let row = n as u32 + 1;
    let mut idx = Vec::new();
    for k in 0..n as u32 {
        for i in 0..n as u32 {
            let a = k * row + i;
            idx.extend_from_slice(&[a, a + row, a + 1, a + 1, a + row, a + row + 1]);
        }
    }
    // Skirt: copy each edge vertex 4 m lower and join it to the edge.
    let edges: [Vec<u32>; 4] = [
        (0..row).collect(),
        (0..row).map(|i| n as u32 * row + i).rev().collect(),
        (0..row).map(|k| k * row).rev().collect(),
        (0..row).map(|k| k * row + n as u32).collect(),
    ];
    let drop = 4.0 + step * 0.25;
    for e in edges {
        let base = pos.len() as u32;
        for &v in &e {
            let mut p = pos[v as usize];
            p[1] -= drop;
            pos.push(p);
            nor.push(nor[v as usize]);
            tan.push(tan[v as usize]);
            uv.push(uv[v as usize]);
            col.push(col[v as usize]);
        }
        for j in 0..e.len() as u32 - 1 {
            let (a, b) = (e[j as usize], e[j as usize + 1]);
            let (c, d) = (base + j, base + j + 1);
            // Both windings: the skirt is seen from whichever side is out.
            idx.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
        }
    }
    new_mesh()
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tan)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

fn road_mesh(road: &scene::Road) -> Mesh {
    let (v, mut idx) = scene::road_mesh(road);
    // The shared mesh winds clockwise seen from above: turn it to face up.
    for t in idx.chunks_mut(3) {
        t.swap(1, 2);
    }
    let mut m = new_mesh()
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            v.iter().map(|v| v.pos).collect::<Vec<_>>(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            v.iter().map(|v| v.uv).collect::<Vec<_>>(),
        )
        .with_inserted_indices(Indices::U32(idx));
    m.compute_smooth_normals();
    m.generate_tangents().expect("road tangents");
    m
}

// ------------------------------------------------------------------ setup

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    args: Res<Args>,
    world: Res<Land>,
    mut things: ResMut<Things>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut wind_mats: ResMut<Assets<WindMat>>,
    mut images: ResMut<Assets<Image>>,
    mut media: ResMut<Assets<ScatteringMedium>>,
) {
    let t0 = Instant::now();
    let land = &world.land;
    let road = &world.road;
    let tex = layers(&args.art, &mut images);
    let pbr = |l: &Layer, tile: f32| StandardMaterial {
        base_color_texture: Some(l.albedo.clone()),
        normal_map_texture: Some(l.normal.clone()),
        metallic_roughness_texture: Some(l.mr.clone()),
        perceptual_roughness: 1.0,
        metallic: 0.0,
        uv_transform: Affine2::from_scale(Vec2::splat(1.0 / tile)),
        ..default()
    };

    // Land: near 2 km square at 2 m in 64 m chunks, far 16 km square at
    // 32 m in 1 km chunks, leaving out the far chunks under the near square.
    let ground = std_mats.add(pbr(&tex[0], 3.0));
    let mut tris = 0usize;
    let half = scene::NEAR_SIZE * 0.5;
    let mut chunks = Vec::new();
    for cz in 0..32 {
        for cx in 0..32 {
            chunks.push((-half + cx as f32 * 64.0, -half + cz as f32 * 64.0, 32, 2.0));
        }
    }
    let fhalf = scene::FAR_SIZE * 0.5;
    for cz in 0..16 {
        for cx in 0..16 {
            let (x0, z0) = (-fhalf + cx as f32 * 1024.0, -fhalf + cz as f32 * 1024.0);
            if x0 >= -half && x0 < half && z0 >= -half && z0 < half {
                continue;
            }
            chunks.push((x0, z0, 32, 32.0));
        }
    }
    // Build the chunks on all cores.
    let built: Vec<Mesh> = std::thread::scope(|s| {
        let per = chunks.len().div_ceil(16);
        let hs: Vec<_> = chunks
            .chunks(per)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|&(x, z, n, st)| terrain_chunk(land, x, z, n, st))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    for ((x0, z0, _, _), m) in chunks.iter().zip(built) {
        tris += m.indices().map_or(0, |i| i.len() / 3);
        commands.spawn((
            Mesh3d(meshes.add(m)),
            MeshMaterial3d(ground.clone()),
            Transform::from_xyz(*x0, 0.0, *z0),
        ));
    }
    eprintln!("land: {} chunks, {} triangles", chunks.len(), tris);

    // Road.
    // The asphalt photo is pale: darken it to fresh tarseal.
    let asphalt = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.5, 0.5, 0.52),
        ..pbr(&tex[2], 4.0)
    });
    commands.spawn((Mesh3d(meshes.add(road_mesh(road))), MeshMaterial3d(asphalt)));

    // Trees and walls: every level of detail is its own entity with a
    // visibility range, so Bevy fades between them and batches the rest.
    let art = assets::load_meshes(&args.art);
    let strength = if args.on("wind") { 1.0 } else { 0.0 };
    let wind = |base: StandardMaterial, mode: f32| ExtendedMaterial {
        base,
        extension: Wind {
            params: Vec4::new(strength, mode, 0.0, 0.0),
        },
    };
    // The bark tint the wgpu spike uses (the glb's baseColorFactor, darkened).
    let bark = wind_mats.add(wind(
        StandardMaterial {
            base_color: Color::linear_rgb(0.5, 0.46, 0.42),
            ..pbr(&tex[3], 1.0)
        },
        0.0,
    ));
    let leaf_base = |l: &Layer| StandardMaterial {
        base_color_texture: Some(l.albedo.clone()),
        alpha_mode: AlphaMode::Mask(0.5),
        double_sided: true,
        cull_mode: None,
        perceptual_roughness: 0.75,
        reflectance: 0.35,
        ..default()
    };
    let leaves = wind_mats.add(wind(leaf_base(&tex[4]), 0.0));
    let cards: Vec<_> = (0..3)
        .map(|t| wind_mats.add(wind(leaf_base(&tex[5 + t]), 0.0)))
        .collect();
    let rock = std_mats.add(pbr(&tex[1], 1.0));

    let range = |a: f32, b: f32, fade_in: f32, fade_out: f32| VisibilityRange {
        start_margin: (a - fade_in)..(a + fade_in),
        end_margin: (b - fade_out)..(b + fade_out),
        use_aabb: false,
    };
    // The wgpu spike's High preset: full trees to 45 m, lighter to 250 m, cards to 3.5 km.
    let tree_ranges = [
        range(0.0, 45.0, 0.0, 3.0),
        range(45.0, 250.0, 3.0, 10.0),
        range(250.0, 3500.0, 10.0, 100.0),
    ];
    let wall_ranges = [
        range(0.0, 40.0, 0.0, 3.0),
        range(40.0, 150.0, 3.0, 8.0),
        range(150.0, 1500.0, 8.0, 50.0),
    ];

    let mut tree_meshes: Vec<Parts> = Vec::new();
    for t in 0..3 {
        for lod in 0..3 {
            let mut parts = Vec::new();
            for (mat, mut m) in split(&art[t * 3 + lod], if lod < 2 { Some(0.8) } else { None }) {
                let layer = mat & 0xff;
                let (mh, part) = match layer {
                    3 => {
                        m.generate_tangents().expect("bark tangents");
                        (bark.clone(), Part::Tree(lod as u8))
                    }
                    4 => (leaves.clone(), Part::Leaves),
                    _ => (cards[t].clone(), Part::Tree(2)),
                };
                parts.push((meshes.add(m), mh, part));
            }
            tree_meshes.push(parts);
        }
    }
    let things = std::mem::take(&mut *things);
    let n_trees = things.trees.len();
    if args.naive_trees {
        // Every tree, every level of detail, its own entity (175k entities).
        for (t, parts) in tree_meshes.iter().enumerate() {
            let (species, lod) = (t / 3, t % 3);
            for (mesh, mat, part) in parts {
                let batch: Vec<_> = things
                    .trees
                    .iter()
                    .filter(|th| th.kind as usize == species)
                    .map(|th| {
                        (
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(mat.clone()),
                            tree_transform(th),
                            tree_ranges[lod].clone(),
                            *part,
                        )
                    })
                    .collect();
                commands.spawn_batch(batch);
            }
        }
    } else {
        // Cards: merged into one mesh per 64 m cell and species, faded in
        // past 250 m by the cell's centre.
        let mut cells: HashMap<(i32, i32), Vec<scene::Thing>> = HashMap::new();
        for th in &things.trees {
            cells
                .entry((
                    (th.pos[0] / CELL).floor() as i32,
                    (th.pos[2] / CELL).floor() as i32,
                ))
                .or_default()
                .push(*th);
        }
        let still = |l: &Layer| ExtendedMaterial {
            base: leaf_base(l),
            extension: Wind {
                params: Vec4::new(0.0, 0.0, 0.0, 0.0),
            },
        };
        let card_mats: Vec<_> = (0..3).map(|t| wind_mats.add(still(&tex[5 + t]))).collect();
        let mut card_entities = 0;
        for (&(ci, ck), list) in &cells {
            let mean_y = list.iter().map(|t| t.pos[1]).sum::<f32>() / list.len() as f32;
            let centre = Vec3::new((ci as f32 + 0.5) * CELL, mean_y, (ck as f32 + 0.5) * CELL);
            for (species, mat) in card_mats.iter().enumerate() {
                let card = &art[species * 3 + 2];
                let (mut pos, mut nor, mut uv, mut idx) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let mut n = 0;
                for th in list.iter().filter(|t| t.kind as usize == species) {
                    let tx = tree_transform(th);
                    let base = pos.len() as u32;
                    for v in &card.vertices {
                        pos.push((tx.transform_point(Vec3::from_array(v.pos)) - centre).to_array());
                        nor.push((tx.rotation * Vec3::from_array(v.normal)).to_array());
                        uv.push(v.uv);
                    }
                    idx.extend(card.indices.iter().map(|i| i + base));
                    n += 1;
                }
                if n == 0 {
                    continue;
                }
                let mesh = new_mesh()
                    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
                    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
                    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
                    .with_inserted_indices(Indices::U32(idx));
                commands.spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(centre),
                    tree_ranges[2].clone(),
                    Part::Cards(n),
                ));
                card_entities += 1;
            }
        }
        // Full and lighter trees: spawned per cell as the rider comes
        // within reach (see tree_stream), each its own entity.
        let parts = |lod: usize| {
            (0..3)
                .map(|t| tree_meshes[t * 3 + lod].clone())
                .collect::<Vec<_>>()
        };
        commands.insert_resource(NearTrees {
            cells: cells.into_iter().collect(),
            lod: [parts(0), parts(1)],
            spawned: HashMap::new(),
        });
        eprintln!(
            "cards: {} merged meshes in {} cells",
            card_entities,
            ((scene::NEAR_SIZE / CELL) as i32).pow(2)
        );
    }
    let mut wall_meshes = Vec::new();
    for lod in 0..3 {
        for (_, mut m) in split(&art[9 + lod], Some(1.4)) {
            m.generate_tangents().expect("wall tangents");
            wall_meshes.push((meshes.add(m), lod));
        }
    }
    for (mesh, lod) in &wall_meshes {
        let batch: Vec<_> = things
            .walls
            .iter()
            .map(|th| {
                (
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(rock.clone()),
                    Transform::from_translation(Vec3::from_array(th.pos))
                        .with_rotation(Quat::from_rotation_y(th.yaw)),
                    wall_ranges[*lod].clone(),
                    Part::Wall,
                )
            })
            .collect();
        commands.spawn_batch(batch);
    }
    eprintln!(
        "{} trees x {} parts, {} wall pieces",
        n_trees,
        tree_meshes.iter().map(Vec::len).sum::<usize>(),
        things.walls.len()
    );

    // Grass: blades coloured per vertex, swaying with the trees.
    let grass = wind_mats.add(wind(
        StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.8,
            reflectance: 0.3,
            cull_mode: None,
            ..default()
        },
        1.0,
    ));
    commands.insert_resource(Mats { grass });

    // Sun 14 degrees up, 14 degrees left of the road's heading at 250 m.
    let (_, tan0, _) = road.at(250.0);
    let base = (-tan0.z).atan2(tan0.x);
    let az = base - 14f32.to_radians();
    let el = 14f32.to_radians();
    let to_sun = Vec3::new(az.cos() * el.cos(), el.sin(), -az.sin() * el.cos());
    let mut sun = commands.spawn((
        DirectionalLight {
            illuminance: if args.on("atmosphere") {
                lux::RAW_SUNLIGHT
            } else {
                lux::AMBIENT_DAYLIGHT
            },
            shadow_maps_enabled: args.on("shadows"),
            ..default()
        },
        Transform::IDENTITY.looking_to(-to_sun, Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            minimum_distance: 0.1,
            maximum_distance: 550.0,
            first_cascade_far_bound: 24.0,
            overlap_proportion: 0.2,
        }
        .build(),
        SunDisk::EARTH,
    ));
    if args.on("volumetric") {
        sun.insert(VolumetricLight);
    }

    if args.on("atmosphere") {
        commands.spawn(Atmosphere::earth(
            media.add(ScatteringMedium::earth(256, 256)),
        ));
    }

    // The camera.
    let (eye, look) = scene::camera_at(road, args.at, args.lane);
    let cam_id = commands
        .spawn((
            Camera3d::default(),
            Projection::Perspective(PerspectiveProjection {
                fov: 62f32.to_radians(),
                near: 0.1,
                far: 30000.0,
                ..default()
            }),
            Transform::from_translation(v3(eye)).looking_at(v3(look), Vec3::Y),
            Hdr,
            Msaa::Off,
            Tonemapping::AcesFitted,
            Exposure { ev100: 13.2 },
            // The world draws deferred, so the camera needs these whether or
            // not SSR (which also requires them) is on; without them Bevy
            // panics in its prepass queue.
            (DepthPrepass, DeferredPrepass),
            Rider,
        ))
        .id();
    let mut cam = commands.entity(cam_id);
    if args.on("bloom") {
        cam.insert(Bloom::NATURAL);
    }
    if args.on("taa") {
        cam.insert(TemporalAntiAliasing::default());
    }
    if args.on("ssao") {
        cam.insert(ScreenSpaceAmbientOcclusion::default());
    }
    if args.on("ssr") {
        cam.insert(ScreenSpaceReflections::default());
    }
    if args.on("atmosphere") {
        cam.insert((
            AtmosphereSettings::default(),
            AtmosphereEnvironmentMapLight::default(),
        ));
    } else {
        cam.insert(AmbientLight {
            brightness: 2000.0,
            ..default()
        });
    }
    if args.on("fog") {
        // A little golden-hour haze on top of the atmosphere's own.
        cam.insert(DistanceFog {
            color: Color::srgba(0.62, 0.6, 0.55, 1.0),
            directional_light_color: Color::srgba(1.0, 0.8, 0.5, 0.5),
            directional_light_exponent: 20.0,
            falloff: FogFalloff::from_visibility_colors(
                20000.0,
                Color::srgb(0.35, 0.4, 0.5),
                Color::srgb(0.8, 0.8, 0.8),
            ),
        });
    }
    if args.on("volumetric") {
        cam.insert(VolumetricFog {
            ambient_intensity: 0.0,
            jitter: 0.5,
            step_count: 64,
            ..default()
        });
    }
    if args.shot.is_some() || args.headless {
        let target = images.add({
            let mut i = Image::new_target_texture(
                args.size.0,
                args.size.1,
                TextureFormat::Rgba8UnormSrgb,
                None,
            );
            i.asset_usage = RenderAssetUsages::RENDER_WORLD;
            i
        });
        cam.insert(RenderTarget::from(target.clone()));
        commands.insert_resource(Target(target));
    }
    if args.on("volumetric") {
        // A box of thin air round the rider for the light shafts.
        commands.spawn((
            FogVolume {
                density_factor: 0.0025,
                scattering_asymmetry: 0.75,
                ..default()
            },
            Transform::from_translation(v3(eye)).with_scale(Vec3::new(400.0, 80.0, 400.0)),
        ));
    }
    eprintln!("scene set up in {:.2} s", t0.elapsed().as_secs_f32());
}

#[derive(Resource)]
struct Target(Handle<Image>);

/// Tree cells are this many metres square.
const CELL: f32 = 64.0;

fn tree_transform(th: &scene::Thing) -> Transform {
    Transform::from_translation(Vec3::from_array(th.pos))
        .with_rotation(Quat::from_rotation_y(th.yaw))
        .with_scale(Vec3::splat(th.scale))
}

type Parts = Vec<(Handle<Mesh>, Handle<WindMat>, Part)>;

#[derive(Resource)]
struct NearTrees {
    cells: HashMap<(i32, i32), Vec<scene::Thing>>,
    /// Per level (full, lighter), per species: its meshes and materials.
    lod: [Vec<Parts>; 2],
    spawned: HashMap<(i32, i32), Vec<Entity>>,
}

/// Spawns the full and lighter trees of every cell within 265 m (the
/// lighter trees reach 250 m, where the cell's cards take over) and
/// despawns them past 290 m.
fn tree_stream(
    mut commands: Commands,
    near: Option<ResMut<NearTrees>>,
    cam: Single<&Transform, With<Rider>>,
) {
    let Some(mut near) = near else { return };
    let near = &mut *near;
    let c = cam.translation.xz();
    let (r_in, r_out) = (265.0, 290.0);
    let centre = |(i, k): (i32, i32)| Vec2::new((i as f32 + 0.5) * CELL, (k as f32 + 0.5) * CELL);
    let (i0, i1) = (
        ((c.x - r_in) / CELL).floor() as i32,
        ((c.x + r_in) / CELL).floor() as i32,
    );
    let (k0, k1) = (
        ((c.y - r_in) / CELL).floor() as i32,
        ((c.y + r_in) / CELL).floor() as i32,
    );
    let lighter = VisibilityRange {
        start_margin: 42.0..48.0,
        end_margin: 1e6..1e6,
        use_aabb: false,
    };
    let full = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: 42.0..48.0,
        use_aabb: false,
    };
    for k in k0..=k1 {
        for i in i0..=i1 {
            let key = (i, k);
            if centre(key).distance(c) > r_in || near.spawned.contains_key(&key) {
                continue;
            }
            let mut ents = Vec::new();
            for th in near.cells.get(&key).map(Vec::as_slice).unwrap_or(&[]) {
                let tx = tree_transform(th);
                for (lod, range) in [(0, &full), (1, &lighter)] {
                    for (mesh, mat, part) in &near.lod[lod][th.kind as usize] {
                        ents.push(
                            commands
                                .spawn((
                                    Mesh3d(mesh.clone()),
                                    MeshMaterial3d(mat.clone()),
                                    tx,
                                    range.clone(),
                                    *part,
                                ))
                                .id(),
                        );
                    }
                }
            }
            near.spawned.insert(key, ents);
        }
    }
    near.spawned.retain(|&key, ents| {
        if centre(key).distance(c) > r_out {
            for e in ents.drain(..) {
                commands.entity(e).despawn();
            }
            return false;
        }
        true
    });
}

// ------------------------------------------------------------------ riding

#[derive(Resource, Default)]
struct Ride {
    s: Option<f32>,
}

fn ride(
    mut st: ResMut<Ride>,
    args: Res<Args>,
    world: Res<Land>,
    time: Res<Time>,
    mut cam: Single<&mut Transform, With<Rider>>,
    mut fog: Query<&mut Transform, (With<FogVolume>, Without<Rider>)>,
) {
    let s = st.s.get_or_insert(args.at);
    if args.shot.is_none() {
        // Benchmarks move a fixed step a frame, as the wgpu spike does.
        let dt = if args.bench.is_some() {
            1.0 / 60.0
        } else {
            time.delta_secs().min(0.1)
        };
        *s += dt * args.speed;
        if *s > world.road.len() - 60.0 {
            *s = 30.0;
        }
    }
    let (eye, look) = scene::camera_at(&world.road, *s, args.lane);
    **cam = Transform::from_translation(v3(eye)).looking_at(v3(look), Vec3::Y);
    for mut f in &mut fog {
        f.translation = v3(eye) + Vec3::Y * 25.0;
    }
}

// ------------------------------------------------------------------ grass

/// Grass in chunks round the rider, built off the main thread as they come
/// into reach: 8 m chunks of full blades to 45 m, then 16 m chunks of fewer,
/// wider blades to 150 m (the wgpu spike's High preset reach).
const TIERS: [(f32, f32); 2] = [(8.0, 48.0), (16.0, 152.0)];

enum Slot {
    Pending(Task<Option<(Mesh, u32)>>),
    Ready(Entity),
    Empty,
}

#[derive(Resource, Default)]
struct Grass {
    chunks: HashMap<(i32, i32, u8), Slot>,
    first: bool,
}

fn hash(x: f32, z: f32, k: u32) -> f32 {
    let mut h = (x.to_bits()).wrapping_mul(0x8da6_b343)
        ^ (z.to_bits()).wrapping_mul(0xd816_3841)
        ^ k.wrapping_mul(0x9e37_79b9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn grass_chunk(land: &scene::Land, x0: f32, z0: f32, tier: u8) -> Option<(Mesh, u32)> {
    let (cs, _) = TIERS[tier as usize];
    // Full: 8 x 8 candidates a square metre, as in the wgpu spike. Far: a sixth.
    let cell = if tier == 0 {
        0.125
    } else {
        0.125 * 6f32.sqrt()
    };
    let widen = if tier == 0 { 1.0 } else { 2.4 };
    let n = (cs / cell).round() as i32;
    let (mut pos, mut nor, mut uv, mut col, mut idx) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut blades = 0u32;
    for k in 0..n {
        for i in 0..n {
            let gx = x0 + (i as f32 + 0.5) * cell;
            let gz = z0 + (k as f32 + 0.5) * cell;
            let x = gx + (hash(gx, gz, 1) - 0.5) * cell;
            let z = gz + (hash(gx, gz, 2) - 0.5) * cell;
            let m = land.mask(x, z);
            let road_d = m[0] as f32 / 255.0 * 64.0;
            let keep = (1.0 - 0.55 * m[1] as f32 / 255.0) * smoothstep(4.35, 4.8, road_d);
            if hash(gx, gz, 3) >= keep {
                continue;
            }
            let p = glam::Vec2::new(x, z);
            let tall = smoothstep(0.35, 0.75, scene::fbm(p * 0.09, 3));
            let mut height = (0.3 + 0.65 * tall) * (0.55 + 0.45 * hash(gx, gz, 4));
            height *= 0.55 + 0.45 * smoothstep(4.0, 6.5, road_d);
            let width = (0.03 * widen * (0.7 + 0.6 * hash(gx, gz, 5))).min(0.098);
            let yaw = hash(gx, gz, 6) * std::f32::consts::TAU;
            let lean = hash(gx, gz, 7);
            let dry = (m[2] as f32 / 255.0 * 0.9 + hash(gx, gz, 8) * 0.35 - 0.15).clamp(0.0, 1.0);
            let h = land.height(x, z) - 0.02;
            let facing = Vec3::new(yaw.cos(), 0.0, yaw.sin());
            let side = Vec3::new(-facing.z, 0.0, facing.x);
            let bend = facing * lean * 0.35 * height;
            let green = Vec3::new(0.09, 0.2, 0.025).lerp(Vec3::new(0.36, 0.3, 0.1), dry);
            let root = Vec3::new(x - x0, h, z - z0);
            // A field of blades reads as a surface: lean the normals up.
            let normal = (Vec3::Y * 1.6 + facing * 0.4).normalize().to_array();
            let base = pos.len() as u32;
            let mut put = |t: f32, s: f32| {
                let q = root
                    + Vec3::Y * height * t
                    + bend * t * t
                    + side * s * width * 0.5 * (1.0 - t).powf(0.6);
                pos.push(q.to_array());
                nor.push(normal);
                uv.push([0.0, t]);
                let c = green * (0.35 + 0.75 * t);
                col.push([c.x, c.y, c.z, 1.0]);
            };
            if tier == 0 {
                put(0.0, -1.0);
                put(0.0, 1.0);
                put(0.5, -1.0);
                put(0.5, 1.0);
                put(1.0, 0.0);
                idx.extend_from_slice(&[
                    base,
                    base + 1,
                    base + 2,
                    base + 2,
                    base + 1,
                    base + 3,
                    base + 2,
                    base + 3,
                    base + 4,
                ]);
            } else {
                put(0.0, -1.0);
                put(0.0, 1.0);
                put(1.0, 0.0);
                idx.extend_from_slice(&[base, base + 1, base + 2]);
            }
            blades += 1;
        }
    }
    if blades == 0 {
        return None;
    }
    let mesh = new_mesh()
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx));
    Some((mesh, blades))
}

#[allow(clippy::too_many_arguments)]
fn grass_stream(
    mut commands: Commands,
    mut grass: ResMut<Grass>,
    world: Res<Land>,
    args: Res<Args>,
    mats: Res<Mats>,
    mut meshes: ResMut<Assets<Mesh>>,
    cam: Single<&Transform, With<Rider>>,
) {
    if !args.on("grass") {
        return;
    }
    let c = cam.translation;
    let pool = AsyncComputeTaskPool::get();
    let lim = scene::NEAR_SIZE * 0.5 - 1.0;
    let grass = &mut *grass;
    for (tier, &(cs, r)) in TIERS.iter().enumerate() {
        let (i0, i1) = (
            ((c.x - r) / cs).floor() as i32,
            ((c.x + r) / cs).floor() as i32,
        );
        let (k0, k1) = (
            ((c.z - r) / cs).floor() as i32,
            ((c.z + r) / cs).floor() as i32,
        );
        for k in k0..=k1 {
            for i in i0..=i1 {
                let (x0, z0) = (i as f32 * cs, k as f32 * cs);
                let centre = Vec2::new(x0 + cs * 0.5, z0 + cs * 0.5);
                if centre.distance(c.xz()) - cs * 0.71 > r
                    || x0 < -lim
                    || z0 < -lim
                    || x0 + cs > lim
                    || z0 + cs > lim
                {
                    continue;
                }
                let key = (i, k, tier as u8);
                grass.chunks.entry(key).or_insert_with(|| {
                    let land = world.land.clone();
                    Slot::Pending(pool.spawn(async move { grass_chunk(&land, x0, z0, tier as u8) }))
                });
            }
        }
    }
    // Wait for the first ring so shots and benchmarks start with grass.
    let wait = !grass.first;
    grass.first = true;
    grass.chunks.retain(|&(i, k, tier), slot| {
        let (cs, r) = TIERS[tier as usize];
        let centre = Vec2::new((i as f32 + 0.5) * cs, (k as f32 + 0.5) * cs);
        let gone = centre.distance(c.xz()) - cs * 0.71 > r + cs * 1.5;
        if let Slot::Pending(task) = slot {
            let done = if wait {
                Some(block_on(&mut *task))
            } else {
                check_ready(task)
            };
            if let Some(res) = done {
                *slot = match res {
                    Some((mesh, blades)) => {
                        let tx = Transform::from_xyz(i as f32 * cs, 0.0, k as f32 * cs);
                        let (a, b) = (TIERS[0].1 - 5.0, TIERS[0].1 + 1.0);
                        let range = if tier == 0 {
                            VisibilityRange {
                                start_margin: 0.0..0.0,
                                end_margin: a..b,
                                use_aabb: true,
                            }
                        } else {
                            VisibilityRange {
                                start_margin: a..b,
                                end_margin: (r - 12.0)..r,
                                use_aabb: true,
                            }
                        };
                        let mut e = commands.spawn((
                            Mesh3d(meshes.add(mesh)),
                            MeshMaterial3d(mats.grass.clone()),
                            tx,
                            range,
                            GrassChunk(blades),
                        ));
                        if tier == 1 {
                            e.insert(NotShadowCaster);
                        }
                        Slot::Ready(e.id())
                    }
                    None => Slot::Empty,
                };
            }
        }
        if gone {
            if let Slot::Ready(e) = slot {
                commands.entity(*e).despawn();
            }
            return false;
        }
        true
    });
}

// ------------------------------------------------------------------ counting and timing

#[derive(Resource, Default)]
struct Stats {
    frame: u32,
    last: Option<Instant>,
    start: Option<Instant>,
    frame_ms: Vec<f64>,
    gpu: HashMap<String, (f64, u32)>,
    blades: Vec<u64>,
    trees: Vec<[u64; 4]>,
    shot_taken: bool,
    shot_done: Option<u32>,
}

#[derive(Resource, Default)]
struct Visible {
    blades: u64,
    /// Trees drawn at each level (full, lighter, card) and wall pieces.
    trees: [u64; 4],
}

fn count_visible(
    mut commands: Commands,
    st: Res<Stats>,
    args: Res<Args>,
    parts: Query<(&ViewVisibility, &Part)>,
    grass: Query<(&ViewVisibility, &GrassChunk)>,
) {
    // Counting 175k entities costs time: in a benchmark only now and then.
    let warm = 90;
    let every = if args.bench.is_some() { 60 } else { 30 };
    if args.shot.is_none() && (st.frame < warm || !st.frame.is_multiple_of(every)) {
        return;
    }
    let mut v = Visible::default();
    for (vis, g) in &grass {
        if vis.get() {
            v.blades += g.0 as u64;
        }
    }
    for (vis, p) in &parts {
        if vis.get() {
            match p {
                Part::Tree(l) => v.trees[*l as usize] += 1,
                Part::Wall => v.trees[3] += 1,
                Part::Cards(n) => v.trees[2] += *n as u64,
                Part::Leaves => {}
            }
        }
    }
    commands.insert_resource(v);
}

#[allow(clippy::too_many_arguments)]
fn stats(
    mut commands: Commands,
    mut st: ResMut<Stats>,
    args: Res<Args>,
    diags: Res<DiagnosticsStore>,
    vis: Option<Res<Visible>>,
    target: Option<Res<Target>>,
    adapter: Option<Res<RenderAdapterInfo>>,
    mut windows: Query<&mut Window>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = Instant::now();
    let dt = st.last.map(|l| (now - l).as_secs_f64() * 1000.0);
    st.last = Some(now);
    st.frame += 1;
    let f = st.frame;
    let warm = 90;
    let gpu_now: Vec<(String, f64)> = diags
        .iter()
        .filter(|d| {
            std::env::var("BEVY_ROAD_ALL_DIAGS").is_ok()
                || d.path().as_str().ends_with("elapsed_gpu")
        })
        .filter_map(|d| d.value().map(|v| (d.path().as_str().to_owned(), v)))
        .collect();

    if let Some(path) = &args.shot {
        if f == args.frames && !st.shot_taken {
            st.shot_taken = true;
            let p = path.clone();
            commands
                .spawn(Screenshot::image(target.as_ref().unwrap().0.clone()))
                .observe(save_to_disk(p))
                .observe(|_: On<ScreenshotCaptured>, mut st: ResMut<Stats>| {
                    st.shot_done = Some(st.frame)
                });
            if let Some(v) = &vis {
                eprintln!(
                    "grass blades drawn: {}, trees drawn: {} full, {} lighter, {} cards; wall pieces {}",
                    v.blades, v.trees[0], v.trees[1], v.trees[2], v.trees[3]
                );
            }
            print_gpu(&gpu_now);
        }
        if st.shot_done.is_some_and(|d| f > d + 2) {
            exit.write(AppExit::Success);
        }
        return;
    }

    if let Some(secs) = args.bench {
        let frames = (secs * 60.0) as u32;
        if f == warm {
            st.start = Some(now);
        }
        if f > warm {
            st.frame_ms.push(dt.unwrap_or(0.0));
            for (p, v) in &gpu_now {
                let e = st.gpu.entry(p.clone()).or_default();
                e.0 += v;
                e.1 += 1;
            }
            if let Some(v) = &vis
                && f.is_multiple_of(60)
            {
                st.blades.push(v.blades);
                st.trees.push(v.trees);
            }
        }
        if f == warm + frames {
            let wall = (now - st.start.unwrap()).as_secs_f64();
            let mut ms = st.frame_ms.clone();
            ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let n = ms.len().max(1) as f64;
            let p99 = ms[((ms.len() as f64 * 0.99) as usize).min(ms.len() - 1)];
            let mut parts: Vec<_> = st
                .gpu
                .iter()
                .map(|(p, (s, c))| (p.clone(), s / *c as f64))
                .collect();
            parts.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let gpu_total: f64 = parts
                .iter()
                .filter(|(p, _)| p.matches('/').count() == 2)
                .map(|(_, v)| v)
                .sum();
            let mean_u = |v: &[u64]| v.iter().sum::<u64>() as f64 / v.len().max(1) as f64;
            let trees: Vec<f64> = (0..4)
                .map(|k| mean_u(&st.trees.iter().map(|t| t[k]).collect::<Vec<_>>()))
                .collect();
            let parts_json: Vec<String> = parts
                .iter()
                .map(|(p, v)| {
                    format!(
                        "\"{}\": {:.3}",
                        p.trim_start_matches("render/")
                            .trim_end_matches("/elapsed_gpu"),
                        v
                    )
                })
                .collect();
            println!(
                "{{\"engine\": \"bevy 0.20.1\", \"adapter\": \"{}\", \"backend\": \"{:?}\", \"mode\": \"{}\", \"trees\": \"{}\", \"off\": \"{}\", \
                 \"size\": [{}, {}], \"frames\": {}, \"fps_uncapped\": {:.1}, \"frame_ms_mean\": {:.3}, \"frame_ms_p99\": {:.3}, \
                 \"frame_ms_worst\": {:.3}, \"gpu_ms_sum_top_level\": {:.3}, \"grass_blades_visible\": {:.0}, \
                 \"trees_visible\": {{\"full\": {:.0}, \"lighter\": {:.0}, \"cards\": {:.0}, \"walls\": {:.0}}}, \"gpu_parts_ms\": {{{}}}}}",
                adapter.as_ref().map_or("?".to_owned(), |a| a.name.clone()),
                adapter.as_ref().map(|a| a.backend),
                if args.headless {
                    "headless (image target, waits for the card each frame)"
                } else {
                    "window, no vsync"
                },
                if args.naive_trees {
                    "entity per tree per part (175k)"
                } else {
                    "near trees streamed per 64 m cell, cards merged per cell"
                },
                args.off.join(","),
                args.size.0,
                args.size.1,
                frames,
                frames as f64 / wall,
                ms.iter().sum::<f64>() / n,
                p99,
                ms.last().copied().unwrap_or(0.0),
                gpu_total,
                mean_u(&st.blades),
                trees[0],
                trees[1],
                trees[2],
                trees[3],
                parts_json.join(", ")
            );
            exit.write(AppExit::Success);
        }
        return;
    }

    // Riding in a window: frame rate and GPU time in the title.
    if f.is_multiple_of(30)
        && let Ok(mut w) = windows.single_mut()
    {
        let gpu: f64 = gpu_now
            .iter()
            .filter(|(p, _)| p.matches('/').count() == 2)
            .map(|(_, v)| v)
            .sum();
        w.title = format!(
            "bevy road  {:.0} fps  GPU {:.2} ms",
            1000.0 / dt.unwrap_or(16.0),
            gpu
        );
        if f.is_multiple_of(300) {
            print_gpu(&gpu_now);
        }
    }
}

fn print_gpu(g: &[(String, f64)]) {
    let mut g = g.to_vec();
    g.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let s: Vec<String> = g
        .iter()
        .map(|(p, v)| {
            format!(
                "{} {:.2}",
                p.trim_start_matches("render/")
                    .trim_end_matches("/elapsed_gpu"),
                v
            )
        })
        .collect();
    eprintln!("GPU ms: {}", s.join(", "));
}
