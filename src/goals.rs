//! The weekly goal and its streak, worked out from the saved rides and the
//! dated history of goal changes every time, so the same rides always give
//! the same answer. Pure: no screen, no GL.
//!
//! Weeks run Monday to Sunday by the local calendar date of each ride (so a
//! clock change never moves a ride into another week). A week is judged by
//! the goal in force on its last day. The streak is the run of weeks that
//! met their goal; a missed week quietly resets it. Weeks before the first
//! goal do not count.

use crate::ride::Summary;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// XP for a met week: this much for each week of the streak...
pub const BONUS_PER_WEEK: u64 = 100;
/// ...up to this much.
pub const BONUS_CAP: u64 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GoalKind {
    Rides,
    Hours,
    Km,
}

impl GoalKind {
    pub const ALL: [GoalKind; 3] = [GoalKind::Rides, GoalKind::Hours, GoalKind::Km];

    pub fn label(self) -> &'static str {
        match self {
            GoalKind::Rides => "Rides",
            GoalKind::Hours => "Hours",
            GoalKind::Km => "Distance",
        }
    }
}

/// A weekly goal: so many rides, hours or kilometres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WeeklyGoal {
    pub kind: GoalKind,
    /// Rides, hours or kilometres.
    pub amount: f32,
}

impl WeeklyGoal {
    /// What a first goal starts as.
    pub const START: WeeklyGoal = WeeklyGoal {
        kind: GoalKind::Rides,
        amount: 3.0,
    };

    /// How much a week has done towards it.
    pub fn done(&self, w: &WeekStat) -> f64 {
        match self.kind {
            GoalKind::Rides => w.rides as f64,
            GoalKind::Hours => w.secs / 3600.0,
            GoalKind::Km => w.km,
        }
    }

    pub fn met(&self, w: &WeekStat) -> bool {
        self.amount > 0.0 && self.done(w) + 1e-9 >= self.amount as f64
    }
}

/// One change of the goal, saved with its date: `None` turns it off.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GoalChange {
    pub date: NaiveDate,
    pub goal: Option<WeeklyGoal>,
}

/// The goal in force on a date: the latest change on or before it.
pub fn goal_at(changes: &[GoalChange], date: NaiveDate) -> Option<WeeklyGoal> {
    let mut best: Option<&GoalChange> = None;
    for c in changes.iter().filter(|c| c.date <= date) {
        if best.is_none_or(|b| c.date >= b.date) {
            best = Some(c);
        }
    }
    best.and_then(|c| c.goal)
}

/// Record a change made on `today`. A second change on the same day replaces
/// the first; one that changes nothing is not recorded.
pub fn record_change(changes: &mut Vec<GoalChange>, today: NaiveDate, goal: Option<WeeklyGoal>) {
    if goal_at(changes, today) == goal && changes.iter().all(|c| c.date != today) {
        return;
    }
    changes.retain(|c| c.date != today);
    changes.push(GoalChange { date: today, goal });
    changes.sort_by_key(|c| c.date);
}

/// Whole weeks (Monday to Sunday) since a fixed Monday: the same for every
/// date in a week.
pub fn week_index(d: NaiveDate) -> i64 {
    // Day 1 (0001-01-01) is a Monday.
    ((d.num_days_from_ce() - 1) as i64).div_euclid(7)
}

/// The Monday of a week index.
pub fn week_start(index: i64) -> NaiveDate {
    NaiveDate::from_num_days_from_ce_opt((index * 7 + 1) as i32).unwrap_or(NaiveDate::MIN)
}

/// What one week's rides add up to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeekStat {
    pub rides: u32,
    pub secs: f64,
    pub km: f64,
    /// The week's last ride.
    pub last: Option<DateTime<Local>>,
}

/// What some rides of one week add up to.
fn week_stat(rides: &[&Summary]) -> WeekStat {
    let mut w = WeekStat::default();
    for s in rides {
        w.rides += 1;
        w.secs += (s.secs as f64).max(0.0);
        let km = s.distance_m / 1000.0;
        if km.is_finite() && km > 0.0 {
            w.km += km;
        }
        w.last = Some(s.start);
    }
    w
}

/// This week against the goal in force.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThisWeek {
    pub goal: WeeklyGoal,
    pub done: f64,
    pub met: bool,
    /// Days left including today.
    pub days_left: u32,
}

/// Everything the goal works out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GoalState {
    /// Weeks in a row met, counting this week once it is met.
    pub streak: u32,
    /// The longest run ever.
    pub best: u32,
    /// Bonus XP over all the met weeks.
    pub bonus_xp: u64,
    /// Each time the run reached a length for the first time: the length
    /// and the last ride of that week.
    pub marks: Vec<(u32, DateTime<Local>)>,
    pub week: Option<ThisWeek>,
}

/// Bonus XP for a met week that is the `run`th in a row.
pub fn bonus_for(run: u32) -> u64 {
    (BONUS_PER_WEEK * run as u64).min(BONUS_CAP)
}

/// Work out the goal over rides (oldest first, ridden ones only).
pub fn evaluate(rides: &[&Summary], changes: &[GoalChange], today: NaiveDate) -> GoalState {
    let mut state = GoalState::default();
    let Some(first) = changes.iter().map(|c| c.date).min() else {
        return state;
    };
    // Rides from before the first goal was set do not count towards it.
    let mut weeks: BTreeMap<i64, Vec<&Summary>> = BTreeMap::new();
    for s in rides.iter().filter(|s| s.start.date_naive() >= first) {
        weeks
            .entry(week_index(s.start.date_naive()))
            .or_default()
            .push(s);
    }
    let (from, this) = (week_index(first), week_index(today));
    let mut run = 0u32;
    for index in from..=this {
        let week_rides: &[&Summary] = weeks.get(&index).map_or(&[], |v| v.as_slice());
        let stat = week_stat(week_rides);
        let end = week_start(index) + Duration::days(6);
        let goal = goal_at(changes, end);
        let met = goal.is_some_and(|g| g.met(&stat));
        if index == this {
            let days_left = (end - today).num_days() as u32 + 1;
            state.week = goal.map(|goal| ThisWeek {
                goal,
                done: goal.done(&stat),
                met,
                days_left,
            });
        }
        if met {
            run += 1;
            state.bonus_xp += bonus_for(run);
            if run > state.best {
                state.best = run;
                // The ride that met the goal this week.
                let at = goal.and_then(|g| {
                    (1..=week_rides.len())
                        .find(|&n| g.met(&week_stat(&week_rides[..n])))
                        .map(|n| week_rides[n - 1].start)
                });
                if let Some(at) = at.or(stat.last) {
                    state.marks.push((run, at));
                }
            }
        } else if index != this {
            run = 0;
        }
    }
    state.streak = run;
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride::RideSource;
    use chrono::TimeZone;

    fn ride_at(y: i32, m: u32, d: u32, km: f64, secs: f32) -> Summary {
        Summary {
            start: Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap(),
            name: "Free ride".into(),
            workout_id: None,
            secs,
            distance_m: km * 1000.0,
            ascent_m: 0.0,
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

    fn rides_goal(n: f32) -> WeeklyGoal {
        WeeklyGoal {
            kind: GoalKind::Rides,
            amount: n,
        }
    }

    fn change(y: i32, m: u32, d: u32, g: Option<WeeklyGoal>) -> GoalChange {
        GoalChange {
            date: day(y, m, d),
            goal: g,
        }
    }

    fn run(rides: &[Summary], changes: &[GoalChange], today: NaiveDate) -> GoalState {
        let mut v: Vec<&Summary> = rides.iter().collect();
        v.sort_by_key(|s| s.start);
        evaluate(&v, changes, today)
    }

    #[test]
    fn weeks_run_monday_to_sunday() {
        // 2026-12-07 is a Monday.
        assert_eq!(week_start(week_index(day(2026, 12, 7))), day(2026, 12, 7));
        assert_eq!(week_index(day(2026, 12, 13)), week_index(day(2026, 12, 7)));
        assert_eq!(
            week_index(day(2026, 12, 14)),
            week_index(day(2026, 12, 7)) + 1
        );
        assert_eq!(
            week_index(day(2026, 12, 6)) + 1,
            week_index(day(2026, 12, 7))
        );
        assert_eq!(
            week_start(week_index(day(2027, 1, 1)))
                .weekday()
                .number_from_monday(),
            1
        );
    }

    #[test]
    fn no_goal_means_nothing() {
        let r = [ride_at(2026, 12, 1, 30.0, 3600.0)];
        let s = run(&r, &[], day(2026, 12, 8));
        assert_eq!(s, GoalState::default());
        // Turned off: also nothing.
        let s = run(&r, &[change(2026, 11, 1, None)], day(2026, 12, 8));
        assert_eq!((s.streak, s.bonus_xp), (0, 0));
        assert!(s.week.is_none());
    }

    #[test]
    fn a_met_week_starts_a_streak_and_pays_100() {
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 8, 20.0, 3600.0),
        ];
        let c = [change(2026, 12, 1, Some(rides_goal(2.0)))];
        let s = run(&r, &c, day(2026, 12, 8));
        assert_eq!((s.streak, s.best, s.bonus_xp), (1, 1, 100));
        let w = s.week.unwrap();
        assert!(w.met);
        assert_eq!(w.days_left, 6);
        assert_eq!(w.done, 2.0);
    }

    #[test]
    fn this_week_unmet_does_not_break_the_streak_yet() {
        let r = [
            ride_at(2026, 11, 30, 20.0, 3600.0),
            ride_at(2026, 12, 1, 20.0, 3600.0),
        ];
        let c = [change(2026, 11, 25, Some(rides_goal(2.0)))];
        let s = run(&r, &c, day(2026, 12, 8));
        // Last week met; this week (Dec 7 to 13) has no rides yet.
        assert_eq!(s.streak, 1);
        assert!(!s.week.unwrap().met);
        // The week after, still nothing: reset.
        let s = run(&r, &c, day(2026, 12, 15));
        assert_eq!(s.streak, 0);
        assert_eq!(s.best, 1);
        assert_eq!(s.bonus_xp, 100);
    }

    #[test]
    fn a_gap_resets_and_the_bonus_grows_to_the_cap() {
        let c = [change(2026, 1, 1, Some(rides_goal(1.0)))];
        // Weeks of Mondays from 2026-01-05: ride every week for 12 weeks,
        // skip one, ride 2 more.
        let mut r = Vec::new();
        let mut d = day(2026, 1, 5);
        for _ in 0..12 {
            r.push(ride_at(d.year(), d.month(), d.day(), 10.0, 1800.0));
            d += Duration::days(7);
        }
        d += Duration::days(7); // a missed week
        for _ in 0..2 {
            r.push(ride_at(d.year(), d.month(), d.day(), 10.0, 1800.0));
            d += Duration::days(7);
        }
        let s = run(&r, &c, d - Duration::days(1));
        // 100..1000 (weeks 1 to 10), 1000, 1000, then 100, 200.
        let want: u64 = (1..=12).map(bonus_for).sum::<u64>() + 100 + 200;
        assert_eq!(s.bonus_xp, want);
        assert_eq!(want, 5500 + 2000 + 300);
        assert_eq!((s.streak, s.best), (2, 12));
        assert_eq!(bonus_for(1), 100);
        assert_eq!(bonus_for(4), 400);
        assert_eq!(bonus_for(10), 1000);
        assert_eq!(bonus_for(40), 1000);
        // Marks at each new best run.
        assert_eq!(s.marks.len(), 12);
        assert_eq!(s.marks[3].0, 4);
    }

    #[test]
    fn weeks_before_the_first_goal_do_not_count() {
        let r = [
            ride_at(2026, 11, 2, 20.0, 3600.0),
            ride_at(2026, 11, 9, 20.0, 3600.0),
            ride_at(2026, 11, 16, 20.0, 3600.0),
        ];
        let c = [change(2026, 11, 16, Some(rides_goal(1.0)))];
        let s = run(&r, &c, day(2026, 11, 20));
        assert_eq!((s.streak, s.bonus_xp), (1, 100));
    }

    #[test]
    fn rides_before_the_first_goal_do_not_count_in_its_week() {
        // Three rides Mon to Wed, then a 3-ride goal set on Sunday: no
        // streak and no bonus yet.
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 8, 20.0, 3600.0),
            ride_at(2026, 12, 9, 20.0, 3600.0),
        ];
        let c = [change(2026, 12, 13, Some(rides_goal(3.0)))];
        let s = run(&r, &c, day(2026, 12, 13));
        assert_eq!((s.streak, s.bonus_xp), (0, 0));
        assert_eq!(s.week.unwrap().done, 0.0);
        // Rides on or after the day it was set count.
        let c = [change(2026, 12, 8, Some(rides_goal(2.0)))];
        let s = run(&r, &c, day(2026, 12, 13));
        assert_eq!((s.streak, s.bonus_xp), (1, 100));
        // A later change keeps the old rule: the goal at week end judges
        // the whole week, earlier rides included.
        let c = [
            change(2026, 12, 7, Some(rides_goal(5.0))),
            change(2026, 12, 10, Some(rides_goal(3.0))),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 13)).streak, 1);
    }

    #[test]
    fn a_streak_mark_is_dated_by_the_ride_that_met_the_goal() {
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 8, 20.0, 3600.0),
            ride_at(2026, 12, 11, 20.0, 3600.0),
        ];
        let c = [change(2026, 12, 7, Some(rides_goal(2.0)))];
        let s = run(&r, &c, day(2026, 12, 13));
        assert_eq!(s.marks, vec![(1, r[1].start)]);
    }

    #[test]
    fn a_week_is_judged_by_the_goal_in_force_at_its_end() {
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 8, 20.0, 3600.0),
        ];
        // Set to 3 rides on Monday, eased to 2 on Thursday: week 2/2 met.
        let c = [
            change(2026, 12, 7, Some(rides_goal(3.0))),
            change(2026, 12, 10, Some(rides_goal(2.0))),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 14)).streak, 1);
        // Raised the other way: not met.
        let c = [
            change(2026, 12, 7, Some(rides_goal(2.0))),
            change(2026, 12, 10, Some(rides_goal(3.0))),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 14)).streak, 0);
        // The order the changes are saved in does not matter.
        let c = [c[1], c[0]];
        assert_eq!(run(&r, &c, day(2026, 12, 14)).streak, 0);
        assert_eq!(goal_at(&c, day(2026, 12, 9)), Some(rides_goal(2.0)));
        assert_eq!(goal_at(&c, day(2026, 12, 6)), None);
    }

    #[test]
    fn a_streak_crosses_the_year_end() {
        let c = [change(2026, 12, 1, Some(rides_goal(1.0)))];
        let r = [
            ride_at(2026, 12, 14, 10.0, 1800.0),
            ride_at(2026, 12, 21, 10.0, 1800.0),
            ride_at(2026, 12, 28, 10.0, 1800.0),
            ride_at(2027, 1, 4, 10.0, 1800.0),
        ];
        let s = run(&r, &c, day(2027, 1, 5));
        assert_eq!((s.streak, s.best), (4, 4));
        // 2026-12-28 to 2027-01-03 is one week.
        assert_eq!(week_index(day(2026, 12, 28)), week_index(day(2027, 1, 3)));
        assert_ne!(week_index(day(2027, 1, 3)), week_index(day(2027, 1, 4)));
    }

    #[test]
    fn clock_changes_do_not_move_rides_between_weeks() {
        // Days around the usual spring and autumn clock changes: each ride at
        // noon on a Sunday is in the week that ends that day.
        for (y, m, d) in [
            (2026, 3, 29),
            (2026, 4, 5),
            (2026, 9, 27),
            (2026, 10, 25),
            (2026, 11, 1),
        ] {
            let sun = day(y, m, d);
            assert_eq!(sun.weekday().number_from_monday(), 7);
            let r = [ride_at(y, m, d, 10.0, 600.0), ride_at(y, m, d, 10.0, 600.0)];
            let c = [change(y, m, d, Some(rides_goal(2.0)))];
            assert_eq!(run(&r, &c, sun).streak, 1);
            let next = sun + Duration::days(1);
            let r2 = [
                ride_at(y, m, d, 10.0, 600.0),
                ride_at(next.year(), next.month(), next.day(), 10.0, 600.0),
            ];
            assert_eq!(run(&r2, &c, next).streak, 0, "split across Monday");
        }
    }

    #[test]
    fn hours_and_kilometres_goals() {
        let c = [change(
            2026,
            12,
            7,
            Some(WeeklyGoal {
                kind: GoalKind::Hours,
                amount: 2.0,
            }),
        )];
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 9, 20.0, 3599.0),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 13)).streak, 0);
        let r = [
            ride_at(2026, 12, 7, 20.0, 3600.0),
            ride_at(2026, 12, 9, 20.0, 3600.0),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 13)).streak, 1);
        let c = [change(
            2026,
            12,
            7,
            Some(WeeklyGoal {
                kind: GoalKind::Km,
                amount: 100.0,
            }),
        )];
        let r = [
            ride_at(2026, 12, 7, 60.0, 3600.0),
            ride_at(2026, 12, 9, 40.0, 3600.0),
        ];
        assert_eq!(run(&r, &c, day(2026, 12, 13)).streak, 1);
        assert_eq!(run(&r[..1], &c, day(2026, 12, 13)).streak, 0);
    }

    #[test]
    fn recording_changes_keeps_one_per_day_and_skips_no_ops() {
        let mut h = Vec::new();
        record_change(&mut h, day(2026, 12, 1), None);
        assert!(h.is_empty());
        record_change(&mut h, day(2026, 12, 1), Some(rides_goal(3.0)));
        record_change(&mut h, day(2026, 12, 1), Some(rides_goal(4.0)));
        assert_eq!(h.len(), 1);
        record_change(&mut h, day(2026, 12, 2), Some(rides_goal(4.0)));
        assert_eq!(h.len(), 1, "no change, nothing saved");
        record_change(&mut h, day(2026, 12, 9), None);
        assert_eq!(h.len(), 2);
        assert_eq!(goal_at(&h, day(2026, 12, 10)), None);
        assert_eq!(goal_at(&h, day(2026, 12, 5)), Some(rides_goal(4.0)));
    }
}
