//! What one workout's heart rate can tell you, worked out from the 1 Hz
//! samples (pure, no screen). Only what is sound from a single workout:
//! a new highest heart rate, a threshold from a long steady hard effort,
//! how far the heart rate drifted at the same power, how fast it came down
//! after the last hard interval, and the energy used.
//!
//! Readings from a strap that reported noise or lost skin contact never
//! reach the samples (`devices.rs` leaves them out), so a gap here is a
//! reading that was not trusted. Spikes that slipped through are dropped
//! again below.
//!
//! Samples are written only while the workout clock runs: an auto-pause
//! writes none, and skipping a step jumps the clock. So a run of samples is
//! not always a run of time, and every stretch below is checked with
//! `contiguous` before it is believed.

use crate::ride::Sample;
use crate::workout::Segment;

/// Fewest heart rate readings (seconds) a workout needs for any of this.
pub const MIN_READINGS: usize = 600;
/// The share of the workout those readings must cover.
pub const MIN_SHARE: f32 = 0.8;
/// How long a steady effort must last to say something about it (seconds).
pub const STEADY_SECS: usize = 20 * 60;
/// Heart rate drift is measured after this much of the ride, so the
/// warm-up does not count as drift.
const WARM_UP_SECS: usize = 10 * 60;
/// How long a heart rate must hold to count as a new max (seconds).
const PEAK_SECS: usize = 10;
/// How far real time may differ from the number of samples in a stretch.
const SLACK_SECS: f32 = 5.0;

/// How the heart rate drifted over a steady stretch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drift {
    /// How much less power each heartbeat bought in the second half than in
    /// the first, as a percentage (negative: it bought more).
    pub percent: f32,
    /// How long the steady stretch was, in minutes.
    pub minutes: u32,
}

impl Drift {
    /// What the figure means, in a rider's words.
    pub fn plain(&self) -> &'static str {
        if self.percent < 5.0 {
            "Your heart rate stayed level for the power you made."
        } else if self.percent < 10.0 {
            "Your heart rate crept up a little at the same power. Normal on a warm day or a long ride."
        } else {
            "Your heart rate climbed a lot at the same power. Heat, too little to drink, a hard day before or a start too hard can all do this."
        }
    }
}

/// How far the heart rate fell after the last hard interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recovery {
    /// Heart rate at the end of the interval.
    pub from: f32,
    /// Heart rate a minute later.
    pub after: f32,
}

impl Recovery {
    pub fn drop(&self) -> f32 {
        self.from - self.after
    }

    pub fn plain(&self) -> &'static str {
        if self.drop() >= 20.0 {
            "A quick drop."
        } else {
            "A smaller drop. Tiredness, heat and how hard the interval was all change it."
        }
    }
}

/// Everything found in one workout.
#[derive(Debug, Clone, PartialEq)]
pub struct Findings {
    /// The highest heart rate held for a few seconds, if above the max you
    /// have set.
    pub max_hr: Option<f32>,
    /// Threshold heart rate from a long steady effort near FTP.
    pub threshold: Option<f32>,
    pub drift: Option<Drift>,
    pub recovery: Option<Recovery>,
    /// Energy used, in kilocalories.
    pub kcal: f32,
}

/// Kilocalories burned for `kj` kilojoules of work. The body turns about a
/// quarter of its energy into pedalling, and a kilocalorie is 4.184 kJ, so
/// the two numbers come out almost the same.
pub fn kcal_from_kj(kj: f32) -> f32 {
    kj / 4.184 / 0.24
}

/// What the finish window needs to know about the ride.
pub struct Ride<'a> {
    pub samples: &'a [Sample],
    /// The workout's steps, on the workout clock (`Sample::elapsed`).
    pub segs: &'a [Segment],
    pub ftp: f32,
    /// The max heart rate set now.
    pub max_hr: f32,
    /// A test workout keeps its own card: no threshold from it here.
    pub is_test: bool,
}

/// Whether samples `a..b` are one unbroken stretch: both the real time and
/// the workout clock between the first and the last are about as many
/// seconds as there are samples between them (so no pause and no skipped
/// step inside).
pub fn contiguous(samples: &[Sample], a: usize, b: usize) -> bool {
    if b <= a || b > samples.len() {
        return false;
    }
    let (first, last) = (&samples[a], &samples[b - 1]);
    let want = (b - 1 - a) as f32;
    let real = (last.time - first.time).num_milliseconds() as f32 / 1000.0;
    let clock = last.elapsed - first.elapsed;
    (real - want).abs() <= SLACK_SECS && (clock - want).abs() <= SLACK_SECS
}

/// Heart rate per second with what cannot be real left out: outside 30 to
/// 230, and a single reading far from both its neighbours.
pub fn clean(samples: &[Sample]) -> Vec<Option<f32>> {
    let raw: Vec<Option<f32>> = samples
        .iter()
        .map(|s| s.hr.filter(|h| (30.0..=230.0).contains(h)))
        .collect();
    let mut out = raw.clone();
    for i in 1..raw.len().saturating_sub(1) {
        if let (Some(a), Some(h), Some(b)) = (raw[i - 1], raw[i], raw[i + 1]) {
            if (h - a).abs() > 25.0 && (h - b).abs() > 25.0 && (h - a) * (h - b) > 0.0 {
                out[i] = None;
            }
        }
    }
    out
}

/// Whether a workout has heart rate enough to say anything.
pub fn enough(hr: &[Option<f32>]) -> bool {
    let n = hr.iter().flatten().count();
    n >= MIN_READINGS && n as f32 >= hr.len() as f32 * MIN_SHARE
}

/// Running sums, so any stretch's average power and heart rate is cheap.
struct Sums {
    power: Vec<f64>,
    hr: Vec<f64>,
    count: Vec<u32>,
}

impl Sums {
    fn new(samples: &[Sample], hr: &[Option<f32>]) -> Sums {
        let mut s = Sums {
            power: vec![0.0],
            hr: vec![0.0],
            count: vec![0],
        };
        for (smp, h) in samples.iter().zip(hr) {
            s.power.push(s.power.last().unwrap() + smp.power as f64);
            s.hr.push(s.hr.last().unwrap() + h.unwrap_or(0.0) as f64);
            s.count
                .push(s.count.last().unwrap() + u32::from(h.is_some()));
        }
        s
    }

    fn power(&self, a: usize, b: usize) -> f32 {
        ((self.power[b] - self.power[a]) / (b - a) as f64) as f32
    }

    /// Average heart rate over a stretch, and how many readings it rests on.
    fn hr(&self, a: usize, b: usize) -> Option<(f32, u32)> {
        let n = self.count[b] - self.count[a];
        (n > 0).then(|| (((self.hr[b] - self.hr[a]) / n as f64) as f32, n))
    }

    /// Whether every minute of `a..b` holds within `tol` of `mean`.
    fn steady(&self, a: usize, b: usize, mean: f32, tol: f32) -> bool {
        (a..b).step_by(60).all(|m| {
            let e = (m + 60).min(b);
            e - m < 30 || (self.power(m, e) - mean).abs() <= mean * tol
        })
    }
}

/// The highest heart rate held for 10 seconds (within 6 bpm), while really
/// pedalling: a strap locked on to the cadence can read 180 to 200 for
/// minutes at an easy effort, with no noise flag.
fn best_peak(r: &Ride, hr: &[Option<f32>], sums: &Sums) -> Option<f32> {
    let floor = if r.ftp > 0.0 { 0.6 * r.ftp } else { 100.0 };
    let mut best: Option<f32> = None;
    for a in 0..hr.len().saturating_sub(PEAK_SECS - 1) {
        let b = a + PEAK_SECS;
        let Some(v) = hr[a..b].iter().copied().collect::<Option<Vec<f32>>>() else {
            continue;
        };
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        // Power over the peak and the half minute before it.
        let before = a.saturating_sub(30);
        if hi - lo > 6.0 || sums.power(before, b) < floor || !contiguous(r.samples, before, b) {
            continue;
        }
        let avg = v.iter().sum::<f32>() / PEAK_SECS as f32;
        best = Some(best.map_or(avg, |m: f32| m.max(avg)));
    }
    best
}

/// A steady hard effort of at least 20 minutes (between 95% and 100% of
/// FTP, each minute within 15% of the average) gives a threshold heart rate:
/// the average over its last 15 minutes, once the heart rate has caught up.
/// The last such effort counts.
fn threshold(samples: &[Sample], sums: &Sums, ftp: f32) -> Option<f32> {
    let n = samples.len();
    if ftp <= 0.0 || n < STEADY_SECS {
        return None;
    }
    let mut found = None;
    for a in (0..=n - STEADY_SECS).step_by(10) {
        let b = a + STEADY_SECS;
        let m = sums.power(a, b);
        if !(0.95 * ftp..=ftp).contains(&m)
            || !contiguous(samples, a, b)
            || !sums.steady(a, b, m, 0.15)
        {
            continue;
        }
        if let Some((h, count)) = sums.hr(a + 300, b) {
            if count as f32 >= 0.9 * (STEADY_SECS - 300) as f32 {
                found = Some(h);
            }
        }
    }
    found.map(f32::round)
}

/// Power per heartbeat in the second half of the longest steady stretch
/// (at least 20 minutes, after the warm-up, at a power below FTP) against
/// the first half.
fn drift(samples: &[Sample], sums: &Sums, ftp: f32) -> Option<Drift> {
    let n = samples.len();
    if n < WARM_UP_SECS + STEADY_SECS {
        return None;
    }
    // Every 20 minute window that is steady; runs of neighbouring ones make
    // one longer stretch.
    let mut stretch: Option<(usize, usize)> = None;
    let mut longest: Option<(usize, usize)> = None;
    for a in (WARM_UP_SECS..=n - STEADY_SECS).step_by(10) {
        let b = a + STEADY_SECS;
        let m = sums.power(a, b);
        let in_range = if ftp > 0.0 {
            (0.5 * ftp..=ftp).contains(&m)
        } else {
            m >= 100.0
        };
        // Held that power just before too, so the heart rate had caught up.
        let ok = in_range
            && contiguous(samples, a - 180, b)
            && sums.steady(a, b, m, 0.10)
            && sums.steady(a - 180, a, m, 0.15);
        stretch = match (ok, stretch) {
            (true, Some((s, _))) => Some((s, b)),
            (true, None) => Some((a, b)),
            (false, _) => None,
        };
        if let Some((s, e)) = stretch {
            if longest.is_none_or(|(ls, le)| e - s > le - ls) {
                longest = Some((s, e));
            }
        }
    }
    let (a0, b0) = longest?;
    // Chained windows can drift together: a slow ramp passes each window.
    // The whole stretch must itself be steady. Its ends can reach a few
    // seconds into the next effort, so trim up to a minute off either end.
    let steady_whole = |a: usize, b: usize| {
        let mid = a + (b - a) / 2;
        let whole = sums.power(a, b);
        let (p1, p2) = (sums.power(a, mid), sums.power(mid, b));
        sums.steady(a, b, whole, 0.10) && (p1 - p2).abs() <= 0.05 * p1.max(p2)
    };
    let (a, b) = (0..=6)
        .map(|k| k * 10)
        .flat_map(|cut| [(a0, b0 - cut), (a0 + cut, b0)])
        .find(|&(a, b)| b - a >= STEADY_SECS && steady_whole(a, b))?;
    let mid = a + (b - a) / 2;
    let (p1, p2) = (sums.power(a, mid), sums.power(mid, b));
    let (Some((h1, c1)), Some((h2, c2))) = (sums.hr(a, mid), sums.hr(mid, b)) else {
        return None;
    };
    if (c1.min(c2) as f32) < 0.9 * (mid - a) as f32 {
        return None;
    }
    Some(Drift {
        percent: (p1 / h1 - p2 / h2) / (p1 / h1) * 100.0,
        minutes: ((b - a) / 60) as u32,
    })
}

/// Heart rate at the end of the last hard interval and a minute later. An
/// interval is hard if the rider really rode it hard (the last minute at
/// 85% of FTP or more, whatever its target said), and it only counts as a
/// recovery if the rider then eased off.
fn recovery(r: &Ride, hr: &[Option<f32>]) -> Option<Recovery> {
    let s = r.samples;
    // The samples whose workout clock falls in `t0..t1`, as an index range.
    let span = |t0: f32, t1: f32| {
        let a = s.partition_point(|x| x.elapsed < t0);
        let b = s.partition_point(|x| x.elapsed < t1);
        (b > a).then_some((a, b))
    };
    let watts =
        |(a, b): (usize, usize)| s[a..b].iter().map(|x| x.power).sum::<f32>() / (b - a) as f32;
    let beats = |(a, b): (usize, usize)| {
        let v: Vec<f32> = hr[a..b].iter().flatten().copied().collect();
        (v.len() >= 6).then(|| v.iter().sum::<f32>() / v.len() as f32)
    };
    for seg in r.segs.iter().rev() {
        if seg.free || seg.secs < 120.0 || r.ftp <= 0.0 {
            continue;
        }
        let end = seg.end();
        let Some(last_min) = span(end - 60.0, end).filter(|&(a, b)| contiguous(s, a, b)) else {
            continue;
        };
        if watts(last_min) < 0.85 * r.ftp {
            continue;
        }
        // The first hard interval found from the end is the last one.
        let finish = span(end - 10.0, end)?;
        let later = span(end + 55.0, end + 65.0).filter(|&(a, b)| contiguous(s, a, b))?;
        let (from, after) = (beats(finish)?, beats(later)?);
        // The reading a minute on, in real time.
        let gap = (s[(later.0 + later.1) / 2].time - s[finish.1 - 1].time).num_milliseconds()
            as f32
            / 1000.0;
        let eased = watts(later) <= 0.7 * watts(last_min);
        return ((50.0..=70.0).contains(&gap) && eased).then_some(Recovery { from, after });
    }
    None
}

/// What one workout's heart rate found, or nothing when there is too little
/// of it.
pub fn analyse(r: &Ride) -> Option<Findings> {
    let hr = clean(r.samples);
    if !enough(&hr) {
        return None;
    }
    let sums = Sums::new(r.samples, &hr);
    Some(Findings {
        max_hr: best_peak(r, &hr, &sums)
            .map(f32::round)
            .filter(|m| *m > r.max_hr.round()),
        threshold: if r.is_test {
            None
        } else {
            threshold(r.samples, &sums, r.ftp)
        },
        drift: drift(r.samples, &sums, r.ftp),
        recovery: recovery(r, &hr),
        kcal: kcal_from_kj(r.samples.iter().map(|s| s.power).sum::<f32>() / 1000.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn rides(n: usize, f: impl Fn(usize) -> (f32, Option<f32>)) -> Vec<Sample> {
        let base = Utc::now();
        (0..n)
            .map(|i| {
                let (power, hr) = f(i);
                Sample {
                    time: base + Duration::seconds(i as i64),
                    elapsed: i as f32,
                    power,
                    cadence: None,
                    hr,
                    speed: 8.0,
                    distance: i as f64 * 8.0,
                    ele: 0.0,
                }
            })
            .collect()
    }

    /// A pause: nothing written for `secs`, though real time goes on.
    fn pause(s: &mut [Sample], from: usize, secs: i64) {
        for x in &mut s[from..] {
            x.time += Duration::seconds(secs);
        }
    }

    /// A skipped step: the workout clock jumps `secs` ahead.
    fn skip(s: &mut [Sample], from: usize, secs: f32) {
        for x in &mut s[from..] {
            x.elapsed += secs;
        }
    }

    fn ride<'a>(samples: &'a [Sample], segs: &'a [Segment]) -> Ride<'a> {
        Ride {
            samples,
            segs,
            ftp: 250.0,
            max_hr: 185.0,
            is_test: false,
        }
    }

    /// 10 minutes easy, 40 minutes at `watts`, with a heart rate that
    /// settles at `hr1` then climbs by `climb` over the second half.
    fn steady(watts: f32, hr1: f32, climb: f32) -> Vec<Sample> {
        rides(3000, |i| match i {
            0..600 => (130.0, Some(120.0 + i as f32 * 0.02)),
            _ => {
                let t = (i - 600) as f32;
                let rise = if t > 1200.0 {
                    climb * (t - 1200.0) / 1200.0
                } else {
                    0.0
                };
                (watts, Some(hr1 + rise.min(climb)))
            }
        })
    }

    fn seg(start: f32, secs: f32, p: f32) -> Segment {
        Segment {
            start,
            secs,
            from: p,
            to: p,
            free: false,
            cadence: None,
        }
    }

    /// 30 minutes at FTP (250 W) with the heart rate settling at 168.
    fn threshold_ride() -> Vec<Sample> {
        rides(2400, |i| match i {
            0..300 => (120.0, Some(110.0)),
            300..600 => (200.0, Some(150.0)),
            _ => (248.0, Some(168.0)),
        })
    }

    #[test]
    fn a_steady_ride_has_little_drift() {
        let s = steady(180.0, 140.0, 0.0);
        let f = analyse(&ride(&s, &[])).unwrap();
        let d = f.drift.unwrap();
        assert!(d.percent.abs() < 1.0, "{}", d.percent);
        assert!(d.plain().contains("stayed level"));
    }

    #[test]
    fn a_climbing_heart_rate_shows_as_drift() {
        let s = steady(180.0, 140.0, 14.0);
        let d = analyse(&ride(&s, &[])).unwrap().drift.unwrap();
        // About 10% more heart rate in the second half for the same power.
        assert!(d.percent > 5.0, "{}", d.percent);
        assert!(d.plain().contains("climbed") || d.plain().contains("crept"));
    }

    #[test]
    fn varying_power_gives_no_drift() {
        let s = rides(3000, |i| {
            (if i % 600 < 300 { 120.0 } else { 220.0 }, Some(140.0))
        });
        assert!(analyse(&ride(&s, &[])).unwrap().drift.is_none());
    }

    #[test]
    fn a_steady_stretch_followed_by_a_hard_effort_still_has_its_drift() {
        // 25 minutes at 130 W, then straight into 245 W.
        let s = rides(3300, |i| match i {
            0..600 => (100.0, Some(120.0)),
            600..2100 => (130.0, Some(140.0 + (i - 600) as f32 * 0.005)),
            _ => (245.0, Some(170.0)),
        });
        let d = analyse(&ride(&s, &[])).unwrap().drift.unwrap();
        assert!(d.minutes >= 20);
    }

    #[test]
    fn a_slow_ramp_is_not_a_steady_stretch() {
        // 60% to 80% of FTP over 50 minutes: every 20 minute window looks
        // steady enough, the whole hour does not.
        let s = rides(3600, |i| match i {
            0..600 => (130.0, Some(120.0)),
            _ => {
                let t = (i - 600) as f32 / 3000.0;
                (250.0 * (0.6 + 0.2 * t), Some(140.0 + 20.0 * t))
            }
        });
        assert!(analyse(&ride(&s, &[])).unwrap().drift.is_none());
    }

    #[test]
    fn a_pause_or_skip_inside_the_stretch_gives_no_drift_or_threshold() {
        let long = || {
            let mut s = steady(180.0, 140.0, 0.0);
            s.truncate(2200);
            s
        };
        assert!(analyse(&ride(&long(), &[])).unwrap().drift.is_some());
        let mut paused = long();
        pause(&mut paused, 1500, 90);
        assert!(analyse(&ride(&paused, &[])).unwrap().drift.is_none());
        let mut skipped = long();
        skip(&mut skipped, 1500, 120.0);
        assert!(analyse(&ride(&skipped, &[])).unwrap().drift.is_none());

        let hard = threshold_ride();
        assert!(analyse(&ride(&hard, &[])).unwrap().threshold.is_some());
        let mut paused = threshold_ride();
        pause(&mut paused, 1500, 90);
        assert_eq!(analyse(&ride(&paused, &[])).unwrap().threshold, None);
        let mut skipped = threshold_ride();
        skip(&mut skipped, 1500, 120.0);
        assert_eq!(analyse(&ride(&skipped, &[])).unwrap().threshold, None);
    }

    #[test]
    fn a_new_max_must_be_held_not_a_spike() {
        let mut s = steady(180.0, 140.0, 0.0);
        // One wild reading and a short burst: neither counts.
        s[1500].hr = Some(215.0);
        for smp in &mut s[1800..1806] {
            smp.hr = Some(196.0);
        }
        assert_eq!(analyse(&ride(&s, &[])).unwrap().max_hr, None);
        // Held for ten seconds at a real effort it does.
        for (i, smp) in s.iter_mut().enumerate().take(2012).skip(2000) {
            smp.hr = Some(190.0 + (i % 2) as f32);
        }
        let m = analyse(&ride(&s, &[])).unwrap().max_hr.unwrap();
        assert!((190.0..=191.0).contains(&m), "{m}");
    }

    #[test]
    fn a_false_high_at_an_easy_effort_is_not_offered() {
        // Held for 5 s only, and 12 s steady but at 100 W (40% of FTP).
        let mut s = steady(180.0, 140.0, 0.0);
        for smp in &mut s[2000..2005] {
            smp.hr = Some(195.0);
        }
        assert_eq!(analyse(&ride(&s, &[])).unwrap().max_hr, None);
        let mut s = steady(100.0, 140.0, 0.0);
        for smp in &mut s[2000..2012] {
            smp.hr = Some(195.0);
        }
        assert_eq!(analyse(&ride(&s, &[])).unwrap().max_hr, None);
    }

    #[test]
    fn a_max_below_the_one_set_is_not_offered() {
        let s = steady(180.0, 140.0, 0.0);
        assert_eq!(analyse(&ride(&s, &[])).unwrap().max_hr, None);
    }

    #[test]
    fn a_noisy_strap_is_left_out() {
        // A strap that reported noise leaves gaps; what is left is not enough.
        let s = rides(3000, |i| (180.0, (i % 4 == 0).then_some(150.0)));
        assert!(analyse(&ride(&s, &[])).is_none());
    }

    #[test]
    fn no_strap_no_findings() {
        let s = rides(3000, |_| (180.0, None));
        assert!(analyse(&ride(&s, &[])).is_none());
    }

    #[test]
    fn a_short_workout_says_nothing() {
        let s = rides(400, |_| (180.0, Some(150.0)));
        assert!(analyse(&ride(&s, &[])).is_none());
    }

    #[test]
    fn a_long_steady_hard_effort_gives_a_threshold() {
        let s = threshold_ride();
        assert_eq!(analyse(&ride(&s, &[])).unwrap().threshold, Some(168.0));
        // Test workouts keep their own card.
        let mut r = ride(&s, &[]);
        r.is_test = true;
        assert_eq!(analyse(&r).unwrap().threshold, None);
        // Above FTP is a harder effort than a threshold.
        let hard = rides(2400, |i| (if i < 300 { 120.0 } else { 275.0 }, Some(170.0)));
        assert_eq!(analyse(&ride(&hard, &[])).unwrap().threshold, None);
    }

    #[test]
    fn an_easy_ride_gives_no_threshold() {
        let s = steady(180.0, 140.0, 0.0);
        assert_eq!(analyse(&ride(&s, &[])).unwrap().threshold, None);
    }

    fn interval_ride(hard_watts: f32) -> Vec<Sample> {
        rides(1000, |i| match i {
            0..420 => (125.0, Some(120.0)),
            420..600 => (hard_watts, Some(170.0)),
            _ => (100.0, Some((170.0 - (i - 600) as f32 * 0.4).max(120.0))),
        })
    }

    #[test]
    fn heart_rate_recovery_after_the_last_hard_interval() {
        let segs = [
            seg(0.0, 420.0, 0.5),
            seg(420.0, 180.0, 1.0),
            seg(600.0, 400.0, 0.4),
        ];
        let s = interval_ride(250.0);
        let hr = clean(&s);
        let rec = recovery(&ride(&s, &segs), &hr).unwrap();
        assert!((rec.from - 170.0).abs() < 1.0);
        assert!((rec.drop() - 24.0).abs() < 2.0, "{}", rec.drop());
        assert!(rec.plain().contains("quick"));
        // With a pause between, the minute is not a minute.
        let mut paused = interval_ride(250.0);
        pause(&mut paused, 603, 40);
        let hr = clean(&paused);
        assert!(recovery(&ride(&paused, &segs), &hr).is_none());
    }

    #[test]
    fn an_interval_ridden_at_70_percent_is_not_hard() {
        // The target says 100% but the intensity setting made it 70%.
        let segs = [
            seg(0.0, 420.0, 0.5),
            seg(420.0, 180.0, 1.0),
            seg(600.0, 400.0, 0.4),
        ];
        let s = interval_ride(175.0);
        let hr = clean(&s);
        assert!(recovery(&ride(&s, &segs), &hr).is_none());
    }

    #[test]
    fn recovery_needs_the_rider_to_ease_off() {
        let s = rides(500, |i| (250.0, Some(if i < 300 { 170.0 } else { 150.0 })));
        let hr = clean(&s);
        assert!(recovery(&ride(&s, &[seg(0.0, 300.0, 1.0)]), &hr).is_none());
    }

    #[test]
    fn energy_is_about_the_kilojoules() {
        assert!((kcal_from_kj(1000.0) - 996.0).abs() < 5.0);
    }
}
