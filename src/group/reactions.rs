//! Reactions: the eight a rider can send, their labels and keys, the limit
//! on sending them, and who "Thanks for the pull" goes to. Pure: no network,
//! no drawing. The store keeps what is showing (`riders.rs`); the app sends
//! and shows (`app/reactions_ui.rs`).

use eframe::egui::Key;
use relay_wire::reaction;

/// A bubble over the sender shows this long (seconds), and the sender's
/// row in the riders list a little longer.
pub const BUBBLE_SECS: f64 = 3.0;
pub const LIST_SECS: f64 = 5.0;
/// Your own last send shows on your HUD this long.
pub const SENT_SECS: f64 = 3.0;

/// What each kind says, kinds 1 to 8 in order.
const LABELS: [&str; 8] = [
    "Wave",
    "Thumbs up",
    "Thanks for the pull",
    "On your wheel",
    "Ease up a bit",
    "Let's go!",
    "Nice climb",
    "See you",
];

/// What each does, for the hover text of the bar's buttons.
const HINTS: [&str; 8] = [
    "Say hello to the riders near you",
    "Give the riders near you a thumbs up",
    "Thank the rider you were sheltering behind",
    "Tell the riders near you you're on their wheel",
    "Ask the riders near you to ease up a bit",
    "Get the riders near you going",
    "Say nice climb to the riders near you",
    "Say you'll see them",
];

/// The label of a kind; none for a kind this version doesn't know (an app
/// ignores those).
pub fn label(kind: u8) -> Option<&'static str> {
    known(kind).then(|| LABELS[kind as usize - 1])
}

/// What a kind does, for its tooltip.
pub fn hint(kind: u8) -> Option<&'static str> {
    known(kind).then(|| HINTS[kind as usize - 1])
}

/// One of the eight.
pub fn known(kind: u8) -> bool {
    reaction::known(kind)
}

/// The kinds, in order.
pub fn kinds() -> impl Iterator<Item = u8> {
    reaction::WAVE..=reaction::LAST
}

/// The kind a key sends: the digits 1 to 8, but only while the ride is
/// running and never while a text field is taking keys.
pub fn kind_for_key(key: Key, text_focus: bool, running: bool) -> Option<u8> {
    if text_focus || !running {
        return None;
    }
    Some(match key {
        Key::Num1 => 1,
        Key::Num2 => 2,
        Key::Num3 => 3,
        Key::Num4 => 4,
        Key::Num5 => 5,
        Key::Num6 => 6,
        Key::Num7 => 7,
        Key::Num8 => 8,
        _ => return None,
    })
}

/// The digit keys, in kind order, for reading them.
pub const KEYS: [Key; 8] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
];

/// Sending is limited as the relay limits it: a burst of 3, then one every
/// 3 seconds. Times are in seconds from any steady clock.
#[derive(Debug, Clone, Copy)]
pub struct Limiter {
    tokens: f64,
    at: f64,
}

const BURST: f64 = 3.0;
const EVERY: f64 = 3.0;

impl Default for Limiter {
    fn default() -> Limiter {
        Limiter {
            tokens: BURST,
            at: 0.0,
        }
    }
}

impl Limiter {
    fn tokens_at(&self, now: f64) -> f64 {
        (self.tokens + (now - self.at).max(0.0) / EVERY).min(BURST)
    }

    /// Whether one could be sent now.
    pub fn ready(&self, now: f64) -> bool {
        self.tokens_at(now) >= 1.0
    }

    /// Counts a send, or says no.
    pub fn take(&mut self, now: f64) -> bool {
        let have = self.tokens_at(now);
        if have < 1.0 {
            return false;
        }
        self.tokens = have - 1.0;
        self.at = now;
        true
    }
}

/// "Thanks for the pull" goes to a rider within this many metres ahead of
/// you, or one you were within this far behind lately.
pub const PULL_RANGE: f64 = 20.0;
pub const PULL_MEMORY: f64 = 30.0;

/// The nearest rider in front of you (the way you ride) within
/// `PULL_RANGE` metres and riding the same way. `riders` are
/// `(id, metres along the road, riding back)`; those you don't want
/// (virtual riders) are left out by the caller.
pub fn nearest_ahead(
    me_d: f64,
    me_back: bool,
    riders: impl Iterator<Item = (u32, f64, bool)>,
) -> Option<u32> {
    let way = if me_back { -1.0 } else { 1.0 };
    riders
        .filter(|&(_, _, back)| back == me_back)
        .map(|(id, d, _)| (id, way * (d - me_d)))
        .filter(|&(_, gap)| gap > 0.0 && gap <= PULL_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(id, _)| id)
}

/// Who you were last close behind, and when.
#[derive(Debug, Default, Clone, Copy)]
pub struct Pull {
    last: Option<(u32, f64)>,
}

impl Pull {
    /// Called every frame with the rider you are close behind now, if any.
    pub fn observe(&mut self, ahead: Option<u32>, now: f64) {
        if let Some(id) = ahead {
            self.last = Some((id, now));
        }
    }

    /// Forget everyone (a new ride or room).
    pub fn clear(&mut self) {
        self.last = None;
    }

    /// Where a reaction of `kind` is aimed: "Thanks for the pull" at the
    /// rider ahead within 20 m now, else the one you were last that close
    /// behind in the past 30 s (if still here), else everyone near; every
    /// other kind at everyone near.
    pub fn target(
        &self,
        kind: u8,
        ahead: Option<u32>,
        now: f64,
        here: impl Fn(u32) -> bool,
    ) -> u16 {
        if kind != reaction::THANKS_FOR_THE_PULL {
            return reaction::EVERYONE;
        }
        let pick = ahead.or_else(|| {
            self.last
                .filter(|&(id, at)| now - at <= PULL_MEMORY && here(id))
                .map(|(id, _)| id)
        });
        pick.and_then(|id| u16::try_from(id).ok())
            .filter(|&s| s != reaction::EVERYONE)
            .unwrap_or(reaction::EVERYONE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_kinds_with_labels_and_hints_and_nothing_else() {
        assert_eq!(kinds().count(), 8);
        assert_eq!(label(1), Some("Wave"));
        assert_eq!(label(3), Some("Thanks for the pull"));
        assert_eq!(label(8), Some("See you"));
        for k in kinds() {
            assert!(label(k).is_some() && hint(k).is_some());
        }
        for k in [0u8, 9, 63, 255] {
            assert_eq!((label(k), hint(k), known(k)), (None, None, false));
        }
    }

    #[test]
    fn digits_send_kinds_only_in_a_running_ride_and_not_into_a_text_field() {
        for (i, key) in KEYS.iter().enumerate() {
            assert_eq!(kind_for_key(*key, false, true), Some(i as u8 + 1));
            assert_eq!(kind_for_key(*key, true, true), None);
            // Ready, paused or finished: not running.
            assert_eq!(kind_for_key(*key, false, false), None);
        }
        assert_eq!(kind_for_key(Key::Num9, false, true), None);
        assert_eq!(kind_for_key(Key::Num0, false, true), None);
        assert_eq!(kind_for_key(Key::U, false, true), None);
    }

    #[test]
    fn the_limit_is_a_burst_of_three_then_one_every_three_seconds() {
        let mut l = Limiter::default();
        assert!(l.ready(10.0));
        assert!(l.take(10.0) && l.take(10.0) && l.take(10.0));
        assert!(!l.ready(10.0) && !l.take(10.0));
        assert!(!l.take(12.9));
        assert!(l.ready(13.0) && l.take(13.0));
        assert!(!l.ready(14.0));
        // A long rest gives the burst back, not more.
        assert!(l.take(100.0) && l.take(100.0) && l.take(100.0));
        assert!(!l.take(100.0));
        // A clock that steps back doesn't mint tokens.
        assert!(!l.take(50.0));
    }

    fn at(list: &[(u32, f64, bool)]) -> impl Iterator<Item = (u32, f64, bool)> + '_ {
        list.iter().copied()
    }

    #[test]
    fn the_rider_ahead_within_20_m_is_found() {
        let r = [(1, 110.0, false), (2, 105.0, false), (3, 90.0, false)];
        assert_eq!(nearest_ahead(100.0, false, at(&r)), Some(2));
        // Behind you doesn't count, and neither does too far ahead.
        let r = [(3, 90.0, false), (4, 125.0, false)];
        assert_eq!(nearest_ahead(100.0, false, at(&r)), None);
        // Exactly 20 m is in; level with you is not ahead.
        assert_eq!(
            nearest_ahead(100.0, false, at(&[(5, 120.0, false)])),
            Some(5)
        );
        assert_eq!(nearest_ahead(100.0, false, at(&[(5, 100.0, false)])), None);
    }

    #[test]
    fn riding_back_looks_the_other_way_and_the_other_direction_is_ignored() {
        let r = [(1, 90.0, true), (2, 110.0, true)];
        assert_eq!(nearest_ahead(100.0, true, at(&r)), Some(1));
        // Oncoming riders never count, however close.
        let r = [(1, 105.0, true), (2, 110.0, false)];
        assert_eq!(nearest_ahead(100.0, false, at(&r)), Some(2));
        assert_eq!(nearest_ahead(100.0, true, at(&[(2, 110.0, false)])), None);
    }

    #[test]
    fn thanks_goes_to_the_rider_ahead_then_the_one_lately_behind_then_everyone() {
        let all = |_| true;
        let mut p = Pull::default();
        // Nobody ever: everyone near.
        assert_eq!(p.target(3, None, 5.0, all), reaction::EVERYONE);
        // Someone ahead now.
        assert_eq!(p.target(3, Some(7), 5.0, all), 7);
        p.observe(Some(7), 5.0);
        // They drop back out of range: remembered for 30 s.
        assert_eq!(p.target(3, None, 20.0, all), 7);
        assert_eq!(p.target(3, None, 35.0, all), 7);
        assert_eq!(p.target(3, None, 35.1, all), reaction::EVERYONE);
        // Gone from the room: not them.
        assert_eq!(p.target(3, None, 20.0, |id| id != 7), reaction::EVERYONE);
        // Someone ahead now beats the one remembered.
        assert_eq!(p.target(3, Some(9), 20.0, all), 9);
        // Observing nobody keeps the memory; clearing forgets it.
        p.observe(None, 21.0);
        assert_eq!(p.target(3, None, 22.0, all), 7);
        p.clear();
        assert_eq!(p.target(3, None, 22.0, all), reaction::EVERYONE);
    }

    #[test]
    fn other_kinds_go_to_everyone_near() {
        let mut p = Pull::default();
        p.observe(Some(7), 5.0);
        for k in [1u8, 2, 4, 5, 6, 7, 8] {
            assert_eq!(p.target(k, Some(7), 6.0, |_| true), reaction::EVERYONE);
        }
    }

    #[test]
    fn a_slot_that_does_not_fit_a_target_means_everyone() {
        let p = Pull::default();
        assert_eq!(p.target(3, Some(70_000), 1.0, |_| true), reaction::EVERYONE);
        assert_eq!(p.target(3, Some(0xFFFF), 1.0, |_| true), reaction::EVERYONE);
    }
}
