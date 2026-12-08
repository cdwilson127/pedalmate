//! Small building blocks: noise, filters, smoothers, resonators, delays.
//! Everything works on f32 samples and is cheap enough to run hundreds of
//! times per sample.

use std::f32::consts::{PI, TAU};

/// A fast random number generator (xorshift64*), seeded so a render repeats.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // Spread nearby seeds apart and never start at zero.
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        if x == 0 {
            x = 1;
        }
        Rng(x)
    }

    pub fn u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.u64() >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
    }

    /// Uniform in [-1, 1).
    pub fn bi(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }

    /// Exponentially distributed with mean 1: the gaps of a Poisson process.
    pub fn exp(&mut self) -> f32 {
        -(1.0 - self.f()).max(1e-7).ln()
    }

    /// An index below `n` (n > 0).
    pub fn pick(&mut self, n: usize) -> usize {
        ((self.f() * n as f32) as usize).min(n.saturating_sub(1))
    }

    /// Roughly normal, mean 0, deviation 1 (sum of four uniforms).
    pub fn gauss(&mut self) -> f32 {
        (self.bi() + self.bi() + self.bi() + self.bi()) * 0.866
    }
}

/// The one-pole coefficient that closes 63 % of a gap in `tau` seconds when
/// stepped `rate` times a second.
pub fn coef(tau: f32, rate: f32) -> f32 {
    if tau <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (tau * rate)).exp()
    }
}

/// A value that glides towards its target: parameters never jump.
#[derive(Debug, Clone, Copy)]
pub struct Smooth {
    pub v: f32,
    k: f32,
}

impl Smooth {
    pub fn new(v: f32, tau: f32, rate: f32) -> Smooth {
        Smooth {
            v,
            k: coef(tau, rate),
        }
    }

    pub fn to(&mut self, target: f32) -> f32 {
        self.v += (target - self.v) * self.k;
        self.v
    }
}

/// A value that moves in a straight line to a target over a block of
/// samples: a control value set once a block, read every sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ramp {
    pub v: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    pub fn new(v: f32) -> Ramp {
        Ramp {
            v,
            step: 0.0,
            left: 0,
        }
    }

    /// Reach `target` in `n` samples.
    pub fn set(&mut self, target: f32, n: usize) {
        let n = n.max(1);
        self.step = (target - self.v) / n as f32;
        self.left = n as u32;
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        if self.left > 0 {
            self.v += self.step;
            self.left -= 1;
        }
        self.v
    }
}

/// A state-variable filter (topology preserving, after Andrew Simper):
/// stays stable and quiet however fast its cutoff moves.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Svf {
    pub fn new(cutoff: f32, q: f32, rate: f32) -> Svf {
        let mut f = Svf::default();
        f.set(cutoff, q, rate);
        f
    }

    pub fn set(&mut self, cutoff: f32, q: f32, rate: f32) {
        let fc = cutoff.clamp(10.0, rate * 0.49);
        let g = (PI * fc / rate).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    /// Low, band and high pass outputs for one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32, f32) {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1, x - self.k * v1 - v2)
    }

    #[inline]
    pub fn lp(&mut self, x: f32) -> f32 {
        self.tick(x).0
    }

    /// Band pass with unity gain at the centre.
    #[inline]
    pub fn bp(&mut self, x: f32) -> f32 {
        self.tick(x).1 * self.k
    }

    #[inline]
    pub fn hp(&mut self, x: f32) -> f32 {
        self.tick(x).2
    }
}

/// A one-pole low pass (and high pass as what it takes away).
#[derive(Debug, Clone, Copy, Default)]
pub struct OnePole {
    z: f32,
    a: f32,
}

impl OnePole {
    pub fn new(cutoff: f32, rate: f32) -> OnePole {
        let mut f = OnePole::default();
        f.set(cutoff, rate);
        f
    }

    pub fn set(&mut self, cutoff: f32, rate: f32) {
        self.a = 1.0 - (-TAU * cutoff.clamp(1.0, rate * 0.49) / rate).exp();
    }

    #[inline]
    pub fn lp(&mut self, x: f32) -> f32 {
        self.z += (x - self.z) * self.a;
        self.z
    }

    #[inline]
    pub fn hp(&mut self, x: f32) -> f32 {
        x - self.lp(x)
    }
}

/// Pink noise (Paul Kellet's economy filter): equal energy per octave, the
/// colour of wind, surf and far-off traffic.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pink {
    b0: f32,
    b1: f32,
    b2: f32,
}

impl Pink {
    #[inline]
    pub fn tick(&mut self, white: f32) -> f32 {
        self.b0 = 0.99765 * self.b0 + white * 0.099_046;
        self.b1 = 0.963 * self.b1 + white * 0.296_516_4;
        self.b2 = 0.57 * self.b2 + white * 1.052_691_3;
        (self.b0 + self.b1 + self.b2 + white * 0.1848) * 0.22
    }
}

/// Brown (red) noise: a leaky sum of white noise, for rumble.
#[derive(Debug, Clone, Copy, Default)]
pub struct Brown {
    z: f32,
}

impl Brown {
    #[inline]
    pub fn tick(&mut self, white: f32) -> f32 {
        self.z = (self.z + white * 0.02) * 0.998;
        self.z * 3.5
    }
}

/// A struck resonance: rings at one frequency and dies away. Fed an
/// impulse of height 1 it rings at height 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reson {
    y1: f32,
    y2: f32,
    a1: f32,
    a2: f32,
    g: f32,
}

impl Reson {
    pub fn new(freq: f32, tau: f32, rate: f32) -> Reson {
        let mut r = Reson::default();
        r.set(freq, tau, rate);
        r
    }

    /// `tau` is how long it takes to fall to 37 % (a sixth of its T60).
    pub fn set(&mut self, freq: f32, tau: f32, rate: f32) {
        let w = TAU * freq.clamp(5.0, rate * 0.45) / rate;
        let r = (-1.0 / (tau.max(1e-4) * rate)).exp();
        self.a1 = 2.0 * r * w.cos();
        self.a2 = -r * r;
        self.g = w.sin();
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.g * x + self.a1 * self.y1 + self.a2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    /// Silences it at once (for a voice being reused).
    pub fn clear(&mut self) {
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// A delay line read at any (fractional) delay up to its length.
#[derive(Debug, Clone)]
pub struct Delay {
    buf: Vec<f32>,
    w: usize,
}

impl Delay {
    pub fn new(max: usize) -> Delay {
        Delay {
            buf: vec![0.0; max.max(4).next_power_of_two()],
            w: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.w = (self.w + 1) & (self.buf.len() - 1);
        self.buf[self.w] = x;
    }

    /// The sample pushed `d` samples ago (0 is the newest).
    #[inline]
    pub fn read(&self, d: f32) -> f32 {
        let mask = self.buf.len() - 1;
        let d = d.clamp(0.0, (mask - 1) as f32);
        let i = d as usize;
        let frac = d - i as f32;
        let a = self.buf[(self.w + self.buf.len() - i) & mask];
        let b = self.buf[(self.w + self.buf.len() - i - 1) & mask];
        a + (b - a) * frac
    }

    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
    }
}

/// Takes away any steady offset (DC), which would thump when it starts.
#[derive(Debug, Clone, Copy, Default)]
pub struct DcBlock {
    x1: f32,
    y1: f32,
}

impl DcBlock {
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + 0.9975 * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// sin(2π·phase) for a phase in [0, 1), within about 0.001: the cheap sine
/// for oscillators.
#[inline]
pub fn sin01(phase: f32) -> f32 {
    let x = (phase - phase.floor()) * TAU - PI; // -π..π
    let y = 1.273_239_5 * x - 0.405_284_73 * x * x.abs();
    // sin(x - π) = -sin(x)
    -(0.225 * (y * y.abs() - y) + y)
}

/// A sine oscillator with a phase that wraps.
#[derive(Debug, Clone, Copy, Default)]
pub struct Osc {
    pub phase: f32,
}

impl Osc {
    #[inline]
    pub fn tick(&mut self, freq: f32, inv_rate: f32) -> f32 {
        let s = sin01(self.phase);
        self.phase += freq * inv_rate;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
        }
        s
    }
}

/// Slow random movement, for gusts, swells and a voice's waver: a random
/// target every so often, glided to.
#[derive(Debug, Clone, Copy)]
pub struct Wander {
    v: f32,
    target: f32,
    k: f32,
    left: f32,
    every: f32,
}

impl Wander {
    /// Picks a new target about every `every` seconds; `rate` is how often
    /// `tick` is called per second.
    pub fn new(every: f32, rate: f32) -> Wander {
        Wander {
            v: 0.0,
            target: 0.0,
            k: coef(every * 0.5, rate),
            left: 0.0,
            every,
        }
    }

    /// A value in about -1..1.
    pub fn tick(&mut self, rng: &mut Rng, dt: f32) -> f32 {
        self.left -= dt;
        if self.left <= 0.0 {
            self.left = self.every * (0.5 + rng.f());
            self.target = rng.bi();
        }
        self.v += (self.target - self.v) * self.k;
        self.v
    }
}

/// A peak limiter that looks 1.5 ms ahead, so loud moments are turned down
/// before they arrive rather than clipped. The very last guard is a soft
/// clip that never lets a sample reach ±1.
#[derive(Debug, Clone)]
pub struct Limiter {
    look: Delay,
    look_n: f32,
    gain: f32,
    att: f32,
    rel: f32,
    ceiling: f32,
}

impl Limiter {
    pub fn new(rate: f32) -> Limiter {
        let look_n = (rate * 0.0015).round();
        Limiter {
            look: Delay::new(look_n as usize * 2 + 2),
            look_n,
            gain: 1.0,
            att: coef(0.0005, rate),
            rel: coef(0.25, rate),
            ceiling: 0.9,
        }
    }

    /// Limits a stereo pair (both sides get the same gain, so the image
    /// holds).
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        let want = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let k = if want < self.gain { self.att } else { self.rel };
        self.gain += (want - self.gain) * k;
        // Both sides share one line: left at even, right at odd places.
        self.look.push(l);
        self.look.push(r);
        let dl = self.look.read(self.look_n * 2.0 + 1.0);
        let dr = self.look.read(self.look_n * 2.0);
        (soft_clip(dl * self.gain), soft_clip(dr * self.gain))
    }
}

/// Leaves everything below 0.9 alone and bends louder samples smoothly
/// towards (never past) 0.99.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.9 {
        x
    } else {
        let over = (a - 0.9) / 0.09;
        let bent = 0.9 + 0.09 * (over / (1.0 + over));
        bent.copysign(x)
    }
}

/// A small feedback delay network: the space around you. Short and
/// diffuse: a street's walls, a wood's trunks.
#[derive(Debug, Clone)]
pub struct Space {
    lines: [Delay; 4],
    len: [f32; 4],
    damp: [OnePole; 4],
    pub feedback: f32,
}

impl Space {
    pub fn new(rate: f32) -> Space {
        let ms = [37.1, 48.7, 59.3, 71.9];
        let len = ms.map(|m| m * 0.001 * rate);
        Space {
            lines: len.map(|l| Delay::new(l as usize + 4)),
            len,
            damp: [OnePole::new(5000.0, rate); 4],
            feedback: 0.55,
        }
    }

    /// One stereo sample of the space's answer to a mono input.
    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let o: [f32; 4] = std::array::from_fn(|i| self.lines[i].read(self.len[i]));
        // A Hadamard mix keeps the energy and spreads it over all four.
        let h = [
            o[0] + o[1] + o[2] + o[3],
            o[0] - o[1] + o[2] - o[3],
            o[0] + o[1] - o[2] - o[3],
            o[0] - o[1] - o[2] + o[3],
        ];
        for i in 0..4 {
            let v = self.damp[i].lp(h[i] * 0.5 * self.feedback);
            self.lines[i].push(x + v);
        }
        ((o[0] + o[2]) * 0.5, (o[1] + o[3]) * 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_sine_is_close() {
        for i in 0..1000 {
            let p = i as f32 / 1000.0;
            assert!((sin01(p) - (p * TAU).sin()).abs() < 0.002, "{p}");
        }
    }

    #[test]
    fn resonator_rings_at_unit_height() {
        let rate = 48_000.0;
        let mut r = Reson::new(1000.0, 0.1, rate);
        let mut peak = r.tick(1.0).abs();
        for _ in 0..200 {
            peak = peak.max(r.tick(0.0).abs());
        }
        assert!((peak - 1.0).abs() < 0.02, "{peak}");
    }

    #[test]
    fn ramp_lands_on_target() {
        let mut r = Ramp::new(0.0);
        r.set(1.0, 64);
        let mut last = 0.0;
        for _ in 0..64 {
            let v = r.tick();
            assert!(v >= last && v - last < 0.02);
            last = v;
        }
        assert!((r.v - 1.0).abs() < 1e-5);
        assert_eq!(r.tick(), r.v);
    }

    #[test]
    fn limiter_holds_the_ceiling() {
        let mut lim = Limiter::new(48_000.0);
        let mut rng = Rng::new(3);
        for i in 0..48_000 {
            let loud = if i > 20_000 { 6.0 } else { 0.3 };
            let (l, r) = lim.tick(rng.bi() * loud, rng.bi() * loud);
            assert!(l.abs() < 1.0 && r.abs() < 1.0);
        }
    }

    #[test]
    fn soft_clip_is_continuous_and_bounded() {
        let mut last = soft_clip(-10.0);
        for i in -10_000..10_000 {
            let x = i as f32 * 0.001;
            let y = soft_clip(x);
            assert!(y.abs() < 0.99);
            assert!(y >= last);
            last = y;
        }
    }

    #[test]
    fn svf_band_pass_has_unity_peak() {
        let rate = 48_000.0;
        let mut f = Svf::new(1000.0, 4.0, rate);
        let mut o = Osc::default();
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let y = f.bp(o.tick(1000.0, 1.0 / rate));
            if i > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!((peak - 1.0).abs() < 0.03, "{peak}");
    }
}
