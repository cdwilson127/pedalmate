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
/// The app's `mesh.rs`, with the rider's size as a setting (see build.rs).
mod mesh {
    include!(concat!(env!("OUT_DIR"), "/mesh.rs"));
}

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

    // Heights: the same 17 bones, each length times the size, on the same
    // bike (the saddle goes up or down with the hips). Per size: the 17
    // skinning matrices that take the rest mesh there (each bone's frame
    // now, a uniform scale about the bone, its rest frame inverted), the
    // bike, and a check through a whole turn of the pedals that every bone
    // keeps its length (hands on the hoods, feet on the pedals).
    let rest_inv = body::rest_inverse();
    let mut o = String::from("{");
    for (i, s) in [0.94f32, 1.0, 1.06].into_iter().enumerate() {
        mesh::set_size(s);
        let j = mesh::joints(&pose);
        let now = body::frames(&j);
        let sm: math::M4 = [
            s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let skin: Vec<math::M4> = (0..body::BONES)
            .map(|b| math::mul(&now[b], &math::mul(&sm, &rest_inv[b])))
            .collect();
        if i > 0 {
            o.push(',');
        }
        list(&mut o, &format!("{s}"), skin.iter().flat_map(|m| m.to_vec()));
        let bike = mesh::bike(&pose, &j);
        let mut b = String::from("{");
        list(&mut b, "v", bike.v.iter().copied());
        b.push('}');
        std::fs::write(out.join(format!("bike_{s}.json")), b).unwrap();
        let mut worst = [0.0f32; 4];
        let mut hood = 0.0f32;
        for step in 0..72 {
            let mut p = body::rest_pose();
            p.crank = step as f32 * std::f32::consts::TAU / 72.0;
            let j = mesh::joints(&p);
            for k in 0..2 {
                let d = [
                    (math::len(math::sub(j.knee[k], j.hip[k])) - 0.41 * s).abs(),
                    (math::len(math::sub(j.ankle[k], j.knee[k])) - 0.40 * s).abs(),
                    (math::len(math::sub(j.elbow[k], j.shoulder[k])) - 0.29 * s).abs(),
                    (math::len(math::sub(j.wrist[k], j.elbow[k])) - 0.255 * s).abs(),
                ];
                for (w, x) in worst.iter_mut().zip(d) {
                    *w = w.max(x);
                }
                hood = hood.max(
                    (math::len(math::sub(j.grip[k], j.wrist[k])) - mesh::HAND_REACH * s).abs(),
                );
            }
        }
        let rest = mesh::joints(&pose);
        println!(
            "size {s}: worst bone-length error over a pedal turn (mm): thigh {:.2} shin {:.2} \
             upper arm {:.2} forearm {:.2}; hand to hood {:.2}; hips moved ({:.1}, {:.1}) cm",
            worst[0] * 1e3,
            worst[1] * 1e3,
            worst[2] * 1e3,
            worst[3] * 1e3,
            hood * 1e3,
            (rest.hips[0] - j_hips_today()[0]) * 100.0,
            (rest.hips[1] - j_hips_today()[1]) * 100.0,
        );
    }
    o.push('}');
    std::fs::write(out.join("sizes.json"), o).unwrap();
    mesh::set_size(1.0);
}

/// Where today's rider's hips are at rest.
fn j_hips_today() -> math::V3 {
    let s = mesh::sz();
    mesh::set_size(1.0);
    let h = mesh::joints(&body::rest_pose()).hips;
    mesh::set_size(s);
    h
}
