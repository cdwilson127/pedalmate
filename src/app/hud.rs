//! The heads-up display over the 3D ride view: glass panels with your
//! effort on the left, the ride on the right, the interval in the middle
//! and the route along the bottom.

use super::*;
use crate::gfx::Glass;
use crate::theme;

const MARGIN: f32 = 14.0;
const PANEL_W: f32 = 226.0;
const PAD: f32 = 14.0;
const RADIUS: f32 = 14.0;
/// Height of the strip with the map and the profile.
const STRIP_H: f32 = 98.0;

/// The size of the frame rate counter.
const FPS_SIZE: Vec2 = Vec2::new(186.0, 46.0);

/// One line of the banner in the middle: text, size, colour, emphasised.
type Line = (String, f32, Color32, bool);

/// Where each panel goes, worked out before anything is painted so the 3D
/// view can frost the glass behind them.
pub(super) struct HudPlan {
    /// The ride's controls, at the top in the middle.
    pub(super) controls: Rect,
    left: Rect,
    right: Rect,
    map: Rect,
    profile: Rect,
    banner: Option<Rect>,
    warning: Option<Rect>,
    /// The frame rate counter, when it is switched on.
    fps: Option<Rect>,
}

impl HudPlan {
    pub(super) fn glass(&self) -> Vec<Glass> {
        let mut g = vec![
            (self.controls, RADIUS),
            (self.left, RADIUS),
            (self.right, RADIUS),
            (self.map, RADIUS),
            (self.profile, RADIUS),
        ];
        g.extend(self.banner.map(|b| (b, RADIUS)));
        g.extend(self.warning.map(|w| (w, 10.0)));
        g.extend(self.fps.map(|f| (f, 10.0)));
        g
    }
}

impl App {
    fn hud_target(&self) -> Option<f32> {
        self.ride.target_watts(self.store.settings.ftp)
    }

    /// The trainer cannot be controlled: say so, and offer the way out.
    fn trainer_message(&self) -> Option<String> {
        if self.trainer_link().is_some() {
            return None;
        }
        let connected: Vec<&str> = self
            .links
            .iter()
            .filter(|(id, l)| {
                l.link == Link::Connected
                    && id.as_str() != SIM_ID
                    && !l.caps.contains(&Capability::Shifter)
            })
            .map(|(_, l)| l.name.as_str())
            .collect();
        Some(if connected.is_empty() {
            "No trainer connected — click here to connect one (or try the simulator)".to_string()
        } else {
            format!(
                "{} connected, but no resistance control found — click here for details",
                connected.join(", ")
            )
        })
    }

    /// Where the "no trainer" notice sits; clicking it opens Devices. Over
    /// the 3D view (`hud`) it clears the strip along the bottom.
    pub(super) fn banner_rect(view: Rect, hud: bool) -> Rect {
        let lift = if hud { MARGIN + STRIP_H } else { 0.0 };
        Rect::from_center_size(
            Pos2::new(view.center().x, view.bottom() - lift - 30.0),
            Vec2::new(620.0f32.min(view.width() - 2.0 * MARGIN), 34.0),
        )
    }

    /// The "no trainer" notice itself.
    pub(super) fn trainer_warning(&self, painter: &egui::Painter, r: Rect) {
        let Some(msg) = self.trainer_message() else {
            return;
        };
        painter.rect_filled(
            r,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(150, 70, 20, 170),
        );
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            msg,
            theme::medium(13.0),
            Color32::WHITE,
        );
    }

    /// What the banner at the top says right now, if anything.
    /// The ride's banner, with segment news below it.
    fn banner_lines(&self) -> Vec<Line> {
        let mut lines = self.ride_banner_lines();
        // Before the start, say a practice ride won't be kept: not only
        // after it, on the Finish card.
        if self.ride.state == ride::State::Ready && !lines.is_empty() && self.practice() {
            lines.push((
                "Practice ride with the simulated trainer: not saved".into(),
                12.0,
                theme::TEXT_DIM,
                false,
            ));
        }
        let seg = self.segment_lines();
        if !seg.is_empty() && !lines.is_empty() {
            lines.push((String::new(), 2.0, theme::TEXT_DIM, false));
        }
        lines.extend(seg);
        lines
    }

    fn ride_banner_lines(&self) -> Vec<Line> {
        let ftp = self.store.settings.ftp;
        let dim = theme::TEXT_DIM;
        let ready = self.ride.state == ride::State::Ready;
        let hint = |text: &str| (text.to_string(), 12.5, theme::WARN, false);
        if self.ride.mode == Mode::Workout {
            let Some(w) = &self.ride.workout else {
                return Vec::new();
            };
            let t = self.ride.workout_time() as f32;
            if self.ride.workout_done() {
                return vec![
                    ("Workout complete!".into(), 24.0, theme::GOOD, true),
                    (
                        if self.keep_riding {
                            "Keep spinning to cool down, then press Finish".into()
                        } else {
                            format!("Well done: {}", w.name)
                        },
                        13.0,
                        dim,
                        false,
                    ),
                ];
            }
            let Some(i) = workout::segment_index(&self.ride.segs, t) else {
                return Vec::new();
            };
            let seg = self.ride.segs[i];
            let left = seg.end() - t;
            let now = seg.with_cadence(
                if seg.free {
                    "Free ride — your effort".to_string()
                } else {
                    format!("{:.0} W", seg.at(t) * self.ride.intensity * ftp)
                },
                "  ·  ",
            );
            let mut lines = vec![
                (
                    format!("{}  ·  {} of {}", w.name, i + 1, self.ride.segs.len()),
                    12.0,
                    dim,
                    false,
                ),
                (
                    format!("{now}  ·  {} left", fmt_clock(left.ceil() as f64)),
                    26.0,
                    Color32::WHITE,
                    true,
                ),
            ];
            if let Some(next) = self.ride.next_step(i, ftp) {
                lines.push((next, 12.5, dim, false));
            }
            if ready {
                lines.push(hint(
                    &self.start_hint("Press Start (or Space) when you're ready"),
                ));
            }
            lines
        } else if self.ride.mode == Mode::HeartRate {
            let c = &self.ride.hr_control;
            let status = match (fresh(&self.metrics.hr), c.power) {
                (None, Some(p)) if c.missing > 15.0 => (
                    format!("No heart rate signal — holding {p:.0} W"),
                    12.5,
                    theme::WARN,
                    false,
                ),
                (Some(h), Some(_)) => (format!("Heart rate {h:.0} bpm"), 12.5, dim, false),
                _ if ready => hint(&self.start_hint("Press Start (or Space) to begin")),
                _ => ("Waiting for heart rate…".into(), 12.5, dim, false),
            };
            vec![
                ("Heart rate ride".into(), 12.0, dim, false),
                (
                    match c.power {
                        Some(p) => format!("Holding {:.0} bpm  ·  {p:.0} W", c.target_bpm),
                        None => format!("Target {:.0} bpm", c.target_bpm),
                    },
                    26.0,
                    Color32::WHITE,
                    true,
                ),
                status,
            ]
        } else if ready {
            vec![
                (
                    self.routes[self.route_idx].name.clone(),
                    19.0,
                    Color32::WHITE,
                    true,
                ),
                hint(&self.start_hint("Press Start (or Space) to roll out")),
            ]
        } else {
            Vec::new()
        }
    }

    /// How wide the middle of the view is, between the side panels.
    pub(super) fn hud_middle_width(view: Rect) -> f32 {
        (view.width() - 2.0 * (PANEL_W + MARGIN + 6.0)).max(300.0)
    }

    /// Where everything goes; `controls` is the size of the ride's controls
    /// (as they were last drawn), at the top in the middle.
    pub(super) fn hud_plan(&self, view: Rect, controls: Vec2) -> HudPlan {
        let top = view.top() + MARGIN;
        let controls =
            Rect::from_min_size(Pos2::new(view.center().x - controls.x / 2.0, top), controls);
        let mut left_h: f32 = 110.0 + 62.0;
        if self.hud_target().is_some() {
            left_h += 36.0;
        }
        let mut right_h: f32 = 84.0 + 2.0 * 46.0 + 6.0;
        if self.companion_status().is_some() {
            right_h += 50.0;
        }
        let strip_top = view.bottom() - MARGIN - STRIP_H;
        // On a short window the side panels give way to the strip.
        let room = (strip_top - 10.0 - top).max(120.0);
        let left = Rect::from_min_size(
            Pos2::new(view.left() + MARGIN, top),
            Vec2::new(PANEL_W, left_h.min(room)),
        );
        let right = Rect::from_min_size(
            Pos2::new(view.right() - MARGIN - PANEL_W, top),
            Vec2::new(PANEL_W, right_h.min(room)),
        );
        let map = Rect::from_min_size(
            Pos2::new(view.left() + MARGIN, strip_top),
            Vec2::new(STRIP_H * 1.25, STRIP_H),
        );
        let profile = Rect::from_min_max(
            Pos2::new(map.right() + 10.0, strip_top),
            Pos2::new(view.right() - MARGIN, strip_top + STRIP_H),
        );
        let lines = self.banner_lines();
        let banner = (!lines.is_empty()).then(|| {
            let h: f32 = lines.iter().map(|l| l.1 + 7.0).sum::<f32>() + 15.0;
            // As wide as its widest line (a long route name, say), within
            // the room between the side panels; a line wider still ends in
            // "…".
            let measure = egui::Painter::new(
                self.egui_ctx.clone(),
                egui::LayerId::background(),
                Rect::EVERYTHING,
            );
            let widest = lines
                .iter()
                .map(|(text, size, _, strong)| {
                    measure
                        .layout_no_wrap(text.clone(), banner_font(*size, *strong), Color32::WHITE)
                        .size()
                        .x
                })
                .fold(0.0, f32::max);
            let room = (view.width() - 2.0 * (PANEL_W + MARGIN + 12.0)).max(260.0);
            let w = (widest + 2.0 * BANNER_PAD).clamp(260.0, room);
            Rect::from_min_size(
                Pos2::new(view.center().x - w / 2.0, controls.bottom() + 8.0),
                Vec2::new(w, h),
            )
        });
        // The frame rate counter, under the panel on the left (over its
        // foot on a window too short for both).
        let fps = self.store.settings.show_fps.then(|| {
            let y = (left.bottom() + 8.0).min(strip_top - 8.0 - FPS_SIZE.y);
            Rect::from_min_size(Pos2::new(left.left(), y), FPS_SIZE)
        });
        HudPlan {
            fps,
            controls,
            left,
            right,
            map,
            profile,
            banner,
            warning: self
                .trainer_message()
                .map(|_| Self::banner_rect(view, true)),
        }
    }

    /// Paint the HUD. `frosted`: the 3D view blurs what is behind the panels.
    pub(super) fn hud(&self, painter: &egui::Painter, view: Rect, plan: &HudPlan, frosted: bool) {
        let painter = painter.with_clip_rect(view);
        for (r, radius) in plan.glass() {
            theme::glass(&painter, r, radius, frosted);
        }
        self.hud_effort(&painter.with_clip_rect(plan.left), plan.left);
        self.hud_ride(&painter.with_clip_rect(plan.right), plan.right);
        self.hud_map(&painter, plan.map);
        self.hud_profile(&painter, plan.profile);
        if let Some(b) = plan.banner {
            let mut y = b.top() + 10.0;
            for (text, size, color, strong) in self.banner_lines() {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    text,
                    banner_font(size, strong),
                    color,
                );
                job.wrap =
                    egui::text::TextWrapping::truncate_at_width(b.width() - 2.0 * BANNER_PAD);
                let g = painter.layout_job(job);
                painter.galley(Pos2::new(b.center().x - g.size().x / 2.0, y), g, color);
                y += size + 7.0;
            }
        }
        if self.ride.state == ride::State::Paused && !self.showing_finished {
            let r = Rect::from_center_size(view.center(), Vec2::new(250.0, 84.0));
            painter.rect_filled(r, CornerRadius::same(16), Color32::from_black_alpha(150));
            painter.text(
                r.center() - Vec2::new(0.0, 8.0),
                Align2::CENTER_CENTER,
                "PAUSED",
                theme::bold(36.0),
                Color32::WHITE,
            );
            painter.text(
                r.center() + Vec2::new(0.0, 24.0),
                Align2::CENTER_CENTER,
                "Space to carry on",
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
        }
        if let Some(r) = plan.warning {
            self.trainer_warning(&painter, r);
        }
        if let Some(r) = plan.fps {
            self.hud_fps(&painter, r);
        }
    }

    /// The frame rate counter: frames a second, then the average and the
    /// slowest frame time over the last half second.
    fn hud_fps(&self, painter: &egui::Painter, r: Rect) {
        let Some(m) = self.frame_rate.shown else {
            return;
        };
        let x = r.left() + 12.0;
        painter.text(
            Pos2::new(x, r.center().y),
            Align2::LEFT_CENTER,
            format!("{:.0}", m.fps),
            theme::bold(22.0),
            Color32::WHITE,
        );
        painter.text(
            Pos2::new(x + 44.0, r.top() + 8.0),
            Align2::LEFT_TOP,
            "FPS",
            theme::medium(12.0),
            theme::TEXT_DIM,
        );
        painter.text(
            Pos2::new(x + 44.0, r.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            format!("{:.1} ms · slowest {:.1}", m.avg_ms, m.worst_ms),
            theme::regular(11.5),
            theme::TEXT_DIM,
        );
    }

    /// Left panel: power with its zone, target, cadence and heart rate.
    fn hud_effort(&self, painter: &egui::Painter, r: Rect) {
        let s = &self.store.settings;
        let ftp = s.ftp.max(1.0);
        let power = self.metrics.power3s();
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let mut y = r.top() + 12.0;
        theme::caption(
            painter,
            Pos2::new(x0, y),
            Align2::LEFT_TOP,
            "POWER · 3 s",
            theme::TEXT_DIM,
        );
        let frac = power.map(|p| p / ftp);
        let pcol = frac.map(charts::zone_color).unwrap_or(theme::TEXT_FAINT);
        if let Some(f) = frac {
            theme::pill(
                painter,
                Pos2::new(x1, y - 3.0),
                Align2::RIGHT_TOP,
                charts::zone_name(f),
                theme::mix(pcol, Color32::WHITE, 0.25),
            );
        }
        y += 70.0;
        theme::value_or_none(
            painter,
            Pos2::new(x0 - 2.0, y + 6.0),
            power.map(|p| format!("{p:.0}")).as_deref(),
            "W",
            56.0,
            theme::measure::POWER,
        );
        if let Some(p) = power {
            painter.text(
                Pos2::new(x1, y - 14.0),
                Align2::RIGHT_BOTTOM,
                format!("{:.1}", p / s.rider_kg.max(1.0)),
                theme::semibold(17.0),
                theme::TEXT,
            );
            painter.text(
                Pos2::new(x1, y - 1.0),
                Align2::RIGHT_BOTTOM,
                "W/kg",
                theme::medium(10.5),
                theme::TEXT_DIM,
            );
        }
        // The seven power zones, with the one you are in lit up.
        y += 10.0;
        let zone = frac.map(charts::power_zone);
        let seg_w = (x1 - x0 - 6.0 * 3.0) / 7.0;
        for (z, mid) in charts::ZONE_MIDDLES.into_iter().enumerate() {
            let c = charts::zone_color(mid);
            let on = zone == Some(z);
            let bar = Rect::from_min_size(
                Pos2::new(
                    x0 + z as f32 * (seg_w + 3.0),
                    y + if on { 0.0 } else { 1.5 },
                ),
                Vec2::new(seg_w, if on { 7.0 } else { 4.0 }),
            );
            painter.rect_filled(
                bar,
                CornerRadius::same(3),
                if on { c } else { c.gamma_multiply(0.32) },
            );
        }
        y += 18.0;
        let rule = |y: f32| {
            painter.line_segment(
                [Pos2::new(x0, y), Pos2::new(x1, y)],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
        };
        if let Some(t) = self.hud_target() {
            rule(y);
            let mid = y + 18.0;
            // While a low cadence eases the target, show what the trainer
            // asks for instead, and why.
            let eased = self.ride.eased_watts(ftp);
            let t = eased.unwrap_or(t);
            theme::caption(
                painter,
                Pos2::new(x0, mid),
                Align2::LEFT_CENTER,
                if eased.is_some() {
                    "EASED · SPIN UP"
                } else {
                    "TARGET"
                },
                if eased.is_some() {
                    theme::WARN
                } else {
                    theme::TEXT_DIM
                },
            );
            let tr = painter.text(
                Pos2::new(x1, mid),
                Align2::RIGHT_CENTER,
                format!("{t:.0} W"),
                theme::semibold(18.0),
                charts::zone_color(t / ftp),
            );
            // How far off the target you are.
            if let Some(p) = power.filter(|_| self.ride.state == ride::State::Running) {
                let d = p - t;
                let close = d.abs() <= (t * 0.05).max(8.0);
                painter.text(
                    Pos2::new(tr.left() - 8.0, mid),
                    Align2::RIGHT_CENTER,
                    text::signed(d, 0),
                    theme::medium(12.0),
                    if close { theme::GOOD } else { theme::WARN },
                );
            }
            y += 36.0;
        }
        rule(y);
        y += 10.0;
        // Cadence and heart rate side by side.
        let half = (x1 - x0) / 2.0;
        theme::caption(
            painter,
            Pos2::new(x0, y),
            Align2::LEFT_TOP,
            "CADENCE",
            theme::TEXT_DIM,
        );
        let cadence = fresh(&self.metrics.cadence).filter(|_| self.has_cadence());
        if let Some(t) = self.ride.target_cadence() {
            // "→ 85": the target, beside the caption (green when close).
            painter.text(
                Pos2::new(x0 + half - 4.0, y),
                Align2::RIGHT_TOP,
                format!("→ {t:.0}"),
                theme::semibold(10.5),
                charts::cadence_colour(cadence, t),
            );
        }
        theme::value_or_none(
            painter,
            Pos2::new(x0 - 1.0, y + 48.0),
            cadence.map(|c| format!("{c:.0}")).as_deref(),
            "rpm",
            28.0,
            theme::measure::CADENCE,
        );
        let hx = x0 + half + 4.0;
        let hr = fresh(&self.metrics.hr);
        theme::caption(
            painter,
            Pos2::new(hx, y),
            Align2::LEFT_TOP,
            "HEART RATE",
            theme::TEXT_DIM,
        );
        if let Some(h) = hr {
            let z = s.hr_zones().zone(h);
            painter.text(
                Pos2::new(x1, y),
                Align2::RIGHT_TOP,
                format!("Z{}", z + 1),
                theme::semibold(10.5),
                theme::mix(charts::hr_zone_color(z), Color32::WHITE, 0.25),
            );
        }
        theme::value_or_none(
            painter,
            Pos2::new(hx - 1.0, y + 48.0),
            hr.map(|h| format!("{h:.0}")).as_deref(),
            "bpm",
            28.0,
            theme::measure::HEART,
        );
    }

    /// Right panel: speed, distance, time, gradient, climbing, companion.
    fn hud_ride(&self, painter: &egui::Painter, r: Rect) {
        let units = self.store.settings.units;
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let mut y = r.top() + 12.0;
        let route = &self.routes[self.route_idx];
        let grade = if self.ride.mode == Mode::Slope {
            self.ride.manual_grade as f64
        } else {
            route.grade(self.ride.route_pos())
        };
        let label = if self.ride.speed_from_trainer {
            "SPEED · TRAINER"
        } else {
            "SPEED"
        };
        theme::caption(
            painter,
            Pos2::new(x0, y),
            Align2::LEFT_TOP,
            label,
            theme::TEXT_DIM,
        );
        // With virtual shifting, the gear (lit up for a moment after a
        // shift, amber while it cannot work); in free ride without, what
        // the trainer was actually set to.
        if let Some((label, note, warn)) = self.gear_status() {
            let colour = if warn {
                theme::WARN
            } else if self.gear_flashing() {
                theme::ACCENT
            } else if note.is_some() {
                theme::TEXT_FAINT
            } else {
                theme::TEXT
            };
            let shown = match (warn, note) {
                (true, _) => "No cadence: no gears".to_string(),
                (false, Some(_)) => format!(
                    "{} · rests in ERG",
                    crate::gears::teeth(self.store.settings.gear)
                ),
                (false, None) => label,
            };
            theme::pill(
                painter,
                Pos2::new(x1, y - 3.0),
                Align2::RIGHT_TOP,
                &shown,
                colour,
            );
        } else if let (Some(devices::Control::Grade(g)), Mode::Route) =
            (self.ride.trainer_setting(), self.ride.mode)
        {
            theme::pill(
                painter,
                Pos2::new(x1, y - 3.0),
                Align2::RIGHT_TOP,
                &format!("Trainer {}%", text::signed(g, 1)),
                theme::TEXT_DIM,
            );
        }
        y += 62.0;
        theme::value(
            painter,
            Pos2::new(x0 - 2.0, y + 4.0),
            &format!("{:.1}", units.speed(self.ride.speed * 3.6)),
            units.speed_unit(),
            46.0,
            theme::measure::SPEED,
        );
        y += 10.0;
        let half = (x1 - x0) / 2.0;
        let cell =
            |col: usize, y: f32, label: &str, text: Option<String>, unit: &str, c: Color32| {
                let x = x0 + col as f32 * (half + 4.0);
                theme::caption(
                    painter,
                    Pos2::new(x, y + 8.0),
                    Align2::LEFT_TOP,
                    label,
                    theme::TEXT_DIM,
                );
                theme::value_or_none(
                    painter,
                    Pos2::new(x - 1.0, y + 46.0),
                    text.as_deref(),
                    unit,
                    21.0,
                    c,
                );
            };
        let rule = |y: f32| {
            painter.line_segment(
                [Pos2::new(x0, y), Pos2::new(x1, y)],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
        };
        rule(y);
        cell(
            0,
            y,
            "DISTANCE",
            Some(units.ride_distance(self.ride.distance)),
            units.distance_unit(),
            theme::measure::DISTANCE,
        );
        cell(
            1,
            y,
            "TIME",
            Some(fmt_clock(self.ride.elapsed)),
            "",
            theme::measure::TIME,
        );
        // Before the start the banner says so.
        if self.practice() && self.ride.state != ride::State::Ready {
            theme::pill(
                painter,
                Pos2::new(x1, y + 5.0),
                Align2::RIGHT_TOP,
                "Not saved",
                theme::WARN,
            );
        }
        y += 46.0;
        // The gradient takes its colour from the profile below.
        let gcol = theme::mix(charts::grade_color(grade as f32), Color32::WHITE, 0.2);
        cell(
            0,
            y,
            "GRADE",
            Some(text::signed(grade as f32, 1)),
            "%",
            gcol,
        );
        cell(
            1,
            y,
            "CLIMBED",
            // None in a workout's power steps or a heart rate ride.
            self.ride
                .shows_climbing()
                .then(|| format!("{:.0}", units.height(self.ride.ascent))),
            if self.ride.shows_climbing() {
                units.height_unit()
            } else {
                ""
            },
            theme::measure::CLIMB,
        );
        y += 52.0;
        if let Some((title, text, unit, col)) = self.companion_status() {
            rule(y);
            theme::caption(
                painter,
                Pos2::new(x0, y + 8.0),
                Align2::LEFT_TOP,
                &title,
                theme::TEXT_DIM,
            );
            theme::value(
                painter,
                Pos2::new(x0 - 1.0, y + 46.0),
                &text,
                &unit,
                21.0,
                col,
            );
        }
    }

    /// The route seen from above, with what you have ridden and where you are.
    fn hud_map(&self, painter: &egui::Painter, r: Rect) {
        let route = &self.routes[self.route_idx];
        // The course only, not the road beyond a point-to-point finish.
        let pts = route.course_points();
        if pts.len() < 2 {
            return;
        }
        let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in pts {
            x0 = x0.min(p.x);
            x1 = x1.max(p.x);
            z0 = z0.min(p.z);
            z1 = z1.max(p.z);
        }
        let inner = r.shrink(12.0);
        let scale = (inner.width() as f64 / (x1 - x0).max(1.0))
            .min(inner.height() as f64 / (z1 - z0).max(1.0));
        let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        // North is up.
        let to_screen = |x: f64, z: f64| {
            Pos2::new(
                inner.center().x + ((x - cx) * scale) as f32,
                inner.center().y - ((z - cz) * scale) as f32,
            )
        };
        let step = (pts.len() / 240).max(1);
        let here = route.along(self.ride.route_pos()).min(route.length);
        let split = ((here / route::STEP) as usize).min(pts.len() - 1);
        let line = |range: std::ops::Range<usize>| -> Vec<Pos2> {
            let mut v: Vec<Pos2> = range
                .clone()
                .step_by(step)
                .map(|i| to_screen(pts[i].x, pts[i].z))
                .collect();
            if let Some(last) = range.last() {
                v.push(to_screen(pts[last].x, pts[last].z));
            }
            v
        };
        painter.add(egui::Shape::line(
            line(0..pts.len()),
            Stroke::new(2.5, Color32::from_white_alpha(70)),
        ));
        if split > 0 {
            painter.add(egui::Shape::line(
                line(0..split + 1),
                Stroke::new(2.5, theme::ACCENT),
            ));
        }
        let dot = |d: f64, c: Color32, radius: f32| {
            let p = route.at(d);
            let at = to_screen(p.x, p.z);
            painter.circle_filled(at, radius + 3.5, Color32::from_black_alpha(110));
            painter.circle_filled(at, radius, c);
        };
        if let Some(gap) = self.ride.companion_gap() {
            dot(here + gap, Color32::from_rgb(150, 205, 255), 3.0);
        }
        dot(here, Color32::WHITE, 4.0);
    }

    /// The elevation (or the workout) along the bottom.
    fn hud_profile(&self, painter: &egui::Painter, r: Rect) {
        self.ride_profile(painter, r, None);
    }
}

/// Room either side of the banner's text.
const BANNER_PAD: f32 = 22.0;

/// A banner line's typeface.
fn banner_font(size: f32, strong: bool) -> FontId {
    if strong {
        theme::semibold(size)
    } else {
        theme::regular(size)
    }
}

/// What the frame rate counter shows, worked out every half second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FrameReading {
    pub(super) fps: f32,
    pub(super) avg_ms: f32,
    pub(super) worst_ms: f32,
}

/// Frame times gathered for the frame rate counter. A frame more than a
/// second after the last (the window hidden, or the app idle on another tab)
/// starts afresh, so the wait is not counted as a slow frame.
#[derive(Debug, Default)]
pub(super) struct FrameRate {
    last: Option<std::time::Instant>,
    frames: u32,
    secs: f32,
    worst: f32,
    pub(super) shown: Option<FrameReading>,
}

impl FrameRate {
    /// How often the reading changes, in seconds: often enough to follow,
    /// slow enough to read.
    const EVERY: f32 = 0.5;

    /// A frame began at `now`.
    pub(super) fn frame(&mut self, now: std::time::Instant) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let dt = now.duration_since(last).as_secs_f32();
        if dt > 1.0 {
            *self = FrameRate {
                last: Some(now),
                ..Default::default()
            };
            return;
        }
        self.frames += 1;
        self.secs += dt;
        self.worst = self.worst.max(dt);
        if self.secs >= Self::EVERY {
            self.shown = Some(FrameReading {
                fps: self.frames as f32 / self.secs,
                avg_ms: self.secs * 1000.0 / self.frames as f32,
                worst_ms: self.worst * 1000.0,
            });
            (self.frames, self.secs, self.worst) = (0, 0.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Frames `ms` apart from `t`, `n` of them; gives the last one's time.
    fn feed(f: &mut FrameRate, mut t: Instant, ms: &[u64]) -> Instant {
        for &m in ms {
            t += Duration::from_millis(m);
            f.frame(t);
        }
        t
    }

    #[test]
    fn counts_frames_a_second_every_half_second() {
        let mut f = FrameRate::default();
        let t = Instant::now();
        f.frame(t);
        // 20 ms frames: nothing until half a second has gone by.
        let t = feed(&mut f, t, &[20; 24]);
        assert_eq!(f.shown, None);
        feed(&mut f, t, &[20]);
        let m = f.shown.unwrap();
        assert!((m.fps - 50.0).abs() < 0.01, "{m:?}");
        assert!((m.avg_ms - 20.0).abs() < 0.01);
        assert!((m.worst_ms - 20.0).abs() < 0.01);
    }

    #[test]
    fn shows_the_slowest_frame() {
        let mut f = FrameRate::default();
        let t = Instant::now();
        f.frame(t);
        let mut gaps = vec![16; 30];
        gaps[10] = 60;
        feed(&mut f, t, &gaps);
        let m = f.shown.unwrap();
        assert!((m.worst_ms - 60.0).abs() < 0.01, "{m:?}");
        // Shown when half a second is up: 29 frames in 0.508 s.
        assert!((m.fps - 29.0 / 0.508).abs() < 0.01, "{m:?}");
    }

    #[test]
    fn a_long_wait_is_not_a_slow_frame() {
        let mut f = FrameRate::default();
        let t = Instant::now();
        f.frame(t);
        let t = feed(&mut f, t, &[16; 10]);
        // Away on another tab for 3 s, then back to 60 a second.
        let t = feed(&mut f, t, &[3000]);
        feed(&mut f, t, &[16; 32]);
        let m = f.shown.unwrap();
        assert!(m.worst_ms < 17.0, "{m:?}");
        assert!((m.fps - 62.5).abs() < 0.01, "{m:?}");
    }
}
