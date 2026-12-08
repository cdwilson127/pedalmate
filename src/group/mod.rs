//! Riding with others: the store of the riders around you (`riders`),
//! simulated riders to try it with (`sim`), who you are to a relay (`me`)
//! and the connection itself (`net`, and `Link` here, which the app drives
//! once a frame). Nothing here touches the graphics card.
//!
//! A ride is solo until the rider presses Join on Home (or starts Ride now on
//! a road with people on it), and nothing connects while the rider has
//! riding with others switched off.
//! While a ride is solo `Link` never starts the network thread: no socket
//! is opened, no name is resolved, nothing is sent. (Home's own look at the
//! room counts is `lobby`, which never joins a room.)

pub mod bots;
pub mod discovery;
pub mod join;
pub mod lobby;
pub mod me;
pub mod net;
pub mod reactions;
pub mod riders;
pub mod sim;
#[cfg(test)]
mod tests;
pub mod two_way;

use crate::route::Route;
use crate::routegen::RandomRoute;
use crate::store::Settings;
use crate::world::{Bike, Look};
pub use net::RoomAsk;
use net::{Event, Handle, Phase, Sample, ServerUrl, UrlError, Wake};
use relay_wire::{
    flag, leave, move_along, reaction, Kit, Place, RoutePlace, RouteRef, SnapshotEntry,
};
use riders::{Dress, Riders, Update};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

// ----------------------------------------------------------- when to join

/// What the settings and the ride ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A solo ride (or nothing is being ridden): no connection.
    Off,
    /// Joining, but the server's address is no good.
    BadServer(UrlError),
    /// Ride with this server.
    Ride(ServerUrl),
}

/// PedalMate's own relay: what an empty server address means.
pub const DEFAULT_SERVER: &str = "wss://5-223-89-208.sslip.io/v1";

/// The server riding with others uses: `None` when the rider has switched
/// riding with others off; the address they typed, if any; else the default.
/// Every place that connects asks here.
pub fn server_for(settings: &Settings) -> Option<&str> {
    if !settings.group_online {
        return None;
    }
    let typed = settings.group_server.trim();
    Some(if typed.is_empty() {
        DEFAULT_SERVER
    } else {
        typed
    })
}

/// Whether a ride in `mode` that has `begun` is one that joins a road: a
/// route ride or a workout (a slope or heart rate ride has no road to share).
pub fn rides_a_road(mode: crate::ride::Mode, begun: bool) -> bool {
    begun && matches!(mode, crate::ride::Mode::Route | crate::ride::Mode::Workout)
}

/// Whether to be connected now. `joined` is whether the rider chose to ride
/// with others on this ride (Join on Home); `server` is `server_for`;
/// `relay_arg` is the benchmark's `--relay`, which stands in for both for
/// one run, whatever the switch says. Only a route ride or a workout joins
/// a road (`riding_road`: begun, and not a slope or heart rate ride).
pub fn target(
    joined: bool,
    server: Option<&str>,
    relay_arg: Option<&str>,
    riding_road: bool,
) -> Target {
    let (on, server) = match (relay_arg, server) {
        (Some(a), _) => (true, a),
        (None, Some(s)) => (joined, s),
        (None, None) => (false, ""),
    };
    if !on || !riding_road {
        return Target::Off;
    }
    match net::parse_server(server) {
        Ok(url) => Target::Ride(url),
        Err(e) => Target::BadServer(e),
    }
}

// ----------------------------------------------------------------- status

/// What the connection is doing, for the HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    /// In the room with this many others.
    Connected {
        others: u16,
    },
    Reconnecting,
    Unreachable,
    Refused(u8),
}

impl Status {
    /// The words for the HUD (empty when off). Only a live connection ever
    /// says how many are riding: a count from before the connection broke
    /// is not shown.
    pub fn text(self) -> String {
        match self {
            Status::Off => String::new(),
            Status::Connecting => "Connecting…".into(),
            Status::Connected { others: 0 } => "No one else here yet".into(),
            Status::Connected { others } => format!("Riding with {others}"),
            Status::Reconnecting => "Reconnecting…".into(),
            Status::Unreachable => "Can't reach the server".into(),
            Status::Refused(code) => match code {
                relay_wire::reject::SERVER_FULL => "The server is full".into(),
                relay_wire::reject::ROOM_FULL => "This road is full".into(),
                relay_wire::reject::NO_SUCH_ROOM => "No ride with that code".into(),
                relay_wire::reject::WRONG_ROUTE => "That ride is on a different road".into(),
                relay_wire::reject::RATE_LIMITED => "The server is busy, trying again".into(),
                relay_wire::reject::UNSUPPORTED_VERSION => {
                    "This server needs a different version".into()
                }
                relay_wire::reject::NOT_SUPPORTED => "This server can't do that".into(),
                _ => "The server said no".into(),
            },
        }
    }
}

// ---------------------------------------------------------------- mapping

/// How a kit on the wire looks to the rider store.
///
/// A club this app knows is drawn in the club's colours, whatever colours
/// came with it, so a club looks the same everywhere; an unknown club is
/// drawn in the colours sent.
pub fn dress_of(kit: Option<Kit>) -> Dress {
    match kit {
        None => Dress::default(),
        Some(sent) => {
            let k = relay_wire::worn(sent);
            Dress {
                jersey: Some(k.jersey),
                kit: Some([k.helmet, k.gloves, k.socks, k.shoes]),
                paint: Some(k.frame),
                bike: Some(bike_of(k.bike)),
                look: look_of(&k),
                club: sent.club,
                workout: sent.workout,
            }
        }
    }
}

/// A kit's jersey design, second colour and wheels. A design this app does
/// not know is drawn plain.
pub fn look_of(k: &Kit) -> Look {
    Look {
        design: if crate::catalogue::Kind::Design.get(k.design).is_some() {
            k.design
        } else {
            0
        },
        second: k.second,
        wheels: k.wheels,
    }
}

/// The bike a kit's `bike` byte names (0 classic, 1 aero, 2 climbing): a
/// byte from a newer app, whose frame this one does not have, is the aero.
pub fn bike_of(id: u8) -> Bike {
    match id {
        crate::catalogue::CLASSIC => Bike::Classic,
        crate::catalogue::CLIMBING => Bike::Climbing,
        _ => Bike::Aero,
    }
}

/// The kit byte for `bike` (the classic when none is given: the scene's).
pub fn bike_id(bike: Option<Bike>) -> u8 {
    match bike {
        Some(Bike::Aero) => crate::catalogue::AERO,
        Some(Bike::Climbing) => crate::catalogue::CLIMBING,
        _ => crate::catalogue::CLASSIC,
    }
}

/// A crowd rider's bike and look from `draw` (a random number): any frame,
/// design and wheels in the catalogue. Locks are for you, not for how
/// others look.
pub fn crowd_look(draw: f64, second: [u8; 3]) -> (Bike, Look) {
    let l = crate::catalogue::Look::from_seed(draw.to_bits());
    (
        bike_of(l.frame),
        Look {
            design: l.design,
            second,
            wheels: Some(l.wheels),
        },
    )
}

/// Where a rider at `offset_m` along the road is, as a distance near
/// `me_d`: on a loop, the lap that puts them closest to you.
pub fn unroll(offset_m: f64, me_d: f64, lap: Option<f64>) -> f64 {
    match lap {
        Some(l) if l > 0.0 => offset_m + ((me_d - offset_m) / l).round() * l,
        _ => offset_m,
    }
}

/// The wire does not carry cadence. A rider who is going and putting power
/// in turns the cranks at a believable rate; one who is not, does not.
fn cadence_guess(power_w: u16, speed_ms: f64) -> f32 {
    if speed_ms < 0.3 || power_w == 0 {
        0.0
    } else {
        (65.0 + power_w as f32 * 0.1).min(100.0)
    }
}

/// What one Snapshot entry says, as an update for the store; `None` for
/// an entry that is not a rider on this road (another segment). Offsets
/// are along the road ridden forward: `frame` turns them into your route's
/// own, and says which way the rider faces on it.
pub fn update_of(e: &SnapshotEntry, frame: &Frame) -> Option<Update> {
    if e.segment != 0 {
        return None;
    }
    let speed = e.speed_cms as f64 / 100.0;
    let back = two_way::faces_back(e.flags & flag::REVERSED != 0, frame.route_reversed);
    let mut pos = two_way::own_pos(
        e.offset_cm as f64 / 100.0,
        frame.length,
        frame.route_reversed,
    );
    if frame.lap.is_none() {
        // Past the start of a point-to-point route there is no road.
        pos = pos.max(0.0);
    }
    Some(Update {
        id: e.slot as u32,
        d: unroll(pos, frame.me_d, frame.lap),
        lateral: two_way::lane_of(e.slot, back, frame.side),
        back,
        speed,
        power: e.power_w as f32,
        cadence: cadence_guess(e.power_w, speed),
        paused: e.flags & flag::PAUSED != 0,
        held: e.flags & flag::HELD != 0,
        age_ms: e.age_ms as f32,
    })
}

/// Your own place on the road, for the relay: the offset along the road
/// ridden forward (wrapped on a loop, stopped at the end otherwise), your
/// speed, power, whether you are paused and whether you ride against that
/// road (`reversed`).
pub fn sample_for(
    road_pos_m: f64,
    speed_ms: f64,
    power_w: f32,
    paused: bool,
    reversed: bool,
    span_cm: u32,
    is_loop: bool,
) -> Sample {
    let cm = (road_pos_m * 100.0).round() as i64;
    Sample {
        segment: 0,
        offset_cm: move_along(0, cm, span_cm, is_loop),
        speed_cms: (speed_ms * 100.0).round().clamp(0.0, 3000.0) as u16,
        power_w: power_w.round().clamp(0.0, 2500.0) as u16,
        paused,
        reversed,
    }
}

/// Where a road came from, which decides how a friend's app can find it.
#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    /// Ships with the app.
    BuiltIn,
    /// A random route: made again from its recipe.
    Random(RandomRoute),
    /// Imported from a file: only the fingerprint can match it.
    Imported,
}

impl From<bool> for Origin {
    /// Built in, or imported.
    fn from(built_in: bool) -> Origin {
        if built_in {
            Origin::BuiltIn
        } else {
            Origin::Imported
        }
    }
}

/// A recipe's numbers on the wire: the place in each list the app offers.
fn recipe_ref(spec: &RandomRoute, reversed: bool) -> Option<RouteRef> {
    use crate::route::{Scenery, Shape};
    use crate::routegen::Hills;
    Some(RouteRef::Random {
        seed: spec.seed,
        scenery: Scenery::ALL.iter().position(|s| *s == spec.scenery)? as u8,
        km: u8::try_from(spec.km).ok()?,
        hills: Hills::ALL.iter().position(|h| *h == spec.hills)? as u8,
        shape: Shape::ALL.iter().position(|s| *s == spec.shape)? as u8,
        reversed,
    })
}

/// A recipe from the wire, if this app knows every choice in it.
pub fn recipe_of(r: &RouteRef) -> Option<(RandomRoute, bool)> {
    use crate::route::{Scenery, Shape};
    use crate::routegen::Hills;
    let RouteRef::Random {
        seed,
        scenery,
        km,
        hills,
        shape,
        reversed,
    } = r
    else {
        return None;
    };
    Some((
        RandomRoute {
            seed: *seed,
            scenery: *Scenery::ALL.get(*scenery as usize)?,
            km: *km as u32,
            hills: *Hills::ALL.get(*hills as usize)?,
            shape: *Shape::ALL.get(*shape as usize)?,
        },
        *reversed,
    ))
}

/// The road as a place a relay can find a room by. A route ridden the
/// other way is the same place as its forward road: riders going either
/// way share one room, and the reversed flag in each State says which way.
pub fn place_of(route: &Route, origin: impl Into<Origin>) -> Place {
    let route_ref = match origin.into() {
        Origin::BuiltIn => Some(RouteRef::BuiltIn {
            id: route.base_id().to_string(),
            reversed: false,
        }),
        Origin::Random(spec) => recipe_ref(&spec, false),
        Origin::Imported => None,
    }
    .unwrap_or(RouteRef::Imported {
        fingerprint: route.road_fingerprint(),
    });
    Place::Route(RoutePlace {
        fingerprint: route.road_fingerprint(),
        span_cm: (route.road_span() * 100.0).round() as u32,
        is_loop: route.is_loop(),
        route_ref: Some(route_ref),
    })
}

// ------------------------------------------------------------------- link

/// Where you are on the road this frame, for placing riders beside you.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub me_d: f64,
    pub lap: Option<f64>,
    /// Whether your route is the reversed one, and the course's length
    /// (the same either way): to read offsets on the forward road.
    pub route_reversed: bool,
    pub length: f64,
    /// Which side riders keep to.
    pub side: two_way::Side,
}

/// What a connection was made from: if any of it changes, start again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    url: String,
    route: String,
    name: String,
    ask: RoomAsk,
}

/// What the network thread did over a stretch of time (for `--bench`).
#[derive(Debug, Clone, Copy)]
pub struct BenchCounts {
    pub secs: f64,
    pub cpu_secs: f64,
    pub msgs: u64,
    pub bytes: u64,
    pub connects: u64,
}

/// The app's side of riding with others: starts the network thread when
/// it is wanted and stops it when it is not, and feeds what arrives into
/// the rider store.
#[derive(Default)]
pub struct Link {
    /// Which room to join: the open road, or a private ride. Set before
    /// `sync`; a change makes a new connection.
    pub ask: RoomAsk,
    handle: Option<Handle>,
    key: Option<Key>,
    kit: Kit,
    phase: Option<Phase>,
    connected: bool,
    in_room: u16,
    my_slot: Option<u16>,
    /// The private ride's code, in its plain form, once the server has said.
    code: String,
    operator: String,
    /// What the server said it can do, in Welcome (`relay_wire::feature`).
    features: u32,
    /// Reactions aimed at you since the app last looked: who, and which.
    aimed: Vec<(String, u8)>,
    /// How many times the server has put you in a room (Joined), for
    /// things that must forget everyone then.
    joins: u32,
    note: String,
    /// The last time the connection broke, and why (kept for the log).
    trouble: String,
    roster: BTreeMap<u16, (String, Dress)>,
    /// Network threads started: none while group riding is off.
    pub threads_started: u32,
    /// What the thread had done when the benchmark last asked.
    mark: Option<(Instant, net::Counts)>,
}

impl Link {
    /// Connect, stay connected or disconnect, as `target` says. Called every
    /// frame; it does work only when something changes.
    #[allow(clippy::too_many_arguments)]
    pub fn sync<O: Into<Origin>>(
        &mut self,
        target: &Target,
        route: &Route,
        origin: impl FnOnce() -> O,
        settings: &Settings,
        data_dir: &Path,
        sample: Option<Sample>,
        workout: bool,
        wake: impl FnOnce() -> Wake,
    ) {
        let Target::Ride(url) = target else {
            self.stop();
            return;
        };
        let key = Key {
            url: url.text.clone(),
            route: route.base_id().to_string(),
            name: settings.rider_name.clone(),
            ask: self.ask.clone(),
        };
        if self.key.as_ref() != Some(&key) {
            self.stop();
            let params = net::Params {
                url: url.clone(),
                me: me::Me {
                    kit: Kit {
                        workout,
                        ..me::kit_from(settings)
                    },
                    ..me::Me::load(data_dir, settings)
                },
                place: Some(place_of(route, origin().into())),
                ask: self.ask.clone(),
            };
            match Handle::spawn(params, wake()) {
                Ok(h) => {
                    self.threads_started += 1;
                    self.handle = Some(h);
                    self.key = Some(key);
                    self.phase = Some(Phase::Connecting);
                    self.mark = Some((Instant::now(), net::Counts::default()));
                }
                Err(e) => {
                    self.note = format!("could not start: {e}");
                    self.key = Some(key);
                    self.phase = Some(Phase::Unreachable);
                }
            }
        }
        if let Some(h) = &self.handle {
            let kit = Kit {
                workout,
                ..me::kit_from(settings)
            };
            if kit != self.kit {
                self.kit = kit;
                h.set_kit(kit);
            }
            h.set_sample(sample);
        }
    }

    /// Say goodbye and forget everyone.
    pub fn stop(&mut self) {
        self.handle = None;
        self.key = None;
        self.phase = None;
        self.connected = false;
        self.in_room = 0;
        self.my_slot = None;
        self.code.clear();
        self.roster.clear();
        self.features = 0;
        self.aimed.clear();
        self.mark = None;
    }

    /// `stop`, for closing the app: waits briefly so the goodbye is sent.
    pub fn close(&mut self) {
        if let Some(h) = self.handle.take() {
            h.close();
        }
        self.stop();
    }

    pub fn active(&self) -> bool {
        self.handle.is_some()
    }

    pub fn status(&self) -> Status {
        if self.handle.is_none() {
            return Status::Off;
        }
        self.live_status()
    }

    /// What a running connection is doing.
    fn live_status(&self) -> Status {
        if self.connected {
            return Status::Connected {
                others: self.in_room.saturating_sub(1),
            };
        }
        match self.phase {
            None | Some(Phase::Connecting) => Status::Connecting,
            Some(Phase::Reconnecting) => Status::Reconnecting,
            Some(Phase::Unreachable) => Status::Unreachable,
            Some(Phase::Refused(c)) => Status::Refused(c),
        }
    }

    /// The private ride's code in its plain form (`k7m4px`), once the
    /// server has said; empty on the open road.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Whether a reaction could be sent now, or why not.
    pub fn can_react(&self) -> Result<(), &'static str> {
        // Alone in the room (or with only the virtual riders): nobody to hear.
        if !matches!(self.live_status(), Status::Connected { others } if others > 0) {
            return Err("Ride with others to send reactions");
        }
        if self.features & relay_wire::feature::REACTIONS == 0 {
            return Err("This server doesn't carry reactions");
        }
        Ok(())
    }

    /// Say a reaction to the riders near you.
    pub fn react(&self, kind: u8, target: u16) {
        if let Some(h) = &self.handle {
            h.react(kind, target);
        }
    }

    /// How many rooms you have been put in: it changes on every fresh join.
    pub fn joins(&self) -> u32 {
        self.joins
    }

    /// Reactions aimed at you that came in since the last call.
    pub fn take_aimed(&mut self) -> Vec<(String, u8)> {
        std::mem::take(&mut self.aimed)
    }

    /// Who runs the server, once it has said.
    pub fn operator(&self) -> &str {
        &self.operator
    }

    /// The last thing that went wrong, for the log and Settings.
    pub fn note(&self) -> &str {
        &self.note
    }

    /// Why the connection last broke, if it has.
    pub fn trouble(&self) -> &str {
        &self.trouble
    }

    /// Take in everything that has arrived.
    pub fn pump(&mut self, riders: &mut Riders, frame: Frame) {
        let Some(h) = &self.handle else { return };
        let events: Vec<Event> = h.events.try_iter().collect();
        for ev in events {
            self.apply(ev, riders, frame);
        }
    }

    /// What one message from the relay does to the riders around you.
    pub fn apply(&mut self, ev: Event, riders: &mut Riders, frame: Frame) {
        match ev {
            Event::Link { phase, note } => {
                self.connected = false;
                self.phase = Some(phase);
                if !note.is_empty() {
                    self.trouble = note.clone();
                    self.note = note;
                }
            }
            Event::Welcome { operator, features } => {
                self.operator = operator;
                self.features = features;
            }
            Event::Reaction { slot, kind, target } => {
                // Shown over the rider (and in their row) unless you hid
                // them or turned reactions off; one toast if it is for you.
                if Some(slot) != self.my_slot
                    && riders.react(slot as u32, kind)
                    && target != reaction::EVERYONE
                    && Some(target) == self.my_slot
                {
                    let name = match self.roster.get(&slot) {
                        Some((n, _)) if !n.is_empty() => n.clone(),
                        _ => format!("Rider {}", slot as u32 + 1),
                    };
                    self.aimed.push((name, kind));
                }
            }
            Event::Joined {
                your_slot,
                in_room,
                riders: roster,
                key,
            } => {
                self.connected = true;
                self.joins = self.joins.wrapping_add(1);
                if !key.is_empty() {
                    self.code = key;
                }
                self.note.clear();
                self.my_slot = Some(your_slot);
                self.in_room = in_room;
                self.roster = roster
                    .into_iter()
                    .map(|e| (e.slot, (e.name, dress_of(e.kit))))
                    .collect();
                // A fresh start: the riders are told again from the first
                // snapshot.
                riders.clear();
            }
            Event::RiderJoined(e) => {
                self.in_room = self.in_room.saturating_add(1);
                self.roster.insert(e.slot, (e.name, dress_of(e.kit)));
            }
            Event::RiderLeft { slot, reason } => {
                self.in_room = self.in_room.saturating_sub(1);
                self.roster.remove(&slot);
                // Someone who said goodbye is gone. Someone who just went
                // quiet is let go by the store after 15 s, as everyone is.
                if reason == leave::LEFT {
                    riders.remove(slot as u32);
                }
            }
            Event::KitChanged { slot, kit } => {
                let dress = dress_of(kit);
                if let Some(r) = self.roster.get_mut(&slot) {
                    r.1 = dress;
                }
                riders.set_dress(slot as u32, dress);
            }
            Event::Snapshot {
                in_room,
                riders: entries,
            } => {
                self.in_room = in_room;
                for e in &entries {
                    if Some(e.slot) == self.my_slot {
                        continue;
                    }
                    let Some(u) = update_of(e, &frame) else {
                        continue;
                    };
                    let (name, dress) = match self.roster.get(&e.slot) {
                        Some((n, d)) => (n.as_str(), *d),
                        None => ("", Dress::default()),
                    };
                    riders.apply(u, dress);
                    riders.set_name(u.id, name);
                }
            }
            Event::Rtt(ms) => riders.set_round_trip(ms),
            Event::Counts(_) | Event::Room(_) | Event::Rejected(_) => {}
        }
    }

    /// For the benchmark: what the network thread did since it was last
    /// asked (or since it started): seconds, CPU seconds, messages, bytes.
    pub fn take_counts(&mut self) -> Option<BenchCounts> {
        let now = (Instant::now(), self.handle.as_ref()?.counts());
        let before = self.mark.replace(now);
        let (t0, c0) = before.unwrap_or((now.0, net::Counts::default()));
        Some(BenchCounts {
            secs: now.0.duration_since(t0).as_secs_f64(),
            cpu_secs: now.1.cpu_ns.saturating_sub(c0.cpu_ns) as f64 / 1e9,
            msgs: now.1.msgs_in - c0.msgs_in,
            bytes: now.1.bytes_in - c0.bytes_in,
            connects: now.1.connects - c0.connects,
        })
    }
}
