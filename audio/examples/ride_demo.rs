//! Renders the two-minute demo ride and a set of listening clips (each
//! part of the sound alone) to WAV files, and reports how long the sound
//! takes to make.
//!
//! cargo run --release -p pedalmate-audio --example ride_demo -- <folder>

use std::sync::Arc;
use std::time::Instant;

use pedalmate_audio::bike::Parts;
use pedalmate_audio::demo::{self, Road};
use pedalmate_audio::{
    wav, Bank, Car, Engine, Frame, Gear, Layers, OtherRider, Places, Pose, Source, SourceKind,
    Surface,
};

const RATE: u32 = 48_000;
/// A typical sound card's buffer.
const DEVICE_BLOCK: usize = 512;

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "ride-sound".to_string());
    std::fs::create_dir_all(&dir).expect("make the output folder");
    let started = Instant::now();
    let bank = Arc::new(Bank::builtin());
    println!(
        "recordings decoded in {:.0} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );

    // The ride.
    let mut e = Engine::with_bank(RATE, 7, bank.clone());
    let mut ride = demo::Ride::new();
    let mut out = Vec::with_capacity((demo::LENGTH as usize + 1) * RATE as usize * 2);
    let mut buf = vec![0.0f32; DEVICE_BLOCK * 2];
    let mut times = Vec::new();
    let mut next_frame = 0.0f64;
    let total = (demo::LENGTH as f64 * RATE as f64) as usize;
    let mut done = 0usize;
    while done < total {
        let t = done as f64 / RATE as f64;
        while t >= next_frame {
            e.set(ride.frame(1.0 / 60.0));
            next_frame += 1.0 / 60.0;
        }
        let tick = Instant::now();
        e.render(&mut buf);
        times.push(tick.elapsed().as_secs_f64() * 1e6);
        out.extend_from_slice(&buf);
        done += DEVICE_BLOCK;
    }
    std::fs::write(format!("{dir}/ride.wav"), wav::stereo16(&out, RATE)).expect("write the ride");
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p99 = sorted[sorted.len() * 99 / 100];
    let worst = sorted[sorted.len() - 1];
    let budget = DEVICE_BLOCK as f64 / RATE as f64 * 1e6;
    println!(
        "ride: {:.0} s; per {DEVICE_BLOCK}-sample block ({budget:.0} us of sound): mean {mean:.0} us, 99th percentile {p99:.0} us, worst {worst:.0} us ({:.1} % of one core on average)",
        demo::LENGTH,
        mean / budget * 100.0
    );
    report_levels("ride", &out);

    for clip in clips() {
        let mut e = Engine::with_bank(RATE, 11, bank.clone());
        e.set_layers(clip.layers);
        let n = (clip.secs * RATE as f32) as usize;
        let mut out = Vec::with_capacity(n * 2);
        let mut buf = vec![0.0f32; 800 * 2];
        let mut t = 0.0f32;
        let mut s = 0.0f32;
        while out.len() < n * 2 {
            let mut f = (clip.scene)(t, s);
            s += f.speed / 60.0;
            t += 1.0 / 60.0;
            if f.ears == Pose::default() {
                let (p, fwd, _) = Road::at(s);
                f.ears = Pose {
                    pos: [p[0], 1.6, p[2]],
                    forward: fwd,
                };
            }
            e.set(f);
            e.render(&mut buf);
            out.extend_from_slice(&buf);
        }
        // Fade the last half second so clips end cleanly.
        let fade = (RATE as usize / 2).min(out.len() / 4);
        let len = out.len() / 2;
        for i in 0..fade {
            let g = i as f32 / fade as f32;
            out[2 * (len - 1 - i)] *= g;
            out[2 * (len - 1 - i) + 1] *= g;
        }
        std::fs::write(
            format!("{dir}/{}.wav", clip.name),
            wav::stereo16(&out, RATE),
        )
        .expect("write a clip");
        report_levels(clip.name, &out);
    }
    println!("done in {:.1} s", started.elapsed().as_secs_f64());
}

fn report_levels(name: &str, x: &[f32]) {
    let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!(
        "  {name:<14} rms {:6.1} dBFS, peak {:6.1} dBFS",
        20.0 * rms.log10(),
        20.0 * (peak as f64).log10()
    );
}

struct Clip {
    name: &'static str,
    secs: f32,
    layers: Layers,
    /// The frame at time t with s metres ridden.
    scene: fn(f32, f32) -> Frame,
}

fn ramp(t: f32, a: f32, b: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn only(f: impl FnOnce(&mut Layers)) -> Layers {
    let mut l = Layers::none();
    f(&mut l);
    l
}

fn world_only() -> Layers {
    only(|l| {
        l.beds = true;
        l.calls = true;
        l.space = true;
    })
}

fn place(p: Places) -> Frame {
    Frame {
        speed: 6.0,
        cadence: 80.0,
        power: 150.0,
        places: p,
        ..Frame::default()
    }
}

fn clips() -> Vec<Clip> {
    vec![
        Clip {
            name: "wind",
            secs: 18.0,
            layers: only(|l| l.wind = true),
            scene: |t, _| Frame {
                // 0 to 60 km/h and back.
                speed: 16.7 * ramp(t, 0.5, 12.0) * (1.0 - ramp(t, 13.0, 17.5)),
                wind: 2.0,
                ..Frame::default()
            },
        },
        Clip {
            name: "tyres",
            secs: 21.0,
            layers: only(|l| {
                l.bike.tyres = true;
                l.spray = true;
            }),
            scene: |t, _| {
                let k = (t / 3.5) as usize;
                Frame {
                    speed: 9.0,
                    cadence: 88.0,
                    power: 200.0,
                    surface: *Surface::ALL.get(k).unwrap_or(&Surface::Asphalt),
                    wet: if k >= 5 { 0.9 } else { 0.0 },
                    ..Frame::default()
                }
            },
        },
        Clip {
            name: "freehub",
            secs: 13.0,
            layers: only(|l| {
                l.bike.tyres = true;
                l.bike.freehub = true;
                l.bike.chain = true;
            }),
            scene: |t, _| {
                let pedal = t > 10.5;
                Frame {
                    speed: 13.0 - 10.0 * ramp(t, 0.5, 10.0),
                    cadence: if pedal { 60.0 } else { 0.0 },
                    power: if pedal { 120.0 } else { 0.0 },
                    gear: Some(Gear { ring: 34, cog: 21 }),
                    ..Frame::default()
                }
            },
        },
        Clip {
            name: "shifts",
            secs: 12.0,
            layers: only(|l| {
                l.bike.tyres = true;
                l.bike.chain = true;
                l.bike.shifts = true;
            }),
            scene: |t, _| {
                let cogs = [17u8, 15, 14, 13, 14, 15, 17, 19, 21, 19];
                let k = ((t / 1.1) as usize).min(cogs.len() - 1);
                Frame {
                    speed: 8.5,
                    cadence: 90.0,
                    power: 220.0,
                    gear: Some(Gear {
                        ring: 50,
                        cog: cogs[k],
                    }),
                    shifts: k as u32,
                    ..Frame::default()
                }
            },
        },
        Clip {
            name: "breathing",
            secs: 40.0,
            layers: only(|l| l.breath = true),
            scene: |t, _| Frame {
                speed: 8.0,
                cadence: 90.0,
                // Easy, then threshold, then flat out, then easing off.
                power: match t {
                    t if t < 10.0 => 150.0,
                    t if t < 20.0 => 245.0,
                    t if t < 30.0 => 340.0,
                    _ => 120.0,
                },
                ftp: 250.0,
                ..Frame::default()
            },
        },
        Clip {
            name: "farmland",
            secs: 25.0,
            layers: world_only(),
            scene: |_, _| {
                place(Places {
                    farmland: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "town",
            secs: 25.0,
            layers: world_only(),
            scene: |_, _| {
                place(Places {
                    town: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "jungle",
            secs: 25.0,
            layers: world_only(),
            scene: |_, _| Frame {
                trees: 0.8,
                ..place(Places {
                    jungle: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "alpine",
            secs: 25.0,
            layers: world_only(),
            scene: |_, _| Frame {
                wind: 6.0,
                trees: 0.4,
                ..place(Places {
                    alpine: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "coast",
            secs: 25.0,
            layers: world_only(),
            scene: |_, s| Frame {
                wind: 5.0,
                sources: vec![Source {
                    id: 1,
                    kind: SourceKind::Shore,
                    pos: Road::beside(s, -45.0, -3.0),
                }],
                ..place(Places {
                    coast: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "night",
            secs: 20.0,
            layers: world_only(),
            scene: |_, _| Frame {
                daylight: 0.0,
                ..place(Places {
                    farmland: 0.6,
                    jungle: 0.4,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "church",
            secs: 40.0,
            layers: only(|l| {
                l.sources = true;
                l.calls = true;
                l.space = true;
            }),
            scene: |_, _| Frame {
                speed: 5.0,
                sources: vec![Source {
                    id: 1,
                    kind: SourceKind::Church,
                    pos: Road::beside(160.0, -70.0, 20.0),
                }],
                ..place(Places {
                    town: 1.0,
                    ..Places::default()
                })
            },
        },
        Clip {
            name: "cars",
            secs: 16.0,
            layers: only(|l| {
                l.cars = true;
                l.space = true;
                l.wind = true;
            }),
            scene: |t, s| {
                // One the other way at 4 s, one overtaking at 11 s.
                let me = 7.0;
                let a = s + (4.0 - t) * (13.9 + me);
                let b = s + (t - 11.0) * (15.5 - me);
                let (_, fa, _) = Road::at(a.max(0.0));
                let (_, fb, _) = Road::at(b.max(0.0));
                Frame {
                    speed: me,
                    cars: vec![
                        Car {
                            id: 1,
                            pos: Road::beside(a.max(0.0), 3.6, 0.6),
                            vel: [-fa[0] * 13.9, 0.0, -fa[2] * 13.9],
                        },
                        Car {
                            id: 2,
                            pos: Road::beside(b.max(0.0), 1.9, 0.6),
                            vel: [fb[0] * 15.5, 0.0, fb[2] * 15.5],
                        },
                    ],
                    ..place(Places {
                        town: 1.0,
                        ..Places::default()
                    })
                }
            },
        },
        Clip {
            name: "rider-passing",
            secs: 12.0,
            layers: only(|l| l.riders = true),
            scene: |t, s| {
                let me = 8.0;
                let them = s + (t - 6.0) * 3.0;
                let (_, f, _) = Road::at(them.max(0.0));
                let coasting = t > 4.0 && t < 9.5;
                Frame {
                    speed: me,
                    riders: vec![OtherRider {
                        id: 9,
                        pos: Road::beside(them.max(0.0), 1.3, 0.9),
                        vel: [f[0] * 11.0, 0.0, f[2] * 11.0],
                        cadence: if coasting { 0.0 } else { 95.0 },
                        coasting,
                    }],
                    ..Frame::default()
                }
            },
        },
        Clip {
            name: "rain",
            secs: 16.0,
            layers: only(|l| {
                l.rain = true;
                l.spray = true;
                l.bike.tyres = true;
            }),
            scene: |t, _| Frame {
                speed: 8.0,
                cadence: 85.0,
                power: 180.0,
                rain: ramp(t, 0.5, 8.0),
                wet: ramp(t, 1.0, 10.0),
                trees: 0.3,
                ..Frame::default()
            },
        },
        Clip {
            name: "stream",
            secs: 16.0,
            layers: only(|l| {
                l.sources = true;
                l.space = true;
            }),
            scene: |_, _| Frame {
                speed: 6.0,
                sources: vec![Source {
                    id: 1,
                    kind: SourceKind::Stream,
                    pos: Road::beside(48.0, 0.0, -2.0),
                }],
                ..Frame::default()
            },
        },
        Clip {
            name: "houses",
            secs: 14.0,
            layers: only(|l| {
                l.bike = Parts::default();
                l.walls = true;
                l.wind = true;
            }),
            scene: |_, s| {
                // Walls on one side or the other, with gaps: listen for
                // the tyres coming back off them.
                let k = (s / 14.0) as i32;
                let walls = match k % 4 {
                    0 => [f32::INFINITY, f32::INFINITY],
                    1 => [4.0, f32::INFINITY],
                    2 => [f32::INFINITY, 5.0],
                    _ => [4.5, 5.5],
                };
                Frame {
                    speed: 8.5,
                    cadence: 88.0,
                    power: 190.0,
                    walls,
                    ..Frame::default()
                }
            },
        },
    ]
}
