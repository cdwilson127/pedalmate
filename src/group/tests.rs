//! Riding with others: what the relay says becomes riders on the road, the
//! connection's words never claim riders that are not there, nothing
//! connects when group riding is off, and two apps meet through a real
//! relay (run in this process) and find each other again after a drop.

use super::net::{Event, Handle, Params, Phase, Wake};
use super::*;
use crate::route;
use relay_wire::{flag, Kit, RosterEntry, SnapshotEntry};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn frame_at(me_d: f64, lap: Option<f64>) -> Frame {
    Frame {
        me_d,
        lap,
        route_reversed: false,
        length: 12_000.0,
        side: two_way::Side::Right,
    }
}

fn frame() -> Frame {
    frame_at(1000.0, Some(12_000.0))
}

fn entry(slot: u16, offset_cm: u32) -> SnapshotEntry {
    SnapshotEntry {
        slot,
        seq: 1,
        flags: 0,
        age_ms: 100,
        segment: 0,
        offset_cm,
        speed_cms: 800,
        power_w: 200,
    }
}

fn roster(slot: u16, name: &str, jersey: [u8; 3], bike: u8) -> RosterEntry {
    RosterEntry {
        slot,
        name: name.into(),
        kit: Some(Kit {
            jersey,
            helmet: [1, 1, 1],
            gloves: [2, 2, 2],
            socks: [3, 3, 3],
            shoes: [4, 4, 4],
            bottle: [5, 5, 5],
            frame: [6, 6, 6],
            bike,
            club: 0,
            ..Kit::default()
        }),
    }
}

fn joined(in_room: u16, riders: Vec<RosterEntry>) -> Event {
    Event::Joined {
        your_slot: 0,
        in_room,
        riders,
        key: String::new(),
    }
}

/// A link that has a handle, as if connected, without a network: the events
/// are fed in by hand.
fn linked() -> (Link, Riders) {
    let mut l = Link::default();
    l.apply(
        Event::Link {
            phase: Phase::Connecting,
            note: String::new(),
        },
        &mut Riders::default(),
        frame(),
    );
    (l, Riders::default())
}

// ------------------------------------------------- messages to the store

#[test]
fn a_snapshot_puts_named_riders_with_their_kit_on_the_road() {
    let (mut l, mut r) = linked();
    l.apply(
        joined(
            3,
            vec![
                roster(0, "Me", [9, 9, 9], 1),
                roster(1, "Sam", [200, 0, 0], 1),
                roster(2, "Kit", [0, 0, 200], 0),
            ],
        ),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 3,
            riders: vec![entry(1, 101_000), entry(2, 99_500)],
        },
        &mut r,
        frame(),
    );
    let list = r.listing();
    assert_eq!(list.len(), 2);
    let sam = list.iter().find(|x| x.name == "Sam").unwrap();
    assert_eq!(sam.jersey, Some([200, 0, 0]));
    assert!((sam.d - 1010.0).abs() < 1e-9, "{}", sam.d);
    assert_eq!(sam.power, 200.0);
    let kit = list.iter().find(|x| x.name == "Kit").unwrap();
    assert!((kit.d - 995.0).abs() < 1e-9);
    // Their bikes come from their kits.
    let like = crate::world::Figure {
        key: 0,
        d: 0.0,
        back: false,
        lateral: 0.0,
        crank: 0.0,
        speed: 0.0,
        effort: 0.0,
        pedalling: true,
        jersey: eframe::egui::Color32::BLACK,
        kit: None,
        paint: None,
        bike: None,
        look: Default::default(),
        tag: None,
        tag_alpha: None,
        bubble: None,
        workout: false,
    };
    let figs = r.figures(250.0, &like, true);
    let by_key = |k: u32| {
        figs.iter()
            .find(|f| f.key == crate::world::REMOTE + k)
            .unwrap()
    };
    assert_eq!(by_key(1).bike, Some(Bike::Aero));
    assert_eq!(by_key(2).bike, Some(Bike::Classic));
    assert_eq!(by_key(1).paint, Some([6, 6, 6]));
    assert_eq!(by_key(1).kit, Some([[1; 3], [2; 3], [3; 3], [4; 3]]));
}

#[test]
fn you_are_not_drawn_twice_and_other_roads_are_left_out() {
    let (mut l, mut r) = linked();
    l.apply(joined(4, vec![]), &mut r, frame());
    let mut other_road = entry(4, 100_500);
    other_road.segment = 2;
    l.apply(
        Event::Snapshot {
            in_room: 4,
            // Slot 0 is you (the Joined above said so).
            riders: vec![entry(0, 100_000), entry(1, 100_800), other_road],
        },
        &mut r,
        frame(),
    );
    let ids: Vec<u32> = r.listing().iter().map(|x| x.id).collect();
    assert_eq!(ids, vec![1]);
}

#[test]
fn a_rider_on_the_other_side_of_the_start_line_is_beside_you_not_a_lap_away() {
    // Loop of 12 km, you are 20 m past the line on your third lap.
    let f = frame_at(24_020.0, Some(12_000.0));
    assert!((unroll(11_990.0, f.me_d, f.lap) - 23_990.0).abs() < 1e-9);
    assert!((unroll(30.0, f.me_d, f.lap) - 24_030.0).abs() < 1e-9);
    // Point to point: where they say.
    assert_eq!(unroll(500.0, 3000.0, None), 500.0);
}

#[test]
fn riders_who_leave_are_gone_and_kit_changes_show() {
    let (mut l, mut r) = linked();
    l.apply(
        joined(
            3,
            vec![
                roster(1, "Sam", [200, 0, 0], 1),
                roster(2, "Kit", [0, 0, 200], 0),
            ],
        ),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 3,
            riders: vec![entry(1, 100_100), entry(2, 100_200)],
        },
        &mut r,
        frame(),
    );
    assert_eq!(r.len(), 2);
    l.apply(
        Event::KitChanged {
            slot: 1,
            kit: roster(1, "", [10, 20, 30], 1).kit,
        },
        &mut r,
        frame(),
    );
    assert_eq!(
        r.listing().iter().find(|x| x.id == 1).unwrap().jersey,
        Some([10, 20, 30])
    );
    // Said goodbye: gone at once. Dropped: left to fade out.
    l.apply(
        Event::RiderLeft {
            slot: 1,
            reason: leave::LEFT,
        },
        &mut r,
        frame(),
    );
    l.apply(
        Event::RiderLeft {
            slot: 2,
            reason: leave::TIMED_OUT,
        },
        &mut r,
        frame(),
    );
    let ids: Vec<u32> = r.listing().iter().map(|x| x.id).collect();
    assert_eq!(ids, vec![2]);
    // A late joiner is named from RiderJoined before they are seen.
    l.apply(
        Event::RiderJoined(roster(5, "Lee", [1, 2, 3], 0)),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 2,
            riders: vec![entry(5, 100_300)],
        },
        &mut r,
        frame(),
    );
    assert!(r.listing().iter().any(|x| x.name == "Lee"));
}

/// A rider whose kit names `club`, with colours (1, 2, 3...) that are not the
/// club's.
fn clubbed(slot: u16, club: u16) -> RosterEntry {
    let mut e = roster(slot, "Cy", [10, 20, 30], 1);
    if let Some(k) = e.kit.as_mut() {
        k.club = club;
    }
    e
}

#[test]
fn a_club_this_app_knows_is_drawn_in_the_clubs_colours_and_unknown_ones_as_sent() {
    let (mut l, mut r) = linked();
    let known = relay_wire::CLUBS[2];
    l.apply(
        joined(
            4,
            vec![
                clubbed(1, known.id),
                clubbed(2, 4000),
                roster(3, "Plain", [7, 8, 9], 0),
            ],
        ),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 4,
            riders: vec![entry(1, 100_100), entry(2, 100_200), entry(3, 100_300)],
        },
        &mut r,
        frame(),
    );
    let list = r.listing();
    let by = |slot: u32| list.iter().find(|x| x.id == slot).unwrap();
    // Known: the list's colours win over the ones sent; the chip's club too.
    assert_eq!(by(1).jersey, Some(known.jersey));
    assert_eq!(by(1).club, known.id);
    // Unknown: the colours sent, and no panic; the id is kept as sent but
    // the list has no chip for it.
    assert_eq!(by(2).jersey, Some([10, 20, 30]));
    assert!(relay_wire::club_of(by(2).club).is_none());
    // No club.
    assert_eq!(by(3).jersey, Some([7, 8, 9]));
    assert_eq!(by(3).club, 0);
}

#[test]
fn changing_club_mid_ride_changes_the_look() {
    let (mut l, mut r) = linked();
    l.apply(
        joined(2, vec![roster(1, "Sam", [200, 0, 0], 1)]),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 2,
            riders: vec![entry(1, 100_100)],
        },
        &mut r,
        frame(),
    );
    assert_eq!(r.listing()[0].jersey, Some([200, 0, 0]));
    let club = relay_wire::CLUBS[7];
    l.apply(
        Event::KitChanged {
            slot: 1,
            kit: clubbed(1, club.id).kit,
        },
        &mut r,
        frame(),
    );
    let row = &r.listing()[0];
    assert_eq!((row.jersey, row.club), (Some(club.jersey), club.id));
    // And back to their own colours.
    l.apply(
        Event::KitChanged {
            slot: 1,
            kit: roster(1, "", [200, 0, 0], 1).kit,
        },
        &mut r,
        frame(),
    );
    let row = &r.listing()[0];
    assert_eq!((row.jersey, row.club), (Some([200, 0, 0]), 0));
}

#[test]
fn a_rider_not_yet_in_the_roster_is_rider_n() {
    let (mut l, mut r) = linked();
    l.apply(joined(2, vec![]), &mut r, frame());
    l.apply(
        Event::Snapshot {
            in_room: 2,
            riders: vec![entry(7, 100_300)],
        },
        &mut r,
        frame(),
    );
    assert_eq!(r.listing()[0].name, "Rider 8");
}

#[test]
fn a_fresh_roster_starts_the_riders_again() {
    let (mut l, mut r) = linked();
    l.apply(
        joined(2, vec![roster(1, "Sam", [1, 1, 1], 1)]),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 2,
            riders: vec![entry(1, 100_100)],
        },
        &mut r,
        frame(),
    );
    assert_eq!(r.len(), 1);
    l.apply(joined(1, vec![]), &mut r, frame());
    assert_eq!(r.len(), 0);
}

#[test]
fn what_you_send_is_your_place_on_the_road() {
    // Loop: 12 km, 100 m past the line on a later lap.
    let s = sample_for(36_100.0, 8.4, 231.6, false, false, 1_200_000, true);
    assert_eq!(
        (s.segment, s.offset_cm, s.speed_cms, s.power_w, s.paused),
        (0, 10_000, 840, 232, false)
    );
    // Point to point stops at the end of the road.
    let s = sample_for(99_999.0, 8.4, 0.0, true, false, 500_000, false);
    assert_eq!(s.offset_cm, 500_000);
    assert!(s.paused);
    // Impossible speed and power are held to what a relay takes.
    let s = sample_for(10.0, 99.0, 9999.0, false, false, 1_200_000, true);
    assert_eq!((s.speed_cms, s.power_w), (3000, 2500));
    let s = sample_for(10.0, -1.0, -5.0, false, false, 1_200_000, true);
    assert_eq!((s.speed_cms, s.power_w), (0, 0));
}

#[test]
fn the_built_in_loops_are_one_lap_long_both_ways_round() {
    // The span the relay is told is the lap the store unrolls by.
    for r in route::builtin() {
        if r.shape() == route::Shape::Loop {
            assert!(
                (r.span() - r.length).abs() < 1.0,
                "{}: span {} lap {}",
                r.id,
                r.span(),
                r.length
            );
            assert!(r.is_loop(), "{}", r.id);
        }
    }
}

// ----------------------------------------------------------- the words

#[test]
fn the_words_never_say_riders_when_nothing_is_connected() {
    let (mut l, mut r) = linked();
    // Connected with company: it says so.
    l.apply(joined(5, vec![]), &mut r, frame());
    assert_eq!(l.live_status(), Status::Connected { others: 4 });
    assert_eq!(Status::Connected { others: 4 }.text(), "Riding with 4");
    assert_eq!(
        Status::Connected { others: 0 }.text(),
        "No one else here yet"
    );
    // Then the connection goes: the old count must not survive.
    for (phase, words) in [
        (Phase::Reconnecting, "Reconnecting…"),
        (Phase::Unreachable, "Can't reach the server"),
        (Phase::Connecting, "Connecting…"),
    ] {
        l.apply(
            Event::Link {
                phase,
                note: String::new(),
            },
            &mut r,
            frame(),
        );
        assert!(!l.connected, "{phase:?}");
        assert_eq!(l.live_status().text(), words);
    }
    for s in [
        Status::Connecting,
        Status::Reconnecting,
        Status::Unreachable,
        Status::Refused(5),
        Status::Refused(4),
        Status::Refused(6),
        Status::Refused(1),
        Status::Refused(9),
        Status::Refused(99),
    ] {
        let t = s.text();
        assert!(!t.is_empty(), "{s:?}");
        assert!(!t.contains("Riding with"), "{s:?}: {t}");
        assert!(!t.chars().any(|c| c.is_ascii_digit()), "{s:?}: {t}");
    }
    assert_eq!(Status::Off.text(), "");
}

#[test]
fn off_means_off_for_every_way_of_asking() {
    // Not joined (a solo ride): nothing, whatever the server and the ride.
    assert_eq!(
        target(false, Some("wss://a.example"), None, true),
        Target::Off
    );
    // Joined but no ride on a road.
    assert_eq!(
        target(true, Some("wss://a.example"), None, false),
        Target::Off
    );
    // The switch is off: no server to use, so no connection.
    assert_eq!(target(true, None, None, true), Target::Off);
    assert!(matches!(
        target(true, Some("http://x"), None, true),
        Target::BadServer(_)
    ));
    assert!(matches!(
        target(true, Some("relay.example.com"), None, true),
        Target::Ride(_)
    ));
    // The benchmark's flag stands in for joining for one run, and for the
    // switch too.
    assert!(matches!(
        target(false, None, Some("ws://127.0.0.1:9100/v1"), true),
        Target::Ride(_)
    ));
}

#[test]
fn an_empty_server_field_means_the_pedalmate_server() {
    let mut s = Settings::default();
    assert!(s.group_online);
    assert_eq!(server_for(&s), Some(DEFAULT_SERVER));
    assert!(net::parse_server(DEFAULT_SERVER).is_ok());
    s.group_server = "   ".into();
    assert_eq!(server_for(&s), Some(DEFAULT_SERVER));
    // A typed address wins; clearing it goes back to the default.
    s.group_server = " wss://rides.example.com ".into();
    assert_eq!(server_for(&s), Some("wss://rides.example.com"));
    s.group_server.clear();
    assert_eq!(server_for(&s), Some(DEFAULT_SERVER));
    // Both the lobby's and the ride's target follow it.
    match target(true, server_for(&s), None, true) {
        Target::Ride(u) => assert_eq!(Ok(u), net::parse_server(DEFAULT_SERVER)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_switch_off_means_no_server_for_anyone() {
    let s = Settings {
        group_online: false,
        group_server: "wss://rides.example.com".into(),
        ..Settings::default()
    };
    assert_eq!(server_for(&s), None);
    assert_eq!(target(true, server_for(&s), None, true), Target::Off);
    // --relay is for testing and still wins.
    assert!(matches!(
        target(false, server_for(&s), Some("ws://127.0.0.1:9100/v1"), true),
        Target::Ride(_)
    ));
}

#[test]
fn an_old_state_file_gets_the_default_server_with_the_switch_on() {
    let old = r#"{"group_server": "", "rider_name": "Sam"}"#;
    let s: Settings = serde_json::from_str(old).unwrap();
    assert!(s.group_online);
    assert_eq!(server_for(&s), Some(DEFAULT_SERVER));
    // Neither field at all.
    let s: Settings = serde_json::from_str("{}").unwrap();
    assert!(s.group_online);
    assert_eq!(server_for(&s), Some(DEFAULT_SERVER));
    // A round trip keeps both.
    let own = Settings {
        group_online: false,
        group_server: "wss://rides.example.com".into(),
        ..Settings::default()
    };
    let back: Settings = serde_json::from_str(&serde_json::to_string(&own).unwrap()).unwrap();
    assert!(!back.group_online);
    assert_eq!(back.group_server, "wss://rides.example.com");
}

#[test]
fn a_solo_ride_never_starts_or_dials_anything() {
    // A server that would notice anyone knocking.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("ws://{}/v1", listener.local_addr().unwrap());
    let routes = route::builtin();
    let settings = Settings {
        group_server: url,
        ..Settings::default()
    };
    let dir = scratch("off");
    let mut link = Link::default();
    // A ride, many frames, the server set and written down: still off.
    for _ in 0..300 {
        let t = target(false, server_for(&settings), None, true);
        link.sync(
            &t,
            &routes[0],
            || true,
            &settings,
            &dir,
            None,
            false,
            noop_wake,
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(link.threads_started, 0);
    assert!(!link.active());
    assert_eq!(link.status(), Status::Off);
    assert!(
        matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "something connected"
    );
    // The same joined but with riding with others switched off.
    let on = Settings {
        group_online: false,
        ..Settings::default()
    };
    for _ in 0..50 {
        let t = target(true, server_for(&on), None, true);
        link.sync(&t, &routes[0], || true, &on, &dir, None, false, noop_wake);
    }
    assert_eq!(link.threads_started, 0);
    // No install id was even made: nothing about the rider was touched.
    assert!(!dir.join("install_id").exists());
}

// -------------------------------------------------- through a real relay

fn noop_wake() -> Wake {
    Arc::new(|| {})
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("pedalmate-group-{tag}-{}-{t}", std::process::id()))
}

/// A relay on a random port, in this process.
struct TestRelay {
    addr: SocketAddr,
    _rt: tokio::runtime::Runtime,
}

fn start_relay() -> TestRelay {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let cfg = relay::Config {
        listen: SocketAddr::from(([127, 0, 0, 1], 0)),
        operator: "test relay".into(),
        ..relay::Config::default()
    };
    let r = rt.block_on(relay::Relay::bind(cfg)).unwrap();
    let addr = r.local_addr();
    rt.spawn(r.run());
    TestRelay { addr, _rt: rt }
}

/// A TCP pass-through that can cut every connection through it, or go
/// silent on the ones it has (a dead socket: nothing comes, nothing is
/// refused, as after the computer sleeps).
struct Proxy {
    addr: SocketAddr,
    cut: Arc<AtomicBool>,
    conns: Arc<Mutex<Vec<TcpStream>>>,
    accepted: Arc<AtomicUsize>,
    /// Connections numbered up to this are muted.
    muted_upto: Arc<AtomicUsize>,
}

/// Copies `from` into `into` until either ends, dropping what it reads
/// while connection `n` is muted.
fn pipe(mut from: TcpStream, mut into: TcpStream, n: usize, muted_upto: Arc<AtomicUsize>) {
    use std::io::{Read, Write};
    let mut buf = [0u8; 4096];
    while let Ok(len) = from.read(&mut buf) {
        if len == 0 {
            break;
        }
        if n <= muted_upto.load(Relaxed) {
            continue;
        }
        if into.write_all(&buf[..len]).is_err() {
            break;
        }
    }
    let _ = into.shutdown(std::net::Shutdown::Both);
}

fn start_proxy(to: SocketAddr) -> Proxy {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let cut = Arc::new(AtomicBool::new(false));
    let conns: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
    let accepted = Arc::new(AtomicUsize::new(0));
    // Nothing is muted until asked (connections count from 1).
    let muted_upto = Arc::new(AtomicUsize::new(0));
    let (c2, k2, a2, m2) = (
        conns.clone(),
        cut.clone(),
        accepted.clone(),
        muted_upto.clone(),
    );
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            if k2.load(Relaxed) {
                continue; // refused while cut: closed at once
            }
            let n = a2.fetch_add(1, Relaxed) + 1;
            let Ok(server) = TcpStream::connect(to) else {
                continue;
            };
            for s in [&client, &server] {
                if let Ok(c) = s.try_clone() {
                    c2.lock().unwrap().push(c);
                }
            }
            for (from, into) in [
                (client.try_clone().unwrap(), server.try_clone().unwrap()),
                (server, client),
            ] {
                let m = m2.clone();
                std::thread::spawn(move || pipe(from, into, n, m));
            }
        }
    });
    Proxy {
        addr,
        cut,
        conns,
        accepted,
        muted_upto,
    }
}

impl Proxy {
    /// Drop everything now (the network went away), and refuse new
    /// connections until `restore`.
    fn cut(&self) {
        self.cut.store(true, Relaxed);
        for c in self.conns.lock().unwrap().drain(..) {
            let _ = c.shutdown(std::net::Shutdown::Both);
        }
    }

    fn restore(&self) {
        self.cut.store(false, Relaxed);
    }

    /// Every connection so far stops passing anything either way, but stays
    /// open. New ones work.
    fn go_silent(&self) {
        self.muted_upto.store(self.accepted.load(Relaxed), Relaxed);
    }
}

/// One app: its own data folder (so its own install id), a name, and a link
/// to a relay, riding Valley Loop.
struct App {
    link: Link,
    riders: Riders,
    settings: Settings,
    dir: std::path::PathBuf,
    route: route::Route,
    pos: f64,
    /// Turned round on the road.
    back: bool,
    /// Metres a second sent in each sample. A rider listed from an old sample
    /// is placed where they would have got to, so a test that checks a
    /// position within a metre holds the riders still (0) and does not depend
    /// on how promptly the samples arrive.
    speed: f64,
    /// Riding a workout (sent in the kit).
    workout: bool,
}

impl App {
    fn new(name: &str, pos: f64) -> App {
        let route = route::builtin()
            .into_iter()
            .find(|r| r.id == "valley-loop")
            .unwrap();
        App {
            link: Link::default(),
            riders: Riders::default(),
            settings: Settings {
                rider_name: name.into(),
                ..Settings::default()
            },
            dir: scratch(name),
            route,
            pos,
            back: false,
            speed: 8.0,
            workout: false,
        }
    }

    /// One frame: tell the link where we are, take in what arrived.
    fn frame(&mut self, server: &str) {
        let t = target(true, Some(server), None, true);
        let road = self.route.is_reversed();
        let sample = sample_for(
            two_way::forward_pos(self.pos, self.route.length, road),
            self.speed,
            200.0,
            false,
            two_way::wire_reversed(road, self.back),
            (self.route.road_span() * 100.0) as u32,
            self.route.is_loop(),
        );
        self.link.sync(
            &t,
            &self.route,
            || true,
            &self.settings,
            &self.dir,
            Some(sample),
            self.workout,
            noop_wake,
        );
        self.link
            .pump(&mut self.riders, frame_of(&self.route, self.pos));
        self.riders.step(0.05);
    }

    fn names(&self) -> Vec<String> {
        self.riders.listing().into_iter().map(|l| l.name).collect()
    }
}

/// Runs frames of all the apps until `done` or the time is up.
fn run_until(
    apps: &mut [&mut App],
    server: &str,
    secs: u64,
    mut done: impl FnMut(&[&mut App]) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for a in apps.iter_mut() {
            a.frame(server);
        }
        if done(apps) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn two_apps_on_the_same_road_see_each_other() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1030.0);
    (a.speed, b.speed) = (0.0, 0.0);
    let met = run_until(&mut [&mut a, &mut b], &server, 15, |apps| {
        apps[0].names() == ["Blake"] && apps[1].names() == ["Alex"]
    });
    assert!(met, "A sees {:?}, B sees {:?}", a.names(), b.names());
    // Where they are: 30 m apart on the road, the right way round.
    let gap_a = a.riders.listing()[0].d - 1000.0;
    let gap_b = b.riders.listing()[0].d - 1030.0;
    assert!((gap_a - 30.0).abs() < 1.0, "{gap_a}");
    assert!((gap_b + 30.0).abs() < 1.0, "{gap_b}");
    assert_eq!(a.link.status(), Status::Connected { others: 1 });
    assert_eq!(b.link.status(), Status::Connected { others: 1 });
    assert_eq!(a.link.operator(), "test relay");
    // One thread each, each started once.
    assert_eq!((a.link.threads_started, b.link.threads_started), (1, 1));
}

#[test]
fn a_joined_workout_sends_samples_and_is_marked_for_the_others() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Test A", 1000.0);
    let mut b = App::new("Test B", 1030.0);
    (a.speed, b.speed) = (0.0, 0.0);
    // A rides a workout, B a free ride, on the same road.
    a.workout = true;
    let seen = |apps: &[&mut App]| {
        let in_a = apps[0].riders.listing();
        let in_b = apps[1].riders.listing();
        (in_a.len() == 1 && in_b.len() == 1).then(|| (in_a[0].workout, in_b[0].workout))
    };
    let mut flags = None;
    let met = run_until(&mut [&mut a, &mut b], &server, 15, |apps| {
        flags = seen(apps);
        flags.is_some()
    });
    assert!(met, "A sees {:?}, B sees {:?}", a.names(), b.names());
    // B sees A in a workout; A sees B on a free ride.
    assert_eq!(flags, Some((false, true)));
    // The workout's samples arrived: A is where A is, 30 m from B.
    let gap_b = b.riders.listing()[0].d - 1030.0;
    assert!((gap_b + 30.0).abs() < 1.0, "{gap_b}");
    // The figure the renderer draws carries the mark too.
    let like = crate::world::Figure {
        key: 0,
        d: 0.0,
        back: false,
        lateral: 0.0,
        crank: 0.0,
        speed: 0.0,
        effort: 0.0,
        pedalling: true,
        jersey: eframe::egui::Color32::BLACK,
        kit: None,
        paint: None,
        bike: None,
        look: Default::default(),
        tag: None,
        tag_alpha: None,
        bubble: None,
        workout: false,
    };
    let figs = b.riders.figures(250.0, &like, true);
    assert_eq!(figs.len(), 1);
    assert!(figs[0].workout);
    // The workout ends: the mark goes (the kit is resent after a pause).
    a.workout = false;
    let cleared = run_until(&mut [&mut a, &mut b], &server, 20, |apps| {
        apps[1].riders.listing().iter().all(|l| !l.workout)
    });
    assert!(cleared, "the mark stayed after the workout");
}

#[test]
fn only_a_route_ride_or_a_workout_joins_a_road_and_a_solo_workout_opens_no_socket() {
    use crate::ride::Mode;
    for (mode, begun, joins) in [
        (Mode::Route, true, true),
        (Mode::Workout, true, true),
        (Mode::Route, false, false),
        (Mode::Workout, false, false),
        (Mode::Slope, true, false),
        (Mode::HeartRate, true, false),
    ] {
        assert_eq!(rides_a_road(mode, begun), joins, "{mode:?} begun {begun}");
    }
    // A workout that was not joined on Home asks for no connection, however
    // long it is ridden, and a listener nearby is never touched.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = format!("ws://{}/v1", listener.local_addr().unwrap());
    let settings = Settings {
        group_server: server,
        group_online: true,
        ..Settings::default()
    };
    let routes = route::builtin();
    let dir = scratch("solo-workout");
    let mut link = Link::default();
    for _ in 0..300 {
        let t = target(
            false,
            server_for(&settings),
            None,
            rides_a_road(Mode::Workout, true),
        );
        assert_eq!(t, Target::Off);
        link.sync(
            &t,
            &routes[0],
            || true,
            &settings,
            &dir,
            None,
            true,
            noop_wake,
        );
    }
    assert_eq!(link.threads_started, 0);
    assert!(!link.active());
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    assert!(!dir.join("install_id").exists());
}

#[test]
fn riders_going_either_way_on_one_road_meet_in_one_room_and_pass_oncoming() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 0.0);
    // Blake rides the same road the other way: 1,030 m along it is
    // `length - 1030` along the reversed route.
    b.route = a.route.reversed();
    b.pos = a.route.length - 1030.0;
    (a.speed, b.speed) = (0.0, 0.0);
    let met = run_until(&mut [&mut a, &mut b], &server, 15, |apps| {
        apps[0].names() == ["Blake"] && apps[1].names() == ["Alex"]
    });
    assert!(met, "A sees {:?}, B sees {:?}", a.names(), b.names());
    assert_eq!(a.link.status(), Status::Connected { others: 1 });
    // Alex sees Blake 30 m ahead, coming towards them.
    let (la, lb) = (a.riders.listing(), b.riders.listing());
    assert!(la[0].back && (la[0].d - 1030.0).abs() < 1.0, "{:?}", la[0]);
    // Blake sees Alex 30 m ahead too (the reversed route's own ahead),
    // coming towards them.
    assert!(
        lb[0].back && (lb[0].d - (b.pos + 30.0)).abs() < 1.0,
        "{:?}",
        lb[0]
    );

    // Alex turns round: now both ride the same way (against the forward
    // road), so each sees the other facing the way they do.
    a.back = true;
    let same = run_until(&mut [&mut a, &mut b], &server, 15, |apps| {
        let (x, y) = (apps[0].riders.listing(), apps[1].riders.listing());
        !x.is_empty() && !y.is_empty() && x[0].back == apps[0].back && !y[0].back
    });
    assert!(
        same,
        "A sees {:?}, B sees {:?}",
        a.riders.listing(),
        b.riders.listing()
    );
}

#[test]
fn virtual_riders_are_never_sent_and_never_counted() {
    never_sent(crate::group::bots::Bots::new(4), 3);
}

#[test]
fn ten_virtual_riders_are_never_sent_and_never_counted() {
    never_sent(crate::group::bots::Bots::filling(4, 10, false), 10);
}

fn never_sent(mut bots: crate::group::bots::Bots, count: usize) {
    // `Client` has no message that carries a list of riders, and what you
    // send is `sample_for`'s scalars, so nothing in a store can be sent.
    // This is the end to end proof: one app has three virtual riders on
    // its road, the relay and the other app never hear of them.
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1030.0);
    bots.place(
        crate::group::bots::Me::new(1000.0, 0.0, true),
        std::iter::empty(),
    );
    for r in bots.riders(true) {
        a.riders.apply_virtual(r.update, r.dress, r.name);
    }
    assert_eq!(a.riders.len(), count);
    let met = run_until(&mut [&mut a, &mut b], &server, 15, |apps| {
        apps[1].names() == ["Alex"] && apps[0].riders.people().len() == 1
    });
    assert!(met, "B sees {:?}", b.names());
    // Joining the room cleared the real riders but kept the virtual ones.
    assert_eq!(a.riders.len(), count + 1);
    assert_eq!(b.riders.len(), 1, "B was never told of them");
    // The room counts people only.
    assert_eq!(a.link.status(), Status::Connected { others: 1 });
    assert_eq!(b.link.status(), Status::Connected { others: 1 });
    // And they stayed long enough to be sent, had they been going to be.
    for _ in 0..40 {
        a.frame(&server);
        b.frame(&server);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(b.names(), ["Alex"]);
    assert_eq!(b.link.status(), Status::Connected { others: 1 });
}

#[test]
fn a_rider_on_another_road_is_not_met() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut c = App::new("Casey", 1000.0);
    c.route = route::builtin()
        .into_iter()
        .find(|r| r.id == "lakeside")
        .unwrap();
    run_until(&mut [&mut a, &mut c], &server, 4, |apps| {
        let _ = apps;
        false
    });
    assert!(a.names().is_empty() && c.names().is_empty());
    assert_eq!(a.link.status(), Status::Connected { others: 0 });
}

#[test]
fn a_dropped_connection_comes_back_to_the_same_slot_and_the_riders_return() {
    let relay = start_relay();
    let proxy = start_proxy(relay.addr);
    let via_proxy = format!("ws://{}/v1", proxy.addr);
    let direct = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1020.0);
    // A rides through the proxy, B straight in.
    let met = {
        let end = Instant::now() + Duration::from_secs(15);
        let mut ok = false;
        while Instant::now() < end && !ok {
            a.frame(&via_proxy);
            b.frame(&direct);
            ok = a.names() == ["Blake"] && b.names() == ["Alex"];
            std::thread::sleep(Duration::from_millis(20));
        }
        ok
    };
    assert!(met);
    let slot = a.link.my_slot;
    assert!(slot.is_some());
    let connects_before = a.link.handle.as_ref().unwrap().counts().connects;

    // The network goes away: A must say so, not claim Blake is still riding
    // with them.
    proxy.cut();
    let mut saw_down = None;
    let end = Instant::now() + Duration::from_secs(12);
    while Instant::now() < end && saw_down.is_none() {
        a.frame(&via_proxy);
        b.frame(&direct);
        let s = a.link.status();
        if !matches!(s, Status::Connected { .. }) {
            saw_down = Some(s);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let down = saw_down.expect("A never noticed");
    assert!(
        matches!(down, Status::Reconnecting | Status::Unreachable),
        "{down:?}"
    );
    assert!(!down.text().contains("Riding with"));
    // While it is down, the app keeps working and keeps the one thread.
    assert_eq!(a.link.threads_started, 1);
    proxy.restore();

    // It comes back (the first try is about a second away, at most 1.2 s),
    // in the same slot, and Blake is back on the road.
    let end = Instant::now() + Duration::from_secs(20);
    let mut back = false;
    while Instant::now() < end && !back {
        a.frame(&via_proxy);
        b.frame(&direct);
        back = a.link.status() == (Status::Connected { others: 1 }) && a.names() == ["Blake"];
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(back, "A is {:?}, sees {:?}", a.link.status(), a.names());
    assert_eq!(a.link.my_slot, slot, "the same slot");
    assert!(proxy.accepted.load(Relaxed) >= 2);
    assert!(a.link.handle.as_ref().unwrap().counts().connects > connects_before);
    assert_eq!(a.link.threads_started, 1);
}

#[test]
fn a_server_that_is_not_there_says_so_and_never_zero_riders() {
    // A port nothing listens on.
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let server = format!("ws://127.0.0.1:{port}/v1");
    let mut a = App::new("Alex", 1000.0);
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        a.frame(&server);
        let s = a.link.status();
        if seen.last() != Some(&s) {
            seen.push(s);
        }
        if s == Status::Unreachable {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(seen.last(), Some(&Status::Unreachable), "{seen:?}");
    assert!(
        seen.iter().all(|s| !matches!(s, Status::Connected { .. })),
        "{seen:?}"
    );
    assert_eq!(seen.last().unwrap().text(), "Can't reach the server");
}

#[test]
fn the_ride_going_on_means_the_link_leaving_and_riders_going() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1020.0);
    assert!(run_until(&mut [&mut a, &mut b], &server, 15, |x| x[0]
        .names()
        == ["Blake"]));
    // Alex finishes the ride (no longer riding a route): disconnects.
    let t = target(true, Some(&server), None, false);
    a.link.sync(
        &t,
        &a.route,
        || true,
        &a.settings,
        &a.dir,
        None,
        false,
        noop_wake,
    );
    assert!(!a.link.active());
    assert_eq!(a.link.status(), Status::Off);
    // Blake is told Alex has gone.
    assert!(run_until(&mut [&mut b], &server, 10, |x| x[0]
        .names()
        .is_empty()));
}

#[test]
fn a_busy_app_does_not_let_the_queue_grow_without_end() {
    // The channel is bounded (512): a link nobody drains cannot eat memory.
    let relay = start_relay();
    let server = net::parse_server(&format!("ws://{}/v1", relay.addr)).unwrap();
    let me = me::Me {
        install_id: 77,
        name: "Idle".into(),
        kit: Kit::default(),
    };
    let route = route::builtin().into_iter().next().unwrap();
    let h = Handle::spawn(
        Params {
            url: server,
            me,
            place: Some(place_of(&route, true)),
            ask: RoomAsk::Open,
        },
        noop_wake(),
    )
    .unwrap();
    h.set_sample(Some(sample_for(
        10.0, 5.0, 100.0, false, false, 1_200_000, true,
    )));
    std::thread::sleep(Duration::from_secs(3));
    // Never drained: events are Link, Welcome, Joined, then snapshots.
    let queued = h.events.try_iter().count();
    assert!((3..=512).contains(&queued), "{queued}");
}

#[test]
fn a_socket_that_goes_silent_is_found_out_and_replaced() {
    // What sleeping the computer does: the connection looks open, and
    // nothing comes through. The app must notice by itself and start again.
    let relay = start_relay();
    let proxy = start_proxy(relay.addr);
    let via_proxy = format!("ws://{}/v1", proxy.addr);
    let direct = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1020.0);
    let (mut a_ref, mut b_ref) = (&mut a, &mut b);
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end && a_ref.names() != ["Blake"] {
        a_ref.frame(&via_proxy);
        b_ref.frame(&direct);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(a_ref.names(), ["Blake"]);
    let slot = a_ref.link.my_slot;
    proxy.go_silent();
    let silent_at = Instant::now();

    let mut noticed = None;
    while silent_at.elapsed() < Duration::from_secs(20) && noticed.is_none() {
        a_ref.frame(&via_proxy);
        b_ref.frame(&direct);
        if !matches!(a_ref.link.status(), Status::Connected { .. }) {
            noticed = Some(silent_at.elapsed());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let noticed = noticed.expect("never noticed the silence");
    // Ten seconds of silence, found within the next pass or two.
    assert!(
        noticed > Duration::from_secs(9) && noticed < Duration::from_secs(13),
        "{noticed:?}"
    );

    let end = Instant::now() + Duration::from_secs(20);
    let mut back = false;
    while Instant::now() < end && !back {
        a_ref.frame(&via_proxy);
        b_ref.frame(&direct);
        back =
            a_ref.link.status() == (Status::Connected { others: 1 }) && a_ref.names() == ["Blake"];
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(back, "A is {:?}", a_ref.link.status());
    assert_eq!(a_ref.link.my_slot, slot);
    assert!(
        proxy.accepted.load(Relaxed) >= 2,
        "a second connection was made"
    );
    let _ = (&mut a_ref, &mut b_ref);
}

// ------------------------------------------------- Home's look at the roads

use super::discovery::{self, Featured, Loadable};
use super::lobby::Lobby;

/// Frames of a lobby until `done` or the time is up.
fn look_until(lobby: &mut Lobby, server: &str, secs: u64, done: impl Fn(&Lobby) -> bool) -> bool {
    let url = net::parse_server(server).unwrap();
    let dir = scratch("lobby");
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        lobby.sync(Some(&url), &Settings::default(), &dir, noop_wake);
        lobby.pump();
        if done(lobby) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn home_sees_how_many_ride_where_without_joining_anything() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let routes = route::builtin();
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1020.0);
    let mut c = App::new("Casey", 500.0);
    c.route = routes.iter().find(|r| r.id == "lakeside").unwrap().clone();
    assert!(run_until(&mut [&mut a, &mut b, &mut c], &server, 15, |x| x
        [0]
    .names()
        == ["Blake"]));

    let mut lobby = Lobby::default();
    let got = look_until(&mut lobby, &server, 15, |l| {
        l.counts().is_some_and(|c| discovery::total_riding(c) == 3)
    });
    assert!(got, "counts: {:?}", lobby.counts());
    let counts = lobby.counts().unwrap().to_vec();
    let loadable: Vec<Loadable> = routes
        .iter()
        .enumerate()
        .map(|(index, r)| Loadable {
            fingerprint: r.fingerprint(),
            index,
        })
        .collect();
    let valley = routes.iter().position(|r| r.id == "valley-loop").unwrap();
    let lakeside = routes.iter().position(|r| r.id == "lakeside").unwrap();
    assert_eq!(
        discovery::busy_roads(&counts, &loadable),
        vec![(valley, 2), (lakeside, 1)]
    );
    assert_eq!(
        discovery::featured(Some(&counts), &loadable, 0),
        Featured::Busy {
            index: valley,
            riders: 2
        }
    );
    // Looking is not riding: the lobby is no one in a room, so the three
    // riders are still three, and it has said so.
    assert_eq!(lobby.status(), Status::Connected { others: 0 });
    assert_eq!(lobby.operator(), "test relay");
    // Leaving Home lets go.
    lobby.sync(None, &Settings::default(), &scratch("lobby"), noop_wake);
    assert!(!lobby.active());
    assert!(lobby.counts().is_none());
}

#[test]
fn home_with_no_one_looking_connects_to_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let dir = scratch("lobby-off");
    let mut lobby = Lobby::default();
    for _ in 0..200 {
        lobby.sync(None, &Settings::default(), &dir, noop_wake);
        lobby.pump();
    }
    assert_eq!(lobby.threads_started, 0);
    assert!(!lobby.active());
    assert_eq!(lobby.status(), Status::Off);
    assert!(
        matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "something connected"
    );
    assert!(!dir.join("install_id").exists());
}

#[test]
fn a_server_that_cannot_be_reached_is_never_zero_riding() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let server = format!("ws://127.0.0.1:{port}/v1");
    let mut lobby = Lobby::default();
    assert!(look_until(&mut lobby, &server, 8, |l| l.status()
        == Status::Unreachable));
    assert!(lobby.counts().is_none());
    assert_eq!(lobby.status().text(), "Can't reach the server");
}

/// Wait for an event `want` picks out of what a handle sends.
fn wait_for<T>(h: &Handle, secs: u64, mut want: impl FnMut(Event) -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Ok(ev) = h.events.recv_timeout(Duration::from_millis(50)) {
            if let Some(v) = want(ev) {
                return Some(v);
            }
        }
    }
    None
}

#[test]
fn a_private_ride_gets_a_server_code_and_a_friend_finds_and_joins_it() {
    let relay = start_relay();
    let url = net::parse_server(&format!("ws://{}/v1", relay.addr)).unwrap();
    let route = route::builtin()
        .into_iter()
        .find(|r| r.id == "valley-loop")
        .unwrap();
    let me = |id: u64, name: &str| me::Me {
        install_id: id,
        name: name.into(),
        kit: Kit::default(),
    };
    // The first rider asks for a new private ride: the server makes the code.
    let host = Handle::spawn(
        Params {
            url: url.clone(),
            me: me(1, "Alex"),
            place: Some(place_of(&route, true)),
            ask: RoomAsk::NewPrivate,
        },
        noop_wake(),
    )
    .unwrap();
    let code = wait_for(&host, 10, |ev| match ev {
        Event::Joined { key, .. } => Some(key),
        _ => None,
    })
    .expect("the host never joined");
    assert_eq!(code.len(), 6, "{code}");
    assert!(relay_wire::format_code(&code).is_some());

    // A friend looks it up first (any way it was typed), then joins.
    let looker = Handle::spawn(
        Params {
            url: url.clone(),
            me: me(2, "Blake"),
            place: None,
            ask: RoomAsk::Open,
        },
        noop_wake(),
    )
    .unwrap();
    looker.lookup(&relay_wire::parse_code(&code.to_uppercase()).unwrap());
    let info = wait_for(&looker, 10, |ev| match ev {
        Event::Room(i) => Some(i),
        _ => None,
    })
    .expect("no answer to the lookup");
    assert!(info.exists);
    assert_eq!(info.riders, 1);
    let plan = join::plan(&info, &[]);
    let join::Plan::Road(road) = plan else {
        panic!("{plan:?}")
    };
    assert_eq!(road.route_id, "valley-loop");

    // A code nobody was issued is the same answer as one that ended.
    looker.lookup("zzzzzz");
    let none = wait_for(&looker, 10, |ev| match ev {
        Event::Room(i) => Some(i),
        _ => None,
    })
    .expect("no answer to the dead code");
    assert!(!none.exists);
    assert_eq!(join::plan(&none, &[]), join::Plan::NoRide);

    let friend = Handle::spawn(
        Params {
            url: url.clone(),
            me: me(2, "Blake"),
            place: Some(place_of(&route, true)),
            ask: RoomAsk::Private(code.clone()),
        },
        noop_wake(),
    )
    .unwrap();
    let in_room = wait_for(&friend, 10, |ev| match ev {
        Event::Joined { in_room, .. } => Some(in_room),
        _ => None,
    })
    .expect("the friend never joined");
    assert_eq!(in_room, 2);

    // Someone with a code that is not there is told, and is not retried.
    let lost = Handle::spawn(
        Params {
            url,
            me: me(3, "Casey"),
            place: Some(place_of(&route, true)),
            ask: RoomAsk::Private("zzzzzz".into()),
        },
        noop_wake(),
    )
    .unwrap();
    let phase = wait_for(&lost, 10, |ev| match ev {
        Event::Link {
            phase: Phase::Refused(c),
            ..
        } => Some(c),
        _ => None,
    });
    assert_eq!(phase, Some(relay_wire::reject::NO_SUCH_ROOM));
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        lost.counts().connects,
        1,
        "a missing ride is not asked for again"
    );
}

// ------------------------------------------------------- two-way roads (P.10)

/// A snapshot entry of a rider going against the forward road.
fn against(slot: u16, offset_cm: u32) -> SnapshotEntry {
    let mut e = entry(slot, offset_cm);
    e.flags = flag::REVERSED;
    e
}

fn frame_of(route: &route::Route, me_d: f64) -> Frame {
    Frame {
        me_d,
        lap: route.is_loop().then_some(route.length),
        route_reversed: route.is_reversed(),
        length: route.length,
        side: two_way::Side::Right,
    }
}

#[test]
fn forward_and_reversed_riders_of_one_road_get_the_same_place() {
    use crate::routegen::{Hills, RandomRoute};
    let mut roads: Vec<(route::Route, Origin)> = route::builtin()
        .into_iter()
        .map(|r| (r, Origin::BuiltIn))
        .collect();
    for shape in [route::Shape::Loop, route::Shape::PointToPoint] {
        let spec = RandomRoute {
            seed: 0x51ab_cdef,
            scenery: route::Scenery::Hills,
            km: 8,
            hills: Hills::Rolling,
            shape,
        };
        roads.push((spec.route(), Origin::Random(spec)));
    }
    assert!(roads.len() >= 9);
    for (forward, origin) in roads {
        let back = forward.reversed();
        assert_ne!(forward.fingerprint(), back.fingerprint(), "{}", forward.id);
        let a = place_of(&forward, origin.clone());
        let b = place_of(&back, origin);
        assert_eq!(a, b, "{}: one room for both ways", forward.id);
        // And it is the forward road's: its print, its span, its shape.
        let Place::Route(p) = a else { panic!() };
        assert_eq!(p.fingerprint, forward.fingerprint());
        assert_eq!(p.span_cm, (forward.span() * 100.0).round() as u32);
        assert_eq!(p.is_loop, forward.is_loop());
    }
}

#[test]
fn a_forward_rider_seen_from_the_reversed_route_is_oncoming_and_mirrored() {
    let forward = route::builtin().into_iter().next().unwrap();
    let back = forward.reversed();
    let l = forward.length;
    // A rider 3,000 m along the forward road, going on.
    let e = entry(5, 300_000);
    let u = update_of(&e, &frame_of(&forward, 3000.0)).unwrap();
    assert!(!u.back && (u.d - 3000.0).abs() < 1e-9);
    let u = update_of(&e, &frame_of(&back, l - 3000.0)).unwrap();
    assert!(u.back, "on the reversed route they come towards you");
    assert!((u.d - (l - 3000.0)).abs() < 1e-9, "same spot on the road");
    // A rider going against the forward road is oncoming for a forward
    // rider and going your way for someone on the reversed route.
    let e = against(5, 300_000);
    assert!(update_of(&e, &frame_of(&forward, 3000.0)).unwrap().back);
    assert!(!update_of(&e, &frame_of(&back, l - 3000.0)).unwrap().back);
}

#[test]
fn oncoming_riders_are_in_the_other_lane_whichever_side_is_kept() {
    let forward = route::builtin().into_iter().next().unwrap();
    for side in [two_way::Side::Right, two_way::Side::Left] {
        let mut f = frame_of(&forward, 3000.0);
        f.side = side;
        let with = update_of(&entry(5, 300_500), &f).unwrap();
        let against = update_of(&against(5, 300_500), &f).unwrap();
        assert_eq!(with.lateral.signum(), side.sign());
        assert_eq!(against.lateral, -with.lateral);
    }
}

#[test]
fn offsets_round_trip_between_the_two_ways() {
    let forward = route::builtin().into_iter().next().unwrap();
    let back = forward.reversed();
    let span_cm = (forward.road_span() * 100.0).round() as u32;
    for (route, going_back) in [
        (&forward, false),
        (&back, false),
        (&forward, true),
        (&back, true),
    ] {
        let pos = 1234.5;
        let reversed = route.is_reversed();
        let s = sample_for(
            two_way::forward_pos(pos, route.length, reversed),
            8.0,
            200.0,
            false,
            two_way::wire_reversed(reversed, going_back),
            span_cm,
            route.is_loop(),
        );
        assert_eq!(s.reversed, reversed != going_back);
        // What a rider on the same route, riding the same way, hears.
        let mut e = entry(1, s.offset_cm);
        e.flags = if s.reversed { flag::REVERSED } else { 0 };
        let u = update_of(&e, &frame_of(route, pos)).unwrap();
        assert!(
            (u.d - pos).abs() < 0.01,
            "{} {going_back}: {}",
            route.id,
            u.d
        );
        assert_eq!(u.back, going_back);
    }
}

#[test]
fn a_loop_offset_wraps_both_ways() {
    let forward = route::builtin().into_iter().next().unwrap();
    let back = forward.reversed();
    let span_cm = (forward.road_span() * 100.0).round() as u32;
    // Just behind the start line on the reversed route is just past the
    // finish of the forward road, and the offset stays inside the span.
    let s = sample_for(
        two_way::forward_pos(-30.0, back.length, true),
        8.0,
        200.0,
        false,
        true,
        span_cm,
        true,
    );
    assert!(s.offset_cm < span_cm);
    let e = SnapshotEntry {
        offset_cm: s.offset_cm,
        flags: flag::REVERSED,
        ..entry(1, 0)
    };
    let u = update_of(&e, &frame_of(&back, -30.0)).unwrap();
    assert!((u.d - -30.0).abs() < 0.01, "{}", u.d);
}

#[test]
fn only_oncoming_riders_are_listed_so_and_others_do_not_shelter() {
    let (mut l, mut r) = linked();
    l.apply(joined(4, vec![]), &mut r, frame());
    l.apply(
        Event::Snapshot {
            in_room: 4,
            riders: vec![entry(1, 100_800), against(3, 100_500)],
        },
        &mut r,
        frame(),
    );
    let list = r.listing();
    assert_eq!(list.len(), 2, "riders going either way are on the road");
    assert!(!list.iter().find(|x| x.id == 1).unwrap().back);
    assert!(list.iter().find(|x| x.id == 3).unwrap().back);
    // Virtual riders, who ride forward, are sheltered only by those who do.
    assert_eq!(r.human_spots().count(), 1);
}

#[test]
fn an_oncoming_rider_moves_down_the_road_and_never_up_it() {
    let mut r = Riders::default();
    let mut u = Update {
        id: 1,
        d: 1000.0,
        back: true,
        lateral: -1.4,
        speed: 10.0,
        power: 200.0,
        cadence: 90.0,
        paused: false,
        held: false,
        age_ms: 0.0,
    };
    r.apply(u, Dress::default());
    let mut last = r.listing()[0].d;
    for i in 0..40 {
        r.step(0.1);
        let d = r.listing()[0].d;
        assert!(d <= last + 1e-9, "step {i}: {d} after {last}");
        last = d;
        if i % 5 == 4 {
            u.d -= 5.0;
            r.apply(u, Dress::default());
        }
    }
    assert!(last < 1000.0 - 5.0, "{last}");
    let fig = r.figures(250.0, &like_figure(), true);
    assert!(fig[0].back);
}

fn like_figure() -> crate::world::Figure {
    crate::world::Figure {
        key: 0,
        d: 0.0,
        back: false,
        lateral: 0.0,
        crank: 0.0,
        speed: 0.0,
        effort: 0.0,
        pedalling: true,
        jersey: eframe::egui::Color32::BLACK,
        kit: None,
        paint: None,
        bike: None,
        look: Default::default(),
        tag: None,
        tag_alpha: None,
        bubble: None,
        workout: false,
    }
}

// --------------------------------------------------------------- reactions

fn with_riders_5_and_6() -> (Link, Riders) {
    let (mut l, mut r) = linked();
    l.apply(
        joined(
            3,
            vec![
                roster(5, "Sam", [1, 2, 3], 1),
                roster(6, "Kim", [4, 5, 6], 1),
            ],
        ),
        &mut r,
        frame(),
    );
    l.apply(
        Event::Snapshot {
            in_room: 3,
            riders: vec![entry(5, 100_100), entry(6, 100_200)],
        },
        &mut r,
        frame(),
    );
    r.step(0.1);
    (l, r)
}

fn said(slot: u16, kind: u8, target: u16) -> Event {
    Event::Reaction { slot, kind, target }
}

#[test]
fn a_reaction_shows_on_the_sender_and_one_aimed_at_you_makes_a_toast() {
    let (mut l, mut r) = with_riders_5_and_6();
    // Everyone near: shown, no toast.
    l.apply(said(5, 1, 0xFFFF), &mut r, frame());
    // Aimed at someone else: shown, no toast.
    l.apply(said(6, 2, 5), &mut r, frame());
    assert!(l.take_aimed().is_empty());
    let said_by = |r: &Riders, id: u32| {
        r.listing()
            .into_iter()
            .find(|x| x.id == id)
            .unwrap()
            .reaction
    };
    assert_eq!(said_by(&r, 5), Some("Wave"));
    assert_eq!(said_by(&r, 6), Some("Thumbs up"));
    // Aimed at you (slot 0): shown and one toast, once.
    l.apply(said(5, 3, 0), &mut r, frame());
    assert_eq!(said_by(&r, 5), Some("Thanks for the pull"));
    assert_eq!(l.take_aimed(), vec![("Sam".to_string(), 3)]);
    assert!(l.take_aimed().is_empty());
}

#[test]
fn reactions_this_version_cannot_read_or_from_strangers_do_nothing() {
    let (mut l, mut r) = with_riders_5_and_6();
    for kind in [0u8, 9, 63, 255] {
        l.apply(said(5, kind, 0), &mut r, frame());
    }
    // Nobody with that slot is on the road.
    l.apply(said(40, 1, 0), &mut r, frame());
    // And you never hear yourself.
    l.apply(said(0, 1, 0), &mut r, frame());
    assert!(l.take_aimed().is_empty());
    assert!(r.listing().iter().all(|x| x.reaction.is_none()));
}

#[test]
fn a_hidden_rider_or_reactions_off_mean_no_toast_either() {
    let (mut l, mut r) = with_riders_5_and_6();
    r.hide(5);
    l.apply(said(5, 3, 0), &mut r, frame());
    assert!(l.take_aimed().is_empty());
    r.show(5);
    r.set_reactions_shown(false);
    l.apply(said(6, 3, 0), &mut r, frame());
    assert!(l.take_aimed().is_empty());
    r.set_reactions_shown(true);
    l.apply(said(6, 3, 0), &mut r, frame());
    assert_eq!(l.take_aimed(), vec![("Kim".to_string(), 3)]);
}

#[test]
fn reactions_need_a_connection_and_a_server_that_carries_them() {
    let l = Link::default();
    assert!(l.can_react().is_err());
    let (mut l, mut r) = linked();
    // A handle with no Joined yet is not a room.
    assert_eq!(l.can_react(), Err("Ride with others to send reactions"));
    // Alone in the room: nobody to hear, whatever the server carries.
    l.apply(joined(1, vec![]), &mut r, frame());
    assert_eq!(l.can_react(), Err("Ride with others to send reactions"));
    l.apply(joined(2, vec![]), &mut r, frame());
    assert_eq!(l.can_react(), Err("This server doesn't carry reactions"));
    l.apply(
        Event::Welcome {
            operator: "x".into(),
            features: relay_wire::feature::V0_1_0,
        },
        &mut r,
        frame(),
    );
    assert!(l.can_react().is_err(), "0.1.0 has no reactions");
    l.apply(
        Event::Welcome {
            operator: "x".into(),
            features: relay_wire::feature::V0_2_0,
        },
        &mut r,
        frame(),
    );
    assert_eq!(l.can_react(), Ok(()));
    // The other rider leaves: alone again.
    l.apply(
        Event::RiderLeft {
            slot: 5,
            reason: relay_wire::leave::LEFT,
        },
        &mut r,
        frame(),
    );
    assert_eq!(l.can_react(), Err("Ride with others to send reactions"));
}

#[test]
fn every_fresh_join_is_counted_so_what_is_remembered_by_slot_can_be_forgotten() {
    let (mut l, mut r) = linked();
    let before = l.joins();
    l.apply(joined(2, vec![]), &mut r, frame());
    assert_ne!(l.joins(), before);
    let once = l.joins();
    l.apply(joined(3, vec![]), &mut r, frame());
    assert_ne!(l.joins(), once);
}

#[test]
fn a_reaction_goes_through_a_relay_to_the_riders_near_and_not_back() {
    let relay = start_relay();
    let server = format!("ws://{}/v1", relay.addr);
    let mut a = App::new("Alex", 1000.0);
    let mut b = App::new("Blake", 1030.0);
    let mut c = App::new("Casey", 1050.0);
    assert!(run_until(&mut [&mut a, &mut b, &mut c], &server, 15, |x| {
        x[0].names().len() == 2 && x[1].names().len() == 2 && x[2].names().len() == 2
    }));
    assert_eq!(a.link.can_react(), Ok(()));
    let b_slot = b.link.my_slot.unwrap();
    // Alex thanks Blake: Blake gets a toast, Casey sees it but gets none,
    // Alex hears nothing.
    a.link.react(3, b_slot);
    let (mut b_aimed, mut c_aimed, mut a_aimed) = (Vec::new(), Vec::new(), Vec::new());
    let said = |a: &App| a.riders.listing().iter().any(|l| l.reaction.is_some());
    let end = Instant::now() + Duration::from_secs(10);
    let mut got = false;
    while Instant::now() < end && !got {
        for app in [&mut a, &mut b, &mut c] {
            app.frame(&server);
        }
        b_aimed.extend(b.link.take_aimed());
        c_aimed.extend(c.link.take_aimed());
        a_aimed.extend(a.link.take_aimed());
        got = said(&b) && said(&c);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(got, "the reaction never arrived");
    assert_eq!(b_aimed, vec![("Alex".to_string(), 3)]);
    assert!(c_aimed.is_empty() && a_aimed.is_empty());
    assert!(a.riders.listing().iter().all(|l| l.reaction.is_none()));
}

/// How a kit on the wire looks to the store: the three frames, a frame
/// this app does not have (the aero), an older kit with no wheels or design
/// (the frame's own wheels, plain), a design it does not know (plain), and a
/// club (its design, the rider's frame and wheels).
#[test]
fn a_kit_becomes_a_dress_with_its_frame_design_and_wheels() {
    use crate::world::{Bike, Look};
    let kit = |bike, design, wheels| Kit {
        bike,
        design,
        second: [7, 8, 9],
        wheels,
        ..Kit::default()
    };
    for (id, bike) in [
        (0, Bike::Classic),
        (1, Bike::Aero),
        (2, Bike::Climbing),
        (3, Bike::Aero),
        (200, Bike::Aero),
    ] {
        assert_eq!(
            dress_of(Some(kit(id, 0, None))).bike,
            Some(bike),
            "bike {id}"
        );
    }
    let d = dress_of(Some(kit(2, 5, Some(1))));
    assert_eq!(
        d.look,
        Look {
            design: 5,
            second: [7, 8, 9],
            wheels: Some(1)
        }
    );
    // An older app's kit has no design or wheels bytes.
    let old = dress_of(Some(Kit {
        bike: 1,
        ..Kit::default()
    }));
    assert_eq!((old.look.design, old.look.wheels), (0, None));
    // A design this app does not know is drawn plain.
    assert_eq!(dress_of(Some(kit(1, 99, None))).look.design, 0);
    // A club's design (plain, today) with the rider's frame and wheels.
    let club = relay_wire::CLUBS[2];
    let sent = Kit {
        club: club.id,
        design: 4,
        wheels: Some(3),
        bike: 2,
        ..Kit::default()
    };
    let d = dress_of(Some(sent));
    assert_eq!((d.bike, d.look.wheels), (Some(Bike::Climbing), Some(3)));
    assert_eq!(d.look.design, club.design);
    assert_eq!(dress_of(None).look, Look::default());
    // And it reaches the figure the renderer draws.
    let mut r = Riders::default();
    r.apply(
        riders::Update {
            id: 1,
            d: 1010.0,
            back: false,
            lateral: 0.0,
            speed: 8.0,
            power: 200.0,
            cadence: 90.0,
            paused: false,
            held: false,
            age_ms: 0.0,
        },
        dress_of(Some(kit(2, 6, Some(0)))),
    );
    let like = like_figure();
    let figs = r.figures(1000.0, &like, true);
    assert_eq!(figs[0].bike, Some(Bike::Climbing));
    assert_eq!((figs[0].look.design, figs[0].look.wheels), (6, Some(0)));
}
