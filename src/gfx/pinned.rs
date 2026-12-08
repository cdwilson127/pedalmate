//! Today's bikes, pinned: the Aero bike on Deep wheels and the Classic
//! bike build exactly the meshes they built before the unlocks (vertex
//! count and a checksum of every float, bit for bit). The values were
//! taken from the code as it was before the unlocks (commit 4b2e3a3).

use super::aero_bike::{aero_bike, Pieces};
use super::mesh::{bike, bike_with, joints, Mesh, RiderPose};

fn pose(crank: f32, wheel: f32, stand: f32, tuck: f32) -> RiderPose {
    RiderPose {
        pos: [3.0, 0.5, -2.0],
        fwd: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        right: [0.0, 0.0, 1.0],
        crank,
        wheel,
        jersey: [0.8, 0.3, 0.1],
        stand,
        tuck,
        effort: 1.3,
        time: 0.7,
    }
}

/// FNV-1a over the bit pattern of every float.
fn sum(v: &[f32]) -> u64 {
    v.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, f| {
        (h ^ f.to_bits() as u64).wrapping_mul(0x100_0000_01b3)
    })
}

fn line(name: &str, v: &[f32]) -> String {
    format!("{name}: {} floats, {:#018x}", v.len(), sum(v))
}

fn all() -> Vec<String> {
    let paint = [0.85, 0.86, 0.88];
    let bottle = [0.9, 0.2, 0.1];
    let mut out = vec![];
    for (i, p) in [
        pose(1.0, 2.4, 0.0, 0.0),
        pose(4.0, 0.3, 0.8, 0.0),
        pose(2.5, 5.0, 0.0, 0.9),
    ]
    .iter()
    .enumerate()
    {
        let j = joints(p);
        for far in [false, true] {
            let m: Mesh = aero_bike(p, &j, paint, far);
            out.push(line(&format!("aero pose{i} far={far}"), &m.v));
            let mut placed = vec![];
            Pieces::new(bottle, far).place(p, &j, paint, &mut placed);
            out.push(line(&format!("aero placed pose{i} far={far}"), &placed));
        }
        out.push(line(&format!("classic pose{i}"), &bike(p, &j).v));
        out.push(line(
            &format!("classic bottle pose{i}"),
            &bike_with(p, &j, bottle).v,
        ));
    }
    out
}

/// One line per mesh, as `all` writes it.
const PINNED: &[&str] = &[
    "aero pose0 far=false: 417300 floats, 0x48c0dca56af2c11c",
    "aero placed pose0 far=false: 417300 floats, 0xfa3e90a7b5ee1a4a",
    "aero pose0 far=true: 142830 floats, 0x19740746ff289426",
    "aero placed pose0 far=true: 142830 floats, 0x94e8a50d113ec66e",
    "classic pose0: 54360 floats, 0x93e19436318528f5",
    "classic bottle pose0: 54360 floats, 0x10d0a5a3b5cd4855",
    "aero pose1 far=false: 417300 floats, 0xddbfa74e7a7520b9",
    "aero placed pose1 far=false: 417300 floats, 0x80567a4cee8e09ee",
    "aero pose1 far=true: 142830 floats, 0x53dea3b6f0980749",
    "aero placed pose1 far=true: 142830 floats, 0x302d08dc0fb1c291",
    "classic pose1: 54360 floats, 0x0e4e6fdfd22ce2d1",
    "classic bottle pose1: 54360 floats, 0xb4a251889ebafd3d",
    "aero pose2 far=false: 417300 floats, 0x198362a6b3403b07",
    "aero placed pose2 far=false: 417300 floats, 0x00271b0ecb96a2c6",
    "aero pose2 far=true: 142830 floats, 0x1838ca77cadc3f58",
    "aero placed pose2 far=true: 142830 floats, 0xb74ec77ce32d1cfa",
    "classic pose2: 54360 floats, 0x93b35c88b2e9ecb0",
    "classic bottle pose2: 54360 floats, 0x34a7732eccbf1bf0",
];

#[test]
fn today_s_bikes_build_exactly_as_before() {
    let now = all();
    assert_eq!(now.len(), PINNED.len());
    for (got, want) in now.iter().zip(PINNED) {
        assert_eq!(got, want);
    }
}
