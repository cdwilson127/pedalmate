//! Structured workouts: model, built-in library, import (Zwift .zwo, .erg,
//! .mrc and FIT workouts) and training-load estimates. Power targets are fractions of FTP.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Recovery,
    Endurance,
    Tempo,
    SweetSpot,
    Threshold,
    Vo2Max,
    Anaerobic,
    Test,
    Custom,
    /// Planned on intervals.icu.
    Intervals,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::Recovery,
        Category::Endurance,
        Category::Tempo,
        Category::SweetSpot,
        Category::Threshold,
        Category::Vo2Max,
        Category::Anaerobic,
        Category::Test,
        Category::Custom,
        Category::Intervals,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Recovery => "Recovery",
            Category::Endurance => "Endurance",
            Category::Tempo => "Tempo",
            Category::SweetSpot => "Sweet spot",
            Category::Threshold => "Threshold",
            Category::Vo2Max => "VO2 max",
            Category::Anaerobic => "Anaerobic",
            Category::Test => "FTP test",
            Category::Custom => "Custom",
            Category::Intervals => "From intervals.icu",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Step {
    Steady {
        secs: u32,
        power: f32,
        /// Target cadence in rpm, if the workout asks for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cadence: Option<u32>,
    },
    Ramp {
        secs: u32,
        from: f32,
        to: f32,
        /// Target cadence in rpm, if the workout asks for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cadence: Option<u32>,
    },
    Intervals {
        repeat: u32,
        on_secs: u32,
        on_power: f32,
        off_secs: u32,
        off_power: f32,
        /// Target cadences (rpm) for the efforts and the recoveries.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_cadence: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off_cadence: Option<u32>,
    },
    /// Rider-controlled section: the trainer follows the route grade.
    FreeRide {
        secs: u32,
        /// Target cadence in rpm, if the workout asks for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cadence: Option<u32>,
    },
}

impl Step {
    pub fn secs(&self) -> u32 {
        match *self {
            Step::Steady { secs, .. } | Step::Ramp { secs, .. } | Step::FreeRide { secs, .. } => {
                secs
            }
            Step::Intervals {
                repeat,
                on_secs,
                off_secs,
                ..
            } => repeat * (on_secs + off_secs),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: f32,
    pub secs: f32,
    pub from: f32,
    pub to: f32,
    pub free: bool,
    /// Target cadence (rpm), if any.
    pub cadence: Option<f32>,
}

impl Segment {
    pub fn end(&self) -> f32 {
        self.start + self.secs
    }
    pub fn at(&self, t: f32) -> f32 {
        let u = ((t - self.start) / self.secs.max(1e-3)).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * u
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workout {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: Category,
    pub steps: Vec<Step>,
}

impl Workout {
    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        let mut t = 0.0;
        let mut push =
            |secs: u32, from: f32, to: f32, free: bool, cadence: Option<u32>, t: &mut f32| {
                if secs > 0 {
                    out.push(Segment {
                        start: *t,
                        secs: secs as f32,
                        from,
                        to,
                        free,
                        cadence: cadence.map(|c| c as f32),
                    });
                    *t += secs as f32;
                }
            };
        for s in &self.steps {
            match *s {
                Step::Steady {
                    secs,
                    power,
                    cadence,
                } => push(secs, power, power, false, cadence, &mut t),
                Step::Ramp {
                    secs,
                    from,
                    to,
                    cadence,
                } => push(secs, from, to, false, cadence, &mut t),
                Step::FreeRide { secs, cadence } => push(secs, 0.5, 0.5, true, cadence, &mut t),
                Step::Intervals {
                    repeat,
                    on_secs,
                    on_power,
                    off_secs,
                    off_power,
                    on_cadence,
                    off_cadence,
                } => {
                    for _ in 0..repeat {
                        push(on_secs, on_power, on_power, false, on_cadence, &mut t);
                        push(off_secs, off_power, off_power, false, off_cadence, &mut t);
                    }
                }
            }
        }
        out
    }

    pub fn duration(&self) -> f32 {
        self.steps.iter().map(|s| s.secs() as f32).sum()
    }

    /// Estimated (IF, TSS) assuming the targets are ridden exactly and free
    /// ride sections at 60% FTP.
    pub fn load(&self) -> (f32, f32) {
        let per_sec: Vec<f32> = self
            .segments()
            .iter()
            .flat_map(|s| {
                (0..s.secs as u32).map(move |i| {
                    if s.free {
                        0.6
                    } else {
                        s.at(s.start + i as f32)
                    }
                })
            })
            .collect();
        let np = normalized_power(&per_sec);
        let hours = per_sec.len() as f32 / 3600.0;
        (np, hours * np * np * 100.0)
    }

    pub fn max_target(&self) -> f32 {
        self.segments()
            .iter()
            .map(|s| s.from.max(s.to))
            .fold(0.0, f32::max)
    }
}

/// Returns the target (fraction of FTP, is_free_ride) at workout time `t`.
pub fn target_at(segs: &[Segment], t: f32) -> Option<(f32, bool)> {
    let i = segs.partition_point(|s| s.end() <= t);
    segs.get(i).map(|s| (s.at(t), s.free))
}

impl Segment {
    /// `text` followed by this segment's cadence target, if it has one:
    /// "176 W" becomes "176 W{sep}90 rpm".
    pub fn with_cadence(&self, text: String, sep: &str) -> String {
        match self.cadence {
            Some(c) => format!("{text}{sep}{c:.0} rpm"),
            None => text,
        }
    }
}

/// The target cadence (rpm) at workout time `t`, if the workout sets one.
pub fn cadence_at(segs: &[Segment], t: f32) -> Option<f32> {
    segment_index(segs, t).and_then(|i| segs[i].cadence)
}

pub fn segment_index(segs: &[Segment], t: f32) -> Option<usize> {
    let i = segs.partition_point(|s| s.end() <= t);
    (i < segs.len()).then_some(i)
}

/// A workout's steps laid on the time actually ridden: `skips` holds
/// (ride second, workout second) at each "skip step", where the workout
/// clock jumped; between skips it runs with the ride. Each step is cut to
/// the time it was ridden (a ramp keeps the targets of the part ridden),
/// steps skipped whole drop out, and nothing reaches past the workout's end
/// or `ride_secs`. The steps keep their order; `start` is in ride seconds.
pub fn ridden_segments(segs: &[Segment], skips: &[(f32, f32)], ride_secs: f32) -> Vec<Segment> {
    // Stretches of the ride with a steady offset between the two clocks.
    let mut runs: Vec<(f32, f32)> = vec![(0.0, 0.0)];
    for &(r, w) in skips {
        let r = r.clamp(0.0, ride_secs);
        runs.retain(|run| run.0 < r);
        runs.push((r, w));
    }
    let mut out = Vec::new();
    for (k, &(r0, w0)) in runs.iter().enumerate() {
        let r1 = runs.get(k + 1).map_or(ride_secs, |n| n.0);
        let w1 = w0 + (r1 - r0);
        for g in segs {
            let a = g.start.max(w0);
            let b = g.end().min(w1);
            if b - a < 1e-3 {
                continue;
            }
            out.push(Segment {
                start: r0 + (a - w0),
                secs: b - a,
                from: g.at(a),
                to: g.at(b),
                free: g.free,
                cadence: g.cadence,
            });
        }
    }
    out
}

/// Where a saved ride's steps were skipped, rebuilt from its laps (the
/// sample index where each lap starts, `n` samples in all): the ride starts
/// a lap at every step it reaches, so laps are matched to the steps in
/// order by length. A lap shorter than its step was cut short by "skip
/// step" (or, the last one, by the end of the ride); the next lap starts
/// whichever later step fits it, steps skipped before they began leaving no
/// lap. A last lap past the end of the workout is the riding after it. None
/// where the laps don't fit the steps.
pub fn skips_from_laps(segs: &[Segment], laps: &[usize], n: usize) -> Option<Vec<(f32, f32)>> {
    // Lap lengths come from 1 Hz samples, so allow a second or so either way.
    const SLACK: f32 = 1.5;
    let lens: Vec<f32> = laps
        .iter()
        .enumerate()
        .map(|(k, &a)| (laps.get(k + 1).copied().unwrap_or(n).max(a) - a) as f32)
        .collect();
    if lens.is_empty() || laps[0] != 0 {
        return None;
    }

    /// Match laps `k..` with lap `k` starting at the start of step `j`.
    /// `failed` remembers the (k, j) that can't fit, so the search stays
    /// small however many laps were cut short.
    struct Fit<'a> {
        segs: &'a [Segment],
        laps: &'a [usize],
        lens: &'a [f32],
        failed: std::collections::HashSet<(usize, usize)>,
    }
    impl Fit<'_> {
        fn from(&mut self, k: usize, j: usize) -> Option<Vec<(f32, f32)>> {
            let Some(&len) = self.lens.get(k) else {
                return Some(Vec::new());
            };
            if self.failed.contains(&(k, j)) {
                return None;
            }
            let found = self.try_from(k, j, len);
            if found.is_none() {
                self.failed.insert((k, j));
            }
            found
        }

        fn try_from(&mut self, k: usize, j: usize, len: f32) -> Option<Vec<(f32, f32)>> {
            let last = k + 1 == self.lens.len();
            let Some(g) = self.segs.get(j) else {
                // Past the workout's end: only the last lap can be.
                return last.then(Vec::new);
            };
            if len > g.secs + SLACK {
                return None;
            }
            if (len - g.secs).abs() <= SLACK {
                return self.from(k + 1, j + 1);
            }
            if last {
                // The ride ended partway through the step.
                return Some(Vec::new());
            }
            // Skipped partway: the next lap starts a later step.
            for next in j + 1..=self.segs.len() {
                if let Some(mut rest) = self.from(k + 1, next) {
                    let w = self
                        .segs
                        .get(next)
                        .map_or_else(|| self.segs[self.segs.len() - 1].end(), |s| s.start);
                    rest.insert(0, (self.laps[k + 1] as f32, w));
                    return Some(rest);
                }
            }
            None
        }
    }
    Fit {
        segs,
        laps,
        lens: &lens,
        failed: Default::default(),
    }
    .from(0, 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beep {
    /// 3, 2, 1 seconds before a change.
    Countdown,
    /// The target changes now.
    Change,
    /// The workout is over.
    Finish,
}

/// The audio cue due when the workout clock moves from `before` to `after`,
/// if any. Only boundaries where the target really changes are announced.
pub fn beep_between(segs: &[Segment], before: f32, after: f32) -> Option<Beep> {
    for (i, s) in segs.iter().enumerate() {
        let b = s.end();
        if b <= before || b - 3.0 > after {
            continue;
        }
        let next = segs.get(i + 1);
        let changes = match next {
            None => true,
            Some(n) => n.free != s.free || (n.from - s.to).abs() >= 0.03,
        };
        if !changes {
            continue;
        }
        if before < b && b <= after {
            return Some(if next.is_none() {
                Beep::Finish
            } else {
                Beep::Change
            });
        }
        if [1.0, 2.0, 3.0]
            .iter()
            .any(|k| before < b - k && b - k <= after)
        {
            return Some(Beep::Countdown);
        }
    }
    None
}

/// Normalized power over 1 Hz samples (30 s rolling mean, 4th power mean).
pub fn normalized_power(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    if samples.len() < 30 {
        return samples.iter().sum::<f32>() / samples.len() as f32;
    }
    let mut sum: f64 = samples[..30].iter().map(|&v| v as f64).sum();
    let mut acc = (sum / 30.0).powi(4);
    let mut n = 1.0;
    for i in 30..samples.len() {
        sum += samples[i] as f64 - samples[i - 30] as f64;
        acc += (sum / 30.0).powi(4);
        n += 1.0;
    }
    (acc / n).powf(0.25) as f32
}

/// Best average power over a window of `secs` samples.
pub fn best_average(samples: &[f32], secs: usize) -> Option<f32> {
    best_window(samples, secs).map(|(_, avg)| avg)
}

/// Where the best `secs`-long average starts, and that average.
pub fn best_window(samples: &[f32], secs: usize) -> Option<(usize, f32)> {
    if secs == 0 || samples.len() < secs {
        return None;
    }
    let mut sum: f64 = samples[..secs].iter().map(|&v| v as f64).sum();
    let (mut best, mut at) = (sum, 0);
    for i in secs..samples.len() {
        sum += samples[i] as f64 - samples[i - secs] as f64;
        if sum > best {
            (best, at) = (sum, i + 1 - secs);
        }
    }
    Some((at, (best / secs as f64) as f32))
}

/// A planned length: "45s", "5 min", "4:30", "1:30:00".
pub fn fmt_dur(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else if s.is_multiple_of(60) && s >= 60 {
        format!("{} min", s / 60)
    } else if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// A running clock: "0:00", "0:59", "1:00", "59:59", "1:00:00". The same
/// width all the way through an hour, counting whole seconds the way a
/// stopwatch does (round time left up before passing it).
pub fn fmt_clock(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The workout as a Zwift workout file (.zwo), which Zwift, TrainerRoad,
/// intervals.icu, MyWhoosh and most other apps import.
pub fn to_zwo(w: &Workout) -> String {
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    let cad = |c: Option<u32>| c.map(|c| format!(" Cadence=\"{c}\"")).unwrap_or_default();
    let mut x = String::from("<workout_file>\n");
    x += "  <author>VeloForge</author>\n";
    x += &format!("  <name>{}</name>\n", esc(&w.name));
    x += &format!("  <description>{}</description>\n", esc(&w.description));
    x += "  <sportType>bike</sportType>\n  <workout>\n";
    let last = w.steps.len().saturating_sub(1);
    for (i, step) in w.steps.iter().enumerate() {
        let line = match *step {
            Step::Steady {
                secs,
                power,
                cadence,
            } => format!(
                "<SteadyState Duration=\"{secs}\" Power=\"{power:.3}\"{}/>",
                cad(cadence)
            ),
            // A rise at the start is a warm-up, a fall at the end a
            // cool-down; any other ramp goes from PowerLow to PowerHigh.
            Step::Ramp {
                secs,
                from,
                to,
                cadence,
            } => {
                let tag = if i == 0 && to > from {
                    "Warmup"
                } else if i == last && to < from {
                    "Cooldown"
                } else {
                    "Ramp"
                };
                format!(
                    "<{tag} Duration=\"{secs}\" PowerLow=\"{from:.3}\" PowerHigh=\"{to:.3}\"{}/>",
                    cad(cadence)
                )
            }
            Step::Intervals {
                repeat,
                on_secs,
                on_power,
                off_secs,
                off_power,
                on_cadence,
                off_cadence,
            } => format!(
                "<IntervalsT Repeat=\"{repeat}\" OnDuration=\"{on_secs}\" OffDuration=\"{off_secs}\" OnPower=\"{on_power:.3}\" OffPower=\"{off_power:.3}\"{}{}/>",
                cad(on_cadence),
                off_cadence
                    .map(|c| format!(" CadenceResting=\"{c}\""))
                    .unwrap_or_default()
            ),
            Step::FreeRide { secs, cadence } => {
                format!("<FreeRide Duration=\"{secs}\" FlatRoad=\"0\"{}/>", cad(cadence))
            }
        };
        x += &format!("    {line}\n");
    }
    x += "  </workout>\n</workout_file>\n";
    x
}

/// Parse a Zwift workout file (.zwo), as exported by intervals.icu,
/// TrainerRoad, WhatsOnZwift and others.
pub fn parse_zwo(xml: &str, id: &str) -> Result<Workout> {
    let doc = roxmltree::Document::parse(xml).context("invalid XML")?;
    let root = doc.root_element();
    let text = |tag: &str| {
        root.children()
            .find(|n| n.has_tag_name(tag))
            .and_then(|n| n.text())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let wk = root
        .children()
        .find(|n| n.has_tag_name("workout"))
        .context("no <workout> element")?;
    let mut steps = Vec::new();
    for n in wk.children().filter(|n| n.is_element()) {
        let num = |k: &str| n.attribute(k).and_then(|v| v.trim().parse::<f32>().ok());
        let secs = num("Duration").unwrap_or(0.0).round() as u32;
        let lo = num("PowerLow").or(num("Power")).unwrap_or(0.5);
        let hi = num("PowerHigh").or(num("Power")).unwrap_or(lo);
        // Cadence targets in rpm: a single value, or the middle of a range.
        let rpm = |v: Option<f32>| {
            v.filter(|c| (20.0..=250.0).contains(c))
                .map(|c| c.round() as u32)
        };
        let cadence = rpm(
            num("Cadence").or(match (num("CadenceLow"), num("CadenceHigh")) {
                (Some(a), Some(b)) => Some((a + b) / 2.0),
                (a, b) => a.or(b),
            }),
        );
        let step = match n.tag_name().name() {
            "Warmup" | "Ramp" => Step::Ramp {
                secs,
                from: lo,
                to: hi,
                cadence,
            },
            // Cooldowns always descend, whichever order the attributes use.
            "Cooldown" => Step::Ramp {
                secs,
                from: lo.max(hi),
                to: lo.min(hi),
                cadence,
            },
            "SteadyState" | "SolidState" => Step::Steady {
                secs,
                power: num("Power").unwrap_or(lo),
                cadence,
            },
            "IntervalsT" => Step::Intervals {
                repeat: num("Repeat").unwrap_or(1.0).round() as u32,
                on_secs: num("OnDuration").unwrap_or(0.0).round() as u32,
                on_power: num("OnPower")
                    .or(num("PowerOnHigh"))
                    .or(num("PowerOnLow"))
                    .unwrap_or(1.0),
                off_secs: num("OffDuration").unwrap_or(0.0).round() as u32,
                off_power: num("OffPower")
                    .or(num("PowerOffLow"))
                    .or(num("PowerOffHigh"))
                    .unwrap_or(0.5),
                on_cadence: cadence,
                off_cadence: rpm(num("CadenceResting")),
            },
            "FreeRide" | "MaxEffort" => Step::FreeRide { secs, cadence },
            _ => continue,
        };
        if step.secs() > 0 {
            steps.push(step);
        }
    }
    anyhow::ensure!(!steps.is_empty(), "workout has no steps");
    let name = text("name");
    Ok(Workout {
        id: id.to_string(),
        name: if name.is_empty() {
            id.to_string()
        } else {
            name
        },
        description: text("description"),
        category: Category::Custom,
        steps,
    })
}

/// Join neighbouring steady steps at the same power and cadence.
fn merge_steady(steps: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::with_capacity(steps.len());
    for s in steps {
        if let (
            Some(Step::Steady {
                secs: a,
                power: p,
                cadence: c,
            }),
            Step::Steady {
                secs: b,
                power: q,
                cadence: d,
            },
        ) = (out.last_mut(), &s)
        {
            if (*p - q).abs() < 1e-4 && c == d {
                *a += b;
                continue;
            }
        }
        out.push(s);
    }
    out
}

/// Parse an ERG (watts) or MRC (percent of FTP) workout, the plain-text
/// format of CompuTrainer, TrainerRoad, Golden Cheetah and many others: a
/// header, then pairs of (minutes, power), each pair of rows one stretch
/// of the workout (a ramp where the power changes between them). An ERG
/// file in watts is turned into fractions of the `FTP =` in its header, or
/// of `ftp`, the rider's, without one. The workout is called `name` (the
/// file's name); its `DESCRIPTION` becomes the description.
pub fn parse_erg(
    text: &str,
    id: &str,
    name: &str,
    ftp: f32,
    percent_by_default: bool,
) -> Result<Workout> {
    let mut percent = percent_by_default;
    let mut file_ftp = None;
    let mut description = String::new();
    let mut rows: Vec<(f32, f32)> = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.to_ascii_uppercase();
            continue;
        }
        if section.contains("COURSE TEXT") {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim().to_ascii_uppercase();
            let v = v.trim();
            match k.as_str() {
                "DESCRIPTION" => description = v.to_string(),
                "FTP" => file_ftp = v.parse::<f32>().ok().filter(|f| *f > 30.0),
                _ => {}
            }
            continue;
        }
        let nums: Vec<f32> = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|t| !t.is_empty())
            .map_while(|t| t.parse::<f32>().ok())
            .collect();
        if nums.len() >= 2 {
            rows.push((nums[0], nums[1]));
            continue;
        }
        // The columns' line: "MINUTES WATTS" or "MINUTES PERCENT".
        let up = line.to_ascii_uppercase();
        if up.contains("PERCENT") {
            percent = true;
        } else if up.contains("WATTS") {
            percent = false;
        }
    }
    anyhow::ensure!(rows.len() >= 2, "no workout rows (minutes, power) found");
    let per = if percent {
        100.0
    } else {
        file_ftp.unwrap_or(ftp).max(30.0)
    };
    let mut steps = Vec::new();
    for w in rows.windows(2) {
        let (t0, p0) = w[0];
        let (t1, p1) = w[1];
        // Whole seconds from the start, so rounding never adds up.
        let secs = ((t1 * 60.0).round() - (t0 * 60.0).round()).max(0.0) as u32;
        if secs == 0 {
            continue;
        }
        let (from, to) = (p0.max(0.0) / per, p1.max(0.0) / per);
        steps.push(if (from - to).abs() < 0.005 {
            Step::Steady {
                secs,
                power: from,
                cadence: None,
            }
        } else {
            Step::Ramp {
                secs,
                from,
                to,
                cadence: None,
            }
        });
    }
    let steps = merge_steady(steps);
    anyhow::ensure!(!steps.is_empty(), "workout has no steps");
    Ok(Workout {
        id: id.to_string(),
        name: name.to_string(),
        description,
        category: Category::Custom,
        steps,
    })
}

/// Garmin's power zones as rough fractions of FTP, for steps that name a
/// zone instead of a range.
const GARMIN_ZONES: [f32; 7] = [0.50, 0.65, 0.83, 0.98, 1.13, 1.35, 1.60];

/// A workout from a FIT workout file (Garmin Connect, TrainingPeaks,
/// intervals.icu…), and how many of its steps were left out: those that
/// end by distance, heart rate or the lap button rather than time. Power
/// in watts is turned into fractions of `ftp`, the rider's. Steps with a
/// heart rate target or none are ridden free; a cadence target is kept.
pub fn parse_fit_workout(
    messages: &[crate::fit::Message],
    id: &str,
    name: &str,
    ftp: f32,
) -> Result<(Workout, usize)> {
    const WORKOUT: u16 = 26;
    const WORKOUT_STEP: u16 = 27;
    let wk = messages.iter().find(|m| m.global == WORKOUT);
    let fit_name = wk.and_then(|m| m.text(8));
    let description = wk.and_then(|m| m.text(17)).unwrap_or_default();
    let fit_steps: Vec<&crate::fit::Message> = messages
        .iter()
        .filter(|m| m.global == WORKOUT_STEP)
        .collect();
    anyhow::ensure!(!fit_steps.is_empty(), "the file has no workout steps");

    let ftp = ftp.max(30.0);
    // A power value: 0-1000 is percent of FTP, above that watts + 1000.
    let power = |v: i64| {
        if v > 1000 {
            (v - 1000) as f32 / ftp
        } else {
            v as f32 / 100.0
        }
    };
    // (low, high) of a custom range, or one value.
    let range = |m: &crate::fit::Message, lo: u8, hi: u8| match (m.int(lo), m.int(hi)) {
        (Some(a), Some(b)) if a > 0 || b > 0 => Some((a, b)),
        (Some(a), _) | (_, Some(a)) if a > 0 => Some((a, a)),
        _ => None,
    };
    let rpm = |(a, b): (i64, i64)| {
        let c = (a + b) as f32 / 2.0;
        (20.0..=250.0).contains(&c).then(|| c.round() as u32)
    };

    let mut out: Vec<Step> = Vec::new();
    // Where each FIT step's steps begin in `out`, by the step's index.
    let mut starts = std::collections::HashMap::new();
    let mut skipped = 0;
    for (i, m) in fit_steps.iter().enumerate() {
        starts.insert(m.int(254).unwrap_or(i as i64), out.len());
        let duration_type = m.int(1).unwrap_or(5);
        let value = m.int(2);
        match duration_type {
            // Time, in thousandths of a second.
            0 => {
                let secs = (value.unwrap_or(0) as f64 / 1000.0).round() as u32;
                if secs == 0 {
                    skipped += 1;
                    continue;
                }
                let target = m.int(3).unwrap_or(2);
                // A cadence asked for as the main target or the second one.
                let cadence = match (target, m.int(19)) {
                    (3, _) => range(m, 5, 6).and_then(rpm),
                    (_, Some(3)) => range(m, 21, 22).and_then(rpm),
                    _ => None,
                };
                let step = match target {
                    // Power, or power averaged over 3, 10 or 30 s or the lap.
                    4 | 7..=10 => {
                        let p = match range(m, 5, 6) {
                            Some((a, b)) => (power(a) + power(b)) / 2.0,
                            None => {
                                let zone = m.int(4).unwrap_or(2).clamp(1, 7) as usize;
                                GARMIN_ZONES[zone - 1]
                            }
                        };
                        Step::Steady {
                            secs,
                            power: p,
                            cadence,
                        }
                    }
                    _ => Step::FreeRide { secs, cadence },
                };
                out.push(step);
            }
            // Repeat from step `value` until done `target_value` times.
            6 => {
                let times = m.int(4).unwrap_or(1).clamp(1, 100) as u32;
                let Some(&at) = value.and_then(|from| starts.get(&from)) else {
                    continue;
                };
                let block: Vec<Step> = out[at..].to_vec();
                match block.as_slice() {
                    [Step::Steady {
                        secs: on_secs,
                        power: on_power,
                        cadence: on_cadence,
                    }, Step::Steady {
                        secs: off_secs,
                        power: off_power,
                        cadence: off_cadence,
                    }] => {
                        let step = Step::Intervals {
                            repeat: times,
                            on_secs: *on_secs,
                            on_power: *on_power,
                            off_secs: *off_secs,
                            off_power: *off_power,
                            on_cadence: *on_cadence,
                            off_cadence: *off_cadence,
                        };
                        out.truncate(at);
                        out.push(step);
                    }
                    _ => {
                        for _ in 1..times {
                            out.extend(block.iter().cloned());
                        }
                    }
                }
            }
            _ => skipped += 1,
        }
    }
    anyhow::ensure!(
        !out.is_empty(),
        "none of the workout's steps is timed (steps that end by distance, heart rate or the lap button can't be ridden here)"
    );
    Ok((
        Workout {
            id: id.to_string(),
            name: fit_name.unwrap_or_else(|| name.to_string()),
            description,
            category: Category::Custom,
            steps: out,
        },
        skipped,
    ))
}

// ---------------------------------------------------------------------------
// Built-in library

const MIN: u32 = 60;

fn ramp(secs: u32, from: f32, to: f32) -> Step {
    Step::Ramp {
        secs,
        from,
        to,
        cadence: None,
    }
}

fn warmup(mins: u32) -> Step {
    ramp(mins * MIN, 0.45, 0.72)
}

fn cooldown(mins: u32) -> Step {
    ramp(mins * MIN, 0.65, 0.40)
}

fn steady(mins: u32, power: f32) -> Step {
    Step::Steady {
        secs: mins * MIN,
        power,
        cadence: None,
    }
}

/// A steady block at a target cadence.
fn spin(secs: u32, power: f32, rpm: u32) -> Step {
    Step::Steady {
        secs,
        power,
        cadence: Some(rpm),
    }
}

fn reps(repeat: u32, on_secs: u32, on_power: f32, off_secs: u32, off_power: f32) -> Step {
    Step::Intervals {
        repeat,
        on_secs,
        on_power,
        off_secs,
        off_power,
        on_cadence: None,
        off_cadence: None,
    }
}

fn w(id: &str, name: &str, category: Category, description: &str, steps: Vec<Step>) -> Workout {
    Workout {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        category,
        steps,
    }
}

pub fn builtin() -> Vec<Workout> {
    use Category::*;
    let mut v = vec![
        w(
            "cadence-builder",
            "Cadence Builder",
            Endurance,
            "Easy power, faster legs: three ladders from 85 to 110 rpm, for a smoother, more efficient pedal stroke.",
            vec![
                warmup(10),
                spin(3 * MIN, 0.62, 85),
                spin(3 * MIN, 0.62, 95),
                spin(2 * MIN, 0.62, 105),
                spin(MIN, 0.62, 110),
                spin(3 * MIN, 0.55, 85),
                spin(3 * MIN, 0.62, 90),
                spin(3 * MIN, 0.62, 100),
                spin(2 * MIN, 0.62, 105),
                spin(MIN, 0.62, 110),
                spin(3 * MIN, 0.55, 85),
                spin(3 * MIN, 0.62, 90),
                spin(3 * MIN, 0.62, 100),
                spin(2 * MIN, 0.62, 105),
                spin(MIN, 0.62, 110),
                cooldown(8),
            ],
        ),
        w(
            "recovery-30",
            "Recovery Spin",
            Recovery,
            "Easy spin to flush the legs.",
            vec![
                ramp(5 * MIN, 0.40, 0.50),
                steady(20, 0.50),
                ramp(5 * MIN, 0.50, 0.40),
            ],
        ),
        w(
            "recovery-45",
            "Recovery Spin+",
            Recovery,
            "Longer easy spin with light cadence pickups.",
            vec![
                ramp(5 * MIN, 0.40, 0.52),
                Step::Intervals {
                    repeat: 4,
                    on_secs: 6 * MIN,
                    on_power: 0.52,
                    off_secs: 2 * MIN,
                    off_power: 0.58,
                    on_cadence: Some(85),
                    off_cadence: Some(100),
                },
                steady(3, 0.50),
                ramp(5 * MIN, 0.50, 0.40),
            ],
        ),
    ];
    for mins in [45, 60, 75, 90, 120] {
        v.push(w(
            &format!("endurance-{mins}"),
            &format!("Endurance {mins}"),
            Endurance,
            "Steady zone 2 aerobic riding.",
            vec![warmup(10), steady(mins - 15, 0.68), cooldown(5)],
        ));
    }
    v.extend([
        w("tempo-2x15", "Tempo 2×15", Tempo, "Two blocks of steady tempo.", vec![
            warmup(10), reps(2, 15 * MIN, 0.82, 5 * MIN, 0.55), cooldown(10),
        ]),
        w("tempo-3x15", "Tempo 3×15", Tempo, "Three blocks of steady tempo.", vec![
            warmup(10), reps(3, 15 * MIN, 0.83, 5 * MIN, 0.55), cooldown(10),
        ]),
        w("ss-3x10", "Sweet Spot 3×10", SweetSpot, "Sweet spot builds FTP with manageable fatigue.", vec![
            warmup(10), reps(3, 10 * MIN, 0.88, 5 * MIN, 0.55), cooldown(10),
        ]),
        w("ss-3x12", "Sweet Spot 3×12", SweetSpot, "Sweet spot builds FTP with manageable fatigue.", vec![
            warmup(10), reps(3, 12 * MIN, 0.90, 5 * MIN, 0.55), cooldown(8),
        ]),
        w("ss-3x15", "Sweet Spot 3×15", SweetSpot, "Sweet spot builds FTP with manageable fatigue.", vec![
            warmup(10), reps(3, 15 * MIN, 0.90, 5 * MIN, 0.55), cooldown(5),
        ]),
        w("ss-2x20", "Sweet Spot 2×20", SweetSpot, "Classic long sweet spot intervals.", vec![
            warmup(12), reps(2, 20 * MIN, 0.92, 6 * MIN, 0.55), cooldown(8),
        ]),
        w("thr-4x8", "Threshold 4×8", Threshold, "Threshold intervals just under FTP.", vec![
            warmup(12), reps(4, 8 * MIN, 0.98, 4 * MIN, 0.55), cooldown(8),
        ]),
        w("thr-3x10", "Threshold 3×10", Threshold, "Threshold intervals at FTP.", vec![
            warmup(12), reps(3, 10 * MIN, 1.00, 5 * MIN, 0.55), cooldown(8),
        ]),
        w("thr-3x12", "Threshold 3×12", Threshold, "Threshold intervals at FTP.", vec![
            warmup(12), reps(3, 12 * MIN, 1.00, 5 * MIN, 0.55), cooldown(8),
        ]),
        w("thr-2x20", "Threshold 2×20", Threshold, "The classic FTP workout.", vec![
            warmup(15), reps(2, 20 * MIN, 0.97, 8 * MIN, 0.55), cooldown(10),
        ]),
        w("ou-3x9", "Over-Unders 3×9", Threshold, "Alternate just under and over FTP to train lactate clearance.", {
            let mut s = vec![warmup(12)];
            for i in 0..3 {
                s.push(reps(3, 2 * MIN, 0.95, MIN, 1.08));
                if i < 2 {
                    s.push(steady(5, 0.55));
                }
            }
            s.push(cooldown(10));
            s
        }),
        w("vo2-5x3", "VO2 Max 5×3", Vo2Max, "Hard 3 minute efforts to raise your ceiling.", vec![
            warmup(12), reps(5, 3 * MIN, 1.15, 3 * MIN, 0.50), cooldown(10),
        ]),
        w("vo2-6x3", "VO2 Max 6×3", Vo2Max, "Hard 3 minute efforts to raise your ceiling.", vec![
            warmup(12), reps(6, 3 * MIN, 1.15, 3 * MIN, 0.50), cooldown(8),
        ]),
        w("vo2-5x4", "VO2 Max 5×4", Vo2Max, "Long VO2 efforts.", vec![
            warmup(12), reps(5, 4 * MIN, 1.12, 4 * MIN, 0.50), cooldown(8),
        ]),
        w("vo2-30-30", "30/30s", Vo2Max, "Two sets of 10×30 s on / 30 s off.", vec![
            warmup(12), reps(10, 30, 1.25, 30, 0.50), steady(6, 0.50), reps(10, 30, 1.25, 30, 0.50), cooldown(10),
        ]),
        w("sprints-8x30", "Sprint 8×30s", Anaerobic, "All-out-ish 30 s efforts with long rest.", vec![
            warmup(15), reps(8, 30, 1.60, 4 * MIN + 30, 0.50), cooldown(8),
        ]),
        w("ramp-test", "Ramp Test", Test, "Ride each 1-minute step until you can't hold it, then press Finish. FTP is estimated as 75% of your best minute.", {
            let mut s = vec![ramp(5 * MIN, 0.40, 0.50)];
            for i in 0..25 {
                s.push(Step::Steady { secs: MIN, power: 0.50 + 0.06 * i as f32, cadence: None });
            }
            s
        }),
        w("ftp-20", "20 Minute FTP Test", Test, "Free-ride the 20 minute block as hard as you can sustain. FTP is estimated as 95% of the 20 minute average. Wear a heart rate strap to measure your threshold heart rate too.", vec![
            warmup(10),
            reps(3, MIN, 1.05, MIN, 0.55),
            steady(5, 0.55),
            Step::Steady { secs: 5 * MIN, power: 1.05, cadence: None },
            steady(10, 0.50),
            Step::FreeRide {
                secs: 20 * MIN,
                cadence: None,
            },
            cooldown(10),
        ]),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_keeps_one_format() {
        let c = fmt_clock;
        assert_eq!(c(-1.0), "0:00");
        assert_eq!(c(0.0), "0:00");
        assert_eq!(c(0.9), "0:00");
        assert_eq!(c(59.0), "0:59");
        assert_eq!(c(60.0), "1:00");
        assert_eq!(c(61.4), "1:01");
        assert_eq!(c(120.0), "2:00");
        assert_eq!(c(3599.9), "59:59");
        assert_eq!(c(3600.0), "1:00:00");
        assert_eq!(c(3661.0), "1:01:01");
    }

    #[test]
    fn segments_and_targets() {
        let wk = w(
            "t",
            "t",
            Category::Custom,
            "",
            vec![
                ramp(100, 0.5, 1.0),
                reps(2, 10, 1.2, 20, 0.5),
                Step::FreeRide {
                    secs: 30,
                    cadence: None,
                },
            ],
        );
        let segs = wk.segments();
        assert_eq!(segs.len(), 6);
        assert_eq!(wk.duration(), 190.0);
        assert!((target_at(&segs, 50.0).unwrap().0 - 0.75).abs() < 1e-5);
        assert_eq!(target_at(&segs, 105.0), Some((1.2, false)));
        assert_eq!(target_at(&segs, 115.0), Some((0.5, false)));
        assert!(target_at(&segs, 170.0).unwrap().1);
        assert_eq!(target_at(&segs, 190.0), None);
    }

    #[test]
    fn beeps_only_at_real_changes() {
        let wk = w(
            "t",
            "t",
            Category::Custom,
            "",
            vec![
                steady(1, 0.6),
                steady(1, 0.6), // same target: no cue at t=60
                reps(2, 30, 1.2, 30, 0.5),
            ],
        );
        let segs = wk.segments();
        let cues = |from: f32, to: f32| -> Vec<(f32, Beep)> {
            let mut out = Vec::new();
            let mut t = from;
            while t < to {
                if let Some(b) = beep_between(&segs, t, t + 0.1) {
                    out.push(((t + 0.1).floor(), b));
                }
                t += 0.1;
            }
            out
        };
        assert!(cues(55.0, 62.0).is_empty());
        let c = cues(115.0, 121.0);
        assert_eq!(
            c.iter().map(|x| x.1).collect::<Vec<_>>(),
            vec![
                Beep::Countdown,
                Beep::Countdown,
                Beep::Countdown,
                Beep::Change
            ]
        );
        assert_eq!(c.last().unwrap().0, 120.0);
        assert_eq!(cues(236.0, 241.0).last().map(|x| x.1), Some(Beep::Finish));
        // A long jump (window hidden) still yields a single cue.
        assert_eq!(beep_between(&segs, 100.0, 125.0), Some(Beep::Change));
    }

    #[test]
    fn one_hour_at_ftp_is_100_tss() {
        let wk = w("t", "t", Category::Custom, "", vec![steady(60, 1.0)]);
        let (ifac, tss) = wk.load();
        assert!((ifac - 1.0).abs() < 1e-4);
        assert!((tss - 100.0).abs() < 0.1);
    }

    #[test]
    fn best_average_window() {
        let s = [100.0, 100.0, 300.0, 300.0, 100.0];
        assert_eq!(best_average(&s, 2), Some(300.0));
        assert_eq!(best_average(&s, 6), None);
    }

    #[test]
    fn zwo_export_reads_back_the_same() {
        // Every built-in workout survives a trip out and back in.
        for w in builtin() {
            let back = parse_zwo(&to_zwo(&w), "back").unwrap();
            assert_eq!(back.name, w.name);
            assert_eq!(back.steps.len(), w.steps.len(), "{}", w.name);
            // The same to the thousandth of FTP the file holds.
            assert_eq!(to_zwo(&back), to_zwo(&w), "{}", w.name);
        }
        // Names that look like XML stay intact.
        let mut w = builtin().remove(0);
        w.name = "Tom & Jerry <3 \"hills\"".into();
        assert_eq!(parse_zwo(&to_zwo(&w), "x").unwrap().name, w.name);
    }

    #[test]
    fn zwo_import() {
        let xml = r#"<workout_file>
            <author>me</author><name>Test ZWO</name><description>desc</description>
            <sportType>bike</sportType>
            <workout>
              <Warmup Duration="600" PowerLow="0.25" PowerHigh="0.75"/>
              <SteadyState Duration="300" Power="0.9"><textevent timeoffset="0" message="go"/></SteadyState>
              <IntervalsT Repeat="4" OnDuration="60" OffDuration="120" OnPower="1.2" OffPower="0.5"/>
              <FreeRide Duration="120" FlatRoad="1"/>
              <Cooldown Duration="300" PowerLow="0.25" PowerHigh="0.75"/>
            </workout>
          </workout_file>"#;
        let wk = parse_zwo(xml, "x").unwrap();
        assert_eq!(wk.name, "Test ZWO");
        assert_eq!(wk.steps.len(), 5);
        assert_eq!(
            wk.steps[4],
            Step::Ramp {
                secs: 300,
                from: 0.75,
                to: 0.25,
                cadence: None,
            }
        );
        assert_eq!(wk.duration(), (600 + 300 + 4 * 180 + 120 + 300) as f32);
    }

    #[test]
    fn zwo_cadence_targets() {
        let xml = r#"<workout_file><name>Cadence</name><workout>
              <SteadyState Duration="300" Power="0.6" Cadence="95"/>
              <Warmup Duration="120" PowerLow="0.4" PowerHigh="0.6" CadenceLow="80" CadenceHigh="90"/>
              <IntervalsT Repeat="2" OnDuration="30" OffDuration="60" OnPower="1.2" OffPower="0.5" Cadence="110" CadenceResting="85"/>
              <SteadyState Duration="60" Power="0.5"/>
              <SteadyState Duration="60" Power="0.5" Cadence="0"/>
            </workout></workout_file>"#;
        let wk = parse_zwo(xml, "c").unwrap();
        let cad: Vec<Option<f32>> = wk.segments().iter().map(|s| s.cadence).collect();
        // Steady 95; ramp the middle of 80–90; on/off/on/off 110/85;
        // no target; and "0" means no target either.
        assert_eq!(
            cad,
            [95.0, 85.0, 110.0, 85.0, 110.0, 85.0]
                .map(Some)
                .into_iter()
                .chain([None, None])
                .collect::<Vec<_>>()
        );
        let segs = wk.segments();
        assert_eq!(cadence_at(&segs, 10.0), Some(95.0));
        assert_eq!(cadence_at(&segs, 300.0 + 120.0 + 31.0), Some(85.0));
        assert_eq!(cadence_at(&segs, 10_000.0), None);
        assert_eq!(
            segs[0].with_cadence("150 W".into(), " · "),
            "150 W · 95 rpm"
        );
        assert_eq!(segs[6].with_cadence("150 W".into(), " · "), "150 W");
    }

    #[test]
    fn workouts_saved_before_cadence_still_load() {
        // A custom workout as older versions stored it in state.json.
        let old = r#"{"id":"my","name":"Mine","description":"","category":"Custom",
            "steps":[{"Steady":{"secs":600,"power":0.75}},
                     {"Intervals":{"repeat":3,"on_secs":60,"on_power":1.1,"off_secs":60,"off_power":0.5}},
                     {"FreeRide":{"secs":120}}]}"#;
        let wk: Workout = serde_json::from_str(old).unwrap();
        assert!(wk.segments().iter().all(|s| s.cadence.is_none()));
        // And workouts without targets are saved exactly as before.
        let saved = serde_json::to_string(&wk).unwrap();
        assert!(!saved.contains("cadence"), "{saved}");
        let back: Workout = serde_json::from_str(&saved).unwrap();
        assert_eq!(back, wk);
        // Targets are saved when set.
        let with = Workout {
            steps: vec![spin(60, 0.6, 100)],
            ..wk
        };
        let saved = serde_json::to_string(&with).unwrap();
        assert!(saved.contains("\"cadence\":100"), "{saved}");
        assert_eq!(serde_json::from_str::<Workout>(&saved).unwrap(), with);
    }

    #[test]
    fn library_cadence_workouts() {
        let lib = builtin();
        let cb = lib.iter().find(|w| w.id == "cadence-builder").unwrap();
        let rpms: Vec<f32> = cb.segments().iter().filter_map(|s| s.cadence).collect();
        assert_eq!(rpms.iter().cloned().fold(0.0, f32::max), 110.0);
        assert!(rpms.len() >= 12);
        let spin = lib.iter().find(|w| w.id == "recovery-45").unwrap();
        assert!(spin.segments().iter().any(|s| s.cadence == Some(100.0)));
    }

    #[test]
    fn builtin_ids_unique() {
        let lib = builtin();
        let mut ids: Vec<_> = lib.iter().map(|w| w.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), lib.len());
    }

    /// The steps of a VO2 Max 5 × 3 like the one in the history chart's
    /// bug: 12 min warm-up, 5 × (3 min hard, 3 min easy), 10 min cool-down.
    fn vo2_steps() -> Vec<Segment> {
        let mut segs = Vec::new();
        let mut t = 0.0;
        let mut push = |secs: f32, p: f32| {
            segs.push(Segment {
                start: t,
                secs,
                from: p,
                to: p,
                free: false,
                cadence: None,
            });
            t += secs;
        };
        push(720.0, 0.55);
        for _ in 0..5 {
            push(180.0, 1.15);
            push(180.0, 0.5);
        }
        push(600.0, 0.5);
        segs
    }

    /// (start, end, power) of each step as drawn on ride time.
    fn drawn(segs: &[Segment]) -> Vec<(f32, f32, f32)> {
        segs.iter().map(|g| (g.start, g.end(), g.from)).collect()
    }

    #[test]
    fn ridden_steps_without_skips_are_the_plan_cut_at_the_ride_end() {
        let plan = vo2_steps();
        let all = ridden_segments(&plan, &[], 3120.0 + 30.0);
        assert_eq!(drawn(&all), drawn(&plan));
        // Stopped a minute into the third effort: nothing after it.
        let part = ridden_segments(&plan, &[], 1500.0);
        assert_eq!(part.len(), 6);
        assert_eq!((part[5].start, part[5].end()), (1440.0, 1500.0));
    }

    #[test]
    fn a_step_skipped_partway_ends_there() {
        // The ride in the bug: the last recovery (2340-2520 on the workout
        // clock) skipped 3 s in, the cool-down ridden whole, 10 s after.
        let plan = vo2_steps();
        let got = ridden_segments(&plan, &[(2343.0, 2520.0)], 2953.0);
        assert_eq!(got.len(), plan.len());
        let n = got.len();
        assert_eq!((got[n - 2].start, got[n - 2].end()), (2340.0, 2343.0));
        // The cool-down starts where it was reached and is drawn whole.
        assert_eq!((got[n - 1].start, got[n - 1].end()), (2343.0, 2943.0));
        // Nothing for the riding after the workout, so the hover finds no
        // target there.
        assert!(got.iter().all(|g| g.end() <= 2943.0));
    }

    #[test]
    fn a_step_skipped_whole_is_not_drawn() {
        let plan = vo2_steps();
        // 30 s into the first effort, skipped to the end of its recovery:
        // two skips at once, the recovery never ridden.
        let got = ridden_segments(&plan, &[(750.0, 900.0), (750.0, 1080.0)], 1200.0);
        assert_eq!(
            drawn(&got),
            vec![
                (0.0, 720.0, 0.55),
                (720.0, 750.0, 1.15),
                (750.0, 930.0, 1.15),
                (930.0, 1110.0, 0.5),
                (1110.0, 1200.0, 1.15),
            ]
        );
    }

    #[test]
    fn two_skips_each_move_the_steps_after_them() {
        let plan = vo2_steps();
        // The warm-up cut at 5 min, then the second effort (1080-1260 on
        // the workout clock) cut 1 min in.
        let got = ridden_segments(&plan, &[(300.0, 720.0), (720.0, 1260.0)], 900.0);
        assert_eq!(
            drawn(&got),
            vec![
                (0.0, 300.0, 0.55),
                (300.0, 480.0, 1.15),
                (480.0, 660.0, 0.5),
                (660.0, 720.0, 1.15),
                (720.0, 900.0, 0.5),
            ]
        );
    }

    #[test]
    fn a_ramp_skipped_partway_keeps_the_targets_ridden() {
        let plan = vec![Segment {
            start: 0.0,
            secs: 100.0,
            from: 0.5,
            to: 1.0,
            free: false,
            cadence: None,
        }];
        let got = ridden_segments(&plan, &[], 40.0);
        assert!((got[0].to - 0.7).abs() < 1e-6);
        // Started 20 s in with --demo: the ramp from where it was.
        let got = ridden_segments(&plan, &[(0.0, 20.0)], 200.0);
        assert_eq!((got[0].start, got[0].end()), (0.0, 80.0));
        assert!((got[0].from - 0.6).abs() < 1e-6);
        assert!((got[0].to - 1.0).abs() < 1e-6);
    }

    #[test]
    fn old_rides_get_their_skips_back_from_the_laps() {
        let plan = vo2_steps();
        // The laps of the ride in the bug (lap lengths from 1 Hz samples).
        let mut laps = vec![0];
        let mut lens = vec![720];
        lens.extend([180; 9]);
        lens.extend([3, 600, 10]);
        for l in &lens[..lens.len() - 1] {
            laps.push(laps.last().unwrap() + l);
        }
        let n = laps.last().unwrap() + lens.last().unwrap();
        assert_eq!(n, 2953);
        let skips = skips_from_laps(&plan, &laps, n).unwrap();
        assert_eq!(skips, vec![(2343.0, 2520.0)]);
        // The same steps as from the skips the ride keeps now.
        assert_eq!(
            drawn(&ridden_segments(&plan, &skips, n as f32)),
            drawn(&ridden_segments(&plan, &[(2343.0, 2520.0)], n as f32))
        );
        // Laps that ran their steps' length mean no skips, a second off
        // here and there or not.
        let laps = [0, 721, 900, 1081];
        assert_eq!(skips_from_laps(&plan, &laps, 1200), Some(vec![]));
        // A whole step skipped: the lap after the cut short one fits a
        // later step (the 10 min cool-down after a cut 3 min effort).
        let laps = [0, 720, 800];
        assert_eq!(
            skips_from_laps(&plan, &laps, 1400),
            Some(vec![(800.0, 2520.0)])
        );
    }

    #[test]
    fn laps_that_dont_fit_the_steps_leave_the_plan() {
        let plan = vo2_steps();
        // A first lap longer than the warm-up.
        assert_eq!(skips_from_laps(&plan, &[0, 900], 1200), None);
        // A file without laps.
        assert_eq!(skips_from_laps(&plan, &[], 1200), None);
        // After a cut short effort, a 5 min lap can only be the cool-down
        // cut short too, and then two laps after the workout can't be.
        assert_eq!(
            skips_from_laps(&plan, &[0, 720, 800, 1100], 1300),
            Some(vec![(800.0, 2520.0), (1100.0, 3120.0)])
        );
        assert_eq!(
            skips_from_laps(&plan, &[0, 720, 800, 1100, 1200], 1300),
            None
        );
    }

    #[test]
    fn the_last_step_runs_to_the_end_of_the_ride() {
        let plan = vo2_steps();
        // Skipped into the cool-down and stopped partway through it.
        let laps = [0, 100];
        let skips = skips_from_laps(&plan, &laps, 400).unwrap();
        assert_eq!(skips, vec![(100.0, 2520.0)]);
        let got = ridden_segments(&plan, &skips, 400.0);
        assert_eq!(drawn(&got), vec![(0.0, 100.0, 0.55), (100.0, 400.0, 0.5)]);
    }

    #[test]
    fn erg_in_watts_and_mrc_in_percent() {
        let erg = "[COURSE HEADER]\r\nVERSION = 2\r\nUNITS = ENGLISH\r\n\
                   DESCRIPTION = Two over-unders\r\nFTP = 250\r\nMINUTES WATTS\r\n\
                   [END COURSE HEADER]\r\n[COURSE DATA]\r\n\
                   0.00\t125\r\n10.00\t175\r\n10.00\t250\r\n15.00\t250\r\n\
                   15.00\t250\r\n20.00\t250\r\n20.00\t125\r\n25.50\t125\r\n\
                   [END COURSE DATA]\r\n[COURSE TEXT]\r\n60\tGo!\t5\r\n[END COURSE TEXT]\r\n";
        let w = parse_erg(erg, "erg-ou", "Over unders", 300.0, false).unwrap();
        assert_eq!(w.name, "Over unders");
        assert_eq!(w.description, "Two over-unders");
        // The file's own FTP, not the rider's; the two 250 W rows joined.
        assert_eq!(
            w.steps,
            vec![
                ramp(600, 0.5, 175.0 / 250.0),
                Step::Steady {
                    secs: 600,
                    power: 1.0,
                    cadence: None
                },
                Step::Steady {
                    secs: 330,
                    power: 0.5,
                    cadence: None
                },
            ]
        );
        // Without an FTP in the file, the rider's.
        let plain = "MINUTES WATTS\n0 150\n5 150\n";
        let w = parse_erg(plain, "e", "e", 300.0, false).unwrap();
        assert_eq!(w.steps, vec![steady_secs(300, 0.5)]);

        let mrc = "[COURSE HEADER]\nMINUTES PERCENT\n[END COURSE HEADER]\n\
                   [COURSE DATA]\n0,55\n2.5,55\n2.5,105\n3.5,105\n[END COURSE DATA]\n";
        let w = parse_erg(mrc, "m", "m", 300.0, true).unwrap();
        assert_eq!(w.steps, vec![steady_secs(150, 0.55), steady_secs(60, 1.05)]);
        assert!(parse_erg("[COURSE DATA]\n[END COURSE DATA]", "x", "x", 250.0, false).is_err());
    }

    fn steady_secs(secs: u32, power: f32) -> Step {
        Step::Steady {
            secs,
            power,
            cadence: None,
        }
    }

    #[test]
    fn fit_workout_steps_repeats_and_targets() {
        use crate::fit::test_file::*;
        // A step: index, duration type and value, target type and value,
        // custom low and high, then any more fields.
        let step = |i: u16, dur: u8, val: u32, tgt: u8, tv: u32, lo: u32, hi: u32, more: Vec<F>| {
            let mut f = vec![
                u16f(254, i),
                u8f(1, dur),
                u32f(2, val),
                u8f(3, tgt),
                u32f(4, tv),
                u32f(5, lo),
                u32f(6, hi),
            ];
            f.extend(more);
            (27, f)
        };
        let f = file(&[
            (0, vec![u8f(0, 5)]),
            (26, vec![text(8, "Threshold 4x4"), text(17, "Hold it")]),
            // 10 min warm-up in 50-60% of FTP.
            step(0, 0, 600_000, 4, 0, 50, 60, vec![]),
            // 4 x (4 min at 300-310 W, 2 min in zone 1).
            step(1, 0, 240_000, 4, 0, 1300, 1310, vec![]),
            step(2, 0, 120_000, 4, 1, 0, 0, vec![]),
            step(3, 6, 1, 2, 4, 0, 0, vec![]),
            // 2 x (1 min at 90-100 rpm free, 30 s at 120%, 30 s at 50%).
            step(4, 0, 60_000, 3, 0, 90, 100, vec![]),
            step(5, 0, 30_000, 4, 0, 120, 120, vec![]),
            step(
                6,
                0,
                30_000,
                4,
                0,
                50,
                50,
                vec![u8f(19, 3), u32f(21, 85), u32f(22, 85)],
            ),
            step(7, 6, 4, 2, 2, 0, 0, vec![]),
            // Cool down until the lap button: left out.
            step(8, 5, 0, 2, 0, 0, 0, vec![]),
        ]);
        let m = crate::fit::read(&f).unwrap();
        let (w, skipped) = parse_fit_workout(&m, "fit-t", "file name", 300.0).unwrap();
        assert_eq!(w.name, "Threshold 4x4");
        assert_eq!(w.description, "Hold it");
        assert_eq!(skipped, 1);
        let free = Step::FreeRide {
            secs: 60,
            cadence: Some(95),
        };
        let hard = steady_secs(30, 1.2);
        let easy = Step::Steady {
            secs: 30,
            power: 0.5,
            cadence: Some(85),
        };
        assert_eq!(
            w.steps,
            vec![
                steady_secs(600, 0.55),
                Step::Intervals {
                    repeat: 4,
                    on_secs: 240,
                    on_power: 305.0 / 300.0,
                    off_secs: 120,
                    off_power: 0.5,
                    on_cadence: None,
                    off_cadence: None,
                },
                free.clone(),
                hard.clone(),
                easy.clone(),
                free,
                hard,
                easy,
            ]
        );
        assert_eq!(w.duration(), 600.0 + 4.0 * 360.0 + 2.0 * 120.0);

        // Nothing timed: nothing to ride.
        let f = file(&[(0, vec![u8f(0, 5)]), step(0, 1, 50_000, 4, 3, 0, 0, vec![])]);
        let m = crate::fit::read(&f).unwrap();
        assert!(parse_fit_workout(&m, "x", "x", 250.0).is_err());
    }
}
