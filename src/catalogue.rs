//! What a rider can wear and ride: the jersey designs, the frames and the
//! wheels, and what unlocks each. Pure: no screen, no GL, nothing stored.
//!
//! Ids never change, are never reused and match the drawing code (a design
//! is a number in the jersey shader, a frame and a wheel set a model in
//! `gfx`); a pinned test guards them. What is open is worked out from the
//! rider's level and awards every time (`Reach`), so it cannot get out of
//! step with them. Names are invented, and so are the designs.
//!
//! How a frame or a wheel set rides is not here: every choice rides as the
//! classic or aero bike always has.

use crate::awards;
use crate::earn::Progress;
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

/// One thing to wear or ride.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub id: u8,
    pub name: &'static str,
    pub unlock: Unlock,
}

const fn item(id: u8, name: &'static str, unlock: Unlock) -> Item {
    Item { id, name, unlock }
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

/// The frames: today's two for everyone, and a light climbing frame.
pub const FRAMES: [Item; 3] = [
    item(0, "Classic", Level(1)),
    item(1, "Aero", Level(1)),
    item(2, "Climbing", Award("climb_ride_1000")),
];

/// The wheels: today's two for everyone (the classic bike's shallow alloy
/// and the aero bike's deep ones), a 30 mm carbon pair and light
/// low-profile climbing wheels. Any wheels fit any frame.
pub const WHEELS: [Item; 4] = [
    item(0, "Shallow alloy", Level(1)),
    item(1, "30 mm carbon", Level(12)),
    item(2, "Deep carbon", Level(1)),
    item(3, "Climbing wheels", Award("climb_8848")),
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
