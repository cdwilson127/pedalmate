//! Awards (badges): a fixed catalogue worked out from the saved rides every
//! time, so deleting a ride can take an award away and nothing drifts.
//! Pure: no screen, no GL. Ids never change or get reused; names and
//! wording may be tuned.

use crate::challenges::WITH_OTHERS_SECS;
use crate::ride::{RideSource, Summary};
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
    /// Rides that went the whole route.
    RoutesWhole,
    /// Built-in routes finished at least once.
    BuiltinRoutes,
    /// Workouts finished.
    Workouts,
    /// Rides with real riders about.
    OthersRides,
    /// Reactions sent.
    Reactions,
    /// The longest run of weeks that met the weekly goal.
    Streak,
    /// Monthly challenges finished.
    Challenges,
}

/// The kinds of award, for the picture on each badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Distance,
    OneRide,
    Climbing,
    Routes,
    Workouts,
    Others,
    Consistency,
    Challenges,
}

impl Metric {
    pub fn family(self) -> Family {
        match self {
            Metric::Rides | Metric::TotalKm => Family::Distance,
            Metric::BestRideKm | Metric::BestRideHours => Family::OneRide,
            Metric::BestRideClimb | Metric::TotalClimb => Family::Climbing,
            Metric::RoutesWhole | Metric::BuiltinRoutes => Family::Routes,
            Metric::Workouts => Family::Workouts,
            Metric::OthersRides | Metric::Reactions => Family::Others,
            Metric::Streak => Family::Consistency,
            Metric::Challenges => Family::Challenges,
        }
    }
}

impl Metric {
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
pub const AWARDS: [Award; 30] = [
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
        "Finish a whole route: a full lap, or start to finish",
        Bronze,
        M::RoutesWhole,
        1.0,
    ),
    award(
        "routes_all",
        "Every Road",
        "Finish every built-in route once",
        Special,
        M::BuiltinRoutes,
        crate::route::BUILTIN_IDS.len() as f64,
    ),
    award(
        "workout_1",
        "Work Done",
        "Finish your first workout",
        Bronze,
        M::Workouts,
        1.0,
    ),
    award(
        "workout_10",
        "Interval Regular",
        "Finish 10 workouts",
        Silver,
        M::Workouts,
        10.0,
    ),
    award(
        "workout_50",
        "Training Block",
        "Finish 50 workouts",
        Gold,
        M::Workouts,
        50.0,
    ),
    award(
        "others_1",
        "Better Together",
        "Ride 10 minutes with real riders near you",
        Bronze,
        M::OthersRides,
        1.0,
    ),
    award(
        "others_10",
        "Group Regular",
        "Ride with others 10 times",
        Silver,
        M::OthersRides,
        10.0,
    ),
    award(
        "others_50",
        "Pack Rider",
        "Ride with others 50 times",
        Gold,
        M::OthersRides,
        50.0,
    ),
    award(
        "react_25",
        "Good Vibes",
        "Send 25 reactions",
        Bronze,
        M::Reactions,
        25.0,
    ),
    award(
        "react_100",
        "Cheerleader",
        "Send 100 reactions",
        Silver,
        M::Reactions,
        100.0,
    ),
    award(
        "streak_4",
        "Month Strong",
        "Meet your weekly goal 4 weeks in a row",
        Silver,
        M::Streak,
        4.0,
    ),
    award(
        "streak_12",
        "Season Strong",
        "Meet your weekly goal 12 weeks in a row",
        Gold,
        M::Streak,
        12.0,
    ),
    award(
        "streak_26",
        "Half-Year Habit",
        "Meet your weekly goal 26 weeks in a row",
        Special,
        M::Streak,
        26.0,
    ),
    award(
        "challenge_1",
        "Challenge Accepted",
        "Finish a monthly challenge",
        Silver,
        M::Challenges,
        1.0,
    ),
    award(
        "challenge_6",
        "Challenge Collector",
        "Finish 6 monthly challenges",
        Gold,
        M::Challenges,
        6.0,
    ),
];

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
    pub workouts: u32,
    pub others_rides: u32,
    pub reactions: u32,
    pub streak: u32,
    pub challenges: u32,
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

impl Tally {
    pub fn add(&mut self, s: &Summary) {
        self.rides += 1;
        let km = pos(s.distance_m) / 1000.0;
        self.km += km;
        self.best_km = self.best_km.max(km);
        self.best_hours = self.best_hours.max(pos(s.secs as f64) / 3600.0);
        let climb = pos(s.ascent_m);
        self.climb += climb;
        self.best_climb = self.best_climb.max(climb);
        if s.route_done {
            self.routes_whole += 1;
            if let Some(i) = s.route_id.as_deref().and_then(builtin_slot) {
                self.builtin_mask |= 1 << i;
            }
        }
        self.workouts += s.workout_done as u32;
        self.others_rides += (s.with_others_secs >= WITH_OTHERS_SECS) as u32;
        self.reactions = self.reactions.saturating_add(s.reactions_sent);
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
            Metric::Workouts => self.workouts as f64,
            Metric::OthersRides => self.others_rides as f64,
            Metric::Reactions => self.reactions as f64,
            Metric::Streak => self.streak as f64,
            Metric::Challenges => self.challenges as f64,
        }
    }
}

/// An award earned, and when (the ride that earned it).
#[derive(Debug, Clone, Copy)]
pub struct Earned {
    pub award: &'static Award,
    pub at: DateTime<Local>,
}

/// Whether the rides alone decide a metric (the streak and challenges come
/// from the goal and the months instead).
fn from_rides(m: Metric) -> bool {
    !matches!(m, Metric::Streak | Metric::Challenges)
}

/// Work out the awards over rides (ridden ones, oldest first). `streak_marks`
/// are the weekly goal's (run length, last ride of that week) when the run
/// first reached each length; `challenges_done` is when each finished month
/// was finished, oldest first.
pub fn evaluate(
    rides: &[&Summary],
    streak_marks: &[(u32, DateTime<Local>)],
    challenges_done: &[DateTime<Local>],
) -> (Vec<Earned>, Tally) {
    let mut tally = Tally::default();
    let mut earned: Vec<Earned> = Vec::new();
    let mut open: Vec<&'static Award> = AWARDS.iter().filter(|a| from_rides(a.metric)).collect();
    for s in rides.iter().filter(|s| s.source == RideSource::Ridden) {
        tally.add(s);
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
    tally.streak = streak_marks.iter().map(|m| m.0).max().unwrap_or(0);
    tally.challenges = challenges_done.len() as u32;
    for a in AWARDS.iter().filter(|a| !from_rides(a.metric)) {
        let at = match a.metric {
            Metric::Streak => streak_marks
                .iter()
                .find(|m| m.0 as f64 >= a.target)
                .map(|m| m.1),
            _ => challenges_done.get(a.target as usize - 1).copied(),
        };
        if let Some(at) = at {
            earned.push(Earned { award: a, at });
        }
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
        Summary {
            start: Local.with_ymd_and_hms(2026, 6, day, 12, 0, 0).unwrap(),
            name: "Free ride".into(),
            workout_id: None,
            secs,
            distance_m: km * 1000.0,
            ascent_m: climb,
            avg_power: 150.0,
            np: 160.0,
            tss: 50.0,
            kj: 500.0,
            avg_hr: None,
            avg_cadence: None,
            file: String::new(),
            ftp_estimate: None,
            lthr_estimate: None,
            hr_zones: Vec::new(),
            power_zones: Vec::new(),
            max_hr: None,
            icu_id: None,
            strava_id: None,
            best: Vec::new(),
            route_id: None,
            source: RideSource::Ridden,
            with_others_secs: 0.0,
            reactions_sent: 0,
            workout_done: false,
            route_done: false,
            frame: None,
            wheels: None,
            ftp_suggestion: None,
            skips: None,
        }
    }

    fn ids(rides: &[Summary]) -> HashSet<&'static str> {
        let v: Vec<&Summary> = rides.iter().collect();
        evaluate(&v, &[], &[])
            .0
            .iter()
            .map(|e| e.award.id)
            .collect()
    }

    fn has(rides: &[Summary], id: &str) -> bool {
        ids(rides).contains(id)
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
            "workout_1",
            "workout_10",
            "workout_50",
            "others_1",
            "others_10",
            "others_50",
            "react_25",
            "react_100",
            "streak_4",
            "streak_12",
            "streak_26",
            "challenge_1",
            "challenge_6",
        ];
        let got: Vec<&str> = AWARDS.iter().map(|a| a.id).collect();
        assert_eq!(got, want);
        assert_eq!(AWARDS.len(), 30);
        assert_eq!(got.iter().collect::<HashSet<_>>().len(), 30);
        let names: HashSet<&str> = AWARDS.iter().map(|a| a.name).collect();
        assert_eq!(names.len(), 30);
        let pinned: Vec<(&str, Tier)> = vec![
            ("first_ride", Bronze),
            ("dist_1000", Silver),
            ("dist_5000", Gold),
            ("dist_10000", Special),
            ("routes_all", Special),
            ("streak_26", Special),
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
        for m in [M::TotalKm, M::TotalClimb, M::Workouts, M::Streak] {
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
        assert!(has(
            &[ride(1, 50.0, 0.0, 60.0), ride(2, 60.0, 0.0, 60.0)],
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
    fn routes_workouts_and_others() {
        let mut r = ride(1, 10.0, 0.0, 600.0);
        assert!(!has(&[r.clone()], "route_whole"));
        r.route_done = true;
        assert!(has(&[r.clone()], "route_whole"));
        // Every built-in once: six is not enough, seven (either way round)
        // is, and an unknown route does not count.
        let mut rides: Vec<Summary> = Vec::new();
        for (i, id) in crate::route::BUILTIN_IDS.iter().enumerate() {
            let mut s = ride(1 + i as u32, 10.0, 0.0, 600.0);
            s.route_done = true;
            s.route_id = Some(if i == 2 {
                format!("{id}{}", crate::route::REVERSED)
            } else {
                id.to_string()
            });
            rides.push(s);
        }
        assert!(has(&rides, "routes_all"));
        assert!(!has(&rides[..6], "routes_all"));
        let mut six = rides[..6].to_vec();
        let mut other = ride(9, 10.0, 0.0, 600.0);
        other.route_done = true;
        other.route_id = Some("my-gpx-route".into());
        six.push(other);
        assert!(!has(&six, "routes_all"));
        // Started but not finished does not count.
        let mut unfinished = rides.clone();
        unfinished[0].route_done = false;
        assert!(!has(&unfinished, "routes_all"));

        let w: Vec<Summary> = (1..=10)
            .map(|d| {
                let mut s = ride(d, 1.0, 0.0, 600.0);
                s.workout_done = true;
                s
            })
            .collect();
        assert!(has(&w[..1], "workout_1"));
        assert!(!has(&w[..9], "workout_10"));
        assert!(has(&w, "workout_10"));
        let mut started = ride(1, 1.0, 0.0, 600.0);
        started.workout_id = Some("w".into());
        assert!(!has(&[started], "workout_1"));
        let many: Vec<Summary> = (0..50)
            .map(|i| {
                let mut s = ride(1 + i % 28, 1.0, 0.0, 600.0);
                s.workout_done = true;
                s
            })
            .collect();
        assert!(has(&many, "workout_50"));
        assert!(!has(&many[..49], "workout_50"));

        let mut o = ride(1, 10.0, 0.0, 3600.0);
        o.with_others_secs = 599.0;
        assert!(!has(&[o.clone()], "others_1"));
        o.with_others_secs = 600.0;
        assert!(has(&[o.clone()], "others_1"));
        let t: Vec<Summary> = (0..10).map(|_| o.clone()).collect();
        assert!(has(&t, "others_10"));
        assert!(!has(&t[..9], "others_10"));
        let t: Vec<Summary> = (0..50).map(|_| o.clone()).collect();
        assert!(has(&t, "others_50"));

        let mut re = ride(1, 1.0, 0.0, 600.0);
        re.reactions_sent = 24;
        assert!(!has(&[re.clone()], "react_25"));
        let mut re2 = re.clone();
        re2.reactions_sent = 1;
        assert!(has(&[re, re2.clone()], "react_25"));
        re2.reactions_sent = 100;
        assert!(has(&[re2], "react_100"));
    }

    #[test]
    fn streaks_and_challenges_come_from_their_marks() {
        let at = Local.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
        let r = [ride(1, 1.0, 0.0, 60.0)];
        let v: Vec<&Summary> = r.iter().collect();
        let marks: Vec<(u32, DateTime<Local>)> = (1..=12).map(|n| (n, at)).collect();
        let (e, t) = evaluate(&v, &marks, &[at; 6]);
        let got: HashSet<&str> = e.iter().map(|e| e.award.id).collect();
        assert!(got.contains("streak_4") && got.contains("streak_12"));
        assert!(!got.contains("streak_26"));
        assert!(got.contains("challenge_1") && got.contains("challenge_6"));
        assert_eq!((t.streak, t.challenges), (12, 6));
        let (e, _) = evaluate(&v, &marks[..3], &[at; 5]);
        let got: HashSet<&str> = e.iter().map(|e| e.award.id).collect();
        assert!(!got.contains("streak_4"));
        assert!(got.contains("challenge_1") && !got.contains("challenge_6"));
    }

    #[test]
    fn simulated_and_imported_rides_count_for_nothing() {
        let mut s = ride(1, 200.0, 5000.0, 20_000.0);
        s.source = RideSource::Simulated;
        assert!(ids(&[s.clone()]).is_empty());
        s.source = RideSource::Imported;
        assert!(ids(&[s]).is_empty());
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
        let (e, t) = evaluate(&v, &[], &[]);
        let d = e.iter().find(|e| e.award.id == "dist_100").unwrap();
        assert_eq!(d.at, h[1].start);
        let f = e.iter().find(|e| e.award.id == "first_ride").unwrap();
        assert_eq!(f.at, h[0].start);
        assert!((t.km - 121.0).abs() < 1e-9);
    }

    #[test]
    fn old_rides_without_the_new_fields_load_and_count_for_what_they_can() {
        let mut v = serde_json::to_value(ride(1, 120.0, 0.0, 60.0)).unwrap();
        let o = v.as_object_mut().unwrap();
        for k in [
            "with_others_secs",
            "reactions_sent",
            "workout_done",
            "route_done",
        ] {
            o.remove(k);
        }
        let s: Summary = serde_json::from_value(v).unwrap();
        assert_eq!(
            (
                s.with_others_secs,
                s.reactions_sent,
                s.workout_done,
                s.route_done
            ),
            (0.0, 0, false, false)
        );
        let got = ids(&[s]);
        assert!(got.contains("dist_100") && got.contains("ride_100km"));
        assert!(!got.contains("workout_1") && !got.contains("others_1"));
    }
}
