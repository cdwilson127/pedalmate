//! The Progress tab, in three views: an overview (totals, fitness, riding
//! week by week and month by month), power (the power curve and FTP over
//! time) and records (your best time on each climb and lap); and a ride's
//! segment results.

use super::home_screen::Tile;
use super::*;

/// The Progress tab's views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ProgressView {
    #[default]
    Overview,
    Power,
    Records,
    Awards,
}

impl ProgressView {
    const ALL: [ProgressView; 4] = [
        ProgressView::Overview,
        ProgressView::Power,
        ProgressView::Records,
        ProgressView::Awards,
    ];

    fn title(self) -> &'static str {
        match self {
            ProgressView::Overview => "Overview",
            ProgressView::Power => "Power",
            ProgressView::Records => "Records",
            ProgressView::Awards => "Awards",
        }
    }
}

impl App {
    /// Fill in power curves for rides saved before they were recorded,
    /// a couple per frame so the screen stays responsive.
    fn backfill_curves(&mut self, ctx: &egui::Context) {
        let mut done = 0;
        for i in 0..self.store.history.len() {
            if done >= 2 {
                ctx.request_repaint();
                break;
            }
            let h = &self.store.history[i];
            if !h.best.is_empty() || h.secs < 5.0 || self.curve_failed.contains(&h.file) {
                continue;
            }
            let file = h.file.clone();
            match std::fs::read_to_string(&file)
                .ok()
                .and_then(|x| crate::activity::parse_tcx(&x).ok())
            {
                Some(a) if !a.samples.is_empty() => {
                    self.store.history[i].best = crate::progress::best_curve(&a.samples);
                    self.dirty = true;
                }
                _ => {
                    self.curve_failed.insert(file);
                }
            }
            done += 1;
        }
    }

    pub(super) fn progress_tab(&mut self, ui: &mut egui::Ui) {
        self.backfill_curves(&ui.ctx().clone());
        // The views down the side, as Settings has its pages.
        egui::Panel::left("progress-nav")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 0,
                right: 14,
                top: 6,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 8.0);
                    for view in ProgressView::ALL {
                        if ui
                            .selectable_label(
                                self.progress_view == view,
                                RichText::new(view.title()).size(15.0),
                            )
                            .clicked()
                        {
                            self.progress_view = view;
                        }
                    }
                });
            });
        let view = self.progress_view;
        egui::ScrollArea::vertical()
            .id_salt(("progress-view", view as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Clear of the scroll bar floating over the right edge.
                ui.set_max_width(ui.available_width() - 14.0);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(view.title())
                        .size(22.0)
                        .strong()
                        .color(Color32::from_gray(235)),
                );
                ui.add_space(10.0);
                match view {
                    ProgressView::Overview => self.progress_overview(ui),
                    ProgressView::Power => self.progress_power(ui),
                    ProgressView::Records => self.personal_records(ui),
                    ProgressView::Awards => self.awards_view(ui),
                }
            });
    }

    /// Totals, fitness, and riding week by week and month by month.
    fn progress_overview(&mut self, ui: &mut egui::Ui) {
        use crate::progress;
        let st = self.xp_standing();
        let to_next = match st.xp_left() {
            Some(n) => format!("{} XP to level {}", crate::xp::fmt_xp(n), st.level + 1),
            None => "Top level".to_string(),
        };
        super::widgets::level_card(
            ui,
            st,
            &format!("Level {}", st.level),
            &format!("{} XP", crate::xp::fmt_xp(st.total)),
            &to_next,
            CARD,
        );
        ui.add_space(12.0);
        self.overview_goal(ui);
        ui.add_space(12.0);
        let today = Local::now().date_naive();
        let history = &self.store.history;
        let units = self.store.settings.units;

        // Totals, and form today.
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let year_start = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
        let fit = progress::fitness(history, today, 120);
        let (ctl, atl, tsb) = fit.today();
        let total = |label: &'static str, accent: Color32, t: progress::Totals| Tile {
            label,
            value: text::total(t.secs),
            sub: format!(
                "{} · {} · {:.0} TSS",
                match t.rides {
                    1 => "1 ride".to_string(),
                    n => format!("{n} rides"),
                },
                units.fmt_distance(t.km * 1000.0, 0),
                t.tss
            ),
            bar: None,
            accent,
            value_colour: theme::measure::TIME,
        };
        let (word, form_colour) = match tsb {
            t if t > 10.0 => ("Fresh", theme::GOOD),
            t if t > -10.0 => ("Balanced", Color32::from_rgb(96, 166, 245)),
            t if t > -25.0 => ("Training hard", theme::WARN),
            _ => ("Very tired", theme::BAD),
        };

        let tiles = [
            total(
                "This week",
                theme::measure::TIME,
                progress::totals_between(history, monday, today),
            ),
            total(
                "Last 4 weeks",
                theme::measure::TIME,
                progress::totals_between(history, today - Duration::days(27), today),
            ),
            total(
                "This year",
                theme::measure::TIME,
                progress::totals_between(history, year_start, today),
            ),
            Tile {
                label: "Form today",
                value: word.to_string(),
                sub: format!(
                    "fitness {ctl:.0} · fatigue {atl:.0} · form {}",
                    text::signed(tsb, 0)
                ),
                bar: None,
                accent: form_colour,
                value_colour: form_colour,
            },
        ];
        tile_row(ui, &tiles);
        ui.add_space(14.0);

        // Fitness, fatigue and form: from a few days before your first ride
        // (a fortnight at least), to at most four months.
        let first_ride = history.iter().map(|h| h.start.date_naive()).min();
        let shown = first_ride.map_or(120, |d| {
            ((today - d).num_days() + 3).clamp(14, 120) as usize
        });
        let skip = fit.ctl.len().saturating_sub(shown + 1);
        let span_note = if shown >= 120 {
            "last 4 months".to_string()
        } else if shown >= 28 {
            format!("last {} weeks", shown / 7)
        } else {
            format!("last {shown} days")
        };
        panel(
            ui,
            "Fitness, fatigue and form",
            "Fitness: your training load over about the last six weeks. Fatigue: over the last \
             week. Form is fitness minus fatigue: above zero you are fresh, well below it tired.",
            &span_note,
            |ui| {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 180.0), Sense::hover());
                let series = if history.is_empty() {
                    vec![]
                } else {
                    vec![
                        ("Fitness", theme::measure::LOAD, fit.ctl[skip..].to_vec()),
                        ("Fatigue", theme::measure::FATIGUE, fit.atl[skip..].to_vec()),
                        ("Form", theme::TEXT, fit.tsb[skip..].to_vec()),
                    ]
                };
                // Point i is `days - i` days before today.
                let days = fit.ctl.len() - 1 - skip;
                let day = |i: usize| today - Duration::days((days - i) as i64);
                // Along the bottom: each month as it starts, or each Monday
                // where the chart is too short to start two months.
                let mut x_labels: Vec<(usize, String)> = (0..=days)
                    .filter(|&i| day(i).day() == 1)
                    .map(|i| (i, day(i).format("%b").to_string()))
                    .collect();
                if x_labels.len() < 2 {
                    x_labels = (0..=days)
                        .filter(|&i| day(i).weekday() == chrono::Weekday::Mon)
                        .map(|i| (i, text::day_month(day(i))))
                        .collect();
                }
                let describe = |i: usize| {
                    let day = today - Duration::days((days - i) as i64);
                    let rides: Vec<String> = history
                        .iter()
                        .filter(|h| h.start.date_naive() == day)
                        .map(|h| format!("{} · {:.0} TSS", h.name, h.tss))
                        .collect();
                    (text::long_date(day), rides)
                };
                charts::lines(
                    ui.painter(),
                    r,
                    &series,
                    &x_labels,
                    theme::WELL,
                    Color32::from_gray(160),
                    resp.hover_pos(),
                    &describe,
                );
            },
        );

        // Week by week, and month by month.
        let weekly = |ui: &mut egui::Ui| {
            panel(ui, "Weekly riding", "", "last 16 weeks", |ui| {
                let weeks = progress::weekly(history, today, 16);
                let items: Vec<(String, f32, String)> = weeks
                    .iter()
                    .map(|(start, t)| {
                        (
                            text::day_month(*start),
                            t.secs / 3600.0,
                            if t.secs > 0.0 {
                                format!("{:.1} h", t.secs / 3600.0)
                            } else {
                                String::new()
                            },
                        )
                    })
                    .collect();
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 200.0), Sense::hover());
                let describe = |i: usize| {
                    let (start, t) = &weeks[i];
                    let mut lines = vec![if i + 1 == weeks.len() {
                        "This week so far".to_string()
                    } else {
                        format!("Week of {}", text::short_date(*start))
                    }];
                    if t.rides == 0 {
                        lines.push("No rides".to_string());
                    } else {
                        lines.push(format!(
                            "{}  ·  {}",
                            text::total(t.secs),
                            match t.rides {
                                1 => "1 ride".to_string(),
                                n => format!("{n} rides"),
                            }
                        ));
                        lines.push(format!(
                            "{}  ·  {:.0} TSS",
                            units.fmt_distance(t.km * 1000.0, 0),
                            t.tss
                        ));
                    }
                    lines
                };
                charts::bars(
                    ui.painter(),
                    r,
                    &items,
                    // The last week is this one, still going on.
                    true,
                    theme::measure::TIME,
                    theme::WELL,
                    resp.hover_pos(),
                    &describe,
                );
            });
        };
        let monthly = |ui: &mut egui::Ui| {
            panel(ui, "Monthly totals", "", "", |ui| {
                let first = history
                    .iter()
                    .map(|h| h.start.date_naive())
                    .min()
                    .unwrap_or(today);
                let months: Vec<_> = progress::monthly(history, today, 12)
                    .into_iter()
                    .filter(|(m, _)| *m >= plan::first_of_month(first))
                    .collect();
                if months.is_empty() {
                    ui.label(RichText::new("No rides yet.").color(theme::TEXT_DIM));
                    return;
                }
                egui::Grid::new("months")
                    .striped(true)
                    .num_columns(5)
                    .spacing([26.0, 7.0])
                    // Spread across the card.
                    .min_col_width((ui.available_width() - 4.0 * 26.0) / 5.0)
                    .show(ui, |ui| {
                        for h in ["Month", "Rides", "Time", "Distance", "TSS"] {
                            ui.label(RichText::new(h).color(theme::TEXT_FAINT));
                        }
                        ui.end_row();
                        for (m, t) in months {
                            ui.label(m.format("%B %Y").to_string());
                            ui.label(t.rides.to_string());
                            ui.label(
                                RichText::new(text::total(t.secs))
                                    .strong()
                                    .color(theme::measure::TIME),
                            );
                            ui.label(
                                RichText::new(units.fmt_distance(t.km * 1000.0, 0))
                                    .color(theme::measure::DISTANCE),
                            );
                            ui.label(
                                RichText::new(format!("{:.0}", t.tss)).color(theme::measure::LOAD),
                            );
                            ui.end_row();
                        }
                    });
            });
        };
        // Side by side only where the weeks' dates have room.
        if ui.available_width() > 1500.0 {
            ui.columns(2, |cols| {
                weekly(&mut cols[0]);
                monthly(&mut cols[1]);
            });
        } else {
            weekly(ui);
            monthly(ui);
        }
    }

    /// The power curve, its key durations, and FTP over time.
    fn progress_power(&mut self, ui: &mut egui::Ui) {
        use crate::progress;
        let today = Local::now().date_naive();
        let ftp = self.store.settings.ftp;
        let history = &self.store.history;
        let all = progress::merge_curves(history.iter().map(|h| h.best.as_slice()));
        let six_weeks = today - Duration::days(42);
        let recent = progress::merge_curves(
            history
                .iter()
                .filter(|h| h.start.date_naive() >= six_weeks)
                .map(|h| h.best.as_slice()),
        );
        // The key durations: your best ever, and in the last six weeks.
        let best = |curve: &[(u32, f32)], s: u32| curve.iter().find(|p| p.0 == s).map(|p| p.1);
        let tiles: Vec<Tile> = [
            (5, "5 seconds"),
            (60, "1 minute"),
            (300, "5 minutes"),
            (1200, "20 minutes"),
            (3600, "1 hour"),
        ]
        .into_iter()
        .map(|(s, label)| Tile {
            label,
            value: best(&all, s).map_or("—".into(), |w| format!("{w:.0} W")),
            sub: match best(&recent, s) {
                Some(w) => format!("{w:.0} W in the last 6 weeks"),
                None => "none in the last 6 weeks".to_string(),
            },
            bar: None,
            accent: theme::measure::POWER,
            value_colour: theme::measure::POWER,
        })
        .collect();
        panel(
            ui,
            "Power curve",
            "Your best power for each duration, from all your rides (solid line) and from \
             the last six weeks (dashed).",
            "",
            |ui| {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 260.0), Sense::hover());
                charts::power_curve(
                    ui.painter(),
                    r,
                    &[
                        ("All time", theme::measure::POWER, false, all.clone()),
                        (
                            "Last 6 weeks",
                            // Darker, and solid (not see-through), so its
                            // dashes show over the bright line where the
                            // two are the same.
                            theme::WELL.lerp_to_gamma(theme::measure::POWER, 0.55),
                            true,
                            recent.clone(),
                        ),
                    ],
                    ftp,
                    theme::WELL,
                    resp.hover_pos(),
                );
            },
        );
        if !all.is_empty() {
            tile_row(ui, &tiles);
            ui.add_space(14.0);
        }
        let mut entries = self.store.ftp_history.clone();
        let mut remove = None;
        let mut edited = false;
        panel(
            ui,
            "FTP history",
            "Each change to your FTP, from a test or in Settings › Profile. Correct one that \
             was wrong, or remove it; removing the latest sets your FTP back to the one \
             before.",
            "",
            |ui| {
                if entries.len() < 2 {
                    ui.label(
                        RichText::new(
                            "Your FTP over time shows here once it changes, for example after \
                             a ramp test.",
                        )
                        .color(theme::TEXT_DIM),
                    );
                }
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 160.0), Sense::hover());
                charts::ftp_history(
                    ui.painter(),
                    r,
                    &entries,
                    today,
                    theme::WELL,
                    resp.hover_pos(),
                );
                ui.add_space(10.0);
                // The entries, newest first, each to correct or remove.
                let n = entries.len();
                egui::Grid::new("ftp-entries")
                    .striped(true)
                    .num_columns(3)
                    .spacing([26.0, 6.0])
                    .show(ui, |ui| {
                        for (i, e) in entries.iter_mut().enumerate().rev() {
                            ui.label(text::short_date(e.date));
                            edited |= ui
                                .add(
                                    egui::DragValue::new(&mut e.ftp)
                                        .range(50.0..=600.0)
                                        .speed(1.0)
                                        .fixed_decimals(0)
                                        .suffix(" W"),
                                )
                                .changed();
                            // The only one stays: it is your FTP.
                            if n > 1 && ui.small_button("Remove").clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
            },
        );
        if let Some(i) = remove {
            entries.remove(i);
            edited = true;
        }
        if edited {
            // The latest entry is your FTP now.
            if let Some(last) = entries.last() {
                self.store.settings.ftp = last.ftp.round();
            }
            self.store.ftp_history = entries;
            self.mark_dirty();
        }
    }

    /// The segments timed on ride `s`, each with how it ranks.
    pub(super) fn segment_results(&self, ui: &mut egui::Ui, s: &ride::Summary) {
        use crate::segment::fmt_time;
        let mine: Vec<&crate::segment::Effort> = self
            .store
            .efforts
            .iter()
            .filter(|e| e.date == s.start && Some(&e.route_id) == s.route_id.as_ref())
            .collect();
        if mine.is_empty() {
            return;
        }
        inset_card(ui, "Climbs and laps", |ui| {
            egui::Grid::new(("segments", s.file.as_str()))
                .num_columns(4)
                .spacing([24.0, 7.0])
                .show(ui, |ui| {
                    for e in mine {
                        let mut times: Vec<f32> = self
                            .store
                            .efforts
                            .iter()
                            .filter(|o| o.route_id == e.route_id && o.key == e.key)
                            .map(|o| o.secs)
                            .collect();
                        times.sort_by(f32::total_cmp);
                        let rank = times.iter().position(|t| *t >= e.secs).unwrap_or(0) + 1;
                        ui.label(&e.name);
                        ui.label(RichText::new(fmt_time(e.secs)).strong());
                        ui.label(RichText::new(format!("{:.0} W", e.avg_power)).weak());
                        let (text, colour) = match (rank, times.len()) {
                            (_, 1) => ("First time".to_string(), theme::TEXT_DIM),
                            (1, _) => ("Personal record".to_string(), theme::GOOD),
                            (2, _) => ("2nd best".to_string(), theme::WARN),
                            (3, _) => ("3rd best".to_string(), theme::WARN),
                            _ => (
                                format!("+{} on your best", fmt_time(e.secs - times[0])),
                                theme::TEXT_DIM,
                            ),
                        };
                        ui.colored_label(colour, text);
                        ui.end_row();
                    }
                });
        });
    }

    /// Your best time on every segment you have ridden, route by route,
    /// a card for each.
    fn personal_records(&self, ui: &mut egui::Ui) {
        use crate::segment::fmt_time;
        let units = self.store.settings.units;
        let routes: Vec<&route::Route> = self
            .routes
            .iter()
            .filter(|r| self.store.efforts.iter().any(|e| e.route_id == r.id))
            .collect();
        if routes.is_empty() {
            ui.label(
                RichText::new(
                    "Ride a free ride to set your first times: each climb and each lap of a \
                     route is timed.",
                )
                .color(theme::TEXT_DIM),
            );
            return;
        }
        // Every card's columns start at the same place: the first as wide
        // as the longest climb or lap in any card, the rest sharing what is
        // left.
        let font = egui::TextStyle::Body.resolve(ui.style());
        let width = |t: String| {
            ui.painter()
                .layout_no_wrap(t, font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let name_w = routes
            .iter()
            .flat_map(|r| crate::segment::for_route(r))
            .map(|seg| width(seg.name.clone()) + 8.0 + width(seg.describe(units)))
            .fold(0.0f32, f32::max);
        let card = |ui: &mut egui::Ui, route: &route::Route| {
            let efforts: Vec<&crate::segment::Effort> = self
                .store
                .efforts
                .iter()
                .filter(|e| e.route_id == route.id)
                .collect();
            let name = units.route_name(&route.name);
            let (title, detail) = name.split_once(" · ").unwrap_or((&name, ""));
            panel(ui, title, "", detail, |ui| {
                let pad = 10.0;
                let w = ui.available_width();
                let first = (name_w + 28.0).min(w * 0.45);
                let rest = ((w - 2.0 * pad - first) / 4.0).max(0.0);
                let col_x = |c: usize| {
                    pad + if c == 0 {
                        0.0
                    } else {
                        first + rest * (c - 1) as f32
                    }
                };
                let row = |ui: &mut egui::Ui, h: f32, stripe: bool, cells: &[(String, Color32)]| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                    let p = ui.painter();
                    if stripe {
                        p.rect_filled(r, 6.0, ui.visuals().faint_bg_color);
                    }
                    let mut x = r.left() + col_x(0);
                    for (c, (t, colour)) in cells.iter().enumerate() {
                        // The first column's two parts: the name, then its
                        // length and grade.
                        let at = match c {
                            0 => x,
                            1 => x + 8.0,
                            c => r.left() + col_x(c - 1),
                        };
                        let g = p.text(
                            Pos2::new(at, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            t,
                            font.clone(),
                            *colour,
                        );
                        x = g.right();
                    }
                };
                let faint = |t: &str| (t.to_string(), theme::TEXT_FAINT);
                row(
                    ui,
                    24.0,
                    false,
                    &[
                        faint(""),
                        faint(""),
                        faint("Best"),
                        faint("Power"),
                        faint("When"),
                        faint("Ridden"),
                    ],
                );
                let mut k = 0;
                for seg in crate::segment::for_route(route) {
                    let Some(best) = crate::segment::best(&self.store.efforts, &route.id, &seg.key)
                    else {
                        continue;
                    };
                    let count = efforts.iter().filter(|e| e.key == seg.key).count();
                    let plain = ui.visuals().text_color();
                    row(
                        ui,
                        30.0,
                        k % 2 == 0,
                        &[
                            (seg.name.clone(), theme::TEXT),
                            faint(&seg.describe(units)),
                            (fmt_time(best.secs), theme::TEXT),
                            (format!("{:.0} W", best.avg_power), plain),
                            (text::short_date(best.date.date_naive()), plain),
                            (
                                match count {
                                    1 => "once".to_string(),
                                    n => format!("{n} times"),
                                },
                                plain,
                            ),
                        ],
                    );
                    k += 1;
                }
            });
        };
        if ui.available_width() > 1100.0 {
            ui.columns(2, |cols| {
                for (i, route) in routes.iter().enumerate() {
                    card(&mut cols[i % 2], route);
                }
            });
        } else {
            for route in routes {
                card(ui, route);
            }
        }
    }
}

/// Tiles side by side, as many to a row as fit.
fn tile_row(ui: &mut egui::Ui, tiles: &[Tile]) {
    let gap = 12.0;
    let per_row = ((ui.available_width() + gap) / (220.0 + gap))
        .floor()
        .clamp(1.0, tiles.len() as f32) as usize;
    let w = (ui.available_width() - gap * (per_row - 1) as f32) / per_row as f32;
    for row in tiles.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for t in row {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::hover());
                t.paint(ui.painter(), r);
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
}

/// A card: its title (with a "?" for `tip` and a faint note on the right,
/// if given) over what `add` puts in it.
fn panel(ui: &mut egui::Ui, title: &str, tip: &str, note: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .font(theme::semibold(16.0))
                        .color(theme::TEXT),
                );
                if !tip.is_empty() {
                    help_tip(ui, tip);
                }
                if !note.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(note).color(theme::TEXT_FAINT));
                    });
                }
            });
            ui.add_space(8.0);
            add(ui);
        });
    ui.add_space(14.0);
}
