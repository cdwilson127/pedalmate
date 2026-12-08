//! PedalMate's ride sound.
//!
//! The app gives the sound one [`Frame`] a video frame: how the rider is
//! riding (speed, cadence, power, gear, the road under them) and what lies
//! around them (the kind of place, houses, streams, other riders, cars,
//! the weather). The [`Engine`] turns that into stereo, block by block,
//! from five layers:
//!
//! - the bike: tyres on each kind of road, the freehub, the chain, shifts
//!   and brakes ([`bike`]);
//! - the rider: wind at the ears and breathing ([`rider`]);
//! - the world: each kind of place's bed and calls placed around you, and
//!   the sources and cars the app places ([`world`], [`around`]);
//! - people: other riders ([`people`]);
//! - weather: gusts, rain and spray ([`weather`]).
//!
//! Almost all of it is made as it plays, from the physics of each thing,
//! so nothing loops. A few animals and voices are short CC0 recordings
//! ([`clips`]). No graphics, no allocation while playing, and well under a
//! millisecond of one core per block.
//!
//! [`link`] hands frames from the app's thread to the sound's; with the
//! `device` feature, [`device`] plays it on the computer's speakers.

pub mod around;
pub mod bike;
pub mod clips;
pub mod demo;
#[cfg(feature = "device")]
pub mod device;
pub mod dsp;
pub mod frame;
pub mod link;
pub mod mix;
pub mod people;
pub mod rider;
pub mod spatial;
pub mod synth;
pub mod wav;
pub mod weather;
pub mod world;

use std::sync::Arc;

pub use clips::Bank;
pub use frame::{Car, Frame, Gear, OtherRider, Places, Pose, Source, SourceKind, Surface};
pub use link::{link, Controller, Player};

use dsp::{coef, DcBlock, Delay, Limiter, OnePole, Ramp, Rng, Space};
use spatial::{Listener, SOUND};

/// Samples per block: control values (levels, filters, positions) are set
/// once a block and glide across it.
pub const BLOCK: usize = 64;

/// The listener's three volume settings, each 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub master: f32,
    /// The world, other riders, cars and the weather.
    pub world: f32,
    /// Your bike, the wind at your ears and your breathing.
    pub bike: f32,
}

impl Default for Levels {
    fn default() -> Levels {
        Levels {
            master: 0.8,
            world: 0.8,
            bike: 0.8,
        }
    }
}

/// Which layers play: all of them, unless listening to one alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layers {
    pub bike: bike::Parts,
    pub wind: bool,
    pub breath: bool,
    pub beds: bool,
    pub calls: bool,
    pub sources: bool,
    pub cars: bool,
    pub riders: bool,
    pub rain: bool,
    pub spray: bool,
    pub walls: bool,
    pub space: bool,
}

impl Default for Layers {
    fn default() -> Layers {
        Layers {
            bike: bike::Parts::default(),
            wind: true,
            breath: true,
            beds: true,
            calls: true,
            sources: true,
            cars: true,
            riders: true,
            rain: true,
            spray: true,
            walls: true,
            space: true,
        }
    }
}

impl Layers {
    /// Nothing at all; switch on what you want to hear alone.
    pub fn none() -> Layers {
        Layers {
            bike: bike::Parts {
                tyres: false,
                freehub: false,
                chain: false,
                shifts: false,
                brakes: false,
            },
            wind: false,
            breath: false,
            beds: false,
            calls: false,
            sources: false,
            cars: false,
            riders: false,
            rain: false,
            spray: false,
            walls: false,
            space: false,
        }
    }
}

/// What every layer reads in a block: the frame and the values smoothed
/// from it.
pub struct Ctx<'a> {
    pub frame: &'a Frame,
    pub rate: f32,
    /// Samples in this block.
    pub n: usize,
    pub ears: Listener,
    /// Road speed, smoothed (m/s).
    pub speed: f32,
    /// Power over FTP.
    pub effort: f32,
    pub wet: f32,
    pub rain: f32,
    pub wind: f32,
    /// This moment's gust (m/s).
    pub gust: f32,
    pub trees: f32,
    pub daylight: f32,
    /// Air pushed past you by a car going by (m/s).
    pub buffet: f32,
}

impl<'a> Ctx<'a> {
    /// A context straight from a frame, unsmoothed (for tests).
    pub fn test(frame: &'a Frame, rate: f32, n: usize) -> Ctx<'a> {
        Ctx {
            frame,
            rate,
            n,
            ears: Listener::new(&frame.ears, frame.speed),
            speed: frame.speed,
            effort: frame.power / frame.ftp.max(50.0),
            wet: frame.wet,
            rain: frame.rain,
            wind: frame.wind,
            gust: 0.0,
            trees: frame.trees,
            daylight: frame.daylight,
            buffet: 0.0,
        }
    }
}

/// Your bike's sound off the walls beside you: as you pass a house it
/// comes back from that side, a few milliseconds late.
struct Walls {
    lines: [Delay; 2],
    delay: [Ramp; 2],
    gain: [Ramp; 2],
    lp: [OnePole; 2],
    held: [f32; 2],
}

impl Walls {
    fn new(rate: f32) -> Walls {
        let max = (rate * 0.2) as usize;
        Walls {
            lines: [Delay::new(max), Delay::new(max)],
            delay: [Ramp::new(rate * 0.03); 2],
            gain: [Ramp::new(0.0); 2],
            lp: [OnePole::new(5500.0, rate), OnePole::new(5500.0, rate)],
            held: [rate * 0.03; 2],
        }
    }

    fn control(&mut self, walls: [f32; 2], on: bool, rate: f32, n: usize) {
        for s in 0..2 {
            let d = walls[s];
            let (g, delay) = if on && d.is_finite() && d < 25.0 {
                let d = d.max(0.5);
                (0.8 / (1.0 + d / 2.5), 2.0 * d / SOUND * rate)
            } else {
                // Fades out where it was.
                (0.0, self.held[s])
            };
            // Glide the delay so a wall coming nearer doesn't warble.
            let k = coef(0.12, rate / n as f32);
            self.held[s] += (delay - self.held[s]) * k;
            self.delay[s].set(self.held[s], n);
            self.gain[s].set(g, n);
        }
    }
}

/// The ride's sound: give it frames, take stereo.
pub struct Engine {
    rate: f32,
    rng: Rng,
    frame: Frame,
    levels: Levels,
    layers: Layers,
    bank: Arc<Bank>,
    speed: f32,
    wet: f32,
    rain: f32,
    trees: f32,
    daylight: f32,
    gusts: weather::Gusts,
    bike: bike::Bike,
    rider: rider::Rider,
    world: world::World,
    around: around::Around,
    people: people::People,
    weather: weather::Weather,
    walls: Walls,
    space: Space,
    space_amount: f32,
    fader: mix::Fader,
    lv: [Ramp; 3],
    limiter: Limiter,
    dc: [DcBlock; 2],
    mono: [f32; BLOCK],
    bike_l: [f32; BLOCK],
    bike_r: [f32; BLOCK],
    world_l: [f32; BLOCK],
    world_r: [f32; BLOCK],
    send: [f32; BLOCK],
    /// Seconds rendered so far.
    pub time: f64,
}

impl Engine {
    /// A sound at `rate` samples a second, with every recording. The same
    /// `seed` gives the same sound for the same frames.
    pub fn new(rate: u32, seed: u64) -> Engine {
        Engine::with_bank(rate, seed, Arc::new(Bank::builtin()))
    }

    /// A sound with the recordings given (`Bank::empty()` for none).
    pub fn with_bank(rate: u32, seed: u64, bank: Arc<Bank>) -> Engine {
        let r = rate as f32;
        let block_rate = r / BLOCK as f32;
        let mut rng = Rng::new(seed);
        Engine {
            rate: r,
            world: world::World::new(r, block_rate, &mut rng),
            rng,
            frame: Frame::default(),
            levels: Levels::default(),
            layers: Layers::default(),
            bank,
            speed: 0.0,
            wet: 0.0,
            rain: 0.0,
            trees: 0.0,
            daylight: 1.0,
            gusts: weather::Gusts::new(block_rate),
            bike: bike::Bike::new(r),
            rider: rider::Rider::new(r, block_rate),
            around: around::Around::new(r, block_rate),
            people: people::People::new(r, block_rate),
            weather: weather::Weather::new(r),
            walls: Walls::new(r),
            space: Space::new(r),
            space_amount: 0.0,
            fader: mix::Fader::new(0.6, 1.2, r),
            lv: [Ramp::new(0.0); 3],
            limiter: Limiter::new(r),
            dc: [DcBlock::default(); 2],
            mono: [0.0; BLOCK],
            bike_l: [0.0; BLOCK],
            bike_r: [0.0; BLOCK],
            world_l: [0.0; BLOCK],
            world_r: [0.0; BLOCK],
            send: [0.0; BLOCK],
            time: 0.0,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// The latest frame. It holds until the next.
    pub fn set(&mut self, frame: Frame) -> Frame {
        self.fader.open(!frame.paused);
        std::mem::replace(&mut self.frame, frame)
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    pub fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    /// Plays only some layers (for listening to one alone).
    pub fn set_layers(&mut self, layers: Layers) {
        self.layers = layers;
        self.bike.parts = layers.bike;
        self.rider.wind_on = layers.wind;
        self.rider.breath_on = layers.breath;
        self.world.beds_on = layers.beds;
        self.world.calls_on = layers.calls;
        self.around.on = layers.sources;
        self.around.cars_on = layers.cars;
        self.people.on = layers.riders;
        self.weather.rain_on = layers.rain;
        self.weather.spray_on = layers.spray;
    }

    /// How hard the rider is breathing, 0 to 1.
    pub fn breathing(&self) -> f32 {
        self.rider.breathing()
    }

    /// Whether the freehub is ticking.
    pub fn coasting(&self) -> bool {
        self.bike.coasting()
    }

    /// Calls (birds, animals, bells) sounding now.
    pub fn calls(&self) -> usize {
        self.world.calls()
    }

    /// The places' shares now (farmland, town, jungle, alpine, coast).
    pub fn places(&self) -> [f32; 5] {
        self.world.fade.weights()
    }

    /// Fills interleaved stereo (left, right, left, …).
    pub fn render(&mut self, out: &mut [f32]) {
        for chunk in out.chunks_mut(BLOCK * 2) {
            let n = chunk.len() / 2;
            self.time += n as f64 / self.rate as f64;
            if self.fader.silent() {
                chunk.iter_mut().for_each(|x| *x = 0.0);
                continue;
            }
            self.block(n);
            let lv = &mut self.lv;
            lv[0].set(self.levels.master.clamp(0.0, 1.0), n);
            lv[1].set(self.levels.bike.clamp(0.0, 1.0), n);
            lv[2].set(self.levels.world.clamp(0.0, 1.0), n);
            for i in 0..n {
                let fade = self.fader.tick();
                let m = lv[0].tick() * fade;
                let b = lv[1].tick();
                let w = lv[2].tick();
                let l = (self.bike_l[i] * b + self.world_l[i] * w) * m;
                let r = (self.bike_r[i] * b + self.world_r[i] * w) * m;
                let (l, r) = self.limiter.tick(self.dc[0].tick(l), self.dc[1].tick(r));
                chunk[2 * i] = l;
                chunk[2 * i + 1] = r;
            }
        }
    }

    fn block(&mut self, n: usize) {
        let rate = self.rate;
        let dt = n as f32 / rate;
        let f = &self.frame;
        let k = |tau: f32| coef(tau, rate / n as f32);
        // The app's frames come at the screen's pace, with hitches: glide.
        self.speed += (f.speed.max(0.0) - self.speed) * k(0.12);
        self.wet += (f.wet.clamp(0.0, 1.0) - self.wet) * k(1.5);
        self.rain += (f.rain.clamp(0.0, 1.0) - self.rain) * k(2.0);
        self.trees += (f.trees.clamp(0.0, 1.0) - self.trees) * k(0.8);
        self.daylight += (f.daylight.clamp(0.0, 1.0) - self.daylight) * k(5.0);
        let gust = self.gusts.tick(f.wind, &mut self.rng, dt);
        let c = Ctx {
            frame: f,
            rate,
            n,
            ears: Listener::new(&f.ears, self.speed),
            speed: self.speed,
            effort: f.power.max(0.0) / f.ftp.max(50.0),
            wet: self.wet,
            rain: self.rain,
            wind: f.wind.max(0.0),
            gust,
            trees: self.trees,
            daylight: self.daylight,
            buffet: self.around.buffet,
        };
        let (mono, bl, br) = (
            &mut self.mono[..n],
            &mut self.bike_l[..n],
            &mut self.bike_r[..n],
        );
        let (wl, wr, send) = (
            &mut self.world_l[..n],
            &mut self.world_r[..n],
            &mut self.send[..n],
        );
        for x in [&mut *bl, &mut *br, &mut *wl, &mut *wr, &mut *send] {
            x.iter_mut().for_each(|v| *v = 0.0);
        }

        // You and your bike.
        self.bike.block(&c, &mut self.rng, mono);
        self.walls.control(f.walls, self.layers.walls, rate, n);
        for i in 0..n {
            let x = mono[i];
            // The bike is below and between your ears.
            bl[i] += x * 0.72;
            br[i] += x * 0.72;
            for s in 0..2 {
                self.walls.lines[s].push(x);
                let g = self.walls.gain[s].tick();
                let d = self.walls.delay[s].tick();
                if g > 1e-5 {
                    let y = self.walls.lp[s].lp(self.walls.lines[s].read(d)) * g;
                    let (near, far) = if s == 0 {
                        (&mut bl[i], &mut br[i])
                    } else {
                        (&mut br[i], &mut bl[i])
                    };
                    *near += y * 0.85;
                    *far += y * 0.3;
                }
            }
        }
        self.rider.block(&c, &mut self.rng, bl, br);
        self.weather.spray(&c, &mut self.rng, bl, br);

        // The world around you.
        let bank = &*self.bank;
        self.world.block(&c, bank, &mut self.rng, wl, wr, send);
        self.around
            .block(&c, &mut self.world, bank, &mut self.rng, wl, wr, send);
        self.people.block(&c, &mut self.rng, wl, wr);
        self.weather.rain(&c, &mut self.rng, wl, wr);

        // The space: streets and woods answer back; open fields hardly.
        let places = self.world.fade.weights();
        let target = if self.layers.space {
            0.25 + 0.9 * places[world::TOWN] + 0.6 * places[world::JUNGLE] + 0.5 * self.trees
        } else {
            0.0
        };
        self.space_amount += (target - self.space_amount) * k(1.0);
        let amt = self.space_amount * 0.35;
        if amt > 1e-4 {
            for i in 0..n {
                let (a, b) = self.space.tick(send[i] + mono[i] * 0.04);
                wl[i] += a * amt;
                wr[i] += b * amt;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Engine {
        Engine::with_bank(48_000, 1, Arc::new(Bank::empty()))
    }

    fn ride() -> Frame {
        Frame {
            speed: 9.0,
            cadence: 90.0,
            power: 220.0,
            places: Places {
                farmland: 1.0,
                ..Places::default()
            },
            ..Frame::default()
        }
    }

    #[test]
    fn renders_finite_bounded_stereo() {
        let mut e = engine();
        e.set(ride());
        let mut buf = vec![0.0f32; 48_000 * 2];
        for _ in 0..3 {
            e.render(&mut buf);
            assert!(buf.iter().all(|x| x.is_finite() && x.abs() < 1.0));
        }
        let rms = (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt();
        assert!(rms > 0.005, "{rms}");
    }

    #[test]
    fn pause_fades_to_silence_and_back_without_a_step() {
        let mut e = engine();
        e.set(ride());
        let mut buf = vec![0.0f32; 48_000 * 2];
        e.render(&mut buf);
        e.set(Frame {
            paused: true,
            ..ride()
        });
        let mut fade = vec![0.0f32; 48_000 * 2];
        e.render(&mut fade);
        // Silent within the fade's 0.6 s.
        assert!(fade[(48_000 * 2 * 7 / 10)..].iter().all(|x| *x == 0.0));
        e.set(ride());
        let mut back = vec![0.0f32; 4_800 * 2];
        e.render(&mut back);
        // Coming back starts from nothing and grows.
        let head = back[..200].iter().map(|x| x.abs()).fold(0.0, f32::max);
        assert!(head < 0.005, "{head}");
    }

    #[test]
    fn levels_turn_layers_down() {
        let loud = |levels: Levels| {
            let mut e = engine();
            e.set(ride());
            e.set_levels(levels);
            let mut buf = vec![0.0f32; 48_000 * 2];
            e.render(&mut buf);
            e.render(&mut buf);
            (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt()
        };
        let all = loud(Levels::default());
        let quiet = loud(Levels {
            master: 0.2,
            ..Levels::default()
        });
        let no_bike = loud(Levels {
            bike: 0.0,
            ..Levels::default()
        });
        assert!((quiet / all - 0.25).abs() < 0.05, "{all} {quiet}");
        assert!(no_bike < all * 0.6);
        assert_eq!(
            loud(Levels {
                master: 0.0,
                ..Levels::default()
            }),
            0.0
        );
    }

    #[test]
    fn a_wall_beside_you_sounds_back() {
        let render = |walls: [f32; 2]| {
            let mut e = engine();
            e.set_layers(Layers {
                bike: bike::Parts::default(),
                walls: true,
                ..Layers::none()
            });
            e.set(Frame { walls, ..ride() });
            let mut buf = vec![0.0f32; 48_000 * 2];
            e.render(&mut buf);
            let side = |o: usize| {
                buf[24_000..]
                    .iter()
                    .skip(o)
                    .step_by(2)
                    .map(|x| x * x)
                    .sum::<f32>()
            };
            (side(0), side(1))
        };
        let (l0, r0) = render([f32::INFINITY; 2]);
        let (l1, r1) = render([3.0, f32::INFINITY]);
        assert!((l0 - r0).abs() < l0 * 0.01);
        assert!(l1 > r1 * 1.08, "{l1} {r1}");
    }

    #[test]
    fn shifts_play_once_per_step() {
        let mut e = engine();
        e.set_layers(Layers {
            bike: bike::Parts {
                shifts: true,
                ..Layers::none().bike
            },
            ..Layers::none()
        });
        let g = |cog| Some(Gear { ring: 50, cog });
        e.set(Frame {
            gear: g(17),
            shifts: 4,
            ..ride()
        });
        let mut buf = vec![0.0f32; 48_000];
        e.render(&mut buf);
        assert!(buf.iter().all(|x| *x == 0.0), "no shift at the start");
        e.set(Frame {
            gear: g(19),
            shifts: 5,
            ..ride()
        });
        e.render(&mut buf);
        assert!(buf.iter().any(|x| x.abs() > 0.01));
    }
}
