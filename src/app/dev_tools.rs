//! Developer-only aids for measuring rides on one PC, switched on by
//! environment variables and nowhere in the interface or the settings:
//! `PEDALMATE_GAP_LOG=<file>` writes where you are and the gap to each
//! other rider once a second; `PEDALMATE_DEMO_SURGE=1` makes the
//! simulated trainer alternate hard and easy every 15 s.

use crate::group::riders::Riders;
use std::io::Write;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const SURGE_SECS: f64 = 15.0;
const SURGE_WATTS: [f32; 2] = [320.0, 100.0];

pub(super) struct GapLog {
    file: std::fs::File,
    last_sec: u64,
    /// Frames drawn since the last line.
    frames: u32,
}

impl GapLog {
    pub(super) fn from_env() -> Option<GapLog> {
        let path = std::env::var_os("PEDALMATE_GAP_LOG")?;
        let mut file = std::fs::File::create(path).ok()?;
        writeln!(
            file,
            "unix_ms,me_m,id,gap_m,age_ms,frames,backs,jump_m,step_m"
        )
        .ok()?;
        Some(GapLog {
            file,
            last_sec: 0,
            frames: 0,
        })
    }

    /// Once a wall-clock second: `me` metres along the road, then a line
    /// for each rider (`id`, metres ahead of you, ms since their update).
    pub(super) fn tick(&mut self, me: f64, riders: &mut Riders) {
        let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return;
        };
        self.frames += 1;
        if now.as_secs() == self.last_sec {
            return;
        }
        self.last_sec = now.as_secs();
        let ms = now.as_millis();
        let frames = std::mem::take(&mut self.frames);
        let rows = riders.take_gaps();
        for r in &rows {
            let _ = writeln!(
                self.file,
                "{ms},{me:.3},{},{:.3},{:.0},{frames},{},{:.3},{:.3}",
                r.id, r.gap, r.age_ms, r.backs, r.jump, r.raw
            );
        }
        if rows.is_empty() {
            let _ = writeln!(self.file, "{ms},{me:.3},,,,{frames},,,");
        }
        let _ = self.file.flush();
    }
}

/// The simulated trainer's effort for a ride that surges: which of the two
/// levels it should be at now, when that changes.
pub(super) struct Surge {
    began: Instant,
    level: Option<usize>,
}

impl Surge {
    pub(super) fn from_env() -> Option<Surge> {
        std::env::var("PEDALMATE_DEMO_SURGE")
            .is_ok_and(|v| v == "1")
            .then(|| Surge {
                began: Instant::now(),
                level: None,
            })
    }

    /// The watts to set, when it is time to change.
    pub(super) fn change(&mut self) -> Option<f32> {
        let level = (self.began.elapsed().as_secs_f64() / SURGE_SECS) as usize % 2;
        (self.level != Some(level)).then(|| {
            self.level = Some(level);
            SURGE_WATTS[level]
        })
    }
}

/// `PEDALMATE_DEV_FINISH_CARD=1` (with `PEDALMATE_DATA` set, so it can never
/// touch a real data folder): opens the finish window at startup on a
/// made-up hour-long workout, to see the heart rate card without riding one.
/// Returns the summary and what the heart rate found.
pub(super) fn finish_card_demo(
    settings: &crate::store::Settings,
) -> Option<(crate::ride::Summary, crate::hr::Findings)> {
    use crate::ride::{Sample, SummaryMeta};
    if std::env::var("PEDALMATE_DEV_FINISH_CARD").as_deref() != Ok("1") {
        return None;
    }
    if std::env::var_os("PEDALMATE_DATA").is_none() {
        eprintln!(
            "pedalmate: PEDALMATE_DEV_FINISH_CARD needs PEDALMATE_DATA set to a scratch folder"
        );
        return None;
    }
    let ftp = settings.ftp;
    let seg = |start: f32, secs: f32, p: f32| crate::workout::Segment {
        start,
        secs,
        from: p,
        to: p,
        free: false,
        cadence: None,
    };
    // Warm up, 25 minutes steady at 65%, 22 minutes at FTP, then easy.
    let segs = [
        seg(0.0, 600.0, 0.5),
        seg(600.0, 1500.0, 0.65),
        seg(2100.0, 1320.0, 1.0),
        seg(3420.0, 360.0, 0.4),
    ];
    let start = chrono::Utc::now();
    let samples: Vec<Sample> = (0..3780)
        .map(|i| {
            let t = i as f32;
            let (power, hr) = match i {
                0..600 => (ftp * 0.5, 118.0 + t * 0.03),
                600..2100 => (ftp * 0.65, 140.0 + (t - 600.0) * 0.007),
                2100..3420 => (
                    ftp * 0.98,
                    (166.0 + (t - 2100.0) * 0.003).min(170.0) + ((t - 3300.0) / 5.0).max(0.0),
                ),
                _ => (ftp * 0.4, (194.0 - (t - 3420.0) * 0.4).max(128.0)),
            };
            Sample {
                time: start + chrono::Duration::seconds(i as i64),
                elapsed: t,
                power,
                cadence: Some(90.0),
                hr: Some(hr),
                speed: 8.0,
                distance: t as f64 * 8.0,
                ele: 0.0,
            }
        })
        .collect();
    let summary = crate::ride::summarize(
        &samples,
        SummaryMeta {
            start: chrono::Local::now(),
            name: "Sweet Spot Builder".into(),
            workout_id: Some("demo".into()),
        },
        ftp,
        &settings.hr_zones(),
        String::new(),
    );
    let found = crate::hr::analyse(&crate::hr::Ride {
        samples: &samples,
        segs: &segs,
        ftp,
        max_hr: settings.max_hr,
        is_test: false,
    })?;
    Some((summary, found))
}
