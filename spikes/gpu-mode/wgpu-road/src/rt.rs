//! Hardware ray tracing through wgpu's ray queries (Vulkan): the scene's
//! acceleration structures, and a pass that traces the sky light and the
//! light bounced off the world for every pixel, at half size, settled over
//! a few frames.
//!
//! What is in the scene: every placed tree, wall, shrub, fern and boulder
//! (their lighter meshes, leaves cut out by their texture), and the land
//! within 1 km of the start. Grass and the far woods are not: the shadow
//! maps keep those.

use crate::assets::{ALPHA, Mesh, MeshVertex};
use crate::scene::{Land, ROAD_HALF, SHOULDER, Thing};
use glam::{Mat3, Vec3};

/// Mesh per kind of thing (0..2 trees, 3 wall, 4 shrub, 5 fern, 6 boulder):
/// the full level of each, so the shadows near the rider match what is drawn.
const KIND_MESH: [usize; 7] = [0, 3, 6, 9, 12, 14, 16];
/// The land's entry in the mesh table.
const LAND: u32 = 7;
/// Land grid: from -EXTENT to EXTENT every STEP metres.
const EXTENT: f32 = 1000.0;
const STEP: f32 = 5.0;

/// Per mesh, for the shader: first vertex, the first index of each of its
/// geometries (cut-out leaves are their own geometry), and 1 for the land.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RtMesh {
    base_vertex: u32,
    geom_first: [u32; 2],
    land: u32,
}

struct Sized {
    w: u32,
    h: u32,
    full: (u32, u32),
    hist_tex: wgpu::Texture,
    out_tex: wgpu::Texture,
    out: wgpu::TextureView,
    trace_bg: wgpu::BindGroup,
    accum_bg: wgpu::BindGroup,
    sh: wgpu::TextureView,
    refl: wgpu::TextureView,
    shadow_bg: wgpu::BindGroup,
    reflect_bg: wgpu::BindGroup,
}

pub struct Rt {
    tlas: wgpu::Tlas,
    _blas: Vec<wgpu::Blas>,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    meshes: wgpu::Buffer,
    c_trace: wgpu::ComputePipeline,
    c_accum: wgpu::ComputePipeline,
    c_shadow: wgpu::ComputePipeline,
    c_reflect: wgpu::ComputePipeline,
    sized: Option<Sized>,
}

/// The shear, height stretch, scale, turn and place the mesh shader gives a
/// thing (`shape_local`, `yaw_rot`), as a 3x4 row-major matrix. Wind is left
/// out: the traced trees stand still.
/// One mesh's triangle lists: base vertex, vertex count, and per list
/// (first index, index count, cut-out).
type Geoms = (u32, u32, Vec<(u32, u32, bool)>);

fn transform(th: &Thing) -> [f32; 12] {
    let mut a = Mat3::IDENTITY;
    if th.kind < 3 {
        let hs = 0.86 + 0.34 * (th.seed * 7.13).fract();
        let lx = ((th.seed * 3.71).fract() - 0.5) * 0.09;
        let lz = ((th.seed * 5.37).fract() - 0.5) * 0.09;
        // q.y = p.y * hs; q.x = p.x + q.y * lx; q.z = p.z + q.y * lz.
        a = Mat3::from_cols(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(lx * hs, hs, lz * hs),
            Vec3::new(0.0, 0.0, 1.0),
        );
    }
    let (s, c) = th.yaw.sin_cos();
    // yaw_rot(p) = (x c + z s, y, -x s + z c).
    let r = Mat3::from_cols(Vec3::new(c, 0.0, -s), Vec3::Y, Vec3::new(s, 0.0, c));
    let m = r * a * th.scale;
    let p = th.pos;
    [
        m.x_axis.x, m.y_axis.x, m.z_axis.x, p[0], //
        m.x_axis.y, m.y_axis.y, m.z_axis.y, p[1], //
        m.x_axis.z, m.y_axis.z, m.z_axis.z, p[2],
    ]
}

fn land_mesh(land: &Land) -> Mesh {
    let n = (2.0 * EXTENT / STEP) as u32 + 1;
    let mut vertices = Vec::with_capacity((n * n) as usize);
    for k in 0..n {
        for j in 0..n {
            let x = -EXTENT + j as f32 * STEP;
            let z = -EXTENT + k as f32 * STEP;
            // The grid is coarse: across the road's edge it would cut above
            // the road and catch grazing rays off the wet road. Points within
            // a step of the edge sink a metre (the road is not in here).
            let d = land.mask(x, z)[0] as f32 / 255.0 * 64.0;
            let sink = if d < ROAD_HALF + SHOULDER + STEP + 1.0 {
                1.0
            } else {
                0.0
            };
            let h = land.height(x, z) - sink;
            let dx = land.height(x + 1.0, z) - land.height(x - 1.0, z);
            let dz = land.height(x, z + 1.0) - land.height(x, z - 1.0);
            let nrm = Vec3::new(-dx, 2.0, -dz).normalize();
            vertices.push(MeshVertex {
                pos: [x, h, z],
                normal: nrm.into(),
                uv: [0.0, 0.0],
                mat: 0,
            });
        }
    }
    let mut indices = Vec::with_capacity(((n - 1) * (n - 1) * 6) as usize);
    for k in 0..n - 1 {
        for j in 0..n - 1 {
            let a = k * n + j;
            let b = a + 1;
            let c = a + n;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh {
        vertices,
        indices,
        sphere: [0.0, 0.0, 0.0, EXTENT * 1.5],
    }
}

impl Rt {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &[Mesh],
        things: &[Thing],
        land: &Land,
        module: &wgpu::ShaderModule,
    ) -> Rt {
        let t0 = std::time::Instant::now();
        let land_m = land_mesh(land);
        let mut used: Vec<&Mesh> = KIND_MESH.iter().map(|&i| &meshes[i]).collect();
        used.push(&land_m);

        // One vertex and index list for all, each mesh's triangles sorted
        // into solid ones, then cut-out ones.
        let mut vb: Vec<MeshVertex> = Vec::new();
        let mut ib: Vec<u32> = Vec::new();
        let mut table = Vec::new();
        let mut geoms: Vec<Geoms> = Vec::new();
        for (mi, m) in used.iter().enumerate() {
            let base = vb.len() as u32;
            vb.extend_from_slice(&m.vertices);
            let cut = |t: &[u32]| (m.vertices[t[0] as usize].mat & ALPHA) != 0;
            let solid: Vec<u32> = m
                .indices
                .chunks(3)
                .filter(|t| !cut(t))
                .flatten()
                .copied()
                .collect();
            let leaves: Vec<u32> = m
                .indices
                .chunks(3)
                .filter(|t| cut(t))
                .flatten()
                .copied()
                .collect();
            let mut g = Vec::new();
            let mut first = [0u32; 2];
            for (list, is_cut) in [(solid, false), (leaves, true)] {
                if list.is_empty() {
                    continue;
                }
                first[g.len()] = ib.len() as u32;
                g.push((ib.len() as u32, list.len() as u32, is_cut));
                ib.extend_from_slice(&list);
            }
            table.push(RtMesh {
                base_vertex: base,
                geom_first: first,
                land: (mi as u32 == LAND) as u32,
            });
            geoms.push((base, m.vertices.len() as u32, g));
        }
        let usage = wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::STORAGE;
        use wgpu::util::DeviceExt;
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rt vertices"),
            contents: bytemuck::cast_slice(&vb),
            usage,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rt indices"),
            contents: bytemuck::cast_slice(&ib),
            usage,
        });
        let mbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rt meshes"),
            contents: bytemuck::cast_slice(&table),
            usage: wgpu::BufferUsages::STORAGE,
        });

        // One bottom-level structure per mesh.
        let sizes: Vec<Vec<wgpu::BlasTriangleGeometrySizeDescriptor>> = geoms
            .iter()
            .map(|(_, vcount, g)| {
                g.iter()
                    .map(
                        |&(_, count, is_cut)| wgpu::BlasTriangleGeometrySizeDescriptor {
                            vertex_format: wgpu::VertexFormat::Float32x3,
                            vertex_count: *vcount,
                            index_format: Some(wgpu::IndexFormat::Uint32),
                            index_count: Some(count),
                            flags: if is_cut {
                                wgpu::AccelerationStructureGeometryFlags::empty()
                            } else {
                                wgpu::AccelerationStructureGeometryFlags::OPAQUE
                            },
                        },
                    )
                    .collect()
            })
            .collect();
        let blas: Vec<wgpu::Blas> = sizes
            .iter()
            .map(|s| {
                device.create_blas(
                    &wgpu::CreateBlasDescriptor {
                        label: Some("rt mesh"),
                        flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                        update_mode: wgpu::AccelerationStructureUpdateMode::Build,
                    },
                    wgpu::BlasGeometrySizeDescriptors::Triangles {
                        descriptors: s.clone(),
                    },
                )
            })
            .collect();
        let entries: Vec<wgpu::BlasBuildEntry> = geoms
            .iter()
            .enumerate()
            .map(|(i, (base, _, g))| wgpu::BlasBuildEntry {
                blas: &blas[i],
                geometry: wgpu::BlasGeometries::TriangleGeometries(
                    g.iter()
                        .enumerate()
                        .map(|(k, &(first, _, _))| wgpu::BlasTriangleGeometry {
                            size: &sizes[i][k],
                            vertex_buffer: &vbuf,
                            first_vertex: *base,
                            vertex_stride: std::mem::size_of::<MeshVertex>() as u64,
                            index_buffer: Some(&ibuf),
                            first_index: Some(first),
                            transform_buffer: None,
                            transform_buffer_offset: None,
                        })
                        .collect(),
                ),
            })
            .collect();

        // The top level: every placed thing, and the land.
        let placed: Vec<&Thing> = things.iter().filter(|t| t.kind < 7).collect();
        let mut tlas = device.create_tlas(&wgpu::CreateTlasDescriptor {
            label: Some("rt scene"),
            max_instances: placed.len() as u32 + 1,
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        });
        for (i, th) in placed.iter().enumerate() {
            tlas[i] = Some(wgpu::TlasInstance::new(
                &blas[th.kind as usize],
                transform(th),
                th.kind,
                1,
            ));
        }
        tlas[placed.len()] = Some(wgpu::TlasInstance::new(
            &blas[LAND as usize],
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            LAND,
            2,
        ));
        let mut enc = device.create_command_encoder(&Default::default());
        enc.build_acceleration_structures(entries.iter(), std::iter::once(&tlas));
        queue.submit(Some(enc.finish()));
        drop(entries);
        eprintln!(
            "ray tracing: {} things and the land, {} triangles in {} meshes, {:.0} ms",
            placed.len(),
            ib.len() / 3,
            used.len(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        let compute = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Rt {
            tlas,
            _blas: blas,
            vb: vbuf,
            ib: ibuf,
            meshes: mbuf,
            c_trace: compute("rt_trace"),
            c_accum: compute("rt_accum"),
            c_shadow: compute("rt_shadow"),
            c_reflect: compute("rt_reflect"),
            sized: None,
        }
    }

    /// Make the half-size targets and bind groups for a new frame size.
    #[allow(clippy::too_many_arguments)]
    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        full_w: u32,
        full_h: u32,
        frame: &wgpu::Buffer,
        albedo_arr: &wgpu::TextureView,
        samp: &wgpu::Sampler,
        samp_clamp: &wgpu::Sampler,
        depth: &wgpu::TextureView,
        normal: &wgpu::TextureView,
        motion: &wgpu::TextureView,
        mat: &wgpu::TextureView,
        sky: &wgpu::TextureView,
        atmo: &wgpu::Buffer,
    ) {
        let (w, h) = (full_w.div_ceil(2), full_h.div_ceil(2));
        let tex = |label: &str, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage,
                view_formats: &[],
            })
        };
        let st = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let raw = tex("rt raw", st).create_view(&Default::default());
        let out_tex = tex("rt out", st | wgpu::TextureUsages::COPY_SRC);
        let hist_tex = tex(
            "rt history",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let out = out_tex.create_view(&Default::default());
        let hist = hist_tex.create_view(&Default::default());
        let tv = wgpu::BindingResource::TextureView;
        let mk = |p: &wgpu::ComputePipeline, e: &[(u32, wgpu::BindingResource)]| {
            let entries: Vec<wgpu::BindGroupEntry> = e
                .iter()
                .map(|(b, r)| wgpu::BindGroupEntry {
                    binding: *b,
                    resource: r.clone(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &p.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let trace_bg = mk(
            &self.c_trace,
            &[
                (0, frame.as_entire_binding()),
                (1, wgpu::BindingResource::AccelerationStructure(&self.tlas)),
                (2, self.vb.as_entire_binding()),
                (3, self.ib.as_entire_binding()),
                (4, self.meshes.as_entire_binding()),
                (5, tv(albedo_arr)),
                (6, wgpu::BindingResource::Sampler(samp)),
                (7, tv(depth)),
                (8, tv(normal)),
                (9, tv(sky)),
                (10, atmo.as_entire_binding()),
                (11, wgpu::BindingResource::Sampler(samp_clamp)),
                (12, tv(&raw)),
            ],
        );
        let accum_bg = mk(
            &self.c_accum,
            &[
                (0, frame.as_entire_binding()),
                (11, wgpu::BindingResource::Sampler(samp_clamp)),
                (13, tv(&raw)),
                (14, tv(&hist)),
                (15, tv(&out)),
                (16, tv(motion)),
            ],
        );
        let full_tex = |label: &str, format: wgpu::TextureFormat| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: full_w,
                        height: full_h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: st,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let sh = full_tex("rt shadow", wgpu::TextureFormat::Rgba8Unorm);
        let refl = full_tex("rt reflection", wgpu::TextureFormat::Rgba16Float);
        let shadow_bg = mk(
            &self.c_shadow,
            &[
                (0, frame.as_entire_binding()),
                (1, wgpu::BindingResource::AccelerationStructure(&self.tlas)),
                (2, self.vb.as_entire_binding()),
                (3, self.ib.as_entire_binding()),
                (4, self.meshes.as_entire_binding()),
                (5, tv(albedo_arr)),
                (6, wgpu::BindingResource::Sampler(samp)),
                (7, tv(depth)),
                (8, tv(normal)),
                (17, tv(mat)),
                (18, tv(&sh)),
            ],
        );
        let reflect_bg = mk(
            &self.c_reflect,
            &[
                (0, frame.as_entire_binding()),
                (1, wgpu::BindingResource::AccelerationStructure(&self.tlas)),
                (2, self.vb.as_entire_binding()),
                (3, self.ib.as_entire_binding()),
                (4, self.meshes.as_entire_binding()),
                (5, tv(albedo_arr)),
                (6, wgpu::BindingResource::Sampler(samp)),
                (7, tv(depth)),
                (8, tv(normal)),
                (9, tv(sky)),
                (10, atmo.as_entire_binding()),
                (11, wgpu::BindingResource::Sampler(samp_clamp)),
                (17, tv(mat)),
                (19, tv(&refl)),
            ],
        );
        self.sized = Some(Sized {
            w,
            h,
            full: (full_w, full_h),
            hist_tex,
            out_tex,
            out,
            trace_bg,
            accum_bg,
            sh,
            refl,
            shadow_bg,
            reflect_bg,
        });
    }

    /// The settled result: sky and bounce light (rgb), sky visibility (a).
    pub fn output(&self) -> &wgpu::TextureView {
        &self.sized.as_ref().expect("rt resize").out
    }

    /// Sun visibility near the rider (r), full size.
    pub fn shadow(&self) -> &wgpu::TextureView {
        &self.sized.as_ref().expect("rt resize").sh
    }

    /// What the wet road reflects (rgb), full size.
    pub fn reflection(&self) -> &wgpu::TextureView {
        &self.sized.as_ref().expect("rt resize").refl
    }

    pub fn dispatch(
        &self,
        enc: &mut wgpu::CommandEncoder,
        tsw: Option<wgpu::ComputePassTimestampWrites>,
        light: bool,
        shadows: bool,
        reflect: bool,
    ) {
        let s = self.sized.as_ref().expect("rt resize");
        {
            let mut p = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rt"),
                timestamp_writes: tsw,
            });
            if light {
                p.set_pipeline(&self.c_trace);
                p.set_bind_group(0, &s.trace_bg, &[]);
                p.dispatch_workgroups(s.w.div_ceil(8), s.h.div_ceil(8), 1);
                p.set_pipeline(&self.c_accum);
                p.set_bind_group(0, &s.accum_bg, &[]);
                p.dispatch_workgroups(s.w.div_ceil(8), s.h.div_ceil(8), 1);
            }
            let (fw, fh) = (s.full.0.div_ceil(8), s.full.1.div_ceil(8));
            if shadows {
                p.set_pipeline(&self.c_shadow);
                p.set_bind_group(0, &s.shadow_bg, &[]);
                p.dispatch_workgroups(fw, fh, 1);
            }
            if reflect {
                p.set_pipeline(&self.c_reflect);
                p.set_bind_group(0, &s.reflect_bg, &[]);
                p.dispatch_workgroups(fw, fh, 1);
            }
        }
        if !light {
            return;
        }
        enc.copy_texture_to_texture(
            s.out_tex.as_image_copy(),
            s.hist_tex.as_image_copy(),
            wgpu::Extent3d {
                width: s.w,
                height: s.h,
                depth_or_array_layers: 1,
            },
        );
    }
}
