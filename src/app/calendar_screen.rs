//! The Calendar & Plan tab.

use super::*;

impl App {
    pub(super) fn plan_tab(&mut self, ui: &mut egui::Ui) {
        let lib = self.library();
        let by_id = |id: &str| lib.iter().find(|w| w.id == id);
        egui::Panel::left("plan-gen")
            .exact_size(312.0)
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 0,
                right: 14,
                top: 4,
                bottom: 0,
            }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Clear of the panel's edge and the scroll bar.
                        ui.set_max_width(ui.available_width() - 12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Make a plan")
                                    .font(theme::semibold(18.0))
                                    .color(theme::TEXT),
                            );
                            help_tip(
                                ui,
                                "VeloForge puts a plan for your goal in the calendar: \
                                 workouts on the days you ride, building week by week, \
                                 with an easier week now and then.",
                            );
                        });
                        ui.add_space(8.0);
                        side_card(ui, "Goal", |ui| {
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("plan-goal")
                                    .width(200.0)
                                    .truncate()
                                    .selected_text(self.plan_cfg.goal.label())
                                    .show_ui(ui, |ui| {
                                        for g in Goal::ALL {
                                            ui.selectable_value(
                                                &mut self.plan_cfg.goal,
                                                g,
                                                g.label(),
                                            );
                                        }
                                    });
                                help_tip(ui, self.plan_cfg.goal.description());
                            });
                        });
                        side_card(ui, "When", |ui| {
                            date_picker(ui, &mut self.plan_cfg.start);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Slider::new(&mut self.plan_cfg.weeks, 2..=16)
                                        .show_value(false),
                                );
                                fixed_value(ui, 70.0, format!("{} weeks", self.plan_cfg.weeks));
                            });
                        });
                        side_card(ui, "Days you ride", |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (d, on) in self.plan_cfg.days.iter_mut().enumerate() {
                                    ui.toggle_value(on, plan::weekday_label(d));
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Long ride on").color(theme::TEXT_DIM));
                                egui::ComboBox::from_id_salt("plan-long")
                                    .width(90.0)
                                    .truncate()
                                    .selected_text(plan::weekday_label(self.plan_cfg.long_day))
                                    .show_ui(ui, |ui| {
                                        for d in 0..7 {
                                            ui.selectable_value(
                                                &mut self.plan_cfg.long_day,
                                                d,
                                                plan::weekday_label(d),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.checkbox(&mut self.replace_plan, "Replace what is planned")
                            .on_hover_text(
                                "Workouts planned (and not done) from the start date are \
                                 removed first",
                            );
                        ui.add_space(8.0);
                        let preview = plan::generate(&self.plan_cfg);
                        let hours: f32 = preview
                            .iter()
                            .filter_map(|p| by_id(&p.workout_id))
                            .map(|w| w.duration())
                            .sum::<f32>()
                            / 3600.0;
                        let weeks = self.plan_cfg.weeks.max(1) as f32;
                        ui.label(
                            RichText::new(format!(
                                "{} workouts · about {:.1} h a week",
                                preview.len(),
                                hours / weeks
                            ))
                            .color(theme::TEXT_DIM),
                        );
                        ui.add_space(4.0);
                        if ui
                            .add_enabled(
                                !preview.is_empty(),
                                egui::Button::new(
                                    RichText::new("Put it in the calendar")
                                        .font(theme::semibold(14.0))
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT)
                                .min_size(Vec2::new(ui.available_width(), 36.0)),
                            )
                            .clicked()
                        {
                            if self.replace_plan {
                                let start = self.plan_cfg.start;
                                self.store.plan.retain(|p| p.done || p.date < start);
                            }
                            let n = preview.len();
                            self.store.plan.extend(preview);
                            self.store.plan.sort_by_key(|p| p.date);
                            self.month = plan::first_of_month(self.plan_cfg.start);
                            self.mark_dirty();
                            self.notify(format!("Added {n} workouts to your calendar"));
                        }
                        if self.icu_creds.is_set() {
                            ui.add_space(14.0);
                            side_card(ui, "intervals.icu", |ui| {
                                ui.horizontal(|ui| {
                                    if self.icu_busy {
                                        ui.spinner();
                                    } else if ui.button("Sync now").clicked() {
                                        self.icu_sync();
                                    }
                                });
                                if let Some(n) = &self.icu_note {
                                    ui.label(RichText::new(n).small().color(theme::TEXT_DIM));
                                }
                            });
                        }
                    });
            });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            self.missed_banner(ui);
            self.tired_banner(ui, false);
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Left, "", None)
                    .on_hover_text("Previous month")
                    .clicked()
                {
                    self.month = plan::add_months(self.month, -1);
                }
                fixed_value(
                    ui,
                    170.0,
                    RichText::new(self.month.format("%B %Y").to_string()).heading(),
                );
                if icon_button(ui, Icon::Right, "", None)
                    .on_hover_text("Next month")
                    .clicked()
                {
                    self.month = plan::add_months(self.month, 1);
                }
                if ui.button("Today").clicked() {
                    self.month = plan::first_of_month(Local::now().date_naive());
                    self.sel_day = Local::now().date_naive();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    ui.menu_button(RichText::new("⋯").size(16.0), |ui| {
                        let today = Local::now().date_naive();
                        let n = self
                            .store
                            .plan
                            .iter()
                            .filter(|p| !p.done && p.date >= today)
                            .count();
                        if ui
                            .add_enabled(
                                n > 0,
                                egui::Button::new(
                                    RichText::new("Clear the plan from today…").color(theme::BAD),
                                ),
                            )
                            .clicked()
                        {
                            self.modal = Some(Modal::ConfirmClearPlan(n));
                            ui.close();
                        }
                    });
                });
            });
            let today = Local::now().date_naive();
            // The day's card fits the busiest day on show (a row for each
            // workout planned or ride ridden, up to four), so it stays the
            // same size as you click from day to day.
            let shown_from = plan::month_grid_start(self.month);
            let busiest = (0..42)
                .map(|d| {
                    let day = shown_from + Duration::days(d);
                    self.store.plan.iter().filter(|p| p.date == day).count()
                        + self
                            .store
                            .history
                            .iter()
                            .filter(|h| h.start.date_naive() == day)
                            .count()
                })
                .max()
                .unwrap_or(0)
                .clamp(1, 4);
            let detail_h = 92.0 + 30.0 * busiest as f32;
            let avail = ui.available_rect_before_wrap();
            let grid = Rect::from_min_max(
                avail.min,
                Pos2::new(avail.max.x - 70.0, avail.max.y - detail_h),
            );
            let cols = 7.0;
            let head = 22.0;
            let cw = grid.width() / cols;
            let ch = (grid.height() - head) / 6.0;
            let painter = ui.painter().clone();
            for d in 0..7 {
                painter.text(
                    Pos2::new(grid.left() + cw * (d as f32 + 0.5), grid.top() + 10.0),
                    Align2::CENTER_CENTER,
                    plan::weekday_label(d),
                    theme::medium(12.5),
                    theme::TEXT_FAINT,
                );
            }
            painter.text(
                Pos2::new(grid.right() + 37.0, grid.top() + 10.0),
                Align2::CENTER_CENTER,
                "Week",
                theme::medium(12.5),
                theme::TEXT_FAINT,
            );
            let start = plan::month_grid_start(self.month);
            let mut clicked_day = None;
            for row in 0..6 {
                let mut week_tss = 0.0;
                for col in 0..7 {
                    let date = start + Duration::days(row * 7 + col);
                    let r = Rect::from_min_size(
                        Pos2::new(
                            grid.left() + cw * col as f32,
                            grid.top() + head + ch * row as f32,
                        ),
                        Vec2::new(cw, ch),
                    )
                    .shrink(2.0);
                    let resp = ui.interact(r, ui.scope_id().with(("cal", date)), Sense::click());
                    if resp.clicked() {
                        clicked_day = Some(date);
                    }
                    let in_month = date.month() == self.month.month();
                    let mut fill = if in_month {
                        CARD
                    } else {
                        Color32::from_rgb(24, 26, 32)
                    };
                    if resp.hovered() {
                        fill = fill.gamma_multiply(1.3);
                    }
                    painter.rect_filled(r, CornerRadius::same(6), fill);
                    if date == self.sel_day {
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(6),
                            Stroke::new(2.0, Color32::from_rgb(240, 130, 60)),
                            egui::StrokeKind::Inside,
                        );
                    } else if date == today {
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(6),
                            Stroke::new(1.5, Color32::from_rgb(90, 160, 240)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    painter.text(
                        r.left_top() + Vec2::new(6.0, 4.0),
                        Align2::LEFT_TOP,
                        date.day().to_string(),
                        FontId::proportional(12.0),
                        if in_month {
                            Color32::from_gray(220)
                        } else {
                            Color32::from_gray(110)
                        },
                    );
                    let mut yy = r.top() + 22.0;
                    // Names cut short to fit, shown whole on hover.
                    let mut cut: Vec<(Rect, String)> = Vec::new();
                    for p in self.store.plan.iter().filter(|p| p.date == date) {
                        let Some(w) = by_id(&p.workout_id) else {
                            continue;
                        };
                        week_tss += w.load().1;
                        if yy + 16.0 > r.bottom() {
                            break;
                        }
                        let pill = Rect::from_min_size(
                            Pos2::new(r.left() + 4.0, yy),
                            Vec2::new(r.width() - 8.0, 16.0),
                        );
                        let c = charts::category_color(w.category);
                        let missed = !p.done && !p.skipped && p.date < today;
                        let fill = if p.skipped {
                            Color32::from_gray(70)
                        } else if p.done {
                            c.gamma_multiply(0.45)
                        } else if missed {
                            c.gamma_multiply(0.35)
                        } else {
                            c.gamma_multiply(0.85)
                        };
                        painter.rect_filled(pill, CornerRadius::same(4), fill);
                        if missed {
                            painter.rect_stroke(
                                pill,
                                CornerRadius::same(4),
                                Stroke::new(1.5, Color32::from_rgb(235, 100, 80)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let mut tx = pill.left() + 4.0;
                        if p.done {
                            paint_icon(
                                &painter,
                                Rect::from_min_size(
                                    Pos2::new(tx, pill.top() + 3.0),
                                    Vec2::splat(10.0),
                                ),
                                Icon::Check,
                                Color32::BLACK,
                            );
                            tx += 13.0;
                        }
                        pill_text(&painter, pill, tx, w.name.clone(), Color32::BLACK, &mut cut);
                        yy += 18.0;
                    }
                    for h in self
                        .store
                        .history
                        .iter()
                        .filter(|h| h.start.date_naive() == date && h.workout_id.is_none())
                    {
                        if yy + 16.0 > r.bottom() {
                            break;
                        }
                        let pill = Rect::from_min_size(
                            Pos2::new(r.left() + 4.0, yy),
                            Vec2::new(r.width() - 8.0, 16.0),
                        );
                        painter.rect_filled(pill, CornerRadius::same(4), Color32::from_gray(80));
                        // Grey says it was ridden; the name and how far.
                        pill_text(
                            &painter,
                            pill,
                            pill.left() + 4.0,
                            format!(
                                "{} · {}",
                                h.name,
                                self.store.settings.units.fmt_distance(h.distance_m, 0)
                            ),
                            Color32::WHITE,
                            &mut cut,
                        );
                        yy += 18.0;
                    }
                    if let Some(at) = resp.hover_pos() {
                        if let Some((_, name)) = cut.into_iter().find(|(r, _)| r.contains(at)) {
                            resp.on_hover_text(name);
                        }
                    }
                }
                let wr = Rect::from_min_size(
                    Pos2::new(
                        grid.right() + 6.0,
                        grid.top() + head + ch * row as f32 + 2.0,
                    ),
                    Vec2::new(62.0, ch - 4.0),
                );
                if week_tss > 0.0 {
                    painter.text(
                        wr.center() - Vec2::new(0.0, 7.0),
                        Align2::CENTER_CENTER,
                        format!("{week_tss:.0}"),
                        theme::semibold(14.0),
                        theme::TEXT_DIM,
                    );
                    painter.text(
                        wr.center() + Vec2::new(0.0, 9.0),
                        Align2::CENTER_CENTER,
                        "TSS",
                        theme::regular(11.0),
                        theme::TEXT_FAINT,
                    );
                } else {
                    painter.text(
                        wr.center(),
                        Align2::CENTER_CENTER,
                        "—",
                        theme::regular(13.0),
                        theme::TEXT_FAINT,
                    );
                }
            }
            if let Some(d) = clicked_day {
                self.sel_day = d;
            }
            ui.allocate_rect(
                Rect::from_min_max(avail.min, Pos2::new(avail.max.x, avail.max.y - detail_h)),
                Sense::hover(),
            );

            // The day chosen, in a card of its own.
            ui.add_space(6.0);
            let mut action: Option<(usize, &str)> = None;
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(ui.available_height() - 24.0);
                    ui.horizontal(|ui| {
                        fixed_value(
                            ui,
                            240.0,
                            RichText::new(self.sel_day.format("%A %-d %B").to_string())
                                .font(theme::semibold(17.0))
                                .color(theme::TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Nothing is chosen until you choose it, so the
                            // menu never reads as if it were already planned.
                            let chosen = by_id(&self.add_workout).is_some();
                            if ui
                                .add_enabled(chosen, egui::Button::new("Add to this day"))
                                .on_disabled_hover_text("Choose a workout first")
                                .clicked()
                            {
                                self.store.plan.push(PlannedWorkout {
                                    date: self.sel_day,
                                    workout_id: std::mem::take(&mut self.add_workout),
                                    done: false,
                                    skipped: false,
                                });
                                self.mark_dirty();
                            }
                            let shown = match by_id(&self.add_workout) {
                                Some(w) => RichText::new(w.name.clone()),
                                None => RichText::new("Choose a workout…").color(theme::TEXT_DIM),
                            };
                            if let Some(id) = workout_picker(
                                ui,
                                "add-wk",
                                220.0,
                                shown,
                                Some(self.add_workout.as_str()),
                                &lib,
                            ) {
                                self.add_workout = id;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("day-detail")
                        .show(ui, |ui| {
                            let nothing = !self.store.plan.iter().any(|p| p.date == self.sel_day)
                                && !self
                                    .store
                                    .history
                                    .iter()
                                    .any(|h| h.start.date_naive() == self.sel_day);
                            if nothing {
                                ui.label(
                                    RichText::new("Nothing planned.").color(theme::TEXT_FAINT),
                                );
                            }
                            for (i, p) in self
                                .store
                                .plan
                                .iter()
                                .enumerate()
                                .filter(|(_, p)| p.date == self.sel_day)
                            {
                                let w = by_id(&p.workout_id);
                                ui.horizontal(|ui| {
                                    let (name, info) = match w {
                                        Some(w) => (
                                            w.name.clone(),
                                            format!(
                                                "{} · {:.0} TSS",
                                                fmt_dur(w.duration()),
                                                w.load().1
                                            ),
                                        ),
                                        None => {
                                            (format!("{} (missing)", p.workout_id), String::new())
                                        }
                                    };
                                    // The workout in a space of its own, so the
                                    // buttons stay put from one day to the next.
                                    fixed_left(ui, 330.0, |ui| {
                                        ui.label(RichText::new(name).strong());
                                        ui.label(info);
                                        if p.done {
                                            ui.label(
                                                RichText::new("Done")
                                                    .strong()
                                                    .color(Color32::from_rgb(110, 210, 130)),
                                            );
                                        }
                                    });
                                    if w.is_some()
                                        && icon_button(ui, Icon::Play, "Ride", None).clicked()
                                    {
                                        action = Some((i, "ride"));
                                    }
                                    if ui
                                        .add_sized(
                                            [112.0, ui.spacing().interact_size.y],
                                            egui::Button::new(if p.done {
                                                "Mark not done"
                                            } else {
                                                "Mark done"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        action = Some((i, "toggle"));
                                    }
                                    if icon_button(ui, Icon::Left, "Earlier", None)
                                        .on_hover_text("Move it a day earlier")
                                        .clicked()
                                    {
                                        action = Some((i, "earlier"));
                                    }
                                    if icon_button(ui, Icon::Right, "Later", None)
                                        .on_hover_text("Move it a day later")
                                        .clicked()
                                    {
                                        action = Some((i, "later"));
                                    }
                                    if ui.button("Remove").clicked() {
                                        action = Some((i, "remove"));
                                    }
                                });
                            }
                            for h in self
                                .store
                                .history
                                .iter()
                                .filter(|h| h.start.date_naive() == self.sel_day)
                            {
                                ui.label(
                                    RichText::new(format!(
                                        "Ridden: {} · {} · {} · {:.0} W avg · {:.0} TSS",
                                        h.name,
                                        fmt_dur(h.secs),
                                        self.store.settings.units.fmt_distance(h.distance_m, 1),
                                        h.avg_power,
                                        h.tss
                                    ))
                                    .color(theme::TEXT_DIM),
                                );
                            }
                        });
                });
            if let Some((i, a)) = action {
                match a {
                    "ride" => {
                        let p = self.store.plan[i].clone();
                        self.load_ride(Some(p.workout_id), Some(p.date));
                        self.tab = Tab::Ride;
                    }
                    "toggle" => self.store.plan[i].done = !self.store.plan[i].done,
                    "earlier" => {
                        self.store.plan[i].date -= Duration::days(1);
                        self.sel_day = self.store.plan[i].date;
                    }
                    "later" => {
                        self.store.plan[i].date += Duration::days(1);
                        self.sel_day = self.store.plan[i].date;
                    }
                    "remove" => {
                        self.store.plan.remove(i);
                    }
                    _ => {}
                }
                self.mark_dirty();
            }
        });
    }
}

/// A small card in the plan's side panel: a title over what `add` puts in.
fn side_card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(theme::medium(13.0))
                    .color(theme::TEXT_DIM),
            );
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(10.0);
}

/// A chip's text from `x` to its right edge, ending in "…" if it is too
/// long; a name cut short is kept in `cut` to show whole on hover.
fn pill_text(
    painter: &egui::Painter,
    pill: Rect,
    x: f32,
    text: String,
    colour: Color32,
    cut: &mut Vec<(Rect, String)>,
) {
    let g = super::home_screen::one_line(
        painter,
        text.clone(),
        FontId::proportional(11.0),
        colour,
        pill.right() - 4.0 - x,
    );
    if g.elided {
        cut.push((pill, text));
    }
    painter.galley(Pos2::new(x, pill.center().y - 0.5 * g.size().y), g, colour);
}
