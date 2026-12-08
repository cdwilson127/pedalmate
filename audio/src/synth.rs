//! Sound makers shared by the world, the riders and the cars: engines,
//! running water, surf, bells and birdsong. Each makes a mono signal one
//! sample at a time; where it is heard is the `Placer`'s business.

use crate::dsp::{sin01, Brown, OnePole, Osc, Pink, Reson, Rng, Svf, Wander};

/// A piston engine: a pulse each firing rings the exhaust and body
/// (source and filter, as a voice is made), with its harmonics underneath
/// for weight. A car, a tractor and a lawnmower are the same thing tuned
/// differently.
#[derive(Debug, Clone)]
pub struct Motor {
    phase: f32,
    body: [Reson; 3],
    exhaust: Svf,
    weights: [f32; 4],
    pub rough: f32,
    pub noise: f32,
}

impl Motor {
    /// `formants` ring on each firing; `weights` are the first four
    /// harmonics' levels.
    pub fn new(formants: [f32; 3], weights: [f32; 4], rate: f32) -> Motor {
        Motor {
            phase: 0.0,
            body: [
                Reson::new(formants[0], 0.006, rate),
                Reson::new(formants[1], 0.004, rate),
                Reson::new(formants[2], 0.0025, rate),
            ],
            exhaust: Svf::new(formants[0] * 1.5, 0.7, rate),
            weights,
            rough: 0.2,
            noise: 0.3,
        }
    }

    /// One sample at `fire` firings a second.
    #[inline]
    pub fn tick(&mut self, fire: f32, rng: &mut Rng, inv_rate: f32) -> f32 {
        self.phase += fire * inv_rate;
        let mut hit = 0.0;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            hit = 1.0 + self.rough * rng.bi();
        }
        let p = self.phase;
        let w = self.weights;
        let tone =
            w[0] * sin01(p) + w[1] * sin01(p * 2.0) + w[2] * sin01(p * 3.0) + w[3] * sin01(p * 4.0);
        let pulse = 0.6 * self.body[0].tick(hit)
            + 0.35 * self.body[1].tick(hit)
            + 0.2 * self.body[2].tick(hit);
        // Exhaust breath, strongest just after each firing.
        let puff = self.exhaust.bp(rng.bi()) * self.noise * (1.0 - p).powi(3);
        tone * 0.35 + pulse + puff
    }
}

/// Running water: many small bubbles, each ringing as it rises and
/// rising in pitch as it nears the surface (a bubble rings at a pitch set
/// by its size), over the hiss of water on stones.
#[derive(Debug, Clone)]
pub struct Brook {
    bubbles: [Bubble; 10],
    next: usize,
    pink: Pink,
    brown: Brown,
    hiss: Svf,
    gurgle: Svf,
    deep: Svf,
    swell: Wander,
    /// Bubbles a second.
    pub rate: f32,
    /// Lowest and highest bubble pitch (Hz).
    pub low: f32,
    pub high: f32,
    /// Hiss, gurgle and deep rumble levels.
    pub mix: [f32; 3],
}

#[derive(Debug, Clone, Copy, Default)]
struct Bubble {
    osc: Osc,
    f: f32,
    rise: f32,
    amp: f32,
    decay: f32,
}

impl Brook {
    pub fn stream(rate: f32) -> Brook {
        Brook {
            bubbles: [Bubble::default(); 10],
            next: 0,
            pink: Pink::default(),
            brown: Brown::default(),
            hiss: Svf::new(2600.0, 0.5, rate),
            gurgle: Svf::new(700.0, 0.8, rate),
            deep: Svf::new(250.0, 0.7, rate),
            swell: Wander::new(0.8, rate),
            rate: 160.0,
            low: 450.0,
            high: 2600.0,
            mix: [0.10, 0.12, 0.05],
        }
    }

    pub fn river(rate: f32) -> Brook {
        Brook {
            rate: 70.0,
            low: 220.0,
            high: 1100.0,
            mix: [0.14, 0.2, 0.35],
            ..Brook::stream(rate)
        }
    }

    pub fn waterfall(rate: f32) -> Brook {
        Brook {
            rate: 260.0,
            low: 300.0,
            high: 3000.0,
            mix: [0.5, 0.3, 0.5],
            ..Brook::stream(rate)
        }
    }

    #[inline]
    pub fn tick(&mut self, rng: &mut Rng, inv_rate: f32) -> f32 {
        let swell = 1.0 + 0.3 * self.swell.tick(rng, inv_rate);
        if rng.f() < self.rate * swell * inv_rate {
            let k = self.next;
            self.next = (k + 1) % self.bubbles.len();
            // Small bubbles are many and high; big ones few and low.
            let x = rng.f();
            let f = self.low * (self.high / self.low).powf(x * x);
            let b = &mut self.bubbles[k];
            b.f = f;
            b.rise = rng.range(8.0, 40.0);
            b.amp = rng.range(0.2, 1.0) * (1.0 - 0.5 * x);
            b.decay = (-inv_rate / rng.range(0.006, 0.025)).exp();
            b.osc.phase = 0.0;
        }
        let mut s = 0.0;
        for b in self.bubbles.iter_mut() {
            if b.amp > 1e-4 {
                s += b.osc.tick(b.f, inv_rate) * b.amp;
                b.f *= 1.0 + b.rise * inv_rate;
                b.amp *= b.decay;
            }
        }
        let w = rng.bi();
        let p = self.pink.tick(w);
        s * 0.12
            + self.hiss.bp(w) * self.mix[0] * swell
            + self.gurgle.bp(p) * self.mix[1]
            + self.deep.lp(self.brown.tick(w)) * self.mix[2]
    }
}

/// Waves on a shore: each swells as it comes in, breaks in a roar and
/// drags back over the stones with a hiss.
#[derive(Debug, Clone)]
pub struct Surf {
    rate: f32,
    t: f32,
    period: f32,
    size: f32,
    pink: Pink,
    brown: Brown,
    body: Svf,
    wash: Svf,
    pebbles: Reson,
    lp: OnePole,
}

impl Surf {
    pub fn new(rate: f32, rng: &mut Rng) -> Surf {
        Surf {
            rate,
            t: rng.range(0.0, 8.0),
            period: rng.range(7.0, 11.0),
            size: 1.0,
            pink: Pink::default(),
            brown: Brown::default(),
            body: Svf::new(400.0, 0.6, rate),
            wash: Svf::new(5000.0, 0.6, rate),
            pebbles: Reson::new(3500.0, 0.002, rate),
            lp: OnePole::new(300.0, rate),
        }
    }

    /// Called once a block: moves the wave on and sets its filters.
    pub fn control(&mut self, dt: f32, rng: &mut Rng, rate: f32) {
        self.t += dt;
        if self.t >= self.period {
            self.t -= self.period;
            self.period = rng.range(6.5, 12.0);
            self.size = rng.range(0.6, 1.2);
        }
        let x = self.t / self.period;
        // The roar opens up as the wave breaks, then closes as it drains.
        let open = if x < 0.35 {
            x / 0.35
        } else {
            (1.0 - (x - 0.35) / 0.65).max(0.0)
        };
        self.body.set(180.0 + 1400.0 * open * open, 0.6, rate);
    }

    #[inline]
    pub fn tick(&mut self, rng: &mut Rng) -> f32 {
        let x = self.t / self.period;
        let swell = if x < 0.3 {
            (x / 0.3).powi(2)
        } else if x < 0.38 {
            1.0
        } else {
            (1.0 - (x - 0.38) / 0.62).max(0.0).powf(1.5)
        };
        let drag = if x > 0.45 {
            ((x - 0.45) / 0.55 * std::f32::consts::PI).sin()
        } else {
            0.0
        };
        let w = rng.bi();
        let mut s = self.body.lp(self.pink.tick(w)) * swell * 1.2;
        s += self.lp.lp(self.brown.tick(w)) * (0.4 + 0.6 * swell);
        s += self.wash.bp(w) * drag * 0.25;
        if drag > 0.05 && rng.f() < drag * 0.02 {
            self.pebbles
                .set(rng.range(2200.0, 6000.0), 0.002, self.rate);
            s += self.pebbles.tick(rng.range(0.1, 0.5) * drag);
        } else {
            s += self.pebbles.tick(0.0);
        }
        s * self.size
    }
}

/// A bell struck: its partials ring and die each at their own rate. A
/// church bell's partials sit near the harmonic series, a cowbell's well
/// away from it.
#[derive(Debug, Clone)]
pub struct Bell {
    parts: [Reson; 9],
    amps: [f32; 9],
    n: usize,
    strike: Svf,
    clack: f32,
}

impl Bell {
    /// A church bell with its hum at `hum` Hz. Its hum and nominal are
    /// pairs a fraction of a hertz apart: the slow beat of a real bell.
    pub fn church(hum: f32, rate: f32) -> Bell {
        let ratios = [1.0, 1.0015, 2.0, 2.39, 3.0, 4.0, 4.004, 5.04, 8.0];
        let taus = [3.2, 3.0, 2.2, 1.9, 1.3, 1.1, 1.0, 0.55, 0.3];
        let amps = [0.45, 0.4, 0.55, 0.5, 0.25, 0.8, 0.7, 0.3, 0.15];
        let mut parts = [Reson::default(); 9];
        for i in 0..9 {
            parts[i] = Reson::new(hum * ratios[i], taus[i], rate);
        }
        Bell {
            parts,
            amps,
            n: 9,
            strike: Svf::new(2500.0, 1.0, rate),
            clack: 0.0,
        }
    }

    /// A cowbell (sheet iron) with its lowest partial at `f` Hz.
    pub fn cowbell(f: f32, rate: f32) -> Bell {
        let ratios = [1.0, 1.51, 2.27, 2.79, 3.9];
        let taus = [0.28, 0.2, 0.12, 0.1, 0.06];
        let amps_in = [1.0, 0.7, 0.55, 0.35, 0.25];
        let mut parts = [Reson::default(); 9];
        let mut amps = [0.0; 9];
        for i in 0..5 {
            parts[i] = Reson::new(f * ratios[i], taus[i], rate);
            amps[i] = amps_in[i];
        }
        Bell {
            parts,
            amps,
            n: 5,
            strike: Svf::new(3000.0, 1.2, rate),
            clack: 0.0,
        }
    }

    /// Strikes it with force `a`.
    pub fn strike(&mut self, a: f32) {
        for i in 0..self.n {
            self.parts[i].tick(a * self.amps[i]);
        }
        self.clack = a * 0.3;
    }

    #[inline]
    pub fn tick(&mut self, rng: &mut Rng) -> f32 {
        let mut s = 0.0;
        for p in self.parts[..self.n].iter_mut() {
            s += p.tick(0.0);
        }
        if self.clack > 1e-4 {
            s += self.strike.bp(rng.bi()) * self.clack;
            self.clack *= 0.993;
        }
        s
    }
}

/// A dog's bark or a crow's caw: a buzz from the throat shaped by the
/// mouth's formants, its pitch rising then falling over each call, a few
/// calls in a row. (No clean free recording of either was to be had.)
#[derive(Debug, Clone)]
pub struct Yap {
    mouth: [Svf; 3],
    weights: [f32; 3],
    /// Pitch at the top of a call (Hz), where it starts and ends as a
    /// share of that, how long a call lasts and the gap after it (s), how
    /// many calls and how breathy.
    pitch: f32,
    from: f32,
    to: f32,
    each: f32,
    gap: f32,
    calls: u32,
    breath: f32,
    phase: f32,
    jitter: f32,
    t: f32,
}

impl Yap {
    /// A dog: one to four woofs, lower the bigger the dog.
    pub fn dog(rng: &mut Rng, rate: f32) -> Yap {
        let size = rng.range(0.7, 1.4);
        Yap {
            mouth: [
                Svf::new(650.0 / size, 3.0, rate),
                Svf::new(1350.0 / size, 4.0, rate),
                Svf::new(2600.0 / size.sqrt(), 5.0, rate),
            ],
            weights: [1.0, 0.8, 0.35],
            pitch: 470.0 / size,
            from: 0.75,
            to: 0.55,
            each: rng.range(0.12, 0.19) * size.sqrt(),
            gap: rng.range(0.2, 0.45),
            calls: rng.pick(4) as u32 + 1,
            breath: 0.3,
            phase: 0.0,
            jitter: 0.0,
            t: 0.0,
        }
    }

    /// A crow: harsh and nasal, two to four caws.
    pub fn crow(rng: &mut Rng, rate: f32) -> Yap {
        Yap {
            mouth: [
                Svf::new(1150.0, 4.0, rate),
                Svf::new(1750.0, 5.0, rate),
                Svf::new(2900.0, 6.0, rate),
            ],
            weights: [1.0, 0.9, 0.5],
            pitch: rng.range(480.0, 620.0),
            from: 0.9,
            to: 0.8,
            each: rng.range(0.26, 0.4),
            gap: rng.range(0.3, 0.5),
            calls: rng.pick(3) as u32 + 2,
            breath: 0.6,
            phase: 0.0,
            jitter: 0.0,
            t: 0.0,
        }
    }

    /// Seconds from the first call to the end of the last.
    pub fn length(&self) -> f32 {
        self.calls as f32 * (self.each + self.gap)
    }

    #[inline]
    pub fn tick(&mut self, rng: &mut Rng, inv_rate: f32) -> f32 {
        let period = self.each + self.gap;
        let k = (self.t / period) as u32;
        let x = (self.t - k as f32 * period) / self.each;
        self.t += inv_rate;
        let mut src = 0.0;
        if k < self.calls && x < 1.0 {
            // Up to the top a third of the way in, then down.
            let f = if x < 0.3 {
                self.from + (1.0 - self.from) * x / 0.3
            } else {
                1.0 + (self.to - 1.0) * (x - 0.3) / 0.7
            };
            self.phase += self.pitch * f * (1.0 + self.jitter) * inv_rate;
            if self.phase >= 1.0 {
                // Each pulse of the throat a little off: the roughness.
                self.phase -= 1.0;
                self.jitter = rng.bi() * 0.06 * self.breath;
            }
            let saw = 1.0 - 2.0 * self.phase;
            // A sharp start with a rush of air, then dying away.
            let env = (x / 0.06).min(1.0) * (1.0 - x) * (1.0 - 0.5 * x);
            let rush = self.breath * (1.0 + 2.0 * (1.0 - x / 0.15).max(0.0));
            src = (saw + rush * rng.bi() * (0.4 + 0.6 * saw.abs())) * env;
        }
        let mut s = 0.0;
        for (m, w) in self.mouth.iter_mut().zip(self.weights) {
            s += m.bp(src) * w;
        }
        s
    }
}

/// One note of a birdsong: a whistle sliding from one pitch to another.
#[derive(Debug, Clone, Copy, Default)]
pub struct Note {
    pub at: f32,
    pub len: f32,
    pub f0: f32,
    pub f1: f32,
    pub amp: f32,
    /// Warble (Hz of amplitude flutter), 0 for a pure note.
    pub trill: f32,
    /// How much of the second harmonic (a thinner or fuller note).
    pub buzz: f32,
}

/// A song: up to 24 notes, sung once.
#[derive(Debug, Clone)]
pub struct Song {
    pub notes: [Note; 24],
    pub count: usize,
    i: usize,
    t: f32,
    osc: Osc,
    trill: Osc,
}

/// Kinds of bird the world sings with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bird {
    /// A fluting garden thrush: low, rich, unhurried.
    Thrush,
    /// A small garden bird: high, quick and varied.
    Warbler,
    /// Chirps repeated: a sparrow about the houses.
    Chirper,
    /// A trill falling in pitch to a flourish.
    Finch,
    /// A lark high overhead: a long unbroken warble.
    Lark,
    /// A tropical whistler: long pure falling whistles.
    Whistler,
    /// A tropical bird with a whip-crack call.
    Whipbird,
    /// A dove's soft low cooing.
    Dove,
    /// A metallic tropical ping.
    Bellbird,
}

impl Song {
    pub fn new() -> Song {
        Song {
            notes: [Note::default(); 24],
            count: 0,
            i: 0,
            t: 0.0,
            osc: Osc::default(),
            trill: Osc::default(),
        }
    }

    /// Composes a fresh song for a kind of bird.
    pub fn compose(&mut self, bird: Bird, rng: &mut Rng) {
        self.count = 0;
        self.i = 0;
        self.t = 0.0;
        let mut at = 0.0;
        let push = |s: &mut Song, n: Note| {
            if s.count < s.notes.len() {
                s.notes[s.count] = n;
                s.count += 1;
            }
        };
        match bird {
            Bird::Thrush => {
                let base = rng.range(1500.0, 2100.0);
                for k in 0..rng.pick(5) + 4 {
                    let len = rng.range(0.08, 0.26);
                    let f0 = base * rng.range(0.85, 1.5);
                    let f1 = f0 * rng.range(0.8, 1.25);
                    push(
                        self,
                        Note {
                            at,
                            len,
                            f0,
                            f1,
                            amp: rng.range(0.6, 1.0),
                            trill: 0.0,
                            buzz: 0.18,
                        },
                    );
                    at += len + rng.range(0.03, 0.09);
                    if k > 2 && rng.chance(0.3) {
                        // A twittering end, high and quick.
                        for _ in 0..rng.pick(4) + 2 {
                            let f = rng.range(4800.0, 7000.0);
                            push(
                                self,
                                Note {
                                    at,
                                    len: 0.035,
                                    f0: f,
                                    f1: f * 0.9,
                                    amp: 0.35,
                                    trill: 0.0,
                                    buzz: 0.05,
                                },
                            );
                            at += 0.05;
                        }
                        break;
                    }
                }
            }
            Bird::Warbler => {
                for _ in 0..rng.pick(8) + 8 {
                    let len = rng.range(0.035, 0.11);
                    let f0 = rng.range(3200.0, 8000.0);
                    let f1 = f0 * rng.range(0.7, 1.35);
                    push(
                        self,
                        Note {
                            at,
                            len,
                            f0,
                            f1,
                            amp: rng.range(0.4, 1.0),
                            trill: if rng.chance(0.2) { 60.0 } else { 0.0 },
                            buzz: 0.05,
                        },
                    );
                    at += len + rng.range(0.015, 0.06);
                }
            }
            Bird::Chirper => {
                let f = rng.range(3300.0, 4200.0);
                for _ in 0..rng.pick(4) + 3 {
                    push(
                        self,
                        Note {
                            at,
                            len: 0.07,
                            f0: f,
                            f1: f * 1.25,
                            amp: 0.9,
                            trill: 0.0,
                            buzz: 0.35,
                        },
                    );
                    at += rng.range(0.16, 0.3);
                }
            }
            Bird::Finch => {
                let mut f = rng.range(5500.0, 6500.0);
                for _ in 0..rng.pick(5) + 8 {
                    push(
                        self,
                        Note {
                            at,
                            len: 0.045,
                            f0: f,
                            f1: f * 0.8,
                            amp: 0.7,
                            trill: 0.0,
                            buzz: 0.1,
                        },
                    );
                    at += 0.065;
                    f *= 0.95;
                }
                push(
                    self,
                    Note {
                        at,
                        len: 0.18,
                        f0: 2800.0,
                        f1: 4500.0,
                        amp: 1.0,
                        trill: 0.0,
                        buzz: 0.2,
                    },
                );
            }
            Bird::Lark => {
                for _ in 0..24 {
                    let len = rng.range(0.03, 0.09);
                    let f0 = rng.range(2600.0, 6500.0);
                    push(
                        self,
                        Note {
                            at,
                            len,
                            f0,
                            f1: f0 * rng.range(0.75, 1.3),
                            amp: rng.range(0.5, 1.0),
                            trill: if rng.chance(0.4) { 45.0 } else { 0.0 },
                            buzz: 0.08,
                        },
                    );
                    at += len + rng.range(0.005, 0.03);
                }
            }
            Bird::Whistler => {
                let f = rng.range(1800.0, 2600.0);
                for k in 0..rng.pick(3) + 2 {
                    let len = rng.range(0.3, 0.55);
                    let f0 = f * (1.0 - 0.06 * k as f32);
                    push(
                        self,
                        Note {
                            at,
                            len,
                            f0,
                            f1: f0 * 0.72,
                            amp: 0.9,
                            trill: 0.0,
                            buzz: 0.04,
                        },
                    );
                    at += len + rng.range(0.15, 0.35);
                }
            }
            Bird::Whipbird => {
                push(
                    self,
                    Note {
                        at,
                        len: 0.9,
                        f0: 1900.0,
                        f1: 2000.0,
                        amp: 0.7,
                        trill: 0.0,
                        buzz: 0.05,
                    },
                );
                at += 0.95;
                push(
                    self,
                    Note {
                        at,
                        len: 0.09,
                        f0: 1300.0,
                        f1: 6800.0,
                        amp: 1.0,
                        trill: 0.0,
                        buzz: 0.15,
                    },
                );
                at += 0.12;
                push(
                    self,
                    Note {
                        at,
                        len: 0.12,
                        f0: 3000.0,
                        f1: 2400.0,
                        amp: 0.6,
                        trill: 0.0,
                        buzz: 0.1,
                    },
                );
            }
            Bird::Dove => {
                let f = rng.range(480.0, 620.0);
                for k in 0..rng.pick(3) + 3 {
                    let len = if k == 1 { 0.55 } else { 0.3 };
                    push(
                        self,
                        Note {
                            at,
                            len,
                            f0: f * 0.92,
                            f1: f * 1.02,
                            amp: 0.8,
                            trill: 0.0,
                            buzz: 0.12,
                        },
                    );
                    at += len + 0.12;
                }
            }
            Bird::Bellbird => {
                let f = rng.range(2200.0, 3000.0);
                for _ in 0..rng.pick(3) + 1 {
                    push(
                        self,
                        Note {
                            at,
                            len: 0.25,
                            f0: f,
                            f1: f,
                            amp: 1.0,
                            trill: 0.0,
                            buzz: 0.25,
                        },
                    );
                    at += rng.range(0.6, 1.2);
                }
            }
        }
    }

    /// The song's length in seconds.
    pub fn length(&self) -> f32 {
        self.notes[..self.count]
            .iter()
            .map(|n| n.at + n.len)
            .fold(0.0, f32::max)
    }

    #[inline]
    pub fn tick(&mut self, inv_rate: f32) -> f32 {
        if self.i >= self.count {
            return 0.0;
        }
        let n = self.notes[self.i];
        self.t += inv_rate;
        if self.t < n.at {
            return 0.0;
        }
        let x = (self.t - n.at) / n.len;
        if x >= 1.0 {
            self.i += 1;
            return 0.0;
        }
        // Slides ease in and out, as a syrinx does.
        let ease = x * x * (3.0 - 2.0 * x);
        let f = n.f0 + (n.f1 - n.f0) * ease;
        let env = (std::f32::consts::PI * x).sin();
        let env = env * env.sqrt();
        let p = self.osc.phase;
        let mut s = self.osc.tick(f, inv_rate) + n.buzz * sin01(p * 2.0);
        if n.trill > 0.0 {
            s *= 0.55 + 0.45 * self.trill.tick(n.trill, inv_rate);
        }
        s * env * n.amp
    }
}

impl Default for Song {
    fn default() -> Song {
        Song::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_short_and_end() {
        let mut rng = Rng::new(1);
        let mut song = Song::new();
        for bird in [
            Bird::Thrush,
            Bird::Warbler,
            Bird::Chirper,
            Bird::Finch,
            Bird::Lark,
            Bird::Whistler,
            Bird::Whipbird,
            Bird::Dove,
            Bird::Bellbird,
        ] {
            song.compose(bird, &mut rng);
            let len = song.length();
            assert!(len > 0.1 && len < 6.0, "{bird:?} {len}");
            let n = ((len + 0.1) * 48_000.0) as usize;
            let mut peak = 0.0f32;
            for _ in 0..n {
                peak = peak.max(song.tick(1.0 / 48_000.0).abs());
            }
            assert!(peak > 0.2 && peak < 1.6, "{bird:?} {peak}");
            assert_eq!(song.tick(1.0 / 48_000.0), 0.0);
        }
    }

    #[test]
    fn barks_and_caws_come_in_bursts_then_stop() {
        let rate = 48_000.0;
        let mut rng = Rng::new(3);
        for crow in [false, true] {
            for _ in 0..20 {
                let mut y = if crow {
                    Yap::crow(&mut rng, rate)
                } else {
                    Yap::dog(&mut rng, rate)
                };
                let len = y.length();
                assert!(len > 0.3 && len < 4.0, "{len}");
                // Loud within each call, quiet in the gap after it.
                let (mut call, mut gap) = (0.0f32, 0.0f32);
                let n = ((y.each + y.gap) * rate) as usize;
                for i in 0..n {
                    let s = y.tick(&mut rng, 1.0 / rate).abs();
                    assert!(s.is_finite());
                    if i as f32 / rate < y.each {
                        call = call.max(s);
                    } else if i as f32 / rate > y.each + 0.08 {
                        gap = gap.max(s);
                    }
                }
                assert!(call > 0.08 && call < 1.5, "crow {crow}: {call}");
                assert!(gap < call * 0.05, "crow {crow}: {gap} vs {call}");
                for _ in 0..((len + 0.3) * rate) as usize {
                    y.tick(&mut rng, 1.0 / rate);
                }
                assert!(y.tick(&mut rng, 1.0 / rate).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn bell_rings_then_fades() {
        let rate = 48_000.0;
        let mut rng = Rng::new(2);
        let mut b = Bell::church(220.0, rate);
        b.strike(1.0);
        let mut early = 0.0f32;
        for _ in 0..4800 {
            early = early.max(b.tick(&mut rng).abs());
        }
        for _ in 0..(rate as usize * 15) {
            b.tick(&mut rng);
        }
        let mut late = 0.0f32;
        for _ in 0..4800 {
            late = late.max(b.tick(&mut rng).abs());
        }
        assert!(early > 0.5 && late < early * 0.02, "{early} {late}");
    }
}
