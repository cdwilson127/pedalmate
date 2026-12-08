//! The relay, run in-process on a random port and driven by real WebSocket
//! clients speaking `relay-wire`.

use futures_util::{SinkExt, StreamExt};
use relay::{Config, Relay};
use relay_wire::{
    feature, flag, format_code, parse_code, reaction, reject, room, Client, Hello, Join, Kit,
    Place, RoomInfo, RoutePlace, RouteRef, Server, State,
};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const LOCAL: [u8; 4] = [127, 0, 0, 1];

fn base() -> Config {
    Config {
        listen: SocketAddr::from((LOCAL, 0)),
        trusted_proxies: vec![LOCAL.into()],
        operator: "test relay".into(),
        ..Config::default()
    }
}

async fn start(cfg: Config) -> SocketAddr {
    let r = Relay::bind(cfg).await.unwrap();
    let addr = r.local_addr();
    tokio::spawn(r.run());
    addr
}

struct Rider {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// Every raw frame received, for the privacy checks.
    raw: Vec<Vec<u8>>,
}

impl Rider {
    /// Connects as a rider whose address (through the proxy) is `ip`.
    async fn connect(addr: SocketAddr, ip: &str) -> Rider {
        let mut req = format!("ws://{addr}/v1").into_client_request().unwrap();
        req.headers_mut()
            .insert("x-forwarded-for", ip.parse().unwrap());
        let (ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        Rider {
            ws,
            raw: Vec::new(),
        }
    }

    async fn send(&mut self, c: &Client) {
        let b = c.encode().unwrap();
        self.ws.send(Message::Binary(b.into())).await.unwrap();
    }

    async fn next(&mut self, secs: u64) -> Option<Server> {
        loop {
            match tokio::time::timeout(Duration::from_secs(secs), self.ws.next()).await {
                Ok(Some(Ok(Message::Binary(b)))) => {
                    self.raw.push(b.to_vec());
                    return Some(Server::decode(&b).unwrap());
                }
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return None,
                Ok(Some(Ok(_))) => continue,
                Err(_) => return None,
            }
        }
    }

    /// The next message that satisfies `f`, skipping the rest.
    async fn until(&mut self, mut f: impl FnMut(&Server) -> bool) -> Server {
        for _ in 0..200 {
            match self.next(6).await {
                Some(s) if f(&s) => return s,
                Some(_) => continue,
                None => panic!("no message arrived (or the connection closed)"),
            }
        }
        panic!("the message never came");
    }

    async fn hello(&mut self, id: u64, name: &str) -> Server {
        self.send(&Client::Hello(Hello::new(id, name, Some(kit()))))
            .await;
        self.next(5).await.expect("a reply to Hello")
    }

    /// Hello, expecting Welcome.
    async fn welcome(&mut self, id: u64, name: &str) {
        match self.hello(id, name).await {
            Server::Welcome(_) => {}
            other => panic!("wanted Welcome, got {other:?}"),
        }
    }

    async fn join(&mut self, j: Join) -> Server {
        self.send(&Client::Join(j)).await;
        self.until(|s| matches!(s, Server::Joined(_) | Server::Reject(_)))
            .await
    }

    async fn state(&mut self, seq: u16, off: u32) {
        self.send(&Client::State(st(seq, off))).await;
    }

    /// Every Reaction that arrives in the next `ms` milliseconds.
    async fn reactions_within(&mut self, ms: u64) -> Vec<(u16, u8, u16)> {
        self.reactions_until(ms, usize::MAX).await
    }

    /// The Reactions that arrive in the next `ms` milliseconds, returning as
    /// soon as `want` have.
    async fn reactions_until(&mut self, ms: u64, want: usize) -> Vec<(u16, u8, u16)> {
        let end = tokio::time::Instant::now() + Duration::from_millis(ms);
        let mut got = Vec::new();
        loop {
            if got.len() >= want {
                return got;
            }
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return got;
            }
            match tokio::time::timeout(left, self.ws.next()).await {
                Ok(Some(Ok(Message::Binary(b)))) => {
                    if let Server::Reaction { slot, kind, target } = Server::decode(&b).unwrap() {
                        got.push((slot, kind, target));
                    }
                }
                Ok(Some(Ok(_))) => {}
                _ => return got,
            }
        }
    }

    async fn is_closed(&mut self) -> bool {
        self.next(2).await.is_none()
    }
}

fn kit() -> Kit {
    Kit {
        jersey: [200, 30, 30],
        bike: 1,
        ..Kit::default()
    }
}

fn st(seq: u16, off: u32) -> State {
    State {
        seq,
        offset_cm: off,
        speed_cms: 800,
        power_w: 200,
        ..State::default()
    }
}

fn place(fp: u64) -> RoutePlace {
    RoutePlace {
        fingerprint: fp,
        span_cm: 2_000_000,
        is_loop: true,
        route_ref: Some(RouteRef::BuiltIn {
            id: "valley-loop".into(),
            reversed: false,
        }),
    }
}

fn open(fp: u64) -> Join {
    Join {
        room_kind: room::OPEN_ROAD,
        key: String::new(),
        place: Place::Route(place(fp)),
    }
}

/// Make a new private room: no key, a place. The server issues the code.
fn create(p: RoutePlace) -> Join {
    Join {
        room_kind: room::PRIVATE,
        key: String::new(),
        place: Place::Route(p),
    }
}

/// Join an existing private room by its code.
fn private(code: &str, p: Option<RoutePlace>) -> Join {
    Join {
        room_kind: room::PRIVATE,
        key: code.into(),
        place: p.map_or(Place::None, Place::Route),
    }
}

fn joined(s: Server) -> relay_wire::Roster {
    match s {
        Server::Joined(r) => r,
        other => panic!("wanted Joined, got {other:?}"),
    }
}

fn rejected(s: Server) -> u8 {
    match s {
        Server::Reject(r) => r.code,
        other => panic!("wanted Reject, got {other:?}"),
    }
}

#[tokio::test]
async fn welcome_offers_the_features_with_reactions() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.0.0.1").await;
    let Server::Welcome(w) = a.hello(1, "Ann").await else {
        panic!("no Welcome")
    };
    assert_eq!(w.version, 1);
    assert_eq!(w.state_hz, 2);
    assert_eq!(w.max_room, 100);
    assert_eq!(w.operator, "test relay");
    assert_eq!(w.features, 0b1100_1111); // bits 0, 1, 2, 3, 6, 7
    assert_eq!(w.features, feature::V0_2_0);
}

#[tokio::test]
async fn riders_on_an_open_road_see_each_other_nearest_first() {
    let addr = start(base()).await;
    let mut riders = Vec::new();
    for (i, name) in ["Ann", "Bob", "Cy", "Di"].iter().enumerate() {
        let mut r = Rider::connect(addr, &format!("10.0.1.{i}")).await;
        r.welcome(100 + i as u64, name).await;
        let roster = joined(r.join(open(7)).await);
        // Everyone already there is in the roster, with names and kit.
        assert_eq!(roster.riders.len(), i);
        assert_eq!(roster.riders_in_room as usize, i + 1);
        assert!(roster.riders.iter().all(|e| e.kit.is_some()));
        riders.push(r);
    }
    // Ann sees each newcomer arrive.
    let first = riders[0]
        .until(|s| matches!(s, Server::RiderJoined(e) if e.name == "Bob"))
        .await;
    assert!(matches!(first, Server::RiderJoined(_)));
    // Positions along a loop of 20 km: Ann at 1 km, Bob 1.2, Cy 19.9 km (just
    // behind the start, 1.1 km from Ann the other way), Di 10 km.
    let at = [100_000, 120_000, 1_990_000, 1_000_000];
    for (i, r) in riders.iter_mut().enumerate() {
        r.state(1, at[i]).await;
    }
    let snap = riders[0]
        .until(|s| matches!(s, Server::Snapshot { riders, .. } if riders.len() == 3))
        .await;
    let Server::Snapshot {
        riders_in_room,
        riders: seen,
    } = snap
    else {
        unreachable!()
    };
    assert_eq!(riders_in_room, 4);
    // Ann's neighbours, nearest first: Bob 200 m, Cy 1.1 km (wrapping the
    // loop), Di 9 km.
    let order: Vec<u32> = seen.iter().map(|e| e.offset_cm).collect();
    assert_eq!(order, vec![120_000, 1_990_000, 1_000_000]);
    assert!(seen.iter().all(|e| e.age_ms < 3000 && e.power_w == 200));
}

#[tokio::test]
async fn snapshots_hold_the_fifty_nearest() {
    let addr = start(base()).await;
    let mut riders = Vec::new();
    for i in 0..60u32 {
        let mut r = Rider::connect(addr, &format!("10.1.0.{i}")).await;
        r.welcome(i as u64 + 1, &format!("R{i}")).await;
        joined(r.join(open(8)).await);
        // Rider i sits at i * 100 m on a 20 km loop.
        r.state(1, i * 10_000).await;
        riders.push(r);
    }
    let snap = riders[0]
        .until(|s| matches!(s, Server::Snapshot { riders, .. } if riders.len() == 50))
        .await;
    let Server::Snapshot {
        riders_in_room,
        riders: seen,
    } = snap
    else {
        unreachable!()
    };
    assert_eq!(riders_in_room, 60);
    let dist = |o: u32| o.min(2_000_000 - o);
    let ds: Vec<u32> = seen.iter().map(|e| dist(e.offset_cm)).collect();
    assert!(ds.windows(2).all(|w| w[0] <= w[1]), "nearest first: {ds:?}");
    assert!(ds[49] <= dist(590_000), "{ds:?}");
}

#[tokio::test]
async fn open_road_shards_at_100_and_fills_the_lowest_first() {
    let addr = start(base()).await;
    let mut riders = Vec::new();
    for i in 0..101u32 {
        let mut r = Rider::connect(addr, &format!("10.2.{}.{}", i / 200, i % 200)).await;
        r.welcome(i as u64 + 1, &format!("R{i}")).await;
        let roster = joined(r.join(open(9)).await);
        // The 101st rider starts a second shard on their own.
        assert_eq!(
            roster.riders.len(),
            if i < 100 { i as usize } else { 0 },
            "rider {i}"
        );
        riders.push(r);
    }
    // Someone in shard 0 leaves: the next newcomer fills that gap, not shard 1.
    riders[5].send(&Client::Leave { reason: 0 }).await;
    riders[0]
        .until(|s| matches!(s, Server::RiderLeft { .. }))
        .await;
    let mut late = Rider::connect(addr, "10.3.0.1").await;
    late.welcome(999, "Late").await;
    let roster = joined(late.join(open(9)).await);
    assert_eq!(roster.riders.len(), 99);
    assert_eq!(roster.riders_in_room, 100);
}

#[tokio::test]
async fn private_room_by_code_joined_in_lower_case_without_a_dash() {
    let addr = start(base()).await;
    let mut host = Rider::connect(addr, "10.4.0.1").await;
    host.welcome(1, "Host").await;
    let r = joined(host.join(create(place(21))).await);
    assert_eq!(r.riders.len(), 0);
    // The server made the code: 6 characters from the alphabet, plain form.
    let code = r.room_key.clone();
    assert_eq!(code.len(), 6);
    assert_eq!(parse_code(&code), Some(code.clone()));

    let mut friend = Rider::connect(addr, "10.4.0.2").await;
    friend.welcome(2, "Friend").await;
    // Look it up first, as the app does, then join with no place of their own.
    friend
        .send(&Client::LookupRoom { code: code.clone() })
        .await;
    let Server::RoomInfo(info) = friend.until(|s| matches!(s, Server::RoomInfo(_))).await else {
        unreachable!()
    };
    assert!(info.exists);
    assert_eq!(info.riders, 1);
    assert_eq!(info.place, Place::Route(place(21)));
    // In lower case with no dash, the way the server says it.
    let r = joined(friend.join(private(&code, None)).await);
    assert_eq!(r.room_key, code);
    assert_eq!(r.riders.len(), 1);
    assert_eq!(r.riders[0].name, "Host");
    // The room's road travels with the room.
    assert_eq!(r.place, Place::Route(place(21)));
    host.until(|s| matches!(s, Server::RiderJoined(e) if e.name == "Friend"))
        .await;
    // Shown as K7M-4PX and typed back in capitals with the dash, it is the same room.
    let shown = format_code(&code).unwrap();
    let mut third = Rider::connect(addr, "10.4.0.3").await;
    third.welcome(3, "Third").await;
    assert_eq!(
        joined(third.join(private(&shown, None)).await).riders.len(),
        2
    );
    // An open road has no code.
    let mut road = Rider::connect(addr, "10.4.0.4").await;
    road.welcome(4, "Road").await;
    assert_eq!(joined(road.join(open(99)).await).room_key, "");
}

#[tokio::test]
async fn the_server_issues_distinct_codes_and_a_key_never_creates_a_room() {
    let addr = start(base()).await;
    let mut codes = std::collections::HashSet::new();
    let mut hosts = Vec::new();
    for i in 0..6u64 {
        let mut h = Rider::connect(addr, &format!("10.4.1.{i}")).await;
        h.welcome(i + 1, "Host").await;
        let code = joined(h.join(create(place(i))).await).room_key;
        assert!(codes.insert(code), "a live code was issued twice");
        hosts.push(h);
    }
    // A key, with or without a place, joins what exists and never creates:
    // a code nobody has is "no ride with that code" either way.
    let mut r = Rider::connect(addr, "10.4.2.1").await;
    r.welcome(50, "Rider").await;
    let unused = ["k7m4px", "q2w3er", "zzzzzz"]
        .into_iter()
        .find(|c| !codes.contains(*c))
        .unwrap();
    assert_eq!(
        rejected(r.join(private(unused, Some(place(1)))).await),
        reject::NO_SUCH_ROOM
    );
    assert_eq!(
        rejected(r.join(private(unused, None)).await),
        reject::NO_SUCH_ROOM
    );
    r.send(&Client::LookupRoom {
        code: unused.into(),
    })
    .await;
    let Server::RoomInfo(info) = r.until(|s| matches!(s, Server::RoomInfo(_))).await else {
        unreachable!()
    };
    assert!(
        !info.exists,
        "a Join with a key must not have made the room"
    );
    // No key and no place: nothing to join.
    assert_eq!(
        rejected(r.join(private("", None)).await),
        reject::BAD_MESSAGE
    );
}

#[tokio::test]
async fn an_ended_room_and_a_code_that_never_was_get_the_same_plain_answer() {
    let addr = start(base()).await;
    let mut host = Rider::connect(addr, "10.5.0.1").await;
    host.welcome(1, "Host").await;
    let ended = joined(host.join(create(place(22))).await).room_key;
    host.send(&Client::Leave { reason: 0 }).await;
    // Wait until the leave has been handled: the lookup says so.
    let mut asker = Rider::connect(addr, "10.5.0.2").await;
    asker.welcome(2, "Asker").await;
    let mut answers = Vec::new();
    for code in [ended.as_str(), "q2w-3er", "bad"] {
        asker.send(&Client::LookupRoom { code: code.into() }).await;
        let Server::RoomInfo(i) = asker.until(|s| matches!(s, Server::RoomInfo(_))).await else {
            unreachable!()
        };
        answers.push(i);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let none = RoomInfo {
        exists: false,
        place: Place::None,
        riders: 0,
    };
    assert_eq!(answers[1], none);
    assert_eq!(answers[2], none);
    // The first lookup may race the leave; ask again once it has landed.
    asker
        .send(&Client::LookupRoom {
            code: ended.clone(),
        })
        .await;
    let Server::RoomInfo(i) = asker.until(|s| matches!(s, Server::RoomInfo(_))).await else {
        unreachable!()
    };
    assert_eq!(i, none);
    // And joining a dead code says "no such room", with a road or without:
    // a key never makes a room.
    assert_eq!(
        rejected(asker.join(private(&ended, None)).await),
        reject::NO_SUCH_ROOM
    );
    assert_eq!(
        rejected(asker.join(private(&ended, Some(place(22)))).await),
        reject::NO_SUCH_ROOM
    );
}

#[tokio::test]
async fn private_rooms_never_appear_in_room_counts() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.6.0.1").await;
    a.welcome(1, "A").await;
    joined(a.join(open(30)).await);
    let mut b = Rider::connect(addr, "10.6.0.2").await;
    b.welcome(2, "B").await;
    joined(b.join(create(place(31))).await);
    let mut c = Rider::connect(addr, "10.6.0.3").await;
    c.welcome(3, "C").await;
    c.send(&Client::ListRooms).await;
    let Server::RoomCounts { open, events } =
        c.until(|s| matches!(s, Server::RoomCounts { .. })).await
    else {
        unreachable!()
    };
    assert!(events.is_empty());
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].fingerprint, 30);
    assert_eq!(open[0].riders, 1);
    assert_eq!(open[0].span_cm, 2_000_000);
    assert!(open[0].is_loop);
}

#[tokio::test]
async fn lookups_are_limited_per_address_and_server_wide() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.7.0.1").await;
    a.welcome(1, "A").await;
    for i in 0..5 {
        a.send(&Client::LookupRoom {
            code: "k7m4px".into(),
        })
        .await;
        let s = a
            .until(|s| matches!(s, Server::RoomInfo(_) | Server::Reject(_)))
            .await;
        assert!(matches!(s, Server::RoomInfo(_)), "lookup {i}");
    }
    a.send(&Client::LookupRoom {
        code: "k7m4px".into(),
    })
    .await;
    let Server::Reject(r) = a
        .until(|s| matches!(s, Server::RoomInfo(_) | Server::Reject(_)))
        .await
    else {
        panic!("the sixth lookup in a minute should be refused")
    };
    assert_eq!(r.code, reject::RATE_LIMITED);
    assert!(r.retry_after > 0 && r.retry_after <= 60);
    // Another address is not held back by it.
    let mut b = Rider::connect(addr, "10.7.0.2").await;
    b.welcome(2, "B").await;
    b.send(&Client::LookupRoom {
        code: "k7m4px".into(),
    })
    .await;
    assert!(matches!(b.until(|_| true).await, Server::RoomInfo(_)));

    // Server-wide: a low limit, many addresses.
    let addr = start(Config {
        lookups_per_min_total: 3,
        ..base()
    })
    .await;
    let mut codes = Vec::new();
    for i in 0..5 {
        let mut r = Rider::connect(addr, &format!("10.8.0.{i}")).await;
        r.welcome(i + 1, "R").await;
        r.send(&Client::LookupRoom {
            code: "k7m4px".into(),
        })
        .await;
        codes.push(match r.until(|_| true).await {
            Server::RoomInfo(_) => 0,
            Server::Reject(x) => x.code,
            _ => 99,
        });
    }
    assert_eq!(
        codes,
        vec![0, 0, 0, reject::RATE_LIMITED, reject::RATE_LIMITED]
    );
}

#[tokio::test]
async fn the_wrong_road_for_a_private_room_gets_reject_8_and_room_info() {
    let addr = start(base()).await;
    let mut host = Rider::connect(addr, "10.9.0.1").await;
    host.welcome(1, "Host").await;
    let code = joined(host.join(create(place(41))).await).room_key;
    let mut other = Rider::connect(addr, "10.9.0.2").await;
    other.welcome(2, "Other").await;
    assert_eq!(
        rejected(other.join(private(&code, Some(place(42)))).await),
        reject::WRONG_ROUTE
    );
    let Server::RoomInfo(i) = other.until(|s| matches!(s, Server::RoomInfo(_))).await else {
        unreachable!()
    };
    assert!(i.exists);
    assert_eq!(i.place, Place::Route(place(41)));
    assert_eq!(i.riders, 1);
    // They are still connected and can go on to the right road.
    joined(other.join(private(&code, Some(place(41)))).await);
}

#[tokio::test]
async fn a_full_private_room_says_room_full_and_never_shards() {
    let addr = start(Config {
        max_room: 2,
        ..base()
    })
    .await;
    let mut riders = Vec::new();
    let mut code = String::new();
    for i in 0..2 {
        let mut r = Rider::connect(addr, &format!("10.10.0.{i}")).await;
        r.welcome(i + 1, "R").await;
        if i == 0 {
            code = joined(r.join(create(place(50))).await).room_key;
        } else {
            joined(r.join(private(&code, None)).await);
        }
        riders.push(r);
    }
    let mut third = Rider::connect(addr, "10.10.0.9").await;
    third.welcome(9, "Third").await;
    assert_eq!(
        rejected(third.join(private(&code, Some(place(50)))).await),
        reject::ROOM_FULL
    );
}

#[tokio::test]
async fn a_rider_who_reconnects_gets_the_same_slot_and_nobody_is_told() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.11.0.1").await;
    a.welcome(0xA, "Ann").await;
    let my = joined(a.join(open(60)).await).your_slot;
    let mut b = Rider::connect(addr, "10.11.0.2").await;
    b.welcome(0xB, "Bob").await;
    joined(b.join(open(60)).await);
    b.until(|s| matches!(s, Server::Snapshot { .. })).await;
    // Ann's connection dies with no goodbye.
    drop(a);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut a2 = Rider::connect(addr, "10.11.0.1").await;
    a2.welcome(0xA, "Ann").await;
    let again = joined(a2.join(open(60)).await);
    assert_eq!(again.your_slot, my);
    assert_eq!(again.riders.len(), 1);
    // Bob heard nothing about Ann leaving or arriving.
    let mut heard = Vec::new();
    while let Some(s) = b.next(1).await {
        heard.push(s);
    }
    assert!(
        heard.iter().all(|s| matches!(s, Server::Snapshot { .. })),
        "{heard:?}"
    );
}

#[tokio::test]
async fn a_held_slot_runs_out_and_a_goodbye_frees_it_at_once() {
    let addr = start(Config {
        slot_hold: Duration::from_millis(700),
        ..base()
    })
    .await;
    let mut a = Rider::connect(addr, "10.12.0.1").await;
    a.welcome(1, "Ann").await;
    let ann = joined(a.join(open(61)).await).your_slot;
    let mut b = Rider::connect(addr, "10.12.0.2").await;
    b.welcome(2, "Bob").await;
    joined(b.join(open(61)).await);
    drop(a);
    let left = b.until(|s| matches!(s, Server::RiderLeft { .. })).await;
    assert_eq!(
        left,
        Server::RiderLeft {
            slot: ann,
            reason: relay_wire::leave::TIMED_OUT
        }
    );
    // A clean Leave is immediate.
    let mut c = Rider::connect(addr, "10.12.0.3").await;
    c.welcome(3, "Cy").await;
    let cy = joined(c.join(open(61)).await).your_slot;
    c.send(&Client::Leave { reason: 0 }).await;
    let left = b
        .until(|s| matches!(s, Server::RiderLeft { slot, .. } if *slot == cy))
        .await;
    assert_eq!(
        left,
        Server::RiderLeft {
            slot: cy,
            reason: relay_wire::leave::LEFT
        }
    );
}

#[tokio::test]
async fn the_forwarded_address_counts_only_from_the_trusted_proxy() {
    // Trusted: distinct forwarded addresses are distinct riders ...
    let addr = start(base()).await;
    let mut ok = Vec::new();
    for i in 0..9 {
        let mut r = Rider::connect(addr, &format!("10.13.0.{i}")).await;
        r.welcome(i + 1, "R").await;
        ok.push(r);
    }
    // ... and the same forwarded address nine times is one rider.
    let mut codes = Vec::new();
    let mut held = Vec::new();
    for i in 0..9 {
        let mut r = Rider::connect(addr, "10.13.1.1").await;
        let first = r.hello(i + 1, "R").await;
        codes.push(match first {
            Server::Welcome(_) => 0,
            Server::Reject(x) => x.code,
            _ => 99,
        });
        held.push(r);
    }
    assert_eq!(&codes[..8], &[0; 8]);
    assert_eq!(codes[8], reject::RATE_LIMITED);

    // Not trusted: the header is ignored and everyone is 127.0.0.1.
    let addr = start(Config {
        trusted_proxies: vec![],
        ..base()
    })
    .await;
    let mut codes = Vec::new();
    let mut held = Vec::new();
    for i in 0..9 {
        let mut r = Rider::connect(addr, &format!("10.13.2.{i}")).await;
        codes.push(match r.hello(i + 1, "R").await {
            Server::Welcome(_) => 0,
            Server::Reject(x) => x.code,
            _ => 99,
        });
        held.push(r);
    }
    assert_eq!(&codes[..8], &[0; 8]);
    assert_eq!(codes[8], reject::RATE_LIMITED);

    // A proxy that isn't this peer: also ignored.
    let addr = start(Config {
        trusted_proxies: vec!["10.99.99.99".parse().unwrap()],
        ..base()
    })
    .await;
    let mut last = 0;
    let mut held = Vec::new();
    for i in 0..9 {
        let mut r = Rider::connect(addr, &format!("10.13.3.{i}")).await;
        if let Server::Reject(x) = r.hello(i + 1, "R").await {
            last = x.code;
        }
        held.push(r);
    }
    assert_eq!(last, reject::RATE_LIMITED);
}

#[tokio::test]
async fn an_install_id_is_never_in_anything_another_rider_receives() {
    let id: u64 = 0xDEAD_BEEF_CAFE_F00D;
    let needle = id.to_le_bytes();
    let addr = start(base()).await;
    let mut watcher = Rider::connect(addr, "10.14.0.1").await;
    watcher.welcome(1, "Watcher").await;
    joined(watcher.join(open(70)).await);
    let mut subject = Rider::connect(addr, "10.14.0.2").await;
    subject.welcome(id, "Subject").await;
    joined(subject.join(open(70)).await);
    for n in 0..4 {
        subject.state(n + 1, 1000 + n as u32 * 500).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    subject
        .send(&Client::SetKit(Some(Kit { bike: 0, ..kit() })))
        .await;
    // A late joiner's roster has the subject too.
    let mut late = Rider::connect(addr, "10.14.0.3").await;
    late.welcome(3, "Late").await;
    joined(late.join(open(70)).await);
    subject.send(&Client::Leave { reason: 0 }).await;
    watcher
        .until(|s| matches!(s, Server::RiderLeft { .. }))
        .await;
    while watcher.next(1).await.is_some() {}
    while late.next(1).await.is_some() {}
    let frames: Vec<&Vec<u8>> = watcher.raw.iter().chain(late.raw.iter()).collect();
    assert!(frames.len() > 6);
    for f in frames {
        assert!(
            !f.windows(8).any(|w| w == needle),
            "install id leaked in {f:?}"
        );
    }
    // The subject did get a RiderJoined, KitChanged and RiderLeft to find.
    assert!(watcher
        .raw
        .iter()
        .any(|f| f[0] == relay_wire::ty::KIT_CHANGED));
}

#[tokio::test]
async fn bad_messages_are_refused_and_the_reasons_are_the_p1_codes() {
    let addr = start(base()).await;

    // Wrong version.
    let mut r = Rider::connect(addr, "10.15.0.1").await;
    let mut h = Hello::new(1, "Ann", None);
    h.version = 9;
    r.send(&Client::Hello(h)).await;
    let Server::Reject(x) = r.next(3).await.unwrap() else {
        panic!()
    };
    assert_eq!(
        (x.code, x.min_version, x.max_version),
        (reject::UNSUPPORTED_VERSION, 1, 1)
    );
    assert!(r.is_closed().await);

    // A name that isn't allowed.
    let mut r = Rider::connect(addr, "10.15.0.2").await;
    assert_eq!(rejected(r.hello(1, "Bad<Name>").await), reject::BAD_NAME);

    // Rubbish before Hello, and a message before Hello.
    let mut r = Rider::connect(addr, "10.15.0.3").await;
    r.ws.send(Message::Binary(vec![0x01, 1, 2].into()))
        .await
        .unwrap();
    assert_eq!(rejected(r.next(3).await.unwrap()), reject::BAD_HELLO);
    let mut r = Rider::connect(addr, "10.15.0.4").await;
    r.send(&Client::Ping { echo: 1 }).await;
    assert_eq!(rejected(r.next(3).await.unwrap()), reject::BAD_HELLO);

    // Events, worlds and races: not supported yet.
    let mut r = Rider::connect(addr, "10.15.0.5").await;
    r.welcome(1, "Ann").await;
    for kind in [room::EVENT, room::WORLD_SHARD, room::RACE, 9] {
        let j = Join {
            room_kind: kind,
            key: "abc".into(),
            place: Place::None,
        };
        assert_eq!(
            rejected(r.join(j).await),
            reject::NOT_SUPPORTED,
            "kind {kind}"
        );
    }
    // A place of a kind this server doesn't know.
    let j = Join {
        room_kind: room::OPEN_ROAD,
        key: String::new(),
        place: Place::Unsupported(2),
    };
    assert_eq!(rejected(r.join(j).await), reject::NOT_SUPPORTED);

    // Ping is answered, in the lobby too.
    r.send(&Client::Ping { echo: 77 }).await;
    assert_eq!(
        r.until(|s| matches!(s, Server::Pong { .. })).await,
        Server::Pong { echo: 77 }
    );
}

#[tokio::test]
async fn states_are_checked_and_the_bot_flag_is_refused() {
    let addr = start(base()).await;
    let mut r = Rider::connect(addr, "10.16.0.1").await;
    r.welcome(1, "Ann").await;
    joined(r.join(open(80)).await);
    for bad in [
        State {
            power_w: 2501,
            ..st(1, 100)
        },
        State {
            speed_cms: 3001,
            ..st(1, 100)
        },
        st(1, 2_000_001),
        State {
            segment: 3,
            ..st(1, 100)
        },
    ] {
        r.send(&Client::State(bad)).await;
        assert_eq!(
            rejected(r.until(|s| matches!(s, Server::Reject(_))).await),
            reject::BAD_MESSAGE
        );
    }
    // Still connected, and a good one is fine; U-turns are allowed on open roads.
    let mut turned = st(2, 100);
    turned.set_reversed(true);
    r.send(&Client::State(turned)).await;
    let mut watcher = Rider::connect(addr, "10.16.0.2").await;
    watcher.welcome(2, "Watcher").await;
    joined(watcher.join(open(80)).await);
    let snap = watcher
        .until(|s| matches!(s, Server::Snapshot { riders, .. } if !riders.is_empty()))
        .await;
    let Server::Snapshot { riders, .. } = snap else {
        unreachable!()
    };
    assert!(riders[0].flags & flag::REVERSED != 0);

    // A client can't send the virtual-rider flag: its encoder-side message is
    // built by hand, since `relay-wire` will not make one.
    let mut raw = Client::State(st(3, 100)).encode().unwrap();
    raw[3] |= flag::VIRTUAL;
    r.ws.send(Message::Binary(raw.into())).await.unwrap();
    assert_eq!(
        rejected(r.until(|s| matches!(s, Server::Reject(_))).await),
        reject::BAD_MESSAGE
    );
    assert!(r.is_closed().await);
}

#[tokio::test]
async fn kit_changes_are_limited_to_one_in_ten_seconds() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.17.0.1").await;
    a.welcome(1, "Ann").await;
    joined(a.join(open(90)).await);
    let mut b = Rider::connect(addr, "10.17.0.2").await;
    b.welcome(2, "Bob").await;
    joined(b.join(open(90)).await);
    let new = Kit {
        jersey: [1, 2, 3],
        ..kit()
    };
    a.send(&Client::SetKit(Some(new))).await;
    let Server::KitChanged { kit: got, .. } =
        b.until(|s| matches!(s, Server::KitChanged { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(got, Some(new));
    a.send(&Client::SetKit(Some(kit()))).await;
    assert_eq!(
        rejected(a.until(|s| matches!(s, Server::Reject(_))).await),
        reject::RATE_LIMITED
    );
}

/// The "riding a workout" flag is the kit's last byte: the relay hands it on
/// untouched, in the roster a late joiner gets and in a kit change.
#[tokio::test]
async fn the_workout_flag_in_a_kit_reaches_the_others() {
    let addr = start(base()).await;
    let mut a = Rider::connect(addr, "10.18.0.1").await;
    // Ann says she is in a workout as she says hello.
    let in_workout = Kit {
        workout: true,
        ..kit()
    };
    a.send(&Client::Hello(Hello::new(1, "Test A", Some(in_workout))))
        .await;
    assert!(matches!(a.next(5).await, Some(Server::Welcome(_))));
    joined(a.join(open(91)).await);
    let mut b = Rider::connect(addr, "10.18.0.2").await;
    b.welcome(2, "Test B").await;
    let roster = joined(b.join(open(91)).await);
    let ann = roster.riders.iter().find(|r| r.name == "Test A").unwrap();
    assert!(ann.kit.unwrap().workout, "the roster lost the flag");
    // Her workout ends: she sends her kit without the flag.
    a.send(&Client::SetKit(Some(kit()))).await;
    let Server::KitChanged { kit: got, .. } =
        b.until(|s| matches!(s, Server::KitChanged { .. })).await
    else {
        unreachable!()
    };
    assert!(!got.unwrap().workout);
}

#[tokio::test]
async fn only_v1_is_served_and_health_answers_on_both_ports() {
    let addr = start(Config {
        health: Some(SocketAddr::from((LOCAL, 0))),
        ..base()
    })
    .await;
    // Wrong path: the handshake is refused.
    let req = format!("ws://{addr}/v2").into_client_request().unwrap();
    assert!(tokio_tungstenite::connect_async(req).await.is_err());
    // /health on the main port.
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    assert!(
        out.starts_with("HTTP/1.1 200") && out.contains("\nok\n"),
        "{out}"
    );
}

#[tokio::test]
async fn health_on_its_own_port() {
    let r = Relay::bind(Config {
        health: Some(SocketAddr::from((LOCAL, 0))),
        ..base()
    })
    .await
    .unwrap();
    let h = r.health_addr().unwrap();
    tokio::spawn(r.run());
    let mut s = TcpStream::connect(h).await.unwrap();
    s.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    assert!(out.contains("200 OK") && out.contains("riders 0"), "{out}");
}

#[test]
fn the_load_bot_knows_the_app_s_built_in_roads() {
    // relay-bots carries a copy of each built-in route's fingerprint, span
    // and loop flag. The app pins the fingerprints in src/route.rs: this
    // keeps the copy honest.
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/route.rs"))
        .expect("the app's route.rs");
    for (id, fp) in relay::bots::BUILT_IN_ROADS
        .iter()
        .map(|r| (r.id, r.fingerprint))
    {
        let want = format!("(\"{id}\", {fp:#018x})");
        assert!(src.contains(&want), "{want} is not pinned in src/route.rs");
    }
}

/// A joined rider with a position, ready to react or be reacted to.
async fn rider_at(addr: SocketAddr, ip: &str, id: u64, fp: u64, off: u32) -> (Rider, u16) {
    let mut r = Rider::connect(addr, ip).await;
    r.welcome(id, &format!("R{id}")).await;
    let slot = joined(r.join(open(fp)).await).your_slot;
    r.state(1, off).await;
    (r, slot)
}

#[tokio::test]
async fn reactions_reach_the_fifty_nearest_never_the_sender_or_another_room() {
    let addr = start(base()).await;
    let mut riders = Vec::new();
    let mut slots = Vec::new();
    for i in 0..60u32 {
        // Rider i sits at i * 100 m on a 20 km loop.
        let (r, slot) =
            rider_at(addr, &format!("10.30.0.{i}"), i as u64 + 1, 120, i * 10_000).await;
        riders.push(r);
        slots.push(slot);
    }
    // A rider on another road with the same offset as the sender.
    let (mut other, _) = rider_at(addr, "10.30.1.1", 500, 121, 0).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    riders[0]
        .send(&Client::React {
            kind: reaction::WAVE,
            target: reaction::EVERYONE,
        })
        .await;
    // Riders 1..=50 are the 50 nearest to rider 0.
    for (i, r) in riders.iter_mut().enumerate().skip(1).take(50) {
        let got = r.reactions_until(2000, 1).await;
        assert_eq!(
            got,
            vec![(slots[0], reaction::WAVE, reaction::EVERYONE)],
            "rider {i}"
        );
    }
    for (i, r) in riders.iter_mut().enumerate().skip(51) {
        assert!(r.reactions_within(300).await.is_empty(), "rider {i}");
    }
    assert!(
        riders[0].reactions_within(300).await.is_empty(),
        "the sender"
    );
    assert!(other.reactions_within(300).await.is_empty(), "another room");
}

#[tokio::test]
async fn a_reaction_carries_its_target_and_the_relay_does_not_route_by_it() {
    let addr = start(base()).await;
    let (mut a, sa) = rider_at(addr, "10.31.0.1", 1, 122, 0).await;
    let (mut b, sb) = rider_at(addr, "10.31.0.2", 2, 122, 10_000).await;
    let (mut c, _) = rider_at(addr, "10.31.0.3", 3, 122, 20_000).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    a.send(&Client::React {
        kind: reaction::THANKS_FOR_THE_PULL,
        target: sb,
    })
    .await;
    let want = vec![(sa, reaction::THANKS_FOR_THE_PULL, sb)];
    assert_eq!(b.reactions_within(500).await, want);
    assert_eq!(c.reactions_within(500).await, want);
}

#[tokio::test]
async fn bad_kinds_are_dropped_and_burst_3_then_one_per_3_s() {
    let addr = start(base()).await;
    let (mut a, _) = rider_at(addr, "10.32.0.1", 1, 123, 0).await;
    let (mut b, _) = rider_at(addr, "10.32.0.2", 2, 123, 10_000).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    // Kinds 0, 9 and 63 are dropped and cost nothing.
    for kind in [0, 9, 63, 255] {
        a.send(&Client::React {
            kind,
            target: reaction::EVERYONE,
        })
        .await;
    }
    for _ in 0..5 {
        a.send(&Client::React {
            kind: reaction::LETS_GO,
            target: reaction::EVERYONE,
        })
        .await;
    }
    // Three of the five get through, then the rest are dropped silently:
    // the sender is not rejected or closed.
    let got = b.reactions_within(1000).await;
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(got.iter().all(|g| g.1 == reaction::LETS_GO));
    // One more after the bucket has refilled by a token (3 s).
    tokio::time::sleep(Duration::from_millis(3000)).await;
    a.send(&Client::React {
        kind: reaction::SEE_YOU,
        target: reaction::EVERYONE,
    })
    .await;
    a.send(&Client::React {
        kind: reaction::SEE_YOU,
        target: reaction::EVERYONE,
    })
    .await;
    let got = b.reactions_within(800).await;
    assert_eq!(got.len(), 1, "{got:?}");
    // Still connected and still in the room.
    a.state(2, 1000).await;
    a.until(|s| matches!(s, Server::Snapshot { .. })).await;
}
