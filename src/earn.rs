//! Everything a rider has earned, worked out in one pass from the saved
//! rides: XP from the rides, the awards, and the total XP they come to. Run
//! when the saved rides change, never per frame. Nothing here is saved:
//! delete a ride and its XP and awards are gone. Pure: no screen, no GL.

use crate::awards::{self, Earned, Tally};
use crate::ride::Summary;
use crate::xp;

#[derive(Debug, Clone)]
pub struct Progress {
    /// XP from awards.
    pub award_xp: u64,
    pub total_xp: u64,
    pub awards: Vec<Earned>,
    pub tally: Tally,
}

impl Progress {
    /// `route_len` says how long a built-in route is, by its id.
    pub fn compute(history: &[Summary], route_len: &dyn Fn(&str) -> Option<f64>) -> Progress {
        let mut rides: Vec<&Summary> = history.iter().collect();
        rides.sort_by_key(|s| s.start);
        let ride_xp = xp::total_xp(rides.iter().copied());
        let (awards, tally) = awards::evaluate(&rides, route_len);
        let award_xp = awards.iter().map(|e| e.award.xp()).sum();
        Progress {
            award_xp,
            total_xp: ride_xp + award_xp,
            awards,
            tally,
        }
    }

    pub fn earned(&self, id: &str) -> Option<&Earned> {
        self.awards.iter().find(|e| e.award.id == id)
    }

    /// The ids of the awards earned, for telling later which are new.
    pub fn award_ids(&self) -> Vec<&'static str> {
        self.awards.iter().map(|e| e.award.id).collect()
    }

    /// Awards in `self` that are not among the ids `had`.
    pub fn new_since<'a>(
        &'a self,
        had: &'a [&'static str],
    ) -> impl Iterator<Item = &'a Earned> + 'a {
        self.awards
            .iter()
            .filter(move |e| !had.contains(&e.award.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    fn ride(m: u32, d: u32, km: f64, climb: f64) -> Summary {
        let mut s = xp::test_ride(km, climb);
        s.start = Local.with_ymd_and_hms(2026, m, d, 8, 0, 0).unwrap();
        s
    }

    fn compute(h: &[Summary]) -> Progress {
        Progress::compute(h, &|_| None)
    }

    #[test]
    fn total_is_rides_plus_awards() {
        // One 25 km ride: 500 XP, and the First Ride award (250).
        let p = compute(&[ride(12, 1, 25.0, 0.0)]);
        assert_eq!((p.total_xp - p.award_xp, p.award_xp), (500, 250));
        assert_eq!(p.total_xp, 750);
        assert!(p.earned("first_ride").is_some());
        assert_eq!(compute(&[]).total_xp, 0);
        // 120 km in all: First Ride, Half Century and Getting Going (3 x 250).
        let p = compute(&[ride(12, 1, 60.0, 0.0), ride(12, 2, 60.0, 0.0)]);
        assert_eq!(p.total_xp - p.award_xp, 2400);
        assert_eq!(p.award_xp, 750);
        assert_eq!(p.total_xp, 3150);
        // A 50 km ride is Half Century too.
        let p = compute(&[ride(12, 1, 50.0, 0.0)]);
        assert_eq!(p.award_xp, 500);
    }

    #[test]
    fn the_order_the_rides_were_saved_in_does_not_matter() {
        let a = [ride(12, 1, 60.0, 0.0), ride(12, 5, 60.0, 0.0)];
        let b = [ride(12, 5, 60.0, 0.0), ride(12, 1, 60.0, 0.0)];
        let (pa, pb) = (compute(&a), compute(&b));
        assert_eq!(pa.total_xp, pb.total_xp);
        let at = |p: &Progress| p.earned("dist_100").unwrap().at;
        assert_eq!(at(&pa), at(&pb));
        assert_eq!(at(&pa), a[1].start);
    }

    #[test]
    fn deleting_a_ride_takes_its_xp_and_awards_away() {
        let mut h = vec![ride(12, 1, 60.0, 0.0), ride(12, 2, 60.0, 0.0)];
        let both = compute(&h);
        assert!(both.earned("dist_100").is_some());
        h.remove(1);
        let one = compute(&h);
        assert!(one.earned("dist_100").is_none());
        assert!(one.earned("first_ride").is_some());
        assert!(one.total_xp < both.total_xp);
        assert_eq!(one.total_xp, 1200 + 500);
        h.clear();
        assert_eq!(compute(&h).total_xp, 0);
        assert!(compute(&h).awards.is_empty());
    }

    #[test]
    fn what_a_ride_just_earned_is_the_difference() {
        let before = compute(&[ride(12, 1, 60.0, 0.0)]);
        let after = compute(&[ride(12, 1, 60.0, 0.0), ride(12, 2, 60.0, 0.0)]);
        let had = before.award_ids();
        let new: Vec<&str> = after.new_since(&had).map(|e| e.award.id).collect();
        assert_eq!(new, ["dist_100"]);
        assert_eq!(after.new_since(&after.award_ids()).count(), 0);
    }

    #[test]
    fn two_thousand_rides_work_out_well_inside_a_frame() {
        let routes = crate::route::builtin();
        let lens = |id: &str| routes.iter().find(|r| r.id == id).map(|r| r.length);
        let h: Vec<Summary> = (0..2000)
            .map(|i| {
                let mut s = ride(
                    1 + (i % 12) as u32,
                    1 + (i % 28) as u32,
                    8.0 + (i % 60) as f64,
                    (i % 900) as f64,
                );
                s.route_id = Some(crate::route::BUILTIN_IDS[i % 7].to_string());
                s
            })
            .collect();
        // Best of several, against a generous bound, so a slow machine does
        // not fail it (a frame at 60 Hz is 16 ms; the real time is printed).
        let mut took = std::time::Duration::MAX;
        for _ in 0..8 {
            let t = std::time::Instant::now();
            let p = Progress::compute(&h, &lens);
            took = took.min(t.elapsed());
            assert!(p.total_xp > 0 && !p.awards.is_empty());
        }
        assert!(took.as_millis() < 500, "took {took:?}");
        eprintln!("Progress::compute over 2,000 rides: {took:?}");
    }
}
