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
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            egui::ScrollArea::vertical().id_salt("devices-left").auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(4.0);
                // What is connected now, first: the cards say what each one does.
                section(ui, "Connected", "Your trainer and sensors. VeloForge reconnects them next time.", |ui| {
                    if self.links.is_empty() {
                        ui.label(RichText::new("Nothing connected yet.").color(theme::TEXT_DIM));
                    }
                    let ids: Vec<String> = self.links.keys().cloned().collect();
                    for id in ids {
                        self.connection_card(ui, &id);
                    }
                });
                section(ui, "Find devices", "Wake your trainer by pedalling (and sensors by moving them), then scan.\n\nZwift Click: press one of its buttons to wake it, then scan. A Click v2 shows as two devices, one per half: connect both. Zwift locks the left half (−) to its own app until Zwift has unlocked it; while it is locked, B on the right half shifts down.", |ui| {
                    match &self.adapter {
                        None => {
                            ui.label("Starting Bluetooth…");
                        }
                        Some(Ok(_)) => {}
                        Some(Err(e)) => {
                            ui.colored_label(theme::BAD, format!("Bluetooth unavailable: {e}"));
                        }
                    }
                    let (shown, hidden): (Vec<DeviceInfo>, Vec<DeviceInfo>) =
                        self.found.iter().cloned().partition(|d| self.show_all_devices || is_fitness_device(d));
                    let adapter = match &self.adapter {
                        Some(Ok(name)) => format!("Bluetooth adapter: {name}"),
                        _ => "Look for trainers and sensors nearby".to_string(),
                    };
                    ui.horizontal(|ui| {
                        if self.scanning {
                            ui.spinner();
                            if ui.button("Stop scan").on_hover_text(&adapter).clicked() {
                                self.dev.send(Cmd::StopScan);
                            }
                        } else if ui.button(RichText::new("Scan for devices").strong()).on_hover_text(&adapter).clicked() {
                            self.dev.send(Cmd::StartScan);
                        }
                        let all = if hidden.is_empty() || self.show_all_devices {
                            "Show all Bluetooth devices".to_string()
                        } else {
                            format!("Show all Bluetooth devices ({} hidden)", hidden.len())
                        };
                        ui.checkbox(&mut self.show_all_devices, all)
                            .on_hover_text("Phones, TVs, headphones… which aren't trainers or sensors");
                    });
                    ui.add_space(4.0);
                    for d in shown {
                        self.device_card(ui, &d);
                    }
                });
                // Virtual shifting is set in Settings › Riding; here, whether it is on.
                section(ui, "Virtual shifting", "", |ui| {
                    ui.horizontal(|ui| {
                        if self.gears_on() {
                            ui.label(RichText::new("On").color(theme::GOOD));
                            ui.label(
                                RichText::new(format!("·  gear {}", crate::gears::label(self.store.settings.gear)))
                                    .color(theme::TEXT_DIM),
                            );
                        } else {
                            ui.label(RichText::new("Off").color(theme::TEXT_DIM));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.link("Settings › Riding").clicked() {
                                self.settings_page = super::settings_ui::SettingsPage::Riding;
                                self.tab = Tab::Settings;
                            }
                        });
                    });
                });
                section(ui, "Simulated trainer", "Try everything without hardware: the simulator follows ERG targets and grade like a real trainer. Real sensors always take priority over it.", |ui| {
                    let sim_on = self.links.get(SIM_ID).is_some_and(|l| l.link == Link::Connected);
                    ui.horizontal(|ui| {
                        if ui.button(if sim_on { "Disable simulator" } else { "Enable simulator" }).clicked() {
                            self.dev.send(Cmd::SimEnable(!sim_on));
                        }
                        ui.label("Rider effort");
                        if ui.add(egui::Slider::new(&mut self.sim_effort, 50.0..=1500.0).logarithmic(true).suffix(" W")).changed() {
                            self.dev.send(Cmd::SimEffort(self.sim_effort));
                        }
                    });
                });
            });

            let ui = &mut cols[1];
            egui::ScrollArea::vertical().id_salt("devices-right").auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(4.0);
                section(ui, "Live data", "", |ui| {
                let source = |m: &Option<Metric>| -> String {
                    m.as_ref()
                        .filter(|m| m.is_fresh())
                        .map(|m| self.links.get(&m.src).map(|l| l.name.clone()).unwrap_or_else(|| m.src.clone()))
                        .unwrap_or_default()
                };
                let row = |ui: &mut egui::Ui, k: &str, v: Option<f32>, unit: &str, src: String, warn: Option<&str>| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).weak());
                        ui.label(RichText::new(v.map(|v| format!("{v:.0} {unit}")).unwrap_or("—".into())).size(20.0).strong());
                        if let Some(w) = warn {
                            ui.label(RichText::new(w).color(Color32::from_rgb(240, 150, 80)));
                        } else if !src.is_empty() {
                            ui.label(RichText::new(format!("from {src}")).weak());
                        }
                    });
                };
                row(ui, "Power", fresh(&self.metrics.power), "W", source(&self.metrics.power), None);
                row(ui, "Cadence", fresh(&self.metrics.cadence), "rpm", source(&self.metrics.cadence), None);
                // Said on the same line, so the card keeps its height.
                let hr_hidden = fresh(&self.metrics.hr).is_none() && self.per_device.values().any(|d| d.hr_noisy == Some(true));
                row(
                    ui,
                    "Heart rate",
                    fresh(&self.metrics.hr),
                    "bpm",
                    source(&self.metrics.hr),
                    hr_hidden.then_some("hidden: the strap's signal is noisy"),
                );
                });
                section(ui, "Log", "What happened with your devices, newest first. Send it if something goes wrong.", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy log").on_hover_text("Copy the log to paste it into a message").clicked() {
                        let text: Vec<&str> = self.log.iter().rev().map(|s| s.as_str()).collect();
                        ui.ctx().copy_text(text.join("\n"));
                        self.toast = Some(("Log copied to clipboard".into(), Instant::now()));
                    }
                    if ui.button("Open full log").on_hover_text(self.paths.log_file().display().to_string()).clicked() {
                        crate::platform::open(self.paths.log_file());
                    }
                    if ui.button("Save log to file").clicked() {
                        let text: Vec<&str> = self.log.iter().rev().map(|s| s.as_str()).collect();
                        let path = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join("veloforge-log.txt");
                        self.toast = Some(match std::fs::write(&path, text.join("\n")) {
                            Ok(()) => (format!("Log saved to {}", path.display()), Instant::now()),
                            Err(e) => (format!("Could not save log: {e}"), Instant::now()),
                        });
                    }
                    if ui.checkbox(&mut self.raw_log, "Log raw sensor data").on_hover_text("Record every packet from your sensors, useful for diagnosing odd readings").changed() {
                        self.dev.send(Cmd::RawLog(self.raw_log));
                    }
                });
                ui.add_space(4.0);
                for l in &self.log {
                    ui.label(RichText::new(l).monospace().small());
                }
                });
            });
        });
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
            .fill(CARD)
            .corner_radius(6)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&d.name).strong());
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
                    ui.label(
                        RichText::new(caps.join(" · "))
                            .small()
                            .color(Color32::from_rgb(120, 190, 240)),
                    );
                }
            });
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
        egui::Frame::new().fill(CARD).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(&l.name).strong());
                ui.colored_label(c, txt);
                if l.controllable && l.link == Link::Connected {
                    ui.label(RichText::new("controls resistance").color(Color32::from_rgb(240, 150, 70)));
                    if ui.button("Calibrate").on_hover_text("Spindown calibration for accurate power").clicked() {
                        open_calibration = true;
                    }
                }
                if l.link != Link::Disconnected && id != SIM_ID {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        disconnect = ui.button("Disconnect").clicked();
                    });
                }
            });
            let caps: Vec<&str> = l.caps.iter().map(|c| c.label()).collect();
            if !caps.is_empty() {
                ui.label(RichText::new(caps.join(" · ")).small().color(Color32::from_rgb(120, 190, 240)));
            }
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
                        Some(s) => format!("No data for {s} s — pedal to wake it. See the log on the right."),
                        None => "No data yet — pedal to wake it. See the log on the right.".into(),
                    };
                    ui.label(RichText::new(msg).color(Color32::from_rgb(230, 170, 70)));
                } else {
                    ui.label(
                        RichText::new(format!("Live: {}  ·  {rate:.1} updates/s", data.join(" · "))).color(Color32::from_rgb(140, 220, 160)),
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
        .corner_radius(12)
        .inner_margin(14)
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
