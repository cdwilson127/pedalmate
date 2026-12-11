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
use crate::world::REMOTE;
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
/// A rider who sat up is gone this far behind you (the 3D view draws no one
/// more than a few metres behind the camera, so nothing pops). Anyone more
/// than `TOO_FAR` behind or `DRAWN` ahead (the far edge of what is drawn) is
/// let go too, and a new one rolls in if wanted.
const GONE_BEHIND: f64 = 200.0;
const TOO_FAR: f64 = 500.0;
const DRAWN: f64 = 900.0;
/// Real riders this near count for the fill rule once they are inside
/// `NEAR` and stay counted until they are past `NEAR_OUT`.
const NEAR_OUT: f64 = 1200.0;
/// A new rider rolls in no closer than this to a real rider.
const APART: f64 = 10.0;
/// A rider sitting up rides at most this share of your speed.
const DROP: f64 = 0.8;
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
    /// Riding towards the start of the route (the way you ride after a
    /// U-turn); their distance then goes down.
    back: bool,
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

impl Bot {
    /// How they ride: their weight on a 9 kg bike, with the frame and wheels
    /// they were dressed in, `saving` of the air drag gone behind a wheel.
    fn physics(&self, saving: f64) -> Physics {
        let frame = super::bike_id(self.dress.bike);
        let wheels = self
            .dress
            .look
            .wheels
            .unwrap_or_else(|| crate::catalogue::default_wheels(frame));
        Physics {
            mass: self.kg + BIKE_KG,
            cda: 0.32 * (1.0 - saving) as f32,
            crr: 0.004,
            trainer_speed: false,
            drafting: false,
            flat_workouts: false,
            ease_low_cadence: false,
        }
        .with_gear(crate::catalogue::gear(frame, wheels))
    }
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
    /// Which way the fill riders were last told you ride.
    heading_back: bool,
}

/// You, and the road, as the riders need to know them.
#[derive(Debug, Clone, Copy)]
pub struct Me {
    pub d: f64,
    /// Metres a second.
    pub speed: f64,
    /// Whether you ride forward along the route. The card's three always
    /// ride forward (and shelter behind you only then); the fill riders
    /// turn when you do.
    pub forward: bool,
    /// The route's length, and whether it is a loop (then `d` is unrolled
    /// and nobody runs off an end).
    pub length: f64,
    pub lap: bool,
}

impl Me {
    /// You at `d` on a road with no ends.
    #[cfg(test)]
    pub fn new(d: f64, speed: f64, forward: bool) -> Me {
        Me {
            d,
            speed,
            forward,
            length: f64::INFINITY,
            lap: true,
        }
    }

    fn lap(&self) -> Option<f64> {
        self.lap.then_some(self.length).filter(|l| l.is_finite())
    }

    /// +1 riding forward, -1 back.
    fn dir(&self) -> f64 {
        if self.forward {
            1.0
        } else {
            -1.0
        }
    }

    /// How far the real rider at `d` is from you, either way, folding a lap
    /// on a loop.
    fn gap_to(&self, d: f64) -> f64 {
        (super::unroll(d, self.d, self.lap()) - self.d).abs()
    }
}

/// What the store is told about a virtual rider.
pub struct Ridden {
    pub update: Update,
    pub dress: Dress,
    pub name: &'static str,
}

/// A random look: colours and bike.
fn random_dress(dice: &mut Dice) -> Dress {
    let jersey = Some(dice.pick(&COLOURS));
    let kit = Some([0; 4].map(|_| dice.pick(&COLOURS)));
    let paint = Some(dice.pick(&COLOURS));
    let (bike, look) = super::crowd_look(dice.next(), dice.pick(&COLOURS));
    Dress {
        jersey,
        kit,
        paint,
        bike: Some(bike),
        look,
        club: 0,
        workout: false,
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
                back: false,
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
            heading_back: false,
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
            heading_back: false,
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

    /// Whether this set is the one the Virtual riders setting asks for: the
    /// card's three for Ask me, the filling kind for a Fill choice, none
    /// for Never. (`--bots N` sets are the bench's own and never asked.)
    pub fn suits(&self, choice: crate::store::VirtualRiders) -> bool {
        use crate::store::VirtualRiders;
        match choice {
            VirtualRiders::Ask => self.fill.is_none(),
            VirtualRiders::Never => false,
            _ => self.fill.as_ref().is_some_and(|f| f.count_humans),
        }
    }

    /// Whether they have been put on the road yet.
    pub fn placed(&self) -> bool {
        self.placed
    }

    /// Riders the road wants, as `(most, fewest)`: the target less real
    /// riders within 1 km (more than that and some sit up), and less those
    /// within 1.2 km (fewer than that and some come back), so a rider
    /// hovering near the line makes at most one of them sit up.
    fn wanted(&self, me: &Me, real: impl Iterator<Item = f64>) -> (usize, usize) {
        let Some(f) = &self.fill else { return (0, 0) };
        let (mut inside, mut outside) = (0, 0);
        if f.count_humans {
            for d in real {
                let gap = me.gap_to(d);
                inside += usize::from(gap <= NEAR);
                outside += usize::from(gap <= NEAR_OUT);
            }
        }
        (
            f.target.saturating_sub(inside),
            f.target.saturating_sub(outside),
        )
    }

    /// Put them just behind `me.d`, standing (the card's three always; fill
    /// riders as many as the road wants, a few metres apart, in front at a
    /// start line where there is no road behind you).
    pub fn place(&mut self, me: Me, real: impl Iterator<Item = f64>) {
        if self.fill.is_some() {
            for k in 0..self.wanted(&me, real).0 {
                let behind = BEHIND[0] + 3.2 * k as f64;
                let d = if me.d >= behind {
                    me.d - behind
                } else {
                    me.d + behind
                };
                self.add(d.min(me.length), 0.0, Phase::Riding, false);
            }
        } else {
            for (b, behind) in self.bots.iter_mut().zip(BEHIND) {
                b.d = (me.d - behind).max(0.0);
                b.speed = 0.0;
            }
        }
        self.placed = true;
    }

    /// Make one more rider of mixed ability and style.
    fn add(&mut self, d: f64, speed: f64, phase: Phase, back: bool) {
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
            let kit = relay_wire::Kit {
                wheels: dress.look.wheels,
                ..club.kit(super::bike_id(dress.bike))
            };
            dress = super::dress_of(Some(kit));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.bots.push(Bot {
            id,
            name,
            kind,
            phase,
            back,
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
    /// there are too many; when too few, one who sat up and is still close
    /// comes back to the bunch, else a new one rolls in from behind.
    fn recheck(&mut self, me: &Me, real: impl Iterator<Item = f64> + Clone) {
        let (most, fewest) = self.wanted(me, real.clone());
        let dir = me.dir();
        let mut active = self
            .bots
            .iter()
            .filter(|b| b.phase != Phase::Leaving)
            .count();
        while active > most {
            let rearmost = self
                .bots
                .iter_mut()
                .filter(|b| b.phase != Phase::Leaving)
                .min_by(|a, b| (a.d * dir).total_cmp(&(b.d * dir)));
            if let Some(b) = rearmost {
                b.phase = Phase::Leaving;
            }
            active -= 1;
        }
        while active < fewest {
            // Back to the bunch: the nearest who sat up and has not gone.
            let back = self
                .bots
                .iter_mut()
                .filter(|b| {
                    b.phase == Phase::Leaving
                        && b.back == !me.forward
                        && (me.d - b.d) * dir < GONE_BEHIND
                })
                .min_by(|a, b| (me.d - a.d).abs().total_cmp(&(me.d - b.d).abs()));
            match back {
                Some(b) => b.phase = Phase::Riding,
                None => break,
            }
            active += 1;
        }
        while active < fewest && self.bots.len() < MAX_BOTS {
            let mut gap = self.dice.between(ROLL_BACK.0, ROLL_BACK.1);
            // Never where a real rider is: further back.
            for _ in 0..40 {
                let at = me.d - dir * gap;
                if real
                    .clone()
                    .any(|d| (super::unroll(d, at, me.lap()) - at).abs() < APART)
                {
                    gap += APART + 2.0;
                } else {
                    break;
                }
            }
            let at = me.d - dir * gap;
            // Not before the start of the road, nor past its end: they would
            // appear beside you.
            if at < 0.0 || (!me.lap && at > me.length) {
                break;
            }
            let close = gap / self.dice.between(ROLL_SECS.0, ROLL_SECS.1);
            self.add(at, 0.0, Phase::Rolling { close }, !me.forward);
            active += 1;
        }
    }

    /// Ride on `dt` seconds. `humans` are where, how fast and which way
    /// (towards the start of the route or not) the real riders are, `real`
    /// where every real rider is, and `grade` the road's percent grade at a
    /// distance (going forward).
    pub fn step(
        &mut self,
        dt: f64,
        me: Me,
        humans: impl Iterator<Item = (f64, f64, bool)> + Clone,
        real: impl Iterator<Item = f64> + Clone,
        grade: impl Fn(f64) -> f64,
    ) {
        let dir = me.dir();
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(STEP);
            left -= h;
            self.t += h;
            if self.fill.is_some() && self.heading_back == me.forward {
                // You turned round: the riders about you are let go (they
                // ride on the way they were going and leave), and new ones
                // roll in behind you, the way you now ride.
                self.heading_back = !me.forward;
                for b in &mut self.bots {
                    b.phase = Phase::Leaving;
                }
                if let Some(f) = self.fill.as_mut() {
                    f.next_check = 0.0;
                }
            }
            let due = self.fill.as_ref().is_some_and(|f| self.t >= f.next_check);
            if due {
                if let Some(f) = self.fill.as_mut() {
                    f.next_check = self.t + RECHECK;
                }
                self.recheck(&me, real.clone());
            }
            let n = self.bots.len();
            let mut spots = [(0.0, 0.0, false); MAX_BOTS];
            for (s, b) in spots.iter_mut().zip(&self.bots) {
                *s = (b.d, b.speed, b.back);
            }
            for i in 0..n {
                let t = self.t;
                let b = &mut self.bots[i];
                let way = if b.back { -1.0 } else { 1.0 };
                let g = grade(b.d) * way;
                if b.kind == Kind::Surgy && t >= b.next_surge && t >= b.surge_end {
                    b.surge_end = t + 20.0 + 20.0 * self.dice.next();
                    b.next_surge = b.surge_end + 120.0 + 120.0 * self.dice.next();
                }
                let boost = match b.kind {
                    Kind::Surgy if t < b.surge_end => 1.3,
                    Kind::Climber if g > 4.0 => 1.15,
                    _ => 1.0,
                };
                let leaving = b.phase == Phase::Leaving;
                let sat_up = if leaving { 0.5 } else { 1.0 };
                b.watts = b.ftp * EFFORT * boost * sat_up;
                // The nearest rider ahead of them, going their way, gives
                // shelter: (metres, speed).
                let mut lead = (f64::MAX, 0.0);
                let ahead = (b.back == !me.forward)
                    .then_some((me.d, me.speed))
                    .into_iter()
                    .chain(humans.clone().filter(|h| h.2 == b.back).map(|h| (h.0, h.1)))
                    .chain(
                        spots[..n]
                            .iter()
                            .enumerate()
                            .filter(|&(j, s)| j != i && s.2 == b.back)
                            .map(|(_, s)| (s.0, s.1)),
                    );
                for (d, v) in ahead {
                    let gap = (d - b.d) * way;
                    if gap > 0.0 && gap < lead.0 {
                        lead = (gap, v);
                    }
                }
                if let Phase::Rolling { close } = b.phase {
                    b.speed = me.speed.max(0.0) + close;
                    // One of the bunch once close to the rider ahead, or
                    // alongside you.
                    if lead.0 < ARRIVED || (me.d - b.d) * dir < 5.0 {
                        b.phase = Phase::Riding;
                    }
                } else {
                    let saving = draft_saving(lead.0);
                    let phys = b.physics(saving);
                    b.speed = virtual_speed(b.speed, b.watts, g, &phys, h);
                    if leaving {
                        // Sitting up they drop back: never as fast as you,
                        // nor faster than the rider just ahead.
                        b.speed = b.speed.min(DROP * me.speed.max(0.0));
                        if lead.0 <= WHEEL {
                            b.speed = b.speed.min(lead.1);
                        }
                    } else if b.kind == Kind::WheelSitter && lead.0 <= WHEEL {
                        // Never faster than the wheel ahead, closing up to
                        // about HOLD metres off it.
                        b.speed = b.speed.min((lead.1 + (lead.0 - HOLD) * 0.3).max(0.0));
                    }
                }
                b.d += way * b.speed * h;
            }
            if self.fill.is_some() {
                let gone = &mut self.gone;
                self.bots.retain(|b| {
                    let behind = (me.d - b.d) * dir;
                    let off_road = !me.lap && (b.d < 0.0 || b.d > me.length);
                    let out = off_road
                        || behind > TOO_FAR
                        || behind < -DRAWN
                        || (b.phase == Phase::Leaving && behind > GONE_BEHIND);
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
                lateral: if b.back { -b.lane } else { b.lane },
                back: b.back,
                speed: if rolling { b.speed } else { 0.0 },
                power: if rolling { b.watts } else { 0.0 },
                cadence: 60.0 + 40.0 * b.watts / b.ftp,
                paused: !rolling,
                held: false,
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

    fn nobody() -> impl Iterator<Item = (f64, f64, bool)> + Clone {
        std::iter::empty()
    }

    /// You at `d`, riding their way.
    fn me(d: f64) -> Me {
        Me::new(d, 0.0, true)
    }

    /// Ride `secs` with you far ahead (so no shelter) on a road of `grade`.
    fn ride(secs: f64, grade: f64) -> Bots {
        let mut b = Bots::new(7);
        b.place(me(5000.0), none());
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
            b.place(me(5000.0), none());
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
        b.place(me(100.0), none());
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
        b.place(me(5000.0), none());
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
            b.place(me(5000.0), none());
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
            x.place(me(5000.0), none());
            x.bots[1].d = -1.0e6;
            x.bots[2].d = -1.0e6;
        }
        for _ in 0..600 {
            a.step(0.1, me(1.0e6), nobody(), none(), |_| 0.0);
            let ahead = [(b.spot(0) + 4.0, 0.0, false)];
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
        b.place(me(0.0), none());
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

    /// Ride on `secs` with you going at `me.speed` the way `me.forward`
    /// says, and `humans` real riders 100 m ahead of you going your way at
    /// your speed. Gives the ids that left.
    fn ride_with(b: &mut Bots, me: &mut Me, secs: f64, humans: usize) -> Vec<u32> {
        let mut gone = Vec::new();
        for _ in 0..(secs * 10.0).round() as usize {
            let real: Vec<f64> = (0..humans)
                .map(|k| me.d + me.dir() * (100.0 + k as f64))
                .collect();
            let motion: Vec<(f64, f64, bool)> =
                real.iter().map(|&d| (d, me.speed, !me.forward)).collect();
            b.step(
                0.1,
                *me,
                motion.iter().copied(),
                real.iter().copied(),
                |_| 0.0,
            );
            gone.extend(b.drain_gone());
            me.d += me.dir() * me.speed * 0.1;
        }
        gone
    }

    /// `ride_with` at 8 m/s forward from `*me_d`.
    fn ride_on(b: &mut Bots, me_d: &mut f64, secs: f64, humans: usize) -> Vec<u32> {
        let mut you = Me::new(*me_d, 8.0, true);
        let gone = ride_with(b, &mut you, secs, humans);
        *me_d = you.d;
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
            b.place(me(2000.0), humans.iter().copied());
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
    fn a_rider_a_lap_away_on_a_loop_is_counted_where_they_are_on_the_road() {
        // A 5 km loop, you on the second lap at 6,000 m: a rider shown at
        // 1,100 is 100 m ahead of you, one at 2,100 is 1.1 km away.
        let count = |lap: bool, humans: &[f64]| {
            let mut b = Bots::filling(1, 5, true);
            let you = Me {
                d: 6000.0,
                speed: 0.0,
                forward: true,
                length: 5000.0,
                lap,
            };
            b.place(you, humans.iter().copied());
            b.active()
        };
        assert_eq!(count(true, &[1100.0]), 4, "folded by lap");
        assert_eq!(count(true, &[2100.0]), 5, "1.1 km away");
        assert_eq!(count(false, &[1100.0]), 5, "a line, not a loop");
    }

    #[test]
    fn other_virtual_riders_are_not_counted_as_people() {
        let mut b = Bots::filling(2, 5, true);
        b.place(me(2000.0), none());
        let mut me_d = 2000.0;
        let gone = ride_on(&mut b, &mut me_d, 30.0, 0);
        assert!(gone.is_empty());
        assert_eq!(b.active(), 5);
    }

    #[test]
    fn a_rider_who_arrives_makes_one_sit_up_drop_back_and_go() {
        let mut b = Bots::filling(3, 3, true);
        b.place(me(2000.0), none());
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
    fn sat_up_riders_drop_back_even_when_you_soft_pedal() {
        // You at about 100 W (5 m/s); a 320 W wheel-sitter and a 320 W
        // steady rider are asked to sit up. Neither may sit on your wheel,
        // or pass you: both end 200 m back and go.
        let mut b = Bots::filling(11, 2, true);
        b.place(me(5000.0), none());
        b.bots[0].kind = Kind::WheelSitter;
        b.bots[1].kind = Kind::Steady;
        for x in &mut b.bots {
            x.ftp = 320.0;
            x.kg = 60.0;
        }
        let ids: Vec<u32> = b.bots.iter().map(|x| x.id).collect();
        let mut you = Me::new(5000.0, 5.0, true);
        let mut left = Vec::new();
        for _ in 0..60 {
            left.extend(ride_with(&mut b, &mut you, 10.0, 2));
            if left.len() == 2 {
                break;
            }
        }
        left.sort_unstable();
        assert_eq!(left, ids, "both dropped back and were removed");
    }

    #[test]
    fn a_new_rider_rolls_in_from_behind_and_closes_the_gap() {
        let mut b = Bots::filling(4, 2, true);
        b.place(me(5000.0), [5100.0].into_iter());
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
    fn a_new_rider_never_rolls_in_within_10_m_of_a_real_rider() {
        // Real riders every 5 m over the whole of where one would start.
        let strung: Vec<f64> = (0..50).map(|k| 4700.0 + 5.0 * k as f64).collect();
        let mut b = Bots::filling(16, 1, false);
        let you = Me::new(5000.0, 8.0, true);
        for _ in 0..60 {
            b.step(0.1, you, nobody(), strung.iter().copied(), |_| 0.0);
            if let Some(x) = b.bots.first() {
                for r in &strung {
                    assert!((r - x.d).abs() >= APART - 1.0, "{} beside {r}", x.d);
                }
                return;
            }
        }
        panic!("no one rolled in");
    }

    #[test]
    fn no_one_rolls_in_before_the_start_of_the_road() {
        let mut b = Bots::filling(5, 2, true);
        b.place(me(100.0), none());
        let mut me_d = 100.0;
        ride_on(&mut b, &mut me_d, 3.2, 0);
        assert!(b.bots.iter().all(|x| x.d >= 0.0));
        assert!(b.bots.iter().all(|x| x.phase == Phase::Riding));
    }

    #[test]
    fn a_rider_hovering_at_a_kilometre_makes_at_most_one_sit_up() {
        let mut b = Bots::filling(21, 5, true);
        // 1,050 m ahead: not yet counted.
        b.place(me(5000.0), [6050.0].into_iter());
        assert_eq!(b.active(), 5);
        let mut you = Me::new(5000.0, 8.0, true);
        let mut sat_up = std::collections::HashSet::new();
        let (mut most, mut gone) = (b.bots.len(), 0);
        for step in 0..600 {
            // 60 s at 1.0 km give or take 50 m, once every 4 s.
            let wobble = 1000.0 + 50.0 * (step as f64 * 0.1 * std::f64::consts::TAU / 4.0).sin();
            let real = [you.d + wobble];
            let motion = [(real[0], 8.0, false)];
            b.step(
                0.1,
                you,
                motion.iter().copied(),
                real.iter().copied(),
                |_| 0.0,
            );
            gone += b.drain_gone().count();
            you.d += 0.8;
            most = most.max(b.bots.len());
            sat_up.extend(
                b.bots
                    .iter()
                    .filter(|x| x.phase == Phase::Leaving)
                    .map(|x| x.id),
            );
        }
        assert!(sat_up.len() <= 1, "{} sat up", sat_up.len());
        assert!(most <= 5, "none was added: {most}");
        assert!(gone <= 1);
    }

    #[test]
    fn a_rider_who_sat_up_comes_back_if_the_road_needs_them_again() {
        let mut b = Bots::filling(22, 3, true);
        b.place(me(5000.0), none());
        all_steady(&mut b);
        let ids: Vec<u32> = b.bots.iter().map(|x| x.id).collect();
        let mut you = Me::new(5000.0, 8.0, true);
        ride_with(&mut b, &mut you, 3.5, 1);
        assert_eq!(b.active(), 2);
        // The rider leaves (out of the 1.2 km) before the one who sat up
        // has dropped far back.
        ride_with(&mut b, &mut you, 6.0, 0);
        assert_eq!(b.active(), 3, "back in the bunch");
        let mut now: Vec<u32> = b.bots.iter().map(|x| x.id).collect();
        now.sort_unstable();
        assert_eq!(now, ids, "no new rider rolled in");
    }

    #[test]
    fn after_a_u_turn_the_riders_leave_and_new_ones_roll_in_behind_you_going_back() {
        let mut b = Bots::filling(12, 3, true);
        b.place(me(5000.0), none());
        let mut you = Me::new(5000.0, 8.0, true);
        ride_with(&mut b, &mut you, 10.0, 0);
        let before: Vec<u32> = b.bots.iter().map(|x| x.id).collect();
        assert_eq!(before.len(), 3);
        // Turn round.
        you.forward = false;
        ride_with(&mut b, &mut you, 3.5, 0);
        assert!(
            b.bots
                .iter()
                .filter(|x| before.contains(&x.id))
                .all(|x| x.phase == Phase::Leaving),
            "the old ones sit up and go"
        );
        let new: Vec<&Bot> = b.bots.iter().filter(|x| !before.contains(&x.id)).collect();
        assert_eq!(new.len(), 3, "three more roll in");
        for x in &new {
            assert!(x.back, "riding back like you");
            assert!(
                (130.0..=260.0).contains(&(x.d - you.d)),
                "behind you, the way you ride: {} m",
                x.d - you.d
            );
        }
        // They close up, going down the road, and the old ones are gone.
        let left = ride_with(&mut b, &mut you, 150.0, 0);
        assert!(before.iter().all(|id| left.contains(id)));
        assert_eq!(b.active(), 3);
        let riders: Vec<Ridden> = b.riders(true).collect();
        assert!(riders.iter().all(|r| r.update.back));
    }

    #[test]
    fn no_one_stays_past_either_end_of_a_road_with_ends() {
        let road = |d: f64, forward: bool| Me {
            d,
            speed: 8.0,
            forward,
            length: 1000.0,
            lap: false,
        };
        let mut b = Bots::filling(13, 0, false);
        b.add(1005.0, 5.0, Phase::Riding, false);
        b.add(-3.0, 5.0, Phase::Riding, true);
        b.add(500.0, 5.0, Phase::Riding, false);
        b.step(0.1, road(500.0, true), nobody(), none(), |_| 0.0);
        assert_eq!(b.drain_gone().count(), 2, "past each end");
        assert_eq!(b.bots.len(), 1);
        // And no one rolls in from behind you from beyond the end.
        let mut c = Bots::filling(14, 2, false);
        for _ in 0..40 {
            c.step(0.1, road(900.0, false), nobody(), none(), |_| 0.0);
        }
        assert!(c.bots.is_empty(), "behind you going back is off the road");
    }

    #[test]
    fn the_setting_picks_the_set_that_suits_it() {
        use crate::store::VirtualRiders::*;
        let card = Bots::new(1);
        let fill = Bots::filling(1, 5, true);
        let bench = Bots::filling(1, 5, false);
        assert!(card.suits(Ask) && !fill.suits(Ask) && !bench.suits(Ask));
        assert!(!card.suits(Never) && !fill.suits(Never));
        for choice in [Fill3, Fill5, Fill10] {
            assert!(fill.suits(choice) && !card.suits(choice) && !bench.suits(choice));
        }
    }

    #[test]
    fn fill_riders_have_mixed_abilities_names_and_styles() {
        let mut kinds = [0; 4];
        for seed in 0..40 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(me(1000.0), none());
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

    /// Virtual riders wear the whole catalogue too: frames, designs and
    /// wheels, whatever the rider has unlocked.
    #[test]
    fn virtual_riders_wear_the_whole_catalogue() {
        let mut frames = std::collections::HashSet::new();
        let mut designs = std::collections::HashSet::new();
        let mut wheels = std::collections::HashSet::new();
        for seed in 0..60 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(me(1000.0), none());
            for x in &b.bots {
                frames.insert(x.dress.bike);
                designs.insert(x.dress.look.design);
                wheels.insert(x.dress.look.wheels);
            }
        }
        assert_eq!(frames.len(), 3, "{frames:?}");
        assert_eq!(designs.len(), crate::catalogue::DESIGNS.len());
        assert_eq!(wheels.len(), crate::catalogue::WHEELS.len());
    }

    /// What a virtual rider wears is what they ride: the frame and wheels
    /// they are drawn on change their mass and drag, and today's gear none.
    #[test]
    fn a_virtual_riders_setup_reaches_their_physics() {
        use crate::catalogue::{default_wheels, gear, CLIMBING};
        let (mut light, mut neutral) = (0, 0);
        for seed in 0..30 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(me(1000.0), none());
            for x in &b.bots {
                let frame = crate::group::bike_id(x.dress.bike);
                let wheels = x.dress.look.wheels.unwrap_or(default_wheels(frame));
                let g = gear(frame, wheels);
                let p = x.physics(0.25);
                assert_eq!(p.mass, x.kg + BIKE_KG + g.kg);
                assert_eq!(p.cda, 0.32 * 0.75 * g.drag);
                if frame == CLIMBING || wheels == 1 || wheels == 3 {
                    assert!(p.mass < x.kg + BIKE_KG && p.cda > 0.32 * 0.75);
                    light += 1;
                } else {
                    assert_eq!(p.mass.to_bits(), (x.kg + BIKE_KG).to_bits());
                    assert_eq!(p.cda.to_bits(), (0.32 * 0.75f32).to_bits());
                    neutral += 1;
                }
            }
        }
        assert!(
            light > 20 && neutral > 20,
            "{light} light, {neutral} neutral"
        );
    }

    #[test]
    fn some_fill_riders_wear_a_club_kit_as_the_list_dresses_it() {
        let mut clubbed = 0;
        let mut total = 0;
        for seed in 0..40 {
            let mut b = Bots::filling(seed, 10, true);
            b.place(me(1000.0), none());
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
        b.place(me(1.0e5), none());
        // Left to ride as they please: no one is let go or rolls in.
        b.fill = None;
        b.bots[0].kind = Kind::Climber;
        b.bots[1].kind = Kind::Steady;
        b.bots[2].kind = Kind::Surgy;
        for x in &mut b.bots {
            x.ftp = 200.0;
        }
        let base = 200.0 * EFFORT;
        // You far off, so no one is let go or rolls in.
        let you = Me::new(1.0e5, 0.0, true);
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
            b.place(me(5000.0), none());
            b.fill = None;
            b.bots[0].kind = Kind::WheelSitter;
            b.bots[0].ftp = 320.0;
            b.bots[0].kg = 60.0;
            // You ride the other way: no shelter from you.
            let you = Me::new(5000.0, 0.0, false);
            let mut lead_d = b.spot(0) + 8.0;
            let mut closest = f64::MAX;
            for k in 0..1200 {
                let ahead = [(lead_d, 8.0, false)];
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
        b.place(me(300.0), none());
        let (cap, gone_cap) = (b.bots.capacity(), b.gone.capacity());
        let mut you = Me::new(300.0, 8.0, true);
        let n = 2000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            b.step(0.016, you, nobody(), none(), |d| (d / 200.0).sin() * 6.0);
            b.drain_gone().for_each(drop);
            you.d += 8.0 * 0.016;
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        assert!(each < 0.05, "{each} ms a frame");
        assert_eq!((b.bots.capacity(), b.gone.capacity()), (cap, gone_cap));
    }
}
