//! Rooms, riders in them, what gets checked on every State, and the 2 Hz
//! snapshot fan-out. Nothing here is ever written to disk, and nothing here
//! logs: names, addresses and install ids never leave these structures
//! except as the protocol allows (an install id never does).

use crate::Config;
use relay_wire::{
    flag, generate_code, leave, parse_code, reject, room, Kit, Place, RoomCount, RoomInfo, Roster,
    RosterEntry, RoutePlace, Server, SnapshotEntry, State,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// One encoded message, shared by everyone it goes to.
pub type Msg = Arc<Vec<u8>>;

/// How far a rider may be from a snapshot's reader before it stops
/// mattering: the 50 nearest are sent.
pub const SNAPSHOT_RIDERS: usize = 50;
/// A rider with no State for this long is left out of snapshots (apps fade
/// a dropped rider out by then).
const STALE: Duration = Duration::from_secs(15);
/// Faster than this between two samples is a jump (35 m/s, in cm/s).
const JUMP_CMS: f64 = 3500.0;

pub fn enc(s: &Server) -> Option<Msg> {
    s.encode().ok().map(Arc::new)
}

/// What kind of room this is. U-turn rules hang on it so events and races
/// plug in later (r5 "Rooms").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomKind {
    OpenRoad,
    Private,
    /// Not served yet (E.*). Present so the U-turn rule is written once.
    Event {
        keep_direction: bool,
    },
    /// Not served yet (0.4): U-turn always off.
    Race,
}

impl RoomKind {
    pub fn wire(self) -> u8 {
        match self {
            RoomKind::OpenRoad => room::OPEN_ROAD,
            RoomKind::Private => room::PRIVATE,
            RoomKind::Event { .. } => room::EVENT,
            RoomKind::Race => room::RACE,
        }
    }

    /// Whether a rider may flip bit 2 (turn round) in this kind of room.
    pub fn uturn_allowed(self) -> bool {
        match self {
            RoomKind::OpenRoad | RoomKind::Private => true,
            RoomKind::Event { keep_direction } => !keep_direction,
            RoomKind::Race => false,
        }
    }
}

/// Who is joining. The install id stays in here and in `Rider`.
pub struct Ident {
    pub install_id: u64,
    pub name: String,
    pub kit: Option<Kit>,
}

/// What came of a State.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Take it and pass it on.
    Accepted,
    /// Old, repeated or an unconfirmed jump: drop it quietly.
    Ignored,
    /// Not allowed: say so (Reject 10).
    Bad(&'static str),
}

/// A rider's latest accepted State, and what is needed to judge the next.
struct Tracker {
    last: Option<(State, Instant)>,
    last_seq: Option<u16>,
    /// A place far from `last` that samples are agreeing on, and how many.
    candidate: Option<(u32, Instant, u8)>,
    reversed: bool,
}

impl Tracker {
    fn new() -> Tracker {
        Tracker {
            last: None,
            last_seq: None,
            candidate: None,
            reversed: false,
        }
    }

    fn judge(
        &mut self,
        mut s: State,
        span_cm: u32,
        is_loop: bool,
        kind: RoomKind,
        now: Instant,
    ) -> Verdict {
        // Values: speed, power, position within the span, one road.
        if !s.values_ok(span_cm) {
            return Verdict::Bad("values");
        }
        if s.segment != 0 {
            return Verdict::Bad("segment");
        }
        s.flags &= flag::PAUSED | flag::HELD | flag::REVERSED;
        if s.reversed() != self.reversed && !kind.uturn_allowed() {
            return Verdict::Bad("uturn");
        }
        // seq must move forward (with wrap).
        if let Some(prev) = self.last_seq {
            if (s.seq.wrapping_sub(prev) as i16) <= 0 {
                return Verdict::Ignored;
            }
        }
        self.last_seq = Some(s.seq);
        let Some((last, at)) = self.last else {
            self.accept(s, now);
            return Verdict::Accepted;
        };
        // Jumps: at most 35 m/s implied. A new place is taken once three
        // samples in a row agree on it.
        let gap = |a: u32, b: u32| -> u32 {
            let d = a.abs_diff(b);
            if is_loop {
                d.min(span_cm.saturating_sub(d))
            } else {
                d
            }
        };
        let allowed = |secs: f64| JUMP_CMS * secs.max(0.5);
        let dist = gap(s.offset_cm, last.offset_cm) as f64;
        if dist <= allowed(now.saturating_duration_since(at).as_secs_f64()) {
            self.candidate = None;
            self.accept(s, now);
            return Verdict::Accepted;
        }
        match &mut self.candidate {
            Some((off, t, n))
                if (gap(s.offset_cm, *off) as f64)
                    <= allowed(now.saturating_duration_since(*t).as_secs_f64()) =>
            {
                *off = s.offset_cm;
                *t = now;
                *n += 1;
                if *n >= 3 {
                    self.candidate = None;
                    self.accept(s, now);
                    return Verdict::Accepted;
                }
            }
            _ => self.candidate = Some((s.offset_cm, now, 1)),
        }
        Verdict::Ignored
    }

    fn accept(&mut self, s: State, now: Instant) {
        self.reversed = s.reversed();
        self.last = Some((s, now));
    }
}

struct Rider {
    slot: u16,
    /// For slot reuse on reconnect only. Never logged, never sent.
    install_id: u64,
    name: String,
    kit: Option<Kit>,
    conn: u64,
    tx: Option<mpsc::Sender<Msg>>,
    held_until: Option<Instant>,
    tracker: Tracker,
    /// The rider's smoothed round trip to us (see `uplink`).
    rtt: crate::uplink::Rtt,
    invalid: u32,
}

impl Rider {
    fn entry(&self) -> RosterEntry {
        RosterEntry {
            slot: self.slot,
            name: self.name.clone(),
            kit: self.kit,
        }
    }

    /// Queues a message. A reader that has fallen far behind loses its
    /// connection (and holds its slot) rather than slowing everyone down.
    fn send(&mut self, m: &Msg) {
        if let Some(tx) = &self.tx {
            if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(m.clone()) {
                self.tx = None;
            }
        }
    }
}

struct Inner {
    riders: Vec<Rider>,
    next_slot: u16,
}

pub struct Room {
    pub kind: RoomKind,
    pub place: RoutePlace,
    /// A private room's code (plain form); empty for an open road.
    key: String,
    inner: Mutex<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Room {
    fn new(kind: RoomKind, place: RoutePlace, key: String) -> Arc<Room> {
        Arc::new(Room {
            kind,
            place,
            key,
            inner: Mutex::new(Inner {
                riders: Vec::new(),
                next_slot: 0,
            }),
        })
    }

    /// Riders who are really here (not held).
    pub fn humans(&self) -> u16 {
        lock(&self.inner).humans()
    }

    fn occupied(&self) -> usize {
        lock(&self.inner).riders.len()
    }

    fn is_empty(&self) -> bool {
        lock(&self.inner).riders.is_empty()
    }

    pub fn info(&self) -> RoomInfo {
        RoomInfo {
            exists: true,
            place: Place::Route(self.place.clone()),
            riders: self.humans(),
        }
    }

    /// Sits a rider down (or gives a reconnecting rider their slot back) and
    /// queues Joined for them and RiderJoined for the others. Returns the
    /// slot, or `None` when the room is full.
    fn admit(&self, id: &Ident, conn: u64, tx: mpsc::Sender<Msg>, max_room: usize) -> Option<u16> {
        let mut g = lock(&self.inner);
        let resume = g.riders.iter().position(|r| r.install_id == id.install_id);
        let (idx, fresh) = match resume {
            Some(i) => (i, false),
            None => {
                if g.riders.len() >= max_room {
                    return None;
                }
                let slot = g.take_slot();
                g.riders.push(Rider {
                    slot,
                    install_id: id.install_id,
                    name: id.name.clone(),
                    kit: id.kit,
                    conn,
                    tx: None,
                    held_until: None,
                    tracker: Tracker::new(),
                    rtt: Default::default(),
                    invalid: 0,
                });
                (g.riders.len() - 1, true)
            }
        };
        {
            let r = &mut g.riders[idx];
            r.conn = conn;
            r.tx = Some(tx);
            r.held_until = None;
            // A new connection is a new link: measure it afresh.
            r.rtt.reset();
        }
        let me = g.riders[idx].slot;
        let roster = Roster {
            your_slot: me,
            riders_in_room: g.humans(),
            place: Place::Route(self.place.clone()),
            riders: g
                .riders
                .iter()
                .filter(|r| r.slot != me)
                .map(Rider::entry)
                .collect(),
            room_key: self.key.clone(),
        };
        if let Some(m) = enc(&Server::Joined(roster)) {
            g.riders[idx].send(&m);
        }
        if fresh {
            if let Some(m) = enc(&Server::RiderJoined(g.riders[idx].entry())) {
                g.broadcast(Some(me), &m);
            }
        }
        Some(me)
    }

    pub fn has_install(&self, install_id: u64) -> bool {
        lock(&self.inner)
            .riders
            .iter()
            .any(|r| r.install_id == install_id)
    }

    /// A connection ended. `clean`: the rider said goodbye, so the slot goes
    /// now; otherwise it is held for a reconnect.
    pub fn disconnect(&self, slot: u16, conn: u64, clean: bool, hold: Duration, now: Instant) {
        let mut g = lock(&self.inner);
        let Some(i) = g
            .riders
            .iter()
            .position(|r| r.slot == slot && r.conn == conn)
        else {
            return; // the rider already reconnected on another connection
        };
        if clean {
            g.riders.remove(i);
            if let Some(m) = enc(&Server::RiderLeft {
                slot,
                reason: leave::LEFT,
            }) {
                g.broadcast(None, &m);
            }
        } else {
            g.riders[i].tx = None;
            g.riders[i].held_until = Some(now + hold);
        }
    }

    /// A State from a rider.
    pub fn on_state(&self, slot: u16, conn: u64, s: State, now: Instant) -> Verdict {
        let mut g = lock(&self.inner);
        let Some(r) = g
            .riders
            .iter_mut()
            .find(|r| r.slot == slot && r.conn == conn)
        else {
            return Verdict::Ignored;
        };
        let v = r
            .tracker
            .judge(s, self.place.span_cm, self.place.is_loop, self.kind, now);
        if let Verdict::Bad(_) = v {
            r.invalid += 1;
        }
        v
    }

    /// One round trip measured on a rider's connection, milliseconds.
    pub fn on_rtt(&self, slot: u16, conn: u64, ms: f32) {
        let mut g = lock(&self.inner);
        if let Some(r) = g
            .riders
            .iter_mut()
            .find(|r| r.slot == slot && r.conn == conn)
        {
            r.rtt.sample(ms);
        }
    }

    pub fn invalid_count(&self, slot: u16, conn: u64) -> u32 {
        lock(&self.inner)
            .riders
            .iter()
            .find(|r| r.slot == slot && r.conn == conn)
            .map_or(0, |r| r.invalid)
    }

    pub fn set_kit(&self, slot: u16, conn: u64, kit: Option<Kit>) {
        let mut g = lock(&self.inner);
        let Some(r) = g
            .riders
            .iter_mut()
            .find(|r| r.slot == slot && r.conn == conn)
        else {
            return;
        };
        r.kit = kit;
        if let Some(m) = enc(&Server::KitChanged { slot, kit }) {
            g.broadcast(Some(slot), &m);
        }
    }

    /// A reaction from a rider: sent to the 50 riders nearest the sender
    /// along the road (the set snapshots use), not the sender. `target`
    /// rides along; it is not routed by.
    pub fn react(&self, slot: u16, conn: u64, kind: u8, target: u16, now: Instant) {
        let mut g = lock(&self.inner);
        if !g.riders.iter().any(|r| r.slot == slot && r.conn == conn) {
            return;
        }
        if let Some(m) = enc(&Server::Reaction { slot, kind, target }) {
            g.reaction(&self.place, slot, &m, now);
        }
    }

    /// Frees held slots that ran out, and sends everyone their snapshot.
    fn tick(&self, now: Instant) {
        let mut g = lock(&self.inner);
        let gone: Vec<u16> = g
            .riders
            .iter()
            .filter(|r| r.held_until.is_some_and(|t| t <= now))
            .map(|r| r.slot)
            .collect();
        for slot in gone {
            g.riders.retain(|r| r.slot != slot);
            if let Some(m) = enc(&Server::RiderLeft {
                slot,
                reason: leave::TIMED_OUT,
            }) {
                g.broadcast(None, &m);
            }
        }
        g.snapshots(&self.place, now);
    }
}

impl Inner {
    fn humans(&self) -> u16 {
        self.riders.iter().filter(|r| r.tx.is_some()).count() as u16
    }

    /// The next slot not in use, counting up so a slot is not handed to a
    /// different rider straight after it was freed.
    fn take_slot(&mut self) -> u16 {
        loop {
            let s = self.next_slot;
            self.next_slot = self.next_slot.wrapping_add(1);
            if !self.riders.iter().any(|r| r.slot == s) {
                return s;
            }
        }
    }

    fn broadcast(&mut self, except: Option<u16>, m: &Msg) {
        for r in &mut self.riders {
            if Some(r.slot) != except {
                r.send(m);
            }
        }
    }

    /// Sends `m` to the `SNAPSHOT_RIDERS` riders nearest `from` along the
    /// road, counting only riders who are here and have a fresh position.
    /// A sender with no fresh position is nowhere, so nobody is near.
    fn reaction(&mut self, place: &RoutePlace, from: u16, m: &Msg, now: Instant) {
        let fresh = |r: &Rider| {
            r.tracker
                .last
                .as_ref()
                .filter(|(_, at)| now.saturating_duration_since(*at) <= STALE)
                .map(|(s, _)| s.offset_cm)
        };
        let Some(mine) = self.riders.iter().find(|r| r.slot == from).and_then(fresh) else {
            return;
        };
        let span = place.span_cm;
        let mut near: Vec<(u32, usize)> = Vec::new();
        for (i, r) in self.riders.iter().enumerate() {
            if r.slot == from || r.tx.is_none() {
                continue;
            }
            let Some(o) = fresh(r) else { continue };
            let d = mine.abs_diff(o);
            let d = if place.is_loop {
                d.min(span.saturating_sub(d))
            } else {
                d
            };
            near.push((d, i));
        }
        if near.len() > SNAPSHOT_RIDERS {
            near.select_nth_unstable(SNAPSHOT_RIDERS - 1);
            near.truncate(SNAPSHOT_RIDERS);
        }
        for (_, i) in near {
            self.riders[i].send(m);
        }
    }

    /// Each rider gets the 50 nearest along the road, either direction,
    /// nearest first.
    fn snapshots(&mut self, place: &RoutePlace, now: Instant) {
        struct Seen {
            slot: u16,
            entry: SnapshotEntry,
        }
        let seen: Vec<Seen> = self
            .riders
            .iter()
            .filter_map(|r| {
                let (s, at) = r.tracker.last.as_ref()?;
                let age = now.saturating_duration_since(*at);
                if age > STALE {
                    return None;
                }
                let age_ms = crate::uplink::sample_age_ms(age, s.up_ms, &r.rtt);
                Some(Seen {
                    slot: r.slot,
                    entry: SnapshotEntry {
                        slot: r.slot,
                        seq: s.seq,
                        flags: s.flags,
                        age_ms,
                        segment: s.segment,
                        offset_cm: s.offset_cm,
                        speed_cms: s.speed_cms,
                        power_w: s.power_w,
                    },
                })
            })
            .collect();
        let in_room = self.humans();
        let span = place.span_cm;
        let mut scratch: Vec<(u32, u16, usize)> = Vec::with_capacity(seen.len());
        for r in &mut self.riders {
            if r.tx.is_none() {
                continue;
            }
            let mine = r.tracker.last.as_ref().map_or(0, |(s, _)| s.offset_cm);
            scratch.clear();
            for (i, o) in seen.iter().enumerate() {
                if o.slot == r.slot {
                    continue;
                }
                let d = mine.abs_diff(o.entry.offset_cm);
                let d = if place.is_loop {
                    d.min(span.saturating_sub(d))
                } else {
                    d
                };
                scratch.push((d, o.slot, i));
            }
            if scratch.len() > SNAPSHOT_RIDERS {
                scratch.select_nth_unstable(SNAPSHOT_RIDERS - 1);
                scratch.truncate(SNAPSHOT_RIDERS);
            }
            scratch.sort_unstable();
            let riders = scratch.iter().map(|(_, _, i)| seen[*i].entry).collect();
            if let Some(m) = enc(&Server::Snapshot {
                riders_in_room: in_room,
                riders,
            }) {
                r.send(&m);
            }
        }
    }
}

/// Why a join did not happen.
pub enum JoinErr {
    RoomFull,
    NoSuchRoom,
    /// The private room is on another road: here is its info.
    WrongRoute(RoomInfo),
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct OpenKey {
    fingerprint: u64,
    span_cm: u32,
    is_loop: bool,
}

#[derive(Default)]
struct Rooms {
    open: HashMap<OpenKey, BTreeMap<u32, Arc<Room>>>,
    private: HashMap<String, Arc<Room>>,
}

/// Where private codes' randomness comes from: fills the slice.
pub type RandomFill = Box<dyn Fn(&mut [u8]) + Send + Sync>;

pub struct Registry {
    rooms: Mutex<Rooms>,
    max_room: usize,
    hold: Duration,
    random: RandomFill,
}

impl Registry {
    pub fn new(cfg: &Config) -> Registry {
        // The operating system's own randomness: a code can't be guessed
        // from earlier ones.
        Registry::with_random(
            cfg,
            Box::new(|b| getrandom::fill(b).expect("the system has randomness")),
        )
    }

    pub fn with_random(cfg: &Config, random: RandomFill) -> Registry {
        Registry {
            rooms: Mutex::new(Rooms::default()),
            max_room: cfg.max_room,
            hold: cfg.slot_hold,
            random,
        }
    }

    pub fn hold(&self) -> Duration {
        self.hold
    }

    /// Open road: the room is the place; shards of `max_room`, lowest first.
    pub fn join_open(
        &self,
        place: &RoutePlace,
        id: &Ident,
        conn: u64,
        tx: mpsc::Sender<Msg>,
    ) -> Result<(Arc<Room>, u16), JoinErr> {
        let key = OpenKey {
            fingerprint: place.fingerprint,
            span_cm: place.span_cm,
            is_loop: place.is_loop,
        };
        let mut g = lock(&self.rooms);
        let shards = g.open.entry(key).or_default();
        // A reconnecting rider goes back to the shard that held their slot.
        let mut target = shards
            .values()
            .find(|r| r.has_install(id.install_id))
            .cloned();
        if target.is_none() {
            target = shards
                .values()
                .find(|r| r.occupied() < self.max_room)
                .cloned();
        }
        let room = match target {
            Some(r) => r,
            None => {
                let n = (0..).find(|n| !shards.contains_key(n)).unwrap_or(0);
                let r = Room::new(RoomKind::OpenRoad, place.clone(), String::new());
                shards.insert(n, r.clone());
                r
            }
        };
        let slot = room
            .admit(id, conn, tx, self.max_room)
            .ok_or(JoinErr::RoomFull)?;
        Ok((room, slot))
    }

    /// Private, create: the server makes a new code (never one a live room
    /// has) and the room, on the first rider's place.
    pub fn create_private(
        &self,
        place: &RoutePlace,
        id: &Ident,
        conn: u64,
        tx: mpsc::Sender<Msg>,
    ) -> Result<(Arc<Room>, u16), JoinErr> {
        let mut g = lock(&self.rooms);
        g.private.retain(|_, r| !r.is_empty());
        let code = loop {
            let mut bytes = [0u8; 16];
            (self.random)(&mut bytes);
            match generate_code(&bytes) {
                Some(c) if !g.private.contains_key(&c) => break c,
                _ => continue,
            }
        };
        let room = Room::new(RoomKind::Private, place.clone(), code.clone());
        g.private.insert(code, room.clone());
        let slot = room
            .admit(id, conn, tx, self.max_room)
            .ok_or(JoinErr::RoomFull)?;
        Ok((room, slot))
    }

    /// Private, join: a room that exists, never a new one. A place that is
    /// sent must be the room's.
    pub fn join_private(
        &self,
        code: &str,
        place: Option<&RoutePlace>,
        id: &Ident,
        conn: u64,
        tx: mpsc::Sender<Msg>,
    ) -> Result<(Arc<Room>, u16), JoinErr> {
        let mut g = lock(&self.rooms);
        if g.private.get(code).is_some_and(|r| r.is_empty()) {
            g.private.remove(code);
        }
        let room = g.private.get(code).cloned().ok_or(JoinErr::NoSuchRoom)?;
        if let Some(p) = place {
            let q = &room.place;
            let same =
                p.fingerprint == q.fingerprint && p.span_cm == q.span_cm && p.is_loop == q.is_loop;
            if !same && !room.has_install(id.install_id) {
                return Err(JoinErr::WrongRoute(room.info()));
            }
        }
        let slot = room
            .admit(id, conn, tx, self.max_room)
            .ok_or(JoinErr::RoomFull)?;
        Ok((room, slot))
    }

    /// LookupRoom: the same answer for a code that never was and one that has
    /// ended.
    pub fn lookup(&self, typed: &str) -> RoomInfo {
        let none = RoomInfo {
            exists: false,
            place: Place::None,
            riders: 0,
        };
        let Some(code) = parse_code(typed) else {
            return none;
        };
        match lock(&self.rooms).private.get(&code) {
            Some(r) if !r.is_empty() => r.info(),
            _ => none,
        }
    }

    /// Drops a room nobody is in (a private code dies with its room).
    pub fn reap(&self, room: &Arc<Room>) {
        let mut g = lock(&self.rooms);
        if !room.is_empty() {
            return;
        }
        match room.kind {
            RoomKind::Private => g.private.retain(|_, r| !Arc::ptr_eq(r, room)),
            _ => {
                for shards in g.open.values_mut() {
                    shards.retain(|_, r| !Arc::ptr_eq(r, room));
                }
                g.open.retain(|_, s| !s.is_empty());
            }
        }
    }

    fn all(&self) -> Vec<Arc<Room>> {
        let g = lock(&self.rooms);
        g.open
            .values()
            .flat_map(|s| s.values())
            .chain(g.private.values())
            .cloned()
            .collect()
    }

    /// Every half second: expire held slots, drop empty rooms, send snapshots.
    pub fn tick(&self, now: Instant) {
        for r in self.all() {
            r.tick(now);
            if r.is_empty() {
                self.reap(&r);
            }
        }
    }

    /// Open-road rooms with human riders, busiest first, up to 64. Private
    /// rooms are never in it.
    pub fn counts(&self) -> Vec<RoomCount> {
        let g = lock(&self.rooms);
        let mut v: Vec<RoomCount> = g
            .open
            .iter()
            .filter_map(|(k, shards)| {
                let n: u32 = shards.values().map(|r| r.humans() as u32).sum();
                (n > 0).then_some(RoomCount {
                    fingerprint: k.fingerprint,
                    span_cm: k.span_cm,
                    is_loop: k.is_loop,
                    riders: n.min(u16::MAX as u32) as u16,
                })
            })
            .collect();
        v.sort_by(|a, b| {
            b.riders
                .cmp(&a.riders)
                .then(a.fingerprint.cmp(&b.fingerprint))
        });
        v.truncate(64);
        v
    }

    /// (riders, rooms) for the once-a-minute count line.
    pub fn totals(&self) -> (usize, usize) {
        let rooms = self.all();
        (rooms.iter().map(|r| r.humans() as usize).sum(), rooms.len())
    }
}

/// Reject code for a join that failed.
pub fn reject_code(e: &JoinErr) -> u8 {
    match e {
        JoinErr::RoomFull => reject::ROOM_FULL,
        JoinErr::NoSuchRoom => reject::NO_SUCH_ROOM,
        JoinErr::WrongRoute(_) => reject::WRONG_ROUTE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(seq: u16, off: u32) -> State {
        State {
            seq,
            offset_cm: off,
            speed_cms: 800,
            power_w: 200,
            ..State::default()
        }
    }

    #[test]
    fn uturn_rule_depends_on_the_room_kind() {
        assert!(RoomKind::OpenRoad.uturn_allowed());
        assert!(RoomKind::Private.uturn_allowed());
        assert!(RoomKind::Event {
            keep_direction: false
        }
        .uturn_allowed());
        assert!(!RoomKind::Event {
            keep_direction: true
        }
        .uturn_allowed());
        assert!(!RoomKind::Race.uturn_allowed());
    }

    #[test]
    fn bit_two_changes_are_rejected_where_forbidden() {
        let t0 = Instant::now();
        let mut tr = Tracker::new();
        assert_eq!(
            tr.judge(st(1, 1000), 100_000, true, RoomKind::Race, t0),
            Verdict::Accepted
        );
        let mut turned = st(2, 1000);
        turned.set_reversed(true);
        assert_eq!(
            tr.judge(turned, 100_000, true, RoomKind::Race, t0),
            Verdict::Bad("uturn")
        );
        // The same state is fine where U-turns are allowed.
        let mut tr = Tracker::new();
        tr.judge(st(1, 1000), 100_000, true, RoomKind::OpenRoad, t0);
        assert_eq!(
            tr.judge(turned, 100_000, true, RoomKind::OpenRoad, t0),
            Verdict::Accepted
        );
    }

    #[test]
    fn values_seq_and_jumps() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut tr = Tracker::new();
        let span = 1_000_000;
        assert_eq!(
            tr.judge(st(1, 100), span, false, RoomKind::OpenRoad, ms(0)),
            Verdict::Accepted
        );
        // Old seq.
        assert_eq!(
            tr.judge(st(1, 200), span, false, RoomKind::OpenRoad, ms(500)),
            Verdict::Ignored
        );
        // Past the span, too fast, too strong.
        assert_eq!(
            tr.judge(st(2, span + 1), span, false, RoomKind::OpenRoad, ms(500)),
            Verdict::Bad("values")
        );
        let mut hot = st(3, 100);
        hot.power_w = 2501;
        assert_eq!(
            tr.judge(hot, span, false, RoomKind::OpenRoad, ms(500)),
            Verdict::Bad("values")
        );
        let mut other_road = st(4, 100);
        other_road.segment = 1;
        assert_eq!(
            tr.judge(other_road, span, false, RoomKind::OpenRoad, ms(500)),
            Verdict::Bad("segment")
        );
        // A 500 m jump in half a second: held until three samples agree.
        assert_eq!(
            tr.judge(st(5, 50_000), span, false, RoomKind::OpenRoad, ms(1000)),
            Verdict::Ignored
        );
        assert_eq!(
            tr.judge(st(6, 50_500), span, false, RoomKind::OpenRoad, ms(1500)),
            Verdict::Ignored
        );
        assert_eq!(
            tr.judge(st(7, 51_000), span, false, RoomKind::OpenRoad, ms(2000)),
            Verdict::Accepted
        );
        assert_eq!(
            tr.judge(st(8, 51_500), span, false, RoomKind::OpenRoad, ms(2500)),
            Verdict::Accepted
        );
    }

    #[test]
    fn loops_wrap_for_jump_checks() {
        let t0 = Instant::now();
        let mut tr = Tracker::new();
        let span = 1_000_000;
        tr.judge(st(1, span - 100), span, true, RoomKind::OpenRoad, t0);
        let v = tr.judge(
            st(2, 300),
            span,
            true,
            RoomKind::OpenRoad,
            t0 + Duration::from_millis(500),
        );
        assert_eq!(v, Verdict::Accepted);
    }

    #[test]
    fn a_new_private_code_is_never_one_a_live_room_has() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // A "random" source that repeats itself twice before it varies.
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let reg = Registry::with_random(
            &Config::default(),
            Box::new(move |b| {
                let n = c.fetch_add(1, Ordering::Relaxed);
                b.fill(if n < 3 { 10 } else { 10 + n as u8 });
            }),
        );
        let place = RoutePlace {
            fingerprint: 1,
            span_cm: 1000,
            is_loop: true,
            route_ref: None,
        };
        let id = |n: u64| Ident {
            install_id: n,
            name: "A".into(),
            kit: None,
        };
        let (a, _rx_a) = mpsc::channel(8);
        let (b, _rx_b) = mpsc::channel(8);
        let (ra, _) = reg.create_private(&place, &id(1), 1, a).ok().unwrap();
        let (rb, _) = reg.create_private(&place, &id(2), 2, b).ok().unwrap();
        assert_ne!(ra.key, rb.key);
        assert_eq!(ra.key.len(), 6);
        assert!(
            calls.load(Ordering::Relaxed) >= 3,
            "the repeat was drawn and refused"
        );
    }

    #[test]
    fn a_rider_who_rejoins_is_measured_afresh() {
        let place = RoutePlace {
            fingerprint: 1,
            span_cm: 1_000_000,
            is_loop: false,
            route_ref: None,
        };
        let room = Room::new(RoomKind::OpenRoad, place, String::new());
        let id = Ident {
            install_id: 9,
            name: "Ann".into(),
            kit: None,
        };
        let (tx, _rx) = mpsc::channel(8);
        let slot = room.admit(&id, 1, tx, 10).unwrap();
        room.on_rtt(slot, 1, 900.0);
        let up = |room: &Room| lock(&room.inner).riders[0].rtt.uplink_ms();
        assert_eq!(up(&room), 450);
        // The old connection dies and the rider comes back on a new one.
        let (tx, _rx2) = mpsc::channel(8);
        assert_eq!(room.admit(&id, 2, tx, 10), Some(slot));
        assert_eq!(up(&room), 0);
        // A late Pong of the old connection is not taken.
        room.on_rtt(slot, 1, 900.0);
        assert_eq!(up(&room), 0);
        room.on_rtt(slot, 2, 60.0);
        assert_eq!(up(&room), 30);
    }
}
