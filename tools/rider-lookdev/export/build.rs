//! Copies the app's `src/gfx/mesh.rs` into the build with the rider's size
//! as a setting: every body length in the pose (bones, hips over the bottom
//! bracket, shoulders over the hips, the head, the feet and hands) times
//! `sz()`, and the saddle raised or lowered with the hips. At size 1 it is
//! the app's pose exactly. A prototype for the look-dev only; the app's
//! file is not changed.

use std::{env, fs, path::Path};

const PATCHES: &[(&str, &str)] = &[
    (
        "scale(f, -0.135), scale(n, 0.066)",
        "scale(f, -0.135 * sz()), scale(n, 0.066 * sz())",
    ),
    (
        "    let hc = pose3([-0.19, 1.02], [-0.02, 1.06], [-0.19, 1.01], stand, tuck);\n",
        "    let hc0 = pose3([-0.19, 1.02], [-0.02, 1.06], [-0.19, 1.01], stand, tuck);\n    \
         let hc = [-0.02 + sz() * (hc0[0] + 0.02), 0.28 + sz() * (hc0[1] - 0.28) - drop()];\n",
    ),
    (
        "    let dip = 0.01 * p.crank.cos();",
        "    let dip = 0.01 * sz() * p.crank.cos();",
    ),
    (
        "body.dir(0.0, side * dip, side * 0.09)",
        "body.dir(0.0, side * dip, side * 0.09 * sz())",
    ),
    (
        "            THIGH,\n            SHIN,",
        "            THIGH * sz(),\n            SHIN * sz(),",
    ),
    (
        "    let sc = [sc[0] + 0.03 * sprint, sc[1] - 0.15 * sprint];\n",
        "    let sc = [sc[0] + 0.03 * sprint, sc[1] - 0.15 * sprint];\n    \
         let sc = [hc[0] + sz() * (sc[0] - hc0[0]), hc[1] + sz() * (sc[1] - hc0[1])];\n",
    ),
    (
        "body.dir(0.01, -0.028, side * 0.168)",
        "body.dir(0.01 * sz(), -0.028 * sz(), side * 0.168 * sz())",
    ),
    (
        "REACH_MOST * (UPPER_ARM + FOREARM + HAND_REACH)",
        "REACH_MOST * (UPPER_ARM + FOREARM + HAND_REACH) * sz()",
    ),
    (
        "body.dir(-0.02, 0.0, 0.0)",
        "body.dir(-0.02 * sz(), 0.0, 0.0)",
    ),
    ("scale(arch, 0.06)", "scale(arch, 0.06 * sz())"),
    (
        "scale(reach, HAND_REACH))",
        "scale(reach, HAND_REACH * sz()))",
    ),
    (
        "                UPPER_ARM,\n                FOREARM,",
        "                UPPER_ARM * sz(),\n                FOREARM * sz(),",
    ),
    (
        "body.at(sc[0] + hd[0], sc[1] + hd[1], 0.0)",
        "body.at(sc[0] + sz() * hd[0], sc[1] + sz() * hd[1], 0.0)",
    ),
    (
        "neck_base: add(shoulders, scale(back_dir, 0.02))",
        "neck_base: add(shoulders, scale(back_dir, 0.02 * sz()))",
    ),
    (
        "at(-0.19, 0.89, 0.0)",
        "at(-0.19 - 0.17 * (sz() - 1.0), 0.89 + 0.74 * (sz() - 1.0) - drop(), 0.0)",
    ),
    (
        "at(-0.2, 0.905, 0.0)",
        "at(-0.2 - 0.17 * (sz() - 1.0), 0.905 + 0.74 * (sz() - 1.0) - drop(), 0.0)",
    ),
];

fn main() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/gfx/mesh.rs");
    println!("cargo:rerun-if-changed={}", src.display());
    let mut s = fs::read_to_string(&src).unwrap().replace("\r\n", "\n");
    for (a, b) in PATCHES {
        assert_eq!(s.matches(a).count(), 1, "patch must match once: {a}");
        s = s.replacen(a, b, 1);
    }
    // Inner doc comments can't sit inside the `mod` that includes the file.
    let s: String = s
        .lines()
        .filter(|l| !l.starts_with("//!"))
        .map(|l| format!("{l}\n"))
        .collect();
    let s = format!(
        "{s}\n/// The rider's size: 1 is today's rider.\n\
         pub static SIZE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);\n\
         pub fn sz() -> f32 {{ f32::from_bits(SIZE.load(std::sync::atomic::Ordering::Relaxed)) }}\n\
         /// A shorter rider sits a little lower still: the cranks stay 170 mm.\n\
         pub fn drop() -> f32 {{ 0.03 * (1.0 - sz()).max(0.0) }}\n\
         pub fn set_size(s: f32) {{ SIZE.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed) }}\n"
    );
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("mesh.rs");
    fs::write(out, s).unwrap();
}
