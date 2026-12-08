//! A reader of this version meets a later one: it skips what it doesn't know.
mod common;
use common::*;
use relay_wire::*;

fn kit_bytes(c: Kit) -> Vec<u8> {
    let mut v = vec![];
    for col in [
        c.jersey, c.helmet, c.gloves, c.socks, c.shoes, c.bottle, c.frame,
    ] {
        v.extend_from_slice(&col);
    }
    v.push(c.bike);
    v.extend_from_slice(&c.club.to_le_bytes());
    v
}

#[test]
fn a_reader_skips_longer_snapshot_entries() {
    // entry_size 20: three bytes a later version added at the end.
    let mut b = vec![ty::SNAPSHOT, 7, 0, 20, 2];
    for slot in [1u16, 2] {
        let e = snap_entry(slot);
        b.extend_from_slice(&e.slot.to_le_bytes());
        b.extend_from_slice(&e.seq.to_le_bytes());
        b.push(e.flags);
        b.extend_from_slice(&e.age_ms.to_le_bytes());
        b.extend_from_slice(&e.segment.to_le_bytes());
        b.extend_from_slice(&e.offset_cm.to_le_bytes());
        b.extend_from_slice(&e.speed_cms.to_le_bytes());
        b.extend_from_slice(&e.power_w.to_le_bytes());
        b.extend_from_slice(&[0xEE, 0xEE, 0xEE]);
    }
    match Server::decode(&b).unwrap() {
        Server::Snapshot {
            riders_in_room,
            riders,
        } => {
            assert_eq!(riders_in_room, 7);
            assert_eq!(riders, vec![snap_entry(1), snap_entry(2)]);
        }
        m => panic!("{m:?}"),
    }
}

#[test]
fn a_reader_skips_longer_roster_entries() {
    // Each entry has 6 more bytes at the end (a level, a club, ...).
    let body = |e: &RosterEntry| {
        let mut body = vec![];
        body.extend_from_slice(&e.slot.to_le_bytes());
        body.push(e.name.len() as u8);
        body.extend_from_slice(e.name.as_bytes());
        body.push(24);
        body.extend_from_slice(&kit_bytes(e.kit.unwrap()));
        body.extend_from_slice(&[9, 9, 9, 9, 9, 9]);
        let mut v = vec![body.len() as u8];
        v.extend_from_slice(&body);
        v
    };
    let (ann, bo) = (entry(1, "Ann"), entry(2, "Bo"));
    // Joined: your slot, riders in room, no place, two entries.
    let mut b = vec![ty::JOINED, 1, 0, 2, 0, 0, 2];
    b.extend(body(&ann));
    b.extend(body(&bo));
    match Server::decode(&b).unwrap() {
        Server::Joined(j) => assert_eq!(j.riders, vec![ann.clone(), bo.clone()]),
        m => panic!("{m:?}"),
    }
    let mut b = vec![ty::RIDER_JOINED];
    b.extend(body(&bo));
    assert_eq!(Server::decode(&b), Ok(Server::RiderJoined(bo)));
}

#[test]
fn a_longer_kit_block_is_read_as_far_as_it_is_known() {
    let mut k = vec![ty::SET_KIT, 30];
    k.extend_from_slice(&[1; 21]);
    k.extend_from_slice(&[1, 5, 0]); // bike 1, club 5
    k.extend_from_slice(&[0xAB; 6]); // later fields
    match Client::decode(&k).unwrap() {
        Client::SetKit(Some(kit)) => {
            assert_eq!((kit.bike, kit.club), (1, 5));
            assert_eq!(kit.jersey, [1, 1, 1]);
        }
        m => panic!("{m:?}"),
    }
    // A shorter one (no club yet): defaults.
    let mut k = vec![ty::SET_KIT, 22];
    k.extend_from_slice(&[2; 21]);
    k.push(1);
    match Client::decode(&k).unwrap() {
        Client::SetKit(Some(kit)) => assert_eq!((kit.bike, kit.club), (1, 0)),
        m => panic!("{m:?}"),
    }
}

/// A kit block from before designs and wheels (30 bytes less five): the
/// design is plain and the wheels are left to the frame.
#[test]
fn a_kit_from_before_designs_reads_as_plain_on_the_usual_wheels() {
    let k = kit();
    let mut bytes = vec![ty::SET_KIT, 24];
    bytes.extend(kit_bytes(k));
    match Client::decode(&bytes).unwrap() {
        Client::SetKit(Some(got)) => {
            assert_eq!((got.bike, got.club), (1, 0));
            assert_eq!((got.design, got.second, got.wheels), (0, [0; 3], None));
            assert_eq!(got.jersey, k.jersey);
        }
        m => panic!("{m:?}"),
    }
}

/// An app from before designs reads a new kit by its first 24 bytes and
/// skips the five new ones: its own decode is the length-prefixed block,
/// so the bytes it knows are where they always were.
#[test]
fn the_new_bytes_come_last_so_an_older_reader_finds_what_it_knows() {
    let k = kit_with_design();
    let new = Client::SetKit(Some(k)).encode().unwrap();
    let mut old = vec![ty::SET_KIT, 24];
    old.extend(kit_bytes(k));
    assert_eq!(new[0], ty::SET_KIT);
    assert_eq!(new[1] as usize, 24 + 5 + 1);
    assert_eq!(&new[2..2 + 24], &old[2..], "the known bytes are unchanged");
    assert_eq!(
        &new[26..],
        &[3, 22, 23, 24, 1, 0],
        "design, second, wheels, flags"
    );
}

#[test]
fn a_kit_with_designs_and_wheels_survives_and_a_default_wheels_byte_reads_as_none() {
    for wheels in [Some(0), Some(3), Some(9), None] {
        let k = Kit {
            wheels,
            bike: 2,
            ..kit_with_design()
        };
        let msg = Client::SetKit(Some(k));
        let back = Client::decode(&msg.encode().unwrap()).unwrap();
        assert_eq!(back, msg, "{wheels:?}");
    }
}

#[test]
fn unknown_types_in_every_reserved_range_are_ignored() {
    let ranges = [
        ty::RACING,
        ty::ACCOUNTS,
        ty::SOCIAL_GRAPH,
        ty::WORLD,
        ty::RACING_REPLIES,
        ty::ACCOUNTS_REPLIES,
        ty::SOCIAL_GRAPH_REPLIES,
        ty::WORLD_REPLIES,
    ];
    for r in ranges {
        for t in r {
            let msg = [t, 1, 2, 3, 4, 5, 6, 7];
            assert_eq!(Client::decode(&msg), Ok(Client::Unknown(t)), "{t:#x}");
            assert_eq!(Server::decode(&msg), Ok(Server::Unknown(t)), "{t:#x}");
        }
    }
    // Reserved event types, and gaps, in v1's own ranges.
    for t in [
        ty::LIST_EVENTS,
        ty::CREATE_EVENT,
        ty::EDIT_EVENT,
        ty::CANCEL_EVENT,
        0x07,
        0x1F,
        0x2F,
        0x3F,
        0x00,
    ] {
        assert_eq!(Client::decode(&[t, 0, 0]), Ok(Client::Unknown(t)));
    }
    for t in [
        ty::EVENT_LIST,
        ty::EVENT_SAVED,
        ty::EVENT_ERROR,
        ty::EVENT_CHANGED,
        0x80,
        0x89,
        0x9F,
    ] {
        assert_eq!(Server::decode(&[t, 0, 0]), Ok(Server::Unknown(t)));
    }
}

#[test]
fn reactions_are_read_with_later_fields_skipped_and_odd_kinds_kept() {
    // Kind 63 and 200 decode (the app ignores, the relay drops): the wire
    // does not judge kinds.
    for kind in [0u8, 9, 63, 200] {
        let b = Client::React {
            kind,
            target: reaction::EVERYONE,
        }
        .encode()
        .unwrap();
        assert_eq!(
            Client::decode(&b),
            Ok(Client::React {
                kind,
                target: 0xFFFF
            })
        );
    }
    // A later version adds fields at the end.
    let mut b = Client::React { kind: 1, target: 5 }.encode().unwrap();
    b.extend_from_slice(&[9, 9, 9]);
    assert_eq!(Client::decode(&b), Ok(Client::React { kind: 1, target: 5 }));
    let mut b = Server::Reaction {
        slot: 2,
        kind: 3,
        target: 4,
    }
    .encode()
    .unwrap();
    b.extend_from_slice(&[9, 9, 9]);
    assert_eq!(
        Server::decode(&b),
        Ok(Server::Reaction {
            slot: 2,
            kind: 3,
            target: 4
        })
    );
}

#[test]
fn a_hello_with_trailing_bytes_is_read() {
    let hello = Hello::new(42, "Sam", Some(kit()));
    let mut b = Client::Hello(hello.clone()).encode().unwrap();
    // A later version adds fields after the auth block.
    b.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(Client::decode(&b), Ok(Client::Hello(hello)));
}

#[test]
fn a_filled_auth_block_is_a_token_not_a_problem() {
    let hello = Hello {
        auth: Some(Auth {
            kind: 2,
            token: vec![7; 40],
        }),
        ..Hello::new(42, "Sam", None)
    };
    let b = Client::Hello(hello.clone()).encode().unwrap();
    assert_eq!(Client::decode(&b), Ok(Client::Hello(hello)));
}

#[test]
fn unknown_place_kinds_are_kept_as_not_supported() {
    // Kind 2 is the world (0.3), 9 is nobody's yet; both with a body.
    for kind in [place::WORLD, 9u8] {
        let b = [ty::JOIN, room::OPEN_ROAD, 0, 8, kind, 1, 2, 3, 4, 5, 6, 7];
        assert_eq!(
            Client::decode(&b),
            Ok(Client::Join(Join {
                room_kind: 0,
                key: String::new(),
                place: Place::Unsupported(kind)
            }))
        );
        // A place that is only its kind.
        assert!(Client::decode(&[ty::JOIN, 0, 0, 1, kind]).is_ok());
    }
    // A route place with fields a later version added keeps what it knows.
    let mut p = vec![place::ROUTE];
    p.extend_from_slice(&5u64.to_le_bytes());
    p.extend_from_slice(&600u32.to_le_bytes());
    p.extend_from_slice(&[0, 0]); // not a loop, no route ref
    p.extend_from_slice(&[0xCC; 4]); // later
    let mut b = vec![ty::ROOM_INFO, 1, p.len() as u8];
    b.extend_from_slice(&p);
    b.extend_from_slice(&3u16.to_le_bytes());
    match Server::decode(&b).unwrap() {
        Server::RoomInfo(i) => {
            assert_eq!(i.riders, 3);
            assert_eq!(
                i.place,
                Place::Route(RoutePlace {
                    fingerprint: 5,
                    span_cm: 600,
                    is_loop: false,
                    route_ref: None
                })
            );
        }
        m => panic!("{m:?}"),
    }
    // An unknown route reference kind.
    let r = Client::Join(Join {
        room_kind: 0,
        key: String::new(),
        place: Place::Route(RoutePlace {
            fingerprint: 1,
            span_cm: 2,
            is_loop: false,
            route_ref: Some(RouteRef::Unknown(77)),
        }),
    });
    assert_eq!(Client::decode(&r.encode().unwrap()), Ok(r));
}

#[test]
fn a_reader_skips_longer_room_count_entries() {
    // Open rooms with entry_size 19 (4 later bytes), event entries with 3
    // later bytes after the riders.
    let mut b = vec![ty::ROOM_COUNTS, 19, 2];
    for (f, riders) in [(1u64, 5u16), (2, 6)] {
        b.extend_from_slice(&f.to_le_bytes());
        b.extend_from_slice(&700u32.to_le_bytes());
        b.push(1);
        b.extend_from_slice(&riders.to_le_bytes());
        b.extend_from_slice(&[0xEE; 4]);
    }
    b.push(2);
    for (id, riders) in [("ab", 9u16), ("cde", 10)] {
        b.push((1 + id.len() + 2 + 3) as u8);
        b.push(id.len() as u8);
        b.extend_from_slice(id.as_bytes());
        b.extend_from_slice(&riders.to_le_bytes());
        b.extend_from_slice(&[0xDD; 3]);
    }
    match Server::decode(&b).unwrap() {
        Server::RoomCounts { open, events } => {
            assert_eq!(open.len(), 2);
            assert_eq!((open[1].fingerprint, open[1].riders), (2, 6));
            assert!(open[0].is_loop && open[0].span_cm == 700);
            assert_eq!(events, vec![("ab".to_string(), 9), ("cde".to_string(), 10)]);
        }
        m => panic!("{m:?}"),
    }
    // Entries smaller than v1's 15 bytes can't be read.
    assert!(Server::decode(&[ty::ROOM_COUNTS, 14, 0, 0]).is_err());
}

#[test]
fn a_reader_that_predates_the_room_code_ignores_it() {
    let joined = Server::Joined(Roster {
        your_slot: 3,
        riders_in_room: 2,
        place: route_place(),
        riders: vec![entry(1, "Ann")],
        room_key: "k7m4px".into(),
    });
    let b = joined.encode().unwrap();
    // The code is the last 7 bytes (length + 6): everything before it is
    // exactly what an older Joined was, and reads the same without it.
    let old = &b[..b.len() - 7];
    match (Server::decode(old).unwrap(), joined) {
        (Server::Joined(a), Server::Joined(full)) => {
            assert_eq!(a.room_key, "");
            assert_eq!(
                Roster {
                    room_key: "k7m4px".into(),
                    ..a
                },
                full
            );
        }
        m => panic!("{m:?}"),
    }
    // And a later version's bytes after the code are skipped.
    let mut later = b.clone();
    later.extend_from_slice(&[9, 9, 9]);
    match Server::decode(&later).unwrap() {
        Server::Joined(j) => assert_eq!(j.room_key, "k7m4px"),
        m => panic!("{m:?}"),
    }
}

/// The workout flag is the last byte of the kit block: an app from before it
/// reads the same kit it always did, and a kit without it is not a workout.
#[test]
fn the_workout_flag_is_last_and_an_older_kit_is_not_a_workout() {
    let k = Kit {
        workout: true,
        ..kit_with_design()
    };
    let new = Client::SetKit(Some(k)).encode().unwrap();
    assert_eq!(new[1] as usize, 24 + 5 + 1);
    assert_eq!(*new.last().unwrap(), 1, "flags, bit 0");
    // Without the flags byte (a 29-byte block from the last release).
    let mut old = vec![ty::SET_KIT, 29];
    old.extend_from_slice(&new[2..2 + 29]);
    match Client::decode(&old).unwrap() {
        Client::SetKit(Some(got)) => {
            assert!(!got.workout);
            assert_eq!((got.design, got.wheels), (3, Some(1)));
        }
        m => panic!("{m:?}"),
    }
    // And the flag survives a round trip, with other bits ignored.
    let back = Client::decode(&new).unwrap();
    assert_eq!(back, Client::SetKit(Some(k)));
    let mut odd = new.clone();
    *odd.last_mut().unwrap() = 0b1111_1110;
    match Client::decode(&odd).unwrap() {
        Client::SetKit(Some(got)) => assert!(!got.workout),
        m => panic!("{m:?}"),
    }
}
