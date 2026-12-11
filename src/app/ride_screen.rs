//! The ride screen: the 3D view's menus and banners, the route profile,
//! the riders drawn in the world, and the live dashboard.

use super::*;

/// The ride controls' area (its size is remembered from frame to frame).
const CONTROLS: &str = "ride-controls";

impl App {
    /// "You missed N workouts" with options to reschedule or skip them.
    pub(super) fn missed_banner(&mut self, ui: &mut egui::Ui) {
        let today = Local::now().date_naive();
        let lib = self.library();
        let missed = plan::missed(&self.store.plan, today, |id| {
            lib.iter().find(|w| w.id == id).map(|w| w.category)
        });
        if missed.is_empty() {
            return;
        }
        let name = |i: usize| {
            let p = &self.store.plan[i];
            let n = lib
                .iter()
                .find(|w| w.id == p.workout_id)
                .map(|w| w.name.clone())
                .unwrap_or_default();
            format!("{n} ({})", p.date.format("%a"))
        };
        let list: Vec<String> = missed.iter().map(|m| name(m.index)).collect();
        let moves: Vec<String> = missed
            .iter()
            .filter_map(|m| {
                m.move_to
                    .map(|d| format!("{} → {}", name(m.index), text::short_date(d)))
            })
            .collect();
        let mut action = None;
        egui::Frame::new()
            .fill(Color32::from_rgb(52, 38, 30))
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("You missed {}: {}", if list.len() == 1 { "a planned workout".into() } else { format!("{} planned workouts", list.len()) }, list.join(", "))).strong());
                if !moves.is_empty() {
                    ui.label(RichText::new(format!("Rescheduling moves the hard sessions to free days ({}) and skips the easy rides.", moves.join(", "))).weak());
                }
                ui.horizontal(|ui| {
                    if !moves.is_empty() && ui.add(egui::Button::new("Reschedule").fill(ACCENT)).clicked() {
                        action = Some(true);
                    }
                    if ui.button(if moves.is_empty() { "Mark as skipped" } else { "Skip them all" }).clicked() {
                        action = Some(false);
                    }
                });
            });
        ui.add_space(6.0);
        if let Some(reschedule) = action {
            for m in missed {
                match (reschedule, m.move_to) {
                    (true, Some(d)) => self.store.plan[m.index].date = d,
                    _ => self.store.plan[m.index].skipped = true,
                }
            }
            self.store.plan.sort_by_key(|p| p.date);
            self.mark_dirty();
        }
    }

    /// Suggest an easier ride when today's planned workout is hard and form
    /// says you are very tired.
    pub(super) fn tired_banner(&mut self, ui: &mut egui::Ui, floating: bool) {
        let today = Local::now().date_naive();
        if self.tired_dismissed == Some(today) {
            return;
        }
        let Some(i) = self
            .store
            .plan
            .iter()
            .position(|p| p.date == today && !p.done && !p.skipped)
        else {
            return;
        };
        let id = self.store.plan[i].workout_id.clone();
        let Some(cat) = self.workout_category(&id) else {
            return;
        };
        let (_, _, form) = crate::progress::fitness(&self.store.history, today, 1).today();
        let Some(easier) = plan::easier_option(cat, form) else {
            return;
        };
        let (Some(hard), Some(easy)) = (self.find_workout(&id), self.find_workout(easier)) else {
            return;
        };
        let mut action = None;
        let content = |ui: &mut egui::Ui, action: &mut Option<bool>| {
            ui.label(
                RichText::new(format!(
                    "You look very tired today (form {}).",
                    text::signed(form, 0)
                ))
                .strong(),
            );
            ui.label(format!(
                "Consider swapping {} for {} and saving the hard session for when you're fresher.",
                hard.name, easy.name
            ));
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(format!("Ride {} instead", easy.name)).fill(ACCENT))
                    .clicked()
                {
                    *action = Some(true);
                }
                if ui.button("Keep the plan").clicked() {
                    *action = Some(false);
                }
            });
        };
        if floating {
            egui::Area::new(egui::Id::unique("tired"))
                .anchor(Align2::CENTER_TOP, [0.0, 235.0])
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(12)
                        .show(ui, |ui| content(ui, &mut action));
                });
        } else {
            egui::Frame::new()
                .fill(Color32::from_rgb(40, 38, 54))
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    content(ui, &mut action);
                });
            ui.add_space(6.0);
        }
        match action {
            Some(true) => {
                self.store.plan[i].workout_id = easier.to_string();
                self.mark_dirty();
                if !self.ride_active() {
                    self.load_ride(Some(easier.to_string()), Some(today));
                }
                self.notify(format!("Swapped for {}", easy.name));
            }
            Some(false) => self.tired_dismissed = Some(today),
            None => {}
        }
    }

    /// Choosing the ride: the kind of ride, the workout, the route and its
    /// way round, and who to ride with (on Home, in one row). `compact`, for
    /// a narrow window, makes the kind of ride a menu rather than segments,
    /// and the workout and route menus narrower.
    pub(super) fn ride_setup(&mut self, ui: &mut egui::Ui, compact: bool) {
        let mut mode = self.ride.mode;
        let kinds = [
            (
                Mode::Workout,
                "Workout",
                "Structured workout: the trainer holds the target power (ERG)",
            ),
            (
                Mode::Route,
                "Free ride",
                "Resistance follows the road's gradient",
            ),
            (Mode::Slope, "Slope", "Choose a fixed gradient yourself"),
            (
                Mode::HeartRate,
                "Heart rate",
                "Hold a target heart rate: PedalMate adjusts the trainer's power for you",
            ),
        ];
        let picked = if compact {
            let label = kinds.iter().find(|k| k.0 == mode).map_or("", |k| k.1);
            fixed_menu(ui, 108.0, label, |ui| {
                ui.set_min_width(200.0);
                for (m, label, hint) in kinds {
                    if ui
                        .selectable_label(mode == m, label)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        mode = m;
                        ui.close();
                    }
                }
            });
            mode != self.ride.mode
        } else {
            segmented(ui, &mut mode, &kinds)
        };
        if picked {
            let w = if mode == Mode::Workout {
                self.ride_workout
                    .clone()
                    .or(Some("endurance-60".into()))
                    .and_then(|id| self.find_workout(&id))
            } else {
                None
            };
            self.ride_workout = w
                .as_ref()
                .map(|w| w.id.clone())
                .or(self.ride_workout.clone());
            self.replace_ride(Ride::new(mode, w, None));
            if mode == Mode::HeartRate {
                // Default to the middle of zone 2.
                self.ride.hr_control =
                    ride::HrControl::new((self.store.settings.max_hr * 0.65).round());
            }
        }
        if self.ride.mode == Mode::Workout {
            let current = self
                .ride
                .workout
                .as_ref()
                .map(|w| w.name.clone())
                .unwrap_or("Choose workout".into());
            // In a space of its own, so a long name is cut short rather
            // than pushing the row wider (a combo box's width is only its
            // least).
            let width = if compact { 140.0 } else { 170.0 };
            let lib = self.library();
            let selected = self.ride_workout.clone();
            let pick = fixed_left(ui, width, |ui| {
                workout_picker(
                    ui,
                    "ride-workout",
                    width,
                    current,
                    selected.as_deref(),
                    &lib,
                )
            });
            if let Some(id) = pick {
                self.load_ride(Some(id), None);
            }
        }
        let mut ri = self.route_idx;
        let units = self.store.settings.units;
        let mut random = false;
        // The route takes what the row has left after Reverse and the
        // companion menu (measured from the cursor: in a row that wraps,
        // the available width is the whole row's).
        let route_width = (ui.max_rect().right() - ui.cursor().left() - 220.0).clamp(150.0, 300.0);
        fixed_left(ui, route_width, |ui| {
            egui::ComboBox::from_id_salt("ride-route")
                .width(route_width)
                .truncate()
                .selected_text(units.route_name(&self.routes[ri].name))
                .show_ui(ui, |ui| {
                    for (i, r) in self.routes.iter().enumerate() {
                        ui.selectable_value(&mut ri, i, units.route_name(&r.name));
                    }
                    ui.separator();
                    let r = &self.store.settings.random_route;
                    random = ui
                        .selectable_label(false, "+ New random route")
                        .on_hover_text(format!(
                            "{}, {} km, {} (change these in Settings → Routes)",
                            r.scenery.label(),
                            r.km,
                            r.hills.label().to_lowercase()
                        ))
                        .clicked();
                });
        });
        if random {
            self.home.picked = true;
            self.new_random_route();
            ri = self.route_idx;
        }
        if ri != self.route_idx {
            self.home.picked = true;
            // Another route is ridden the way it is made.
            self.choose_route(self.routes[ri].base_id().to_string());
        }
        let current = &self.routes[self.route_idx];
        let mut reversed = current.is_reversed();
        let turn = ui.toggle_value(&mut reversed, "Reverse").on_hover_text(
            if current.shape() == route::Shape::Loop {
                "Ride the loop the other way round"
            } else {
                "Ride from the finish back to the start"
            },
        );
        if turn.changed() {
            self.home.picked = true;
            let base = current.base_id().to_string();
            self.choose_route(if reversed {
                format!("{base}{}", route::REVERSED)
            } else {
                base
            });
        }
        self.companion_menu(ui);
    }

    /// The controls you need on the bike: the view, the sky, starting,
    /// pausing and finishing, and the ride's own settings (in the panel at
    /// the top of the Ride tab).
    fn ride_controls(&mut self, ui: &mut egui::Ui) {
        let mut v = self.store.settings.view_3d;
        if segmented(
            ui,
            &mut v,
            &[
                (true, "3D", "The 3D world (V switches)"),
                (false, "Dashboard", "Numbers and charts (V switches)"),
            ],
        ) {
            self.store.settings.view_3d = v;
            self.mark_dirty();
        }
        if self.store.settings.view_3d {
            self.sky_menu(ui);
        }
        // Riding with someone can change on the way (a pacer's power).
        if self.ride_active() {
            self.companion_menu(ui);
        }
        match self.ride.state {
            ride::State::Ready => {
                let can = self.can_start();
                let resp = ui
                    .add_enabled_ui(can, |ui| {
                        icon_button(
                            ui,
                            Icon::Play,
                            "Start ride",
                            Some(Color32::from_rgb(36, 150, 84)),
                        )
                    })
                    .inner;
                if resp.on_hover_text("Space").clicked() {
                    self.start_ride();
                }
            }
            ride::State::Running | ride::State::Paused => {
                let running = self.ride.state == ride::State::Running;
                let (icon, label) = if running {
                    (Icon::Pause, "Pause")
                } else {
                    (Icon::Play, "Resume")
                };
                if fixed_width(ui, 84.0, |ui| icon_button(ui, icon, label, None))
                    .on_hover_text("Space")
                    .clicked()
                {
                    if running {
                        self.ride.state = ride::State::Paused;
                    } else {
                        self.ride.start();
                    }
                }
                let finish = ui
                    .add(
                        egui::Button::new(RichText::new("Finish").color(Color32::WHITE))
                            .fill(Color32::from_rgb(44, 112, 196)),
                    )
                    .on_hover_text(if self.ride_simulated || self.demo {
                        "End the ride. Rides with the simulated trainer are practice: they \
                         are not saved."
                    } else {
                        "End and save the ride"
                    });
                if finish.clicked() {
                    self.finish_ride();
                }
                if ui.button("Discard").clicked() {
                    self.modal = Some(Modal::ConfirmDiscard);
                }
            }
        }
        // Turning round: greyed out with the reason where it is off. At the
        // end of a point-to-point road it is the way on.
        {
            let rule = self.uturn_rule();
            let end = self.ride_active() && self.ride.at_road_end(&self.routes[self.route_idx]);
            // An icon alone keeps the toolbar on one line; at the end of the
            // road it spells itself out.
            let resp = ui
                .add_enabled_ui(rule.is_ok(), |ui| {
                    icon_button(
                        ui,
                        Icon::UTurn,
                        if end { "Turn round" } else { "" },
                        end.then_some(theme::ACCENT),
                    )
                })
                .inner;
            let resp = match rule {
                Ok(()) if end => resp.on_hover_text("End of the road: turn round here (U)"),
                Ok(()) => resp.on_hover_text("Turn round and ride the road the other way (U)"),
                Err(why) => resp.on_disabled_hover_text(why),
            };
            if resp.clicked() {
                self.uturn();
            }
        }
        self.react_button(ui);
        match self.ride.mode {
            Mode::Workout => {
                if self.ride_active()
                    && !self.ride.workout_done()
                    && icon_button(ui, Icon::Right, "Skip", None)
                        .on_hover_text("Jump to the next step (N)")
                        .clicked()
                {
                    self.ride.skip_step();
                }
                if ui
                    .small_button(" - ")
                    .on_hover_text("Easier (Down arrow key)")
                    .clicked()
                {
                    self.ride.intensity = (self.ride.intensity - 0.05).max(0.5);
                }
                fixed_value(ui, 40.0, format!("{:.0}%", self.ride.intensity * 100.0))
                    .on_hover_text("Workout intensity: scales every target");
                if ui
                    .small_button(" + ")
                    .on_hover_text("Harder (Up arrow key)")
                    .clicked()
                {
                    self.ride.intensity = (self.ride.intensity + 0.05).min(1.5);
                }
            }
            Mode::Slope => {
                ui.label(RichText::new("Slope").color(theme::TEXT_DIM));
                ui.add(
                    egui::Slider::new(&mut self.ride.manual_grade, -5.0..=15.0)
                        .step_by(0.5)
                        .show_value(false),
                );
                fixed_value(
                    ui,
                    48.0,
                    format!("{}%", text::signed(self.ride.manual_grade, 1)),
                );
            }
            Mode::HeartRate => {
                ui.label(RichText::new("Target").color(theme::TEXT_DIM));
                let zones = self.store.settings.hr_zones();
                ui.add_sized(
                    [72.0, ui.spacing().interact_size.y],
                    egui::DragValue::new(&mut self.ride.hr_control.target_bpm)
                        .range(80.0..=200.0)
                        .suffix(" bpm"),
                )
                .on_hover_text("Up/Down arrow keys change it by 2 bpm");
                let z = zones.zone(self.ride.hr_control.target_bpm);
                fixed_value(
                    ui,
                    104.0,
                    RichText::new(charts::HR_ZONE_NAMES[z]).color(charts::hr_zone_color(z)),
                );
            }
            Mode::Route => {
                ui.label(RichText::new("Hills").color(theme::TEXT_DIM));
                if ui
                    .add(
                        egui::Slider::new(&mut self.store.settings.difficulty, 0.0..=1.0)
                            .show_value(false),
                    )
                    .on_hover_text(
                        "How much of the road's gradient the trainer gives you: 100% feels \
                         like the real hill, 50% like half of it, 0% like flat road. It only \
                         changes anything on climbs and descents. Up/Down arrow keys change it.",
                    )
                    .changed()
                {
                    self.mark_dirty();
                }
                fixed_value(
                    ui,
                    40.0,
                    format!("{:.0}%", self.store.settings.difficulty * 100.0),
                );
            }
        }
        if let Some((label, note, warn)) = self.gear_status() {
            ui.separator();
            if ui
                .small_button(" - ")
                .on_hover_text("Shift to an easier gear (- or [)")
                .clicked()
            {
                self.shift(false);
            }
            let colour = if warn {
                theme::WARN
            } else if self.gear_flashing() {
                theme::ACCENT
            } else {
                theme::TEXT
            };
            let shown = fixed_value(ui, 150.0, RichText::new(&label).color(colour).strong());
            if let Some(n) = note {
                shown.on_hover_text(match self.ride.gearing {
                    ride::Gearing::NoCadence => {
                        "Virtual shifting needs your cadence, from the trainer or a cadence \
                         sensor, and none is coming in. Until it does, the trainer follows \
                         the road as without gears."
                    }
                    _ => {
                        "The trainer is holding a workout's power target (ERG), so the gears \
                         rest until the next free riding."
                    }
                });
                ui.label(RichText::new(n).color(if warn { theme::WARN } else { theme::TEXT_DIM }));
            }
            if ui
                .small_button(" + ")
                .on_hover_text("Shift to a harder gear (+ or ])")
                .clicked()
            {
                self.shift(true);
            }
        }
        // Only a hint, so it never takes a row of its own: on a narrow
        // window it is left out rather than wrapped.
        if ui.available_size_before_wrap().x < 24.0 {
            return;
        }
        let icon = keyboard_icon(ui).on_hover_text("Keyboard shortcuts");
        shortcuts_card(&icon);
    }

    /// The ride's controls, floating over the top of the view, centred on
    /// `top`, at most `max_w` wide.
    fn controls_panel(&mut self, ctx: &egui::Context, top: Pos2, max_w: f32) {
        egui::Area::new(egui::Id::unique(CONTROLS))
            .order(egui::Order::Middle)
            .fixed_pos(top)
            .pivot(Align2::CENTER_TOP)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(max_w - 24.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.spacing_mut().slider_width = 44.0;
                            self.ride_controls(ui);
                        });
                    });
            });
    }

    /// The 3D world as it is now: `riders` on `route`, seen from `camera`,
    /// moved on by `dt` (held at `still` metres for screenshots).
    pub(super) fn scene_of<'a>(
        s: &crate::store::Settings,
        route: &'a Route,
        mut riders: Vec<Figure>,
        still: Option<f64>,
        mut dt: f64,
        camera: crate::world::Camera,
    ) -> Scene<'a> {
        // Your club's colours, if you chose a club kit.
        let worn = crate::group::me::kit_from(s);
        if let Some(d) = still {
            dt = 0.0;
            for r in &mut riders {
                r.d = d;
                r.crank = 0.0;
            }
        }
        Scene {
            riders,
            route,
            sky: Sky {
                time: s.time_of_day,
                weather: s.weather,
            },
            camera,
            dt,
            bike: s.aero_bike.then_some(worn.frame),
            bottle: worn.bottle,
            cap: None,
            swing: 0.0,
        }
    }

    pub(super) fn ride_tab(&mut self, ui: &mut egui::Ui) {
        // The size the controls took last frame (the panel behind them is
        // laid out before they are drawn).
        let controls = ui
            .ctx()
            .memory(|m| m.area_rect(egui::Id::unique(CONTROLS)))
            .map_or(Vec2::new(560.0, 44.0), |r| r.size());

        // Never draw past the window edge, even if a control row overflowed.
        let avail = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.allocate_rect(avail, Sense::hover());
        let painter = ui.painter_at(avail);
        // The time since the last frame, as it really passed: egui's
        // stable_dt is only a guess (a 60th of a second) whenever the app
        // waits for its frame-rate limit, which slowed the 3D world (wind,
        // posture, camera) to half speed at 30 fps.
        let dt = ui.ctx().input(|i| i.unstable_dt as f64).clamp(0.0, 0.1);
        // Without a trainer, a notice on the view leads to Devices.
        let view_3d = self.store.settings.view_3d;
        let chart_h = 104.0;
        let board = Rect::from_min_max(
            Pos2::new(avail.min.x, avail.min.y + controls.y + 10.0),
            Pos2::new(avail.max.x, avail.max.y - chart_h - 8.0),
        );
        if self.trainer_link().is_none() {
            let banner = ui.interact(
                Self::banner_rect(if view_3d { avail } else { board }, view_3d),
                ui.scope_id().with("trainer-banner"),
                Sense::click(),
            );
            if banner
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.tab = Tab::Devices;
            }
        }
        if !view_3d {
            // Numbers above, the workout or the road below.
            let chart_rect =
                Rect::from_min_max(Pos2::new(avail.min.x, avail.max.y - chart_h), avail.max);
            let bar = Rect::from_min_size(
                Pos2::new(avail.center().x - controls.x / 2.0, avail.top()),
                controls,
            );
            painter.rect_filled(bar, CornerRadius::same(14), CARD);
            self.show_finished();
            self.dashboard(&painter, board);
            self.ride_profile(&painter, chart_rect, Some(CARD));
            self.hide_finished();
            self.controls_panel(ui.ctx(), bar.center_top(), avail.width());
            self.reaction_bar(
                ui.ctx(),
                bar.center_bottom() + Vec2::new(0.0, 6.0),
                avail.width(),
            );
            return;
        }

        // The 3D world fills the screen; the HUD floats over it on glass.
        let view = avail;
        if let Some(e) = self.gpu.error().filter(|_| !self.gpu_reported) {
            self.gpu_reported = true;
            self.log_line(format!("3D graphics: {e}"));
            self.notify("Using the simple 3D view (the detailed one is not supported here — see the log in Devices)");
        }
        self.swing_camera(dt);
        // The ride just finished stays on screen (where you stopped, and
        // its numbers) while it can be resumed.
        self.show_finished();
        let riders = self.scene_riders();
        let mut scene = Self::scene_of(
            &self.worn,
            &self.routes[self.route_idx],
            riders,
            self.still,
            dt,
            self.store.settings.camera,
        );
        scene.cap = self.cap_arg;
        scene.swing = self.cam_swing;
        let plan = self.hud_plan(view, controls);
        let gpu = self.store.settings.gpu_3d && self.gpu_capable && self.gpu.error().is_none();
        let clip = painter.with_clip_rect(view);
        if gpu {
            let s = &self.store.settings;
            // `--quality` (this run only) sets the level and its graphics.
            let (level, graphics) = match self.quality_arg {
                Some(q) => (q, q.graphics()),
                None => (s.gfx_quality, s.graphics()),
            };
            let scale = match s.resolution {
                0 => level.render_scale(),
                pct => pct as f32 / 100.0,
            };
            self.gpu.draw(
                &clip,
                view,
                &scene,
                crate::gfx::Detail {
                    level,
                    graphics,
                    render_scale: scale,
                },
                &plan.glass(),
            );
            // A card over the view until the route's land is built (else
            // the road would stand alone, or in the last route's land),
            // fading as the land comes in.
            self.land_cover = if self.gpu.land_ready() {
                (self.land_cover - dt as f32 / LAND_FADE).max(0.0)
            } else {
                1.0
            };
            if self.land_cover > 0.0 {
                let name = &self.routes[self.route_idx].name;
                let time = ui.ctx().input(|i| i.time);
                land_card(&clip, view, name, self.land_cover, time);
                ui.ctx().request_repaint();
            }
            if self.bench.is_some() {
                let gpu_ms = self.gpu.gpu_ms();
                let size = (
                    view.width() * ui.ctx().pixels_per_point(),
                    view.height() * ui.ctx().pixels_per_point(),
                );
                self.bench_frame(ui.ctx(), gpu_ms, size, scale);
            }
        } else {
            self.world.draw(&clip, view, &scene);
        }
        self.hud(&painter, view, &plan, gpu && self.gpu.frosts_glass());
        self.hide_finished();
        self.fork_hud_input(ui, &plan);
        self.controls_panel(ui.ctx(), plan.controls.center_top(), plan.middle);
        self.reaction_bar(
            ui.ctx(),
            plan.controls.center_bottom() + Vec2::new(0.0, 6.0),
            view.width(),
        );
        if self.ride.state == ride::State::Ready {
            self.beside_panel(ui.ctx());
            self.bots_card(ui.ctx());
            self.tired_banner(ui, true);
        }
    }

    /// The workout's steps, or the road's elevation where there is no workout.
    pub(super) fn ride_profile(&self, painter: &egui::Painter, rect: Rect, bg: Option<Color32>) {
        if self.ride.mode == Mode::Workout && !self.ride.segs.is_empty() {
            let p: Vec<(f32, f32)> = self
                .ride
                .samples
                .iter()
                .map(|s| (s.elapsed, s.power))
                .collect();
            let progress =
                (self.ride.state != ride::State::Ready).then_some(self.ride.workout_time() as f32);
            charts::workout_profile(
                painter,
                rect,
                &self.ride.segs,
                self.store.settings.ftp,
                self.ride.intensity,
                progress,
                &p,
                bg,
            );
        } else {
            charts::elevation_profile(
                painter,
                rect,
                &self.routes[self.route_idx],
                Some(self.ride.route_pos()),
                bg,
                self.store.settings.units,
            );
        }
    }

    /// You, and whoever you ride with, for the 3D views.
    pub(super) fn scene_riders(&self) -> Vec<Figure> {
        let worn = crate::group::me::kit_from(&self.worn);
        let [r, g, b] = worn.jersey;
        // Whoever is behind moves into the other's line to draft: from
        // 15 m back, but never on top of them when level.
        // Your lane is on your side of the road (which side is a setting);
        // it crosses to the other side with the camera as you turn round.
        let side = self.store.settings.side().sign() * self.cam_swing.cos();
        let (mut mine, mut theirs) = (
            crate::world::LANE * side,
            crate::world::COMPANION_LANE * side,
        );
        if let Some(gap) = self
            .ride
            .companion_gap()
            .filter(|_| self.store.settings.drafting)
        {
            let smooth = |a: f64, b: f64, x: f64| {
                let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let tuck = smooth(15.0, 7.0, gap.abs()) * smooth(1.8, 3.0, gap.abs());
            if gap > 0.0 {
                mine += (theirs - mine) * tuck;
            } else {
                theirs += (mine - theirs) * tuck;
            }
        }
        // The same tuck behind the rider you draft, if it saves more than
        // the pacer does.
        // A workout takes no shelter, so no tuck either.
        if let Some(pack) = self
            .pack
            .filter(|_| self.store.settings.draft_others && self.ride.mode != Mode::Workout)
        {
            let behind = self
                .ride
                .companion_gap()
                .filter(|_| self.store.settings.drafting)
                .map_or(0.0, ride::draft_saving);
            if ride::draft_saving(pack.gap) > behind {
                let smooth = |a: f64, b: f64, x: f64| {
                    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let tuck = smooth(15.0, 7.0, pack.gap) * smooth(1.8, 3.0, pack.gap);
                mine += (pack.lateral - mine) * tuck;
            }
        }
        // Others see a workout marker on you; so do you, on your own tag.
        let shared_workout = self.group.active() && self.ride.on_workout();
        let mut riders = vec![Figure {
            key: crate::world::YOU,
            d: self.ride.route_pos(),
            back: self.ride.going_back,
            lateral: mine,
            crank: self.ride.crank_angle,
            speed: self.ride.speed,
            effort: self.ride.effort,
            pedalling: self.ride.pedalling,
            jersey: Color32::from_rgb(r, g, b),
            kit: Some([worn.helmet, worn.gloves, worn.socks, worn.shoes]),
            paint: Some(worn.frame),
            bike: Some(crate::group::bike_of(worn.bike)),
            look: crate::group::look_of(&worn),
            tag: shared_workout.then(|| "You".to_string()),
            tag_alpha: None,
            bubble: None,
            workout: shared_workout,
        }];
        if let Some(gap) = self.ride.companion_gap() {
            let (jersey, tag) = match &self.ride.companion {
                Some(ride::Companion::Pacer(p)) => {
                    (self.pacer_jersey(), format!("Pacer · {:.0} W", p.watts))
                }
                Some(ride::Companion::Ghost(gh)) => (
                    Color32::from_rgb(200, 232, 255),
                    format!("Ghost · {}", gh.label.split(',').next().unwrap_or("")),
                ),
                None => unreachable!(),
            };
            riders.push(Figure {
                key: crate::world::COMPANION,
                d: self
                    .ride
                    .companion_pos()
                    .unwrap_or(self.ride.route_pos() + gap),
                back: self.ride.going_back,
                lateral: theirs,
                crank: self.ride.companion_crank,
                speed: self.ride.companion_speed,
                effort: self.ride.companion_effort,
                pedalling: self.ride.companion_pedalling,
                jersey,
                kit: None,
                paint: Some([jersey.r(), jersey.g(), jersey.b()]),
                bike: None,
                look: Default::default(),
                tag: Some(tag),
                tag_alpha: None,
                bubble: None,
                workout: false,
            });
        }
        // The phone remote's Show/Hide riders button hides the others; your
        // rider, the pacer and the ghost stay.
        if !self.riders_hidden && self.others.len() > 0 {
            let others = self.others.figures(
                self.store.settings.ftp,
                &riders[0],
                self.store.settings.show_names,
            );
            riders.extend(others);
        }
        riders
    }

    /// Time of day and weather for the 3D world.
    fn sky_menu(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        let label = if s.weather == Weather::Clear {
            s.time_of_day.label().to_string()
        } else {
            format!("{} · {}", s.time_of_day.label(), s.weather.label())
        };
        let mut changed = false;
        fixed_menu(ui, 116.0, label, |ui| {
            ui.set_min_width(170.0);
            ui.label(RichText::new("Time of day").weak());
            for t in TimeOfDay::ALL {
                changed |= radio_value(ui, &mut s.time_of_day, t, t.label()).changed();
            }
            ui.separator();
            ui.label(RichText::new("Weather").weak());
            for w in Weather::ALL {
                changed |= radio_value(ui, &mut s.weather, w, w.label()).changed();
            }
            ui.separator();
            ui.label(RichText::new("Camera (C switches)").weak());
            for c in crate::world::Camera::ALL {
                changed |= radio_value(ui, &mut s.camera, c, c.label()).changed();
            }
        })
        .response
        .on_hover_text("Time of day, weather and camera");
        if changed {
            self.mark_dirty();
        }
    }

    /// "Ride with": nobody, a pacer at a fixed power, or a ghost of an
    /// earlier ride on this route.
    fn companion_menu(&mut self, ui: &mut egui::Ui) {
        let label = match &self.ride.companion {
            None => "Ride alone".to_string(),
            Some(ride::Companion::Pacer(p)) => format!("Pacer {:.0} W", p.watts),
            Some(ride::Companion::Ghost(_)) => "Ghost".to_string(),
        };
        let ghosts: Vec<(String, ride::Summary)> = self
            .ghost_candidates()
            .into_iter()
            .map(|h| (Self::ghost_label(h), h.clone()))
            .collect();
        let ftp = self.store.settings.ftp;
        let mut load = None;
        fixed_menu(ui, 116.0, label, |ui| {
            ui.set_min_width(260.0);
            if ui
                .selectable_label(self.ride.companion.is_none(), "Ride alone")
                .clicked()
            {
                self.ride.companion = None;
                ui.close();
            }
            ui.separator();
            let is_pacer = matches!(self.ride.companion, Some(ride::Companion::Pacer(_)));
            if ui
                .selectable_label(is_pacer, "Pacer at a steady power")
                .on_hover_text(
                    "Another rider holding the power you choose, with the same weight and bike",
                )
                .clicked()
                && !is_pacer
            {
                // Join at your position so a mid-ride pacer is not kilometres back.
                self.ride.companion = Some(ride::Companion::Pacer(ride::Pacer {
                    watts: ((ftp * 0.75) / 5.0).round() * 5.0,
                    distance: self.ride.distance,
                    speed: self.ride.speed,
                }));
            }
            if let Some(ride::Companion::Pacer(p)) = &mut self.ride.companion {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.add(
                        egui::DragValue::new(&mut p.watts)
                            .range(50.0..=600.0)
                            .speed(1.0)
                            .suffix(" W"),
                    );
                    ui.label(
                        RichText::new(format!("{:.0}% of FTP", p.watts / ftp.max(1.0) * 100.0))
                            .weak(),
                    );
                });
            }
            ui.separator();
            ui.label(RichText::new("Race a ghost of an earlier ride on this route").weak());
            if ghosts.is_empty() {
                ui.label(
                    RichText::new("Ride this route once (at least a kilometre) to unlock")
                        .weak()
                        .italics(),
                );
            }
            for (label, h) in &ghosts {
                let selected = matches!(&self.ride.companion,
                    Some(ride::Companion::Ghost(g)) if &g.label == label);
                let text = format!(
                    "{label}  ·  {}  ·  {}",
                    self.store
                        .settings
                        .units
                        .fmt_speed(h.distance_m / h.secs.max(1.0) as f64 * 3.6),
                    fmt_clock(h.secs as f64)
                );
                if ui.selectable_label(selected, text).clicked() {
                    load = Some(h.clone());
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Ride with a pacer or race your ghost");
        if let Some(h) = load {
            self.load_ghost(&h);
        }
    }

    /// A cadence source has reported recently.
    /// Virtual shifting is on (the setting, or `--gears` for this run).
    pub(super) fn gears_on(&self) -> bool {
        self.store.settings.virtual_shifting || self.gears_arg
    }

    /// Shift one gear up (harder) or down (easier), from the keyboard, the
    /// phone or a Zwift Click.
    pub(super) fn shift(&mut self, up: bool) {
        if !self.gears_on() {
            self.notify("Virtual shifting is off: turn it on in Settings › Riding to use gears");
            return;
        }
        let s = &mut self.store.settings;
        let gear = crate::gears::shift(s.gear, up);
        if gear != s.gear {
            s.gear = gear;
            self.mark_dirty();
        }
        // Flash even at the end of the gears, so a shift is never silent.
        self.gear_flash = Some(Instant::now());
    }

    /// A shift just happened: the gear shown flashes for a moment.
    pub(super) fn gear_flashing(&self) -> bool {
        self.gear_flash
            .is_some_and(|t| t.elapsed().as_secs_f32() < 1.2)
    }

    /// The gear as shown on the ride screen and the phone, with a short
    /// note when the gears are not setting the trainer: (text, note, warn).
    pub(super) fn gear_status(&self) -> Option<(String, Option<&'static str>, bool)> {
        if !self.gears_on() {
            return None;
        }
        let label = crate::gears::label(self.store.settings.gear);
        Some(match self.ride.gearing {
            ride::Gearing::Erg => (label, Some("resting in ERG"), false),
            ride::Gearing::NoCadence => (label, Some("no cadence"), true),
            ride::Gearing::Off | ride::Gearing::Driving => (label, None, false),
        })
    }

    pub(super) fn has_cadence(&self) -> bool {
        self.metrics
            .cadence_seen
            .is_some_and(|t| t.elapsed().as_secs() < 30)
    }

    fn speed_label(&self) -> &'static str {
        if self.ride.speed_from_trainer {
            "SPEED · trainer"
        } else {
            "SPEED · virtual"
        }
    }

    fn source_name(&self, m: &Option<Metric>) -> Option<String> {
        let m = m.as_ref().filter(|m| m.is_fresh())?;
        Some(
            self.links
                .get(&m.src)
                .map(|l| l.name.clone())
                .unwrap_or_else(|| m.src.clone()),
        )
    }

    /// Numbers-first ride screen, an alternative to the 3D view.
    fn dashboard(&self, painter: &egui::Painter, rect: Rect) {
        let s = &self.store.settings;
        let ftp = s.ftp;
        painter.rect_filled(rect, 0.0, theme::BG);
        let r = rect.shrink(12.0);
        let gap = 10.0;
        let h1 = r.height() * 0.28;
        let h2 = r.height() * 0.19;
        let h3 = r.height() * 0.13;
        let row = |y: f32, h: f32, n: usize| -> Vec<Rect> {
            let w = (r.width() - gap * (n - 1) as f32) / n as f32;
            (0..n)
                .map(|i| {
                    Rect::from_min_size(
                        Pos2::new(r.left() + i as f32 * (w + gap), y),
                        Vec2::new(w, h),
                    )
                })
                .collect()
        };
        let sub = |rect: Rect, text: String, c: Color32| {
            painter.text(
                rect.right_top() + Vec2::new(-12.0, 8.0),
                Align2::RIGHT_TOP,
                text,
                FontId::proportional(13.0),
                c,
            );
        };
        let dash = || theme::NO_VALUE.to_string();
        let grey = Color32::from_gray(150);

        // Row 1: the big four.
        let power = self.metrics.power3s();
        let target = self.ride.target_watts(ftp);
        let grade = self.ride.road_grade(&self.routes[self.route_idx]);
        let tiles = row(r.top(), h1, 4);
        let pcol = power
            .map(|p| charts::zone_color(p / ftp))
            .unwrap_or(Color32::GRAY);
        tile(
            painter,
            tiles[0],
            "POWER · 3 s",
            &power.map(|p| format!("{p:.0}")).unwrap_or_else(dash),
            "W",
            theme::measure::POWER,
        );
        if let Some(p) = power {
            sub(
                tiles[0],
                format!(
                    "{} · {:.1} W/kg",
                    charts::zone_name(p / ftp),
                    p / s.rider_kg.max(1.0)
                ),
                pcol,
            );
        }
        if let Some(t) = target {
            tile(
                painter,
                tiles[1],
                "TARGET",
                &format!("{t:.0}"),
                "W",
                theme::measure::POWER,
            );
            // Its zone in the note, as the power tile's; or, while a low
            // cadence eases it, what the trainer asks for instead.
            if let Some(e) = self.ride.eased_watts(ftp) {
                sub(tiles[1], format!("eased to {e:.0} · spin up"), theme::WARN);
            } else {
                sub(
                    tiles[1],
                    format!("{:.0}% FTP", t / ftp * 100.0),
                    charts::zone_color(t / ftp),
                );
            }
        } else {
            let g = if self.ride.mode == Mode::Slope {
                self.ride.manual_grade as f64
            } else {
                grade
            };
            tile(
                painter,
                tiles[1],
                "GRADE",
                &text::signed(g as f32, 1),
                "%",
                theme::measure::CLIMB,
            );
        }
        let cadence_tile = self.has_cadence();
        if cadence_tile {
            tile(
                painter,
                tiles[2],
                "CADENCE",
                &fresh(&self.metrics.cadence)
                    .map(|c| format!("{c:.0}"))
                    .unwrap_or_else(dash),
                "rpm",
                theme::measure::CADENCE,
            );
            if let Some(t) = self.ride.target_cadence() {
                let live = fresh(&self.metrics.cadence);
                sub(
                    tiles[2],
                    format!("target {t:.0} rpm"),
                    charts::cadence_colour(live, t),
                );
            } else if let Some(src) = self.source_name(&self.metrics.cadence) {
                sub(tiles[2], src, grey);
            }
        } else {
            tile(
                painter,
                tiles[2],
                self.speed_label(),
                &format!(
                    "{:.1}",
                    self.store.settings.units.speed(self.ride.speed * 3.6)
                ),
                self.store.settings.units.speed_unit(),
                theme::measure::SPEED,
            );
        }
        let hr = fresh(&self.metrics.hr);
        let hr_col = hr
            .map(|h| charts::hr_zone_color(s.hr_zones().zone(h)))
            .unwrap_or(Color32::from_rgb(230, 70, 80));
        tile(
            painter,
            tiles[3],
            "HEART RATE",
            &hr.map(|c| format!("{c:.0}")).unwrap_or_else(dash),
            "bpm",
            theme::measure::HEART,
        );
        if let Some(h) = hr {
            let z = s.hr_zones().zone(h);
            let share = match s.hr_basis {
                crate::store::HrBasis::Threshold if s.lthr > 0.0 => {
                    format!("{:.0}% threshold", h / s.lthr * 100.0)
                }
                _ => format!("{:.0}% max", h / s.max_hr * 100.0),
            };
            sub(
                tiles[3],
                format!("{} · {share}", charts::HR_ZONE_NAMES[z]),
                hr_col,
            );
        }

        // Row 2: interval / ride status.
        let y2 = r.top() + h1 + gap;
        let panel = Rect::from_min_size(Pos2::new(r.left(), y2), Vec2::new(r.width(), h2));
        painter.rect_filled(panel, CornerRadius::same(8), theme::CARD);
        let big = FontId::proportional((h2 * 0.36).min(56.0));
        let small = FontId::proportional(14.0);
        let t = self.ride.workout_time() as f32;
        let left = panel.left_center() + Vec2::new(18.0, 0.0);
        let mid = panel.center();
        let right = panel.right_center() - Vec2::new(18.0, 0.0);
        let bar = |frac: f32, col: Color32| {
            let b = Rect::from_min_size(
                Pos2::new(panel.left() + 18.0, panel.bottom() - 16.0),
                Vec2::new(panel.width() - 36.0, 6.0),
            );
            painter.rect_filled(b, 3.0, Color32::from_white_alpha(25));
            painter.rect_filled(
                Rect::from_min_size(
                    b.min,
                    Vec2::new(b.width() * frac.clamp(0.0, 1.0), b.height()),
                ),
                3.0,
                col,
            );
        };
        match (&self.ride.workout, self.ride.mode) {
            (Some(w), Mode::Workout) if self.ride.workout_done() => {
                painter.text(
                    mid,
                    Align2::CENTER_CENTER,
                    "Workout complete!",
                    big,
                    Color32::from_rgb(120, 220, 140),
                );
                painter.text(
                    mid + Vec2::new(0.0, h2 * 0.32),
                    Align2::CENTER_CENTER,
                    if self.keep_riding {
                        format!("{} — keep spinning to cool down, then press Finish", w.name)
                    } else {
                        format!("{} — well done", w.name)
                    },
                    small.clone(),
                    Color32::from_gray(200),
                );
            }
            (Some(w), Mode::Workout) => {
                if let Some(i) = workout::segment_index(&self.ride.segs, t) {
                    let seg = self.ride.segs[i];
                    let now = seg.with_cadence(
                        if seg.free {
                            "Free ride".to_string()
                        } else {
                            format!("{:.0} W", seg.at(t) * self.ride.intensity * ftp)
                        },
                        "  ·  ",
                    );
                    painter.text(
                        left - Vec2::new(0.0, h2 * 0.22),
                        Align2::LEFT_CENTER,
                        format!("{}  ·  interval {}/{}", w.name, i + 1, self.ride.segs.len()),
                        small.clone(),
                        Color32::from_gray(190),
                    );
                    painter.text(
                        left + Vec2::new(0.0, h2 * 0.08),
                        Align2::LEFT_CENTER,
                        now,
                        big.clone(),
                        Color32::WHITE,
                    );
                    painter.text(
                        mid - Vec2::new(0.0, h2 * 0.22),
                        Align2::CENTER_CENTER,
                        "INTERVAL TIME LEFT",
                        small.clone(),
                        Color32::from_gray(160),
                    );
                    painter.text(
                        mid + Vec2::new(0.0, h2 * 0.08),
                        Align2::CENTER_CENTER,
                        fmt_clock((seg.end() - t).ceil() as f64),
                        big.clone(),
                        Color32::WHITE,
                    );
                    let next = self.ride.next_step(i, ftp);
                    painter.text(
                        right - Vec2::new(0.0, h2 * 0.18),
                        Align2::RIGHT_CENTER,
                        next.unwrap_or_else(|| "Last interval".into()),
                        small.clone(),
                        Color32::from_gray(210),
                    );
                    // The XP so far shares the line with the time left (the
                    // notes about what is to come are on the HUD).
                    let mut edge = right;
                    if let Some(xp) = self.live_xp() {
                        let said = painter.text(
                            right + Vec2::new(0.0, h2 * 0.1),
                            Align2::RIGHT_CENTER,
                            if xp.earns {
                                format!("Ride XP so far {}", crate::xp::fmt_xp(xp.earned))
                            } else {
                                "No XP on demo".to_string()
                            },
                            small.clone(),
                            theme::ACCENT,
                        );
                        edge = Pos2::new(said.left() - 14.0, right.y);
                    }
                    painter.text(
                        edge + Vec2::new(0.0, h2 * 0.1),
                        Align2::RIGHT_CENTER,
                        format!(
                            "Workout left {}",
                            fmt_clock((w.duration() - t).ceil() as f64)
                        ),
                        small.clone(),
                        Color32::from_gray(160),
                    );
                    let col = if seg.free {
                        Color32::GRAY
                    } else {
                        charts::zone_color(seg.at(t))
                    };
                    bar((t - seg.start) / seg.secs, col);
                }
            }
            (_, Mode::HeartRate) => {
                let c = self.ride.hr_control;
                let hr = fresh(&self.metrics.hr);
                painter.text(
                    left - Vec2::new(0.0, h2 * 0.22),
                    Align2::LEFT_CENTER,
                    "TARGET HEART RATE",
                    small.clone(),
                    Color32::from_gray(190),
                );
                painter.text(
                    left + Vec2::new(0.0, h2 * 0.08),
                    Align2::LEFT_CENTER,
                    format!("{:.0} bpm", c.target_bpm),
                    big.clone(),
                    Color32::WHITE,
                );
                painter.text(
                    mid - Vec2::new(0.0, h2 * 0.22),
                    Align2::CENTER_CENTER,
                    "POWER HELD",
                    small.clone(),
                    Color32::from_gray(160),
                );
                painter.text(
                    mid + Vec2::new(0.0, h2 * 0.08),
                    Align2::CENTER_CENTER,
                    c.power.map(|p| format!("{p:.0} W")).unwrap_or("—".into()),
                    big.clone(),
                    Color32::WHITE,
                );
                let note = match hr {
                    Some(h) if (h - c.target_bpm).abs() <= 3.0 => "On target".to_string(),
                    Some(h) if h < c.target_bpm => {
                        format!("{:.0} bpm below — easing power up", c.target_bpm - h)
                    }
                    Some(h) => format!("{:.0} bpm above — easing power down", h - c.target_bpm),
                    None => "No heart rate signal — holding power".to_string(),
                };
                painter.text(
                    right,
                    Align2::RIGHT_CENTER,
                    note,
                    small.clone(),
                    Color32::from_gray(210),
                );
                if let Some(h) = hr {
                    let col = charts::hr_zone_color(s.hr_zones().zone(h));
                    bar((h / c.target_bpm.max(1.0)).min(1.2) / 1.2, col);
                }
            }
            _ => {
                let route = &self.routes[self.route_idx];
                let units = self.store.settings.units;
                // Laps count the distance ridden, so turning round across the line
                // never takes a lap away.
                let lap = (self.ride.distance / route.length).floor() as u32 + 1;
                let along = route.along(self.ride.route_pos()).min(route.length);
                // Laps of a loop; point to point, the way to the finish.
                // The grade has its own tile above, so this row says where
                // you are on the route instead. After a U-turn the line and
                // the start are back the way the route runs.
                let to_line = if self.ride.going_back {
                    along
                } else {
                    route.length - along
                };
                let (stage, to_go) = if route.is_loop() {
                    (
                        format!("Lap {lap}"),
                        format!("{} to the line", units.fmt_ride_distance(to_line)),
                    )
                } else if self.ride.going_back {
                    (
                        "Back to the start".to_string(),
                        format!("{} to go", units.fmt_ride_distance(along)),
                    )
                } else if self.ride.route_pos() < route.length {
                    (
                        "To the finish".to_string(),
                        format!("{} to go", units.fmt_ride_distance(route.length - along)),
                    )
                } else {
                    (
                        "Finished the route".to_string(),
                        format!(
                            "{} past the line",
                            units.fmt_ride_distance(self.ride.route_pos() - route.length)
                        ),
                    )
                };
                // With virtual shifting, the gear (and why it rests, if so).
                let gear = self.gear_status();
                let geared = gear
                    .as_ref()
                    .map(|(l, n, _)| match n {
                        Some(n) => format!(" · {l} ({n})"),
                        None => format!(" · {l}"),
                    })
                    .unwrap_or_default();
                let mode = if self.ride.mode == Mode::Slope {
                    format!("Manual slope{geared}")
                } else {
                    let felt = match self.ride.trainer_setting() {
                        Some(devices::Control::Grade(g)) => {
                            format!(" · trainer set to {}%", text::signed(g, 1))
                        }
                        _ => String::new(),
                    };
                    format!(
                        "Free ride · difficulty {:.0}%{felt}{geared}",
                        s.difficulty * 100.0
                    )
                };
                let colour = match gear {
                    Some((_, _, true)) => theme::WARN,
                    Some(_) if self.gear_flashing() => theme::ACCENT,
                    _ => Color32::from_gray(190),
                };
                painter.text(
                    left - Vec2::new(0.0, h2 * 0.22),
                    Align2::LEFT_CENTER,
                    mode,
                    small.clone(),
                    colour,
                );
                painter.text(
                    left + Vec2::new(0.0, h2 * 0.08),
                    Align2::LEFT_CENTER,
                    stage,
                    big.clone(),
                    Color32::WHITE,
                );
                painter.text(
                    mid - Vec2::new(0.0, h2 * 0.22),
                    Align2::CENTER_CENTER,
                    units.route_name(&route.name),
                    small.clone(),
                    Color32::from_gray(160),
                );
                painter.text(
                    mid + Vec2::new(0.0, h2 * 0.08),
                    Align2::CENTER_CENTER,
                    to_go,
                    big.clone(),
                    Color32::WHITE,
                );
                bar(
                    (along / route.length) as f32,
                    Color32::from_rgb(90, 150, 100),
                );
            }
        }
        if self.showing_finished {
            // The ride just finished, under its Resume card: no start hint
            // or PAUSED peeking out above the card.
        } else if self.ride.state == ride::State::Ready {
            painter.text(
                panel.center_top() + Vec2::new(0.0, 10.0),
                Align2::CENTER_TOP,
                self.start_hint(if self.practice() {
                    "Practice ride with the simulated trainer, not saved  ·  \
                     Press Start (or Space) when you're ready"
                } else {
                    "Press Start (or Space) when you're ready"
                }),
                small.clone(),
                Color32::from_rgb(240, 200, 90),
            );
        } else if self.ride.state == ride::State::Paused {
            painter.text(
                panel.center_top() + Vec2::new(0.0, 10.0),
                Align2::CENTER_TOP,
                "PAUSED",
                FontId::proportional(18.0),
                Color32::from_rgb(240, 200, 90),
            );
        }

        // Row 3: ride totals.
        let y3 = y2 + h2 + gap;
        let p = self.ride.power_series();
        let hrs: Vec<f32> = self
            .ride
            .samples
            .iter()
            .filter_map(|s| s.hr)
            .filter(|h| *h > 0.0)
            .collect();
        let avg_hr = (!hrs.is_empty()).then(|| hrs.iter().sum::<f32>() / hrs.len() as f32);
        // `+ 0.0` turns the empty sum's -0.0 into 0.0 so it never shows as "-0".
        let kj = p.iter().sum::<f32>() / 1000.0 + 0.0;
        let tiles = row(y3, h3, 6);
        tile(
            painter,
            tiles[0],
            "TIME",
            &fmt_clock(self.ride.elapsed),
            "",
            theme::measure::TIME,
        );
        // Before the start the hint above says so.
        if self.practice() && self.ride.state != ride::State::Ready {
            sub(tiles[0], "Practice, not saved".into(), theme::WARN);
        }
        tile(
            painter,
            tiles[1],
            // Leave room for the companion's gap beside the caption.
            if self.ride.companion.is_some() {
                "DIST"
            } else {
                "DISTANCE"
            },
            &self.store.settings.units.ride_distance(self.ride.distance),
            self.store.settings.units.distance_unit(),
            theme::measure::DISTANCE,
        );
        if let Some((title, value, unit, col)) = self.companion_status() {
            let who = title.split(' ').next().unwrap_or("").to_lowercase();
            sub(tiles[1], format!("{who} {value} {unit}"), col);
        }
        if cadence_tile {
            tile(
                painter,
                tiles[2],
                self.speed_label(),
                &format!(
                    "{:.1}",
                    self.store.settings.units.speed(self.ride.speed * 3.6)
                ),
                self.store.settings.units.speed_unit(),
                theme::measure::SPEED,
            );
        } else {
            tile(
                painter,
                tiles[2],
                "CLIMBED",
                &if self.ride.shows_climbing() {
                    format!("{:.0}", self.store.settings.units.height(self.ride.ascent))
                } else {
                    "—".to_string()
                },
                if self.ride.shows_climbing() {
                    self.store.settings.units.height_unit()
                } else {
                    ""
                },
                theme::measure::CLIMB,
            );
        }
        tile(
            painter,
            tiles[3],
            "AVG POWER",
            &if p.is_empty() {
                dash()
            } else {
                format!("{:.0}", self.ride.avg_power())
            },
            "W",
            theme::measure::POWER,
        );
        tile(
            painter,
            tiles[4],
            "NORMALIZED",
            &if p.is_empty() {
                dash()
            } else {
                format!("{:.0}", workout::normalized_power(&p))
            },
            "W",
            theme::measure::POWER,
        );
        tile(
            painter,
            tiles[5],
            "AVG HR / ENERGY",
            // Without heart rate, the energy alone; dashes before any.
            &match avg_hr {
                Some(h) => format!("{h:.0} · {kj:.0}"),
                None if p.is_empty() => dash(),
                None => format!("{kj:.0}"),
            },
            if avg_hr.is_some() { "bpm · kJ" } else { "kJ" },
            theme::measure::HEART,
        );

        // Row 4: live chart.
        let y4 = y3 + h3 + gap;
        let chart = Rect::from_min_max(Pos2::new(r.left(), y4), r.max);
        let target: Vec<Option<f32>> = self
            .ride
            .samples
            .iter()
            .map(|s| {
                if self.ride.mode != Mode::Workout {
                    return None;
                }
                workout::target_at(&self.ride.segs, s.elapsed)
                    .filter(|t| !t.1)
                    .map(|t| (t.0 * self.ride.intensity * ftp).round())
            })
            .collect();
        let hr: Vec<Option<f32>> = self
            .ride
            .samples
            .iter()
            .map(|s| s.hr.filter(|h| *h > 0.0))
            .collect();
        charts::live_chart(painter, chart, &p, &target, &hr, ftp, 600, theme::CARD);
        self.trainer_warning(painter, Self::banner_rect(rect, false));
    }
}

/// Seconds the card over the 3D view takes to fade once the land is built.
const LAND_FADE: f32 = 0.35;

/// The card over the 3D view while the route's land is built: the route's
/// name and three dots that pulse in turn, `cover` of the way opaque.
fn land_card(painter: &egui::Painter, rect: Rect, route: &str, cover: f32, time: f64) {
    let fade = |c: Color32| c.gamma_multiply(cover);
    painter.rect_filled(rect, CornerRadius::ZERO, fade(theme::BG));
    let c = rect.center();
    painter.text(
        c - Vec2::new(0.0, 22.0),
        Align2::CENTER_CENTER,
        route,
        theme::bold(26.0),
        fade(theme::TEXT),
    );
    painter.text(
        c + Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        "Laying out the land",
        theme::medium(14.0),
        fade(theme::TEXT_DIM),
    );
    for k in 0..3 {
        let phase = (time * 2.4 - k as f64 * 0.45).rem_euclid(std::f64::consts::TAU);
        let glow = 0.35 + 0.65 * (0.5 + 0.5 * phase.sin()) as f32;
        painter.circle_filled(
            c + Vec2::new((k as f32 - 1.0) * 14.0, 42.0),
            3.5,
            fade(theme::ACCENT.gamma_multiply(glow)),
        );
    }
}
