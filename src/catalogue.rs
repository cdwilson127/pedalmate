//! What a rider can wear and ride: the jersey designs, the frames and the
//! wheels, and what unlocks each. Pure: no screen, no GL, nothing stored.
//!
//! Ids never change, are never reused and match the drawing code (a design
//! is a number in the jersey shader, a frame and a wheel set a model in
//! `gfx`); a pinned test guards them. What is open is worked out from the
//! rider's level and awards every time (`Reach`), so it cannot get out of
//! step with them. Names are invented, and so are the designs.
//!
//! How a frame or a wheel set rides is here too: a mass change in kg and a
//! drag factor (`Gear`). Today's four (classic and aero frames, shallow alloy
//! and deep wheels) are neutral: +0 kg, drag x1.000, so they ride as they
//! always have. Only the climbing frame and the two newer wheel sets differ,
//! by about 1 to 1.5 per cent in all (see `effect`).

use crate::awards;
use crate::earn::Progress;
use crate::ride::{virtual_speed, Physics};
use crate::xp;

/// What opens an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    /// Reaching this level (1 is everyone).
    Level(u32),
    /// Earning this award (an id from `awards::AWARDS`).
    Award(&'static str),
}

impl Unlock {
    /// What to tell a rider whose item is locked: "Level 12", or the
    /// award's name.
    pub fn label(self) -> String {
        match self {
            Unlock::Level(n) => format!("Level {n}"),
            Unlock::Award(id) => awards::AWARDS
                .iter()
                .find(|a| a.id == id)
                .map_or_else(|| id.to_string(), |a| a.name.to_string()),
        }
    }
}

/// One thing to wear or ride. `kg` and `drag` are how a frame or a wheel set
/// rides: its mass change in kg and the factor it puts on the rider's `cda`
/// (a jersey design has neither).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub id: u8,
    pub name: &'static str,
    pub unlock: Unlock,
    pub kg: f32,
    pub drag: f32,
}

const fn item(id: u8, name: &'static str, unlock: Unlock) -> Item {
    Item {
        id,
        name,
        unlock,
        kg: 0.0,
        drag: 1.0,
    }
}

/// `item` that rides differently from today's bikes.
const fn rides(id: u8, name: &'static str, unlock: Unlock, kg: f32, drag: f32) -> Item {
    Item {
        id,
        name,
        unlock,
        kg,
        drag,
    }
}

use Unlock::{Award, Level};

/// The jersey designs. Each is drawn in the rider's jersey colour and a
/// second colour (see `JERSEY_PATTERN` in `gfx/shaders.rs`); 0 is the plain
/// jersey riders have always had.
pub const DESIGNS: [Item; 10] = [
    item(0, "Plain", Level(1)),
    item(1, "Hoops", Level(2)),
    item(2, "Chest band", Level(4)),
    item(3, "Side panels", Level(7)),
    item(4, "Pinstripes", Level(10)),
    item(5, "Chevron", Level(15)),
    item(6, "Sash", Level(20)),
    item(7, "Fade", Level(30)),
    item(8, "Yoke", Award("ride_100km")),
    item(9, "Halves", Award("others_50")),
];

/// The frames: today's two for everyone (neutral, as always), and a light
/// climbing frame: 0.7 kg lighter, 0.9 per cent more drag.
pub const FRAMES: [Item; 3] = [
    item(0, "Classic", Level(1)),
    item(1, "Aero", Level(1)),
    rides(2, "Climbing", Award("climb_ride_1000"), -0.7, 1.009),
];

/// The wheels: today's two for everyone (the classic bike's shallow alloy
/// and the aero bike's deep ones), a 30 mm carbon pair and light
/// low-profile climbing wheels. Any wheels fit any frame. The carbon pair
/// sits about halfway between today's and the climbing wheels: 0.3 kg
/// lighter and 0.4 per cent more drag, against the climbing wheels' 0.6 kg
/// and 0.7 per cent.
pub const WHEELS: [Item; 4] = [
    item(0, "Shallow alloy", Level(1)),
    rides(1, "30 mm carbon", Level(12), -0.3, 1.004),
    item(2, "Deep carbon", Level(1)),
    rides(3, "Climbing wheels", Award("climb_8848"), -0.6, 1.007),
];

/// The frame ids by name, as the kit block and the drawing code have them.
pub const CLASSIC: u8 = 0;
pub const AERO: u8 = 1;
pub const CLIMBING: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Design,
    Frame,
    Wheels,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Design, Kind::Frame, Kind::Wheels];

    pub fn items(self) -> &'static [Item] {
        match self {
            Kind::Design => &DESIGNS,
            Kind::Frame => &FRAMES,
            Kind::Wheels => &WHEELS,
        }
    }

    pub fn get(self, id: u8) -> Option<&'static Item> {
        self.items().iter().find(|i| i.id == id)
    }
}

/// The wheels a frame comes with: what each has always ridden on. The
/// climbing frame has no history, and takes an open set (the climbing
/// wheels are an award's, and are chosen on purpose).
pub fn default_wheels(frame: u8) -> u8 {
    match frame {
        CLASSIC | CLIMBING => 0,
        _ => 2,
    }
}

/// What a frame and wheels do to the physics together: kg added to the
/// bike's mass, and the factor on the rider's `cda`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gear {
    pub kg: f32,
    pub drag: f32,
}

impl Gear {
    /// Today's bikes: no change.
    pub const NEUTRAL: Gear = Gear { kg: 0.0, drag: 1.0 };
}

/// The gear of a frame and a set of wheels. An id this app does not have
/// rides as today's bikes do.
pub fn gear(frame: u8, wheels: u8) -> Gear {
    let of = |k: Kind, id: u8| k.get(id).map_or((0.0, 1.0), |i| (i.kg, i.drag));
    let (fk, fd) = of(Kind::Frame, frame);
    let (wk, wd) = of(Kind::Wheels, wheels);
    Gear {
        kg: fk + wk,
        drag: fd * wd,
    }
}

/// The flat road speed and the climb the effects are worked out at, and the
/// rider they are worked out for.
const FLAT_KMH: f64 = 35.0;
const CLIMB_PERCENT: f64 = 7.0;
const CLIMB_WATTS: f32 = 300.0;

/// A rider of 75 kg on a 9 kg bike, `cda` 0.32, `crr` 0.004: the defaults.
fn reference(g: Gear) -> Physics {
    Physics {
        mass: 75.0 + 9.0,
        cda: 0.32,
        crr: 0.004,
        trainer_speed: false,
        drafting: false,
        flat_workouts: false,
        ease_low_cadence: false,
    }
    .with_gear(g)
}

/// What gear does against today's bikes, by the physics of `virtual_speed`
/// itself: how much faster up a 7 % climb at 300 W, and how much more
/// power 35 km/h on the flat takes. Both in per cent: plus is faster, or
/// more power.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    pub climb_pct: f64,
    pub flat_pct: f64,
}

/// The speed `virtual_speed` settles at (m/s).
fn steady_speed(power: f32, grade: f64, phys: &Physics) -> f64 {
    let (mut lo, mut hi) = (1.5, 30.0);
    for _ in 0..60 {
        let v = (lo + hi) / 2.0;
        if virtual_speed(v, power, grade, phys, 1.0) > v {
            lo = v;
        } else {
            hi = v;
        }
    }
    (lo + hi) / 2.0
}

/// The power (W) that holds `speed` m/s on a flat road.
fn steady_power(speed: f64, phys: &Physics) -> f64 {
    let (mut lo, mut hi) = (0.0f32, 2000.0f32);
    for _ in 0..60 {
        let p = (lo + hi) / 2.0;
        if virtual_speed(speed, p, 0.0, phys, 1.0) > speed {
            hi = p;
        } else {
            lo = p;
        }
    }
    ((lo + hi) / 2.0) as f64
}

pub fn effect(g: Gear) -> Effect {
    let (base, with) = (reference(Gear::NEUTRAL), reference(g));
    let flat = FLAT_KMH / 3.6;
    Effect {
        climb_pct: (steady_speed(CLIMB_WATTS, CLIMB_PERCENT, &with)
            / steady_speed(CLIMB_WATTS, CLIMB_PERCENT, &base)
            - 1.0)
            * 100.0,
        flat_pct: (steady_power(flat, &with) / steady_power(flat, &base) - 1.0) * 100.0,
    }
}

/// `effect` in words, to a tenth of a per cent: "about 1.2% faster up a 7%
/// climb, about 1.1% more effort at 35 km/h". An effect under a twentieth of
/// a per cent is left out, and none at all reads "rides as today's bikes do".
pub fn describe(g: Gear) -> String {
    let e = effect(g);
    let tenth = |x: f64| (x * 10.0).round() / 10.0;
    let (climb, flat) = (tenth(e.climb_pct), tenth(e.flat_pct));
    let mut parts = Vec::new();
    if climb != 0.0 {
        let how = if climb > 0.0 { "faster" } else { "slower" };
        parts.push(format!(
            "about {:.1}% {how} up a {CLIMB_PERCENT}% climb",
            climb.abs()
        ));
    }
    if flat != 0.0 {
        let how = if flat > 0.0 { "more" } else { "less" };
        parts.push(format!(
            "about {:.1}% {how} effort at {FLAT_KMH} km/h",
            flat.abs()
        ));
    }
    if parts.is_empty() {
        "rides as today's bikes do".to_string()
    } else {
        parts.join(", ")
    }
}

/// How far a rider has got: their level and the awards they hold. What is
/// open follows from this alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    pub level: u32,
    pub awards: Vec<&'static str>,
}

impl Reach {
    #[cfg(test)]
    pub fn new(level: u32, awards: &[&'static str]) -> Reach {
        Reach {
            level,
            awards: awards.to_vec(),
        }
    }

    pub fn of(p: &Progress) -> Reach {
        Reach {
            level: xp::level_for(p.total_xp),
            awards: p.awards.iter().map(|e| e.award.id).collect(),
        }
    }

    pub fn opens(&self, u: Unlock) -> bool {
        match u {
            Unlock::Level(n) => self.level >= n,
            Unlock::Award(id) => self.awards.contains(&id),
        }
    }
}

/// Whether the rider may choose item `id` of `kind`.
pub fn is_open(kind: Kind, id: u8, reach: &Reach) -> bool {
    kind.get(id).is_some_and(|i| reach.opens(i.unlock))
}

/// What a saved choice means today: `id` if it exists and is open, else
/// `fallback` (a hand-edited file cannot wear what it has not earned).
pub fn allowed(kind: Kind, id: u8, reach: &Reach, fallback: u8) -> u8 {
    if is_open(kind, id, reach) {
        id
    } else {
        fallback
    }
}

/// What `after` opens that `before` did not: for the finish window's
/// level-up. A ride that climbs several levels lists them all.
pub fn newly_open(before: &Reach, after: &Reach) -> Vec<(Kind, &'static Item)> {
    Kind::ALL
        .into_iter()
        .flat_map(|k| k.items().iter().map(move |i| (k, i)))
        .filter(|(_, i)| after.opens(i.unlock) && !before.opens(i.unlock))
        .collect()
}

/// A rider's design, frame and wheels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub design: u8,
    pub frame: u8,
    pub wheels: u8,
}

impl Look {
    /// A look from any number, for riders who are not you (crowds, virtual
    /// riders): locks are for the rider, not for how others look. The same
    /// number gives the same look, and the numbers cover the catalogue.
    pub fn from_seed(seed: u64) -> Look {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut next = |n: usize| {
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 11) as usize % n
        };
        Look {
            design: DESIGNS[next(DESIGNS.len())].id,
            frame: FRAMES[next(FRAMES.len())].id,
            wheels: WHEELS[next(WHEELS.len())].id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: &[Item]) -> Vec<u8> {
        items.iter().map(|i| i.id).collect()
    }

    /// Ids, names and unlocks are what riders and other apps have: change
    /// one only by adding a new item at the end.
    #[test]
    fn the_catalogue_is_pinned() {
        let line = |items: &[Item]| {
            items
                .iter()
                .map(|i| format!("{}={}:{:?}", i.id, i.name, i.unlock))
                .collect::<Vec<_>>()
                .join(", ")
        };
        assert_eq!(
            line(&DESIGNS),
            "0=Plain:Level(1), 1=Hoops:Level(2), 2=Chest band:Level(4), \
             3=Side panels:Level(7), 4=Pinstripes:Level(10), 5=Chevron:Level(15), \
             6=Sash:Level(20), 7=Fade:Level(30), 8=Yoke:Award(\"ride_100km\"), \
             9=Halves:Award(\"others_50\")"
        );
        assert_eq!(
            line(&FRAMES),
            "0=Classic:Level(1), 1=Aero:Level(1), 2=Climbing:Award(\"climb_ride_1000\")"
        );
        assert_eq!(
            line(&WHEELS),
            "0=Shallow alloy:Level(1), 1=30 mm carbon:Level(12), 2=Deep carbon:Level(1), \
             3=Climbing wheels:Award(\"climb_8848\")"
        );
        for k in Kind::ALL {
            let n = k.items().len() as u8;
            assert_eq!(ids(k.items()), (0..n).collect::<Vec<_>>(), "{k:?}");
        }
        assert_eq!((CLASSIC, AERO, CLIMBING), (0, 1, 2));
    }

    /// The numbers are what riders feel: change one on purpose, with the
    /// targets below.
    #[test]
    fn the_gear_numbers_are_pinned() {
        let line = |items: &[Item]| {
            items
                .iter()
                .map(|i| format!("{}={}kg x{}", i.name, i.kg, i.drag))
                .collect::<Vec<_>>()
                .join(", ")
        };
        assert_eq!(
            line(&FRAMES),
            "Classic=0kg x1, Aero=0kg x1, Climbing=-0.7kg x1.009"
        );
        assert_eq!(
            line(&WHEELS),
            "Shallow alloy=0kg x1, 30 mm carbon=-0.3kg x1.004, Deep carbon=0kg x1, \
             Climbing wheels=-0.6kg x1.007"
        );
        // Jersey designs have no weight or drag.
        assert!(DESIGNS.iter().all(|d| d.kg == 0.0 && d.drag == 1.0));
    }

    fn base() -> Physics {
        Physics {
            mass: 75.0 + 9.0,
            cda: 0.32,
            crr: 0.004,
            trainer_speed: false,
            drafting: false,
            flat_workouts: false,
            ease_low_cadence: false,
        }
    }

    /// Anyone on today's gear rides exactly as before, to the last digit.
    #[test]
    fn todays_four_pairings_ride_exactly_as_before() {
        for (frame, wheels) in [(CLASSIC, 0), (CLASSIC, 2), (AERO, 0), (AERO, 2)] {
            let g = gear(frame, wheels);
            assert_eq!(g.kg.to_bits(), 0.0f32.to_bits());
            assert_eq!(g.drag.to_bits(), 1.0f32.to_bits());
            for (rider, bike, cda) in [(75.0f32, 9.0f32, 0.32f32), (63.4, 7.3, 0.287)] {
                let before = Physics {
                    mass: rider + bike,
                    cda,
                    ..base()
                };
                let now = before.with_gear(g);
                assert_eq!(now.mass.to_bits(), before.mass.to_bits());
                assert_eq!(now.cda.to_bits(), before.cda.to_bits());
                for (v, w, grade) in [(5.0, 250.0, 3.0), (9.7, 210.0, 0.0), (12.0, 0.0, -4.0)] {
                    assert_eq!(
                        virtual_speed(v, w, grade, &now, 0.1).to_bits(),
                        virtual_speed(v, w, grade, &before, 0.1).to_bits()
                    );
                }
            }
        }
    }

    /// Steady speed on a hill and power on the flat by their own force
    /// balance, written out again here and not by `virtual_speed`.
    fn by_hand(g: Gear) -> (f64, f64) {
        let m = 84.0 + g.kg as f64;
        let cda = 0.32 * g.drag as f64;
        let force = |v: f64, grade: f64| {
            let th = (grade / 100.0).atan();
            m * 9.81 * (th.sin() + 0.004 * th.cos()) + 0.5 * 1.204 * cda * v * v
        };
        let (mut lo, mut hi) = (1.5, 30.0);
        for _ in 0..80 {
            let v = (lo + hi) / 2.0;
            if 300.0 * 0.97 / v > force(v, 7.0) {
                lo = v;
            } else {
                hi = v;
            }
        }
        let v = 35.0 / 3.6;
        (lo, force(v, 0.0) * v / 0.97)
    }

    #[test]
    fn the_climbing_setup_meets_the_targets() {
        let (v0, p0) = by_hand(Gear::NEUTRAL);
        let both = gear(CLIMBING, 3);
        let (v, p) = by_hand(both);
        let (climb, flat) = ((v / v0 - 1.0) * 100.0, (p / p0 - 1.0) * 100.0);
        // About 1 to 1.5 per cent, each way, within half a point.
        assert!((0.75..=1.75).contains(&climb), "climb {climb:.2}%");
        assert!((0.75..=1.75).contains(&flat), "flat {flat:.2}%");
        // `effect` is the same sum done with `virtual_speed`.
        let e = effect(both);
        assert!((e.climb_pct - climb).abs() < 0.02, "{e:?}");
        assert!((e.flat_pct - flat).abs() < 0.02, "{e:?}");
    }

    #[test]
    fn the_carbon_pair_sits_about_halfway_and_no_swap_is_big() {
        let climbing = effect(gear(CLASSIC, 3));
        let carbon = effect(gear(CLASSIC, 1));
        for (mid, full) in [
            (carbon.climb_pct, climbing.climb_pct),
            (carbon.flat_pct, climbing.flat_pct),
        ] {
            assert!(mid > 0.3 * full && mid < 0.7 * full, "{mid} of {full}");
        }
        for frame in 0..FRAMES.len() as u8 {
            for wheels in 0..WHEELS.len() as u8 {
                for g in [gear(frame, 0), gear(CLASSIC, wheels)] {
                    let e = effect(g);
                    assert!(e.climb_pct.abs() <= 1.5 && e.flat_pct.abs() <= 1.5, "{e:?}");
                }
            }
        }
    }

    /// Light is not free: whatever climbs best costs on the flat.
    #[test]
    fn no_setup_is_best_on_both_the_flat_and_the_climb() {
        let all: Vec<(u8, u8, Effect)> = (0..FRAMES.len() as u8)
            .flat_map(|f| (0..WHEELS.len() as u8).map(move |w| (f, w)))
            .map(|(f, w)| (f, w, effect(gear(f, w))))
            .collect();
        let best_climb = all.iter().map(|x| x.2.climb_pct).fold(f64::MIN, f64::max);
        let best_flat = all.iter().map(|x| x.2.flat_pct).fold(f64::MAX, f64::min);
        assert!(best_climb > 1.0 && best_flat.abs() < 1e-9);
        for (f, w, e) in &all {
            assert!(
                !(e.climb_pct > best_climb - 1e-6 && e.flat_pct < best_flat + 1e-6),
                "frame {f} wheels {w} is best on both"
            );
        }
    }

    #[test]
    fn the_garage_says_what_the_physics_does() {
        assert_eq!(describe(Gear::NEUTRAL), "rides as today's bikes do");
        for (frame, wheels) in [(CLASSIC, 0), (AERO, 2)] {
            assert_eq!(describe(gear(frame, wheels)), describe(Gear::NEUTRAL));
        }
        assert_eq!(
            describe(gear(CLIMBING, 3)),
            "about 1.2% faster up a 7% climb, about 1.1% more effort at 35 km/h"
        );
        assert_eq!(
            describe(gear(CLASSIC, 1)),
            "about 0.3% faster up a 7% climb, about 0.3% more effort at 35 km/h"
        );
        assert_eq!(
            describe(gear(CLIMBING, 0)),
            "about 0.7% faster up a 7% climb, about 0.6% more effort at 35 km/h"
        );
        assert_eq!(
            describe(gear(CLASSIC, 3)),
            "about 0.6% faster up a 7% climb, about 0.5% more effort at 35 km/h"
        );
        // Every line is the effect, to a tenth of a per cent, in the right words.
        for f in &FRAMES {
            for w in &WHEELS {
                let g = gear(f.id, w.id);
                let (e, text) = (effect(g), describe(g));
                let tenth = |x: f64| (x * 10.0).round() / 10.0;
                assert_eq!(
                    text.contains("faster"),
                    tenth(e.climb_pct) > 0.0,
                    "{text}: {e:?}"
                );
                assert_eq!(text.contains("more effort"), tenth(e.flat_pct) > 0.0);
                assert!(!text.contains("slower") && !text.contains("less effort"));
                let shown = format!("about {:.1}% faster", e.climb_pct);
                assert_eq!(text.contains(&shown), tenth(e.climb_pct) != 0.0, "{text}");
                let shown = format!("about {:.1}% more effort", e.flat_pct);
                assert_eq!(text.contains(&shown), tenth(e.flat_pct) != 0.0, "{text}");
            }
        }
    }

    #[test]
    fn an_unknown_id_rides_as_today() {
        assert_eq!(gear(99, 99), Gear::NEUTRAL);
    }

    #[test]
    fn everyone_has_what_they_have_always_had() {
        let nobody = Reach::new(1, &[]);
        assert!(is_open(Kind::Design, 0, &nobody));
        for (frame, wheels) in [(CLASSIC, 0), (AERO, 2)] {
            assert!(is_open(Kind::Frame, frame, &nobody));
            assert!(is_open(Kind::Wheels, wheels, &nobody));
            assert_eq!(default_wheels(frame), wheels);
        }
        // Every frame's own wheels exist and are open to everyone, so a
        // frame chosen with no wheels never rides a set it has not earned.
        for f in &FRAMES {
            assert!(
                is_open(Kind::Wheels, default_wheels(f.id), &nobody),
                "{}",
                f.name
            );
        }
    }

    #[test]
    fn levels_open_at_the_boundary() {
        for k in Kind::ALL {
            for i in k.items() {
                if let Level(n) = i.unlock {
                    assert!(is_open(k, i.id, &Reach::new(n, &[])), "{}", i.name);
                    if n > 1 {
                        assert!(!is_open(k, i.id, &Reach::new(n - 1, &[])), "{}", i.name);
                    }
                }
            }
        }
        assert!(!is_open(Kind::Wheels, 1, &Reach::new(11, &[])));
        assert!(is_open(Kind::Wheels, 1, &Reach::new(12, &[])));
        // Levels run from 1 to about 30.
        let top = DESIGNS
            .iter()
            .chain(&FRAMES)
            .chain(&WHEELS)
            .filter_map(|i| match i.unlock {
                Level(n) => Some(n),
                Award(_) => None,
            })
            .max();
        assert_eq!(top, Some(30));
        assert!(top.unwrap() <= xp::MAX_LEVEL);
    }

    #[test]
    fn awards_open_what_they_name_whatever_the_level() {
        let all = [Kind::Design, Kind::Frame, Kind::Wheels];
        let awarded: Vec<(Kind, &Item)> = all
            .into_iter()
            .flat_map(|k| k.items().iter().map(move |i| (k, i)))
            .filter(|(_, i)| matches!(i.unlock, Award(_)))
            .collect();
        // Three or four items come from awards, and the awards exist.
        assert!((3..=4).contains(&awarded.len()), "{}", awarded.len());
        for (k, i) in awarded {
            let Award(id) = i.unlock else { unreachable!() };
            assert!(awards::AWARDS.iter().any(|a| a.id == id), "{id}");
            assert!(!is_open(k, i.id, &Reach::new(50, &[])), "{}", i.name);
            assert!(is_open(k, i.id, &Reach::new(1, &[id])), "{}", i.name);
            assert_ne!(i.unlock.label(), id, "{id} has a name");
        }
    }

    #[test]
    fn locked_items_say_what_opens_them() {
        assert_eq!(Level(12).label(), "Level 12");
        assert_eq!(Award("ride_100km").label(), "Full Century");
    }

    #[test]
    fn a_locked_choice_falls_back() {
        let new = Reach::new(1, &[]);
        assert_eq!(allowed(Kind::Design, 5, &new, 0), 0);
        assert_eq!(allowed(Kind::Frame, CLIMBING, &new, AERO), AERO);
        assert_eq!(allowed(Kind::Wheels, 1, &new, 2), 2);
        // Unknown ids too.
        assert_eq!(allowed(Kind::Design, 200, &Reach::new(50, &[]), 0), 0);
        // And what is open stays chosen.
        assert_eq!(allowed(Kind::Design, 5, &Reach::new(15, &[]), 0), 5);
    }

    #[test]
    fn a_level_lists_what_it_opens() {
        let names = |from: u32, to: u32, got: &[&'static str]| {
            newly_open(&Reach::new(from, &[]), &Reach::new(to, got))
                .iter()
                .map(|(_, i)| i.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(11, 12, &[]), ["30 mm carbon"]);
        assert_eq!(names(1, 2, &[]), ["Hoops"]);
        assert!(names(2, 3, &[]).is_empty());
        // A ride that climbs several levels lists each one's.
        assert_eq!(names(1, 7, &[]), ["Hoops", "Chest band", "Side panels"]);
        // Nothing opens at the same level, and level 1 is where everyone starts.
        assert!(names(5, 5, &[]).is_empty());
        // An award that opens something counts too.
        assert_eq!(names(3, 3, &["ride_100km"]), ["Yoke"]);
    }

    #[test]
    fn every_award_progress_reaches_the_catalogue() {
        // `Reach::of` takes the level from total XP and the awards held.
        let p = Progress::compute(
            &[],
            &[],
            chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        );
        let r = Reach::of(&p);
        assert_eq!(r.level, 1);
        assert!(r.awards.is_empty());

        // With each unlocking award held, that award (and only it) opens
        // its item.
        for kind in Kind::ALL {
            for item in kind.items() {
                let Unlock::Award(id) = item.unlock else {
                    continue;
                };
                let mut p = p.clone();
                p.awards = awards::AWARDS
                    .iter()
                    .filter(|a| a.id == id)
                    .map(|award| crate::awards::Earned {
                        award,
                        at: chrono::Local::now(),
                    })
                    .collect();
                assert_eq!(p.awards.len(), 1, "{id} is a real award");
                let r = Reach::of(&p);
                assert_eq!(r.awards, [id]);
                assert!(is_open(kind, item.id, &r), "{} opens with {id}", item.name);
                assert!(!is_open(
                    kind,
                    item.id,
                    &Reach::of(&Progress {
                        awards: vec![],
                        ..p
                    })
                ));
            }
        }

        // At the boundary of each level that opens something: one XP short
        // does not open it, the level's own XP does.
        for kind in Kind::ALL {
            for item in kind.items() {
                let Unlock::Level(n) = item.unlock else {
                    continue;
                };
                let at = |xp: u64| {
                    let mut p = p.clone();
                    p.total_xp = xp;
                    Reach::of(&p)
                };
                let need = xp::xp_for_level(n);
                assert_eq!(at(need).level, n);
                assert!(
                    is_open(kind, item.id, &at(need)),
                    "{} at level {n}",
                    item.name
                );
                if n > 1 {
                    assert_eq!(at(need - 1).level, n - 1);
                    assert!(
                        !is_open(kind, item.id, &at(need - 1)),
                        "{} just before level {n}",
                        item.name
                    );
                }
            }
        }
    }

    #[test]
    fn random_looks_cover_the_catalogue() {
        let mut seen = [
            vec![false; DESIGNS.len()],
            vec![false; FRAMES.len()],
            vec![false; WHEELS.len()],
        ];
        for seed in 0..500u64 {
            let l = Look::from_seed(seed);
            assert_eq!(l, Look::from_seed(seed));
            seen[0][l.design as usize] = true;
            seen[1][l.frame as usize] = true;
            seen[2][l.wheels as usize] = true;
        }
        for s in &seen {
            assert!(s.iter().all(|&x| x), "{s:?}");
        }
    }
}
