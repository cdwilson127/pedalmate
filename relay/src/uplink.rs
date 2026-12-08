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

/// A smoothed round trip, milliseconds.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Rtt(Option<f32>);

impl Rtt {
    /// Take one measurement; nonsense (negative, not a number) is ignored.
    pub fn sample(&mut self, ms: f32) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        self.0 = Some(match self.0 {
            None => ms,
            Some(s) => s + (ms - s) * KEEP,
        });
    }

    /// Half the round trip, capped: what the way up is guessed to take.
    pub fn uplink_ms(&self) -> u64 {
        self.0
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
        assert_eq!(r.0, Some(125.0));
        r.sample(-5.0);
        r.sample(f32::NAN);
        r.sample(f32::INFINITY);
        assert_eq!(r.0, Some(125.0));
    }

    #[test]
    fn it_is_capped_at_500_ms() {
        let mut r = Rtt::default();
        r.sample(5000.0);
        assert_eq!(r.uplink_ms(), 500);
        assert_eq!(sample_age_ms(Duration::ZERO, 0, &r), 500);
    }

    #[test]
    fn the_age_cannot_overflow() {
        let mut r = Rtt::default();
        r.sample(900.0);
        assert_eq!(sample_age_ms(Duration::from_secs(120), 255, &r), u16::MAX);
    }
}
