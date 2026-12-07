//! Three virtual riders for a road with nobody on it. They are made and
//! ridden on this PC and go no further: nothing here knows the network, and
//! the connection only ever sends a `Sample` of your own ride, so they are
//! never sent and never counted in a room.
//!
//! Each has a fixed ability, rides at a share of their threshold power with
//! the same physics as you (`virtual_speed`) and shelters behind whoever is
//! nearest ahead (`draft_saving`).

use super::riders::{Dress, Update};
use super::sim::{Dice, COLOURS};
use crate::ride::{draft_saving, virtual_speed, Physics};
use crate::world::{Bike, REMOTE};

/// The first id a virtual rider has in the riders store. The relay hands
/// out small slot numbers, so these never meet a real rider's.
pub const FIRST_ID: u32 = 1_000_000;

/// Whether a figure's key (`REMOTE` + id) is a virtual rider's.
pub fn is_virtual_key(key: u32) -> bool {
    key >= REMOTE + FIRST_ID
}

/// Made-up names; no real people.
const NAMES: [&str; 12] = [
    "Bramble", "Skye", "Tuck", "Nova", "Pebble", "Comet", "Juniper", "Flint", "Sprocket", "Willow",
    "Maple", "Otter",
];

/// Share of threshold power each rides at.
const EFFORT: f32 = 0.75;
/// Bike weight, kg.
const BIKE_KG: f32 = 9.0;
/// Metres right of the road's centre, one lane each.
const LANES: [f64; 3] = [-1.6, 0.4, 1.7];
/// Metres behind you each starts.
const BEHIND: [f64; 3] = [3.5, 6.5, 9.5];
/// The longest step of the physics (seconds).
const STEP: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Holds the same power.
    Steady,
    /// 30% more for 20 to 40 s every few minutes.
    Surgy,
    /// 15% more above 4% grade.
    Climber,
}

struct Bot {
    id: u32,
    name: &'static str,
    kind: Kind,
    ftp: f32,
    kg: f32,
    lane: f64,
    dress: Dress,
    d: f64,
    speed: f64,
    watts: f32,
    /// Surging until this time, and the next surge from then (seconds).
    surge_end: f64,
    next_surge: f64,
}

pub struct Bots {
    bots: [Bot; 3],
    dice: Dice,
    t: f64,
    placed: bool,
}

/// What the store is told about a virtual rider.
pub struct Ridden {
    pub update: Update,
    pub dress: Dress,
    pub name: &'static str,
}

impl Bots {
    /// Three riders, their names and kit drawn from `seed`.
    pub fn new(seed: u64) -> Bots {
        let mut dice = Dice(seed ^ 0x9e37_79b9_7f4a_7c15);
        let mut taken = [usize::MAX; 3];
        let mut make = |i: usize, kind, ftp, kg| {
            let name = loop {
                let n = (dice.next() * NAMES.len() as f64) as usize % NAMES.len();
                if !taken.contains(&n) {
                    taken[i] = n;
                    break NAMES[n];
                }
            };
            Bot {
                id: FIRST_ID + i as u32,
                name,
                kind,
                ftp,
                kg,
                lane: LANES[i],
                dress: Dress {
                    jersey: Some(dice.pick(&COLOURS)),
                    kit: Some([0; 4].map(|_| dice.pick(&COLOURS))),
                    paint: Some(dice.pick(&COLOURS)),
                    bike: Some(if dice.next() < 0.33 {
                        Bike::Classic
                    } else {
                        Bike::Aero
                    }),
                    club: 0,
                },
                d: 0.0,
                speed: 0.0,
                watts: 0.0,
                surge_end: 0.0,
                next_surge: 60.0 + 120.0 * dice.next(),
            }
        };
        let bots = [
            make(0, Kind::Steady, 200.0, 75.0),
            make(1, Kind::Surgy, 240.0, 85.0),
            make(2, Kind::Climber, 260.0, 60.0),
        ];
        Bots {
            bots,
            dice,
            t: 0.0,
            placed: false,
        }
    }

    /// Whether they have been put on the road yet.
    pub fn placed(&self) -> bool {
        self.placed
    }

    /// Put them just behind `me_d`, standing.
    pub fn place(&mut self, me_d: f64) {
        for (b, behind) in self.bots.iter_mut().zip(BEHIND) {
            b.d = (me_d - behind).max(0.0);
            b.speed = 0.0;
        }
        self.placed = true;
    }

    /// Ride on `dt` seconds. `me_d` is where you are, `humans` where the
    /// real riders are, and `grade` the road's percent grade at a distance.
    pub fn step(
        &mut self,
        dt: f64,
        me_d: f64,
        humans: impl Iterator<Item = f64> + Clone,
        grade: impl Fn(f64) -> f64,
    ) {
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(STEP);
            left -= h;
            self.t += h;
            let spots = [self.bots[0].d, self.bots[1].d, self.bots[2].d];
            for i in 0..3 {
                let t = self.t;
                let b = &mut self.bots[i];
                let g = grade(b.d);
                if b.kind == Kind::Surgy && t >= b.next_surge && t >= b.surge_end {
                    b.surge_end = t + 20.0 + 20.0 * self.dice.next();
                    b.next_surge = b.surge_end + 120.0 + 120.0 * self.dice.next();
                }
                let boost = match b.kind {
                    Kind::Steady => 1.0,
                    Kind::Surgy if t < b.surge_end => 1.3,
                    Kind::Surgy => 1.0,
                    Kind::Climber if g > 4.0 => 1.15,
                    Kind::Climber => 1.0,
                };
                b.watts = b.ftp * EFFORT * boost;
                // The nearest rider ahead gives shelter.
                let ahead = std::iter::once(me_d)
                    .chain(humans.clone())
                    .chain(
                        spots
                            .iter()
                            .enumerate()
                            .filter(|&(j, _)| j != i)
                            .map(|s| *s.1),
                    )
                    .map(|x| x - b.d)
                    .filter(|&gap| gap > 0.0)
                    .fold(f64::MAX, f64::min);
                let saving = draft_saving(ahead);
                let phys = Physics {
                    mass: b.kg + BIKE_KG,
                    cda: 0.32 * (1.0 - saving) as f32,
                    crr: 0.004,
                    trainer_speed: false,
                    drafting: false,
                    flat_workouts: false,
                };
                b.speed = virtual_speed(b.speed, b.watts, g, &phys, h);
                b.d += b.speed * h;
            }
        }
    }

    /// Each rider as the store takes them; `rolling` is false while the
    /// ride is waiting to start or paused.
    pub fn riders(&self, rolling: bool) -> impl Iterator<Item = Ridden> + '_ {
        self.bots.iter().map(move |b| Ridden {
            update: Update {
                id: b.id,
                d: b.d,
                lateral: b.lane,
                back: false,
                speed: if rolling { b.speed } else { 0.0 },
                power: if rolling { b.watts } else { 0.0 },
                cadence: 60.0 + 40.0 * b.watts / b.ftp,
                paused: !rolling,
                age_ms: 0.0,
            },
            dress: b.dress,
            name: b.name,
        })
    }

    #[cfg(test)]
    fn spot(&self, i: usize) -> f64 {
        self.bots[i].d
    }

    #[cfg(test)]
    fn watts(&self, i: usize) -> f32 {
        self.bots[i].watts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> impl Iterator<Item = f64> + Clone {
        std::iter::empty()
    }

    /// Ride `secs` with you far ahead (so no shelter) on a road of `grade`.
    fn ride(secs: f64, grade: f64) -> Bots {
        let mut b = Bots::new(7);
        b.place(5000.0);
        for _ in 0..(secs * 10.0) as usize {
            b.step(0.1, 1.0e6, none(), |_| grade);
        }
        b
    }

    #[test]
    fn you_shelter_them_only_if_you_ride_their_way() {
        // You 3 m ahead of a bot, going their way: it is sheltered, so it
        // is faster than when you are not in the picture (you went back).
        let go = |me_d: f64| {
            let mut b = Bots::new(7);
            b.place(5000.0);
            for _ in 0..300 {
                b.step(0.1, me_d, none(), |_| 0.0);
            }
            b.spot(0)
        };
        let sheltered = go(5003.0);
        let alone = go(f64::MIN);
        assert!(alone > 5000.0 - 3.5 + 50.0, "they ride");
        // Both ride the same way; the shelter changes how far they get.
        assert_ne!(sheltered, alone);
    }

    #[test]
    fn they_start_just_behind_you_standing() {
        let mut b = Bots::new(1);
        assert!(!b.placed());
        b.place(100.0);
        assert!(b.placed());
        for r in b.riders(false) {
            assert!((90.0..100.0).contains(&r.update.d), "{}", r.update.d);
            assert_eq!(r.update.speed, 0.0);
            assert!(r.update.paused);
        }
    }

    #[test]
    fn the_climber_beats_the_steady_rider_up_a_6_percent_climb() {
        let b = ride(120.0, 6.0);
        assert!(b.spot(2) - 5000.0 > b.spot(0) - 5000.0 + 50.0);
        assert!(b.spot(2) > 5000.0, "and still moving up");
    }

    #[test]
    fn on_the_flat_the_climber_has_no_extra_power() {
        let b = ride(30.0, 0.0);
        assert_eq!(b.watts(2), 260.0 * EFFORT);
        let b = ride(30.0, 6.0);
        assert!((b.watts(2) - 260.0 * EFFORT * 1.15).abs() < 0.01);
    }

    #[test]
    fn the_surgy_rider_surges_and_recovers() {
        let mut b = Bots::new(3);
        b.place(5000.0);
        let base = 240.0 * EFFORT;
        let (mut surged, mut recovered, mut longest, mut run) = (false, false, 0.0, 0.0);
        for _ in 0..(900.0 * 10.0) as usize {
            b.step(0.1, 1.0e6, none(), |_| 0.0);
            if b.watts(1) > base * 1.29 {
                surged = true;
                run += 0.1;
                longest = f64::max(longest, run);
            } else {
                if surged {
                    recovered = true;
                    assert!((b.watts(1) - base).abs() < 0.01);
                }
                run = 0.0;
            }
        }
        assert!(surged && recovered);
        assert!(
            (19.0..=41.0).contains(&longest),
            "a surge lasts {longest} s"
        );
        // The others never surge.
        assert_eq!(b.watts(0), 200.0 * EFFORT);
    }

    #[test]
    fn they_shelter_behind_the_rider_ahead() {
        // Alone, then 3 m behind you: the same rider rides faster drafting
        // at the same power.
        let mut alone = Bots::new(5);
        let mut drafting = Bots::new(5);
        for b in [&mut alone, &mut drafting] {
            b.place(5000.0);
            // The other two are left far behind, out of the way.
            b.bots[1].d = -1.0e6;
            b.bots[2].d = -1.0e6;
        }
        for _ in 0..600 {
            alone.step(0.1, 1.0e6, none(), |_| 0.0);
            // You stay 3 m ahead of the steady rider, who is the one
            // measured.
            let me = drafting.spot(0) + 3.0;
            drafting.step(0.1, me, none(), |_| 0.0);
        }
        let speed = |b: &Bots| b.riders(true).next().unwrap().update.speed;
        assert!(speed(&drafting) > speed(&alone) + 0.3);
    }

    #[test]
    fn a_real_rider_ahead_gives_shelter_too() {
        let mut b = Bots::new(5);
        let mut a = Bots::new(5);
        for x in [&mut a, &mut b] {
            x.place(5000.0);
            x.bots[1].d = -1.0e6;
            x.bots[2].d = -1.0e6;
        }
        for _ in 0..600 {
            a.step(0.1, 1.0e6, none(), |_| 0.0);
            let ahead = [b.spot(0) + 4.0];
            b.step(0.1, 1.0e6, ahead.iter().copied(), |_| 0.0);
        }
        assert!(b.spot(0) > a.spot(0));
    }

    #[test]
    fn names_are_distinct_and_made_up() {
        for seed in 0..50 {
            let b = Bots::new(seed);
            let names: Vec<_> = b.riders(true).map(|r| r.name).collect();
            assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
            assert!(names.iter().all(|n| NAMES.contains(n)));
        }
    }

    #[test]
    fn their_ids_are_kept_apart_from_the_relays() {
        let b = Bots::new(1);
        for r in b.riders(true) {
            assert!(is_virtual_key(REMOTE + r.update.id));
            assert!(r.update.id >= FIRST_ID);
        }
        assert!(!is_virtual_key(REMOTE + 5));
        assert!(!is_virtual_key(crate::world::YOU));
    }

    #[test]
    fn three_riders_cost_well_under_a_twentieth_of_a_millisecond() {
        let mut b = Bots::new(1);
        b.place(0.0);
        let t = std::time::Instant::now();
        let n = 2000;
        for _ in 0..n {
            b.step(0.016, 1.0e6, none(), |d| (d / 200.0).sin() * 6.0);
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        // Generous: a release build is far under the 0.05 ms budget.
        assert!(each < 0.05, "{each} ms a frame");
    }
}
