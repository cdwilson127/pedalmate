//! A ride in progress: physics for virtual speed, trainer control decisions,
//! 1 Hz recording and TCX export.

use crate::devices::Control;
use crate::gears;
use crate::route::Route;
use crate::workout::{self, Segment, Workout};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Follow a structured workout in ERG mode.
    Workout,
    /// Resistance follows the route grade.
    Route,
    /// Manually chosen grade.
    Slope,
    /// Hold a target heart rate by adjusting ERG power.
    HeartRate,
}

/// Heart-rate mode controller: nudges power every few seconds, slowly,
/// because heart rate lags effort by a minute or more.
#[derive(Debug, Clone, Copy)]
pub struct HrControl {
    pub target_bpm: f32,
    /// Current power target in watts (None until the ride starts).
    pub power: Option<f32>,
    /// Seconds without a heart rate reading.
    pub missing: f64,
    last_adjust: f64,
}

impl HrControl {
    const PERIOD: f64 = 10.0;
    const MAX_UP: f32 = 6.0;
    const MAX_DOWN: f32 = 10.0;

    pub fn new(target_bpm: f32) -> HrControl {
        HrControl {
            target_bpm,
            power: None,
            missing: 0.0,
            last_adjust: 0.0,
        }
    }

    /// Advance the controller; returns the power target.
    pub fn update(&mut self, clock: f64, dt: f64, hr: Option<f32>, ftp: f32) -> f32 {
        let (lo, hi) = (0.35 * ftp, 1.05 * ftp);
        let p = *self.power.get_or_insert(0.5 * ftp);
        self.missing = if hr.is_some() { 0.0 } else { self.missing + dt };
        if clock - self.last_adjust < Self::PERIOD {
            return p;
        }
        self.last_adjust = clock;
        let Some(hr) = hr else { return p };
        let err = self.target_bpm - hr;
        // Ignore small wobbles; step up gently, back off a little faster.
        let step = if err.abs() < 2.0 {
            0.0
        } else {
            (err * 0.8).clamp(-Self::MAX_DOWN, Self::MAX_UP)
        };
        let p = (p + step).clamp(lo, hi);
        self.power = Some(p);
        p
    }
}

/// What virtual shifting is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gearing {
    /// Switched off (or a real cassette): the trainer follows the road.
    Off,
    /// The gear and your cadence set the trainer's power.
    Driving,
    /// The trainer is holding a workout's (or heart rate mode's) power:
    /// the gears wait for free riding.
    Erg,
    /// No cadence from the trainer or a sensor, so the gears cannot work:
    /// the trainer follows the road meanwhile.
    NoCadence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ready,
    Running,
    Paused,
}

/// ERG holds a power whatever your cadence, so as your legs slow the
/// trainer pushes back harder on each pedal stroke (the same watts at half
/// the cadence is twice the force) until you grind to a stop. Below an
/// easing cadence this lowers the power so the force on the pedals stays
/// what it was at that cadence, and gives the power back gently as you
/// spin up again. A dip shorter than `HOLD` (a dropped reading, a moment
/// out of the saddle) changes nothing.
#[derive(Debug, Clone, Copy)]
pub struct CadenceEase {
    /// The share of the target power the trainer is asked for (1: all).
    share: f32,
    /// Seconds the cadence has been below the easing cadence.
    low_for: f64,
}

impl Default for CadenceEase {
    fn default() -> Self {
        CadenceEase {
            share: 1.0,
            low_for: 0.0,
        }
    }
}

impl CadenceEase {
    /// Below this cadence (rpm) the power eases, unless the workout asks
    /// for a slower one.
    pub const EASE_RPM: f32 = 55.0;
    /// The least share of the target kept, however slow the pedals.
    const FLOOR: f32 = 0.3;
    /// Seconds below the easing cadence before the power eases.
    const HOLD: f64 = 2.0;
    /// How quickly the power eases off, and comes back (time constants, s).
    const DOWN_SECS: f32 = 1.0;
    const UP_SECS: f32 = 4.0;

    /// The cadence below which the power eases: `EASE_RPM`, or 10 rpm
    /// under a slower cadence the workout asks for (strength intervals).
    pub fn threshold(target_cadence: Option<f32>) -> f32 {
        target_cadence.map_or(Self::EASE_RPM, |t| (t - 10.0).clamp(30.0, Self::EASE_RPM))
    }

    /// Advance by `dt` seconds with the cadence `rpm` (None: no cadence
    /// from anything, so nothing to go by); returns the share of the
    /// target power to ask for.
    pub fn update(&mut self, dt: f64, rpm: Option<f32>, threshold: f32) -> f32 {
        let want = match rpm {
            Some(r) if r < threshold => {
                self.low_for += dt;
                if self.low_for >= Self::HOLD {
                    (r / threshold).clamp(Self::FLOOR, 1.0)
                } else {
                    self.share
                }
            }
            _ => {
                self.low_for = 0.0;
                1.0
            }
        };
        let secs = if want < self.share {
            Self::DOWN_SECS
        } else {
            Self::UP_SECS
        };
        self.share += (want - self.share) * (1.0 - (-dt as f32 / secs).exp());
        if self.share > 0.999 {
            self.share = 1.0;
        }
        self.share
    }

    /// The share of the target power asked for just now.
    pub fn share(&self) -> f32 {
        self.share
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Live {
    pub power: f32,
    pub cadence: Option<f32>,
    pub hr: Option<f32>,
    /// Speed reported by the trainer (wheel speed on wheel-on trainers).
    pub speed_kmh: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub time: DateTime<Utc>,
    /// Workout clock when the sample was taken (moving time plus skipped steps).
    pub elapsed: f32,
    pub power: f32,
    pub cadence: Option<f32>,
    pub hr: Option<f32>,
    pub speed: f32,
    pub distance: f64,
    pub ele: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Physics {
    pub mass: f32,
    pub cda: f32,
    pub crr: f32,
    /// Use the trainer's reported speed when it has one, instead of
    /// computing a virtual speed from power and gradient.
    pub trainer_speed: bool,
    /// Riding close behind your companion saves effort, as outdoors.
    pub drafting: bool,
    /// Ride workouts and heart rate rides (where the trainer holds a power,
    /// whatever the road does) as if the road were flat: speed and distance
    /// ignore the hills (their climbing never counts; see `update`).
    pub flat_workouts: bool,
    /// Where the trainer holds a power (ERG), ease it while your cadence
    /// is low, so you don't grind to a stop (see `CadenceEase`).
    pub ease_low_cadence: bool,
}

impl Physics {
    /// The same physics on this frame and these wheels: their mass added,
    /// and their drag factor on `cda`. Today's gear changes nothing, to the
    /// last digit.
    pub fn with_gear(self, g: crate::catalogue::Gear) -> Physics {
        Physics {
            mass: self.mass + g.kg,
            cda: self.cda * g.drag,
            ..self
        }
    }

    /// `with_gear` where our own physics works out the speed: not in
    /// trainer-speed mode (the trainer's speed, and the drafting that reads
    /// `mass` and `cda`, stay as they were), but with virtual shifting on,
    /// which sets that mode aside and works the road speed out from the gear.
    pub fn geared(self, g: crate::catalogue::Gear, shifting: bool) -> Physics {
        if self.trainer_speed && !shifting {
            self
        } else {
            self.with_gear(g)
        }
    }
}

/// The share of air drag saved riding `gap` metres behind another rider:
/// about a third at half a metre, a quarter at 2 m, a tenth at 5 m,
/// nothing beyond 15 m. Riding just ahead of someone saves a little too.
pub fn draft_saving(gap: f64) -> f64 {
    if gap > 0.2 && gap <= 15.0 {
        0.35 * (-(gap - 0.5).max(0.0) / 4.0).exp()
    } else if (-1.2..=-0.2).contains(&gap) {
        0.03
    } else {
        0.0
    }
}

/// How much less steep the road feels with `saving` of the air drag gone at
/// `speed` m/s: the trainer's resistance follows the gradient, so drafting
/// takes it down by the drag saved, as a gradient.
pub fn draft_grade(saving: f64, speed: f64, phys: &Physics) -> f64 {
    let drag = 0.5 * 1.204 * phys.cda as f64 * speed * speed;
    saving * drag / (phys.mass as f64 * 9.81) * 100.0
}

/// How a saved ride came about: only rides ridden in the app on a real
/// trainer or power source earn XP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RideSource {
    /// Ridden in the app (what every ride saved before this field was).
    #[default]
    Ridden,
    /// Ridden on the simulated trainer.
    Simulated,
    /// A file brought in from elsewhere.
    Imported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub start: DateTime<Local>,
    pub name: String,
    pub workout_id: Option<String>,
    pub secs: f32,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub avg_power: f32,
    pub np: f32,
    pub tss: f32,
    pub kj: f32,
    pub avg_hr: Option<f32>,
    pub avg_cadence: Option<f32>,
    pub file: String,
    #[serde(default)]
    pub ftp_estimate: Option<f32>,
    /// A higher FTP than the one set, from the ride's best 20 minutes or
    /// hour (rides other than the FTP tests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ftp_suggestion: Option<crate::progress::FtpSuggestion>,
    /// Threshold heart rate measured by the 20-minute test.
    #[serde(default)]
    pub lthr_estimate: Option<f32>,
    /// Seconds in each heart rate zone (Z1-Z5).
    #[serde(default)]
    pub hr_zones: Vec<f32>,
    /// Seconds in each power zone (Z1-Z7; rides saved before Z7 came have six,
    /// their Z6 holding what is now Z7).
    #[serde(default)]
    pub power_zones: Vec<f32>,
    #[serde(default)]
    pub max_hr: Option<f32>,
    /// intervals.icu activity id once uploaded.
    #[serde(default)]
    pub icu_id: Option<String>,
    /// Strava activity id once uploaded.
    #[serde(default)]
    pub strava_id: Option<String>,
    /// Best average power per power-curve duration: (seconds, watts).
    #[serde(default)]
    pub best: Vec<(u32, f32)>,
    /// Route the ride was on (for ghost rides).
    #[serde(default)]
    pub route_id: Option<String>,
    /// Ridden, simulated or imported (old rides count as ridden).
    #[serde(default)]
    pub source: RideSource,
    /// Seconds ridden with at least one real rider within 200 m (virtual
    /// riders do not count). Rides saved before this was kept say 0.
    #[serde(default)]
    pub with_others_secs: f32,
    /// Reactions you sent on the ride.
    #[serde(default)]
    pub reactions_sent: u32,
    /// The ride's workout was finished, not just started.
    #[serde(default)]
    pub workout_done: bool,
    /// The whole route was ridden: a full lap, or start to finish.
    #[serde(default)]
    pub route_done: bool,
    /// The frame (a `catalogue` id) the ride was ridden on; none for rides
    /// saved before this was kept.
    #[serde(default)]
    pub frame: Option<u8>,
    /// The wheels (a `catalogue` id), likewise.
    #[serde(default)]
    pub wheels: Option<u8>,
    /// Each "skip step" in a workout: (ride second, workout second the
    /// workout jumped to). None for rides saved before skips were kept:
    /// History rebuilds them from the laps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skips: Option<Vec<(f32, f32)>>,
}

/// Rides start just past the start/finish arch.
pub const START_OFFSET: f64 = 12.0;

/// Speed after `dt` seconds of riding at `power` watts on a `grade` percent
/// road: drive force against gravity, rolling resistance and aero drag.
pub fn virtual_speed(v: f64, power: f32, grade: f64, phys: &Physics, dt: f64) -> f64 {
    let theta = (grade / 100.0).atan();
    let m = phys.mass as f64;
    let drive = power as f64 * 0.97 / v.max(1.5);
    let resist = m * 9.81 * (theta.sin() + phys.crr as f64 * theta.cos())
        + 0.5 * 1.204 * phys.cda as f64 * v * v;
    let v = (v + (drive - resist) / m * dt).clamp(0.0, 30.0);
    if power < 1.0 && v < 0.6 {
        0.0
    } else {
        v
    }
}

/// A rider who rides at a steady power, with the same physics as you.
#[derive(Debug, Clone, PartialEq)]
pub struct Pacer {
    pub watts: f32,
    pub distance: f64,
    pub speed: f64,
}

/// A previous ride on the same route, replayed second by second.
#[derive(Debug, Clone, PartialEq)]
pub struct Ghost {
    /// Short description, e.g. "Fri 30 Oct".
    pub label: String,
    /// Distance at each second of moving time.
    pub track: Vec<f64>,
}

impl Ghost {
    pub fn from_samples(label: String, samples: &[Sample]) -> Option<Ghost> {
        let mut track: Vec<f64> = samples.iter().map(|s| s.distance).collect();
        // Keep it monotonic even if a file has a glitch.
        for i in 1..track.len() {
            track[i] = track[i].max(track[i - 1]);
        }
        (track.len() >= 10 && track.last().is_some_and(|d| *d > 200.0))
            .then_some(Ghost { label, track })
    }

    /// Distance after `t` seconds of moving time.
    pub fn distance_at(&self, t: f64) -> f64 {
        let i = t.max(0.0).floor() as usize;
        match (self.track.get(i), self.track.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * (t - i as f64),
            _ => self.track.last().copied().unwrap_or(0.0),
        }
    }

    /// Moving time at which the ghost passed `d` metres, if it got that far.
    pub fn time_at(&self, d: f64) -> Option<f64> {
        let i = self.track.partition_point(|&x| x < d);
        if i >= self.track.len() {
            return None;
        }
        if i == 0 {
            return Some(0.0);
        }
        let (a, b) = (self.track[i - 1], self.track[i]);
        let f = if b > a { (d - a) / (b - a) } else { 0.0 };
        Some(i as f64 - 1.0 + f)
    }

    pub fn duration(&self) -> f64 {
        self.track.len().saturating_sub(1) as f64
    }
}

/// Someone to ride with.
#[derive(Debug, Clone, PartialEq)]
pub enum Companion {
    Pacer(Pacer),
    Ghost(Ghost),
}

impl Companion {
    pub fn pacer(watts: f32) -> Companion {
        Companion::Pacer(Pacer {
            watts,
            distance: 0.0,
            speed: 0.0,
        })
    }

    /// The same companion back at the start line, for a new ride.
    pub fn restarted(&self) -> Companion {
        match self {
            Companion::Pacer(p) => Companion::pacer(p.watts),
            g => g.clone(),
        }
    }
}

/// What a summary needs besides the samples.
pub struct SummaryMeta {
    pub start: DateTime<Local>,
    pub name: String,
    pub workout_id: Option<String>,
}

/// Totals, training load and time in zones for 1 Hz samples.
pub fn summarize(
    samples: &[Sample],
    meta: SummaryMeta,
    ftp: f32,
    zones: &crate::charts::HrZones,
    file: String,
) -> Summary {
    let p: Vec<f32> = samples.iter().map(|s| s.power).collect();
    let np = workout::normalized_power(&p);
    let secs = samples.len() as f32;
    let ifac = if ftp > 0.0 { np / ftp } else { 0.0 };
    let mean = |f: &dyn Fn(&Sample) -> Option<f32>| {
        let v: Vec<f32> = samples.iter().filter_map(f).filter(|v| *v > 0.0).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
    };
    let mut hr_zones = vec![0.0; 5];
    for h in samples.iter().filter_map(|s| s.hr).filter(|h| *h > 0.0) {
        hr_zones[zones.zone(h)] += 1.0;
    }
    let mut power_zones = vec![0.0; 7];
    if ftp > 0.0 {
        for s in samples {
            power_zones[crate::charts::power_zone(s.power / ftp)] += 1.0;
        }
    }
    let ascent = samples
        .windows(2)
        .map(|w| w[1].ele - w[0].ele)
        .filter(|c| *c > 0.0 && *c < 5.0)
        .sum();
    Summary {
        start: meta.start,
        name: meta.name,
        workout_id: meta.workout_id,
        secs,
        distance_m: samples.last().map(|s| s.distance).unwrap_or(0.0),
        ascent_m: ascent,
        avg_power: p.iter().sum::<f32>() / secs.max(1.0),
        np,
        tss: secs / 3600.0 * ifac * ifac * 100.0,
        kj: p.iter().sum::<f32>() / 1000.0,
        avg_hr: mean(&|s| s.hr),
        avg_cadence: mean(&|s| s.cadence),
        file,
        ftp_estimate: None,
        ftp_suggestion: None,
        lthr_estimate: None,
        hr_zones,
        power_zones,
        max_hr: samples
            .iter()
            .filter_map(|s| s.hr)
            .fold(None, |m, h| Some(m.map_or(h, |m: f32| m.max(h)))),
        icu_id: None,
        strava_id: None,
        best: crate::progress::best_curve(samples),
        route_id: None,
        source: RideSource::Ridden,
        with_others_secs: 0.0,
        reactions_sent: 0,
        workout_done: false,
        route_done: false,
        frame: None,
        wheels: None,
        skips: None,
    }
}

pub struct Ride {
    pub mode: Mode,
    pub workout: Option<Workout>,
    pub segs: Vec<Segment>,
    /// Date of the calendar entry this ride was started from.
    pub plan_date: Option<chrono::NaiveDate>,
    pub state: State,
    pub started: Option<DateTime<Local>>,
    /// Moving time.
    pub elapsed: f64,
    /// Workout time skipped with "skip step" (the workout clock runs ahead
    /// of moving time by this much).
    pub skipped: f64,
    /// Each jump of the workout clock: (moving time, workout time after it).
    pub skips: Vec<(f32, f32)>,
    /// Where on the road the ride began, in metres along the route. Not
    /// ridden: `distance` counts only what was.
    pub start_pos: f64,
    /// Whether the rider has turned round and rides towards the start of
    /// the route (see `uturn`). `distance` keeps adding up either way;
    /// the place on the road counts back.
    pub going_back: bool,
    /// What turning round added to the place on the road, so it carries on
    /// from where the turn was made (see `route_pos`).
    turn_shift: f64,
    pub distance: f64,
    pub speed: f64,
    pub ascent: f64,
    pub intensity: f32,
    pub manual_grade: f32,
    pub hr_control: HrControl,
    pub samples: Vec<Sample>,
    pub crank_angle: f32,
    /// Whether `speed` currently comes from the trainer.
    pub speed_from_trainer: bool,
    pub companion: Option<Companion>,
    pub companion_crank: f32,
    /// How fast the companion is going, in metres per second.
    pub companion_speed: f64,
    /// For the riders in the 3D view: how hard you ride (power / FTP) and
    /// whether your pedals turn; the same for your companion.
    pub effort: f32,
    pub pedalling: bool,
    pub companion_effort: f32,
    pub companion_pedalling: bool,
    /// The share of your air drag saved by drafting just now.
    pub draft: f64,
    /// Metres to the rider ahead you are drafting behind, if "Draft behind
    /// other riders" is on and there is one: set by the app each frame.
    pub pack: Option<f64>,
    /// The saving in `draft` comes from the rider ahead, not the companion.
    pub pack_draft: bool,
    next_sample: f64,
    idle_for: f64,
    last_ele: Option<f64>,
    /// The altitude recorded with the ride: it follows the road only while
    /// the trainer does (see `update`), so the climbing worked out from it,
    /// here or by Strava and intervals.icu, is climbing really ridden.
    rec_ele: f64,
    last_sent: Option<(Control, f64)>,
    clock: f64,
    /// Virtual shifting: the gear (an index into `gears::GEARS`), or None
    /// when it is off. Set by the app before each update.
    pub gear: Option<usize>,
    /// What the gears are doing.
    pub gearing: Gearing,
    /// The power the gears ask of the trainer, eased towards its target.
    gear_watts: Option<f32>,
    /// The gear the gears last rode in, to tell a shift.
    last_gear: Option<usize>,
    /// When (on `clock`) the last shift was.
    shifted_at: Option<f64>,
    /// Whether the last command sent was a shift's.
    sent_shifting: bool,
    /// Eases an ERG target while your cadence is low, so you don't stall.
    ease: CadenceEase,
}

/// Coasting riders hold their pedals level: ease the crank angle (0 with
/// the right pedal at the top) towards the nearest level position.
fn level_cranks(angle: f32, dt: f64) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let level = ((angle - FRAC_PI_2) / PI).round() * PI + FRAC_PI_2;
    let k = 1.0 - (-dt as f32 * 4.0).exp();
    (angle + (level - angle) * k).rem_euclid(std::f32::consts::TAU)
}

impl Ride {
    pub fn new(mode: Mode, workout: Option<Workout>, plan_date: Option<chrono::NaiveDate>) -> Ride {
        let segs = workout.as_ref().map(|w| w.segments()).unwrap_or_default();
        Ride {
            mode,
            workout,
            segs,
            plan_date,
            state: State::Ready,
            started: None,
            elapsed: 0.0,
            skipped: 0.0,
            skips: Vec::new(),
            start_pos: START_OFFSET,
            going_back: false,
            turn_shift: 0.0,
            distance: 0.0,
            speed: 0.0,
            ascent: 0.0,
            intensity: 1.0,
            manual_grade: 1.0,
            hr_control: HrControl::new(130.0),
            samples: Vec::new(),
            crank_angle: 0.0,
            speed_from_trainer: false,
            companion: None,
            companion_crank: 0.0,
            companion_speed: 0.0,
            effort: 0.0,
            pedalling: false,
            companion_effort: 0.0,
            companion_pedalling: false,
            draft: 0.0,
            pack: None,
            pack_draft: false,
            next_sample: 0.0,
            idle_for: 0.0,
            last_ele: None,
            rec_ele: 0.0,
            last_sent: None,
            clock: 0.0,
            gear: None,
            gearing: Gearing::Off,
            gear_watts: None,
            last_gear: None,
            shifted_at: None,
            sent_shifting: false,
            ease: CadenceEase::default(),
        }
    }

    pub fn duration(&self) -> Option<f32> {
        self.workout.as_ref().map(|w| w.duration())
    }

    /// Position in the workout, in seconds.
    pub fn workout_time(&self) -> f64 {
        self.elapsed + self.skipped
    }

    /// Riding a workout that is not finished yet (what others are told).
    pub fn on_workout(&self) -> bool {
        self.mode == Mode::Workout && self.workout.is_some() && !self.workout_done()
    }

    pub fn workout_done(&self) -> bool {
        self.duration()
            .is_some_and(|d| self.workout_time() as f32 >= d)
    }

    /// Jump to the start of the next workout step.
    pub fn skip_step(&mut self) {
        let t = self.workout_time() as f32;
        if let Some(i) = workout::segment_index(&self.segs, t) {
            self.skipped += (self.segs[i].end() - t) as f64;
            self.skips
                .push((self.elapsed as f32, self.workout_time() as f32));
        }
    }

    /// Current target as (fraction of FTP, free ride).
    pub fn target(&self) -> Option<(f32, bool)> {
        if self.mode != Mode::Workout {
            return None;
        }
        workout::target_at(&self.segs, self.workout_time() as f32)
            .map(|(p, free)| (p * self.intensity, free))
    }

    /// The workout's cadence target (rpm) right now, if it sets one.
    pub fn target_cadence(&self) -> Option<f32> {
        if self.mode != Mode::Workout {
            return None;
        }
        workout::cadence_at(&self.segs, self.workout_time() as f32)
    }

    /// Whether the climbing so far is worth showing: on a heart rate ride,
    /// or a workout that has had no free-ride climbing, there is none.
    pub fn shows_climbing(&self) -> bool {
        matches!(self.mode, Mode::Route | Mode::Slope) || self.ascent >= 0.5
    }

    /// What comes after workout step `i`, for the screens and the phone:
    /// "Next: 3 min at 150 W, 90 rpm" or "Next: 5 min free ride". None
    /// after the last step.
    pub fn next_step(&self, i: usize, ftp: f32) -> Option<String> {
        let n = self.segs.get(i + 1)?;
        let text = if n.free {
            format!("Next: {} free ride", crate::text::duration(n.secs))
        } else {
            format!(
                "Next: {} at {:.0} W",
                crate::text::duration(n.secs),
                n.from * self.intensity * ftp
            )
        };
        Some(n.with_cadence(text, ", "))
    }

    pub fn target_watts(&self, ftp: f32) -> Option<f32> {
        if self.mode == Mode::HeartRate {
            return self.hr_control.power.map(f32::round);
        }
        self.target().filter(|t| !t.1).map(|t| (t.0 * ftp).round())
    }

    /// While a low cadence has the trainer easing off the target: the
    /// power it is asking for instead.
    pub fn eased_watts(&self, ftp: f32) -> Option<f32> {
        if self.ease.share() > 0.98 {
            return None;
        }
        self.target_watts(ftp)
            .map(|t| (t * self.ease.share()).round())
    }

    /// Jump the workout clock (used by `--demo --workout`).
    pub fn skip_to(&mut self, t: f64) {
        self.skipped = t - self.elapsed;
        self.skips.push((self.elapsed as f32, t as f32));
    }

    /// Position along the route (where the ride began plus distance
    /// ridden, which counts back along the road after a U-turn).
    pub fn route_pos(&self) -> f64 {
        self.start_pos + self.turn_shift + self.way() * self.distance
    }

    /// +1 riding the way the route runs, -1 after a U-turn.
    pub fn way(&self) -> f64 {
        if self.going_back {
            -1.0
        } else {
            1.0
        }
    }

    /// The road's grade (percent) in the way you ride: a climb is a descent
    /// after a U-turn.
    pub fn road_grade(&self, route: &Route) -> f64 {
        self.way() * route.grade(self.route_pos())
    }

    /// Turn round on the road: your place now counts back (or on again)
    /// from where you are, while the distance you have ridden carries on
    /// adding up. A ghost cannot turn with you, so it drops out (returns
    /// true if one did); a pacer turns with you.
    pub fn uturn(&mut self) -> bool {
        let here = self.route_pos();
        self.going_back = !self.going_back;
        // Continue from `here`: start_pos + turn_shift + way * distance.
        self.turn_shift = here - self.start_pos - self.way() * self.distance;
        if matches!(self.companion, Some(Companion::Ghost(_))) {
            self.companion = None;
            return true;
        }
        false
    }

    /// Where your companion is along the road: the gap to them is along
    /// the way you ride.
    pub fn companion_pos(&self) -> Option<f64> {
        self.companion_gap()
            .map(|gap| self.route_pos() + self.way() * gap)
    }

    /// Whether you are at the end of a point-to-point road in the way you
    /// ride (the finish ahead of you, or the start behind you) and could
    /// turn round there.
    pub fn at_road_end(&self, route: &Route) -> bool {
        route.shape() == crate::route::Shape::PointToPoint
            && if self.going_back {
                self.route_pos() <= 0.5
            } else {
                self.route_pos() >= route.length
            }
    }

    /// Stop at either end of a point-to-point road (a loop has none): ride
    /// no further than its start or the end of the road beyond its finish.
    fn stop_at_road_ends(&mut self, route: &Route) {
        if route.shape() != crate::route::Shape::PointToPoint {
            return;
        }
        let pos = self.route_pos();
        let over = if pos < 0.0 {
            pos
        } else if pos > route.span() {
            pos - route.span()
        } else {
            return;
        };
        // Take back the part of this step that went past the end.
        self.distance -= over.abs();
        self.speed = 0.0;
    }

    /// The companion's distance ridden, in metres.
    pub fn companion_distance(&self) -> Option<f64> {
        match self.companion.as_ref()? {
            Companion::Pacer(p) => Some(p.distance),
            Companion::Ghost(g) => Some(g.distance_at(self.elapsed)),
        }
    }

    /// Metres the companion is ahead of you (negative: behind).
    pub fn companion_gap(&self) -> Option<f64> {
        self.companion_distance().map(|d| d - self.distance)
    }

    /// Seconds you are behind the ghost (negative: ahead). None when the
    /// ghost's ride was shorter than yours so far.
    pub fn ghost_time_gap(&self) -> Option<f64> {
        let Some(Companion::Ghost(g)) = &self.companion else {
            return None;
        };
        g.time_at(self.distance).map(|t| self.elapsed - t)
    }

    /// How long the rider has not been moving, in seconds of riding.
    pub fn idle_secs(&self) -> f64 {
        self.idle_for
    }

    pub fn start(&mut self) {
        if self.started.is_none() {
            self.started = Some(Local::now());
        }
        self.state = State::Running;
    }

    /// Bring back a ride that was finished: paused where it stopped, its
    /// trainer command sent afresh (the trainer was set flat on Finish).
    pub fn resume(&mut self) {
        self.state = State::Paused;
        self.last_sent = None;
    }

    /// Advance the ride by `dt` seconds. Returns a trainer command when one
    /// needs to be sent.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        dt: f64,
        live: Live,
        route: &Route,
        phys: Physics,
        ftp: f32,
        difficulty: f32,
        auto_pause: bool,
    ) -> Option<Control> {
        self.clock += dt;
        // The trainer holds a power in both, whatever the road does.
        let flat = phys.flat_workouts && matches!(self.mode, Mode::Workout | Mode::HeartRate);
        let road_grade = if flat { 0.0 } else { self.road_grade(route) };
        let running = self.state == State::Running;
        if running {
            // With virtual shifting the bike has one fixed cog, so the
            // trainer's flywheel speed says nothing about the road speed.
            let trainer = live
                .speed_kmh
                .filter(|_| phys.trainer_speed && self.gear.is_none());
            self.speed_from_trainer = trainer.is_some();
            if let Some(kmh) = trainer {
                // Lightly smoothed so the world does not jerk between packets.
                let target = (kmh as f64 / 3.6).clamp(0.0, 30.0);
                self.speed += (target - self.speed) * (dt * 4.0).min(1.0);
            }
            // Drafting: behind your companion you push less air.
            let gap = self.companion_gap().unwrap_or(f64::INFINITY);
            let companion = if phys.drafting {
                draft_saving(gap)
            } else {
                0.0
            };
            // The better of the two shelters, never both. A workout has no
            // shelter from other riders: the trainer holds its watts, so
            // sitting on a wheel would only make you faster than your power
            // says, and the others on the road would see that.
            let pack = self
                .pack
                .filter(|_| self.mode != Mode::Workout)
                .map_or(0.0, draft_saving);
            self.pack_draft = pack > companion;
            self.draft = companion.max(pack);
            if trainer.is_none() {
                let mine = Physics {
                    cda: phys.cda * (1.0 - self.draft) as f32,
                    ..phys
                };
                self.speed = virtual_speed(self.speed, live.power, road_grade, &mine, dt);
            }
            let moving =
                live.power > 0.0 || live.cadence.is_some_and(|c| c > 0.0) || self.speed > 0.5;
            self.idle_for = if moving { 0.0 } else { self.idle_for + dt };
            let paused = auto_pause && self.idle_for > 2.0;
            if !paused {
                self.elapsed += dt;
                self.distance += self.speed * dt;
                self.stop_at_road_ends(route);
                let (way, here, ridden) = (self.way(), self.route_pos(), self.distance);
                let companion_speed = match &mut self.companion {
                    Some(Companion::Pacer(p)) => {
                        // The pacer is beside you on the road, going your way.
                        let g = way * route.grade(here + way * (p.distance - ridden));
                        // The pacer drafts behind you as well.
                        let saving = if phys.drafting {
                            draft_saving(-gap)
                        } else {
                            0.0
                        };
                        let theirs = Physics {
                            cda: phys.cda * (1.0 - saving) as f32,
                            ..phys
                        };
                        p.speed = virtual_speed(p.speed, p.watts, g, &theirs, dt);
                        p.distance += p.speed * dt;
                        p.speed
                    }
                    Some(Companion::Ghost(g)) => {
                        g.distance_at(self.elapsed + 0.5) - g.distance_at(self.elapsed - 0.5)
                    }
                    None => 0.0,
                };
                // About 90 rpm at 32 km/h, slower on climbs.
                let rpm = (55.0 + companion_speed as f32 * 3.6).min(95.0);
                self.companion_speed = companion_speed;
                self.companion_pedalling = companion_speed > 0.5;
                self.companion_effort = match &self.companion {
                    Some(Companion::Pacer(p)) => p.watts / ftp.max(1.0),
                    _ => 0.75,
                };
                self.companion_crank = if self.companion_pedalling {
                    (self.companion_crank + rpm / 60.0 * std::f32::consts::TAU * dt as f32)
                        % std::f32::consts::TAU
                } else {
                    level_cranks(self.companion_crank, dt)
                };
                // Climbing counts only what the trainer made you climb: the
                // road on a free ride (and a workout's free-ride steps), the
                // gradient you chose on a slope ride; not a workout's power
                // steps or a heart rate ride, where it holds a power whatever
                // the road does.
                let ele = route.at(self.route_pos()).ele;
                let rise = match self.last_ele {
                    None => {
                        self.rec_ele = ele;
                        0.0
                    }
                    Some(prev) => match self.mode {
                        Mode::Route => ele - prev,
                        Mode::Workout if !flat && !matches!(self.target(), Some((_, false))) => {
                            ele - prev
                        }
                        Mode::Slope => self.speed * dt * self.manual_grade as f64 / 100.0,
                        _ => 0.0,
                    },
                };
                // Ignore any jump (a route changed mid-ride).
                if rise.abs() < 5.0 {
                    self.rec_ele += rise;
                    self.ascent += rise.max(0.0);
                }
                self.last_ele = Some(ele);
                if self.elapsed >= self.next_sample {
                    self.next_sample += 1.0;
                    self.samples.push(Sample {
                        time: Utc::now(),
                        elapsed: self.workout_time() as f32,
                        power: live.power,
                        cadence: live.cadence,
                        hr: live.hr,
                        speed: self.speed as f32,
                        distance: self.distance,
                        ele: self.rec_ele,
                    });
                }
            }
            let rpm = live
                .cadence
                .unwrap_or(if live.power > 0.0 { 85.0 } else { 0.0 });
            self.pedalling = rpm > 0.0;
            self.effort = live.power / ftp.max(1.0);
            self.crank_angle = if self.pedalling {
                (self.crank_angle + rpm / 60.0 * std::f32::consts::TAU * dt as f32)
                    % std::f32::consts::TAU
            } else {
                level_cranks(self.crank_angle, dt)
            };
        }

        // On the road, drafting makes the trainer easier too.
        let draft = if running {
            draft_grade(self.draft, self.speed, &phys)
        } else {
            0.0
        };
        let road = ((road_grade * difficulty as f64 - draft) as f32).clamp(-10.0, 20.0);
        let erg = |w: f32| Control::Erg(w.round().clamp(0.0, 2000.0) as u16);
        // Where the trainer holds a power for you, a low cadence eases it.
        let holds_power = running
            && phys.ease_low_cadence
            && match self.mode {
                Mode::Workout => matches!(self.target(), Some((_, false))),
                Mode::HeartRate => true,
                _ => false,
            };
        let share = if holds_power {
            let threshold = CadenceEase::threshold(self.target_cadence());
            self.ease.update(dt, live.cadence, threshold)
        } else {
            self.ease = CadenceEase::default();
            1.0
        };
        let (desired, geared) = match self.mode {
            Mode::Workout if running => match self.target() {
                Some((p, false)) => (erg(p * ftp * share), false),
                _ => self.free_ride(road, live, &phys, dt),
            },
            // Before starting / while paused in a workout keep resistance light.
            Mode::Workout => (Control::Grade(0.0), false),
            Mode::Route => self.free_ride(road, live, &phys, dt),
            Mode::Slope => self.free_ride(self.manual_grade, live, &phys, dt),
            Mode::HeartRate if running => {
                let p = self.hr_control.update(self.clock, dt, live.hr, ftp);
                (erg(p * share), false)
            }
            Mode::HeartRate => (Control::Grade(0.0), false),
        };
        if !geared {
            // Picked up again from your own power when free riding resumes.
            self.gear_watts = None;
            if self.gear.is_some() && matches!(desired, Control::Erg(_)) {
                self.gearing = Gearing::Erg;
            }
        }
        let send = match (self.last_sent, desired) {
            (None, _) => true,
            // A shift goes out on the next frame, and every change just
            // after it as soon as the trainer can take it.
            (Some((Control::Erg(a), t)), Control::Erg(b)) if geared && self.shifting() => {
                a != b && (!self.sent_shifting || self.clock - t >= gears::SHIFT_SEND_GAP - 1e-6)
            }
            // Otherwise the gears' power changes as you pedal: sent twice a
            // second so the trainer keeps up, but not for every watt.
            (Some((Control::Erg(a), t)), Control::Erg(b)) if geared => {
                a.abs_diff(b) >= 2 && self.clock - t >= 0.5
            }
            (Some((Control::Erg(a), t)), Control::Erg(b)) => a != b && self.clock - t >= 1.0,
            (Some((Control::Grade(a), t)), Control::Grade(b)) => {
                (a - b).abs() >= 0.1 && self.clock - t >= 1.0
            }
            _ => true,
        };
        if send {
            // Round grades so a rounding flicker does not resend.
            let desired = match desired {
                Control::Grade(g) => Control::Grade((g * 10.0).round() / 10.0),
                c => c,
            };
            self.last_sent = Some((desired, self.clock));
            self.sent_shifting = geared && self.shifting();
            Some(desired)
        } else {
            None
        }
    }

    /// The trainer command for free riding on a `grade` percent road (as
    /// the trainer should feel it): the road's grade, or with virtual
    /// shifting the power your cadence in this gear needs on it. Also says
    /// whether the gears set it.
    fn free_ride(&mut self, grade: f32, live: Live, phys: &Physics, dt: f64) -> (Control, bool) {
        let Some(gear) = self.gear else {
            self.gearing = Gearing::Off;
            self.last_gear = None;
            return (Control::Grade(grade), false);
        };
        let Some(rpm) = live.cadence else {
            self.gearing = Gearing::NoCadence;
            return (Control::Grade(grade), false);
        };
        self.gearing = Gearing::Driving;
        let target = gears::target_power(rpm, gear, grade as f64, phys);
        let shifted = self.last_gear.is_some_and(|g| g != gear);
        self.last_gear = Some(gear);
        let w = match self.gear_watts {
            // A shift lands at once, and the rest follows quickly.
            Some(w) if shifted => {
                self.shifted_at = Some(self.clock);
                gears::jump(w, target)
            }
            Some(w) if self.shifting() => gears::ease_shift(w, target, dt),
            // Changes of gradient and cadence come on gently.
            Some(w) => gears::ease(w, target, dt),
            // Start from what you are riding, so switching to the gears (or
            // back to them after a workout's interval) is not a jolt.
            None => gears::ease(
                live.power.clamp(gears::MIN_WATTS, gears::MAX_WATTS),
                target,
                dt,
            ),
        };
        self.gear_watts = Some(w);
        (Control::Erg(w.round() as u16), true)
    }

    /// Whether a shift was made just now, so the power follows it quickly.
    fn shifting(&self) -> bool {
        self.shifted_at
            .is_some_and(|t| self.clock - t < gears::SHIFT_SECS)
    }

    /// The last command sent to the trainer.
    pub fn trainer_setting(&self) -> Option<Control> {
        self.last_sent.map(|(c, _)| c)
    }

    pub fn power_series(&self) -> Vec<f32> {
        self.samples.iter().map(|s| s.power).collect()
    }

    pub fn avg_power(&self) -> f32 {
        let n = self.samples.len().max(1) as f32;
        self.samples.iter().map(|s| s.power).sum::<f32>() / n
    }

    /// FTP estimate for test workouts.
    pub fn ftp_estimate(&self) -> Option<f32> {
        let id = self.workout.as_ref()?.id.as_str();
        let p = self.power_series();
        match id {
            "ramp-test" => workout::best_average(&p, 60).map(|b| (b * 0.75).round()),
            "ftp-20" => workout::best_average(&p, 20 * 60).map(|b| (b * 0.95).round()),
            _ => None,
        }
    }

    /// Threshold heart rate from the 20-minute test: 95% of the average
    /// heart rate over the best 20 minutes of power (Joe Friel's method).
    /// Needs a heart rate for most of those 20 minutes.
    pub fn lthr_estimate(&self) -> Option<f32> {
        if self.workout.as_ref()?.id != "ftp-20" {
            return None;
        }
        let (start, _) = workout::best_window(&self.power_series(), 20 * 60)?;
        let hr: Vec<f32> = self
            .samples
            .get(start..start + 20 * 60)?
            .iter()
            .filter_map(|s| s.hr)
            .filter(|h| *h > 0.0)
            .collect();
        (hr.len() >= 16 * 60).then(|| (hr.iter().sum::<f32>() / hr.len() as f32 * 0.95).round())
    }

    pub fn summary(&self, ftp: f32, zones: &crate::charts::HrZones, file: String) -> Summary {
        let meta = SummaryMeta {
            start: self.started.unwrap_or_else(Local::now),
            name: self.title(),
            workout_id: self.workout.as_ref().map(|w| w.id.clone()),
        };
        let mut s = summarize(&self.samples, meta, ftp, zones, file);
        // The live totals are integrated more finely than the 1 Hz samples.
        s.distance_m = self.distance;
        s.ascent_m = self.ascent;
        s.ftp_estimate = self.ftp_estimate();
        if s.ftp_estimate.is_none() {
            s.ftp_suggestion = crate::progress::suggest_ftp(&s.best, ftp);
        }
        s.lthr_estimate = self.lthr_estimate();
        if self.mode == Mode::Workout {
            s.skips = Some(self.skips.clone());
        }
        s
    }

    /// The ride as the XP rules see it now: the live distance and climb,
    /// without the sums over every sample that `summary` makes (so cheap
    /// enough for every frame). With the ride's extras applied it gives
    /// what `xp::ride_breakdown` says of the saved ride at this moment.
    pub fn xp_summary(&self, zones: &crate::charts::HrZones) -> Summary {
        let meta = SummaryMeta {
            start: self.started.unwrap_or_else(Local::now),
            name: String::new(),
            workout_id: None,
        };
        let mut s = summarize(&[], meta, 0.0, zones, String::new());
        s.distance_m = self.distance;
        s.ascent_m = self.ascent;
        s
    }

    pub fn title(&self) -> String {
        match (&self.workout, self.mode) {
            (Some(w), Mode::Workout) => w.name.clone(),
            (_, Mode::Slope) => "Free ride (manual slope)".into(),
            (_, Mode::HeartRate) => {
                format!("Heart rate ride ({:.0} bpm)", self.hr_control.target_bpm)
            }
            _ => "Free ride".into(),
        }
    }

    /// Garmin Training Center XML with power and speed extensions.
    /// Where each lap of the saved ride starts, as indices into `samples`:
    /// a new lap at every workout interval (including one reached with
    /// "skip step") and after the workout ends. Rides without a workout are
    /// a single lap.
    pub fn lap_starts(&self) -> Vec<usize> {
        let mut starts = vec![0];
        if self.mode != Mode::Workout || self.segs.is_empty() {
            return starts;
        }
        let mut prev = None;
        for (i, s) in self.samples.iter().enumerate() {
            let seg = workout::segment_index(&self.segs, s.elapsed);
            if i > 0 && seg != prev {
                starts.push(i);
            }
            prev = seg;
        }
        starts
    }

    /// The ride as a FIT file, with the same laps as the TCX file.
    pub fn to_fit(&self) -> Vec<u8> {
        let np = workout::normalized_power(&self.power_series());
        crate::fit::activity(&self.samples, &self.lap_starts(), np)
    }

    pub fn to_tcx(&self) -> String {
        let start = self
            .samples
            .first()
            .map(|s| s.time)
            .unwrap_or_else(Utc::now);
        let ts = |t: DateTime<Utc>| t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let mut x = String::new();
        x += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
        x += "<TrainingCenterDatabase xmlns=\"http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2\" xmlns:ns3=\"http://www.garmin.com/xmlschemas/ActivityExtension/v2\">\n";
        x += " <Activities>\n  <Activity Sport=\"Biking\">\n";
        let _ = writeln!(x, "   <Id>{}</Id>", ts(start));
        let starts = self.lap_starts();
        for (k, &a) in starts.iter().enumerate() {
            let last = k + 1 == starts.len();
            let b = if last {
                self.samples.len()
            } else {
                starts[k + 1]
            };
            let lap = &self.samples[a..b];
            let lap_start = lap.first().map(|s| s.time).unwrap_or(start);
            // Each lap covers the distance from where the previous one ended.
            let from = if a == 0 {
                0.0
            } else {
                self.samples[a - 1].distance
            };
            let to = if last {
                self.distance
            } else {
                lap.last().map_or(from, |s| s.distance)
            };
            let max_speed = lap.iter().map(|s| s.speed).fold(0.0, f32::max);
            let watts: Vec<f32> = lap.iter().map(|s| s.power).collect();
            // Mechanical kJ ≈ dietary kcal at typical cycling efficiency.
            let kcal = watts.iter().sum::<f32>() / 1000.0;
            let hrs: Vec<f32> = lap
                .iter()
                .filter_map(|s| s.hr)
                .filter(|h| *h > 0.0)
                .collect();
            let cads: Vec<f32> = lap.iter().filter_map(|s| s.cadence).collect();
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
            // Elements in the order the TCX schema requires.
            let _ = writeln!(x, "   <Lap StartTime=\"{}\">", ts(lap_start));
            let _ = writeln!(x, "    <TotalTimeSeconds>{}</TotalTimeSeconds>", lap.len());
            let _ = writeln!(
                x,
                "    <DistanceMeters>{:.1}</DistanceMeters>",
                (to - from).max(0.0)
            );
            let _ = writeln!(x, "    <MaximumSpeed>{max_speed:.2}</MaximumSpeed>");
            let _ = writeln!(x, "    <Calories>{}</Calories>", kcal.round() as u32);
            if !hrs.is_empty() {
                let _ = writeln!(
                    x,
                    "    <AverageHeartRateBpm><Value>{}</Value></AverageHeartRateBpm>",
                    mean(&hrs).round() as u32
                );
                let _ = writeln!(
                    x,
                    "    <MaximumHeartRateBpm><Value>{}</Value></MaximumHeartRateBpm>",
                    hrs.iter().cloned().fold(0.0, f32::max).round() as u32
                );
            }
            x += "    <Intensity>Active</Intensity>\n";
            if !cads.is_empty() {
                let _ = writeln!(
                    x,
                    "    <Cadence>{}</Cadence>",
                    mean(&cads).round().min(254.0) as u32
                );
            }
            x += "    <TriggerMethod>Manual</TriggerMethod>\n    <Track>\n";
            write_trackpoints(&mut x, lap);
            x += "    </Track>\n";
            if !lap.is_empty() {
                let _ = writeln!(
                    x,
                    "    <Extensions><ns3:LX><ns3:AvgWatts>{}</ns3:AvgWatts><ns3:MaxWatts>{}</ns3:MaxWatts></ns3:LX></Extensions>",
                    mean(&watts).round() as u32,
                    watts.iter().cloned().fold(0.0, f32::max).round() as u32
                );
            }
            x += "   </Lap>\n";
        }
        let _ = writeln!(x, "   <Notes>{}</Notes>", xml_escape(&self.title()));
        // A Device_t creator must also give a unit, product and version.
        let _ = writeln!(
            x,
            "   <Creator xsi:type=\"Device_t\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><Name>PedalMate</Name><UnitId>0</UnitId><ProductID>0</ProductID><Version><VersionMajor>{}</VersionMajor><VersionMinor>{}</VersionMinor></Version></Creator>",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR")
        );
        x += "  </Activity>\n </Activities>\n</TrainingCenterDatabase>\n";
        x
    }
}

fn write_trackpoints(x: &mut String, samples: &[Sample]) {
    let ts = |t: DateTime<Utc>| t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    for s in samples {
        *x += "     <Trackpoint>";
        let _ = write!(x, "<Time>{}</Time>", ts(s.time));
        let _ = write!(x, "<AltitudeMeters>{:.1}</AltitudeMeters>", s.ele);
        let _ = write!(x, "<DistanceMeters>{:.1}</DistanceMeters>", s.distance);
        if let Some(hr) = s.hr.filter(|h| *h > 0.0) {
            let _ = write!(
                x,
                "<HeartRateBpm><Value>{}</Value></HeartRateBpm>",
                hr.round() as u32
            );
        }
        if let Some(c) = s.cadence {
            let _ = write!(x, "<Cadence>{}</Cadence>", c.round().min(254.0) as u32);
        }
        let _ = write!(
                x,
                "<Extensions><ns3:TPX><ns3:Speed>{:.2}</ns3:Speed><ns3:Watts>{}</ns3:Watts></ns3:TPX></Extensions>",
                s.speed,
                s.power.round() as u32
            );
        *x += "</Trackpoint>\n";
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coasting_pedals_settle_level() {
        use std::f32::consts::{FRAC_PI_2, PI};
        for (start, level) in [
            (0.3, FRAC_PI_2),
            (2.0, FRAC_PI_2),
            (3.5, 3.0 * FRAC_PI_2),
            (6.0, 3.0 * FRAC_PI_2),
        ] {
            let mut a: f32 = start;
            for _ in 0..100 {
                a = level_cranks(a, 0.05);
            }
            assert!((a - level).abs() < 0.01, "{start} -> {a}");
        }
        // Already level stays put.
        assert!((level_cranks(FRAC_PI_2, 0.1) - FRAC_PI_2).abs() < 1e-6);
        assert!((level_cranks(PI + FRAC_PI_2, 0.1) - (PI + FRAC_PI_2)).abs() < 1e-5);
    }
    use crate::route;

    fn phys() -> Physics {
        Physics {
            mass: 83.0,
            cda: 0.32,
            crr: 0.004,
            trainer_speed: true,
            drafting: true,
            flat_workouts: false,
            ease_low_cadence: true,
        }
    }

    #[test]
    fn steady_200w_on_flat_reaches_realistic_speed() {
        let r = &route::builtin()[1]; // lakeside, nearly flat
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        for _ in 0..(120 * 20) {
            ride.update(
                0.05,
                Live {
                    power: 200.0,
                    cadence: Some(90.0),
                    hr: None,
                    speed_kmh: None,
                },
                r,
                phys(),
                250.0,
                0.5,
                true,
            );
        }
        let kmh = ride.speed * 3.6;
        assert!((28.0..38.0).contains(&kmh), "{kmh}");
        assert_eq!(ride.samples.len(), 120);
        assert!(ride.to_tcx().contains("<ns3:Watts>200</ns3:Watts>"));
    }

    #[test]
    fn workout_mode_sends_erg_targets_and_throttles() {
        let r = &route::builtin()[0];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "thr-2x20")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(wk), None);
        let live = Live {
            power: 150.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        assert_eq!(
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true),
            Some(Control::Grade(0.0))
        );
        ride.start();
        let first = ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        assert!(
            matches!(first, Some(Control::Erg(w)) if (110..=115).contains(&w)),
            "{first:?}"
        );
        // Inside the warmup ramp the target changes but sends are throttled to 1 Hz.
        let mut sent = 0;
        for _ in 0..100 {
            if ride
                .update(0.1, live, r, phys(), 250.0, 0.5, true)
                .is_some()
            {
                sent += 1;
            }
        }
        assert!(sent <= 10, "{sent}");
    }

    /// A workout joined on the shared road keeps its ERG targets, and gets
    /// no shelter from the riders around it; a route ride does.
    #[test]
    fn a_workout_with_a_rider_ahead_keeps_its_erg_targets_and_takes_no_shelter() {
        let r = &route::builtin()[0];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "thr-2x20")
            .unwrap();
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        let physics = Physics {
            trainer_speed: false,
            ..phys()
        };
        let run = |mode: Mode, pack: Option<f64>| {
            let workout = (mode == Mode::Workout).then(|| wk.clone());
            let mut ride = Ride::new(mode, workout, None);
            ride.start();
            let mut sent = Vec::new();
            for _ in 0..100 {
                ride.pack = pack;
                sent.extend(ride.update(0.1, live, r, physics, 250.0, 0.5, true));
            }
            (ride.draft, ride.pack_draft, ride.speed, sent)
        };
        let (alone_draft, _, alone_speed, alone_sent) = run(Mode::Workout, None);
        let (draft, pack_draft, speed, sent) = run(Mode::Workout, Some(2.0));
        assert_eq!(alone_draft, 0.0);
        assert_eq!((draft, pack_draft), (0.0, false));
        assert_eq!(speed, alone_speed, "same watts, same speed");
        assert!(!sent.is_empty());
        assert_eq!(sent, alone_sent, "the targets are the workout's, as ever");
        assert!(sent.iter().all(|c| matches!(c, Control::Erg(_))));
        // On a route ride the same rider ahead does shelter you.
        let (draft, pack_draft, _, _) = run(Mode::Route, Some(2.0));
        assert!(draft > 0.0 && pack_draft, "{draft}");
    }

    /// The XP a workout shows as it goes is the finish screen's: the same
    /// lines, from the same ride.
    #[test]
    fn the_live_xp_is_what_the_finished_ride_earns() {
        use crate::earn::RideExtras;
        let r = &route::builtin()[0];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "thr-2x20")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(wk), None);
        ride.start();
        let live = Live {
            power: 220.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(30.0),
        };
        let zones = crate::charts::HrZones::from_max(190.0);
        for _ in 0..15_000 {
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
        assert!(ride.samples.len() > 1000, "{}", ride.samples.len());
        for extras in [
            RideExtras::default(),
            RideExtras {
                with_others_secs: 700.0,
                ..RideExtras::default()
            },
            RideExtras {
                with_others_secs: 700.0,
                workout_done: true,
                ..RideExtras::default()
            },
        ] {
            let mut saved = ride.summary(250.0, &zones, String::new());
            extras.apply(&mut saved);
            let mut so_far = ride.xp_summary(&zones);
            extras.apply(&mut so_far);
            let (a, b) = (
                crate::xp::ride_breakdown(&saved),
                crate::xp::ride_breakdown(&so_far),
            );
            assert!(a.total() > 0, "the ride earned nothing");
            assert_eq!(a, b, "{extras:?}");
            // And after a few days off, with the welcome-back bonus.
            let day = saved.start.date_naive();
            for prev in [
                None,
                Some(day - chrono::Days::new(1)),
                Some(day - chrono::Days::new(9)),
            ] {
                let (a, b) = (
                    crate::xp::ride_breakdown_after(&saved, prev),
                    crate::xp::ride_breakdown_after(&so_far, prev),
                );
                assert_eq!(a, b, "{extras:?} {prev:?}");
                let back = a.lines.iter().any(|l| l.label == "Welcome back");
                assert_eq!(back, prev == Some(day - chrono::Days::new(9)), "{prev:?}");
            }
        }
    }

    /// `secs` of riding at `rpm` in 20 Hz steps; the share at the end.
    fn ease_for(e: &mut CadenceEase, secs: f64, rpm: Option<f32>) -> f32 {
        let mut share = e.share();
        for _ in 0..(secs * 20.0).round() as usize {
            share = e.update(0.05, rpm, CadenceEase::EASE_RPM);
        }
        share
    }

    #[test]
    fn a_low_cadence_eases_the_power_and_gives_it_back_gently() {
        let mut e = CadenceEase::default();
        assert_eq!(ease_for(&mut e, 10.0, Some(90.0)), 1.0);
        // A dropped reading or a moment out of the saddle changes nothing.
        assert_eq!(ease_for(&mut e, 1.5, Some(0.0)), 1.0);
        assert_eq!(ease_for(&mut e, 1.0, Some(90.0)), 1.0);
        // Grinding at 40 rpm: the force on the pedals held to what 55 rpm
        // needed, within a few seconds.
        let s = ease_for(&mut e, 3.0, Some(40.0));
        assert!(s < 0.85, "{s}");
        let s = ease_for(&mut e, 5.0, Some(40.0));
        assert!((s - 40.0 / 55.0).abs() < 0.01, "{s}");
        // Stopped: never below the floor.
        let s = ease_for(&mut e, 10.0, Some(0.0));
        assert!((s - CadenceEase::FLOOR).abs() < 0.01, "{s}");
        // Spinning up again, the power comes back over seconds, not at once.
        let s = ease_for(&mut e, 1.0, Some(90.0));
        assert!(s < 0.5, "{s}");
        let s = ease_for(&mut e, 5.0, Some(90.0));
        assert!((0.75..0.95).contains(&s), "{s}");
        assert_eq!(ease_for(&mut e, 30.0, Some(90.0)), 1.0);
        // No cadence from anything: nothing to go by, so no easing.
        assert_eq!(ease_for(&mut e, 10.0, None), 1.0);
    }

    #[test]
    fn a_slow_cadence_the_workout_asks_for_is_not_eased() {
        assert_eq!(CadenceEase::threshold(None), CadenceEase::EASE_RPM);
        assert_eq!(CadenceEase::threshold(Some(95.0)), CadenceEase::EASE_RPM);
        assert_eq!(CadenceEase::threshold(Some(50.0)), 40.0);
        assert_eq!(CadenceEase::threshold(Some(20.0)), 30.0);
    }

    #[test]
    fn erg_eases_when_cadence_drops_and_the_road_does_not() {
        let r = &route::builtin()[0];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "thr-2x20")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(wk), None);
        ride.start();
        ride.skip_to(20.0 * 60.0);
        let at = |rpm: f32| Live {
            power: 200.0,
            cadence: Some(rpm),
            hr: None,
            speed_kmh: None,
        };
        let mut last = None;
        for _ in 0..(10 * 20) {
            if let Some(c) = ride.update(0.05, at(90.0), r, phys(), 250.0, 0.5, true) {
                last = Some(c);
            }
        }
        let target = ride.target_watts(250.0).unwrap();
        assert_eq!(last, Some(Control::Erg(target as u16)));
        assert_eq!(ride.eased_watts(250.0), None);
        for _ in 0..(10 * 20) {
            if let Some(c) = ride.update(0.05, at(40.0), r, phys(), 250.0, 0.5, true) {
                last = Some(c);
            }
        }
        let target = ride.target_watts(250.0).unwrap();
        let want = target * 40.0 / 55.0;
        let Some(Control::Erg(w)) = last else {
            panic!("{last:?}")
        };
        assert!((w as f32 - want).abs() <= 3.0, "{w} vs {want}");
        let eased = ride.eased_watts(250.0).unwrap();
        assert!((eased - want).abs() <= 3.0, "{eased} vs {want}");

        // With the setting off, the trainer holds the target however slow
        // the pedals.
        let off = Physics {
            ease_low_cadence: false,
            ..phys()
        };
        for _ in 0..(10 * 20) {
            if let Some(c) = ride.update(0.05, at(40.0), r, off, 250.0, 0.5, true) {
                last = Some(c);
            }
        }
        let target = ride.target_watts(250.0).unwrap();
        assert_eq!(last, Some(Control::Erg(target as u16)));
        assert_eq!(ride.eased_watts(250.0), None);

        // A free ride follows the road, and the gears already follow your
        // cadence: neither is eased.
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        for _ in 0..(10 * 20) {
            ride.update(0.05, at(30.0), r, phys(), 250.0, 1.0, true);
        }
        assert_eq!(ride.eased_watts(250.0), None);
        assert_eq!(ride.ease.share(), 1.0);
    }

    #[test]
    fn trainer_speed_overrides_virtual_speed() {
        let r = &route::builtin()[2]; // col loop: steep, virtual speed would be low
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        let live = Live {
            power: 120.0,
            cadence: Some(85.0),
            hr: None,
            speed_kmh: Some(28.0),
        };
        for _ in 0..100 {
            ride.update(0.05, live, r, phys(), 250.0, 0.5, true);
        }
        assert!(ride.speed_from_trainer);
        assert!(
            (ride.speed * 3.6 - 28.0).abs() < 0.5,
            "{}",
            ride.speed * 3.6
        );
        // Turning the option off falls back to physics.
        let virt = Physics {
            trainer_speed: false,
            ..phys()
        };
        ride.update(0.05, live, r, virt, 250.0, 0.5, true);
        assert!(!ride.speed_from_trainer);
    }

    #[test]
    fn riding_past_a_point_to_point_finish_carries_on_down_the_road() {
        // A 1.1 km climb of ~55 m; past its top the road beyond eases down.
        let mut xml = String::from("<gpx><trk><trkseg>");
        for i in 0..100 {
            xml += &format!(
                r#"<trkpt lat="{}" lon="7.0"><ele>{}</ele></trkpt>"#,
                45.0 + i as f64 * 0.0001,
                100.0 + i as f64 * 0.55
            );
        }
        xml += "</trkseg></trk></gpx>";
        let r = route::parse_gpx(&xml, "climb", "Climb").unwrap().to_route();
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        let live = Live {
            power: 250.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(36.0),
        };
        assert_eq!(r.shape(), route::Shape::PointToPoint);
        // 36 km/h for 200 s = 2 km, well past the top.
        for _ in 0..2000 {
            ride.update(0.1, live, &r, phys(), 250.0, 0.5, true);
        }
        assert!(ride.distance > r.length * 1.5);
        // The climb once, not again from the bottom.
        assert!(ride.ascent > 45.0 && ride.ascent < 60.0, "{}", ride.ascent);
        let top = r.at(r.length).ele;
        assert!(r.at(ride.route_pos()).ele < top, "past the top, lower down");
    }

    /// A free ride at 36 km/h from `start_pos`, for `secs` seconds.
    fn ridden_from(r: &route::Route, start_pos: Option<f64>, secs: usize) -> Ride {
        let mut ride = Ride::new(Mode::Route, None, None);
        if let Some(p) = start_pos {
            ride.start_pos = p;
        }
        ride.start();
        let live = Live {
            power: 250.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(36.0),
        };
        for _ in 0..secs * 10 {
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
        ride
    }

    fn climb() -> route::Route {
        let mut xml = String::from(r#"<gpx><trk><trkseg>"#);
        for i in 0..100 {
            xml += &format!(
                r#"<trkpt lat="{}" lon="7.0"><ele>{}</ele></trkpt>"#,
                45.0 + i as f64 * 0.0001,
                100.0 + i as f64 * 0.55
            );
        }
        xml += "</trkseg></trk></gpx>";
        route::parse_gpx(&xml, "climb", "Climb").unwrap().to_route()
    }

    #[test]
    fn starting_at_the_line_is_as_before() {
        let r = &route::builtin()[0];
        let ride = ridden_from(r, None, 30);
        assert_eq!(ride.start_pos, START_OFFSET);
        assert!((ride.route_pos() - (ride.distance + 12.0)).abs() < 1e-9);
    }

    #[test]
    fn starting_partway_records_only_what_was_ridden() {
        let r = climb();
        let from = r.length / 2.0;
        let ride = ridden_from(&r, Some(from), 10);
        // 36 km/h for 10 s is about 100 m, none of the 500 m before it.
        assert!(
            ride.distance > 50.0 && ride.distance < 150.0,
            "{}",
            ride.distance
        );
        assert!((ride.route_pos() - from - ride.distance).abs() < 1e-9);
        let last = ride.samples.last().unwrap();
        assert!(last.distance <= ride.distance && ride.samples[0].distance < 20.0);
        let tcx = crate::activity::parse_tcx(&ride.to_tcx()).unwrap();
        assert!(tcx.samples.last().unwrap().distance < 150.0);
        // About 0.55 m of climb per 10 m of road: the half ridden is under
        // 9 m, not the whole 27 m below it.
        assert!(ride.ascent > 3.0 && ride.ascent < 9.0, "{}", ride.ascent);
        // The same ride from the bottom climbs the same for the same road.
        let low = ridden_from(&r, Some(START_OFFSET), 10);
        assert!((low.ascent - ride.ascent).abs() < 2.0);
    }

    #[test]
    fn a_loop_started_partway_crosses_the_line() {
        let r = &route::builtin()[0];
        assert_eq!(r.shape(), route::Shape::Loop);
        let ride = ridden_from(r, Some(r.length - 50.0), 20);
        assert!(ride.route_pos() > r.length, "went over the line");
        assert!(
            r.along(ride.route_pos()) < ride.distance,
            "back near the start"
        );
        assert!(
            ride.distance > 150.0 && ride.distance < 250.0,
            "{}",
            ride.distance
        );
    }

    #[test]
    fn a_reversed_route_started_partway_counts_from_its_new_start() {
        let r = climb().reversed();
        let from = 300.0;
        let ride = ridden_from(&r, Some(from), 10);
        assert!(ride.distance < 150.0, "{}", ride.distance);
        assert!((ride.route_pos() - from - ride.distance).abs() < 1e-9);
        // Reversed, the road runs downhill from there.
        assert_eq!(ride.ascent, 0.0);
    }

    #[test]
    fn skip_step_moves_the_workout_not_the_ride_time() {
        let r = &route::builtin()[1];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "ss-3x10")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(wk), None);
        ride.start();
        let live = Live {
            power: 150.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        for _ in 0..100 {
            ride.update(0.1, live, r, phys(), 200.0, 0.5, true);
        }
        // Skip the 10 minute warm-up: now in the first sweet spot interval.
        ride.skip_step();
        assert!((ride.workout_time() - 600.0).abs() < 1e-6);
        assert!(ride.elapsed < 11.0);
        let c = ride.update(1.1, live, r, phys(), 200.0, 0.5, true);
        assert_eq!(c, Some(Control::Erg(176)));
        assert!(ride.samples.last().unwrap().elapsed >= 600.0);
    }

    /// A short workout: a 2 minute ramp, 2 × (30 s on, 60 s off), 1 minute
    /// steady: six intervals, six minutes.
    fn lap_workout() -> Workout {
        use crate::workout::{Category, Step};
        Workout {
            id: "laps".into(),
            name: "Laps".into(),
            description: String::new(),
            category: Category::Custom,
            steps: vec![
                Step::Ramp {
                    secs: 120,
                    from: 0.5,
                    to: 0.7,
                    cadence: None,
                },
                Step::Intervals {
                    repeat: 2,
                    on_secs: 30,
                    on_power: 1.2,
                    off_secs: 60,
                    off_power: 0.5,
                    on_cadence: Some(100),
                    off_cadence: None,
                },
                Step::Steady {
                    secs: 60,
                    power: 0.6,
                    cadence: None,
                },
            ],
        }
    }

    /// The text of every `<tag>` element in `xml`, in order.
    fn tags<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        xml.match_indices(&open)
            .map(|(i, _)| {
                let rest = &xml[i + open.len()..];
                &rest[..rest.find(&close).unwrap()]
            })
            .collect()
    }

    fn ride_seconds(ride: &mut Ride, r: &Route, secs: u32) {
        let live = Live {
            power: 180.0,
            cadence: Some(92.0),
            hr: Some(140.0),
            speed_kmh: None,
        };
        for _ in 0..secs * 10 {
            ride.update(0.1, live, r, phys(), 200.0, 0.5, true);
        }
    }

    fn check_laps_add_up(ride: &Ride, xml: &str) {
        let times: Vec<usize> = tags(xml, "TotalTimeSeconds")
            .iter()
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(times.iter().sum::<usize>(), ride.samples.len());
        // Lap distances add up to the ride's (each is rounded to 0.1 m).
        let lap_distance: f64 = xml
            .split("<Lap ")
            .skip(1)
            .map(|lap| tags(lap, "DistanceMeters")[0].parse::<f64>().unwrap())
            .sum();
        assert!((lap_distance - ride.distance).abs() < 0.1 * times.len() as f64);
        assert_eq!(xml.matches("<Trackpoint>").count(), ride.samples.len());
        assert_eq!(tags(xml, "ns3:AvgWatts").len(), times.len());
        assert!(xml.contains("<Name>PedalMate</Name><UnitId>0</UnitId><ProductID>0</ProductID>"));
        // Every sample survives being read back.
        let back = crate::activity::parse_tcx(xml).unwrap();
        assert_eq!(back.samples.len(), ride.samples.len());
    }

    #[test]
    fn next_step_reads_the_same_everywhere() {
        let mut ride = Ride::new(Mode::Workout, Some(lap_workout()), None);
        // After the ramp: the first effort, with its cadence.
        assert_eq!(
            ride.next_step(0, 200.0).as_deref(),
            Some("Next: 30 s at 240 W, 100 rpm")
        );
        // Harder or easier rides the watts with it.
        ride.intensity = 1.1;
        assert_eq!(
            ride.next_step(4, 200.0).as_deref(),
            Some("Next: 1 min at 132 W")
        );
        // Nothing after the last step.
        assert_eq!(ride.next_step(5, 200.0), None);
    }

    #[test]
    fn skips_are_kept_and_the_laps_tell_the_same() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Workout, Some(lap_workout()), None);
        ride.start();
        // 20 s of the ramp, the first effort and 10 s of its recovery, then
        // the second effort skipped whole; the rest ridden.
        ride_seconds(&mut ride, r, 20);
        ride.skip_step();
        ride_seconds(&mut ride, r, 40);
        ride.skip_step();
        ride.skip_step();
        ride_seconds(&mut ride, r, 130);
        assert_eq!(ride.skips.len(), 3);
        let segs = lap_workout().segments();
        let kept = ride.summary(
            200.0,
            &crate::charts::HrZones::from_max(190.0),
            String::new(),
        );
        let kept = kept.skips.unwrap();
        assert_eq!(kept, ride.skips);
        let back = crate::activity::parse_tcx(&ride.to_tcx()).unwrap();
        let n = back.samples.len();
        let rebuilt = workout::skips_from_laps(&segs, &back.laps, n).unwrap();
        let a = workout::ridden_segments(&segs, &kept, n as f32);
        let b = workout::ridden_segments(&segs, &rebuilt, n as f32);
        assert_eq!(a.len(), 5, "{a:?}");
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(&b) {
            assert!((a.start - b.start).abs() < 1.5, "{a:?} {b:?}");
            assert!((a.end() - b.end()).abs() < 1.5, "{a:?} {b:?}");
            assert_eq!(a.from, b.from);
        }
        // The recovery cut short and the last recovery where the ride got
        // to them.
        assert!((a[2].start - 50.0).abs() < 1.0 && (a[2].end() - 60.0).abs() < 1.0);
        assert!((a[3].start - 60.0).abs() < 1.0 && (a[3].end() - 120.0).abs() < 1.0);
    }

    #[test]
    fn saved_workout_rides_have_a_lap_per_interval() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Workout, Some(lap_workout()), None);
        ride.start();
        // The whole workout, then half a minute of cooling down.
        ride_seconds(&mut ride, r, 390);
        let xml = ride.to_tcx();
        let times: Vec<usize> = tags(&xml, "TotalTimeSeconds")
            .iter()
            .map(|v| v.parse().unwrap())
            .collect();
        // One lap per interval, and one for the riding after the workout.
        assert_eq!(times.len(), 7);
        let near = |got: usize, want: usize| got.abs_diff(want) <= 1;
        for (got, want) in times.iter().zip([120, 30, 60, 30, 60, 60, 30]) {
            assert!(near(*got, want), "lap times {times:?}");
        }
        check_laps_add_up(&ride, &xml);
        // Laps carry their own averages.
        assert_eq!(tags(&xml, "Cadence").len(), 7 + ride.samples.len());
        assert!(xml.contains("<AverageHeartRateBpm><Value>140</Value></AverageHeartRateBpm>"));
    }

    #[test]
    fn skipping_a_step_starts_a_new_lap() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Workout, Some(lap_workout()), None);
        ride.start();
        ride_seconds(&mut ride, r, 45);
        ride.skip_step(); // leave the ramp after 45 s
        ride_seconds(&mut ride, r, 100);
        let xml = ride.to_tcx();
        let times: Vec<usize> = tags(&xml, "TotalTimeSeconds")
            .iter()
            .map(|v| v.parse().unwrap())
            .collect();
        // 45 s of ramp, then the 30 s effort, the 60 s recovery and the
        // first 10 s of the second effort.
        assert_eq!(times.len(), 4, "{times:?}");
        for (got, want) in times.iter().zip([45, 30, 60, 10]) {
            assert!(got.abs_diff(want) <= 1, "{times:?}");
        }
        check_laps_add_up(&ride, &xml);
    }

    #[test]
    fn rides_without_a_workout_are_one_lap() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        ride_seconds(&mut ride, r, 120);
        let xml = ride.to_tcx();
        assert_eq!(xml.matches("<Lap ").count(), 1);
        check_laps_add_up(&ride, &xml);
    }

    #[test]
    fn heart_rate_mode_settles_on_target() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::HeartRate, None, None);
        ride.hr_control = HrControl::new(130.0);
        ride.start();
        // A rider whose heart rate follows power with a ~40 s lag:
        // steady state 60 + 0.45 W, so 130 bpm needs about 156 W.
        let mut hr = 70.0f32;
        let mut power = 0.0f32;
        let mut max_power = 0.0f32;
        for _ in 0..(20 * 60 * 10) {
            if let Some(Control::Erg(w)) = ride.update(
                0.1,
                Live {
                    power,
                    cadence: Some(90.0),
                    hr: Some(hr),
                    speed_kmh: None,
                },
                r,
                phys(),
                250.0,
                0.5,
                true,
            ) {
                power = w as f32;
            }
            max_power = max_power.max(power);
            hr += (60.0 + 0.45 * power - hr) * 0.1 / 40.0;
        }
        assert!((hr - 130.0).abs() < 4.0, "hr {hr}");
        assert!((power - 156.0).abs() < 15.0, "power {power}");
        assert!(max_power <= 250.0 * 1.05, "{max_power}");
    }

    #[test]
    fn heart_rate_mode_holds_power_without_a_signal() {
        let mut c = HrControl::new(140.0);
        let p0 = c.update(0.0, 0.1, None, 200.0);
        let p1 = c.update(60.0, 60.0, None, 200.0);
        assert_eq!(p0, p1);
        assert!(c.missing >= 60.0);
    }

    #[test]
    fn drafting_saves_most_close_behind() {
        assert!((draft_saving(0.5) - 0.35).abs() < 1e-9);
        assert!(
            (0.22..0.26).contains(&draft_saving(2.0)),
            "{}",
            draft_saving(2.0)
        );
        assert!((0.09..0.13).contains(&draft_saving(5.0)));
        assert_eq!(draft_saving(20.0), 0.0);
        // Level, or well ahead: nothing; just ahead: a little.
        assert_eq!(draft_saving(0.0), 0.0);
        assert_eq!(draft_saving(-5.0), 0.0);
        assert_eq!(draft_saving(-0.6), 0.03);
        // A third of the drag at 10 m/s is about 0.7% of gradient.
        let g = draft_grade(0.3, 10.0, &phys());
        assert!((0.6..0.8).contains(&g), "{g}");
    }

    #[test]
    fn flat_workouts_and_heart_rate_rides_ignore_the_hills() {
        // Col Loop climbs for kilometres from about 1 km in.
        let r = &route::builtin()[2];
        let wk = Workout {
            id: "t".into(),
            name: "t".into(),
            description: String::new(),
            category: workout::Category::Custom,
            steps: vec![workout::Step::Steady {
                secs: 3600,
                power: 0.8,
                cadence: None,
            }],
        };
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        let ride_up = |mode: Mode, flat_workouts: bool| {
            let phys = Physics {
                trainer_speed: false,
                flat_workouts,
                ..phys()
            };
            let workout = (mode == Mode::Workout).then(|| wk.clone());
            let mut ride = Ride::new(mode, workout, None);
            ride.start();
            ride.distance = 2000.0;
            for _ in 0..1200 {
                ride.update(0.1, live, r, phys, 250.0, 0.5, false);
            }
            (ride.speed * 3.6, ride.ascent)
        };
        assert!(r.grade(2500.0) > 4.0, "the test needs a climb");
        for mode in [Mode::Workout, Mode::HeartRate] {
            let (hilly, climbed) = ride_up(mode, false);
            let (flat, none) = ride_up(mode, true);
            assert!(
                flat > hilly + 5.0,
                "{mode:?}: flat {flat:.1} km/h vs climbing {hilly:.1} km/h"
            );
            assert!(
                (33.0..38.0).contains(&flat),
                "{mode:?}: 200 W on the flat: {flat:.1} km/h"
            );
            // The trainer holds a power whatever the road does, so the
            // climb is not counted, flat or not.
            assert!(climbed == 0.0 && none == 0.0, "{mode:?}");
        }
        // A free ride climbs: the trainer follows the road.
        let (_, climbed) = ride_up(Mode::Route, true);
        assert!(climbed > 10.0);
    }

    /// The altitude recorded with a ride follows the road only while the
    /// trainer does, so the climbing worked out from the samples (as Strava
    /// and intervals.icu do) is the climbing counted.
    #[test]
    fn recorded_altitude_rises_only_on_climbs_really_ridden() {
        let r = &route::builtin()[2]; // Col Loop: a long climb from about 1 km.
        let live = Live {
            power: 250.0,
            cadence: Some(90.0),
            hr: Some(140.0),
            speed_kmh: None,
        };
        let phys = Physics {
            trainer_speed: false,
            ..phys()
        };
        let ride_up = |mode: Mode| {
            let mut ride = Ride::new(mode, None, None);
            ride.manual_grade = 4.0;
            ride.start();
            ride.distance = 2000.0;
            for _ in 0..1200 {
                ride.update(0.1, live, r, phys, 250.0, 0.5, false);
            }
            let from_samples: f64 = ride
                .samples
                .windows(2)
                .map(|w| (w[1].ele - w[0].ele).max(0.0))
                .sum();
            (ride.ascent, from_samples)
        };
        let (free, free_samples) = ride_up(Mode::Route);
        assert!(free > 10.0);
        assert!(
            (free - free_samples).abs() < 3.0,
            "{free} vs {free_samples}"
        );
        let (hr, hr_samples) = ride_up(Mode::HeartRate);
        assert!(hr == 0.0 && hr_samples == 0.0);
        // A 4 % slope: about 4 m up for each 100 m ridden.
        let (slope, slope_samples) = ride_up(Mode::Slope);
        assert!(slope > 5.0 && (slope - slope_samples).abs() < 3.0);
    }

    /// Your frame and wheels count only where our physics sets the speed:
    /// not in trainer-speed mode, unless virtual shifting sets it aside.
    #[test]
    fn gear_applies_where_our_physics_sets_the_speed() {
        use crate::catalogue::{gear, CLIMBING};
        let g = gear(CLIMBING, 3);
        let virt = Physics {
            trainer_speed: false,
            ..phys()
        };
        let trainer = Physics {
            trainer_speed: true,
            ..phys()
        };
        let same = |a: Physics, b: Physics| {
            a.mass.to_bits() == b.mass.to_bits() && a.cda.to_bits() == b.cda.to_bits()
        };
        // Trainer speed: untouched (drafting reads mass and cda too).
        assert!(same(trainer.geared(g, false), trainer));
        assert_eq!(
            draft_grade(0.3, 9.0, &trainer.geared(g, false)),
            draft_grade(0.3, 9.0, &trainer)
        );
        // Virtual speed, and virtual shifting over trainer speed: geared.
        for p in [
            virt.geared(g, false),
            virt.geared(g, true),
            trainer.geared(g, true),
        ] {
            assert!(same(p, virt.with_gear(g)) && !same(p, virt));
        }
    }

    /// The pacer rides your bike: with your frame and wheels in `Physics`,
    /// it climbs a little faster on light gear, at the same watts.
    #[test]
    fn the_pacer_rides_your_setup() {
        use crate::catalogue::{gear, CLASSIC, CLIMBING};
        let r = &route::builtin()[2];
        assert!(r.grade(2500.0) > 4.0, "the test needs a climb");
        let live = Live {
            power: 250.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        let pacer_after = |g| {
            let virt = Physics {
                trainer_speed: false,
                drafting: false,
                ..phys()
            }
            .with_gear(g);
            let mut ride = Ride::new(Mode::Route, None, None);
            ride.start();
            ride.distance = 2000.0;
            ride.companion = Some(Companion::Pacer(Pacer {
                watts: 250.0,
                distance: 2000.0,
                speed: 4.0,
            }));
            for _ in 0..600 {
                ride.update(0.1, live, r, virt, 250.0, 1.0, false);
            }
            match ride.companion {
                Some(Companion::Pacer(p)) => (p.speed, p.distance),
                _ => unreachable!(),
            }
        };
        let (today, today_d) = pacer_after(gear(CLASSIC, 0));
        let (light, light_d) = pacer_after(gear(CLIMBING, 3));
        assert!(light > today && light_d > today_d, "{light} vs {today}");
        // Small: a percent or two, not a different bike.
        assert!(light < today * 1.03, "{light} vs {today}");
    }

    /// Rides saved before frames and wheels were kept have neither.
    #[test]
    fn an_old_summary_loads_and_a_new_one_keeps_its_gear() {
        let mut json = serde_json::json!({
            "start": "2026-11-19T11:07:00+00:00", "name": "ride", "workout_id": null,
            "secs": 3600.0, "distance_m": 30000.0, "ascent_m": 200.0, "avg_power": 200.0,
            "np": 210.0, "tss": 60.0, "kj": 700.0, "avg_hr": null, "avg_cadence": null,
            "file": ""
        });
        let old: Summary = serde_json::from_value(json.clone()).unwrap();
        assert_eq!((old.frame, old.wheels), (None, None));
        json["frame"] = 2.into();
        json["wheels"] = 3.into();
        let new: Summary = serde_json::from_value(json).unwrap();
        assert_eq!((new.frame, new.wheels), (Some(2), Some(3)));
        let back: Summary = serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
        assert_eq!((back.frame, back.wheels), (Some(2), Some(3)));
    }

    #[test]
    fn drafting_makes_you_faster_and_the_trainer_easier() {
        let r = &route::builtin()[1];
        let virt = Physics {
            trainer_speed: false,
            ..phys()
        };
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        let ride_behind = |drafting: bool| {
            let mut ride = Ride::new(Mode::Route, None, None);
            ride.start();
            ride.speed = 9.0;
            // A pacer just ahead, at your speed.
            ride.companion = Some(Companion::Pacer(Pacer {
                watts: 200.0,
                distance: 1.0,
                speed: 9.0,
            }));
            let mut grade = 0.0;
            for _ in 0..20 {
                if let Some(Control::Grade(g)) = ride.update(
                    0.05,
                    live,
                    r,
                    Physics { drafting, ..virt },
                    250.0,
                    1.0,
                    false,
                ) {
                    grade = g;
                }
            }
            (ride.draft, ride.speed, grade)
        };
        let (draft, fast, easy) = ride_behind(true);
        let (none, slow, hard) = ride_behind(false);
        assert!(draft > 0.25, "{draft}");
        assert_eq!(none, 0.0);
        assert!(fast > slow, "{fast} > {slow}");
        assert!(easy < hard - 0.3, "{easy} < {hard}");
    }

    /// The draft taken by a ride after a few steps with a pacer `gap` m
    /// ahead (`None`: alone) and/or a rider `pack` m ahead.
    fn drafted(gap: Option<f64>, pack: Option<f64>, drafting: bool) -> f64 {
        drafted_ride(gap, pack, drafting).draft
    }

    fn drafted_ride(gap: Option<f64>, pack: Option<f64>, drafting: bool) -> Ride {
        let r = &route::builtin()[1];
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        ride.speed = 9.0;
        ride.companion = gap.map(|g| {
            Companion::Pacer(Pacer {
                watts: 200.0,
                distance: g,
                speed: 9.0,
            })
        });
        ride.pack = pack;
        let virt = Physics {
            trainer_speed: false,
            drafting,
            ..phys()
        };
        ride.update(0.05, live, r, virt, 250.0, 1.0, false);
        ride
    }

    #[test]
    fn a_rider_ahead_saves_what_the_pacer_does_at_the_same_gap() {
        for gap in [1.0, 2.5, 5.0, 12.0] {
            let behind_pacer = drafted(Some(gap), None, true);
            let behind_rider = drafted(None, Some(gap), true);
            assert!(behind_pacer > 0.0);
            assert!((behind_pacer - behind_rider).abs() < 1e-9, "{gap}");
            // The pacer setting has nothing to do with it.
            assert_eq!(drafted(None, Some(gap), false), behind_rider);
        }
        // The same 35 % ceiling.
        assert!((drafted(None, Some(0.5), true) - 0.35).abs() < 1e-9);
    }

    #[test]
    fn the_better_shelter_counts_not_both() {
        let near = draft_saving(1.0);
        let far = draft_saving(10.0);
        assert!(near > far);
        assert_eq!(drafted(Some(1.0), Some(10.0), true), near);
        assert_eq!(drafted(Some(10.0), Some(1.0), true), near);
        // Pacer drafting off: the rider still shelters you; and the pacer
        // is not counted.
        assert_eq!(drafted(Some(1.0), Some(10.0), false), far);
    }

    #[test]
    fn the_ride_says_whose_shelter_it_is_using() {
        // The rider ahead is closer than the pacer: theirs.
        assert!(drafted_ride(Some(10.0), Some(1.0), true).pack_draft);
        // The pacer is closer: not theirs, and with none at all, not theirs.
        assert!(!drafted_ride(Some(1.0), Some(10.0), true).pack_draft);
        assert!(!drafted_ride(None, None, true).pack_draft);
        // The pacer's drafting off: the rider's shelter is the only one.
        assert!(drafted_ride(Some(1.0), Some(10.0), false).pack_draft);
    }

    #[test]
    fn no_rider_in_front_no_pack_saving() {
        assert_eq!(drafted(None, None, true), 0.0);
        // Past 15 m, or level with someone, saves nothing.
        assert_eq!(drafted(None, Some(16.0), true), 0.0);
        assert_eq!(drafted(None, Some(0.0), true), 0.0);
    }

    #[test]
    fn pacer_rides_with_the_same_physics() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.companion = Some(Companion::pacer(200.0));
        ride.start();
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: None,
        };
        for _ in 0..(300 * 10) {
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
        // Same power, same physics: side by side.
        assert!(ride.companion_gap().unwrap().abs() < 1.0);
        let mut faster = Ride::new(Mode::Route, None, None);
        faster.companion = Some(Companion::pacer(250.0));
        faster.start();
        for _ in 0..(300 * 10) {
            faster.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
        let gap = faster.companion_gap().unwrap();
        assert!(gap > 50.0, "{gap}");
        assert_eq!(
            faster.companion.as_ref().map(Companion::restarted),
            Some(Companion::pacer(250.0))
        );
    }

    #[test]
    fn the_20_minute_test_measures_threshold_heart_rate() {
        let test = crate::workout::builtin()
            .into_iter()
            .find(|w| w.id == "ftp-20")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(test), None);
        // 10 minutes easy, 20 minutes hard, 5 minutes easy.
        let effort = |i: usize| match i {
            0..600 => (150.0, 125.0),
            600..1800 => (260.0, 170.0),
            _ => (120.0, 135.0),
        };
        ride.samples = (0..2100)
            .map(|i| Sample {
                time: Utc::now(),
                elapsed: i as f32,
                power: effort(i).0,
                cadence: None,
                hr: Some(effort(i).1),
                speed: 8.0,
                distance: i as f64 * 8.0,
                ele: 0.0,
            })
            .collect();
        // 95% of 170 bpm.
        assert_eq!(ride.lthr_estimate(), Some(162.0));
        assert_eq!(ride.ftp_estimate(), Some(247.0));
        // Without a heart rate strap there is nothing to measure.
        for s in &mut ride.samples {
            s.hr = None;
        }
        assert_eq!(ride.lthr_estimate(), None);
    }

    #[test]
    fn a_hard_free_ride_suggests_a_higher_ftp() {
        let zones = crate::charts::HrZones::from_max(190.0);
        let mut ride = Ride::new(Mode::Route, None, None);
        // 10 minutes easy, 20 minutes at 280 W, 5 minutes easy.
        ride.samples = (0..2100)
            .map(|i| Sample {
                time: Utc::now(),
                elapsed: i as f32,
                power: if (600..1800).contains(&i) {
                    280.0
                } else {
                    140.0
                },
                cadence: None,
                hr: None,
                speed: 8.0,
                distance: i as f64 * 8.0,
                ele: 0.0,
            })
            .collect();
        let s = ride.summary(250.0, &zones, String::new());
        let g = s.ftp_suggestion.unwrap();
        assert_eq!((g.ftp, g.secs, g.was), (266.0, 1200, 250.0));
        // Set high enough already: nothing.
        assert!(ride
            .summary(270.0, &zones, String::new())
            .ftp_suggestion
            .is_none());
        // The 20 minute test measures FTP itself, so it suggests nothing more.
        ride.workout = crate::workout::builtin()
            .into_iter()
            .find(|w| w.id == "ftp-20");
        ride.mode = Mode::Workout;
        let s = ride.summary(250.0, &zones, String::new());
        assert_eq!(s.ftp_estimate, Some(266.0));
        assert!(s.ftp_suggestion.is_none());
    }

    #[test]
    fn ghost_replays_a_previous_ride() {
        let samples: Vec<Sample> = (0..100)
            .map(|i| Sample {
                time: Utc::now(),
                elapsed: i as f32,
                power: 200.0,
                cadence: None,
                hr: None,
                speed: 8.0,
                distance: i as f64 * 8.0,
                ele: 0.0,
            })
            .collect();
        let g = Ghost::from_samples("Yesterday".into(), &samples).unwrap();
        assert_eq!(g.distance_at(10.5), 84.0);
        assert_eq!(g.distance_at(500.0), 792.0);
        assert_eq!(g.time_at(84.0), Some(10.5));
        assert_eq!(g.time_at(900.0), None);
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.companion = Some(Companion::Ghost(g));
        ride.start();
        let live = Live {
            power: 150.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(25.2), // 7 m/s, slower than the ghost
        };
        for _ in 0..600 {
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
        // A minute at 1 m/s slower: about 60 m, or 7.5 s at the ghost's speed.
        let gap = ride.companion_gap().unwrap();
        assert!((55.0..65.0).contains(&gap), "{gap}");
        let behind = ride.ghost_time_gap().unwrap();
        assert!((6.5..8.5).contains(&behind), "{behind}");
        assert!(Ghost::from_samples("x".into(), &samples[..5]).is_none());
    }

    #[test]
    fn trainer_difficulty_scales_the_grade_sent() {
        let r = &route::builtin()[2]; // col loop: a steady climb at the start
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        let live = Live {
            power: 200.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(20.0),
        };
        let last = |ride: &mut Ride, difficulty: f32| {
            let mut sent = None;
            for _ in 0..30 {
                if let Some(Control::Grade(g)) =
                    ride.update(0.1, live, r, phys(), 250.0, difficulty, true)
                {
                    sent = Some(g);
                }
            }
            sent
        };
        let road = r.grade(ride.route_pos()) as f32;
        assert!(road > 2.0, "{road}");
        let half = last(&mut ride, 0.5).unwrap();
        let full = last(&mut ride, 1.0).unwrap();
        let none = last(&mut ride, 0.0).unwrap();
        assert!((half - road * 0.5).abs() < 0.3, "{half} vs {road}");
        assert!((full - road).abs() < 0.3, "{full} vs {road}");
        assert_eq!(none, 0.0);
    }

    #[test]
    fn auto_pause_stops_clock() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        for _ in 0..100 {
            ride.update(0.1, Live::default(), r, phys(), 250.0, 0.5, true);
        }
        assert!(ride.elapsed < 2.5);
    }

    /// Ride `secs` in Route mode with virtual shifting in `gear` at `rpm`,
    /// on a trainer that delivers what it is asked (`live_power` starts it);
    /// returns every power sent.
    fn ride_geared(
        ride: &mut Ride,
        r: &Route,
        gear: usize,
        rpm: Option<f32>,
        power: &mut f32,
        secs: f64,
    ) -> Vec<u16> {
        ride.gear = Some(gear);
        let mut sent = Vec::new();
        let mut t = 0.0;
        while t < secs {
            let live = Live {
                power: *power,
                cadence: rpm,
                hr: None,
                // A direct-drive trainer's flywheel speed: ignored with gears.
                speed_kmh: Some(5.0),
            };
            match ride.update(0.05, live, r, phys(), 250.0, 1.0, true) {
                Some(Control::Erg(w)) => {
                    *power = w as f32;
                    sent.push(w);
                }
                Some(Control::Grade(_)) => sent.clear(),
                None => {}
            }
            t += 0.05;
        }
        sent
    }

    #[test]
    fn virtual_gears_set_the_power_and_the_physics_the_speed() {
        let r = &route::builtin()[1]; // Lakeside Flats
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        let mut power = 150.0;
        let sent = ride_geared(&mut ride, r, 11, Some(90.0), &mut power, 90.0);
        assert_eq!(ride.gearing, Gearing::Driving);
        assert!(!sent.is_empty());
        // The trainer's own speed is not used: the speed comes from the
        // power through the physics, and settles at the gear's speed.
        assert!(!ride.speed_from_trainer);
        let want = gears::speed(90.0, 11);
        assert!(
            (ride.speed - want).abs() < want * 0.04,
            "{} vs {want} m/s",
            ride.speed * 3.6
        );
        let steady = power;
        let expect = gears::target_power(90.0, 11, r.grade(ride.route_pos()), &phys());
        assert!((steady - expect).abs() < 15.0, "{steady} vs {expect}");
        // Distance follows the speed.
        assert!(ride.distance > 90.0 * want * 0.8, "{}", ride.distance);

        // Shift up two: harder, at once.
        let sent = ride_geared(&mut ride, r, 13, Some(90.0), &mut power, 10.0);
        assert!(power > steady * 1.3, "{power} vs {steady}");
        let first = sent[0] as f32;
        assert!(
            (first - steady) / (power - steady) > 0.6,
            "{steady} -> {sent:?}"
        );
        let mut last = steady as u16;
        for &w in &sent {
            assert!(w >= last, "{last} -> {w}");
            last = w;
        }
        // Shift down to the bottom: easier than where we started.
        ride_geared(&mut ride, r, 0, Some(90.0), &mut power, 10.0);
        assert!(power < steady * 0.6, "{power} vs {steady}");
    }

    #[test]
    fn virtual_gears_ease_off_when_coasting() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        let mut power = 200.0;
        ride_geared(&mut ride, r, 10, Some(90.0), &mut power, 20.0);
        assert!(power > 150.0, "{power}");
        // Stop pedalling: the trainer goes light, not with a bang.
        let sent = ride_geared(&mut ride, r, 10, Some(0.0), &mut power, 10.0);
        assert_eq!(power, gears::MIN_WATTS);
        assert!(sent.len() > 3, "eased down over several commands: {sent:?}");
        // The ride rolls on and slows down; it does not stop dead.
        assert!(ride.speed > 0.5, "{}", ride.speed);
        // Too slow to count (a sensor winding down) is coasting too.
        ride_geared(&mut ride, r, 10, Some(12.0), &mut power, 5.0);
        assert_eq!(power, gears::MIN_WATTS);
    }

    #[test]
    fn without_cadence_the_gears_give_way_to_the_road() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Route, None, None);
        ride.start();
        ride.gear = Some(7);
        let live = Live {
            power: 180.0,
            cadence: None,
            hr: None,
            speed_kmh: None,
        };
        let c = ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        assert!(matches!(c, Some(Control::Grade(_))), "{c:?}");
        assert_eq!(ride.gearing, Gearing::NoCadence);
        // Off, nothing changes: the trainer follows the road.
        ride.gear = None;
        ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        assert_eq!(ride.gearing, Gearing::Off);
        assert!(matches!(ride.trainer_setting(), Some(Control::Grade(_))));
    }

    #[test]
    fn workout_power_targets_ignore_the_gears() {
        let r = &route::builtin()[0];
        let wk = workout::builtin()
            .into_iter()
            .find(|w| w.id == "thr-2x20")
            .unwrap();
        let mut ride = Ride::new(Mode::Workout, Some(wk), None);
        ride.start();
        let target = ride.target_watts(250.0).unwrap() as u16;
        for gear in [0, 14] {
            ride.gear = Some(gear);
            let live = Live {
                power: 150.0,
                cadence: Some(90.0),
                hr: None,
                speed_kmh: None,
            };
            let mut last = None;
            for _ in 0..30 {
                if let Some(c) = ride.update(0.1, live, r, phys(), 250.0, 0.5, true) {
                    last = Some(c);
                }
            }
            assert_eq!(
                ride.trainer_setting(),
                Some(Control::Erg(target)),
                "{last:?}"
            );
            assert_eq!(ride.gearing, Gearing::Erg);
        }
    }

    #[test]
    fn manual_slope_rides_the_gears_on_its_slope() {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Slope, None, None);
        ride.start();
        let mut at = |slope: f32| {
            ride.manual_grade = slope;
            let mut power = 150.0;
            ride_geared(&mut ride, r, 7, Some(85.0), &mut power, 15.0);
            power
        };
        let flat = at(0.0);
        let steep = at(8.0);
        assert!(steep > flat * 2.0, "{steep} vs {flat}");
    }

    /// Ride `ride` (with the gears, on its slope) for `secs` at
    /// 60 frames a second: `gear_at` gives the gear and `rpm_at` the cadence
    /// at each moment. Returns every power sent, with its time.
    fn ride_frames(
        ride: &mut Ride,
        secs: f64,
        gear_at: impl Fn(f64) -> usize,
        rpm_at: impl Fn(f64) -> f32,
    ) -> Vec<(f64, f32)> {
        let r = &route::builtin()[1];
        let dt = 1.0 / 60.0;
        let mut sent = Vec::new();
        let mut t = 0.0;
        while t < secs - 1e-9 {
            ride.gear = Some(gear_at(t));
            let live = Live {
                power: ride.gear_watts.unwrap_or(150.0),
                cadence: Some(rpm_at(t)),
                hr: None,
                speed_kmh: None,
            };
            if let Some(Control::Erg(w)) = ride.update(dt, live, r, phys(), 250.0, 1.0, true) {
                sent.push((t, w as f32));
            }
            t += dt;
        }
        sent
    }

    /// Settled on a 2% slope in `gear`, with the cadence wandering so the
    /// gears' power has just been sent, as when riding.
    fn settled_on_the_gears(gear: usize) -> Ride {
        let mut ride = Ride::new(Mode::Slope, None, None);
        ride.manual_grade = 2.0;
        ride.start();
        let sent = ride_frames(
            &mut ride,
            20.0,
            |_| gear,
            |t| 90.0 + 1.5 * (t * std::f64::consts::TAU / 1.3).sin() as f32,
        );
        // The last command went out moments ago: the throttle is running.
        assert!(sent.last().unwrap().0 > 19.5, "{sent:?}");
        ride
    }

    #[test]
    fn a_shift_is_sent_on_the_very_next_tick() {
        let p = phys();
        for (from, to) in [(9, 10), (10, 9), (13, 12)] {
            let mut ride = settled_on_the_gears(from);
            let before = ride.gear_watts.unwrap();
            let target = gears::target_power(90.0, to, 2.0, &p);
            let sent = ride_frames(&mut ride, 1.0 / 60.0, |_| to, |_| 90.0);
            // Sent on the frame of the press, already most of the way there.
            let &[(_, w)] = sent.as_slice() else {
                panic!("{from} -> {to}: {sent:?}")
            };
            let share = (w - before) / (target - before);
            assert!((0.65..0.85).contains(&share), "{from} -> {to}: {share}");
            // 90% of the way by the next command, a tenth of a second on.
            let sent = ride_frames(&mut ride, 0.2, |_| to, |_| 90.0);
            let (t, w) = sent[0];
            assert!((0.1..0.12).contains(&t), "{sent:?}");
            assert!((w - before) / (target - before) >= 0.9, "{sent:?}");
            // And settled on it.
            ride_frames(&mut ride, 1.0, |_| to, |_| 90.0);
            let Some(Control::Erg(end)) = ride.trainer_setting() else {
                panic!()
            };
            assert!((end as f32 - target).abs() <= 2.0, "{end} vs {target}");
        }
    }

    #[test]
    fn quick_shifts_go_at_once_and_end_on_the_last_gear() {
        let p = phys();
        for (from, to) in [(7, 10), (10, 7)] {
            let mut ride = settled_on_the_gears(from);
            let up = to > from;
            // Three presses 50 ms apart.
            let gear = |t: f64| {
                let presses = [0.0, 0.05, 0.1].iter().filter(|&&p| t >= p - 1e-9).count();
                if up {
                    from + presses
                } else {
                    from - presses
                }
            };
            let sent = ride_frames(&mut ride, 2.0, gear, |_| 90.0);
            // The first press goes out at once...
            assert!(sent[0].0 < 1e-9, "{sent:?}");
            // ...and the rest no more often than the trainer can take them.
            for w in sent.windows(2) {
                assert!(w[1].0 - w[0].0 >= gears::SHIFT_SEND_GAP - 0.001, "{sent:?}");
            }
            assert!(sent.len() <= 6, "{sent:?}");
            // Each command moves on towards the last gear, and ends on it.
            for w in sent.windows(2) {
                assert_eq!(w[1].1 > w[0].1, up, "{sent:?}");
            }
            let target = gears::target_power(90.0, to, 2.0, &p);
            let before = gears::target_power(90.0, from, 2.0, &p);
            let (t90, _) = sent
                .iter()
                .find(|(_, w)| (w - before) / (target - before) >= 0.9)
                .unwrap();
            assert!(*t90 < 0.3, "{sent:?}");
            let end = sent.last().unwrap().1;
            assert!((end - target).abs() <= 2.0, "{end} vs {target}: {sent:?}");
        }
    }

    #[test]
    fn a_change_of_gradient_still_eases_gently() {
        let mut ride = settled_on_the_gears(7);
        let before = ride.gear_watts.unwrap();
        let flat = gears::target_power(90.0, 7, 2.0, &phys());
        // Over a crest onto 6%: much harder, but no shift.
        ride.manual_grade = 6.0;
        let steep = gears::target_power(90.0, 7, 6.0, &phys());
        assert!(steep > flat + 100.0);
        let sent = ride_frames(&mut ride, 6.0, |_| 7, |_| 90.0);
        // Commands twice a second, never more than 200 W apart...
        let mut last = (f64::NEG_INFINITY, before);
        for &(t, w) in &sent {
            assert!(t - last.0 >= 0.5 - 1e-6, "{sent:?}");
            assert!(w > last.1 && w - last.1 <= 200.0 + 1.0, "{sent:?}");
            last = (t, w);
        }
        // ...a third of the way at most after the first half second...
        let early = sent.iter().take_while(|(t, _)| *t < 0.5).last().unwrap().1;
        assert!((early - before) / (steep - before) < 0.4, "{sent:?}");
        // ...and there in a few seconds.
        assert!((last.1 - steep).abs() < 4.0, "{sent:?}");
    }

    /// How long one shift took: from the press to the first command, to a
    /// command 90% of the way to the new power, and to 90% at the pedals on
    /// a trainer that smooths ERG changes like the app's simulated one;
    /// and how many commands went out in the first second.
    struct ShiftTime {
        first: f64,
        ninety: f64,
        felt: f64,
        commands: usize,
    }

    /// One shift measured at 60 frames a second on a steady 2% at 90 rpm,
    /// pressed at `presses` seconds after a moment `phase` seconds into
    /// steady riding.
    fn time_a_shift(from: usize, to: usize, presses: &[f64], phase: f64) -> ShiftTime {
        let r = &route::builtin()[1];
        let mut ride = Ride::new(Mode::Slope, None, None);
        ride.manual_grade = 2.0;
        ride.start();
        let dt = 1.0 / 60.0;
        let mut power = 150.0f32;
        let tick = |ride: &mut Ride, power: &mut f32, rpm: f32| {
            let live = Live {
                power: *power,
                cadence: Some(rpm),
                hr: None,
                speed_kmh: None,
            };
            match ride.update(dt, live, r, phys(), 250.0, 1.0, true) {
                Some(Control::Erg(w)) => {
                    *power = w as f32;
                    Some(w as f32)
                }
                _ => None,
            }
        };
        ride.gear = Some(from);
        let mut t = 0.0;
        while t < 20.0 + phase {
            // Up to the press the cadence wanders a little, so the gears'
            // power changes and is sent as you pedal, as on the road.
            let rpm = 90.0 + 1.5 * (t * std::f64::consts::TAU / 1.3).sin() as f32;
            tick(&mut ride, &mut power, rpm);
            t += dt;
        }
        let old = gears::target_power(90.0, from, 2.0, &phys());
        let new = gears::target_power(90.0, to, 2.0, &phys());
        let share = |w: f32| (w - old) / (new - old);
        let (mut first, mut ninety, mut felt, mut commands) = (None, None, None, 0);
        // What the trainer holds, following the last command it was sent
        // as the simulated trainer does (a time constant of 0.67 s).
        let (mut command, mut pedals) = (old, old);
        let mut gear = from;
        let mut t = 0.0;
        while t < 6.0 {
            for &p in presses {
                if t >= p - 1e-9 && t < p + dt - 1e-9 {
                    gear = gears::shift(gear, to > from);
                }
            }
            ride.gear = Some(gear);
            // Counted from the frame the press arrives on: that frame's
            // command goes out at its end, one frame later.
            let sent_at = t + dt;
            if let Some(w) = tick(&mut ride, &mut power, 90.0) {
                command = w;
                if (w - old).abs() >= 1.0 {
                    first.get_or_insert(sent_at);
                }
                if share(w) >= 0.9 {
                    ninety.get_or_insert(sent_at);
                }
                if t < 1.0 {
                    commands += 1;
                }
            }
            pedals += (command - pedals) * (1.0 - (-1.5 * dt as f32).exp());
            if share(pedals) >= 0.9 {
                felt.get_or_insert(sent_at);
            }
            t += dt;
        }
        assert_eq!(gear, to);
        ShiftTime {
            first: first.unwrap(),
            ninety: ninety.unwrap(),
            felt: felt.unwrap(),
            commands,
        }
    }

    /// How long a shift takes to reach the trainer and to arrive, over the
    /// moments a press can fall at. Run by hand:
    /// `cargo test --release shift_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn shift_timing() {
        let cases: [(&str, usize, usize, &[f64]); 4] = [
            ("one gear up", 9, 10, &[0.0]),
            ("one gear down", 10, 9, &[0.0]),
            ("three up, 80 ms apart", 7, 10, &[0.0, 0.08, 0.16]),
            ("three down, 80 ms apart", 10, 7, &[0.0, 0.08, 0.16]),
        ];
        println!("milliseconds from the press, average (worst) of 50 moments:");
        println!(
            "{:24} {:>12} {:>14} {:>14} {:>12}",
            "", "1st command", "90% command", "90% at pedals", "commands/s"
        );
        for (name, from, to, presses) in cases {
            let runs: Vec<_> = (0..50)
                .map(|i| time_a_shift(from, to, presses, i as f64 * 0.01))
                .collect();
            let stat = |f: &dyn Fn(&ShiftTime) -> f64| {
                let v: Vec<f64> = runs.iter().map(f).collect();
                let mean = v.iter().sum::<f64>() / v.len() as f64;
                let max = v.iter().cloned().fold(0.0, f64::max);
                format!("{:.0} ({:.0})", mean * 1000.0, max * 1000.0)
            };
            let most = runs.iter().map(|r| r.commands).max().unwrap();
            println!(
                "{name:24} {:>12} {:>14} {:>14} {most:>12}",
                stat(&|r| r.first),
                stat(&|r| r.ninety),
                stat(&|r| r.felt),
            );
        }
    }

    // ---- two-way roads (P.10)

    /// Ride on at 36 km/h for `secs` seconds.
    fn ride_on(ride: &mut Ride, r: &route::Route, secs: usize) {
        let live = Live {
            power: 250.0,
            cadence: Some(90.0),
            hr: None,
            speed_kmh: Some(36.0),
        };
        for _ in 0..secs * 10 {
            ride.update(0.1, live, r, phys(), 250.0, 0.5, true);
        }
    }

    #[test]
    fn a_u_turn_counts_the_place_back_while_distance_keeps_adding_up() {
        let r = &route::builtin()[0];
        let mut ride = ridden_from(r, Some(1000.0), 20);
        let (d0, p0) = (ride.distance, ride.route_pos());
        assert!(ride.distance > 100.0);
        assert!(!ride.uturn(), "no ghost to drop");
        assert!(ride.going_back);
        assert!(
            (ride.route_pos() - p0).abs() < 1e-9,
            "the turn is not a jump"
        );
        assert_eq!(ride.distance, d0);
        ride_on(&mut ride, r, 10);
        let moved = ride.distance - d0;
        assert!(moved > 50.0, "{moved}");
        assert!((ride.route_pos() - (p0 - moved)).abs() < 1e-6);
        // Turning again carries on up the road from where that was.
        let (d1, p1) = (ride.distance, ride.route_pos());
        ride.uturn();
        assert!(!ride.going_back && (ride.route_pos() - p1).abs() < 1e-9);
        ride_on(&mut ride, r, 5);
        let moved = ride.distance - d1;
        assert!((ride.route_pos() - (p1 + moved)).abs() < 1e-6);
    }

    #[test]
    fn riding_back_over_the_start_line_of_a_loop_wraps() {
        let r = &route::builtin()[0];
        assert!(r.is_loop());
        let mut ride = ridden_from(r, Some(40.0), 1);
        ride.uturn();
        ride_on(&mut ride, r, 30);
        assert!(ride.route_pos() < 0.0, "counted back past the line");
        let along = r.along(ride.route_pos());
        assert!(along > r.length - 400.0 && along < r.length, "{along}");
        assert!(ride.distance > 300.0, "still adds up");
    }

    #[test]
    fn a_point_to_point_road_stops_you_at_either_end() {
        let r = climb();
        assert!(r.shape() == route::Shape::PointToPoint);
        let mut ride = ridden_from(&r, None, 1);
        ride.uturn();
        ride_on(&mut ride, &r, 30);
        assert!(
            ride.route_pos() >= 0.0 && ride.route_pos() < 1.0,
            "{}",
            ride.route_pos()
        );
        assert_eq!(ride.speed, 0.0);
        assert!(ride.at_road_end(&r), "the start is the end of the way back");
        // Turned round again it rides on to the far end and stops there.
        ride.uturn();
        assert!(!ride.at_road_end(&r));
        ride_on(&mut ride, &r, 600);
        assert!(ride.route_pos() <= r.span() + 1e-6, "{}", ride.route_pos());
        assert!(ride.route_pos() >= r.length, "ridden to the finish");
        assert!(ride.at_road_end(&r));
    }

    #[test]
    fn the_grade_follows_the_way_you_ride() {
        let r = climb();
        let mut ride = ridden_from(&r, None, 5);
        let up = ride.road_grade(&r);
        assert!(up > 3.0, "{up}");
        ride.uturn();
        assert!(
            (ride.road_grade(&r) + up).abs() < 1e-9,
            "a climb is a descent"
        );
    }

    #[test]
    fn a_ghost_drops_out_but_a_pacer_turns_with_you() {
        let r = &route::builtin()[0];
        let mut ride = ridden_from(r, Some(500.0), 5);
        ride.companion = Some(Companion::pacer(200.0));
        ride_on(&mut ride, r, 5);
        let gap = ride.companion_gap().unwrap();
        ride.uturn();
        assert!(ride.companion.is_some());
        assert!(
            (ride.companion_gap().unwrap() - gap).abs() < 1e-9,
            "the same gap"
        );
        let here = ride.route_pos();
        let pacer = ride.companion_pos().unwrap();
        assert!(
            (pacer - (here - gap)).abs() < 1e-9,
            "ahead is down the road now"
        );

        let mut ride = ridden_from(r, Some(500.0), 5);
        ride.companion = Some(Companion::Ghost(Ghost {
            label: "x".into(),
            track: vec![0.0, 10.0, 20.0],
        }));
        assert!(ride.uturn(), "the ghost drops out");
        assert!(ride.companion.is_none());
    }
}
