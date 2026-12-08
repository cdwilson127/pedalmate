//! Weather: gusts, rain on the road and on your helmet, and the spray your
//! tyres throw up from a wet road.

use crate::dsp::{OnePole, Reson, Rng, Svf, Wander};
use crate::Ctx;

/// The wind's gusts, in m/s over the weather's mean: slow swells with
/// quicker eddies on them, now and then a strong one.
pub struct Gusts {
    slow: Wander,
    fast: Wander,
    pub now: f32,
}

impl Gusts {
    pub fn new(block_rate: f32) -> Gusts {
        Gusts {
            slow: Wander::new(4.0, block_rate),
            fast: Wander::new(0.7, block_rate),
            now: 0.0,
        }
    }

    pub fn tick(&mut self, wind: f32, rng: &mut Rng, dt: f32) -> f32 {
        let s = self.slow.tick(rng, dt);
        let f = self.fast.tick(rng, dt);
        // Gusts push more than lulls take away.
        let g = 0.45 * s + 0.2 * f;
        self.now = wind.max(0.0) * if g > 0.0 { g * 1.6 } else { g * 0.7 };
        self.now
    }
}

struct Side {
    hiss: Svf,
    patter: Svf,
    drops: [Reson; 4],
    next: usize,
    leaves: Svf,
}

pub struct Weather {
    rate: f32,
    sides: [Side; 2],
    helmet: [Reson; 2],
    spray: [Svf; 2],
    spray_lp: OnePole,
    pub rain_on: bool,
    pub spray_on: bool,
}

impl Weather {
    pub fn new(rate: f32) -> Weather {
        let side = |tilt: f32| Side {
            hiss: Svf::new(5200.0 * tilt, 0.5, rate),
            patter: Svf::new(1800.0 * tilt, 0.6, rate),
            drops: [Reson::default(); 4],
            next: 0,
            leaves: Svf::new(1100.0 * tilt, 0.8, rate),
        };
        Weather {
            rate,
            sides: [side(1.0), side(1.05)],
            helmet: [
                Reson::new(1250.0, 0.006, rate),
                Reson::new(2650.0, 0.004, rate),
            ],
            spray: [Svf::new(3500.0, 0.6, rate), Svf::new(3700.0, 0.6, rate)],
            spray_lp: OnePole::new(9000.0, rate),
            rain_on: true,
            spray_on: true,
        }
    }

    /// Adds this block of rain to the world's bus.
    pub fn rain(&mut self, c: &Ctx, rng: &mut Rng, l: &mut [f32], r: &mut [f32]) {
        let rain = if self.rain_on {
            c.rain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if rain < 1e-3 {
            return;
        }
        let rate = self.rate;
        let inv = 1.0 / rate;
        let hiss = 0.035 * rain.powf(0.8);
        let patter = 0.02 * rain;
        let leaves = 0.03 * rain * c.trees;
        // Drops you hear one by one, many in a downpour.
        let p = (200.0 + 2800.0 * rain) * inv;
        let helmet_p = (4.0 + 30.0 * rain) * inv;
        for (side, s) in self.sides.iter_mut().enumerate() {
            let out = if side == 0 { &mut *l } else { &mut *r };
            for o in out.iter_mut() {
                let w = rng.bi();
                let mut x = s.hiss.bp(w) * hiss + s.patter.bp(w) * patter * (0.6 + 0.8 * rng.f());
                if leaves > 0.0 {
                    x += s.leaves.bp(w) * leaves * rng.f();
                }
                if rng.f() < p {
                    let k = s.next;
                    s.next = (k + 1) % 4;
                    s.drops[k].set(rng.range(1500.0, 6500.0), rng.range(0.001, 0.004), rate);
                    s.drops[k].tick(rng.range(0.02, 0.08));
                }
                x += s.drops.iter_mut().map(|d| d.tick(0.0)).sum::<f32>();
                *o += x;
            }
        }
        // On the helmet, close and the same in both ears.
        for i in 0..l.len() {
            let mut hit = 0.0;
            if rng.f() < helmet_p {
                hit = rng.range(0.03, 0.09) * rain.sqrt();
            }
            let x = self.helmet[0].tick(hit) + 0.6 * self.helmet[1].tick(hit);
            l[i] += x;
            r[i] += x;
        }
    }

    /// Adds this block of tyre spray to the bike's bus.
    pub fn spray(&mut self, c: &Ctx, rng: &mut Rng, l: &mut [f32], r: &mut [f32]) {
        let wet = if self.spray_on {
            c.wet.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = c.speed;
        let g = 0.05 * wet * (v / 10.0).powf(1.5).min(3.0);
        if g < 1e-5 {
            return;
        }
        for i in 0..l.len() {
            // Water torn off the tread comes in sheets and gouts.
            let surge = 0.6 + 0.8 * self.spray_lp.lp(rng.f());
            l[i] += self.spray[0].bp(rng.bi()) * g * surge;
            r[i] += self.spray[1].bp(rng.bi()) * g * surge;
        }
    }
}
