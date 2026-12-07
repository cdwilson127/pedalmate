//! What Home says about where people are: the road of the day, the busiest
//! road the rider can load, the total riding now. Pure: no network, no GL.

use chrono::{Datelike, NaiveDate};
use relay_wire::RoomCount;

/// The road of the day: one of `ids`, chosen by the UTC date alone, so every
/// machine names the same road on the same day and early riders still meet.
pub fn route_of_day<'a>(utc_date: NaiveDate, ids: &[&'a str]) -> Option<&'a str> {
    if ids.is_empty() {
        return None;
    }
    // Days since the calendar's day 1, stepped by a prime so neighbouring
    // days are not neighbouring roads.
    let n = utc_date.num_days_from_ce() as i64;
    Some(ids[(n * 5).rem_euclid(ids.len() as i64) as usize])
}

/// A road the rider can load, by its fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loadable {
    pub fingerprint: u64,
    /// The caller's own number for it (an index into its routes).
    pub index: usize,
}

/// The roads with people on them that the rider can load, busiest first
/// (ties keep the relay's order). Rooms on other roads are left out.
pub fn busy_roads(counts: &[RoomCount], loadable: &[Loadable]) -> Vec<(usize, u16)> {
    let mut v: Vec<(usize, u16)> = counts
        .iter()
        .filter(|c| c.riders > 0)
        .filter_map(|c| {
            loadable
                .iter()
                .find(|l| l.fingerprint == c.fingerprint)
                .map(|l| (l.index, c.riders))
        })
        .collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.1));
    v
}

/// Riders on roads the rider cannot load.
pub fn riders_elsewhere(counts: &[RoomCount], loadable: &[Loadable]) -> u32 {
    counts
        .iter()
        .filter(|c| !loadable.iter().any(|l| l.fingerprint == c.fingerprint))
        .map(|c| c.riders as u32)
        .sum()
}

/// Everyone riding on the server's open roads.
pub fn total_riding(counts: &[RoomCount]) -> u32 {
    counts.iter().map(|c| c.riders as u32).sum()
}

/// The road Ride now features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Featured {
    /// The busiest road the rider can load, with the people on it.
    Busy { index: usize, riders: u16 },
    /// Every road is quiet (or no counts): the road of the day.
    OfTheDay { index: usize },
}

/// `day_index` is the road of the day's number in the caller's routes.
pub fn featured(counts: Option<&[RoomCount]>, loadable: &[Loadable], day_index: usize) -> Featured {
    match counts.and_then(|c| busy_roads(c, loadable).first().copied()) {
        Some((index, riders)) => Featured::Busy { index, riders },
        None => Featured::OfTheDay { index: day_index },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn rc(fingerprint: u64, riders: u16) -> RoomCount {
        RoomCount {
            fingerprint,
            span_cm: 1_000_000,
            is_loop: true,
            riders,
        }
    }

    fn roads() -> Vec<Loadable> {
        (0..3)
            .map(|i| Loadable {
                fingerprint: 100 + i as u64,
                index: i,
            })
            .collect()
    }

    #[test]
    fn the_road_of_the_day_depends_only_on_the_utc_date() {
        let ids = crate::route::BUILTIN_IDS;
        let a = route_of_day(d(2026, 12, 7), &ids);
        assert_eq!(a, route_of_day(d(2026, 12, 7), &ids));
        // Fixed answers: change them and every installed app disagrees.
        assert_eq!(a, Some("sakura-lake"));
        assert_eq!(route_of_day(d(2026, 12, 8), &ids), Some("island-coast"));
        // Seven days in a row cover all seven roads.
        let week: std::collections::HashSet<_> = (0..7)
            .map(|i| route_of_day(d(2026, 12, 7) + chrono::Duration::days(i), &ids))
            .collect();
        assert_eq!(week.len(), 7);
        assert_eq!(route_of_day(d(2026, 12, 7), &[]), None);
    }

    #[test]
    fn the_busiest_road_the_rider_can_load_is_featured() {
        let counts = [rc(999, 50), rc(101, 4), rc(102, 9), rc(100, 0)];
        let f = featured(Some(&counts), &roads(), 2);
        assert_eq!(
            f,
            Featured::Busy {
                index: 2,
                riders: 9
            }
        );
        assert_eq!(busy_roads(&counts, &roads()), vec![(2, 9), (1, 4)]);
        assert_eq!(riders_elsewhere(&counts, &roads()), 50);
        assert_eq!(total_riding(&counts), 63);
    }

    #[test]
    fn a_quiet_server_or_no_counts_features_the_road_of_the_day() {
        assert_eq!(
            featured(Some(&[]), &roads(), 1),
            Featured::OfTheDay { index: 1 }
        );
        // Busy only on a road the rider does not have.
        assert_eq!(
            featured(Some(&[rc(999, 30)]), &roads(), 1),
            Featured::OfTheDay { index: 1 }
        );
        assert_eq!(featured(None, &roads(), 0), Featured::OfTheDay { index: 0 });
    }
}
