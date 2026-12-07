//! Two-way roads: riding a road either way, turning round on it and
//! seeing riders who go the other way. Pure rules, no network and no GL.
//!
//! Both ways of a road are one road. A room is made for the road ridden
//! forward (`Route::road_fingerprint`), and every offset on the wire is
//! measured along that forward road, whatever route you ride. Someone on
//! the reversed route, or who has turned round, sends the `reversed` flag.
//! Each app turns what it hears back into its own route's frame: where the
//! rider is on this route, and which way they face on it.

/// Where `pos` metres along your route is on the road ridden forward.
/// `length` is the course's length (the same both ways); on a loop the
/// caller wraps the result, on a point-to-point road it stops at the ends.
pub fn forward_pos(pos: f64, length: f64, route_reversed: bool) -> f64 {
    if route_reversed {
        length - pos
    } else {
        pos
    }
}

/// Where an `offset` on the road ridden forward is along your route: the
/// same turned round if your route is the reversed one.
pub fn own_pos(offset: f64, length: f64, route_reversed: bool) -> f64 {
    forward_pos(offset, length, route_reversed)
}

/// The `reversed` flag you send: riding against the forward road is
/// riding the reversed route one way, or the forward route turned round.
pub fn wire_reversed(route_reversed: bool, going_back: bool) -> bool {
    route_reversed != going_back
}

/// Whether a rider whose flag is `wire_reversed` faces back along your
/// route (towards its start), as you draw it. It is the same rule: the
/// flag and your route's way are both against the forward road.
pub fn faces_back(wire_reversed: bool, route_reversed: bool) -> bool {
    wire_reversed != route_reversed
}

/// Which side of the road riders keep to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// +1 for keep right, -1 for keep left: the sign of the lane, in
    /// metres right of the road's middle, for someone riding forward.
    pub fn sign(self) -> f64 {
        match self {
            Side::Left => -1.0,
            Side::Right => 1.0,
        }
    }
}

/// The countries (ISO 3166 codes) that drive on the left.
const LEFT: [&str; 51] = [
    "NZ", "AU", "GB", "UK", "IE", "JP", "ZA", "IN", "HK", "MO", "SG", "MY", "TH", "ID", "PK", "BD",
    "LK", "NP", "BT", "MV", "BN", "CY", "MT", "MZ", "NA", "BW", "ZW", "ZM", "KE", "TZ", "UG", "MW",
    "JM", "BB", "TT", "GY", "SR", "FJ", "PG", "TL", "KY", "BM", "AG", "DM", "GD", "KN", "LC", "VC",
    "BS", "SZ", "LS",
];

/// The side riders keep to where `locale` ("en-NZ", "en_GB.UTF-8") is:
/// left in the usual left-driving countries, right everywhere else and
/// when the locale names no country.
pub fn side_for_locale(locale: &str) -> Side {
    let tag = locale.split(['.', '@']).next().unwrap_or("");
    let region = tag.split(['-', '_']).skip(1).find(|p| {
        // A region is two letters (or three digits); skip script tags.
        p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())
    });
    match region {
        Some(r) if LEFT.contains(&r.to_ascii_uppercase().as_str()) => Side::Left,
        _ => Side::Right,
    }
}

/// The side for this computer's region (right if it cannot be told).
pub fn system_side() -> Side {
    sys_locale::get_locale().map_or(Side::Right, |l| side_for_locale(&l))
}

/// Metres right of the road's middle for a rider on this road. `back` is
/// whether they ride towards the start of the road (against the way it is
/// drawn). Everyone keeps to their own side: someone going the other way
/// is on the other half. `slot` spreads riders across their half.
pub fn lane_of(slot: u16, back: bool, side: Side) -> f64 {
    let across = ((slot as usize * 7) % 11) as f64 / 10.0;
    let m = 0.3 + 2.4 * across;
    let dir = if back { -1.0 } else { 1.0 };
    m * side.sign() * dir
}

/// What kind of ride you are on, for whether you may turn round. Events,
/// races and group workouts come with those rides: the rule is here, and
/// tested, for when they do.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideKind {
    /// Alone (a free ride or a solo workout).
    Solo,
    /// The open road, or a private ride.
    Open,
    /// An event room; `set_direction` is the event's keep-direction flag.
    Event { set_direction: bool },
    /// A race.
    Race,
    /// A group workout.
    GroupWorkout,
}

/// Whether you may turn round, or the short reason you may not.
pub fn uturn_rule(kind: RideKind) -> Result<(), &'static str> {
    match kind {
        RideKind::Solo | RideKind::Open => Ok(()),
        RideKind::Event {
            set_direction: false,
        } => Ok(()),
        RideKind::Event {
            set_direction: true,
        } => Err("This event keeps one direction"),
        RideKind::Race => Err("No turning round in a race"),
        RideKind::GroupWorkout => Err("A group workout keeps one direction"),
    }
}

/// Whether virtual riders may fill the road in this kind of ride, or the
/// short reason they may not. Only the rides that exist today (alone, the
/// open road and private rides) have them: an event, a race or a group
/// workout is for real riders.
pub fn bots_rule(kind: RideKind) -> Result<(), &'static str> {
    match kind {
        RideKind::Solo | RideKind::Open => Ok(()),
        RideKind::Event { .. } => Err("No virtual riders in an event"),
        RideKind::Race => Err("No virtual riders in a race"),
        RideKind::GroupWorkout => Err("No virtual riders in a group workout"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_riders_fill_only_solo_and_open_rides() {
        assert!(bots_rule(RideKind::Solo).is_ok());
        assert!(bots_rule(RideKind::Open).is_ok());
        for kind in [
            RideKind::Event {
                set_direction: false,
            },
            RideKind::Race,
            RideKind::GroupWorkout,
        ] {
            assert!(bots_rule(kind).is_err());
        }
    }

    #[test]
    fn a_position_maps_to_the_forward_road_and_back() {
        for rev in [false, true] {
            for p in [0.0, 120.0, 4000.0, 5999.0] {
                let o = forward_pos(p, 6000.0, rev);
                assert!((own_pos(o, 6000.0, rev) - p).abs() < 1e-9);
            }
        }
        // The reversed course's start is the forward road's end.
        assert_eq!(forward_pos(0.0, 6000.0, true), 6000.0);
        assert_eq!(forward_pos(1500.0, 6000.0, true), 4500.0);
        assert_eq!(forward_pos(1500.0, 6000.0, false), 1500.0);
    }

    #[test]
    fn the_flag_is_riding_against_the_forward_road() {
        assert!(!wire_reversed(false, false));
        assert!(wire_reversed(false, true), "forward route, turned round");
        assert!(wire_reversed(true, false), "reversed route, going on");
        assert!(!wire_reversed(true, true), "reversed route, turned round");
        // What a receiver draws: facing back on its own route.
        assert!(!faces_back(false, false));
        assert!(faces_back(true, false));
        assert!(
            faces_back(false, true),
            "forward rider seen from a reversed route"
        );
        assert!(!faces_back(true, true));
    }

    #[test]
    fn locales_name_the_side() {
        for l in [
            "en-NZ",
            "en_AU.UTF-8",
            "en-GB",
            "ja-JP",
            "en_ZA",
            "hi-IN",
            "en-IE",
        ] {
            assert_eq!(side_for_locale(l), Side::Left, "{l}");
        }
        for l in [
            "en-US",
            "de-DE",
            "fr_FR.UTF-8",
            "pt-BR",
            "zh-Hans-CN",
            "en",
            "",
            "C",
        ] {
            assert_eq!(side_for_locale(l), Side::Right, "{l}");
        }
        assert_eq!(
            side_for_locale("zh-Hans-HK"),
            Side::Left,
            "script tags are skipped"
        );
    }

    #[test]
    fn oncoming_riders_are_in_the_other_lane() {
        for slot in 0..30 {
            for side in [Side::Left, Side::Right] {
                let with = lane_of(slot, false, side);
                let against = lane_of(slot, true, side);
                assert_eq!(with, -against);
                assert_eq!(with.signum(), side.sign());
                assert!(with.abs() <= 2.7 + 1e-9 && with.abs() >= 0.3 - 1e-9);
            }
        }
    }

    #[test]
    fn the_turn_rule_depends_on_the_kind_of_ride() {
        assert!(uturn_rule(RideKind::Solo).is_ok());
        assert!(uturn_rule(RideKind::Open).is_ok());
        assert!(uturn_rule(RideKind::Event {
            set_direction: false
        })
        .is_ok());
        for kind in [
            RideKind::Event {
                set_direction: true,
            },
            RideKind::Race,
            RideKind::GroupWorkout,
        ] {
            let why = uturn_rule(kind).unwrap_err();
            assert!(!why.is_empty() && why.len() < 40, "{why}");
        }
    }
}
