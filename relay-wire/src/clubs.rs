//! Club kits: a small list of made-up clubs and the colours they wear.
//!
//! Every app carries the same list, so a club looks the same on every
//! screen. A kit that names a club this list does not have (a newer app's)
//! is drawn in the colours it was sent.
//!
//! Ids start at 1 and never change or get reused: a club that is dropped
//! leaves its id unused. Names and designs are invented: no real club,
//! team, brand, sponsor or flag.

use crate::Kit;

/// One club: its id, its name, a short name for small places and the
/// colours its riders wear. The bike type is left to the rider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Club {
    pub id: u16,
    pub name: &'static str,
    /// At most `SHORT_MAX` characters.
    pub short: &'static str,
    pub jersey: [u8; 3],
    pub helmet: [u8; 3],
    pub gloves: [u8; 3],
    pub socks: [u8; 3],
    pub shoes: [u8; 3],
    pub bottle: [u8; 3],
    pub frame: [u8; 3],
    /// The jersey's design (a `catalogue` id in the app: 0 plain), drawn
    /// with the helmet's colour as its second. Every club is plain today.
    pub design: u8,
}

impl Club {
    /// The kit a rider in this club wears on `bike` (0 classic, 1 aero, 2
    /// climbing). The wheels are left to the rider (see `worn`).
    pub fn kit(&self, bike: u8) -> Kit {
        Kit {
            jersey: self.jersey,
            helmet: self.helmet,
            gloves: self.gloves,
            socks: self.socks,
            shoes: self.shoes,
            bottle: self.bottle,
            frame: self.frame,
            bike,
            club: self.id,
            design: self.design,
            second: self.helmet,
            wheels: None,
            workout: false,
        }
    }
}

/// Longest short name, in characters.
pub const SHORT_MAX: usize = 4;

const WHITE: [u8; 3] = [240, 240, 242];
const BLACK: [u8; 3] = [28, 28, 32];

#[allow(clippy::too_many_arguments)]
const fn club(
    id: u16,
    name: &'static str,
    short: &'static str,
    jersey: [u8; 3],
    helmet: [u8; 3],
    gloves: [u8; 3],
    socks: [u8; 3],
    shoes: [u8; 3],
    bottle: [u8; 3],
    frame: [u8; 3],
) -> Club {
    Club {
        id,
        name,
        short,
        jersey,
        helmet,
        gloves,
        socks,
        shoes,
        bottle,
        frame,
        design: 0,
    }
}

/// The clubs, in the order the app lists them.
pub const CLUBS: [Club; 12] = [
    club(
        1,
        "Harbour Road Club",
        "HRC",
        [22, 56, 150],
        WHITE,
        WHITE,
        WHITE,
        BLACK,
        WHITE,
        [22, 56, 150],
    ),
    club(
        2,
        "Hill Goats",
        "HG",
        [18, 112, 62],
        BLACK,
        BLACK,
        [250, 205, 40],
        [250, 205, 40],
        [250, 205, 40],
        BLACK,
    ),
    club(
        3,
        "Tuesday Chaingang",
        "TCG",
        [246, 176, 22],
        BLACK,
        BLACK,
        BLACK,
        BLACK,
        BLACK,
        BLACK,
    ),
    club(
        4,
        "Quarry Lane Wheelers",
        "QLW",
        [208, 32, 44],
        WHITE,
        WHITE,
        [208, 32, 44],
        WHITE,
        WHITE,
        [208, 32, 44],
    ),
    club(
        5,
        "Fernhill Flyers",
        "FF",
        [0, 165, 135],
        WHITE,
        WHITE,
        WHITE,
        WHITE,
        [0, 165, 135],
        WHITE,
    ),
    club(
        6,
        "Saltmarsh Cycling Club",
        "SCC",
        [132, 48, 160],
        [200, 170, 230],
        BLACK,
        [200, 170, 230],
        WHITE,
        [200, 170, 230],
        [132, 48, 160],
    ),
    club(
        7,
        "Lantern Hill Riders",
        "LHR",
        [226, 52, 140],
        BLACK,
        BLACK,
        BLACK,
        [226, 52, 140],
        BLACK,
        BLACK,
    ),
    club(
        8,
        "Windmill Wheelers",
        "WW",
        [94, 182, 236],
        BLACK,
        [94, 182, 236],
        BLACK,
        BLACK,
        WHITE,
        WHITE,
    ),
    club(
        9,
        "Copper Kettle CC",
        "CKC",
        [122, 72, 40],
        [244, 226, 190],
        [244, 226, 190],
        [244, 226, 190],
        [244, 226, 190],
        [122, 72, 40],
        [122, 72, 40],
    ),
    club(
        10,
        "Midnight Spinners",
        "MS",
        [26, 26, 32],
        [255, 120, 20],
        [255, 120, 20],
        [255, 120, 20],
        BLACK,
        [255, 120, 20],
        BLACK,
    ),
    club(
        11,
        "Meadow Larks",
        "ML",
        [168, 224, 48],
        BLACK,
        BLACK,
        BLACK,
        BLACK,
        BLACK,
        [168, 224, 48],
    ),
    club(
        12,
        "Frost Hollow Club",
        "FHC",
        [244, 244, 246],
        [208, 40, 52],
        [208, 40, 52],
        [208, 40, 52],
        [208, 40, 52],
        [208, 40, 52],
        WHITE,
    ),
];

/// The club with this id, if the list has it. Id 0 and ids this list does
/// not know give `None`.
pub fn club_of(id: u16) -> Option<&'static Club> {
    CLUBS.iter().find(|c| c.id == id)
}

/// `kit` as everyone sees it: in the colours of its club when the list has
/// that club, else exactly as sent. Never fails, whatever the id.
pub fn worn(kit: Kit) -> Kit {
    match club_of(kit.club) {
        // The club's colours and design, the rider's own bike and wheels.
        Some(c) => Kit {
            wheels: kit.wheels,
            workout: kit.workout,
            ..c.kit(kit.bike)
        },
        None => kit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_pinned() {
        // Ids and names never change, and an id is never reused: an edit
        // that renumbers or renames must fail here and be thought about.
        let pinned: [(u16, &str); 12] = [
            (1, "Harbour Road Club"),
            (2, "Hill Goats"),
            (3, "Tuesday Chaingang"),
            (4, "Quarry Lane Wheelers"),
            (5, "Fernhill Flyers"),
            (6, "Saltmarsh Cycling Club"),
            (7, "Lantern Hill Riders"),
            (8, "Windmill Wheelers"),
            (9, "Copper Kettle CC"),
            (10, "Midnight Spinners"),
            (11, "Meadow Larks"),
            (12, "Frost Hollow Club"),
        ];
        assert_eq!(CLUBS.len(), pinned.len());
        for (c, (id, name)) in CLUBS.iter().zip(pinned) {
            assert_eq!((c.id, c.name), (id, name));
        }
    }

    #[test]
    fn ids_are_unique_and_never_zero() {
        let mut seen = std::collections::HashSet::new();
        for c in &CLUBS {
            assert_ne!(c.id, 0);
            assert!(seen.insert(c.id), "id {} twice", c.id);
        }
    }

    #[test]
    fn names_are_sensible() {
        let mut names = std::collections::HashSet::new();
        let mut shorts = std::collections::HashSet::new();
        for c in &CLUBS {
            assert!(names.insert(c.name), "{}", c.name);
            assert!(shorts.insert(c.short), "{}", c.short);
            assert!(!c.short.is_empty() && c.short.chars().count() <= SHORT_MAX);
            // Fits a name field everywhere a name goes.
            assert!(crate::check_name(c.name).is_ok(), "{}", c.name);
        }
    }

    fn gap(a: [u8; 3], b: [u8; 3]) -> f64 {
        let d = |i: usize| (a[i] as f64 - b[i] as f64).powi(2);
        (d(0) + d(1) + d(2)).sqrt()
    }

    #[test]
    fn no_two_clubs_look_alike_from_behind() {
        for (i, a) in CLUBS.iter().enumerate() {
            for b in &CLUBS[i + 1..] {
                assert!(
                    gap(a.jersey, b.jersey) > 90.0,
                    "{} and {} wear nearly the same jersey",
                    a.name,
                    b.name
                );
            }
        }
    }

    #[test]
    fn every_kit_reads_at_riding_distance() {
        for c in &CLUBS {
            // The helmet is seen against the jersey from behind.
            assert!(
                gap(c.jersey, c.helmet) > 70.0 || gap(c.jersey, c.socks) > 70.0,
                "{}: helmet and socks both blend into the jersey",
                c.name
            );
        }
    }

    #[test]
    fn a_known_club_is_drawn_in_its_own_colours() {
        let sent = Kit {
            jersey: [1, 2, 3],
            bike: 1,
            club: 2,
            ..Kit::default()
        };
        let w = worn(sent);
        assert_eq!(w.jersey, CLUBS[1].jersey);
        assert_eq!(w.bike, 1);
        assert_eq!(w.club, 2);
    }

    #[test]
    fn an_unknown_or_no_club_is_drawn_as_sent() {
        for club in [0u16, 13, 999, u16::MAX] {
            let sent = Kit {
                jersey: [1, 2, 3],
                helmet: [4, 5, 6],
                club,
                ..Kit::default()
            };
            assert_eq!(worn(sent), sent, "club {club}");
            assert!(club_of(club).is_none());
        }
    }

    #[test]
    fn a_club_kit_survives_the_wire() {
        let kit = CLUBS[4].kit(1);
        let msg = crate::Client::SetKit(Some(kit));
        let bytes = msg.encode().unwrap();
        assert_eq!(crate::Client::decode(&bytes).unwrap(), msg);
    }
}
