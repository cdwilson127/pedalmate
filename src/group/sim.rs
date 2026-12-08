//! Simulated riders for the benchmark (`--riders`): a crowd that rides
//! round you and sends updates like the network would, so the store, its
//! smoothing and the drawing all work as they will with real riders.

use super::riders::{Dress, Update};
use super::two_way::{lane_of, Side};
use relay_wire::CLUBS;

/// How the crowd is placed (`--layout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// All within 15 m of you, passing each other: the worst case.
    Bunch,
    /// Strung out over 300 m ahead.
    Spread,
}

impl Layout {
    pub fn parse(s: &str) -> Option<Layout> {
        match s {
            "bunch" => Some(Layout::Bunch),
            "spread" => Some(Layout::Spread),
            _ => None,
        }
    }
}

/// Whether everyone looks like you (`--kit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kits {
    Same,
    Mixed,
}

impl Kits {
    pub fn parse(s: &str) -> Option<Kits> {
        match s {
            "same" => Some(Kits::Same),
            "mixed" => Some(Kits::Mixed),
            _ => None,
        }
    }
}

/// Seconds between one rider's updates (the relay sends two a second).
const SEND_EVERY: f64 = 0.5;

struct Sim {
    id: u32,
    dress: Dress,
    /// Metres ahead of you: `centre + sway * sin(rate * t + phase)`.
    centre: f64,
    sway: f64,
    rate: f64,
    phase: f64,
    lane: f64,
    /// Riding the other way (see `Crowd::with_oncoming`).
    back: bool,
    watts: f32,
    cadence: f32,
}

pub struct Crowd {
    riders: Vec<Sim>,
    t: f64,
    next_send: f64,
}

/// Small deterministic random numbers (0..1), so a run is the same each time.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f64 / (1u64 << 24) as f64
    }

    pub(super) fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }

    pub(super) fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[(self.next() * from.len() as f64) as usize % from.len()]
    }
}

/// Names for the simulated riders, a few long on purpose so the HUD's
/// truncation is always exercised.
const NAMES: [&str; 12] = [
    "Anna",
    "Ben",
    "Carla",
    "Dev",
    "Wilhelmina Featherstonehaugh-Marlborough",
    "Eli",
    "Fatima",
    "Guillermo Rodriguez de la Fuente",
    "Hana",
    "Ivo",
    "Jo",
    "The Fastest Rider In The Whole Wide Valley",
];

/// The name of simulated rider `id`.
pub fn name(id: u32) -> String {
    let base = NAMES[id as usize % NAMES.len()];
    match id as usize / NAMES.len() {
        0 => base.to_string(),
        n => format!("{base} {}", n + 1),
    }
}

pub(super) const COLOURS: [[u8; 3]; 10] = [
    [200, 40, 40],
    [30, 90, 200],
    [240, 200, 30],
    [40, 160, 80],
    [250, 250, 250],
    [20, 20, 24],
    [230, 110, 30],
    [150, 60, 180],
    [40, 190, 200],
    [230, 90, 150],
];

impl Crowd {
    pub fn new(n: usize, layout: Layout, kits: Kits) -> Crowd {
        let mut dice = Dice(0x5eed_1234_abcd_0001);
        let riders = (0..n)
            .map(|i| {
                let (centre, sway, rate) = match layout {
                    // In and out of the bunch, each at their own pace:
                    // never further back than 6 m (further is behind the
                    // camera and not drawn) nor ahead than 15 m.
                    Layout::Bunch => (
                        dice.between(-0.5, 9.5),
                        dice.between(1.5, 5.0),
                        dice.between(0.15, 0.5),
                    ),
                    Layout::Spread => (
                        300.0 * (i as f64 + 0.5) / n as f64,
                        dice.between(1.0, 3.0),
                        dice.between(0.05, 0.2),
                    ),
                };
                let dress = match kits {
                    Kits::Same => Dress::default(),
                    Kits::Mixed => {
                        let jersey = Some(dice.pick(&COLOURS));
                        let kit = Some([0; 4].map(|_| dice.pick(&COLOURS)));
                        let paint = Some(dice.pick(&COLOURS));
                        let (bike, look) = super::crowd_look(dice.next(), dice.pick(&COLOURS));
                        let dress = Dress {
                            jersey,
                            kit,
                            paint,
                            bike: Some(bike),
                            look,
                            club: 0,
                            workout: false,
                        };
                        // About a third wear a club's kit, as they would
                        // arrive from the relay.
                        if dice.next() < 0.33 {
                            let kit = relay_wire::Kit {
                                wheels: dress.look.wheels,
                                ..dice.pick(&CLUBS).kit(super::bike_id(dress.bike))
                            };
                            super::dress_of(Some(kit))
                        } else {
                            dress
                        }
                    }
                };
                Sim {
                    id: i as u32,
                    dress,
                    centre,
                    sway,
                    rate,
                    phase: dice.between(0.0, std::f64::consts::TAU),
                    lane: -2.8 + 5.6 * ((i * 7) % 11) as f64 / 10.0,
                    back: false,
                    watts: dice.between(150.0, 350.0) as f32,
                    cadence: dice.between(80.0, 100.0) as f32,
                }
            })
            .collect();
        Crowd {
            riders,
            t: 0.0,
            next_send: 0.0,
        }
    }

    /// How many riders.
    pub fn size(&self) -> usize {
        self.riders.len()
    }

    /// Send `n` of the riders (the first ones) the other way: facing back
    /// up the road, in the other lane (`--oncoming`). They stay where they
    /// are relative to you, so a bunch stays a worst case.
    pub fn with_oncoming(mut self, n: usize, side: Side) -> Crowd {
        for (i, r) in self.riders.iter_mut().take(n).enumerate() {
            r.back = true;
            r.lane = lane_of(i as u16, true, side);
        }
        self
    }

    /// Move on `dt` seconds with you at `me` metres going `speed`. When
    /// it is time, every rider's update is added to `out`.
    pub fn step(&mut self, dt: f64, me: f64, speed: f64, out: &mut Vec<(Update, Dress)>) {
        self.t += dt;
        if self.t < self.next_send {
            return;
        }
        self.next_send = self.t + SEND_EVERY;
        let t = self.t;
        out.extend(self.riders.iter().map(|r| {
            let a = r.rate * t + r.phase;
            let u = Update {
                id: r.id,
                d: me + r.centre + r.sway * a.sin(),
                lateral: r.lane + 0.4 * (a * 0.7).sin(),
                back: r.back,
                speed: (speed + r.sway * r.rate * a.cos()).max(0.0),
                power: r.watts * (1.0 + 0.15 * a.sin() as f32),
                cadence: r.cadence,
                paused: false,
                held: false,
                age_ms: 0.0,
            };
            (u, r.dress)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Bike;

    /// Every rider's position over a minute, metres ahead of `me = 1000`.
    fn offsets(layout: Layout, n: usize) -> Vec<(f64, f64)> {
        let mut c = Crowd::new(n, layout, Kits::Same);
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for _ in 0..600 {
            out.clear();
            c.step(0.1, 1000.0, 8.0, &mut out);
            seen.extend(out.iter().map(|(u, _)| (u.d - 1000.0, u.speed)));
        }
        seen
    }

    #[test]
    fn a_bunch_stays_within_the_camera_and_15_m() {
        let seen = offsets(Layout::Bunch, 20);
        assert!(seen.len() >= 20 * 100, "updates twice a second each");
        for (d, speed) in seen {
            assert!((-6.0..=15.0).contains(&d), "{d}");
            assert!(speed >= 0.0);
        }
    }

    #[test]
    fn a_spread_covers_300_m_and_the_riders_vary() {
        let seen = offsets(Layout::Spread, 20);
        let (lo, hi) = seen.iter().fold((f64::MAX, f64::MIN), |(l, h), (d, _)| {
            (l.min(*d), h.max(*d))
        });
        assert!(lo >= -3.0 && hi <= 303.0 && hi > 270.0, "{lo} {hi}");
        let speeds: Vec<f64> = seen.iter().map(|s| s.1).collect();
        assert!(speeds.iter().any(|s| (s - 8.0).abs() > 0.3), "speeds vary");
    }

    #[test]
    fn mixed_kits_differ_and_the_same_leave_it_to_you() {
        let (mut out, mut same) = (Vec::new(), Vec::new());
        Crowd::new(20, Layout::Bunch, Kits::Mixed).step(0.1, 0.0, 8.0, &mut out);
        Crowd::new(20, Layout::Bunch, Kits::Same).step(0.1, 0.0, 8.0, &mut same);
        assert_eq!(out.len(), 20);
        let jerseys: std::collections::HashSet<_> = out.iter().map(|(_, d)| d.jersey).collect();
        assert!(jerseys.len() > 5);
        assert!(out.iter().any(|(_, d)| d.bike == Some(Bike::Classic)));
        assert!(out.iter().any(|(_, d)| d.bike == Some(Bike::Aero)));
        assert!(same.iter().all(|(_, d)| *d == Dress::default()));
    }

    /// A mixed crowd wears the whole catalogue (locks are for you): every
    /// frame, every wheel set and most designs turn up among 200 riders,
    /// and a same crowd stays plain.
    #[test]
    fn mixed_crowds_wear_the_whole_catalogue() {
        let mut out = Vec::new();
        Crowd::new(200, Layout::Bunch, Kits::Mixed).step(0.1, 0.0, 8.0, &mut out);
        let frames: std::collections::HashSet<_> = out.iter().map(|(_, d)| d.bike).collect();
        assert!(frames.contains(&Some(Bike::Climbing)), "{frames:?}");
        assert_eq!(frames.len(), 3);
        // Club riders take the club's design (plain, today).
        let free: Vec<_> = out.iter().filter(|(_, d)| d.club == 0).collect();
        let designs: std::collections::HashSet<_> =
            free.iter().map(|(_, d)| d.look.design).collect();
        assert_eq!(designs.len(), crate::catalogue::DESIGNS.len());
        let wheels: std::collections::HashSet<_> = out.iter().map(|(_, d)| d.look.wheels).collect();
        assert_eq!(wheels.len(), crate::catalogue::WHEELS.len(), "{wheels:?}");
        assert!(free
            .iter()
            .all(|(_, d)| d.look.second != [0; 3] || d.look.design == 0));
        // Club riders keep their wheels.
        assert!(out
            .iter()
            .filter(|(_, d)| d.club != 0)
            .all(|(_, d)| d.look.wheels.is_some()));
    }

    #[test]
    fn mixed_kits_hand_some_riders_a_club() {
        let mut out = Vec::new();
        Crowd::new(30, Layout::Bunch, Kits::Mixed).step(0.1, 0.0, 8.0, &mut out);
        let clubbed: Vec<_> = out.iter().filter(|(_, d)| d.club != 0).collect();
        assert!(
            (5..=20).contains(&clubbed.len()),
            "about a third of 30: {}",
            clubbed.len()
        );
        for (_, d) in clubbed {
            let club = relay_wire::club_of(d.club).expect("a known club");
            assert_eq!(d.jersey, Some(club.jersey), "{}", club.name);
        }
        let mut same = Vec::new();
        Crowd::new(30, Layout::Bunch, Kits::Same).step(0.1, 0.0, 8.0, &mut same);
        assert!(same.iter().all(|(_, d)| d.club == 0));
    }

    #[test]
    fn oncoming_riders_face_back_in_the_other_lane_and_stay_in_the_bunch() {
        let mut c = Crowd::new(20, Layout::Bunch, Kits::Same).with_oncoming(10, Side::Right);
        let mut out = Vec::new();
        c.step(0.1, 1000.0, 8.0, &mut out);
        assert_eq!(out.len(), 20);
        assert_eq!(out.iter().filter(|(u, _)| u.back).count(), 10);
        for (u, _) in &out {
            assert!((u.d - 1000.0).abs() < 16.0);
            if u.back {
                assert!(u.lateral < 0.0 || u.lateral.abs() < 0.8, "{}", u.lateral);
            }
        }
        let keep_left = Crowd::new(20, Layout::Bunch, Kits::Same).with_oncoming(20, Side::Left);
        assert!(keep_left.riders.iter().all(|r| r.back && r.lane > 0.0));
    }

    #[test]
    fn updates_come_twice_a_second() {
        let mut c = Crowd::new(3, Layout::Bunch, Kits::Same);
        let mut out = Vec::new();
        for _ in 0..100 {
            c.step(0.05, 0.0, 8.0, &mut out);
        }
        // 5 s at two a second: 10 or 11 rounds of 3.
        assert!((30..=33).contains(&out.len()), "{}", out.len());
    }
}
