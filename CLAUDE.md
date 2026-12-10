# VeloForge: notes for Claude

VeloForge is an indoor cycling app in Rust: egui for the screens, a glow
(OpenGL 3.3) renderer for the 3D world. It runs on Linux, Windows and macOS.
The owner tests on a Fedora laptop (Wayland) with an NVIDIA MX250, which is
the performance target.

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
cargo test --release
cargo clippy --release --all-targets   # must be free of warnings and errors
cargo fmt --check
```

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
`--reverse` rides it the other way (`--km` then counts from its new start).
`VELOFORGE_SIM_GRIND=1` makes the simulated rider bog down to about
40 rpm for 20 s of every minute (to see ERG ease off a low cadence, e.g.
with `--demo --workout`).
`VELOFORGE_DATA=<dir>` points the app at another data folder (a
`state.json` there selects the route, e.g. `settings.route_id`).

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
   (`gh api repos/hmaltawil/veloforge-1/pulls`). Title: what changed for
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
   features), build so `Cargo.lock` follows, commit as "VeloForge X.Y.Z",
   push, and open a pull request titled "VeloForge X.Y.Z" listing what is
   new and fixed since the last release.
2. Check CI passes; the owner merges it.
3. Give the owner release notes: "## New" and "## Fixed" sections in plain
   rider's language, then the whole of `packaging/release-notes.md` (the
   Download section) unchanged. Give them as a raw markdown block and as a
   file, with the title "VeloForge X.Y.Z" and tag `vX.Y.Z`.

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
  (`Settings::aero_bike`, `bike_colour`; the classic bike is `mesh::bike`)
- `src/gfx/preview.rs`: Settings' preview of your rider and bike on their
  own, under a studio light (`GpuWorld::draw_preview`)
- `src/window.rs`: on Linux, a Wayland window or an X11 one through
  XWayland (Automatic picks XWayland under NVIDIA render offload, where a
  Wayland window's frames are shown a refresh late: on the MX250, Low ran
  at 30.6 frames a second as a Wayland window, 58.5 through XWayland)
- `src/store.rs`: saved settings and data
- `packaging/`: installers and the release notes' Download section
