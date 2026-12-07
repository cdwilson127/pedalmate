mod common;
use common::*;
use relay_wire::*;

#[test]
fn every_message_round_trips() {
    for m in all_client() {
        let b = m.encode().unwrap();
        assert_eq!(Client::decode(&b).unwrap(), m, "{m:?}");
    }
    for m in all_server() {
        let b = m.encode().unwrap();
        assert_eq!(Server::decode(&b).unwrap(), m, "{m:?}");
    }
}

/// Pinned bytes: if one of these changes, the protocol changed.
#[test]
fn pinned_bytes() {
    let s = Client::State(State {
        seq: 0x0201,
        flags: flag::PAUSED | flag::REVERSED,
        up_ms: 7,
        segment: 0x0403,
        offset_cm: 0x0807_0605,
        speed_cms: 0x0A09,
        power_w: 0x0C0B,
    });
    assert_eq!(
        s.encode().unwrap(),
        [0x03, 0x01, 0x02, 0x05, 7, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C]
    );
    let h = Client::Hello(Hello::new(0x0807_0605_0403_0201, "Al", None))
        .encode()
        .unwrap();
    assert_eq!(
        h,
        [0x01, b'P', b'M', b'G', b'R', 1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 2, b'A', b'l', 0, 0]
    );
    let j = Client::Join(Join {
        room_kind: room::PRIVATE,
        key: "ab".into(),
        place: Place::Route(RoutePlace {
            fingerprint: 1,
            span_cm: 2,
            is_loop: true,
            route_ref: None,
        }),
    })
    .encode()
    .unwrap();
    assert_eq!(
        j,
        [0x02, 1, 2, b'a', b'b', 15, 1, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0]
    );
    assert_eq!(Client::Ping { echo: 1 }.encode().unwrap(), [4, 1, 0, 0, 0]);
    assert_eq!(Client::ListRooms.encode().unwrap(), [0x10]);
    assert_eq!(
        Client::React {
            kind: 3,
            target: 0x0201
        }
        .encode()
        .unwrap(),
        [0x20, 3, 0x01, 0x02]
    );
    assert_eq!(
        Server::Reaction {
            slot: 0x0201,
            kind: 3,
            target: 0xFFFF
        }
        .encode()
        .unwrap(),
        [0xA0, 0x01, 0x02, 3, 0xFF, 0xFF]
    );
    assert_eq!(
        Server::Reject(Reject {
            code: 8,
            min_version: 1,
            max_version: 1,
            retry_after: 5
        })
        .encode()
        .unwrap(),
        [0x82, 8, 1, 0, 1, 0, 5, 0]
    );
}

#[test]
fn every_truncation_is_handled() {
    // The last bytes of a message are sometimes optional (a kit's later
    // fields), so a shorter message may still be a message; what matters is
    // that none panics, and that an empty one is an error.
    for m in all_client() {
        let b = m.encode().unwrap();
        for n in 0..b.len() {
            let _ = Client::decode(&b[..n]);
        }
    }
    for m in all_server() {
        let b = m.encode().unwrap();
        for n in 0..b.len() {
            let _ = Server::decode(&b[..n]);
        }
    }
    assert_eq!(Client::decode(&[]), Err(DecodeError::Truncated));
    assert_eq!(Server::decode(&[]), Err(DecodeError::Truncated));
    // Cut inside a field: certainly an error.
    let b = Client::State(state()).encode().unwrap();
    assert_eq!(Client::decode(&b[..14]), Err(DecodeError::Truncated));
    let b = Server::Snapshot {
        riders_in_room: 1,
        riders: vec![snap_entry(1)],
    }
    .encode()
    .unwrap();
    assert_eq!(
        Server::decode(&b[..b.len() - 1]),
        Err(DecodeError::Truncated)
    );
}

#[test]
fn extra_trailing_bytes_are_accepted() {
    for m in all_client() {
        let mut b = m.encode().unwrap();
        b.extend_from_slice(&[0xAA, 0xBB, 0xCC]);
        assert_eq!(Client::decode(&b).unwrap(), m);
    }
    for m in all_server() {
        let mut b = m.encode().unwrap();
        b.extend_from_slice(&[0xAA, 0xBB, 0xCC]);
        assert_eq!(Server::decode(&b).unwrap(), m);
    }
}

#[test]
fn client_messages_over_the_limit_are_refused() {
    let mut b = Client::State(state()).encode().unwrap();
    b.resize(MAX_CLIENT_MSG + 1, 0);
    assert_eq!(Client::decode(&b), Err(DecodeError::MessageTooLong));
    b.truncate(MAX_CLIENT_MSG);
    assert!(Client::decode(&b).is_ok());
    // Event messages (reserved) may be 1,024.
    let mut e = vec![ty::CREATE_EVENT];
    e.resize(MAX_EVENT_MSG, 0);
    assert_eq!(Client::decode(&e), Ok(Client::Unknown(ty::CREATE_EVENT)));
    e.push(0);
    assert_eq!(Client::decode(&e), Err(DecodeError::MessageTooLong));
    assert_eq!(client_limit(ty::STATE), 128);
    assert_eq!(client_limit(ty::EDIT_EVENT), 1024);
}

#[test]
fn bad_values_are_refused() {
    assert_eq!(
        Client::decode(b"\x01XXXX\x01\0\0\0\0\0\0\0\0\0\0\0\0"),
        Err(DecodeError::BadMagic)
    );
    // A key with a character outside [A-Za-z0-9-].
    assert!(Client::decode(&[ty::JOIN, 0, 1, b'!', 0]).is_err());
    assert!(Client::Join(Join {
        room_kind: 0,
        key: "has space".into(),
        place: Place::None
    })
    .encode()
    .is_err());
    assert!(Client::LookupRoom {
        code: "x".repeat(17)
    }
    .encode()
    .is_err());
    // A name over 72 bytes can't be written or read.
    assert!(Client::Hello(Hello::new(1, &"x".repeat(73), None))
        .encode()
        .is_err());
    // A kit block too short for its colours.
    assert!(Client::decode(&[ty::SET_KIT, 5, 1, 2, 3, 4, 5]).is_err());
    // Snapshot entries smaller than the 17 bytes v1 needs.
    assert!(Server::decode(&[ty::SNAPSHOT, 0, 0, 10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());
}

#[test]
fn text_is_utf8() {
    let h = Client::Hello(Hello::new(1, "Zoë 山田", None));
    assert_eq!(Client::decode(&h.encode().unwrap()).unwrap(), h);
    let mut b = h.encode().unwrap();
    let at = b.iter().position(|x| *x == 0xC3).unwrap();
    b[at] = 0xFF;
    assert!(matches!(Client::decode(&b), Err(DecodeError::BadUtf8(_))));
}

#[test]
fn types_and_bits_are_where_the_plan_puts_them() {
    assert_eq!(
        [
            ty::HELLO,
            ty::JOIN,
            ty::STATE,
            ty::PING,
            ty::LEAVE,
            ty::SET_KIT
        ],
        [1, 2, 3, 4, 5, 6]
    );
    assert_eq!([ty::LIST_ROOMS, ty::LOOKUP_ROOM], [0x10, 0x11]);
    assert_eq!(
        [
            ty::WELCOME,
            ty::REJECT,
            ty::JOINED,
            ty::RIDER_JOINED,
            ty::RIDER_LEFT,
            ty::SNAPSHOT,
            ty::PONG,
            ty::KIT_CHANGED
        ],
        [0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88]
    );
    assert_eq!(
        [ty::ROOM_COUNTS, ty::ROOM_INFO, ty::REACTION],
        [0x90, 0x91, 0xA0]
    );
    assert_eq!(
        [
            ty::REACT,
            ty::LIST_EVENTS,
            ty::CREATE_EVENT,
            ty::EDIT_EVENT,
            ty::CANCEL_EVENT
        ],
        [0x20, 0x30, 0x31, 0x32, 0x33]
    );
    assert_eq!(
        [
            ty::EVENT_LIST,
            ty::EVENT_SAVED,
            ty::EVENT_ERROR,
            ty::EVENT_CHANGED
        ],
        [0xB0, 0xB1, 0xB2, 0xB3]
    );
    assert_eq!((*ty::RACING.start(), *ty::RACING.end()), (0x40, 0x4F));
    assert_eq!(*ty::ACCOUNTS.start(), 0x50);
    assert_eq!(*ty::SOCIAL_GRAPH.start(), 0x60);
    assert_eq!(*ty::WORLD.start(), 0x70);
    assert_eq!(*ty::RACING_REPLIES.start(), 0xC0);
    assert_eq!(*ty::ACCOUNTS_REPLIES.start(), 0xD0);
    assert_eq!(*ty::SOCIAL_GRAPH_REPLIES.start(), 0xE0);
    assert_eq!(*ty::WORLD_REPLIES.start(), 0xF0);
    assert_eq!(feature::OPEN_ROAD, 1);
    assert_eq!(feature::KIT, 1 << 6);
    assert_eq!(feature::TWO_WAY, 1 << 7);
    assert_eq!(feature::CHAT, 1 << 11);
    assert_eq!(feature::V0_1_0, 0b1100_0111);
    assert_eq!(feature::REACTIONS, 1 << 3);
    assert_eq!(feature::V0_2_0, 0b1100_1111);
    assert_eq!(
        [reaction::WAVE, reaction::SEE_YOU, reaction::LAST],
        [1, 8, 8]
    );
    assert!(!reaction::known(0) && reaction::known(8) && !reaction::known(9));
    assert_eq!(reject::WRONG_ROUTE, 8);
    assert_eq!(&MAGIC, b"PMGR");
    assert_eq!(VERSION, 1);
}
