//! The Home tab: today's workout, this week's plan and what's coming up.

use super::*;
use chrono::Timelike;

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

/// How fresh or tired the form figure says you are.
fn form_word(tsb: f32) -> &'static str {
    match tsb {
        t if t > 10.0 => "fresh",
        t if t > -10.0 => "balanced",
        t if t > -25.0 => "training hard",
        _ => "very tired",
    }
}

/// A workout's length and training load, as the lists show them.
fn meta(w: &Workout) -> String {
    let (_, tss) = w.load();
    format!(
        "{} · {:.0} TSS · {}",
        fmt_dur(w.duration()),
        tss,
        w.category.label()
    )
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
                        // the left; a big Ride button on the right.
                        ui.horizontal(|ui| {
                            let left = (ui.available_width() - 150.0).max(200.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(left, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        self.ride_setup(ui);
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
                                    if big_play_button(ui, "Ride", Vec2::new(132.0, 56.0))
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
                    ui.add_space(6.0);
                    let greeting = match Local::now().hour() {
                        5..=11 => "Good morning",
                        12..=17 => "Good afternoon",
                        _ => "Good evening",
                    };
                    ui.label(
                        RichText::new(greeting)
                            .font(theme::semibold(26.0))
                            .color(theme::TEXT),
                    );
                    ui.add_space(14.0);

                    // Today's workout, or a free ride.
                    let todays = plan
                        .iter()
                        .find(|(p, _)| p.date == today && !p.done && !p.skipped)
                        .or_else(|| plan.iter().find(|(p, _)| p.date == today));
                    self.today_card(ui, todays, today);
                    ui.add_space(22.0);

                    // This week.
                    let week: Vec<&(PlannedWorkout, Workout)> = plan
                        .iter()
                        .filter(|(p, _)| (monday..=sunday).contains(&p.date))
                        .collect();
                    let planned_secs: f32 = week.iter().map(|(_, w)| w.duration()).sum();
                    // (An empty sum of floats is -0: kept at 0 so it never shows as "-0".)
                    let planned_tss: f32 =
                        week.iter().map(|(_, w)| w.load().1).sum::<f32>().max(0.0);
                    let done = crate::progress::totals_between(&self.store.history, monday, today);
                    let (_, _, tsb) =
                        crate::progress::fitness(&self.store.history, today, 120).today();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("This week")
                                .font(theme::semibold(18.0))
                                .color(theme::TEXT),
                        );
                        // Nothing planned or ridden this week: nothing to sum up.
                        let anything = !week.is_empty() || done.rides > 0;
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !anything {
                                return;
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} of {} · {:.0} of {:.0} TSS · Form {:+.0}, {}",
                                    fmt_hours(done.secs),
                                    fmt_hours(planned_secs),
                                    done.tss,
                                    planned_tss,
                                    tsb,
                                    form_word(tsb)
                                ))
                                .color(theme::TEXT_DIM),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    if week.is_empty() {
                        ui.label(
                            RichText::new(
                                "No workouts planned this week. Plan one, or let VeloForge \
                                 build a plan in Calendar & Plan.",
                            )
                            .color(theme::TEXT_DIM),
                        );
                    }
                    for (p, w) in week {
                        let status = Status::of(p, today);
                        if self.week_row(ui, p.date, w, status).clicked() {
                            self.sel_day = p.date;
                            self.month = plan::first_of_month(p.date);
                            self.tab = Tab::Plan;
                        }
                    }
                });
        });
    }

    /// Open the ride, starting it straight away when a trainer is ready to
    /// ride (otherwise the Ride tab says what is missing).
    fn go_ride(&mut self) {
        self.tab = Tab::Ride;
        if self.ride.state == ride::State::Ready
            && self.can_start()
            && self.trainer_link().is_some()
        {
            self.ride.start();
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

    /// The card at the top: today's workout with its profile and a start
    /// button, or a free ride when nothing is planned.
    fn today_card(
        &mut self,
        ui: &mut egui::Ui,
        todays: Option<&(PlannedWorkout, Workout)>,
        today: NaiveDate,
    ) {
        let ftp = self.store.settings.ftp;
        let route = self.routes[self.route_idx].name.clone();
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(12)
            .inner_margin(18)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (caption, title, line, done) = match todays {
                    Some((p, w)) => {
                        let (ifac, tss) = w.load();
                        (
                            if p.done {
                                "Done today"
                            } else {
                                "Planned for today"
                            },
                            w.name.clone(),
                            format!(
                                "{} · {:.0} TSS · IF {:.2} · on {}",
                                fmt_dur(w.duration()),
                                tss,
                                ifac,
                                route
                            ),
                            p.done,
                        )
                    }
                    None => (
                        "Nothing planned today",
                        "Free ride".to_string(),
                        format!("Ride {route} at your own pace"),
                        false,
                    ),
                };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(caption)
                                .font(theme::medium(12.5))
                                .color(if done { theme::GOOD } else { theme::TEXT_FAINT }),
                        );
                        ui.label(
                            RichText::new(title)
                                .font(theme::semibold(22.0))
                                .color(theme::TEXT),
                        );
                        ui.label(RichText::new(line).color(theme::TEXT_DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if todays.is_some() && !done {
                            "Start workout"
                        } else {
                            "Ride"
                        };
                        if icon_button(ui, Icon::Play, label, Some(Color32::from_rgb(36, 150, 84)))
                            .clicked()
                        {
                            match todays {
                                Some((p, w)) if !done => {
                                    self.load_ride(Some(w.id.clone()), Some(p.date));
                                }
                                _ => self.load_ride(None, None),
                            }
                            self.go_ride();
                        }
                    });
                });
                if let Some((_, w)) = todays {
                    ui.add_space(12.0);
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 74.0), Sense::hover());
                    charts::workout_profile(
                        ui.painter(),
                        r,
                        &w.segments(),
                        ftp,
                        1.0,
                        None,
                        &[],
                        Some(theme::WELL),
                    );
                }
                let _ = today;
            });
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
                    format!("{} · {:.0} TSS", fmt_dur(w.duration()), tss),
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

    /// A row of "This week": the day, a small profile of the workout, its
    /// name and details, and where it stands.
    fn week_row(
        &self,
        ui: &mut egui::Ui,
        date: NaiveDate,
        w: &Workout,
        status: Status,
    ) -> egui::Response {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if status == Status::Today {
                p.rect_filled(rect, CornerRadius::same(10), theme::CARD_HI);
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(10), Color32::from_white_alpha(9));
            }
            p.text(
                Pos2::new(rect.left() + 14.0, rect.center().y),
                Align2::LEFT_CENTER,
                date.format("%a %-d").to_string(),
                theme::medium(13.5),
                theme::TEXT_DIM,
            );
            let thumb = Rect::from_min_size(
                Pos2::new(rect.left() + 78.0, rect.center().y - 18.0),
                Vec2::new(64.0, 36.0),
            );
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
            let x = thumb.right() + 14.0;
            p.text(
                Pos2::new(x, rect.center().y - 9.0),
                Align2::LEFT_CENTER,
                &w.name,
                theme::medium(14.5),
                theme::TEXT,
            );
            p.text(
                Pos2::new(x, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                meta(w),
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
            let (word, colour) = status.label();
            p.text(
                Pos2::new(rect.right() - 16.0, rect.center().y),
                Align2::RIGHT_CENTER,
                word,
                theme::medium(13.0),
                colour,
            );
        }
        resp
    }
}

/// A small calendar leaf: the day of the week over the day of the month.
fn day_badge(p: &egui::Painter, left_mid: Pos2, date: NaiveDate) {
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
fn one_line(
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
