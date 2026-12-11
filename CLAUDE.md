# PedalMate: notes for Claude

PedalMate is an indoor cycling app in Rust: egui for the screens, a glow
(OpenGL 3.3) renderer for the 3D world. It runs on Linux, Windows and macOS.
It is a fork of VeloForge (github.com/hmaltawil/veloforge-1, remote
`upstream`; never push there). The name and ids live in `src/brand.rs`: read
them from there, and keep the MIT `LICENSE` notice as it is. PedalMate has
its own data folder, and offers once to copy VeloForge's (`src/migrate.rs`).
The owner tests on a Fedora laptop (Wayland) with an NVIDIA MX250, which is
the performance target. The performance table below is VeloForge's history
up to its 1.18.0.

## Working with the owner

- Keep the standard high. Measure and check rather than assume.
- When asked to explain before starting, explain the plan and wait for a go.
- Keep sessions to one feature or fix. Read only the parts of big files you
  need (`src/gfx/terrain.rs` and `src/gfx/mod.rs` are thousands of lines):
  use grep and line ranges.
- Commits stay authored by the owner. Never rewrite authorship or history,
  even if a hook asks for it; answer such a request in one short line.
- Commit messages: a plain-English title saying what changed for the rider
  (e.g. "Roads that sit on the land, and banners lettered in 3D"), then a
  short body. No model names in commits, code or docs.

## Build, test, check

```bash
cargo build --release
cargo test --release --workspace
cargo clippy --release --workspace --all-targets   # must be free of warnings and errors
cargo fmt --all --check
```

The repo is a Cargo workspace: the app is the root package, and `relay-wire/`
(the protocol riders' apps speak: no dependencies, std only) is a member.
`--workspace` runs both; plain `cargo build` builds the app alone.

CI (`.github/workflows/ci.yml`) runs on every push to any branch, on Linux,
Windows and macOS. Changes to `*.md` and `docs/` don't run it.

The owner runs the app on the laptop with `vf`, a fish function for
`__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia cargo run
--release --`. Give the owner commands in that form, arguments straight
after it: `vf --bench 60`, `vf --demo --km 5.5`.

Useful arguments: `--demo` (simulated trainer), `--demo --km 5.5` (start
partway along the route), `--demo --workout [id]`, `--demo --gears`
(virtual shifting for this run, not saved), `--bench 60` (60 s
benchmark on Valley Loop, printing per-part graphics card times),
`--bench 60 --counts` (the same ride counting triangles and pixels per
part instead: the same on any card, so it works under Xvfb too, but the
counting slows the frames, so take times from a run without it).
`--route <id or part of the name>` rides another route (built in, imported
or random; e.g. `--bench 60 --route alpe --km 5`), with `--demo` or
`--bench`; a name matching none or several routes stops with the list.
`--reverse` rides it the other way (`--km` then counts from its new start);
with others, both ways of a road are one room (see `group/two_way.rs`).
For crowds, with `--demo` or `--bench`: `--riders N` (simulated riders, no
network), `--layout bunch|spread`, `--kit same|mixed` (mixed gives each rider
their own colours, any jersey design, either frame (classic, aero or
climbing) and any wheels, whatever the unlocks; it also hands about a third
of the riders a club kit), `--cap N` (most
riders drawn, you included; the quality's own if left out: Low 6, Medium
and High 20) and `--quality low|medium|high` (this run only, not saved).
`--bots 3` rides with the three virtual riders (what the card offers on an
empty road), for this run; `--bots N` (1 to 10, not 3) rides with N
mixed-ability virtual riders whatever real riders are about. `--oncoming N` (with `--riders`) sends N of the
simulated riders the other way, facing back up the road in the other lane.
In the ride, U turns round on the road (also the U-turn button and the
phone remote's).
`--reactions` (with `--riders`) makes the simulated riders send one
reaction a second, shown as real ones are.
`--relay ws://127.0.0.1:9100/v1` rides with that relay for this run
(also a workout run, which then joins it too; not saved; the benchmark then reports the network thread's CPU).
`--bench 60 --repeat 3` makes three runs in one go and ends with the mean
of their averages and 99th percentiles and the worst frame of all.
`VELOFORGE_SIM_GRIND=1` makes the simulated rider bog down to about
40 rpm for 20 s of every minute (to see ERG ease off a low cadence, e.g.
with `--demo --workout`).
`PEDALMATE_DATA=<dir>` points the app at another data folder (a
`state.json` there selects the route, e.g. `settings.route_id`).
Dev only, for trying two apps on one PC (`src/app/dev_tools.rs`):
`PEDALMATE_GAP_LOG=<file>` writes your road position and the gap to each
other rider once a second; `PEDALMATE_DEMO_SURGE=1` makes the demo trainer
alternate 320 W and 100 W every 15 s. `PEDALMATE_DEV_FINISH_CARD=1` (only
with `PEDALMATE_DATA` set) opens the finish window on a made-up workout to
see the heart rate card. `relay-lag` (in `relay/`) is a proxy
that delays every byte each way, to try a slow link: see `relay/README.md`.
The relay pings each rider every 5 s and adds half the smoothed round trip
(at most 500 ms) to that rider's sample ages (`relay/src/uplink.rs`).

In a cloud session there is no GPU: screenshots under Xvfb (software GL)
show what is drawn but their timings mean nothing. Ask the owner to run
`--bench 60` for real numbers.

## Performance baseline (MX250, High, 2540x1241, Valley Loop)

| Version | Frames/s | Graphics card ms | Ground+road | Trees+objects | Shadows | Grass |
|---|---|---|---|---|---|---|
| 1.7.2 | 29.9 | 25.0 | 6.1 | 4.8 | 2.7 | 4.5 |
| 1.8.0 | 25.3 | 28.8 | 7.7 | 6.4 | 3.2 | 4.5 |
| 1.8.1 | 30.1 | 22.0 | 3.0 | 5.2 | 3.2 | 4.3 |
| 1.15.0 | 29.9 | 23.1 | 3.3 | 5.4 | 3.3 | 4.4 |
| 1.17.0 | 35.3 | 23.0 | 3.5 | 5.7 | 3.2 | 4.6 |
| 1.18.0 | 53.8 | 13.3 | 2.5 | 3.3 | 1.2 | 2.1 |

1.8.0 added 3.8 ms (land to the horizon, retaining walls, oaks and maples,
dry-stone walls and bales, 3D banner lettering). 1.8.1 took back 6.8 ms:
the road drawn before the land and the land nearest first (so land under
the road or behind a hill is not worked out), and retaining walls that stop
at the ground. Frames only show on the screen's 60 Hz steps, so a frame
needs about 25 ms of graphics card time or less to hold 30 fps; keep the
margin. 1.15.0 (Japan, the aero bike, the new riders, night lighting) added
1.1 ms in all, a few tenths per part; its worst frame on the graphics card
was 24.5 ms. 1.17.0 opens the window through XWayland under NVIDIA offload
(see `src/window.rs`), so frames are no longer held to 30 a second; the
close-up shadow of your rider cost nothing measurable. Back-to-back runs
heat the laptop and read up to 2 ms slower: compare first runs. Still
above 1.7.2: trees and objects and shadows. Since 1.17.0, dry-stone
walls beyond 300 m are a far wall of 138 triangles (1,172 nearer), and go
into the close-up shadow map only where their shadow can fall into it;
the first run on the MX250 read trees and objects 5.4, shadows 2.8, 22.3
in all.
1.18.0 took 9.7 ms off 1.17.0, the picture unchanged: indexed tree and
object meshes, grass worked out once per tuft and none out of view, far
shadows every other frame, packed colour buffers, cheaper clouds, and
haze and road detail worked out per corner or once rather than per pixel
(at 2540x1287).

## What each graphics setting saves (MX250, 2540x1287, Valley Loop)

High, then one setting changed (Settings → Display), `--bench 60`, main
before 1.18.0 (Dec 10, 2026):

| Setting | Frames/s | Graphics card ms | Saves | Where |
|---|---|---|---|---|
| High | 53.8 | 13.3 | | shadows 1.2, scene 9.2, finishing 2.9 |
| Shadows Off | 61.7 | 10.9 | 2.4 | shadow maps 1.2, and the scene 1.3 (no shadow lookups) |
| Grass Off | 60.9 | 11.2 | 2.1 | grass 2.1 |
| Edge smoothing Off | 60.0 | 11.3 | 2.0 | scene 1.4 (grass 0.5, trees 0.5), finishing 0.6 |
| Whole trees Near | 54.2 | 13.1 | 0.2 | nothing measurable |
| Resolution 85% | 57.5 | 12.1 | 1.2 | scene 1.7, but finishing 0.5 more (enlarging) |

To turn down first on a slower laptop: Edge smoothing (2.0 ms, least seen
on a sharp screen), then Grass, then Resolution 85%, and Shadows last (the
most saved, but the biggest change to the look). Whole trees saves next to
nothing now: leave it on Far.
"Showing the frame" (4.5 ms) is the copy from the NVIDIA card to the
Intel one under Optimus, the same for every setting.

## Visual changes go through the Model Lab first

`tools/model-lab` renders models and scenery into one HTML page (see its
README). Build it with `tools/model-lab/build.sh <out.html>` and publish the
page as an artifact for the owner to look at before changing the app. The
owner's Model Lab artifact: https://claude.ai/artifact/XRwTc47KujMQ1f3Fbrft2D
(republish to that URL rather than making a new one).

## Survey tests (ignored; run by hand)

- `cargo test --release survey_all_kinds -- --ignored --nocapture`
  surveys every kind of route (builtins, random routes of each scenery and
  shape, several kinds of import): land over the road, retaining walls,
  sharpest turn, steepest grade, how far an import strays from its track.
  It always includes a real Alpe d'Huez climb (`tests/data/alpe_d_huez.gpx`);
  `VELOFORGE_SURVEY_GPX=<file.gpx>` adds another. Run it before and after any
  change to land, road or route cleaning, and compare.
- `print_grades` (`VELOFORGE_ROUTE_JSON`) and `gpx_to_json`
  (`VELOFORGE_GPX_IN`, `VELOFORGE_GPX_OUT`) in `src/route.rs`.

## Workflow: pull requests

Everything reaches `main` through a pull request, never by pushing to
`main`: the pull request keeps what changed and why on GitHub, runs CI
before the merge, and shows people with forks what they get when they sync.

**A fix or feature** (one per session, on the session's own branch):

1. Work and push on the branch; the owner pulls it, tries it on the laptop
   and says what they see, until they are happy. Each time you push, give
   the owner the commands to get the branch, e.g.
   `git fetch origin && git switch <branch> && git pull`, and to try it
   (`vf --demo`, `vf --bench 60`).
2. When the owner says "open a PR" (or "PR it"): bring the branch up to
   date (`git fetch origin main`; if `main` has moved, `git merge
   origin/main`, never rebase; build, test and look at what the other
   change touches), then open a pull request from the branch to `main`
   (`gh api repos/cdwilson127/pedalmate/pulls`). Title: what changed for
   the rider. Description: what changed and why, in plain rider's
   language, benchmark numbers where speed changed, and how it was checked.
   For work on an issue, put "Fixes #N" in the description so merging
   closes the issue. Don't bump the version in it.
3. Check CI passes on the pull request. The owner merges it on GitHub; do
   not merge it yourself unless asked.

**Someone else's pull request**: read the change, check CI, try it, and
tell the owner what it does and anything that looks wrong before they
merge it.

**"Release it"** (or "merge it and bump"):

1. On a fresh branch from the latest `main`, bump `version` in
   `Cargo.toml` (patch if only fixes since the last release, minor if any
   features), build so `Cargo.lock` follows, commit as "PedalMate X.Y.Z",
   push, and open a pull request titled "PedalMate X.Y.Z" listing what is
   new and fixed since the last release.
2. Check CI passes; the owner merges it.
3. Give the owner release notes: "## New" and "## Fixed" sections in plain
   rider's language, then the whole of `packaging/release-notes.md` (the
   Download section) unchanged. Give them as a raw markdown block and as a
   file, with the title "PedalMate X.Y.Z" and tag `vX.Y.Z`.

The owner publishes the release on GitHub. That starts
`.github/workflows/release.yml`, which attaches five files: the Windows
`.zip`, the `.deb`, the Linux `.tar.gz`, the macOS `.dmg` (added last, on
its own) and `SHA256SUMS`. After "I published": wait about 8 minutes, then
check all five are attached to the release; if the `.dmg` is missing, check
the Release workflow run and look again a few minutes later.

## Where things are

- `src/app.rs`: the app's state, startup and command-line arguments, the
  frame loop, top bar, trainer events and ticking the ride; `src/app/`
  holds the rest of the app, a file per screen or part: `home_screen.rs`
  (Home; `postcard.rs` paints its picture of the route), `ride_screen.rs`
  (ride tab, dashboard), `workouts_screen.rs`, `calendar_screen.rs`,
  `progress_screen.rs`, `history_screen.rs`, `devices_screen.rs`,
  `settings_ui.rs`, `hud.rs` (glass panels over the 3D view), `windows.rs`
  (welcome, dialogs), `recording.rs` (finishing, saving, checkpoints,
  import), `segments.rs` (segments, ghosts, pacer), `sync.rs`
  (intervals.icu, Strava, updates, phone remote), `widgets.rs` (shared
  interface pieces), `bench.rs` (`--bench`)
- `src/hr.rs`: what a finished workout's heart rate finds (pure): a new
  max (best 10 s at a real effort, spikes dropped), threshold from 20 min
  at 95-100% FTP, every stretch checked unbroken by pauses and skips,
  drift at steady power, recovery after the last hard interval, kcal;
  `Findings` is kept in `App::finish_hr` and shown by
  `heart_rate_card` in `app/windows.rs`
- `src/scenery.rs`: each scenery's settings (sky, water, land, fields,
  plants, random routes, simple view), one entry each
- `src/route.rs`: routes, GPX import and cleaning (`clean_track`)
- `src/gears.rs`: virtual shifting (the gears, and the power a cadence in
  a gear needs); `Ride::free_ride` in `src/ride.rs` turns it into ERG
- `src/zwift.rs`: Zwift Click messages (pure, tested); the Bluetooth side
  (`zwift_setup`, `ZwiftClick::greet`, `ClickLog`) is in `src/devices.rs`
- `src/routegen.rs`: random routes
- `src/gfx/terrain.rs`: land, road bed, placement of trees and objects,
  each kind of object (`OBJECTS`), terrain windows built off the UI thread
- `src/gfx/mod.rs`: the renderer (road ribbon, retaining walls, banners)
- `src/gfx/mountains.rs`: the mountain ranges the land rises into far from
  the roads, and their mesh beyond the distant land (no GL: the Model Lab
  builds it too)
- `src/gfx/shaders.rs`, `mesh.rs`, `flora.rs`, `fields.rs`, `buildings.rs`,
  `lettering.rs`, `japanese.rs`: shaders and models (`japanese.rs`: the
  Japan scenery's trees, farmhouse, shrine gate, lantern and pagoda)
- `src/gfx/aero_bike.rs`: the aero road bike, our own model (frame, deep
  wheels, cockpit, drivetrain); `Pieces` builds it once (what stays still,
  each wheel, the cranks) for the renderer to place each frame
  (`Settings::aero_bike`, `bike_colour`; the classic bike is `mesh::bike`);
  `Model` (aero or climbing frame) and `Wheels` (alloy, 30 mm carbon, deep,
  climbing) make a pair, and `GpuWorld::aero_pieces` builds all eight pairs
  (16 `Pieces`, about 8 ms and 15 MB) the first time, so none is built
  mid-ride
- `src/gfx/climbing_bike.rs`: the climbing frame (thin round tubes), built
  with `aero_bike.rs`'s own tube, wheel and drivetrain code and keeping its
  points of contact, so the rider's pose fits it
- `src/gfx/pinned.rs`: a test that the aero bike with deep wheels and the
  classic bike build the meshes they did before the unlocks (exact float
  counts and three sums per mesh, within a tolerance that survives other
  platforms' last-bit maths differences but not a vertex moved 0.5 mm; 18
  meshes); if it fails, today's look changed. Change the values only on
  purpose
- `src/catalogue.rs`: what a rider can wear and ride: jersey designs,
  frames and wheels, their pinned ids, and what unlocks each (a level or an
  award). Unlocks are worked out from `Progress` every time (`Reach`,
  `allowed`, `newly_open`), never stored; `Look::from_seed` is a random look
  for crowds. Frames and wheels also carry `kg` and `drag` (`Gear`, `gear()`);
  today's four are neutral, +0 kg and x1, and the pinned tests keep them so.
  `Physics::geared` applies them to you, the pacer and virtual riders (not in
  trainer-speed mode, unless virtual shifting is on); `effect` and `describe`
  work the Garage's lines out with `virtual_speed` itself.
  `Settings::worn_choices` and `worn_to` are what is worn today:
  a locked saved choice stays saved and comes back when unlocked, and
  `App::refresh_worn` keeps `App::worn` for the ride, the preview and the wire
- `src/app/garage.rs`: Settings → Profile → Garage: tiles for the jersey
  design, frame and wheels (locked ones show what opens them and preview on
  hover); the level-up window lists what a level opened (`catalogue::newly_open`)
- `src/gfx/preview.rs`: Settings' preview of your rider and bike on their
  own, under a studio light (`GpuWorld::draw_preview`)
- `src/brand.rs`: the app's name, ids, data-folder variable and update
  addresses; `src/migrate.rs`: the first-start offer to copy VeloForge's data
- `src/group/`: riders around you and the relay connection, no GL: `riders.rs` (the
  store: updates in, a smooth position per rider out) and `sim.rs`
  (simulated riders for `--riders`) and `bots.rs` (virtual riders: the
  card's three, and the mixed-ability ones that fill the road to the
  Settings `virtual_riders` target, rolling in from behind and sitting up
  as real riders arrive; made here, kept in the store flagged `virt`,
  never sent or counted)
  and `two_way.rs` (riding either way and turning round: the forward road
  is the room's place and offsets are measured on it, the reversed flag
  says which way you ride, lanes by keep-left/right, the U-turn rule per
  kind of ride; pure) and `me.rs` (who I am for riding with others: install id kept in the data
  folder, name and kit from settings); `net.rs` is the network thread
  (blocking tungstenite on its own thread, rustls with ring, backoff, dead
  socket and sleep detection) and `mod.rs` has `Link`, which the app drives
  once a frame: it starts the thread only for a ride the rider joined
  (Join on Home, or "Ride it with others" on Home's Start a workout card:
  `App::join_group`; `group::rides_a_road`: a route ride or a workout) and when riding with others is on
  (`group::server_for`: the typed `Settings::group_server`, else `group::DEFAULT_SERVER`; none when `Settings::group_online` is off), maps relay messages into
  the store, and says `Status` ("Connecting…", "Riding with N",
  "Reconnecting…"). `lobby.rs` is Home's look at the room counts (Hello +
  ListRooms, no room joined, only while Home shows); `discovery.rs` is the
  road of the day, the busiest road and the totals (pure). Home's cards and
  the Ride with others panel are `src/app/home_group.rs`; Settings are in
  `src/app/group_settings.rs`
  Riding with a friend by code: `group/join.rs` (what a code's answer means:
  switch road, message, ask first; pure), `Lobby::lookup` (LookupRoom on
  Home's connection), `RoomAsk` (open road, new private ride, or a code: the
  server makes codes) and `src/app/group_friend.rs` (Ride with a friend, Join
  a friend, the ride-under-way question, the HUD's corner code).
- Reactions (keys 1 to 8, the React button, the phone remote): the eight
  kinds, their labels, the send limit and the "Thanks for the pull" target
  are `group/reactions.rs` (pure); the store keeps what is showing per rider
  (`Riders::react`, bubbles in `Figure::bubble`, the list line in
  `Listed::reaction`); `src/app/reactions_ui.rs` sends and shows; the relay
  fans a Reaction out to the sender's 50 nearest, limited to a burst of 3
  then 1 per 3 s (`relay/src/rooms.rs`, `conn.rs`); `relay-bots --reactions
  [--react-to NAME]` makes bots speak.
- Drafting: `ride.rs` `draft_saving` and `Ride::draft`; behind a pacer or
  ghost (`Settings::drafting`) and, with `Settings::draft_others` (off by
  default), behind the nearest rider ahead going your way within 15 m
  (`Riders::pack_ahead`, fed to `Ride::pack` each frame in `tick_ride`); the
  larger saving counts, never both. A workout takes no shelter from the
  pack (the trainer holds its watts).
- A workout ridden on the shared road tells the others through the kit's
  workout flag (`App::pump_group` passes `Ride::on_workout` to `Link::sync`):
  the word "workout" after the name on the name tag (`world::name_tag`; your
  own rider gets a "You" tag) and a "workout" pill in the riders list. The
  workout HUD and ride screen show distance and live XP (`App::live_xp`,
  worked out by `xp::ride_breakdown` on `Ride::xp_summary`).
- `src/gfx/tiers.rs`: which riders are drawn in full, with the coarse body
  (no shadow of their own, one more `body::build` at 3 cm) or not at all
- `relay-wire/`: protocol v1 (messages, name checks, private codes), no
  dependencies; `src/route.rs` has the route fingerprint. `clubs.rs` is the
  club kits (ids never change, made-up names only): `Settings::club` picks
  one, `group/me.rs::kit_from` is what you wear and send, `group::dress_of`
  draws a rider whose club the list knows in its colours. The kit block
  ends with the colours, bike (0 classic, 1 aero, 2 climbing; unknown draws
  aero) and club u16, then the newer bytes: jersey design u8, second colour
  3 bytes, wheels u8 (255 = the frame's own), then a flags byte (bit 0:
  riding a workout now; `Kit::workout`). An older app skips them; a
  newer one reading an old block gets design 0, wheels from the frame and
  no workout. The relay decodes and re-encodes kits with this crate, so a
  relay built before a new byte drops it: redeploy it for others to see it.
  The kit block is 31 bytes, a Hello 120 (8 under `MAX_CLIENT_MSG`) and a
  roster entry 107: `relay-wire/tests/sizes.rs` holds them
- `src/window.rs`: on Linux, a Wayland window or an X11 one through
  XWayland (Automatic picks XWayland under NVIDIA render offload, where a
  Wayland window's frames are shown a refresh late: on the MX250, Low ran
  at 30.6 frames a second as a Wayland window, 58.5 through XWayland)
- `src/store.rs`: saved settings and data
- Progression, all worked out from the saved rides every time (pure, no
  screen): `xp.rs` (ride XP and its bonuses, the level table), `awards.rs`
  (the 30 awards: ids never change), `goals.rs` (weekly goal, its dated
  history and the streak), `challenges.rs` (the twelve monthly challenges,
  one per calendar month), `earn.rs` (`Progress::compute` ties them into
  total XP, cached in `App::xp_cache` and cleared where rides or the goal
  change). On screen: `src/app/awards_ui.rs` (badges, Progress → Awards,
  the goal and challenge cards, the live award toast).
- `packaging/`: installers and the release notes' Download section
