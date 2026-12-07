//! Today's rider as the app builds it, written out for the look-dev scenes:
//! `rider-export <out dir>` writes `today_full.json`, `today_coarse.json`
//! (vertices in the body's rest pose, kit colours still as slots),
//! `bike.json` (the classic bike in the same pose) and `skeleton.json`
//! (the 17 bones' rest frames and the head's joints).

#![allow(dead_code)]

#[path = "../../../../src/gfx/body.rs"]
mod body;
#[path = "../../../../src/gfx/math.rs"]
mod math;
#[path = "../../../../src/gfx/mesh.rs"]
mod mesh;

use std::fmt::Write as _;

fn list(out: &mut String, name: &str, xs: impl Iterator<Item = f32>) {
    write!(out, "\"{name}\":[").unwrap();
    for (i, x) in xs.enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "{}", (x * 1e5).round() / 1e5).unwrap();
    }
    out.push(']');
}

fn skin(path: &std::path::Path, s: &body::Skin) -> usize {
    let mut o = String::from("{");
    let v = &s.vertices;
    let n = v.len() / body::STRIDE;
    for (name, a, b) in [
        ("pos", 0, 3),
        ("nrm", 3, 6),
        ("col", 6, 9),
        ("mat", 9, 10),
        ("bones", 10, 14),
        ("weights", 14, 18),
    ] {
        list(
            &mut o,
            name,
            (0..n).flat_map(|i| v[i * body::STRIDE + a..i * body::STRIDE + b].to_vec()),
        );
        o.push(',');
    }
    write!(o, "\"idx\":{:?}", s.indices).unwrap();
    o.push('}');
    std::fs::write(path, o).unwrap();
    s.indices.len() / 3
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let full = body::build(0.01);
    let coarse = body::build(0.03);
    let tf = skin(&out.join("today_full.json"), &full);
    let tc = skin(&out.join("today_coarse.json"), &coarse);
    println!(
        "full: {} vertices, {tf} triangles; coarse: {} vertices, {tc} triangles",
        full.vertices.len() / body::STRIDE,
        coarse.vertices.len() / body::STRIDE
    );

    let pose = body::rest_pose();
    let j = mesh::joints(&pose);
    let bike = mesh::bike(&pose, &j);
    let mut o = String::from("{");
    list(&mut o, "v", bike.v.iter().copied());
    o.push('}');
    std::fs::write(out.join("bike.json"), o).unwrap();
    println!("bike: {} triangles", bike.v.len() / mesh::VERTEX_STRIDE / 3);

    let frames = body::frames(&j);
    let mut o = String::from("{");
    list(&mut o, "frames", frames.iter().flat_map(|m| m.to_vec()));
    o.push(',');
    list(&mut o, "head", j.head.into_iter());
    o.push(',');
    list(&mut o, "head_axes", j.head_axes.iter().flat_map(|a| a.to_vec()));
    o.push(',');
    list(&mut o, "neck_base", j.neck_base.into_iter());
    o.push(',');
    list(&mut o, "kit", body::DEFAULT_KIT.iter().flat_map(|a| a.to_vec()));
    o.push('}');
    std::fs::write(out.join("skeleton.json"), o).unwrap();
}
