//! The renderer's world space.
//!
//! The app places things with x east, y up and z north (`route::parse_gpx`).
//! Those three axes make a left-handed frame, and drawing them with the
//! usual right-handed camera maths shows the world mirrored: east on the
//! left when facing north. The renderer works right-handed instead, with
//! x east, y up and z **south**, and turns app positions into it here, once.
//! Kit pieces (glTF, right-handed, +Y up) then load as they are: no piece is
//! mirrored, so lettering on a sign reads the right way round.

use glam::Vec3;

/// An app position or direction (x east, y up, z north) in the renderer's
/// world (x east, y up, z south).
pub fn from_app(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], -p[2])
}

/// A heading as the app gives it (radians clockwise from north, as on a
/// map) to the renderer's yaw about +Y (counter-clockwise from +Z, as glam
/// turns). A piece placed with this yaw faces along the heading.
pub fn yaw_from_heading(heading: f32) -> f32 {
    std::f32::consts::PI - heading
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Quat, Vec4Swizzles};

    #[test]
    fn east_is_on_the_right_facing_north() {
        let eye = Vec3::ZERO;
        let north = from_app([0.0, 0.0, 100.0]);
        let east = from_app([10.0, 0.0, 100.0]);
        let view = Mat4::look_at_rh(eye, north, Vec3::Y);
        let proj = Mat4::perspective_rh(1.0, 1.0, 0.1, 1000.0);
        let clip = proj * view * east.extend(1.0);
        assert!(clip.x / clip.w > 0.0, "east should be right of centre");
        let c = proj * view * north.extend(1.0);
        assert!((c.xy() / c.w).length() < 1e-5);
    }

    #[test]
    fn a_piece_faces_its_heading() {
        // A piece's front is +Z. Heading east (90 degrees) should turn it
        // to face east.
        for (heading, want) in [
            (0.0_f32, [0.0, 0.0, 1.0]),
            (90.0, [1.0, 0.0, 0.0]),
            (180.0, [0.0, 0.0, -1.0]),
            (270.0, [-1.0, 0.0, 0.0]),
        ] {
            let q = Quat::from_rotation_y(yaw_from_heading(heading.to_radians()));
            let front = q * Vec3::Z;
            let want = from_app(want);
            assert!(
                (front - want).length() < 1e-5,
                "{heading}: {front} vs {want}"
            );
        }
    }
}
