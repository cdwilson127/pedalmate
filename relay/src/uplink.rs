//! A rider's own link to the relay, for ageing their samples.
//!
//! A sample is already aged by the time it sat in the relay and by how long
//! the sender held it (`up_ms`). What neither counts is the time it spent on
//! the wire from the sender to the relay. The relay pings each rider's
//! connection (WebSocket ping, answered by the app's library with no
//! protocol change), smooths the round trip and adds half of it, at most
//! `MAX_UPLINK_MS`, to the age it hands out. The receiving app adds half of
//! its own round trip for the way down.

use std::time::Duration;

/// The most the sender's link adds to a sample's age.
pub const MAX_UPLINK_MS: f32 = 500.0;
/// How much of each new round trip enters the smoothed one.
const KEEP: f32 = 0.25;

/// One round trip is never taken as more than this (4 x the cap): a stalled
/// Pong must not drag the average far.
const MAX_SAMPLE_MS: f32 = MAX_UPLINK_MS * 4.0;
/// A sample over this many times the smoothed round trip is an outlier...
const OUTLIER: f32 = 3.0;
/// ...unless this many in a row are: then the link really changed.
const OUTLIERS_IN_A_ROW: u8 = 3;

/// A smoothed round trip, milliseconds.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Rtt {
    smooth: Option<f32>,
    /// Outliers met one after another.
    high: u8,
}

impl Rtt {
    /// Take one measurement; nonsense (negative, not a number) is ignored,
    /// a huge one is cut to `MAX_SAMPLE_MS`, and a lone spike (over 3 times
    /// the smoothed value) is left out unless three come in a row.
    pub fn sample(&mut self, ms: f32) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        let ms = ms.min(MAX_SAMPLE_MS);
        self.smooth = Some(match self.smooth {
            None => ms,
            Some(s) if ms > s * OUTLIER => {
                self.high += 1;
                if self.high < OUTLIERS_IN_A_ROW {
                    return;
                }
                self.high = 0;
                ms
            }
            Some(s) => {
                self.high = 0;
                s + (ms - s) * KEEP
            }
        });
    }

    /// Forget everything: the rider has a new connection.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Half the round trip, capped: what the way up is guessed to take.
    pub fn uplink_ms(&self) -> u64 {
        self.smooth
            .map_or(0, |r| (r / 2.0).min(MAX_UPLINK_MS).round() as u64)
    }
}

/// The age of a sample in a snapshot: the time held here, the sender's own
/// holding (`up_steps`, 4 ms each) and the sender's way up.
pub fn sample_age_ms(held: Duration, up_steps: u8, rtt: &Rtt) -> u16 {
    (held.as_millis() as u64 + up_steps as u64 * 4 + rtt.uplink_ms()).min(u16::MAX as u64) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_measurement_adds_nothing() {
        assert_eq!(Rtt::default().uplink_ms(), 0);
        let age = sample_age_ms(Duration::from_millis(120), 5, &Rtt::default());
        assert_eq!(age, 140);
    }

    #[test]
    fn half_the_round_trip_is_added() {
        let mut r = Rtt::default();
        r.sample(600.0);
        assert_eq!(r.uplink_ms(), 300);
        assert_eq!(sample_age_ms(Duration::from_millis(100), 0, &r), 400);
    }

    #[test]
    fn it_is_smoothed_and_nonsense_is_ignored() {
        let mut r = Rtt::default();
        r.sample(100.0);
        r.sample(200.0);
        assert_eq!(r.smooth, Some(125.0));
        r.sample(-5.0);
        r.sample(f32::NAN);
        r.sample(f32::INFINITY);
        assert_eq!(r.smooth, Some(125.0));
    }

    #[test]
    fn it_is_capped_at_500_ms() {
        let mut r = Rtt::default();
        r.sample(5000.0);
        assert_eq!(r.uplink_ms(), 500);
        // The first sample is cut to 4 times the cap.
        assert_eq!(r.smooth, Some(2000.0));
        assert_eq!(sample_age_ms(Duration::ZERO, 0, &r), 500);
    }

    #[test]
    fn the_age_cannot_overflow() {
        let mut r = Rtt::default();
        r.sample(900.0);
        assert_eq!(sample_age_ms(Duration::from_secs(120), 255, &r), u16::MAX);
    }

    #[test]
    fn one_stalled_pong_is_left_out() {
        let mut r = Rtt::default();
        for _ in 0..10 {
            r.sample(100.0);
        }
        r.sample(3000.0);
        assert_eq!(r.uplink_ms(), 50);
        r.sample(100.0);
        r.sample(3000.0);
        r.sample(3000.0);
        assert_eq!(r.uplink_ms(), 50, "two in a row are still a blip");
    }

    #[test]
    fn three_slow_pongs_in_a_row_are_a_real_change() {
        let mut r = Rtt::default();
        for _ in 0..10 {
            r.sample(100.0);
        }
        for _ in 0..3 {
            r.sample(800.0);
        }
        assert_eq!(r.uplink_ms(), 400);
        // A huge one is cut first.
        let mut c = Rtt::default();
        c.sample(100.0);
        for _ in 0..3 {
            c.sample(60_000.0);
        }
        assert_eq!(c.uplink_ms(), 500);
        assert_eq!(c.smooth, Some(2000.0));
    }

    #[test]
    fn a_reset_forgets_the_link() {
        let mut r = Rtt::default();
        r.sample(400.0);
        r.reset();
        assert_eq!(r.uplink_ms(), 0);
        r.sample(50.0);
        assert_eq!(r.smooth, Some(50.0));
    }
}
