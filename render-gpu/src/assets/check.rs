//! Holding a piece to the asset spec (`ASSETS.md`). Errors stop the piece
//! loading in the renderer; warnings are worth fixing but load.
//!
//! The kits' own `check_glb.py` applies the same rules, so a piece that
//! passes there passes here.

use super::{Alpha, CARD_TRIANGLES, ImageSource, Kind, Level, Mesh, Piece, Sidecar};

/// Extensions the renderer reads. Others are ignored (a warning), or
/// refuse the piece if the file says they are required.
pub const KNOWN_EXTENSIONS: [&str; 2] = [
    "KHR_texture_transform",
    "KHR_materials_diffuse_transmission",
];

/// Textured materials one level may use before it is an error, and before
/// it is worth a warning.
pub const MAX_TEXTURED: usize = 4;
pub const FEW_TEXTURED: usize = 2;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// One line per level: triangles, materials, wind.
    pub levels: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Check a loaded piece and what reading its sidecar gave. `as_kind`
/// checks it as that kind when the sidecar doesn't say.
pub fn check(
    piece: &Piece,
    sidecar: &Result<Option<Sidecar>, String>,
    as_kind: Option<Kind>,
) -> Report {
    let mut r = Report::default();
    let (e, w) = (&mut r.errors, &mut r.warnings);

    // Name.
    let n = &piece.name;
    let name_ok = !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        && !n.starts_with('-')
        && !n.ends_with('-')
        && !n.contains("--");
    if !name_ok {
        e.push(format!(
            "name \"{n}\": lower-case letters, digits and '-' between words"
        ));
    }

    // Sidecar.
    let side = match sidecar {
        Ok(Some(s)) => Some(s),
        Ok(None) => {
            e.push(format!("no sidecar {}.json", piece.name));
            None
        }
        Err(msg) => {
            e.push(format!("sidecar: {msg}"));
            None
        }
    };
    if let Some(s) = side {
        let bad = |x: f32| x.is_nan() || x <= 0.0;
        if bad(s.height_m) || bad(s.radius_m) {
            e.push("sidecar: height_m and radius_m must be above 0".into());
        }
        if s.licence.trim().is_empty() || s.source.trim().is_empty() {
            e.push("sidecar: licence and source are needed (credits screen)".into());
        }
        if s.kind.moves() && s.biomes.is_empty() {
            w.push("sidecar: no biomes, so it is placed in none".into());
        }
    }
    let kind = side.map(|s| s.kind).or(as_kind);

    // What the file holds besides meshes.
    for (what, count) in [
        ("cameras", piece.cameras),
        ("animations", piece.animations),
        ("skins", piece.skins),
        ("morph targets", piece.morph_targets),
    ] {
        if count > 0 {
            e.push(format!(
                "{count} {what}: none allowed (wind is done in the shader)"
            ));
        }
    }
    if piece
        .extensions_used
        .iter()
        .any(|x| x == "KHR_lights_punctual")
    {
        e.push("lights: none allowed".into());
    }
    for x in &piece.extensions_required {
        if !KNOWN_EXTENSIONS.contains(&x.as_str()) {
            e.push(format!(
                "requires extension {x}, which the renderer doesn't read"
            ));
        }
    }
    for x in &piece.extensions_used {
        if !KNOWN_EXTENSIONS.contains(&x.as_str())
            && !piece.extensions_required.contains(x)
            && x != "KHR_lights_punctual"
        {
            w.push(format!("extension {x} is ignored"));
        }
    }
    if !piece.stray_meshes.is_empty() {
        e.push(format!(
            "mesh nodes outside {n}-lod0/1/2/card: {}",
            piece.stray_meshes.join(", ")
        ));
    }

    // Levels.
    let tris = Level::ALL.map(|l| piece.level(l).map(|m| m.triangles()));
    for (i, l) in [Level::Lod0, Level::Lod1, Level::Lod2]
        .into_iter()
        .enumerate()
    {
        if tris[i].is_none() {
            e.push(format!("no node {n}-{}", l.suffix()));
        }
    }
    if let (Some(a), Some(b), Some(c)) = (tris[0], tris[1], tris[2])
        && !(a >= b && b >= c)
    {
        e.push(format!(
            "levels should get lighter: {a} / {b} / {c} triangles"
        ));
    }
    match kind {
        Some(k) => {
            let b = k.budget();
            for i in 0..3 {
                if let Some(t) = tris[i]
                    && t > b[i]
                {
                    e.push(format!(
                        "lod{i}: {t} triangles, over the {} budget for {k:?}",
                        b[i]
                    ));
                }
            }
        }
        None => w.push("budgets not checked: kind unknown".into()),
    }
    let (lo, hi) = CARD_TRIANGLES;
    if let Some(t) = tris[3]
        && (t < lo || t > hi)
    {
        e.push(format!("card: {t} triangles, want {lo} to {hi}"));
    }

    for l in Level::ALL {
        let Some(m) = piece.level(l) else { continue };
        let s = l.suffix();
        if m.not_triangles > 0 {
            e.push(format!(
                "{s}: {} primitives are not triangle lists",
                m.not_triangles
            ));
        }
        if m.missing_normals {
            e.push(format!("{s}: a primitive has no normals"));
        }
        if m.missing_uv {
            e.push(format!("{s}: a textured primitive has no TEXCOORD_0"));
        }
        // What costs is the texture sets a level binds, not how many tints
        // of one set it uses.
        let mats = m.materials();
        let mut sets: Vec<_> = mats
            .iter()
            .map(|&i| &piece.materials[i])
            .filter(|m| m.textured())
            .map(|m| (m.albedo, m.normal, m.orm))
            .collect();
        sets.sort_unstable();
        sets.dedup();
        let textured = sets.len();
        if textured > MAX_TEXTURED {
            e.push(format!(
                "{s}: {textured} texture sets, at most {MAX_TEXTURED} (2 is best)"
            ));
        } else if textured > FEW_TEXTURED {
            w.push(format!("{s}: {textured} texture sets; 2 is best"));
        }
        let moves = kind.is_some_and(Kind::moves);
        if moves && l != Level::Card && !m.all_have_wind {
            e.push(format!("{s}: no COLOR_0 (wind) on every primitive"));
        }
        let wr = m.wind_range();
        if moves && m.all_have_wind && l != Level::Card && wr[2].1 <= 0.0 {
            w.push(format!("{s}: leaf flutter (COLOR_0 B) is 0 everywhere"));
        }
        let wind = if m.all_have_wind {
            format!(
                "  wind R {:.2}..{:.2} G {:.2}..{:.2} B {:.2}..{:.2} A {:.2}..{:.2}",
                wr[0].0, wr[0].1, wr[1].0, wr[1].1, wr[2].0, wr[2].1, wr[3].0, wr[3].1
            )
        } else {
            String::new()
        };
        r.levels.push(format!(
            "{s}: {} triangles, {} materials, {textured} texture sets{wind}",
            m.triangles(),
            mats.len()
        ));
    }

    // Size and origin, from lod0.
    if let Some(m) = piece.level(Level::Lod0) {
        let h = m.max[1] - m.min[1];
        let rad = (m.max[0] - m.min[0]).max(m.max[2] - m.min[2]) / 2.0;
        r.levels.push(format!(
            "lod0 spans x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2} m",
            m.min[0], m.max[0], m.min[1], m.max[1], m.min[2], m.max[2]
        ));
        if !(0.01..=120.0).contains(&h) {
            e.push(format!("lod0 is {h:.3} m tall: metres, real size?"));
        }
        if m.min[1] > 0.05 {
            e.push(format!(
                "lod0 starts {:.2} m above its origin: it would float (stand it on y = 0)",
                m.min[1]
            ));
        }
        if m.min[1] < -1.0 {
            w.push(format!(
                "lod0 reaches {:.2} m below its origin; 0.3 to 0.5 m is enough",
                -m.min[1]
            ));
        }
        let length = side.and_then(|s| s.length_m);
        match length {
            // A run: from the origin along +X.
            Some(len) => {
                if (m.min[0]).abs() > 0.1 || (m.max[0] - len).abs() > 0.05 * len.max(1.0) + 0.1 {
                    e.push(format!(
                        "length_m {len}: lod0 should run x 0..{len}, it spans {:.2}..{:.2}",
                        m.min[0], m.max[0]
                    ));
                }
            }
            // Anything else: origin under the middle of its base (the
            // lowest half metre, so a leaning palm or a lamp's arm is fine).
            None if !kind.is_some_and(Kind::own_origin) => {
                let (lo, hi) = base_extent(m, 0.5);
                let (cx, cz) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
                let off = (cx * cx + cz * cz).sqrt();
                let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
                if off > 0.1 + 0.25 * size {
                    w.push(format!(
                        "origin is {off:.2} m from the middle of the base; \
                         if it is laid in runs, give length_m (x 0..length)"
                    ));
                }
            }
            // An opening: centred sideways under its origin; depth is free.
            None if kind == Some(Kind::BuildingModule) => {
                let (lo, hi) = base_extent(m, 0.5);
                let cx = (lo[0] + hi[0]) / 2.0;
                if cx.abs() > 0.05 + 0.1 * (hi[0] - lo[0]) {
                    w.push(format!(
                        "origin is {:.2} m to the side of the opening's centre",
                        cx.abs()
                    ));
                }
            }
            None => {}
        }
        if let Some(s) = side {
            for p in &s.wire_points {
                let inside = (0..3).all(|i| p[i] >= m.min[i] - 0.5 && p[i] <= m.max[i] + 0.5);
                if !inside {
                    e.push(format!("wire point {p:?} is off the piece"));
                }
            }
            // The road runs along X past a pole, so the wires must be spread
            // across it (in z), or they would lie on one another.
            let spread = |i: usize| {
                let v = s.wire_points.iter().map(|p| p[i]);
                v.clone().fold(f32::MIN, f32::max) - v.fold(f32::MAX, f32::min)
            };
            if s.wire_points.len() > 1 && spread(0) > spread(2) {
                e.push(format!(
                    "wire points spread {:.2} m in x but {:.2} m in z: the crossarm should run \
                     along Z, across the road (wires leave along X)",
                    spread(0),
                    spread(2)
                ));
            }
        }
        if let Some(s) = side {
            if (h - s.height_m).abs() > 0.15 * s.height_m.max(0.1) {
                w.push(format!(
                    "sidecar height_m {} but lod0 is {h:.2} m",
                    s.height_m
                ));
            }
            if (rad - s.radius_m).abs() > 0.25 * s.radius_m.max(0.1) {
                w.push(format!(
                    "sidecar radius_m {} but lod0 is {rad:.2} m",
                    s.radius_m
                ));
            }
        }
    }

    // Materials.
    for m in &piece.materials {
        let what = format!(
            "material {}",
            if m.name.is_empty() {
                "(unnamed)"
            } else {
                &m.name
            }
        );
        match m.alpha {
            Alpha::Blend => e.push(format!("{what}: BLEND; use MASK with cutoff 0.5")),
            Alpha::Mask(c) => {
                if (c - 0.5).abs() > 0.01 {
                    w.push(format!("{what}: alphaCutoff {c}, spec is 0.5"));
                }
                if !m.double_sided {
                    e.push(format!("{what}: cut-out but not double-sided"));
                }
            }
            Alpha::Opaque => {}
        }
        if !m.uv0_only {
            e.push(format!("{what}: a texture reads a UV set other than 0"));
        }
        if let (Some(orm), Some(occ)) = (m.orm, m.occlusion)
            && orm != occ
        {
            w.push(format!(
                "{what}: occlusion is its own image; pack it as ORM's R"
            ));
        }
    }

    // Images.
    let embedded: usize = piece
        .images
        .iter()
        .map(|i| match i.source {
            ImageSource::Embedded { bytes } => bytes,
            _ => 0,
        })
        .sum();
    let n_embedded = piece
        .images
        .iter()
        .filter(|i| !matches!(i.source, ImageSource::File(_)))
        .count();
    if n_embedded > 0 {
        e.push(format!(
            "{n_embedded} images inside the file ({:.1} MB): shared PNGs beside it, by relative URI",
            embedded as f64 / 1e6
        ));
    }
    for im in &piece.images {
        let what = if im.name.is_empty() {
            match &im.source {
                ImageSource::File(p) => p.display().to_string(),
                _ => "(unnamed image)".into(),
            }
        } else {
            im.name.clone()
        };
        match &im.header {
            Err(msg) => e.push(format!("image {what}: {msg}")),
            Ok(h) => {
                if !h.png {
                    e.push(format!("image {what}: not PNG"));
                }
                if h.bits != 8 {
                    w.push(format!(
                        "image {what}: {} bits a channel, spec is 8",
                        h.bits
                    ));
                }
                if !h.width.is_power_of_two() || !h.height.is_power_of_two() {
                    e.push(format!(
                        "image {what}: {}x{}, not a power of two",
                        h.width, h.height
                    ));
                }
                if h.width.max(h.height) > 4096 {
                    e.push(format!("image {what}: {}x{}, over 4096", h.width, h.height));
                }
            }
        }
    }
    r
}

/// The x and z extent of the vertices within `band` metres of the lowest.
fn base_extent(m: &Mesh, band: f32) -> ([f32; 2], [f32; 2]) {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in m.vertices.iter().filter(|v| v.pos[1] <= m.min[1] + band) {
        lo = [lo[0].min(v.pos[0]), lo[1].min(v.pos[2])];
        hi = [hi[0].max(v.pos[0]), hi[1].max(v.pos[2])];
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn quad(y0: f32, h: f32, wind: bool) -> Mesh {
        let v = |x: f32, y: f32| Vertex {
            pos: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            wind: if wind {
                [0.5, 0.3, 0.7, 1.0]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            },
        };
        let mut m = Mesh {
            vertices: vec![v(-1.0, y0), v(1.0, y0), v(1.0, y0 + h), v(-1.0, y0 + h)],
            indices: vec![0, 1, 2, 0, 2, 3],
            parts: vec![Part {
                material: None,
                first_index: 0,
                index_count: 6,
            }],
            all_have_wind: wind,
            ..Default::default()
        };
        bounds(&mut m);
        m
    }

    fn piece(name: &str, wind: bool) -> Piece {
        Piece {
            name: name.into(),
            path: PathBuf::from(format!("{name}.glb")),
            levels: [
                Some(quad(-0.3, 4.0, wind)),
                Some(quad(-0.3, 4.0, wind)),
                Some(quad(-0.3, 4.0, wind)),
                None,
            ],
            materials: vec![],
            images: vec![],
            stray_meshes: vec![],
            cameras: 0,
            animations: 0,
            skins: 0,
            morph_targets: 0,
            extensions_used: vec![],
            extensions_required: vec![],
        }
    }

    fn side(kind: Kind) -> Result<Option<Sidecar>, String> {
        Ok(Some(Sidecar {
            kind,
            biomes: vec!["jungle".into()],
            height_m: 4.3,
            radius_m: 1.0,
            licence: "CC0".into(),
            source: "own".into(),
            credit: String::new(),
            length_m: None,
            wire_points: vec![],
        }))
    }

    #[test]
    fn a_good_piece_passes() {
        let r = check(&piece("palm-nikau", true), &side(Kind::Palm), None);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn missing_sidecar_wind_and_bad_name_fail() {
        let r = check(&piece("Palm_Nikau", false), &Ok(None), Some(Kind::Palm));
        let all = r.errors.join("\n");
        assert!(all.contains("no sidecar"), "{all}");
        assert!(all.contains("name"), "{all}");
        assert!(all.contains("COLOR_0"), "{all}");
    }

    #[test]
    fn floating_and_over_budget_fail() {
        let mut p = piece("rock-a", false);
        p.levels[0] = Some(quad(0.4, 1.0, false));
        let r = check(&p, &side(Kind::Rock), None);
        assert!(
            r.errors.iter().any(|e| e.contains("float")),
            "{:?}",
            r.errors
        );
        // Over budget: a rock of 6,000 triangles.
        let mut big = piece("rock-b", false);
        let q = quad(-0.3, 1.0, false);
        let mut m = q.clone();
        for _ in 0..2999 {
            m.indices.extend_from_slice(&q.indices);
        }
        big.levels[0] = Some(m);
        let r = check(&big, &side(Kind::Rock), None);
        assert!(
            r.errors.iter().any(|e| e.contains("budget")),
            "{:?}",
            r.errors
        );
    }

    #[test]
    fn runs_go_along_x_from_the_origin() {
        // A 2 m fence from x = 0: fine as a run, off-centre if not one.
        let mut p = piece("fence-test-2m", false);
        let shift = |mut m: Mesh| {
            m.vertices.iter_mut().for_each(|v| v.pos[0] += 1.0);
            bounds(&mut m);
            m
        };
        for l in &mut p.levels {
            *l = l.take().map(shift);
        }
        let mut s = side(Kind::Roadside).unwrap().unwrap();
        let plain = check(&p, &Ok(Some(s.clone())), None);
        assert!(
            plain.warnings.iter().any(|w| w.contains("length_m")),
            "{:?}",
            plain.warnings
        );
        s.length_m = Some(2.0);
        let run = check(&p, &Ok(Some(s.clone())), None);
        assert!(
            run.ok() && !run.warnings.iter().any(|w| w.contains("origin")),
            "{run:?}"
        );
        s.length_m = Some(4.0);
        assert!(!check(&p, &Ok(Some(s)), None).ok());
    }

    #[test]
    fn pole_wires_spread_across_the_road() {
        let p = piece("power-pole", false);
        let mut s = side(Kind::Prop).unwrap().unwrap();
        // The quad spans x -1..1, y -0.3..3.7, z 0: points along x fail.
        s.wire_points = vec![[-0.9, 3.5, 0.0], [0.9, 3.5, 0.0]];
        let r = check(&p, &Ok(Some(s.clone())), None);
        assert!(
            r.errors.iter().any(|e| e.contains("crossarm")),
            "{:?}",
            r.errors
        );
        s.wire_points = vec![[0.0, 3.5, -0.4], [0.0, 3.5, 0.4]];
        let r = check(&p, &Ok(Some(s)), None);
        assert!(r.ok(), "{:?}", r.errors);
    }

    #[test]
    fn tints_of_one_texture_set_count_once() {
        let mut p = piece("house-test", false);
        let mat = |name: &str, albedo| Material {
            name: name.into(),
            base_colour: [1.0; 4],
            albedo: Some(albedo),
            normal: None,
            orm: None,
            occlusion: None,
            alpha: Alpha::Opaque,
            double_sided: false,
            transmission: false,
            uv0_only: true,
        };
        p.materials = (0..6).map(|i| mat(&format!("brick-{i}"), i % 2)).collect();
        let m = p.levels[0].as_mut().unwrap();
        m.parts = (0..6)
            .map(|i| Part {
                material: Some(i),
                first_index: 0,
                index_count: 6,
            })
            .collect();
        let r = check(&p, &side(Kind::Building), None);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(
            r.levels[0].contains("6 materials, 2 texture sets"),
            "{}",
            r.levels[0]
        );
    }

    #[test]
    fn embedded_and_odd_images_fail() {
        let mut p = piece("door-nz", false);
        p.images.push(Image {
            name: "door".into(),
            source: ImageSource::Embedded { bytes: 1000 },
            header: Ok(ImageHeader {
                width: 1000,
                height: 1024,
                png: true,
                bits: 8,
            }),
        });
        let r = check(&p, &side(Kind::BuildingModule), None);
        let all = r.errors.join("\n");
        assert!(
            all.contains("inside the file") && all.contains("power of two"),
            "{all}"
        );
    }

    #[test]
    fn sidecar_reads_kinds_in_kebab_case() {
        let s: Sidecar = serde_json::from_str(
            r#"{ "kind": "building-module", "biomes": [], "height_m": 2.1, "radius_m": 0.5,
                 "licence": "CC0", "source": "own", "credit": "" }"#,
        )
        .unwrap();
        assert_eq!(s.kind, Kind::BuildingModule);
        assert!(serde_json::from_str::<Sidecar>(r#"{ "kind": "tree", "oops": 1 }"#).is_err());
    }
}
