//! One rider's connection: handshake, Hello, then messages until it ends.

use crate::limits::{client_ip, Bucket, Window};
use crate::rooms::{enc, reject_code, Ident, JoinErr, Msg, Room, Verdict};
use crate::{health_reply, lock, Shared};
use relay_wire::{
    check_name, feature, parse_code, reaction, reject, room, Client, DecodeError, Hello, Join,
    Place, Reject, RoomInfo, RoutePlace, Server, Welcome, VERSION,
};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

type Ws = WebSocketStream<TcpStream>;

/// The longest road a place may describe: 1,000 km.
const MAX_SPAN_CM: u32 = 100_000_000;
/// Reactions: a burst of 3, then one every 3 s.
const REACT_BURST: f64 = 3.0;
const REACT_PER_SEC: f64 = 1.0 / 3.0;
/// How often the rider's connection is pinged to measure its round trip.
const PING_EVERY: Duration = Duration::from_secs(5);
/// After this many bad States a rider is dropped.
const MAX_INVALID: u32 = 10;
/// After this many States over the rate limit a rider is dropped.
const MAX_FLOOD: u32 = 100;

#[allow(clippy::result_large_err)] // the handshake callback must return a whole HTTP response
pub async fn serve(stream: TcpStream, peer: SocketAddr, sh: Arc<Shared>) {
    // A plain GET /health on the main port is answered without a WebSocket.
    let mut head = [0u8; 12];
    let n = match tokio::time::timeout(sh.cfg.hello_timeout, stream.peek(&mut head)).await {
        Ok(Ok(n)) => n,
        _ => return,
    };
    if head[..n].starts_with(b"GET /health") {
        let _ = tokio::time::timeout(Duration::from_secs(5), health_reply(stream, &sh)).await;
        return;
    }

    // Handshake: only /v1. The proxy's word for the rider's address is read
    // from the request, and trusted only when the peer is the proxy.
    let forwarded: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let fwd = forwarded.clone();
    let callback = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path() != "/v1" {
            let mut r = ErrorResponse::new(Some("not found".to_string()));
            *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::NOT_FOUND;
            return Err(r);
        }
        let all: Vec<&str> = req
            .headers()
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        if !all.is_empty() {
            *lock(&fwd) = Some(all.join(","));
        }
        Ok(resp)
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(2048))
        .max_frame_size(Some(2048));
    let ws = match tokio::time::timeout(
        sh.cfg.hello_timeout,
        tokio_tungstenite::accept_hdr_async_with_config(stream, callback, Some(config)),
    )
    .await
    {
        Ok(Ok(ws)) => ws,
        _ => return,
    };
    let fwd = lock(&forwarded).take();
    let ip = client_ip(peer.ip(), fwd.as_deref(), &sh.cfg.trusted_proxies);
    run(ws, ip, sh).await;
}

/// Keeps the connection counts right however the connection ends.
struct Counted<'a> {
    sh: &'a Shared,
    ip: IpAddr,
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        lock(&self.sh.ips).disconnect(self.ip);
        self.sh.connections.fetch_sub(1, Ordering::Relaxed);
    }
}

fn reject_msg(code: u8, retry: Duration) -> Server {
    Server::Reject(Reject {
        code,
        min_version: VERSION,
        max_version: VERSION,
        retry_after: retry.as_secs().min(u16::MAX as u64) as u16,
    })
}

async fn put(ws: &mut Ws, s: &Server) -> bool {
    let Some(m) = enc(s) else { return false };
    put_raw(ws, &m).await
}

async fn put_raw(ws: &mut Ws, m: &Msg) -> bool {
    use futures_util::SinkExt;
    let msg = Message::Binary(m.as_slice().to_vec().into());
    matches!(
        tokio::time::timeout(Duration::from_secs(5), ws.send(msg)).await,
        Ok(Ok(()))
    )
}

async fn close(ws: &mut Ws) {
    let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
}

/// What a message leaves to do.
enum Flow {
    Go,
    /// End the connection; `clean` says the rider said goodbye.
    End {
        clean: bool,
    },
}

struct Conn {
    id: u64,
    ip: IpAddr,
    ident: Option<Ident>,
    member: Option<(Arc<Room>, u16)>,
    rx: Option<mpsc::Receiver<Msg>>,
    joins: Window,
    states: Bucket,
    /// Reactions: burst 3, then one every 3 s.
    reactions: Bucket,
    flood: u32,
    kit_at: Option<Instant>,
    list_at: Option<Instant>,
    /// When the next RoomCounts is due, and when the subscription ends.
    counts_next: Option<Instant>,
    counts_until: Instant,
    /// When the next WebSocket ping goes out, and when the one in the air did.
    ping_next: Instant,
    ping_sent: Option<Instant>,
}

async fn run(mut ws: Ws, ip: IpAddr, sh: Arc<Shared>) {
    // Counting: per address and in all.
    let now = Instant::now();
    let counted = lock(&sh.ips).connect(ip, sh.cfg.max_per_ip, sh.cfg.new_per_min_per_ip, now);
    if let Err(wait) = counted {
        sh.rejects.fetch_add(1, Ordering::Relaxed);
        put(&mut ws, &reject_msg(reject::RATE_LIMITED, wait)).await;
        close(&mut ws).await;
        return;
    }
    let guard = Counted { sh: &sh, ip };
    if sh.connections.fetch_add(1, Ordering::Relaxed) >= sh.cfg.max_connections {
        sh.rejects.fetch_add(1, Ordering::Relaxed);
        put(
            &mut ws,
            &reject_msg(reject::SERVER_FULL, Duration::from_secs(30)),
        )
        .await;
        close(&mut ws).await;
        drop(guard);
        return;
    }

    let mut c = Conn {
        id: sh.next_conn.fetch_add(1, Ordering::Relaxed),
        ip,
        ident: None,
        member: None,
        rx: None,
        joins: Window::new(5, Duration::from_secs(60)),
        states: Bucket::new(10.0, 5.0, now),
        reactions: Bucket::new(REACT_BURST, REACT_PER_SEC, now),
        flood: 0,
        kit_at: None,
        list_at: None,
        counts_next: None,
        counts_until: now,
        ping_next: now + Duration::from_secs(1),
        ping_sent: None,
    };
    let clean = drive(&mut ws, &mut c, &sh).await;
    if let Some((room, slot)) = c.member.take() {
        room.disconnect(slot, c.id, clean, sh.registry.hold(), Instant::now());
        if clean {
            sh.registry.reap(&room);
        }
    }
    close(&mut ws).await;
    drop(guard);
}

/// The message loop. Returns whether the rider left cleanly.
async fn drive(ws: &mut Ws, c: &mut Conn, sh: &Shared) -> bool {
    use futures_util::StreamExt;
    let started = Instant::now();
    let mut last_in = started;
    loop {
        let deadline = if c.ident.is_none() {
            started + sh.cfg.hello_timeout
        } else {
            last_in + sh.cfg.idle_timeout
        };
        let counts_due = c.counts_next;
        let flow = tokio::select! {
            frame = ws.next() => match frame {
                Some(Ok(Message::Binary(b))) => {
                    last_in = Instant::now();
                    on_message(ws, c, sh, &b).await
                }
                Some(Ok(Message::Ping(_))) => {
                    last_in = Instant::now();
                    Flow::Go
                }
                Some(Ok(Message::Pong(_))) => {
                    // Answers to our own pings do not keep an idle rider
                    // connected: only what the rider sends does.
                    match c.ping_sent.take() {
                        Some(sent) => {
                            if let Some((room, slot)) = &c.member {
                                room.on_rtt(*slot, c.id, sent.elapsed().as_secs_f32() * 1000.0);
                            }
                        }
                        None => last_in = Instant::now(),
                    }
                    Flow::Go
                }
                Some(Ok(Message::Close(_))) => Flow::End { clean: true },
                Some(Ok(Message::Text(_))) => {
                    refuse(ws, sh, reject::BAD_MESSAGE).await;
                    Flow::End { clean: false }
                }
                Some(Ok(_)) => Flow::Go,
                Some(Err(_)) | None => Flow::End { clean: false },
            },
            m = recv(&mut c.rx) => match m {
                Some(m) => if put_raw(ws, &m).await { Flow::Go } else { Flow::End { clean: false } },
                // The room let go of us: we fell too far behind.
                None => Flow::End { clean: false },
            },
            _ = tokio::time::sleep_until(c.ping_next.into()) => {
                c.ping_next = Instant::now() + PING_EVERY;
                if c.member.is_some() && c.ping_sent.is_none() {
                    use futures_util::SinkExt;
                    c.ping_sent = Some(Instant::now());
                    match tokio::time::timeout(Duration::from_secs(5), ws.send(Message::Ping(Vec::new().into()))).await {
                        Ok(Ok(())) => Flow::Go,
                        _ => Flow::End { clean: false },
                    }
                } else {
                    Flow::Go
                }
            }
            _ = sleep_until(counts_due) => {
                send_counts(ws, c, sh).await
            }
            _ = tokio::time::sleep_until(deadline.into()) => Flow::End { clean: false },
        };
        if let Flow::End { clean } = flow {
            return clean;
        }
    }
}

async fn recv(rx: &mut Option<mpsc::Receiver<Msg>>) -> Option<Msg> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

async fn sleep_until(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t.into()).await,
        None => std::future::pending().await,
    }
}

async fn refuse(ws: &mut Ws, sh: &Shared, code: u8) {
    sh.rejects.fetch_add(1, Ordering::Relaxed);
    put(ws, &reject_msg(code, Duration::ZERO)).await;
}

async fn refuse_wait(ws: &mut Ws, sh: &Shared, code: u8, wait: Duration) -> Flow {
    sh.rejects.fetch_add(1, Ordering::Relaxed);
    if put(ws, &reject_msg(code, wait)).await {
        Flow::Go
    } else {
        Flow::End { clean: false }
    }
}

async fn send_counts(ws: &mut Ws, c: &mut Conn, sh: &Shared) -> Flow {
    let now = Instant::now();
    if now >= c.counts_until {
        c.counts_next = None;
        return Flow::Go;
    }
    c.counts_next = Some(now + Duration::from_secs(30));
    let s = Server::RoomCounts {
        open: sh.registry.counts(),
        events: Vec::new(),
    };
    if put(ws, &s).await {
        Flow::Go
    } else {
        Flow::End { clean: false }
    }
}

fn leave_room(c: &mut Conn, sh: &Shared) {
    c.rx = None;
    if let Some((room, slot)) = c.member.take() {
        room.disconnect(slot, c.id, true, sh.registry.hold(), Instant::now());
        sh.registry.reap(&room);
    }
}

async fn on_message(ws: &mut Ws, c: &mut Conn, sh: &Shared, bytes: &[u8]) -> Flow {
    let msg = match Client::decode(bytes) {
        Ok(m) => m,
        Err(e) => {
            let code = if c.ident.is_none() {
                reject::BAD_HELLO
            } else {
                reject::BAD_MESSAGE
            };
            // A rider who set the virtual flag, or sent rubbish, is turned away.
            let _: DecodeError = e;
            refuse(ws, sh, code).await;
            return Flow::End { clean: false };
        }
    };
    let now = Instant::now();
    match msg {
        Client::Hello(h) => {
            if c.ident.is_some() {
                refuse(ws, sh, reject::BAD_MESSAGE).await;
                return Flow::End { clean: false };
            }
            hello(ws, c, sh, h).await
        }
        _ if c.ident.is_none() => {
            refuse(ws, sh, reject::BAD_HELLO).await;
            Flow::End { clean: false }
        }
        Client::Join(j) => join(ws, c, sh, j, now).await,
        Client::State(s) => {
            let Some((room, slot)) = &c.member else {
                return Flow::Go;
            };
            if !c.states.allow(now) {
                c.flood += 1;
                if c.flood >= MAX_FLOOD {
                    return refuse_end(ws, sh, reject::RATE_LIMITED).await;
                }
                return Flow::Go;
            }
            match room.on_state(*slot, c.id, s, now) {
                Verdict::Accepted | Verdict::Ignored => Flow::Go,
                Verdict::Bad(_) => {
                    if room.invalid_count(*slot, c.id) >= MAX_INVALID {
                        return refuse_end(ws, sh, reject::BAD_MESSAGE).await;
                    }
                    refuse_wait(ws, sh, reject::BAD_MESSAGE, Duration::ZERO).await
                }
            }
        }
        Client::Ping { echo } => {
            if put(ws, &Server::Pong { echo }).await {
                Flow::Go
            } else {
                Flow::End { clean: false }
            }
        }
        Client::Leave { .. } => {
            leave_room(c, sh);
            Flow::Go
        }
        Client::SetKit(kit) => {
            let Some((room, slot)) = &c.member else {
                return Flow::Go;
            };
            if let Some(t) = c.kit_at {
                let wait = (t + Duration::from_secs(10)).saturating_duration_since(now);
                if !wait.is_zero() {
                    return refuse_wait(ws, sh, reject::RATE_LIMITED, wait).await;
                }
            }
            c.kit_at = Some(now);
            room.set_kit(*slot, c.id, kit);
            Flow::Go
        }
        Client::ListRooms => {
            if let Some(t) = c.list_at {
                let wait = (t + Duration::from_secs(10)).saturating_duration_since(now);
                if !wait.is_zero() {
                    return refuse_wait(ws, sh, reject::RATE_LIMITED, wait).await;
                }
            }
            c.list_at = Some(now);
            // Counts now, then every 30 s for 5 minutes.
            c.counts_until = now + Duration::from_secs(300);
            c.counts_next = Some(now);
            send_counts(ws, c, sh).await
        }
        Client::LookupRoom { code } => {
            let limited = lock(&sh.ips)
                .lookup(c.ip, sh.cfg.lookups_per_min_per_ip, now)
                .and_then(|()| lock(&sh.lookups_total).allow(now));
            if let Err(wait) = limited {
                return refuse_wait(ws, sh, reject::RATE_LIMITED, wait).await;
            }
            if put(ws, &Server::RoomInfo(sh.registry.lookup(&code))).await {
                Flow::Go
            } else {
                Flow::End { clean: false }
            }
        }
        Client::React { kind, target } => {
            // Unknown kinds and too many are dropped without a word.
            if let Some((room, slot)) = &c.member {
                if reaction::known(kind) && c.reactions.allow(now) {
                    room.react(*slot, c.id, kind, target, now);
                }
            }
            Flow::Go
        }
        // Types this server doesn't read (events, the reserved ranges) are
        // ignored, and Welcome's feature mask says so.
        Client::Unknown(_) => Flow::Go,
    }
}

async fn refuse_end(ws: &mut Ws, sh: &Shared, code: u8) -> Flow {
    refuse(ws, sh, code).await;
    Flow::End { clean: false }
}

async fn hello(ws: &mut Ws, c: &mut Conn, sh: &Shared, h: Hello) -> Flow {
    if h.version != VERSION {
        return refuse_end(ws, sh, reject::UNSUPPORTED_VERSION).await;
    }
    if check_name(&h.name).is_err() {
        return refuse_end(ws, sh, reject::BAD_NAME).await;
    }
    // Only the id's use is for slot reuse: it is kept here and in the room.
    c.ident = Some(Ident {
        install_id: h.install_id,
        name: h.name,
        kit: h.kit,
    });
    let welcome = Server::Welcome(Welcome {
        version: VERSION,
        features: feature::V0_2_0,
        state_hz: 2,
        max_room: sh.cfg.max_room.min(u16::MAX as usize) as u16,
        operator: sh.cfg.operator.clone(),
    });
    if put(ws, &welcome).await {
        Flow::Go
    } else {
        Flow::End { clean: false }
    }
}

/// A place a rider may sit on: one road, a sensible length.
fn usable(p: &RoutePlace) -> bool {
    p.span_cm > 0 && p.span_cm <= MAX_SPAN_CM
}

async fn join(ws: &mut Ws, c: &mut Conn, sh: &Shared, j: Join, now: Instant) -> Flow {
    if let Err(wait) = c.joins.allow(now) {
        return refuse_wait(ws, sh, reject::RATE_LIMITED, wait).await;
    }
    // What the rider asked for, checked before anything changes.
    enum Want {
        Open(RoutePlace),
        /// A new private room: the server makes the code.
        Create(RoutePlace),
        /// An existing private room, by its code. Never creates one.
        Private(String, Option<RoutePlace>),
    }
    let want = match (j.room_kind, j.place) {
        (room::OPEN_ROAD, Place::Route(p)) if usable(&p) => Want::Open(p),
        (room::OPEN_ROAD, Place::Unsupported(_)) => {
            return refuse_wait(ws, sh, reject::NOT_SUPPORTED, Duration::ZERO).await
        }
        (room::OPEN_ROAD, _) => {
            return refuse_wait(ws, sh, reject::BAD_MESSAGE, Duration::ZERO).await
        }
        (room::PRIVATE, place) => {
            // No key and a place: make a room. A key: join that room only.
            if j.key.is_empty() {
                match place {
                    Place::Route(p) if usable(&p) => Want::Create(p),
                    Place::Unsupported(_) => {
                        return refuse_wait(ws, sh, reject::NOT_SUPPORTED, Duration::ZERO).await
                    }
                    _ => return refuse_wait(ws, sh, reject::BAD_MESSAGE, Duration::ZERO).await,
                }
            } else {
                let Some(code) = parse_code(&j.key) else {
                    return refuse_wait(ws, sh, reject::NO_SUCH_ROOM, Duration::ZERO).await;
                };
                match place {
                    Place::Route(p) if usable(&p) => Want::Private(code, Some(p)),
                    Place::None => Want::Private(code, None),
                    Place::Unsupported(_) => {
                        return refuse_wait(ws, sh, reject::NOT_SUPPORTED, Duration::ZERO).await
                    }
                    Place::Route(_) => {
                        return refuse_wait(ws, sh, reject::BAD_MESSAGE, Duration::ZERO).await
                    }
                }
            }
        }
        // Event rooms (E.*), world shards (0.3), races (0.4) and kinds we
        // have never heard of: not here yet.
        _ => return refuse_wait(ws, sh, reject::NOT_SUPPORTED, Duration::ZERO).await,
    };
    leave_room(c, sh);
    let Some(id) = &c.ident else {
        return Flow::Go;
    };
    let (tx, rx) = mpsc::channel::<Msg>(64);
    let joined = match &want {
        Want::Open(p) => sh.registry.join_open(p, id, c.id, tx),
        Want::Create(p) => sh.registry.create_private(p, id, c.id, tx),
        Want::Private(code, p) => sh.registry.join_private(code, p.as_ref(), id, c.id, tx),
    };
    match joined {
        Ok((room, slot)) => {
            c.member = Some((room, slot));
            c.rx = Some(rx);
            Flow::Go
        }
        Err(e) => {
            sh.rejects.fetch_add(1, Ordering::Relaxed);
            let ok = put(ws, &reject_msg(reject_code(&e), Duration::ZERO)).await
                && match &e {
                    JoinErr::WrongRoute(info) => {
                        put(ws, &Server::RoomInfo(RoomInfo { ..info.clone() })).await
                    }
                    _ => true,
                };
            if ok {
                Flow::Go
            } else {
                Flow::End { clean: false }
            }
        }
    }
}
