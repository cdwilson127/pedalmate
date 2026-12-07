//! `pedalmate-relay`: see `relay/README.md` ("Run your own server").

use relay::{Config, Relay};
use std::net::{IpAddr, SocketAddr};

const HELP: &str = "pedalmate-relay: a small server for riding together

  --listen ADDR:PORT      where riders connect (default 127.0.0.1:9100)
  --health ADDR:PORT      a second local port that answers /health
  --trusted-proxy IP      believe X-Forwarded-For from this address (repeat for more)
  --operator TEXT         who runs this server (shown to riders; 64 bytes at most)
  --max-room N            riders per room (default 100)
  --max-connections N     connections in all (default 2000)
  --max-per-ip N          connections from one address (default 8)

Nothing is written to disk. The log is one count line a minute and errors.";

fn parse() -> Result<Config, String> {
    let mut cfg = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "--listen" => cfg.listen = val()?.parse::<SocketAddr>().map_err(|e| e.to_string())?,
            "--health" => {
                cfg.health = Some(val()?.parse::<SocketAddr>().map_err(|e| e.to_string())?)
            }
            "--trusted-proxy" => cfg
                .trusted_proxies
                .push(val()?.parse::<IpAddr>().map_err(|e| e.to_string())?),
            "--operator" => cfg.operator = val()?,
            "--max-room" => cfg.max_room = val()?.parse().map_err(|_| "bad --max-room")?,
            "--max-connections" => {
                cfg.max_connections = val()?.parse().map_err(|_| "bad --max-connections")?
            }
            "--max-per-ip" => cfg.max_per_ip = val()?.parse().map_err(|_| "bad --max-per-ip")?,
            other => return Err(format!("unknown argument {other} (try --help)")),
        }
    }
    if cfg.operator.len() > relay_wire::OPERATOR_MAX {
        return Err(format!(
            "--operator is over {} bytes",
            relay_wire::OPERATOR_MAX
        ));
    }
    Ok(cfg)
}

#[tokio::main]
async fn main() {
    let cfg = match parse() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("pedalmate-relay: {e}");
            std::process::exit(2);
        }
    };
    let relay = match Relay::bind(cfg).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("pedalmate-relay: error cannot listen: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("pedalmate-relay: info listening on {}", relay.local_addr());
    tokio::select! {
        _ = relay.run() => {}
        _ = tokio::signal::ctrl_c() => eprintln!("pedalmate-relay: info stopping"),
    }
}
