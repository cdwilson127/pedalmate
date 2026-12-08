//! The riders around you: where each is, eased from the few updates that
//! arrive to a smooth position every frame. Fed by anything that can make
//! an `Update` (the network later; `sim` for the benchmark).

use super::reactions;
use crate::world::{Bike, Figure, Look, REMOTE};
use eframe::egui::Color32;
use std::collections::{BTreeMap, BTreeSet};

/// How far ahead of an update a rider is guessed to be, at most (seconds).
const LOOK_AHEAD: f64 = 2.0;
/// How fast the shown position catches up with the guess (seconds).
const EASE: f64 = 0.8;
/// A rider this far (metres) from where they are guessed to be jumps there.
const SNAP: f64 = 25.0;
/// A rider who has stopped settles on their place within this many metres
/// (even backwards, past where the guess ran on), over `STOP_EASE` seconds.
const STOP_NEAR: f64 = 10.0;
const STOP_EASE: f64 = 0.4;
/// Seconds unheard before a rider is let go.
const LET_GO: f64 = 15.0;
/// Name tags show over this many of the nearest riders (hidden ones never
/// count), full strength within `TAG_FULL` metres of you and gone by
/// `TAG_GONE`; a tag fades in or out over `TAG_FADE` seconds as a rider
/// joins or leaves the nearest few.
pub const TAG_NEAREST: usize = 6;
const TAG_FULL: f64 = 15.0;
const TAG_GONE: f64 = 45.0;
const TAG_FADE: f64 = 0.4;
/// A rider ahead of you gives shelter within this many metres.
pub const PACK_RANGE: f64 = 15.0;
/// A real rider not heard from for this long (seconds) is not one to
/// draft: their place is a guess by then (`LOOK_AHEAD` is 2 s).
const PACK_STALE: f64 = 3.0;
/// A rider ahead gives shelter only while moving faster than this (m/s).
const PACK_MOVING: f64 = 1.0;
/// A reaction's bubble is full strength within `BUBBLE_FULL` metres of you
/// and gone by `BUBBLE_GONE`: further out than a name tag, as a wave is
/// worth seeing from a little way off.
const BUBBLE_FULL: f64 = 30.0;
const BUBBLE_GONE: f64 = 120.0;

/// The `n` candidates `(id, metres from you)` nearest to you, either side,
/// nearest first (ties by id). Sorts `cands` in place.
fn nearest(cands: &mut [(u32, f64)], n: usize) -> &[(u32, f64)] {
    cands.sort_unstable_by(|a, b| a.1.abs().total_cmp(&b.1.abs()).then(a.0.cmp(&b.0)));
    &cands[..n.min(cands.len())]
}

/// How much of a tag shows at `gap` metres from you: all of it up to
/// `TAG_FULL`, none from `TAG_GONE`, a straight line between.
fn distance_alpha(gap: f64) -> f32 {
    ((TAG_GONE - gap.abs()) / (TAG_GONE - TAG_FULL)).clamp(0.0, 1.0) as f32
}

/// How much of a reaction's bubble shows at `gap` metres from you.
fn bubble_alpha(gap: f64) -> f32 {
    ((BUBBLE_GONE - gap.abs()) / (BUBBLE_GONE - BUBBLE_FULL)).clamp(0.0, 1.0) as f32
}

/// One step of a tag fading in (`on`) or out, `dt` seconds.
fn fade_step(now: f32, on: bool, dt: f64) -> f32 {
    let by = (dt / TAG_FADE) as f32;
    if on {
        (now + by).min(1.0)
    } else {
        (now - by).max(0.0)
    }
}

/// The rider you are drafting: the nearest ahead going your way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pack {
    pub id: u32,
    /// Metres ahead of you along the road.
    pub gap: f64,
    /// Their line across the road, for tucking in behind them.
    pub lateral: f64,
}

/// What one message says about a rider.
#[derive(Debug, Clone, Copy)]
pub struct Update {
    pub id: u32,
    /// Metres along the route (unrolled where the route is a loop, so a
    /// lap further on is further on).
    pub d: f64,
    /// Metres right of the road's centre line.
    pub lateral: f64,
    /// Riding towards the start of your route (the other way from you
    /// when you ride forward): their `d` goes down.
    pub back: bool,
    /// Metres per second.
    pub speed: f64,
    pub power: f32,
    pub cadence: f32,
    pub paused: bool,
    /// Held together with the group (stay-together rides): not a wheel to
    /// sit on.
    pub held: bool,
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
    /// Their jersey design and wheels.
    pub look: Look,
    /// The club on their kit, as sent (0 none; may be one this app does not
    /// know: the colours are then as sent).
    pub club: u16,
    /// They are riding a workout now (the kit's flag).
    pub workout: bool,
}

/// One rider as the riders list shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: u32,
    pub name: String,
    pub d: f64,
    /// Riding towards the start of your route.
    pub back: bool,
    pub power: f32,
    pub jersey: Option<[u8; 3]>,
    /// The club on their kit, as sent (0 none).
    pub club: u16,
    /// Riding a workout now (they sent the flag).
    pub workout: bool,
    /// Hidden from the road by the rider (this ride only).
    pub hidden: bool,
    /// A virtual rider, made on this PC.
    pub virt: bool,
    /// What they just said (a reaction's label, for 5 s), unless reactions
    /// are off or the rider is hidden.
    pub reaction: Option<&'static str>,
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
    /// How far in the tag has faded (0 to 1) for being among the nearest.
    tag_fade: f32,
    /// A virtual rider (`bots`): made here, shown where they are, never
    /// let go for being quiet.
    virt: bool,
    /// Their last reaction (its kind) and when it came (the store's clock).
    reaction: Option<(u8, f64)>,
    /// How far in the reaction's bubble has faded (0 to 1).
    bubble_fade: f32,
    /// For the dev gap log: how the shown place has moved since it was read.
    motion: Motion,
}

/// One line of the dev gap log: see `Riders::take_gaps`.
#[derive(Debug, Clone, Copy)]
pub struct GapRow {
    pub id: u32,
    pub gap: f64,
    pub age_ms: f64,
    pub backs: u32,
    pub jump: f64,
    pub raw: f64,
}

/// Frames in which the shown place went backwards, the worst one-frame
/// step beyond the rider's own speed, and the worst step of all (metres).
#[derive(Debug, Clone, Copy, Default)]
struct Motion {
    backs: u32,
    excess: f64,
    raw: f64,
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

    /// Whether the guess is still running ahead of the last update (it
    /// stops `LOOK_AHEAD` seconds after it).
    fn running(&self, now: f64) -> bool {
        !self.last.paused && self.age + now - self.arrived < LOOK_AHEAD
    }

    /// Where the rider is guessed to be now.
    fn guess(&self, now: f64) -> f64 {
        if self.last.paused {
            self.last.d
        } else {
            let t = (self.age + now - self.arrived).clamp(0.0, LOOK_AHEAD);
            let way = if self.last.back { -1.0 } else { 1.0 };
            self.last.d + way * self.last.speed * t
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
    /// Where you are along the road, for the tags (`set_me`).
    me_d: f64,
    /// Scratch for choosing the nearest riders, kept to avoid allocating.
    near: Vec<(u32, f64)>,
    /// "Show reactions" is off: no bubbles, no list lines.
    reactions_off: bool,
}

impl Riders {
    pub fn set_lap(&mut self, lap: Option<f64>) {
        self.lap = lap;
    }

    /// Where you are along the road (metres), which tags are judged from.
    pub fn set_me(&mut self, d: f64) {
        self.me_d = d;
    }

    pub fn set_round_trip(&mut self, ms: f32) {
        self.half_rtt = ms as f64 / 2000.0;
    }

    pub fn len(&self) -> usize {
        self.riders.len()
    }

    /// Where each real rider who rides forward is (metres along the road,
    /// as shown): the ones the virtual riders, who ride forward, can
    /// shelter behind. Someone coming the other way gives no shelter.
    pub fn human_spots(&self) -> impl Iterator<Item = f64> + Clone + '_ {
        self.riders
            .values()
            .filter(|r| !r.virt && !r.last.back)
            .map(|r| r.shown_d)
    }

    /// Where, how fast and which way (towards the start of the route or
    /// not) each real rider is: what a virtual rider that sits on a wheel
    /// needs.
    pub fn human_motion(&self) -> impl Iterator<Item = (f64, f64, bool)> + Clone + '_ {
        self.riders
            .values()
            .filter(|r| !r.virt)
            .map(|r| (r.shown_d, r.last.speed, r.last.back))
    }

    /// Where every real rider is, either way they ride (hidden ones too):
    /// who the virtual riders make room for.
    pub fn real_spots(&self) -> impl Iterator<Item = f64> + Clone + '_ {
        self.riders.values().filter(|r| !r.virt).map(|r| r.shown_d)
    }

    /// Whether a real rider (not a virtual one) is within `range` metres of
    /// `me_d` along the road. On a loop (`lap` is its length) the gap is
    /// folded by the lap, so riders either side of the start line, or a lap
    /// apart, are near (as `group::unroll` places them).
    pub fn real_within(&self, me_d: f64, range: f64, lap: Option<f64>) -> bool {
        self.real_spots().any(|d| {
            let gap = match lap {
                Some(lap) if lap > 0.0 => {
                    let g = (d - me_d).rem_euclid(lap);
                    g.min(lap - g)
                }
                _ => (d - me_d).abs(),
            };
            gap <= range
        })
    }

    /// Real people only, for the riders list's counts and for choosing
    /// who to start beside.
    pub fn people(&self) -> Vec<Listed> {
        let mut all = self.listing();
        all.retain(|l| !l.virt);
        all
    }

    /// Put a virtual rider on the road, or move the one there. Virtual
    /// riders are shown exactly where they are told.
    pub fn apply_virtual(&mut self, u: Update, dress: Dress, name: &str) {
        match self.riders.get_mut(&u.id) {
            Some(r) => {
                r.last = u;
                r.arrived = self.now;
                r.dress = dress;
            }
            None => {
                self.riders.insert(
                    u.id,
                    Rider {
                        dress,
                        last: u,
                        arrived: self.now,
                        age: 0.0,
                        shown_d: u.d,
                        shown_lateral: u.lateral,
                        crank: 0.0,
                        name: name.to_string(),
                        tag_fade: 0.0,
                        virt: true,
                        reaction: None,
                        bubble_fade: 0.0,
                        motion: Default::default(),
                    },
                );
            }
        }
    }

    /// The virtual riders leave: this ride is over, or they were not wanted.
    pub fn clear_virtual(&mut self) {
        self.riders.retain(|_, r| !r.virt);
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

    /// Whether the rider is here.
    pub fn contains(&self, id: u32) -> bool {
        self.riders.contains_key(&id)
    }

    /// "Show reactions": off, nobody's reactions show (bubbles, list lines).
    pub fn set_reactions_shown(&mut self, shown: bool) {
        self.reactions_off = !shown;
    }

    /// A rider says something. It shows (a bubble for 3 s, their row for
    /// 5 s) and this returns true, unless the kind is one this version
    /// doesn't know, the rider isn't here, you hid them, or reactions are
    /// off.
    pub fn react(&mut self, id: u32, kind: u8) -> bool {
        if self.reactions_off || self.hidden.contains(&id) || !reactions::known(kind) {
            return false;
        }
        let now = self.now;
        match self.riders.get_mut(&id) {
            Some(r) => {
                r.reaction = Some((kind, now));
                true
            }
            None => false,
        }
    }

    /// The real rider nearest in front of you within 20 m riding your way
    /// (for "Thanks for the pull"). Virtual riders are not on the relay.
    pub fn nearest_ahead(&self, me_d: f64, me_back: bool) -> Option<u32> {
        reactions::nearest_ahead(
            me_d,
            me_back,
            self.riders
                .iter()
                .filter(|(_, r)| !r.virt)
                .map(|(&id, r)| (id, r.shown_d, r.last.back)),
        )
    }

    /// The rider to draft behind: the nearest ahead of you (the way you
    /// ride) within `PACK_RANGE`, going your way. Virtual riders count
    /// (they are here, so their place is exact); real ones only while
    /// fresh, not paused or held together; hidden ones never. One pass over
    /// the riders, no allocation.
    pub fn pack_ahead(&self, me_d: f64, me_back: bool) -> Option<Pack> {
        let way = if me_back { -1.0 } else { 1.0 };
        let mut best: Option<Pack> = None;
        for (&id, r) in &self.riders {
            if r.last.back != me_back || r.last.paused || r.last.speed <= PACK_MOVING {
                continue;
            }
            let gap = way * (r.shown_d - me_d);
            if gap <= 0.0 || gap > PACK_RANGE || best.is_some_and(|b| gap >= b.gap) {
                continue;
            }
            if !r.virt && (r.last.held || self.now - r.arrived > PACK_STALE) {
                continue;
            }
            if self.hidden.contains(&id) {
                continue;
            }
            best = Some(Pack {
                id,
                gap,
                lateral: r.shown_lateral,
            });
        }
        best
    }

    /// For the dev gap log: each real rider's id, metres ahead of you
    /// (negative behind) as shown, milliseconds since their last update,
    /// and how their shown place moved since the last call (`Motion`).
    pub fn take_gaps(&mut self) -> Vec<GapRow> {
        let (now, me) = (self.now, self.me_d);
        self.riders
            .iter_mut()
            .filter(|(_, r)| !r.virt)
            .map(|(&id, r)| {
                let m = std::mem::take(&mut r.motion);
                GapRow {
                    id,
                    gap: r.shown_d - me,
                    age_ms: (now - r.arrived) * 1000.0,
                    backs: m.backs,
                    jump: m.excess,
                    raw: m.raw,
                }
            })
            .collect()
    }

    /// Change how a rider looks (their kit changed on the way).
    pub fn set_dress(&mut self, id: u32, dress: Dress) {
        if let Some(r) = self.riders.get_mut(&id) {
            r.dress = dress;
        }
    }

    /// Everyone gone: the connection was lost, or a new one starts.
    /// Virtual riders stay: they never came from the connection.
    pub fn clear(&mut self) {
        self.riders.retain(|_, r| r.virt);
        let riders = &self.riders;
        self.hidden.retain(|id| riders.contains_key(id));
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
                back: r.last.back,
                power: r.last.power,
                jersey: r.dress.jersey,
                club: r.dress.club,
                workout: r.dress.workout,
                hidden: self.hidden.contains(&id),
                virt: r.virt,
                reaction: self.listed_reaction(id, r),
            })
            .collect()
    }

    /// What a rider's row says for their last reaction, while it is fresh.
    fn listed_reaction(&self, id: u32, r: &Rider) -> Option<&'static str> {
        if self.reactions_off || self.hidden.contains(&id) {
            return None;
        }
        r.reaction
            .filter(|&(_, at)| self.now - at < reactions::LIST_SECS)
            .and_then(|(kind, _)| reactions::label(kind))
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
                        tag_fade: 0.0,
                        virt: false,
                        reaction: None,
                        bubble_fade: 0.0,
                        motion: Default::default(),
                    },
                );
            }
        }
    }

    /// Move on `dt` seconds: ease everyone to where they are guessed to be,
    /// turn their cranks, let go of those not heard from and fade name tags.
    pub fn step(&mut self, dt: f64) {
        self.now += dt;
        let now = self.now;
        self.riders
            .retain(|_, r| r.virt || now - r.arrived <= LET_GO);
        self.hidden.retain(|id| self.riders.contains_key(id));
        self.near.clear();
        for (&id, r) in &self.riders {
            if !self.hidden.contains(&id) {
                self.near.push((id, r.shown_d - self.me_d));
            }
        }
        let near = nearest(&mut self.near, TAG_NEAREST);
        for (&id, r) in self.riders.iter_mut() {
            let on = near.iter().any(|n| n.0 == id);
            r.tag_fade = fade_step(r.tag_fade, on, dt);
            let saying = r
                .reaction
                .is_some_and(|(_, at)| now - at < reactions::BUBBLE_SECS);
            r.bubble_fade = fade_step(r.bubble_fade, saying, dt);
        }
        let k = 1.0 - (-dt / EASE).exp();
        for r in self.riders.values_mut() {
            let guess = r.guess(now);
            let before = r.shown_d;
            let gap = guess - r.shown_d;
            if r.virt {
                r.shown_d = r.last.d;
                r.shown_lateral = r.last.lateral;
            } else if gap.abs() > SNAP {
                r.shown_d = guess;
            } else {
                // Move as far as the guess moved this frame and ease only
                // what is left of the gap: easing alone trails a moving
                // rider by their speed times `EASE`, metres behind where
                // they are. (The gap is measured after the guess moved, so
                // its own advance is taken out of it.)
                let running = r.running(now);
                if !running && gap.abs() < STOP_NEAR {
                    // Paused, finished or gone quiet, and close: settle on
                    // the guess, backwards if the rider ran on past it.
                    r.shown_d += gap * (1.0 - (-dt / STOP_EASE).exp());
                } else {
                    let advance = if running {
                        r.guess(now) - r.guess(now - dt)
                    } else {
                        0.0
                    };
                    // Never backwards: a rider who slows is eased to a stop.
                    let step = advance + (gap - advance) * k;
                    r.shown_d += if r.last.back {
                        step.min(0.0)
                    } else {
                        step.max(0.0)
                    };
                }
            }
            if !r.virt {
                r.shown_lateral += (r.last.lateral - r.shown_lateral) * k;
                let way = if r.last.back { -1.0 } else { 1.0 };
                let moved = r.shown_d - before;
                let own = if r.last.paused {
                    0.0
                } else {
                    way * r.last.speed * dt
                };
                r.motion.backs += (moved * way < 0.0) as u32;
                // A frame that took over 50 ms (a stall) is no measure of
                // how the motion looks.
                if dt <= 0.05 {
                    r.motion.excess = r.motion.excess.max((moved - own).abs());
                    r.motion.raw = r.motion.raw.max(moved.abs());
                }
            }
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
                let alpha = r.tag_fade * distance_alpha(r.shown_d - self.me_d);
                let shown = names && alpha > 0.004;
                let jersey = r
                    .dress
                    .jersey
                    .map_or(like.jersey, |c| Color32::from_rgb(c[0], c[1], c[2]));
                Figure {
                    key: REMOTE + id,
                    d: r.shown_d,
                    back: r.last.back,
                    lateral: r.shown_lateral,
                    crank: r.crank,
                    speed: if r.last.paused { 0.0 } else { r.last.speed },
                    effort: r.last.power / ftp.max(1.0),
                    pedalling: !r.last.paused,
                    jersey,
                    kit: r.dress.kit.or(like.kit),
                    paint: r.dress.paint.or(like.paint),
                    bike: r.dress.bike.or(like.bike),
                    look: r.dress.look,
                    workout: r.dress.workout,
                    bubble: self.bubble_of(id, r),
                    tag: shown.then(|| {
                        if r.virt {
                            format!("{} (virtual)", r.display_name(id))
                        } else {
                            r.display_name(id)
                        }
                    }),
                    tag_alpha: shown.then_some(alpha),
                }
            })
            .collect()
    }

    /// The reaction over a rider: its label and how strongly it shows
    /// (fading in and out, and with distance from you).
    fn bubble_of(&self, id: u32, r: &Rider) -> Option<(&'static str, f32)> {
        if self.reactions_off || self.hidden.contains(&id) {
            return None;
        }
        let alpha = r.bubble_fade * bubble_alpha(r.shown_d - self.me_d);
        let (kind, _) = r.reaction?;
        (alpha > 0.004).then_some(())?;
        Some((reactions::label(kind)?, alpha))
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
            back: false,
            lateral: 0.0,
            speed,
            power: 200.0,
            cadence: 90.0,
            paused: false,
            held: false,
            age_ms: 0.0,
        }
    }

    fn run(r: &mut Riders, secs: f64) {
        for _ in 0..(secs * 60.0) as usize {
            r.step(1.0 / 60.0);
        }
    }

    #[test]
    fn a_rider_going_steadily_is_shown_where_they_are() {
        // 10 m/s, an update every half second, no delay: the shown place
        // keeps up with the real one instead of trailing it by metres.
        let mut r = Riders::default();
        let (mut worst, mut t) = (0.0f64, 0.0f64);
        for frame in 0..(20 * 60) {
            if frame % 30 == 0 {
                r.apply(update(1, 100.0 + 10.0 * t, 10.0), Dress::default());
            }
            r.step(1.0 / 60.0);
            t += 1.0 / 60.0;
            if t > 5.0 {
                worst = worst.max((r.shown(1) - (100.0 + 10.0 * t)).abs());
            }
        }
        assert!(worst < 0.5, "{worst} m behind");
    }

    fn pack_of(r: &Riders, me: f64) -> Option<(u32, f64)> {
        r.pack_ahead(me, false).map(|p| (p.id, p.gap))
    }

    #[test]
    fn the_pack_is_the_nearest_rider_ahead_going_your_way() {
        let mut r = Riders::default();
        assert_eq!(pack_of(&r, 100.0), None);
        r.apply(update(1, 112.0, 8.0), Dress::default());
        r.apply(update(2, 104.0, 8.0), Dress::default());
        r.apply(update(3, 90.0, 8.0), Dress::default());
        assert_eq!(pack_of(&r, 100.0), Some((2, 4.0)));
        // Level with you or behind is nobody; 15 m is the edge.
        assert_eq!(pack_of(&r, 104.0), Some((1, 8.0)));
        assert_eq!(pack_of(&r, 112.0), None);
        let mut edge = Riders::default();
        edge.apply(update(1, 115.0, 8.0), Dress::default());
        assert_eq!(pack_of(&edge, 100.0), Some((1, 15.0)));
        let mut past = Riders::default();
        past.apply(update(1, 115.5, 8.0), Dress::default());
        assert_eq!(pack_of(&past, 100.0), None);
    }

    #[test]
    fn the_pack_is_never_oncoming_hidden_stale_paused_or_held() {
        let mut r = Riders::default();
        let mut oncoming = update(1, 105.0, 5.0);
        oncoming.back = true;
        let mut held = update(3, 106.0, 8.0);
        held.held = true;
        let mut paused = update(4, 107.0, 8.0);
        paused.paused = true;
        for u in [oncoming, update(2, 108.0, 2.0), held, paused] {
            r.apply(u, Dress::default());
        }
        // Only the plain rider; the others are skipped.
        assert_eq!(pack_of(&r, 100.0), Some((2, 8.0)));
        r.hide(2);
        assert_eq!(pack_of(&r, 100.0), None);
        r.show(2);
        assert_eq!(pack_of(&r, 100.0), Some((2, 8.0)));
        // Not heard from for a while: their place is a guess.
        run(&mut r, 2.5);
        assert!(pack_of(&r, 100.0).is_some());
        run(&mut r, 1.0);
        assert_eq!(pack_of(&r, 100.0), None);
        // Riding back, you shelter behind riders going back, lower down.
        let mut back = Riders::default();
        let mut u = update(7, 95.0, 8.0);
        u.back = true;
        back.apply(u, Dress::default());
        assert_eq!(back.pack_ahead(100.0, true).map(|p| p.gap), Some(5.0));
        assert_eq!(back.pack_ahead(100.0, false), None);
    }

    #[test]
    fn a_virtual_rider_ahead_is_the_pack_and_is_never_stale() {
        let mut r = Riders::default();
        r.apply_virtual(update(900, 103.0, 8.0), Dress::default(), "Bot");
        assert_eq!(pack_of(&r, 100.0), Some((900, 3.0)));
        run(&mut r, 6.0);
        assert_eq!(pack_of(&r, 100.0), Some((900, 3.0)));
        r.hide(900);
        assert_eq!(pack_of(&r, 100.0), None);
    }

    #[test]
    fn finding_the_pack_among_100_riders_is_cheap() {
        let mut r = Riders::default();
        for i in 0..100u32 {
            r.apply(update(i, 50.0 + i as f64 * 1.3, 8.0), Dress::default());
        }
        run(&mut r, 1.0);
        let t = std::time::Instant::now();
        let mut found = 0;
        for i in 0..20_000 {
            found += r.pack_ahead(60.0 + (i % 50) as f64, false).is_some() as u32;
        }
        let each = t.elapsed().as_secs_f64() / 20_000.0 * 1000.0;
        println!("pack scan, 100 riders: {each:.5} ms");
        assert!(found > 0);
        assert!(each < 0.02, "{each} ms");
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
    fn a_rider_who_stops_is_shown_where_they_stopped() {
        // 10 m/s, then paused at 200 m: the guess had run on, the shown
        // rider settles on the real stop within 2 s, backwards if need be.
        let mut r = Riders::default();
        let mut t = 0.0;
        for frame in 0..(10 * 60) {
            if frame % 30 == 0 {
                r.apply(update(1, 100.0 + 10.0 * t, 10.0), Dress::default());
            }
            r.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        let stop = 100.0 + 10.0 * t + 3.0;
        let mut u = update(1, stop, 0.0);
        u.paused = true;
        r.apply(u, Dress::default());
        run(&mut r, 2.0);
        assert!((r.shown(1) - stop).abs() < 0.3, "{} vs {stop}", r.shown(1));
        // A pause update that arrives behind where the rider was shown.
        let mut r = Riders::default();
        r.apply(update(2, 100.0, 10.0), Dress::default());
        run(&mut r, 1.5);
        let mut u = update(2, 108.0, 0.0);
        u.paused = true;
        r.apply(u, Dress::default());
        run(&mut r, 2.0);
        assert!((r.shown(2) - 108.0).abs() < 0.3, "{}", r.shown(2));
    }

    #[test]
    fn a_stalled_frame_does_not_count_the_ride_twice() {
        for dt in [0.5, 1.0] {
            let mut r = Riders::default();
            let mut t = 0.0;
            let mut worst = 0.0f64;
            for i in 0..40 {
                r.apply(update(1, 100.0 + 10.0 * t, 10.0), Dress::default());
                r.step(dt);
                t += dt;
                if i > 3 {
                    worst = worst.max((r.shown(1) - (100.0 + 10.0 * t)).abs());
                }
            }
            assert!(worst < 0.5, "dt {dt}: {worst} m off");
        }
    }

    #[test]
    fn a_stopped_rider_gives_no_shelter() {
        let mut r = Riders::default();
        r.apply(update(1, 105.0, 0.0), Dress::default());
        assert_eq!(pack_of(&r, 100.0), None);
        r.apply(update(1, 105.0, 0.9), Dress::default());
        assert_eq!(pack_of(&r, 100.0), None);
        r.apply(update(1, 105.0, 1.5), Dress::default());
        assert_eq!(pack_of(&r, 100.0), Some((1, 5.0)));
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

    #[test]
    fn near_is_folded_by_the_lap_on_a_loop() {
        let lap = Some(10_000.0);
        let mut r = Riders::default();
        r.apply(update(1, 9_950.0, 10.0), Dress::default());
        // Me just past the start line: 100 m away across the seam.
        assert!(r.real_within(50.0, 200.0, lap));
        assert!(!r.real_within(500.0, 200.0, lap));
        // A lap ahead is the same place.
        assert!(r.real_within(50.0 + 20_000.0, 200.0, lap));
        // Not a loop: the raw gap.
        assert!(!r.real_within(50.0, 200.0, None));
        assert!(r.real_within(9_800.0, 200.0, None));
        // Virtual riders never count.
        let mut v = Riders::default();
        v.apply_virtual(update(2, 100.0, 5.0), Dress::default(), "Bot");
        assert!(!v.real_within(100.0, 200.0, lap));
    }

    fn like() -> Figure {
        Figure {
            key: 0,
            d: 0.0,
            back: false,
            lateral: 0.0,
            crank: 0.0,
            speed: 0.0,
            effort: 0.0,
            pedalling: true,
            jersey: Color32::from_rgb(1, 2, 3),
            kit: Some([[9; 3]; 4]),
            paint: None,
            bike: None,
            look: Look::default(),
            tag: None,
            tag_alpha: None,
            bubble: None,
            workout: false,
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
        run(&mut r, 1.0);
        let on = r.figures(200.0, &like(), true);
        assert_eq!(on[0].tag.as_deref(), Some("Name 1"));
        assert_eq!(on[1].tag.as_deref(), Some("Rider 3"));
        assert_eq!(on[0].tag_alpha, Some(1.0));
        assert!(r
            .figures(200.0, &like(), false)
            .iter()
            .all(|f| f.tag.is_none()));
    }

    #[test]
    fn the_nearest_are_chosen_either_side_nearest_first() {
        let mut c = vec![(1, 30.0), (2, -5.0), (3, 12.0), (4, -12.0), (5, 100.0)];
        let n = nearest(&mut c, 3);
        assert_eq!(n, [(2, -5.0), (3, 12.0), (4, -12.0)]);
        // Fewer than asked for: all of them. None: none.
        let mut few = vec![(9, 4.0), (8, -1.0)];
        assert_eq!(nearest(&mut few, 6).len(), 2);
        assert!(nearest(&mut [], 6).is_empty());
    }

    #[test]
    fn a_tag_is_full_near_gone_far_and_between_in_the_middle() {
        assert_eq!(distance_alpha(0.0), 1.0);
        assert_eq!(distance_alpha(-15.0), 1.0);
        assert!((distance_alpha(30.0) - 0.5).abs() < 1e-6);
        assert!((distance_alpha(-30.0) - 0.5).abs() < 1e-6);
        assert_eq!(distance_alpha(45.0), 0.0);
        assert_eq!(distance_alpha(500.0), 0.0);
    }

    #[test]
    fn a_tag_fades_in_and_out_over_0_4_s() {
        let mut a = 0.0;
        a = fade_step(a, true, 0.1);
        assert!((a - 0.25).abs() < 1e-6);
        a = fade_step(a, true, 0.1);
        assert!((a - 0.5).abs() < 1e-6);
        assert_eq!(fade_step(a, true, 1.0), 1.0);
        assert!((fade_step(1.0, false, 0.1) - 0.75).abs() < 1e-6);
        assert_eq!(fade_step(0.1, false, 1.0), 0.0);
    }

    #[test]
    fn only_the_nearest_six_show_names_and_hidden_ones_do_not_count() {
        let mut r = Riders::default();
        for id in 0..10 {
            r.apply(update(id, id as f64 * 2.0, 0.0), Dress::default());
        }
        r.hide(0);
        run(&mut r, 1.0);
        let tagged: Vec<u32> = r
            .figures(200.0, &like(), true)
            .iter()
            .filter(|f| f.tag.is_some())
            .map(|f| f.key - REMOTE)
            .collect();
        assert_eq!(tagged, [1, 2, 3, 4, 5, 6]);
        // Nobody's tag is shown past the fade edge.
        r.set_me(-100.0);
        run(&mut r, 1.0);
        assert!(r
            .figures(200.0, &like(), true)
            .iter()
            .all(|f| f.tag.is_none()));
    }

    fn virtual_one(r: &mut Riders, id: u32, d: f64) {
        let mut u = update(id, d, 5.0);
        u.paused = false;
        r.apply_virtual(u, Dress::default(), "Nova");
    }

    #[test]
    fn a_virtual_rider_is_listed_tagged_and_never_let_go() {
        let mut r = Riders::default();
        r.apply(update(1, 10.0, 0.0), Dress::default());
        virtual_one(&mut r, 1_000_000, 4.0);
        run(&mut r, 1.0);
        let l = r.listing();
        assert!(!l.iter().find(|x| x.id == 1).unwrap().virt);
        assert!(l.iter().find(|x| x.id == 1_000_000).unwrap().virt);
        assert_eq!(r.people().len(), 1);
        assert_eq!(r.human_spots().count(), 1);
        let f = r.figures(200.0, &like(), true);
        let tag = f.iter().find(|f| f.key == REMOTE + 1_000_000).unwrap();
        assert_eq!(tag.tag.as_deref(), Some("Nova (virtual)"));
        // Shown exactly where told, and quiet for a minute is no matter.
        assert_eq!(tag.d, 4.0);
        run(&mut r, 60.0);
        assert_eq!(r.len(), 1, "the real rider went quiet, the virtual not");
        assert!(r.listing()[0].virt);
    }

    #[test]
    fn hiding_applies_to_virtual_riders_and_a_new_connection_keeps_them() {
        let mut r = Riders::default();
        virtual_one(&mut r, 1_000_000, 4.0);
        virtual_one(&mut r, 1_000_001, 6.0);
        r.apply(update(1, 10.0, 0.0), Dress::default());
        r.hide(1_000_000);
        run(&mut r, 1.0);
        let keys: Vec<u32> = r
            .figures(200.0, &like(), true)
            .iter()
            .map(|f| f.key - REMOTE)
            .collect();
        assert_eq!(keys, [1, 1_000_001]);
        // The connection starting again clears real riders only.
        r.clear();
        assert_eq!(r.len(), 2);
        assert!(r.is_hidden(1_000_000));
        r.clear_virtual();
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn a_tag_that_joins_the_nearest_fades_in_instead_of_popping() {
        let mut r = Riders::default();
        named(&mut r, &[1]);
        r.step(0.1);
        let a = r.figures(200.0, &like(), true)[0].tag_alpha;
        assert!(matches!(a, Some(v) if (v - 0.25).abs() < 1e-6), "{a:?}");
        run(&mut r, 1.0);
        assert_eq!(r.figures(200.0, &like(), true)[0].tag_alpha, Some(1.0));
    }

    fn near_me(r: &mut Riders, id: u32, d: f64) {
        r.apply(update(id, d, 0.0), Dress::default());
        r.set_me(0.0);
    }

    fn bubble(r: &Riders, id: u32) -> Option<(&'static str, f32)> {
        r.figures(200.0, &like(), true)
            .into_iter()
            .find(|f| f.key == REMOTE + id)
            .and_then(|f| f.bubble)
    }

    fn line(r: &Riders, id: u32) -> Option<&'static str> {
        r.listing().into_iter().find(|l| l.id == id)?.reaction
    }

    #[test]
    fn a_bubble_fades_in_shows_for_three_seconds_and_fades_out() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 10.0);
        assert!(r.react(1, 3));
        assert_eq!(bubble(&r, 1), None, "not before the first step");
        run(&mut r, 0.1);
        let (words, early) = bubble(&r, 1).unwrap();
        assert_eq!(words, "Thanks for the pull");
        assert!(early > 0.0 && early < 0.5, "fading in: {early}");
        run(&mut r, 0.6);
        assert!((bubble(&r, 1).unwrap().1 - 1.0).abs() < 1e-6);
        // Still there just before 3 s, gone a moment after the fade.
        run(&mut r, 1.9);
        assert!(bubble(&r, 1).is_some());
        run(&mut r, 0.8);
        assert_eq!(bubble(&r, 1), None);
    }

    #[test]
    fn the_riders_row_keeps_the_words_for_five_seconds() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 10.0);
        assert_eq!(line(&r, 1), None);
        r.react(1, 1);
        run(&mut r, 4.8);
        assert_eq!(line(&r, 1), Some("Wave"));
        run(&mut r, 0.4);
        assert_eq!(line(&r, 1), None);
        // A newer one replaces it, and starts the clock again.
        r.react(1, 8);
        assert_eq!(line(&r, 1), Some("See you"));
    }

    #[test]
    fn a_kind_this_version_does_not_know_or_a_rider_not_here_shows_nothing() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 10.0);
        for kind in [0u8, 9, 63, 255] {
            assert!(!r.react(1, kind), "kind {kind}");
        }
        assert!(!r.react(2, 1), "nobody with that slot");
        run(&mut r, 0.5);
        assert_eq!((bubble(&r, 1), line(&r, 1)), (None, None));
    }

    #[test]
    fn a_hidden_rider_is_muted_and_so_is_everyone_when_reactions_are_off() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 10.0);
        near_me(&mut r, 2, 12.0);
        r.hide(1);
        assert!(!r.react(1, 1), "hidden: nothing to show");
        assert!(r.react(2, 1));
        run(&mut r, 1.0);
        assert!(bubble(&r, 2).is_some() && line(&r, 2).is_some());
        // Hiding them afterwards hides what they said.
        r.hide(2);
        assert_eq!((bubble(&r, 2), line(&r, 2)), (None, None));
        r.show(2);
        assert!(bubble(&r, 2).is_some());
        // Off hides everything showing and refuses new ones.
        r.set_reactions_shown(false);
        assert_eq!((bubble(&r, 2), line(&r, 2)), (None, None));
        assert!(!r.react(2, 2));
        r.set_reactions_shown(true);
        assert!(r.react(2, 2));
        // Unhidden after a mute: what was said while muted never shows.
        r.show(1);
        assert_eq!(line(&r, 1), None);
    }

    #[test]
    fn a_bubble_is_gone_by_a_hundred_and_twenty_metres() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 10.0);
        near_me(&mut r, 2, 70.0);
        near_me(&mut r, 3, 130.0);
        for id in [1, 2, 3] {
            r.react(id, 1);
        }
        run(&mut r, 1.0);
        let near = bubble(&r, 1).unwrap().1;
        let far = bubble(&r, 2).unwrap().1;
        assert!(near > far && far > 0.0, "{near} {far}");
        assert_eq!(bubble(&r, 3), None);
    }

    #[test]
    fn thanks_looks_for_real_riders_ahead_and_going_your_way() {
        let mut r = Riders::default();
        near_me(&mut r, 1, 8.0);
        r.apply_virtual(update(2, 5.0, 0.0), Dress::default(), "Bot");
        let mut oncoming = update(3, 3.0, 0.0);
        oncoming.back = true;
        r.apply(oncoming, Dress::default());
        assert_eq!(r.nearest_ahead(0.0, false), Some(1));
        assert!(r.contains(2) && r.contains(3) && !r.contains(4));
        r.remove(1);
        assert_eq!(r.nearest_ahead(0.0, false), None);
        assert_eq!(r.nearest_ahead(10.0, true), Some(3));
    }
}
