//! Sizes pinned to encoded fixtures: if one changes, the protocol changed.
mod common;
use common::*;
use relay_wire::*;

fn len(m: &Client) -> usize {
    m.encode().unwrap().len()
}
fn slen(m: &Server) -> usize {
    m.encode().unwrap().len()
}

#[test]
fn react_is_4_bytes_and_reaction_is_6() {
    assert_eq!(len(&Client::React { kind: 1, target: 2 }), 4);
    assert_eq!(
        slen(&Server::Reaction {
            slot: 1,
            kind: 2,
            target: 3
        }),
        6
    );
}

#[test]
fn state_is_15_bytes() {
    assert_eq!(len(&Client::State(state())), 15);
    assert_eq!(len(&Client::State(State::default())), 15);
}

#[test]
fn snapshot_entry_is_17_bytes_and_says_so() {
    assert_eq!(SNAPSHOT_ENTRY_SIZE, 17);
    let snap = |n: u16| Server::Snapshot {
        riders_in_room: n,
        riders: (0..n).map(snap_entry).collect(),
    };
    assert_eq!(slen(&snap(0)), 5);
    assert_eq!(slen(&snap(1)), 5 + 17);
    assert_eq!(slen(&snap(2)), 5 + 34);
    // type, riders_in_room u16, entry_size, count.
    let b = snap(1).encode().unwrap();
    assert_eq!((b[3], b[4]), (17, 1));
    // The 50 nearest riders: 855 bytes, as the bandwidth sums say.
    assert_eq!(slen(&snap(50)), 5 + 50 * 17);
}

#[test]
fn the_longest_roster_entry_is_107_bytes() {
    // A name of 24 three-byte letters is the longest: 72 bytes.
    let name = "ก".repeat(24);
    assert_eq!(check_name(&name), Ok(()));
    let joined = |entries: Vec<RosterEntry>| {
        slen(&Server::Joined(Roster {
            your_slot: 1,
            riders_in_room: 1,
            place: Place::None,
            riders: entries,
            room_key: String::new(),
        }))
    };
    let base = joined(vec![]);
    assert_eq!(joined(vec![entry(1, &name)]) - base, 107);
    assert_eq!(joined(vec![entry(1, &name), entry(2, &name)]) - base, 214);
    // RiderJoined is the type byte and the same entry.
    assert_eq!(slen(&Server::RiderJoined(entry(1, &name))), 1 + 107);
    // Without a kit: the full kit's 30 bytes less.
    let bare = RosterEntry {
        kit: None,
        ..entry(1, &name)
    };
    assert_eq!(slen(&Server::RiderJoined(bare)), 1 + 107 - 30);
    // A full room of 100 at the longest is about 10.7 kB, sent once.
    let full: Vec<_> = (0..100).map(|i| entry(i, &name)).collect();
    assert_eq!(joined(full) - base, 10_700);
}

#[test]
fn hello_fits_the_client_limit_with_8_to_spare() {
    let name = "ก".repeat(24);
    let longest = Client::Hello(Hello::new(u64::MAX, &name, Some(kit())));
    assert_eq!(len(&longest), 120);
    assert_eq!(MAX_CLIENT_MSG - len(&longest), 8);
    assert_eq!(len(&Client::Hello(Hello::new(1, "Al", None))), 20);
}

#[test]
fn join_and_other_messages_stay_small() {
    // The longest built-in id (32 bytes) in a private join.
    let place = |id: usize| {
        Place::Route(RoutePlace {
            fingerprint: 1,
            span_cm: 1,
            is_loop: true,
            route_ref: Some(RouteRef::BuiltIn {
                id: "x".repeat(id),
                reversed: true,
            }),
        })
    };
    let join = |id| {
        Client::Join(Join {
            room_kind: room::PRIVATE,
            key: "k7m4px".into(),
            place: place(id),
        })
    };
    assert_eq!(len(&join(ROUTE_ID_MAX)), 60);
    // With a 16-character key (an event id): 70.
    let long_key = Client::Join(Join {
        room_kind: room::EVENT,
        key: "a".repeat(KEY_MAX),
        place: place(ROUTE_ID_MAX),
    });
    assert_eq!(len(&long_key), 70);
    assert!(join(ROUTE_ID_MAX + 1).encode().is_err());
    assert_eq!(len(&Client::SetKit(Some(kit()))), 1 + 31);
    // 64 open-road rooms: about a kilobyte.
    let counts = Server::RoomCounts {
        open: (0..64)
            .map(|i| RoomCount {
                fingerprint: i,
                span_cm: 1,
                is_loop: true,
                riders: 1,
            })
            .collect(),
        events: vec![],
    };
    assert_eq!(ROOM_COUNT_ENTRY_SIZE, 15);
    assert_eq!(slen(&counts), 1 + 1 + 1 + 64 * 15 + 1);
}

#[test]
fn the_kit_block_is_31_bytes() {
    assert_eq!(
        len(&Client::SetKit(Some(kit()))) - len(&Client::SetKit(None)),
        30
    );
}

#[test]
fn every_client_message_fits_the_limit() {
    for m in all_client() {
        assert!(len(&m) <= MAX_CLIENT_MSG, "{m:?}");
    }
}

#[test]
fn event_room_entries_carry_their_length() {
    let one = |id: &str| Server::RoomCounts {
        open: vec![],
        events: vec![(id.into(), 3)],
    };
    // type, entry_size, 0 open, 1 event, entry_len, id length, id, riders.
    let b = one("ev123456").encode().unwrap();
    assert_eq!(b.len(), 4 + 1 + 1 + 8 + 2);
    assert_eq!(b[4], 1 + 8 + 2);
}

#[test]
fn joined_ends_with_the_room_code() {
    let name = "ก".repeat(24);
    let joined = |key: &str, n: u16| {
        slen(&Server::Joined(Roster {
            your_slot: 1,
            riders_in_room: 1,
            place: Place::None,
            riders: (0..n).map(|i| entry(i, &name)).collect(),
            room_key: key.into(),
        }))
    };
    // An open road ends with an empty key: one length byte.
    // A private room adds the 6-character code.
    assert_eq!(joined("k7m4px", 0) - joined("", 0), 6);
    // The most a Joined is today: a full private room of 100 at the longest
    // names, with no place: 1 type + 2 slot + 2 riders + 1 place length +
    // 1 count, 10,600 of roster, 1 + 6 for the code.
    assert_eq!(joined("k7m4px", 100), 1 + 2 + 2 + 1 + 1 + 10_700 + 1 + 6);
}
