//! Riding with a friend by code: Ride with a friend (the server makes a new
//! private ride and says its code, which is shown big to read out) and Join
//! a friend (type the code: look it up, show the road and who is on it,
//! switch to that road, then join). Both use the one connection `group::Link`
//! makes; this file is only what the rider sees and decides.
//!
//! A ride that is under way is never ended by joining: the rider is asked.

use super::*;
use crate::group::bots::Bots;
use crate::group::join::{self, HaveRoute, Next, Road};
use crate::group::lobby::Reply;
use crate::group::{self, net, RoomAsk, Status as LinkStatus};
use std::time::Duration;

/// How long to wait for the server's answer to a code.
const ANSWER_WITHIN: Duration = Duration::from_secs(8);

/// How long "Start near the riders" waits for the first positions.
const NEAR_BUFFER: Duration = Duration::from_secs(4);

/// "Start near the riders" on an open road, while the ride is getting ready.
#[derive(Debug, Clone, Copy, Default)]
enum Near {
    #[default]
    Idle,
    /// Connected at the rider's word, waiting for the first positions.
    Finding { since: Instant },
}

/// Where a ride with a friend is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Stage {
    #[default]
    Off,
    /// A new private ride, connecting: the code is on Home to read out.
    Panel,
    /// Riding (or about to), in a private room.
    Riding,
}

/// Looking up a friend's code.
#[derive(Debug, Clone, Default)]
enum Look {
    #[default]
    Idle,
    Looking {
        code: String,
        since: Instant,
    },
    /// The road and the riders on it, to be joined.
    Found {
        code: String,
        road: Road,
    },
    Said(String),
}

/// What waits for the rider's answer to "a ride is under way".
#[derive(Debug, Clone)]
enum Pending {
    New,
    Look(String),
    Join(String, Road),
}

/// What the app keeps about riding with a friend.
#[derive(Default)]
pub(super) struct Friend {
    /// The private room this ride asks for; `None` unless riding with a
    /// friend. (The open road is `App::join_group`.)
    pub(super) ask: Option<RoomAsk>,
    pub(super) stage: Stage,
    look: Look,
    pending: Option<Pending>,
    copied: Option<Instant>,
    /// The rider to start beside, picked while the ride is getting ready.
    pub(super) beside: Option<join::Beside>,
    near: Near,
    /// Riders Home counted on the open road when it was joined: whether
    /// "Start near the riders" is offered.
    pub(super) near_riders: u16,
    /// Where the bunch is, once found: the start takes it.
    near_spot: Option<f64>,
}

/// What a refused lookup or join says.
pub(super) fn refusal_words(code: u8) -> &'static str {
    use relay_wire::reject;
    match code {
        reject::NO_SUCH_ROOM => join::NO_RIDE,
        reject::ROOM_FULL => "That ride is full",
        reject::WRONG_ROUTE => "That ride is on a different road",
        reject::RATE_LIMITED | reject::SERVER_FULL => "The server is busy: try again in a moment",
        _ => "The server said no",
    }
}

impl App {
    /// A friend ride is over (or never was): the room is let go.
    pub(super) fn friend_clear(&mut self) {
        self.friend.ask = None;
        self.friend.stage = Stage::Off;
        self.friend.beside = None;
        self.friend.near = Near::Idle;
        self.friend.near_spot = None;
    }

    /// Whether the open road is being asked for riders' positions before the
    /// ride starts (the one time the app connects while Ready on an open
    /// road).
    pub(super) fn near_finding(&self) -> bool {
        matches!(self.friend.near, Near::Finding { .. })
    }

    /// The code screen is up (in place of Home's cards).
    pub(super) fn friend_showing(&self) -> bool {
        self.friend.stage == Stage::Panel
    }

    /// Home shows with no ride under way: a friend ride that was never
    /// started is let go. (The code screen itself stays until the rider
    /// starts or cancels.)
    pub(super) fn friend_left_home(&mut self) {
        if self.friend.stage != Stage::Panel {
            self.friend_clear();
        }
    }

    fn server_set(&self) -> bool {
        group::server_for(&self.store.settings).is_some_and(|s| net::parse_server(s).is_ok())
    }

    /// Why Join a friend is greyed out.
    fn friend_off_reason(&self) -> &'static str {
        match group::server_for(&self.store.settings) {
            None => "Riding with others is off. Turn it on in Settings > Connections",
            Some(s) if net::parse_server(s).is_err() => {
                "The server address in Settings isn't valid"
            }
            Some(_) => "Not available right now",
        }
    }

    /// What a friend's code is, if the app is in a private ride: for the
    /// HUD's corner. Plain form.
    fn friend_code(&self) -> Option<String> {
        let code = self.group.code();
        match (&self.friend.ask, code) {
            (Some(_), c) if !c.is_empty() => Some(c.to_string()),
            (Some(RoomAsk::Private(c)), _) => Some(c.clone()),
            _ => None,
        }
    }

    // ------------------------------------------------------------ starting

    /// Ride with a friend: a new private ride on the road chosen now.
    fn friend_new(&mut self) {
        if join::start(self.ride_active()) == join::Start::AskFirst {
            self.friend.pending = Some(Pending::New);
            return;
        }
        self.load_ride(None, None);
        self.group.stop();
        self.friend.ask = Some(RoomAsk::NewPrivate);
        self.friend.stage = Stage::Panel;
        self.friend.look = Look::Idle;
    }

    /// Ask the server about a code, or ask the rider first.
    fn friend_look(&mut self, code: String) {
        if !self.lobby.active() && join::start(self.ride_active()) == join::Start::AskFirst {
            // Home is not asking the server (a ride with others is under
            // way): finish it first, then ask.
            self.friend.pending = Some(Pending::Look(code));
            return;
        }
        self.lobby.lookup(&code);
        self.friend.look = Look::Looking {
            code,
            since: Instant::now(),
        };
    }

    /// Switch to the friend's road and join their ride.
    fn friend_go(&mut self, code: String, road: Road) {
        if join::start(self.ride_active()) == join::Start::AskFirst {
            self.friend.pending = Some(Pending::Join(code, road));
            return;
        }
        if let Some(spec) = road.new_random {
            if !self.store.random_routes.iter().any(|r| r.id() == spec.id()) {
                self.store.random_routes.push(spec);
                self.rebuild_routes();
                self.mark_dirty();
            }
        }
        self.choose_route(road.route_id);
        self.home.picked = false;
        self.load_ride(None, None);
        self.group.stop();
        self.friend.ask = Some(RoomAsk::Private(code));
        self.friend.stage = Stage::Riding;
        self.friend.look = Look::Idle;
        self.go_ride();
    }

    /// Once a frame: take in the server's answer to a code.
    pub(super) fn pump_friend(&mut self) {
        self.pump_beside();
        self.pump_near();
        let reply = self.lobby.take_reply();
        let Look::Looking { code, since } = self.friend.look.clone() else {
            return;
        };
        let say = |s: &str| Look::Said(s.to_string());
        self.friend.look = match reply {
            Some(Reply::Info(info)) => {
                let have: Vec<HaveRoute> = self
                    .routes
                    .iter()
                    .map(|r| HaveRoute {
                        id: r.id.clone(),
                        fingerprint: r.road_fingerprint(),
                    })
                    .collect();
                match join::plan(&info, &have).next() {
                    Next::Say(s) => Look::Said(s),
                    Next::Show(road) => Look::Found { code, road },
                }
            }
            Some(Reply::Refused(c)) => say(refusal_words(c)),
            None if since.elapsed() > ANSWER_WITHIN => say("No answer from the server: try again"),
            None => {
                self.egui_ctx
                    .request_repaint_after(Duration::from_millis(500));
                return;
            }
        };
    }

    // -------------------------------------------------------- start beside

    /// While the ride is getting ready: let go of a pick whose rider has
    /// left (with a note), or that no longer applies.
    fn pump_beside(&mut self) {
        let Some(pick) = self.friend.beside.clone() else {
            return;
        };
        if self.ride.state != ride::State::Ready {
            self.friend.beside = None;
            return;
        }
        let present: Vec<u32> = self.others.people().iter().map(|l| l.id).collect();
        if join::pick_left(Some(&pick), &present) {
            self.friend.beside = None;
            self.notify(format!(
                "{} left: you will start at the normal place",
                pick.name
            ));
        }
    }

    /// While "Start near the riders" waits: start at the bunch once positions
    /// arrive, or at the usual place when none do in time.
    fn pump_near(&mut self) {
        let Near::Finding { since } = self.friend.near else {
            return;
        };
        if self.ride.state != ride::State::Ready || !self.can_start() {
            self.friend.near = Near::Idle;
            return;
        }
        let route = &self.routes[self.route_idx];
        let spots: Vec<f64> = self.others.people().iter().map(|l| l.d).collect();
        let spot = join::bunch_spot(&spots, route.length, route.is_loop());
        if spot.is_none() && since.elapsed() < NEAR_BUFFER {
            self.egui_ctx
                .request_repaint_after(Duration::from_millis(200));
            return;
        }
        self.friend.near = Near::Idle;
        match spot {
            Some(s) => self.friend.near_spot = Some(s),
            None => self.notify("No riders found nearby: starting at the usual place"),
        }
        self.start_ride();
    }

    /// Where the ride will begin if started now: the picked rider's spot on
    /// this road.
    pub(super) fn beside_spot(&self) -> Option<f64> {
        let pick = self.friend.beside.as_ref()?;
        let l = self.others.people().into_iter().find(|l| l.id == pick.id)?;
        let route = &self.routes[self.route_idx];
        Some(join::start_beside_way(
            l.d,
            route.length,
            route.is_loop(),
            l.back,
        ))
    }

    /// Whether the rider picked is oncoming: you then start facing back.
    fn beside_oncoming(&self) -> bool {
        self.friend.beside.as_ref().is_some_and(|pick| {
            self.others
                .people()
                .iter()
                .any(|l| l.id == pick.id && l.back)
        })
    }

    /// Start a ready ride: beside the rider picked, if there is one, else at
    /// the normal place.
    pub(super) fn start_ride(&mut self) {
        if self.near_finding() {
            // The buffer starts the ride itself: no double start.
            return;
        }
        if self.ride.state == ride::State::Ready {
            let oncoming = self.beside_oncoming();
            let route = &self.routes[self.route_idx];
            // The gap behind is applied once: `beside_spot` has it already,
            // the bunch's spot does not.
            let near = self
                .friend
                .near_spot
                .take()
                .map(|s| join::start_beside_way(s, route.length, route.is_loop(), false));
            if let Some(spot) = self.beside_spot().or(near) {
                let ghost = join::begin_beside(&mut self.ride, spot, oncoming);
                if ghost {
                    self.notify("Your ghost was let go: it rides from the start line");
                }
            }
            self.friend.beside = None;
        }
        self.ride.start();
    }

    /// While getting ready with others in the room: who to start beside.
    pub(super) fn beside_panel(&mut self, ctx: &egui::Context) {
        if self.ride.state != ride::State::Ready
            || self.ride.mode != Mode::Route
            || self.tab != Tab::Ride
        {
            return;
        }
        let mut others = self.others.people();
        let finding = self.near_finding();
        let offer = !finding
            && others.is_empty()
            && self.join_group
            && self.friend.ask.is_none()
            && self.friend.near_riders > 0;
        if !finding && !offer && others.is_empty() {
            return;
        }
        let mut near = false;
        let mut stop_near = false;
        others.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        let picked = self.friend.beside.as_ref().map(|b| b.id);
        let mut choose = None;
        let mut clear = false;
        egui::Window::new("Start beside")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::LEFT_BOTTOM, [14.0, -130.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("START BESIDE")
                        .font(theme::semibold(12.0))
                        .color(theme::TEXT_DIM),
                );
                if finding {
                    ui.label(RichText::new("Finding riders…").color(theme::TEXT_DIM));
                    if ui.small_button("Cancel").clicked() {
                        stop_near = true;
                    }
                    return;
                }
                if others.is_empty() {
                    if ui
                        .add(egui::Button::new("Start near the riders").fill(ACCENT))
                        .on_hover_text("Join the road now and start where the riders are")
                        .clicked()
                    {
                        near = true;
                    }
                    return;
                }
                for l in others.iter().take(6) {
                    let on = picked == Some(l.id);
                    let label = format!("Start beside {}", l.name);
                    if ui
                        .add(egui::Button::new(label).fill(if on { ACCENT } else { CARD }))
                        .clicked()
                    {
                        if on {
                            clear = true;
                        } else {
                            choose = Some(join::Beside {
                                id: l.id,
                                name: l.name.clone(),
                            });
                        }
                    }
                }
                match self.friend.beside.as_ref() {
                    Some(b) => {
                        ui.label(
                            RichText::new(format!("You will appear beside {}", b.name))
                                .color(theme::GOOD),
                        );
                        if ui.small_button("Start at the normal place").clicked() {
                            clear = true;
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new("Or press Start to begin at the start line")
                                .color(theme::TEXT_DIM),
                        );
                    }
                }
            });
        if near {
            self.friend.near = Near::Finding {
                since: Instant::now(),
            };
        }
        if stop_near {
            self.friend.near = Near::Idle;
        }
        if clear {
            self.friend.beside = None;
        } else if choose.is_some() {
            self.friend.beside = choose;
        }
    }

    // ------------------------------------------------- virtual riders

    /// The road has no other people on it: the ride is solo, or an open
    /// road Home counted nobody on, or a private ride nobody else is in yet.
    fn road_is_empty(&self) -> bool {
        self.others.human_spots().next().is_none()
            && !self.near_finding()
            && !(self.join_group && self.friend.near_riders > 0)
            && !matches!(self.group.status(), LinkStatus::Connected { others } if others > 0)
    }

    /// Whether the Empty road card is to be offered now.
    fn bots_offer_applies(&self) -> bool {
        self.ride.state == ride::State::Ready
            && self.ride.mode == Mode::Route
            && self.tab == Tab::Ride
            && self.store.settings.virtual_riders.asks()
            && self.bots.is_none()
            && !self.bots_declined
            && self.road_is_empty()
    }

    /// The Virtual riders setting at work, once a frame: Never lets none
    /// stay, a set that is not the choice's (changed mid-ride) or is not
    /// allowed in this kind of ride goes, and a Fill choice makes the riders for a route ride (open
    /// road, private or solo, not in a kind of ride that forbids them) or
    /// moves their target. Ask me leaves it to the card. `--bots N` rides
    /// as given.
    pub(super) fn keep_virtual_riders(&mut self) {
        let choice = self.store.settings.virtual_riders;
        if self.bots_arg.is_some() {
            return;
        }
        let allowed = crate::group::two_way::bots_rule(self.ride_kind()).is_ok();
        // The wrong set for the choice (it changed mid-ride, or this kind of
        // ride does not have them) goes; the next pass makes the right one.
        if self
            .bots
            .as_ref()
            .is_some_and(|b| !allowed || !b.suits(choice))
        {
            self.bots = None;
            self.others.clear_virtual();
        }
        let Some(target) = choice.fill_target() else {
            return;
        };
        match &mut self.bots {
            Some(bots) => bots.set_target(target),
            None => {
                let on_road = self.ride.mode == Mode::Route
                    && (self.tab == Tab::Ride || self.ride.state != ride::State::Ready);
                if on_road && allowed {
                    self.bots = Some(Bots::filling(bench::bots_seed(), target, true));
                }
            }
        }
    }

    /// Whether the Start beside panel has riders to pick or the Start near
    /// the riders buffer is running.
    fn beside_applies(&self) -> bool {
        self.ride.mode == Mode::Route
            && (!self.others.people().is_empty()
                || (self.join_group && self.friend.ask.is_none() && self.friend.near_riders > 0))
    }

    /// A ready ride that could start at once waits for a choice first.
    pub(super) fn hold_for_choice(&self) -> bool {
        hold_in_ready(
            self.trainer_link().is_some(),
            self.bots_offer_applies(),
            self.beside_applies(),
            self.near_finding(),
        )
    }

    /// While getting ready on an empty road: offer three virtual riders.
    /// The choice is for this ride only and is not saved.
    pub(super) fn bots_card(&mut self, ctx: &egui::Context) {
        if !self.bots_offer_applies() {
            return;
        }
        let mut choice = None;
        egui::Window::new("Empty road")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::LEFT_BOTTOM, [14.0, -130.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("EMPTY ROAD")
                        .font(theme::semibold(12.0))
                        .color(theme::TEXT_DIM),
                );
                ui.label(RichText::new("No one else is on this road.").color(theme::TEXT_DIM));
                if ui
                    .add(
                        egui::Button::new("Ride with 3 virtual riders")
                            .fill(CARD)
                            .stroke(egui::Stroke::new(1.0, theme::TEXT_DIM)),
                    )
                    .on_hover_text("Three riders made on this computer: only you see them")
                    .clicked()
                {
                    choice = Some(true);
                }
                if ui
                    .add(egui::Button::new("Ride on my own").fill(ACCENT))
                    .clicked()
                {
                    choice = Some(false);
                }
            });
        match choice {
            Some(true) => self.bots = Some(Bots::new(bench::bots_seed())),
            Some(false) => self.bots_declined = true,
            None => {}
        }
    }

    // ---------------------------------------------------------- the cards

    /// The road's name as Home shows it.
    fn friend_road_name(&self, road: &Road) -> String {
        let name = self
            .routes
            .iter()
            .find(|r| r.id == road.route_id)
            .map_or(road.name.as_str(), |r| r.name.as_str());
        self.store
            .settings
            .units
            .route_name(name)
            .split(" · ")
            .next()
            .unwrap_or("")
            .to_string()
    }

    /// The body of Home's Join a friend card.
    pub(super) fn friend_card(&mut self, ui: &mut egui::Ui, w: f32) {
        let server = self.server_set();
        let typed = super::home_group::code_state(&self.home.code);
        if let Look::Found { code, road } = self.friend.look.clone() {
            let name = self.friend_road_name(&road);
            ui.label(RichText::new(name).font(theme::semibold(20.0)));
            let riders = match road.riders {
                1 => "1 rider on it now".to_string(),
                n => format!("{n} riders on it now"),
            };
            ui.label(RichText::new(riders).color(theme::GOOD));
            ui.label(RichText::new("You will ride this road with them.").color(theme::TEXT_DIM));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("Join").fill(ACCENT)).clicked() {
                    self.friend.look = Look::Idle;
                    self.friend_go(code, road);
                }
                if ui.button("Cancel").clicked() {
                    self.friend.look = Look::Idle;
                }
            });
            return;
        }
        ui.label(
            RichText::new("Type the code your friend read out or texted.").color(theme::TEXT_DIM),
        );
        ui.add_space(6.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.home.code)
                .hint_text("K7M-4PX")
                .font(theme::semibold(20.0))
                .char_limit(16)
                .desired_width(w - 32.0),
        );
        let looking = matches!(self.friend.look, Look::Looking { .. });
        match (&self.friend.look, typed.clone()) {
            (Look::Looking { .. }, _) => {
                ui.label(RichText::new("Looking for that ride…").color(theme::TEXT_DIM));
            }
            (Look::Said(s), _) => {
                ui.colored_label(theme::WARN, s);
            }
            (_, super::home_group::CodeState::Empty) => {}
            (_, super::home_group::CodeState::Valid(c)) => {
                ui.colored_label(theme::GOOD, format!("{c}: that looks right"));
            }
            (_, super::home_group::CodeState::Invalid) => {
                ui.colored_label(theme::WARN, "Codes are 6 letters and digits, like K7M-4PX");
            }
        }
        // Typing again clears what was said about the last code.
        if r.changed() && matches!(self.friend.look, Look::Said(_)) {
            self.friend.look = Look::Idle;
        }
        ui.add_space(6.0);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let code = join::typed_code(&self.home.code);
        ui.horizontal(|ui| {
            let ok = server && !looking && code.is_some();
            let join = ui
                .add_enabled(ok, egui::Button::new("Join").fill(ACCENT))
                .on_disabled_hover_text(if server {
                    "Type the six letters and digits first"
                } else {
                    self.friend_off_reason()
                });
            if (join.clicked() || (enter && ok)) && ok {
                if let Some(code) = code {
                    self.friend_look(code);
                }
            }
            if ui
                .add_enabled(server && !looking, egui::Button::new("Ride with a friend"))
                .on_hover_text("Start a private ride and get a code to give your friend")
                .on_disabled_hover_text(self.friend_off_reason())
                .clicked()
            {
                self.friend_new();
            }
        });
        if !server {
            ui.label(RichText::new(self.friend_off_reason()).color(theme::TEXT_FAINT));
        }
    }

    /// Ride with a friend: the code to read out, big.
    pub(super) fn friend_panel(&mut self, ui: &mut egui::Ui) {
        let road = self
            .routes
            .get(self.route_idx)
            .map(|r| self.store.settings.units.route_name(&r.name))
            .unwrap_or_default();
        let road = road.split(" · ").next().unwrap_or("").to_string();
        let status = self.group.status();
        let code = crate::group::join::typed_code(self.group.code())
            .and_then(|c| relay_wire::format_code(&c));
        let mut start = false;
        let mut cancel = false;
        let mut copy = None;
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(24, 20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("RIDE WITH A FRIEND")
                        .font(theme::semibold(12.0))
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(format!("A private ride on {road}")).font(theme::semibold(20.0)));
                ui.add_space(10.0);
                match &code {
                    Some(c) => {
                        ui.label(
                            RichText::new(c)
                                .font(theme::bold(84.0))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(
                                "Give your friend this code. They type it under Join a friend on Home.",
                            )
                            .color(theme::TEXT_DIM),
                        );
                        copy = Some(c.clone());
                    }
                    None => {
                        let (text, colour) = match status {
                            LinkStatus::Unreachable | LinkStatus::Refused(_) => {
                                (status.text(), theme::WARN)
                            }
                            _ => ("Getting your code…".to_string(), theme::TEXT_DIM),
                        };
                        ui.label(RichText::new(text).font(theme::semibold(22.0)).color(colour));
                    }
                }
                ui.add_space(8.0);
                if code.is_some() {
                    ui.label(RichText::new(status.text()).color(match status {
                        LinkStatus::Connected { others } if others > 0 => theme::GOOD,
                        _ => theme::TEXT_DIM,
                    }));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(code.is_some(), egui::Button::new("Copy"))
                        .clicked()
                    {
                        if let Some(c) = &copy {
                            ui.ctx().copy_text(c.clone());
                            self.friend.copied = Some(Instant::now());
                        }
                    }
                    if self
                        .friend
                        .copied
                        .is_some_and(|t| t.elapsed().as_secs_f32() < 2.5)
                    {
                        ui.label(RichText::new("Copied").color(theme::GOOD));
                        ui.ctx().request_repaint_after(Duration::from_millis(600));
                    }
                    if ui
                        .add(egui::Button::new("Start").fill(ACCENT))
                        .on_hover_text("Open the ride; your friend can join before or after you start")
                        .clicked()
                    {
                        start = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if start {
            self.friend.stage = Stage::Riding;
            self.go_ride();
        }
        if cancel {
            self.friend_clear();
        }
    }

    // ------------------------------------------------------ a ride is on

    /// "A ride is under way": keep it, or finish and save it and carry on.
    pub(super) fn friend_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.friend.pending.clone() else {
            return;
        };
        let what = match &pending {
            Pending::New => "Starting a private ride",
            Pending::Look(_) | Pending::Join(..) => "Joining your friend",
        };
        let mut keep = false;
        let mut finish = false;
        egui::Window::new("A ride is under way")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(format!(
                    "{what} starts a new ride. Your ride so far can be finished and saved first, or you can keep riding it on your own."
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new("Finish and save this ride, then go").fill(ACCENT))
                        .clicked()
                    {
                        finish = true;
                    }
                    if ui.button("Keep riding solo").clicked() {
                        keep = true;
                    }
                });
            });
        if keep {
            self.friend.pending = None;
        } else if finish {
            self.friend.pending = None;
            self.finish_ride();
            if self.ride_active() {
                // It could not be saved: nothing was ended, nothing starts.
                return;
            }
            match pending {
                Pending::New => self.friend_new(),
                Pending::Look(code) => self.friend_look(code),
                Pending::Join(code, road) => self.friend_go(code, road),
            }
        }
    }

    // -------------------------------------------------------------- HUD

    /// The ride's code, small in the top corner of the HUD, so a friend who
    /// is late can be given it. Open-road rides show nothing.
    pub(super) fn paint_friend_code(&self, painter: &egui::Painter, view: Rect) {
        let Some(code) = self.friend_code().and_then(|c| relay_wire::format_code(&c)) else {
            return;
        };
        let pos = Pos2::new(view.right() - 14.0, view.top() + 6.5);
        let galley = painter.layout_no_wrap(
            format!("Ride code {code}"),
            theme::medium(11.5),
            theme::HUD_DIM,
        );
        let r = Align2::RIGHT_CENTER.anchor_size(pos, galley.size());
        painter.rect_filled(
            r.expand2(Vec2::new(6.0, 0.5)),
            CornerRadius::same(6),
            Color32::from_black_alpha(110),
        );
        painter.galley(r.min, galley, theme::HUD_DIM);
    }
}

/// Whether a ride that a ready trainer would start at once stays in Ready:
/// when there is a choice to make first (the virtual riders offer, riders to
/// start beside) or the Start near the riders buffer is running. It then
/// starts the usual way: Start, Space, the phone remote, or pedalling.
pub(super) fn hold_in_ready(
    trainer_ready: bool,
    offer: bool,
    beside: bool,
    buffering: bool,
) -> bool {
    trainer_ready && (offer || beside || buffering)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_trainer_starts_at_once_unless_there_is_a_choice() {
        assert!(!hold_in_ready(true, false, false, false));
        assert!(hold_in_ready(true, true, false, false));
        assert!(hold_in_ready(true, false, true, false));
        assert!(hold_in_ready(true, false, false, true));
        assert!(hold_in_ready(true, true, true, true));
    }

    #[test]
    fn no_trainer_means_nothing_to_hold() {
        for (o, b, f) in [
            (false, false, false),
            (true, false, false),
            (true, true, true),
        ] {
            assert!(!hold_in_ready(false, o, b, f));
        }
    }

    #[test]
    fn refusals_have_plain_words() {
        use relay_wire::reject;
        assert_eq!(
            refusal_words(reject::NO_SUCH_ROOM),
            "No ride with that code"
        );
        assert_eq!(refusal_words(reject::ROOM_FULL), "That ride is full");
        assert!(refusal_words(reject::RATE_LIMITED).contains("busy"));
    }
}
