//! Rules the protocol states: direction, privacy, bots, codes.
mod common;
use common::*;
use relay_wire::*;

#[test]
fn direction_flag_round_trips() {
    for reversed in [false, true] {
        let mut s = state();
        s.set_reversed(reversed);
        assert_eq!(s.reversed(), reversed);
        let b = Client::State(s).encode().unwrap();
        // Bit 2 of the flags byte (the fourth byte of the message).
        assert_eq!(b[3] & 4 != 0, reversed);
        match Client::decode(&b).unwrap() {
            Client::State(got) => {
                assert_eq!(got, s);
                assert_eq!(got.reversed(), reversed);
            }
            m => panic!("{m:?}"),
        }
    }
    // The other flags are left alone by it.
    let mut s = state();
    s.flags = flag::PAUSED | flag::HELD;
    s.set_reversed(true);
    assert_eq!(s.flags, 7);
    s.set_reversed(false);
    assert_eq!(s.flags, 3);
    assert!(s.paused() && s.held());
    // Snapshots carry it too.
    let e = SnapshotEntry {
        flags: flag::REVERSED,
        ..snap_entry(1)
    };
    let b = Server::Snapshot {
        riders_in_room: 1,
        riders: vec![e],
    }
    .encode()
    .unwrap();
    match Server::decode(&b).unwrap() {
        Server::Snapshot { riders, .. } => assert_eq!(riders[0].flags & flag::REVERSED, 4),
        m => panic!("{m:?}"),
    }
}

#[test]
fn offsets_stay_in_the_span_and_wrap_on_loops_both_ways() {
    let span = 100_000;
    // A loop wraps forward and backward.
    assert_eq!(move_along(99_000, 2_000, span, true), 1_000);
    assert_eq!(move_along(1_000, -2_000, span, true), 99_000);
    assert_eq!(move_along(0, -1, span, true), 99_999);
    assert_eq!(move_along(50_000, 250_000, span, true), 0);
    assert_eq!(move_along(50_000, -350_000, span, true), 0);
    assert_eq!(move_along(0, 0, span, true), 0);
    // Point to point stops at both ends.
    assert_eq!(move_along(99_000, 2_000, span, false), span);
    assert_eq!(move_along(1_000, -2_000, span, false), 0);
    assert_eq!(move_along(500, 400, span, false), 900);
    // No road, no offset; nothing overflows.
    assert_eq!(move_along(5, 5, 0, true), 0);
    assert!(move_along(u32::MAX, i64::MAX / 2, u32::MAX, true) < u32::MAX);
    assert!(move_along(u32::MAX, i64::MIN / 2, 7, true) < 7);
    // The values check keeps the offset within the span.
    let mut s = state();
    s.offset_cm = 100_000;
    assert!(s.values_ok(100_000));
    s.offset_cm = 100_001;
    assert!(!s.values_ok(100_000));
    s.offset_cm = 0;
    s.speed_cms = 3001;
    assert!(!s.values_ok(100_000));
    s.speed_cms = 3000;
    s.power_w = 2501;
    assert!(!s.values_ok(100_000));
}

#[test]
fn install_id_is_never_in_anything_the_server_sends() {
    let id: u64 = 0x1122_3344_5566_7788;
    let hello = Hello::new(id, "Sam", Some(kit()));
    let needle = id.to_le_bytes();
    let has = |b: &[u8]| b.windows(8).any(|w| w == needle);
    // The Hello carries it to the server...
    assert!(has(&Client::Hello(hello.clone()).encode().unwrap()));
    // ...and what the server tells riders about this rider has no id:
    // the roster entry is made without it.
    let e = RosterEntry::from_hello(5, &hello);
    let msgs = vec![
        Server::RiderJoined(e.clone()),
        Server::Joined(Roster {
            your_slot: 5,
            riders_in_room: 1,
            place: route_place(),
            riders: vec![e.clone()],
            room_key: String::new(),
        }),
        Server::KitChanged {
            slot: 5,
            kit: e.kit,
        },
        Server::RiderLeft { slot: 5, reason: 0 },
        Server::Snapshot {
            riders_in_room: 1,
            riders: vec![snap_entry(5)],
        },
    ];
    for m in msgs {
        assert!(!has(&m.encode().unwrap()), "{m:?}");
    }
    for m in all_server() {
        assert!(!has(&m.encode().unwrap()), "{m:?}");
    }
}

#[test]
fn the_virtual_rider_flag_is_refused_from_clients() {
    let mut s = state();
    s.flags |= flag::VIRTUAL;
    let b = Client::State(s).encode().unwrap();
    assert_eq!(Client::decode(&b), Err(DecodeError::VirtualFlagFromClient));
    s.flags = flag::VIRTUAL;
    let b = Client::State(s).encode().unwrap();
    assert_eq!(Client::decode(&b), Err(DecodeError::VirtualFlagFromClient));
    // The other reserved bits are not the bot flag.
    s.flags = 0xF0;
    let b = Client::State(s).encode().unwrap();
    assert!(Client::decode(&b).is_ok());
    // A server may send it for its own virtual riders.
    let b = Server::Snapshot {
        riders_in_room: 1,
        riders: vec![SnapshotEntry {
            flags: flag::VIRTUAL,
            ..snap_entry(1)
        }],
    }
    .encode()
    .unwrap();
    assert!(Server::decode(&b).is_ok());
}

#[test]
fn private_codes_end_to_end() {
    let code = generate_code(&[10, 20, 30, 40, 50, 60, 70, 80]).unwrap();
    assert_eq!(code.len(), CODE_LEN);
    let shown = format_code(&code).unwrap();
    assert_eq!(shown.len(), 7);
    assert_eq!(parse_code(&shown), Some(code.clone()));
    // A code is a valid room key and LookupRoom carries it.
    let m = Client::LookupRoom { code: code.clone() };
    assert_eq!(Client::decode(&m.encode().unwrap()), Ok(m));
}
