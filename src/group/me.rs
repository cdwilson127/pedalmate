//! Who am I, for riding with others: the one place that knows. An install
//! id made once and kept in the data folder, the rider's name and their
//! kit, read from settings. Accounts will later replace what is inside
//! `Me::load`, not the code that calls it.
//!
//! The install id goes to the relay only. Other riders never see it: they
//! see a slot, a name and a kit.

use crate::store::Settings;
use relay_wire::{check_name, club_of, fallback_name, Kit};
use std::path::{Path, PathBuf};

/// What the app tells a relay about the rider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Me {
    pub install_id: u64,
    /// A name the relay will accept: the rider's own, or "Rider N".
    pub name: String,
    pub kit: Kit,
}

impl Me {
    /// Who this rider is now: the install id (made if there is none yet)
    /// from the data folder, name and kit from the settings.
    pub fn load(data_dir: &Path, settings: &Settings) -> Me {
        let install_id = install_id(data_dir);
        Me {
            install_id,
            name: name_for(&settings.rider_name, install_id),
            kit: kit_from(settings),
        }
    }
}

fn id_file(data_dir: &Path) -> PathBuf {
    data_dir.join("install_id")
}

/// This install's id: read from the data folder, or made (random, never
/// zero) and kept there. If it can't be kept, it lasts until the app closes.
pub fn install_id(data_dir: &Path) -> u64 {
    load_or_make(data_dir, random_u64)
}

fn load_or_make(data_dir: &Path, random: impl FnOnce() -> u64) -> u64 {
    let file = id_file(data_dir);
    if let Some(id) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| u64::from_str_radix(t.trim(), 16).ok())
        .filter(|id| *id != 0)
    {
        return id;
    }
    let id = random().max(1);
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(&file, format!("{id:016x}\n"));
    id
}

fn random_u64() -> u64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        // Fall back to the clock, as the phone remote's codes do.
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = (t >> (i * 7)) as u8 ^ (i as u8).wrapping_mul(97);
        }
    }
    u64::from_le_bytes(bytes)
}

/// The rider's name if relays will take it, else "Rider N" (N from the
/// install id, so it stays the same from ride to ride).
pub fn name_for(typed: &str, install_id: u64) -> String {
    let typed = typed.trim();
    if check_name(typed).is_ok() {
        typed.to_string()
    } else {
        fallback_name((install_id % 1000) as u32)
    }
}

/// The kit the rider wears: their club's colours when they chose a club the
/// list knows (with its id, so apps that know no clubs still see the right
/// colours), else their own colours and club 0. The ride, the preview and
/// the wire all take it from here.
pub fn kit_from(s: &Settings) -> Kit {
    let own = Kit {
        jersey: s.jersey,
        helmet: s.helmet_colour,
        gloves: s.glove_colour,
        socks: s.sock_colour,
        shoes: s.shoe_colour,
        bottle: s.bottle_colour,
        frame: s.bike_colour,
        bike: s.frame_id(),
        club: 0,
        design: s.jersey_design,
        second: s.jersey_second,
        wheels: Some(s.wheels_id()),
        workout: false,
    };
    // The club's colours and design; the bike and wheels stay the rider's.
    club_of(s.club).map_or(own, |c| Kit {
        wheels: own.wheels,
        ..c.kit(own.bike)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("pedalmate-me-{tag}-{}-{t}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_id_is_made_once_and_kept() {
        let dir = scratch("once");
        let first = load_or_make(&dir, || 0x0123_4567_89ab_cdef);
        assert_eq!(first, 0x0123_4567_89ab_cdef);
        // Next time it is read, not made again.
        assert_eq!(load_or_make(&dir, || panic!("made again")), first);
        assert_eq!(install_id(&dir), first);
        let text = std::fs::read_to_string(id_file(&dir)).unwrap();
        assert_eq!(text.trim(), "0123456789abcdef");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_or_zero_id_is_replaced() {
        let dir = scratch("bad");
        std::fs::create_dir_all(&dir).unwrap();
        for bad in ["", "not hex", "0000000000000000", "123456789abcdef01"] {
            std::fs::write(id_file(&dir), bad).unwrap();
            assert_eq!(load_or_make(&dir, || 77), 77, "{bad:?}");
        }
        // Never zero, even if the random bytes are.
        let dir2 = scratch("zero");
        assert_eq!(load_or_make(&dir2, || 0), 1);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn a_real_id_is_random() {
        let (a, b) = (scratch("r1"), scratch("r2"));
        let (x, y) = (install_id(&a), install_id(&b));
        assert_ne!(x, 0);
        assert_ne!(x, y);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn name_and_kit_come_from_settings() {
        let dir = scratch("me");
        let s = Settings {
            rider_name: "  Sam K.  ".into(),
            jersey: [1, 2, 3],
            aero_bike: false,
            ..Settings::default()
        };
        let me = Me::load(&dir, &s);
        assert_eq!(me.name, "Sam K.");
        assert_eq!(me.kit.jersey, [1, 2, 3]);
        assert_eq!(me.kit.bike, 0);
        assert_eq!(me.kit.frame, s.bike_colour);
        assert_eq!(me.kit.club, 0);
        assert_eq!(me.install_id, install_id(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_club_kit_replaces_the_colours_and_names_its_club() {
        let own = Settings {
            jersey: [1, 2, 3],
            aero_bike: false,
            club: 0,
            ..Settings::default()
        };
        let k = kit_from(&own);
        assert_eq!((k.jersey, k.club), ([1, 2, 3], 0));

        let club = relay_wire::CLUBS[3];
        let s = Settings {
            club: club.id,
            ..own.clone()
        };
        let k = kit_from(&s);
        assert_eq!(
            k,
            Kit {
                wheels: Some(0),
                ..club.kit(0)
            },
            "the club's colours, the rider's bike and wheels"
        );
        assert_eq!(k.club, club.id);
        // The rider's own colours are still there underneath.
        assert_eq!(s.jersey, [1, 2, 3]);
        assert_eq!(kit_from(&Settings { club: 0, ..s }).jersey, [1, 2, 3]);
    }

    /// What you wear on the wire: the design and second colour, the frame
    /// and the wheels; a club keeps the rider's frame and wheels but brings
    /// its own design.
    #[test]
    fn the_garage_choices_are_worn_and_sent() {
        use crate::catalogue::CLIMBING;
        let mut s = Settings {
            jersey_design: 4,
            jersey_second: [9, 8, 7],
            wheels: Some(1),
            ..Settings::default()
        };
        s.set_frame(CLIMBING);
        let k = kit_from(&s);
        assert_eq!(
            (k.bike, k.design, k.second, k.wheels),
            (2, 4, [9, 8, 7], Some(1))
        );
        // With no wheels chosen the frame's own are named (so an app that
        // does not know the frame still draws the right ones).
        let k = kit_from(&Settings::default());
        assert_eq!((k.bike, k.design, k.wheels), (1, 0, Some(2)));

        let club = relay_wire::CLUBS[0];
        let k = kit_from(&Settings { club: club.id, ..s });
        assert_eq!((k.bike, k.wheels), (2, Some(1)), "the rider's own");
        assert_eq!(
            (k.design, k.second),
            (club.design, club.helmet),
            "the club's own"
        );
    }

    #[test]
    fn a_club_this_app_does_not_know_is_not_worn() {
        let s = Settings {
            club: 4000,
            jersey: [9, 9, 9],
            ..Settings::default()
        };
        let k = kit_from(&s);
        assert_eq!((k.jersey, k.club), ([9, 9, 9], 0));
    }

    #[test]
    fn no_name_or_a_name_not_allowed_is_rider_n() {
        for typed in ["", "   ", "Sam!", "Pаul", &"x".repeat(25)] {
            let n = name_for(typed, 12_345);
            assert_eq!(n, "Rider 345", "{typed:?}");
            assert_eq!(check_name(&n), Ok(()));
        }
    }
}
