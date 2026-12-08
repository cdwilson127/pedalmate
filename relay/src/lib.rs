//! The PedalMate relay: a small server for riding together.
//!
//! Riders' apps connect over WebSocket at `/v1` (plain here; Caddy puts TLS
//! in front in production), say who they are, join a room and trade their
//! positions twice a second. The relay keeps everything in memory and writes
//! nothing to disk. Every message is the `relay-wire` crate's.

pub mod bots;
mod conn;
mod limits;
mod rooms;
mod uplink;

pub use limits::{client_ip, limit_key};
pub use rooms::{Registry, RoomKind};

use limits::{IpTable, Window};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// How a relay runs. `Default` is the production setting; tests change the
/// few things they need.
#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    /// A second local port that answers `/health` and nothing else.
    pub health: Option<SocketAddr>,
    /// Only a connection from one of these may say who the rider's address
    /// is (`X-Forwarded-For`). Normally Caddy on the same machine.
    pub trusted_proxies: Vec<IpAddr>,
    /// Who runs this server, shown to riders in Settings (64 bytes at most).
    pub operator: String,
    pub max_room: usize,
    pub max_connections: usize,
    pub max_per_ip: usize,
    pub new_per_min_per_ip: usize,
    pub lookups_per_min_per_ip: usize,
    pub lookups_per_min_total: usize,
    /// How long a dropped rider's slot waits for them.
    pub slot_hold: Duration,
    pub hello_timeout: Duration,
    pub idle_timeout: Duration,
    /// How often the one count line is logged.
    pub log_every: Duration,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            listen: SocketAddr::from(([127, 0, 0, 1], 9100)),
            health: None,
            trusted_proxies: Vec::new(),
            operator: String::new(),
            max_room: 100,
            max_connections: 2000,
            max_per_ip: 8,
            new_per_min_per_ip: 20,
            lookups_per_min_per_ip: 5,
            lookups_per_min_total: 200,
            slot_hold: Duration::from_secs(60),
            hello_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(15),
            log_every: Duration::from_secs(60),
        }
    }
}

/// What every connection shares.
pub(crate) struct Shared {
    pub cfg: Config,
    pub registry: Registry,
    pub ips: Mutex<IpTable>,
    pub lookups_total: Mutex<Window>,
    pub connections: AtomicUsize,
    pub next_conn: AtomicU64,
    /// Rejects sent since start: a count, nothing about who.
    pub rejects: AtomicU64,
}

pub struct Relay {
    listener: TcpListener,
    health: Option<TcpListener>,
    shared: Arc<Shared>,
}

impl Relay {
    pub async fn bind(cfg: Config) -> std::io::Result<Relay> {
        let listener = TcpListener::bind(cfg.listen).await?;
        let health = match cfg.health {
            Some(a) => Some(TcpListener::bind(a).await?),
            None => None,
        };
        let shared = Arc::new(Shared {
            registry: Registry::new(&cfg),
            ips: Mutex::new(IpTable::default()),
            lookups_total: Mutex::new(Window::new(
                cfg.lookups_per_min_total,
                Duration::from_secs(60),
            )),
            connections: AtomicUsize::new(0),
            next_conn: AtomicU64::new(1),
            rejects: AtomicU64::new(0),
            cfg,
        });
        Ok(Relay {
            listener,
            health,
            shared,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.listener.local_addr().expect("bound")
    }

    pub fn health_addr(&self) -> Option<SocketAddr> {
        self.health.as_ref().and_then(|l| l.local_addr().ok())
    }

    /// Serves until the task is dropped or aborted.
    pub async fn run(self) {
        let sh = self.shared.clone();
        tokio::spawn(housekeeping(sh.clone()));
        if let Some(h) = self.health {
            let sh = sh.clone();
            tokio::spawn(async move {
                while let Ok((s, _)) = h.accept().await {
                    let sh = sh.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(Duration::from_secs(5), health_reply(s, &sh))
                            .await;
                    });
                }
            });
        }
        loop {
            match self.listener.accept().await {
                Ok((stream, peer)) => {
                    let _ = stream.set_nodelay(true);
                    tokio::spawn(conn::serve(stream, peer, sh.clone()));
                }
                Err(e) => {
                    log(&format!("error accept: {e}"));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

/// Logs one line to stderr. Counts and errors only: never a name, an
/// address or an install id.
pub(crate) fn log(line: &str) {
    eprintln!("pedalmate-relay: {line}");
}

/// Every half second: expire held slots and send snapshots. Every minute:
/// forget quiet addresses and log the count line.
async fn housekeeping(sh: Arc<Shared>) {
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_sweep = Instant::now();
    let mut last_log = Instant::now();
    loop {
        tick.tick().await;
        let now = Instant::now();
        sh.registry.tick(now);
        if now.duration_since(last_sweep) >= Duration::from_secs(30) {
            last_sweep = now;
            lock(&sh.ips).sweep(now);
        }
        if now.duration_since(last_log) >= sh.cfg.log_every {
            last_log = now;
            let (riders, rooms) = sh.registry.totals();
            log(&format!(
                "info riders={riders} rooms={rooms} connections={} addresses={} rejects_total={}",
                sh.connections.load(Ordering::Relaxed),
                lock(&sh.ips).addresses(),
                sh.rejects.load(Ordering::Relaxed),
            ));
        }
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Answers a plain `GET /health`: counts only.
pub(crate) async fn health_reply(mut s: TcpStream, sh: &Shared) -> std::io::Result<()> {
    let mut buf = [0u8; 1024];
    let mut n = 0;
    // Read up to the end of the request's headers.
    while n < buf.len() && !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
        let k = s.read(&mut buf[n..]).await?;
        if k == 0 {
            break;
        }
        n += k;
    }
    let (riders, rooms) = sh.registry.totals();
    let body = format!(
        "ok\nriders {riders}\nrooms {rooms}\nconnections {}\n",
        sh.connections.load(Ordering::Relaxed)
    );
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await?;
    s.write_all(body.as_bytes()).await?;
    s.shutdown().await
}
