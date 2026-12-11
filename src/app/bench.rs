//! The benchmark (`--bench`): timing each frame and part of the 3D view,
//! and the report printed at the end.

use super::*;
use crate::group::bots::{Bots, Me};
use crate::group::sim::{Crowd, Kits, Layout};

/// The virtual riders `--bots N` gives: the card's three for 3, else N of
/// the mixed-ability ones whatever real riders are about.
fn bots_for(n: usize) -> Bots {
    if n == 3 {
        Bots::new(bots_seed())
    } else {
        Bots::filling(bots_seed(), n, false)
    }
}

/// A different set each ride.
pub(super) fn bots_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |t| t.as_nanos() as u64)
}

/// The value after `name` on the command line, or stop with `why`.
fn arg_value<T>(
    args: &[String],
    name: &str,
    parse: impl Fn(&str) -> Option<T>,
    why: &str,
) -> Option<T> {
    let i = args.iter().position(|a| a == name)?;
    let value = args.get(i + 1).map(String::as_str).unwrap_or("");
    match parse(value) {
        Some(v) => Some(v),
        None => {
            eprintln!("pedalmate: {name} {value:?}: {why}");
            std::process::exit(2);
        }
    }
}

impl App {
    /// The command-line switches that shape a benchmark run (and a demo ride):
    /// `--quality low|medium|high` (this run only, not saved), `--cap N`,
    /// `--riders N`, `--layout bunch|spread`, `--kit same|mixed` and, for
    /// `--bench`, `--repeat N`.
    pub(super) fn run_args(&mut self, args: &[String]) {
        let positive = |v: &str| v.parse::<usize>().ok().filter(|&n| n > 0);
        self.quality_arg = arg_value(
            args,
            "--quality",
            |v| match v {
                "low" => Some(crate::gfx::Quality::Low),
                "medium" => Some(crate::gfx::Quality::Medium),
                "high" => Some(crate::gfx::Quality::High),
                _ => None,
            },
            "use low, medium or high",
        );
        self.cap_arg = arg_value(args, "--cap", positive, "use a number of riders, 1 or more");
        let layout = arg_value(args, "--layout", Layout::parse, "use bunch or spread");
        let kits = arg_value(args, "--kit", Kits::parse, "use same or mixed");
        // `--relay ws://host:port/v1`: ride with that server for this run.
        self.relay_arg = arg_value(
            args,
            "--relay",
            |v| {
                crate::group::net::parse_server(v)
                    .is_ok()
                    .then(|| v.to_string())
            },
            "use a server address like ws://127.0.0.1:9100/v1",
        );
        // `--bots N`: N virtual riders on every ride (3 is the card's three).
        if let Some(n) = arg_value(
            args,
            "--bots",
            |v| v.parse::<usize>().ok().filter(|n| (1..=10).contains(n)),
            "use a number of virtual riders, 1 to 10",
        ) {
            self.bots_arg = Some(n);
            self.bots = Some(bots_for(n));
        }
        let mut note = String::new();
        if let Some(n) = arg_value(args, "--riders", positive, "use a number of riders") {
            // `--oncoming N`: N of them ride the other way.
            let oncoming =
                arg_value(args, "--oncoming", positive, "use a number of riders").unwrap_or(0);
            self.crowd = Some(
                Crowd::new(
                    n,
                    layout.unwrap_or(Layout::Bunch),
                    kits.unwrap_or(Kits::Same),
                )
                .with_oncoming(oncoming, self.store.settings.side()),
            );
            note = format!(
                "{n} simulated riders{}, {} layout, {} kit",
                if oncoming > 0 {
                    format!(" ({} oncoming)", oncoming.min(n))
                } else {
                    String::new()
                },
                if layout == Some(Layout::Spread) {
                    "spread"
                } else {
                    "bunch"
                },
                if kits == Some(Kits::Mixed) {
                    "mixed"
                } else {
                    "same"
                },
            );
        }
        // `--reactions`: the simulated riders speak, one reaction a second.
        if args.iter().any(|a| a == "--reactions") && self.crowd.is_some() {
            self.react.sim = true;
            note += ", reactions";
        }
        if let Some(n) = self.bots_arg {
            if !note.is_empty() {
                note += ", ";
            }
            note += &format!("{n} virtual riders");
        }
        if note.is_empty() {
            if let Some(url) = &self.relay_arg {
                note = format!("riders from the relay at {url}");
            }
        }
        if let Some(n) = arg_value(args, "--repeat", positive, "use a number of runs") {
            if let Some(b) = &mut self.bench {
                b.repeat = n as u32;
            }
        }
        if let Some(b) = &mut self.bench {
            b.crowd = note;
        }
    }

    /// Move the simulated riders on `dt` seconds: they send updates, the
    /// store eases them to a position each frame.
    pub(super) fn step_crowd(&mut self, dt: f64) {
        self.keep_virtual_riders();
        let route = &self.routes[self.route_idx];
        self.others
            .set_lap((route.shape() == route::Shape::Loop).then_some(route.length));
        if let Some(c) = &mut self.crowd {
            let mut updates = Vec::new();
            c.step(dt, self.ride.route_pos(), self.ride.speed, &mut updates);
            for (u, dress) in updates {
                self.others.apply(u, dress);
                self.others.set_name(u.id, &crate::group::sim::name(u.id));
            }
        }
        if let Some(bots) = &mut self.bots {
            let you = Me {
                d: self.ride.route_pos(),
                speed: self.ride.speed,
                forward: !self.ride.going_back,
                length: route.length,
                lap: route.shape() == route::Shape::Loop,
            };
            if !bots.placed() {
                bots.place(you, self.others.real_spots());
            }
            let rolling = self.ride.state == ride::State::Running;
            if rolling {
                bots.step(
                    dt,
                    you,
                    self.others.human_motion(),
                    self.others.real_spots(),
                    |d| route.grade(d),
                );
            }
            for r in bots.riders(rolling) {
                self.others.apply_virtual(r.update, r.dress, r.name);
            }
            for id in bots.drain_gone() {
                self.others.remove(id);
            }
        }
        self.others.set_me(self.ride.route_pos());
        self.others.step(dt);
    }

    /// The virtual riders go with the ride (`--bots N` gives the next ride
    /// N more, the Fill setting its own once the ride is up).
    pub(super) fn end_bots(&mut self) {
        self.bots = self.bots_arg.map(bots_for);
        self.bots_declined = false;
        self.others.clear_virtual();
    }

    /// How long to wait before drawing the next frame while riding: what is
    /// left of this frame's share of a second under the frame-rate limit, or
    /// nothing when there is no limit (the screen's own rate).
    /// Record one benchmark frame; at the end print the results and quit.
    pub(super) fn bench_frame(
        &mut self,
        ctx: &egui::Context,
        gpu_ms: Option<[f32; crate::gfx::STAGES]>,
        size: (f32, f32),
        scale: f32,
    ) {
        let Some(b) = &mut self.bench else { return };
        ctx.request_repaint();
        let now = Instant::now();
        let elapsed = now.duration_since(b.start).as_secs_f64();
        // What reached the graphics card in the frame just shown.
        let mut events = self.gpu.take_events();
        let checkpoint = b.checkpoint.take();
        if elapsed < b.warm_up {
            if let Some(ms) = checkpoint {
                events.push(format!("the ride checkpoint was saved ({ms:.0} ms)"));
            }
            // Once the land is there, a frame much slower than the rest is a
            // stutter worth reporting, though not measured with the rest.
            if self.gpu.land_ready() {
                let ms = now.duration_since(b.last).as_secs_f32() * 1000.0;
                b.warm.push(WarmFrame {
                    t: elapsed as f32,
                    ms,
                    cpu: b.last_cpu,
                    gpu: gpu_ms.map_or(0.0, |g| g.iter().sum()),
                    events,
                });
            } else {
                // Behind the loading card: the slowest frame after the
                // first one drawn (which starts the 3D view itself, and
                // after a rebuild waits seconds for its shaders).
                if b.loading_frames >= 2 {
                    let ms = now.duration_since(b.last).as_secs_f32() * 1000.0;
                    if ms > b.early_worst.0 {
                        b.early_worst = (ms, events.clone());
                    }
                }
                b.loading_frames += 1;
                b.early.extend(events);
            }
            b.last = now;
            return;
        }
        b.measuring = true;
        let ms = now.duration_since(b.last).as_secs_f32() * 1000.0;
        b.frames.push(ms);
        b.last = now;
        if let Some(g) = gpu_ms {
            b.gpu.push(g);
        }
        let other = self.gpu.other_ms();
        if let Some(o) = other {
            b.other.push(o);
        }
        if let Some(c) = self.gpu.stage_counts() {
            b.counts.push(c);
        }
        b.rows.push(BenchRow {
            t: (elapsed - b.warm_up) as f32,
            ms,
            cpu: b.last_cpu,
            gpu: gpu_ms.map_or(0.0, |g| g.iter().sum()),
            show: other.map_or(0.0, |o| o[1]),
            land: self.gpu.land_uploads(),
            drawn: self.gpu.drawn(),
            checkpoint,
        });
        if elapsed < b.warm_up + b.secs {
            return;
        }
        let mut report = b.report(
            env!("CARGO_PKG_VERSION"),
            &self.routes[self.route_idx].name,
            &self.quality_arg.map_or_else(
                || self.store.settings.detail_label(),
                |q| q.label().to_string(),
            ),
            scale,
            size,
            &self.graphics,
        );
        if let Some(g) = self.group.take_counts() {
            report += &format!(
                "Group riding ({}): network thread {:.2} s of CPU in {:.0} s (about {:.2}% of one core), \
                 {} messages and {:.0} kB in, {} connection(s); riders known {}\n",
                self.group.status().text(),
                g.cpu_secs,
                g.secs,
                100.0 * g.cpu_secs / g.secs.max(0.001),
                g.msgs,
                g.bytes as f64 / 1000.0,
                g.connects,
                self.others.len(),
            );
            if !self.group.trouble().is_empty() {
                report += &format!("Group riding, last trouble: {}\n", self.group.trouble());
            }
        }
        b.close_run(report);
        if b.runs.len() < b.repeat as usize {
            b.next_run();
            return;
        }
        let report = b.all_reports();
        let csv = std::mem::take(&mut b.csv);
        println!("{report}");
        for line in report.lines() {
            self.log_line(line.to_string());
        }
        let _ = std::fs::write(self.paths.data.join("bench.txt"), &report);
        let _ = std::fs::write(self.paths.data.join("bench-frames.csv"), csv);
        self.bench = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Measurements for `--bench`.
pub(super) struct Bench {
    start: Instant,
    last: Instant,
    secs: f64,
    /// Time between frames, in milliseconds.
    frames: Vec<f32>,
    /// GPU milliseconds per frame for each stage (see `gfx::STAGES`).
    gpu: Vec<[f32; crate::gfx::STAGES]>,
    /// What each stage drew per frame: triangles, pixel samples and
    /// fragment shader runs (the same on any graphics card, unlike the
    /// times).
    counts: Vec<[crate::gfx::StageCounts; crate::gfx::STAGES]>,
    /// The computer's milliseconds per frame: the app's work (of which
    /// preparing the 3D frame), issuing the 3D drawing commands, and the
    /// rest of drawing and presenting the screen.
    cpu: Vec<[f32; 4]>,
    /// GPU milliseconds outside the 3D view: the rest of the screen, and
    /// showing the frame.
    other: Vec<[f32; 2]>,
    /// Every measured frame, in order, to see what the slow ones have in
    /// common.
    rows: Vec<BenchRow>,
    /// The computer's latest timings (as in `cpu`).
    last_cpu: [f32; 4],
    measuring: bool,
    /// Frames of the warm-up once the land was built.
    warm: Vec<WarmFrame>,
    /// What reached the graphics card before the land was ready (hidden
    /// behind the loading card).
    early: Vec<String>,
    /// The slowest frame behind the loading card after the first, and what
    /// arrived in it.
    early_worst: (f32, Vec<String>),
    loading_frames: u32,
    /// Where along the route the ride started (`--km`).
    pub(super) from_km: f64,
    /// Runs to make (`--repeat`), and what the finished ones found.
    pub(super) repeat: u32,
    runs: Vec<RunStats>,
    reports: Vec<String>,
    /// Every finished run's frames, as a spreadsheet.
    csv: String,
    /// Seconds to let the world settle before measuring.
    warm_up: f64,
    /// What the simulated riders are, for the report.
    crowd: String,
    /// Milliseconds the ride checkpoint took to save, when it was saved
    /// since the last frame.
    checkpoint: Option<f32>,
}

/// Average, 99th percentile and worst of a run's frames.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Spread {
    avg: f32,
    p99: f32,
    worst: f32,
}

impl Spread {
    fn of(values: impl Iterator<Item = f32>) -> Option<Spread> {
        let mut v: Vec<f32> = values.collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f32::total_cmp);
        // The value that 99% of the frames were no slower than.
        let rank = ((v.len() as f32 * 0.99).ceil() as usize).clamp(1, v.len());
        Some(Spread {
            avg: v.iter().sum::<f32>() / v.len() as f32,
            p99: v[rank - 1],
            worst: v[v.len() - 1],
        })
    }

    fn text(&self) -> String {
        format!(
            "{:.1} on average, {:.1} at the 99th percentile, {:.1} worst",
            self.avg, self.p99, self.worst
        )
    }
}

/// What one run found, for the summary over all runs.
#[derive(Clone, Copy, Default)]
struct RunStats {
    frame: Spread,
    gpu: Option<Spread>,
    app: Option<Spread>,
    commands: Option<Spread>,
}

/// One frame of the warm-up, and what reached the graphics card in it.
struct WarmFrame {
    /// Seconds since the benchmark began.
    t: f32,
    /// Milliseconds since the frame before.
    ms: f32,
    /// As in [`BenchRow`].
    cpu: [f32; 4],
    gpu: f32,
    events: Vec<String>,
}

/// One measured frame.
#[derive(Clone, Copy, Default)]
pub(super) struct BenchRow {
    /// Seconds since measuring began.
    t: f32,
    /// Milliseconds since the frame before.
    ms: f32,
    /// The computer's latest timings: the app, preparing the 3D view,
    /// issuing its drawing commands, the rest of the screen and showing it.
    cpu: [f32; 4],
    /// The graphics card's latest time for the 3D view (its timings arrive
    /// a few frames late), and for showing the frame.
    gpu: f32,
    show: f32,
    /// How many times the land had been uploaded by then.
    land: u32,
    /// Riders drawn in full detail and with the coarse body.
    drawn: (u8, u8),
    /// Milliseconds the ride checkpoint took, when it was saved this frame.
    checkpoint: Option<f32>,
}

impl Bench {
    /// Seconds to let the world build and the rider settle before measuring,
    /// and, for the runs after the first (the world is built already).
    const WARM_UP: f64 = 10.0;
    const WARM_UP_AGAIN: f64 = 5.0;

    pub(super) fn new(secs: f64) -> Bench {
        let now = Instant::now();
        Bench {
            start: now,
            last: now,
            secs,
            frames: Vec::new(),
            gpu: Vec::new(),
            counts: Vec::new(),
            cpu: Vec::new(),
            other: Vec::new(),
            rows: Vec::new(),
            last_cpu: [0.0; 4],
            measuring: false,
            warm: Vec::new(),
            early: Vec::new(),
            early_worst: (0.0, Vec::new()),
            loading_frames: 0,
            from_km: 0.0,
            repeat: 1,
            runs: Vec::new(),
            reports: Vec::new(),
            csv: String::new(),
            warm_up: Self::WARM_UP,
            crowd: String::new(),
            checkpoint: None,
        }
    }

    /// Keep what this run found, and its frames.
    fn close_run(&mut self, report: String) {
        let stats = RunStats {
            frame: Spread::of(self.frames.iter().copied()).unwrap_or_default(),
            gpu: Spread::of(self.gpu.iter().map(|g| g.iter().sum())),
            app: Spread::of(self.cpu.iter().map(|c| c[0])),
            commands: Spread::of(self.cpu.iter().map(|c| c[2])),
        };
        self.runs.push(stats);
        self.reports.push(report);
        let run = self.runs.len();
        self.csv += &self.frames_csv(run);
    }

    /// Start the next run: nothing measured yet, a short warm-up.
    fn next_run(&mut self) {
        let now = Instant::now();
        self.start = now;
        self.last = now;
        self.warm_up = Self::WARM_UP_AGAIN;
        self.measuring = false;
        self.frames.clear();
        self.gpu.clear();
        self.counts.clear();
        self.cpu.clear();
        self.other.clear();
        self.rows.clear();
        self.warm.clear();
        self.early.clear();
    }

    /// Each run's report, then, for several runs, how they add up.
    fn all_reports(&self) -> String {
        let mut out = String::new();
        for (i, r) in self.reports.iter().enumerate() {
            if self.reports.len() > 1 {
                out += &format!("=== Run {} of {} ===\n", i + 1, self.reports.len());
            }
            out += r;
        }
        if self.runs.len() > 1 {
            out += &self.summary();
        }
        out
    }

    /// Over all runs: the mean of the averages and of the 99th percentiles,
    /// and the worst frame of any run.
    fn summary(&self) -> String {
        let n = self.runs.len() as f32;
        let over = |pick: fn(&RunStats) -> Option<Spread>| -> Option<Spread> {
            let all: Vec<Spread> = self.runs.iter().filter_map(pick).collect();
            (!all.is_empty()).then(|| Spread {
                avg: all.iter().map(|s| s.avg).sum::<f32>() / all.len() as f32,
                p99: all.iter().map(|s| s.p99).sum::<f32>() / all.len() as f32,
                worst: all.iter().map(|s| s.worst).fold(0.0, f32::max),
            })
        };
        let mut out = format!("=== All {n:.0} runs (milliseconds) ===\n");
        for (what, s) in [
            ("Frame to frame", over(|r| Some(r.frame))),
            ("Graphics card, per frame", over(|r| r.gpu)),
            ("Computer, the app", over(|r| r.app)),
            ("Computer, 3D drawing commands", over(|r| r.commands)),
        ] {
            if let Some(s) = s {
                out += &format!("{what}: {}\n", s.text());
            }
        }
        out
    }

    /// The ride checkpoint (saved once a minute) was saved, taking `ms`.
    pub(super) fn checkpoint_saved(&mut self, ms: f32) {
        self.checkpoint = Some(ms);
    }

    pub(super) fn cpu_frame(&mut self, app: f32, present: f32, prep: f32, paint: f32) {
        self.last_cpu = [app, prep, paint, (present - paint).max(0.0)];
        if self.measuring {
            self.cpu.push(self.last_cpu);
        }
    }

    fn report(
        &self,
        version: &str,
        route: &str,
        detail: &str,
        scale: f32,
        size: (f32, f32),
        graphics: &str,
    ) -> String {
        let crowd = &self.crowd;
        let n = self.frames.len().max(1) as f32;
        let frame = Spread::of(self.frames.iter().copied()).unwrap_or_default();
        let total: f32 = self.frames.iter().sum();
        let mut sorted = self.frames.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let slow = &sorted[..(sorted.len() / 100).max(1).min(sorted.len())];
        let slow_ms = slow.iter().sum::<f32>() / slow.len().max(1) as f32;
        let mut out = format!(
            "PedalMate {version} benchmark: {:.0} s on {route}{}\n\
             Detail {detail}, world drawn at {:.0}% of {:.0}x{:.0} pixels\n\
             Graphics: {graphics}\n\
             Riders: {}\n\
             Frames: {} ({:.1} per second), {:.1} ms on average, slowest 1% {:.1} ms, \
             99th percentile {:.1} ms, worst {:.1} ms\n",
            self.secs,
            if self.from_km > 0.0 {
                format!(", from km {}", self.from_km)
            } else {
                String::new()
            },
            scale * 100.0,
            size.0,
            size.1,
            if crowd.is_empty() { "you alone" } else { crowd },
            self.frames.len(),
            n / (total / 1000.0).max(1e-3),
            total / n,
            slow_ms,
            frame.p99,
            frame.worst,
        );
        if self.gpu.is_empty() {
            out += "Graphics card time: not available with this driver\n";
        } else {
            let k = self.gpu.len() as f32;
            let avg = |i: usize| self.gpu.iter().map(|g| g[i]).sum::<f32>() / k;
            let st: Vec<f32> = (0..crate::gfx::STAGES).map(avg).collect();
            let all: f32 = st.iter().sum();
            let total = Spread::of(self.gpu.iter().map(|g| g.iter().sum())).unwrap_or_default();
            let scene: f32 = st[1..crate::gfx::STAGE_FINISHING].iter().sum();
            let fin = &st[crate::gfx::STAGE_FINISHING..];
            out += &format!(
                "Graphics card time per frame: {all:.1} ms (shadows {:.1}, scene {scene:.1}, finishing {:.1})\n\
                 The scene: trees and objects {:.1}, ground and road {:.1}, grass {:.1}, sky {:.1}, water {:.1}, \
                 the rest {:.1}\n\
                 Graphics card, per frame: {}\n\
                 Finishing: resolving the smoothed scene {:.1}, glow and glass blur {:.1}, light shafts {:.1}, \
                 combining onto the screen {:.1}\n\
                 Graphics card busy: {:.0}% at 30 fps, {:.0}% at 60 fps\n",
                st[0],
                fin.iter().sum::<f32>(),
                st[1],
                st[2],
                st[3],
                st[crate::gfx::STAGE_SKY],
                st[crate::gfx::STAGE_WATER],
                st[4],
                total.text(),
                fin[0],
                fin[1],
                fin[2],
                fin[3],
                all * 30.0 / 10.0,
                all * 60.0 / 10.0,
            );
        }
        if !self.counts.is_empty() {
            let k = self.counts.len() as f64;
            let avg = |f: fn(&crate::gfx::StageCounts) -> u64| -> Vec<f64> {
                (0..crate::gfx::STAGES)
                    .map(|i| self.counts.iter().map(|c| f(&c[i]) as f64).sum::<f64>() / k)
                    .collect()
            };
            let tri: Vec<f64> = avg(|c| c.triangles).iter().map(|t| t / 1e3).collect();
            let px: Vec<f64> = avg(|c| c.samples).iter().map(|p| p / 1e6).collect();
            let frag: Vec<f64> = avg(|c| c.fragments.unwrap_or(0))
                .iter()
                .map(|p| p / 1e6)
                .collect();
            let vtx: Vec<f64> = avg(|c| c.vertices.unwrap_or(0))
                .iter()
                .map(|v| v / 1e6)
                .collect();
            let mut rows = vec![
                ("Triangles drawn per frame", "thousand", &tri),
                ("Pixel samples drawn per frame", "million", &px),
            ];
            if self.counts.iter().any(|c| c[0].fragments.is_some()) {
                rows.push(("Pixels worked out per frame", "million", &frag));
            }
            if self.counts.iter().any(|c| c[0].vertices.is_some()) {
                rows.push(("Vertices worked out per frame", "million", &vtx));
            }
            let fin = crate::gfx::STAGE_FINISHING;
            let split = if frag[fin..].iter().sum::<f64>() > 0.0 {
                &frag
            } else {
                &px
            };
            out += &format!(
                "Finishing, pixels per frame (million): resolving {:.1}, glow and glass blur {:.1}, \
                 light shafts {:.1}, combining {:.1}\n",
                split[fin],
                split[fin + 1],
                split[fin + 2],
                split[fin + 3],
            );
            for (what, unit, v) in rows {
                out += &format!(
                    "{what} ({unit}): {:.1} (shadows {:.1}, trees and objects {:.1}, \
                     ground and road {:.1}, grass {:.1}, sky {:.1}, water {:.1}, the rest {:.1}, \
                     finishing {:.1})\n",
                    v.iter().sum::<f64>(),
                    v[0],
                    v[1],
                    v[2],
                    v[3],
                    v[crate::gfx::STAGE_SKY],
                    v[crate::gfx::STAGE_WATER],
                    v[4],
                    v[crate::gfx::STAGE_FINISHING..].iter().sum::<f64>(),
                );
            }
        }
        if !self.other.is_empty() {
            let k = self.other.len() as f32;
            let avg = |i: usize| self.other.iter().map(|o| o[i]).sum::<f32>() / k;
            out += &format!(
                "Graphics card outside the 3D view: the rest of the screen {:.1} ms, showing the frame {:.1} ms\n",
                avg(0),
                avg(1),
            );
        }
        if !self.cpu.is_empty() {
            let k = self.cpu.len() as f32;
            let avg = |i: usize| self.cpu.iter().map(|c| c[i]).sum::<f32>() / k;
            out += &format!(
                "Computer time per frame: the app {:.1} ms (of which preparing the 3D view {:.1}), \
                 3D drawing commands {:.1}, the rest of the screen and showing it {:.1}\n",
                avg(0),
                avg(1),
                avg(2),
                avg(3),
            );
            for (what, i) in [("the app", 0), ("3D drawing commands", 2)] {
                if let Some(s) = Spread::of(self.cpu.iter().map(|c| c[i])) {
                    out += &format!("Computer, {what}: {}\n", s.text());
                }
            }
        }
        if self.rows.iter().any(|r| r.drawn.0 + r.drawn.1 > 1) {
            let k = self.rows.len() as f32;
            let avg =
                |f: fn(&BenchRow) -> u8| self.rows.iter().map(|r| f(r) as f32).sum::<f32>() / k;
            out += &format!(
                "Riders drawn per frame: {:.1} in full detail, {:.1} coarse\n",
                avg(|r| r.drawn.0),
                avg(|r| r.drawn.1),
            );
        }
        out += &self.slow_frames();
        out += &self.warm_up_stutters();
        out
    }

    /// Frames of the warm-up (once the land was built, before measuring)
    /// over 50 ms: a stutter while things made in the background arrive.
    fn warm_up_stutters(&self) -> String {
        let slow: Vec<usize> = (0..self.warm.len())
            .filter(|&i| self.warm[i].ms > 50.0)
            .collect();
        let Some(&worst) = slow
            .iter()
            .max_by(|&&a, &&b| self.warm[a].ms.total_cmp(&self.warm[b].ms))
        else {
            return self.loading_line()
                + &format!(
                    "Warm-up (first {:.0} s, not measured above): no frame over 50 ms\n",
                    self.warm_up
                );
        };
        let mut out = self.loading_line();
        out += &format!(
            "Warm-up (first {:.0} s, not measured above): {} frames over 50 ms, the slowest {:.0} ms at {:.1} s\n",
            self.warm_up,
            slow.len(),
            self.warm[worst].ms,
            self.warm[worst].t,
        );
        // The slowest few, in order, each with the frame before it: what
        // the computer and graphics card spent, and what arrived.
        let mut worst: Vec<usize> = slow.clone();
        worst.sort_by(|&a, &b| self.warm[b].ms.total_cmp(&self.warm[a].ms));
        worst.truncate(6);
        worst.sort();
        let line = |w: &WarmFrame| {
            let what = if w.events.is_empty() {
                "nothing new".to_string()
            } else {
                summarise(&w.events)
            };
            format!(
                "    {:5.2} s {:5.0} ms: app {:.0}, preparing {:.0}, drawing commands {:.0}, showing {:.0}; card {:.0} ms; arrived: {what}\n",
                w.t, w.ms, w.cpu[0], w.cpu[1], w.cpu[2], w.cpu[3], w.gpu,
            )
        };
        let mut shown = None;
        for i in worst {
            if i > 0 && shown != Some(i - 1) {
                out += &format!("  before{}", line(&self.warm[i - 1]));
            }
            out += &format!("  SLOW  {}", line(&self.warm[i]));
            shown = Some(i);
        }
        out
    }

    /// What arrived while the loading card hid the view.
    fn loading_line(&self) -> String {
        if self.early.is_empty() {
            return String::new();
        }
        let (ms, what) = &self.early_worst;
        let worst = match (*ms > 0.0, what.is_empty()) {
            (false, _) => String::new(),
            (true, true) => format!("  slowest frame behind the card {ms:.0} ms, nothing new\n"),
            (true, false) => format!(
                "  slowest frame behind the card {ms:.0} ms, as {} arrived\n",
                summarise(what)
            ),
        };
        format!("While loading: {}\n{worst}", summarise(&self.early))
    }

    /// What the frames that missed the screen's pace had around them.
    fn slow_frames(&self) -> String {
        let rows = &self.rows;
        if rows.len() < 10 {
            return String::new();
        }
        let mut ms: Vec<f32> = rows.iter().map(|r| r.ms).collect();
        ms.sort_by(f32::total_cmp);
        let usual = ms[ms.len() / 2];
        // Slow: at least one more refresh of the screen than usual.
        let limit = usual * 1.4;
        let slow: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].ms > limit).collect();
        let saves: Vec<String> = rows
            .iter()
            .filter_map(|r| r.checkpoint.map(|ms| format!("{:.1} s ({ms:.0} ms)", r.t)))
            .collect();
        let saves = if saves.is_empty() {
            "none".to_string()
        } else {
            saves.join(", ")
        };
        if slow.is_empty() {
            return format!(
                "Slow frames: none (usual frame {usual:.1} ms)\nRide checkpoints saved at: {saves}\n"
            );
        }
        let near = |i: usize, back: usize, ahead: usize| {
            rows[i.saturating_sub(back)..(i + ahead + 1).min(rows.len())].iter()
        };
        let mut land = 0;
        let mut tiers = 0;
        let mut saved = 0;
        let mut card = 0;
        let mut computer = 0;
        let mut worst_app = 0.0f32;
        let mut worst_card = 0.0f32;
        for &i in &slow {
            let first = rows[i.saturating_sub(3)].land;
            if near(i, 3, 1).any(|r| r.land != first) {
                land += 1;
            }
            if near(i, 1, 1).any(|r| r.checkpoint.is_some()) {
                saved += 1;
            }
            // The graphics card's time for a frame arrives a few frames on.
            let first = rows[i.saturating_sub(3)].drawn;
            if near(i, 3, 1).any(|r| r.drawn != first) {
                tiers += 1;
            }
            let g = near(i, 0, 4).map(|r| r.gpu).fold(0.0, f32::max);
            worst_card = worst_card.max(g);
            if g > usual {
                card += 1;
            }
            let c = near(i, 0, 1)
                .map(|r| r.cpu[0] + r.cpu[2])
                .fold(0.0, f32::max);
            worst_app = worst_app.max(c);
            if c > usual * 0.5 {
                computer += 1;
            }
        }
        let gaps: Vec<f32> = slow
            .windows(2)
            .map(|w| rows[w[1]].t - rows[w[0]].t)
            .collect();
        let mut sorted_gaps = gaps.clone();
        sorted_gaps.sort_by(f32::total_cmp);
        let gap = sorted_gaps
            .get(sorted_gaps.len() / 2)
            .copied()
            .unwrap_or(0.0);
        // When each happened and where the time went, to set beside the
        // ride checkpoints and anything else that comes round on a timer.
        let mut when: Vec<String> = slow
            .iter()
            .take(12)
            .map(|&i| {
                let r = &rows[i];
                format!("{:.1} s {:.0} ms (showing {:.0})", r.t, r.ms, r.cpu[3])
            })
            .collect();
        if slow.len() > when.len() {
            when.push(format!("and {} more", slow.len() - when.len()));
        }
        format!(
            "Slow frames: {} over {limit:.0} ms (usual frame {usual:.1} ms), typically {gap:.1} s apart\n\
             Around them: land uploaded {land}, riders changing tier {tiers}, ride checkpoint saved {saved}, graphics card over {usual:.0} ms {card} (worst {worst_card:.1}), \
             computer over {:.0} ms {computer} (worst {worst_app:.1}), land uploads in the run {}\n\
             \x20 at {}\n\
             Ride checkpoints saved at: {saves}\n",
            slow.len(),
            usual * 0.5,
            rows.last().map_or(0, |r| r.land) - rows[0].land,
            when.join(", "),
        )
    }

    /// Every measured frame, for a closer look in a spreadsheet.
    fn frames_csv(&self, run: usize) -> String {
        let mut out = String::new();
        if run == 1 {
            out += "run,seconds,frame_ms,app_ms,prepare_ms,commands_ms,rest_and_show_ms,gpu_3d_ms,gpu_show_ms,land_uploads,riders_full,riders_coarse,checkpoint_ms\n";
        }
        for r in &self.rows {
            let saved = r.checkpoint.map_or(String::new(), |ms| format!("{ms:.2}"));
            out += &format!(
                "{run},{:.3},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{},{},{},{saved}\n",
                r.t,
                r.ms,
                r.cpu[0],
                r.cpu[1],
                r.cpu[2],
                r.cpu[3],
                r.gpu,
                r.show,
                r.land,
                r.drawn.0,
                r.drawn.1
            );
        }
        out
    }
}

/// Events in a few words, runs of tree pictures counted as one.
fn summarise(events: &[String]) -> String {
    let trees = events
        .iter()
        .filter(|e| e.starts_with("tree picture "))
        .count();
    let mut out: Vec<String> = events
        .iter()
        .filter(|e| !e.starts_with("tree picture ") || trees == 1)
        .cloned()
        .collect();
    if trees > 1 {
        out.push(format!("{trees} tree pictures"));
    }
    out.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bench_finds_what_slow_frames_have_around_them() {
        let mut b = Bench::new(60.0);
        for i in 0..300 {
            let mut r = BenchRow {
                t: i as f32 / 30.0,
                ms: 33.3,
                gpu: 25.0,
                land: if i < 150 { 3 } else { 4 },
                ..Default::default()
            };
            // One frame right after the land is uploaded, one where the
            // computer was busy.
            if i == 151 {
                r.ms = 50.0;
            }
            if i == 40 {
                r.ms = 50.0;
                r.cpu[0] = 30.0;
            }
            // A checkpoint saved the frame before a slow one.
            if i == 200 {
                r.checkpoint = Some(4.0);
            }
            if i == 201 {
                r.ms = 50.0;
                r.cpu[3] = 40.0;
            }
            b.rows.push(r);
        }
        let s = b.slow_frames();
        assert!(s.starts_with("Slow frames: 3 over 47 ms"), "{s}");
        assert!(s.contains("ride checkpoint saved 1,"), "{s}");
        assert!(s.contains("6.7 s 50 ms (showing 40)"), "{s}");
        assert!(s.contains("checkpoints saved at: 6.7 s (4 ms)"), "{s}");
        assert!(s.contains("land uploaded 1,"), "{s}");
        assert!(s.contains("computer over 17 ms 1 (worst 30.0)"), "{s}");
        assert!(s.contains("land uploads in the run 1"), "{s}");
        assert_eq!(b.frames_csv(1).lines().count(), 301);
        assert_eq!(b.frames_csv(2).lines().count(), 300, "one header only");
    }

    #[test]
    fn the_99th_percentile_and_worst_frame_are_reported() {
        // 1 to 200 ms: the 99th percentile is the 198th of 200.
        let s = Spread::of((1..=200).map(|i| i as f32)).unwrap();
        assert_eq!(s.avg, 100.5);
        assert_eq!(s.p99, 198.0);
        assert_eq!(s.worst, 200.0);
        assert!(Spread::of(std::iter::empty()).is_none());
        // A single slow frame in a hundred is not the 99th percentile.
        let mut v = vec![10.0; 99];
        v.push(80.0);
        let s = Spread::of(v.into_iter()).unwrap();
        assert_eq!((s.p99, s.worst), (10.0, 80.0));
    }

    #[test]
    fn several_runs_add_up_to_the_mean_of_each_and_the_worst_of_all() {
        let mut b = Bench::new(60.0);
        for worst in [20.0, 30.0, 25.0] {
            b.frames = vec![10.0, 10.0, worst];
            b.gpu = vec![[1.0; crate::gfx::STAGES]; 3];
            b.close_run(
                "report
"
                .into(),
            );
            b.next_run();
        }
        let s = b.summary();
        assert!(s.starts_with("=== All 3 runs"), "{s}");
        assert!(
            s.contains("Frame to frame: 15.0 on average, 25.0 at the 99th percentile, 30.0 worst"),
            "{s}"
        );
        assert!(
            s.contains(&format!(
                "Graphics card, per frame: {:.1} on average",
                crate::gfx::STAGES as f32
            )),
            "{s}"
        );
        assert!(!s.contains("Computer"), "no computer timings were taken");
        assert_eq!(b.all_reports().matches("=== Run").count(), 3);
    }
}
