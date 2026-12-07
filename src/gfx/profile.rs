//! What each graphics quality draws: one set of values per quality.
//!
//! Every difference between the qualities is a value here, and the
//! renderer and the land and scenery builders read these values rather than
//! asking which quality is chosen. Ultra is the same land and scenery as
//! High, drawn further and more densely: a real-world route (heights from a
//! survey, land cover from a map) goes through the same values unchanged.

use super::flora::{Cover, Spot};
use super::Quality;

/// Land at least this thick with forest (`Spot::forest`) counts as forest
/// for `Density`; thinner is open land.
pub const FOREST: f64 = 0.35;

/// How densely things grow and stand on each kind of land cover, as a
/// multiple of High's. Placement stays the same: more of the same kinds
/// in the same places, never something new.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Density {
    /// Trees in woods and forest.
    pub forest: f64,
    /// Trees out on open land: meadows, by the road, at the forest's edge.
    pub open: f64,
    /// Bushes (undergrowth and scrub).
    pub bushes: f64,
    /// Loose rocks.
    pub rocks: f64,
}

impl Density {
    /// High's density (and Medium's and Low's): one of each.
    pub const ONE: Density = Density {
        forest: 1.0,
        open: 1.0,
        bushes: 1.0,
        rocks: 1.0,
    };
    /// The most of any cover, for how many extra places to try.
    pub fn most(&self) -> f64 {
        self.forest.max(self.open).max(self.bushes).max(self.rocks)
    }
    /// The density of `cover` on `spot`'s land.
    pub fn of(&self, cover: Cover, spot: &Spot) -> f64 {
        match cover {
            Cover::Tree if spot.forest >= FOREST => self.forest,
            Cover::Tree => self.open,
            Cover::Bush => self.bushes,
            Cover::Rock => self.rocks,
        }
    }
}

/// Shading that brings out the shape of the land.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relief {
    /// How strongly valleys and hollows are darkened and ridges lifted
    /// (0: not at all).
    pub shade: f32,
    /// Hills and mountains cast their shadows across the land beyond the
    /// shadow maps' reach, out to the horizon.
    pub far_shadows: bool,
}

impl Relief {
    pub const NONE: Relief = Relief {
        shade: 0.0,
        far_shadows: false,
    };
}

/// Everything a quality draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    /// Anti-aliasing samples of the 3D view (0: none).
    pub msaa: i32,
    /// Texels across each shadow map (0: no shadows).
    pub shadow_res: i32,
    /// The two shadow cascades: how far ahead of the camera each is
    /// centred and its half size (metres).
    pub cascades: [(f32, f32); 2],
    /// The share of the view's width and height the world is drawn at.
    pub render_scale: f32,
    /// Where trees change from their full meshes to cards (metres).
    pub tree_card: f32,
    /// Objects further than this are not drawn (lost in the haze).
    pub far_cull: f32,
    /// Distant forest thins out from here on (metres) ...
    pub thin_from: f32,
    /// ... until this share of its trees is gone at `far_cull`.
    pub thin_by: f32,
    /// Bushes and rocks are not drawn beyond this (metres).
    pub small_cull: f32,
    /// Levels of the blur pyramid (bloom and the frosted glass).
    pub blur_levels: usize,
    /// The cheaper downsampling filter for the blur pyramid.
    pub cheap_blur: bool,
    /// Samples along each light shaft (0: no light shafts).
    pub ray_samples: i32,
    /// Grass tufts in all, and the sides of the dense patch round the
    /// camera and of the sparse one beyond it (metres).
    pub grass: usize,
    pub grass_patch: f32,
    pub grass_ring: f32,
    /// Riders drawn in full detail, and in all (before `--cap`).
    pub crowd_full: usize,
    pub crowd_cap: usize,
    /// Trees, bushes and rocks per land cover.
    pub density: Density,
    pub relief: Relief,
    /// The haze, as a share of the scenery's own: below 1 the land shows
    /// clearer further off.
    pub haze: f32,
}

/// High: the reference the others are measured against.
const HIGH: Profile = Profile {
    msaa: 4,
    shadow_res: 2048,
    cascades: [(26.0, 40.0), (185.0, 230.0)],
    render_scale: 1.0,
    tree_card: 300.0,
    far_cull: 1600.0,
    thin_from: 400.0,
    thin_by: 0.6,
    small_cull: 600.0,
    blur_levels: 6,
    cheap_blur: false,
    ray_samples: 28,
    grass: 30_000,
    grass_patch: 60.0,
    grass_ring: 104.0,
    crowd_full: 6,
    crowd_cap: 20,
    density: Density::ONE,
    relief: Relief::NONE,
    haze: 1.0,
};

const MEDIUM: Profile = Profile {
    msaa: 2,
    shadow_res: 1024,
    tree_card: 200.0,
    blur_levels: 5,
    cheap_blur: true,
    ray_samples: 16,
    grass: 13_000,
    ..HIGH
};

/// No shadows, grass, anti-aliasing or light shafts, and the world drawn at
/// a lower resolution and scaled up (2/3 is under half the pixels).
const LOW: Profile = Profile {
    msaa: 0,
    shadow_res: 0,
    render_scale: 2.0 / 3.0,
    tree_card: 150.0,
    blur_levels: 4,
    cheap_blur: true,
    ray_samples: 0,
    grass: 0,
    crowd_full: 2,
    crowd_cap: 6,
    ..HIGH
};

/// Ultra: for strong graphics cards. The land's shape shows from the road
/// to the horizon (hills shade valleys and cast their shadows far off),
/// sharper shadows reach further, full trees stand twice as far out and
/// more of them, and the meadow is thicker and wider.
const ULTRA: Profile = Profile {
    shadow_res: 4096,
    cascades: [(34.0, 52.0), (330.0, 400.0)],
    tree_card: 600.0,
    far_cull: 2000.0,
    thin_from: 900.0,
    thin_by: 0.2,
    small_cull: 1000.0,
    grass: 80_000,
    grass_patch: 84.0,
    grass_ring: 160.0,
    density: Density {
        forest: 2.2,
        open: 2.5,
        bushes: 2.0,
        rocks: 1.6,
    },
    relief: Relief {
        shade: 2.0,
        far_shadows: true,
    },
    haze: 0.5,
    ..HIGH
};

impl Quality {
    /// What this quality draws.
    pub fn profile(self) -> Profile {
        match self {
            Quality::Low => LOW,
            Quality::Medium => MEDIUM,
            Quality::High => HIGH,
            Quality::Ultra => ultra(),
        }
    }
}

/// Ultra's profile. For comparing pictures, `VELOFORGE_ULTRA_SKIP` takes
/// parts of it back to High's (a comma-separated list of `relief`,
/// `haze`, `shadows`, `trees` and `grass`).
fn ultra() -> Profile {
    static SKIP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let skip = SKIP.get_or_init(|| std::env::var("VELOFORGE_ULTRA_SKIP").unwrap_or_default());
    let mut p = ULTRA;
    for part in skip.split(',').map(str::trim) {
        match part {
            "relief" => p.relief = HIGH.relief,
            "haze" => p.haze = HIGH.haze,
            "shadows" => (p.shadow_res, p.cascades) = (HIGH.shadow_res, HIGH.cascades),
            "trees" => {
                p.tree_card = HIGH.tree_card;
                p.far_cull = HIGH.far_cull;
                p.thin_from = HIGH.thin_from;
                p.thin_by = HIGH.thin_by;
                p.small_cull = HIGH.small_cull;
                p.density = HIGH.density;
            }
            "grass" => {
                (p.grass, p.grass_patch, p.grass_ring) =
                    (HIGH.grass, HIGH.grass_patch, HIGH.grass_ring)
            }
            _ => {}
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Low, Medium and High are what they were before Ultra: Ultra is
    /// opt-in and changes nothing else.
    #[test]
    fn the_other_qualities_are_unchanged() {
        let m = Quality::Medium.profile();
        assert_eq!(
            (
                m.msaa,
                m.shadow_res,
                m.tree_card,
                m.blur_levels,
                m.ray_samples,
                m.grass
            ),
            (2, 1024, 200.0, 5, 16, 13_000)
        );
        let h = Quality::High.profile();
        assert_eq!(
            (
                h.msaa,
                h.shadow_res,
                h.tree_card,
                h.blur_levels,
                h.ray_samples,
                h.grass
            ),
            (4, 2048, 300.0, 6, 28, 30_000)
        );
        let l = Quality::Low.profile();
        assert_eq!(
            (l.msaa, l.shadow_res, l.tree_card, l.blur_levels, l.grass),
            (0, 0, 150.0, 4, 0)
        );
        for q in [Quality::Low, Quality::Medium, Quality::High] {
            let p = q.profile();
            assert_eq!(p.density, Density::ONE);
            assert_eq!(p.relief, Relief::NONE);
            assert_eq!(p.haze, 1.0);
            assert_eq!(p.cascades, [(26.0, 40.0), (185.0, 230.0)]);
            assert_eq!(
                (p.far_cull, p.thin_from, p.thin_by, p.small_cull),
                (1600.0, 400.0, 0.6, 600.0)
            );
            assert_eq!((p.grass_patch, p.grass_ring), (60.0, 104.0));
        }
    }

    /// Ultra draws at least as much as High of everything.
    #[test]
    fn ultra_is_more_of_high() {
        let (u, h) = (ULTRA, HIGH);
        assert!(u.shadow_res >= h.shadow_res && u.tree_card >= h.tree_card);
        assert!(u.far_cull >= h.far_cull && u.thin_by <= h.thin_by);
        assert!(u.grass >= h.grass && u.grass_patch >= h.grass_patch);
        for (a, b) in u.cascades.iter().zip(&h.cascades) {
            assert!(a.0 >= b.0 && a.1 >= b.1);
        }
        let d = u.density;
        assert!(d.forest >= 1.0 && d.open >= 1.0 && d.bushes >= 1.0 && d.rocks >= 1.0);
    }
}
