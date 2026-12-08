//! Your bike: tyres on the road, the freehub ticking when you coast, the
//! chain turning with your cadence, gear shifts and brakes. All made from
//! the physics of the thing: tyre noise and the road's texture scale with
//! speed and surface, the freehub clicks once per ratchet tooth passed, the
//! chain sounds once per link meshed.

use crate::dsp::{Brown, Osc, Pink, Reson, Rng, Svf, Wander};
use crate::frame::{Gear, Surface};
use crate::Ctx;

/// Clicks per wheel turn of the freehub (a 36-tooth star ratchet).
const HUB_POINTS: f32 = 36.0;
/// Chainring teeth assumed when the gear isn't known.
const RING: f32 = 50.0;

/// How a surface sounds under the tyres. Each number glides when the
/// surface changes, so rolling from tarmac onto cobbles takes a moment,
/// as the tyre crosses the edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Texture {
    /// The fine hiss of rubber on the road.
    pub hiss: f32,
    /// Moves the hiss up or down in pitch.
    pub hiss_pitch: f32,
    /// Low rumble through the frame.
    pub rumble: f32,
    /// Small impacts (chips, grit) per metre, and how hard.
    pub grains: f32,
    pub grain_amp: f32,
    /// Their pitch (Hz).
    pub grain_pitch: f32,
    /// Big impacts (setts, ruts) per metre, and how hard.
    pub knocks: f32,
    pub knock_amp: f32,
    /// Stones flicked by the tyre per metre.
    pub stones: f32,
    /// How much the bike rattles on a knock.
    pub rattle: f32,
}

impl Texture {
    pub fn of(s: Surface) -> Texture {
        match s {
            Surface::Asphalt => Texture {
                hiss: 1.0,
                hiss_pitch: 1.0,
                rumble: 0.45,
                grains: 40.0,
                grain_amp: 0.05,
                grain_pitch: 2600.0,
                knocks: 0.0,
                knock_amp: 0.0,
                stones: 0.0,
                rattle: 0.0,
            },
            Surface::Chipseal => Texture {
                hiss: 1.45,
                hiss_pitch: 1.12,
                rumble: 1.1,
                grains: 260.0,
                grain_amp: 0.2,
                grain_pitch: 1900.0,
                knocks: 0.25,
                knock_amp: 0.14,
                stones: 0.03,
                rattle: 0.12,
            },
            Surface::Cobbles => Texture {
                hiss: 0.75,
                hiss_pitch: 0.8,
                rumble: 1.9,
                grains: 70.0,
                grain_amp: 0.1,
                grain_pitch: 1500.0,
                knocks: 6.2,
                knock_amp: 1.0,
                stones: 0.0,
                rattle: 0.7,
            },
            Surface::Gravel => Texture {
                hiss: 0.6,
                hiss_pitch: 0.72,
                rumble: 1.3,
                grains: 520.0,
                grain_amp: 0.3,
                grain_pitch: 2900.0,
                knocks: 0.8,
                knock_amp: 0.32,
                stones: 1.4,
                rattle: 0.28,
            },
            Surface::Dirt => Texture {
                hiss: 0.45,
                hiss_pitch: 0.6,
                rumble: 1.15,
                grains: 60.0,
                grain_amp: 0.12,
                grain_pitch: 1200.0,
                knocks: 0.35,
                knock_amp: 0.28,
                stones: 0.12,
                rattle: 0.15,
            },
        }
    }

    fn glide(&mut self, to: &Texture, k: f32) {
        let f = |a: &mut f32, b: f32| *a += (b - *a) * k;
        f(&mut self.hiss, to.hiss);
        f(&mut self.hiss_pitch, to.hiss_pitch);
        f(&mut self.rumble, to.rumble);
        f(&mut self.grains, to.grains);
        f(&mut self.grain_amp, to.grain_amp);
        f(&mut self.grain_pitch, to.grain_pitch);
        f(&mut self.knocks, to.knocks);
        f(&mut self.knock_amp, to.knock_amp);
        f(&mut self.stones, to.stones);
        f(&mut self.rattle, to.rattle);
    }
}

/// What is due to happen in a shift.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// The lever's click.
    Lever,
    /// The chain moving across: onto a bigger sprocket (`down`), or the
    /// front changing ring (`front`).
    Chain { down: bool, front: bool },
}

#[derive(Debug, Clone, Copy)]
struct Due {
    at: f32,
    step: Step,
}

/// Which parts of the bike are heard (all, unless listening to one).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    pub tyres: bool,
    pub freehub: bool,
    pub chain: bool,
    pub shifts: bool,
    pub brakes: bool,
}

impl Default for Parts {
    fn default() -> Parts {
        Parts {
            tyres: true,
            freehub: true,
            chain: true,
            shifts: true,
            brakes: true,
        }
    }
}

pub struct Bike {
    rate: f32,
    tex: Texture,
    pink: Pink,
    brown: Brown,
    hiss: Svf,
    sing: Svf,
    rumble: Svf,
    sizzle: Svf,
    /// Grit: each grain rings its own pitch, round the four in turn.
    grain: [Reson; 4],
    grain_next: usize,
    grain_pitch: f32,
    thump: [Reson; 2],
    rattle: [Reson; 3],
    stone: [Reson; 2],
    stone_next: usize,
    slap: f32,
    slap_lp: Svf,
    to_knock: f32,
    wheel: f32,
    // The freehub.
    hub: f32,
    hub_res: [Reson; 4],
    hub_level: f32,
    hub_rate: f32,
    coasting: bool,
    // The chain.
    link: f32,
    link_rate: f32,
    chain_res: [Reson; 2],
    whirr: Svf,
    chain_level: f32,
    crank: f32,
    crank_rate: f32,
    // Shifts.
    shifts: Option<u32>,
    gear: Option<Gear>,
    due: [Option<Due>; 8],
    clock: f32,
    lever: [Reson; 3],
    clunk: [Reson; 4],
    ring: [Reson; 2],
    settle: f32,
    // Brakes.
    pad: Svf,
    whoosh: Svf,
    squeal: Osc,
    squeal_wander: Wander,
    // Levels for this block.
    last_speed: f32,
    tyre_gain: f32,
    hiss_gain: f32,
    sing_gain: f32,
    rumble_gain: f32,
    sizzle_gain: f32,
    grain_p: f32,
    grain_gain: f32,
    stone_p: f32,
    brake_gain: f32,
    squeal_gain: f32,
    effort: f32,
    pub parts: Parts,
}

impl Bike {
    pub fn new(rate: f32) -> Bike {
        let r = |f: f32, t: f32| Reson::new(f, t, rate);
        Bike {
            rate,
            tex: Texture::of(Surface::Asphalt),
            pink: Pink::default(),
            brown: Brown::default(),
            hiss: Svf::new(1000.0, 0.8, rate),
            sing: Svf::new(3200.0, 1.4, rate),
            rumble: Svf::new(120.0, 0.9, rate),
            sizzle: Svf::new(5500.0, 0.7, rate),
            grain: [r(2600.0, 0.0006); 4],
            grain_next: 0,
            grain_pitch: 2600.0,
            thump: [r(95.0, 0.022), r(210.0, 0.012)],
            rattle: [r(1150.0, 0.03), r(2750.0, 0.02), r(4300.0, 0.012)],
            stone: [r(4000.0, 0.008), r(5000.0, 0.008)],
            stone_next: 0,
            slap: 0.0,
            slap_lp: Svf::new(1400.0, 0.7, rate),
            to_knock: 0.0,
            wheel: 0.0,
            hub: 0.0,
            hub_res: [
                r(3300.0, 0.0012),
                r(5650.0, 0.0008),
                r(8150.0, 0.0005),
                r(1520.0, 0.0019),
            ],
            hub_level: 0.0,
            hub_rate: 0.0,
            coasting: false,
            link: 0.0,
            link_rate: 0.0,
            chain_res: [r(2100.0, 0.0011), r(4400.0, 0.0006)],
            whirr: Svf::new(1700.0, 1.5, rate),
            chain_level: 0.0,
            crank: 0.0,
            crank_rate: 0.0,
            shifts: None,
            gear: None,
            due: [None; 8],
            clock: 0.0,
            lever: [r(2600.0, 0.002), r(4800.0, 0.001), r(900.0, 0.003)],
            clunk: [
                r(620.0, 0.012),
                r(1350.0, 0.009),
                r(2900.0, 0.006),
                r(4600.0, 0.004),
            ],
            ring: [r(3100.0, 0.06), r(5200.0, 0.04)],
            settle: 0.0,
            pad: Svf::new(2000.0, 2.5, rate),
            whoosh: Svf::new(350.0, 1.0, rate),
            squeal: Osc::default(),
            squeal_wander: Wander::new(0.4, rate),
            last_speed: 0.0,
            tyre_gain: 0.0,
            hiss_gain: 0.0,
            sing_gain: 0.0,
            rumble_gain: 0.0,
            sizzle_gain: 0.0,
            grain_p: 0.0,
            grain_gain: 0.0,
            stone_p: 0.0,
            brake_gain: 0.0,
            squeal_gain: 0.0,
            effort: 0.0,
            parts: Parts::default(),
        }
    }

    /// Whether the freehub is ticking (for tests and the demo).
    pub fn coasting(&self) -> bool {
        self.coasting
    }

    /// Sets this block's levels from the ride.
    fn control(&mut self, c: &Ctx) {
        let f = c.frame;
        let rate = self.rate;
        let k = crate::dsp::coef(0.25, rate / c.n as f32);
        self.tex.glide(&Texture::of(f.surface), k);
        let v = c.speed;
        let t = self.tex;
        let vr = v / 10.0;
        // Nothing rolls below walking pace's tenth.
        let rolling = ((v - 0.15) / 0.6).clamp(0.0, 1.0);
        let dry = 1.0 - 0.35 * c.wet;
        self.tyre_gain = rolling;
        self.hiss_gain = 0.085 * t.hiss * vr.powf(1.35) * dry;
        self.sing_gain = 0.02 * t.hiss * vr.powf(2.0) * dry;
        self.rumble_gain = 0.16 * t.rumble * vr.powf(1.5);
        self.sizzle_gain = 0.07 * c.wet * vr.powf(1.2);
        self.hiss.set((480.0 + 75.0 * v) * t.hiss_pitch, 0.75, rate);
        self.sing.set(3000.0 + 40.0 * v, 1.3, rate);
        self.rumble.set(65.0 + 9.0 * v, 0.9, rate);
        self.grain_p = (t.grains * v / rate).min(0.5);
        self.grain_gain = t.grain_amp * vr.powf(0.7) * dry;
        self.stone_p = (t.stones * v / rate).min(0.05);
        self.grain_pitch = t.grain_pitch;

        // The freehub: it ticks when the wheel turns faster than the
        // sprockets.
        let wheel_rps = v / f.wheel.max(0.5);
        let pedalling = f.cadence > 25.0 && f.power > 15.0;
        let cassette = match f.gear {
            Some(g) if f.cadence > 1.0 => f.cadence / 60.0 * g.ring as f32 / g.cog.max(1) as f32,
            _ if pedalling => wheel_rps,
            _ => 0.0,
        };
        let rel = (wheel_rps - cassette).max(0.0);
        let was = self.coasting;
        self.coasting = rel > 0.15 && v > 0.5;
        self.hub_rate = rel * HUB_POINTS;
        let hub_target = if self.coasting {
            ((rel - 0.15) / 0.5).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Pedalling again: the pawls catch with a soft clunk.
        if was && !self.coasting && v > 1.0 {
            self.hit_clunk(0.35, false, false);
        }
        self.hub_level += (hub_target - self.hub_level) * crate::dsp::coef(0.04, rate / c.n as f32);

        // The chain: one sound per link meshed on the chainring.
        let ring = f.gear.map(|g| g.ring as f32).unwrap_or(RING);
        self.crank_rate = f.cadence.max(0.0) / 60.0;
        self.link_rate = self.crank_rate * ring;
        let load = (c.effort).clamp(0.0, 1.6);
        let chain_target = (f.cadence / 90.0).clamp(0.0, 1.4) * (0.45 + 0.4 * load);
        self.chain_level +=
            (chain_target - self.chain_level) * crate::dsp::coef(0.08, rate / c.n as f32);
        self.effort = load;

        // Shifts: one for each step of the counter.
        let now = f.shifts;
        match self.shifts {
            None => self.shifts = Some(now),
            Some(before) if before != now => {
                let steps = now.wrapping_sub(before).min(4);
                let (down, front) = match (self.gear, f.gear) {
                    (Some(a), Some(b)) => (b.cog > a.cog || b.ring < a.ring, a.ring != b.ring),
                    _ => (steps % 2 == 1, false),
                };
                let delay = if f.cadence > 20.0 {
                    0.07 + 0.25 * 60.0 / f.cadence
                } else {
                    // Coasting: the chain moves across when the pedals turn
                    // again; here, a little later.
                    0.6
                };
                for s in 0..steps {
                    let at = self.clock + s as f32 * 0.11;
                    self.queue(at, Step::Lever);
                    self.queue(at + delay, Step::Chain { down, front });
                }
                self.shifts = Some(now);
            }
            _ => {}
        }
        self.gear = f.gear;

        // Brakes.
        let b = f.brake.clamp(0.0, 1.0);
        self.brake_gain = 0.05 * b * vr.min(1.6).powf(1.2);
        self.pad.set(1700.0 + 110.0 * v, 2.5, rate);
        self.squeal_gain = if c.wet > 0.3 && b > 0.3 && v > 1.5 {
            0.012 * b * c.wet
        } else {
            0.0
        };
    }

    fn queue(&mut self, at: f32, step: Step) {
        if let Some(slot) = self.due.iter_mut().find(|d| d.is_none()) {
            *slot = Some(Due { at, step });
        }
    }

    fn hit_clunk(&mut self, amp: f32, down: bool, front: bool) {
        let rate = self.rate;
        let base: [f32; 4] = if front {
            [380.0, 880.0, 1900.0, 3500.0]
        } else if down {
            [620.0, 1350.0, 2900.0, 4600.0]
        } else {
            [900.0, 1900.0, 3600.0, 5600.0]
        };
        let taus = [0.012, 0.009, 0.006, 0.004];
        let weights = [1.0, 0.8, 0.5, 0.3];
        for i in 0..4 {
            self.clunk[i].set(base[i], taus[i], rate);
            self.clunk[i].tick(amp * weights[i]);
        }
        self.ring[0].tick(amp * 0.12);
        self.ring[1].tick(amp * 0.08);
        self.settle = if front { 0.16 } else { 0.07 } * amp.min(1.0);
    }

    /// Fills `out` (mono, what the bike gives off) for this block.
    pub fn block(&mut self, c: &Ctx, rng: &mut Rng, out: &mut [f32]) {
        self.control(c);
        let inv = 1.0 / self.rate;
        let n = out.len();
        let dt = n as f32 * inv;
        let speed0 = self.last_speed;
        let speed1 = c.speed;
        self.last_speed = speed1;
        let p = self.parts;
        let t = self.tex;

        // Shift steps due in this block, as offsets into it.
        let mut lever_at = [usize::MAX; 2];
        let mut chain_at: Option<(usize, bool, bool)> = None;
        for d in self.due.iter_mut() {
            if let Some(due) = *d {
                if due.at < self.clock + dt {
                    let i = (((due.at - self.clock).max(0.0)) * self.rate) as usize;
                    match due.step {
                        Step::Lever => {
                            if lever_at[0] == usize::MAX {
                                lever_at[0] = i.min(n - 1);
                            } else {
                                lever_at[1] = i.min(n - 1);
                            }
                        }
                        Step::Chain { down, front } => chain_at = Some((i.min(n - 1), down, front)),
                    }
                    *d = None;
                }
            }
        }
        self.clock += dt;

        let hub_on = p.freehub && self.hub_level > 1e-4;
        for (i, o) in out.iter_mut().enumerate() {
            let x = i as f32 / n as f32;
            let v = speed0 + (speed1 - speed0) * x;
            let mut s = 0.0;

            // Tyres.
            self.wheel += v / c.frame.wheel.max(0.5) * inv;
            if self.wheel >= 1.0 {
                self.wheel -= 1.0;
            }
            self.crank += self.crank_rate * inv;
            if self.crank >= 1.0 {
                self.crank -= 1.0;
            }
            if p.tyres && self.tyre_gain > 0.0 {
                let w = rng.bi();
                // The tyre is never quite round, and each pedal stroke
                // loads the bike: the roll swells with both.
                let round = 1.0
                    + 0.05 * crate::dsp::sin01(self.wheel)
                    + 0.025 * crate::dsp::sin01(self.wheel * 2.0);
                let stroke =
                    1.0 + 0.05 * self.effort.min(1.2) * crate::dsp::sin01(self.crank * 2.0);
                let pink = self.pink.tick(w);
                let mut tyre = self.hiss.bp(pink) * self.hiss_gain * 2.2;
                tyre += self.sing.bp(w) * self.sing_gain;
                tyre += self.rumble.lp(self.brown.tick(w)) * self.rumble_gain;
                tyre += self.sizzle.bp(rng.bi()) * self.sizzle_gain * (0.7 + 0.6 * rng.f());
                // Grit and chips: a crackle of small impacts, each stone its
                // own size (a pitch from half to twice the surface's), with
                // the bare click of the hit on top: no one note to hear.
                if rng.f() < self.grain_p {
                    let g = self.grain_gain
                        * (0.25 + 1.5 * rng.f() * rng.f())
                        * if rng.f() < 0.5 { -1.0 } else { 1.0 };
                    let k = self.grain_next;
                    self.grain_next = (k + 1) % 4;
                    let f = (self.grain_pitch * 0.5 * 4f32.powf(rng.f())).min(0.4 * self.rate);
                    self.grain[k].set(f, rng.range(0.0003, 0.0008), self.rate);
                    self.grain[k].tick(g);
                    tyre += g * 0.3;
                }
                tyre += self.grain.iter_mut().map(|r| r.tick(0.0)).sum::<f32>();
                // Setts and ruts: knocks spaced along the road.
                if t.knocks > 0.01 && v > 0.3 {
                    self.to_knock -= v * inv;
                    if self.to_knock <= 0.0 {
                        self.to_knock = (0.55 + 0.9 * rng.f()) / t.knocks;
                        let a =
                            t.knock_amp * (0.45 + 0.55 * rng.f()) * (v / 8.0).min(1.6).powf(0.8);
                        self.thump[0].tick(a * 0.5);
                        self.thump[1].tick(a * 0.3);
                        self.slap = self.slap.max(a * 0.25);
                        if rng.f() < t.rattle {
                            let r = a * t.rattle * 0.09;
                            self.rattle[0].tick(r * rng.f());
                            self.rattle[1].tick(r * rng.f());
                            self.rattle[2].tick(r * rng.f());
                        }
                    }
                }
                tyre += self.thump[0].tick(0.0) + self.thump[1].tick(0.0);
                tyre +=
                    self.rattle[0].tick(0.0) + self.rattle[1].tick(0.0) + self.rattle[2].tick(0.0);
                if self.slap > 1e-5 {
                    tyre += self.slap_lp.lp(rng.bi()) * self.slap;
                    self.slap *= 0.995;
                }
                // Gravel: stones flicked against the frame.
                if self.stone_p > 0.0 && rng.f() < self.stone_p {
                    let k = self.stone_next;
                    self.stone_next = (k + 1) % 2;
                    self.stone[k].set(
                        rng.range(2400.0, 6800.0),
                        rng.range(0.003, 0.012),
                        self.rate,
                    );
                    self.stone[k].tick(0.05 * rng.range(0.3, 1.0));
                }
                tyre += self.stone[0].tick(0.0) + self.stone[1].tick(0.0);
                s += tyre * round * stroke * self.tyre_gain;
            }

            // The freehub.
            if hub_on {
                self.hub += self.hub_rate * inv;
                if self.hub >= 1.0 {
                    self.hub -= 1.0;
                    // Pawls never click quite evenly.
                    self.hub = (self.hub + rng.bi() * 0.08).clamp(0.0, 0.5);
                    let a = 0.11 * self.hub_level * (0.75 + 0.25 * rng.f());
                    let w = [1.0, 0.7, 0.45, 0.35];
                    for (r, w) in self.hub_res.iter_mut().zip(w) {
                        r.tick(a * w * (0.8 + 0.4 * rng.f()));
                    }
                }
                s += self.hub_res.iter_mut().map(|r| r.tick(0.0)).sum::<f32>();
            }

            // The chain.
            if p.chain && self.chain_level > 1e-4 {
                self.link += self.link_rate * inv;
                let mut hit = 0.0;
                if self.link >= 1.0 {
                    self.link -= 1.0;
                    hit = 0.5 + 0.5 * rng.f();
                }
                let lvl = self.chain_level;
                let mesh = self.chain_res[0].tick(hit * 0.02) + self.chain_res[1].tick(hit * 0.012);
                let roller = self.whirr.bp(rng.bi()) * (0.55 + 0.45 * crate::dsp::sin01(self.link));
                let hum =
                    crate::dsp::sin01(self.link) * 0.3 + crate::dsp::sin01(self.link * 2.0) * 0.12;
                s += (mesh + roller * 0.012 + hum * 0.004) * lvl;
            }

            // Shifts.
            if p.shifts {
                if i == lever_at[0] || i == lever_at[1] {
                    let a = 0.16;
                    self.lever[0].tick(a);
                    self.lever[1].tick(a * 0.6);
                    self.lever[2].tick(a * 0.4);
                }
                if let Some((at, down, front)) = chain_at {
                    if i == at {
                        self.hit_clunk(if front { 0.45 } else { 0.3 }, down, front);
                    }
                }
                if self.settle > 1e-4 {
                    // The chain settling on its new teeth.
                    if rng.f() < 0.004 {
                        let k = rng.pick(4);
                        self.clunk[k].tick(self.settle * rng.f());
                    }
                    self.settle *= 0.9997;
                }
                s += self.lever.iter_mut().map(|r| r.tick(0.0)).sum::<f32>();
                s += self.clunk.iter_mut().map(|r| r.tick(0.0)).sum::<f32>();
                s += self.ring[0].tick(0.0) + self.ring[1].tick(0.0);
            }

            // Brakes.
            if p.brakes && (self.brake_gain > 1e-5 || self.squeal_gain > 0.0) {
                let w = rng.bi();
                s += (self.pad.bp(w) + 0.6 * self.whoosh.bp(w)) * self.brake_gain;
                if self.squeal_gain > 0.0 {
                    let f = 2100.0 + 90.0 * self.squeal_wander.tick(rng, inv);
                    s += self.squeal.tick(f, inv) * self.squeal_gain * (0.6 + 0.4 * rng.f());
                }
            }

            *o = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;

    fn run(f: &Frame, secs: f32) -> (Bike, Vec<f32>) {
        let rate = 48_000.0;
        let mut b = Bike::new(rate);
        let mut rng = Rng::new(9);
        let mut all = Vec::new();
        let blocks = (secs * rate / 64.0) as usize;
        for _ in 0..blocks {
            let c = Ctx::test(f, rate, 64);
            let mut out = [0.0f32; 64];
            b.block(&c, &mut rng, &mut out);
            all.extend_from_slice(&out);
        }
        (b, all)
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    #[test]
    fn faster_is_louder_and_still_is_silent() {
        let mut f = Frame {
            cadence: 90.0,
            power: 200.0,
            ..Frame::default()
        };
        f.speed = 0.0;
        f.cadence = 0.0;
        f.power = 0.0;
        let (_, still) = run(&f, 0.5);
        assert!(rms(&still[12_000..]) < 1e-4);
        f.speed = 5.0;
        f.cadence = 70.0;
        f.power = 120.0;
        let (_, slow) = run(&f, 1.0);
        f.speed = 12.0;
        f.cadence = 95.0;
        f.power = 260.0;
        let (_, fast) = run(&f, 1.0);
        assert!(rms(&fast[24_000..]) > rms(&slow[24_000..]) * 1.8);
    }

    #[test]
    fn cobbles_are_louder_than_tarmac() {
        let f = Frame {
            speed: 8.0,
            cadence: 85.0,
            power: 180.0,
            ..Frame::default()
        };
        let (_, smooth) = run(&f, 1.0);
        let (_, rough) = run(
            &Frame {
                surface: Surface::Cobbles,
                ..f.clone()
            },
            1.0,
        );
        assert!(rms(&rough[24_000..]) > rms(&smooth[24_000..]) * 1.5);
    }

    #[test]
    fn freehub_ticks_only_when_coasting() {
        let f = Frame {
            speed: 9.0,
            cadence: 90.0,
            power: 200.0,
            gear: Some(Gear { ring: 50, cog: 14 }),
            ..Frame::default()
        };
        // 90 rpm in 50x14 turns the wheel at 5.36 rev/s; 9 m/s is 4.29:
        // the pedals drive the wheel.
        let (b, _) = run(&f, 0.3);
        assert!(!b.coasting());
        let (b, _) = run(
            &Frame {
                cadence: 0.0,
                power: 0.0,
                ..f
            },
            0.3,
        );
        assert!(b.coasting());
    }
}
