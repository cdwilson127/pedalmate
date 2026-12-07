//! Two small readouts at the top right of the 3D ride view, over the
//! riders' side panel: frames a second (with the time a frame takes), and
//! how the network link is doing. Each can be turned off in Settings ›
//! Display (`show_fps`, `show_link`).
//!
//! The only network link a ride has is the phone remote (`remote.rs`):
//! riding with others has no network yet, and intervals.icu, Strava and
//! the update check are one-off requests, not links held during a ride.
//! So the link readout shows only while the phone remote is on: offline
//! until a phone opens the page, then good, fair or poor from the round
//! trip the phone measures and how regularly it asks.

use super::*;
use crate::remote::Quality;
use crate::theme::scale;

/// The readouts' height, and the gap under them.
const H: f32 = 30.0;
const GAP: f32 = 8.0;
/// Fixed widths, so the row doesn't twitch as the numbers change.
const FPS_W: f32 = 134.0;
const LINK_W: f32 = 196.0;
const PAD: f32 = 11.0;
/// Frames counted for the meter: those of the last half second.
const WINDOW: f64 = 0.5;

/// Counts frames as they are drawn.
#[derive(Default)]
pub(super) struct FpsMeter {
    frames: VecDeque<Instant>,
}

impl FpsMeter {
    /// A frame was drawn at `now`.
    pub(super) fn tick(&mut self, now: Instant) {
        self.frames.push_back(now);
        while self.frames.len() > 2 && now.duration_since(self.frames[0]).as_secs_f64() > WINDOW {
            self.frames.pop_front();
        }
    }

    /// Frames a second and milliseconds a frame, averaged over the last
    /// half second; None until two frames have been drawn.
    pub(super) fn reading(&self) -> Option<(f32, f32)> {
        let (first, last) = (self.frames.front()?, self.frames.back()?);
        let n = self.frames.len().checked_sub(1).filter(|&n| n > 0)? as f64;
        let span = last.duration_since(*first).as_secs_f64();
        (span > 0.0).then(|| ((n / span) as f32, (span * 1000.0 / n) as f32))
    }
}

/// Which readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Readout {
    Fps,
    Link,
}

impl App {
    /// The readouts shown, right to left from `right` along `top`.
    pub(super) fn status_plan(&self, right: f32, top: f32) -> Vec<(Rect, Readout)> {
        let s = &self.store.settings;
        let mut x = right;
        let mut out = Vec::new();
        for (on, w, what) in [
            (s.show_fps, FPS_W, Readout::Fps),
            (s.show_link && self.remote.is_some(), LINK_W, Readout::Link),
        ] {
            if on {
                out.push((
                    Rect::from_min_size(Pos2::new(x - w, top), Vec2::new(w, H)),
                    what,
                ));
                x -= w + GAP;
            }
        }
        out
    }

    /// How far the readouts push down the panel under them.
    pub(super) fn status_room(readouts: &[(Rect, Readout)]) -> f32 {
        if readouts.is_empty() {
            0.0
        } else {
            H + GAP
        }
    }

    /// Paint the readouts (their glass is painted with the other panels').
    pub(super) fn paint_status(&self, painter: &egui::Painter, readouts: &[(Rect, Readout)]) {
        for &(r, what) in readouts {
            let painter = painter.with_clip_rect(r);
            let y = r.center().y;
            let caption = |x: f32, text: &str| {
                painter.text(
                    Pos2::new(x, y),
                    Align2::LEFT_CENTER,
                    text,
                    theme::medium(scale::LABEL),
                    theme::HUD_DIM,
                )
            };
            match what {
                Readout::Fps => {
                    caption(r.left() + PAD, "FPS");
                    let (fps, ms) = match self.fps_meter.reading() {
                        Some((fps, ms)) => (format!("{fps:.0}"), format!("{ms:.1} ms")),
                        None => ("—".into(), String::new()),
                    };
                    let ms = painter.text(
                        Pos2::new(r.right() - PAD, y),
                        Align2::RIGHT_CENTER,
                        ms,
                        theme::medium(scale::LABEL),
                        theme::HUD_DIM,
                    );
                    painter.text(
                        Pos2::new(ms.left() - 7.0, y),
                        Align2::RIGHT_CENTER,
                        fps,
                        theme::semibold(15.0),
                        theme::TEXT,
                    );
                }
                Readout::Link => {
                    let Some(remote) = &self.remote else { continue };
                    let link = remote.link();
                    let quality = link.quality();
                    let colour = match quality {
                        Quality::Good => theme::GOOD,
                        Quality::Fair => theme::WARN,
                        Quality::Poor => theme::BAD,
                        Quality::Offline => theme::TEXT_FAINT,
                    };
                    painter.circle_filled(Pos2::new(r.left() + PAD + 4.0, y), 4.5, colour);
                    caption(r.left() + PAD + 14.0, "PHONE");
                    // The round trip only means something while it's live.
                    let text = match (quality, link.round_trip_ms) {
                        (Quality::Offline, _) | (_, None) => quality.label().to_owned(),
                        (q, Some(ms)) => format!("{} · {ms:.0} ms", q.label()),
                    };
                    painter.text(
                        Pos2::new(r.right() - PAD, y),
                        Align2::RIGHT_CENTER,
                        text,
                        theme::semibold(14.0),
                        colour,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_meter_averages_the_last_half_second() {
        let mut m = FpsMeter::default();
        let t0 = Instant::now();
        assert_eq!(m.reading(), None);
        m.tick(t0);
        assert_eq!(m.reading(), None);
        // A second of frames every 12.5 ms (80 fps).
        for i in 1..=80 {
            m.tick(t0 + Duration::from_micros(12_500 * i));
        }
        let (fps, ms) = m.reading().unwrap();
        assert!(
            (fps - 80.0).abs() < 0.01 && (ms - 12.5).abs() < 0.01,
            "{fps} {ms}"
        );
        // Then slower frames, every 25 ms: after half a second only they count.
        let t1 = t0 + Duration::from_secs(1);
        for i in 1..=21 {
            m.tick(t1 + Duration::from_millis(25 * i));
        }
        let (fps, ms) = m.reading().unwrap();
        assert!(
            (fps - 40.0).abs() < 0.01 && (ms - 25.0).abs() < 0.01,
            "{fps} {ms}"
        );
    }
}
