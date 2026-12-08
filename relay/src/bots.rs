//! `relay-bots`: simulated riders for testing the app and the server.
//!
//! Opens many riders from one process against a relay (open road on a
//! built-in route, or a private room by code), each with its own name, kit
//! and ability, riding at 2 Hz: sitting in, attacking, pausing, dropping out
//! and coming back. Prints a line a second. Plain `ws://` only: the relay
//! has TLS put in front of it, and this tool talks to the relay itself.

use futures_util::{SinkExt, StreamExt};
use relay_wire::{
    check_name, fallback_name, flag, format_code, move_along, parse_code, reaction, reject, room,
    Client, Hello, Join, Kit, Place, RoutePlace, RouteRef, Server, State,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

/// A road the app ships with, as the app fingerprints it. Copied from the
/// app: a test keeps the fingerprints equal to the ones pinned in
/// `src/route.rs`.
pub struct BuiltInRoad {
    pub id: &'static str,
    pub fingerprint: u64,
    pub span_cm: u32,
    pub is_loop: bool,
}

macro_rules! road {
    ($id:expr, $fp:expr, $span:expr) => {
        BuiltInRoad {
            id: $id,
            fingerprint: $fp,
            span_cm: $span,
            is_loop: true,
        }
    };
}

pub const BUILT_IN_ROADS: [BuiltInRoad; 7] = [
    road!("valley-loop", 0x5802261edb5330f3, 1_200_000),
    road!("lakeside", 0x33d2f7c3b2a9d8d2, 1_600_000),
    road!("col-loop", 0x0df87f2d17278ec3, 1_400_000),
    road!("island-coast", 0x82ddc170a147d018, 1_800_000),
    road!("hairpin-pass", 0x9f47be989cfabdf0, 980_500),
    road!("sakura-lake", 0x89ae4e155225ee7c, 1_500_000),
    road!("criterium", 0x3c11582d50519c13, 400_000),
];

const HELP: &str = "relay-bots: simulated riders for testing PedalMate and its relay

  --url ws://HOST:PORT/v1   the relay (default ws://127.0.0.1:9100/v1)
  --riders N                how many riders, from one process (default 100; 1,000 and up works)
  --route ID                ride this built-in road as an open road (default valley-loop):
                            valley-loop lakeside col-loop island-coast hairpin-pass
                            sakura-lake criterium
  --private                 start a new private ride on --route: the first rider makes
                            it, the server issues the code, and the bots print it so you
                            can join it in the app by typing it in
  --code K7M-4PX            join a private ride that already exists (open one in the app
                            and read its code): the bots ride its road. With --route they
                            also say which road they think it is, and are refused if not.
                            A private ride never splits, so only 100 riders fit.
  --layout bunch|spread     one tight bunch (default), or spread round the whole road
  --around-km X             centre the bunch X km along the road (default 0)
  --churn N                 N riders leave and N new ones join each minute (default 0)
  --seconds S               stop after S seconds (default: until Ctrl-C)
  --ramp N                  start N riders a second (default 200)
  --measure-pid PID         also report that process's CPU and memory (the relay)
  --no-fake-ips             don't send X-Forwarded-For. By default each rider claims its
                            own address, which only counts when the relay runs with
                            --trusted-proxy 127.0.0.1 (otherwise 8 riders per address)
  --reactions               each rider sends a random reaction now and then (one per rider
                            every 20-40 s) and prints the reactions it receives
  --react-to NAME           with --reactions: aim them at the rider called NAME (the app's
                            rider: its slot is read from the roster), not at everyone
  --seed N                  repeat a run exactly (default: from the clock)";

#[derive(Clone)]
pub struct Opts {
    url: String,
    riders: usize,
    route: Option<&'static BuiltInRoad>,
    code: Option<String>,
    private: bool,
    spread: bool,
    around_cm: u32,
    churn: u32,
    seconds: u64,
    ramp: u32,
    measure_pid: Option<u32>,
    fake_ips: bool,
    reactions: bool,
    react_to: Option<String>,
    seed: u64,
}

fn parse() -> Result<Opts, String> {
    let mut o = Opts {
        url: "ws://127.0.0.1:9100/v1".into(),
        riders: 100,
        route: None,
        code: None,
        private: false,
        spread: false,
        around_cm: 0,
        churn: 0,
        seconds: 0,
        ramp: 200,
        measure_pid: None,
        fake_ips: true,
        reactions: false,
        react_to: None,
        seed: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a} needs a value"));
        let num = |s: String| s.parse::<u64>().map_err(|_| format!("{a}: not a number"));
        match a.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "--url" => o.url = val()?,
            "--riders" => o.riders = num(val()?)? as usize,
            "--route" => {
                let id = val()?;
                o.route = Some(
                    BUILT_IN_ROADS
                        .iter()
                        .find(|r| r.id == id)
                        .ok_or(format!("unknown route {id} (try --help)"))?,
                );
            }
            "--code" => {
                let c = val()?;
                o.code = Some(parse_code(&c).ok_or("--code is not a ride code (like K7M-4PX)")?);
            }
            "--private" => o.private = true,
            "--layout" => match val()?.as_str() {
                "bunch" => o.spread = false,
                "spread" => o.spread = true,
                _ => return Err("--layout is bunch or spread".into()),
            },
            "--around-km" => {
                let km: f64 = val()?.parse().map_err(|_| "--around-km: not a number")?;
                o.around_cm = (km.max(0.0) * 100_000.0) as u32;
            }
            "--churn" => o.churn = num(val()?)? as u32,
            "--seconds" => o.seconds = num(val()?)?,
            "--ramp" => o.ramp = (num(val()?)? as u32).max(1),
            "--measure-pid" => o.measure_pid = Some(num(val()?)? as u32),
            "--no-fake-ips" => o.fake_ips = false,
            "--reactions" => o.reactions = true,
            "--react-to" => o.react_to = Some(val()?),
            "--seed" => o.seed = num(val()?)?,
            other => return Err(format!("unknown argument {other} (try --help)")),
        }
    }
    if o.riders == 0 {
        return Err("--riders must be at least 1".into());
    }
    if o.react_to.is_some() && !o.reactions {
        return Err("--react-to needs --reactions".into());
    }
    if o.private && o.code.is_some() {
        return Err("--private starts a new ride; --code joins one: not both".into());
    }
    if o.code.is_none() && o.route.is_none() {
        o.route = Some(&BUILT_IN_ROADS[0]);
    }
    Ok(o)
}

/// A small, repeatable random number generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn normal(&mut self) -> f64 {
        let (u, v) = (self.f().max(1e-12), self.f());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

const FIRST: [&str; 40] = [
    "Alex", "Sam", "Jordan", "Casey", "Riley", "Morgan", "Taylor", "Jamie", "Robin", "Quinn",
    "Avery", "Drew", "Kai", "Noor", "Eli", "Maya", "Leo", "Zoe", "Finn", "Ivy", "Hugo", "Nina",
    "Omar", "Lena", "Theo", "Rosa", "Axel", "Tess", "Ravi", "Mei", "Joao", "Anya", "Ben", "Cleo",
    "Dan", "Eva", "Gus", "Hana", "Ivan", "Jess",
];
const LAST: [&str; 30] = [
    "Rider",
    "Cyclist",
    "Wheels",
    "Spinner",
    "Climber",
    "Sprinter",
    "Rouleur",
    "Domestique",
    "Peloton",
    "Breakaway",
    "Grimpeur",
    "Drafter",
    "Pedaller",
    "Cadence",
    "Kilometre",
    "Tailwind",
    "Headwind",
    "Lanterne",
    "Maillot",
    "Chainring",
    "Bidon",
    "Musette",
    "Echelon",
    "Paceline",
    "Attacker",
    "Flyer",
    "Stayer",
    "Roadie",
    "Tourer",
    "Gravel",
];

/// A generic name that passes the relay's checks, long ones included.
fn name(rng: &mut Rng, n: usize) -> String {
    for _ in 0..8 {
        let f = FIRST[rng.below(FIRST.len())];
        let l = LAST[rng.below(LAST.len())];
        let s = match rng.below(6) {
            0 => format!("{f} {l}"),
            1 => format!("{f}_{l}{}", rng.below(100)),
            2 => format!("{f}.{l}"),
            3 => format!("{f} {l}-{}", rng.below(1000)),
            4 => format!("{f}{}", rng.below(10000)),
            _ => format!("{f} {l} {}", rng.below(100)),
        };
        let s: String = s.chars().take(24).collect();
        if check_name(&s).is_ok() {
            return s;
        }
    }
    fallback_name(n as u32)
}

fn rgb(rng: &mut Rng) -> [u8; 3] {
    [
        rng.below(256) as u8,
        rng.below(256) as u8,
        rng.below(256) as u8,
    ]
}

fn kit(rng: &mut Rng) -> Kit {
    Kit {
        jersey: rgb(rng),
        helmet: rgb(rng),
        gloves: rgb(rng),
        socks: rgb(rng),
        shoes: rgb(rng),
        bottle: rgb(rng),
        frame: rgb(rng),
        bike: rng.below(3) as u8,
        club: 0,
        design: rng.below(10) as u8,
        second: rgb(rng),
        wheels: Some(rng.below(4) as u8),
        workout: false,
    }
}

/// Flat-road speed (m/s) for a power (W): drag and rolling resistance.
fn speed_for(power_w: f64, mass_kg: f64) -> f64 {
    let (cda, rho, crr, g) = (0.32, 1.226, 0.004, 9.81);
    let mut v = 8.0;
    for _ in 0..20 {
        let f = 0.5 * rho * cda * v * v * v + crr * mass_kg * g * v - power_w;
        let d = 1.5 * rho * cda * v * v + crr * mass_kg * g;
        v = (v - f / d).max(0.5);
    }
    v
}

#[derive(Default)]
struct Stats {
    connected: AtomicI64,
    msgs_in: AtomicU64,
    bytes_in: AtomicU64,
    msgs_out: AtomicU64,
    bytes_out: AtomicU64,
    snapshots: AtomicU64,
    joins: AtomicU64,
    drops: AtomicU64,
    churned: AtomicU64,
    pauses: AtomicU64,
    attacks: AtomicU64,
    reactions_out: AtomicU64,
    reactions_in: AtomicU64,
    /// By reject code; slot 0 counts connections that could not be made.
    rejects: [AtomicU64; 16],
    churn_tokens: AtomicU32,
    stop: AtomicBool,
    /// Gaps between one rider's snapshots, in ms, to see how steady 2 Hz is.
    gaps: Mutex<Vec<u16>>,
}

/// The road everyone rides: known up front for a route, learned from the
/// first Joined for a private code.
struct Road {
    place: RoutePlace,
}

/// What the riders learn as they go: the road, and for --private the code
/// the server issued.
#[derive(Default)]
struct Table {
    road: OnceCell<Road>,
    code: OnceCell<String>,
}

struct Identity {
    install_id: u64,
    name: String,
    kit: Kit,
    ftp: f64,
    mass: f64,
    skill: f64,
}

fn identity(rng: &mut Rng, n: usize) -> Identity {
    let u = (rng.f() + rng.f()) / 2.0;
    Identity {
        install_id: rng.next() | 1,
        name: name(rng, n),
        kit: kit(rng),
        ftp: 110.0 + 240.0 * u.powf(1.3),
        mass: rng.range(55.0, 95.0),
        skill: rng.f(),
    }
}

/// How a session ended.
enum End {
    /// The connection went away: come back as the same rider.
    Dropped,
    /// Left on purpose, to be replaced by someone new.
    Churned,
    Stop,
}

async fn bot(index: usize, o: Arc<Opts>, st: Arc<Stats>, table: Arc<Table>) {
    let mut rng = Rng::new(o.seed ^ (index as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    tokio::time::sleep(Duration::from_millis(index as u64 * 1000 / o.ramp as u64)).await;
    let mut id = identity(&mut rng, index);
    // Where this rider sits to begin with (once the road is known).
    let mut offset: Option<u32> = None;
    while !st.stop.load(Relaxed) {
        match session(index, &o, &st, &table, &id, &mut offset, &mut rng).await {
            End::Stop => return,
            End::Dropped => {
                st.drops.fetch_add(1, Relaxed);
                let wait = rng.range(2.0, 10.0);
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            }
            End::Churned => {
                st.churned.fetch_add(1, Relaxed);
                tokio::time::sleep(Duration::from_secs_f64(rng.range(1.0, 3.0))).await;
                id = identity(&mut rng, index);
                offset = None;
            }
        }
    }
}

fn fake_ip(index: usize, salt: u64) -> String {
    let i = index as u32 + 1;
    format!(
        "10.{}.{}.{}",
        (salt % 200) as u8 + 20,
        (i >> 8) & 255,
        i & 255
    )
}

/// Connects, says Hello, joins, and rides until something ends it.
async fn session(
    index: usize,
    o: &Opts,
    st: &Stats,
    table: &Table,
    id: &Identity,
    offset: &mut Option<u32>,
    rng: &mut Rng,
) -> End {
    let mut req = match o.url.as_str().into_client_request() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("relay-bots: bad --url: {e}");
            st.stop.store(true, Relaxed);
            return End::Stop;
        }
    };
    if o.fake_ips {
        if let Ok(v) = fake_ip(index, o.seed).parse() {
            req.headers_mut().insert("x-forwarded-for", v);
        }
    }
    let mut ws = match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => ws,
        Err(e) => {
            if matches!(e, tokio_tungstenite::tungstenite::Error::Url(_)) {
                eprintln!("relay-bots: {e} (this tool speaks plain ws:// only)");
                st.stop.store(true, Relaxed);
                return End::Stop;
            }
            st.rejects[0].fetch_add(1, Relaxed);
            return End::Dropped;
        }
    };
    macro_rules! send {
        ($c:expr) => {{
            let b = $c.encode().expect("a message we built is valid");
            st.msgs_out.fetch_add(1, Relaxed);
            st.bytes_out.fetch_add(b.len() as u64 + 6, Relaxed);
            ws.send(Message::Binary(b.into())).await.is_ok()
        }};
    }
    if !send!(Client::Hello(Hello::new(
        id.install_id,
        &id.name,
        Some(id.kit)
    ))) {
        return End::Dropped;
    }
    // Welcome, or why not.
    match next_server(&mut ws, st).await {
        Some(Server::Welcome(_)) => {}
        Some(Server::Reject(r)) => {
            let wait = (r.retry_after as f64).max(5.0) + rng.range(0.0, 5.0);
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            return End::Dropped;
        }
        _ => return End::Dropped,
    }

    // What to ask for. A code joins that room only (the server never makes a
    // room for a key); --private has the first rider ask the server to make
    // one, and the rest join by the code it issued.
    let place_of = |r: &BuiltInRoad| RoutePlace {
        fingerprint: r.fingerprint,
        span_cm: r.span_cm,
        is_loop: r.is_loop,
        route_ref: Some(RouteRef::BuiltIn {
            id: r.id.into(),
            reversed: false,
        }),
    };
    let by_key = |key: String, place: Place| Join {
        room_kind: room::PRIVATE,
        key,
        place,
    };
    if let Some(r) = o.route {
        let _ = table.road.set(Road { place: place_of(r) });
    }
    let creating = o.private && index == 0 && table.code.get().is_none();
    let join = match (&o.code, o.route) {
        (Some(code), None) => by_key(code.clone(), Place::None),
        (Some(code), Some(r)) => by_key(code.clone(), Place::Route(place_of(r))),
        (None, Some(r)) if creating => by_key(String::new(), Place::Route(place_of(r))),
        (None, Some(_)) if o.private => {
            // Wait for the first rider to be given the code.
            let mut waited = 0;
            let code = loop {
                if let Some(c) = table.code.get() {
                    break c.clone();
                }
                waited += 1;
                if waited > 300 || st.stop.load(Relaxed) {
                    return End::Stop;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            };
            by_key(code, Place::None)
        }
        (None, Some(r)) => Join {
            room_kind: room::OPEN_ROAD,
            key: String::new(),
            place: Place::Route(place_of(r)),
        },
        (None, None) => return End::Stop,
    };
    if !send!(Client::Join(join)) {
        return End::Dropped;
    }
    let joined = loop {
        match next_server(&mut ws, st).await {
            Some(Server::Joined(j)) => break j,
            Some(Server::Reject(r)) => {
                if r.code == reject::NO_SUCH_ROOM {
                    eprintln!("relay-bots: no ride with that code: open a private ride in the app first, or use --private to start one");
                    st.stop.store(true, Relaxed);
                    return End::Stop;
                }
                if r.code == reject::WRONG_ROUTE {
                    eprintln!(
                        "relay-bots: that ride is on another road: leave out --route to ride it"
                    );
                    st.stop.store(true, Relaxed);
                    return End::Stop;
                }
                // Room full and the like: try again in a while.
                tokio::time::sleep(Duration::from_secs_f64(10.0 + rng.range(0.0, 10.0))).await;
                return End::Dropped;
            }
            Some(_) => continue,
            None => return End::Dropped,
        }
    };
    st.joins.fetch_add(1, Relaxed);
    st.connected.fetch_add(1, Relaxed);
    let _on = Connected(st);
    if let Place::Route(p) = &joined.place {
        let _ = table.road.set(Road { place: p.clone() });
    }
    if creating && table.code.set(joined.room_key.clone()).is_ok() {
        println!(
            "relay-bots: private ride made. Code: {}",
            format_code(&joined.room_key).unwrap_or_default()
        );
    }
    let Some(road) = table.road.get() else {
        return End::Dropped;
    };
    let (span, is_loop) = (road.place.span_cm, road.place.is_loop);

    // Starting spot: round the centre in a bunch, or anywhere on the road.
    let start = *offset.get_or_insert_with(|| {
        if o.spread {
            ((index as u64 * span as u64 / o.riders as u64) as u32 + rng.below(20_000) as u32)
                % span.max(1)
        } else {
            // About 8 m of spread per square root of riders.
            let spread_cm = (o.riders as f64).sqrt() * 800.0;
            move_along(
                o.around_cm.min(span),
                (rng.normal() * spread_cm) as i64,
                span,
                is_loop,
            )
        }
    });
    let mut pos = start;
    let mut seq: u16 = rng.below(60000) as u16;
    let pack_v = 8.0 + rng.f(); // m/s, about 30 km/h
    let own_v = speed_for(0.7 * id.ftp, id.mass);
    let mut effort = rng.range(0.55, 0.78); // sitting in
    let mut attack_until: Option<Instant> = None;
    let mut pause_until: Option<Instant> = None;
    let mut last_snapshot: Option<Instant> = None;
    let mut next_state = Instant::now() + Duration::from_millis(rng.below(500) as u64);
    let mut last_tick = Instant::now();
    let mut next_ping = Instant::now() + Duration::from_secs(5);
    // Who is who, for the reactions this rider prints and aims.
    let mut names: HashMap<u16, String> = if o.reactions {
        joined
            .riders
            .iter()
            .map(|e| (e.slot, e.name.clone()))
            .collect()
    } else {
        HashMap::new()
    };
    let mut next_react = Instant::now() + Duration::from_secs_f64(rng.range(5.0, 40.0));
    let mut next_paused_send = Instant::now();
    let mut vanish = false;
    let deadline = (o.seconds > 0).then(|| Instant::now() + Duration::from_secs(o.seconds));
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            m = ws.next() => match m {
                Some(Ok(Message::Binary(b))) => {
                    let now = Instant::now();
                    st.msgs_in.fetch_add(1, Relaxed);
                    st.bytes_in.fetch_add(b.len() as u64 + if b.len() < 126 { 2 } else { 4 }, Relaxed);
                    match Server::decode(&b) {
                        Ok(Server::Snapshot { .. }) => {
                            st.snapshots.fetch_add(1, Relaxed);
                            if let Some(t) = last_snapshot {
                                let gap = now.duration_since(t).as_millis().min(65535) as u16;
                                st.gaps.lock().unwrap_or_else(|e| e.into_inner()).push(gap);
                            }
                            last_snapshot = Some(now);
                        }
                        Ok(Server::Reject(r)) => {
                            st.rejects[(r.code as usize).min(15)].fetch_add(1, Relaxed);
                        }
                        Ok(Server::RiderJoined(e)) => {
                            names.insert(e.slot, e.name);
                        }
                        Ok(Server::RiderLeft { slot, .. }) => {
                            names.remove(&slot);
                        }
                        Ok(Server::Reaction { slot, kind, target }) => {
                            st.reactions_in.fetch_add(1, Relaxed);
                            if o.reactions {
                                println!(
                                    "relay-bots: {} got reaction {kind} from {} (target {})",
                                    id.name,
                                    names.get(&slot).map_or("?", |n| n.as_str()),
                                    if target == reaction::EVERYONE {
                                        "everyone".to_string()
                                    } else {
                                        names.get(&target).cloned().unwrap_or_else(|| target.to_string())
                                    }
                                );
                            }
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
                _ => return End::Dropped,
            },
            _ = tick.tick() => {
                let now = Instant::now();
                if st.stop.load(Relaxed) || deadline.is_some_and(|d| now >= d) {
                    let _ = send!(Client::Leave { reason: 0 });
                    let _ = ws.close(None).await;
                    return End::Stop;
                }
                if vanish {
                    return End::Dropped; // gone with no goodbye
                }
                // Churn: one waiting token is taken by whoever ticks first.
                if st.churn_tokens.load(Relaxed) > 0
                    && st.churn_tokens.try_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok()
                {
                    let _ = send!(Client::Leave { reason: 0 });
                    let _ = ws.close(None).await;
                    return End::Churned;
                }
                if o.reactions && now >= next_react {
                    next_react = now + Duration::from_secs_f64(rng.range(20.0, 40.0));
                    let target = o
                        .react_to
                        .as_ref()
                        .and_then(|n| names.iter().find(|(_, v)| *v == n).map(|(s, _)| *s))
                        .unwrap_or(reaction::EVERYONE);
                    let kind = 1 + rng.below(reaction::LAST as usize) as u8;
                    st.reactions_out.fetch_add(1, Relaxed);
                    if !send!(Client::React { kind, target }) { return End::Dropped; }
                }
                if now >= next_ping {
                    next_ping = now + Duration::from_secs(5);
                    if !send!(Client::Ping { echo: seq as u32 }) { return End::Dropped; }
                }
                if now < next_state { continue; }
                let dt = now.duration_since(last_tick).as_secs_f64();
                last_tick = now;
                // Chances below are per rider per minute, at 2 Hz.
                let per_tick = 0.5 / 60.0;
                let paused = pause_until.is_some_and(|t| now < t);
                if !paused {
                    pause_until = None;
                }
                if !paused && attack_until.is_none() {
                    let r = rng.f();
                    let attack = 0.04 * (1.0 - id.skill * 0.5);
                    if r < 0.02 * per_tick {
                        pause_until = Some(now + Duration::from_secs_f64(rng.range(5.0, 30.0)));
                        st.pauses.fetch_add(1, Relaxed);
                    } else if r < 0.03 * per_tick {
                        vanish = true;
                    } else if r < (0.03 + attack) * per_tick {
                        attack_until = Some(now + Duration::from_secs_f64(rng.range(15.0, 40.0)));
                        st.attacks.fetch_add(1, Relaxed);
                    }
                }
                if attack_until.is_some_and(|t| now >= t) {
                    attack_until = None;
                    effort = rng.range(0.5, 0.75);
                }
                let (speed, power, flags) = if paused {
                    (0.0, 0.0, flag::PAUSED)
                } else if attack_until.is_some() {
                    let p = id.ftp * rng.range(1.2, 1.7);
                    let v = if o.spread { speed_for(p, id.mass) } else { pack_v * rng.range(1.15, 1.3) };
                    (v, p, 0)
                } else {
                    // Sitting in: a little wander round the target.
                    effort = (effort + rng.normal() * 0.01).clamp(0.45, 0.85);
                    let v = if o.spread { own_v } else { pack_v };
                    (v * (1.0 + (effort - 0.65) * 0.1), id.ftp * effort, 0)
                };
                pos = move_along(pos, (speed * 100.0 * dt) as i64, span, is_loop);
                // A steady 2 Hz, not 500 ms after whenever this tick came.
                next_state = (next_state + Duration::from_millis(500)).max(now);
                // Paused riders send every 5 s.
                if paused {
                    if now < next_paused_send { continue; }
                    next_paused_send = now + Duration::from_secs(5);
                }
                seq = seq.wrapping_add(1);
                let s = State {
                    seq,
                    flags,
                    up_ms: 0,
                    segment: 0,
                    offset_cm: pos,
                    speed_cms: (speed * 100.0).min(3000.0) as u16,
                    power_w: power.min(2500.0) as u16,
                };
                if !send!(Client::State(s)) { return End::Dropped; }
            }
        }
    }
}

/// Counts a rider as connected until the session ends, however it ends.
struct Connected<'a>(&'a Stats);
impl Drop for Connected<'_> {
    fn drop(&mut self) {
        self.0.connected.fetch_sub(1, Relaxed);
    }
}

async fn next_server<S>(ws: &mut S, st: &Stats) -> Option<Server>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(10), ws.next()).await {
            Ok(Some(Ok(Message::Binary(b)))) => {
                st.msgs_in.fetch_add(1, Relaxed);
                st.bytes_in.fetch_add(b.len() as u64 + 2, Relaxed);
                let s = Server::decode(&b).ok()?;
                if let Server::Reject(r) = &s {
                    st.rejects[(r.code as usize).min(15)].fetch_add(1, Relaxed);
                }
                return Some(s);
            }
            Ok(Some(Ok(_))) => continue,
            _ => return None,
        }
    }
}

// ---- the relay's own CPU and memory, read from outside ----

/// (total CPU seconds, memory now in bytes, peak memory in bytes)
fn process_sample(pid: u32) -> Option<(f64, u64, u64)> {
    #[cfg(windows)]
    {
        let script = format!(
            "$p=Get-Process -Id {pid} -ErrorAction Stop;\
             [string]::Join(' ',@($p.TotalProcessorTime.TotalSeconds.ToString([cultureinfo]::InvariantCulture),$p.WorkingSet64,$p.PeakWorkingSet64))"
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut it = text.split_whitespace();
        Some((
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
        ))
    }
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // Fields after the ")" that ends the command name: utime and stime
        // are the 12th and 13th of them.
        let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks = rest.get(11)?.parse::<f64>().ok()? + rest.get(12)?.parse::<f64>().ok()?;
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let kb = |key: &str| -> Option<u64> {
            let line = status.lines().find(|l| l.starts_with(key))?;
            Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024)
        };
        Some((ticks / 100.0, kb("VmRSS:")?, kb("VmHWM:")?))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=,time=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut it = text.split_whitespace();
        let rss = it.next()?.parse::<u64>().ok()? * 1024;
        let mut secs = 0.0;
        for part in it.next()?.split(':') {
            secs = secs * 60.0 + part.parse::<f64>().ok()?;
        }
        Some((secs, rss, rss))
    }
}

type Sample = (Instant, f64, u64, u64);
/// When everyone was in, the counters then, and how many process samples there were.
type Steady = (Instant, (u64, u64, u64, u64), usize);

pub async fn main() {
    let o = match parse() {
        Ok(o) => Arc::new(o),
        Err(e) => {
            eprintln!("relay-bots: {e}");
            std::process::exit(2);
        }
    };
    let st = Arc::new(Stats::default());
    let table = Arc::new(Table::default());
    let what = match (&o.route, &o.code) {
        (_, Some(c)) => format!("private ride {}", format_code(c).unwrap_or_default()),
        (Some(r), None) if o.private => format!("a new private ride on {}", r.id),
        (Some(r), None) => format!("open road {}", r.id),
        _ => String::new(),
    };
    println!(
        "relay-bots: {} riders on {what}, {} layout, against {}",
        o.riders,
        if o.spread { "spread" } else { "bunch" },
        o.url
    );
    for i in 0..o.riders {
        tokio::spawn(bot(i, o.clone(), st.clone(), table.clone()));
    }
    if o.churn > 0 {
        let st = st.clone();
        let every = Duration::from_secs_f64(60.0 / o.churn as f64);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                st.churn_tokens.fetch_add(1, Relaxed);
            }
        });
    }
    // The relay's CPU and memory, sampled every few seconds.
    let samples: Arc<Mutex<Vec<Sample>>> = Arc::new(Mutex::new(Vec::new()));
    if let Some(pid) = o.measure_pid {
        let samples = samples.clone();
        tokio::spawn(async move {
            loop {
                let got = tokio::task::spawn_blocking(move || process_sample(pid))
                    .await
                    .ok()
                    .flatten();
                if let Some((cpu, rss, peak)) = got {
                    let mut s = samples.lock().unwrap_or_else(|e| e.into_inner());
                    s.push((Instant::now(), cpu, rss, peak));
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }

    let started = Instant::now();
    let mut prev = (0u64, 0u64, 0u64, 0u64);
    let mut line = tokio::time::interval(Duration::from_secs(1));
    let mut steady: Option<Steady> = None;
    loop {
        tokio::select! {
            _ = line.tick() => {}
            _ = tokio::signal::ctrl_c() => { st.stop.store(true, Relaxed); break; }
        }
        let t = started.elapsed().as_secs();
        let cur = (
            st.msgs_in.load(Relaxed),
            st.bytes_in.load(Relaxed),
            st.msgs_out.load(Relaxed),
            st.bytes_out.load(Relaxed),
        );
        let mut rejects = String::new();
        for (code, n) in st.rejects.iter().enumerate() {
            let n = n.load(Relaxed);
            if n > 0 {
                let what = if code == 0 {
                    "no-connect".to_string()
                } else {
                    format!("code-{code}")
                };
                rejects += &format!(" {what}={n}");
            }
        }
        let mut relay = String::new();
        {
            let s = samples.lock().unwrap_or_else(|e| e.into_inner());
            if s.len() >= 2 {
                let (a, b) = (s[s.len() - 2], s[s.len() - 1]);
                let dt = b.0.duration_since(a.0).as_secs_f64().max(0.001);
                relay = format!(
                    " | relay cpu {:.0}% mem {:.0} MB",
                    (b.1 - a.1) / dt * 100.0,
                    b.2 as f64 / 1e6
                );
            }
        }
        println!(
            "t={t:>4}s riders={:>5} | in {:>6} msg/s {:>8.1} kB/s | out {:>5} msg/s {:>7.1} kB/s | rejects:{}{relay}",
            st.connected.load(Relaxed),
            cur.0 - prev.0,
            (cur.1 - prev.1) as f64 / 1000.0,
            cur.2 - prev.2,
            (cur.3 - prev.3) as f64 / 1000.0,
            if rejects.is_empty() { " none".into() } else { rejects },
        );
        // Steady-state figures count from the first moment everyone is in.
        if steady.is_none() && st.connected.load(Relaxed) as usize >= o.riders {
            let n = samples.lock().unwrap_or_else(|e| e.into_inner()).len();
            steady = Some((Instant::now(), cur, n));
            st.gaps.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        prev = cur;
        if st.stop.load(Relaxed) || (o.seconds > 0 && t >= o.seconds + 2) {
            break;
        }
    }
    summary(&o, &st, steady, &samples);
}

fn summary(o: &Opts, st: &Stats, steady: Option<Steady>, samples: &Mutex<Vec<Sample>>) {
    println!("\n--- summary (a dev PC, not the CX22) ---");
    let Some((t0, c0, s0)) = steady else {
        println!("the riders never all connected: no steady-state figures");
        return;
    };
    let secs = t0.elapsed().as_secs_f64().max(1.0);
    let (mi, bi, mo, bo) = (
        st.msgs_in.load(Relaxed) - c0.0,
        st.bytes_in.load(Relaxed) - c0.1,
        st.msgs_out.load(Relaxed) - c0.2,
        st.bytes_out.load(Relaxed) - c0.3,
    );
    let n = o.riders as f64;
    println!("steady state over {secs:.0} s with {} riders:", o.riders);
    println!(
        "  relay out (to riders): {:.0} msg/s, {:.1} kB/s in all = {:.2} kB/s per rider (WebSocket frames, no TCP/IP headers)",
        mi as f64 / secs,
        bi as f64 / secs / 1000.0,
        bi as f64 / secs / 1000.0 / n
    );
    println!(
        "  relay in (from riders): {:.0} msg/s, {:.1} kB/s in all = {:.3} kB/s per rider",
        mo as f64 / secs,
        bo as f64 / secs / 1000.0,
        bo as f64 / secs / 1000.0 / n
    );
    let mut gaps = st.gaps.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !gaps.is_empty() {
        gaps.sort_unstable();
        let p = |q: f64| gaps[((gaps.len() - 1) as f64 * q) as usize];
        println!(
            "  gap between a rider's snapshots (end to end, includes this tool's own delays): p50 {} ms, p99 {} ms, max {} ms (2 Hz = 500 ms)",
            p(0.5),
            p(0.99),
            gaps[gaps.len() - 1]
        );
    }
    let s = samples.lock().unwrap_or_else(|e| e.into_inner());
    if s.len() > s0 + 1 {
        let (a, b) = (s[s0], s[s.len() - 1]);
        let dt = b.0.duration_since(a.0).as_secs_f64();
        let peak = s.iter().map(|x| x.3).max().unwrap_or(0);
        if dt > 0.0 {
            println!(
                "  relay process: CPU {:.1}% of one core on average, memory {:.1} MB at the end, {:.1} MB peak",
                (b.1 - a.1) / dt * 100.0,
                b.2 as f64 / 1e6,
                peak as f64 / 1e6
            );
        }
    }
    let rejects: BTreeMap<usize, u64> = st
        .rejects
        .iter()
        .enumerate()
        .map(|(i, n)| (i, n.load(Relaxed)))
        .filter(|(_, n)| *n > 0)
        .collect();
    println!(
        "  joins {} drops-and-returns {} churned {} pauses {} attacks {} reactions out {} in {} snapshots {} rejects {:?}",
        st.joins.load(Relaxed),
        st.drops.load(Relaxed),
        st.churned.load(Relaxed),
        st.pauses.load(Relaxed),
        st.attacks.load(Relaxed),
        st.reactions_out.load(Relaxed),
        st.reactions_in.load(Relaxed),
        st.snapshots.load(Relaxed),
        rejects
    );
}
