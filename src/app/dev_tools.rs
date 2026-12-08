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
