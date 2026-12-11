//! Windows over the app: the welcome and the dialogs.

use super::*;

impl App {
    /// The first time PedalMate opens: three short steps (hello, about
    /// you, your trainer), with dots for where you are.
    fn welcome_window(&mut self, ctx: &egui::Context) {
        if self.store.settings.onboarded || self.demo {
            return;
        }
        let mut action: Option<&str> = None;
        let step = self.welcome_step;
        egui::Window::new("welcome")
            .id(egui::Id::unique("welcome"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .corner_radius(18)
                    .inner_margin(egui::Margin::symmetric(32, 26)),
            )
            .show(ctx, |ui| {
                ui.set_width(500.0);
                // Where you are: three dots.
                ui.horizontal(|ui| {
                    for k in 0..3u8 {
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(if k == step { 22.0 } else { 8.0 }, 8.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(4),
                            if k == step {
                                ACCENT
                            } else {
                                Color32::from_white_alpha(40)
                            },
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Label::new(RichText::new("Skip").color(theme::TEXT_FAINT))
                                    .sense(Sense::click()),
                            )
                            .on_hover_text("Go straight in; all of this is in Settings")
                            .clicked()
                        {
                            action = Some("skip");
                        }
                    });
                });
                ui.add_space(18.0);
                // Every step the same size, its buttons along the bottom, so
                // the window stays put from one step to the next.
                const BODY: f32 = 358.0;
                const FOOT: f32 = 50.0;
                let to_foot = |ui: &mut egui::Ui| {
                    ui.add_space((ui.available_height() - FOOT).max(12.0));
                };
                // In a row of its own: in a column the label would sit to the left.
                let back = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Button::new("Back").min_size(Vec2::new(84.0, FOOT)))
                            .clicked()
                    })
                    .inner
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), BODY),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(BODY);
                        match step {
                            0 => {
                                ui.vertical_centered(|ui| {
                                    ui.add(egui::Image::new(egui::load::SizedTexture::new(
                                        self.logo.id(),
                                        Vec2::splat(104.0),
                                    )));
                                    ui.add_space(14.0);
                                    ui.label(
                                        RichText::new("Welcome to PedalMate")
                                            .font(theme::semibold(28.0))
                                            .color(theme::TEXT),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                RichText::new(
                                    "Ride your smart trainer through a 3D world: workouts, \
                                     training plans and real routes, all on your own computer.",
                                )
                                .size(15.0)
                                .color(theme::TEXT_DIM),
                            );
                                    to_foot(ui);
                                    if big_play_button(
                                        ui,
                                        "Let's get you set up",
                                        Vec2::new(260.0, FOOT),
                                    )
                                    .clicked()
                                    {
                                        action = Some("next");
                                    }
                                });
                            }
                            1 => {
                                ui.label(
                                    RichText::new("About you")
                                        .font(theme::semibold(24.0))
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    RichText::new(
                                        "So workouts, speed and heart rate zones fit you. You can \
                                 change these any time in Settings.",
                                    )
                                    .color(theme::TEXT_DIM),
                                );
                                ui.add_space(16.0);
                                let s = &mut self.store.settings;
                                egui::Grid::new("welcome-grid")
                                    .num_columns(2)
                                    .spacing([24.0, 14.0])
                                    .min_col_width(150.0)
                                    .show(ui, |ui| {
                                        ui.label("Units");
                                        let mut units = s.units;
                                        if segmented(
                                            ui,
                                            &mut units,
                                            &[
                                                (Units::Metric, "Metric", "km, kg"),
                                                (Units::Imperial, "Imperial", "miles, lb"),
                                            ],
                                        ) {
                                            s.units = units;
                                        }
                                        ui.end_row();
                                        ui.label("Your weight");
                                        settings_ui::weight_value(
                                            ui,
                                            &mut s.rider_kg,
                                            30.0..=200.0,
                                            s.units,
                                        );
                                        ui.end_row();
                                        ui.horizontal(|ui| {
                                            ui.label("FTP");
                                            help_tip(
                                        ui,
                                        "The power you can hold for about an hour. Not sure? \
                                         Start with 2.5 W per kg of your weight, then ride the \
                                         Ramp Test.",
                                    );
                                        });
                                        ui.vertical(|ui| {
                                            ui.add(
                                                egui::DragValue::new(&mut s.ftp)
                                                    .range(50.0..=600.0)
                                                    .suffix(" W"),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "Not sure? Leave it: the Ramp Test measures \
                                                     it, and PedalMate offers a higher one when \
                                                     a hard ride shows it.",
                                                )
                                                .font(theme::medium(11.5))
                                                .color(theme::TEXT_FAINT),
                                            );
                                        });
                                        ui.end_row();
                                        ui.horizontal(|ui| {
                                            ui.label("Max heart rate");
                                            help_tip(
                                                ui,
                                                "Not sure? 220 minus your age is a rough start; \
                                         PedalMate offers to raise it when a ride goes higher.",
                                            );
                                        });
                                        ui.add(
                                            egui::DragValue::new(&mut s.max_hr)
                                                .range(120.0..=230.0)
                                                .suffix(" bpm"),
                                        );
                                        ui.end_row();
                                        ui.label("Sounds");
                                        checkbox(
                                            ui,
                                            &mut s.sounds,
                                            "Beep before an interval changes",
                                        );
                                        ui.end_row();
                                    });
                                to_foot(ui);
                                ui.horizontal(|ui| {
                                    if back(ui) {
                                        action = Some("back");
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Next")
                                                            .font(theme::semibold(14.0))
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(ACCENT)
                                                    .min_size(Vec2::new(120.0, FOOT)),
                                                )
                                                .clicked()
                                            {
                                                action = Some("next");
                                            }
                                        },
                                    );
                                });
                            }
                            _ => {
                                ui.label(
                                    RichText::new("Your trainer")
                                        .font(theme::semibold(24.0))
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    RichText::new(
                                        "Connect it now, or look around with a simulated one.",
                                    )
                                    .color(theme::TEXT_DIM),
                                );
                                ui.add_space(16.0);
                                let choice =
                                    |ui: &mut egui::Ui, title: &str, text: &str, accent: bool| {
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 74.0),
                                            Sense::click(),
                                        );
                                        let p = ui.painter();
                                        p.rect_filled(
                                            r,
                                            CornerRadius::same(12),
                                            if resp.hovered() {
                                                theme::CARD_HI
                                            } else {
                                                theme::WELL
                                            },
                                        );
                                        if accent {
                                            p.rect_stroke(
                                                r,
                                                CornerRadius::same(12),
                                                Stroke::new(1.5, ACCENT),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        p.text(
                                            r.left_center() + Vec2::new(18.0, -11.0),
                                            Align2::LEFT_CENTER,
                                            title,
                                            theme::semibold(16.0),
                                            if accent { ACCENT } else { theme::TEXT },
                                        );
                                        p.text(
                                            r.left_center() + Vec2::new(18.0, 12.0),
                                            Align2::LEFT_CENTER,
                                            text,
                                            theme::regular(13.0),
                                            theme::TEXT_DIM,
                                        );
                                        p.text(
                                            r.right_center() - Vec2::new(18.0, 0.0),
                                            Align2::RIGHT_CENTER,
                                            "›",
                                            theme::semibold(22.0),
                                            theme::TEXT_FAINT,
                                        );
                                        ui.add_space(10.0);
                                        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                    };
                                if choice(
                                    ui,
                                    "Connect my trainer",
                                    "Pedal to wake it; PedalMate looks for it over Bluetooth.",
                                    true,
                                ) {
                                    action = Some("devices");
                                }
                                if choice(
                                    ui,
                                    "Try it with the simulator",
                                    "A make-believe trainer, to ride the app without hardware.",
                                    false,
                                ) {
                                    action = Some("sim");
                                }
                                to_foot(ui);
                                if back(ui) {
                                    action = Some("back");
                                }
                            }
                        }
                    },
                );
            });
        match action {
            Some("next") => self.welcome_step = (step + 1).min(2),
            Some("back") => self.welcome_step = step.saturating_sub(1),
            Some(a) => {
                self.store.settings.onboarded = true;
                let s = &self.store.settings;
                self.dev.send(Cmd::SetMass(s.trainer_mass()));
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
            None => {}
        }
    }

    pub(super) fn modals(&mut self, ctx: &egui::Context) {
        self.welcome_window(ctx);
        self.calibration_window(ctx);
        self.details_window(ctx);
        let mut close = false;
        let mut strava = None;
        let (mut saved, mut resume) = (false, false);
        match &self.modal {
            Some(Modal::Saved(s)) => {
                let s = s.as_ref().clone();
                // Resume is offered on the card of the ride just finished.
                let resume_left = self
                    .resume_left()
                    .filter(|_| self.finished_file() == Some(s.file.as_str()));
                saved = true;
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
                                    RichText::new(text::long_date_time(s.start.naive_local()))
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
                                if let Some(fx) = self.finish_xp.as_mut().filter(|f| f.gained > 0) {
                                    widgets::finish_xp_card(
                                        ui,
                                        fx,
                                        &mut self.garage_icons,
                                        &self.store.settings,
                                    );
                                }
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
                                if let Some(g) = s.ftp_suggestion {
                                    let f = g.ftp;
                                    let from = if g.secs == 3600 {
                                        format!("Your best hour on this ride was {:.0} W.", g.watts)
                                    } else {
                                        format!(
                                            "95% of your best 20 minutes on this ride ({:.0} W).",
                                            g.watts
                                        )
                                    };
                                    let set = (self.store.settings.ftp - f).abs() < 0.5;
                                    let now = if set {
                                        format!("Your FTP is {f:.0} W now, up from {:.0} W.", g.was)
                                    } else {
                                        format!(
                                            "It is set to {:.0} W now. Zones and workout targets \
                                             follow your FTP.",
                                            self.store.settings.ftp
                                        )
                                    };
                                    news_card(
                                        ui,
                                        &format!("Your FTP looks higher: {f:.0} W"),
                                        &format!("{from} {now}"),
                                        |ui| {
                                            if !set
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
                                if let Some(f) = self.finish_hr.clone() {
                                    self.heart_rate_card(ui, &f, s.kj);
                                } else if let Some(m) = s.max_hr.filter(|m| {
                                    // A workout without findings has no card: the
                                    // raw max here would not be filtered.
                                    s.workout_id.is_none() && *m > self.store.settings.max_hr
                                }) {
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
                                            if let Some(left) = resume_left {
                                                ui.ctx().request_repaint_after(
                                                    std::time::Duration::from_millis(250),
                                                );
                                                if super::recording::resume_button(ui, left)
                                                    .clicked()
                                                {
                                                    resume = true;
                                                }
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
                    .map(|h| format!("{} on {}", h.name, text::short_date(h.start.date_naive())))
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
                                    self.xp_cache = None;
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
            // Sending it means it is final: no Resume after this.
            self.settle_finish();
            if !self.strava_pending.contains(&s.file) {
                self.strava_upload(&s);
            }
        }
        if resume {
            self.resume_ride();
        }
        if close {
            self.modal = None;
            self.finish_xp = None;
            self.finish_hr = None;
            if saved {
                self.settle_finish();
            }
        }
    }

    /// The finish window's heart rate card: what one workout's heart rate
    /// found, each with its own button. Nothing changes until one is pressed.
    fn heart_rate_card(&mut self, ui: &mut egui::Ui, f: &crate::hr::Findings, kj: f32) {
        let set = &self.store.settings;
        let can_press = f.max_hr.is_some_and(|m| set.max_hr < m)
            || f.threshold.is_some_and(|t| {
                !(set.hr_basis == crate::store::HrBasis::Threshold && (set.lthr - t).abs() < 0.5)
            });
        let title = if can_press {
            "Use your heart rate from this workout?"
        } else {
            "What your heart rate showed"
        };
        inset_card(ui, title, |ui| {
            ui.label(
                RichText::new(
                    "Worked out from this one workout, so treat it as a good guess. \
                     Nothing changes unless you press its button.",
                )
                .color(theme::TEXT_DIM),
            );
            ui.add_space(6.0);
            if let Some(m) = f.max_hr {
                let now = self.store.settings.max_hr;
                if now >= m {
                    heart_line(
                        ui,
                        &format!("Your max is set to {now:.0} bpm"),
                        &format!("This workout held {m:.0} bpm for 10 seconds."),
                        None,
                        || {},
                    );
                } else {
                    heart_line(
                        ui,
                        &format!("Max heart rate: {m:.0} bpm"),
                        &format!(
                            "Your highest heart rate held for 10 seconds at a real effort, \
                             above the {now:.0} bpm set now. Spikes and a noisy strap are left \
                             out. Your true max may be higher still."
                        ),
                        Some(format!("Set my max to {m:.0} bpm")),
                        || {
                            self.store.settings.max_hr = m;
                            self.mark_dirty();
                        },
                    );
                }
            }
            if let Some(t) = f.threshold {
                let set = &self.store.settings;
                let now = if set.lthr > 0.0 {
                    format!("It is set to {:.0} bpm now.", set.lthr)
                } else {
                    "It is not set yet.".to_string()
                };
                let using =
                    set.hr_basis == crate::store::HrBasis::Threshold && (set.lthr - t).abs() < 0.5;
                heart_line(
                    ui,
                    &format!("Threshold heart rate: about {t:.0} bpm"),
                    &format!(
                        "Your heart rate over the final 15 minutes of a 20 minute steady \
                         effort at your FTP. {now} A rough figure: a 20 minute test is \
                         surer."
                    ),
                    (!using).then(|| format!("Use {t:.0} bpm for my heart rate zones")),
                    || {
                        let set = &mut self.store.settings;
                        set.lthr = t;
                        set.hr_basis = crate::store::HrBasis::Threshold;
                        self.mark_dirty();
                    },
                );
            }
            if let Some(d) = f.drift {
                heart_line(
                    ui,
                    &format!(
                        "Heart rate drift: {:.0}% over {} steady minutes",
                        d.percent.max(0.0),
                        d.minutes
                    ),
                    &format!(
                        "How much more your heart rate cost for the same power in the second \
                         half. {}",
                        d.plain()
                    ),
                    None,
                    || {},
                );
            }
            if let Some(r) = f.recovery {
                heart_line(
                    ui,
                    &format!(
                        "Down {:.0} bpm in the minute after your last hard interval",
                        r.drop().max(0.0)
                    ),
                    &format!(
                        "From {:.0} to {:.0} bpm. {} Only compare it with the same kind of \
                         interval.",
                        r.from,
                        r.after,
                        r.plain()
                    ),
                    None,
                    || {},
                );
            }
            heart_line(
                ui,
                &format!("Energy: about {:.0} kcal", f.kcal),
                &format!(
                    "From the {kj:.0} kJ of work you did: your body burns about one kilocalorie \
                     for each kilojoule you put into the pedals."
                ),
                None,
                || {},
            );
        });
    }
}

/// One finding on the heart rate card: its heading, what it means and, if
/// it can change a setting, a button for that.
fn heart_line(
    ui: &mut egui::Ui,
    title: &str,
    text: &str,
    button: Option<String>,
    on_press: impl FnOnce(),
) {
    ui.label(
        RichText::new(title)
            .font(theme::semibold(15.0))
            .color(theme::TEXT),
    );
    ui.label(RichText::new(text).color(theme::TEXT_DIM));
    if let Some(b) = button {
        ui.add_space(2.0);
        if ui.button(b).clicked() {
            on_press();
        }
    }
    ui.add_space(8.0);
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
