//! Small rate limiters and the per-address bookkeeping. Everything here is
//! held in memory only and forgotten when it ages out.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

/// At most `max` events in any `window`.
pub struct Window {
    max: usize,
    window: Duration,
    times: VecDeque<Instant>,
}

impl Window {
    pub fn new(max: usize, window: Duration) -> Window {
        Window {
            max,
            window,
            times: VecDeque::new(),
        }
    }

    /// Counts an event, or says how long to wait.
    pub fn allow(&mut self, now: Instant) -> Result<(), Duration> {
        self.prune(now);
        if self.times.len() >= self.max {
            let oldest = self.times.front().copied().unwrap_or(now);
            return Err((oldest + self.window).saturating_duration_since(now));
        }
        self.times.push_back(now);
        Ok(())
    }

    fn prune(&mut self, now: Instant) {
        while let Some(t) = self.times.front() {
            if now.saturating_duration_since(*t) >= self.window {
                self.times.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn is_idle(&mut self, now: Instant) -> bool {
        self.prune(now);
        self.times.is_empty()
    }
}

/// A token bucket: `rate` a second, bursts up to `cap`.
pub struct Bucket {
    tokens: f64,
    cap: f64,
    rate: f64,
    last: Instant,
}

impl Bucket {
    pub fn new(cap: f64, rate: f64, now: Instant) -> Bucket {
        Bucket {
            tokens: cap,
            cap,
            rate,
            last: now,
        }
    }

    pub fn allow(&mut self, now: Instant) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + dt * self.rate).min(self.cap);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// An address as limits see it: an IPv6 address counts as its /64, since one
/// home gets a whole /64.
pub fn limit_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let mut o = v6.octets();
            o[8..].fill(0);
            IpAddr::V6(Ipv6Addr::from(o))
        }
        v4 => v4,
    }
}

/// The address a connection counts as: the peer's, unless the peer is a
/// configured trusted proxy, in which case the last address in
/// `X-Forwarded-For` (the one the proxy itself added). A header from anyone
/// else is ignored, so a rider can't pick their own address.
pub fn client_ip(peer: IpAddr, forwarded: Option<&str>, trusted: &[IpAddr]) -> IpAddr {
    let peer = peer.to_canonical();
    let peer_key = limit_key(peer);
    if !trusted.iter().any(|t| t.to_canonical() == peer) {
        return peer_key;
    }
    forwarded
        .and_then(|h| h.rsplit(',').next())
        .and_then(|last| last.trim().parse::<IpAddr>().ok())
        .map(limit_key)
        .unwrap_or(peer_key)
}

/// Connections and new connections per address, and lookups per address.
#[derive(Default)]
pub struct IpTable {
    conns: HashMap<IpAddr, usize>,
    newcomers: HashMap<IpAddr, Window>,
    lookups: HashMap<IpAddr, Window>,
}

impl IpTable {
    /// Counts a new connection from `ip` unless it has too many or is
    /// connecting too fast.
    pub fn connect(
        &mut self,
        ip: IpAddr,
        max_conns: usize,
        new_per_min: usize,
        now: Instant,
    ) -> Result<(), Duration> {
        let n = self.conns.get(&ip).copied().unwrap_or(0);
        if n >= max_conns {
            return Err(Duration::from_secs(30));
        }
        self.newcomers
            .entry(ip)
            .or_insert_with(|| Window::new(new_per_min, Duration::from_secs(60)))
            .allow(now)?;
        *self.conns.entry(ip).or_insert(0) += 1;
        Ok(())
    }

    pub fn disconnect(&mut self, ip: IpAddr) {
        if let Some(n) = self.conns.get_mut(&ip) {
            *n -= 1;
            if *n == 0 {
                self.conns.remove(&ip);
            }
        }
    }

    pub fn lookup(&mut self, ip: IpAddr, per_min: usize, now: Instant) -> Result<(), Duration> {
        self.lookups
            .entry(ip)
            .or_insert_with(|| Window::new(per_min, Duration::from_secs(60)))
            .allow(now)
    }

    /// Forgets addresses that have gone quiet.
    pub fn sweep(&mut self, now: Instant) {
        self.newcomers.retain(|_, w| !w.is_idle(now));
        self.lookups.retain(|_, w| !w.is_idle(now));
    }

    pub fn addresses(&self) -> usize {
        self.conns.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn forwarded_header_counts_only_from_the_trusted_proxy() {
        let proxy = ip("10.0.0.1");
        let h = Some("1.1.1.1, 2.2.2.2");
        assert_eq!(client_ip(proxy, h, &[proxy]), ip("2.2.2.2"));
        // Not the proxy: the header is ignored.
        assert_eq!(client_ip(ip("9.9.9.9"), h, &[proxy]), ip("9.9.9.9"));
        // No proxy configured: ignored.
        assert_eq!(client_ip(proxy, h, &[]), proxy);
        // Garbage from the proxy: fall back to the proxy.
        assert_eq!(client_ip(proxy, Some("nonsense"), &[proxy]), proxy);
        assert_eq!(client_ip(proxy, None, &[proxy]), proxy);
    }

    #[test]
    fn ipv6_counts_by_its_64() {
        assert_eq!(
            limit_key(ip("2001:db8::1:2:3:4")),
            limit_key(ip("2001:db8::9:9:9:9"))
        );
        assert_ne!(
            limit_key(ip("2001:db8:0:1::1")),
            limit_key(ip("2001:db8:0:2::1"))
        );
    }

    #[test]
    fn window_allows_n_then_waits() {
        let t = Instant::now();
        let mut w = Window::new(2, Duration::from_secs(60));
        assert!(w.allow(t).is_ok());
        assert!(w.allow(t).is_ok());
        assert!(w.allow(t).is_err());
        assert!(w.allow(t + Duration::from_secs(61)).is_ok());
    }

    #[test]
    fn reactions_burst_3_then_one_per_3_s() {
        let t = Instant::now();
        let mut b = Bucket::new(3.0, 1.0 / 3.0, t);
        assert!(b.allow(t) && b.allow(t) && b.allow(t));
        assert!(!b.allow(t));
        assert!(!b.allow(t + Duration::from_secs(2)));
        assert!(b.allow(t + Duration::from_secs(3)));
        assert!(!b.allow(t + Duration::from_secs(4)));
        assert!(b.allow(t + Duration::from_secs(6)));
        // Idle for a long time: a burst of 3 again, not more.
        let later = t + Duration::from_secs(600);
        assert!(b.allow(later) && b.allow(later) && b.allow(later));
        assert!(!b.allow(later));
    }

    #[test]
    fn bucket_refills() {
        let t = Instant::now();
        let mut b = Bucket::new(2.0, 1.0, t);
        assert!(b.allow(t) && b.allow(t) && !b.allow(t));
        assert!(b.allow(t + Duration::from_secs(1)));
    }
}
