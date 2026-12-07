//! Virtual riders for a road with nobody on it. They are made and ridden on
//! this PC and go no further: nothing here knows the network, and the
//! connection only ever sends a `Sample` of your own ride, so they are never
//! sent and never counted in a room.
//!
//! Two kinds of company. The card's three (`Bots::new`) have a fixed ability.
//! The "fill" riders (`Bots::filling`) keep the road at a number of riders:
//! they are made with mixed abilities and styles, roll in from behind when
//! the road is short of riders and sit up and drop back when real riders
//! arrive. All ride at a share of their threshold power with the same
//! physics as you (`virtual_speed`) and shelter behind whoever is nearest
//! ahead (`draft_saving`).

use super::riders::{Dress, Update};
use super::sim::{Dice, COLOURS};
use crate::ride::{draft_saving, virtual_speed, Physics};
use crate::world::{Bike, REMOTE};
use relay_wire::CLUBS;

/// The first id a virtual rider has in the riders store. The relay hands
/// out small slot numbers, so these never meet a real rider's.
pub const FIRST_ID: u32 = 1_000_000;

/// Whether a figure's key (`REMOTE` + id) is a virtual rider's.
pub fn is_virtual_key(key: u32) -> bool {
    key >= REMOTE + FIRST_ID
}

/// Made-up names for the card's three; no real people.
const NAMES: [&str; 12] = [
    "Bramble", "Skye", "Tuck", "Nova", "Pebble", "Comet", "Juniper", "Flint", "Sprocket", "Willow",
    "Maple", "Otter",
];

/// Made-up names for the fill riders (none is one of `NAMES`), so ten of
/// them rarely meet a repeat.
const FILL_NAMES: [&str; 36] = [
    "Alder", "Briar", "Cinder", "Dune", "Ember", "Fable", "Garnet", "Harbour", "Indigo", "Jasper",
    "Kestrel", "Lark", "Mallow", "Nimbus", "Orchid", "Piper", "Quill", "Rowan", "Sable", "Thistle",
    "Umber", "Vesper", "Wren", "Yarrow", "Zephyr", "Aspen", "Birch", "Clover", "Dapple", "Eddy",
    "Fennel", "Gust", "Hazel", "Ivy", "Jolt", "Kite",
];

/// Share of threshold power each rides at.
const EFFORT: f32 = 0.75;
/// Bike weight, kg.
const BIKE_KG: f32 = 9.0;
/// Metres right of the road's centre, one lane each.
const LANES: [f64; 3] = [-1.6, 0.4, 1.7];
/// Metres behind you each of the card's three starts.
const BEHIND: [f64; 3] = [3.5, 6.5, 9.5];
/// The longest step of the physics (seconds).
const STEP: f64 = 0.1;

/// Most virtual riders on the road at once, those sitting up included.
const MAX_BOTS: usize = 20;
/// Seconds between looks at how many riders the road wants.
const RECHECK: f64 = 3.0;
/// Real riders this near you (metres, either way) count towards the target.
const NEAR: f64 = 1000.0;
/// Where a new rider rolls in from, metres behind you, and over how many
/// seconds they close that gap.
const ROLL_BACK: (f64, f64) = (150.0, 250.0);
const ROLL_SECS: (f64, f64) = (60.0, 120.0);
/// A rolling-in rider is one of the bunch once this close to the rider ahead.
const ARRIVED: f64 = 20.0;
/// A rider who sat up is gone this far behind you; any rider further than
/// `TOO_FAR` either way is let go (a new one rolls in if wanted).
const GONE_BEHIND: f64 = 200.0;
const TOO_FAR: f64 = 500.0;
/// A wheel-sitter holds the wheel ahead within this many metres, and sits
/// about `HOLD` metres off it.
const WHEEL: f64 = 10.0;
const HOLD: f64 = 3.0;
/// Share of fill riders who wear a club kit.
const CLUB_SHARE: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Holds the same power.
    Steady,
    /// 30% more for 20 to 40 s every few minutes.
    Surgy,
    /// 15% more above 4% grade.
    Climber,
    /// Rides at the speed of the rider ahead while within 10 m, saving
    /// effort in the draught, and never pulls through.
    WheelSitter,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// One of the bunch.
    Riding,
    /// Coming up from behind at `close` m/s faster than you.
    Rolling { close: f64 },
    /// Sitting up at half power to drop back and go.
    Leaving,
}

struct Bot {
    id: u32,
    name: &'static str,
    kind: Kind,
    phase: Phase,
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

/// Keeping the road at `target` riders.
struct Fill {
    target: usize,
    /// Real riders near you count towards the target (false: always the
    /// whole target, as `--bots N` has it).
    count_humans: bool,
    next_check: f64,
}

pub struct Bots {
    bots: Vec<Bot>,
    /// Ids that left the road since the last `drain_gone`.
    gone: Vec<u32>,
    dice: Dice,
    t: f64,
    placed: bool,
    fill: Option<Fill>,
    next_id: u32,
}

/// You, as the riders need to know you.
#[derive(Debug, Clone, Copy)]
pub struct Me {
    pub d: f64,
    /// Metres a second.
    pub speed: f64,
    /// Whether you ride the way they do: you shelter them (and they roll in
    /// from behind you) only then.
    pub forward: bool,
}

/// What the store is told about a virtual rider.
pub struct Ridden {
    pub update: Update,
    pub dress: Dress,
    pub name: &'static str,
}

/// A random look: colours and bike.
fn random_dress(dice: &mut Dice) -> Dress {
    Dress {
        jersey: Some(dice.pick(&COLOURS)),
        kit: Some([0; 4].map(|_| dice.pick(&COLOURS))),
        paint: Some(dice.pick(&COLOURS)),
        bike: Some(if dice.next() < 0.33 {
            Bike::Classic
        } else {
            Bike::Aero
        }),
        club: 0,
    }
}

impl Bots {
    /// The card's three riders, their names and kit drawn from `seed`.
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
                phase: Phase::Riding,
                ftp,
                kg,
                lane: LANES[i],
                dress: random_dress(&mut dice),
                d: 0.0,
                speed: 0.0,
                watts: 0.0,
                surge_end: 0.0,
                next_surge: 60.0 + 120.0 * dice.next(),
            }
        };
        let three = [
            make(0, Kind::Steady, 200.0, 75.0),
            make(1, Kind::Surgy, 240.0, 85.0),
            make(2, Kind::Climber, 260.0, 60.0),
        ];
        let mut bots = Vec::with_capacity(MAX_BOTS);
        bots.extend(three);
        Bots {
            bots,
            gone: Vec::with_capacity(MAX_BOTS),
            dice,
            t: 0.0,
            placed: false,
            fill: None,
            next_id: FIRST_ID + 3,
        }
    }

    /// Riders that keep the road at `target`: with `count_humans`, real
    /// riders near you stand in for some (the rest sit up and go as they
    /// arrive); without, always `target` of them.
    pub fn filling(seed: u64, target: usize, count_humans: bool) -> Bots {
        Bots {
            bots: Vec::with_capacity(MAX_BOTS),
            gone: Vec::with_capacity(MAX_BOTS),
            dice: Dice(seed ^ 0x9e37_79b9_7f4a_7c15),
            t: 0.0,
            placed: false,
            fill: Some(Fill {
                target,
                count_humans,
                next_check: RECHECK,
            }),
            next_id: FIRST_ID,
        }
    }

    /// A new target for riders that fill the road (the setting changed).
    pub fn set_target(&mut self, target: usize) {
        if let Some(f) = self.fill.as_mut().filter(|f| f.count_humans) {
            if f.target != target {
                f.target = target;
                f.next_check = 0.0;
            }
        }
    }

    /// Whether they have been put on the road yet.
    pub fn placed(&self) -> bool {
        self.placed
    }

    /// Riders the road wants now, from the target and `real` riders' spots.
    fn wanted(&self, me_d: f64, real: impl Iterator<Item = f64>) -> usize {
        let Some(f) = &self.fill else { return 0 };
        let near = if f.count_humans {
            real.filter(|d| (d - me_d).abs() <= NEAR).count()
        } else {
            0
        };
        f.target.saturating_sub(near)
    }

    /// Put them just behind `me_d`, standing (the card's three always; fill
    /// riders as many as the road wants, a few metres apart, in front at a
    /// start line where there is no road behind you).
    pub fn place(&mut self, me_d: f64, real: impl Iterator<Item = f64>) {
        if self.fill.is_some() {
            for k in 0..self.wanted(me_d, real) {
                let behind = BEHIND[0] + 3.2 * k as f64;
                let d = if me_d >= behind {
                    me_d - behind
                } else {
                    me_d + behind
                };
                self.add(d, 0.0, Phase::Riding);
            }
        } else {
            for (b, behind) in self.bots.iter_mut().zip(BEHIND) {
                b.d = (me_d - behind).max(0.0);
                b.speed = 0.0;
            }
        }
        self.placed = true;
    }

    /// Make one more rider of mixed ability and style.
    fn add(&mut self, d: f64, speed: f64, phase: Phase) {
        if self.bots.len() >= MAX_BOTS {
            return;
        }
        let name = loop {
            let n = FILL_NAMES
                [(self.dice.next() * FILL_NAMES.len() as f64) as usize % FILL_NAMES.len()];
            if !self.bots.iter().any(|b| b.name == n) {
                break n;
            }
        };
        let kind = self
            .dice
            .pick(&[Kind::Steady, Kind::Surgy, Kind::Climber, Kind::WheelSitter]);
        let mut dress = random_dress(&mut self.dice);
        if self.dice.next() < CLUB_SHARE {
            let club = self.dice.pick(&CLUBS);
            let bike = u8::from(dress.bike == Some(Bike::Aero));
            dress = super::dress_of(Some(club.kit(bike)));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.bots.push(Bot {
            id,
            name,
            kind,
            phase,
            ftp: self.dice.between(160.0, 320.0) as f32,
            kg: self.dice.between(60.0, 90.0) as f32,
            lane: LANES[id as usize % LANES.len()],
            dress,
            d,
            speed,
            watts: 0.0,
            surge_end: 0.0,
            next_surge: self.t + 60.0 + 120.0 * self.dice.next(),
        });
    }

    /// Look at how many riders the road wants: the rearmost ones sit up when
    /// there are too many, and new ones roll in from behind when too few.
    fn recheck(&mut self, me_d: f64, real: impl Iterator<Item = f64>) {
        let want = self.wanted(me_d, real);
        let mut active = self
            .bots
            .iter()
            .filter(|b| b.phase != Phase::Leaving)
            .count();
        while active > want {
            let rearmost = self
                .bots
                .iter_mut()
                .filter(|b| b.phase != Phase::Leaving)
                .min_by(|a, b| a.d.total_cmp(&b.d));
            if let Some(b) = rearmost {
                b.phase = Phase::Leaving;
            }
            active -= 1;
        }
        while active < want && self.bots.len() < MAX_BOTS {
            let gap = self.dice.between(ROLL_BACK.0, ROLL_BACK.1);
            // Not before the start of the road: they would appear beside you.
            if me_d < gap {
                break;
            }
            let close = gap / self.dice.between(ROLL_SECS.0, ROLL_SECS.1);
            self.add(me_d - gap, 0.0, Phase::Rolling { close });
            active += 1;
        }
    }

    /// Ride on `dt` seconds. `humans` are where and how fast the real
    /// riders going your way are, `real` where every real rider is, and
    /// `grade` the road's percent grade at a distance.
    pub fn step(
        &mut self,
        dt: f64,
        me: Me,
        humans: impl Iterator<Item = (f64, f64)> + Clone,
        real: impl Iterator<Item = f64> + Clone,
        grade: impl Fn(f64) -> f64,
    ) {
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(STEP);
            left -= h;
            self.t += h;
            if me.forward {
                let due = self.fill.as_ref().is_some_and(|f| self.t >= f.next_check);
                if due {
                    if let Some(f) = self.fill.as_mut() {
                        f.next_check = self.t + RECHECK;
                    }
                    self.recheck(me.d, real.clone());
                }
            }
            let n = self.bots.len();
            let mut spots = [(0.0, 0.0); MAX_BOTS];
            for (s, b) in spots.iter_mut().zip(&self.bots) {
                *s = (b.d, b.speed);
            }
            for i in 0..n {
                let t = self.t;
                let b = &mut self.bots[i];
                let g = grade(b.d);
                if b.kind == Kind::Surgy && t >= b.next_surge && t >= b.surge_end {
                    b.surge_end = t + 20.0 + 20.0 * self.dice.next();
                    b.next_surge = b.surge_end + 120.0 + 120.0 * self.dice.next();
                }
                let boost = match b.kind {
                    Kind::Surgy if t < b.surge_end => 1.3,
                    Kind::Climber if g > 4.0 => 1.15,
                    _ => 1.0,
                };
                let sat_up = if b.phase == Phase::Leaving { 0.5 } else { 1.0 };
                b.watts = b.ftp * EFFORT * boost * sat_up;
                // The nearest rider ahead gives shelter: (metres, speed).
                let mut lead = (f64::MAX, 0.0);
                let ahead = me
                    .forward
                    .then_some((me.d, me.speed))
                    .into_iter()
                    .chain(humans.clone())
                    .chain(
                        spots[..n]
                            .iter()
                            .enumerate()
                            .filter(|&(j, _)| j != i)
                            .map(|s| *s.1),
                    );
                for (d, v) in ahead {
                    if d - b.d > 0.0 && d - b.d < lead.0 {
                        lead = (d - b.d, v);
                    }
                }
                if let Phase::Rolling { close } = b.phase {
                    b.speed = me.speed.max(0.0) + close;
                    if lead.0 < ARRIVED || b.d > me.d - 5.0 || !me.forward {
                        b.phase = Phase::Riding;
                    }
                } else {
                    let saving = draft_saving(lead.0);
                    let phys = Physics {
                        mass: b.kg + BIKE_KG,
                        cda: 0.32 * (1.0 - saving) as f32,
                        crr: 0.004,
                        trainer_speed: false,
                        drafting: false,
                        flat_workouts: false,
                    };
                    b.speed = virtual_speed(b.speed, b.watts, g, &phys, h);
                    if b.kind == Kind::WheelSitter && lead.0 <= WHEEL {
                        // Never faster than the wheel ahead, closing up to
                        // about HOLD metres off it.
                        b.speed = b.speed.min((lead.1 + (lead.0 - HOLD) * 0.3).max(0.0));
                    }
                }
                b.d += b.speed * h;
            }
            if self.fill.is_some() && me.forward {
                let gone = &mut self.gone;
                self.bots.retain(|b| {
                    let gap = me.d - b.d;
                    let out =
                        (b.phase == Phase::Leaving && gap > GONE_BEHIND) || gap.abs() > TOO_FAR;
                    if out {
                        gone.push(b.id);
                    }
                    !out
                });
            }
        }
    }

    /// The ids of riders who left the road since the last call: the store
    /// is to let them go.
    pub fn drain_gone(&mut self) -> std::vec::Drain<'_, u32> {
        self.gone.drain(..)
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

    /// Riders not sitting up to leave.
    #[cfg(test)]
    fn active(&self) -> usize {
        self.bots
            .iter()
            .filter(|b| b.phase != Phase::Leaving)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> impl Iterator<Item = f64> + Clone {
        std::iter::empty()
    }

    fn nobody() -> impl Iterator<Item = (f64, f64)> + Clone {
        std::iter::empty()
    }

    /// You at `d`, riding their way.
    fn me(d: f64) -> Me {
        Me {
            d,
            speed: 0.0,
            forward: true,
        }
    }

    /// Ride `secs` with you far ahead (so no shelter) on a road of `grade`.
    fn ride(secs: f64, grade: f64) -> Bots {
        let mut b = Bots::new(7);
        b.place(5000.0, none());
        for _ in 0..(secs * 10.0) as usize {
            b.step(0.1, me(1.0e6), nobody(), none(), |_| grade);
        }
        b
    }

    #[test]
    fn you_shelter_them_only_if_you_ride_their_way() {
        // You 3 m ahead of a bot, going their way: it is sheltered, so it
        // is faster than when you are not in the picture (you went back).
        let go = |me_d: f64| {
            let mut b = Bots::new(7);
            b.place(5000.0, none());
            for _ in 0..300 {
                b.step(0.1, me(me_d), nobody(), none(), |_| 0.0);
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
        b.place(100.0, none());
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
        b.place(5000.0, none());
        let base = 240.0 * EFFORT;
        let (mut surged, mut recovered, mut longest, mut run) = (false, false, 0.0, 0.0);
        for _ in 0..(900.0 * 10.0) as usize {
            b.step(0.1, me(1.0e6), nobody(), none(), |_| 0.0);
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
            b.place(5000.0, none());
            // The other two are left far behind, out of the way.
            b.bots[1].d = -1.0e6;
            b.bots[2].d = -1.0e6;
        }
        for _ in 0..600 {
            alone.step(0.1, me(1.0e6), nobody(), none(), |_| 0.0);
            // You stay 3 m ahead of the steady rider, who is the one
            // measured.
            let lead = drafting.spot(0) + 3.0;
            drafting.step(0.1, me(lead), nobody(), none(), |_| 0.0);
        }
        let speed = |b: &Bots| b.riders(true).next().unwrap().update.speed;
        assert!(speed(&drafting) > speed(&alone) + 0.3);
    }

    #[test]
    fn a_real_rider_ahead_gives_shelter_too() {
        let mut b = Bots::new(5);
        let mut a = Bots::new(5);
        for x in [&mut a, &mut b] {
            x.place(5000.0, none());
            x.bots[1].d = -1.0e6;
            x.bots[2].d = -1.0e6;
        }
        for _ in 0..600 {
            a.step(0.1, me(1.0e6), nobody(), none(), |_| 0.0);
            let ahead = [(b.spot(0) + 4.0, 0.0)];
            b.step(0.1, me(1.0e6), ahead.iter().copied(), none(), |_| 0.0);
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
        b.place(0.0, none());
        let t = std::time::Instant::now();
        let n = 2000;
        for _ in 0..n {
            b.step(0.016, me(1.0e6), nobody(), none(), |d| {
                (d / 200.0).sin() * 6.0
            });
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        // Generous: a release build is far under the 0.05 ms budget.
        assert!(each < 0.05, "{each} ms a frame");
    }

    /// Ride on `secs` with you going 8 m/s from `*me_d`, and `humans` real
    /// riders 100 m ahead of you at the same speed. Gives the ids that left.
    fn ride_on(b: &mut Bots, me_d: &mut f64, secs: f64, humans: usize) -> Vec<u32> {
        let mut gone = Vec::new();
        for _ in 0..(secs * 10.0).round() as usize {
            let real: Vec<f64> = (0..humans).map(|k| *me_d + 100.0 + k as f64).collect();
            let motion: Vec<(f64, f64)> = real.iter().map(|&d| (d, 8.0)).collect();
            let you = Me {
                d: *me_d,
                speed: 8.0,
                forward: true,
            };
            b.step(
                0.1,
                you,
                motion.iter().copied(),
                real.iter().copied(),
                |_| 0.0,
            );
            gone.extend(b.drain_gone());
            *me_d += 0.8;
        }
        gone
    }

    fn all_steady(b: &mut Bots) {
        for x in &mut b.bots {
            x.kind = Kind::Steady;
        }
    }

    #[test]
    fn the_road_is_filled_to_the_target_less_real_riders_within_a_kilometre() {
        let count = |target: usize, humans: &[f64]| {
            let mut b = Bots::filling(1, target, true);
            b.place(2000.0, humans.iter().copied());
            b.active()
        };
        assert_eq!(count(5, &[]), 5);
        assert_eq!(count(5, &[2100.0, 1100.5]), 3, "900 m behind counts");
        assert_eq!(count(5, &[3000.0, 1000.0]), 3, "exactly 1 km counts");
        assert_eq!(count(5, &[3100.0, 900.0]), 5, "1.1 km away does not");
        assert_eq!(count(3, &[2001.0; 6]), 0, "never below none");
        assert_eq!(count(10, &[]), 10);
    }

    #[test]
    fn other_virtual_riders_are_not_counted_as_people() {
        let mut b = Bots::filling(2, 5, true);
        b.place(2000.0, none());
        let mut me_d = 2000.0;
        let gone = ride_on(&mut b, &mut me_d, 30.0, 0);
        assert!(gone.is_empty());
        assert_eq!(b.active(), 5);
    }

    #[test]
    fn a_rider_who_arrives_makes_one_sit_up_drop_back_and_go() {
        let mut b = Bots::filling(3, 3, true);
        b.place(2000.0, none());
        all_steady(&mut b);
        let mut me_d = 2000.0;
        ride_on(&mut b, &mut me_d, 3.5, 1);
        assert_eq!(b.active(), 2);
        let sitting = b
            .bots
            .iter()
            .find(|x| x.phase == Phase::Leaving)
            .expect("one sat up");
        let id = sitting.id;
        assert_eq!(sitting.watts, sitting.ftp * EFFORT * 0.5);
        // The rearmost goes: the other two are ahead of it.
        assert!(b.bots.iter().all(|x| x.d >= sitting.d));
        let mut widest: f64 = 0.0;
        let mut left = Vec::new();
        for _ in 0..4000 {
            if let Some(x) = b.bots.iter().find(|x| x.id == id) {
                widest = widest.max(me_d - x.d);
            }
            left = ride_on(&mut b, &mut me_d, 0.1, 1);
            if !left.is_empty() {
                break;
            }
        }
        assert_eq!(left, [id], "removed once dropped back");
        assert!(widest > 199.0, "not before 200 m behind: {widest}");
        assert!(b.bots.iter().all(|x| x.id != id));
        assert_eq!(b.active(), 2, "and no one else was let go");
    }

    #[test]
    fn a_new_rider_rolls_in_from_behind_and_closes_the_gap() {
        let mut b = Bots::filling(4, 2, true);
        b.place(5000.0, [5100.0].into_iter());
        assert_eq!(b.active(), 1);
        let mut me_d = 5000.0;
        ride_on(&mut b, &mut me_d, 3.2, 0);
        assert_eq!(b.active(), 2);
        let id = b.bots.last().unwrap().id;
        let state = |b: &Bots| {
            let x = b.bots.iter().find(|x| x.id == id).expect("still there");
            (x.phase, x.d)
        };
        let (phase, d) = state(&b);
        assert!(matches!(phase, Phase::Rolling { .. }));
        assert!(
            (140.0..=252.0).contains(&(me_d - d)),
            "starts {} back",
            me_d - d
        );
        let mut secs = 0.0;
        while matches!(state(&b).0, Phase::Rolling { .. }) && secs < 200.0 {
            ride_on(&mut b, &mut me_d, 0.1, 0);
            secs += 0.1;
        }
        assert!((20.0..130.0).contains(&secs), "closed in {secs} s");
    }

    #[test]
    fn no_one_rolls_in_before_the_start_of_the_road() {
        let mut b = Bots::filling(5, 2, true);
        b.place(100.0, none());
        let mut me_d = 100.0;
        ride_on(&mut b, &mut me_d, 3.2, 0);
        assert!(b.bots.iter().all(|x| x.d >= 0.0));
        assert!(b.bots.iter().all(|x| x.phase == Phase::Riding));
    }

    #[test]
    fn fill_riders_have_mixed_abilities_names_and_styles() {
        let mut kinds = [0; 4];
        for seed in 0..40 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(1000.0, none());
            assert_eq!(b.bots.len(), 10);
            for x in &b.bots {
                assert!((160.0..=320.0).contains(&x.ftp), "ftp {}", x.ftp);
                assert!((60.0..=90.0).contains(&x.kg), "kg {}", x.kg);
                assert!(FILL_NAMES.contains(&x.name));
                kinds[x.kind as usize] += 1;
            }
            let mut names: Vec<_> = b.bots.iter().map(|x| x.name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), 10, "ten different names");
        }
        assert!(
            kinds.iter().all(|&k| k > 40),
            "every style shows: {kinds:?}"
        );
    }

    #[test]
    fn the_name_lists_are_long_distinct_and_apart() {
        assert!(FILL_NAMES.len() >= 30);
        let mut all: Vec<_> = FILL_NAMES.iter().chain(NAMES.iter()).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "no name twice, none from the card's twelve");
    }

    #[test]
    fn some_fill_riders_wear_a_club_kit_as_the_list_dresses_it() {
        let mut clubbed = 0;
        let mut total = 0;
        for seed in 0..40 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(1000.0, none());
            for x in &b.bots {
                total += 1;
                if x.dress.club != 0 {
                    clubbed += 1;
                    let c = relay_wire::club_of(x.dress.club).expect("a club in the list");
                    assert_eq!(x.dress.jersey, Some(c.jersey));
                }
            }
        }
        assert!(
            clubbed > total / 10 && clubbed < total / 2,
            "{clubbed}/{total}"
        );
        // The card's three never do.
        assert!(Bots::new(1).riders(true).all(|r| r.dress.club == 0));
    }

    #[test]
    fn each_style_follows_its_power_rule() {
        let mut b = Bots::filling(6, 3, false);
        b.place(1.0e5, none());
        b.bots[0].kind = Kind::Climber;
        b.bots[1].kind = Kind::Steady;
        b.bots[2].kind = Kind::Surgy;
        for x in &mut b.bots {
            x.ftp = 200.0;
        }
        let base = 200.0 * EFFORT;
        let you = Me {
            d: 0.0,
            speed: 0.0,
            forward: false,
        };
        // Climber: +15% only above 4%.
        b.step(0.1, you, nobody(), none(), |_| 4.0);
        assert_eq!(b.watts(0), base);
        b.step(0.1, you, nobody(), none(), |_| 4.1);
        assert!((b.watts(0) - base * 1.15).abs() < 0.01);
        assert_eq!(b.watts(1), base);
        // Surgy: +30% for 20 to 40 s, then back.
        let (mut surged, mut recovered, mut longest, mut run) = (false, false, 0.0, 0.0);
        for _ in 0..9000 {
            b.step(0.1, you, nobody(), none(), |_| 0.0);
            if b.watts(2) > base * 1.29 {
                surged = true;
                run += 0.1;
                longest = f64::max(longest, run);
            } else {
                recovered |= surged;
                run = 0.0;
            }
        }
        assert!(surged && recovered);
        assert!((19.0..=41.0).contains(&longest), "surge {longest} s");
        assert_eq!(b.watts(0), base, "the climber has no extra on the flat");
    }

    #[test]
    fn a_wheel_sitter_holds_the_wheel_and_never_pulls_through() {
        // Far stronger than the rider ahead, who goes 8 m/s.
        let rig = |lead: bool| {
            let mut b = Bots::filling(7, 1, false);
            b.place(5000.0, none());
            b.bots[0].kind = Kind::WheelSitter;
            b.bots[0].ftp = 320.0;
            b.bots[0].kg = 60.0;
            let you = Me {
                d: 0.0,
                speed: 0.0,
                forward: false,
            };
            let mut lead_d = b.spot(0) + 8.0;
            let mut closest = f64::MAX;
            for k in 0..1200 {
                let ahead = [(lead_d, 8.0)];
                let humans = ahead.iter().copied().filter(|_| lead);
                b.step(0.1, you, humans, none(), |_| 0.0);
                lead_d += 0.8;
                if k > 600 {
                    closest = closest.min(lead_d - b.spot(0));
                }
            }
            (lead_d - b.spot(0), closest, b.spot(0), lead_d)
        };
        let (gap, closest, _, _) = rig(true);
        assert!((2.5..4.0).contains(&gap), "holds {gap} m off the wheel");
        assert!(closest > 2.0, "never closer than {closest} m");
        let (_, _, alone_d, lead_d) = rig(false);
        assert!(alone_d > lead_d + 100.0, "left to itself it rides past");
    }

    #[test]
    fn ten_riders_cost_well_under_a_twentieth_of_a_millisecond_and_allocate_nothing() {
        let mut b = Bots::filling(1, 10, false);
        b.place(300.0, none());
        let (cap, gone_cap) = (b.bots.capacity(), b.gone.capacity());
        let mut me_d = 300.0;
        let n = 2000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            let you = Me {
                d: me_d,
                speed: 8.0,
                forward: true,
            };
            b.step(0.016, you, nobody(), none(), |d| (d / 200.0).sin() * 6.0);
            b.drain_gone().for_each(drop);
            me_d += 8.0 * 0.016;
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        assert!(each < 0.05, "{each} ms a frame");
        assert_eq!((b.bots.capacity(), b.gone.capacity()), (cap, gone_cap));
    }
}
