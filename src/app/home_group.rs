//! Home: Ride now, Join a friend, Start a workout, and Ride with others (who
//! is riding where). Joining is the opt-in: a ride connects to a room only
//! when the rider presses Join (or starts Ride now on a road with people
//! on it). While Home shows and riding with others is on, `group::lobby`
//! asks the server (PedalMate's own unless the rider typed another) how
//! many are riding where; that is the only traffic otherwise.

use super::group_settings::name_problem;
use super::home_screen::one_line;
use super::*;
use crate::group::discovery::{self, Featured, Loadable};
use crate::group::{self, net, Status as LinkStatus};
use crate::workout::Segment;
use chrono::{Timelike, Utc};
use std::collections::HashMap;
use std::sync::Arc;

/// What Home keeps between frames.
#[derive(Default)]
pub(super) struct HomeGroup {
    name: String,
    loaded: bool,
    pub(super) code: String,
    /// What to start once the rider has given a name.
    pending: Option<NameFor>,
    /// The name card has been scrolled into view for this ask.
    name_card_seen: bool,
    /// The workout the Start a workout card offers.
    workout: Option<String>,
    /// The rider un-ticked "Ride it with others" on that card (it is ticked
    /// until they do, when riding with others is on).
    workout_alone: bool,
    /// The rider chose a road in the picker: Ride now offers that one.
    pub(super) picked: bool,
    prints: HashMap<String, u64>,
}

/// What waits on the rider's name: a road to join, or a workout to start on
/// one. One thing at a time, so a later ask replaces an earlier one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NameFor {
    Road(String),
    Workout {
        road: String,
        id: Option<String>,
        date: Option<NaiveDate>,
    },
}

impl HomeGroup {
    fn ask_for_name(&mut self, name: String, what: NameFor) {
        self.name = name;
        self.pending = Some(what);
        self.name_card_seen = false;
    }

    /// The ask the name answers, which is then no longer pending.
    fn take_pending(&mut self) -> Option<NameFor> {
        self.name_card_seen = false;
        self.pending.take()
    }
}

/// What a typed friend's code is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CodeState {
    Empty,
    /// A code, as shown: `K7M-4PX`.
    Valid(String),
    Invalid,
}

/// Any case, with or without dashes and spaces.
pub(super) fn code_state(text: &str) -> CodeState {
    if text.trim().is_empty() {
        return CodeState::Empty;
    }
    match relay_wire::parse_code(text).and_then(|c| relay_wire::format_code(&c)) {
        Some(c) => CodeState::Valid(c),
        None => CodeState::Invalid,
    }
}

/// A workout's first step in words, with its target: "5 min at 150 W (60% FTP)".
pub(super) fn first_step(w: &Workout, ftp: f32) -> String {
    let Some(s) = w.segments().first().copied() else {
        return "No steps".into();
    };
    step_line(&s, ftp)
}

fn step_line(s: &Segment, ftp: f32) -> String {
    let dur = crate::text::duration(s.secs);
    if s.free {
        return format!("{dur} free ride");
    }
    let (a, b) = ((s.from * ftp).round(), (s.to * ftp).round());
    let mut out = if (a - b).abs() < 1.0 {
        format!("{dur} at {a:.0} W ({:.0}% FTP)", s.from * 100.0)
    } else {
        format!("{dur} from {a:.0} to {b:.0} W")
    };
    if let Some(c) = s.cadence {
        out += &format!(" · {c:.0} rpm");
    }
    out
}

/// A road on Home's lists.
#[derive(Clone)]
struct Road {
    /// What `choose_route` takes.
    id: String,
    name: String,
    riders: u16,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The busiest road the rider can load.
    Busy,
    /// Every road is quiet: the road of the day.
    Day,
    /// The one chosen in the picker, or nothing is known of the others.
    Own,
}

/// What Home shows this frame.
struct View {
    /// Everyone riding on the server's open roads, while the count is live.
    total: Option<u32>,
    busy: Vec<Road>,
    elsewhere: u32,
    day: Road,
    now: Road,
    now_kind: Kind,
}

enum Act {
    Join(String),
    RideNow(Road, Kind),
    ConfirmName,
    CancelName,
    /// A workout to start: its id, its planned date, and whether to ride it
    /// with others on the road.
    Workout(Option<String>, Option<NaiveDate>, bool),
}

impl App {
    /// Once a frame: look at the room counts while Home shows and riding
    /// with others is on, and let go the moment it is not. A solo ride starts
    /// when Home is showing and nothing is under way.
    pub(super) fn pump_lobby(&mut self) {
        let home = self.tab == Tab::Home;
        let want = (home && self.relay_arg.is_none() && !self.group.active())
            .then(|| group::server_for(&self.store.settings))
            .flatten()
            .and_then(|s| net::parse_server(s).ok());
        if want.is_none() && !self.lobby.active() {
            if home && !self.ride_active() {
                self.join_group = false;
                self.friend_left_home();
            }
            return;
        }
        let ctx = self.egui_ctx.clone();
        self.lobby
            .sync(want.as_ref(), &self.worn, &self.paths.data, || {
                Arc::new(move || ctx.request_repaint())
            });
        self.lobby.pump();
        if home && !self.ride_active() {
            self.join_group = false;
            self.friend_left_home();
        }
    }

    /// The roads this app can load, by what a room is keyed by.
    fn loadables(&mut self) -> Vec<Loadable> {
        for r in &self.routes {
            let p = &mut self.home.prints;
            if !p.contains_key(&r.id) {
                p.insert(r.id.clone(), r.road_fingerprint());
            }
        }
        self.routes
            .iter()
            .enumerate()
            .map(|(index, r)| Loadable {
                fingerprint: self.home.prints[&r.id],
                index,
            })
            .collect()
    }

    fn road(&self, index: usize, riders: u16) -> Road {
        let r = &self.routes[index];
        Road {
            id: r.id.clone(),
            name: self.store.settings.units.route_name(&r.name),
            riders,
        }
    }

    fn home_view(&mut self) -> View {
        let loadable = self.loadables();
        let counts: Option<Vec<relay_wire::RoomCount>> = self.lobby.counts().map(<[_]>::to_vec);
        let c = counts.as_deref();
        let day_id = discovery::route_of_day(Utc::now().date_naive(), &route::BUILTIN_IDS);
        let day_index = day_id
            .and_then(|id| self.routes.iter().position(|r| r.base_id() == id))
            .unwrap_or(0);
        let busy: Vec<Road> = c
            .map(|c| discovery::busy_roads(c, &loadable))
            .unwrap_or_default()
            .into_iter()
            .map(|(i, n)| self.road(i, n))
            .collect();
        let riders_on = |index: usize| {
            busy.iter()
                .find(|b| b.id == self.routes[index].id)
                .map_or(0, |b| b.riders)
        };
        let mut day = self.road(day_index, riders_on(day_index));
        day.id = self.routes[day_index].base_id().to_string();
        let (now, now_kind) = match discovery::featured(c, &loadable, day_index) {
            _ if self.home.picked || c.is_none() => (
                self.road(self.route_idx, riders_on(self.route_idx)),
                Kind::Own,
            ),
            Featured::Busy { index, riders } => (self.road(index, riders), Kind::Busy),
            Featured::OfTheDay { .. } => (day.clone(), Kind::Day),
        };
        View {
            total: c.map(discovery::total_riding),
            elsewhere: c.map_or(0, |c| discovery::riders_elsewhere(c, &loadable)),
            busy,
            day,
            now,
            now_kind,
        }
    }

    /// Home's top: Ride now, Join a friend, Start a workout, and below them
    /// Ride with others.
    pub(super) fn home_entry(
        &mut self,
        ui: &mut egui::Ui,
        todays: Option<&(PlannedWorkout, Workout)>,
    ) {
        if !self.home.loaded {
            self.home.loaded = true;
            self.home.name = self.store.settings.rider_name.clone();
        }
        if self.friend_showing() {
            self.friend_panel(ui);
            return;
        }
        let view = self.home_view();
        let mut act: Option<Act> = None;

        let hour = Local::now().hour();
        let greeting = match hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        };
        let st = self.xp_standing();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(greeting)
                    .font(theme::semibold(22.0))
                    .color(theme::TEXT),
            );
            let tip = match st.xp_left() {
                Some(n) => format!(
                    "{} XP to level {}. Open Progress.",
                    crate::xp::fmt_xp(n),
                    st.level + 1
                ),
                None => "Top level. Open Progress.".to_string(),
            };
            let level = ui
                .add(
                    egui::Label::new(
                        RichText::new(format!("Level {}", st.level))
                            .font(theme::medium(13.0))
                            .color(ACCENT),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_text(tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if level.clicked() {
                self.tab = Tab::Progress;
            }
        });
        ui.add_space(8.0);

        let gap = 12.0;
        let w = ((ui.available_width() - gap * 2.0) / 3.0).max(250.0);
        let h = 216.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            self.card_ride_now(ui, w, h, &view, &mut act);
            self.card_friend(ui, w, h);
            self.card_workout(ui, w, h, todays, &mut act);
        });
        ui.add_space(14.0);
        self.panel_others(ui, &view, &mut act);

        match act {
            Some(Act::Join(id)) => self.ask_join(id),
            Some(Act::RideNow(road, kind)) => {
                if kind == Kind::Busy {
                    self.ask_join(road.id);
                } else {
                    self.home.take_pending();
                    self.choose_route(road.id);
                    self.home.picked = false;
                    self.load_ride(None, None);
                    self.go_ride();
                }
            }
            Some(Act::ConfirmName) => {
                let name = self.home.name.trim().to_string();
                if relay_wire::check_name(&name).is_ok() {
                    self.store.settings.rider_name = name;
                    self.group_edit.loaded = false;
                    self.mark_dirty();
                    match self.home.take_pending() {
                        Some(NameFor::Workout { road, id, date }) => {
                            self.choose_route(road);
                            self.start_workout_joined(id, date);
                        }
                        Some(NameFor::Road(id)) => self.start_joined(id),
                        None => {}
                    }
                }
            }
            Some(Act::CancelName) => {
                self.home.take_pending();
            }
            Some(Act::Workout(id, date, true)) => self.ask_workout_join(id, date),
            Some(Act::Workout(id, date, false)) => {
                self.home.take_pending();
                self.load_ride(id, date);
                self.go_ride();
            }
            None => {}
        }
    }

    /// Join the road `id`: at once, or after asking for a name.
    fn ask_join(&mut self, id: String) {
        let name = self.store.settings.rider_name.trim().to_string();
        if relay_wire::check_name(&name).is_ok() {
            self.start_joined(id);
        } else {
            self.home.ask_for_name(name, NameFor::Road(id));
        }
    }

    /// Ride the road `id` with the others on it: with `start_workout_joined`,
    /// the one place a ride is made one that connects.
    fn start_joined(&mut self, id: String) {
        if self.ride_active() {
            return;
        }
        self.choose_route(id);
        self.home.picked = false;
        self.count_near_riders();
        self.load_ride(None, None);
        self.join_group = true;
        self.go_ride();
    }

    /// How many are riding the chosen road now, from Home's room counts.
    fn count_near_riders(&mut self) {
        let print = self.routes[self.route_idx].road_fingerprint();
        self.friend.near_riders = self
            .lobby
            .counts()
            .and_then(|c| c.iter().find(|r| r.fingerprint == print))
            .map_or(0, |r| r.riders);
    }

    /// Start a workout on the chosen road with the others on it: at once,
    /// or after asking for a name.
    fn ask_workout_join(&mut self, id: Option<String>, date: Option<NaiveDate>) {
        let name = self.store.settings.rider_name.trim().to_string();
        if relay_wire::check_name(&name).is_ok() {
            self.start_workout_joined(id, date);
        } else {
            let road = self.routes[self.route_idx].id.clone();
            self.home
                .ask_for_name(name, NameFor::Workout { road, id, date });
        }
    }

    /// Ride a workout on the chosen road, joined: the others there see you
    /// and you see them. The ERG targets are the workout's, as ever.
    fn start_workout_joined(&mut self, id: Option<String>, date: Option<NaiveDate>) {
        if self.ride_active() {
            return;
        }
        self.home.picked = false;
        self.count_near_riders();
        self.load_ride(id, date);
        self.join_group = true;
        self.go_ride();
    }

    /// A card's frame, `w` by `h`.
    fn entry_frame(
        ui: &mut egui::Ui,
        w: f32,
        h: f32,
        title: &str,
        add: impl FnOnce(&mut egui::Ui),
    ) {
        ui.allocate_ui_with_layout(
            Vec2::new(w, h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::Frame::new()
                    .fill(CARD)
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(w - 32.0);
                        ui.set_min_height(h - 28.0);
                        ui.label(
                            RichText::new(title.to_uppercase())
                                .font(theme::semibold(12.0))
                                .color(theme::TEXT_DIM),
                        );
                        ui.add_space(6.0);
                        add(ui);
                    });
            },
        );
    }

    /// Ride now: a postcard of the road, who is on it, and a big Start.
    fn card_ride_now(
        &mut self,
        ui: &mut egui::Ui,
        w: f32,
        h: f32,
        view: &View,
        act: &mut Option<Act>,
    ) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let road = &view.now;
        let route = self
            .routes
            .iter()
            .find(|r| r.id == road.id || r.base_id() == road.id)
            .unwrap_or(&self.routes[self.route_idx]);
        postcard::paint(
            ui.painter(),
            rect,
            route,
            postcard::Light::at_hour(Local::now().hour()),
            ui.visuals().panel_fill,
        );
        let units = self.store.settings.units;
        let figures = match units.route_name(&route.name).split_once(" · ") {
            Some((_, f)) => f.to_string(),
            None => units.fmt_distance(route.length, 1),
        };
        let name = units
            .route_name(&route.name)
            .split(" · ")
            .next()
            .unwrap_or("")
            .to_string();
        let p = ui.painter();
        let white = |a: u8| Color32::from_white_alpha(a);
        let left = rect.left() + 16.0;
        let room = w - 32.0;
        let g = one_line(
            p,
            "RIDE NOW".into(),
            theme::semibold(12.0),
            white(200),
            room,
        );
        p.galley(Pos2::new(left, rect.top() + 14.0), g, white(200));
        let line = match (view.now_kind, road.riders) {
            (Kind::Busy, n) => format!("Busiest road: {n} riding"),
            (Kind::Day, _) => "Road of the day".to_string(),
            (Kind::Own, n) if n > 0 => format!("{n} riding here"),
            (Kind::Own, _) => "On your own, offline is fine".to_string(),
        };
        let g = one_line(p, name, theme::semibold(26.0), white(255), room);
        p.galley(Pos2::new(left, rect.top() + 34.0), g.clone(), white(255));
        let y = rect.top() + 34.0 + g.size().y + 2.0;
        let g = one_line(p, figures, theme::regular(13.5), white(220), room);
        p.galley(Pos2::new(left, y), g, white(220));
        let colour = if view.now_kind == Kind::Busy {
            theme::GOOD
        } else {
            white(235)
        };
        let g = one_line(p, line, theme::semibold(13.5), colour, room);
        p.galley(Pos2::new(left, y + 20.0), g, colour);
        let size = Vec2::new(132.0, 50.0);
        let r = Rect::from_min_size(rect.right_bottom() - size - Vec2::new(16.0, 16.0), size);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let hover = match view.now_kind {
            Kind::Busy => "Join the riders on this road",
            _ => "Open the ride and start it",
        };
        if big_play_button(&mut child, "Start", size)
            .on_hover_text(hover)
            .clicked()
            && !self.ride_active()
        {
            *act = Some(Act::RideNow(road.clone(), view.now_kind));
        }
    }

    /// Join a friend: the code box, and Ride with a friend.
    fn card_friend(&mut self, ui: &mut egui::Ui, w: f32, h: f32) {
        Self::entry_frame(ui, w, h, "Join a friend", |ui| self.friend_card(ui, w));
    }

    /// Start a workout: the chooser, and the first interval with its target.
    fn card_workout(
        &mut self,
        ui: &mut egui::Ui,
        w: f32,
        h: f32,
        todays: Option<&(PlannedWorkout, Workout)>,
        act: &mut Option<Act>,
    ) {
        let planned = todays
            .filter(|(p, _)| !p.done)
            .map(|(p, w)| (p.date, w.clone()));
        let library = self.library();
        let chosen = self
            .home
            .workout
            .clone()
            .or(planned.as_ref().map(|(_, w)| w.id.clone()))
            .or(self.ride_workout.clone())
            .unwrap_or_else(|| "endurance-60".into());
        let workout = library
            .iter()
            .find(|w| w.id == chosen)
            .or(library.first())
            .cloned();
        let ftp = self.store.settings.ftp;
        let ride_active = self.ride_active();
        let others_on = group::server_for(&self.store.settings).is_some();
        let road = self
            .store
            .settings
            .units
            .route_name(&self.routes[self.route_idx].name);
        let mut alone = self.home.workout_alone;
        Self::entry_frame(ui, w, h, "Start a workout", |ui| {
            let Some(workout) = &workout else { return };
            if planned.as_ref().is_some_and(|(_, p)| p.id == workout.id) {
                ui.label(RichText::new("Planned for today").color(theme::GOOD));
            }
            let mut pick = None;
            egui::ComboBox::from_id_salt("home-workout")
                .width(w - 32.0)
                .truncate()
                .selected_text(workout.name.clone())
                .show_ui(ui, |ui| {
                    for l in &library {
                        let label =
                            format!("{}  ·  {}", l.name, crate::text::duration(l.duration()));
                        if ui.selectable_label(l.id == workout.id, label).clicked() {
                            pick = Some(l.id.clone());
                        }
                    }
                });
            if pick.is_some() {
                self.home.workout = pick;
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    crate::text::duration(workout.duration()),
                    workout.category.label()
                ))
                .color(theme::TEXT_DIM),
            );
            ui.label(RichText::new("First").color(theme::TEXT_FAINT));
            ui.label(RichText::new(first_step(workout, ftp)).font(theme::semibold(15.0)));
            ui.add_space(4.0);
            let mut with = !alone && others_on;
            ui.add_enabled_ui(others_on, |ui| {
                let tick = ui.checkbox(&mut with, "Ride it with others");
                if others_on {
                    tick.on_hover_text(format!("Others on {road} see you ride it"));
                } else {
                    tick.on_disabled_hover_text(
                        "Riding with others is off: turn it on in Settings > Connections > Group riding",
                    );
                }
            });
            if others_on {
                alone = !with;
            }
            ui.add_space(2.0);
            let date = planned
                .as_ref()
                .filter(|(_, p)| p.id == workout.id)
                .map(|(d, _)| *d);
            if ui
                .add_enabled(
                    !ride_active,
                    egui::Button::new("Start workout").fill(ACCENT),
                )
                .clicked()
            {
                *act = Some(Act::Workout(Some(workout.id.clone()), date, with));
            }
        });
        self.home.workout_alone = alone;
    }

    /// Ride with others: how many are riding, and where.
    fn panel_others(&mut self, ui: &mut egui::Ui, view: &View, act: &mut Option<Act>) {
        let ride_active = self.ride_active();
        let server = group::server_for(&self.store.settings).map(str::to_string);
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("RIDE WITH OTHERS")
                        .font(theme::semibold(12.0))
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(4.0);
                if ride_active {
                    ui.label(RichText::new("A ride is under way.").color(theme::TEXT_DIM));
                    return;
                }
                let Some(server) = server else {
                    ui.label(RichText::new("Riding with others is off").font(theme::semibold(20.0)));
                    ui.label(
                        RichText::new(
                            "Turn it on in Settings > Connections > Group riding to see who is riding.",
                        )
                        .color(theme::TEXT_DIM),
                    );
                    return;
                };
                if let Err(e) = net::parse_server(&server) {
                    ui.label(RichText::new("Riding together").font(theme::semibold(20.0)));
                    ui.colored_label(
                        theme::WARN,
                        format!(
                            "{} Fix the server address in Settings > Connections > Group riding.",
                            e.message()
                        ),
                    );
                    return;
                }
                if let Some(what) = self.home.pending.clone() {
                    let (id, workout) = match what {
                        NameFor::Road(id) => (id, false),
                        NameFor::Workout { road, .. } => (road, true),
                    };
                    let road = self
                        .routes
                        .iter()
                        .find(|r| r.id == id || r.base_id() == id)
                        .map(|r| self.store.settings.units.route_name(&r.name))
                        .unwrap_or_default();
                    let title = if workout {
                        format!("Start your workout on {road}")
                    } else {
                        format!("Joining {road}")
                    };
                    let title = ui.label(RichText::new(title).font(theme::semibold(18.0)));
                    if !self.home.name_card_seen {
                        // The card is below the cards: bring it into view once.
                        self.home.name_card_seen = true;
                        title.scroll_to_me(Some(egui::Align::Center));
                    }
                    ui.label(RichText::new("Your rider name").color(theme::TEXT_DIM));
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.home.name)
                            .hint_text("Sam K.")
                            .char_limit(60)
                            .desired_width(240.0),
                    );
                    let name = self.home.name.trim().to_string();
                    let check = relay_wire::check_name(&name);
                    match check {
                        Ok(()) => {}
                        Err(relay_wire::NameError::Empty) => {
                            ui.label(
                                RichText::new("Other riders see this on the road.")
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        Err(e) => {
                            ui.colored_label(theme::WARN, name_problem(e));
                        }
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        let ok = check.is_ok();
                        if ui
                            .add_enabled(
                                ok,
                                egui::Button::new(if workout { "Start" } else { "Join" })
                                    .fill(ACCENT),
                            )
                            .clicked()
                            || (enter && ok)
                        {
                            *act = Some(Act::ConfirmName);
                        }
                        if ui.button("Cancel").clicked() {
                            *act = Some(Act::CancelName);
                        }
                    });
                    return;
                }
                let status = self.lobby.status();
                match view.total {
                    Some(n) => {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(n.to_string())
                                    .font(theme::semibold(34.0))
                                    .color(if n > 0 { theme::GOOD } else { theme::TEXT_DIM }),
                            );
                            let words = if n > 0 {
                                "riding now"
                            } else {
                                "No one riding right now"
                            };
                            ui.label(RichText::new(words).font(theme::semibold(20.0)));
                        });
                    }
                    None => {
                        // Not connected: say so, never "0 riding".
                        let text = match status {
                            LinkStatus::Off => String::new(),
                            s => s.text(),
                        };
                        let colour = match status {
                            LinkStatus::Unreachable | LinkStatus::Refused(_) => theme::WARN,
                            _ => theme::TEXT_DIM,
                        };
                        ui.label(
                            RichText::new(text)
                                .font(theme::semibold(20.0))
                                .color(colour),
                        );
                    }
                }
                if view.total.is_some() {
                    ui.add_space(6.0);
                    for road in view.busy.iter().take(5) {
                        self.road_row(ui, road, "riding", act);
                    }
                    if view.elsewhere > 0 {
                        ui.label(
                            RichText::new(format!(
                                "{} riders on roads you don't have",
                                view.elsewhere
                            ))
                            .color(theme::TEXT_DIM),
                        );
                    }
                    if !view.busy.iter().any(|b| b.id.starts_with(&view.day.id)) {
                        self.road_row(ui, &view.day, "road of the day, be the first", act);
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Server: {}{}",
                            server,
                            match self.lobby.operator() {
                                "" => String::new(),
                                o => format!(" · run by {o}"),
                            }
                        ))
                        .color(theme::TEXT_FAINT),
                    );
                });
                ui.label(
                    RichText::new(
                        "While Home shows, it asks the server who is riding (counts only, no \
                         room joined). You only join a ride when you press Join, or tick Ride it with \
                         others on a workout.",
                    )
                    .color(theme::TEXT_FAINT),
                );
            });
    }

    fn road_row(&self, ui: &mut egui::Ui, road: &Road, what: &str, act: &mut Option<Act>) {
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            let count = if road.riders > 0 {
                RichText::new(format!("● {}", road.riders)).color(theme::GOOD)
            } else {
                RichText::new("○").color(theme::TEXT_FAINT)
            };
            ui.label(count.font(theme::semibold(15.0)));
            ui.label(RichText::new(&road.name).font(theme::semibold(15.0)));
            ui.label(RichText::new(what).color(theme::TEXT_DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("Join").fill(ACCENT)).clicked() {
                    *act = Some(Act::Join(road.id.clone()));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_box_takes_any_case_dashes_and_spaces() {
        let want = CodeState::Valid("K7M-4PX".into());
        for typed in ["K7M-4PX", "k7m-4px", "k7m4px", " K7M 4PX ", "k-7-m 4 p-x"] {
            assert_eq!(code_state(typed), want, "{typed:?}");
        }
        assert_eq!(code_state(""), CodeState::Empty);
        assert_eq!(code_state("  "), CodeState::Empty);
        // Too short, too long, and letters a code never has (0, O, 1, I, L).
        for typed in [
            "K7M-4P", "K7M-4PXX", "K7M-4P0", "K7M-4PO", "K7M-4P1", "k7m 4pl",
        ] {
            assert_eq!(code_state(typed), CodeState::Invalid, "{typed:?}");
        }
    }

    #[test]
    fn a_later_ask_for_a_name_replaces_an_earlier_one() {
        let mut h = HomeGroup::default();
        h.ask_for_name(
            "A".into(),
            NameFor::Workout {
                road: "valley".into(),
                id: Some("w1".into()),
                date: None,
            },
        );
        // Ride now on a busy road asks to join that road instead.
        h.ask_for_name("A".into(), NameFor::Road("alpe".into()));
        assert_eq!(h.take_pending(), Some(NameFor::Road("alpe".into())));
        // Nothing is left to start once it is taken, or cancelled.
        assert_eq!(h.take_pending(), None);
        h.ask_for_name(
            "A".into(),
            NameFor::Workout {
                road: "valley".into(),
                id: None,
                date: None,
            },
        );
        h.take_pending();
        assert_eq!(h.pending, None);
    }

    #[test]
    fn a_workout_shows_its_first_interval_and_target() {
        let seg = |from, to, free, cadence| Segment {
            start: 0.0,
            secs: 300.0,
            from,
            to,
            free,
            cadence,
        };
        assert_eq!(
            step_line(&seg(0.6, 0.6, false, None), 250.0),
            "5 min at 150 W (60% FTP)"
        );
        assert_eq!(
            step_line(&seg(0.5, 0.75, false, Some(90.0)), 200.0),
            "5 min from 100 to 150 W · 90 rpm"
        );
        assert_eq!(
            step_line(&seg(0.0, 0.0, true, None), 200.0),
            "5 min free ride"
        );
        // And a real workout names its first step.
        let w = workout::builtin().into_iter().next().unwrap();
        let line = first_step(&w, 250.0);
        assert!(
            line.starts_with(&crate::text::duration(w.segments()[0].secs)),
            "{line}"
        );
    }
}
