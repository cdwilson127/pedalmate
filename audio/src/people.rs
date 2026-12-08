//! Other riders: their tyres, their chains, their freehubs ticking as they
//! coast, and the swish of deep wheels as they go by. Each rider's bike has
//! its own freehub, so a bunch coasting into a corner is a chorus of
//! different ticks.

use crate::dsp::{Pink, Reson, Rng, Svf};
use crate::frame::OtherRider;
use crate::mix::{Claim, Slots};
use crate::spatial::{hear, len, Listener, Placer};
use crate::Ctx;

const RIDERS: usize = 8;

struct RiderVoice {
    rider: OtherRider,
    pink: Pink,
    tyre: Svf,
    swish: Svf,
    hub: [Reson; 3],
    hub_phase: f32,
    points: f32,
    wheel: f32,
    link: f32,
    chain: Reson,
    placer: Placer,
    hub_level: f32,
}

impl RiderVoice {
    fn new(rate: f32) -> RiderVoice {
        RiderVoice {
            rider: OtherRider {
                id: 0,
                pos: [0.0; 3],
                vel: [0.0; 3],
                cadence: 0.0,
                coasting: false,
            },
            pink: Pink::default(),
            tyre: Svf::new(1000.0, 0.8, rate),
            swish: Svf::new(650.0, 1.2, rate),
            hub: [Reson::default(); 3],
            hub_phase: 0.0,
            points: 36.0,
            wheel: 0.0,
            link: 0.0,
            chain: Reson::new(2300.0, 0.001, rate),
            placer: Placer::default(),
            hub_level: 0.0,
        }
    }

    /// Gives the voice the freehub of rider `id`: from a quiet 18-point to
    /// a loud, high 54-point hub.
    fn reset(&mut self, id: u32, rate: f32) {
        let mut r = Rng::new(0xB1CE ^ id as u64);
        self.points = [18.0, 24.0, 36.0, 36.0, 54.0][r.pick(5)];
        let f = r.range(2700.0, 4600.0);
        self.hub = [
            Reson::new(f, 0.0012, rate),
            Reson::new(f * r.range(1.6, 1.8), 0.0008, rate),
            Reson::new(f * r.range(2.3, 2.6), 0.0005, rate),
        ];
        self.wheel = r.f();
        self.placer.reset();
        self.hub_level = 0.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        ears: &Listener,
        presence: f32,
        rng: &mut Rng,
        rate: f32,
        l: &mut [f32],
        r: &mut [f32],
    ) {
        let n = l.len();
        let inv = 1.0 / rate;
        let v = len(self.rider.vel);
        let h = hear(ears, self.rider.pos, self.rider.vel, 2.0);
        self.placer.aim(&h, presence, n, rate);
        let vr = v / 10.0;
        let tyre_gain = 0.12 * vr.powf(1.4);
        let swish_gain = 0.05 * vr.powf(2.0);
        self.tyre.set((480.0 + 75.0 * v) * h.doppler, 0.75, rate);
        self.swish.set(650.0 * h.doppler, 1.2, rate);
        let wheel_rps = v / 2.1;
        let target = if self.rider.coasting && v > 0.5 {
            1.0
        } else {
            0.0
        };
        let hub_rate = wheel_rps * self.points * h.doppler;
        let link_rate = self.rider.cadence / 60.0 * 50.0 * h.doppler;
        for i in 0..n {
            self.hub_level += (target - self.hub_level) * 0.002;
            let w = rng.bi();
            let mut s = self.tyre.bp(self.pink.tick(w)) * tyre_gain;
            // Deep rims whoosh once a turn as they cut the air.
            self.wheel += wheel_rps * inv;
            if self.wheel >= 1.0 {
                self.wheel -= 1.0;
            }
            let pulse = 0.5 + 0.5 * crate::dsp::sin01(self.wheel);
            s += self.swish.bp(w) * swish_gain * pulse * pulse;
            if self.hub_level > 1e-3 {
                self.hub_phase += hub_rate * inv;
                if self.hub_phase >= 1.0 {
                    self.hub_phase -= 1.0;
                    let a = 0.09 * self.hub_level * (0.75 + 0.25 * rng.f());
                    self.hub[0].tick(a);
                    self.hub[1].tick(a * 0.7);
                    self.hub[2].tick(a * 0.45);
                }
            }
            s += self.hub[0].tick(0.0) + self.hub[1].tick(0.0) + self.hub[2].tick(0.0);
            if !self.rider.coasting && link_rate > 1.0 {
                self.link += link_rate * inv;
                let mut hit = 0.0;
                if self.link >= 1.0 {
                    self.link -= 1.0;
                    hit = 0.01 * rng.f();
                }
                s += self.chain.tick(hit);
            }
            let (a, b) = self.placer.tick(s);
            l[i] += a;
            r[i] += b;
        }
    }
}

pub struct People {
    rate: f32,
    slots: Slots,
    voices: Vec<RiderVoice>,
    pub on: bool,
}

impl People {
    pub fn new(rate: f32, block_rate: f32) -> People {
        People {
            rate,
            slots: Slots::new(RIDERS, 0.1, 0.4, block_rate),
            voices: (0..RIDERS).map(|_| RiderVoice::new(rate)).collect(),
            on: true,
        }
    }

    pub fn block(&mut self, c: &Ctx, rng: &mut Rng, l: &mut [f32], r: &mut [f32]) {
        self.slots.begin();
        let mut near = [(f32::INFINITY, usize::MAX); RIDERS];
        if self.on {
            for (i, o) in c.frame.riders.iter().enumerate() {
                let d = len([
                    o.pos[0] - c.ears.pos[0],
                    o.pos[1] - c.ears.pos[1],
                    o.pos[2] - c.ears.pos[2],
                ]);
                if d > 60.0 || d >= near[RIDERS - 1].0 {
                    continue;
                }
                let mut k = RIDERS - 1;
                while k > 0 && near[k - 1].0 > d {
                    near[k] = near[k - 1];
                    k -= 1;
                }
                near[k] = (d, i);
            }
        }
        for &(_, i) in near.iter().filter(|x| x.1 != usize::MAX) {
            let o = c.frame.riders[i];
            match self.slots.claim(o.id) {
                Claim::New(k) => {
                    self.voices[k].reset(o.id, self.rate);
                    self.voices[k].rider = o;
                }
                Claim::Kept(k) => self.voices[k].rider = o,
                Claim::Full => {}
            }
        }
        self.slots.end();
        for k in 0..RIDERS {
            if self.slots.active(k) {
                let p = self.slots.presence[k];
                self.voices[k].block(&c.ears, p, rng, self.rate, l, r);
            }
        }
    }
}
