//! The Workouts tab: the library, the editor and `.zwo` export.

use super::*;

impl App {
    pub(super) fn workout_category(&self, id: &str) -> Option<Category> {
        self.find_workout(id).map(|w| w.category)
    }

    pub(super) fn workouts_tab(&mut self, ui: &mut egui::Ui) {
        let lib = self.library();
        if self.selected_workout.is_none() {
            self.selected_workout = self
                .ride_workout
                .clone()
                .or_else(|| lib.first().map(|w| w.id.clone()));
        }
        egui::Panel::left("workout-list")
            .default_size(300.0)
            .resizable(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.workout_filter)
                            .hint_text("Search…")
                            .desired_width((ui.available_width() - 140.0).max(80.0)),
                    );
                    self.import_menu(ui);
                    if ui
                        .button("New")
                        .on_hover_text("Create a custom workout")
                        .clicked()
                    {
                        let id = format!("custom-{}", Local::now().timestamp());
                        self.store.custom_workouts.push(Workout {
                            id: id.clone(),
                            name: "My workout".into(),
                            description: String::new(),
                            category: Category::Custom,
                            steps: vec![
                                Step::Ramp {
                                    secs: 600,
                                    from: 0.45,
                                    to: 0.72,
                                    cadence: None,
                                },
                                Step::Steady {
                                    secs: 1200,
                                    power: 0.75,
                                    cadence: None,
                                },
                                Step::Ramp {
                                    secs: 300,
                                    from: 0.65,
                                    to: 0.4,
                                    cadence: None,
                                },
                            ],
                        });
                        self.selected_workout = Some(id);
                        self.editing = true;
                        self.mark_dirty();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let filter = self.workout_filter.to_lowercase();
                        for cat in Category::ALL {
                            let items: Vec<&Workout> = lib
                                .iter()
                                .filter(|w| {
                                    w.category == cat
                                        && (filter.is_empty()
                                            || w.name.to_lowercase().contains(&filter))
                                })
                                .collect();
                            if items.is_empty() {
                                continue;
                            }
                            let colour = charts::category_color(cat);
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(cat.label().to_uppercase())
                                    .font(theme::semibold(10.5))
                                    .color(theme::mix(colour, Color32::WHITE, 0.15)),
                            );
                            for w in items {
                                let sel = self.selected_workout.as_deref() == Some(&w.id);
                                let (_, tss) = w.load();
                                let meta =
                                    format!("{} · {:.0} TSS", text::duration(w.duration()), tss);
                                if list_row(ui, sel, &w.name, &meta, colour).clicked() {
                                    self.selected_workout = Some(w.id.clone());
                                    self.editing = false;
                                }
                            }
                            ui.add_space(6.0);
                        }
                    });
            });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            let Some(id) = self.selected_workout.clone() else {
                ui.label(RichText::new("Choose a workout on the left.").color(theme::TEXT_DIM));
                return;
            };
            let Some(w) = self.find_workout(&id) else {
                return;
            };
            let custom = self.store.custom_workouts.iter().position(|c| c.id == id);
            let ftp = self.store.settings.ftp;
            let (ifac, tss) = w.load();
            let colour = charts::category_color(w.category);
            ui.add_space(4.0);
            // The workout: its name and figures, what it is for, its shape,
            // and what to do with it.
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&w.name)
                            .font(theme::semibold(24.0))
                            .color(theme::TEXT),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        chip(
                            ui,
                            w.category.label(),
                            theme::mix(colour, Color32::WHITE, 0.15),
                        );
                        for text in [
                            text::duration(w.duration()),
                            format!("{tss:.0} TSS"),
                            format!("IF {ifac:.2}"),
                            format!("up to {:.0} W", w.max_target() * ftp),
                        ] {
                            chip(ui, &text, theme::TEXT_DIM);
                        }
                    });
                    if !w.description.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(&w.description).color(theme::TEXT_DIM));
                    }
                    ui.add_space(12.0);
                    // While building, the builder's own chart takes its place.
                    if !(custom.is_some() && self.editing) {
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 160.0),
                            Sense::hover(),
                        );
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
                        ui.add_space(14.0);
                    }
                    // Wraps in a narrow window rather than pushing the
                    // page past its edge.
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled_ui(w.duration() > 0.0, |ui| {
                                big_play_button(ui, "Ride now", Vec2::new(150.0, 44.0))
                            })
                            .inner
                            .clicked()
                        {
                            self.load_ride(Some(id.clone()), None);
                            self.tab = Tab::Ride;
                        }
                        ui.add_space(14.0);
                        ui.label(RichText::new("Schedule on").color(theme::TEXT_DIM));
                        date_picker(ui, &mut self.schedule_date);
                        if ui.button("Add to calendar").clicked() {
                            self.store.plan.push(PlannedWorkout {
                                date: self.schedule_date,
                                workout_id: id.clone(),
                                done: false,
                                skipped: false,
                            });
                            self.mark_dirty();
                            self.notify(format!(
                                "Scheduled {} on {}",
                                w.name,
                                text::short_date(self.schedule_date)
                            ));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.menu_button(RichText::new("⋯").size(16.0), |ui| {
                                if custom.is_none() && ui.button("Copy to my workouts").clicked() {
                                    let mut c = w.clone();
                                    c.id = format!("custom-{}", Local::now().timestamp());
                                    c.name = format!("{} (copy)", w.name);
                                    c.category = Category::Custom;
                                    self.selected_workout = Some(c.id.clone());
                                    self.store.custom_workouts.push(c);
                                    self.editing = true;
                                    self.mark_dirty();
                                    ui.close();
                                }
                                if ui
                                    .button("Export as .zwo")
                                    .on_hover_text(
                                        "A Zwift workout file, for Zwift, TrainerRoad, MyWhoosh, \
                                         intervals.icu and others (into your Downloads folder)",
                                    )
                                    .clicked()
                                {
                                    self.export_zwo(&w);
                                    ui.close();
                                }
                                if custom.is_some()
                                    && ui
                                        .button(RichText::new("Delete workout…").color(theme::BAD))
                                        .clicked()
                                {
                                    self.modal = Some(Modal::ConfirmDeleteWorkout(
                                        id.clone(),
                                        w.name.clone(),
                                    ));
                                    ui.close();
                                }
                            });
                            if custom.is_some()
                                && ui
                                    .selectable_label(
                                        self.editing,
                                        if self.editing { "Done" } else { "Edit" },
                                    )
                                    .clicked()
                            {
                                self.editing = !self.editing;
                            }
                        });
                    });
                });
            ui.add_space(14.0);
            // The workout must still be there (and in the same place).
            let custom = custom.filter(|&ci| {
                self.store
                    .custom_workouts
                    .get(ci)
                    .is_some_and(|c| c.id == id)
            });
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(20, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match (custom, self.editing) {
                        (Some(ci), true) => {
                            if self.workout_editor(ui, ci, &id, ftp) {
                                self.mark_dirty();
                            }
                        }
                        _ => {
                            ui.label(
                                RichText::new("Steps")
                                    .font(theme::semibold(16.0))
                                    .color(theme::TEXT),
                            );
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, true])
                                .show(ui, |ui| step_table(ui, &w.steps, ftp));
                        }
                    }
                });
        });
    }

    /// Bringing in a workout (.zwo, .erg, .mrc, .fit) or a route (.gpx,
    /// .tcx, .fit): from a file chosen,
    /// or a path typed in.
    fn import_menu(&mut self, ui: &mut egui::Ui) {
        // Clicks inside (into the path box) keep the menu open; the
        // buttons close it themselves.
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        egui::containers::menu::MenuButton::new("Import")
            .config(config)
            .ui(ui, |ui| {
                ui.set_min_width(280.0);
                if ui
                    .add_enabled(self.picking.is_none(), egui::Button::new("Choose a file…"))
                    .on_hover_text(
                        "A workout (.zwo, .erg, .mrc, .fit) or a route (.gpx, .tcx, .fit)",
                    )
                    .clicked()
                {
                    self.pick_file(
                        "Import a workout or route",
                        &[
                            (
                                "Workouts and routes",
                                &["zwo", "erg", "mrc", "fit", "gpx", "tcx"],
                            ),
                            (
                                "Workouts (.zwo, .erg, .mrc, .fit)",
                                &["zwo", "erg", "mrc", "fit"],
                            ),
                            ("Routes (.gpx, .tcx, .fit)", &["gpx", "tcx", "fit"]),
                        ],
                    );
                    ui.close();
                }
                ui.add_space(4.0);
                ui.label(RichText::new("or its path:").color(theme::TEXT_DIM));
                ui.horizontal(|ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.import_path)
                            .hint_text("/path/to/file.zwo")
                            .align(egui::Align2::LEFT_CENTER)
                            .desired_width(200.0),
                    );
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Import").clicked() || enter {
                        let p = self.import_path.trim().to_string();
                        let p = if let Some(rest) = p.strip_prefix("~/") {
                            std::env::var("HOME")
                                .map(|h| format!("{h}/{rest}"))
                                .unwrap_or(p)
                        } else {
                            p
                        };
                        self.import_file(Path::new(&p), None);
                        ui.close();
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("You can also drop a file onto the window.")
                        .small()
                        .color(theme::TEXT_FAINT),
                );
            });
    }

    /// Save `w` as a .zwo file in the Downloads folder (or the data folder),
    /// and show where.
    fn export_zwo(&mut self, w: &Workout) {
        let dir = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| self.paths.data.clone());
        let slug: String = w
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let path = dir.join(format!("{}.zwo", slug.trim_matches('_')));
        match crate::disk::write(&path, crate::workout::to_zwo(w).as_bytes()) {
            Ok(()) => {
                self.log_line(format!("Exported {} to {}", w.name, path.display()));
                self.notify(format!("Saved {}", path.display()));
            }
            Err(e) => self.notify(format!("Could not save the .zwo file: {e}")),
        }
    }

    /// A custom workout's name and description, and the builder for its
    /// steps.
    fn workout_editor(&mut self, ui: &mut egui::Ui, ci: usize, id: &str, ftp: f32) -> bool {
        let mut changed = false;
        let w = &mut self.store.custom_workouts[ci];
        egui::Grid::new("wk-meta").num_columns(2).show(ui, |ui| {
            ui.label("Name");
            changed |= ui.text_edit_singleline(&mut w.name).changed();
            ui.end_row();
            ui.label("Description");
            changed |= ui.text_edit_singleline(&mut w.description).changed();
            ui.end_row();
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("builder-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                changed |= self.builder.show(ui, id, &mut w.steps, ftp);
            });
        changed
    }
}

/// A small rounded label.
fn chip(ui: &mut egui::Ui, text: &str, colour: Color32) {
    egui::Frame::new()
        .fill(Color32::from_white_alpha(8))
        .corner_radius(255)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(theme::medium(12.5)).color(colour));
        });
}

/// A workout's steps as a table: each with its zone's colour, how long, what
/// it is, its power target (as a share of FTP and in watts) and cadence.
/// The table keeps inside its card: the columns spread across it when there
/// is room, and a target too long for what is left ends in "…" (the whole
/// of it on hover).
fn step_table(ui: &mut egui::Ui, steps: &[Step], ftp: f32) {
    let pct = |p: f32| format!("{:.0}%", p * 100.0);
    let watts = |p: f32| format!("{:.0} W", p * ftp);
    let rpm = |c: Option<u32>| c.map_or("—".to_string(), |c| format!("{c} rpm"));
    struct Row {
        time: String,
        kind: &'static str,
        target: String,
        watts: String,
        cadence: String,
        level: Option<f32>,
    }
    let rows: Vec<Row> = steps
        .iter()
        .map(|s| {
            let (kind, target, watts, cadence, level) = match *s {
                Step::Steady { power, cadence, .. } => (
                    "Steady",
                    pct(power),
                    watts(power),
                    rpm(cadence),
                    Some(power),
                ),
                Step::Ramp {
                    from, to, cadence, ..
                } => (
                    "Ramp",
                    format!("{} → {}", pct(from), pct(to)),
                    format!("{} → {}", watts(from), watts(to)),
                    rpm(cadence),
                    Some(from.max(to)),
                ),
                Step::Intervals {
                    repeat,
                    on_secs,
                    on_power,
                    off_secs,
                    off_power,
                    on_cadence,
                    off_cadence,
                } => (
                    "Intervals",
                    format!(
                        "{repeat}× {} at {} / {} at {}",
                        text::duration(on_secs as f32),
                        pct(on_power),
                        text::duration(off_secs as f32),
                        pct(off_power)
                    ),
                    format!("{} / {}", watts(on_power), watts(off_power)),
                    match (on_cadence, off_cadence) {
                        (None, None) => "—".to_string(),
                        (a, b) => format!("{} / {}", rpm(a), rpm(b)),
                    },
                    Some(on_power),
                ),
                Step::FreeRide { cadence, .. } => (
                    "Free ride",
                    "the road".to_string(),
                    String::new(),
                    rpm(cadence),
                    None,
                ),
            };
            Row {
                time: text::duration(s.secs() as f32),
                kind,
                target,
                watts,
                cadence,
                level,
            }
        })
        .collect();

    // How wide each column wants to be, then what the target may have.
    const GAP: f32 = 24.0;
    const MARK: f32 = 26.0;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let painter = ui.painter().clone();
    let width = |t: &str| {
        painter
            .layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    let widest = |head: &str, f: &dyn Fn(&Row) -> &str| {
        rows.iter().map(|r| width(f(r))).fold(width(head), f32::max)
    };
    let natural = [
        MARK,
        // Bold, a little wider.
        widest("Time", &|r| &r.time) + 4.0,
        widest("Step", &|r| r.kind),
        widest("Target", &|r| &r.target),
        widest("", &|r| &r.watts),
        widest("Cadence", &|r| &r.cadence),
    ];
    let room = ui.available_width() - 5.0 * GAP;
    let others: f32 = natural.iter().sum::<f32>() - natural[3];
    let target_w = natural[3].min((room - others).max(60.0));
    let mut cols = natural;
    cols[3] = target_w;
    // The widest even share every column can take and still fit.
    let (mut lo, mut hi) = (0.0_f32, (room / 6.0).max(0.0));
    for _ in 0..20 {
        let m = 0.5 * (lo + hi);
        if cols.iter().map(|&c| c.max(m)).sum::<f32>() <= room {
            lo = m;
        } else {
            hi = m;
        }
    }

    egui::Grid::new("steps")
        .striped(true)
        .num_columns(6)
        .spacing([GAP, 7.0])
        .min_col_width(lo)
        .show(ui, |ui| {
            for h in ["", "Time", "Step", "Target", "", "Cadence"] {
                ui.label(RichText::new(h).color(theme::TEXT_FAINT));
            }
            ui.end_row();
            for (i, row) in rows.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(MARK, 18.0), Sense::hover());
                    let colour = row.level.map_or(theme::TEXT_FAINT, charts::zone_color);
                    ui.painter().rect_filled(
                        Rect::from_min_size(r.min + Vec2::new(0.0, 3.0), Vec2::new(4.0, 12.0)),
                        2.0,
                        colour,
                    );
                    ui.painter().text(
                        Pos2::new(r.left() + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        format!("{}", i + 1),
                        theme::regular(12.5),
                        theme::TEXT_FAINT,
                    );
                });
                ui.label(RichText::new(row.time).strong());
                ui.label(RichText::new(row.kind).color(theme::TEXT_DIM));
                let g = super::home_screen::one_line(
                    ui.painter(),
                    row.target.clone(),
                    font.clone(),
                    ui.visuals().text_color(),
                    target_w,
                );
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(g.size().x, g.size().y.max(18.0)),
                    Sense::hover(),
                );
                let elided = g.elided;
                ui.painter().galley(
                    Pos2::new(r.left(), r.center().y - 0.5 * g.size().y),
                    g,
                    Color32::WHITE,
                );
                if elided {
                    resp.on_hover_text(row.target);
                }
                ui.label(RichText::new(row.watts).color(theme::TEXT_DIM));
                ui.label(RichText::new(row.cadence).color(theme::TEXT_DIM));
                ui.end_row();
            }
        });
}
