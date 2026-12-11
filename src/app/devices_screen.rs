//! The Devices tab: finding and connecting trainers and sensors, and
//! calibrating.

use super::*;

impl App {
    pub(super) fn on_calibration(&mut self, c: Calibration) {
        let Some(cal) = &mut self.calib else {
            // A late event after the dialog was closed.
            return;
        };
        cal.since = Instant::now();
        match c {
            Calibration::Started => cal.stage = CalStage::Starting,
            Calibration::Targets(lo, hi) => {
                cal.targets = Some((lo, hi));
                cal.stage = CalStage::SpeedUp;
            }
            Calibration::SpeedUp => cal.stage = CalStage::SpeedUp,
            Calibration::StopPedaling => {
                cal.stage = CalStage::Coast;
                self.cue(Cue::Change);
            }
            Calibration::Success => {
                cal.stage = CalStage::Done;
                self.cue(Cue::Done);
            }
            Calibration::Failed(m) => {
                cal.stage = CalStage::Failed(m);
                self.cue(Cue::Alert);
            }
            Calibration::Cancelled => self.calib = None,
        }
    }

    pub(super) fn devices_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("devices")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Clear of the scroll bar floating over the right edge.
                ui.set_max_width(ui.available_width() - 14.0);
                ui.add_space(4.0);
                self.live_tiles(ui);
                ui.add_space(14.0);
                self.devices_card(ui);
                self.log_card(ui);
            });
    }

    /// What is coming in now, as three tiles: power, cadence and heart rate,
    /// each with the device it comes from.
    fn live_tiles(&self, ui: &mut egui::Ui) {
        let source = |m: &Option<Metric>| -> Option<String> {
            m.as_ref().filter(|m| m.is_fresh()).map(|m| {
                self.links
                    .get(&m.src)
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| m.src.clone())
            })
        };
        let hr_hidden = fresh(&self.metrics.hr).is_none()
            && self.per_device.values().any(|d| d.hr_noisy == Some(true));
        let tile = |label, v: Option<f32>, unit: &str, src: Option<String>, accent| {
            super::home_screen::Tile {
                label,
                value: v.map_or("—".to_string(), |v| format!("{v:.0} {unit}")),
                sub: src.map_or("nothing sending it".to_string(), |s| format!("from {s}")),
                bar: None,
                accent,
                value_colour: accent,
            }
        };
        let mut hr = tile(
            "Heart rate",
            fresh(&self.metrics.hr),
            "bpm",
            source(&self.metrics.hr),
            theme::measure::HEART,
        );
        if hr_hidden {
            hr.sub = "hidden: the strap's signal is noisy".to_string();
            hr.value_colour = theme::WARN;
        }
        let tiles = [
            tile(
                "Power",
                fresh(&self.metrics.power),
                "W",
                source(&self.metrics.power),
                theme::measure::POWER,
            ),
            tile(
                "Cadence",
                fresh(&self.metrics.cadence),
                "rpm",
                source(&self.metrics.cadence),
                theme::measure::CADENCE,
            ),
            hr,
        ];
        let gap = 12.0;
        let w = (ui.available_width() - gap * 2.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for t in &tiles {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::hover());
                t.paint(ui.painter(), r);
            }
        });
    }

    /// Your trainer and sensors: those connected, then while scanning what
    /// is found nearby, with the scan button in the card's corner.
    fn devices_card(&mut self, ui: &mut egui::Ui) {
        let (shown, hidden): (Vec<DeviceInfo>, Vec<DeviceInfo>) = self
            .found
            .iter()
            .filter(|d| !self.links.contains_key(&d.id))
            .cloned()
            .partition(|d| self.show_all_devices || is_fitness_device(d));
        let bluetooth_missing = matches!(self.adapter, Some(Err(_)));
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(14)
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Your devices")
                            .font(theme::semibold(16.0))
                            .color(theme::TEXT),
                    );
                    help_tip(
                        ui,
                        "Your trainer and sensors. VeloForge reconnects them next time. To add \
                         one, wake it (pedal the trainer, move a sensor) and scan.\n\nZwift Click: \
                         press one of its buttons to wake it, then scan. A Click v2 shows as two \
                         devices, one per half: connect both. Zwift locks the left half (−) to its \
                         own app until Zwift has unlocked it; while it is locked, B on the right \
                         half shifts down.",
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let adapter = match &self.adapter {
                            Some(Ok(name)) => format!("Bluetooth adapter: {name}"),
                            Some(Err(_)) => format!(
                                "Look for Bluetooth again. {}",
                                crate::platform::BLUETOOTH_HINT
                            ),
                            None => "Look for trainers and sensors nearby".to_string(),
                        };
                        if self.scanning {
                            if ui.button("Stop scan").on_hover_text(&adapter).clicked() {
                                self.dev.send(Cmd::StopScan);
                            }
                            ui.spinner();
                        } else {
                            // Without Bluetooth, Scan stays (it looks again)
                            // but steps back from being the thing to press.
                            let label =
                                RichText::new("Scan for devices").font(theme::semibold(13.5));
                            let button = if bluetooth_missing {
                                egui::Button::new(label.color(theme::TEXT_DIM))
                            } else {
                                egui::Button::new(label.color(Color32::WHITE)).fill(ACCENT)
                            };
                            if ui.add(button).on_hover_text(&adapter).clicked() {
                                self.dev.send(Cmd::StartScan);
                            }
                        }
                        if !bluetooth_missing {
                            let all = if hidden.is_empty() || self.show_all_devices {
                                "Show all Bluetooth devices".to_string()
                            } else {
                                format!("Show all Bluetooth devices ({} hidden)", hidden.len())
                            };
                            ui.checkbox(&mut self.show_all_devices, all).on_hover_text(
                                "Phones, TVs, headphones… which aren't trainers or sensors",
                            );
                        }
                    });
                });
                match &self.adapter {
                    None => {
                        ui.label(RichText::new("Starting Bluetooth…").color(theme::TEXT_DIM));
                    }
                    Some(Ok(_)) => {}
                    // The error itself is in the log.
                    Some(Err(_)) => {
                        ui.label(
                            RichText::new(
                                "Bluetooth is off or missing. Turn it on, then press Scan.",
                            )
                            .color(theme::WARN),
                        )
                        .on_hover_text(crate::platform::BLUETOOTH_HINT);
                    }
                }
                ui.add_space(8.0);
                if self.links.is_empty() && shown.is_empty() && !bluetooth_missing {
                    ui.label(
                        RichText::new(if self.scanning {
                            "Looking… pedal to wake your trainer, and move your sensors."
                        } else {
                            "Nothing connected yet. Pedal to wake your trainer, then scan."
                        })
                        .color(theme::TEXT_DIM),
                    );
                }
                let ids: Vec<String> = self.links.keys().cloned().collect();
                for id in ids {
                    self.connection_card(ui, &id);
                }
                self.power_source_row(ui);
                if !shown.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Nearby")
                            .font(theme::medium(13.0))
                            .color(theme::TEXT_DIM),
                    );
                    for d in shown {
                        self.device_card(ui, &d);
                    }
                }
                // No hardware? The simulator, last, as one more device.
                ui.add_space(10.0);
                let (r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().hline(
                    r.x_range(),
                    r.center().y,
                    Stroke::new(1.0, Color32::from_white_alpha(12)),
                );
                ui.add_space(10.0);
                self.simulator_row(ui);
            });
        ui.add_space(14.0);
    }

    /// With a trainer and a power meter both connected: which of them gives
    /// your power (the power meter unless you choose the trainer).
    fn power_source_row(&mut self, ui: &mut egui::Ui) {
        let connected = |want: Source| {
            self.links.values().any(|l| {
                l.link == Link::Connected
                    && Source::of(Some(l.caps.as_slice())) == want
                    && match want {
                        Source::Sensor => l.caps.contains(&Capability::Power),
                        Source::Trainer => true,
                    }
            })
        };
        if !(connected(Source::Sensor) && connected(Source::Trainer)) {
            return;
        }
        ui.add_space(6.0);
        let before = self.store.settings.power_from_trainer;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Power from").color(theme::TEXT));
            let s = &mut self.store.settings;
            ui.selectable_value(&mut s.power_from_trainer, false, "Power meter");
            ui.selectable_value(&mut s.power_from_trainer, true, "Trainer");
            help_tip(
                ui,
                "A trainer and a power meter rarely read the same, so your power comes from \
                 one of them: the power meter (your pedals or crank) unless you choose the \
                 trainer. If the one chosen stops sending, the other takes over after a few \
                 seconds. Cadence comes from your pedals or a cadence sensor when there is \
                 one.\n\nIn ERG the trainer still holds the target by its own reading.",
            );
        });
        if self.store.settings.power_from_trainer != before {
            self.mark_dirty();
        }
    }

    /// The simulated trainer: on or off, and how hard the make-believe
    /// rider pushes.
    fn simulator_row(&mut self, ui: &mut egui::Ui) {
        let sim_on = self
            .links
            .get(SIM_ID)
            .is_some_and(|l| l.link == Link::Connected);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Simulated trainer").color(theme::TEXT));
            help_tip(
                ui,
                "Try everything without hardware: the simulator follows ERG targets and grade \
                 like a real trainer. Real sensors always take priority over it.",
            );
            ui.add_space(10.0);
            if ui
                .button(if sim_on { "Turn it off" } else { "Turn it on" })
                .clicked()
            {
                self.dev.send(Cmd::SimEnable(!sim_on));
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Rider effort").color(theme::TEXT_DIM));
            if ui
                .add(
                    egui::Slider::new(&mut self.sim_effort, 50.0..=1500.0)
                        .logarithmic(true)
                        .suffix(" W"),
                )
                .changed()
            {
                self.dev.send(Cmd::SimEffort(self.sim_effort));
            }
        });
    }

    /// The log: what happened with your devices, newest first, in a box of
    /// its own height, and ways to send it.
    fn log_card(&mut self, ui: &mut egui::Ui) {
        section(
            ui,
            "Log",
            "What happened with your devices, newest first. Send it if something goes wrong.",
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Copy log")
                        .on_hover_text("Copy the log to paste it into a message")
                        .clicked()
                    {
                        let text: Vec<&str> = self.log.iter().rev().map(|s| s.as_str()).collect();
                        ui.ctx().copy_text(text.join("\n"));
                        self.toast = Some(("Log copied to clipboard".into(), Instant::now()));
                    }
                    if ui
                        .button("Open full log")
                        .on_hover_text(self.paths.log_file().display().to_string())
                        .clicked()
                    {
                        crate::platform::open(self.paths.log_file());
                    }
                    if ui.button("Save log to file").clicked() {
                        let text: Vec<&str> = self.log.iter().rev().map(|s| s.as_str()).collect();
                        let path = std::env::var_os("HOME")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_default()
                            .join("veloforge-log.txt");
                        self.toast = Some(match std::fs::write(&path, text.join("\n")) {
                            Ok(()) => (format!("Log saved to {}", path.display()), Instant::now()),
                            Err(e) => (format!("Could not save log: {e}"), Instant::now()),
                        });
                    }
                    if ui
                        .checkbox(&mut self.raw_log, "Log raw sensor data")
                        .on_hover_text(
                            "Record every packet from your sensors, useful for diagnosing odd \
                             readings",
                        )
                        .changed()
                    {
                        self.dev.send(Cmd::RawLog(self.raw_log));
                    }
                });
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(theme::WELL)
                    .corner_radius(8)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("device-log")
                            .max_height(180.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for l in &self.log {
                                    ui.label(
                                        RichText::new(l).monospace().small().color(theme::TEXT_DIM),
                                    );
                                }
                            });
                    });
            },
        );
    }

    /// Virtual shifting (in Settings › Riding): the option, the gear, and
    /// whether it can work.
    pub(super) fn shifting_section(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        if ui
            .checkbox(&mut s.virtual_shifting, "Use virtual shifting")
            .changed()
        {
            self.mark_dirty();
        }
        if self.gears_arg && !self.store.settings.virtual_shifting {
            ui.label(
                RichText::new("On for this run (started with --gears).").color(theme::TEXT_DIM),
            );
        }
        if !self.gears_on() {
            return;
        }
        ui.horizontal(|ui| {
            if ui
                .button(" - ")
                .on_hover_text("Easier gear (- or [)")
                .clicked()
            {
                self.shift(false);
            }
            let colour = if self.gear_flashing() {
                theme::ACCENT
            } else {
                theme::TEXT
            };
            ui.label(
                RichText::new(crate::gears::label(self.store.settings.gear))
                    .size(18.0)
                    .strong()
                    .color(colour),
            );
            if ui
                .button(" + ")
                .on_hover_text("Harder gear (+ or ])")
                .clicked()
            {
                self.shift(true);
            }
        });
        if !self.has_cadence() {
            ui.colored_label(
                theme::WARN,
                "No cadence yet: pedal to wake the trainer, or pair a cadence sensor.",
            );
        }
        let clicks = self
            .links
            .values()
            .filter(|l| l.link == Link::Connected && l.caps.contains(&Capability::Shifter))
            .count();
        if clicks > 0 {
            ui.label(RichText::new("Zwift Click connected").color(theme::GOOD));
        }
        if self.trainer_link().is_none() {
            ui.label(RichText::new("Connect a trainer to feel the gears.").weak());
        }
    }

    fn device_card(&mut self, ui: &mut egui::Ui, d: &DeviceInfo) {
        let link = self.links.get(&d.id).map(|l| l.link);
        egui::Frame::new()
            .fill(theme::WELL)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&d.name)
                            .font(theme::semibold(14.5))
                            .color(theme::TEXT),
                    );
                    if let Some(r) = d.rssi {
                        ui.label(RichText::new(format!("{r} dBm")).weak());
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| match link {
                            Some(Link::Connected)
                            | Some(Link::Connecting)
                            | Some(Link::Reconnecting) => {
                                if ui.button("Disconnect").clicked() {
                                    self.dev.send(Cmd::Disconnect(d.id.clone()));
                                    self.store.settings.auto_connect.retain(|x| *x != d.id);
                                    self.mark_dirty();
                                }
                            }
                            _ => {
                                if ui.button("Connect").clicked() {
                                    self.dev.send(Cmd::Connect(d.id.clone()));
                                }
                            }
                        },
                    );
                });
                let caps: Vec<&str> = d.caps.iter().map(|c| c.label()).collect();
                if !caps.is_empty() {
                    ui.label(RichText::new(caps.join(" · ")).color(theme::TEXT_FAINT));
                }
            });
        ui.add_space(6.0);
    }

    fn connection_card(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(l) = self.links.get(id) else { return };
        let (txt, c) = match l.link {
            Link::Connected => ("connected", Color32::from_rgb(90, 210, 120)),
            Link::Connecting => ("connecting…", Color32::from_rgb(230, 200, 90)),
            Link::Reconnecting => ("reconnecting…", Color32::from_rgb(230, 160, 70)),
            Link::Disconnected => ("disconnected", Color32::GRAY),
        };
        let live = self.per_device.get(id);
        let reading = |m: Option<&Option<Metric>>, unit: &str| {
            m.and_then(fresh).map(|v| format!("{v:.0} {unit}"))
        };
        let data: Vec<String> = [
            reading(live.map(|d| &d.power), "W"),
            reading(live.map(|d| &d.cadence), "rpm"),
            reading(live.map(|d| &d.hr), "bpm"),
            live.and_then(|d| fresh(&d.speed))
                .map(|v| self.store.settings.units.fmt_speed(v as f64)),
        ]
        .into_iter()
        .flatten()
        .collect();
        let rate = live
            .map(|d| {
                d.updates
                    .iter()
                    .filter(|t| t.elapsed().as_secs_f32() <= 5.0)
                    .count() as f32
                    / 5.0
            })
            .unwrap_or(0.0);
        let silent_for = live
            .and_then(|d| d.updates.back())
            .map(|t| t.elapsed().as_secs());
        let mut disconnect = false;
        let mut open_calibration = false;
        egui::Frame::new()
            .fill(theme::WELL)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // A dot of the link's colour, the name, and what it is.
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, c);
                ui.label(RichText::new(&l.name).font(theme::semibold(14.5)).color(theme::TEXT));
                ui.label(RichText::new(txt).color(c));
                let caps: Vec<&str> = l.caps.iter().map(|c| c.label()).collect();
                if !caps.is_empty() {
                    ui.label(RichText::new(format!("·  {}", caps.join(" · "))).color(theme::TEXT_FAINT));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if l.link != Link::Disconnected && id != SIM_ID {
                        disconnect = ui.button("Disconnect").clicked();
                    }
                    if l.controllable && l.link == Link::Connected
                        && ui.button("Calibrate").on_hover_text("Spindown calibration for accurate power").clicked()
                    {
                        open_calibration = true;
                    }
                    if l.controllable && l.link == Link::Connected {
                        ui.label(RichText::new("controls resistance").color(theme::TEXT_DIM));
                    }
                });
            });
            let shifter = l.caps.contains(&Capability::Shifter);
            if l.link == Link::Connected && shifter {
                // Shift buttons send no readings: show the presses instead.
                let msg = match self.presses.get(id) {
                    Some(&(n, at, up)) => format!(
                        "{n} press{} · last: {} {} s ago",
                        if n == 1 { "" } else { "es" },
                        if up { "+ (shift up)" } else { "− (shift down)" },
                        at.elapsed().as_secs()
                    ),
                    None => "Press + or − to try it".to_string(),
                };
                ui.label(RichText::new(msg).color(Color32::from_rgb(140, 220, 160)));
                if !self.gears_on() {
                    ui.label(RichText::new("Turn on virtual shifting (Settings › Riding) for its presses to change gear.").color(theme::WARN));
                }
            } else if l.link == Link::Connected {
                if data.is_empty() {
                    let msg = match silent_for {
                        Some(s) => format!("No data for {s} s — pedal to wake it. See the log below."),
                        None => "No data yet — pedal to wake it. See the log below.".into(),
                    };
                    ui.label(RichText::new(msg).color(Color32::from_rgb(230, 170, 70)));
                } else {
                    ui.label(
                        RichText::new(format!("{}  ·  {rate:.1} updates/s", data.join(" · "))).color(theme::TEXT_DIM),
                    );
                }
                if l.caps.contains(&Capability::HeartRate) && id != SIM_ID {
                    let strap_hr = live.and_then(|d| fresh(&d.hr));
                    let beat_hr = live.and_then(|d| fresh(&d.hr_rr));
                    let contact = live.and_then(|d| d.hr_contact);
                    let mut parts = Vec::new();
                    match contact {
                        Some(true) => parts.push("skin contact: yes".to_string()),
                        Some(false) => parts.push("skin contact: NO".to_string()),
                        None => {}
                    }
                    if let Some(b) = beat_hr {
                        parts.push(format!("from beat timing: {b:.0} bpm"));
                    }
                    let disagree = matches!((strap_hr, beat_hr), (Some(a), Some(b)) if (a - b).abs() > 20.0);
                    let noisy = live.and_then(|d| d.hr_noisy) == Some(true);
                    // One line, always there, so the card keeps its height as
                    // the strap's signal comes and goes: its details, or what
                    // is wrong (what to do about it behind the "?").
                    let problem = if noisy {
                        Some((
                            "Signal noisy: readings ignored",
                            "The strap is detecting beats at random intervals, so it is measuring electrical noise rather than your heart. Wet the electrodes, tighten the strap, and replace its battery (CR2032) if it is old.",
                        ))
                    } else if contact == Some(false) {
                        Some((
                            "No skin contact: readings ignored",
                            "The strap is not touching your skin properly. Wet the two electrode pads and tighten the strap.",
                        ))
                    } else if disagree {
                        Some((
                            "Reading unreliable",
                            "The strap's heart rate and its beat timing disagree. Wet the electrodes, tighten the strap, and check its battery.",
                        ))
                    } else {
                        None
                    };
                    ui.horizontal(|ui| match problem {
                        Some((what, fix)) => {
                            ui.label(RichText::new(what).color(Color32::from_rgb(240, 150, 80)));
                            help_tip(ui, fix);
                        }
                        None => {
                            if parts.is_empty() {
                                parts.push("skin contact: —".to_string());
                            }
                            ui.label(RichText::new(parts.join("  ·  ")).weak());
                        }
                    });
                }
                if l.caps.is_empty() && id != SIM_ID {
                    ui.label(
                        RichText::new("No fitness services found on this device. Remove it from your system Bluetooth settings, then connect again here.")
                            .color(Color32::from_rgb(240, 120, 90)),
                    );
                }
            }
        });
        ui.add_space(6.0);
        if open_calibration {
            self.calib = Some(CalibUi {
                stage: CalStage::Intro,
                targets: None,
                since: Instant::now(),
            });
        }
        if disconnect {
            self.dev.send(Cmd::Disconnect(id.to_string()));
            self.store.settings.auto_connect.retain(|x| x != id);
            self.mark_dirty();
        }
    }

    pub(super) fn calibration_window(&mut self, ctx: &egui::Context) {
        let Some(cal) = &self.calib else { return };
        let stage = cal.stage.clone();
        let targets = cal.targets;
        let waited = cal.since.elapsed().as_secs_f32();
        // Give up if the trainer goes quiet.
        let timeout = match stage {
            CalStage::Starting => 10.0,
            CalStage::SpeedUp | CalStage::Coast => 90.0,
            _ => f32::INFINITY,
        };
        if waited > timeout {
            self.dev.send(Cmd::Calibrate(false));
            self.calib = Some(CalibUi {
                stage: CalStage::Failed(
                    "The trainer stopped responding. Make sure it is awake and try again.".into(),
                ),
                targets,
                since: Instant::now(),
            });
            return;
        }
        let speed = fresh(&self.metrics.speed);
        let ride_active = self.ride_active();
        let legacy = self
            .trainer_link()
            .is_some_and(|l| l.caps.contains(&Capability::LegacyWahoo));
        let units = self.store.settings.units;
        let mut action: Option<&str> = None;
        egui::Window::new("Trainer calibration").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            let big = |ui: &mut egui::Ui, text: String, color: Color32| {
                ui.label(RichText::new(text).size(26.0).strong().color(color));
            };
            let speed_line = |ui: &mut egui::Ui| {
                let text = speed.map(|v| units.fmt_speed(v as f64)).unwrap_or(format!("— {}", units.speed_unit()));
                ui.label(RichText::new(text).size(40.0).strong());
            };
            match &stage {
                CalStage::Intro => {
                    ui.label("Calibration (a \"spindown\") makes your trainer's power readings accurate.");
                    ui.add_space(6.0);
                    ui.label("• Ride for about 10 minutes first so the tyre is warm.");
                    ui.label("• Check your tyre pressure and roller tension as usual.");
                    ui.label("• Redo it whenever you change tyre pressure, tyre or wheel.");
                    ui.add_space(6.0);
                    ui.label("You will be asked to speed up, then to stop pedalling and let the wheel coast.");
                    ui.add_space(8.0);
                    if legacy {
                        ui.colored_label(
                            Color32::from_rgb(240, 150, 80),
                            "Your trainer's firmware only supports Wahoo's older protocol, which VeloForge cannot calibrate. Run the spindown in the Wahoo app (the result is stored in the trainer and applies here too), or update the trainer's firmware there to enable calibration in VeloForge.",
                        );
                    }
                    if ride_active {
                        ui.colored_label(Color32::from_rgb(240, 150, 80), "Finish or discard the current ride first.");
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!ride_active && !legacy, egui::Button::new(RichText::new("Start calibration").strong())).clicked() {
                            action = Some("start");
                        }
                        if ui.button("Close").clicked() {
                            action = Some("close");
                        }
                    });
                }
                CalStage::Starting => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Asking the trainer to start calibration…");
                    });
                    if ui.button("Cancel").clicked() {
                        action = Some("cancel");
                    }
                }
                CalStage::SpeedUp => {
                    let goal = targets.map(|(_, hi)| format!("Pedal up to {:.0} {}", units.speed(hi as f64), units.speed_unit())).unwrap_or("Speed up until told to stop".into());
                    big(ui, goal, Color32::from_rgb(240, 200, 90));
                    speed_line(ui);
                    if let (Some((_, hi)), Some(v)) = (targets, speed) {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
                        ui.painter().rect_filled(r, 4.0, Color32::from_white_alpha(25));
                        let col = if v >= hi { Color32::from_rgb(90, 210, 120) } else { Color32::from_rgb(240, 200, 90) };
                        ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * (v / hi).clamp(0.0, 1.0), r.height())), 4.0, col);
                    }
                    ui.label(RichText::new("Hold that speed until the screen says stop.").weak());
                    if ui.button("Cancel").clicked() {
                        action = Some("cancel");
                    }
                }
                CalStage::Coast => {
                    big(ui, "Stop pedalling now".into(), Color32::from_rgb(120, 200, 255));
                    ui.label("Let the wheel coast to a stop on its own, without braking.");
                    speed_line(ui);
                    if ui.button("Cancel").clicked() {
                        action = Some("cancel");
                    }
                }
                CalStage::Done => {
                    big(ui, "Calibration complete".into(), Color32::from_rgb(90, 210, 120));
                    ui.label("Your trainer's power readings are calibrated.");
                    if ui.button("Close").clicked() {
                        action = Some("close");
                    }
                }
                CalStage::Failed(msg) => {
                    big(ui, "Calibration did not finish".into(), Color32::from_rgb(240, 120, 90));
                    ui.label(msg);
                    ui.horizontal(|ui| {
                        if ui.button("Try again").clicked() {
                            action = Some("start");
                        }
                        if ui.button("Close").clicked() {
                            action = Some("close");
                        }
                    });
                }
            }
        });
        match action {
            Some("start") => {
                self.calib = Some(CalibUi {
                    stage: CalStage::Starting,
                    targets: None,
                    since: Instant::now(),
                });
                self.dev.send(Cmd::Calibrate(true));
            }
            Some("cancel") => {
                self.dev.send(Cmd::Calibrate(false));
                self.calib = None;
            }
            Some("close") => self.calib = None,
            _ => {}
        }
    }
}

/// Devices worth listing by default: anything advertising a fitness service,
/// or with a name from a known fitness brand.
fn is_fitness_device(d: &DeviceInfo) -> bool {
    const NAMES: [&str; 24] = [
        "kickr", "wahoo", "tickr", "rpm", "hrm", "polar", "garmin", "coospo", "magene", "tacx",
        "neo", "flux", "elite", "saris", "wattbike", "stages", "assioma", "favero", "4iiii",
        "rally", "vector", "quarq", "zwift", "heart",
    ];
    let n = d.name.to_lowercase();
    !d.caps.is_empty() || NAMES.iter().any(|k| n.contains(k))
}

/// A section of the Devices tab: a card with a title (and a "?" to hover
/// for what it is for, if `hint` says), and its contents.
fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    hint: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let r = egui::Frame::new()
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
                if !hint.is_empty() {
                    help_tip(ui, hint);
                }
            });
            ui.add_space(6.0);
            add(ui)
        })
        .inner;
    ui.add_space(10.0);
    r
}
