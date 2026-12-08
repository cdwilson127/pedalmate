#![allow(dead_code)]
//! Shared fixtures: one of every message, and a small pseudo-random generator
//! (the crate has no dependencies, so no `rand`).

use relay_wire::*;

pub fn kit() -> Kit {
    Kit {
        jersey: [1, 2, 3],
        helmet: [4, 5, 6],
        gloves: [7, 8, 9],
        socks: [10, 11, 12],
        shoes: [13, 14, 15],
        bottle: [16, 17, 18],
        frame: [19, 20, 21],
        bike: 1,
        club: 0,
        design: 0,
        second: [0; 3],
        wheels: None,
        workout: false,
    }
}

/// A kit with a jersey design, its second colour and chosen wheels.
pub fn kit_with_design() -> Kit {
    Kit {
        design: 3,
        second: [22, 23, 24],
        wheels: Some(1),
        ..kit()
    }
}

pub fn route_place() -> Place {
    Place::Route(RoutePlace {
        fingerprint: 0x0123_4567_89AB_CDEF,
        span_cm: 1_200_000,
        is_loop: true,
        route_ref: Some(RouteRef::BuiltIn {
            id: "valley-loop".into(),
            reversed: false,
        }),
    })
}

pub fn state() -> State {
    State {
        seq: 513,
        flags: flag::PAUSED | flag::REVERSED,
        up_ms: 7,
        segment: 0,
        offset_cm: 123_456,
        speed_cms: 850,
        power_w: 230,
    }
}

pub fn entry(slot: u16, name: &str) -> RosterEntry {
    RosterEntry {
        slot,
        name: name.into(),
        kit: Some(kit()),
    }
}

pub fn snap_entry(slot: u16) -> SnapshotEntry {
    SnapshotEntry {
        slot,
        seq: 9,
        flags: flag::REVERSED,
        age_ms: 120,
        segment: 0,
        offset_cm: 5000 + slot as u32,
        speed_cms: 800,
        power_w: 200,
    }
}

pub fn all_client() -> Vec<Client> {
    vec![
        Client::Hello(Hello::new(0x1122_3344_5566_7788, "Sam K.", Some(kit()))),
        Client::Hello(Hello {
            auth: Some(Auth {
                kind: 1,
                token: vec![1, 2, 3, 4],
            }),
            ..Hello::new(1, "Sam", None)
        }),
        Client::Join(Join {
            room_kind: room::OPEN_ROAD,
            key: String::new(),
            place: route_place(),
        }),
        Client::Join(Join {
            room_kind: room::PRIVATE,
            key: "k7m4px".into(),
            place: Place::Route(RoutePlace {
                fingerprint: 5,
                span_cm: 10,
                is_loop: false,
                route_ref: Some(RouteRef::Random {
                    seed: 99,
                    scenery: 2,
                    km: 20,
                    hills: 1,
                    shape: 0,
                    reversed: true,
                }),
            }),
        }),
        Client::Join(Join {
            room_kind: room::PRIVATE,
            key: "k7m4px".into(),
            place: Place::None,
        }),
        Client::State(state()),
        Client::Ping { echo: 77 },
        Client::Leave { reason: 0 },
        Client::SetKit(Some(kit())),
        Client::SetKit(Some(kit_with_design())),
        Client::SetKit(None),
        Client::ListRooms,
        Client::LookupRoom {
            code: "k7m4px".into(),
        },
        Client::React {
            kind: reaction::THANKS_FOR_THE_PULL,
            target: 7,
        },
        Client::React {
            kind: reaction::WAVE,
            target: reaction::EVERYONE,
        },
    ]
}

pub fn all_server() -> Vec<Server> {
    vec![
        Server::Welcome(Welcome {
            version: 1,
            features: feature::V0_1_0,
            state_hz: 2,
            max_room: 100,
            operator: "A friendly relay".into(),
        }),
        Server::Reject(Reject {
            code: reject::WRONG_ROUTE,
            min_version: 1,
            max_version: 1,
            retry_after: 0,
        }),
        Server::Joined(Roster {
            your_slot: 3,
            riders_in_room: 2,
            place: route_place(),
            riders: vec![entry(1, "Ann"), entry(3, "Sam")],
            room_key: "k7m4px".into(),
        }),
        Server::RiderJoined(entry(4, "Bo")),
        Server::RiderLeft { slot: 4, reason: 1 },
        Server::Snapshot {
            riders_in_room: 3,
            riders: vec![snap_entry(1), snap_entry(2), snap_entry(3)],
        },
        Server::Pong { echo: 77 },
        Server::KitChanged {
            slot: 2,
            kit: Some(kit()),
        },
        Server::RoomCounts {
            open: vec![RoomCount {
                fingerprint: 8,
                span_cm: 2_000_000,
                is_loop: false,
                riders: 40,
            }],
            events: vec![("ev123456".into(), 12)],
        },
        Server::RoomInfo(RoomInfo {
            exists: true,
            place: route_place(),
            riders: 5,
        }),
        Server::RoomInfo(RoomInfo {
            exists: false,
            place: Place::None,
            riders: 0,
        }),
        Server::Reaction {
            slot: 3,
            kind: reaction::SEE_YOU,
            target: reaction::EVERYONE,
        },
    ]
}

/// xorshift64*: good enough to throw bytes at a decoder.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 32) as u8).collect()
    }
}
