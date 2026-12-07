//! Joining a friend's ride by code: what the server's answer means for this
//! app. Pure: no network, no GL.

use super::recipe_of;
use crate::route::{self, Route};
use crate::routegen::RandomRoute;
use relay_wire::{Place, RoomInfo, RouteRef};

/// A road this app has, as the server knows it.
#[derive(Debug, Clone)]
pub struct HaveRoute {
    pub id: String,
    pub fingerprint: u64,
}

/// The road a friend is riding, as this app can ride it.
#[derive(Debug, Clone, PartialEq)]
pub struct Road {
    /// What the app's `choose_route` takes.
    pub route_id: String,
    /// The road's name, as the app names it.
    pub name: String,
    /// A random road this app does not have yet: made from its recipe and
    /// kept like one the rider made.
    pub new_random: Option<RandomRoute>,
    /// Riders in the room now.
    pub riders: u16,
}

/// Why a friend's road cannot be ridden here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// An imported route this app does not have.
    Imported,
    /// A built-in or random road that comes out differently in this version.
    Version,
    /// A kind of ride this version does not know.
    Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// No ride has that code (or it has ended).
    NoRide,
    Road(Road),
    Missing(Why),
}

/// What to do about a plan.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Tell the rider; nothing is joined.
    Say(String),
    /// Show the road and who is on it; join when the rider says so.
    Show(Road),
}

/// What joining (or starting a private ride) does about a ride that is under
/// way: it is never ended silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Switch roads and join now.
    Now,
    /// Ask first: keep riding solo, or finish and save this ride, then go.
    AskFirst,
}

pub fn start(ride_active: bool) -> Start {
    if ride_active {
        Start::AskFirst
    } else {
        Start::Now
    }
}

/// The code as typed, in the plain form the server takes, or `None` when it
/// cannot be a code (nothing is sent for those).
pub fn typed_code(text: &str) -> Option<String> {
    relay_wire::parse_code(text)
}

/// The same words for a code that was never issued and one that has ended.
pub const NO_RIDE: &str = "No ride with that code";

impl Why {
    pub fn message(self) -> &'static str {
        match self {
            Why::Imported => "Your friend is on an imported route you don't have",
            Why::Version => "Your friend's road comes out differently in this version of the app",
            Why::Kind => "Your friend is on a kind of ride this version can't join",
        }
    }
}

impl Plan {
    pub fn next(self) -> Next {
        match self {
            Plan::NoRide => Next::Say(NO_RIDE.into()),
            Plan::Missing(why) => Next::Say(why.message().into()),
            Plan::Road(road) => Next::Show(road),
        }
    }
}

/// Whether a road made here is the one the friend is on: the same shape,
/// to the fingerprint.
fn same(route: &Route, place: &relay_wire::RoutePlace) -> bool {
    route.fingerprint() == place.fingerprint
}

/// What the answer to a lookup means, with the roads this app has.
pub fn plan(info: &RoomInfo, have: &[HaveRoute]) -> Plan {
    if !info.exists {
        return Plan::NoRide;
    }
    let Place::Route(place) = &info.place else {
        return Plan::Missing(Why::Kind);
    };
    let suffix = |reversed: bool| if reversed { route::REVERSED } else { "" };
    let road = |route: &Route, route_id: String, new_random| {
        Plan::Road(Road {
            route_id,
            name: route.name.clone(),
            new_random,
            riders: info.riders,
        })
    };
    match &place.route_ref {
        Some(RouteRef::BuiltIn { id, reversed }) => {
            let Some(base) = route::builtin().into_iter().find(|r| r.id == *id) else {
                return Plan::Missing(Why::Version);
            };
            let route = if *reversed { base.reversed() } else { base };
            if same(&route, place) {
                let id = route.id.clone();
                road(&route, id, None)
            } else {
                Plan::Missing(Why::Version)
            }
        }
        Some(r @ RouteRef::Random { .. }) => {
            let Some((spec, reversed)) = recipe_of(r) else {
                return Plan::Missing(Why::Kind);
            };
            let base = spec.route();
            let route = if reversed { base.reversed() } else { base };
            if !same(&route, place) {
                return Plan::Missing(Why::Version);
            }
            let id = format!("{}{}", spec.id(), suffix(reversed));
            let held = have
                .iter()
                .any(|h| h.id.strip_suffix(route::REVERSED).unwrap_or(&h.id) == spec.id());
            road(&route, id, (!held).then_some(spec))
        }
        Some(RouteRef::Imported { fingerprint }) => {
            match have.iter().find(|h| h.fingerprint == *fingerprint) {
                Some(h) => Plan::Road(Road {
                    route_id: h.id.clone(),
                    name: String::new(),
                    new_random: None,
                    riders: info.riders,
                }),
                None => Plan::Missing(Why::Imported),
            }
        }
        _ => Plan::Missing(Why::Kind),
    }
}

// -------------------------------------------------------- start beside

/// A point-to-point start is kept this far (metres) before the finish line,
/// so the ride is not over before it begins.
const FINISH_MARGIN: f64 = 5.0;

/// The rider picked to start beside (named, so a note can say who left).
#[derive(Debug, Clone, PartialEq)]
pub struct Beside {
    pub id: u32,
    pub name: String,
}

/// Where on the road to start to be where a rider is: wrapped into the lap
/// on a loop, kept on the road (and short of the finish line) on a
/// point-to-point route.
pub fn start_beside(rider_d: f64, length: f64, is_loop: bool) -> f64 {
    if is_loop {
        rider_d.rem_euclid(length)
    } else {
        rider_d.clamp(0.0, (length - FINISH_MARGIN).max(0.0))
    }
}

/// Whether the rider picked is gone from the room.
pub fn pick_left(pick: Option<&Beside>, present: &[u32]) -> bool {
    pick.is_some_and(|b| !present.contains(&b.id))
}

/// Put a ride that has not started where `rider_d` is. Nothing skipped
/// counts as ridden (`distance` stays 0), and a ghost, which replays the
/// road from the start line, is let go: returns whether one was.
pub fn begin_beside(
    ride: &mut crate::ride::Ride,
    rider_d: f64,
    length: f64,
    is_loop: bool,
) -> bool {
    ride.start_pos = start_beside(rider_d, length, is_loop);
    ride.distance = 0.0;
    let ghost = matches!(ride.companion, Some(crate::ride::Companion::Ghost(_)));
    if ghost {
        ride.companion = None;
    }
    ghost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::{Scenery, Shape};
    use crate::routegen::Hills;
    use relay_wire::RoutePlace;

    fn info(route_ref: Option<RouteRef>, fingerprint: u64, riders: u16) -> RoomInfo {
        RoomInfo {
            exists: true,
            place: Place::Route(RoutePlace {
                fingerprint,
                span_cm: 1,
                is_loop: true,
                route_ref,
            }),
            riders,
        }
    }

    fn spec() -> RandomRoute {
        RandomRoute {
            seed: 0x1234_5678,
            scenery: Scenery::Hills,
            km: 10,
            hills: Hills::Rolling,
            shape: Shape::Loop,
        }
    }

    #[test]
    fn a_ride_under_way_is_asked_about_not_ended() {
        assert_eq!(start(true), Start::AskFirst);
        assert_eq!(start(false), Start::Now);
    }

    #[test]
    fn a_code_with_no_ride_says_so() {
        let none = RoomInfo {
            exists: false,
            place: Place::None,
            riders: 0,
        };
        assert_eq!(plan(&none, &[]), Plan::NoRide);
        assert_eq!(
            plan(&none, &[]).next(),
            Next::Say("No ride with that code".into())
        );
    }

    #[test]
    fn typed_codes_are_checked_before_anything_is_sent() {
        assert_eq!(typed_code("K7M-4PX").as_deref(), Some("k7m4px"));
        assert_eq!(typed_code(" k7m 4px ").as_deref(), Some("k7m4px"));
        for bad in ["", "k7m", "k7m-4pxx", "k7m-4p0", "k7m!4px"] {
            assert_eq!(typed_code(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_built_in_road_is_switched_to_in_the_friends_direction() {
        let base = route::builtin().into_iter().next().unwrap();
        let id = base.id.clone();
        for reversed in [false, true] {
            let r = if reversed {
                base.reversed()
            } else {
                base.clone()
            };
            let i = info(
                Some(RouteRef::BuiltIn {
                    id: id.clone(),
                    reversed,
                }),
                r.fingerprint(),
                3,
            );
            let Plan::Road(road) = plan(&i, &[]) else {
                panic!("expected a road")
            };
            assert_eq!(road.route_id, r.id);
            assert_eq!(road.riders, 3);
            assert!(road.new_random.is_none());
        }
    }

    #[test]
    fn a_built_in_road_that_comes_out_differently_is_not_joined() {
        let id = route::builtin()[0].id.clone();
        let i = info(
            Some(RouteRef::BuiltIn {
                id,
                reversed: false,
            }),
            12345,
            1,
        );
        assert_eq!(plan(&i, &[]), Plan::Missing(Why::Version));
        let i = info(
            Some(RouteRef::BuiltIn {
                id: "no-such-road".into(),
                reversed: false,
            }),
            1,
            1,
        );
        assert_eq!(plan(&i, &[]), Plan::Missing(Why::Version));
    }

    #[test]
    fn a_random_road_is_made_from_its_recipe_once() {
        let s = spec();
        let r = s.route();
        let wire = crate::group::place_of(&r, crate::group::Origin::Random(s.clone()));
        let Place::Route(p) = wire else { panic!() };
        let i = info(p.route_ref.clone(), p.fingerprint, 2);
        // Not held: the recipe comes with the plan.
        let Plan::Road(road) = plan(&i, &[]) else {
            panic!("expected a road")
        };
        assert_eq!(road.route_id, s.id());
        assert_eq!(road.new_random.as_ref(), Some(&s));
        // Held (in either direction): nothing to add.
        let have = [HaveRoute {
            id: format!("{}{}", s.id(), route::REVERSED),
            fingerprint: 0,
        }];
        let Plan::Road(road) = plan(&i, &have) else {
            panic!("expected a road")
        };
        assert!(road.new_random.is_none());
    }

    #[test]
    fn an_imported_road_is_switched_to_only_if_this_pc_has_it() {
        let i = info(Some(RouteRef::Imported { fingerprint: 77 }), 77, 4);
        assert_eq!(plan(&i, &[]), Plan::Missing(Why::Imported));
        assert_eq!(
            plan(&i, &[]).next(),
            Next::Say("Your friend is on an imported route you don't have".into())
        );
        let have = [
            HaveRoute {
                id: "other".into(),
                fingerprint: 1,
            },
            HaveRoute {
                id: "gpx-1".into(),
                fingerprint: 77,
            },
        ];
        let Plan::Road(road) = plan(&i, &have) else {
            panic!("expected a road")
        };
        assert_eq!(road.route_id, "gpx-1");
        assert_eq!(road.riders, 4);
    }

    #[test]
    fn rides_this_version_does_not_know_are_said_plainly() {
        let none = RoomInfo {
            exists: true,
            place: Place::None,
            riders: 1,
        };
        assert_eq!(plan(&none, &[]), Plan::Missing(Why::Kind));
        let unknown = info(Some(RouteRef::Unknown(9)), 1, 1);
        assert_eq!(plan(&unknown, &[]), Plan::Missing(Why::Kind));
        // A recipe with a choice this app does not have.
        let odd = info(
            Some(RouteRef::Random {
                seed: 1,
                scenery: 200,
                km: 10,
                hills: 0,
                shape: 0,
                reversed: false,
            }),
            1,
            1,
        );
        assert_eq!(plan(&odd, &[]), Plan::Missing(Why::Kind));
    }

    #[test]
    fn a_recipe_survives_the_wire() {
        let s = spec();
        let r = s.route().reversed();
        let Place::Route(p) = crate::group::place_of(&r, crate::group::Origin::Random(s.clone()))
        else {
            panic!()
        };
        assert_eq!(recipe_of(&p.route_ref.unwrap()), Some((s, true)));
    }

    #[test]
    fn start_beside_wraps_on_a_loop() {
        assert_eq!(start_beside(1234.5, 5000.0, true), 1234.5);
        assert!((start_beside(5003.0, 5000.0, true) - 3.0).abs() < 1e-9);
        assert!((start_beside(-4.0, 5000.0, true) - 4996.0).abs() < 1e-9);
        assert!((start_beside(12_345.0, 5000.0, true) - 2345.0).abs() < 1e-9);
    }

    #[test]
    fn start_beside_clamps_on_point_to_point() {
        assert_eq!(start_beside(2500.0, 8000.0, false), 2500.0);
        assert_eq!(start_beside(9000.0, 8000.0, false), 8000.0 - FINISH_MARGIN);
        assert_eq!(start_beside(8000.0, 8000.0, false), 8000.0 - FINISH_MARGIN);
        assert_eq!(start_beside(-30.0, 8000.0, false), 0.0);
    }

    #[test]
    fn beside_a_friend_nothing_skipped_is_ridden() {
        use crate::ride::{Mode, Ride};
        let mut ride = Ride::new(Mode::Route, None, None);
        assert!(!begin_beside(&mut ride, 3210.0, 5000.0, true));
        ride.start();
        assert_eq!(ride.start_pos, 3210.0);
        assert_eq!(ride.distance, 0.0);
        assert_eq!(ride.route_pos(), 3210.0);
    }

    #[test]
    fn the_pick_is_cleared_when_the_rider_leaves() {
        let pick = Beside {
            id: 4,
            name: "Lee".into(),
        };
        assert!(!pick_left(Some(&pick), &[1, 4]));
        assert!(pick_left(Some(&pick), &[1, 2]));
        assert!(pick_left(Some(&pick), &[]));
        assert!(!pick_left(None, &[]));
    }
}
