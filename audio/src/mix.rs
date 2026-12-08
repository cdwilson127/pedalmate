//! The mixing logic: gliding between places, fading for a pause, and
//! keeping track of which voice plays which rider, car or stream.

use crate::dsp::coef;

/// Glides between kinds of place (farmland, town, …). Given each place's
/// share, it moves towards them with a time constant and gives gains that
/// keep the total loudness steady: uncorrelated beds add in power, so each
/// plays at the square root of its share.
#[derive(Debug, Clone)]
pub struct Crossfade<const N: usize> {
    w: [f32; N],
    k: f32,
}

impl<const N: usize> Crossfade<N> {
    /// Starts wholly in place `start`; `tau` seconds to close 63 % of any
    /// change when `step` is called `rate` times a second.
    pub fn new(start: usize, tau: f32, rate: f32) -> Self {
        let mut w = [0.0; N];
        w[start.min(N - 1)] = 1.0;
        Crossfade {
            w,
            k: coef(tau, rate),
        }
    }

    /// The shares as targets: any scale, negatives count as none, all
    /// zero means wholly `fallback`.
    pub fn target(shares: [f32; N], fallback: usize) -> [f32; N] {
        let mut t = shares.map(|s| if s.is_finite() { s.max(0.0) } else { 0.0 });
        let sum: f32 = t.iter().sum();
        if sum <= 1e-6 {
            t = [0.0; N];
            t[fallback.min(N - 1)] = 1.0;
        } else {
            t.iter_mut().for_each(|x| *x /= sum);
        }
        t
    }

    /// One step towards the shares.
    pub fn step(&mut self, shares: [f32; N], fallback: usize) {
        let t = Self::target(shares, fallback);
        for i in 0..N {
            self.w[i] += (t[i] - self.w[i]) * self.k;
        }
    }

    /// Jumps straight to the shares (at the start of a ride).
    pub fn jump(&mut self, shares: [f32; N], fallback: usize) {
        self.w = Self::target(shares, fallback);
    }

    /// Each place's share now; they add up to one.
    pub fn weights(&self) -> [f32; N] {
        self.w
    }

    /// Each place's gain now; their squares add up to one.
    pub fn gains(&self) -> [f32; N] {
        self.w.map(|w| w.max(0.0).sqrt())
    }
}

/// Fades the whole sound out for a pause and back in after, in straight
/// lines (a fade that ends in a step would click).
#[derive(Debug, Clone, Copy)]
pub struct Fader {
    pub g: f32,
    down: f32,
    up: f32,
    open: bool,
}

impl Fader {
    /// `out` and `back` are the fade times in seconds.
    pub fn new(out: f32, back: f32, rate: f32) -> Fader {
        Fader {
            g: 0.0,
            down: 1.0 / (out * rate),
            up: 1.0 / (back * rate),
            open: true,
        }
    }

    pub fn open(&mut self, open: bool) {
        self.open = open;
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        if self.open {
            self.g = (self.g + self.up).min(1.0);
        } else {
            self.g = (self.g - self.down).max(0.0);
        }
        self.g
    }

    /// Wholly faded out: nothing need be made.
    pub fn silent(&self) -> bool {
        !self.open && self.g <= 0.0
    }
}

/// Fixed slots for voices that follow things in the frame (riders, cars,
/// streams) by id. A thing keeps its slot while it is in the frame; a
/// thing gone fades out before its slot is free again; nothing new takes a
/// slot that is still sounding, so a voice never cuts off.
#[derive(Debug, Clone)]
pub struct Slots {
    id: Vec<Option<u32>>,
    seen: Vec<bool>,
    /// How present each slot's voice is, 0 to 1: a fade in and out.
    pub presence: Vec<f32>,
    k_in: f32,
    k_out: f32,
}

/// What a claim found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The thing already had this slot.
    Kept(usize),
    /// A free slot, given to the thing now: start its voice afresh.
    New(usize),
    /// No room.
    Full,
}

impl Slots {
    /// `n` slots, fading in over `fade_in` and out over `fade_out` seconds
    /// when updated `rate` times a second.
    pub fn new(n: usize, fade_in: f32, fade_out: f32, rate: f32) -> Slots {
        Slots {
            id: vec![None; n],
            seen: vec![false; n],
            presence: vec![0.0; n],
            k_in: coef(fade_in, rate),
            k_out: coef(fade_out, rate),
        }
    }

    pub fn len(&self) -> usize {
        self.id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }

    /// Before claiming this frame's things.
    pub fn begin(&mut self) {
        self.seen.iter_mut().for_each(|s| *s = false);
    }

    /// The slot for a thing in this frame.
    pub fn claim(&mut self, id: u32) -> Claim {
        if let Some(i) = self.id.iter().position(|s| *s == Some(id)) {
            self.seen[i] = true;
            return Claim::Kept(i);
        }
        match self.id.iter().position(|s| s.is_none()) {
            Some(i) => {
                self.id[i] = Some(id);
                self.seen[i] = true;
                self.presence[i] = 0.0;
                Claim::New(i)
            }
            None => Claim::Full,
        }
    }

    /// After claiming: things not seen fade, and free their slot once
    /// silent. Returns the slots that sound (with their presence).
    pub fn end(&mut self) {
        for i in 0..self.id.len() {
            if self.id[i].is_none() {
                continue;
            }
            if self.seen[i] {
                self.presence[i] += (1.0 - self.presence[i]) * self.k_in;
            } else {
                self.presence[i] -= self.presence[i] * self.k_out;
                if self.presence[i] < 1e-4 {
                    self.presence[i] = 0.0;
                    self.id[i] = None;
                }
            }
        }
    }

    /// Whether a slot has a voice that sounds.
    pub fn active(&self, i: usize) -> bool {
        self.id[i].is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 750.0; // 48 kHz in blocks of 64

    #[test]
    fn gains_keep_power_steady_through_a_crossfade() {
        let mut x = Crossfade::<5>::new(0, 3.0, RATE);
        let town = [0.0, 1.0, 0.0, 0.0, 0.0];
        let mut last = x.weights();
        for step in 0..(RATE as usize * 20) {
            x.step(town, 0);
            let g = x.gains();
            let power: f32 = g.iter().map(|g| g * g).sum();
            assert!((power - 1.0).abs() < 1e-3, "step {step}: {power}");
            // Never a jump: each step moves a little.
            let w = x.weights();
            for i in 0..5 {
                assert!((w[i] - last[i]).abs() < 0.002);
            }
            last = w;
        }
        assert!(x.weights()[1] > 0.99);
    }

    #[test]
    fn crossfade_takes_its_time() {
        let mut x = Crossfade::<5>::new(0, 3.0, RATE);
        for _ in 0..(RATE as usize * 3) {
            x.step([0.0, 4.0, 0.0, 0.0, 0.0], 0);
        }
        // About 63 % of the way after one time constant.
        let w = x.weights()[1];
        assert!((w - 0.632).abs() < 0.02, "{w}");
    }

    #[test]
    fn shares_of_any_scale_and_none_at_all() {
        let t = Crossfade::<5>::target([2.0, 6.0, 0.0, -1.0, f32::NAN], 0);
        assert_eq!(t, [0.25, 0.75, 0.0, 0.0, 0.0]);
        let t = Crossfade::<5>::target([0.0; 5], 0);
        assert_eq!(t, [1.0, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn pause_fades_out_in_straight_lines_and_back() {
        let rate = 48_000.0;
        let mut f = Fader::new(0.5, 1.0, rate);
        let mut last = f.g;
        for _ in 0..(rate as usize) {
            let g = f.tick();
            assert!(g - last <= 1.0 / (rate) + 1e-7);
            last = g;
        }
        assert_eq!(f.g, 1.0);
        f.open(false);
        let mut n = 0;
        while !f.silent() {
            let g = f.tick();
            assert!(last - g <= 1.0 / (0.5 * rate) + 1e-7);
            last = g;
            n += 1;
        }
        assert!((n as f32 - 0.5 * rate).abs() < 5.0, "{n}");
    }

    #[test]
    fn slots_keep_fade_and_free() {
        let mut s = Slots::new(2, 0.05, 0.3, RATE);
        s.begin();
        assert_eq!(s.claim(7), Claim::New(0));
        assert_eq!(s.claim(9), Claim::New(1));
        assert_eq!(s.claim(11), Claim::Full);
        s.end();
        s.begin();
        assert_eq!(s.claim(9), Claim::Kept(1));
        s.end();
        // 7 is gone: it fades, keeping its slot until silent.
        let p = s.presence[0];
        assert!(p > 0.0 && p < 1.0);
        for _ in 0..(RATE as usize * 4) {
            s.begin();
            assert_ne!(s.claim(9), Claim::Full);
            assert_ne!(s.claim(11), Claim::New(1));
            s.end();
        }
        assert!(s.active(0) && s.active(1));
        assert!(s.presence[1] > 0.99);
    }
}
