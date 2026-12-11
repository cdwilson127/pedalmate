//! Monthly challenges: one for each calendar month, from a fixed list of
//! twelve (so a month always has the same challenge on every PC), worked
//! out from the saved rides. Finishing one is worth `XP` and counts towards
//! the challenge awards. Pure: no screen, no GL.
//!
//! Ids never change or get reused; the names and sums may be tuned.

use crate::ride::Summary;
use chrono::{DateTime, Datelike, Local, NaiveDate};

/// XP for finishing a month's challenge.
pub const XP: u64 = 1_000;

/// What a challenge counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    Km,
    ClimbM,
    Hours,
    Rides,
    Workouts,
    /// Hours with real riders about.
    OthersHours,
    /// Rides with real riders about.
    OthersRides,
    /// Different days with a ride.
    Days,
}

#[derive(Debug, Clone, Copy)]
pub struct Challenge {
    /// The stable key: for saving results and, later, the server.
    #[allow(dead_code)]
    pub id: &'static str,
    pub name: &'static str,
    /// The month's job, in words.
    pub how: &'static str,
    pub measure: Measure,
    pub target: f64,
}

/// January first. The same month gives the same challenge every year.
pub const CHALLENGES: [Challenge; 12] = [
    Challenge {
        id: "fresh_start",
        name: "Fresh Start",
        how: "Ride 400 km",
        measure: Measure::Km,
        target: 400.0,
    },
    Challenge {
        id: "short_and_sharp",
        name: "Short and Sharp",
        how: "Ride 12 times",
        measure: Measure::Rides,
        target: 12.0,
    },
    Challenge {
        id: "hill_month",
        name: "Hill Month",
        how: "Climb 6,000 m",
        measure: Measure::ClimbM,
        target: 6_000.0,
    },
    Challenge {
        id: "twenty_hours",
        name: "Twenty Hours",
        how: "Ride 20 hours",
        measure: Measure::Hours,
        target: 20.0,
    },
    Challenge {
        id: "workout_month",
        name: "Workout Month",
        how: "Finish 8 workouts",
        measure: Measure::Workouts,
        target: 8.0,
    },
    Challenge {
        id: "better_together",
        name: "Better Together",
        how: "Ride 5 hours with others",
        measure: Measure::OthersHours,
        target: 5.0,
    },
    Challenge {
        id: "five_hundred",
        name: "Five Hundred",
        how: "Ride 500 km",
        measure: Measure::Km,
        target: 500.0,
    },
    Challenge {
        id: "every_other_day",
        name: "Every Other Day",
        how: "Ride on 15 different days",
        measure: Measure::Days,
        target: 15.0,
    },
    Challenge {
        id: "everest_month",
        name: "Everest Month",
        how: "Climb 8,848 m",
        measure: Measure::ClimbM,
        target: 8_848.0,
    },
    Challenge {
        id: "regular_fifteen",
        name: "Regular Fifteen",
        how: "Ride 15 times",
        measure: Measure::Rides,
        target: 15.0,
    },
    Challenge {
        id: "group_rides",
        name: "Group Rides",
        how: "Ride with others 6 times",
        measure: Measure::OthersRides,
        target: 6.0,
    },
    Challenge {
        id: "year_end_push",
        name: "Year-End Push",
        how: "Ride 350 km",
        measure: Measure::Km,
        target: 350.0,
    },
];

/// The challenge of a calendar month (1 to 12).
pub fn for_month(month: u32) -> &'static Challenge {
    &CHALLENGES[(month.clamp(1, 12) - 1) as usize]
}

impl Measure {
    /// Progress in words: "412 / 500 km", "3.5 / 5 h", "7 / 12".
    pub fn progress(self, have: f64, target: f64) -> String {
        let n = |v: f64| crate::xp::fmt_xp(v.max(0.0) as u64);
        match self {
            Measure::Km => format!("{} / {} km", n(have), n(target)),
            Measure::ClimbM => format!("{} / {} m", n(have), n(target)),
            Measure::Hours | Measure::OthersHours => format!("{have:.1} / {target:.0} h"),
            _ => format!("{} / {}", n(have), n(target)),
        }
    }
}

/// One month's challenge against the rides.
#[derive(Debug, Clone, Copy)]
pub struct MonthResult {
    pub year: i32,
    pub month: u32,
    pub challenge: &'static Challenge,
    pub value: f64,
    pub done: bool,
    /// The ride that finished it.
    pub done_at: Option<DateTime<Local>>,
}

/// Seconds with others that count a ride as "with others": the same ten
/// minutes the ride bonus asks for.
pub const WITH_OTHERS_SECS: f32 = 600.0;

/// A month's running totals.
struct Running {
    km: f64,
    climb: f64,
    secs: f64,
    rides: u32,
    workouts: u32,
    others_secs: f64,
    others_rides: u32,
    days: u32,
    last_day: Option<NaiveDate>,
}

impl Running {
    fn value(&self, m: Measure) -> f64 {
        match m {
            Measure::Km => self.km,
            Measure::ClimbM => self.climb,
            Measure::Hours => self.secs / 3600.0,
            Measure::Rides => self.rides as f64,
            Measure::Workouts => self.workouts as f64,
            Measure::OthersHours => self.others_secs / 3600.0,
            Measure::OthersRides => self.others_rides as f64,
            Measure::Days => self.days as f64,
        }
    }
}

fn finite_pos(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

/// Every month from the first ride's to today's, oldest first. `rides` are
/// ridden ones, oldest first.
pub fn evaluate(rides: &[&Summary], today: NaiveDate) -> Vec<MonthResult> {
    let Some(first) = rides.first() else {
        return Vec::new();
    };
    let (mut y, mut m) = (first.start.year(), first.start.month());
    let mut out = Vec::new();
    let mut at = 0;
    while (y, m) <= (today.year(), today.month()) {
        let ch = for_month(m);
        let mut run = Running {
            km: 0.0,
            climb: 0.0,
            secs: 0.0,
            rides: 0,
            workouts: 0,
            others_secs: 0.0,
            others_rides: 0,
            days: 0,
            last_day: None,
        };
        let mut done_at = None;
        while at < rides.len() && (rides[at].start.year(), rides[at].start.month()) <= (y, m) {
            let s = rides[at];
            at += 1;
            if (s.start.year(), s.start.month()) != (y, m) {
                continue;
            }
            run.km += finite_pos(s.distance_m) / 1000.0;
            run.climb += finite_pos(s.ascent_m);
            run.secs += finite_pos(s.secs as f64);
            run.rides += 1;
            run.workouts += s.workout_done as u32;
            run.others_secs += finite_pos(s.with_others_secs as f64);
            run.others_rides += (s.with_others_secs >= WITH_OTHERS_SECS) as u32;
            let d = s.start.date_naive();
            if run.last_day != Some(d) {
                run.last_day = Some(d);
                run.days += 1;
            }
            if done_at.is_none() && run.value(ch.measure) + 1e-9 >= ch.target {
                done_at = Some(s.start);
            }
        }
        out.push(MonthResult {
            year: y,
            month: m,
            challenge: ch,
            value: run.value(ch.measure),
            done: done_at.is_some(),
            done_at,
        });
        if m == 12 {
            (y, m) = (y + 1, 1);
        } else {
            m += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride::RideSource;
    use chrono::TimeZone;
    use std::collections::HashSet;

    fn ride(y: i32, m: u32, d: u32, km: f64, climb: f64, secs: f32) -> Summary {
        Summary {
            start: Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap(),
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

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// The twelve, pinned: ids never change or get reused.
    #[test]
    fn the_twelve_are_pinned() {
        let ids: Vec<&str> = CHALLENGES.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            [
                "fresh_start",
                "short_and_sharp",
                "hill_month",
                "twenty_hours",
                "workout_month",
                "better_together",
                "five_hundred",
                "every_other_day",
                "everest_month",
                "regular_fifteen",
                "group_rides",
                "year_end_push",
            ]
        );
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 12);
        let names: HashSet<&str> = CHALLENGES.iter().map(|c| c.name).collect();
        assert_eq!(names.len(), 12);
        assert_eq!(XP, 1000);
    }

    #[test]
    fn a_month_always_has_the_same_challenge() {
        for m in 1..=12 {
            assert_eq!(for_month(m).id, CHALLENGES[m as usize - 1].id);
            assert_eq!(for_month(m).id, for_month(m).id);
        }
        assert_eq!(for_month(0).id, "fresh_start");
        assert_eq!(for_month(13).id, "year_end_push");
        assert_eq!(for_month(12).how, "Ride 350 km");
    }

    #[test]
    fn progress_and_finishing() {
        // December: Ride 350 km.
        let r = [
            ride(2026, 12, 1, 100.0, 0.0, 3600.0),
            ride(2026, 12, 3, 150.0, 0.0, 3600.0),
            ride(2026, 12, 5, 100.0, 0.0, 3600.0),
        ];
        let v: Vec<&Summary> = r.iter().collect();
        let m = evaluate(&v, day(2026, 12, 8));
        assert_eq!(m.len(), 1);
        assert!(m[0].done);
        assert_eq!(m[0].value, 350.0);
        assert_eq!(m[0].done_at, Some(r[2].start));
        // One under.
        let r2 = [
            r[0].clone(),
            r[1].clone(),
            ride(2026, 12, 5, 99.0, 0.0, 60.0),
        ];
        let v: Vec<&Summary> = r2.iter().collect();
        let m = evaluate(&v, day(2026, 12, 8));
        assert!(!m[0].done);
        assert_eq!(m[0].value, 349.0);
    }

    #[test]
    fn months_are_listed_from_the_first_ride_across_the_year_end() {
        let r = [
            ride(2026, 11, 20, 10.0, 0.0, 600.0),
            ride(2027, 1, 2, 10.0, 0.0, 600.0),
        ];
        let v: Vec<&Summary> = r.iter().collect();
        let m = evaluate(&v, day(2027, 1, 15));
        let ym: Vec<(i32, u32)> = m.iter().map(|x| (x.year, x.month)).collect();
        assert_eq!(ym, [(2026, 11), (2026, 12), (2027, 1)]);
        assert_eq!(m[2].challenge.id, "fresh_start");
        assert_eq!(m[1].value, 0.0);
        assert!(evaluate(&[], day(2027, 1, 15)).is_empty());
    }

    #[test]
    fn each_measure_counts_what_it_says() {
        // March (hill month, 6,000 m), April (twenty hours),
        // May (8 workouts), June (5 h with others), August (15 days),
        // November (6 rides with others).
        let climb = [ride(2026, 3, 2, 10.0, 6000.0, 600.0)];
        let v: Vec<&Summary> = climb.iter().collect();
        assert!(evaluate(&v, day(2026, 3, 30))[0].done);
        let r = [ride(2026, 3, 2, 10.0, 5999.0, 600.0)];
        let v: Vec<&Summary> = r.iter().collect();
        assert!(!evaluate(&v, day(2026, 3, 30))[0].done);

        let r = [ride(2026, 4, 2, 10.0, 0.0, 72_000.0)];
        let v: Vec<&Summary> = r.iter().collect();
        assert!(evaluate(&v, day(2026, 4, 30))[0].done);

        let mut w = ride(2026, 5, 2, 10.0, 0.0, 600.0);
        w.workout_done = true;
        let r: Vec<Summary> = (0..8).map(|_| w.clone()).collect();
        let v: Vec<&Summary> = r.iter().collect();
        assert!(evaluate(&v, day(2026, 5, 30))[0].done);
        assert!(!evaluate(&v[..7], day(2026, 5, 30))[0].done);

        let mut o = ride(2026, 6, 2, 10.0, 0.0, 20_000.0);
        o.with_others_secs = 18_000.0;
        let v = [&o];
        assert!(evaluate(&v, day(2026, 6, 30))[0].done);
        o.with_others_secs = 17_999.0;
        let v = [&o];
        assert!(!evaluate(&v, day(2026, 6, 30))[0].done);

        // Two rides on one day are one day.
        let r: Vec<Summary> = (1..=15)
            .flat_map(|d| {
                [
                    ride(2026, 8, d, 5.0, 0.0, 600.0),
                    ride(2026, 8, d, 5.0, 0.0, 600.0),
                ]
            })
            .collect();
        let v: Vec<&Summary> = r.iter().collect();
        let m = evaluate(&v, day(2026, 8, 31));
        assert!(m[0].done);
        assert_eq!(m[0].value, 15.0);
        assert!(!evaluate(&v[..28], day(2026, 8, 31))[0].done);

        let mut o = ride(2026, 11, 2, 10.0, 0.0, 2000.0);
        o.with_others_secs = 600.0;
        let r: Vec<Summary> = (0..6).map(|_| o.clone()).collect();
        let v: Vec<&Summary> = r.iter().collect();
        assert!(evaluate(&v, day(2026, 11, 30))[0].done);
        let mut short = o.clone();
        short.with_others_secs = 599.0;
        let mut r2 = r.clone();
        r2[0] = short;
        let v: Vec<&Summary> = r2.iter().collect();
        assert!(!evaluate(&v, day(2026, 11, 30))[0].done);
    }
}
