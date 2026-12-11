//! Club kits: ready-made sets of the five colours a rider wears (jersey,
//! helmet, gloves, socks, shoes), to pick instead of choosing each one.

/// The five kit colours, in the order of `store::Settings`' fields.
pub type Colours = [[u8; 3]; 5];

pub struct ClubKit {
    /// Kept in the settings; never change one once released.
    pub id: &'static str,
    pub name: &'static str,
    pub colours: Colours,
}

const WHITE: [u8; 3] = [238, 238, 240];
const BLACK: [u8; 3] = [36, 36, 40];

pub const CLUB_KITS: [ClubKit; 11] = [
    ClubKit {
        id: "harbour-road",
        name: "Harbour Road Club",
        colours: [[32, 64, 160], WHITE, BLACK, WHITE, WHITE],
    },
    ClubKit {
        id: "hill-goats",
        name: "Hill Goats",
        colours: [[24, 110, 64], [246, 196, 30], BLACK, [246, 196, 30], BLACK],
    },
    ClubKit {
        id: "tuesday-chaingang",
        name: "Tuesday Chaingang",
        colours: [[246, 176, 30], BLACK, BLACK, BLACK, BLACK],
    },
    ClubKit {
        id: "quarry-lane",
        name: "Quarry Lane Wheelers",
        colours: [[208, 36, 44], WHITE, BLACK, WHITE, WHITE],
    },
    ClubKit {
        id: "fernhill-flyers",
        name: "Fernhill Flyers",
        colours: [[20, 160, 130], WHITE, BLACK, WHITE, WHITE],
    },
    ClubKit {
        id: "saltmarsh",
        name: "Saltmarsh Cycling Club",
        colours: [
            [132, 52, 170],
            [206, 176, 236],
            BLACK,
            [206, 176, 236],
            WHITE,
        ],
    },
    ClubKit {
        id: "lantern-hill",
        name: "Lantern Hill Riders",
        colours: [[228, 56, 140], BLACK, BLACK, BLACK, BLACK],
    },
    ClubKit {
        id: "windmill-wheelers",
        name: "Windmill Wheelers",
        colours: [[96, 182, 236], BLACK, BLACK, WHITE, BLACK],
    },
    ClubKit {
        id: "copper-kettle",
        name: "Copper Kettle CC",
        colours: [
            [132, 76, 40],
            [244, 228, 196],
            BLACK,
            [244, 228, 196],
            [132, 76, 40],
        ],
    },
    ClubKit {
        id: "midnight-spinners",
        name: "Midnight Spinners",
        colours: [[30, 30, 36], [250, 120, 30], BLACK, [250, 120, 30], BLACK],
    },
    ClubKit {
        id: "meadow-larks",
        name: "Meadow Larks",
        colours: [[160, 220, 40], BLACK, BLACK, BLACK, BLACK],
    },
];

/// The club kit with this id, if there is one.
pub fn find(id: &str) -> Option<&'static ClubKit> {
    CLUB_KITS.iter().find(|k| k.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names_are_unique() {
        for (i, a) in CLUB_KITS.iter().enumerate() {
            for b in &CLUB_KITS[i + 1..] {
                assert_ne!(a.id, b.id);
                assert_ne!(a.name, b.name);
                assert_ne!(a.colours, b.colours);
            }
            assert!(find(a.id).is_some());
        }
        assert!(find("").is_none());
    }
}
