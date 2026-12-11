//! The Home tab: today's workout, this week's plan and what's coming up.

use super::*;

/// Where a planned workout stands.
#[derive(Clone, Copy, PartialEq)]
enum Status {
    Done,
    Skipped,
    Missed,
    Today,
    Planned,
}

impl Status {
    fn of(p: &PlannedWorkout, today: NaiveDate) -> Status {
        if p.done {
            Status::Done
        } else if p.skipped {
            Status::Skipped
        } else if p.date < today {
            Status::Missed
        } else if p.date == today {
            Status::Today
        } else {
            Status::Planned
        }
    }

    fn label(self) -> (&'static str, Color32) {
        match self {
            Status::Done => ("Done", theme::GOOD),
            Status::Skipped => ("Skipped", theme::TEXT_FAINT),
            Status::Missed => ("Missed", theme::BAD),
            Status::Today => ("Today", ACCENT),
            Status::Planned => ("Planned", theme::TEXT_FAINT),
        }
    }
}

/// The width the Home setup bar's choices need in one row with the kind
/// of ride as segments; narrower, the kind of ride is a menu.
const WIDE_SETUP: f32 = 960.0;

/// How fresh or tired the form figure says you are.
fn form_word(tsb: f32) -> &'static str {
    match tsb {
        t if t > 10.0 => "fresh",
        t if t > -10.0 => "balanced",
        t if t > -25.0 => "training hard",
        _ => "very tired",
    }
}

impl App {
    pub(super) fn home_tab(&mut self, ui: &mut egui::Ui) {
        let today = Local::now().date_naive();
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let sunday = monday + Duration::days(6);

        // The plan, with each entry's workout.
        let mut plan: Vec<(PlannedWorkout, Workout)> = self
            .store
            .plan
            .iter()
            .filter_map(|p| self.find_workout(&p.workout_id).map(|w| (p.clone(), w)))
            .collect();
        plan.sort_by_key(|(p, _)| p.date);

        egui::Panel::left("home-coming")
            .exact_size(270.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Coming up")
                        .font(theme::semibold(15.0))
                        .color(theme::TEXT),
                );
                ui.add_space(8.0);
                let coming: Vec<&(PlannedWorkout, Workout)> = plan
                    .iter()
                    .filter(|(p, _)| p.date > today && !p.done && !p.skipped)
                    .take(6)
                    .collect();
                if coming.is_empty() {
                    ui.label(RichText::new("Nothing planned yet.").color(theme::TEXT_DIM));
                }
                for (p, w) in coming {
                    if self.coming_row(ui, p.date, w).clicked() {
                        self.sel_day = p.date;
                        self.month = plan::first_of_month(p.date);
                        self.tab = Tab::Plan;
                    }
                }
                ui.add_space(12.0);
                if ui.button("+  Plan a workout").clicked() {
                    self.sel_day = today;
                    self.month = plan::first_of_month(today);
                    self.tab = Tab::Plan;
                }
            });

        // Setting up the ride, along the bottom: what kind of ride, the
        // workout, the route and who to ride with, and a start button.
        egui::Panel::bottom("home-setup")
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(CARD)
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if self.ride_active() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("A ride is under way.").color(theme::TEXT_DIM),
                                );
                                if ui.button("Back to the ride").clicked() {
                                    self.tab = Tab::Ride;
                                }
                            });
                            return;
                        }
                        // The choices and a line saying what is set up on
                        // the left; the Ride button on the right starts it.
                        // On a narrow window the kind of ride is a menu
                        // rather than a row of segments.
                        ui.horizontal(|ui| {
                            let left = (ui.available_width() - 140.0).max(200.0);
                            let compact = left < WIDE_SETUP;
                            ui.allocate_ui_with_layout(
                                Vec2::new(left, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        self.ride_setup(ui, compact);
                                    });
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(self.setup_summary()).color(theme::TEXT_DIM),
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if big_play_button(ui, "Ride", Vec2::new(124.0, 46.0))
                                        .on_hover_text("Open the ride and start it")
                                        .clicked()
                                    {
                                        self.go_ride();
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Clear of the scroll bar floating over the right edge.
                    ui.set_max_width(ui.available_width() - 14.0);
                    ui.add_space(4.0);
                    // Today's workout, or a free ride, on a postcard of the
                    // route.
                    let todays = plan
                        .iter()
                        .find(|(p, _)| p.date == today && !p.done && !p.skipped)
                        .or_else(|| plan.iter().find(|(p, _)| p.date == today));
                    self.home_entry(ui, todays);
                    ui.add_space(16.0);

                    // The week in figures.
                    let week: Vec<&(PlannedWorkout, Workout)> = plan
                        .iter()
                        .filter(|(p, _)| (monday..=sunday).contains(&p.date))
                        .collect();
                    self.week_tiles(ui, &week, monday, today);
                    self.home_goal_row(ui);
                    ui.add_space(26.0);

                    // The week day by day.
                    section_heading(ui, "This week", None);
                    if let Some(day) = self.week_strip(ui, &week, monday, today) {
                        self.sel_day = day;
                        self.month = plan::first_of_month(day);
                        self.tab = Tab::Plan;
                    }
                    if week.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "No workouts planned this week. Plan one, or let PedalMate \
                                 build a plan in Calendar & Plan.",
                            )
                            .color(theme::TEXT_FAINT),
                        );
                    }
                    ui.add_space(26.0);

                    // The last few rides.
                    if section_heading(ui, "Recent rides", Some("All rides")) {
                        self.tab = Tab::History;
                    }
                    self.recent_rides(ui);
                    ui.add_space(12.0);
                });
        });
    }

    /// Open the ride, starting it straight away when a trainer is ready to
    /// ride and there is no choice to make first (see `hold_in_ready`);
    /// otherwise the Ride tab says what is missing or offers the choice.
    pub(super) fn go_ride(&mut self) {
        self.tab = Tab::Ride;
        if self.ride.state == ride::State::Ready
            && self.can_start()
            && self.trainer_link().is_some()
            && !self.hold_for_choice()
        {
            self.start_ride();
        }
    }

    /// The ride as set up, in a line: its kind and route.
    fn setup_summary(&self) -> String {
        let what = match self.ride.mode {
            Mode::Workout => self
                .ride
                .workout
                .as_ref()
                .map_or("Workout".to_string(), |w| w.name.clone()),
            Mode::Route => "Free ride: the trainer follows the road".to_string(),
            Mode::Slope => "Slope: a gradient you choose".to_string(),
            Mode::HeartRate => "Heart rate ride: the trainer holds your heart rate".to_string(),
        };
        let units = self.store.settings.units;
        format!(
            "{what} · {}",
            units.route_name(&self.routes[self.route_idx].name)
        )
    }

    /// A row of the "Coming up" list: a date badge, the workout's name and
    /// its length and load.
    fn coming_row(&self, ui: &mut egui::Ui, date: NaiveDate, w: &Workout) -> egui::Response {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(9));
            }
            day_badge(p, Pos2::new(rect.left() + 6.0, rect.center().y), date);
            let x = rect.left() + 54.0;
            let room = rect.right() - x - 6.0;
            let (_, tss) = w.load();
            for (text, font, colour, dy) in [
                (w.name.clone(), theme::medium(14.0), theme::TEXT, -9.0),
                (
                    format!("{} · {:.0} TSS", text::duration(w.duration()), tss),
                    theme::regular(12.5),
                    theme::TEXT_DIM,
                    9.0,
                ),
            ] {
                let g = one_line(p, text, font, colour, room);
                p.galley(
                    Pos2::new(x, rect.center().y + dy - g.size().y / 2.0),
                    g,
                    colour,
                );
            }
        }
        resp
    }

    /// The week in four tiles: time and training load against the plan,
    /// distance, and form.
    fn week_tiles(
        &self,
        ui: &mut egui::Ui,
        week: &[&(PlannedWorkout, Workout)],
        monday: NaiveDate,
        today: NaiveDate,
    ) {
        let planned_secs: f32 = week.iter().map(|(_, w)| w.duration()).sum();
        // (An empty sum of floats is -0: kept at 0 so it never shows as "-0".)
        let planned_tss: f32 = week.iter().map(|(_, w)| w.load().1).sum::<f32>().max(0.0);
        let done = crate::progress::totals_between(&self.store.history, monday, today);
        let (fitness, fatigue, form) =
            crate::progress::fitness(&self.store.history, today, 120).today();
        let units = self.store.settings.units;
        let rides = match done.rides {
            0 => "No rides yet".to_string(),
            1 => "1 ride".to_string(),
            n => format!("{n} rides"),
        };
        let share = |a: f32, b: f32| (b > 0.0).then(|| (a / b).clamp(0.0, 1.0));
        let form_colour = match form {
            t if t > 10.0 => theme::GOOD,
            t if t > -10.0 => Color32::from_rgb(96, 166, 245),
            t if t > -25.0 => theme::WARN,
            _ => theme::BAD,
        };
        let tiles = [
            Tile {
                label: "Time this week",
                value: text::total(done.secs),
                sub: if planned_secs > 0.0 {
                    format!("of {} planned", text::total(planned_secs))
                } else {
                    rides.clone()
                },
                bar: share(done.secs, planned_secs),
                accent: theme::measure::TIME,
                value_colour: theme::measure::TIME,
            },
            Tile {
                label: "Training load",
                value: format!("{:.0} TSS", done.tss),
                sub: if planned_tss > 0.0 {
                    format!("of {planned_tss:.0} planned")
                } else {
                    "this week".to_string()
                },
                bar: share(done.tss, planned_tss),
                accent: theme::measure::LOAD,
                value_colour: theme::measure::LOAD,
            },
            Tile {
                label: "Distance",
                value: units.fmt_distance(done.km * 1000.0, 1),
                sub: rides,
                bar: None,
                accent: theme::measure::DISTANCE,
                value_colour: theme::measure::DISTANCE,
            },
            // Before any ride there is no form to speak of, and "+0,
            // balanced" would read like advice.
            if self.store.history.is_empty() {
                Tile {
                    label: "Form",
                    value: "–".to_string(),
                    sub: "after your first rides".to_string(),
                    bar: None,
                    accent: theme::TEXT_FAINT,
                    value_colour: theme::TEXT_FAINT,
                }
            } else {
                Tile {
                    label: "Form",
                    value: text::signed(form, 0),
                    sub: format!(
                        "{}  ·  fitness {fitness:.0}, fatigue {fatigue:.0}",
                        form_word(form)
                    ),
                    bar: None,
                    accent: form_colour,
                    value_colour: form_colour,
                }
            },
        ];
        let gap = 12.0;
        let per_row = if ui.available_width() < 720.0 { 2 } else { 4 };
        let w = (ui.available_width() - gap * (per_row - 1) as f32) / per_row as f32;
        for row in tiles.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for t in row {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 104.0), Sense::hover());
                    t.paint(ui.painter(), r);
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    }

    /// Monday to Sunday side by side: each day's workout with its profile
    /// and where it stands, a ride ridden without one, or a rest. Gives the
    /// day clicked.
    fn week_strip(
        &self,
        ui: &mut egui::Ui,
        week: &[&(PlannedWorkout, Workout)],
        monday: NaiveDate,
        today: NaiveDate,
    ) -> Option<NaiveDate> {
        let gap = 10.0;
        let w = (ui.available_width() - gap * 6.0) / 7.0;
        let mut clicked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in 0..7 {
                let day = monday + Duration::days(i);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 138.0), Sense::click());
                if resp.clicked() {
                    clicked = Some(day);
                }
                let p = ui.painter();
                let is_today = day == today;
                let fill = if is_today || resp.hovered() {
                    theme::CARD_HI
                } else {
                    CARD
                };
                p.rect_filled(r, CornerRadius::same(12), fill);
                if is_today {
                    p.rect_stroke(
                        r,
                        CornerRadius::same(12),
                        Stroke::new(1.5, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
                let inner = r.shrink2(Vec2::new(12.0, 12.0));
                p.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    day.format("%a").to_string().to_uppercase(),
                    theme::semibold(11.0),
                    if is_today { ACCENT } else { theme::TEXT_FAINT },
                );
                p.text(
                    inner.right_top() + Vec2::new(0.0, -3.0),
                    Align2::RIGHT_TOP,
                    day.day().to_string(),
                    theme::semibold(18.0),
                    if is_today {
                        theme::TEXT
                    } else {
                        theme::TEXT_DIM
                    },
                );
                let planned: Vec<&&(PlannedWorkout, Workout)> =
                    week.iter().filter(|(p, _)| p.date == day).collect();
                let ridden: Vec<&crate::ride::Summary> = self
                    .store
                    .history
                    .iter()
                    .filter(|h| h.start.date_naive() == day)
                    .collect();
                let thumb = Rect::from_min_size(
                    inner.left_top() + Vec2::new(0.0, 30.0),
                    Vec2::new(inner.width(), 34.0),
                );
                if let Some((pw, w)) = planned.first().map(|x| (&x.0, &x.1)) {
                    charts::workout_profile(
                        p,
                        thumb,
                        &w.segments(),
                        self.store.settings.ftp,
                        1.0,
                        None,
                        &[],
                        Some(theme::WELL),
                    );
                    let name = if planned.len() > 1 {
                        format!("{} +{}", w.name, planned.len() - 1)
                    } else {
                        w.name.clone()
                    };
                    let g = one_line(p, name, theme::medium(13.0), theme::TEXT, inner.width());
                    p.galley(
                        Pos2::new(inner.left(), thumb.bottom() + 8.0),
                        g,
                        theme::TEXT,
                    );
                    let (word, colour) = Status::of(pw, today).label();
                    p.circle_filled(
                        Pos2::new(inner.left() + 4.0, inner.bottom() - 7.0),
                        3.5,
                        colour,
                    );
                    p.text(
                        Pos2::new(inner.left() + 13.0, inner.bottom() - 7.0),
                        Align2::LEFT_CENTER,
                        word,
                        theme::medium(12.0),
                        colour,
                    );
                } else if let Some(h) = ridden.first() {
                    let secs: f32 = ridden.iter().map(|h| h.secs).sum();
                    let g = one_line(
                        p,
                        h.name.clone(),
                        theme::medium(13.0),
                        theme::TEXT,
                        inner.width(),
                    );
                    p.galley(Pos2::new(inner.left(), thumb.top() + 6.0), g, theme::TEXT);
                    p.text(
                        Pos2::new(inner.left(), thumb.top() + 28.0),
                        Align2::LEFT_TOP,
                        text::total(secs),
                        theme::regular(12.5),
                        theme::TEXT_DIM,
                    );
                    p.circle_filled(
                        Pos2::new(inner.left() + 4.0, inner.bottom() - 7.0),
                        3.5,
                        theme::GOOD,
                    );
                    p.text(
                        Pos2::new(inner.left() + 13.0, inner.bottom() - 7.0),
                        Align2::LEFT_CENTER,
                        "Ridden",
                        theme::medium(12.0),
                        theme::GOOD,
                    );
                } else {
                    p.text(
                        Pos2::new(inner.center().x, thumb.center().y + 14.0),
                        Align2::CENTER_CENTER,
                        "Rest",
                        theme::medium(13.0),
                        theme::TEXT_FAINT,
                    );
                }
            }
        });
        clicked
    }

    /// The last few rides, newest first.
    fn recent_rides(&mut self, ui: &mut egui::Ui) {
        let units = self.store.settings.units;
        let mut rides: Vec<&crate::ride::Summary> = self.store.history.iter().collect();
        rides.sort_by_key(|h| std::cmp::Reverse(h.start));
        if rides.is_empty() {
            ui.label(
                RichText::new("Your rides will show here once you have ridden.")
                    .color(theme::TEXT_FAINT),
            );
            return;
        }
        let mut open = false;
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(14)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, h) in rides.iter().take(4).enumerate() {
                    if i > 0 {
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().hline(
                            r.x_range().shrink(10.0),
                            r.center().y,
                            Stroke::new(1.0, Color32::from_white_alpha(10)),
                        );
                    }
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::click());
                    open |= resp.clicked();
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(7));
                    }
                    day_badge(
                        p,
                        Pos2::new(rect.left() + 8.0, rect.center().y),
                        h.start.date_naive(),
                    );
                    let x = rect.left() + 60.0;
                    use theme::measure as m;
                    let coloured = [
                        (units.fmt_distance(h.distance_m, 1), m::DISTANCE),
                        (text::total(h.secs), m::TIME),
                        (format!("{:.0} W", h.avg_power), m::POWER),
                        (format!("{:.0} TSS", h.tss), m::LOAD),
                    ];
                    let figures = coloured.clone().map(|(f, _)| f);
                    // The figures in columns on the right where there is room.
                    let col = 92.0;
                    let cols = if rect.width() > 640.0 {
                        figures.len()
                    } else {
                        0
                    };
                    let room = rect.right() - x - 16.0 - col * cols as f32;
                    let g = one_line(p, h.name.clone(), theme::medium(14.5), theme::TEXT, room);
                    p.galley(
                        Pos2::new(x, rect.center().y - 9.0 - g.size().y / 2.0),
                        g,
                        theme::TEXT,
                    );
                    let when = text::short_date_time(h.start.naive_local());
                    let sub = if cols == 0 {
                        format!("{when}  ·  {}", figures.join(" · "))
                    } else {
                        when
                    };
                    let g = one_line(p, sub, theme::regular(12.5), theme::TEXT_DIM, room);
                    p.galley(
                        Pos2::new(x, rect.center().y + 9.0 - g.size().y / 2.0),
                        g,
                        theme::TEXT_DIM,
                    );
                    for (k, (f, colour)) in coloured.iter().take(cols).enumerate() {
                        p.text(
                            Pos2::new(
                                rect.right() - 16.0 - col * (cols - 1 - k) as f32,
                                rect.center().y,
                            ),
                            Align2::RIGHT_CENTER,
                            f,
                            theme::medium(14.0),
                            *colour,
                        );
                    }
                }
            });
        if open {
            self.tab = Tab::History;
        }
    }
}

/// A small calendar leaf: the day of the week over the day of the month.
pub(super) fn day_badge(p: &egui::Painter, left_mid: Pos2, date: NaiveDate) {
    let r = Rect::from_min_size(
        Pos2::new(left_mid.x, left_mid.y - 19.0),
        Vec2::new(38.0, 38.0),
    );
    p.rect_filled(r, CornerRadius::same(8), theme::CARD_HI);
    p.text(
        Pos2::new(r.center().x, r.top() + 10.0),
        Align2::CENTER_CENTER,
        date.format("%a").to_string().to_uppercase(),
        theme::medium(9.5),
        theme::TEXT_FAINT,
    );
    p.text(
        Pos2::new(r.center().x, r.bottom() - 13.0),
        Align2::CENTER_CENTER,
        date.day().to_string(),
        theme::semibold(15.0),
        theme::TEXT,
    );
}

/// `text` on one line at most `width` wide, ending in "…" if it is longer.
pub(super) fn one_line(
    p: &egui::Painter,
    text: String,
    font: FontId,
    colour: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

/// One of the week's tiles: a label with a dot of its colour, a big
/// figure, a line under it and perhaps a bar of how much is done.
pub(super) struct Tile {
    pub(super) label: &'static str,
    pub(super) value: String,
    pub(super) sub: String,
    pub(super) bar: Option<f32>,
    pub(super) accent: Color32,
    pub(super) value_colour: Color32,
}

impl Tile {
    pub(super) fn paint(&self, p: &egui::Painter, r: Rect) {
        p.rect_filled(r, CornerRadius::same(14), CARD);
        let inner = r.shrink2(Vec2::new(16.0, 14.0));
        p.circle_filled(
            Pos2::new(inner.left() + 4.0, inner.top() + 8.0),
            4.0,
            self.accent,
        );
        p.text(
            Pos2::new(inner.left() + 15.0, inner.top() + 8.0),
            Align2::LEFT_CENTER,
            self.label,
            theme::medium(12.5),
            theme::TEXT_DIM,
        );
        let g = one_line(
            p,
            self.value.clone(),
            theme::semibold(26.0),
            self.value_colour,
            inner.width(),
        );
        p.galley(
            Pos2::new(inner.left(), inner.top() + 22.0),
            g,
            self.value_colour,
        );
        let sub_y = if self.bar.is_some() {
            inner.bottom() - 16.0
        } else {
            inner.bottom() - 7.0
        };
        let g = one_line(
            p,
            self.sub.clone(),
            theme::regular(12.5),
            theme::TEXT_FAINT,
            inner.width(),
        );
        p.galley(
            Pos2::new(inner.left(), sub_y - g.size().y / 2.0),
            g,
            theme::TEXT_FAINT,
        );
        if let Some(f) = self.bar {
            let track = Rect::from_min_size(
                Pos2::new(inner.left(), inner.bottom() - 4.0),
                Vec2::new(inner.width(), 5.0),
            );
            p.rect_filled(track, CornerRadius::same(3), theme::WELL);
            if f > 0.0 {
                let mut done = track;
                done.set_width((track.width() * f).max(5.0));
                p.rect_filled(done, CornerRadius::same(3), self.accent);
            }
        }
    }
}

/// A section's heading, with a link on the right if `link` is given.
/// Whether the link was clicked.
fn section_heading(ui: &mut egui::Ui, title: &str, link: Option<&str>) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(theme::semibold(18.0))
                .color(theme::TEXT),
        );
        if let Some(link) = link {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = ui
                    .add(
                        egui::Label::new(
                            RichText::new(format!("{link}  ›")).color(theme::TEXT_DIM),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
            });
        }
    });
    ui.add_space(8.0);
    clicked
}
