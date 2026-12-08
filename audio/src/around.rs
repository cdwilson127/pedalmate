//! Things the app places in the world: streams, farmyards, cafés, a church,
//! a lawnmower, a dog, the shore, and the cars on the road. Each keeps its
//! voice while it is in the frame and fades when it leaves.

use crate::clips::{Bank, Clip, Play};
use crate::dsp::{Brown, Pink, Reson, Rng, Svf, Wander};
use crate::frame::{Car, Source, SourceKind};
use crate::mix::{Claim, Slots};
use crate::spatial::{hear, len, Listener, Placer};
use crate::synth::{Brook, Motor, Surf};
use crate::world::{Call, World};
use crate::Ctx;

const SOURCES: usize = 12;
const CARS: usize = 6;

/// A source's own sound maker.
enum Maker {
    Water(Brook),
    Shore(Surf),
    Mower(Motor, Wander),
    Cafe(Cafe),
    /// Makes nothing itself: it starts calls (a farmyard, a church, a dog).
    Caller,
}

struct Cafe {
    murmur: Option<Play>,
    talk: [Talker; 4],
    clink: [Reson; 3],
    steam: Svf,
    steam_left: f32,
}

/// One voice in a murmur: breath through a mouth's shape, changing shape
/// at the pace of syllables. Far off and many, it is a café's hubbub.
#[derive(Clone, Copy)]
struct Talker {
    f: [Svf; 2],
    syl: f32,
    env: f32,
    pause: f32,
}

impl Talker {
    fn new(rate: f32) -> Talker {
        Talker {
            f: [Svf::new(600.0, 6.0, rate), Svf::new(1500.0, 8.0, rate)],
            syl: 0.0,
            env: 0.0,
            pause: 0.0,
        }
    }
}

struct SourceVoice {
    kind: SourceKind,
    pos: [f32; 3],
    maker: Maker,
    placer: Placer,
    t: f32,
    next: f32,
    near: bool,
    level: f32,
    wobble: [f32; 2],
}

/// The sources' and cars' voices.
pub struct Around {
    rate: f32,
    slots: Slots,
    voices: Vec<Option<SourceVoice>>,
    car_slots: Slots,
    cars: Vec<CarVoice>,
    /// The wind of a car passing close, in m/s of air at your ears.
    pub buffet: f32,
    pub on: bool,
    pub cars_on: bool,
}

impl Around {
    pub fn new(rate: f32, block_rate: f32) -> Around {
        Around {
            rate,
            slots: Slots::new(SOURCES, 0.6, 1.2, block_rate),
            voices: (0..SOURCES).map(|_| None).collect(),
            car_slots: Slots::new(CARS, 0.1, 0.5, block_rate),
            cars: (0..CARS).map(|_| CarVoice::new(rate)).collect(),
            buffet: 0.0,
            on: true,
            cars_on: true,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn block(
        &mut self,
        c: &Ctx,
        world: &mut World,
        bank: &Bank,
        rng: &mut Rng,
        l: &mut [f32],
        r: &mut [f32],
        send: &mut [f32],
    ) {
        let rate = self.rate;
        let n = l.len();
        let dt = n as f32 / rate;
        let inv = 1.0 / rate;

        // Sources: the nearest few within reach.
        self.slots.begin();
        let mut near: [(f32, usize); SOURCES] = [(f32::INFINITY, usize::MAX); SOURCES];
        if self.on {
            for (i, s) in c.frame.sources.iter().enumerate() {
                let d = len(sub(s.pos, c.ears.pos));
                if d > reach(s.kind) {
                    continue;
                }
                insert(&mut near, (d, i));
            }
        }
        for &(_, i) in near.iter().filter(|x| x.1 != usize::MAX) {
            let s = c.frame.sources[i];
            match self.slots.claim(s.id) {
                Claim::New(k) => self.voices[k] = Some(SourceVoice::new(&s, bank, rng, rate)),
                Claim::Kept(k) => {
                    if let Some(v) = self.voices[k].as_mut() {
                        v.pos = s.pos;
                    }
                }
                Claim::Full => {}
            }
        }
        self.slots.end();
        for k in 0..SOURCES {
            if !self.slots.active(k) {
                self.voices[k] = None;
                continue;
            }
            let presence = self.slots.presence[k];
            if let Some(v) = self.voices[k].as_mut() {
                v.block(c, presence, world, bank, rng, rate, l, r, send);
            }
        }

        // Cars.
        self.car_slots.begin();
        let mut near: [(f32, usize); CARS] = [(f32::INFINITY, usize::MAX); CARS];
        if self.cars_on {
            for (i, car) in c.frame.cars.iter().enumerate() {
                let d = len(sub(car.pos, c.ears.pos));
                if d < 400.0 {
                    insert(&mut near, (d, i));
                }
            }
        }
        let mut buffet = 0.0f32;
        for &(_, i) in near.iter().filter(|x| x.1 != usize::MAX) {
            let car = c.frame.cars[i];
            let k = match self.car_slots.claim(car.id) {
                Claim::New(k) => {
                    self.cars[k].reset(car.id, rng, rate);
                    k
                }
                Claim::Kept(k) => k,
                Claim::Full => continue,
            };
            self.cars[k].car = car;
            // A car passing close pushes a wall of air past you.
            let p = c.ears.local(car.pos);
            let rel = len(sub(car.vel, c.ears.vel));
            if p[1].abs() < 4.0 && p[0].abs() < 4.0 {
                buffet = buffet.max(
                    (rel / 15.0).powi(2)
                        * (1.0 - p[0].abs() / 4.0)
                        * (1.0 - p[1].abs() / 4.0)
                        * 3.0,
                );
            }
        }
        self.buffet = buffet;
        self.car_slots.end();
        for k in 0..CARS {
            if self.car_slots.active(k) {
                let presence = self.car_slots.presence[k];
                self.cars[k].block(&c.ears, presence, rng, inv, rate, l, r, send);
            }
        }
        let _ = dt;
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Keeps the nearest few: a sorted insert into a short fixed list.
fn insert<const N: usize>(list: &mut [(f32, usize); N], item: (f32, usize)) {
    if item.0 >= list[N - 1].0 {
        return;
    }
    let mut i = N - 1;
    while i > 0 && list[i - 1].0 > item.0 {
        list[i] = list[i - 1];
        i -= 1;
    }
    list[i] = item;
}

/// How far off a kind of source can be heard (m).
fn reach(kind: SourceKind) -> f32 {
    match kind {
        SourceKind::Stream | SourceKind::Fountain => 120.0,
        SourceKind::River | SourceKind::Shore => 300.0,
        SourceKind::Waterfall => 500.0,
        SourceKind::Farmyard | SourceKind::Lawnmower | SourceKind::Dog => 250.0,
        SourceKind::Cafe => 120.0,
        SourceKind::Church => 900.0,
    }
}

impl SourceVoice {
    fn new(s: &Source, bank: &Bank, rng: &mut Rng, rate: f32) -> SourceVoice {
        let (maker, level) = match s.kind {
            SourceKind::Stream => (Maker::Water(Brook::stream(rate)), 0.3),
            SourceKind::River => (Maker::Water(Brook::river(rate)), 0.5),
            SourceKind::Waterfall => (Maker::Water(Brook::waterfall(rate)), 0.6),
            SourceKind::Fountain => {
                let mut b = Brook::stream(rate);
                b.mix = [0.25, 0.08, 0.02];
                b.rate = 260.0;
                (Maker::Water(b), 0.12)
            }
            SourceKind::Shore => (Maker::Shore(Surf::new(rate, rng)), 0.35),
            SourceKind::Lawnmower => {
                let mut m = Motor::new([230.0, 820.0, 2300.0], [0.6, 0.5, 0.45, 0.35], rate);
                m.rough = 0.3;
                m.noise = 0.9;
                (Maker::Mower(m, Wander::new(1.2, rate / 64.0)), 0.3)
            }
            SourceKind::Cafe => {
                let murmur = bank.pick(Clip::Cafe, rng).map(|i| {
                    let mut p = Play::new(Clip::Cafe, i, bank, rate, 1.0);
                    p.looped = true;
                    p.pos = rng.f() * bank.get(Clip::Cafe, i).data.len() as f32 * 0.5;
                    p
                });
                let r = |f: f32, t: f32| Reson::new(f, t, rate);
                (
                    Maker::Cafe(Cafe {
                        murmur,
                        talk: [Talker::new(rate); 4],
                        clink: [r(2450.0, 0.03), r(3900.0, 0.02), r(6200.0, 0.012)],
                        steam: Svf::new(4500.0, 0.6, rate),
                        steam_left: 0.0,
                    }),
                    0.22,
                )
            }
            SourceKind::Farmyard | SourceKind::Church | SourceKind::Dog => (Maker::Caller, 1.0),
        };
        SourceVoice {
            kind: s.kind,
            pos: s.pos,
            maker,
            placer: Placer::default(),
            t: 0.0,
            // The church rings soon after it comes in reach; the others
            // start calling at once.
            next: match s.kind {
                SourceKind::Church => rng.range(3.0, 8.0),
                _ => rng.range(0.5, 3.0),
            },
            near: false,
            level,
            wobble: [rng.range(0.0, std::f32::consts::TAU), rng.range(5.0, 9.0)],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        c: &Ctx,
        presence: f32,
        world: &mut World,
        bank: &Bank,
        rng: &mut Rng,
        rate: f32,
        l: &mut [f32],
        r: &mut [f32],
        send: &mut [f32],
    ) {
        let n = l.len();
        let inv = 1.0 / rate;
        let dt = n as f32 * inv;
        self.t += dt;
        let dist = len(sub(self.pos, c.ears.pos));
        let day = c.daylight;

        // Callers start calls in the world's voices.
        let jitter = |rng: &mut Rng, p: [f32; 3], d: f32| {
            [p[0] + rng.range(-d, d), p[1], p[2] + rng.range(-d, d)]
        };
        match self.kind {
            SourceKind::Farmyard if self.t >= self.next => {
                self.next = self.t + rng.range(1.5, 6.0);
                let roll = rng.f();
                let call = if roll < 0.4 {
                    Call::Clip(Clip::Hens)
                } else if roll < 0.5 && day > 0.3 {
                    Call::Clip(Clip::Rooster)
                } else if roll < 0.65 {
                    Call::Clip(Clip::Cow)
                } else if roll < 0.85 {
                    Call::Clip(Clip::Sheep)
                } else {
                    Call::Bark
                };
                let level = match call {
                    Call::Clip(Clip::Hens) => 0.2,
                    Call::Clip(Clip::Rooster) => 0.35,
                    Call::Clip(Clip::Cow) => 0.5,
                    Call::Clip(Clip::Sheep) => 0.3,
                    _ => 0.6,
                };
                let p = jitter(rng, self.pos, 12.0);
                world.call_at(call, [p[0], p[1] - 1.0, p[2]], level * presence, bank, rng);
            }
            SourceKind::Church if self.t >= self.next => {
                // Tolls, then quiet for minutes.
                self.next = self.t + rng.range(180.0, 360.0);
                world.call_at(Call::Church, self.pos, 0.9, bank, rng);
            }
            SourceKind::Dog => {
                // A dog barks at a passing rider.
                let close = dist < 45.0;
                if close && !self.near && rng.chance(0.85) {
                    self.next = self.t + rng.range(0.1, 0.8);
                }
                self.near = close;
                if self.t >= self.next {
                    self.next = self.t
                        + if close {
                            rng.range(1.2, 3.5)
                        } else {
                            rng.range(15.0, 45.0)
                        };
                    let p = jitter(rng, self.pos, 3.0);
                    world.call_at(
                        Call::Bark,
                        [p[0], p[1] - 1.0, p[2]],
                        0.7 * presence,
                        bank,
                        rng,
                    );
                }
            }
            _ => {}
        }
        if matches!(self.maker, Maker::Caller) {
            return;
        }

        // A mower goes up and down its lawn.
        let mut pos = self.pos;
        if let Maker::Mower(..) = self.maker {
            let x = (self.t * std::f32::consts::TAU / 16.0 + self.wobble[0]).sin() * 7.0;
            pos[0] += x;
        }
        let h = hear(&c.ears, pos, [0.0; 3], 10.0);
        self.placer.aim(&h, self.level * presence, n, rate);
        let wet = 0.08 + 0.2 * c.frame.places.town.min(1.0);
        match &mut self.maker {
            Maker::Cafe(cafe) => {
                if cafe.steam_left <= 0.0 && rng.chance(dt / 40.0) {
                    cafe.steam_left = rng.range(2.0, 4.0);
                }
                cafe.steam_left -= dt;
            }
            Maker::Mower(..) => {}
            _ => {}
        }
        let mower_fire = if let Maker::Mower(_, w) = &mut self.maker {
            55.0 * (1.0 + 0.07 * w.tick(rng, dt))
        } else {
            0.0
        };
        for i in 0..n {
            let s = match &mut self.maker {
                Maker::Water(b) => b.tick(rng, inv),
                Maker::Shore(surf) => {
                    if i == 0 {
                        surf.control(dt, rng, rate);
                    }
                    surf.tick(rng)
                }
                Maker::Mower(m, _) => m.tick(mower_fire, rng, inv) * 0.5,
                Maker::Cafe(cafe) => cafe_tick(cafe, bank, rng, inv),
                Maker::Caller => 0.0,
            };
            let (a, b) = self.placer.tick(s);
            l[i] += a;
            r[i] += b;
            send[i] += (a + b) * 0.5 * wet * 4.0;
        }
    }
}

fn cafe_tick(cafe: &mut Cafe, bank: &Bank, rng: &mut Rng, inv: f32) -> f32 {
    let mut s = 0.0;
    match cafe.murmur.as_mut() {
        Some(p) => s += p.tick(bank, 1.0) * 1.2,
        None => {
            // No recording: a murmur of breathy voices.
            for t in cafe.talk.iter_mut() {
                t.syl -= inv;
                if t.syl <= 0.0 {
                    t.syl = rng.range(0.09, 0.22);
                    if t.pause <= 0.0 && rng.chance(0.08) {
                        t.pause = rng.range(0.4, 1.5);
                    }
                    let rate = 1.0 / inv;
                    t.f[0].set(rng.range(350.0, 900.0), 6.0, rate);
                    t.f[1].set(rng.range(1000.0, 2400.0), 8.0, rate);
                }
                t.pause -= inv;
                let target = if t.pause > 0.0 { 0.0 } else { 1.0 };
                t.env += (target - t.env) * 0.002;
                let w = rng.bi();
                let syllable = (std::f32::consts::PI * (t.syl / 0.22).min(1.0)).sin();
                s += (t.f[0].bp(w) + 0.5 * t.f[1].bp(w)) * t.env * syllable * 0.25;
            }
        }
    }
    // Cups and cutlery.
    if rng.f() < 0.9 * inv {
        let a = rng.range(0.05, 0.25);
        cafe.clink[rng.pick(3)].tick(a);
        if rng.chance(0.5) {
            cafe.clink[rng.pick(3)].tick(a * 0.6);
        }
    }
    s += cafe.clink.iter_mut().map(|r| r.tick(0.0)).sum::<f32>();
    if cafe.steam_left > 0.0 {
        s += cafe.steam.hp(rng.bi()) * 0.04 * cafe.steam_left.min(1.0);
    }
    s
}

/// A car: its engine and, above town speeds, mostly its tyres.
struct CarVoice {
    car: Car,
    motor: Motor,
    pink: Pink,
    brown: Brown,
    tyre: Svf,
    rumble: Svf,
    placer: Placer,
    wander: Wander,
    size: f32,
    pitch: f32,
}

impl CarVoice {
    fn new(rate: f32) -> CarVoice {
        CarVoice {
            car: Car {
                id: 0,
                pos: [0.0; 3],
                vel: [0.0; 3],
            },
            motor: Motor::new([160.0, 600.0, 1700.0], [1.0, 0.6, 0.35, 0.2], rate),
            pink: Pink::default(),
            brown: Brown::default(),
            tyre: Svf::new(800.0, 0.6, rate),
            rumble: Svf::new(250.0, 0.7, rate),
            placer: Placer::default(),
            wander: Wander::new(1.5, rate / 64.0),
            size: 1.0,
            pitch: 1.0,
        }
    }

    fn reset(&mut self, id: u32, rng: &mut Rng, rate: f32) {
        // Each car its own: bigger ones lower and louder.
        let mut r = Rng::new(id as u64 ^ rng.u64());
        self.size = r.range(0.8, 1.3);
        self.pitch = r.range(0.85, 1.15) / self.size.sqrt();
        let f = 1.0 / self.size;
        self.motor = Motor::new(
            [150.0 * f, 560.0 * f, 1600.0 * f],
            [1.0, 0.6, 0.35, 0.2],
            rate,
        );
        self.motor.rough = 0.08;
        self.motor.noise = 0.25;
        self.placer.reset();
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        ears: &Listener,
        presence: f32,
        rng: &mut Rng,
        inv: f32,
        rate: f32,
        l: &mut [f32],
        r: &mut [f32],
        send: &mut [f32],
    ) {
        let n = l.len();
        let dt = n as f32 * inv;
        let v = len(self.car.vel);
        let h = hear(ears, self.car.pos, self.car.vel, 5.0);
        self.placer.aim(&h, 0.4 * self.size * presence, n, rate);
        let rpm = (900.0 + 95.0 * v + 150.0 * self.wander.tick(rng, dt)) * self.pitch;
        let fire = rpm / 60.0 * 2.0 * h.doppler;
        let tyre_gain = (v / 15.0).powf(1.8).min(3.0) * 0.5;
        let engine_gain = 0.35;
        self.tyre.set((650.0 + 22.0 * v) * h.doppler, 0.6, rate);
        self.rumble.set(220.0 * h.doppler, 0.7, rate);
        for i in 0..n {
            let w = rng.bi();
            let mut s = self.motor.tick(fire, rng, inv) * engine_gain;
            s += self.tyre.bp(self.pink.tick(w)) * tyre_gain * 2.0;
            s += self.rumble.lp(self.brown.tick(w)) * tyre_gain;
            let (a, b) = self.placer.tick(s);
            l[i] += a;
            r[i] += b;
            send[i] += (a + b) * 0.15;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_nearest() {
        let mut list = [(f32::INFINITY, usize::MAX); 3];
        for (d, i) in [(5.0, 0), (1.0, 1), (9.0, 2), (3.0, 3), (0.5, 4)] {
            insert(&mut list, (d, i));
        }
        assert_eq!(list.map(|x| x.1), [4, 1, 3]);
    }
}
