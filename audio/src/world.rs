//! The places you ride through. Each kind of place has a bed (what never
//! stops: the air, insects, surf, the town's hum) and calls (birds, cows,
//! a dog, a bell) placed at real spots around you. A call stays where it
//! was made while you ride on, so a cow lowing ahead drifts past you and
//! falls behind: nothing loops, and the world moves as you do.

use crate::clips::{Bank, Clip, Play};
use crate::dsp::{sin01, Brown, Osc, Pink, Reson, Rng, Svf, Wander};
use crate::mix::Crossfade;
use crate::spatial::{hear, Listener, Placer};
use crate::synth::{Bell, Bird, Motor, Song, Surf, Yap};
use crate::Ctx;

/// The kinds of place, in `Places` order.
pub const FARMLAND: usize = 0;
pub const TOWN: usize = 1;
pub const JUNGLE: usize = 2;
pub const ALPINE: usize = 3;
pub const COAST: usize = 4;

/// What a call is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Call {
    Song(Bird),
    Clip(Clip),
    /// Water dripping off leaves.
    Drip,
    /// A cicada's rising, pulsing buzz.
    Cicada,
    /// A cricket chirping in the dark.
    Cricket,
    /// A frog croaking.
    Frog,
    /// A cow with a bell, grazing: a few clanks as it moves.
    Cowbell,
    /// The church bell tolling the hour.
    Church,
    /// A tractor working a field far off.
    Tractor,
    /// A marmot's whistle from the rocks.
    Marmot,
    /// A dog barking.
    Bark,
    /// A crow cawing.
    Caw,
}

/// When a call happens.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Day,
    Night,
    Always,
}

/// How often a call happens in a place and where.
#[derive(Debug, Clone, Copy)]
struct Spawn {
    call: Call,
    /// Calls a second with the place all around and the time right.
    rate: f32,
    when: When,
    /// Distance range (m) and height range (m above the ears).
    near: f32,
    far: f32,
    low: f32,
    high: f32,
    /// Its level at 10 m.
    level: f32,
}

#[allow(clippy::too_many_arguments)]
const fn sp(
    call: Call,
    rate: f32,
    when: When,
    near: f32,
    far: f32,
    low: f32,
    high: f32,
    level: f32,
) -> Spawn {
    Spawn {
        call,
        rate,
        when,
        near,
        far,
        low,
        high,
        level,
    }
}

const FARM_CALLS: &[Spawn] = &[
    sp(
        Call::Song(Bird::Thrush),
        0.07,
        When::Day,
        15.0,
        90.0,
        2.0,
        10.0,
        0.2,
    ),
    sp(
        Call::Song(Bird::Warbler),
        0.1,
        When::Day,
        10.0,
        70.0,
        1.0,
        6.0,
        0.14,
    ),
    sp(
        Call::Song(Bird::Finch),
        0.06,
        When::Day,
        10.0,
        70.0,
        2.0,
        8.0,
        0.16,
    ),
    sp(
        Call::Song(Bird::Lark),
        0.035,
        When::Day,
        30.0,
        70.0,
        25.0,
        50.0,
        0.25,
    ),
    // The chorus from the hedges and trees across the fields.
    sp(
        Call::Song(Bird::Warbler),
        0.35,
        When::Day,
        60.0,
        250.0,
        1.0,
        8.0,
        0.3,
    ),
    sp(
        Call::Song(Bird::Thrush),
        0.2,
        When::Day,
        60.0,
        250.0,
        2.0,
        12.0,
        0.35,
    ),
    sp(
        Call::Song(Bird::Finch),
        0.2,
        When::Day,
        50.0,
        200.0,
        2.0,
        8.0,
        0.3,
    ),
    sp(
        Call::Clip(Clip::Sheep),
        0.06,
        When::Always,
        30.0,
        180.0,
        -1.0,
        0.0,
        0.5,
    ),
    sp(
        Call::Clip(Clip::Cow),
        0.035,
        When::Always,
        40.0,
        220.0,
        -1.0,
        0.0,
        0.7,
    ),
    sp(Call::Caw, 0.03, When::Day, 30.0, 150.0, 4.0, 20.0, 0.5),
    sp(Call::Tractor, 0.006, When::Day, 250.0, 600.0, 0.0, 1.0, 0.5),
    sp(Call::Cricket, 0.2, When::Night, 3.0, 25.0, -1.5, -1.0, 0.02),
    sp(
        Call::Clip(Clip::Frogs),
        0.01,
        When::Night,
        40.0,
        150.0,
        -1.5,
        -1.0,
        0.3,
    ),
];

const TOWN_CALLS: &[Spawn] = &[
    sp(
        Call::Song(Bird::Chirper),
        0.14,
        When::Day,
        6.0,
        40.0,
        1.0,
        6.0,
        0.12,
    ),
    sp(
        Call::Song(Bird::Thrush),
        0.05,
        When::Day,
        10.0,
        60.0,
        3.0,
        10.0,
        0.12,
    ),
    sp(
        Call::Song(Bird::Warbler),
        0.05,
        When::Day,
        8.0,
        50.0,
        2.0,
        8.0,
        0.09,
    ),
    sp(
        Call::Song(Bird::Dove),
        0.025,
        When::Day,
        10.0,
        50.0,
        4.0,
        10.0,
        0.07,
    ),
    sp(Call::Bark, 0.03, When::Always, 25.0, 120.0, -1.0, 0.0, 0.6),
    sp(
        Call::Church,
        0.0025,
        When::Always,
        200.0,
        500.0,
        15.0,
        25.0,
        0.9,
    ),
    sp(
        Call::Cricket,
        0.12,
        When::Night,
        5.0,
        30.0,
        -1.5,
        -1.0,
        0.02,
    ),
];

const JUNGLE_CALLS: &[Spawn] = &[
    sp(
        Call::Song(Bird::Whistler),
        0.1,
        When::Day,
        15.0,
        80.0,
        6.0,
        25.0,
        0.1,
    ),
    sp(
        Call::Song(Bird::Whipbird),
        0.04,
        When::Day,
        15.0,
        60.0,
        2.0,
        12.0,
        0.12,
    ),
    sp(
        Call::Song(Bird::Bellbird),
        0.06,
        When::Day,
        20.0,
        90.0,
        8.0,
        25.0,
        0.1,
    ),
    sp(
        Call::Song(Bird::Dove),
        0.04,
        When::Day,
        15.0,
        70.0,
        6.0,
        20.0,
        0.08,
    ),
    sp(
        Call::Clip(Clip::Tropical),
        0.05,
        When::Day,
        20.0,
        90.0,
        6.0,
        25.0,
        0.3,
    ),
    sp(Call::Drip, 2.5, When::Always, 1.5, 9.0, 0.0, 5.0, 0.02),
    sp(Call::Cicada, 0.07, When::Always, 6.0, 45.0, 2.0, 12.0, 0.12),
    sp(Call::Frog, 0.35, When::Night, 5.0, 40.0, -1.5, -1.0, 0.08),
    sp(Call::Cricket, 0.2, When::Night, 3.0, 25.0, -1.5, -1.0, 0.02),
];

const ALPINE_CALLS: &[Spawn] = &[
    sp(
        Call::Cowbell,
        0.18,
        When::Always,
        20.0,
        160.0,
        -1.0,
        0.0,
        0.3,
    ),
    sp(
        Call::Song(Bird::Warbler),
        0.05,
        When::Day,
        10.0,
        60.0,
        1.0,
        8.0,
        0.12,
    ),
    sp(
        Call::Song(Bird::Finch),
        0.04,
        When::Day,
        10.0,
        60.0,
        2.0,
        10.0,
        0.14,
    ),
    sp(Call::Caw, 0.02, When::Day, 40.0, 200.0, 20.0, 60.0, 0.4),
    sp(Call::Marmot, 0.008, When::Day, 60.0, 250.0, 0.0, 30.0, 0.15),
];

const COAST_CALLS: &[Spawn] = &[
    sp(
        Call::Clip(Clip::Gull),
        0.12,
        When::Always,
        20.0,
        120.0,
        6.0,
        30.0,
        0.3,
    ),
    sp(
        Call::Song(Bird::Chirper),
        0.03,
        When::Day,
        10.0,
        50.0,
        1.0,
        5.0,
        0.07,
    ),
];

const CALLS: [&[Spawn]; 5] = [
    FARM_CALLS,
    TOWN_CALLS,
    JUNGLE_CALLS,
    ALPINE_CALLS,
    COAST_CALLS,
];

/// A call sounding somewhere around you.
pub struct Voice {
    pub call: Option<Call>,
    pos: [f32; 3],
    vel: [f32; 3],
    t: f32,
    life: f32,
    level: f32,
    placer: Placer,
    song: Song,
    play: Option<Play>,
    bell: Bell,
    motor: Motor,
    yap: Yap,
    osc: Osc,
    am: Osc,
    res: [Reson; 2],
    svf: Svf,
    p: [f32; 4],
    next: f32,
    count: u32,
}

impl Voice {
    fn new(rate: f32) -> Voice {
        Voice {
            call: None,
            pos: [0.0; 3],
            vel: [0.0; 3],
            t: 0.0,
            life: 0.0,
            level: 0.0,
            placer: Placer::default(),
            song: Song::new(),
            play: None,
            bell: Bell::cowbell(700.0, rate),
            motor: Motor::new([180.0, 650.0, 1500.0], [1.0, 0.5, 0.3, 0.2], rate),
            yap: Yap::dog(&mut Rng::new(1), rate),
            osc: Osc::default(),
            am: Osc::default(),
            res: [Reson::default(); 2],
            svf: Svf::default(),
            p: [0.0; 4],
            next: 0.0,
            count: 0,
        }
    }

    /// Starts a call at a place. Returns false if it can't be played (no
    /// recording of its kind).
    pub fn start(
        &mut self,
        call: Call,
        pos: [f32; 3],
        level: f32,
        bank: &Bank,
        rng: &mut Rng,
        rate: f32,
    ) -> bool {
        self.pos = pos;
        self.vel = [0.0; 3];
        self.t = 0.0;
        self.level = level;
        self.next = 0.0;
        self.count = 0;
        self.placer.reset();
        self.play = None;
        self.life = match call {
            Call::Song(b) => {
                self.song.compose(b, rng);
                self.song.length() + 0.2
            }
            Call::Clip(c) => {
                let Some(i) = bank.pick(c, rng) else {
                    return false;
                };
                let p = Play::new(c, i, bank, rate, rng.range(0.94, 1.06));
                let s = bank.get(c, i);
                if c == Clip::Gull {
                    // Gulls wheel about.
                    let a = rng.range(0.0, std::f32::consts::TAU);
                    let v = rng.range(3.0, 7.0);
                    self.vel = [a.cos() * v, 0.0, a.sin() * v];
                }
                self.play = Some(p);
                s.data.len() as f32 / s.rate / (p.step * rate / s.rate) + 0.1
            }
            Call::Drip => {
                // A drop: a ring rising in pitch, struck with a tick.
                self.p = [
                    rng.range(700.0, 2000.0),
                    rng.range(25.0, 60.0),
                    (-1.0 / (rate * rng.range(0.006, 0.02))).exp(),
                    1.0,
                ];
                self.res[0] = Reson::new(rng.range(2500.0, 4500.0), 0.0015, rate);
                self.res[0].tick(rng.range(0.2, 0.6));
                0.15
            }
            Call::Cicada => {
                let f = rng.range(4200.0, 7000.0);
                self.svf = Svf::new(f, 4.0, rate);
                self.p = [f, rng.range(40.0, 120.0), rng.range(4.0, 12.0), 0.0];
                self.p[2] + 2.5
            }
            Call::Cricket => {
                self.p = [rng.range(4000.0, 5200.0), rng.range(0.45, 0.9), 0.0, 0.0];
                rng.range(5.0, 15.0)
            }
            Call::Frog => {
                self.res[0] = Reson::new(rng.range(450.0, 800.0), 0.012, rate);
                self.res[1] = Reson::new(rng.range(1100.0, 1700.0), 0.008, rate);
                self.p = [
                    rng.range(18.0, 40.0),
                    rng.range(0.15, 0.35),
                    (rng.pick(4) + 2) as f32,
                    0.0,
                ];
                self.p[2] * (self.p[1] + 0.25) + 0.3
            }
            Call::Cowbell => {
                self.bell = Bell::cowbell(rng.range(480.0, 1050.0), rate);
                self.p = [(rng.pick(6) + 2) as f32, 0.0, 0.0, 0.0];
                self.p[0] * 0.8 + 1.5
            }
            Call::Church => {
                self.bell = Bell::church(rng.range(190.0, 260.0), rate);
                self.p = [(rng.pick(8) + 4) as f32, rng.range(2.4, 3.2), 0.0, 0.0];
                self.p[0] * self.p[1] + 10.0
            }
            Call::Tractor => {
                self.motor = Motor::new([140.0, 520.0, 1300.0], [1.0, 0.7, 0.4, 0.25], rate);
                self.motor.rough = 0.15;
                self.motor.noise = 0.5;
                let a = rng.range(0.0, std::f32::consts::TAU);
                self.vel = [a.cos() * 2.5, 0.0, a.sin() * 2.5];
                self.p = [rng.range(22.0, 30.0), 0.0, 0.0, 0.0];
                rng.range(25.0, 45.0)
            }
            Call::Marmot => {
                self.p = [
                    rng.range(2800.0, 3400.0),
                    (rng.pick(3) + 1) as f32,
                    0.0,
                    0.0,
                ];
                self.p[1] * 0.5 + 0.3
            }
            Call::Bark | Call::Caw => {
                self.yap = if call == Call::Bark {
                    Yap::dog(rng, rate)
                } else {
                    Yap::crow(rng, rate)
                };
                self.yap.length() + 0.2
            }
        };
        self.call = Some(call);
        true
    }

    /// Adds this block of the call, placed, to the bus, and its mono sum
    /// to the space's send.
    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        ears: &Listener,
        bank: &Bank,
        rng: &mut Rng,
        rate: f32,
        l: &mut [f32],
        r: &mut [f32],
        send: &mut [f32],
    ) {
        let Some(call) = self.call else { return };
        let n = l.len();
        let inv = 1.0 / rate;
        let dt = n as f32 * inv;
        for k in 0..3 {
            self.pos[k] += self.vel[k] * dt;
        }
        // Long calls fade in and out; short ones are whole.
        let fade = match call {
            Call::Tractor => {
                ((self.t / 4.0).min(1.0)) * ((self.life - self.t) / 4.0).clamp(0.0, 1.0)
            }
            Call::Cicada => {
                let x = self.t;
                ((x / 1.5).min(1.0)) * ((self.p[2] + 2.0 - x) / 1.2).clamp(0.0, 1.0)
            }
            _ => 1.0,
        };
        let h = hear(ears, self.pos, self.vel, 10.0);
        self.placer.aim(&h, self.level * fade, n, rate);
        for i in 0..n {
            let s = match call {
                Call::Song(_) => self.song.tick(inv * h.doppler),
                Call::Clip(_) => match self.play.as_mut() {
                    Some(p) => p.tick(bank, h.doppler),
                    None => 0.0,
                },
                Call::Drip => {
                    let f = self.p[0];
                    self.p[0] *= 1.0 + self.p[1] * inv;
                    let a = self.p[3];
                    self.p[3] *= self.p[2];
                    self.osc.tick(f, inv) * a + self.res[0].tick(0.0)
                }
                Call::Cicada => {
                    let pulse = self.am.tick(self.p[1], inv);
                    let gate = (pulse * 4.0).clamp(0.0, 1.0);
                    (self.svf.bp(rng.bi()) * 0.8 + self.osc.tick(self.p[0], inv) * 0.25) * gate
                }
                Call::Cricket => {
                    // Chirps of four pulses, about twice a second.
                    let period = self.p[1];
                    let x = (self.t + i as f32 * inv) % period;
                    let k = (x / 0.032) as u32;
                    let on = k < 4 && (x % 0.032) < 0.018;
                    let tone = self.osc.tick(self.p[0], inv);
                    if on {
                        tone * sin01((x % 0.032) / 0.036)
                    } else {
                        0.0
                    }
                }
                Call::Frog => {
                    let x = self.t + i as f32 * inv;
                    let each = self.p[1] + 0.25;
                    let k = (x / each) as u32;
                    let y = x % each;
                    let mut hit = 0.0;
                    if (k as f32) < self.p[2] && y < self.p[1] {
                        self.am.phase += self.p[0] * inv;
                        if self.am.phase >= 1.0 {
                            self.am.phase -= 1.0;
                            hit = sin01(y / self.p[1] * 0.5);
                        }
                    }
                    self.res[0].tick(hit) + 0.6 * self.res[1].tick(hit)
                }
                Call::Cowbell => {
                    let x = self.t + i as f32 * inv;
                    if x >= self.next && (self.count as f32) < self.p[0] {
                        self.bell.strike(rng.range(0.3, 1.0));
                        self.count += 1;
                        self.next = x + rng.range(0.25, 0.85);
                        if rng.chance(0.3) {
                            // The clapper bounces.
                            self.next = x + 0.035;
                        }
                    }
                    self.bell.tick(rng)
                }
                Call::Church => {
                    let x = self.t + i as f32 * inv;
                    if x >= self.next && (self.count as f32) < self.p[0] {
                        self.bell.strike(1.0);
                        self.count += 1;
                        self.next = x + self.p[1];
                    }
                    self.bell.tick(rng)
                }
                Call::Tractor => self.motor.tick(self.p[0] * h.doppler, rng, inv),
                Call::Marmot => {
                    let x = self.t + i as f32 * inv;
                    let k = (x / 0.5) as u32;
                    let y = x % 0.5;
                    if (k as f32) < self.p[1] && y < 0.22 {
                        let f = self.p[0] * (1.0 + 0.15 * (y / 0.22));
                        self.osc.tick(f * h.doppler, inv) * (std::f32::consts::PI * y / 0.22).sin()
                    } else {
                        0.0
                    }
                }
                Call::Bark | Call::Caw => self.yap.tick(rng, inv * h.doppler),
            };
            let (a, b) = self.placer.tick(s);
            l[i] += a;
            r[i] += b;
            send[i] += (a + b) * 0.5;
        }
        self.t += dt;
        let ended = match call {
            Call::Clip(_) => self.play.is_none_or(|p| p.done(bank)),
            _ => self.t >= self.life,
        };
        if ended {
            self.call = None;
        }
    }
}

/// The beds: what each kind of place sounds like when nothing calls.
struct Bed {
    pink: Pink,
    brown: Brown,
    air: Svf,
    rustle: Svf,
    leaves: Svf,
    hum: Svf,
    insect: [Svf; 3],
    insect_am: [Osc; 3],
    humid: Svf,
    pines: Svf,
    surf: Surf,
    night: Svf,
    night_am: Osc,
}

impl Bed {
    fn new(rate: f32, rng: &mut Rng, side: usize) -> Bed {
        let tilt = 1.0 + 0.04 * side as f32;
        Bed {
            pink: Pink::default(),
            brown: Brown::default(),
            air: Svf::new(500.0, 0.5, rate),
            rustle: Svf::new(3200.0 * tilt, 0.6, rate),
            leaves: Svf::new(2200.0 * tilt, 0.7, rate),
            hum: Svf::new(170.0, 0.7, rate),
            insect: [
                Svf::new(4200.0 * tilt, 8.0, rate),
                Svf::new(6100.0 / tilt, 10.0, rate),
                Svf::new(3300.0 * tilt, 6.0, rate),
            ],
            insect_am: [Osc::default(); 3],
            humid: Svf::new(1200.0, 0.5, rate),
            pines: Svf::new(1100.0 * tilt, 0.45, rate),
            surf: Surf::new(rate, rng),
            night: Svf::new(4600.0 * tilt, 12.0, rate),
            night_am: Osc {
                phase: 0.3 * side as f32,
            },
        }
    }
}

/// The places' beds and calls.
pub struct World {
    rate: f32,
    pub fade: Crossfade<5>,
    beds: [Bed; 2],
    swell: [Wander; 3],
    voices: Vec<Voice>,
    /// The rainforest recording, an ear each, looping under the jungle.
    forest: [Option<Play>; 2],
    pub beds_on: bool,
    pub calls_on: bool,
    started: bool,
}

impl World {
    pub fn new(rate: f32, block_rate: f32, rng: &mut Rng) -> World {
        World {
            rate,
            fade: Crossfade::new(FARMLAND, 3.0, block_rate),
            beds: [Bed::new(rate, rng, 0), Bed::new(rate, rng, 1)],
            swell: [
                Wander::new(6.0, block_rate),
                Wander::new(9.0, block_rate),
                Wander::new(4.0, block_rate),
            ],
            voices: (0..28).map(|_| Voice::new(rate)).collect(),
            forest: [None; 2],
            beds_on: true,
            calls_on: true,
            started: false,
        }
    }

    /// Calls sounding now (for tests and the demo).
    pub fn calls(&self) -> usize {
        self.voices.iter().filter(|v| v.call.is_some()).count()
    }

    /// Starts a call at a place now, if a voice is free: also used by the
    /// sources (a farmyard's hens, a church's bell).
    pub fn call_at(
        &mut self,
        call: Call,
        pos: [f32; 3],
        level: f32,
        bank: &Bank,
        rng: &mut Rng,
    ) -> bool {
        let rate = self.rate;
        match self.voices.iter_mut().find(|v| v.call.is_none()) {
            Some(v) => v.start(call, pos, level, bank, rng, rate),
            None => false,
        }
    }

    pub fn block(
        &mut self,
        c: &Ctx,
        bank: &Bank,
        rng: &mut Rng,
        l: &mut [f32],
        r: &mut [f32],
        send: &mut [f32],
    ) {
        let n = l.len();
        let rate = self.rate;
        let dt = n as f32 / rate;
        let shares = c.frame.places.as_array();
        if !self.started {
            self.fade.jump(shares, FARMLAND);
            self.started = true;
        } else {
            self.fade.step(shares, FARMLAND);
        }
        let w = self.fade.weights();
        let g = self.fade.gains();
        let day = c.daylight.clamp(0.0, 1.0);

        // New calls: each place's, as often as it is about you.
        if self.calls_on {
            for (place, calls) in CALLS.iter().enumerate() {
                if w[place] < 0.01 {
                    continue;
                }
                for s in calls.iter() {
                    let time = match s.when {
                        When::Day => day,
                        When::Night => 1.0 - day,
                        When::Always => 1.0,
                    };
                    let mut p = s.rate * w[place] * time * dt;
                    if s.call == Call::Drip {
                        // Rain makes the leaves drip all the more.
                        p *= 1.0 + 3.0 * c.rain;
                    }
                    if rng.f() < p {
                        // Mostly ahead of you, so you ride past it.
                        let ahead = rng.chance(0.65);
                        let a =
                            rng.range(-1.3, 1.3) + if ahead { 0.0 } else { std::f32::consts::PI };
                        let d = rng.range(s.near, s.far);
                        let up = rng.range(s.low, s.high);
                        let pos = c.ears.world(a.sin() * d, a.cos() * d, up);
                        self.call_at(s.call, pos, s.level, bank, rng);
                    }
                }
            }
        }
        for v in self.voices.iter_mut() {
            if v.call.is_some() {
                v.block(&c.ears, bank, rng, rate, l, r, send);
            }
        }

        if !self.beds_on {
            return;
        }
        // Gusts stir the grass and the leaves.
        let stir = (0.35 + 0.65 * (c.gust / (c.wind + 1.0)).clamp(0.0, 1.5)).min(1.5);
        let swell: [f32; 3] = std::array::from_fn(|i| 0.6 + 0.4 * self.swell[i].tick(rng, dt));
        let air = 0.05 * (1.0 + 0.4 * g[TOWN]);
        let rustle = (0.02 * g[FARMLAND] + 0.02 * g[ALPINE] + 0.008 * g[JUNGLE]) * stir;
        let leaves = 0.03 * c.trees * stir;
        let hum = 0.06 * g[TOWN];
        let insects = 0.03 * g[JUNGLE];
        let humid = 0.02 * g[JUNGLE];
        let pines = 0.07 * g[ALPINE] * (0.25 + 0.75 * stir);
        let surf = 0.15 * g[COAST];
        let night =
            0.012 * (1.0 - day) * (g[FARMLAND] + 0.5 * g[TOWN] + g[JUNGLE] + 0.3 * g[ALPINE]);
        // The rainforest recording: toucans by day, mostly insects after.
        let forest = 0.75 * g[JUNGLE] * (0.3 + 0.7 * day);
        if forest > 1e-4 && bank.count(Clip::Rainforest) >= 2 {
            for (side, out) in [&mut *l, &mut *r].into_iter().enumerate() {
                let p = self.forest[side].get_or_insert_with(|| {
                    let mut p = Play::new(Clip::Rainforest, side, bank, rate, 1.0);
                    p.looped = true;
                    p
                });
                for o in out.iter_mut() {
                    *o += p.tick(bank, 1.0) * forest;
                }
            }
        }
        let inv = 1.0 / rate;
        for (side, bed) in self.beds.iter_mut().enumerate() {
            if surf > 1e-4 {
                bed.surf.control(dt, rng, rate);
            }
            let out = if side == 0 { &mut *l } else { &mut *r };
            for o in out.iter_mut() {
                let wn = rng.bi();
                let p = bed.pink.tick(wn);
                let mut s = bed.air.bp(p) * air;
                if rustle + leaves > 1e-5 {
                    s += bed.rustle.bp(wn) * rustle + bed.leaves.bp(p) * leaves;
                }
                if hum > 1e-5 {
                    s += bed.hum.lp(bed.brown.tick(wn)) * hum;
                }
                if insects > 1e-5 {
                    let rates = [37.0, 53.0, 23.0];
                    for k in 0..3 {
                        let am =
                            0.5 + 0.5 * bed.insect_am[k].tick(rates[k] + side as f32 * 1.3, inv);
                        s += bed.insect[k].bp(wn) * am * insects * swell[k];
                    }
                    s += bed.humid.lp(p) * humid;
                }
                if pines > 1e-5 {
                    s += bed.pines.bp(p) * pines;
                }
                if surf > 1e-4 {
                    s += bed.surf.tick(rng) * surf;
                }
                if night > 1e-5 {
                    let am = (bed.night_am.tick(28.0, inv) * 3.0).clamp(0.0, 1.0);
                    s += bed.night.bp(wn) * am * night;
                }
                *o += s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{Frame, Places};

    #[test]
    fn calls_come_and_go() {
        let rate = 48_000.0;
        let mut rng = Rng::new(5);
        let mut w = World::new(rate, rate / 64.0, &mut rng);
        let bank = Bank::empty();
        let f = Frame {
            speed: 8.0,
            places: Places {
                jungle: 1.0,
                ..Places::default()
            },
            ..Frame::default()
        };
        let mut most = 0;
        for _ in 0..(rate as usize * 20 / 64) {
            let c = Ctx::test(&f, rate, 64);
            let (mut l, mut r, mut s) = ([0.0; 64], [0.0; 64], [0.0; 64]);
            w.block(&c, &bank, &mut rng, &mut l, &mut r, &mut s);
            most = most.max(w.calls());
            assert!(l
                .iter()
                .chain(r.iter())
                .all(|x| x.is_finite() && x.abs() < 1.0));
        }
        // Drips alone come at 2.5 a second.
        assert!(most >= 2, "{most}");
    }

    #[test]
    fn no_recording_no_call() {
        let rate = 48_000.0;
        let mut rng = Rng::new(5);
        let mut w = World::new(rate, rate / 64.0, &mut rng);
        assert!(!w.call_at(
            Call::Clip(Clip::Cow),
            [0.0; 3],
            1.0,
            &Bank::empty(),
            &mut rng
        ));
        assert!(w.call_at(Call::Cowbell, [0.0; 3], 1.0, &Bank::empty(), &mut rng));
    }
}
