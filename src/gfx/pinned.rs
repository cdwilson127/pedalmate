//! Today's bikes, pinned: the Aero bike on Deep wheels and the Classic
//! bike build the meshes they built before the unlocks (commit 4b2e3a3).
//!
//! Each mesh is checked by its float count, which must match exactly, and
//! three sums of its floats (the sum, the sum of squares and an index
//! weighted sum that catches vertices swapped or reordered), which must
//! match within a small tolerance. A bit-for-bit hash would fail on another
//! computer: sin and cos differ in the last bit between platforms' maths
//! libraries. The tolerance (see `TOLERANCE`) is far above that noise and far
//! below a vertex moved by half a millimetre; the tests below show both.

use super::aero_bike::{aero_bike, Pieces};
use super::mesh::{bike, bike_with, joints, Mesh, RiderPose, VERTEX_STRIDE};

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

/// What a mesh is boiled down to: how many floats, their sum, the sum of
/// their squares and an index-weighted sum (it moves if vertices are
/// reordered). Sums are in f64, so the only noise is the floats' own.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sums {
    n: usize,
    sum: f64,
    sq: f64,
    weighted: f64,
}

fn sums(v: &[f32]) -> Sums {
    let mut s = Sums {
        n: v.len(),
        sum: 0.0,
        sq: 0.0,
        weighted: 0.0,
    };
    for (i, &f) in v.iter().enumerate() {
        let f = f as f64;
        s.sum += f;
        s.sq += f * f;
        s.weighted += f * (i % 97 + 1) as f64;
    }
    s
}

/// The most each sum may be off, as (sum, sum of squares, weighted sum).
/// About three times the worst noise measured by `last_bit_noise_passes`,
/// which moves half the floats of a mesh by one last-bit step at random,
/// more than another platform's sin and cos will (7e-5, 8e-4 and 4e-3 in
/// the worst mesh). Half a millimetre on one coordinate of one vertex moves
/// the plain sum by 5e-4, over its 2e-4; a swap of two vertices moves the
/// weighted sum by far more than its 1.2e-2 (`a_small_move_or_a_swap_fails`).
const TOLERANCE: (f64, f64, f64) = (2e-4, 2.5e-3, 1.2e-2);

fn matches(got: &Sums, want: &Sums) -> bool {
    got.n == want.n
        && (got.sum - want.sum).abs() <= TOLERANCE.0
        && (got.sq - want.sq).abs() <= TOLERANCE.1
        && (got.weighted - want.weighted).abs() <= TOLERANCE.2
}

fn all() -> Vec<(String, Vec<f32>)> {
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
            out.push((format!("aero pose{i} far={far}"), m.v));
            let mut placed = vec![];
            Pieces::new(bottle, far).place(p, &j, paint, &mut placed);
            out.push((format!("aero placed pose{i} far={far}"), placed));
        }
        out.push((format!("classic pose{i}"), bike(p, &j).v));
        out.push((
            format!("classic bottle pose{i}"),
            bike_with(p, &j, bottle).v,
        ));
    }
    out
}

/// The reference sums, one per mesh in the order `all` builds them (name,
/// floats, sum, sum of squares, weighted sum).
const PINNED: &[(&str, usize, f64, f64, f64)] = &[
    (
        "aero pose0 far=false",
        417300,
        208848.5003113832,
        943620.943698056,
        10233670.613209708,
    ),
    (
        "aero placed pose0 far=false",
        417300,
        208334.41977078552,
        943120.1730407142,
        10208428.625503775,
    ),
    (
        "aero pose0 far=true",
        142830,
        71936.65483953117,
        323272.5627498685,
        3521398.6351623833,
    ),
    (
        "aero placed pose0 far=true",
        142830,
        71679.61059917182,
        323022.1763535184,
        3508829.174276787,
    ),
    (
        "classic pose0",
        54360,
        20108.09951794312,
        109588.38951181681,
        985762.566861425,
    ),
    (
        "classic bottle pose0",
        54360,
        20060.219520734405,
        109547.85111570061,
        983566.6269896891,
    ),
    (
        "aero pose1 far=false",
        417300,
        210038.7293618696,
        938611.1644822162,
        10289755.37983154,
    ),
    (
        "aero placed pose1 far=false",
        417300,
        209524.6423131365,
        938110.389040274,
        10264513.061044684,
    ),
    (
        "aero pose1 far=true",
        142830,
        72388.56235630094,
        321338.1525336466,
        3543108.401034387,
    ),
    (
        "aero placed pose1 far=true",
        142830,
        72131.51768641957,
        321087.76463643444,
        3530538.9054240976,
    ),
    (
        "classic pose1",
        54360,
        20238.476081639004,
        109037.00670773927,
        991490.5478190014,
    ),
    (
        "classic bottle pose1",
        54360,
        20190.59608443029,
        108996.46831162307,
        989294.6079472655,
    ),
    (
        "aero pose2 far=false",
        417300,
        208848.5239208368,
        943620.8405695416,
        10229024.872824518,
    ),
    (
        "aero placed pose2 far=false",
        417300,
        208334.44163145483,
        943120.0681159397,
        10203782.795942485,
    ),
    (
        "aero pose2 far=true",
        142830,
        71936.56159515743,
        323272.5101903167,
        3520800.613333474,
    ),
    (
        "aero placed pose2 far=true",
        142830,
        71679.51718502816,
        323022.12288700335,
        3508231.1461184504,
    ),
    (
        "classic pose2",
        54360,
        20108.099532285312,
        109588.3896723803,
        985682.9564404861,
    ),
    (
        "classic bottle pose2",
        54360,
        20060.219535076598,
        109547.8512762641,
        983487.0165687503,
    ),
];

#[test]
fn today_s_bikes_build_as_before() {
    let now = all();
    assert_eq!(now.len(), PINNED.len());
    for ((name, v), &(want_name, n, sum, sq, weighted)) in now.iter().zip(PINNED) {
        assert_eq!(name, want_name);
        let want = Sums {
            n,
            sum,
            sq,
            weighted,
        };
        let got = sums(v);
        assert!(matches(&got, &want), "{name}: {got:?} against {want:?}");
    }
}

/// Every float one last-bit step off, up or down at random (what another
/// platform's sin and cos can do): the check still passes.
#[test]
fn last_bit_noise_passes() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for ((name, v), &(_, n, sum, sq, weighted)) in all().iter().zip(PINNED) {
        let noisy: Vec<f32> = v
            .iter()
            .map(|&f| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let bits = f.to_bits();
                if f == 0.0 {
                    return f;
                }
                match state >> 62 {
                    0 => f32::from_bits(bits.wrapping_add(1)),
                    1 => f32::from_bits(bits.wrapping_sub(1)),
                    _ => f,
                }
            })
            .collect();
        let got = sums(&noisy);
        let want = Sums {
            n,
            sum,
            sq,
            weighted,
        };
        assert!(matches(&got, &want), "{name}: {got:?} against {want:?}");
    }
}

/// A vertex moved by half a millimetre, or two vertices swapped, fails.
#[test]
fn a_small_move_or_a_swap_fails() {
    let all = all();
    let (name, v) = &all[0];
    let (_, n, sum, sq, weighted) = PINNED[0];
    let want = Sums {
        n,
        sum,
        sq,
        weighted,
    };
    assert!(matches(&sums(v), &want), "{name} starts right");
    // Half a millimetre on one coordinate of one vertex, at the start, the
    // middle and the end.
    for at in [0, v.len() / 2 + 1, v.len() - VERTEX_STRIDE] {
        let mut moved = v.clone();
        moved[at] += 0.0005;
        assert!(!matches(&sums(&moved), &want), "move at {at} went unseen");
    }
    // Two different vertices swapped.
    for (a, b) in [(0, 5000), (10, 17)] {
        let mut swapped = v.clone();
        for k in 0..VERTEX_STRIDE {
            swapped.swap(a * VERTEX_STRIDE + k, b * VERTEX_STRIDE + k);
        }
        assert_ne!(&swapped, v);
        assert!(!matches(&sums(&swapped), &want), "swap {a}/{b} went unseen");
    }
}

/// Prints the table above (run by hand on the code to be pinned).
#[test]
#[ignore]
fn print_pinned() {
    for (name, v) in all() {
        let s = sums(&v);
        println!(
            "PIN     (\"{name}\", {}, {:?}, {:?}, {:?}),",
            s.n, s.sum, s.sq, s.weighted
        );
    }
}
