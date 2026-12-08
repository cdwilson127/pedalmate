//! Kit pieces: one `.glb` per piece, with its levels of detail and card,
//! and the sidecar `.json` beside it. The rules they follow are in
//! `ASSETS.md`; [`check`] holds a piece to them.
//!
//! Loading reads the meshes in full (the renderer needs them) but only the
//! headers of the images: their size and format, not their pixels.

pub mod check;

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// What a piece is, from its sidecar. It decides the triangle budget,
/// whether it sways in the wind, and where the renderer places it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Tree,
    Palm,
    Shrub,
    Groundcover,
    Rock,
    Prop,
    Roadside,
    BuildingModule,
    /// A whole house, placed as it is where a route has no map footprints
    /// (built-in and random routes).
    Building,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Tree,
        Kind::Palm,
        Kind::Shrub,
        Kind::Groundcover,
        Kind::Rock,
        Kind::Prop,
        Kind::Roadside,
        Kind::BuildingModule,
        Kind::Building,
    ];

    /// Plants: they sway, so they carry wind in COLOR_0.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Kind::Tree | Kind::Palm | Kind::Shrub | Kind::Groundcover
        )
    }

    /// Triangles allowed in lod0, lod1 and lod2. A card, on any kind, is
    /// optional and has [`CARD_TRIANGLES`].
    pub fn budget(self) -> [u32; 3] {
        match self {
            Kind::Tree | Kind::Palm => [30_000, 8_000, 1_500],
            Kind::Shrub | Kind::Groundcover => [6_000, 1_500, 300],
            Kind::Rock => [5_000, 1_200, 250],
            Kind::Prop | Kind::Roadside => [3_000, 800, 150],
            Kind::BuildingModule => [2_000, 500, 100],
            Kind::Building => [12_000, 3_000, 600],
        }
    }

    /// Placed by the renderer from its own origin rule, not the middle of
    /// its base: openings at the opening's bottom centre, whole houses at
    /// the house's middle with the garden reaching toward the road (+Z).
    pub fn own_origin(self) -> bool {
        matches!(self, Kind::BuildingModule | Kind::Building)
    }
}

/// Fewest and most triangles in a card.
pub const CARD_TRIANGLES: (u32, u32) = (2, 8);

/// The sidecar `<piece>.json` beside each `.glb`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sidecar {
    pub kind: Kind,
    #[serde(default)]
    pub biomes: Vec<String>,
    pub height_m: f32,
    pub radius_m: f32,
    pub licence: String,
    pub source: String,
    #[serde(default)]
    pub credit: String,
    /// A piece laid in runs (fence, wall, hedge, kerb): it runs from its
    /// origin along +X for this many metres, road side +Z, and the renderer
    /// repeats it along the road.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_m: Option<f32>,
    /// Where wires leave a pole, in the piece's own space. The renderer
    /// strings sagging wires between neighbouring poles along the road.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wire_points: Vec<[f32; 3]>,
}

impl Sidecar {
    pub fn path_for(glb: &Path) -> PathBuf {
        glb.with_extension("json")
    }

    /// `Ok(None)` when there is no sidecar.
    pub fn read(glb: &Path) -> Result<Option<Sidecar>, String> {
        let p = Sidecar::path_for(glb);
        match std::fs::read_to_string(&p) {
            Ok(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| format!("{}: {e}", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", p.display())),
        }
    }
}

/// One vertex as the renderer stores it. `wind` is COLOR_0: R sway, G
/// phase, B flutter, A baked occlusion (1 = open).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub wind: [f32; 4],
}

/// A run of triangles with one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Index into [`Piece::materials`]; `None`: glTF's default material.
    pub material: Option<usize>,
    pub first_index: u32,
    pub index_count: u32,
}

/// One level of a piece, every primitive under its node merged and placed
/// by the node transforms.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    /// Whether every primitive had COLOR_0, and whether any had TEXCOORD_0
    /// missing where its material has a texture.
    pub all_have_wind: bool,
    pub missing_uv: bool,
    pub missing_normals: bool,
    /// Primitives that are not triangle lists (skipped).
    pub not_triangles: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Mesh {
    pub fn triangles(&self) -> u32 {
        (self.indices.len() / 3) as u32
    }

    /// The material indices this level uses.
    pub fn materials(&self) -> Vec<usize> {
        let mut m: Vec<usize> = self.parts.iter().filter_map(|p| p.material).collect();
        m.sort_unstable();
        m.dedup();
        m
    }

    /// Range of each wind channel over the vertices.
    pub fn wind_range(&self) -> [(f32, f32); 4] {
        let mut r = [(f32::MAX, f32::MIN); 4];
        for v in &self.vertices {
            for (c, &x) in v.wind.iter().enumerate() {
                r[c] = (r[c].0.min(x), r[c].1.max(x));
            }
        }
        r
    }
}

/// The four meshes a piece may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Lod0,
    Lod1,
    Lod2,
    Card,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Lod0, Level::Lod1, Level::Lod2, Level::Card];

    pub fn suffix(self) -> &'static str {
        match self {
            Level::Lod0 => "lod0",
            Level::Lod1 => "lod1",
            Level::Lod2 => "lod2",
            Level::Card => "card",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alpha {
    Opaque,
    Mask(f32),
    Blend,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub base_colour: [f32; 4],
    pub albedo: Option<usize>,
    pub normal: Option<usize>,
    /// Roughness and metal (G, B), and occlusion (R) when it is the same
    /// image, as the spec packs them.
    pub orm: Option<usize>,
    pub occlusion: Option<usize>,
    pub alpha: Alpha,
    pub double_sided: bool,
    /// KHR_materials_diffuse_transmission: light through leaves.
    pub transmission: bool,
    /// Every texture reads TEXCOORD_0.
    pub uv0_only: bool,
}

impl Material {
    pub fn textured(&self) -> bool {
        self.albedo.is_some() || self.normal.is_some() || self.orm.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// A file beside the piece (the spec's way), resolved against the `.glb`.
    File(PathBuf),
    /// Bytes inside the `.glb`.
    Embedded { bytes: usize },
    /// A data: URI.
    DataUri,
}

#[derive(Clone, Debug)]
pub struct Image {
    pub name: String,
    pub source: ImageSource,
    /// Width, height and format from the header; `Err` if unreadable.
    pub header: Result<ImageHeader, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageHeader {
    pub width: u32,
    pub height: u32,
    pub png: bool,
    /// Bits per channel.
    pub bits: u8,
}

/// A kit piece as loaded from its `.glb`.
#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String,
    pub path: PathBuf,
    /// Indexed by [`Level`] order: lod0, lod1, lod2, card.
    pub levels: [Option<Mesh>; 4],
    pub materials: Vec<Material>,
    pub images: Vec<Image>,
    /// Mesh nodes outside the four level nodes.
    pub stray_meshes: Vec<String>,
    pub cameras: usize,
    pub animations: usize,
    pub skins: usize,
    pub morph_targets: usize,
    pub extensions_used: Vec<String>,
    pub extensions_required: Vec<String>,
}

#[derive(Debug)]
pub struct LoadError(pub String);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadError {}

impl Piece {
    pub fn level(&self, l: Level) -> Option<&Mesh> {
        self.levels[l as usize].as_ref()
    }

    pub fn load(path: &Path) -> Result<Piece, LoadError> {
        let err = |e: &dyn fmt::Display| LoadError(format!("{}: {e}", path.display()));
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| err(&"no file name"))?
            .to_string();
        let gltf::Gltf {
            document: doc,
            mut blob,
        } = gltf::Gltf::open(path).map_err(|e| err(&e))?;
        let dir = path.parent().unwrap_or(Path::new("."));

        // Buffers: the GLB's own, or files beside it.
        let mut buffers: Vec<Vec<u8>> = Vec::new();
        for b in doc.buffers() {
            let data = match b.source() {
                gltf::buffer::Source::Bin => blob.take().ok_or_else(|| err(&"no binary chunk"))?,
                gltf::buffer::Source::Uri(uri) => {
                    if uri.starts_with("data:") {
                        return Err(err(&"data: URI buffers are not supported"));
                    }
                    std::fs::read(dir.join(uri)).map_err(|e| err(&format!("buffer {uri}: {e}")))?
                }
            };
            buffers.push(data);
        }

        let images = doc
            .images()
            .map(|im| {
                let (source, header) = match im.source() {
                    gltf::image::Source::View { view, .. } => {
                        let b = &buffers[view.buffer().index()];
                        let bytes = &b[view.offset()..view.offset() + view.length()];
                        (
                            ImageSource::Embedded { bytes: bytes.len() },
                            read_header(bytes),
                        )
                    }
                    gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => {
                        (ImageSource::DataUri, Err("data: URI".to_string()))
                    }
                    gltf::image::Source::Uri { uri, .. } => {
                        let p = dir.join(uri);
                        let h = read_file_header(&p);
                        (ImageSource::File(p), h)
                    }
                };
                Image {
                    name: im.name().unwrap_or("").to_string(),
                    source,
                    header,
                }
            })
            .collect();

        let materials = doc.materials().map(material).collect();

        let mut piece = Piece {
            name,
            path: path.to_path_buf(),
            levels: Default::default(),
            materials,
            images,
            stray_meshes: Vec::new(),
            cameras: doc.cameras().count(),
            animations: doc.animations().count(),
            skins: doc.skins().count(),
            morph_targets: doc
                .meshes()
                .flat_map(|m| m.primitives())
                .map(|p| p.morph_targets().count())
                .sum(),
            extensions_used: doc.extensions_used().map(str::to_string).collect(),
            extensions_required: doc.extensions_required().map(str::to_string).collect(),
        };

        let roots: Vec<gltf::Node> = match doc.default_scene().or_else(|| doc.scenes().next()) {
            Some(s) => s.nodes().collect(),
            None => doc.nodes().collect(),
        };
        for n in roots {
            piece.walk(&n, Mat4::IDENTITY, None, &buffers);
        }
        for m in piece.levels.iter_mut().flatten() {
            bounds(m);
        }
        Ok(piece)
    }

    fn walk(&mut self, node: &gltf::Node, parent: Mat4, level: Option<Level>, buffers: &[Vec<u8>]) {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        let name = node.name().unwrap_or("");
        let level = level.or_else(|| {
            Level::ALL
                .into_iter()
                .find(|l| name == format!("{}-{}", self.name, l.suffix()))
        });
        if let Some(mesh) = node.mesh() {
            match level {
                Some(l) => {
                    let m = self.levels[l as usize].get_or_insert_with(|| Mesh {
                        all_have_wind: true,
                        ..Default::default()
                    });
                    add_mesh(m, &mesh, world, &self.materials, buffers);
                }
                None => self.stray_meshes.push(if name.is_empty() {
                    format!("(node {})", node.index())
                } else {
                    name.to_string()
                }),
            }
        }
        for c in node.children() {
            self.walk(&c, world, level, buffers);
        }
    }
}

fn material(m: gltf::Material) -> Material {
    let pbr = m.pbr_metallic_roughness();
    let mut uv0_only = true;
    let mut tex = |t: Option<(gltf::Texture, u32)>| {
        t.map(|(t, set)| {
            uv0_only &= set == 0;
            t.source().index()
        })
    };
    let albedo = tex(pbr
        .base_color_texture()
        .map(|i| (i.texture(), i.tex_coord())));
    let normal = tex(m.normal_texture().map(|i| (i.texture(), i.tex_coord())));
    let orm = tex(pbr
        .metallic_roughness_texture()
        .map(|i| (i.texture(), i.tex_coord())));
    let occlusion = tex(m.occlusion_texture().map(|i| (i.texture(), i.tex_coord())));
    Material {
        name: m.name().unwrap_or("").to_string(),
        base_colour: pbr.base_color_factor(),
        albedo,
        normal,
        orm,
        occlusion,
        alpha: match m.alpha_mode() {
            gltf::material::AlphaMode::Opaque => Alpha::Opaque,
            gltf::material::AlphaMode::Mask => Alpha::Mask(m.alpha_cutoff().unwrap_or(0.5)),
            gltf::material::AlphaMode::Blend => Alpha::Blend,
        },
        double_sided: m.double_sided(),
        transmission: m
            .extension_value("KHR_materials_diffuse_transmission")
            .is_some(),
        uv0_only,
    }
}

fn add_mesh(
    out: &mut Mesh,
    mesh: &gltf::Mesh,
    world: Mat4,
    mats: &[Material],
    buffers: &[Vec<u8>],
) {
    let normal_m = Mat3::from_mat4(world).inverse().transpose();
    let flip = world.determinant() < 0.0;
    for prim in mesh.primitives() {
        if prim.mode() != gltf::mesh::Mode::Triangles {
            out.not_triangles += 1;
            continue;
        }
        let r = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
        let Some(pos) = r.read_positions() else {
            continue;
        };
        let base = out.vertices.len() as u32;
        let pos: Vec<[f32; 3]> = pos.collect();
        let n = pos.len();
        let normals: Option<Vec<[f32; 3]>> = r.read_normals().map(Iterator::collect);
        let uvs: Option<Vec<[f32; 2]>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
        let wind: Option<Vec<[f32; 4]>> = r.read_colors(0).map(|c| c.into_rgba_f32().collect());
        let material = prim.material().index();
        out.missing_normals |= normals.is_none();
        out.all_have_wind &= wind.is_some();
        out.missing_uv |= uvs.is_none() && material.is_some_and(|i| mats[i].textured());
        for i in 0..n {
            let p = world.transform_point3(Vec3::from(pos[i]));
            let nn = normals
                .as_ref()
                .map(|v| (normal_m * Vec3::from(v[i])).normalize_or_zero())
                .unwrap_or(Vec3::Y);
            out.vertices.push(Vertex {
                pos: p.into(),
                normal: nn.into(),
                uv: uvs.as_ref().map_or([0.0; 2], |v| v[i]),
                wind: wind.as_ref().map_or([0.0, 0.0, 0.0, 1.0], |v| v[i]),
            });
        }
        let first_index = out.indices.len() as u32;
        let idx: Vec<u32> = match r.read_indices() {
            Some(i) => i.into_u32().collect(),
            None => (0..n as u32).collect(),
        };
        for &[a, b, c] in idx.as_chunks::<3>().0 {
            let (b, c) = if flip { (c, b) } else { (b, c) };
            out.indices.extend([base + a, base + b, base + c]);
        }
        out.parts.push(Part {
            material,
            first_index,
            index_count: out.indices.len() as u32 - first_index,
        });
    }
}

fn bounds(m: &mut Mesh) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for v in &m.vertices {
        lo = lo.min(Vec3::from(v.pos));
        hi = hi.max(Vec3::from(v.pos));
    }
    if m.vertices.is_empty() {
        (lo, hi) = (Vec3::ZERO, Vec3::ZERO);
    }
    m.min = lo.into();
    m.max = hi.into();
}

fn read_header(bytes: &[u8]) -> Result<ImageHeader, String> {
    use image::ImageDecoder;
    let r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let png = r.format() == Some(image::ImageFormat::Png);
    let d = r.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = d.dimensions();
    let ct = d.color_type();
    let bits = (ct.bits_per_pixel() / ct.channel_count() as u16) as u8;
    Ok(ImageHeader {
        width,
        height,
        png,
        bits,
    })
}

fn read_file_header(p: &Path) -> Result<ImageHeader, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    // Headers sit in the first few kilobytes; a JPEG's size can sit after
    // its metadata, so read a generous start.
    let mut head = Vec::with_capacity(256 * 1024);
    f.by_ref()
        .take(256 * 1024)
        .read_to_end(&mut head)
        .map_err(|e| e.to_string())?;
    read_header(&head)
}
