//! Awards, the weekly goal and the monthly challenge on screen: the badge
//! pictures, Progress's Awards view, the goal and challenge cards (Home and
//! Progress), the goal's settings, and the toast when a ride crosses a
//! distance or climbing award. What they are worked out from is in `earn`,
//! `awards`, `goals` and `challenges` (pure).

use super::*;
use crate::awards::{Award, Family, Tier, AWARDS};
use crate::goals::{self, GoalKind, WeeklyGoal};
use eframe::egui::{Painter, Shape, Stroke};

/// The colour of a tier's badge.
pub(super) fn tier_colour(t: Tier) -> Color32 {
    match t {
        Tier::Bronze => Color32::from_rgb(196, 124, 70),
        Tier::Silver => Color32::from_rgb(178, 188, 204),
        Tier::Gold => Color32::from_rgb(242, 192, 64),
        Tier::Special => Color32::from_rgb(168, 112, 244),
    }
}

/// A badge: a disc in the tier's colour with a picture for the kind of
/// award, drawn from simple shapes. Locked ones are grey.
pub(super) fn paint_badge(p: &Painter, c: Pos2, r: f32, award: &Award, earned: bool) {
    let (rim, face, ink) = if earned {
        let t = tier_colour(award.tier);
        (
            theme::mix(t, Color32::BLACK, 0.35),
            t,
            theme::mix(t, Color32::BLACK, 0.7),
        )
    } else {
        (
            Color32::from_rgb(44, 48, 58),
            Color32::from_rgb(56, 61, 73),
            Color32::from_rgb(98, 105, 120),
        )
    };
    p.circle_filled(c, r, rim);
    p.circle_filled(c, r * 0.86, face);
    if award.tier == Tier::Special {
        // A ring of dots: the rare ones.
        for i in 0..12 {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            p.circle_filled(c + Vec2::angled(a) * r * 0.93, r * 0.05, rim);
        }
    }
    glyph(p, c, r * 0.5, award.metric.family(), ink);
}

/// One picture for each kind of award, in a box of half-size `s`.
fn glyph(p: &Painter, c: Pos2, s: f32, family: Family, ink: Color32) {
    let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
    let line = Stroke::new((s * 0.22).max(1.5), ink);
    match family {
        // A road ahead: an arrow.
        Family::Distance => {
            p.line_segment([at(-1.0, 0.0), at(0.5, 0.0)], line);
            p.add(Shape::convex_polygon(
                vec![at(0.1, -0.8), at(1.0, 0.0), at(0.1, 0.8)],
                ink,
                Stroke::NONE,
            ));
        }
        // A stopwatch.
        Family::OneRide => {
            p.circle_stroke(at(0.0, 0.1), s * 0.85, line);
            p.line_segment([at(0.0, 0.1), at(0.0, -0.5)], line);
            p.line_segment([at(0.0, 0.1), at(0.4, 0.3)], line);
            p.line_segment([at(-0.25, -1.0), at(0.25, -1.0)], line);
        }
        // Two peaks.
        Family::Climbing => {
            p.add(Shape::convex_polygon(
                vec![at(-1.1, 0.8), at(-0.3, -0.7), at(0.5, 0.8)],
                ink,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![at(0.0, 0.8), at(0.6, -0.2), at(1.2, 0.8)],
                ink,
                Stroke::NONE,
            ));
        }
        // A flag on a pole.
        Family::Routes => {
            p.line_segment([at(-0.6, 1.0), at(-0.6, -1.0)], line);
            p.add(Shape::convex_polygon(
                vec![at(-0.6, -1.0), at(0.9, -0.4), at(-0.6, 0.2)],
                ink,
                Stroke::NONE,
            ));
        }
        // A bolt.
        Family::Workouts => {
            p.add(Shape::line(
                vec![at(0.4, -1.0), at(-0.5, 0.15), at(0.1, 0.15), at(-0.4, 1.0)],
                line,
            ));
        }
        // Two riders side by side.
        Family::Others => {
            p.circle_filled(at(-0.45, -0.35), s * 0.4, ink);
            p.circle_filled(at(0.45, -0.35), s * 0.4, ink);
            p.rect_filled(
                Rect::from_center_size(at(-0.45, 0.65), Vec2::new(s * 1.0, s * 0.6)),
                CornerRadius::same((s * 0.3) as u8),
                ink,
            );
            p.rect_filled(
                Rect::from_center_size(at(0.45, 0.65), Vec2::new(s * 1.0, s * 0.6)),
                CornerRadius::same((s * 0.3) as u8),
                ink,
            );
        }
        // A calendar page.
        Family::Consistency => {
            let r = Rect::from_center_size(at(0.0, 0.1), Vec2::new(s * 2.0, s * 1.8));
            p.rect_stroke(
                r,
                CornerRadius::same((s * 0.2) as u8),
                line,
                egui::StrokeKind::Inside,
            );
            p.line_segment([at(-1.0, -0.3), at(1.0, -0.3)], line);
            for x in [-0.55, 0.0, 0.55] {
                p.rect_filled(
                    Rect::from_center_size(at(x, 0.35), Vec2::splat(s * 0.3)),
                    CornerRadius::ZERO,
                    ink,
                );
            }
        }
        // A star.
        Family::Challenges => {
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let rad = if i % 2 == 0 { 1.1 } else { 0.47 };
                    at(0.0, 0.05) + Vec2::angled(a) * rad * s
                })
                .collect();
            for i in 0..10 {
                p.add(Shape::convex_polygon(
                    vec![at(0.0, 0.05), pts[i], pts[(i + 1) % 10]],
                    ink,
                    Stroke::NONE,
                ));
            }
        }
    }
}

/// A ring that fills clockwise from the top.
fn paint_ring(p: &Painter, c: Pos2, r: f32, frac: f32, colour: Color32) {
    let w = (r * 0.2).max(4.0);
    p.circle_stroke(c, r, Stroke::new(w, theme::WELL));
    if frac > 0.0 {
        let n = (frac * 48.0).ceil().max(2.0) as usize;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2
                    + frac.min(1.0) * std::f32::consts::TAU * i as f32 / n as f32;
                c + Vec2::angled(a) * r
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(w, colour)));
    }
}

/// "3 / 5 rides", "3.5 / 5 h", "42 / 100 km", in the rider's units.
fn goal_words(g: &WeeklyGoal, done: f64, units: Units) -> String {
    match g.kind {
        GoalKind::Rides => format!(
            "{} / {} ride{}",
            done as u32,
            g.amount.round() as u32,
            if g.amount.round() as u32 == 1 {
                ""
            } else {
                "s"
            }
        ),
        GoalKind::Hours => format!("{done:.1} / {:.1} h", g.amount),
        GoalKind::Km => format!(
            "{:.0} / {:.0} {}",
            units.distance(done * 1000.0),
            units.distance(g.amount as f64 * 1000.0),
            units.distance_unit()
        ),
    }
}

fn day_word(n: u32) -> String {
    match n {
        1 => "last day".into(),
        n => format!("{n} days left"),
    }
}

impl App {
    /// Once a frame in a ride: the time with real riders near, and a toast
    /// when a distance or climbing award is crossed (at most one in 30 s,
    /// none in an interval's last 10 s, a few numbers checked twice a
    /// second).
    pub(super) fn tick_awards(&mut self, dt: f64) {
        if self.ride.state != ride::State::Running {
            return;
        }
        let pos = self.ride.route_pos();
        let route = &self.routes[self.route_idx];
        let lap = (route.shape() == route::Shape::Loop).then_some(route.length);
        if self.others.real_within(pos, crate::earn::NEAR_M, lap) {
            // A hitch must not grant time: at most a second a frame.
            self.ride_stats.with_others_secs += dt.min(1.0) as f32;
        }
        if self.award_check_at.elapsed().as_millis() < 500 {
            return;
        }
        self.award_check_at = Instant::now();
        if !self.ride_earns() {
            return;
        }
        if self
            .award_toast_at
            .is_some_and(|t| t.elapsed().as_secs() < 30)
        {
            return;
        }
        if self.ride.mode == Mode::Workout {
            let t = self.ride.workout_time() as f32;
            if let Some(i) = workout::segment_index(&self.ride.segs, t) {
                if self.ride.segs[i].end() - t <= 10.0 {
                    return;
                }
            }
        }
        let (dist, climb) = (self.ride.distance, self.ride.ascent);
        let announced = std::mem::take(&mut self.award_toasted);
        let found = self
            .earned()
            .crossed(dist, climb, &announced)
            .map(|l| (l.award.id, l.award.name, l.award.xp()));
        self.award_toasted = announced;
        if let Some((id, name, xp)) = found {
            self.award_toasted.push(id);
            self.award_toast_at = Some(Instant::now());
            self.notify(format!("Award earned: {name}  (+{xp} XP)"));
        }
    }

    /// Whether this ride counts for XP and awards: not on the simulated
    /// trainer.
    pub(super) fn ride_earns(&self) -> bool {
        !(self.ride_simulated || self.demo)
    }

    /// The weekly goal in force today.
    pub(super) fn weekly_goal(&self) -> Option<WeeklyGoal> {
        goals::goal_at(&self.store.settings.goal_history, Local::now().date_naive())
    }

    /// Change the weekly goal (None turns it off), saved with today's date.
    pub(super) fn set_goal(&mut self, goal: Option<WeeklyGoal>) {
        let today = Local::now().date_naive();
        goals::record_change(&mut self.store.settings.goal_history, today, goal);
        self.xp_cache = None;
        self.mark_dirty();
    }

    /// The goal's controls: kind, amount, and a way to turn it off.
    pub(super) fn goal_editor(&mut self, ui: &mut egui::Ui) {
        let units = self.store.settings.units;
        let Some(mut g) = self.weekly_goal() else {
            ui.horizontal(|ui| {
                ui.label(RichText::new("No weekly goal.").color(theme::TEXT_DIM));
                if ui.button("Set a weekly goal").clicked() {
                    self.set_goal(Some(WeeklyGoal::START));
                }
            });
            return;
        };
        let before = g;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("goal-kind")
                .selected_text(g.kind.label())
                .show_ui(ui, |ui| {
                    for k in GoalKind::ALL {
                        if ui.selectable_label(g.kind == k, k.label()).clicked() && g.kind != k {
                            g.kind = k;
                            g.amount = match k {
                                GoalKind::Rides => 3.0,
                                GoalKind::Hours => 5.0,
                                GoalKind::Km => 100.0,
                            };
                        }
                    }
                });
            match g.kind {
                GoalKind::Rides => {
                    let mut n = g.amount.round().max(1.0);
                    ui.add(
                        egui::DragValue::new(&mut n)
                            .range(1.0..=21.0)
                            .speed(0.1)
                            .fixed_decimals(0)
                            .suffix(" a week"),
                    );
                    g.amount = n;
                }
                GoalKind::Hours => {
                    ui.add(
                        egui::DragValue::new(&mut g.amount)
                            .range(0.5..=40.0)
                            .speed(0.05)
                            .fixed_decimals(1)
                            .suffix(" h a week"),
                    );
                }
                GoalKind::Km => {
                    let f = units.distance(1000.0);
                    let mut v = g.amount as f64 * f;
                    ui.add(
                        egui::DragValue::new(&mut v)
                            .range(5.0 * f..=2000.0 * f)
                            .speed(1.0)
                            .fixed_decimals(0)
                            .suffix(format!(" {} a week", units.distance_unit())),
                    );
                    g.amount = (v / f) as f32;
                }
            }
            if ui.button("Turn off").clicked() {
                self.set_goal(None);
                return;
            }
            if g != before {
                self.set_goal(Some(g));
            }
        });
    }

    /// Settings, under Riding: the weekly goal.
    pub(super) fn settings_goal(&mut self, ui: &mut egui::Ui) {
        super::settings_ui::card(ui, "Weekly goal", |ui| {
            super::settings_ui::row(
                ui,
                "Goal",
                "Weeks run Monday to Sunday. Meet the goal in a week to keep your streak \
                 going and earn bonus XP; a missed week quietly starts the count again.",
                |ui| self.goal_editor(ui),
            );
        });
    }

    /// The weekly goal as a card: a ring for this week, the streak and the
    /// days left; or the prompt to set one.
    fn goal_card(&mut self, ui: &mut egui::Ui, width: f32, prompt: bool) {
        let units = self.store.settings.units;
        let week = self.earned().goal.week;
        let streak = self.earned().goal.streak;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 104.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(14), CARD);
        let inner = rect.shrink2(Vec2::new(16.0, 14.0));
        p.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            "Weekly goal",
            theme::medium(13.0),
            theme::TEXT_DIM,
        );
        let Some(w) = week else {
            if !prompt {
                p.text(
                    inner.left_top() + Vec2::new(0.0, 28.0),
                    Align2::LEFT_TOP,
                    "No goal set",
                    theme::semibold(20.0),
                    theme::TEXT,
                );
                return;
            }
            p.text(
                inner.left_top() + Vec2::new(0.0, 26.0),
                Align2::LEFT_TOP,
                "Set a weekly goal",
                theme::semibold(20.0),
                theme::TEXT,
            );
            p.text(
                inner.left_top() + Vec2::new(0.0, 52.0),
                Align2::LEFT_TOP,
                "Rides, hours or distance, and a streak for each week you meet it.",
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
            // The buttons share the heading's row, at the right, so they
            // never sit over the line of text below it.
            let b2 = Rect::from_min_size(
                Pos2::new(inner.right() - 130.0, inner.top() + 24.0),
                Vec2::new(130.0, 22.0),
            );
            let b =
                Rect::from_min_size(b2.left_top() - Vec2::new(88.0, 0.0), Vec2::new(80.0, 22.0));
            let set = ui.put(b, egui::Button::new("Set goal"));
            let no = ui.put(b2, egui::Button::new("Don't ask again"));
            if set.clicked() {
                self.set_goal(Some(WeeklyGoal::START));
                self.settings_page = settings_ui::SettingsPage::Riding;
                self.tab = Tab::Settings;
            }
            if no.clicked() {
                self.store.settings.goal_prompt_dismissed = true;
                self.mark_dirty();
            }
            return;
        };
        let frac = (w.done / w.goal.amount as f64).clamp(0.0, 1.0) as f32;
        let c = Pos2::new(inner.left() + 30.0, inner.center().y + 12.0);
        paint_ring(p, c, 26.0, frac, if w.met { theme::GOOD } else { ACCENT });
        let centre = if w.met {
            "Done".to_string()
        } else {
            format!("{:.0}%", frac * 100.0)
        };
        p.text(
            c,
            Align2::CENTER_CENTER,
            centre,
            theme::semibold(if w.met { 13.0 } else { 14.0 }),
            theme::TEXT,
        );
        let tx = inner.left() + 76.0;
        p.text(
            Pos2::new(tx, inner.top() + 22.0),
            Align2::LEFT_TOP,
            goal_words(&w.goal, w.done, units),
            theme::semibold(22.0),
            theme::measure::TIME,
        );
        let streak_text = match streak {
            0 => "No streak yet".to_string(),
            1 => "1-week streak".to_string(),
            n => format!("{n}-week streak"),
        };
        p.text(
            Pos2::new(tx, inner.top() + 54.0),
            Align2::LEFT_TOP,
            format!("{streak_text}  ·  {}", day_word(w.days_left)),
            theme::regular(13.0),
            theme::TEXT_DIM,
        );
    }

    /// This month's challenge as a card: its name, what to do, a bar and
    /// the days left.
    fn challenge_card(&mut self, ui: &mut egui::Ui, width: f32) {
        use chrono::Datelike;
        let units = self.store.settings.units;
        let today = Local::now().date_naive();
        let month = self.earned().this_month().copied();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 104.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(14), CARD);
        let inner = rect.shrink2(Vec2::new(16.0, 14.0));
        p.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            format!("{} challenge", today.format("%B")),
            theme::medium(13.0),
            theme::TEXT_DIM,
        );
        let ch = month
            .map(|m| m.challenge)
            .unwrap_or_else(|| crate::challenges::for_month(today.month()));
        let (value, done) = month.map_or((0.0, false), |m| (m.value, m.done));
        p.text(
            inner.left_top() + Vec2::new(0.0, 22.0),
            Align2::LEFT_TOP,
            ch.name,
            theme::semibold(20.0),
            theme::TEXT,
        );
        p.text(
            inner.right_top() + Vec2::new(0.0, 4.0),
            Align2::RIGHT_TOP,
            if done {
                "Finished".to_string()
            } else {
                let last = chrono::NaiveDate::from_ymd_opt(
                    today.year() + (today.month() == 12) as i32,
                    today.month() % 12 + 1,
                    1,
                )
                .map(|d| (d - today).num_days() as u32)
                .unwrap_or(0);
                day_word(last)
            },
            theme::regular(12.5),
            if done { theme::GOOD } else { theme::TEXT_DIM },
        );
        let bar = Rect::from_min_size(
            Pos2::new(inner.left(), inner.top() + 54.0),
            Vec2::new(inner.width(), 8.0),
        );
        p.rect_filled(bar, CornerRadius::same(4), theme::WELL);
        let frac = (value / ch.target).clamp(0.0, 1.0) as f32;
        if frac > 0.0 {
            p.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new((bar.width() * frac).max(8.0), 8.0)),
                CornerRadius::same(4),
                if done { theme::GOOD } else { ACCENT },
            );
        }
        let progress = match ch.measure {
            crate::challenges::Measure::Km => format!(
                "{:.0} / {:.0} {}",
                units.distance(value * 1000.0),
                units.distance(ch.target * 1000.0),
                units.distance_unit()
            ),
            m => m.progress(value, ch.target),
        };
        p.text(
            Pos2::new(inner.left(), inner.bottom()),
            Align2::LEFT_BOTTOM,
            format!("{}  ·  {progress}", ch.how),
            theme::regular(13.0),
            theme::TEXT_DIM,
        );
    }

    /// Home: the weekly goal and the month's challenge side by side. The
    /// goal's prompt goes once it is dismissed for good.
    pub(super) fn home_goal_row(&mut self, ui: &mut egui::Ui) {
        let prompt = self.store.settings.goal_history.is_empty()
            && !self.store.settings.goal_prompt_dismissed;
        let has_goal = self.weekly_goal().is_some();
        if prompt || has_goal {
            self.goal_and_challenge(ui, prompt);
        } else {
            self.challenge_card(ui, ui.available_width());
        }
    }

    /// The goal card and the challenge card: side by side, or one above the
    /// other when there is not room for the goal's text in half the width.
    /// Each card gets its own area, because the goal card puts buttons at
    /// fixed places and a button put into a row moves the row's cursor.
    fn goal_and_challenge(&mut self, ui: &mut egui::Ui, prompt: bool) {
        const H: f32 = 104.0;
        let gap = 12.0;
        let full = ui.available_width();
        let side_by_side = full >= 900.0;
        let w = if side_by_side {
            (full - gap) / 2.0
        } else {
            full
        };
        let rows = if side_by_side { 1.0 } else { 2.0 };
        let (area, _) = ui.allocate_exact_size(
            Vec2::new(full, H * rows + gap * (rows - 1.0)),
            Sense::hover(),
        );
        let first = Rect::from_min_size(area.min, Vec2::new(w, H));
        let second = if side_by_side {
            first.translate(Vec2::new(w + gap, 0.0))
        } else {
            first.translate(Vec2::new(0.0, H + gap))
        };
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(first));
        self.goal_card(&mut left, w, prompt);
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(second));
        self.challenge_card(&mut right, w);
    }

    /// Progress → Overview: the goal and its controls.
    pub(super) fn overview_goal(&mut self, ui: &mut egui::Ui) {
        self.goal_and_challenge(ui, true);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Goal").color(theme::TEXT_DIM));
            self.goal_editor(ui);
        });
    }

    /// Progress → Awards: the shelf of badges, then the months' challenges.
    pub(super) fn awards_view(&mut self, ui: &mut egui::Ui) {
        let units = self.store.settings.units;
        self.earned();
        let Some(prog) = self.xp_cache.as_ref() else {
            return;
        };
        ui.label(
            RichText::new(format!(
                "{} of {} awards  ·  {} XP from awards",
                prog.awards.len(),
                AWARDS.len(),
                crate::xp::fmt_xp(prog.award_xp)
            ))
            .color(theme::TEXT_DIM),
        );
        ui.add_space(10.0);
        let cell = Vec2::new(188.0, 168.0);
        let per_row = ((ui.available_width() + 10.0) / (cell.x + 10.0))
            .floor()
            .max(1.0) as usize;
        for row in AWARDS.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for a in row {
                    let (r, resp) = ui.allocate_exact_size(cell, Sense::hover());
                    let e = prog.earned(a.id);
                    paint_award_cell(
                        ui.painter(),
                        r,
                        a,
                        e.map(|e| e.at),
                        prog.tally.value(a.metric),
                    );
                    resp.on_hover_text(format!(
                        "{} · {} · +{} XP",
                        a.how,
                        a.tier.label(),
                        crate::xp::fmt_xp(a.xp())
                    ));
                }
            });
            ui.add_space(10.0 - ui.spacing().item_spacing.y.min(10.0));
        }
        ui.add_space(16.0);
        ui.label(
            RichText::new("Monthly challenges")
                .font(theme::semibold(18.0))
                .color(theme::TEXT),
        );
        ui.add_space(6.0);
        for m in prog.months.iter().rev().take(12) {
            let current = (m.year, m.month) == (prog.today.year(), prog.today.month());
            let (r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::hover());

            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(10), CARD);
            let when = chrono::NaiveDate::from_ymd_opt(m.year, m.month, 1)
                .map(|d| d.format("%B %Y").to_string())
                .unwrap_or_default();
            p.text(
                r.left_top() + Vec2::new(14.0, 8.0),
                Align2::LEFT_TOP,
                format!("{when}  ·  {}", m.challenge.name),
                theme::semibold(14.0),
                theme::TEXT,
            );
            let progress = match m.challenge.measure {
                crate::challenges::Measure::Km => format!(
                    "{:.0} / {:.0} {}",
                    units.distance(m.value * 1000.0),
                    units.distance(m.challenge.target * 1000.0),
                    units.distance_unit()
                ),
                k => k.progress(m.value, m.challenge.target),
            };
            p.text(
                r.left_top() + Vec2::new(14.0, 27.0),
                Align2::LEFT_TOP,
                format!("{}  ·  {progress}", m.challenge.how),
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
            let (text, colour) = if m.done {
                (
                    format!("Finished  +{} XP", crate::xp::fmt_xp(crate::challenges::XP)),
                    theme::GOOD,
                )
            } else if current {
                ("In progress".to_string(), theme::TEXT_DIM)
            } else {
                ("Not finished".to_string(), theme::TEXT_FAINT)
            };
            p.text(
                r.right_center() - Vec2::new(14.0, 0.0),
                Align2::RIGHT_CENTER,
                text,
                theme::medium(13.0),
                colour,
            );
        }
    }
}

/// One shelf cell: the badge, the name, and either the date it was earned
/// or how to earn it with the progress so far.
fn paint_award_cell(
    p: &Painter,
    r: Rect,
    a: &Award,
    earned_at: Option<chrono::DateTime<Local>>,
    have: f64,
) {
    p.rect_filled(r, CornerRadius::same(14), CARD);
    let c = Pos2::new(r.center().x, r.top() + 42.0);
    paint_badge(p, c, 28.0, a, earned_at.is_some());
    p.text(
        Pos2::new(r.center().x, r.top() + 82.0),
        Align2::CENTER_TOP,
        a.name,
        theme::semibold(14.0),
        if earned_at.is_some() {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        },
    );
    let wrap = r.width() - 24.0;
    match earned_at {
        Some(at) => {
            p.text(
                Pos2::new(r.center().x, r.top() + 104.0),
                Align2::CENTER_TOP,
                at.format("%-d %b %Y").to_string(),
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
            p.text(
                Pos2::new(r.center().x, r.top() + 124.0),
                Align2::CENTER_TOP,
                format!("{}  ·  +{} XP", a.tier.label(), crate::xp::fmt_xp(a.xp())),
                theme::medium(12.0),
                tier_colour(a.tier),
            );
        }
        None => {
            let g = p.layout(
                a.how.to_string(),
                theme::regular(12.0),
                theme::TEXT_FAINT,
                wrap,
            );
            let pos = Pos2::new(r.center().x - g.size().x / 2.0, r.top() + 102.0);
            p.galley(pos, g, theme::TEXT_FAINT);
            // Progress where it is a count, with a bar.
            if a.target > 1.0 {
                let frac = (have / a.target).clamp(0.0, 1.0) as f32;
                let bar = Rect::from_min_size(
                    Pos2::new(r.left() + 16.0, r.bottom() - 25.0),
                    Vec2::new(r.width() - 32.0, 5.0),
                );
                p.rect_filled(bar, CornerRadius::same(3), theme::WELL);
                if frac > 0.0 {
                    p.rect_filled(
                        Rect::from_min_size(bar.min, Vec2::new((bar.width() * frac).max(5.0), 5.0)),
                        CornerRadius::same(3),
                        theme::TEXT_FAINT,
                    );
                }
                p.text(
                    Pos2::new(r.center().x, r.bottom() - 7.0),
                    Align2::CENTER_BOTTOM,
                    a.metric.progress(have.min(a.target), a.target),
                    theme::medium(12.0),
                    theme::TEXT_DIM,
                );
            }
        }
    }
}
