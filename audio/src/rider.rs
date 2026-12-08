//! You: the wind past your ears and your breathing.
//!
//! The wind is the strongest cue of speed. It is turbulence at the ears:
//! a low roar that grows steeply with air speed and brightens as it grows,
//! each ear buffeted on its own, and at speed the faint whistle of the
//! helmet's vents. Breathing follows effort, lags it (you keep panting
//! after a climb), and at hard efforts falls into step with the pedals.

use crate::dsp::{coef, sin01, Brown, OnePole, Pink, Ramp, Rng, Svf, Wander};
use crate::Ctx;

struct Ear {
    pink: Pink,
    brown: Brown,
    body: Svf,
    roar: Svf,
    hiss: Svf,
    vent: [Svf; 2],
    fast: Wander,
    slow: Wander,
    gain: Ramp,
}

impl Ear {
    fn new(rate: f32, block_rate: f32) -> Ear {
        Ear {
            pink: Pink::default(),
            brown: Brown::default(),
            body: Svf::new(500.0, 0.55, rate),
            roar: Svf::new(80.0, 0.7, rate),
            hiss: Svf::new(2000.0, 0.9, rate),
            vent: [Svf::new(950.0, 14.0, rate), Svf::new(1650.0, 14.0, rate)],
            fast: Wander::new(0.12, block_rate),
            slow: Wander::new(1.4, block_rate),
            gain: Ramp::new(0.0),
        }
    }
}

/// Air speed in m/s to the wind's level (before the mix).
pub fn wind_level(air: f32) -> f32 {
    let a = (air.max(0.0) / 11.0).powf(1.8);
    // Grows steeply, then less so: very fast is loud, never deafening.
    a / (1.0 + 0.22 * a)
}

pub struct Rider {
    rate: f32,
    ears: [Ear; 2],
    hiss_gain: f32,
    vent_gain: f32,
    roar_gain: f32,
    pub wind_on: bool,
    pub breath_on: bool,
    // Breathing.
    e_fast: f32,
    e_slow: f32,
    phase: f32,
    period: f32,
    amp: f32,
    shift: f32,
    env_in: Ramp,
    env_out: Ramp,
    inhale: [Svf; 3],
    exhale: [Svf; 3],
    huff: OnePole,
    breath_gain: f32,
    force: f32,
}

impl Rider {
    pub fn new(rate: f32, block_rate: f32) -> Rider {
        Rider {
            rate,
            ears: [Ear::new(rate, block_rate), Ear::new(rate, block_rate)],
            hiss_gain: 0.0,
            vent_gain: 0.0,
            roar_gain: 0.0,
            wind_on: true,
            breath_on: true,
            e_fast: 0.0,
            e_slow: 0.0,
            phase: 0.0,
            period: 4.0,
            amp: 1.0,
            shift: 1.0,
            env_in: Ramp::new(0.0),
            env_out: Ramp::new(0.0),
            inhale: [
                Svf::new(800.0, 5.0, rate),
                Svf::new(1500.0, 6.0, rate),
                Svf::new(2700.0, 5.0, rate),
            ],
            exhale: [
                Svf::new(550.0, 3.0, rate),
                Svf::new(1150.0, 4.0, rate),
                Svf::new(2450.0, 4.0, rate),
            ],
            huff: OnePole::new(900.0, rate),
            breath_gain: 0.0,
            force: 0.0,
        }
    }

    /// How hard the rider is breathing, 0 (easy) to 1 (flat out).
    pub fn breathing(&self) -> f32 {
        breath_of(self.e_fast.max(self.e_slow * 0.92))
    }

    fn control(&mut self, c: &Ctx, rng: &mut Rng) {
        let rate = self.rate;
        let n = c.n;
        let dt = n as f32 / rate;
        // Air speed at the ears: your speed, the gusts, a car's wake.
        let air = (c.speed + c.gust * 0.6 + c.buffet).max(0.0);
        let level = 0.2 * wind_level(air);
        self.hiss_gain = (air / 14.0).powf(2.5).min(3.0) * 0.16;
        self.vent_gain = (air / 12.0).powf(3.0).min(3.0) * 0.045;
        self.roar_gain = 0.5 + 0.6 * (air / 10.0).min(2.0);
        for (side, ear) in self.ears.iter_mut().enumerate() {
            let turb = ear.fast.tick(rng, dt) * 0.35 * (air / 8.0).min(1.0);
            let swell = ear.slow.tick(rng, dt) * 0.18;
            let g = if self.wind_on {
                level * (1.0 + turb + swell)
            } else {
                0.0
            };
            ear.gain.set(g.max(0.0), n);
            ear.body.set(160.0 + 48.0 * air, 0.55, rate);
            ear.roar.set(70.0 + 4.0 * air, 0.7, rate);
            ear.hiss.set(1800.0 + 90.0 * air, 0.9, rate);
            // The vents sit a little differently at each ear.
            let tilt = if side == 0 { 1.0 } else { 1.06 };
            ear.vent[0].set((950.0 + 25.0 * air) * tilt, 14.0, rate);
            ear.vent[1].set((1650.0 + 35.0 * air) * tilt, 14.0, rate);
        }

        // Breathing lags effort: quickly as it rises, slowly as it falls,
        // and a long hard effort leaves you panting a while.
        let e = c.effort;
        let up = if e > self.e_fast { 2.5 } else { 6.0 };
        self.e_fast += (e - self.e_fast) * coef(up, rate / n as f32);
        self.e_slow +=
            (e - self.e_slow) * coef(if e > self.e_slow { 40.0 } else { 25.0 }, rate / n as f32);
        let b = self.breathing();
        let mut bpm = 14.0 + 40.0 * b.powf(1.1);
        // Hard efforts fall into step with the pedals.
        if b > 0.55 && c.frame.cadence > 50.0 {
            let strokes = (c.frame.cadence / bpm).round().clamp(1.0, 6.0);
            bpm = c.frame.cadence / strokes;
        }
        self.breath_gain = if self.breath_on {
            0.0035 + 0.25 * b.powf(1.6)
        } else {
            0.0
        };
        self.force = b;

        // Where in the breath this block ends.
        let before = self.phase;
        self.phase += dt / self.period;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            // Each breath a little different.
            self.period = 60.0 / bpm * rng.range(0.92, 1.08);
            self.amp = rng.range(0.85, 1.15);
            self.shift = rng.range(0.95, 1.05);
            let s = self.shift;
            self.inhale[0].set(800.0 * s, 5.0, rate);
            self.inhale[1].set(1500.0 * s, 6.0, rate);
            self.inhale[2].set(2700.0 * s, 5.0, rate);
            self.exhale[0].set(550.0 * s, 3.0, rate);
            self.exhale[1].set(1150.0 * s, 4.0, rate);
            self.exhale[2].set(2450.0 * s, 4.0, rate);
        } else if before == 0.0 {
            self.period = 60.0 / bpm;
        }
        let (i, o) = breath_env(self.phase, b);
        self.env_in.set(i * self.amp, n);
        self.env_out.set(o * self.amp, n);
    }

    /// Adds this block of wind and breath to the bike's bus.
    pub fn block(&mut self, c: &Ctx, rng: &mut Rng, l: &mut [f32], r: &mut [f32]) {
        self.control(c, rng);
        let n = l.len();
        for i in 0..n {
            for (side, ear) in self.ears.iter_mut().enumerate() {
                let g = ear.gain.tick();
                if g <= 1e-6 {
                    continue;
                }
                let w = rng.bi();
                let p = ear.pink.tick(w);
                let mut s = ear.body.lp(p) * 1.6;
                s += ear.roar.lp(ear.brown.tick(w)) * self.roar_gain;
                s += ear.hiss.bp(w) * self.hiss_gain;
                s += (ear.vent[0].bp(w) + 0.7 * ear.vent[1].bp(w)) * self.vent_gain;
                let v = s * g;
                if side == 0 {
                    l[i] += v;
                } else {
                    r[i] += v;
                }
            }
            if self.breath_gain > 0.0 {
                let ei = self.env_in.tick();
                let eo = self.env_out.tick();
                if ei + eo > 1e-5 {
                    let w = rng.bi();
                    let inh = self.inhale[0].bp(w)
                        + 0.6 * self.inhale[1].bp(w)
                        + 0.4 * self.inhale[2].bp(w);
                    let exh = self.exhale[0].bp(w)
                        + 0.7 * self.exhale[1].bp(w)
                        + 0.35 * self.exhale[2].bp(w);
                    let huff = self.huff.lp(w) * (0.4 + 1.6 * self.force);
                    let s = (inh * ei * 0.8 + (exh + huff) * eo) * self.breath_gain;
                    l[i] += s;
                    r[i] += s;
                }
            }
        }
    }
}

/// Effort (power over FTP) to how hard you breathe, 0 to 1.
pub fn breath_of(effort: f32) -> f32 {
    let x = ((effort - 0.45) / 0.8).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Inhale and exhale loudness at a point of the breath (0..1). Harder
/// breathing has a shorter, sharper intake and a forceful out-breath.
fn breath_env(phase: f32, hard: f32) -> (f32, f32) {
    let in_end = 0.42 - 0.07 * hard;
    let out_start = in_end + 0.05;
    let out_end = 0.97;
    let i = if phase < in_end {
        let x = phase / in_end;
        (std::f32::consts::PI * x).sin().powf(1.3) * 0.7
    } else {
        0.0
    };
    let o = if phase >= out_start && phase < out_end {
        let x = (phase - out_start) / (out_end - out_start);
        // Quick to swell, long to fade.
        let attack = 0.12 - 0.06 * hard;
        if x < attack {
            sin01(x / attack * 0.25)
        } else {
            (1.0 - (x - attack) / (1.0 - attack)).powf(1.6 - 0.6 * hard)
        }
    } else {
        0.0
    };
    (i, o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_grows_steeply_with_speed() {
        assert!(wind_level(0.0) == 0.0);
        let l10 = wind_level(10.0 / 3.6);
        let l30 = wind_level(30.0 / 3.6);
        let l50 = wind_level(50.0 / 3.6);
        // 30 km/h is several times louder than 10, 50 louder again.
        assert!(l30 > l10 * 5.0, "{l10} {l30}");
        assert!(l50 > l30 * 1.8, "{l30} {l50}");
        assert!(wind_level(40.0) < 5.0);
    }

    #[test]
    fn breathing_follows_effort() {
        assert_eq!(breath_of(0.3), 0.0);
        assert!(breath_of(0.8) > 0.2 && breath_of(0.8) < 0.6);
        assert_eq!(breath_of(1.5), 1.0);
    }

    #[test]
    fn breath_envelope_is_quiet_at_the_turns() {
        for hard in [0.0, 0.5, 1.0] {
            let (i0, o0) = breath_env(0.0, hard);
            let (i1, o1) = breath_env(0.999, hard);
            assert!(i0 < 1e-3 && o0 < 1e-3 && i1 < 1e-3 && o1 < 1e-3);
        }
    }
}
