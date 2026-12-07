//! The riders around you: where each is, eased from the few updates that
//! arrive to a smooth position every frame. Fed by anything that can make
//! an `Update` (the network later; `sim` for the benchmark).

use crate::world::{Bike, Figure, REMOTE};
use eframe::egui::Color32;
use std::collections::{BTreeMap, BTreeSet};

/// How far ahead of an update a rider is guessed to be, at most (seconds).
const LOOK_AHEAD: f64 = 2.0;
/// How fast the shown position catches up with the guess (seconds).
const EASE: f64 = 0.8;
/// A rider this far (metres) from where they are guessed to be jumps there.
const SNAP: f64 = 25.0;
/// Seconds unheard before a rider is let go.
const LET_GO: f64 = 15.0;

/// What one message says about a rider.
#[derive(Debug, Clone, Copy)]
pub struct Update {
    pub id: u32,
    /// Metres along the route (unrolled where the route is a loop, so a
    /// lap further on is further on).
    pub d: f64,
    /// Metres right of the road's centre line.
    pub lateral: f64,
    /// Metres per second.
    pub speed: f64,
    pub power: f32,
    pub cadence: f32,
    pub paused: bool,
    /// How old it was when it arrived, milliseconds (held by the sender's
    /// relay and half the round trip).
    pub age_ms: f32,
}

/// How a rider looks. Anything left out is like yours.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Dress {
    pub jersey: Option<[u8; 3]>,
    pub kit: Option<[[u8; 3]; 4]>,
    pub paint: Option<[u8; 3]>,
    pub bike: Option<Bike>,
}

/// One rider as the riders list shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: u32,
    pub name: String,
    pub d: f64,
    pub power: f32,
    pub jersey: Option<[u8; 3]>,
    /// Hidden from the road by the rider (this ride only).
    pub hidden: bool,
}

#[derive(Debug, Clone)]
struct Rider {
    dress: Dress,
    /// The last update, and when (the store's clock) it arrived.
    last: Update,
    arrived: f64,
    /// Seconds the update was already old on arrival.
    age: f64,
    shown_d: f64,
    shown_lateral: f64,
    crank: f32,
    name: String,
}

impl Rider {
    /// The name, or "Rider N" if they gave none.
    fn display_name(&self, id: u32) -> String {
        if self.name.is_empty() {
            format!("Rider {}", id + 1)
        } else {
            self.name.clone()
        }
    }

    /// Where the rider is guessed to be now.
    fn guess(&self, now: f64) -> f64 {
        if self.last.paused {
            self.last.d
        } else {
            let t = (self.age + now - self.arrived).clamp(0.0, LOOK_AHEAD);
            self.last.d + self.last.speed * t
        }
    }
}

#[derive(Debug, Default)]
pub struct Riders {
    riders: BTreeMap<u32, Rider>,
    now: f64,
    /// Half the round trip to the relay, seconds.
    half_rtt: f64,
    /// The route's length if it is a loop, for riders who report a
    /// position within one lap.
    lap: Option<f64>,
    /// Riders you chose to hide, by their id in the room: kept only for
    /// this ride, never sent anywhere.
    hidden: BTreeSet<u32>,
}

impl Riders {
    pub fn set_lap(&mut self, lap: Option<f64>) {
        self.lap = lap;
    }

    pub fn set_round_trip(&mut self, ms: f32) {
        self.half_rtt = ms as f64 / 2000.0;
    }

    pub fn len(&self) -> usize {
        self.riders.len()
    }

    /// Give a rider their name (an empty one is "Rider N" in the list).
    pub fn set_name(&mut self, id: u32, name: &str) {
        if let Some(r) = self.riders.get_mut(&id).filter(|r| r.name != name) {
            r.name = name.to_string();
        }
    }

    /// A rider who has left: gone from the road at once.
    pub fn remove(&mut self, id: u32) {
        self.riders.remove(&id);
        // The id may go to someone else next.
        self.hidden.remove(&id);
    }

    /// Hide a rider from the road and their name tag; they stay in the
    /// list. An id nobody has is ignored.
    pub fn hide(&mut self, id: u32) {
        if self.riders.contains_key(&id) {
            self.hidden.insert(id);
        }
    }

    /// Bring a hidden rider back.
    pub fn show(&mut self, id: u32) {
        self.hidden.remove(&id);
    }

    #[cfg(test)]
    fn is_hidden(&self, id: u32) -> bool {
        self.hidden.contains(&id)
    }

    /// Change how a rider looks (their kit changed on the way).
    pub fn set_dress(&mut self, id: u32, dress: Dress) {
        if let Some(r) = self.riders.get_mut(&id) {
            r.dress = dress;
        }
    }

    /// Everyone gone: the connection was lost, or a new one starts.
    pub fn clear(&mut self) {
        self.riders.clear();
        self.hidden.clear();
    }

    /// Who is around, for the riders list: where each is along the road
    /// (metres, as shown in 3D), power and jersey, in no set order.
    pub fn listing(&self) -> Vec<Listed> {
        self.riders
            .iter()
            .map(|(&id, r)| Listed {
                id,
                name: r.display_name(id),
                d: r.shown_d,
                power: r.last.power,
                jersey: r.dress.jersey,
                hidden: self.hidden.contains(&id),
            })
            .collect()
    }

    /// Take a message about a rider: the first one puts them on the road.
    pub fn apply(&mut self, mut u: Update, dress: Dress) {
        let age = u.age_ms as f64 / 1000.0 + self.half_rtt;
        match self.riders.get_mut(&u.id) {
            Some(r) => {
                if let Some(lap) = self.lap {
                    // Nearest to where they are shown, a lap more or less.
                    u.d -= ((u.d - r.shown_d) / lap).round() * lap;
                }
                r.last = u;
                r.arrived = self.now;
                r.age = age;
            }
            None => {
                self.riders.insert(
                    u.id,
                    Rider {
                        dress,
                        last: u,
                        arrived: self.now,
                        age,
                        shown_d: u.d,
                        shown_lateral: u.lateral,
                        crank: 0.0,
                        name: String::new(),
                    },
                );
            }
        }
    }

    /// Move on `dt` seconds: ease everyone to where they are guessed to be,
    /// turn their cranks and let go of those not heard from.
    pub fn step(&mut self, dt: f64) {
        self.now += dt;
        let now = self.now;
        self.riders.retain(|_, r| now - r.arrived <= LET_GO);
        let k = 1.0 - (-dt / EASE).exp();
        for r in self.riders.values_mut() {
            let guess = r.guess(now);
            let gap = guess - r.shown_d;
            if gap.abs() > SNAP {
                r.shown_d = guess;
            } else {
                // Never backwards: a rider who slows is eased to a stop.
                r.shown_d += (gap * k).max(0.0);
            }
            r.shown_lateral += (r.last.lateral - r.shown_lateral) * k;
            if !r.last.paused {
                r.crank = (r.crank + r.last.cadence * std::f32::consts::TAU / 60.0 * dt as f32)
                    % std::f32::consts::TAU;
            }
        }
    }

    /// The riders as the 3D view draws them, those you hid left out.
    /// `ftp` turns power into effort; what a rider's dress leaves out is
    /// taken from `like`; `names` puts each name over their rider.
    pub fn figures(&self, ftp: f32, like: &Figure, names: bool) -> Vec<Figure> {
        self.riders
            .iter()
            .filter(|(id, _)| !self.hidden.contains(id))
            .map(|(&id, r)| {
                let jersey = r
                    .dress
                    .jersey
                    .map_or(like.jersey, |c| Color32::from_rgb(c[0], c[1], c[2]));
                Figure {
                    key: REMOTE + id,
                    d: r.shown_d,
                    lateral: r.shown_lateral,
                    crank: r.crank,
                    speed: if r.last.paused { 0.0 } else { r.last.speed },
                    effort: r.last.power / ftp.max(1.0),
                    pedalling: !r.last.paused,
                    jersey,
                    kit: r.dress.kit.or(like.kit),
                    paint: r.dress.paint.or(like.paint),
                    bike: r.dress.bike.or(like.bike),
                    tag: names.then(|| r.display_name(id)),
                }
            })
            .collect()
    }

    #[cfg(test)]
    fn shown(&self, id: u32) -> f64 {
        self.riders[&id].shown_d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(id: u32, d: f64, speed: f64) -> Update {
        Update {
            id,
            d,
            lateral: 0.0,
            speed,
            power: 200.0,
            cadence: 90.0,
            paused: false,
            age_ms: 0.0,
        }
    }

    fn run(r: &mut Riders, secs: f64) {
        for _ in 0..(secs * 60.0) as usize {
            r.step(1.0 / 60.0);
        }
    }

    #[test]
    fn the_listing_names_riders_and_falls_back_to_a_number() {
        let mut r = Riders::default();
        r.apply(update(4, 10.0, 0.0), Dress::default());
        r.apply(update(5, 20.0, 0.0), Dress::default());
        r.set_name(5, "Sam");
        let l = r.listing();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].name, "Rider 5");
        assert_eq!(
            (l[1].name.as_str(), l[1].d, l[1].power),
            ("Sam", 20.0, 200.0)
        );
    }

    #[test]
    fn a_rider_is_guessed_ahead_but_never_more_than_two_seconds() {
        let mut r = Riders::default();
        r.set_round_trip(100.0);
        let mut u = update(1, 100.0, 10.0);
        u.age_ms = 150.0;
        r.apply(u, Dress::default());
        // 0.15 s old plus 0.05 s: 2 m ahead of the report at once.
        assert!((r.riders[&1].guess(0.0) - 102.0).abs() < 1e-9);
        // Unheard for a long time they are guessed no more than 2 s on.
        r.now = 10.0;
        assert!((r.riders[&1].guess(10.0) - 120.0).abs() < 1e-9);
    }

    #[test]
    fn the_shown_position_eases_to_the_guess_without_going_back() {
        let mut r = Riders::default();
        r.apply(update(1, 100.0, 10.0), Dress::default());
        let mut last = r.shown(1);
        for i in 0..600 {
            // The rider is truly at 100 m + 10 m/s; an update twice a second.
            if i % 30 == 0 {
                r.apply(update(1, 100.0 + 10.0 * r.now, 10.0), Dress::default());
            }
            r.step(1.0 / 60.0);
            assert!(r.shown(1) >= last, "frame {i}");
            last = r.shown(1);
        }
        // After 10 s: close behind the true 200 m (the easing lags a little
        // behind the guess), not jumping about.
        assert!((190.0..203.0).contains(&r.shown(1)), "{}", r.shown(1));
    }

    #[test]
    fn a_rider_more_than_25_m_off_jumps_there() {
        let mut r = Riders::default();
        r.apply(update(1, 0.0, 0.0), Dress::default());
        r.step(0.1);
        r.apply(update(1, 24.0, 0.0), Dress::default());
        r.step(0.1);
        assert!(r.shown(1) < 24.0, "24 m is eased to, not jumped");
        r.apply(update(1, 500.0, 0.0), Dress::default());
        r.step(0.1);
        assert_eq!(r.shown(1), 500.0);
        // Even backwards: a teleport is not a rider going backwards.
        r.apply(update(1, 100.0, 0.0), Dress::default());
        r.step(0.1);
        assert_eq!(r.shown(1), 100.0);
    }

    #[test]
    fn a_paused_rider_stays_put_and_the_silent_are_let_go() {
        let mut r = Riders::default();
        let mut u = update(1, 50.0, 10.0);
        u.paused = true;
        r.apply(u, Dress::default());
        r.apply(update(2, 50.0, 10.0), Dress::default());
        run(&mut r, 3.0);
        assert!((r.shown(1) - 50.0).abs() < 1e-9, "paused does not drift");
        assert!(r.shown(2) > 50.0);
        let f = r.figures(250.0, &like(), true);
        assert!(!f[0].pedalling && f[1].pedalling);
        run(&mut r, 13.0);
        assert_eq!(r.len(), 0, "unheard for 15 s");
    }

    #[test]
    fn a_lap_reported_in_a_loop_lands_beside_the_rider_shown() {
        let mut r = Riders::default();
        r.set_lap(Some(1000.0));
        r.apply(update(1, 990.0, 10.0), Dress::default());
        r.step(0.1);
        // The route's start line: reported as 5 m, meaning 1005.
        r.apply(update(1, 5.0, 10.0), Dress::default());
        assert!((r.riders[&1].last.d - 1005.0).abs() < 1e-9);
    }

    fn like() -> Figure {
        Figure {
            key: 0,
            d: 0.0,
            lateral: 0.0,
            crank: 0.0,
            speed: 0.0,
            effort: 0.0,
            pedalling: true,
            jersey: Color32::from_rgb(1, 2, 3),
            kit: Some([[9; 3]; 4]),
            paint: None,
            bike: None,
            tag: None,
        }
    }

    #[test]
    fn a_dress_leaves_out_what_is_like_yours() {
        let mut r = Riders::default();
        let dress = Dress {
            jersey: Some([200, 0, 0]),
            ..Dress::default()
        };
        r.apply(update(7, 0.0, 5.0), dress);
        let f = &r.figures(200.0, &like(), true)[0];
        assert_eq!(f.key, REMOTE + 7);
        assert_eq!(f.jersey, Color32::from_rgb(200, 0, 0));
        assert_eq!(f.kit, Some([[9; 3]; 4]));
        assert!((f.effort - 1.0).abs() < 1e-6);
    }

    fn named(r: &mut Riders, ids: &[u32]) {
        for &id in ids {
            r.apply(update(id, 0.0, 5.0), Dress::default());
            r.set_name(id, &format!("Name {id}"));
        }
    }

    #[test]
    fn hiding_one_rider_takes_them_off_the_road_and_back() {
        let mut r = Riders::default();
        named(&mut r, &[1, 2]);
        r.hide(1);
        assert!(r.is_hidden(1) && !r.is_hidden(2));
        let keys: Vec<u32> = r
            .figures(200.0, &like(), true)
            .iter()
            .map(|f| f.key)
            .collect();
        assert_eq!(keys, [REMOTE + 2]);
        // Still in the list, marked.
        let l = r.listing();
        assert_eq!(l.len(), 2);
        assert!(l.iter().find(|x| x.id == 1).unwrap().hidden);
        assert!(!l.iter().find(|x| x.id == 2).unwrap().hidden);
        r.show(1);
        assert_eq!(r.figures(200.0, &like(), true).len(), 2);
    }

    #[test]
    fn hiding_is_for_this_ride_and_for_riders_who_are_there() {
        let mut r = Riders::default();
        named(&mut r, &[1, 2]);
        r.hide(99);
        assert!(!r.is_hidden(99), "an id nobody has is ignored");
        r.hide(1);
        r.hide(2);
        // Someone leaves: whoever takes the id next is not hidden.
        r.remove(1);
        named(&mut r, &[1]);
        assert!(!r.is_hidden(1) && r.is_hidden(2));
        // A new room (or the end of the ride): nobody is hidden.
        r.clear();
        named(&mut r, &[2]);
        assert!(!r.is_hidden(2));
    }

    #[test]
    fn names_over_riders_follow_the_setting() {
        let mut r = Riders::default();
        named(&mut r, &[1]);
        r.apply(update(2, 0.0, 5.0), Dress::default());
        let on = r.figures(200.0, &like(), true);
        assert_eq!(on[0].tag.as_deref(), Some("Name 1"));
        assert_eq!(on[1].tag.as_deref(), Some("Rider 3"));
        assert!(r
            .figures(200.0, &like(), false)
            .iter()
            .all(|f| f.tag.is_none()));
    }
}
