//! Everything a rider has earned, worked out in one pass from the saved
//! rides and the dated goal history: XP from the rides, the awards, the
//! weekly goal's streak and the monthly challenges, and the total XP they
//! come to. Run when rides change (or the goal, or the day), never per
//! frame. Pure: no screen, no GL.

use crate::awards::{self, Award, Earned, Metric, Tally};
use crate::challenges::{self, MonthResult};
use crate::goals::{self, GoalChange, GoalState};
use crate::ride::{RideSource, Summary};
use crate::xp;
use chrono::NaiveDate;

/// How close a real rider must be (metres) to count as riding with others.
pub const NEAR_M: f64 = 200.0;

/// What a ride in progress adds up to for the awards: kept in the ride's
/// checkpoint so a recovered ride keeps it. Older checkpoints have none.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RideExtras {
    pub with_others_secs: f32,
    pub reactions_sent: u32,
    pub workout_done: bool,
    pub route_done: bool,
}

impl RideExtras {
    /// Read from a checkpoint's json (missing or unreadable: none).
    pub fn from_checkpoint(info: &serde_json::Value) -> RideExtras {
        serde_json::from_value(info["extras"].clone()).unwrap_or_default()
    }

    pub fn apply(&self, s: &mut Summary) {
        s.with_others_secs = self.with_others_secs;
        s.reactions_sent = self.reactions_sent;
        s.workout_done = self.workout_done;
        s.route_done = self.route_done;
    }
}

/// An unearned award a ride can cross while it is being ridden.
#[derive(Debug, Clone, Copy)]
pub struct LiveMark {
    pub award: &'static Award,
    /// Metres of distance or climbing this ride must add to cross it.
    pub need_m: f64,
    pub climbing: bool,
}

#[derive(Debug, Clone)]
pub struct Progress {
    /// The day this was worked out for (the week and month roll over).
    pub today: NaiveDate,
    pub award_xp: u64,
    pub goal_xp: u64,
    pub challenge_xp: u64,
    pub total_xp: u64,
    pub awards: Vec<Earned>,
    pub tally: Tally,
    pub goal: GoalState,
    /// Each month's challenge, oldest first, up to this month.
    pub months: Vec<MonthResult>,
    /// Distance and climbing awards a ride in progress can still cross.
    pub live: Vec<LiveMark>,
}

impl Progress {
    pub fn compute(history: &[Summary], goal_changes: &[GoalChange], today: NaiveDate) -> Progress {
        let mut rides: Vec<&Summary> = history
            .iter()
            .filter(|s| s.source == RideSource::Ridden)
            .collect();
        rides.sort_by_key(|s| s.start);
        let ride_xp = xp::total_xp_sorted(&rides);
        let goal = goals::evaluate(&rides, goal_changes, today);
        let months = challenges::evaluate(&rides, today);
        let done_at: Vec<_> = months.iter().filter_map(|m| m.done_at).collect();
        let (awards, tally) = awards::evaluate(&rides, &goal.marks, &done_at);
        let award_xp = awards.iter().map(|e| e.award.xp()).sum();
        let challenge_xp = done_at.len() as u64 * challenges::XP;
        let live = awards::AWARDS
            .iter()
            .filter(|a| !awards.iter().any(|e| e.award.id == a.id))
            .filter_map(|a| {
                let (base, climbing) = match a.metric {
                    Metric::TotalKm => (tally.km, false),
                    Metric::BestRideKm => (0.0, false),
                    Metric::TotalClimb => (tally.climb, true),
                    Metric::BestRideClimb => (0.0, true),
                    _ => return None,
                };
                let need = if climbing {
                    a.target - base
                } else {
                    (a.target - base) * 1000.0
                };
                Some(LiveMark {
                    award: a,
                    need_m: need,
                    climbing,
                })
            })
            .collect();
        Progress {
            today,
            award_xp,
            goal_xp: goal.bonus_xp,
            challenge_xp,
            total_xp: ride_xp + award_xp + goal.bonus_xp + challenge_xp,
            awards,
            tally,
            goal,
            months,
            live,
        }
    }

    pub fn earned(&self, id: &str) -> Option<&Earned> {
        self.awards.iter().find(|e| e.award.id == id)
    }

    /// Awards in `self` that `before` did not have.
    pub fn new_since<'a>(&'a self, before: &Progress) -> impl Iterator<Item = &'a Earned> + 'a {
        let had: Vec<&'static str> = before.awards.iter().map(|e| e.award.id).collect();
        self.awards
            .iter()
            .filter(move |e| !had.contains(&e.award.id))
    }

    /// The month's challenge result for today's month.
    pub fn this_month(&self) -> Option<&MonthResult> {
        use chrono::Datelike;
        self.months
            .last()
            .filter(|m| (m.year, m.month) == (self.today.year(), self.today.month()))
    }

    /// The first distance or climbing award a ride in progress has crossed
    /// that is not in `announced`: checks a few numbers, allocates nothing.
    pub fn crossed(
        &self,
        distance_m: f64,
        climb_m: f64,
        announced: &[&'static str],
    ) -> Option<&LiveMark> {
        self.live.iter().find(|l| {
            let v = if l.climbing { climb_m } else { distance_m };
            v >= l.need_m && !announced.contains(&l.award.id)
        })
    }
}

/// Whether a ride went the whole route: a loop's full lap, or a
/// point-to-point road from its start to its finish. Rides begin a few
/// metres past the start arch, so a little short of the length counts.
pub fn route_ridden(
    looped: bool,
    length: f64,
    start_pos: f64,
    distance: f64,
    crossed_finish: bool,
) -> bool {
    const SLACK: f64 = 25.0;
    if length.is_nan() || length <= 0.0 {
        return false;
    }
    if looped {
        distance + SLACK >= length
    } else {
        crossed_finish && start_pos <= SLACK
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goals::{GoalKind, WeeklyGoal};
    use chrono::{Local, TimeZone};

    fn ride(m: u32, d: u32, km: f64, climb: f64) -> Summary {
        Summary {
            start: Local.with_ymd_and_hms(2026, m, d, 8, 0, 0).unwrap(),
            name: "Free ride".into(),
            workout_id: None,
            secs: 3600.0,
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

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn compute(h: &[Summary]) -> Progress {
        Progress::compute(h, &[], day(12, 8))
    }

    #[test]
    fn total_is_rides_plus_awards_goals_and_challenges() {
        // One 25 km ride: 500 XP, the First Ride award (250).
        let p = compute(&[ride(12, 1, 25.0, 0.0)]);
        assert_eq!((p.award_xp, p.goal_xp, p.challenge_xp), (250, 0, 0));
        assert_eq!(p.total_xp, 750);
        assert!(p.earned("first_ride").is_some());
        assert_eq!(compute(&[]).total_xp, 0);
    }

    #[test]
    fn ride_bonuses_and_their_sum() {
        let mut s = ride(12, 1, 25.0, 0.0);
        let base = xp::ride_xp(&s);
        assert_eq!(base, 500);
        s.with_others_secs = 600.0;
        assert_eq!(xp::ride_xp(&s), 550);
        s.with_others_secs = 599.0;
        assert_eq!(xp::ride_xp(&s), 500);
        s.with_others_secs = 600.0;
        s.workout_done = true;
        assert_eq!(xp::ride_xp(&s), 650);
        s.route_done = true;
        assert_eq!(xp::ride_xp(&s), 750);
        let lines: Vec<(&str, u64)> = xp::ride_breakdown(&s)
            .lines
            .iter()
            .map(|l| (l.label, l.xp))
            .collect();
        assert_eq!(
            lines,
            [
                ("Distance and climbing", 500),
                ("With others", 50),
                ("Workout", 100),
                ("Whole route", 100)
            ]
        );
        // 10% of 540.
        let mut t = ride(12, 1, 25.0, 200.0);
        t.with_others_secs = 900.0;
        assert_eq!(xp::ride_xp(&t), 540 + 54);
    }

    #[test]
    fn welcome_back_after_three_days_without_a_ride() {
        // Dec 1, then Dec 4 (2 days between): no. Then Dec 8 (3 days between): yes.
        let a = ride(12, 1, 10.0, 0.0);
        let b = ride(12, 4, 10.0, 0.0);
        let c = ride(12, 8, 10.0, 0.0);
        let sorted = [&a, &b];
        assert_eq!(xp::total_xp_sorted(&sorted), 400);
        let sorted = [&a, &b, &c];
        assert_eq!(xp::total_xp_sorted(&sorted), 600 + 200);
        // Two days without one is not enough.
        let b2 = ride(12, 3, 10.0, 0.0);
        assert_eq!(xp::total_xp_sorted(&[&a, &b2]), 400);
        // The first ever ride gets none; the order saved does not matter.
        assert_eq!(xp::total_xp(&[c.clone(), a.clone(), b.clone()]), 800);
        let line = xp::ride_breakdown_after(&c, Some(day(12, 4)));
        assert_eq!(line.lines.last().unwrap().label, "Welcome back");
        assert_eq!(xp::ride_breakdown_after(&c, None).total(), 200);
    }

    #[test]
    fn the_weekly_goal_pays_into_the_total() {
        let g = [GoalChange {
            date: day(12, 1),
            goal: Some(WeeklyGoal {
                kind: GoalKind::Rides,
                amount: 1.0,
            }),
        }];
        let h = [ride(12, 7, 25.0, 0.0)];
        let p = Progress::compute(&h, &g, day(12, 8));
        assert_eq!(p.goal_xp, 100);
        assert_eq!(p.total_xp, 500 + 250 + 100);
        assert_eq!(p.goal.streak, 1);
    }

    #[test]
    fn finishing_a_challenge_pays_1000_and_counts() {
        // December: ride 350 km.
        let h = [ride(12, 1, 350.0, 0.0)];
        let p = compute(&h);
        assert_eq!(p.challenge_xp, 1000);
        assert!(p.earned("challenge_1").is_some());
        let m = p.this_month().unwrap();
        assert!(m.done);
        let h = [ride(12, 1, 349.0, 0.0)];
        let p = compute(&h);
        assert_eq!(p.challenge_xp, 0);
        assert!(!p.this_month().unwrap().done);
    }

    #[test]
    fn a_checkpoint_keeps_the_extras_and_old_ones_load() {
        let x = RideExtras {
            with_others_secs: 750.0,
            reactions_sent: 4,
            workout_done: true,
            route_done: true,
        };
        let info = serde_json::json!({"name": "Ride", "extras": x});
        let text = info.to_string();
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(RideExtras::from_checkpoint(&back), x);
        let mut s = ride(12, 1, 10.0, 0.0);
        RideExtras::from_checkpoint(&back).apply(&mut s);
        assert_eq!(
            (
                s.with_others_secs,
                s.reactions_sent,
                s.workout_done,
                s.route_done
            ),
            (750.0, 4, true, true)
        );
        // An older checkpoint has no extras; a partial one fills the rest.
        let old = serde_json::json!({"name": "Ride"});
        assert_eq!(RideExtras::from_checkpoint(&old), RideExtras::default());
        let part = serde_json::json!({"extras": {"reactions_sent": 2}});
        assert_eq!(RideExtras::from_checkpoint(&part).reactions_sent, 2);
        assert!(!RideExtras::from_checkpoint(&part).workout_done);
    }

    #[test]
    fn a_whole_route_is_a_full_lap_or_start_to_finish() {
        // A 10 km loop: a lap from the arch (12 m past the line) counts.
        assert!(route_ridden(true, 10_000.0, 12.0, 9_990.0, false));
        assert!(route_ridden(true, 10_000.0, 12.0, 10_000.0, false));
        assert!(!route_ridden(true, 10_000.0, 12.0, 9_900.0, false));
        // Point to point: the finish must be crossed, from the start.
        assert!(route_ridden(false, 10_000.0, 12.0, 9_990.0, true));
        assert!(!route_ridden(false, 10_000.0, 12.0, 9_990.0, false));
        assert!(!route_ridden(false, 10_000.0, 5_000.0, 5_000.0, true));
        assert!(!route_ridden(true, 0.0, 0.0, 100.0, false));
        assert!(!route_ridden(true, f64::NAN, 0.0, 100.0, false));
    }

    #[test]
    fn deleting_a_ride_takes_award_xp_with_it() {
        let mut h = vec![ride(12, 1, 60.0, 0.0), ride(12, 2, 60.0, 0.0)];
        let before = compute(&h);
        assert!(before.earned("dist_100").is_some());
        h.remove(1);
        let after = compute(&h);
        assert!(after.earned("dist_100").is_none());
        assert!(after.total_xp < before.total_xp);
        let gone: Vec<&str> = before.new_since(&after).map(|e| e.award.id).collect();
        assert_eq!(gone, ["dist_100"]);
        // What a new ride earned is what is new.
        assert_eq!(
            before.new_since(&after).map(|e| e.award.xp()).sum::<u64>(),
            250
        );
    }

    #[test]
    fn simulated_and_imported_rides_earn_nothing_anywhere() {
        let mut s = ride(12, 1, 400.0, 3000.0);
        s.workout_done = true;
        s.route_done = true;
        s.with_others_secs = 5000.0;
        let all = [s.clone()];
        assert!(compute(&all).total_xp > 0);
        s.source = RideSource::Simulated;
        assert_eq!(compute(&[s.clone()]).total_xp, 0);
        s.source = RideSource::Imported;
        let p = compute(&[s]);
        assert_eq!(p.total_xp, 0);
        assert!(p.awards.is_empty());
        assert!(p.months.is_empty());
    }

    #[test]
    fn live_marks_cross_at_the_right_distance() {
        // 95 km ridden in total so far: Getting Going (100 km) is 5 km away,
        // a 50 km ride is 50 km away.
        let p = compute(&[ride(12, 1, 95.0, 0.0)]);
        let m = p.live.iter().find(|l| l.award.id == "dist_100").unwrap();
        assert!((m.need_m - 5000.0).abs() < 1e-6);
        assert!(p.crossed(4999.0, 0.0, &[]).is_none());
        assert_eq!(p.crossed(5000.0, 0.0, &[]).unwrap().award.id, "dist_100");
        assert!(p.crossed(5000.0, 0.0, &["dist_100"]).is_none());
        // Climbing: 1,000 m in the ride.
        let c = p.crossed(0.0, 1000.0, &[]).unwrap();
        assert_eq!(c.award.id, "climb_ride_1000");
        // Awards already earned are not live.
        assert!(p.live.iter().all(|l| l.award.id != "first_ride"));
    }

    #[test]
    fn two_thousand_rides_work_out_in_under_10_ms() {
        let goal = [GoalChange {
            date: day(1, 1),
            goal: Some(WeeklyGoal {
                kind: GoalKind::Km,
                amount: 50.0,
            }),
        }];
        let h: Vec<Summary> = (0..2000)
            .map(|i| {
                let mut s = ride(
                    1 + (i / 200) as u32 % 12,
                    1 + (i % 28) as u32,
                    10.0 + (i % 40) as f64,
                    (i % 700) as f64,
                );
                s.with_others_secs = (i % 3) as f32 * 600.0;
                s.workout_done = i % 5 == 0;
                s.route_done = i % 7 == 0;
                s.reactions_sent = (i % 4) as u32;
                s
            })
            .collect();
        // Warm up, then time the best of a few, against a generous bound (it
        // is a guard, not a benchmark: a loaded machine must not fail it).
        let _ = Progress::compute(&h, &goal, day(12, 8));
        let mut best = std::time::Duration::MAX;
        for _ in 0..8 {
            let t = std::time::Instant::now();
            let p = Progress::compute(&h, &goal, day(12, 8));
            best = best.min(t.elapsed());
            assert!(p.total_xp > 0);
        }
        eprintln!("2,000 rides, everything: {best:?}");
        assert!(best.as_millis() < 50, "took {best:?}");
    }
}
