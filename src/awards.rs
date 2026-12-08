//! Awards (badges): a fixed catalogue worked out from the saved rides every
//! time, so deleting a ride takes an award away and nothing drifts.
//! Pure: no screen, no GL. Ids never change or get reused; names and
//! wording may be tuned.
//!
//! Every award here is told from what a saved ride already holds: its
//! distance, climbing, time and route. Finishing a workout is not saved with
//! a ride, so there are no workout awards.

use crate::ride::Summary;
use chrono::{DateTime, Local};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Bronze,
    Silver,
    Gold,
    Special,
}

impl Tier {
    /// Bonus XP for earning an award of this tier.
    pub fn xp(self) -> u64 {
        match self {
            Tier::Bronze => 250,
            Tier::Silver => 500,
            Tier::Gold => 1_000,
            Tier::Special => 2_500,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tier::Bronze => "Bronze",
            Tier::Silver => "Silver",
            Tier::Gold => "Gold",
            Tier::Special => "Special",
        }
    }
}

/// What an award counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    /// Saved rides.
    Rides,
    /// Kilometres in all.
    TotalKm,
    /// Kilometres in the longest ride.
    BestRideKm,
    /// Hours in the longest ride.
    BestRideHours,
    /// Metres climbed in the biggest climbing ride.
    BestRideClimb,
    /// Metres climbed in all.
    TotalClimb,
    /// Rides that went the whole of a built-in route.
    RoutesWhole,
    /// Built-in routes ridden whole at least once.
    BuiltinRoutes,
}

/// The kinds of award, for the picture on each badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Distance,
    OneRide,
    Climbing,
    Routes,
}

impl Metric {
    pub fn family(self) -> Family {
        match self {
            Metric::Rides | Metric::TotalKm => Family::Distance,
            Metric::BestRideKm | Metric::BestRideHours => Family::OneRide,
            Metric::BestRideClimb | Metric::TotalClimb => Family::Climbing,
            Metric::RoutesWhole | Metric::BuiltinRoutes => Family::Routes,
        }
    }

    /// Progress in words: "412 / 500 km", "7 / 10".
    pub fn progress(self, have: f64, target: f64) -> String {
        let n = |v: f64| crate::xp::fmt_xp(v.max(0.0) as u64);
        match self {
            Metric::TotalKm | Metric::BestRideKm => format!("{} / {} km", n(have), n(target)),
            Metric::BestRideHours => format!("{have:.1} / {target:.0} h"),
            Metric::BestRideClimb | Metric::TotalClimb => {
                format!("{} / {} m", n(have), n(target))
            }
            _ => format!("{} / {}", n(have), n(target)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Award {
    pub id: &'static str,
    pub name: &'static str,
    /// One line: how to earn it.
    pub how: &'static str,
    pub tier: Tier,
    pub metric: Metric,
    pub target: f64,
}

impl Award {
    pub fn xp(&self) -> u64 {
        self.tier.xp()
    }
}

const fn award(
    id: &'static str,
    name: &'static str,
    how: &'static str,
    tier: Tier,
    metric: Metric,
    target: f64,
) -> Award {
    Award {
        id,
        name,
        how,
        tier,
        metric,
        target,
    }
}

use Metric as M;
use Tier::{Bronze, Gold, Silver, Special};

/// The catalogue, in the order the shelf shows it.
pub const AWARDS: [Award; 17] = [
    award(
        "first_ride",
        "First Ride",
        "Save your first ride",
        Bronze,
        M::Rides,
        1.0,
    ),
    award(
        "dist_100",
        "Getting Going",
        "Ride 100 km in total",
        Bronze,
        M::TotalKm,
        100.0,
    ),
    award(
        "dist_500",
        "Road Regular",
        "Ride 500 km in total",
        Silver,
        M::TotalKm,
        500.0,
    ),
    award(
        "dist_1000",
        "Four Digits",
        "Ride 1,000 km in total",
        Silver,
        M::TotalKm,
        1_000.0,
    ),
    award(
        "dist_5000",
        "Long Haul",
        "Ride 5,000 km in total",
        Gold,
        M::TotalKm,
        5_000.0,
    ),
    award(
        "dist_10000",
        "Far and Wide",
        "Ride 10,000 km in total",
        Special,
        M::TotalKm,
        10_000.0,
    ),
    award(
        "dist_25000",
        "Beyond the Horizon",
        "Ride 25,000 km in total",
        Special,
        M::TotalKm,
        25_000.0,
    ),
    award(
        "ride_50km",
        "Half Century",
        "Ride 50 km in one ride",
        Bronze,
        M::BestRideKm,
        50.0,
    ),
    award(
        "ride_100km",
        "Full Century",
        "Ride 100 km in one ride",
        Gold,
        M::BestRideKm,
        100.0,
    ),
    award(
        "ride_2h",
        "Two Hours Up",
        "Ride for 2 hours in one ride",
        Bronze,
        M::BestRideHours,
        2.0,
    ),
    award(
        "ride_4h",
        "Marathon Session",
        "Ride for 4 hours in one ride",
        Silver,
        M::BestRideHours,
        4.0,
    ),
    award(
        "climb_ride_1000",
        "Up and Over",
        "Climb 1,000 m in one ride",
        Bronze,
        M::BestRideClimb,
        1_000.0,
    ),
    award(
        "climb_ride_2500",
        "High Ground",
        "Climb 2,500 m in one ride",
        Gold,
        M::BestRideClimb,
        2_500.0,
    ),
    award(
        "climb_8848",
        "Summit Count",
        "Climb 8,848 m in total",
        Silver,
        M::TotalClimb,
        8_848.0,
    ),
    award(
        "climb_50000",
        "Sky High",
        "Climb 50,000 m in total",
        Gold,
        M::TotalClimb,
        50_000.0,
    ),
    award(
        "route_whole",
        "All the Way",
        "Ride the whole of a built-in route in one ride",
        Bronze,
        M::RoutesWhole,
        1.0,
    ),
    award(
        "routes_all",
        "Every Road",
        "Ride the whole of every built-in route",
        Special,
        M::BuiltinRoutes,
        crate::route::BUILTIN_IDS.len() as f64,
    ),
];

/// How far short of a route's length a ride may stop and still have ridden
/// the whole of it: rides begin a few metres past the start arch.
pub const WHOLE_ROUTE_SLACK_M: f64 = 25.0;

/// What the rides add up to, for the awards.
#[derive(Debug, Clone, Default)]
pub struct Tally {
    pub rides: u32,
    pub km: f64,
    pub best_km: f64,
    pub best_hours: f64,
    pub best_climb: f64,
    pub climb: f64,
    pub routes_whole: u32,
    builtin_mask: u16,
}

fn pos(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

/// Which built-in route a ride's route is (either way round).
fn builtin_slot(route_id: &str) -> Option<usize> {
    let id = route_id
        .strip_suffix(crate::route::REVERSED)
        .unwrap_or(route_id);
    crate::route::BUILTIN_IDS.iter().position(|b| *b == id)
}

/// Which built-in route a ride went the whole of: its distance reaches the
/// route's length (a lap of a loop, or start to finish), give or take the
/// few metres between the arch and where rides begin. `route_len` says how
/// long a built-in route is, by its id.
fn whole_builtin(s: &Summary, route_len: &dyn Fn(&str) -> Option<f64>) -> Option<usize> {
    let id = s.route_id.as_deref()?;
    let slot = builtin_slot(id)?;
    let len = route_len(crate::route::BUILTIN_IDS[slot])?;
    // A hair of tolerance, so a ride exactly the slack short is not lost
    // to a float rounding.
    (len > 0.0 && pos(s.distance_m) + WHOLE_ROUTE_SLACK_M + 1e-9 >= len).then_some(slot)
}

impl Tally {
    pub fn add(&mut self, s: &Summary, route_len: &dyn Fn(&str) -> Option<f64>) {
        self.rides += 1;
        let km = pos(s.distance_m) / 1000.0;
        self.km += km;
        self.best_km = self.best_km.max(km);
        self.best_hours = self.best_hours.max(pos(s.secs as f64) / 3600.0);
        let climb = pos(s.ascent_m);
        self.climb += climb;
        self.best_climb = self.best_climb.max(climb);
        if let Some(i) = whole_builtin(s, route_len) {
            self.routes_whole += 1;
            self.builtin_mask |= 1 << i;
        }
    }

    pub fn value(&self, m: Metric) -> f64 {
        match m {
            Metric::Rides => self.rides as f64,
            Metric::TotalKm => self.km,
            Metric::BestRideKm => self.best_km,
            Metric::BestRideHours => self.best_hours,
            Metric::BestRideClimb => self.best_climb,
            Metric::TotalClimb => self.climb,
            Metric::RoutesWhole => self.routes_whole as f64,
            Metric::BuiltinRoutes => self.builtin_mask.count_ones() as f64,
        }
    }
}

/// An award earned, and when (the ride that earned it).
#[derive(Debug, Clone, Copy)]
pub struct Earned {
    pub award: &'static Award,
    pub at: DateTime<Local>,
}

/// Work out the awards over saved rides, oldest first.
pub fn evaluate(
    rides: &[&Summary],
    route_len: &dyn Fn(&str) -> Option<f64>,
) -> (Vec<Earned>, Tally) {
    let mut tally = Tally::default();
    let mut earned: Vec<Earned> = Vec::new();
    let mut open: Vec<&'static Award> = AWARDS.iter().collect();
    for s in rides {
        tally.add(s, route_len);
        open.retain(|a| {
            if tally.value(a.metric) + 1e-9 >= a.target {
                earned.push(Earned {
                    award: a,
                    at: s.start,
                });
                false
            } else {
                true
            }
        });
    }
    // The shelf's order, not the order they were won in.
    earned.sort_by_key(|e| AWARDS.iter().position(|a| a.id == e.award.id));
    (earned, tally)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::HashSet;

    fn ride(day: u32, km: f64, climb: f64, secs: f32) -> Summary {
        let mut s = crate::xp::test_ride(km, climb);
        s.start = Local.with_ymd_and_hms(2026, 6, day, 12, 0, 0).unwrap();
        s.secs = secs;
        s
    }

    /// Built-in route lengths, from the routes themselves.
    fn lens() -> impl Fn(&str) -> Option<f64> {
        let routes = crate::route::builtin();
        move |id: &str| routes.iter().find(|r| r.id == id).map(|r| r.length)
    }

    fn ids(rides: &[Summary]) -> HashSet<&'static str> {
        let v: Vec<&Summary> = rides.iter().collect();
        evaluate(&v, &lens()).0.iter().map(|e| e.award.id).collect()
    }

    fn has(rides: &[Summary], id: &str) -> bool {
        ids(rides).contains(id)
    }

    /// A ride of the whole of a built-in route, `back` metres short of it.
    fn whole(i: usize, day: u32, back: f64) -> Summary {
        let id = crate::route::BUILTIN_IDS[i];
        let len = lens()(id).unwrap();
        let mut s = ride(day, 1.0, 0.0, 600.0);
        s.distance_m = len - back;
        s.route_id = Some(id.to_string());
        s
    }

    #[test]
    fn the_catalogue_is_pinned() {
        let want = [
            "first_ride",
            "dist_100",
            "dist_500",
            "dist_1000",
            "dist_5000",
            "dist_10000",
            "dist_25000",
            "ride_50km",
            "ride_100km",
            "ride_2h",
            "ride_4h",
            "climb_ride_1000",
            "climb_ride_2500",
            "climb_8848",
            "climb_50000",
            "route_whole",
            "routes_all",
        ];
        let got: Vec<&str> = AWARDS.iter().map(|a| a.id).collect();
        assert_eq!(got, want);
        assert_eq!(got.iter().collect::<HashSet<_>>().len(), want.len());
        let names: HashSet<&str> = AWARDS.iter().map(|a| a.name).collect();
        assert_eq!(names.len(), want.len());
        let pinned: Vec<(&str, Tier)> = vec![
            ("first_ride", Bronze),
            ("dist_500", Silver),
            ("dist_5000", Gold),
            ("dist_10000", Special),
            ("routes_all", Special),
        ];
        for (id, tier) in pinned {
            assert_eq!(
                AWARDS.iter().find(|a| a.id == id).unwrap().tier,
                tier,
                "{id}"
            );
        }
        assert_eq!(
            [Bronze, Silver, Gold, Special].map(Tier::xp),
            [250, 500, 1000, 2500]
        );
        // Every award says how to earn it, in one line.
        assert!(AWARDS
            .iter()
            .all(|a| !a.how.is_empty() && !a.how.contains('\n') && !a.name.is_empty()));
        assert_eq!(AWARDS[0].name, "First Ride");
        assert_eq!(AWARDS[16].name, "Every Road");
        // Targets rise within each metric.
        for m in [M::TotalKm, M::TotalClimb] {
            let t: Vec<f64> = AWARDS
                .iter()
                .filter(|a| a.metric == m)
                .map(|a| a.target)
                .collect();
            assert!(t.windows(2).all(|w| w[0] < w[1]), "{m:?}");
        }
    }

    #[test]
    fn every_road_follows_the_built_in_list_and_fits_the_mask() {
        let a = AWARDS.iter().find(|a| a.id == "routes_all").unwrap();
        assert_eq!(a.target, crate::route::BUILTIN_IDS.len() as f64);
        assert!(crate::route::BUILTIN_IDS.len() <= u16::BITS as usize);
    }

    #[test]
    fn total_distance_at_its_thresholds() {
        assert!(!has(&[], "first_ride"));
        assert!(has(&[ride(1, 0.0, 0.0, 60.0)], "first_ride"));
        // 100 km as two rides.
        assert!(!has(
            &[ride(1, 50.0, 0.0, 60.0), ride(2, 49.9, 0.0, 60.0)],
            "dist_100"
        ));
        assert!(has(
            &[ride(1, 50.0, 0.0, 60.0), ride(2, 50.0, 0.0, 60.0)],
            "dist_100"
        ));
        for (id, km) in [
            ("dist_500", 500.0),
            ("dist_1000", 1000.0),
            ("dist_5000", 5000.0),
            ("dist_10000", 10000.0),
            ("dist_25000", 25000.0),
        ] {
            assert!(!has(&[ride(1, km - 0.1, 0.0, 60.0)], id), "{id} under");
            assert!(has(&[ride(1, km, 0.0, 60.0)], id), "{id} at");
            assert!(has(&[ride(1, km + 1.0, 0.0, 60.0)], id), "{id} over");
        }
    }

    #[test]
    fn one_ride_and_climbing_at_their_thresholds() {
        assert!(!has(&[ride(1, 49.9, 0.0, 60.0)], "ride_50km"));
        assert!(has(&[ride(1, 50.0, 0.0, 60.0)], "ride_50km"));
        // Two 30 km rides are not a 50 km ride.
        assert!(!has(
            &[ride(1, 30.0, 0.0, 60.0), ride(2, 30.0, 0.0, 60.0)],
            "ride_50km"
        ));
        assert!(!has(&[ride(1, 99.9, 0.0, 60.0)], "ride_100km"));
        assert!(has(&[ride(1, 100.0, 0.0, 60.0)], "ride_100km"));
        assert!(!has(&[ride(1, 1.0, 0.0, 7199.0)], "ride_2h"));
        assert!(has(&[ride(1, 1.0, 0.0, 7200.0)], "ride_2h"));
        assert!(!has(&[ride(1, 1.0, 0.0, 14399.0)], "ride_4h"));
        assert!(has(&[ride(1, 1.0, 0.0, 14400.0)], "ride_4h"));
        assert!(!has(&[ride(1, 1.0, 999.0, 60.0)], "climb_ride_1000"));
        assert!(has(&[ride(1, 1.0, 1000.0, 60.0)], "climb_ride_1000"));
        assert!(!has(&[ride(1, 1.0, 2499.0, 60.0)], "climb_ride_2500"));
        assert!(has(&[ride(1, 1.0, 2500.0, 60.0)], "climb_ride_2500"));
        // Total climbing adds up over rides.
        let nine: Vec<Summary> = (1..=9).map(|d| ride(d, 1.0, 1000.0, 60.0)).collect();
        assert!(!has(&nine[..8], "climb_8848"));
        assert!(has(&nine, "climb_8848"));
        assert!(!has(&nine, "climb_50000"));
        let big = [ride(1, 1.0, 50_000.0, 60.0)];
        assert!(has(&big, "climb_50000"));
    }

    #[test]
    fn broken_figures_do_not_earn_or_break_anything() {
        let s = ride(1, f64::NAN, f64::INFINITY, f32::NAN);
        assert!(has(std::slice::from_ref(&s), "first_ride"));
        assert!(!has(&[s], "dist_100"));
        assert!(!has(&[ride(1, -500.0, -9000.0, -5.0)], "dist_100"));
    }

    #[test]
    fn a_whole_route_is_told_from_the_ride_and_the_routes_length() {
        // The ride must be on a built-in route, and cover its length less the
        // few metres the start arch is behind.
        assert!(!has(&[ride(1, 99.0, 0.0, 600.0)], "route_whole"));
        for i in 0..crate::route::BUILTIN_IDS.len() {
            assert!(has(&[whole(i, 1, 0.0)], "route_whole"), "{i} exactly");
            assert!(has(&[whole(i, 1, 25.0)], "route_whole"), "{i} 25 m short");
            assert!(
                !has(&[whole(i, 1, 100.0)], "route_whole"),
                "{i} 100 m short"
            );
            // The edge, not left to how the sum rounds: a hair inside the
            // slack counts, a millimetre outside does not.
            let len = lens()(crate::route::BUILTIN_IDS[i]).unwrap();
            let mut s = whole(i, 1, 0.0);
            s.distance_m = len - WHOLE_ROUTE_SLACK_M - 1e-10;
            assert!(has(&[s.clone()], "route_whole"), "{i} at the edge");
            s.distance_m = len - WHOLE_ROUTE_SLACK_M - 1e-3;
            assert!(!has(&[s], "route_whole"), "{i} 1 mm past the edge");
        }
        // A route that is not built in (imported or random) does not count,
        // however far it was ridden.
        let mut other = ride(1, 500.0, 0.0, 600.0);
        other.route_id = Some("my-gpx-route".into());
        assert!(!has(&[other.clone()], "route_whole"));
        // No route saved (an old ride): does not count either.
        other.route_id = None;
        assert!(!has(&[other], "route_whole"));
    }

    #[test]
    fn every_road_needs_each_built_in_route_whole_either_way_round() {
        let n = crate::route::BUILTIN_IDS.len();
        let mut rides: Vec<Summary> = (0..n).map(|i| whole(i, 1 + i as u32, 0.0)).collect();
        // One of them ridden the other way round.
        let rev = format!("{}{}", crate::route::BUILTIN_IDS[2], crate::route::REVERSED);
        rides[2].route_id = Some(rev);
        assert!(has(&rides, "routes_all"));
        assert!(!has(&rides[..n - 1], "routes_all"));
        // The same road twice is not two roads.
        let mut twice = rides[..n - 1].to_vec();
        twice.push(whole(0, 20, 0.0));
        assert!(!has(&twice, "routes_all"));
        // Started but not finished does not count.
        let mut short = rides.clone();
        short[0] = whole(0, 1, 500.0);
        assert!(!has(&short, "routes_all"));
    }

    #[test]
    fn deleting_a_ride_takes_its_award_away() {
        let mut h = vec![ride(1, 60.0, 0.0, 60.0), ride(2, 60.0, 0.0, 60.0)];
        assert!(has(&h, "dist_100"));
        h.remove(1);
        assert!(!has(&h, "dist_100"));
        assert!(has(&h, "first_ride"));
    }

    #[test]
    fn an_award_is_dated_by_the_ride_that_earned_it() {
        let h = [
            ride(1, 60.0, 0.0, 60.0),
            ride(5, 60.0, 0.0, 60.0),
            ride(9, 1.0, 0.0, 60.0),
        ];
        let v: Vec<&Summary> = h.iter().collect();
        let (e, t) = evaluate(&v, &lens());
        let d = e.iter().find(|e| e.award.id == "dist_100").unwrap();
        assert_eq!(d.at, h[1].start);
        let f = e.iter().find(|e| e.award.id == "first_ride").unwrap();
        assert_eq!(f.at, h[0].start);
        assert!((t.km - 121.0).abs() < 1e-9);
    }

    #[test]
    fn an_old_saved_ride_loads_and_counts() {
        // A ride saved before routes were recorded has no route_id.
        let mut v = serde_json::to_value(ride(1, 120.0, 0.0, 60.0)).unwrap();
        v.as_object_mut().unwrap().remove("route_id");
        let s: Summary = serde_json::from_value(v).unwrap();
        let got = ids(&[s]);
        assert!(got.contains("dist_100") && got.contains("ride_100km"));
        assert!(!got.contains("route_whole"));
    }
}
