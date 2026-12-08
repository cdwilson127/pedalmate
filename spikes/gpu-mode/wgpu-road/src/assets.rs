//! Loads the art from `tools/art` (glb models, PNG textures) into plain arrays.

use std::path::Path;

/// Texture layers, in the order the shaders expect.
// The Bevy build still loads the trees from art files.
#[allow(dead_code)]
pub const LAYERS: [&str; 8] = [
    "ground", "rock", "asphalt", "bark", "leaves", "card1", "card2", "card3",
];
pub const TEX: u32 = 1024;

/// Per-vertex material word: low byte is the texture layer, then flags.
pub const ALPHA: u32 = 1 << 8;
pub const FOLIAGE: u32 = 1 << 9;
pub const TRIPLANAR: u32 = 1 << 10;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub mat: u32,
}

pub struct Mesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    /// Bounding sphere (centre, radius) in model space.
    pub sphere: [f32; 4],
}

/// The 12 meshes the culling shader knows: 3 tree species x (full, lighter,
/// card), then the wall at three levels of detail.
// The Bevy build still loads the trees from art files.
#[allow(dead_code)]
pub const MESH_COUNT: usize = 12;

/// Blender's exporter writes `"texCoord":-1` into the walls' materials, which
/// the glTF reader refuses. Patch it in place (same length) before reading.
fn import(
    path: &Path,
) -> (
    gltf::Document,
    Vec<gltf::buffer::Data>,
    Vec<gltf::image::Data>,
) {
    let mut bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let bad = b"\"texCoord\":-1";
    let good = b"\"texCoord\":0 ";
    let mut i = 0;
    while i + bad.len() <= bytes.len() {
        if &bytes[i..i + bad.len()] == bad {
            bytes[i..i + bad.len()].copy_from_slice(good);
        }
        i += 1;
    }
    gltf::import_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn load_glb(path: &Path, mat_for: impl Fn(usize) -> u32) -> Mesh {
    let (doc, buffers, _) = import(path);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for mesh in doc.meshes() {
        for (pi, prim) in mesh.primitives().enumerate() {
            let r = prim.reader(|b| Some(&buffers[b.index()]));
            let base = vertices.len() as u32;
            let pos: Vec<[f32; 3]> = r.read_positions().unwrap().collect();
            let nor: Vec<[f32; 3]> = r
                .read_normals()
                .map(|n| n.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; pos.len()]);
            let uv: Vec<[f32; 2]> = r
                .read_tex_coords(0)
                .map(|t| t.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; pos.len()]);
            let mat = mat_for(prim.material().index().unwrap_or(pi));
            for i in 0..pos.len() {
                vertices.push(MeshVertex {
                    pos: pos[i],
                    normal: nor[i],
                    uv: uv[i],
                    mat,
                });
            }
            indices.extend(r.read_indices().unwrap().into_u32().map(|i| i + base));
        }
    }
    finish(vertices, indices)
}

/// A mesh from its vertices and triangles, with its bounding sphere.
pub fn finish(vertices: Vec<MeshVertex>, indices: Vec<u32>) -> Mesh {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for v in &vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v.pos[k]);
            hi[k] = hi[k].max(v.pos[k]);
        }
    }
    let c = [
        (lo[0] + hi[0]) * 0.5,
        (lo[1] + hi[1]) * 0.5,
        (lo[2] + hi[2]) * 0.5,
    ];
    let r = vertices
        .iter()
        .map(|v| {
            ((v.pos[0] - c[0]).powi(2) + (v.pos[1] - c[1]).powi(2) + (v.pos[2] - c[2]).powi(2))
                .sqrt()
        })
        .fold(0.0, f32::max);
    Mesh {
        vertices,
        indices,
        sphere: [c[0], c[1], c[2], r],
    }
}

// The Bevy build still loads the trees from art files.
#[allow(dead_code)]
pub fn load_meshes(dir: &Path) -> Vec<Mesh> {
    let glb = dir.join("glb");
    let mut out = Vec::new();
    for t in 1..=3 {
        for lod in ["lod0", "lod1"] {
            // Material 0 is bark, 1 is leaves.
            out.push(load_glb(
                &glb.join(format!("tree{t}-{lod}-real.glb")),
                |m| {
                    if m == 0 { 3 } else { 4 | ALPHA | FOLIAGE }
                },
            ));
        }
        let layer = 4 + t as u32;
        out.push(load_glb(
            &glb.join(format!("tree{t}-card-real.glb")),
            move |_| layer | ALPHA | FOLIAGE,
        ));
    }
    out.extend(load_walls(dir));
    assert_eq!(out.len(), MESH_COUNT);
    out
}

/// The dry-stone wall at its three levels of detail.
pub fn load_walls(dir: &Path) -> Vec<Mesh> {
    let glb = dir.join("glb");
    let mut out = Vec::new();
    for lod in 0..3 {
        out.push(load_glb(
            &glb.join(format!("wall-lod{lod}-real.glb")),
            |_| 1 | TRIPLANAR,
        ));
    }
    out
}

/// One RGBA8 image with its mip chain, each level tightly packed.
pub struct Mipped {
    pub levels: Vec<Vec<u8>>,
}

pub fn mips(mut img: image::RgbaImage) -> Mipped {
    if img.width() != TEX || img.height() != TEX {
        img = image::imageops::resize(&img, TEX, TEX, image::imageops::FilterType::Triangle);
    }
    let mut levels = vec![img.as_raw().clone()];
    let mut size = TEX;
    let mut cur = img;
    while size > 1 {
        size /= 2;
        let mut next = image::RgbaImage::new(size, size);
        for y in 0..size {
            for x in 0..size {
                let mut acc = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = cur.get_pixel(x * 2 + dx, y * 2 + dy);
                    for k in 0..4 {
                        acc[k] += p[k] as u32;
                    }
                }
                next.put_pixel(x, y, image::Rgba(acc.map(|a| ((a + 2) / 4) as u8)));
            }
        }
        levels.push(next.as_raw().clone());
        cur = next;
    }
    Mipped { levels }
}

/// Mips for cut-out leaves and cards: scale each level's alpha so the same
/// share of texels passes the 0.5 cut as at full size, so thin twigs and
/// trunks don't fade away with distance.
pub fn mips_cutout(mut img: image::RgbaImage) -> Mipped {
    // Fill the colour under clear texels with the mean leaf colour, so
    // filtering doesn't pull a white fringe in from the background.
    let (mut sum, mut n) = ([0f64; 3], 0f64);
    for p in img.pixels().filter(|p| p[3] > 128) {
        for k in 0..3 {
            sum[k] += p[k] as f64;
        }
        n += 1.0;
    }
    let mean = sum.map(|v| (v / n.max(1.0)) as u8);
    for p in img.pixels_mut() {
        if p[3] < 128 {
            let a = p[3] as f32 / 128.0;
            for k in 0..3 {
                p[k] = (p[k] as f32 * a + mean[k] as f32 * (1.0 - a)) as u8;
            }
        }
    }
    let mut m = mips(img);
    let coverage = |lvl: &[u8], k: f32| {
        lvl.chunks(4).filter(|p| p[3] as f32 * k > 127.5).count() as f32 / (lvl.len() / 4) as f32
    };
    let target = coverage(&m.levels[0], 1.0);
    for lvl in m.levels.iter_mut().skip(1) {
        let (mut lo, mut hi) = (0.5f32, 8.0f32);
        for _ in 0..16 {
            let mid = (lo + hi) * 0.5;
            if coverage(lvl, mid) < target {
                lo = mid
            } else {
                hi = mid
            }
        }
        let k = (lo + hi) * 0.5;
        for p in lvl.chunks_mut(4) {
            p[3] = (p[3] as f32 * k).min(255.0) as u8;
        }
    }
    m
}

pub fn png(path: &Path) -> image::RgbaImage {
    image::open(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .to_rgba8()
}

// The Bevy build still loads the trees from art files.
#[allow(dead_code)]
fn card_image(path: &Path) -> image::RgbaImage {
    let (_, _, images) = import(path);
    let im = &images[0];
    let rgba: Vec<u8> = match im.format {
        gltf::image::Format::R8G8B8A8 => im.pixels.clone(),
        gltf::image::Format::R8G8B8 => im
            .pixels
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        f => panic!("card image format {f:?}"),
    };
    image::RgbaImage::from_raw(im.width, im.height, rgba).unwrap()
}

/// Albedo layers (sRGB, alpha for cut-outs) and normal+roughness layers.
// The Bevy build still loads the trees from art files.
#[allow(dead_code)]
pub fn load_textures(dir: &Path) -> (Vec<Mipped>, Vec<Mipped>) {
    let (mut albedo, mut nrm) = load_base_textures(dir);
    albedo.push(mips_cutout(png(&dir.join("leaves-real-albedo.png"))));
    for t in 1..=3 {
        albedo.push(mips_cutout(card_image(
            &dir.join(format!("glb/tree{t}-card-real.glb")),
        )));
    }
    // Leaves and cards: flat normal, fairly rough.
    let flat = image::RgbaImage::from_pixel(TEX, TEX, image::Rgba([128, 128, 255, 150]));
    for _ in 0..4 {
        nrm.push(mips(flat.clone()));
    }
    (albedo, nrm)
}

/// The ground, rock, asphalt and bark layers (albedo, and normal+rough).
pub fn load_base_textures(dir: &Path) -> (Vec<Mipped>, Vec<Mipped>) {
    let mut albedo = Vec::new();
    let mut nrm = Vec::new();
    for name in ["ground", "rock", "asphalt", "bark"] {
        albedo.push(mips(png(&dir.join(format!("{name}-real-albedo.png")))));
        let mut n = png(&dir.join(format!("{name}-real-normal.png")));
        let r = png(&dir.join(format!("{name}-real-rough.png")));
        for (p, q) in n.pixels_mut().zip(r.pixels()) {
            p[3] = q[0];
        }
        nrm.push(mips(n));
    }
    (albedo, nrm)
}
