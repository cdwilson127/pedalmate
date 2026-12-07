# PedalMate relay

A small server for riding together. PedalMate apps connect to it, say who
they are, join a road or a private ride, and trade their positions twice a
second. It keeps everything in memory and writes nothing to disk. It speaks
protocol v1 (`relay-wire/`) over WebSocket at `/v1`.

## Run your own server

You need one machine and, for the internet, a name that points at it. The
relay is one program with no settings file.

**Try it on your own network** (plain `ws://`, local addresses only):

```bash
cargo build --release -p pedalmate-relay
target/release/pedalmate-relay --listen 0.0.0.0:9100 --operator "My club"
```

Then give the app `ws://<this machine's address>:9100/v1`.

**On the internet**, put Caddy in front of it. Caddy gets the certificate and
speaks TLS; the relay stays on localhost:

1. Copy the binary to `/usr/local/bin/pedalmate-relay`.
2. Copy `deploy/pedalmate-relay.service` to `/etc/systemd/system/`, set
   `--operator` to who runs it, then
   `systemctl daemon-reload && systemctl enable --now pedalmate-relay`.
3. Put `deploy/Caddyfile` in `/etc/caddy/Caddyfile` with your server's name,
   and reload Caddy.
4. Give the app `wss://<your name>/v1`.

Or with Docker (from the repository root):
`docker build -f relay/deploy/Dockerfile -t pedalmate-relay .` and
`docker run --rm -p 9100:9100 pedalmate-relay --operator "My club"`.

Options (`pedalmate-relay --help`):

| Option | Meaning |
|---|---|
| `--listen ADDR:PORT` | Where riders connect (default `127.0.0.1:9100`). |
| `--health ADDR:PORT` | A second local port that answers `GET /health` (counts only). `/health` is also answered on the main port. |
| `--trusted-proxy IP` | Believe `X-Forwarded-For` from this address only (repeat for more). Without it every rider counts as the address they connect from. |
| `--operator TEXT` | Who runs this server; riders see it in Settings. |
| `--max-room N` | Riders per room (100). |
| `--max-connections N` | Connections in all (2,000). |
| `--max-per-ip N` | Connections from one address (8). |

Limits, all in memory: 8 connections and 20 new connections a minute per
address, 2,000 in all; Hello within 5 s; 15 s of silence ends a connection;
state messages at most 5 a second; 5 room lookups a minute per address and
200 a minute for the whole server; a kit change every 10 s.

The `deploy/pedalmate-relay.service` unit gives the program no place to write
at all (`DynamicUser`, `ProtectSystem=strict`, empty `/tmp`, no
`StateDirectory`), so "nothing is stored" is enforced by the system, not only
promised. Check it with `systemd-analyze security pedalmate-relay`.

### What this server receives and keeps

While a rider is connected, their app sends the server:

- a random number made once per install, used only to give a rider who
  reconnects within 60 seconds the same place in the room. It is kept in
  memory, never logged and never passed to other riders;
- the name they chose and the colours of their kit and bike;
- a code for the road they are on, worked out from its shape;
- twice a second, where they are on that road, their speed and power, and
  whether they are paused;
- for a private ride, the ride's code (and, from the rider who starts it,
  the road). The server makes the code itself when a ride is started; apps
  can't pick one.

Nothing else: not heart rate, cadence, weight, FTP, past rides or where they
are in the world.

The server passes names, kit and positions to the riders in the same room
and forgets them when the rider leaves (a dropped rider's place is held for
60 seconds, then forgotten). Nothing is written to disk. The only log is one
line a minute with counts (riders, rooms, connections) and error messages:
no names, no addresses, no install numbers. Like any server it sees the
address a rider connects from; it uses it only to limit connections and room
lookups from one address, keeps those counts in memory for a minute or so,
and never passes it on. The Caddyfile here keeps no access log: if you add
one, your server will keep addresses, and your own privacy note should say so.

Room counts (the "riders on this road" numbers) count real riders only, and
never list private rides.

## Fill a ride with 100 or 1,000 riders for testing

`relay-bots` opens simulated riders against a relay, to try the app with a
crowd or to load the server. Each has its own name (some long), kit and
ability, rides at 2 Hz, sits in or attacks, and some pause, drop out and
come back. It prints a line a second: riders connected, messages and bytes a
second each way, the relay's reject counts, and (with `--measure-pid`) the
relay's CPU and memory. Start a relay that trusts the bots' made-up addresses
(each bot claims its own, so the 8-per-address limit doesn't stop them):

```bash
cargo run --release -p pedalmate-relay --bin pedalmate-relay -- --trusted-proxy 127.0.0.1
```

**100 riders** in a bunch on Valley Loop, then open the app on that road:

```bash
cargo run --release -p pedalmate-relay --bin relay-bots -- --url ws://127.0.0.1:9100/v1 --riders 100
```

**1,000 riders** spread round Lakeside, with 30 leaving and 30 joining a minute:

```bash
cargo run --release -p pedalmate-relay --bin relay-bots -- --url ws://127.0.0.1:9100/v1 --riders 1000 --route lakeside --layout spread --churn 30
```

To **start a private ride** and fill it, add `--private`. The first bot asks
the relay for a new ride, the relay makes the code, and the bots print it
("private ride made. Code: K7M-4PX") so you can type it into the app:

```bash
cargo run --release -p pedalmate-relay --bin relay-bots -- --riders 50 --route lakeside --private
```

To fill a **private ride you started in the app**, use the code the app
shows. The bots join that ride (they never make one) and ride its road:

```bash
cargo run --release -p pedalmate-relay --bin relay-bots -- --riders 50 --code K7M-4PX
```

(A private ride never splits into shards, so at most 100 riders fit; the
rest are refused with code 5 and retry. A code that is wrong or whose ride
has ended is refused with code 7, "no ride with that code".)

Other options: `--route <id>` (valley-loop, lakeside, col-loop, island-coast,
hairpin-pass, sakura-lake, criterium), `--layout bunch|spread`,
`--around-km X` (centre the bunch X km along the road), `--churn N`, `--private`,
`--seconds S`, `--measure-pid <relay pid>`, `--seed N`, `--help`. Plain
`ws://` only, so test against a relay directly, not through Caddy.

`--reactions` has each bot send a random reaction now and then (one every
20 to 40 s) and print the ones it receives; with `--react-to NAME` they are
aimed at the rider called NAME (the app's rider), so the app shows its toast.

### Testing with delay

`relay-lag` is a test-only proxy that holds every byte, each way, for a
delay plus or minus some jitter (order kept), so two apps on one PC can be
tried as if on a slow link. It is its own program, listens only on a loopback
address and says so loudly on start; the relay itself cannot add delay.
Point the apps at the proxy's port:

```bash
cargo run --release -p pedalmate-relay --bin relay-lag -- --to 127.0.0.1:9100 --listen 127.0.0.1:9101 --delay-ms 300 --jitter-ms 50
```

### Numbers, dev PC (not the CX22)

Windows 11 dev PC, relay and bots on the same machine, release builds, one
open road, bunch layout, 60 s:

| Riders | Relay CPU (average, share of one core) | Relay memory (peak) | Relay out | Relay in |
|---|---|---|---|---|
| 100 | about 3% | about 22 MB | 1.64 kB/s per rider, 164 kB/s in all | 0.04 kB/s per rider |
| 1,000 | about 31% | about 149 MB | 1.66 kB/s per rider, 1.66 MB/s in all | 0.04 kB/s per rider |

These are WebSocket frame bytes (no TCP/IP headers, no TLS). They say what a
PC can do with the bots using the same CPU; the real figures are the CX22's.
