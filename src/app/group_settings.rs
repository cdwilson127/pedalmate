//! Riding with others: Settings › Connections › Group riding, and what the
//! app does each frame to keep the connection what the settings say.
//!
//! A ride connects only when the rider pressed Join on Home. The server is
//! PedalMate's own unless the rider typed another (`group::server_for`). A
//! solo ride, or riding with others switched off, and nothing connects
//! (`group::Link` never starts its thread).

use super::settings_ui::{card, row};
use super::*;
use crate::group::two_way::{self, Side};
use crate::group::{self, net, Status, Target};
use relay_wire::NameError;
use std::sync::Arc;

/// The text boxes' contents while being typed in; the setting changes when
/// the rider leaves the box, so the connection is not remade on every key.
#[derive(Default)]
pub(super) struct Edit {
    name: String,
    server: String,
    pub(super) loaded: bool,
}

/// Why a name was turned down, in words.
pub(super) fn name_problem(e: NameError) -> String {
    match e {
        NameError::Empty => "Type a name, or leave it empty to be \"Rider N\"".into(),
        NameError::TooLong => "24 characters at most".into(),
        NameError::BadChar(c) => {
            format!("\"{c}\" isn't allowed: letters, digits, spaces and . - _ ' only")
        }
        NameError::Spacing => "No spaces at the start or end, and no double spaces".into(),
        NameError::MixedScript => "Use letters from one alphabet".into(),
        NameError::Blocked => "That name isn't allowed".into(),
    }
}

impl App {
    /// Whether this ride is one that joins a road: a route ride or a
    /// workout, begun (it joins only if the rider chose to on Home).
    fn riding_route(&self) -> bool {
        group::rides_a_road(self.ride.mode, self.ride.state != ride::State::Ready)
    }

    /// Once a frame: connect, stay connected or disconnect as the ride asks
    /// (joined on Home or not), and take in what the relay has said. On a
    /// solo ride this does nothing at all.
    pub(super) fn pump_group(&mut self) {
        let s = &self.store.settings;
        // A private ride is joined as soon as it is asked for (so the code
        // can be read out), but nothing about the rider is sent until the
        // ride has started.
        let private =
            (self.friend.ask.is_some() || self.near_finding()) && self.ride.mode == Mode::Route;
        let target = group::target(
            self.join_group || private,
            group::server_for(s),
            self.relay_arg.as_deref(),
            self.riding_route() || private,
        );
        if target == Target::Off && !self.group.active() {
            return;
        }
        let route = &self.routes[self.route_idx];
        let paused = self.ride.state == ride::State::Paused;
        let sample = (matches!(target, Target::Ride(_)) && self.riding_route()).then(|| {
            // Offsets are along the road ridden forward, whichever route
            // this is; the flag says if you ride against it.
            let road = route.is_reversed();
            group::sample_for(
                two_way::forward_pos(self.ride.route_pos(), route.length, road),
                self.ride.speed,
                fresh(&self.metrics.power).unwrap_or(0.0),
                paused,
                two_way::wire_reversed(road, self.ride.going_back),
                (route.road_span() * 100.0).round() as u32,
                route.is_loop(),
            )
        });
        let ctx = self.egui_ctx.clone();
        let base = route.base_id().to_string();
        let random = self
            .store
            .random_routes
            .iter()
            .find(|r| r.id() == base)
            .cloned();
        self.group.ask = self.friend.ask.clone().unwrap_or_default();
        self.group.sync(
            &target,
            route,
            || match random {
                Some(spec) => group::Origin::Random(spec),
                None => group::Origin::from(route::builtin().iter().any(|r| r.id == base)),
            },
            &self.worn,
            &self.paths.data,
            sample,
            self.ride.on_workout(),
            || Arc::new(move || ctx.request_repaint()),
        );
        let frame = group::Frame {
            me_d: self.ride.route_pos(),
            lap: (route.shape() == route::Shape::Loop).then_some(route.length),
            route_reversed: route.is_reversed(),
            length: route.length,
            side: self.store.settings.side(),
        };
        self.group.pump(&mut self.others, frame);
        let status = self.group.status();
        if status != self.group_status {
            self.group_status = status;
            // Left the road: the riders from it go with it.
            if status == Status::Off && self.crowd.is_none() {
                self.others.clear();
            }
            let why = match self.group.note() {
                "" => String::new(),
                n => format!(" ({n})"),
            };
            self.log_line(format!("Group riding: {}{why}", status.text()));
        }
    }

    /// What the HUD says about the connection, if group riding is on and
    /// connecting, so a rider is never told "0 riders" when the truth is
    /// that nothing is connected.
    pub(super) fn group_status_text(&self) -> Option<String> {
        match self.group.status() {
            Status::Off => None,
            s => Some(s.text()),
        }
    }

    /// Settings › Connections › Group riding.
    pub(super) fn settings_group(&mut self, ui: &mut egui::Ui) {
        if !self.group_edit.loaded {
            self.group_edit = Edit {
                name: self.store.settings.rider_name.clone(),
                server: self.store.settings.group_server.clone(),
                loaded: true,
            };
        }
        card(ui, "", |ui| {
            row(
                ui,
                "Ride with others online",
                "On: Home shows how many are riding, and you can join them. Off: the app \
                 never connects to the group-ride server.",
                |ui| {
                    if ui
                        .checkbox(&mut self.store.settings.group_online, "On")
                        .changed()
                    {
                        if !self.store.settings.group_online {
                            // A pending Join goes too: turning it back on
                            // does not rejoin without a new press.
                            self.join_group = false;
                            self.friend_clear();
                        }
                        self.mark_dirty();
                    }
                },
            );
            ui.label(
                RichText::new(
                    "While this is on, Home connects to the server whenever it is showing, to \
                     count who is riding. That sends your name, your kit and a number made for \
                     this installation, and no room is joined. You join a ride only when you \
                     press Join, or tick \"Ride it with others\" when you start a \
                     workout; riding sends what is listed under \"What the server is sent\" \
                     below. On solo rides and solo workouts nothing is sent.",
                )
                .color(theme::TEXT_DIM),
            );
            if self.relay_arg.is_some() {
                ui.colored_label(
                    theme::WARN,
                    "This run was started with --relay: it rides with that server.",
                );
            }
        });
        let mut commit_name = false;
        let mut commit_server = false;
        let online = self.store.settings.group_online;
        card(ui, "Server", |ui| {
            ui.add_enabled_ui(online, |ui| {
                row(
                    ui,
                    "Address",
                    "Leave it empty to use the PedalMate server. To use another one, type its \
                 address, like wss://rides.example.com. Clear it to go back.",
                    |ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.group_edit.server)
                                .hint_text(group::DEFAULT_SERVER)
                                .desired_width(340.0),
                        );
                        commit_server = r.lost_focus();
                    },
                );
                match net::parse_server(&self.group_edit.server) {
                    Ok(_) => {}
                    Err(net::UrlError::Empty) => {
                        ui.label(
                            RichText::new("Using the PedalMate server.").color(theme::TEXT_DIM),
                        );
                    }
                    Err(e) => {
                        ui.colored_label(theme::WARN, e.message());
                    }
                }
                if !self.group.operator().is_empty() {
                    ui.label(
                        RichText::new(format!("Run by {}", self.group.operator()))
                            .color(theme::TEXT_DIM),
                    );
                }
            });
            if !online {
                ui.label(
                    RichText::new("Riding with others is off, so no server is used.")
                        .color(theme::TEXT_DIM),
                );
            }
        });
        card(ui, "You on the road", |ui| {
            row(
                ui,
                "Your name",
                "What other riders see. Empty, or one the server would turn away, \
                 and you are \"Rider N\".",
                |ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.group_edit.name)
                            .hint_text("Rider")
                            .char_limit(60)
                            .desired_width(220.0),
                    );
                    commit_name = r.lost_focus();
                },
            );
            let typed = self.group_edit.name.trim();
            match relay_wire::check_name(typed) {
                Ok(()) => {}
                Err(NameError::Empty) => {}
                Err(e) => {
                    ui.colored_label(theme::WARN, name_problem(e));
                }
            }
            let install_id = group::me::install_id(&self.paths.data);
            ui.label(
                RichText::new(format!(
                    "Others see: {}",
                    group::me::name_for(&self.store.settings.rider_name, install_id)
                ))
                .color(theme::TEXT_DIM),
            );
        });
        card(ui, "On the road", |ui| {
            row(
                ui,
                "Names over riders",
                "Show each rider's name over them in the 3D view. The riders list \
                 has the same button.",
                |ui| {
                    if ui
                        .checkbox(&mut self.store.settings.show_names, "Show names")
                        .changed()
                    {
                        self.mark_dirty();
                    }
                },
            );
            row(
                ui,
                "Reactions",
                "Show the waves and thanks other riders send: a bubble over them, a line in the riders list, and a note when one is for you. A rider you hide is muted too. Keys 1 to 8 send your own.",
                |ui| {
                    if ui
                        .checkbox(&mut self.store.settings.show_reactions, "Show reactions")
                        .changed()
                    {
                        self.mark_dirty();
                    }
                },
            );
            row(
                ui,
                "Virtual riders on an empty road",
                "Riders made on this computer, never sent to anyone: only you see them. \
                 Ask me offers three when the road is empty. Fill keeps the road at 3, 5 \
                 or 10 riders: real riders come first, and a virtual rider sits up and \
                 drops back for each who arrives.",
                |ui| {
                    let now = self.store.settings.virtual_riders;
                    let mut pick = now;
                    egui::ComboBox::from_id_salt("virtual-riders")
                        .selected_text(now.label())
                        .show_ui(ui, |ui| {
                            for c in crate::store::VirtualRiders::ALL {
                                ui.selectable_value(&mut pick, c, c.label());
                            }
                        });
                    if pick != now {
                        self.store.settings.virtual_riders = pick;
                        self.mark_dirty();
                    }
                },
            );
            row(
                ui,
                "Draft behind other riders",
                "Riding close behind another rider takes some of the effort off, as it does \
                 behind the pacer. It counts riders ahead of you going your way, within 15 m, \
                 and the virtual riders too; never riders you hid or who have gone quiet. \
                 The saving shows on your screen and makes the trainer a little easier.",
                |ui| {
                    if ui
                        .checkbox(&mut self.store.settings.draft_others, "Draft behind others")
                        .changed()
                    {
                        self.mark_dirty();
                    }
                },
            );
            row(
                ui,
                "Keep to the",
                "Which side of the road you ride on, and so which side riders coming \
                 the other way are on. Starts as your region's.",
                |ui| {
                    let mut left = self.store.settings.side() == Side::Left;
                    let mut changed = ui.radio_value(&mut left, true, "Left").changed();
                    changed |= ui.radio_value(&mut left, false, "Right").changed();
                    if changed {
                        self.store.settings.keep_left = Some(left);
                        self.mark_dirty();
                    }
                },
            );
        });
        if let Some(text) = self.group_status_text() {
            card(ui, "Connection", |ui| {
                ui.label(text);
            });
        }
        card(ui, "What the server is sent", |ui| {
            ui.label(
                RichText::new(
                    "A number made once for this installation, which only the server \
                     sees; your name; the colours of your kit and bike; whether you are \
                     riding a workout; a code for the \
                     road you are on; and, twice a second, where you are on it, your \
                     speed and power, whether you are paused and whether you are riding the \
                     road the other way. Nothing else: not \
                     your heart rate, weight, FTP or past rides.",
                )
                .color(theme::TEXT_DIM),
            );
        });
        if commit_server {
            let text = self.group_edit.server.trim().to_string();
            if text != self.store.settings.group_server {
                self.store.settings.group_server = text;
                self.mark_dirty();
            }
        }
        if commit_name {
            let text = self.group_edit.name.trim().to_string();
            if text != self.store.settings.rider_name {
                self.store.settings.rider_name = text;
                self.mark_dirty();
            }
        }
    }
}
