//! Placing a sound around the listener: which side it is on, how far, and
//! how fast it comes or goes. Distance turns it down and dulls it (the air
//! takes the highs), the far ear hears it later and duller (the head is in
//! the way), and movement shifts its pitch (Doppler).

use crate::dsp::{OnePole, Ramp};
use crate::frame::Pose;

/// The speed of sound in air, metres per second.
pub const SOUND: f32 = 343.0;

/// The listener's position and axes, worked out once per block.
#[derive(Debug, Clone, Copy)]
pub struct Listener {
    pub pos: [f32; 3],
    pub fwd: [f32; 3],
    pub right: [f32; 3],
    pub vel: [f32; 3],
}

impl Listener {
    /// The listener of a pose moving forward at `speed`.
    pub fn new(ears: &Pose, speed: f32) -> Listener {
        let f = ears.forward;
        // Level the facing: the ears stay upright on a climb.
        let len = (f[0] * f[0] + f[2] * f[2]).sqrt();
        let fwd = if len > 1e-6 {
            [f[0] / len, 0.0, f[2] / len]
        } else {
            [0.0, 0.0, -1.0]
        };
        // forward × up, in a right-handed frame with y up, points right.
        let right = [-fwd[2], 0.0, fwd[0]];
        Listener {
            pos: ears.pos,
            fwd,
            right,
            vel: [fwd[0] * speed, 0.0, fwd[2] * speed],
        }
    }

    /// Where a point is from here: (metres right, metres ahead, metres up).
    pub fn local(&self, p: [f32; 3]) -> [f32; 3] {
        let d = [p[0] - self.pos[0], p[1] - self.pos[1], p[2] - self.pos[2]];
        [dot(d, self.right), dot(d, self.fwd), d[1]]
    }

    /// A point `right` metres to the right, `ahead` metres ahead and `up`
    /// metres up from here, in the world.
    pub fn world(&self, right: f32, ahead: f32, up: f32) -> [f32; 3] {
        [
            self.pos[0] + self.right[0] * right + self.fwd[0] * ahead,
            self.pos[1] + up,
            self.pos[2] + self.right[2] * right + self.fwd[2] * ahead,
        ]
    }
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// How a sound at a place is heard: gains, dullness and pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    pub dist: f32,
    /// Gain for each ear, distance included.
    pub left: f32,
    pub right: f32,
    /// What the air leaves of the highs (Hz).
    pub air: f32,
    /// The far ear's cutoff (Hz): the head's shadow.
    pub shadow: f32,
    /// -1 hard left to 1 hard right.
    pub pan: f32,
    /// Pitch factor: above 1 when coming closer.
    pub doppler: f32,
}

/// How a source at `pos` moving at `vel` is heard by `ears`. `near` is the
/// distance at which it plays at its own level.
pub fn hear(ears: &Listener, pos: [f32; 3], vel: [f32; 3], near: f32) -> Heard {
    let l = ears.local(pos);
    let dist = len(l).max(0.3);
    let pan = (l[0] / dist.max(1.0)).clamp(-1.0, 1.0);
    // Equal power across the stereo field.
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let gain = (near / dist.max(near * 0.5)).min(2.0);
    // A little quieter and duller behind you: the ears face forward.
    let behind = (-l[1] / dist).max(0.0);
    let back = 1.0 - 0.25 * behind;
    let air = (1200.0 + 18_000.0 / (1.0 + dist / 60.0)) * (1.0 - 0.35 * behind);
    let shadow = 20_000.0 - 16_500.0 * pan.abs().powf(0.7);
    // Doppler: the direction from the source to the ears.
    let u = [
        (ears.pos[0] - pos[0]) / dist,
        (ears.pos[1] - pos[1]) / dist,
        (ears.pos[2] - pos[2]) / dist,
    ];
    let toward = dot(vel, u); // source closing
    let lis = -dot(ears.vel, u); // listener closing
    let doppler = ((SOUND + lis) / (SOUND - toward).max(SOUND * 0.3)).clamp(0.5, 2.0);
    Heard {
        dist,
        left: gain * back * angle.cos(),
        right: gain * back * angle.sin(),
        air,
        shadow,
        pan,
        doppler,
    }
}

/// Turns a mono voice into a placed stereo pair. Set once a block with
/// `aim`, then `tick` each sample; gains glide across the block, so a voice
/// moving across the field never clicks.
#[derive(Debug, Clone)]
pub struct Placer {
    left: Ramp,
    right: Ramp,
    air: OnePole,
    near_lp: OnePole,
    far_lp: OnePole,
    pan: f32,
    // The far ear hears it up to 0.65 ms later.
    itd: [f32; 64],
    w: usize,
    lag: Ramp,
}

impl Default for Placer {
    fn default() -> Placer {
        Placer {
            left: Ramp::new(0.0),
            right: Ramp::new(0.0),
            air: OnePole::default(),
            near_lp: OnePole::default(),
            far_lp: OnePole::default(),
            pan: 0.0,
            itd: [0.0; 64],
            w: 0,
            lag: Ramp::new(0.0),
        }
    }
}

impl Placer {
    /// Aims the next `n` samples at how the voice is heard, scaled by `gain`.
    pub fn aim(&mut self, h: &Heard, gain: f32, n: usize, rate: f32) {
        self.left.set(h.left * gain, n);
        self.right.set(h.right * gain, n);
        self.air.set(h.air, rate);
        self.far_lp.set(h.shadow, rate);
        self.near_lp.set(20_000.0, rate);
        self.pan = h.pan;
        let lag = (h.pan.abs() * 0.00065 * rate).min(60.0);
        self.lag.set(lag, n);
    }

    /// Silences it at once (for a voice being reused).
    pub fn reset(&mut self) {
        self.left = Ramp::new(0.0);
        self.right = Ramp::new(0.0);
        self.itd = [0.0; 64];
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let x = self.air.lp(x);
        self.w = (self.w + 1) & 63;
        self.itd[self.w] = x;
        let lag = self.lag.tick();
        let i = lag as usize;
        let frac = lag - i as f32;
        let a = self.itd[(self.w + 64 - i) & 63];
        let b = self.itd[(self.w + 63 - i) & 63];
        let late = a + (b - a) * frac;
        let (l, r) = if self.pan >= 0.0 {
            // Source on the right: the left ear is the far one.
            (self.far_lp.lp(late), self.near_lp.lp(x))
        } else {
            (self.near_lp.lp(x), self.far_lp.lp(late))
        };
        (l * self.left.tick(), r * self.right.tick())
    }

    /// The gain it is heading for (both ears), to judge how audible it is.
    pub fn level(&self) -> f32 {
        self.left.v.abs() + self.right.v.abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ears() -> Listener {
        Listener::new(
            &Pose {
                pos: [0.0, 1.6, 0.0],
                forward: [0.0, 0.0, -1.0],
            },
            10.0,
        )
    }

    #[test]
    fn right_is_right() {
        let e = ears();
        // Facing -z with y up, +x is on the right.
        let h = hear(&e, [10.0, 1.6, 0.0], [0.0; 3], 1.0);
        assert!(h.right > h.left * 5.0, "{h:?}");
        let l = e.local([0.0, 1.6, -20.0]);
        assert!((l[1] - 20.0).abs() < 1e-4 && l[0].abs() < 1e-4);
        let w = e.world(3.0, 5.0, 0.0);
        let back = e.local(w);
        assert!((back[0] - 3.0).abs() < 1e-4 && (back[1] - 5.0).abs() < 1e-4);
    }

    #[test]
    fn farther_is_quieter_and_duller() {
        let e = ears();
        let near = hear(&e, [0.0, 1.6, -5.0], [0.0; 3], 1.0);
        let far = hear(&e, [0.0, 1.6, -200.0], [0.0; 3], 1.0);
        assert!(far.left < near.left / 20.0);
        assert!(far.air < near.air);
    }

    #[test]
    fn doppler_rises_coming_and_falls_going() {
        let e = Listener::new(&Pose::default(), 0.0);
        // A car 50 m ahead driving towards us at 20 m/s, then past us.
        let coming = hear(&e, [0.0, 1.6, -50.0], [0.0, 0.0, 20.0], 1.0);
        let going = hear(&e, [0.0, 1.6, 50.0], [0.0, 0.0, 20.0], 1.0);
        assert!((coming.doppler - SOUND / (SOUND - 20.0)).abs() < 1e-3);
        assert!((going.doppler - SOUND / (SOUND + 20.0)).abs() < 1e-3);
    }
}
