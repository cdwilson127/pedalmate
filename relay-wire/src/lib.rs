//! The language PedalMate apps and relays speak to ride together: protocol
//! version 1, written down once. No dependencies, no network code: bytes in,
//! messages out, and the other way round.
//!
//! - Little-endian binary, a type byte first, strings as a u8 length plus
//!   UTF-8, blocks that will grow as a u8 length plus their bytes.
//! - New message types are added inside v1. New fields only go at the end of
//!   a message or block; a reader reads what it knows and skips the rest.
//! - Decoding never panics, whatever the input: it returns a `DecodeError`.
//! - Nothing here assumes a particular app: no app versions, no platform.

mod blocks;
mod clubs;
mod code;
mod msg;
mod names;
mod reader;

pub use blocks::{Auth, Kit, Place, RoutePlace, RouteRef};
pub use clubs::{club_of, worn, Club, CLUBS, SHORT_MAX};
pub use code::{format_code, generate_code, parse_code, CODE_ALPHABET, CODE_LEN};
pub use msg::{
    Client, Hello, Join, Reject, RoomCount, RoomInfo, Roster, RosterEntry, Server, SnapshotEntry,
    State, Welcome, ROOM_COUNT_ENTRY_SIZE, SNAPSHOT_ENTRY_SIZE,
};
pub use names::{check_name, fallback_name, NameError};

/// First four bytes of a Hello.
pub const MAGIC: [u8; 4] = *b"PMGR";
/// The protocol version this crate speaks.
pub const VERSION: u16 = 1;

/// Longest client message (bytes), except `CREATE_EVENT` and `EDIT_EVENT`.
pub const MAX_CLIENT_MSG: usize = 128;
/// Longest event message (`CREATE_EVENT`, `EDIT_EVENT`).
pub const MAX_EVENT_MSG: usize = 1024;

/// Names: 1-24 characters and at most 72 bytes of UTF-8.
pub const NAME_MAX_CHARS: usize = 24;
pub const NAME_MAX_BYTES: usize = 72;
/// A room key (private code or event id): 0-16 characters of `[A-Za-z0-9-]`.
pub const KEY_MAX: usize = 16;
/// A built-in route's id in a route reference.
pub const ROUTE_ID_MAX: usize = 32;
/// The wheels byte of a kit that leaves the wheels to the frame.
pub const WHEELS_FRAME_DEFAULT: u8 = 255;
/// The server's operator line in Welcome.
pub const OPERATOR_MAX: usize = 64;

/// Message types. Client to server are below 0x80, server to client from
/// 0x81. A receiver ignores types it does not know (`Client::Unknown`,
/// `Server::Unknown`), including every reserved range.
pub mod ty {
    // Session and rooms.
    pub const HELLO: u8 = 0x01;
    pub const JOIN: u8 = 0x02;
    pub const STATE: u8 = 0x03;
    pub const PING: u8 = 0x04;
    pub const LEAVE: u8 = 0x05;
    pub const SET_KIT: u8 = 0x06;
    // Discovery.
    pub const LIST_ROOMS: u8 = 0x10;
    pub const LOOKUP_ROOM: u8 = 0x11;
    // Social.
    pub const REACT: u8 = 0x20;
    // Events (reserved).
    pub const LIST_EVENTS: u8 = 0x30;
    pub const CREATE_EVENT: u8 = 0x31;
    pub const EDIT_EVENT: u8 = 0x32;
    pub const CANCEL_EVENT: u8 = 0x33;

    // Replies.
    pub const WELCOME: u8 = 0x81;
    pub const REJECT: u8 = 0x82;
    pub const JOINED: u8 = 0x83;
    pub const RIDER_JOINED: u8 = 0x84;
    pub const RIDER_LEFT: u8 = 0x85;
    pub const SNAPSHOT: u8 = 0x86;
    pub const PONG: u8 = 0x87;
    pub const KIT_CHANGED: u8 = 0x88;
    pub const ROOM_COUNTS: u8 = 0x90;
    pub const ROOM_INFO: u8 = 0x91;
    pub const REACTION: u8 = 0xA0;
    pub const EVENT_LIST: u8 = 0xB0;
    pub const EVENT_SAVED: u8 = 0xB1;
    pub const EVENT_ERROR: u8 = 0xB2;
    pub const EVENT_CHANGED: u8 = 0xB3;

    // Reserved ranges (client to server; replies are in the same area at
    // 0xC0, 0xD0, 0xE0 and 0xF0).
    pub const RACING: std::ops::RangeInclusive<u8> = 0x40..=0x4F;
    pub const ACCOUNTS: std::ops::RangeInclusive<u8> = 0x50..=0x5F;
    pub const SOCIAL_GRAPH: std::ops::RangeInclusive<u8> = 0x60..=0x6F;
    pub const WORLD: std::ops::RangeInclusive<u8> = 0x70..=0x7F;
    pub const RACING_REPLIES: std::ops::RangeInclusive<u8> = 0xC0..=0xCF;
    pub const ACCOUNTS_REPLIES: std::ops::RangeInclusive<u8> = 0xD0..=0xDF;
    pub const SOCIAL_GRAPH_REPLIES: std::ops::RangeInclusive<u8> = 0xE0..=0xEF;
    pub const WORLD_REPLIES: std::ops::RangeInclusive<u8> = 0xF0..=0xFF;
}

/// Welcome's feature mask (a u32). An app hides what a server can't do.
pub mod feature {
    pub const OPEN_ROAD: u32 = 1 << 0;
    pub const ROOM_COUNTS: u32 = 1 << 1;
    pub const PRIVATE_ROOMS: u32 = 1 << 2;
    pub const REACTIONS: u32 = 1 << 3;
    pub const EVENTS_READ: u32 = 1 << 4;
    pub const EVENTS_CREATE: u32 = 1 << 5;
    pub const KIT: u32 = 1 << 6;
    /// Two-way roads: the reversed flag is honoured, and U-turn rules apply.
    pub const TWO_WAY: u32 = 1 << 7;
    /// World rooms (0.3).
    pub const WORLD_ROOMS: u32 = 1 << 8;
    /// Races (0.4).
    pub const RACES: u32 = 1 << 9;
    /// Accounts (0.5).
    pub const ACCOUNTS: u32 = 1 << 10;
    /// Chat (0.5).
    pub const CHAT: u32 = 1 << 11;
    /// What a 0.1.0 server offers.
    pub const V0_1_0: u32 = OPEN_ROAD | ROOM_COUNTS | PRIVATE_ROOMS | KIT | TWO_WAY;
    /// What a server with reactions offers.
    pub const V0_2_0: u32 = V0_1_0 | REACTIONS;
}

/// Reactions (React's `kind`): eight today, kinds up to 63 are reserved. An
/// app ignores a kind it doesn't know; a server drops one it doesn't know
/// (0 and anything above `LAST` today).
pub mod reaction {
    pub const WAVE: u8 = 1;
    pub const THUMBS_UP: u8 = 2;
    pub const THANKS_FOR_THE_PULL: u8 = 3;
    pub const ON_YOUR_WHEEL: u8 = 4;
    pub const EASE_UP: u8 = 5;
    pub const LETS_GO: u8 = 6;
    pub const NICE_CLIMB: u8 = 7;
    pub const SEE_YOU: u8 = 8;
    /// The last kind in use.
    pub const LAST: u8 = 8;
    /// `target` for "everyone near".
    pub const EVERYONE: u16 = 0xFFFF;

    /// Whether `kind` is one of the eight.
    pub fn known(kind: u8) -> bool {
        (WAVE..=LAST).contains(&kind)
    }
}

/// Room kinds (Join's `room_kind`). 3 and 4 are reserved.
pub mod room {
    pub const OPEN_ROAD: u8 = 0;
    pub const PRIVATE: u8 = 1;
    pub const EVENT: u8 = 2;
    pub const WORLD_SHARD: u8 = 3;
    pub const RACE: u8 = 4;
}

/// State flags (and the same byte in a Snapshot entry).
pub mod flag {
    pub const PAUSED: u8 = 1 << 0;
    /// Held together (stay-together events).
    pub const HELD: u8 = 1 << 1;
    /// Riding against the segment's forward direction.
    pub const REVERSED: u8 = 1 << 2;
    /// A virtual rider run by a server. A client never sets it.
    pub const VIRTUAL: u8 = 1 << 3;
}

/// Place kinds.
pub mod place {
    pub const ROUTE: u8 = 1;
    /// A world map (0.3): reserved. Read as `Place::Unsupported(2)`.
    pub const WORLD: u8 = 2;
}

/// Route reference kinds.
pub mod route_ref {
    pub const BUILT_IN: u8 = 1;
    pub const RANDOM: u8 = 2;
    pub const IMPORTED: u8 = 3;
}

/// Why a server turns a rider away (Reject's code).
pub mod reject {
    /// The protocol version is not one this server speaks (see the range).
    pub const UNSUPPORTED_VERSION: u8 = 1;
    /// The Hello was malformed.
    pub const BAD_HELLO: u8 = 2;
    /// The name is not allowed.
    pub const BAD_NAME: u8 = 3;
    /// The server is full.
    pub const SERVER_FULL: u8 = 4;
    /// The room is full.
    pub const ROOM_FULL: u8 = 5;
    /// Too many messages, connections or lookups; try after `retry_after`.
    pub const RATE_LIMITED: u8 = 6;
    /// No ride with that code.
    pub const NO_SUCH_ROOM: u8 = 7;
    /// The room is on another route (RoomInfo follows).
    pub const WRONG_ROUTE: u8 = 8;
    /// The room kind, place kind or feature is not supported here.
    pub const NOT_SUPPORTED: u8 = 9;
    /// A message the server will not accept (bad value, forbidden flag).
    pub const BAD_MESSAGE: u8 = 10;
}

/// Why a rider left (Leave and RiderLeft).
pub mod leave {
    pub const LEFT: u8 = 0;
    pub const TIMED_OUT: u8 = 1;
    pub const KICKED: u8 = 2;
    pub const SERVER_CLOSING: u8 = 3;
}

/// Why something could not be read. Decoding returns these, never panics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The bytes ended before the message did.
    Truncated,
    /// A Hello that doesn't start with `MAGIC`.
    BadMagic,
    /// A client message longer than its limit.
    MessageTooLong,
    /// A string field over its limit.
    TooLong(&'static str),
    /// A string field that isn't UTF-8.
    BadUtf8(&'static str),
    /// A value that can't be right (named).
    BadValue(&'static str),
    /// A client set the virtual-rider flag.
    VirtualFlagFromClient,
}

/// Why a message could not be written: a field is over its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    TooLong(&'static str),
    BadValue(&'static str),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for DecodeError {}
impl std::error::Error for EncodeError {}

/// The longest a client message of this type may be.
pub fn client_limit(ty: u8) -> usize {
    match ty {
        ty::CREATE_EVENT | ty::EDIT_EVENT => MAX_EVENT_MSG,
        _ => MAX_CLIENT_MSG,
    }
}

/// A room key: 0-16 characters of `[A-Za-z0-9-]`.
pub fn valid_key(key: &str) -> bool {
    key.len() <= KEY_MAX && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Moves `offset_cm` along a road of `span_cm` by `delta_cm` (negative when
/// riding against the road's direction). On a loop it wraps either way; on
/// a point-to-point road it stops at either end.
pub fn move_along(offset_cm: u32, delta_cm: i64, span_cm: u32, is_loop: bool) -> u32 {
    if span_cm == 0 {
        return 0;
    }
    let span = span_cm as i64;
    let to = offset_cm as i64 + delta_cm;
    if is_loop {
        to.rem_euclid(span) as u32
    } else {
        to.clamp(0, span) as u32
    }
}
