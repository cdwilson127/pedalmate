//! The messages: what a client sends (`Client`) and what a server sends
//! back (`Server`), each with `encode` and `decode`.
//!
//! Decoding reads what it knows and ignores the rest (trailing bytes, longer
//! entries, unknown types), and never panics.

use crate::blocks::{Auth, Kit, Place};
use crate::reader::{put_str, Reader};
use crate::{
    client_limit, flag, ty, valid_key, DecodeError, EncodeError, KEY_MAX, MAGIC, NAME_MAX_BYTES,
    OPERATOR_MAX, VERSION,
};

/// Hello: who is connecting. At most 119 bytes (`tests/sizes.rs` holds the
/// number), which leaves 9 under `MAX_CLIENT_MSG` (128): a new field of more
/// than 9 bytes needs the limit raised in step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub version: u16,
    /// Made once per install. Goes to the server only: it is never in any
    /// message the server sends to riders.
    pub install_id: u64,
    pub name: String,
    pub kit: Option<Kit>,
    /// Empty in v1 (a guest).
    pub auth: Option<Auth>,
}

/// Join a room.
///
/// **Private rooms (room_kind 1): the server issues the codes.**
/// - Empty `key` and a place: create a new private room. The server makes
///   the code and says it in `Roster::room_key`.
/// - A `key`: join that room only, never create one. A code that is unknown
///   or ended is Reject 7 (whether or not a place is sent). A place that
///   differs from the room's is Reject 8 plus RoomInfo.
/// - Empty `key` and no place: nothing to join (Reject 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    /// See `room`. 0 open road, 1 private, 2 event.
    pub room_kind: u8,
    /// The private code (plain form) or event id; empty for an open road
    /// and to create a private room.
    pub key: String,
    /// What the rider is on. Needed to create a private room; when joining
    /// one it may be left out (`Place::None`).
    pub place: Place,
}

/// A rider's position and effort, 2 Hz while riding. 15 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    pub seq: u16,
    /// See `flag`.
    pub flags: u8,
    /// How old the sample is, in 4 ms steps.
    pub up_ms: u8,
    /// 0 for a route.
    pub segment: u16,
    /// Along the segment from its start, whichever way you ride.
    pub offset_cm: u32,
    /// The speed you are drawn at.
    pub speed_cms: u16,
    pub power_w: u16,
}

impl State {
    pub fn paused(&self) -> bool {
        self.flags & flag::PAUSED != 0
    }
    pub fn held(&self) -> bool {
        self.flags & flag::HELD != 0
    }
    /// Riding against the segment's forward direction.
    pub fn reversed(&self) -> bool {
        self.flags & flag::REVERSED != 0
    }
    pub fn set_reversed(&mut self, reversed: bool) {
        if reversed {
            self.flags |= flag::REVERSED;
        } else {
            self.flags &= !flag::REVERSED;
        }
    }

    /// Whether the values are possible: speed 0-30 m/s, power 0-2,500 W,
    /// the offset within the span.
    pub fn values_ok(&self, span_cm: u32) -> bool {
        self.speed_cms <= 3000 && self.power_w <= 2500 && self.offset_cm <= span_cm
    }
}

/// One rider in a roster (Joined, RiderJoined). Never carries an install id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterEntry {
    pub slot: u16,
    pub name: String,
    pub kit: Option<Kit>,
}

impl RosterEntry {
    /// What others may know of a rider who sent this Hello: no install id.
    pub fn from_hello(slot: u16, hello: &Hello) -> RosterEntry {
        RosterEntry {
            slot,
            name: hello.name.clone(),
            kit: hello.kit,
        }
    }

    /// A roster entry: its length, then slot, name, kit. At most 106 bytes.
    /// Later fields go at the end of the entry.
    fn encode(&self, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        let at = out.len();
        out.push(0);
        out.extend_from_slice(&self.slot.to_le_bytes());
        put_str(out, &self.name, NAME_MAX_BYTES, "name")?;
        Kit::encode(&self.kit, out)?;
        out[at] = (out.len() - at - 1) as u8;
        Ok(())
    }

    fn decode(r: &mut Reader) -> Result<RosterEntry, DecodeError> {
        // Read what is known, skip to the end of the entry.
        let mut e = r.block()?;
        Ok(RosterEntry {
            slot: e.u16()?,
            name: e.string(NAME_MAX_BYTES, "name")?,
            kit: Kit::decode(&mut e)?,
        })
    }
}

/// Everyone in a room when you join it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roster {
    pub your_slot: u16,
    pub riders_in_room: u16,
    pub place: Place,
    pub riders: Vec<RosterEntry>,
    /// The private room's code in plain form (lower case, no dash; see
    /// `format_code`); empty for an open road. Last in the message: a reader
    /// that predates it stops after the roster and never sees it.
    pub room_key: String,
}

/// One rider in a Snapshot. 17 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SnapshotEntry {
    pub slot: u16,
    pub seq: u16,
    /// See `flag`. A server may set `VIRTUAL`.
    pub flags: u8,
    pub age_ms: u16,
    pub segment: u16,
    pub offset_cm: u32,
    pub speed_cms: u16,
    pub power_w: u16,
}

/// Size of an open-road entry in RoomCounts in v1.
pub const ROOM_COUNT_ENTRY_SIZE: usize = 15;

/// Size of a Snapshot entry in v1.
pub const SNAPSHOT_ENTRY_SIZE: usize = 17;

/// The server's greeting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    pub version: u16,
    /// See `feature`.
    pub features: u32,
    pub state_hz: u8,
    pub max_room: u16,
    pub operator: String,
}

/// A refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reject {
    /// See `reject`.
    pub code: u8,
    /// The versions the server speaks.
    pub min_version: u16,
    pub max_version: u16,
    /// Seconds to wait before trying again; 0 = no advice.
    pub retry_after: u16,
}

/// A busy open-road room, in RoomCounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomCount {
    pub fingerprint: u64,
    pub span_cm: u32,
    pub is_loop: bool,
    pub riders: u16,
}

/// Reply to LookupRoom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomInfo {
    pub exists: bool,
    pub place: Place,
    pub riders: u16,
}

/// What a client sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Client {
    Hello(Hello),
    Join(Join),
    State(State),
    Ping {
        echo: u32,
    },
    Leave {
        reason: u8,
    },
    SetKit(Option<Kit>),
    /// Ask for room counts (and get them every 30 s for 5 minutes).
    ListRooms,
    /// Which road is private room `code` on?
    LookupRoom {
        code: String,
    },
    /// A reaction for riders near me. `kind` is one of `reaction`, `target`
    /// a rider's slot or `reaction::EVERYONE`. 4 bytes.
    React {
        kind: u8,
        target: u16,
    },
    /// A type this version doesn't read: ignore it.
    Unknown(u8),
}

/// What a server sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Server {
    Welcome(Welcome),
    Reject(Reject),
    Joined(Roster),
    RiderJoined(RosterEntry),
    RiderLeft {
        slot: u16,
        reason: u8,
    },
    Snapshot {
        riders_in_room: u16,
        riders: Vec<SnapshotEntry>,
    },
    Pong {
        echo: u32,
    },
    KitChanged {
        slot: u16,
        kit: Option<Kit>,
    },
    /// Busy open-road rooms, then event rooms (id, riders). Private rooms
    /// are never listed.
    RoomCounts {
        open: Vec<RoomCount>,
        events: Vec<(String, u16)>,
    },
    RoomInfo(RoomInfo),
    /// A rider's reaction, sent to the sender's nearest riders (never the
    /// sender). The server does not route by `target`. 6 bytes.
    Reaction {
        slot: u16,
        kind: u8,
        target: u16,
    },
    /// A type this version doesn't read: ignore it.
    Unknown(u8),
}

fn put_key(out: &mut Vec<u8>, key: &str) -> Result<(), EncodeError> {
    if !valid_key(key) {
        return Err(EncodeError::BadValue("key"));
    }
    put_str(out, key, KEY_MAX, "key")
}

fn get_key(r: &mut Reader, field: &'static str) -> Result<String, DecodeError> {
    let k = r.string(KEY_MAX, field)?;
    if valid_key(&k) {
        Ok(k)
    } else {
        Err(DecodeError::BadValue(field))
    }
}

impl Client {
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut o = Vec::with_capacity(32);
        match self {
            Client::Hello(h) => {
                o.push(ty::HELLO);
                o.extend_from_slice(&MAGIC);
                o.extend_from_slice(&h.version.to_le_bytes());
                o.extend_from_slice(&h.install_id.to_le_bytes());
                put_str(&mut o, &h.name, NAME_MAX_BYTES, "name")?;
                Kit::encode(&h.kit, &mut o)?;
                Auth::encode(&h.auth, &mut o)?;
            }
            Client::Join(j) => {
                o.push(ty::JOIN);
                o.push(j.room_kind);
                put_key(&mut o, &j.key)?;
                j.place.encode(&mut o)?;
            }
            Client::State(s) => {
                o.push(ty::STATE);
                o.extend_from_slice(&s.seq.to_le_bytes());
                o.push(s.flags);
                o.push(s.up_ms);
                o.extend_from_slice(&s.segment.to_le_bytes());
                o.extend_from_slice(&s.offset_cm.to_le_bytes());
                o.extend_from_slice(&s.speed_cms.to_le_bytes());
                o.extend_from_slice(&s.power_w.to_le_bytes());
            }
            Client::Ping { echo } => {
                o.push(ty::PING);
                o.extend_from_slice(&echo.to_le_bytes());
            }
            Client::Leave { reason } => o.extend_from_slice(&[ty::LEAVE, *reason]),
            Client::SetKit(k) => {
                o.push(ty::SET_KIT);
                Kit::encode(k, &mut o)?;
            }
            Client::ListRooms => o.push(ty::LIST_ROOMS),
            Client::LookupRoom { code } => {
                o.push(ty::LOOKUP_ROOM);
                put_key(&mut o, code)?;
            }
            Client::React { kind, target } => {
                o.push(ty::REACT);
                o.push(*kind);
                o.extend_from_slice(&target.to_le_bytes());
            }
            Client::Unknown(t) => o.push(*t),
        }
        if o.len() > client_limit(o[0]) {
            return Err(EncodeError::TooLong("message"));
        }
        Ok(o)
    }

    pub fn decode(buf: &[u8]) -> Result<Client, DecodeError> {
        let mut r = Reader::new(buf);
        let t = r.u8()?;
        if buf.len() > client_limit(t) {
            return Err(DecodeError::MessageTooLong);
        }
        Ok(match t {
            ty::HELLO => {
                if r.take(4)? != MAGIC {
                    return Err(DecodeError::BadMagic);
                }
                let version = r.u16()?;
                let install_id = r.u64()?;
                let name = r.string(NAME_MAX_BYTES, "name")?;
                let kit = Kit::decode(&mut r)?;
                let auth = Auth::decode(&mut r)?;
                // Anything after the auth block belongs to a later version.
                Client::Hello(Hello {
                    version,
                    install_id,
                    name,
                    kit,
                    auth,
                })
            }
            ty::JOIN => Client::Join(Join {
                room_kind: r.u8()?,
                key: get_key(&mut r, "key")?,
                place: Place::decode(&mut r)?,
            }),
            ty::STATE => {
                let s = State {
                    seq: r.u16()?,
                    flags: r.u8()?,
                    up_ms: r.u8()?,
                    segment: r.u16()?,
                    offset_cm: r.u32()?,
                    speed_cms: r.u16()?,
                    power_w: r.u16()?,
                };
                if s.flags & flag::VIRTUAL != 0 {
                    return Err(DecodeError::VirtualFlagFromClient);
                }
                Client::State(s)
            }
            ty::PING => Client::Ping { echo: r.u32()? },
            ty::LEAVE => Client::Leave { reason: r.u8()? },
            ty::SET_KIT => Client::SetKit(Kit::decode(&mut r)?),
            ty::LIST_ROOMS => Client::ListRooms,
            ty::LOOKUP_ROOM => Client::LookupRoom {
                code: get_key(&mut r, "code")?,
            },
            ty::REACT => Client::React {
                kind: r.u8()?,
                target: r.u16()?,
            },
            t => Client::Unknown(t),
        })
    }
}

impl Server {
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut o = Vec::with_capacity(64);
        match self {
            Server::Welcome(w) => {
                o.push(ty::WELCOME);
                o.extend_from_slice(&w.version.to_le_bytes());
                o.extend_from_slice(&w.features.to_le_bytes());
                o.push(w.state_hz);
                o.extend_from_slice(&w.max_room.to_le_bytes());
                put_str(&mut o, &w.operator, OPERATOR_MAX, "operator")?;
            }
            Server::Reject(x) => {
                o.push(ty::REJECT);
                o.push(x.code);
                o.extend_from_slice(&x.min_version.to_le_bytes());
                o.extend_from_slice(&x.max_version.to_le_bytes());
                o.extend_from_slice(&x.retry_after.to_le_bytes());
            }
            Server::Joined(j) => {
                o.push(ty::JOINED);
                o.extend_from_slice(&j.your_slot.to_le_bytes());
                o.extend_from_slice(&j.riders_in_room.to_le_bytes());
                j.place.encode(&mut o)?;
                o.push(u8::try_from(j.riders.len()).map_err(|_| EncodeError::TooLong("roster"))?);
                for e in &j.riders {
                    e.encode(&mut o)?;
                }
                put_key(&mut o, &j.room_key)?;
            }
            Server::RiderJoined(e) => {
                o.push(ty::RIDER_JOINED);
                e.encode(&mut o)?;
            }
            Server::RiderLeft { slot, reason } => {
                o.push(ty::RIDER_LEFT);
                o.extend_from_slice(&slot.to_le_bytes());
                o.push(*reason);
            }
            Server::Snapshot {
                riders_in_room,
                riders,
            } => {
                o.push(ty::SNAPSHOT);
                o.extend_from_slice(&riders_in_room.to_le_bytes());
                o.push(SNAPSHOT_ENTRY_SIZE as u8);
                o.push(u8::try_from(riders.len()).map_err(|_| EncodeError::TooLong("snapshot"))?);
                for e in riders {
                    o.extend_from_slice(&e.slot.to_le_bytes());
                    o.extend_from_slice(&e.seq.to_le_bytes());
                    o.push(e.flags);
                    o.extend_from_slice(&e.age_ms.to_le_bytes());
                    o.extend_from_slice(&e.segment.to_le_bytes());
                    o.extend_from_slice(&e.offset_cm.to_le_bytes());
                    o.extend_from_slice(&e.speed_cms.to_le_bytes());
                    o.extend_from_slice(&e.power_w.to_le_bytes());
                }
            }
            Server::Pong { echo } => {
                o.push(ty::PONG);
                o.extend_from_slice(&echo.to_le_bytes());
            }
            Server::KitChanged { slot, kit } => {
                o.push(ty::KIT_CHANGED);
                o.extend_from_slice(&slot.to_le_bytes());
                Kit::encode(kit, &mut o)?;
            }
            Server::RoomCounts { open, events } => {
                o.push(ty::ROOM_COUNTS);
                o.push(ROOM_COUNT_ENTRY_SIZE as u8);
                o.push(u8::try_from(open.len()).map_err(|_| EncodeError::TooLong("rooms"))?);
                for c in open {
                    o.extend_from_slice(&c.fingerprint.to_le_bytes());
                    o.extend_from_slice(&c.span_cm.to_le_bytes());
                    o.push(c.is_loop as u8);
                    o.extend_from_slice(&c.riders.to_le_bytes());
                }
                o.push(u8::try_from(events.len()).map_err(|_| EncodeError::TooLong("rooms"))?);
                for (id, riders) in events {
                    // Each event entry carries its length, like a roster entry.
                    let at = o.len();
                    o.push(0);
                    put_key(&mut o, id)?;
                    o.extend_from_slice(&riders.to_le_bytes());
                    o[at] = (o.len() - at - 1) as u8;
                }
            }
            Server::RoomInfo(i) => {
                o.push(ty::ROOM_INFO);
                o.push(i.exists as u8);
                i.place.encode(&mut o)?;
                o.extend_from_slice(&i.riders.to_le_bytes());
            }
            Server::Reaction { slot, kind, target } => {
                o.push(ty::REACTION);
                o.extend_from_slice(&slot.to_le_bytes());
                o.push(*kind);
                o.extend_from_slice(&target.to_le_bytes());
            }
            Server::Unknown(t) => o.push(*t),
        }
        Ok(o)
    }

    pub fn decode(buf: &[u8]) -> Result<Server, DecodeError> {
        let mut r = Reader::new(buf);
        Ok(match r.u8()? {
            ty::WELCOME => Server::Welcome(Welcome {
                version: r.u16()?,
                features: r.u32()?,
                state_hz: r.u8()?,
                max_room: r.u16()?,
                operator: r.string(OPERATOR_MAX, "operator")?,
            }),
            ty::REJECT => Server::Reject(Reject {
                code: r.u8()?,
                min_version: r.u16()?,
                max_version: r.u16()?,
                retry_after: r.u16()?,
            }),
            ty::JOINED => {
                let your_slot = r.u16()?;
                let riders_in_room = r.u16()?;
                let place = Place::decode(&mut r)?;
                let n = r.u8()? as usize;
                let mut riders = Vec::with_capacity(n.min(r.remaining()));
                for _ in 0..n {
                    riders.push(RosterEntry::decode(&mut r)?);
                }
                // Added after the roster: an older server leaves it out.
                let room_key = if r.remaining() > 0 {
                    get_key(&mut r, "room key")?
                } else {
                    String::new()
                };
                Server::Joined(Roster {
                    your_slot,
                    riders_in_room,
                    place,
                    riders,
                    room_key,
                })
            }
            ty::RIDER_JOINED => Server::RiderJoined(RosterEntry::decode(&mut r)?),
            ty::RIDER_LEFT => Server::RiderLeft {
                slot: r.u16()?,
                reason: r.u8()?,
            },
            ty::SNAPSHOT => {
                let riders_in_room = r.u16()?;
                let size = r.u8()? as usize;
                let n = r.u8()? as usize;
                if size < SNAPSHOT_ENTRY_SIZE {
                    return Err(DecodeError::BadValue("entry_size"));
                }
                let mut riders = Vec::with_capacity(n);
                for _ in 0..n {
                    // Read what is known, skip to the next entry.
                    let mut e = Reader::new(r.take(size)?);
                    riders.push(SnapshotEntry {
                        slot: e.u16()?,
                        seq: e.u16()?,
                        flags: e.u8()?,
                        age_ms: e.u16()?,
                        segment: e.u16()?,
                        offset_cm: e.u32()?,
                        speed_cms: e.u16()?,
                        power_w: e.u16()?,
                    });
                }
                Server::Snapshot {
                    riders_in_room,
                    riders,
                }
            }
            ty::PONG => Server::Pong { echo: r.u32()? },
            ty::KIT_CHANGED => Server::KitChanged {
                slot: r.u16()?,
                kit: Kit::decode(&mut r)?,
            },
            ty::ROOM_COUNTS => {
                let size = r.u8()? as usize;
                if size < ROOM_COUNT_ENTRY_SIZE {
                    return Err(DecodeError::BadValue("entry_size"));
                }
                let n = r.u8()? as usize;
                let mut open = Vec::with_capacity(n.min(r.remaining() / size));
                for _ in 0..n {
                    // Read what is known, skip to the next entry.
                    let mut e = Reader::new(r.take(size)?);
                    open.push(RoomCount {
                        fingerprint: e.u64()?,
                        span_cm: e.u32()?,
                        is_loop: e.u8()? != 0,
                        riders: e.u16()?,
                    });
                }
                let n = r.u8()? as usize;
                let mut events = Vec::with_capacity(n.min(r.remaining() / 4));
                for _ in 0..n {
                    let mut e = r.block()?;
                    events.push((get_key(&mut e, "event id")?, e.u16()?));
                }
                Server::RoomCounts { open, events }
            }
            ty::ROOM_INFO => Server::RoomInfo(RoomInfo {
                exists: r.u8()? != 0,
                place: Place::decode(&mut r)?,
                riders: r.u16()?,
            }),
            ty::REACTION => Server::Reaction {
                slot: r.u16()?,
                kind: r.u8()?,
                target: r.u16()?,
            },
            t => Server::Unknown(t),
        })
    }
}

impl Hello {
    /// A Hello for this version of the protocol, as a guest.
    pub fn new(install_id: u64, name: &str, kit: Option<Kit>) -> Hello {
        Hello {
            version: VERSION,
            install_id,
            name: name.to_string(),
            kit,
            auth: None,
        }
    }
}
