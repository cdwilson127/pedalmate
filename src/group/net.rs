//! The network thread: one std thread with a blocking WebSocket to a relay.
//! It is not part of the Bluetooth runtime, so the network can never delay
//! the trainer. The app hands it the latest state of the ride (a slot, not
//! a queue) and drains the events it sends back on a bounded channel.
//!
//! * It says Hello, joins the open road, then sends State at 2 Hz (every
//!   5 s while paused) and a Ping every 5 s.
//! * It reads Welcome, Joined, Snapshot and the rider changes and sends them
//!   on as small structs. Nothing is stored here.
//! * A lost connection is retried after 1, 2, 4, 8, 16 and then 30 s (each
//!   ±20%). The relay gives the same slot back to the same install.
//! * A dead socket is found by silence (sleep and wake drop sockets without
//!   telling anyone) or by the wall clock jumping between two passes.
//! * It wakes at least every 100 ms, never spins, and its time is counted
//!   (`Handle::cpu_ns`) so a benchmark can report it.
//!
//! TLS is rustls with the ring provider and bundled roots (never aws-lc-rs,
//! never the system store). Plain `ws://` is allowed to this computer and
//! to private networks, for trying a relay out and for self-hosting.

use super::me::Me;
use relay_wire::{
    feature, flag, leave, reject, room, Client, Hello, Join, Kit, Place, RoomCount, RoomInfo,
    RosterEntry, Server, SnapshotEntry, State, VERSION,
};
use std::io;
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{client_tls_with_config, Connector, Message, WebSocket};

/// How often the thread looks round when nothing arrives.
const TICK: Duration = Duration::from_millis(100);
/// State while riding, and while paused.
const STATE_EVERY: Duration = Duration::from_millis(500);
const STATE_EVERY_PAUSED: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(5);
/// Nothing at all from the server for this long: the socket is dead.
pub const DEAD_AFTER: Duration = Duration::from_secs(10);
/// Two passes of the loop this far apart (by the wall clock): the computer
/// slept.
pub const SLEEP_GAP: Duration = Duration::from_secs(15);
/// The relay takes one SetKit in ten seconds.
const KIT_EVERY: Duration = Duration::from_secs(10);
/// A relay sends counts for 5 minutes after ListRooms: ask again before then.
const LIST_EVERY: Duration = Duration::from_secs(240);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Events waiting for the app: if the app stops listening for this many,
/// snapshots are dropped (the next is half a second away) and anything else
/// means start again from a fresh roster.
const EVENT_QUEUE: usize = 512;
/// Reactions waiting to be sent, and how long one may wait.
const MAX_OUTBOX: usize = 4;
const OUTBOX_STALE: Duration = Duration::from_secs(3);

/// Too long without hearing from the server.
pub fn looks_dead(silent_for: Duration) -> bool {
    silent_for > DEAD_AFTER
}

/// Whether the wall clock moved on further than a pass of the loop can
/// explain (the computer slept). A clock set back is not a sleep.
pub fn woke_from_sleep(before: SystemTime, now: SystemTime) -> bool {
    now.duration_since(before).is_ok_and(|gap| gap > SLEEP_GAP)
}

// ---------------------------------------------------------------- address

/// The relay to ride with, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerUrl {
    /// Whole and normal: `wss://host/v1`.
    pub text: String,
    host: String,
    port: u16,
    tls: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlError {
    Empty,
    BadScheme,
    BadHost,
    /// `ws://` to somewhere that is not this computer or a private network.
    PlainNotLocal,
}

impl UrlError {
    pub fn message(self) -> &'static str {
        match self {
            UrlError::Empty => "No server set",
            UrlError::BadScheme => "Start the address with wss:// (or leave that out)",
            UrlError::BadHost => "That isn't an address I can use",
            UrlError::PlainNotLocal => {
                "ws:// is only for this computer or a private network: use wss://"
            }
        }
    }
}

/// This computer, or a private network (where a self-hosted relay may be
/// reached without TLS).
fn is_private_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") {
        return true;
    }
    match h.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local(),
        Ok(IpAddr::V6(a)) => {
            a.is_loopback()
                // Unique local (fc00::/7) and link-local (fe80::/10).
                || a.segments()[0] & 0xfe00 == 0xfc00
                || a.segments()[0] & 0xffc0 == 0xfe80
        }
        Err(_) => false,
    }
}

/// `wss://relay.example.com`, `relay.example.com` (wss assumed),
/// `ws://127.0.0.1:9100/v1`. The path is `/v1` unless one is given.
pub fn parse_server(text: &str) -> Result<ServerUrl, UrlError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(UrlError::Empty);
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => ("wss".to_string(), text),
    };
    let tls = match scheme.as_str() {
        "wss" => true,
        "ws" => false,
        _ => return Err(UrlError::BadScheme),
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/v1"),
    };
    if authority.is_empty()
        || authority.contains('@')
        || path.contains(char::is_whitespace)
        || authority.contains(char::is_whitespace)
    {
        return Err(UrlError::BadHost);
    }
    let default_port = if tls { 443 } else { 80 };
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        // [::1] or [::1]:9100
        let (host, after) = inner.split_once(']').ok_or(UrlError::BadHost)?;
        let port = match after {
            "" => default_port,
            a => a
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .ok_or(UrlError::BadHost)?,
        };
        (host.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>().map_err(|_| UrlError::BadHost)?,
            ),
            None => (authority.to_string(), default_port),
        }
    };
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !host_ok || port == 0 {
        return Err(UrlError::BadHost);
    }
    if !tls && !is_private_host(&host) {
        return Err(UrlError::PlainNotLocal);
    }
    let shown_host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    Ok(ServerUrl {
        text: format!(
            "{}://{shown_host}:{port}{path}",
            if tls { "wss" } else { "ws" }
        ),
        host,
        port,
        tls,
    })
}

// ---------------------------------------------------------------- backoff

/// How long to wait before the next try: 1, 2, 4, 8, 16, then 30 seconds,
/// each ±20% so a restarted relay is not met by everyone at once.
#[derive(Debug, Clone)]
pub struct Backoff {
    step: usize,
    rng: u64,
}

const BACKOFF_SECS: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 30.0];

impl Backoff {
    pub fn new(seed: u64) -> Backoff {
        // Mixed (splitmix64), so nearby seeds do not give nearby waits.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Backoff {
            step: 0,
            rng: (z ^ (z >> 31)) | 1,
        }
    }

    /// 0.0 to 1.0 (xorshift).
    fn unit(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn next_delay(&mut self) -> Duration {
        let base = BACKOFF_SECS[self.step.min(BACKOFF_SECS.len() - 1)];
        self.step += 1;
        Duration::from_secs_f64(base * (0.8 + 0.4 * self.unit()))
    }

    /// Connected and joined: start again from one second.
    pub fn reset(&mut self) {
        self.step = 0;
    }
}

// ---------------------------------------------------------------- the API

/// Where the connection is, as the thread sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The first try.
    Connecting,
    /// Was connected and is trying again.
    Reconnecting,
    /// Tried and could not get through.
    Unreachable,
    /// The server answered no (a `reject` code).
    Refused(u8),
}

/// What the thread tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A change of phase, with what went wrong, for the log.
    Link {
        phase: Phase,
        note: String,
    },
    Welcome {
        operator: String,
        /// What the server says it can do (`relay_wire::feature`).
        features: u32,
    },
    Joined {
        your_slot: u16,
        in_room: u16,
        riders: Vec<RosterEntry>,
        /// The private code, or empty.
        key: String,
    },
    RiderJoined(RosterEntry),
    RiderLeft {
        slot: u16,
        reason: u8,
    },
    /// A rider near you said something (`reaction` kind, and who it is for).
    Reaction {
        slot: u16,
        kind: u8,
        target: u16,
    },
    KitChanged {
        slot: u16,
        kit: Option<Kit>,
    },
    Snapshot {
        in_room: u16,
        riders: Vec<SnapshotEntry>,
    },
    /// The round trip to the relay, milliseconds.
    Rtt(f32),
    /// Riders on each busy open road (browsing only).
    Counts(Vec<RoomCount>),
    /// The answer to a lookup of a friend's code (browsing only).
    Room(RoomInfo),
    /// The server turned a lookup down (browsing only): a `reject` code.
    Rejected(u8),
}

/// Where you are and how hard you are riding: the latest, not a queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub segment: u16,
    pub offset_cm: u32,
    pub speed_cms: u16,
    pub power_w: u16,
    pub paused: bool,
    /// Riding against the forward road (the State flag's bit 2).
    pub reversed: bool,
}

/// Which room a ride joins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RoomAsk {
    /// The open road: anyone on this road.
    #[default]
    Open,
    /// A new private ride: the server makes the code.
    NewPrivate,
    /// A friend's private ride, by its code (plain form: lower case, no dash).
    Private(String),
}

impl RoomAsk {
    pub fn is_private(&self) -> bool {
        !matches!(self, RoomAsk::Open)
    }
}

/// What a connection is made from.
#[derive(Debug, Clone)]
pub struct Params {
    pub url: ServerUrl,
    pub me: Me,
    /// The road to ride on. `None`: only look, and ask for the room counts
    /// (Home's "riding now") and about a friend's code; no room is joined.
    pub place: Option<Place>,
    /// Which room on that road (ignored while only looking).
    pub ask: RoomAsk,
}

/// What the app can do to wake itself when something arrives.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    sample: Mutex<Option<(Sample, Instant)>>,
    kit: Mutex<Kit>,
    /// Reactions waiting to go (kind, target, asked at): at most a few, and
    /// ones that waited too long for a connection are dropped.
    outbox: Mutex<Vec<(u8, u16, Instant)>>,
    /// The private code: from the server once it has made one, so a lost
    /// connection comes back to the same ride and never makes a second.
    room_key: Mutex<String>,
    /// A friend's code to look up (browsing only), until it is sent.
    lookup: Mutex<Option<String>>,
    cpu_ns: AtomicU64,
    msgs_in: AtomicU64,
    bytes_in: AtomicU64,
    /// Connections opened (for tests, and the benchmark).
    connects: AtomicU64,
}

/// The app's end of the network thread. Dropping it says goodbye and lets
/// the thread go.
pub struct Handle {
    shared: Arc<Shared>,
    pub events: Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// What the thread has done so far.
#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    pub cpu_ns: u64,
    pub msgs_in: u64,
    pub bytes_in: u64,
    pub connects: u64,
}

impl Handle {
    pub fn spawn(params: Params, wake: Wake) -> io::Result<Handle> {
        let key = match &params.ask {
            RoomAsk::Private(code) => code.clone(),
            _ => String::new(),
        };
        let shared = Arc::new(Shared {
            kit: Mutex::new(params.me.kit),
            room_key: Mutex::new(key),
            ..Shared::default()
        });
        let (tx, events) = sync_channel(EVENT_QUEUE);
        let ctx = Ctx {
            params,
            shared: shared.clone(),
            tx,
            wake,
            started: Instant::now(),
        };
        let thread = std::thread::Builder::new()
            .name("group".into())
            .spawn(move || run(ctx))?;
        Ok(Handle {
            shared,
            events,
            thread: Some(thread),
        })
    }

    /// Where you are now (`None`: not riding, so nothing is sent).
    pub fn set_sample(&self, sample: Option<Sample>) {
        if let Ok(mut s) = self.shared.sample.lock() {
            *s = sample.map(|v| (v, Instant::now()));
        }
    }

    /// Ask which road a friend's code is on (a connection that only looks
    /// answers with `Event::Room`).
    pub fn lookup(&self, code: &str) {
        if let Ok(mut l) = self.shared.lookup.lock() {
            *l = Some(code.to_string());
        }
    }

    /// Say a reaction to the riders near you (`target` is a slot, or
    /// `reaction::EVERYONE`). Sent within a tenth of a second.
    pub fn react(&self, kind: u8, target: u16) {
        if let Ok(mut o) = self.shared.outbox.lock() {
            if o.len() < MAX_OUTBOX {
                o.push((kind, target, Instant::now()));
            }
        }
    }

    /// How you look now. The relay is told within ten seconds.
    pub fn set_kit(&self, kit: Kit) {
        if let Ok(mut k) = self.shared.kit.lock() {
            *k = kit;
        }
    }

    /// Say goodbye and wait (at most half a second) for it to be sent: for
    /// closing the app, so the relay lets the slot go at once.
    pub fn close(mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let end = Instant::now() + Duration::from_millis(500);
            while !t.is_finished() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub fn counts(&self) -> Counts {
        let s = &self.shared;
        Counts {
            cpu_ns: s.cpu_ns.load(Relaxed),
            msgs_in: s.msgs_in.load(Relaxed),
            bytes_in: s.bytes_in.load(Relaxed),
            connects: s.connects.load(Relaxed),
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
    }
}

// ------------------------------------------------------------- the thread

struct Ctx {
    params: Params,
    shared: Arc<Shared>,
    tx: SyncSender<Event>,
    wake: Wake,
    started: Instant,
}

enum Sent {
    Ok,
    /// The app is gone: stop.
    Gone,
    /// The app is not keeping up and an event that must not be lost was
    /// dropped: start again with a fresh roster.
    Overflow,
}

impl Ctx {
    fn stopped(&self) -> bool {
        self.shared.stop.load(Relaxed)
    }

    /// Hand an event to the app. A snapshot that finds the queue full is
    /// dropped; anything else lost means the app's picture is wrong.
    fn emit(&self, ev: Event) -> Sent {
        let droppable = matches!(
            ev,
            Event::Snapshot { .. } | Event::Rtt(_) | Event::Reaction { .. }
        );
        match self.tx.try_send(ev) {
            Ok(()) => {
                (self.wake)();
                Sent::Ok
            }
            Err(TrySendError::Full(_)) if droppable => Sent::Ok,
            Err(TrySendError::Full(_)) => Sent::Overflow,
            Err(TrySendError::Disconnected(_)) => Sent::Gone,
        }
    }

    fn note_cpu(&self) {
        if let Some(ns) = thread_cpu_ns() {
            self.shared.cpu_ns.store(ns, Relaxed);
        }
    }

    /// Wait, but go at once when told to stop.
    fn sleep(&self, mut d: Duration) {
        while !d.is_zero() && !self.stopped() {
            let step = d.min(TICK);
            std::thread::sleep(step);
            d -= step;
        }
    }
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

fn run(ctx: Ctx) {
    let mut backoff = Backoff::new(seed() ^ ctx.params.me.install_id);
    let mut tls = None;
    let (mut ever_joined, mut failures) = (false, 0u32);
    while !ctx.stopped() {
        if failures == 0 {
            let phase = if ever_joined {
                Phase::Reconnecting
            } else {
                Phase::Connecting
            };
            if let Sent::Gone = ctx.emit(Event::Link {
                phase,
                note: String::new(),
            }) {
                return;
            }
        }
        let out = session(&ctx, &mut tls);
        let (phase, note, wait_more) = match out.end {
            End::Stop => return,
            End::Refused { code, retry_after } => (
                Phase::Refused(code),
                format!("refused ({code})"),
                Duration::from_secs(retry_after as u64),
            ),
            End::Lost(why) => {
                // After a good session the first retry is quick; the label
                // stays "Reconnecting" for a few tries, then it says so.
                let phase = if out.joined || (ever_joined && failures < 3) {
                    Phase::Reconnecting
                } else {
                    Phase::Unreachable
                };
                (phase, why, Duration::ZERO)
            }
        };
        if out.joined {
            ever_joined = true;
            failures = 0;
            backoff.reset();
        } else {
            failures += 1;
        }
        if let Sent::Gone = ctx.emit(Event::Link { phase, note }) {
            return;
        }
        // A friend's ride that is not there, is full or is on another road
        // will not change by asking again.
        if let (Phase::Refused(code), true) = (phase, ctx.params.ask.is_private()) {
            if matches!(
                code,
                reject::NO_SUCH_ROOM | reject::ROOM_FULL | reject::WRONG_ROUTE
            ) {
                return;
            }
        }
        ctx.sleep(backoff.next_delay().max(wait_more));
    }
}

enum End {
    Stop,
    Lost(String),
    Refused { code: u8, retry_after: u16 },
}

struct Outcome {
    /// Got as far as being in the room.
    joined: bool,
    end: End,
}

fn lost(joined: bool, why: impl Into<String>) -> Outcome {
    Outcome {
        joined,
        end: End::Lost(why.into()),
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// TLS from rustls with ring and the bundled roots.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Whether a failure came from the secure connection (a network that
/// swaps certificates, a wrong clock) rather than the network itself.
fn is_tls_failure(e: &tungstenite::Error) -> bool {
    match e {
        tungstenite::Error::Tls(_) => true,
        tungstenite::Error::Io(io) => io
            .get_ref()
            .is_some_and(|inner| inner.is::<rustls::Error>()),
        _ => false,
    }
}

/// The TCP connection and the WebSocket on it, handshake done.
fn open(url: &ServerUrl, tls: &mut Option<Arc<rustls::ClientConfig>>) -> Result<Socket, String> {
    let addrs = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|e| format!("no such server: {e}"))?;
    let mut last = String::from("no address");
    let mut tcp = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, CONNECT_TIMEOUT) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let tcp = tcp.ok_or(last)?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = tcp.set_write_timeout(Some(CONNECT_TIMEOUT));
    let connector = if url.tls {
        if tls.is_none() {
            *tls = Some(tls_config()?);
        }
        tls.clone().map(Connector::Rustls)
    } else {
        Some(Connector::Plain)
    };
    let request = url
        .text
        .as_str()
        .into_client_request()
        .map_err(|e| e.to_string())?;
    let config = tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(64 * 1024))
        .max_frame_size(Some(64 * 1024));
    match client_tls_with_config(request, tcp, Some(config), connector) {
        Ok((ws, _)) => Ok(ws),
        Err(tungstenite::HandshakeError::Failure(e)) if is_tls_failure(&e) => {
            Err(format!("secure connection refused by this network ({e})"))
        }
        Err(e) => Err(e.to_string()),
    }
}

fn send(ws: &mut Socket, msg: &Client) -> Result<(), String> {
    let bytes = msg.encode().map_err(|e| e.to_string())?;
    ws.send(Message::Binary(bytes.into()))
        .map_err(|e| e.to_string())
}

/// One connection, from dialling to losing it.
fn session(ctx: &Ctx, tls: &mut Option<Arc<rustls::ClientConfig>>) -> Outcome {
    let p = &ctx.params;
    ctx.shared.connects.fetch_add(1, Relaxed);
    let mut ws = match open(&p.url, tls) {
        Ok(v) => v,
        Err(e) => return lost(false, e),
    };
    // Set on the stream the socket really reads from (a clone of the TCP
    // handle does not share it on Windows): without it an idle connection
    // blocks for the handshake's ten seconds and is thought dead.
    let tcp = match ws.get_mut() {
        MaybeTlsStream::Plain(s) => Some(&*s),
        MaybeTlsStream::Rustls(s) => Some(s.get_ref()),
        _ => None,
    };
    if let Some(tcp) = tcp {
        let _ = tcp.set_read_timeout(Some(TICK));
    }
    let hello = Client::Hello(Hello {
        version: VERSION,
        install_id: p.me.install_id,
        name: p.me.name.clone(),
        kit: Some(p.me.kit),
        auth: None,
    });
    if let Err(e) = send(&mut ws, &hello) {
        return lost(false, e);
    }
    let mut me = Conn {
        joined: false,
        last_in: Instant::now(),
        wall: SystemTime::now(),
        next_state: Instant::now(),
        next_ping: Instant::now(),
        seq: 0,
        sent_paused: None,
        kit_sent: (p.me.kit, Instant::now()),
        asked_join: false,
        hello_at: Instant::now(),
        next_list: None,
    };
    loop {
        ctx.note_cpu();
        if ctx.stopped() {
            let _ = send(
                &mut ws,
                &Client::Leave {
                    reason: leave::LEFT,
                },
            );
            let _ = ws.close(None);
            let _ = ws.flush();
            return Outcome {
                joined: me.joined,
                end: End::Stop,
            };
        }
        // Asleep? Everything on this socket is stale, whatever it says.
        let wall = SystemTime::now();
        if woke_from_sleep(me.wall, wall) {
            return lost(me.joined, "the computer was asleep");
        }
        me.wall = wall;
        match ws.read() {
            Ok(Message::Binary(b)) => {
                me.last_in = Instant::now();
                ctx.shared.msgs_in.fetch_add(1, Relaxed);
                ctx.shared.bytes_in.fetch_add(b.len() as u64, Relaxed);
                let Ok(msg) = Server::decode(&b) else {
                    continue;
                };
                if let Some(out) = on_server(ctx, &mut me, &mut ws, msg) {
                    return out;
                }
            }
            Ok(Message::Close(_)) => return lost(me.joined, "the server closed the connection"),
            Ok(_) => me.last_in = Instant::now(),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return lost(me.joined, e.to_string()),
        }
        let now = Instant::now();
        if looks_dead(now.duration_since(me.last_in)) {
            return lost(me.joined, "no word from the server");
        }
        if !me.joined && now.duration_since(me.hello_at) > HANDSHAKE_TIMEOUT {
            return lost(false, "the server did not answer");
        }
        if let Err(e) = send_due(ctx, &mut me, &mut ws, now) {
            return lost(me.joined, e);
        }
    }
}

/// What one connection remembers between passes.
struct Conn {
    joined: bool,
    last_in: Instant,
    wall: SystemTime,
    next_state: Instant,
    next_ping: Instant,
    seq: u16,
    sent_paused: Option<bool>,
    kit_sent: (Kit, Instant),
    asked_join: bool,
    hello_at: Instant,
    /// When to ask for counts again (browsing only).
    next_list: Option<Instant>,
}

/// A message from the server. `Some` ends the session.
fn on_server(ctx: &Ctx, me: &mut Conn, ws: &mut Socket, msg: Server) -> Option<Outcome> {
    let event = match msg {
        Server::Welcome(w) => {
            if w.features & feature::OPEN_ROAD == 0 {
                return Some(Outcome {
                    joined: false,
                    end: End::Refused {
                        code: reject::NOT_SUPPORTED,
                        retry_after: 60,
                    },
                });
            }
            if !me.asked_join {
                me.asked_join = true;
                let first = match &ctx.params.place {
                    Some(place) => {
                        let key = ctx
                            .shared
                            .room_key
                            .lock()
                            .map(|k| k.clone())
                            .unwrap_or_default();
                        Client::Join(Join {
                            room_kind: if ctx.params.ask.is_private() {
                                room::PRIVATE
                            } else {
                                room::OPEN_ROAD
                            },
                            key,
                            place: place.clone(),
                        })
                    }
                    None => {
                        // Looking only: connected now, counts on the way.
                        me.joined = true;
                        me.next_list = Some(Instant::now() + LIST_EVERY);
                        Client::ListRooms
                    }
                };
                if let Err(e) = send(ws, &first) {
                    return Some(lost(false, e));
                }
            }
            Event::Welcome {
                operator: w.operator,
                features: w.features,
            }
        }
        Server::Reject(r) if !me.joined => {
            return Some(Outcome {
                joined: false,
                end: End::Refused {
                    code: r.code,
                    retry_after: r.retry_after,
                },
            })
        }
        // A lookup the server turned down (too many): the app is told.
        Server::Reject(r) if ctx.params.place.is_none() => Event::Rejected(r.code),
        // Once in the room a refusal is about one message (too many, a
        // value it did not like): nothing to do.
        Server::Reject(_) => return None,
        Server::RoomInfo(info) => Event::Room(info),
        Server::Joined(j) => {
            me.joined = true;
            me.next_state = Instant::now();
            if !j.room_key.is_empty() {
                if let Ok(mut k) = ctx.shared.room_key.lock() {
                    k.clone_from(&j.room_key);
                }
            }
            Event::Joined {
                your_slot: j.your_slot,
                in_room: j.riders_in_room,
                riders: j.riders,
                key: j.room_key,
            }
        }
        Server::RiderJoined(e) => Event::RiderJoined(e),
        Server::RiderLeft { slot, reason } => Event::RiderLeft { slot, reason },
        Server::KitChanged { slot, kit } => Event::KitChanged { slot, kit },
        Server::Reaction { slot, kind, target } => Event::Reaction { slot, kind, target },
        Server::Snapshot {
            riders_in_room,
            riders,
        } => Event::Snapshot {
            in_room: riders_in_room,
            riders,
        },
        Server::RoomCounts { open, .. } => Event::Counts(open),
        Server::Pong { echo } => {
            let now_ms = ctx.started.elapsed().as_millis() as u32;
            Event::Rtt(now_ms.wrapping_sub(echo) as f32)
        }
        _ => return None,
    };
    match ctx.emit(event) {
        Sent::Ok => None,
        // The app let go: say goodbye on the next pass, as for any stop.
        Sent::Gone => {
            ctx.shared.stop.store(true, Relaxed);
            None
        }
        Sent::Overflow => Some(lost(me.joined, "the app was not keeping up")),
    }
}

/// Send what is due: State, Ping, a changed kit.
fn send_due(ctx: &Ctx, me: &mut Conn, ws: &mut Socket, now: Instant) -> Result<(), String> {
    if !me.joined {
        return Ok(());
    }
    if now >= me.next_ping {
        me.next_ping = now + PING_EVERY;
        let echo = ctx.started.elapsed().as_millis() as u32;
        send(ws, &Client::Ping { echo })?;
    }
    if me.next_list.is_some_and(|t| now >= t) {
        me.next_list = Some(now + LIST_EVERY);
        send(ws, &Client::ListRooms)?;
    }
    if ctx.params.place.is_none() {
        let code = ctx.shared.lookup.lock().ok().and_then(|mut l| l.take());
        if let Some(code) = code {
            send(ws, &Client::LookupRoom { code })?;
        }
    }
    let said: Vec<(u8, u16, Instant)> = match ctx.shared.outbox.lock() {
        Ok(mut o) if !o.is_empty() => std::mem::take(&mut *o),
        _ => Vec::new(),
    };
    for (kind, target, at) in said {
        if now.duration_since(at) <= OUTBOX_STALE {
            send(ws, &Client::React { kind, target })?;
        }
    }
    let sample = ctx.shared.sample.lock().ok().and_then(|s| *s);
    if let Some((s, taken)) = sample {
        // Pausing or resuming is told at once, not at the next beat.
        if now >= me.next_state || me.sent_paused != Some(s.paused) {
            me.next_state = now
                + if s.paused {
                    STATE_EVERY_PAUSED
                } else {
                    STATE_EVERY
                };
            me.sent_paused = Some(s.paused);
            me.seq = me.seq.wrapping_add(1);
            let up_ms = (now.duration_since(taken).as_millis() / 4).min(255) as u8;
            let state = State {
                seq: me.seq,
                flags: if s.paused { flag::PAUSED } else { 0 }
                    | if s.reversed { flag::REVERSED } else { 0 },
                up_ms,
                segment: s.segment,
                offset_cm: s.offset_cm,
                speed_cms: s.speed_cms,
                power_w: s.power_w,
            };
            send(ws, &Client::State(state))?;
        }
    } else {
        me.sent_paused = None;
    }
    let kit = ctx.shared.kit.lock().map(|k| *k).unwrap_or_default();
    if kit != me.kit_sent.0 && now.duration_since(me.kit_sent.1) >= KIT_EVERY {
        me.kit_sent = (kit, now);
        send(ws, &Client::SetKit(Some(kit)))?;
    }
    Ok(())
}

// ------------------------------------------------------------ thread time

/// CPU time this thread has used, in nanoseconds (the benchmark reports it).
#[cfg(windows)]
fn thread_cpu_ns() -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: plain query about the calling thread, into locals.
    let ok = unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    // In 100 ns steps.
    (ok != 0).then(|| (ticks(kernel) + ticks(user)) * 100)
}

#[cfg(target_os = "linux")]
fn thread_cpu_ns() -> Option<u64> {
    // utime and stime are fields 14 and 15, in clock ticks (100 a second).
    let stat = std::fs::read_to_string("/proc/thread-self/stat").ok()?;
    let after = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = after.split_whitespace().collect();
    let ticks: u64 = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    Some(ticks * 10_000_000)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn thread_cpu_ns() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_grows_to_thirty_seconds_with_a_fifth_either_way() {
        for seed in [1u64, 99, 0xdead_beef] {
            let mut b = Backoff::new(seed);
            let bases = [1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0, 30.0];
            for base in bases {
                let d = b.next_delay().as_secs_f64();
                assert!(
                    (base * 0.8..=base * 1.2).contains(&d),
                    "seed {seed}: {d} not within 20% of {base}"
                );
            }
        }
    }

    #[test]
    fn the_wait_is_not_always_the_same_and_resets_after_a_good_session() {
        let mut b = Backoff::new(7);
        let first: Vec<f64> = (0..3).map(|_| b.next_delay().as_secs_f64()).collect();
        b.reset();
        let again = b.next_delay().as_secs_f64();
        assert!((0.8..=1.2).contains(&again), "{again}");
        let mut c = Backoff::new(8);
        let other = c.next_delay().as_secs_f64();
        assert_ne!(first[0], other, "jitter differs from seed to seed");
    }

    #[test]
    fn silence_means_dead_after_ten_seconds() {
        assert!(!looks_dead(Duration::from_secs(10)));
        assert!(looks_dead(Duration::from_millis(10_001)));
        assert!(!looks_dead(Duration::from_secs(5)));
    }

    #[test]
    fn a_wall_clock_jump_is_a_sleep_but_a_clock_set_back_is_not() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert!(!woke_from_sleep(t, t + Duration::from_millis(150)));
        assert!(!woke_from_sleep(t, t + SLEEP_GAP));
        assert!(woke_from_sleep(t, t + Duration::from_secs(16)));
        assert!(woke_from_sleep(t, t + Duration::from_secs(3600)));
        assert!(!woke_from_sleep(t, t - Duration::from_secs(3600)));
    }

    #[test]
    fn addresses_are_made_whole() {
        let u = parse_server("relay.example.com").unwrap();
        assert_eq!(u.text, "wss://relay.example.com:443/v1");
        assert!(u.tls);
        let u = parse_server("  wss://relay.example.com:8443/rides ").unwrap();
        assert_eq!(u.text, "wss://relay.example.com:8443/rides");
        let u = parse_server("ws://127.0.0.1:9100/v1").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.tls), ("127.0.0.1", 9100, false));
        let u = parse_server("ws://[::1]:9100").unwrap();
        assert_eq!(u.text, "ws://[::1]:9100/v1");
        assert_eq!(u.host, "::1");
    }

    #[test]
    fn plain_ws_is_for_this_computer_and_private_networks_only() {
        for ok in [
            "ws://localhost:9100",
            "ws://127.0.0.1",
            "ws://192.168.1.20:9100/v1",
            "ws://10.0.0.5",
            "ws://relay.local:9100",
        ] {
            assert!(parse_server(ok).is_ok(), "{ok}");
        }
        for bad in ["ws://relay.example.com", "ws://8.8.8.8:9100"] {
            assert_eq!(parse_server(bad), Err(UrlError::PlainNotLocal), "{bad}");
        }
    }

    #[test]
    fn bad_addresses_are_refused_with_a_reason() {
        assert_eq!(parse_server(""), Err(UrlError::Empty));
        assert_eq!(parse_server("   "), Err(UrlError::Empty));
        assert_eq!(parse_server("http://example.com"), Err(UrlError::BadScheme));
        assert_eq!(parse_server("wss://"), Err(UrlError::BadHost));
        assert_eq!(parse_server("wss://a b.com"), Err(UrlError::BadHost));
        assert_eq!(parse_server("wss://me@example.com"), Err(UrlError::BadHost));
        assert_eq!(parse_server("wss://example.com:0"), Err(UrlError::BadHost));
        assert_eq!(parse_server("wss://example.com:x"), Err(UrlError::BadHost));
    }
}

#[cfg(test)]
mod tls_tests {
    use super::*;

    /// Run by hand: `cargo test --release tls_reaches -- --ignored`. Makes a
    /// real TLS connection to a public web server (nothing about a rider is
    /// sent: only the handshake and a WebSocket upgrade request, which that
    /// server refuses). Shows rustls with ring and the bundled roots check a
    /// real certificate: the failure must be the server saying no to the
    /// upgrade, not the secure connection.
    #[test]
    #[ignore]
    fn tls_reaches_a_real_https_server() {
        let url = parse_server("wss://example.com/v1").unwrap();
        let mut cfg = None;
        let err = match open(&url, &mut cfg) {
            Ok(_) => return,
            Err(e) => e,
        };
        assert!(!err.contains("secure connection"), "{err}");
        assert!(cfg.is_some(), "TLS was set up");
    }
}
