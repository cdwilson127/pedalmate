//! Phone remote: a small web server on the local network. A phone on the
//! same Wi-Fi opens the page (from a QR code in Settings), sees the live
//! numbers, the interval, segment and drafting, and can start, pause, skip
//! steps, change the intensity, switch the view and the camera, and finish.
//!
//! Every request must carry the access code from the QR code, so other
//! devices on the network can't control the ride. Nothing else is exposed.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 8642;

/// What the phone asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Start, pause or resume (like Space).
    Toggle,
    /// Show or hide the other riders.
    Riders,
    /// Harder / easier: intensity, slope, difficulty or heart rate target.
    Up,
    Down,
    /// Next workout step.
    Skip,
    /// 3D view <-> dashboard.
    View,
    /// Next camera view (like C).
    Camera,
    /// Finish and save the ride.
    Finish,
    /// Virtual shifting: one gear harder / easier.
    ShiftUp,
    ShiftDown,
    /// Turn round on the road (like U).
    UTurn,
    /// Say reaction 1 to 8 to the riders near you (like the keys 1 to 8).
    React(u8),
}

impl Action {
    fn parse(s: &str) -> Option<Action> {
        Some(match s {
            "toggle" => Action::Toggle,
            "riders" => Action::Riders,
            "up" => Action::Up,
            "down" => Action::Down,
            "skip" => Action::Skip,
            "view" => Action::View,
            "camera" => Action::Camera,
            "finish" => Action::Finish,
            "shift_up" => Action::ShiftUp,
            "shift_down" => Action::ShiftDown,
            "uturn" => Action::UTurn,
            other => {
                let n = other.strip_prefix("react")?;
                match n.parse::<u8>() {
                    Ok(k @ 1..=8) if n.len() == 1 => Action::React(k),
                    _ => return None,
                }
            }
        })
    }
}

struct Shared {
    token: String,
    /// Latest ride state as JSON, updated by the app.
    state: Mutex<String>,
    last_seen: Mutex<Option<Instant>>,
    /// The phone's own measure of a request's round trip (it sends the
    /// last one with the next poll), smoothed; milliseconds.
    round_trip: Mutex<Option<f32>>,
    stop: AtomicBool,
    actions: Mutex<Sender<Action>>,
    wake: Box<dyn Fn() + Send + Sync>,
}

pub struct Remote {
    pub rx: Receiver<Action>,
    pub port: u16,
    shared: Arc<Shared>,
}

impl Remote {
    /// Start serving on all interfaces. `wake` is called after each action
    /// so the app handles it promptly even when idle.
    pub fn start(
        port: u16,
        token: String,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Remote> {
        // A previous server on this port may still be shutting down.
        let mut tries = 0;
        let listener = loop {
            match TcpListener::bind(("0.0.0.0", port)) {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries < 8 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(60));
                }
                r => break r?,
            }
        };
        listener.set_nonblocking(true)?;
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            token,
            state: Mutex::new("{}".into()),
            last_seen: Mutex::new(None),
            round_trip: Mutex::new(None),
            stop: AtomicBool::new(false),
            actions: Mutex::new(tx),
            wake: Box::new(wake),
        });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("phone-remote".into())
            .spawn(move || {
                while !s.stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let s = s.clone();
                            std::thread::spawn(move || {
                                let _ = handle(stream, &s);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })?;
        Ok(Remote { rx, port, shared })
    }

    pub fn set_state(&self, json: String) {
        if let Ok(mut s) = self.shared.state.lock() {
            *s = json;
        }
    }

    /// A phone has polled within the last few seconds.
    pub fn phone_connected(&self) -> bool {
        self.shared
            .last_seen
            .lock()
            .ok()
            .and_then(|t| *t)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
    }

    /// How the link to the phone is doing: when it last asked for the
    /// numbers and the round trip it measured.
    pub fn link(&self) -> Link {
        Link {
            since_seen: self
                .shared
                .last_seen
                .lock()
                .ok()
                .and_then(|t| *t)
                .map(|t| t.elapsed()),
            round_trip_ms: self.shared.round_trip.lock().ok().and_then(|r| *r),
        }
    }

    pub fn url(&self) -> String {
        let host = local_ip()
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "localhost".into());
        format!("http://{host}:{}/?k={}", self.port, self.shared.token)
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// The phone remote's link as last heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    /// How long ago the phone last asked for the numbers (None: never).
    pub since_seen: Option<Duration>,
    /// The phone's measure of a request there and back, smoothed (None:
    /// not measured yet, or a page from before it was measured).
    pub round_trip_ms: Option<f32>,
}

/// How good a link is, as the ride screen shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Good,
    Fair,
    Poor,
    Offline,
}

impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Quality::Good => "Good",
            Quality::Fair => "Fair",
            Quality::Poor => "Poor",
            Quality::Offline => "Offline",
        }
    }
}

impl Link {
    /// The phone asks four times a second, so a gap of a second means
    /// answers are stalling, and four seconds means it has gone (asleep,
    /// out of Wi-Fi, page closed). Otherwise the round trip decides:
    /// under 80 ms is good, under 250 ms fair.
    pub fn quality(&self) -> Quality {
        let Some(gap) = self.since_seen else {
            return Quality::Offline;
        };
        let gap = gap.as_secs_f32();
        if gap >= 4.0 {
            return Quality::Offline;
        }
        if gap >= 1.0 {
            return Quality::Poor;
        }
        match self.round_trip_ms {
            Some(ms) if ms < 80.0 => Quality::Good,
            Some(ms) if ms < 250.0 => Quality::Fair,
            Some(_) => Quality::Poor,
            // An older page that doesn't measure: judge by the gap alone.
            None if gap < 0.6 => Quality::Good,
            None => Quality::Fair,
        }
    }
}

/// This computer's address on the local network (the one a phone on the
/// same Wi-Fi can reach). No packets are sent.
pub fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// A new random access code (8 characters, no look-alikes).
pub fn new_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        // Fall back to the clock; still unguessable enough on a home network.
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = (t >> (i * 7)) as u8 ^ (i as u8).wrapping_mul(97);
        }
    }
    bytes
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect()
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then_some(v)
    })
}

fn handle(mut stream: TcpStream, s: &Shared) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    // Read the request head (we never need a body).
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk)?;
        if n == 0 || buf.len() > 8192 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf);
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let authorised = query_param(query, "k") == Some(s.token.as_str());

    let (status, ctype, body): (&str, &str, Vec<u8>) = match (method, path) {
        ("GET", "/") if authorised => ("200 OK", "text/html; charset=utf-8", PAGE.into()),
        // The app's icon, for the page and a home-screen shortcut (public:
        // it is the same picture as on GitHub).
        ("GET", "/icon.png") => ("200 OK", "image/png", ICON.to_vec()),
        ("GET", "/") => ("403 Forbidden", "text/html; charset=utf-8", DENIED.into()),
        ("GET", "/api/state") if authorised => {
            if let Ok(mut t) = s.last_seen.lock() {
                *t = Some(Instant::now());
            }
            // The page's last round trip; a few readings smooth it.
            let rtt = query_param(query, "rtt")
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|ms| ms.is_finite() && (0.0..=60_000.0).contains(ms));
            if let (Some(ms), Ok(mut r)) = (rtt, s.round_trip.lock()) {
                *r = Some(r.map_or(ms, |old| old + (ms - old) * 0.3));
            }
            let state = s.state.lock().map(|j| j.clone()).unwrap_or_default();
            ("200 OK", "application/json", state.into_bytes())
        }
        ("POST", "/api/do") if authorised => {
            match query_param(query, "a").and_then(Action::parse) {
                Some(a) => {
                    if let Ok(tx) = s.actions.lock() {
                        let _ = tx.send(a);
                    }
                    (s.wake)();
                    ("200 OK", "application/json", b"{\"ok\":true}".to_vec())
                }
                None => (
                    "400 Bad Request",
                    "application/json",
                    b"{\"ok\":false}".to_vec(),
                ),
            }
        }
        (_, "/api/state" | "/api/do") => (
            "403 Forbidden",
            "application/json",
            b"{\"error\":\"wrong code\"}".to_vec(),
        ),
        _ => ("404 Not Found", "text/plain", b"Not found".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

const ICON: &[u8] = include_bytes!("../packaging/icons/pedalmate-128.png");

const DENIED: &str = r#"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PedalMate</title></head>
<body style="background:#0f1116;color:#e8eaf0;font-family:Inter,system-ui,sans-serif;padding:24px;line-height:1.5">
<h2>PedalMate remote</h2>
<p>This link is missing the access code. In PedalMate, open
<b>Settings &rarr; Phone remote</b> and scan the QR code.</p></body></html>"#;

/// The remote control page (self-contained, no external resources).
const PAGE: &str = r##"<!doctype html>
<html lang="en"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="theme-color" content="#0f1116">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="mobile-web-app-capable" content="yes">
<title>PedalMate</title>
<link rel="icon" href="/icon.png">
<link rel="apple-touch-icon" href="/icon.png">
<style>
:root { --bg:#0f1116; --card:#191c24; --card-hi:#222631; --line:#ffffff12; --text:#e8eaf0; --dim:#9ea5b2; --faint:#6c7382; --accent:#f07028; --go:#28a85e;
  --time:#f5d33f; --distance:#4da3ff; --speed:#3fd0e0; --power:#b8e64a; --cadence:#6ee7b7; --heart:#ff4d6a; --climb:#6fd08c; }
* { box-sizing:border-box; -webkit-tap-highlight-color:transparent; }
html,body { margin:0; background:var(--bg); color:var(--text); font-family:Inter,system-ui,-apple-system,"Segoe UI",Roboto,sans-serif; }
body { padding:calc(12px + env(safe-area-inset-top)) 14px calc(18px + env(safe-area-inset-bottom)); max-width:560px; margin:0 auto; }
header { display:flex; align-items:center; justify-content:space-between; gap:10px; margin-bottom:4px; }
.brand { font-weight:700; font-size:17px; letter-spacing:.2px; display:flex; align-items:center; gap:9px; }
.logo { width:28px; height:28px; border-radius:8px; display:block; }
.chip { font-size:13px; font-weight:600; padding:5px 11px; border-radius:999px; background:var(--card); color:var(--dim); border:1px solid var(--line); white-space:nowrap; font-variant-numeric:tabular-nums; }
.chip.run { color:#fff; background:var(--go); border-color:transparent; }
.chip.pause { color:#1a1406; background:var(--time); border-color:transparent; }
#title { color:var(--dim); font-size:14px; margin:6px 2px 12px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.grid { display:grid; grid-template-columns:1fr 1fr; gap:10px; }
.tile { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:11px 14px 12px; min-height:88px; }
.tile .k { font-size:11px; font-weight:600; letter-spacing:.7px; color:var(--dim); text-transform:uppercase; display:flex; align-items:center; gap:6px; white-space:nowrap; overflow:hidden; }
.tile .zone { width:8px; height:8px; border-radius:50%; flex:none; display:none; }
.tile .v { font-size:38px; font-weight:700; line-height:1.1; margin-top:5px; font-variant-numeric:tabular-nums; color:var(--c, var(--text)); }
.tile .v small { font-size:14px; font-weight:600; margin-left:3px; opacity:.7; }
.tile.big .v { font-size:54px; }
.interval { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:12px 14px; margin-top:10px; display:none; }
.interval .now { font-size:28px; font-weight:700; margin:2px 0; }
.interval .sub { color:var(--dim); font-size:14px; }
.bar { height:6px; background:#ffffff14; border-radius:3px; margin-top:10px; overflow:hidden; }
.bar > div { height:100%; width:0; background:var(--accent); transition:width .5s; }
.controls { margin-top:14px; display:grid; gap:10px; }
button { font:inherit; color:var(--text); background:var(--card); border:1px solid var(--line); border-radius:16px; padding:16px; font-size:18px; font-weight:600; touch-action:manipulation; }
button:active { transform:scale(.98); filter:brightness(1.25); }
button:disabled { opacity:.35; }
#reactions { margin-top:2px; }
#reactions .k { font-size:11px; font-weight:600; letter-spacing:.7px; color:var(--dim); text-transform:uppercase; margin:2px 2px 6px; display:flex; justify-content:space-between; gap:8px; }
#reactions .k small { text-transform:none; letter-spacing:0; font-weight:500; text-align:right; }
.react4 { display:grid; grid-template-columns:1fr 1fr; gap:8px; }
.react4 button { font-size:15px; padding:12px 8px; display:flex; flex-direction:column; align-items:center; gap:2px; line-height:1.15; }
.react4 button b { font-size:11px; color:var(--dim); font-weight:600; }
#toggle, #riders, #uturn { font-size:22px; padding:20px; display:flex; align-items:center; justify-content:center; gap:12px; }
#toggle { background:var(--go); border-color:transparent; color:#fff; box-shadow:0 6px 22px #28a85e40; }
#toggle::before { content:""; width:0; height:0; border-left:16px solid #fff; border-top:10px solid transparent; border-bottom:10px solid transparent; }
#toggle.pause { background:var(--card-hi); box-shadow:none; }
#toggle.pause::before { width:14px; height:18px; border:0; background:linear-gradient(90deg,#fff 0 35%,transparent 35% 65%,#fff 65%); }
#riders, #uturn { background:var(--card-hi); }
#uturn small { font-size:14px; font-weight:500; color:var(--dim); }
#uturn.end { background:var(--accent); color:#fff; }
.adjust { display:grid; grid-template-columns:76px 1fr 76px; gap:10px; align-items:center; background:var(--card); border:1px solid var(--line); border-radius:16px; padding:8px; }
.adjust .mid { text-align:center; }
.adjust .mid .k { font-size:11px; font-weight:600; color:var(--dim); text-transform:uppercase; letter-spacing:.7px; }
.adjust .mid .v { font-size:26px; font-weight:700; font-variant-numeric:tabular-nums; }
.adjust button { font-size:32px; line-height:1; padding:12px 0; background:var(--card-hi); border-radius:12px; }
#adj-v { color:var(--power); }
#finish { color:#ff9c8f; background:transparent; }
#lost { display:none; background:#5a2420; color:#fff; padding:10px 12px; border-radius:12px; margin-bottom:10px; font-size:14px; }
#companion { color:var(--dim); font-size:14px; margin-top:8px; text-align:center; }
#companion b { color:var(--climb); font-weight:600; }
.segment { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:10px 14px; margin-top:10px; display:none; box-shadow:inset 4px 0 0 var(--accent); }
.segment .a { font-size:17px; font-weight:600; }
.segment .b { color:var(--dim); font-size:14px; margin-top:2px; }
.row3 { display:grid; grid-template-columns:1fr 1fr 1fr; gap:10px; }
.row3 button { font-size:16px; padding:14px 6px; }
.row3 small { display:block; font-size:12px; color:var(--dim); font-weight:500; margin-top:2px; }
#notice { position:fixed; left:14px; right:14px; top:calc(10px + env(safe-area-inset-top)); max-width:532px; margin:0 auto; background:var(--card-hi); border:1px solid var(--line); color:var(--text); padding:10px 14px; border-radius:12px; font-size:15px; display:none; box-shadow:0 6px 24px #0008; }
</style></head>
<body>
<header><div class="brand"><img class="logo" src="/icon.png" alt="">PedalMate</div><span id="state" class="chip">…</span></header>
<div id="notice"></div>
<div id="lost">Can't reach PedalMate — is it still running, and is this phone on the same Wi-Fi?</div>
<p id="title"></p>
<div class="grid">
  <div class="tile big" style="--c:var(--power)"><div class="k"><span class="zone" id="z-power"></span>Power · 3 s</div><div class="v"><span id="power">—</span><small>W</small></div></div>
  <div class="tile big" style="--c:var(--heart)"><div class="k"><span class="zone" id="z-hr"></span>Heart rate</div><div class="v"><span id="hr">—</span><small>bpm</small></div></div>
  <div class="tile" id="t-target"><div class="k"><span class="zone" id="z-target"></span><span id="target-k">Target</span></div><div class="v"><span id="target">—</span><small id="target-u">W</small></div></div>
  <div class="tile" style="--c:var(--cadence)"><div class="k" id="third-k">Cadence</div><div class="v"><span id="third">—</span><small id="third-u">rpm</small></div></div>
  <div class="tile" style="--c:var(--climb)"><div class="k"><span class="zone" id="z-grade"></span>Gradient</div><div class="v"><span id="grade">—</span><small>%</small></div></div>
  <div class="tile" style="--c:var(--distance)"><div class="k">Distance</div><div class="v"><span id="dist">0.00</span><small id="dist-u">km</small></div></div>
</div>
<div class="interval" id="interval">
  <div class="sub" id="i-label"></div>
  <div class="now" id="i-now"></div>
  <div class="sub" id="i-next"></div>
  <div class="bar"><div id="i-bar"></div></div>
</div>
<div class="segment" id="segment"><div class="a" id="seg-a"></div><div class="b" id="seg-b"></div></div>
<div id="companion"></div>
<div class="controls">
  <button id="toggle" onclick="act('toggle')"><span id="toggle-t">Start</span></button>
  <button id="riders" onclick="act('riders')" disabled><span id="riders-t">No other riders</span></button>
  <button id="uturn" onclick="act('uturn')" disabled><span id="uturn-t">U-turn</span><small id="uturn-r"></small></button>
  <div id="reactions">
    <div class="k"><span>Reactions</span><small id="react-r"></small></div>
    <div class="react4">
      <button class="react" data-k="1" onclick="act('react1')" disabled><b>1</b>Wave</button>
      <button class="react" data-k="2" onclick="act('react2')" disabled><b>2</b>Thumbs up</button>
      <button class="react" data-k="3" onclick="act('react3')" disabled><b>3</b>Thanks for the pull</button>
      <button class="react" data-k="4" onclick="act('react4')" disabled><b>4</b>On your wheel</button>
      <button class="react" data-k="5" onclick="act('react5')" disabled><b>5</b>Ease up a bit</button>
      <button class="react" data-k="6" onclick="act('react6')" disabled><b>6</b>Let's go!</button>
      <button class="react" data-k="7" onclick="act('react7')" disabled><b>7</b>Nice climb</button>
      <button class="react" data-k="8" onclick="act('react8')" disabled><b>8</b>See you</button>
    </div>
  </div>
  <div class="adjust">
    <button onclick="act('down')" aria-label="Easier">−</button>
    <div class="mid"><div class="k" id="adj-k">Intensity</div><div class="v" id="adj-v">100%</div></div>
    <button onclick="act('up')" aria-label="Harder">+</button>
  </div>
  <div class="adjust" id="gears" style="display:none">
    <button onclick="act('shift_down')" aria-label="Shift to an easier gear">−</button>
    <div class="mid"><div class="k" id="gear-k">Gear</div><div class="v" id="gear-v"></div></div>
    <button onclick="act('shift_up')" aria-label="Shift to a harder gear">+</button>
  </div>
  <div class="row3">
    <button id="skip" onclick="act('skip')">Skip<small>step</small></button>
    <button id="view" onclick="act('view')">Dashboard<small>view</small></button>
    <button id="camera" onclick="act('camera')">Camera<small id="cam">Chase</small></button>
  </div>
  <button id="finish" onclick="if (confirm('Finish and save this ride?')) act('finish')">Finish ride</button>
</div>
<script>
const key = new URLSearchParams(location.search).get('k') || '';
const $ = id => document.getElementById(id);
let failures = 0;
function fmt(v, d) { return v === null || v === undefined ? '—' : Number(v).toFixed(d || 0); }
async function act(a) {
  try { await fetch('/api/do?a=' + a + '&k=' + encodeURIComponent(key), { method: 'POST' }); } catch (e) {}
  setTimeout(poll, 150);
  setTimeout(poll, 500);
}
const esc = (t) => String(t).replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
function zone(id, c) { const z = $(id); z.style.display = c ? 'block' : 'none'; if (c) z.style.background = c; }
function render(s) {
  const chip = $('state');
  chip.textContent = s.state === 'running' ? 'Riding · ' + s.time : s.state === 'paused' ? 'Paused · ' + s.time : 'Ready';
  chip.className = 'chip' + (s.state === 'running' ? ' run' : s.state === 'paused' ? ' pause' : '');
  $('title').textContent = s.title || '';
  $('power').textContent = fmt(s.power);
  zone('z-power', s.power_color);
  $('hr').textContent = fmt(s.hr);
  zone('z-hr', s.hr_color);
  if (s.target !== null && s.target !== undefined) {
    $('target-k').textContent = 'Target'; $('target').textContent = fmt(s.target); $('target-u').textContent = 'W';
    zone('z-target', s.target_color); $('t-target').style.setProperty('--c', 'var(--power)');
  } else {
    $('target-k').textContent = 'Speed'; $('target').textContent = fmt(s.speed, 1); $('target-u').textContent = s.speed_unit || 'km/h';
    zone('z-target', null); $('t-target').style.setProperty('--c', 'var(--speed)');
  }
  const cadenceTarget = s.cadence_target !== null && s.cadence_target !== undefined;
  if (cadenceTarget || (s.cadence !== null && s.cadence !== undefined)) {
    $('third-k').textContent = cadenceTarget ? 'Cadence · target ' + fmt(s.cadence_target) : 'Cadence';
    $('third').textContent = fmt(s.cadence); $('third-u').textContent = 'rpm';
  } else {
    $('third-k').textContent = 'Cadence'; $('third').textContent = '—'; $('third-u').textContent = 'rpm';
  }
  $('grade').textContent = s.grade === null || s.grade === undefined ? '—'
    : (s.grade >= 0.05 ? '+' : '') + fmt(Math.abs(s.grade) < 0.05 ? 0 : s.grade, 1).replace('-', '\u2212');
  zone('z-grade', s.grade_color);
  // As on the ride screen: two decimals under 10, one from there on.
  $('dist').textContent = fmt(s.distance, Math.round(s.distance * 100) < 1000 ? 2 : 1);
  $('dist-u').textContent = s.distance_unit || 'km';
  const iv = s.interval;
  $('interval').style.display = iv ? 'block' : 'none';
  if (iv) {
    $('i-label').textContent = iv.label; $('i-now').textContent = iv.now;
    $('i-next').textContent = iv.next || ''; $('i-bar').style.width = Math.round((iv.progress || 0) * 100) + '%';
    $('i-bar').style.background = iv.color || '#f07028';
  }
  $('companion').innerHTML = s.companion ? esc(s.companion) + (s.draft ? ' · <b>drafting −' + s.draft + '%</b>' : '') : '';
  const seg = s.segment || [];
  $('segment').style.display = seg.length ? 'block' : 'none';
  $('seg-a').textContent = seg[0] || ''; $('seg-b').textContent = seg[1] || '';
  $('notice').style.display = s.notice ? 'block' : 'none';
  $('notice').textContent = s.notice || '';
  const t = $('toggle');
  $('toggle-t').textContent = s.state === 'running' ? 'Pause' : s.state === 'paused' ? 'Resume' : 'Start';
  t.className = s.state === 'running' ? 'pause' : '';
  t.disabled = s.state === 'ready' && !s.can_start;
  const riders = s.riders || { count: 0, hidden: false };
  $('riders-t').textContent = riders.count
    ? (riders.hidden ? 'Show riders (' : 'Hide riders (') + riders.count + ')'
    : 'No other riders';
  $('riders').disabled = !riders.count;
  const ut = s.uturn || { allowed: false, reason: '', end: false };
  $('uturn').disabled = !ut.allowed;
  $('uturn').className = ut.allowed && ut.end ? 'end' : '';
  $('uturn-t').textContent = ut.end ? 'Turn round' : 'U-turn';
  $('uturn-r').textContent = ut.allowed ? '' : (ut.reason || '');
  const re = s.reactions || { allowed: false, reason: '' };
  document.querySelectorAll('button.react').forEach(b => { b.disabled = !re.allowed; });
  $('react-r').textContent = re.allowed ? '' : (re.reason || '');
  $('gears').style.display = s.gear ? 'grid' : 'none';
  $('gear-k').textContent = s.gear_note || 'Gear';
  $('gear-v').textContent = s.gear || '';
  $('adj-k').textContent = s.adjust_label || '';
  $('adj-v').textContent = s.adjust_value || '';
  $('skip').disabled = !s.can_skip;
  $('view').firstChild.textContent = s.view_3d ? 'Dashboard' : '3D view';
  $('camera').disabled = !s.view_3d;
  $('cam').textContent = s.camera || '';
  $('finish').disabled = s.state === 'ready';
}
// One request at a time, a fresh one about four times a second. A slow
// answer is given up after two seconds rather than queued behind, and an
// answer older than one already shown is dropped.
// Each request carries the last one's round trip, for the link
// indicator on the ride screen.
let asked = 0, shown = 0, rtt = -1;
async function poll() {
  const id = ++asked;
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), 2000);
  try {
    const sent = performance.now();
    const r = await fetch('/api/state?k=' + encodeURIComponent(key) + (rtt >= 0 ? '&rtt=' + rtt : ''), { cache: 'no-store', signal: ctl.signal });
    if (!r.ok) throw new Error(r.status);
    const s = await r.json();
    rtt = Math.round(performance.now() - sent);
    if (id > shown) { shown = id; render(s); }
    failures = 0;
  } catch (e) { failures++; }
  clearTimeout(timer);
  $('lost').style.display = failures >= 3 ? 'block' : 'none';
}
async function loop() {
  const t0 = performance.now();
  await poll();
  setTimeout(loop, Math.max(30, 250 - (performance.now() - t0)));
}
loop();
// Keep the screen on while riding, where supported.
if ('wakeLock' in navigator) {
  const lock = () => navigator.wakeLock.request('screen').catch(() => {});
  lock(); document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') lock(); });
}
</script>
</body></html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn request(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_page_and_actions_only_with_the_code() {
        let port = 18642;
        let woken = Arc::new(AtomicBool::new(false));
        let w = woken.clone();
        let r = Remote::start(port, "abc23456".into(), move || {
            w.store(true, Ordering::Relaxed)
        })
        .unwrap();
        r.set_state("{\"state\":\"ready\"}".into());

        let denied = request(port, "GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        let wrong = request(port, "POST /api/do?a=toggle&k=nope HTTP/1.1\r\n\r\n");
        assert!(wrong.starts_with("HTTP/1.1 403"));
        assert!(r.rx.try_recv().is_err());

        let page = request(port, "GET /?k=abc23456 HTTP/1.1\r\n\r\n");
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("<title>PedalMate</title>"));
        let state = request(port, "GET /api/state?k=abc23456 HTTP/1.1\r\n\r\n");
        assert!(state.ends_with("{\"state\":\"ready\"}"), "{state}");
        assert!(r.phone_connected());
        assert_eq!(r.link().round_trip_ms, None);
        // The page's round trips are smoothed; nonsense is ignored.
        for rtt in ["40", "abc", "-5", "inf", "40"] {
            request(
                port,
                &format!("GET /api/state?k=abc23456&rtt={rtt} HTTP/1.1\r\n\r\n"),
            );
        }
        assert_eq!(r.link().round_trip_ms, Some(40.0));
        request(port, "GET /api/state?k=abc23456&rtt=140 HTTP/1.1\r\n\r\n");
        assert_eq!(r.link().round_trip_ms, Some(70.0));
        assert_eq!(r.link().quality(), Quality::Good);
        assert!(page.contains("'&rtt=' + rtt"));

        let ok = request(port, "POST /api/do?k=abc23456&a=skip HTTP/1.1\r\n\r\n");
        assert!(ok.starts_with("HTTP/1.1 200"));
        assert_eq!(r.rx.recv_timeout(Duration::from_secs(1)), Ok(Action::Skip));
        assert!(woken.load(Ordering::Relaxed));
        for (a, want) in [
            ("shift_up", Action::ShiftUp),
            ("shift_down", Action::ShiftDown),
            ("uturn", Action::UTurn),
        ] {
            let ok = request(
                port,
                &format!("POST /api/do?k=abc23456&a={a} HTTP/1.1\r\n\r\n"),
            );
            assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
            assert_eq!(r.rx.recv_timeout(Duration::from_secs(1)), Ok(want));
        }
        assert!(page.contains("act('shift_up')") && page.contains("act('shift_down')"));
        // The U-turn button is on the page, under Show/Hide riders.
        assert!(page.contains("<button id=\"uturn\" onclick=\"act('uturn')\" disabled>"));
        assert!(page.find("id=\"riders\"").unwrap() < page.find("id=\"uturn\"").unwrap());
        let bad = request(port, "POST /api/do?k=abc23456&a=explode HTTP/1.1\r\n\r\n");
        assert!(bad.starts_with("HTTP/1.1 400"));

        // The icon the page shows: the app's own, a whole PNG.
        assert!(page.contains("src=\"/icon.png\""));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /icon.png HTTP/1.1\r\n\r\n").unwrap();
        let mut icon = Vec::new();
        s.read_to_end(&mut icon).unwrap();
        assert!(icon.starts_with(b"HTTP/1.1 200"));
        assert!(icon.ends_with(ICON) && ICON.starts_with(b"\x89PNG"));
    }

    #[test]
    fn show_hide_riders_action() {
        let port = 18643;
        let woken = Arc::new(AtomicBool::new(false));
        let w = woken.clone();
        let r = Remote::start(port, "abc23456".into(), move || {
            w.store(true, Ordering::Relaxed)
        })
        .unwrap();
        r.set_state("{\"state\":\"ready\"}".into());

        assert_eq!(Action::parse("riders"), Some(Action::Riders));
        let page = request(port, "GET /?k=abc23456 HTTP/1.1\r\n\r\n");
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains("<button id=\"riders\" onclick=\"act('riders')\""));
        // It sits right under the big Start/Pause button.
        let at = page.find("id=\"riders\"").unwrap();
        assert!(page.find("id=\"toggle\"").unwrap() < at);
        assert!(at < page.find("class=\"adjust\"").unwrap());

        let denied = request(port, "POST /api/do?a=riders&k=nope HTTP/1.1\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        assert!(r.rx.try_recv().is_err());

        let ok = request(port, "POST /api/do?k=abc23456&a=riders HTTP/1.1\r\n\r\n");
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert_eq!(
            r.rx.recv_timeout(Duration::from_secs(1)),
            Ok(Action::Riders)
        );
        assert!(woken.load(Ordering::Relaxed));
    }

    #[test]
    fn the_phone_has_eight_reaction_buttons() {
        for k in 1..=8u8 {
            assert_eq!(Action::parse(&format!("react{k}")), Some(Action::React(k)));
        }
        for bad in [
            "react",
            "react0",
            "react9",
            "react01",
            "react-1",
            "react1x",
            "reactions",
        ] {
            assert_eq!(Action::parse(bad), None, "{bad}");
        }
        let port = 18644;
        let r = Remote::start(port, "abc23456".into(), || {}).unwrap();
        let page = request(port, "GET /?k=abc23456 HTTP/1.1\r\n\r\n");
        // A Reactions group under the U-turn button, every button off until
        // the app says reactions can go.
        assert!(page.find("id=\"uturn\"").unwrap() < page.find("id=\"reactions\"").unwrap());
        for k in 1..=8 {
            assert!(
                page.contains(&format!("onclick=\"act('react{k}')\" disabled>")),
                "{k}"
            );
        }
        assert!(page.contains("s.reactions"));
        let ok = request(port, "POST /api/do?k=abc23456&a=react3 HTTP/1.1\r\n\r\n");
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert_eq!(
            r.rx.recv_timeout(Duration::from_secs(1)),
            Ok(Action::React(3))
        );
        let bad = request(port, "POST /api/do?k=abc23456&a=react9 HTTP/1.1\r\n\r\n");
        assert!(bad.starts_with("HTTP/1.1 400"), "{bad}");
        let denied = request(port, "POST /api/do?k=nope&a=react3 HTTP/1.1\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        assert!(r.rx.try_recv().is_err());
    }

    #[test]
    fn link_quality_from_gap_and_round_trip() {
        let link = |gap: Option<f32>, rtt: Option<f32>| Link {
            since_seen: gap.map(Duration::from_secs_f32),
            round_trip_ms: rtt,
        };
        assert_eq!(link(None, None).quality(), Quality::Offline);
        assert_eq!(link(Some(5.0), Some(20.0)).quality(), Quality::Offline);
        assert_eq!(link(Some(1.5), Some(20.0)).quality(), Quality::Poor);
        assert_eq!(link(Some(0.2), Some(20.0)).quality(), Quality::Good);
        assert_eq!(link(Some(0.2), Some(120.0)).quality(), Quality::Fair);
        assert_eq!(link(Some(0.2), Some(400.0)).quality(), Quality::Poor);
        assert_eq!(link(Some(0.2), None).quality(), Quality::Good);
        assert_eq!(link(Some(0.8), None).quality(), Quality::Fair);
    }

    #[test]
    fn tokens_are_random_and_readable() {
        let a = new_token();
        let b = new_token();
        assert_eq!(a.len(), 8);
        assert_ne!(a, b);
        assert!(a
            .chars()
            .all(|c| c.is_ascii_alphanumeric() && c != 'l' && c != '1'));
    }
}
