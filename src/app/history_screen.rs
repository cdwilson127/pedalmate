//! The History tab and the window showing one saved ride.

use super::*;

/// What a click on a ride in History asks for.
enum RowAction {
    None,
    Open,
    Upload,
    ShowFile,
    Delete,
}

impl App {
    pub(super) fn history_tab(&mut self, ui: &mut egui::Ui) {
        let mut open: Option<usize> = None;
        let mut upload: Option<(String, String)> = None;
        let mut delete = None;
        let mut show_file = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("History")
                    .size(22.0)
                    .strong()
                    .color(Color32::from_gray(235)),
            );
            help_tip(
                ui,
                "Every ride you finish, newest first. Click one for its charts and zones. Each \
                 is also saved as a .tcx file you can upload to Strava, intervals.icu, \
                 TrainingPeaks or GoldenCheetah; trends and totals are in Progress.",
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Open folder")
                    .on_hover_text(self.paths.activities.display().to_string())
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&self.paths.activities);
                    crate::platform::open(&self.paths.activities);
                }
            });
        });
        ui.add_space(10.0);
        if self.store.history.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No rides yet").size(18.0));
                ui.label(
                    RichText::new("Your rides show here once you press Finish.")
                        .color(theme::TEXT_DIM),
                );
            });
            return;
        }
        let units = self.store.settings.units;
        let icu = self.icu_creds.is_set();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Clear of the scroll bar floating over the right edge.
                ui.set_max_width(ui.available_width() - 14.0);
                let wide = ui.available_width() > 1150.0;
                // Newest first, a card for each month.
                let order: Vec<usize> = (0..self.store.history.len()).rev().collect();
                for month in order.chunk_by(|&a, &b| {
                    let (x, y) = (&self.store.history[a].start, &self.store.history[b].start);
                    (x.year(), x.month()) == (y.year(), y.month())
                }) {
                    let first = &self.store.history[month[0]];
                    let secs: f32 = month.iter().map(|&i| self.store.history[i].secs).sum();
                    let km: f64 = month
                        .iter()
                        .map(|&i| self.store.history[i].distance_m)
                        .sum();
                    let tss: f32 = month.iter().map(|&i| self.store.history[i].tss).sum();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(first.start.format("%B %Y").to_string())
                                .font(theme::semibold(16.0))
                                .color(theme::TEXT),
                        );
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let dot = || RichText::new("  ·  ").color(theme::TEXT_FAINT);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(match month.len() {
                                1 => "1 ride".to_string(),
                                n => format!("{n} rides"),
                            })
                            .color(theme::TEXT_FAINT),
                        );
                        ui.label(dot());
                        ui.label(RichText::new(text::total(secs)).color(theme::measure::TIME));
                        ui.label(dot());
                        ui.label(
                            RichText::new(units.fmt_distance(km, 0))
                                .color(theme::measure::DISTANCE),
                        );
                        ui.label(dot());
                        ui.label(
                            RichText::new(format!("{tss:.0} TSS")).color(theme::measure::LOAD),
                        );
                    });
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(CARD)
                        .corner_radius(14)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (k, &i) in month.iter().enumerate() {
                                if k > 0 {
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
                                let h = &self.store.history[i];
                                match self.history_row(ui, h, wide, icu) {
                                    RowAction::Open => open = Some(i),
                                    RowAction::Upload => {
                                        upload = Some((h.file.clone(), h.name.clone()))
                                    }
                                    RowAction::ShowFile => show_file = Some(h.file.clone()),
                                    RowAction::Delete => delete = Some(i),
                                    RowAction::None => {}
                                }
                            }
                        });
                    ui.add_space(18.0);
                }
            });
        if let Some(i) = open {
            let summary = self.store.history[i].clone();
            let activity = std::fs::read_to_string(&summary.file)
                .map_err(|e| format!("Could not open {}: {e}", summary.file))
                .and_then(|x| crate::activity::parse_tcx(&x).map_err(|e| e.to_string()));
            self.details = Some(RideDetails { summary, activity });
        }
        if let Some(file) = show_file {
            let dir = Path::new(&file)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default();
            crate::platform::open(dir);
        }
        if let Some(i) = delete {
            self.modal = Some(Modal::ConfirmDelete(i));
        }
        if let Some((file, name)) = upload {
            self.icu_upload(file, name);
        }
    }

    /// One ride in History: its date, name (and anything it measured), its
    /// figures and zones, where it was uploaded, and a menu. Clicking it
    /// opens the ride.
    fn history_row(
        &self,
        ui: &mut egui::Ui,
        h: &ride::Summary,
        wide: bool,
        icu: bool,
    ) -> RowAction {
        let units = self.store.settings.units;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
        let mut action = if resp.clicked() {
            RowAction::Open
        } else {
            RowAction::None
        };
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        // A painter of its own, so buttons can be added beside the painting.
        let painter = ui.painter().clone();
        let p = &painter;
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(7));
        }
        let cy = rect.center().y;
        super::home_screen::day_badge(p, Pos2::new(rect.left() + 8.0, cy), h.start.date_naive());

        // On the right, from the edge in: the menu, uploads, zones, figures.
        let mut right = rect.right() - 8.0;
        let menu = Rect::from_center_size(Pos2::new(right - 14.0, cy), Vec2::new(28.0, 28.0));
        right = menu.left() - 10.0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(menu));
        child.menu_button(RichText::new("⋯").size(16.0), |ui| {
            if ui.button("Show the file").on_hover_text(&h.file).clicked() {
                action = RowAction::ShowFile;
                ui.close();
            }
            if ui
                .button(RichText::new("Delete ride…").color(theme::BAD))
                .on_hover_text(format!("Its file goes to the {TRASH}"))
                .clicked()
            {
                action = RowAction::Delete;
                ui.close();
            }
        });
        // Uploads: a tick where it went, or a button to send it.
        let status_w = 118.0;
        let status = Rect::from_min_max(
            Pos2::new(right - status_w, rect.top()),
            Pos2::new(right, rect.bottom()),
        );
        right = status.left() - 14.0;
        let mut lines: Vec<(&str, Color32)> = Vec::new();
        if h.icu_id.is_some() {
            lines.push(("✓ intervals.icu", theme::GOOD));
        }
        if h.strava_id.is_some() {
            lines.push(("✓ Strava", Color32::from_rgb(252, 120, 60)));
        }
        if h.icu_id.is_none() && icu {
            let b =
                Rect::from_center_size(Pos2::new(status.center().x, cy), Vec2::new(110.0, 24.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(b));
            if child.small_button("Upload to intervals.icu").clicked() {
                action = RowAction::Upload;
            }
        } else {
            let n = lines.len() as f32;
            for (k, (text, colour)) in lines.into_iter().enumerate() {
                p.text(
                    Pos2::new(status.right(), cy + (k as f32 - (n - 1.0) / 2.0) * 17.0),
                    Align2::RIGHT_CENTER,
                    text,
                    theme::medium(12.5),
                    colour,
                );
            }
        }
        // The zones, power above heart rate.
        if wide && !h.power_zones.is_empty() {
            let z = Rect::from_min_max(
                Pos2::new(right - 120.0, cy - 8.0),
                Pos2::new(right, cy + 8.0),
            );
            charts::zone_bar(
                p,
                Rect::from_min_size(z.min, Vec2::new(z.width(), 7.0)),
                &h.power_zones,
                power_zone_color,
            );
            charts::zone_bar(
                p,
                Rect::from_min_size(z.min + Vec2::new(0.0, 9.0), Vec2::new(z.width(), 7.0)),
                &h.hr_zones,
                charts::hr_zone_color,
            );
            right = z.left() - 22.0;
        }
        // The figures, each a value over a faint label, right-aligned.
        use theme::measure as m;
        let mut figures = vec![
            ("time", text::total(h.secs), m::TIME),
            ("distance", units.fmt_distance(h.distance_m, 1), m::DISTANCE),
            ("avg power", format!("{:.0} W", h.avg_power), m::POWER),
            ("TSS", format!("{:.0}", h.tss), m::LOAD),
        ];
        if wide {
            figures.insert(3, ("NP", format!("{:.0} W", h.np), m::POWER));
            figures.push((
                "heart rate",
                h.avg_hr.map_or("—".to_string(), |v| format!("{v:.0}")),
                m::HEART,
            ));
        }
        let col = 86.0;
        for (label, value, colour) in figures.iter().rev() {
            p.text(
                Pos2::new(right, cy - 8.0),
                Align2::RIGHT_CENTER,
                value,
                theme::medium(14.5),
                *colour,
            );
            p.text(
                Pos2::new(right, cy + 11.0),
                Align2::RIGHT_CENTER,
                label,
                theme::regular(11.5),
                theme::TEXT_FAINT,
            );
            right -= col;
        }
        // The name, with what the ride measured, and when it was ridden.
        let x = rect.left() + 62.0;
        let room = (right + col - 24.0 - x).max(80.0);
        let g =
            super::home_screen::one_line(p, h.name.clone(), theme::medium(15.0), theme::TEXT, room);
        let name_w = g.size().x;
        p.galley(Pos2::new(x, cy - 10.0 - g.size().y / 2.0), g, theme::TEXT);
        let mut tx = x + name_w + 10.0;
        for (tag, c) in [
            h.ftp_estimate
                .map(|f| (format!("FTP {f:.0} W"), theme::measure::POWER)),
            h.lthr_estimate
                .map(|t| (format!("threshold HR {t:.0}"), theme::measure::HEART)),
        ]
        .into_iter()
        .flatten()
        {
            let g = p.layout_no_wrap(tag, theme::medium(11.5), c);
            let r = Rect::from_min_size(
                Pos2::new(tx, cy - 10.0 - g.size().y / 2.0 - 3.0),
                g.size() + Vec2::new(14.0, 6.0),
            );
            if r.right() > x + room {
                break;
            }
            p.rect_filled(r, CornerRadius::same(255), c.gamma_multiply(0.16));
            p.galley(r.min + Vec2::new(7.0, 3.0), g, c);
            tx = r.right() + 6.0;
        }
        let when = text::short_date_time(h.start.naive_local());
        let g = super::home_screen::one_line(p, when, theme::regular(12.5), theme::TEXT_DIM, room);
        p.galley(
            Pos2::new(x, cy + 10.0 - g.size().y / 2.0),
            g,
            theme::TEXT_DIM,
        );
        action
    }

    pub(super) fn details_window(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.details else { return };
        let mut open = true;
        let ftp = self.store.settings.ftp;
        let s = &d.summary;
        // On Strava already, on its way, or not yet (None: not connected).
        let strava = self.strava_creds.is_connected().then(|| {
            let done = self
                .store
                .history
                .iter()
                .any(|h| h.file == s.file && h.strava_id.is_some());
            (done, self.strava_pending.contains(&s.file))
        });
        let mut upload = None;
        egui::Window::new(RichText::new(&s.name).strong())
            .id(egui::Id::unique("ride-details"))
            .open(&mut open)
            .collapsible(false)
            .default_size([960.0, 640.0])
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                // Never taller than the window it sits in: scroll instead.
                let room = (ui.ctx().content_rect().height() - 110.0).max(200.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room.min(820.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(text::long_date_time(s.start.naive_local()))
                                .color(theme::TEXT_DIM),
                        );
                        ui.add_space(10.0);
                        // From the stored training load, so it matches the TSS:
                        // both use the FTP at the time of the ride.
                        let ifac = if s.secs > 0.0 {
                            (s.tss * 36.0 / s.secs).max(0.0).sqrt()
                        } else {
                            0.0
                        };
                        stat_tiles(ui, &ride_figures(s, self.store.settings.units, Some(ifac)));
                        ui.add_space(4.0);
                        match &d.activity {
                            Ok(a) => {
                                inset_card(ui, "", |ui| {
                                    let (r, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 230.0),
                                        Sense::hover(),
                                    );
                                    let targets = self.ride_targets(s, a);
                                    charts::ride_chart(
                                        ui.painter(),
                                        r,
                                        &a.samples,
                                        ftp,
                                        targets.as_deref(),
                                        theme::WELL,
                                        resp.hover_pos(),
                                    );
                                });
                                ui.columns(2, |cols| {
                                    inset_card(&mut cols[0], "Zones", |ui| zone_breakdown(ui, s));
                                    inset_card(&mut cols[1], "Best efforts", |ui| {
                                        let best = crate::activity::best_efforts(&a.samples);
                                        if best.is_empty() {
                                            ui.label(
                                                RichText::new(
                                                    "Ride longer than 5 seconds to see best efforts.",
                                                )
                                                .color(theme::TEXT_DIM),
                                            );
                                        }
                                        egui::Grid::new("best")
                                            .num_columns(3)
                                            .spacing([24.0, 7.0])
                                            .show(ui, |ui| {
                                                for (label, _, w) in best {
                                                    ui.label(label);
                                                    ui.label(
                                                        RichText::new(format!("{w:.0} W"))
                                                            .strong()
                                                            .color(theme::measure::POWER),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{:.0}% of FTP",
                                                            w / ftp.max(1.0) * 100.0
                                                        ))
                                                        .color(theme::TEXT_FAINT),
                                                    );
                                                    ui.end_row();
                                                }
                                            });
                                    });
                                });
                            }
                            Err(e) => {
                                ui.colored_label(Color32::from_rgb(240, 150, 80), e);
                            }
                        }
                        self.segment_results(ui, s);
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.button("Show the file").on_hover_text(&s.file).clicked() {
                                let dir = Path::new(&s.file)
                                    .parent()
                                    .map(|p| p.to_path_buf())
                                    .unwrap_or_default();
                                crate::platform::open(dir);
                            }
                            match strava {
                                Some((true, _)) => {
                                    ui.colored_label(theme::GOOD, "✓ On Strava");
                                }
                                Some((false, true)) => {
                                    ui.spinner();
                                    ui.label("Uploading to Strava…");
                                }
                                Some((false, false)) if ui.button("Upload to Strava").clicked() => {
                                    upload = Some(s.clone());
                                }
                                _ => {}
                            }
                        });
                    });
            });
        if let Some(s) = upload {
            self.strava_upload(&s);
        }
        if !open {
            self.details = None;
        }
    }
}

/// A ride's headline figures, as the finish window and the ride's details
/// show them: time, distance, climbing (if any), power, intensity (if
/// given), load and work, and heart rate and cadence where measured.
pub(super) fn ride_figures(
    s: &ride::Summary,
    units: crate::units::Units,
    intensity: Option<f32>,
) -> Vec<(&'static str, String, Color32)> {
    use theme::measure as m;
    let mut v = vec![
        ("Time", text::total(s.secs), m::TIME),
        ("Distance", units.fmt_distance(s.distance_m, 2), m::DISTANCE),
    ];
    // No climbing (a workout or heart rate ride): left out rather than "0 m".
    if s.ascent_m >= 0.5 {
        v.push(("Climbing", units.fmt_height(s.ascent_m), m::CLIMB));
    }
    v.push(("Avg power", format!("{:.0} W", s.avg_power), m::POWER));
    v.push(("Normalized", format!("{:.0} W", s.np), m::POWER));
    if let Some(i) = intensity {
        v.push(("Intensity", format!("{i:.2}"), m::LOAD));
    }
    v.push(("TSS", format!("{:.0}", s.tss), m::LOAD));
    v.push(("Work", format!("{:.0} kJ", s.kj), m::WORK));
    if let Some(h) = s.avg_hr {
        v.push(("Avg HR", format!("{h:.0} bpm"), m::HEART));
    }
    if let Some(h) = s.max_hr {
        v.push(("Max HR", format!("{h:.0} bpm"), m::HEART));
    }
    if let Some(c) = s.avg_cadence {
        v.push(("Cadence", format!("{c:.0} rpm"), m::CADENCE));
    }
    v
}
