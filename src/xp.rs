//! Experience points and levels, worked out from the saved rides every time
//! (a sum, never a stored counter), so deleting a ride takes its XP away.
//! Pure: no screen, no GL. Levels run 1 to 50; past 50 XP still counts and
//! the level stays 50.

use crate::ride::{RideSource, Summary};
use chrono::NaiveDate;
use std::sync::OnceLock;

/// The highest level.
pub const MAX_LEVEL: u32 = 50;
/// Most XP one ride's distance and climbing can earn: a guard against broken
/// files, not a rule riders will meet.
pub const RIDE_XP_CAP: u64 = 10_000;
/// XP for each kilometre ridden.
pub const XP_PER_KM: f64 = 20.0;
/// Metres climbed for each XP.
pub const M_PER_XP: f64 = 5.0;

/// One line of a ride's XP: what it is for and how much.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XpLine {
    pub label: &'static str,
    pub xp: u64,
}

/// A ride's XP, itemised: later milestones add lines (bonuses) to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RideXp {
    pub lines: Vec<XpLine>,
}

impl RideXp {
    pub fn total(&self) -> u64 {
        self.lines.iter().map(|l| l.xp).sum()
    }
}

/// Distance and climbing XP of a ride, rounded once at the end and capped.
/// Nothing for a ride that was not ridden on a real trainer in the app.
fn base_xp(s: &Summary) -> u64 {
    if s.source != RideSource::Ridden {
        return 0;
    }
    let km = s.distance_m.max(0.0) / 1000.0;
    let xp = km * XP_PER_KM + s.ascent_m.max(0.0) / M_PER_XP;
    (xp.round().min(RIDE_XP_CAP as f64)) as u64
}

/// A ride with real riders near for this long earns the "With others" bonus.
pub const WITH_OTHERS_SECS: f32 = crate::challenges::WITH_OTHERS_SECS;
/// The "With others" bonus, as a share of the ride's distance and climbing XP.
pub const WITH_OTHERS_SHARE: f64 = 0.10;
/// XP for finishing a workout.
pub const WORKOUT_XP: u64 = 100;
/// XP for finishing a whole route.
pub const ROUTE_XP: u64 = 100;
/// XP for the first ride after this many days without one.
pub const WELCOME_BACK_XP: u64 = 200;
pub const WELCOME_BACK_DAYS: i64 = 3;

/// What a ride earned by itself, line by line (empty when it earned
/// nothing): distance and climbing, then the bonuses its own figures give.
pub fn ride_breakdown(s: &Summary) -> RideXp {
    let mut lines = Vec::new();
    if s.source != RideSource::Ridden {
        return RideXp { lines };
    }
    let base = base_xp(s);
    if base > 0 {
        lines.push(XpLine {
            label: "Distance and climbing",
            xp: base,
        });
        if s.with_others_secs >= WITH_OTHERS_SECS {
            lines.push(XpLine {
                label: "With others",
                xp: (base as f64 * WITH_OTHERS_SHARE).round() as u64,
            });
        }
    }
    if s.workout_done {
        lines.push(XpLine {
            label: "Workout",
            xp: WORKOUT_XP,
        });
    }
    if s.route_done {
        lines.push(XpLine {
            label: "Whole route",
            xp: ROUTE_XP,
        });
    }
    RideXp { lines }
}

/// A ride's XP with the welcome-back bonus, given the day of the ridden ride
/// before it (None for the first): 3 or more days without a ride in between.
pub fn ride_breakdown_after(s: &Summary, prev: Option<NaiveDate>) -> RideXp {
    let mut b = ride_breakdown(s);
    // Whole days with no ride in between are the date gap less one: 3 or more.
    let back = prev.is_some_and(|p| (s.start.date_naive() - p).num_days() > WELCOME_BACK_DAYS);
    if back && base_xp(s) > 0 {
        b.lines.push(XpLine {
            label: "Welcome back",
            xp: WELCOME_BACK_XP,
        });
    }
    b
}

/// What a ride earned by itself (no welcome-back: that needs the rides
/// before it).
#[cfg(test)]
pub fn ride_xp(s: &Summary) -> u64 {
    ride_breakdown(s).total()
}

/// The XP of rides, oldest first, with welcome-back bonuses.
pub fn total_xp_sorted(rides: &[&Summary]) -> u64 {
    let mut prev = None;
    let mut sum = 0;
    for s in rides.iter().filter(|s| s.source == RideSource::Ridden) {
        sum += ride_breakdown_after(s, prev).total();
        prev = Some(s.start.date_naive());
    }
    sum
}

/// All the XP in a list of saved rides (ride XP only: awards, goals and
/// challenges add more in `earn`).
#[cfg(test)]
pub fn total_xp(history: &[Summary]) -> u64 {
    let mut v: Vec<&Summary> = history.iter().collect();
    v.sort_by_key(|s| s.start);
    total_xp_sorted(&v)
}

/// Cumulative XP needed to reach each level 1 to 50: fast early, slower
/// later. With n = level - 1 it is 190 n^2 + 310 n^1.28 to the nearest 10.
fn table() -> &'static [u64; MAX_LEVEL as usize] {
    static T: OnceLock<[u64; MAX_LEVEL as usize]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0u64; MAX_LEVEL as usize];
        for (i, v) in t.iter_mut().enumerate() {
            let n = i as f64;
            *v = ((190.0 * n * n + 310.0 * n.powf(1.28)) / 10.0).round() as u64 * 10;
        }
        t
    })
}

/// Total XP at which `level` is reached (levels past 50 count as 50).
pub fn xp_for_level(level: u32) -> u64 {
    table()[level.clamp(1, MAX_LEVEL) as usize - 1]
}

/// The level a total of XP has reached.
pub fn level_for(total_xp: u64) -> u32 {
    table().partition_point(|&x| x <= total_xp) as u32
}

/// XP with thousands separators: 12,340.
pub fn fmt_xp(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Where a total of XP stands: the level and the way to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub level: u32,
    pub total: u64,
    /// XP earned since this level began.
    pub into: u64,
    /// XP between this level and the next (0 at the top).
    pub span: u64,
}

impl Standing {
    pub fn of(total: u64) -> Standing {
        let level = level_for(total);
        let from = xp_for_level(level);
        let span = if level >= MAX_LEVEL {
            0
        } else {
            xp_for_level(level + 1) - from
        };
        Standing {
            level,
            total,
            into: total - from,
            span,
        }
    }

    /// XP still to go to the next level; none at the top.
    pub fn xp_left(self) -> Option<u64> {
        (self.span > 0).then(|| self.span - self.into)
    }

    /// How far along this level, 0 to 1 (full at the top).
    pub fn fraction(&self) -> f32 {
        if self.span == 0 {
            1.0
        } else {
            (self.into as f32 / self.span as f32).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    fn ride(km: f64, climb_m: f64) -> Summary {
        Summary {
            start: Local.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap(),
            name: "Free ride".into(),
            workout_id: None,
            secs: 3600.0,
            distance_m: km * 1000.0,
            ascent_m: climb_m,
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

    #[test]
    fn ride_xp_from_distance_and_climbing() {
        assert_eq!(ride_xp(&ride(25.0, 0.0)), 500);
        assert_eq!(ride_xp(&ride(0.0, 1000.0)), 200);
        assert_eq!(ride_xp(&ride(25.0, 1000.0)), 700);
        // A 1,000 m climbing day is worth 10 km.
        assert_eq!(ride_xp(&ride(10.0, 0.0)), ride_xp(&ride(0.0, 1000.0)));
        assert_eq!(ride_xp(&ride(0.0, 0.0)), 0);
    }

    #[test]
    fn ride_xp_rounds_once_at_the_end() {
        // 0.0124 km = 0.248 XP and 2 m = 0.4 XP: 0.648 rounds to 1, where
        // rounding each part first would give 0.
        assert_eq!(ride_xp(&ride(0.0124, 2.0)), 1);
        assert_eq!(ride_xp(&ride(0.0, 2.0)), 0);
        assert_eq!(ride_xp(&ride(0.0, 2.5)), 1);
    }

    #[test]
    fn ride_xp_is_capped_and_survives_broken_data() {
        assert_eq!(ride_xp(&ride(498.0, 0.0)), 9960);
        assert_eq!(ride_xp(&ride(500.0, 0.0)), RIDE_XP_CAP);
        assert_eq!(ride_xp(&ride(5000.0, 90000.0)), RIDE_XP_CAP);
        assert_eq!(ride_xp(&ride(-5.0, -100.0)), 0);
        assert_eq!(ride_xp(&ride(f64::NAN, f64::NAN)), 0);
        assert_eq!(ride_xp(&ride(f64::INFINITY, 0.0)), RIDE_XP_CAP);
    }

    #[test]
    fn simulated_and_imported_rides_earn_nothing() {
        let mut r = ride(40.0, 500.0);
        assert!(ride_xp(&r) > 0);
        r.source = RideSource::Simulated;
        assert_eq!(ride_xp(&r), 0);
        assert!(ride_breakdown(&r).lines.is_empty());
        r.source = RideSource::Imported;
        assert_eq!(ride_xp(&r), 0);
    }

    #[test]
    fn breakdown_lists_what_the_ride_earned() {
        let b = ride_breakdown(&ride(25.0, 1000.0));
        assert_eq!(
            b.lines,
            vec![XpLine {
                label: "Distance and climbing",
                xp: 700
            }]
        );
        assert_eq!(b.total(), 700);
    }

    /// The whole table, written out from the formula: cumulative XP at which
    /// each level 1 to 50 is reached.
    const TABLE: [u64; 50] = [
        0, 500, 1510, 2970, 4870, 7180, 9910, 13050, 16600, 20550, 24910, 29660, 34820, 40370,
        46330, 52680, 59420, 66560, 74090, 82020, 90340, 99060, 108170, 117660, 127550, 137840,
        148510, 159570, 171030, 182870, 195100, 207730, 220740, 234140, 247930, 262110, 276680,
        291640, 306980, 322710, 338830, 355340, 372240, 389520, 407190, 425250, 443700, 462530,
        481750, 501360,
    ];

    #[test]
    fn the_level_table_is_pinned_and_climbs() {
        for (i, &want) in TABLE.iter().enumerate() {
            assert_eq!(xp_for_level(i as u32 + 1), want, "level {}", i + 1);
        }
        assert!(TABLE.windows(2).all(|w| w[0] < w[1]));
        // Each step is a little longer than the one before.
        assert!(TABLE.windows(3).all(|w| w[1] - w[0] < w[2] - w[1]));
    }

    #[test]
    fn the_anchors_hold_within_ten_percent() {
        // (level, km on a flat road)
        for (level, km) in [
            (2, 25.0),
            (5, 250.0),
            (10, 1000.0),
            (20, 4000.0),
            (30, 9000.0),
            (50, 25000.0),
        ] {
            let got = xp_for_level(level) as f64 / XP_PER_KM;
            assert!(
                (got / km - 1.0).abs() <= 0.10,
                "level {level}: {got} km against {km}"
            );
        }
    }

    #[test]
    fn level_for_at_the_boundaries_and_past_50() {
        assert_eq!(level_for(0), 1);
        assert_eq!(level_for(499), 1);
        assert_eq!(level_for(500), 2);
        assert_eq!(level_for(1509), 2);
        assert_eq!(level_for(1510), 3);
        for l in 1..=50 {
            let x = xp_for_level(l);
            assert_eq!(level_for(x), l);
            if l > 1 {
                assert_eq!(level_for(x - 1), l - 1);
            }
        }
        assert_eq!(level_for(501_359), 49);
        assert_eq!(level_for(501_360), 50);
        assert_eq!(level_for(u64::MAX), 50);
        assert_eq!(xp_for_level(0), 0);
        assert_eq!(xp_for_level(80), 501_360);
    }

    #[test]
    fn standing_says_how_far_to_the_next_level() {
        let s = Standing::of(1_000);
        assert_eq!((s.level, s.into, s.span), (2, 500, 1010));
        assert_eq!(s.xp_left(), Some(510));
        assert!((s.fraction() - 500.0 / 1010.0).abs() < 1e-6);
        let top = Standing::of(600_000);
        assert_eq!(top.level, 50);
        assert_eq!(top.xp_left(), None);
        assert_eq!(top.fraction(), 1.0);
        assert_eq!(Standing::of(0).fraction(), 0.0);
    }

    #[test]
    fn xp_is_written_with_separators() {
        assert_eq!(fmt_xp(0), "0");
        assert_eq!(fmt_xp(999), "999");
        assert_eq!(fmt_xp(1000), "1,000");
        assert_eq!(fmt_xp(12_340), "12,340");
        assert_eq!(fmt_xp(501_360), "501,360");
        assert_eq!(fmt_xp(1_234_567), "1,234,567");
    }

    #[test]
    fn deleting_a_ride_takes_its_xp_away() {
        let mut h = vec![ride(30.0, 0.0), ride(20.0, 500.0)];
        assert_eq!(total_xp(&h), 600 + 500);
        h.remove(0);
        assert_eq!(total_xp(&h), 500);
    }

    #[test]
    fn an_old_summary_without_the_source_loads_and_counts() {
        let mut v = serde_json::to_value(ride(25.0, 0.0)).unwrap();
        v.as_object_mut().unwrap().remove("source");
        let s: Summary = serde_json::from_value(v).unwrap();
        assert_eq!(s.source, RideSource::Ridden);
        assert_eq!(ride_xp(&s), 500);
    }

    #[test]
    fn the_total_over_2000_rides_is_quick() {
        let h: Vec<Summary> = (0..2000)
            .map(|i| ride(10.0 + (i % 40) as f64, (i % 700) as f64))
            .collect();
        // Best of a few, against a generous bound, so a loaded machine does
        // not fail it.
        let mut took = std::time::Duration::MAX;
        for _ in 0..8 {
            let t = std::time::Instant::now();
            let total = total_xp(&h);
            let level = level_for(total);
            took = took.min(t.elapsed());
            assert!(total > 0 && level >= 1);
        }
        assert!(took.as_millis() < 25, "took {took:?}");
        eprintln!("2,000 rides: {took:?}");
    }
}
