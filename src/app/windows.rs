//! Windows over the app: the welcome and the dialogs.

use super::*;

impl App {
    fn welcome_window(&mut self, ctx: &egui::Context) {
        if self.store.settings.onboarded || self.demo {
            return;
        }
        let mut action: Option<&str> = None;
        egui::Window::new(RichText::new("Welcome to VeloForge").size(20.0).strong())
            .id(egui::Id::unique("welcome"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label("A few details make workouts, speed and heart rate zones fit you. You can change them any time in Settings.");
                ui.add_space(10.0);
                let s = &mut self.store.settings;
                egui::Grid::new("welcome-grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                    ui.label("FTP");
                    ui.add(egui::DragValue::new(&mut s.ftp).range(50.0..=600.0).suffix(" W"));
                    ui.end_row();
                    ui.label("");
                    ui.label(
                        RichText::new("The power you can hold for about an hour. Not sure? Start with 2.5 W per kg of your weight, then ride the Ramp Test.")
                            .small()
                            .weak(),
                    );
                    ui.end_row();
                    ui.label("Units");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut s.units, Units::Metric, "Metric");
                        ui.radio_value(&mut s.units, Units::Imperial, "Imperial");
                    });
                    ui.end_row();
                    ui.label("Your weight");
                    settings_ui::weight_value(ui, &mut s.rider_kg, 30.0..=200.0, s.units);
                    ui.end_row();
                    ui.label("Max heart rate");
                    ui.add(egui::DragValue::new(&mut s.max_hr).range(120.0..=230.0).suffix(" bpm"));
                    ui.end_row();
                    ui.label("");
                    ui.label(RichText::new("Not sure? 220 minus your age is a rough start; VeloForge offers to update it after rides.").small().weak());
                    ui.end_row();
                    ui.label("Sounds");
                    ui.checkbox(&mut s.sounds, "Beep before interval changes");
                    ui.end_row();
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Connect my trainer").strong()).fill(Color32::from_rgb(44, 112, 196))).clicked() {
                        action = Some("devices");
                    }
                    if ui.button("Try it with the simulator").clicked() {
                        action = Some("sim");
                    }
                    if ui.button("Skip").clicked() {
                        action = Some("skip");
                    }
                });
            });
        if let Some(a) = action {
            self.store.settings.onboarded = true;
            let s = &self.store.settings;
            self.dev.send(Cmd::SetMass(s.rider_kg + s.bike_kg));
            self.mark_dirty();
            match a {
                "devices" => {
                    self.tab = Tab::Devices;
                    self.dev.send(Cmd::StartScan);
                }
                "sim" => {
                    self.dev.send(Cmd::SimEnable(true));
                    self.tab = Tab::Ride;
                }
                _ => {}
            }
        }
    }

    pub(super) fn modals(&mut self, ctx: &egui::Context) {
        self.welcome_window(ctx);
        self.calibration_window(ctx);
        self.details_window(ctx);
        let mut close = false;
        let mut strava = None;
        match &self.modal {
            Some(Modal::Saved(s)) => {
                let s = s.as_ref().clone();
                egui::Window::new("Ride saved")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_width(640.0);
                        // Scroll rather than run off a short screen.
                        let room = (ui.ctx().content_rect().height() - 120.0).max(200.0);
                        egui::ScrollArea::vertical()
                            .max_height(room)
                            .min_scrolled_height(room.min(760.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&s.name)
                                        .font(theme::semibold(22.0))
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    RichText::new(s.start.format("%A %-d %B, %H:%M").to_string())
                                        .color(theme::TEXT_DIM),
                                );
                                ui.add_space(10.0);
                                stat_tiles(
                                    ui,
                                    &super::history_screen::ride_figures(
                                        &s,
                                        self.store.settings.units,
                                        None,
                                    ),
                                );
                                ui.add_space(4.0);
                                // What the ride measured, each with what to do
                                // about it.
                                if let Some(f) = s.ftp_estimate {
                                    news_card(
                                        ui,
                                        &format!("Your FTP: {f:.0} W"),
                                        &format!(
                                            "Measured on this ride. It is set to {:.0} W now.",
                                            self.store.settings.ftp
                                        ),
                                        |ui| {
                                            if (self.store.settings.ftp - f).abs() >= 0.5
                                                && ui
                                                    .button(format!("Set my FTP to {f:.0} W"))
                                                    .clicked()
                                            {
                                                self.store.settings.ftp = f;
                                                self.mark_dirty();
                                            }
                                        },
                                    );
                                }
                                if let Some(t) = s.lthr_estimate {
                                    let set = &self.store.settings;
                                    let now = if set.lthr > 0.0 {
                                        format!("It is set to {:.0} bpm now.", set.lthr)
                                    } else {
                                        "It is not set yet.".to_string()
                                    };
                                    let using = set.hr_basis == crate::store::HrBasis::Threshold
                                        && (set.lthr - t).abs() < 0.5;
                                    news_card(
                                        ui,
                                        &format!("Your threshold heart rate: {t:.0} bpm"),
                                        &format!(
                                            "95% of your average over the 20 minutes. {now} Zones \
                                             from it follow your fitness better than ones from \
                                             your max."
                                        ),
                                        |ui| {
                                            if !using
                                                && ui
                                                    .button(format!(
                                                        "Use {t:.0} bpm for my heart rate zones"
                                                    ))
                                                    .clicked()
                                            {
                                                let set = &mut self.store.settings;
                                                set.lthr = t;
                                                set.hr_basis = crate::store::HrBasis::Threshold;
                                                self.mark_dirty();
                                            }
                                        },
                                    );
                                }
                                if let Some(m) =
                                    s.max_hr.filter(|m| *m > self.store.settings.max_hr)
                                {
                                    news_card(
                                        ui,
                                        &format!("A new highest heart rate: {m:.0} bpm"),
                                        &format!(
                                            "Your max heart rate is set to {:.0} bpm.",
                                            self.store.settings.max_hr
                                        ),
                                        |ui| {
                                            if ui
                                                .button(format!("Set my max to {m:.0} bpm"))
                                                .clicked()
                                            {
                                                self.store.settings.max_hr = m.round();
                                                self.mark_dirty();
                                            }
                                        },
                                    );
                                }
                                if !s.power_zones.is_empty() || !s.hr_zones.is_empty() {
                                    inset_card(ui, "Zones", |ui| zone_breakdown(ui, &s));
                                }
                                self.segment_results(ui, &s);
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if self.strava_creds.is_connected() {
                                        if s.strava_id.is_some() {
                                            ui.colored_label(theme::GOOD, "✓ On Strava");
                                        } else if self.strava_pending.contains(&s.file) {
                                            ui.spinner();
                                            ui.label("Uploading to Strava…");
                                        } else if ui.button("Upload to Strava").clicked() {
                                            strava = Some(s.clone());
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Done")
                                                            .font(theme::semibold(14.0))
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(ACCENT)
                                                    .min_size(Vec2::new(96.0, 32.0)),
                                                )
                                                .clicked()
                                            {
                                                close = true;
                                            }
                                        },
                                    );
                                });
                            });
                    });
            }
            Some(Modal::ConfirmDelete(i)) => {
                let i = *i;
                let name = self
                    .store
                    .history
                    .get(i)
                    .map(|h| format!("{} on {}", h.name, h.start.format("%a %d %b")))
                    .unwrap_or_default();
                egui::Window::new("Delete ride?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("Delete {name}?"));
                        ui.label(
                            RichText::new(format!(
                                "Its files go to the {TRASH}, so you can still restore them from there."
                            ))
                            .weak(),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Delete").clicked() {
                                if i < self.store.history.len() {
                                    let ride = self.store.history.remove(i);
                                    self.trash_activity(&ride.file);
                                    // Its segment times go with it.
                                    self.store.efforts.retain(|e| {
                                        e.date != ride.start
                                            || Some(&e.route_id) != ride.route_id.as_ref()
                                    });
                                    if self
                                        .details
                                        .as_ref()
                                        .is_some_and(|d| d.summary.file == ride.file)
                                    {
                                        self.details = None;
                                    }
                                    self.mark_dirty();
                                }
                                close = true;
                            }
                            if ui.button("Keep").clicked() {
                                close = true;
                            }
                        });
                    });
            }
            Some(Modal::ConfirmDeleteWorkout(id, name)) => {
                let (id, name) = (id.clone(), name.clone());
                egui::Window::new("Delete workout?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("Delete the workout “{name}”?"));
                        ui.label(
                            RichText::new("This removes the whole workout, not just one block.")
                                .weak(),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Delete workout").clicked() {
                                self.store.custom_workouts.retain(|c| c.id != id);
                                if self.selected_workout.as_deref() == Some(id.as_str()) {
                                    self.selected_workout = None;
                                }
                                self.editing = false;
                                self.mark_dirty();
                                close = true;
                            }
                            if ui.button("Keep").clicked() {
                                close = true;
                            }
                        });
                    });
            }
            Some(Modal::ConfirmClearPlan(n)) => {
                let n = *n;
                egui::Window::new("Clear the plan?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(match n {
                            1 => "Remove the 1 workout planned from today on?".to_string(),
                            n => format!("Remove the {n} workouts planned from today on?"),
                        });
                        ui.label(
                            RichText::new("Workouts you have done stay in the calendar.").weak(),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Clear the plan").clicked() {
                                let today = Local::now().date_naive();
                                self.store.plan.retain(|p| p.done || p.date < today);
                                self.mark_dirty();
                                close = true;
                            }
                            if ui.button("Keep").clicked() {
                                close = true;
                            }
                        });
                    });
            }
            Some(Modal::ConfirmDiscard) => {
                egui::Window::new("Discard ride?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label("This ride will not be saved.");
                        ui.horizontal(|ui| {
                            if ui.button("Discard").clicked() {
                                self.reset_ride();
                                close = true;
                            }
                            if ui.button("Keep riding").clicked() {
                                close = true;
                            }
                        });
                    });
            }
            None => {}
        }
        if let Some(s) = strava {
            self.strava_upload(&s);
        }
        if close {
            self.modal = None;
        }
    }
}

/// Something a ride measured (a new FTP, threshold or highest heart rate),
/// in a card edged in the accent colour, with what to do about it.
fn news_card(ui: &mut egui::Ui, title: &str, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::WELL)
        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.6)))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(theme::semibold(16.0))
                    .color(ACCENT),
            );
            ui.label(RichText::new(text).color(theme::TEXT_DIM));
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(10.0);
}
