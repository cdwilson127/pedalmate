//! What the rider can switch.
//!
//! Every effect is a switch of its own ([`Effect`]). A [`Preset`] fills all
//! of them and the quality knobs ([`Quality`]); the rider may then flip any
//! switch. [`Settings`] keeps only the preset and the flips, so a saved
//! file stays small, and an effect added later follows the preset instead
//! of coming up off. Ray-traced effects need a card with ray queries
//! ([`Caps`]); without one they stay off and say why.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One effect the rider can turn on or off. The order is the order a
/// Settings screen lists them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Shadows,
    AmbientOcclusion,
    LightShafts,
    Reflections,
    AntiAliasing,
    Clouds,
    Grass,
    Trees,
    Bloom,
    MotionBlur,
    LensFlare,
    TracedLight,
    TracedShadows,
    TracedReflections,
}

impl Effect {
    pub const ALL: [Effect; 14] = [
        Effect::Shadows,
        Effect::AmbientOcclusion,
        Effect::LightShafts,
        Effect::Reflections,
        Effect::AntiAliasing,
        Effect::Clouds,
        Effect::Grass,
        Effect::Trees,
        Effect::Bloom,
        Effect::MotionBlur,
        Effect::LensFlare,
        Effect::TracedLight,
        Effect::TracedShadows,
        Effect::TracedReflections,
    ];

    /// The effect's bit in the shaders' feature word. Never renumber: the
    /// shaders test these values.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    pub fn label(self) -> &'static str {
        match self {
            Effect::Shadows => "Shadows",
            Effect::AmbientOcclusion => "Ambient occlusion",
            Effect::LightShafts => "Light shafts and mist",
            Effect::Reflections => "Wet-road reflections",
            Effect::AntiAliasing => "Smooth edges (TAA)",
            Effect::Clouds => "Clouds",
            Effect::Grass => "Grass",
            Effect::Trees => "Trees and undergrowth",
            Effect::Bloom => "Glow",
            Effect::MotionBlur => "Motion blur",
            Effect::LensFlare => "Lens flare",
            Effect::TracedLight => "Ray-traced light",
            Effect::TracedShadows => "Ray-traced shadows",
            Effect::TracedReflections => "Ray-traced reflections",
        }
    }

    /// One line for the Settings screen: what turning it on gives.
    pub fn help(self) -> &'static str {
        match self {
            Effect::Shadows => "The sun's shadows from trees, walls, riders and hills.",
            Effect::AmbientOcclusion => "Soft darkening where things meet.",
            Effect::LightShafts => "Sunbeams through trees and haze, and mist in the valleys.",
            Effect::Reflections => "The world mirrored in a wet road.",
            Effect::AntiAliasing => "Smooths jagged edges and shimmer over frames.",
            Effect::Clouds => "Moving clouds that shade the land.",
            Effect::Grass => "Grass blades that move in the wind.",
            Effect::Trees => "Trees, shrubs, ferns and rocks.",
            Effect::Bloom => "Bright light glows softly.",
            Effect::MotionBlur => "Blur from speed, as a camera sees it.",
            Effect::LensFlare => "Glare when looking into the sun.",
            Effect::TracedLight => {
                "Sky and bounce light from traced rays: woods darken, crowns shade themselves."
            }
            Effect::TracedShadows => "Soft shadows near you that sharpen where they touch.",
            Effect::TracedReflections => "Puddles mirror what is really there, on screen or not.",
        }
    }

    pub fn needs_ray_queries(self) -> bool {
        matches!(
            self,
            Effect::TracedLight | Effect::TracedShadows | Effect::TracedReflections
        )
    }

    /// Why the card can't do it, if it can't: for a greyed-out switch.
    pub fn unavailable(self, caps: &Caps) -> Option<&'static str> {
        (self.needs_ray_queries() && !caps.ray_queries)
            .then_some("This graphics card or its driver has no ray tracing (Vulkan ray queries).")
    }
}

/// A set of effects: one bit each, as the shaders read them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Effects(u32);

impl Effects {
    pub const NONE: Effects = Effects(0);

    pub fn of(list: &[Effect]) -> Effects {
        Effects(list.iter().fold(0, |b, e| b | e.bit()))
    }

    pub fn all() -> Effects {
        Effects::of(&Effect::ALL)
    }

    pub fn has(self, e: Effect) -> bool {
        self.0 & e.bit() != 0
    }

    pub fn with(self, e: Effect, on: bool) -> Effects {
        if on {
            Effects(self.0 | e.bit())
        } else {
            Effects(self.0 & !e.bit())
        }
    }

    pub fn without(self, list: &[Effect]) -> Effects {
        list.iter().fold(self, |s, &e| s.with(e, false))
    }

    /// The word the shaders test (`has(F_...)`).
    pub fn bits(self) -> u32 {
        self.0
    }

    pub fn iter(self) -> impl Iterator<Item = Effect> {
        Effect::ALL.into_iter().filter(move |&e| self.has(e))
    }
}

const TRACED: [Effect; 3] = [
    Effect::TracedLight,
    Effect::TracedShadows,
    Effect::TracedReflections,
];

/// The quality ladder. Light mode (the app's OpenGL renderer) sits below
/// all of these and is chosen apart from them.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
    Epic,
}

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::Low,
        Preset::Medium,
        Preset::High,
        Preset::Ultra,
        Preset::Epic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Low => "Low",
            Preset::Medium => "Medium",
            Preset::High => "High",
            Preset::Ultra => "Ultra",
            Preset::Epic => "Epic",
        }
    }

    /// The switches this preset turns on. Ultra and Epic include the traced
    /// effects: measured on the spike at 2560x1440 they cost nothing on
    /// Ultra (RTX 5080 8.52 -> 7.92 ms, RX 9070 XT 14.10 -> 14.14 ms), since
    /// the first shadow cascade and GTAO drop out. High leaves them off:
    /// there they add 1.25 ms on the RX 9070 XT.
    pub fn effects(self) -> Effects {
        match self {
            Preset::Low => Effects::of(&[
                Effect::Shadows,
                Effect::AntiAliasing,
                Effect::Grass,
                Effect::Trees,
                Effect::Bloom,
            ]),
            Preset::Medium => Effects::all()
                .without(&[Effect::Reflections, Effect::MotionBlur])
                .without(&TRACED),
            Preset::High => Effects::all().without(&TRACED),
            Preset::Ultra | Preset::Epic => Effects::all(),
        }
    }

    pub fn quality(self) -> Quality {
        match self {
            Preset::Low => Quality {
                render_scale: 0.75,
                shadow_res: 1024,
                shadow_distance: 250.0,
                grass_reach: 45.0,
                grass_full: 12.0,
                grass_density: 0.5,
                tree_lod: [20.0, 120.0, 1500.0],
                wall_reach: 250.0,
                light_shaft_reach: 0.0,
                ao_radius: 1.0,
                cloud_div: 2,
            },
            Preset::Medium => Quality {
                render_scale: 1.0,
                shadow_res: 2048,
                shadow_distance: 400.0,
                grass_reach: 100.0,
                grass_full: 26.0,
                grass_density: 0.75,
                tree_lod: [30.0, 180.0, 2500.0],
                wall_reach: 400.0,
                light_shaft_reach: 160.0,
                ao_radius: 1.2,
                cloud_div: 2,
            },
            Preset::High => Quality {
                render_scale: 1.0,
                shadow_res: 2048,
                shadow_distance: 550.0,
                grass_reach: 150.0,
                grass_full: 42.0,
                grass_density: 1.0,
                tree_lod: [45.0, 250.0, 3500.0],
                wall_reach: 550.0,
                light_shaft_reach: 300.0,
                ao_radius: 1.4,
                cloud_div: 2,
            },
            Preset::Ultra => Quality {
                render_scale: 1.0,
                shadow_res: 4096,
                shadow_distance: 700.0,
                grass_reach: 220.0,
                grass_full: 64.0,
                grass_density: 1.0,
                tree_lod: [60.0, 450.0, 4500.0],
                wall_reach: 700.0,
                light_shaft_reach: 380.0,
                ao_radius: 1.6,
                cloud_div: 2,
            },
            Preset::Epic => Quality {
                render_scale: 1.0,
                shadow_res: 4096,
                shadow_distance: 1000.0,
                grass_reach: 300.0,
                grass_full: 90.0,
                grass_density: 1.0,
                tree_lod: [90.0, 700.0, 6000.0],
                wall_reach: 900.0,
                light_shaft_reach: 500.0,
                ao_radius: 1.8,
                cloud_div: 1,
            },
        }
    }
}

/// The knobs a preset sets. Distances are metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// The 3D view is drawn at this share of the window's size.
    pub render_scale: f32,
    pub shadow_res: u32,
    pub shadow_distance: f32,
    pub grass_reach: f32,
    /// Grass is at full density out to here, then thins to `grass_reach`.
    pub grass_full: f32,
    pub grass_density: f32,
    /// Trees: full model, lighter model and card out to these distances.
    pub tree_lod: [f32; 3],
    /// Walls and other small objects are drawn out to here.
    pub wall_reach: f32,
    /// Light shafts and mist are marched out to here (0: off).
    pub light_shaft_reach: f32,
    pub ao_radius: f32,
    /// Clouds are marched at 1/cloud_div of the width and height.
    pub cloud_div: u32,
}

/// What the graphics card can do, worked out once from the adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    /// Vulkan ray queries (wgpu's `EXPERIMENTAL_RAY_QUERY`).
    pub ray_queries: bool,
    /// GPU timestamps, for the per-part frame times.
    pub timestamps: bool,
}

/// The rider's choice: a preset, and any switches flipped from it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub preset: Preset,
    /// Only the switches that differ from the preset.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    flipped: BTreeMap<Effect, bool>,
}

impl Settings {
    pub fn new(preset: Preset) -> Settings {
        Settings {
            preset,
            flipped: BTreeMap::new(),
        }
    }

    /// Choosing a preset starts again from it: flips are cleared.
    pub fn choose(&mut self, preset: Preset) {
        *self = Settings::new(preset);
    }

    /// Whether the rider wants the effect on, before the card has its say.
    pub fn wants(&self, e: Effect) -> bool {
        self.flipped
            .get(&e)
            .copied()
            .unwrap_or_else(|| self.preset.effects().has(e))
    }

    /// Turn one effect on or off. A switch set back to the preset's own
    /// value is no longer a flip.
    pub fn set(&mut self, e: Effect, on: bool) {
        if self.preset.effects().has(e) == on {
            self.flipped.remove(&e);
        } else {
            self.flipped.insert(e, on);
        }
    }

    /// The preset with flips shows as "Custom" on the Settings screen.
    pub fn is_custom(&self) -> bool {
        !self.flipped.is_empty()
    }

    /// What is drawn: the rider's choice, less what the card can't do.
    pub fn effects(&self, caps: &Caps) -> Effects {
        Effect::ALL
            .into_iter()
            .filter(|&e| self.wants(e) && e.unavailable(caps).is_none())
            .fold(Effects::NONE, |s, e| s.with(e, true))
    }

    pub fn quality(&self) -> Quality {
        self.preset.quality()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RT: Caps = Caps {
        ray_queries: true,
        timestamps: true,
    };
    const NO_RT: Caps = Caps {
        ray_queries: false,
        timestamps: true,
    };

    #[test]
    fn bits_match_the_shaders() {
        // The values the spike's shaders and the renderer's own test.
        let want = [
            1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192,
        ];
        for (e, b) in Effect::ALL.iter().zip(want) {
            assert_eq!(e.bit(), b, "{e:?}");
        }
    }

    #[test]
    fn presets_climb() {
        // Each preset turns on at least what the one below it does, and
        // its knobs reach at least as far.
        for w in Preset::ALL.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            assert_eq!(
                lo.effects().bits() & !hi.effects().bits(),
                0,
                "{lo:?} -> {hi:?}"
            );
            let (a, b) = (lo.quality(), hi.quality());
            assert!(a.shadow_distance <= b.shadow_distance);
            assert!(a.grass_reach <= b.grass_reach);
            assert!(a.tree_lod[2] <= b.tree_lod[2]);
            assert!(a.light_shaft_reach <= b.light_shaft_reach);
        }
    }

    #[test]
    fn traced_effects_only_where_the_card_has_them() {
        let s = Settings::new(Preset::Ultra);
        assert!(s.effects(&RT).has(Effect::TracedLight));
        let without = s.effects(&NO_RT);
        assert!(TRACED.iter().all(|&e| !without.has(e)));
        // The rest of Ultra stays.
        assert!(without.has(Effect::Shadows) && without.has(Effect::Reflections));
        assert!(Effect::TracedShadows.unavailable(&NO_RT).is_some());
        assert!(Effect::Shadows.unavailable(&NO_RT).is_none());
    }

    #[test]
    fn flips_are_kept_apart_from_the_preset() {
        let mut s = Settings::new(Preset::High);
        assert!(!s.is_custom());
        s.set(Effect::MotionBlur, false);
        s.set(Effect::TracedShadows, true);
        assert!(s.is_custom());
        let e = s.effects(&RT);
        assert!(!e.has(Effect::MotionBlur) && e.has(Effect::TracedShadows));
        // Setting a switch back to the preset's value un-flips it.
        s.set(Effect::MotionBlur, true);
        s.set(Effect::TracedShadows, false);
        assert!(!s.is_custom());
        // Choosing a preset starts again.
        s.set(Effect::Grass, false);
        s.choose(Preset::Ultra);
        assert_eq!(s, Settings::new(Preset::Ultra));
    }

    #[test]
    fn saved_settings_round_trip_and_stay_small() {
        let mut s = Settings::new(Preset::Ultra);
        s.set(Effect::LensFlare, false);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(json, r#"{"preset":"ultra","flipped":{"lens_flare":false}}"#);
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        // An untouched preset saves as just its name; a file from before
        // any flips existed still reads.
        let plain = Settings::new(Preset::Low);
        assert_eq!(
            serde_json::to_string(&plain).unwrap(),
            r#"{"preset":"low"}"#
        );
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{"preset":"low"}"#).unwrap(),
            plain
        );
    }

    #[test]
    fn every_effect_has_words() {
        for e in Effect::ALL {
            assert!(!e.label().is_empty() && e.help().ends_with('.'), "{e:?}");
        }
    }
}
