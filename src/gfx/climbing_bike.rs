//! The climbing bike's frame: a light road frame of thin round tubes, our
//! own model, built the way `aero_bike.rs` builds the aero bike (it
//! shares that file's tube, wheel and drivetrain code, seat, bottle and
//! brake levers, and keeps its points of contact, so the rider's pose fits
//! it as it is).
//!
//! - Frame: a round head tube, straight top and down tubes, a straight
//!   seat tube, slim seat and chain stays and slender round fork blades.
//! - Cockpit: a round stem and round bar, with the same hoods and levers.
//!
//! Everything is in the bike's frame, as `aero_bike.rs` has it.

use super::aero_bike::{
    curve, drops, steer, Builder, Shape, Station, BB, CARBON, CROWN_Y, FRONT_X, FWD, HUB_Y, REAR_X,
    RIGHT, STEEL, TAPE, UP,
};
use super::math::*;
use super::mesh::{MAT_GLOSS, MAT_MATT};
use std::f32::consts::TAU;

/// How far out from the bottle line the down tube's bolt bosses start.
pub(super) const BOSS_FROM: f32 = 0.016;

/// The painted frame.
pub(super) fn frame(b: &mut Builder, paint: V3) {
    b.m.mat = MAT_GLOSS;
    let at = |y: f32, z: f32| {
        let s = steer(y);
        [s[0], s[1], z]
    };
    // Head tube, down to the fork's crown.
    b.tube(
        &[
            (at(CROWN_Y, 0.0), 0.0185, 0.0185),
            (at(0.85, 0.0), 0.0165, 0.0165),
        ],
        Shape::Round,
        FWD,
        RIGHT,
        10,
        paint,
        (true, true),
    );
    // Down tube, straight to the bottom bracket along the line the bottle
    // sits on.
    let bb = [BB[0], BB[1], 0.0];
    b.tube(
        &[
            (at(0.728, 0.0), 0.0175, 0.0155),
            ([BB[0] + 0.004, BB[1] + 0.004, 0.0], 0.0175, 0.0155),
        ],
        Shape::Round,
        FWD,
        RIGHT,
        10,
        paint,
        (false, false),
    );
    // Top tube, level, to the seat tube.
    b.tube(
        &[
            (at(0.818, 0.0), 0.0135, 0.0135),
            ([-0.155, 0.776, 0.0], 0.0125, 0.0125),
        ],
        Shape::Round,
        UP,
        RIGHT,
        8,
        paint,
        (false, false),
    );
    // Seat tube, straight up from the bottom bracket.
    b.tube(
        &[
            ([BB[0] - 0.002, BB[1] + 0.006, 0.0], 0.0135, 0.0135),
            ([-0.165, 0.775, 0.0], 0.0125, 0.0125),
        ],
        Shape::Round,
        FWD,
        RIGHT,
        8,
        paint,
        (false, true),
    );
    // The bottom bracket's shell.
    b.lathe(
        bb,
        &[(0.021, -0.04), (0.021, 0.04), (0.012, 0.04), (0.012, -0.04)],
        10,
        (0.0, TAU),
        0.0,
        paint,
        false,
    );
    // The fork's crown, across the top of the blades.
    let crown = steer(CROWN_Y + 0.004);
    b.tube(
        &[
            ([crown[0], crown[1], -0.03], 0.0125, 0.0125),
            ([crown[0], crown[1], 0.03], 0.0125, 0.0125),
        ],
        Shape::Round,
        UP,
        FWD,
        8,
        paint,
        (true, true),
    );
    for side in [1.0f32, -1.0] {
        // Slim seat stays from the seat tube to the dropouts.
        b.tube(
            &[
                ([-0.158, 0.742, side * 0.012], 0.0065, 0.0065),
                ([REAR_X + 0.01, HUB_Y + 0.01, side * 0.058], 0.006, 0.006),
            ],
            Shape::Round,
            UP,
            RIGHT,
            6,
            paint,
            (false, false),
        );
        // Chain stays, a little deeper than the seat stays.
        b.tube(
            &[
                ([BB[0] - 0.016, BB[1] + 0.004, side * 0.034], 0.011, 0.0085),
                ([REAR_X + 0.01, HUB_Y - 0.006, side * 0.058], 0.0075, 0.0065),
            ],
            Shape::Round,
            UP,
            RIGHT,
            6,
            paint,
            (false, false),
        );
        // The dropout round the axle.
        b.lathe(
            [REAR_X, HUB_Y, side * 0.062],
            &[
                (0.015, -0.004),
                (0.015, 0.004),
                (0.007, 0.004),
                (0.007, -0.004),
            ],
            10,
            (0.0, TAU),
            0.0,
            paint,
            false,
        );
        // Slender fork blades, straight with a little rake at the foot.
        let root = steer(CROWN_Y + 0.004);
        let mid = steer(0.56);
        b.tube(
            &curve(
                &[
                    ([root[0], root[1], side * 0.03], 0.0115, 0.0115),
                    ([mid[0] + 0.014, 0.56, side * 0.047], 0.0095, 0.0095),
                    ([FRONT_X, HUB_Y, side * 0.054], 0.0075, 0.0075),
                ],
                3,
            ),
            Shape::Round,
            FWD,
            RIGHT,
            8,
            paint,
            (false, true),
        );
    }
}

/// The cockpit: a round stem and round bar over the same hoods and levers
/// as the aero bike's.
pub(super) fn cockpit(b: &mut Builder) {
    b.m.mat = MAT_GLOSS;
    let head_top = steer(0.85);
    let cap = steer(0.872);
    // Spacers and the top cap.
    b.tube(
        &[
            ([head_top[0], head_top[1], 0.0], 0.0165, 0.0165),
            ([cap[0], cap[1], 0.0], 0.0165, 0.0165),
        ],
        Shape::Round,
        FWD,
        RIGHT,
        8,
        CARBON,
        (false, true),
    );
    // A round stem forward from the steerer, to the bar's clamp.
    let stem = steer(0.862);
    b.tube(
        &[
            ([stem[0] - 0.012, 0.862, 0.0], 0.0175, 0.0175),
            ([0.494, 0.864, 0.0], 0.0125, 0.0155),
        ],
        Shape::Round,
        UP,
        RIGHT,
        8,
        STEEL,
        (true, false),
    );
    // The bar's round tops, out to where the hoods start.
    let tops: Vec<Station> = [
        ([0.503, 0.8635, -0.165], 0.0112, 0.0112),
        ([0.494, 0.864, -0.07], 0.0112, 0.0112),
        ([0.494, 0.864, 0.07], 0.0112, 0.0112),
        ([0.503, 0.8635, 0.165], 0.0112, 0.0112),
    ]
    .to_vec();
    b.m.mat = MAT_MATT;
    b.tube(
        &curve(&tops, 3),
        Shape::Round,
        FWD,
        UP,
        8,
        TAPE,
        (true, true),
    );
    drops(b);
}
