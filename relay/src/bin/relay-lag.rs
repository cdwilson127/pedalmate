//! `relay-lag`: a test-only TCP proxy that puts a one-way delay and jitter on
//! every byte between an app and a relay, so two apps on one PC can be tried
//! as if on a slow link (see `relay/README.md`, "Testing with delay").
//!
//! It is a separate program on purpose: the relay itself has no way to add
//! delay, so a real server cannot be started in this mode by accident. It
//! only listens on a loopback address, and says so loudly on start.
//!
//!   relay-lag --to 127.0.0.1:9100 --listen 127.0.0.1:9101 --delay-ms 300 --jitter-ms 50
//!
//! Each chunk read is held for the delay plus or minus the jitter, and
//! never overtakes the one before it (a TCP stream keeps its order).

use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

const HELP: &str = "relay-lag: TESTING ONLY. A proxy that delays every byte, each way.

  --to ADDR:PORT        the relay to talk to (default 127.0.0.1:9100)
  --listen ADDR:PORT    where apps connect: a loopback address (default 127.0.0.1:9101)
  --delay-ms N          one-way delay (required)
  --jitter-ms N         plus or minus this much, order kept (default 0)
  --seed N              repeat a run exactly (default: from the clock)";

#[derive(Clone, Copy)]
struct Lag {
    delay: Duration,
    jitter: Duration,
}

/// Small deterministic random numbers (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}

/// Reads `from`, holds each chunk for its time, writes it to `to`.
async fn pump(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, lag: Lag, seed: u64) {
    let (tx, mut rx) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let writer = tokio::spawn(async move {
        while let Some((due, bytes)) = rx.recv().await {
            tokio::time::sleep_until(due.into()).await;
            if to.write_all(&bytes).await.is_err() {
                return;
            }
        }
        let _ = to.shutdown().await;
    });
    let mut dice = Dice(seed | 1);
    let mut last = Instant::now();
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let off = Duration::from_micros(dice.below(lag.jitter.as_micros() as u64 * 2 + 1));
        let due = (Instant::now() + (lag.delay + off).saturating_sub(lag.jitter)).max(last);
        last = due;
        if tx.send((due, buf[..n].to_vec())).is_err() {
            break;
        }
    }
    drop(tx);
    let _ = writer.await;
}

async fn serve(app: TcpStream, to: SocketAddr, lag: Lag, seed: u64) {
    let Ok(relay) = TcpStream::connect(to).await else {
        return;
    };
    let _ = (app.set_nodelay(true), relay.set_nodelay(true));
    let (ar, aw) = app.into_split();
    let (rr, rw) = relay.into_split();
    tokio::join!(pump(ar, rw, lag, seed), pump(rr, aw, lag, seed ^ 0x9E37));
}

fn parse() -> Result<(SocketAddr, SocketAddr, Lag, u64), String> {
    let mut listen: SocketAddr = "127.0.0.1:9101".parse().unwrap();
    let mut to: SocketAddr = "127.0.0.1:9100".parse().unwrap();
    let (mut delay, mut jitter) = (None, 0u64);
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |t| t.as_nanos() as u64);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a} needs a value"));
        let num = |v: String| v.parse::<u64>().map_err(|_| format!("{a}: not a number"));
        match a.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "--listen" => listen = val()?.parse().map_err(|_| "bad --listen")?,
            "--to" => to = val()?.parse().map_err(|_| "bad --to")?,
            "--delay-ms" => delay = Some(num(val()?)?),
            "--jitter-ms" => jitter = num(val()?)?,
            "--seed" => seed = num(val()?)?,
            other => return Err(format!("unknown argument {other} (try --help)")),
        }
    }
    if !listen.ip().is_loopback() {
        return Err("--listen must be a loopback address: this is a test tool".into());
    }
    let delay = delay.ok_or("--delay-ms is required")?;
    let lag = Lag {
        delay: Duration::from_millis(delay),
        jitter: Duration::from_millis(jitter.min(delay)),
    };
    Ok((listen, to, lag, seed))
}

#[tokio::main]
async fn main() {
    let (listen, to, lag, seed) = match parse() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("relay-lag: {e}");
            std::process::exit(2);
        }
    };
    let listener = match TcpListener::bind(listen).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("relay-lag: cannot listen on {listen}: {e}");
            std::process::exit(1);
        }
    };
    eprintln!(
        "relay-lag: WARNING TEST TOOL: every byte is delayed {} ms (+/- {} ms) each way, {listen} -> {to}. Never in front of riders.",
        lag.delay.as_millis(),
        lag.jitter.as_millis()
    );
    let mut n = 0u64;
    loop {
        tokio::select! {
            Ok((app, _)) = listener.accept() => {
                n += 1;
                tokio::spawn(serve(app, to, lag, seed.wrapping_add(n * 7919)));
            }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
}
