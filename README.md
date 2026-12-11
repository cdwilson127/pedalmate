# PedalMate

> PedalMate is based on [VeloForge](https://github.com/hmaltawil/veloforge-1) by hmaltawil, with its own name, data folder and updates. It is not made or endorsed by the VeloForge author. It is MIT licensed, and the original copyright notice is kept in [LICENSE](LICENSE). Based on VeloForge 1.18.0, with its changes up to 11 December 2026.

[![CI](https://github.com/cdwilson127/pedalmate/actions/workflows/ci.yml/badge.svg)](https://github.com/cdwilson127/pedalmate/actions/workflows/ci.yml)

A free indoor-cycling app for Linux, Windows and macOS: smart trainer control, structured workouts, training plans, a 3D world to ride in, and friends to ride it with. It runs on your computer, with no account and no subscription.

![Riding in a bunch on Valley Loop](docs/ride-bunch.jpg)

## What it does

**Ride together**

- **See who's riding**: Home shows how many are out now and the busiest roads. Press **Join** and you're on that road with them. You only connect when you press Join.
- **Ride with a friend**: start a private ride and read out the 6-character code it shows, or type a friend's code to join them. Codes only, no links and no accounts.
- **Start where they are**: start beside a friend you pick, or near the bunch on an open road, instead of alone at the start line.
- **Who's around you**: a list of riders with their power and the gap, and name tags over the nearest six that fade with distance. Hide any rider, turn names off, or hide everyone from your phone.
- **Both ways on every road**: riders going the other way pass you on the other side. **U-turn** to ride with them (a button, the **U** key or the phone remote).
- **Never alone**: on an empty road you can ride with three virtual riders, a steady one, a surger and a climber. They run on your computer and are never sent anywhere.
- **Your own server**: the relay that riders connect to is one small program. Run it for your club or your mates (see [relay/README.md](relay/README.md)); a public server is coming.

**Train**

- **Controls your smart trainer** over Bluetooth: ERG holds a target power, simulation follows the road. Standard FTMS trainers, and older Wahoo KICKR / SNAP firmware.
- **Structured workouts**: about 30 built in, a drag-and-drop builder for your own, import of `.zwo`, `.erg`, `.mrc` and Garmin `.fit` workouts, and `.zwo` export.
- **Training plans** on the days you ride, in a calendar that moves a missed workout and suggests an easier ride when you're tired.
- **Heart-rate rides**: the trainer sets the power that holds your target heart rate.
- **Virtual shifting** for a single-cog bike such as a **Zwift Cog**, with a **Zwift Click**, the keyboard or your phone.

**Ride**

- **A 3D world**: farmland, lakes, mountains, an island coast, a hairpin climb and the Japanese countryside, by day, at sunset or at night, in any weather.
- **Your rider** on an aero or classic bike, in the kit colours you choose, climbing out of the saddle and tucking on descents.
- **Routes**: the built-in ones, a random route whenever you like, or any `.gpx`, `.tcx` or `.fit` course. Every climb is a timed segment.
- **Ride with someone**: a pacer or a ghost of your best ride, and draft behind them.
- **A dashboard** of big numbers instead of the 3D view, and a **phone remote** over your home Wi-Fi.

**After the ride**

- **Your rides** saved as `.fit` and `.tcx` files, with charts, zones and best efforts in History.
- **Progress**: your totals, fitness and form, power curve, FTP history and climb records.
- **Strava and intervals.icu**: finished rides upload by themselves, and intervals.icu plans appear in your calendar.

It also works in metric or imperial, reads heart rate, power and cadence sensors, and counts you into each interval with a 3-2-1.

| | |
|---|---|
| ![Home with riders out now](docs/home-together.png)<br>Home: who's riding now, and the busiest roads | ![Riding with a friend](docs/ride-friend.jpg)<br>A private ride with a friend, joined by code |
| ![Oncoming riders](docs/ride-oncoming.jpg)<br>Riders coming the other way on a two-way road | ![Three virtual riders](docs/ride-virtual.jpg)<br>Three virtual riders on an empty road |
| ![A sweet spot workout on the Col Loop climb](docs/ride-workout.png)<br>A sweet spot workout on the Col Loop climb | ![Drafting behind a pacer](docs/ride-pacer.png)<br>Drafting behind a pacer |
| ![A threshold workout at night](docs/ride-night.png)<br>A threshold workout at night | ![The Island Coast at sunset](docs/ride-coast.png)<br>The Island Coast at sunset |
| ![Racing a ghost on Lakeside Flats](docs/ride-lake.png)<br>Racing your ghost on a cloudy day | ![Side view on a 13% climb](docs/ride-side.png)<br>Side view on a 13% climb |
| ![The dashboard in imperial units](docs/dashboard.png)<br>The dashboard, in imperial units | ![The workout builder](docs/builder.png)<br>The workout builder |
| ![Ride details](docs/ride-details.png)<br>Ride details: a 20-minute FTP test | ![Progress](docs/progress.png)<br>Your totals, fitness and weekly hours |
| ![Calendar](docs/calendar.png)<br>A training plan in the calendar | ![Home](docs/home.png)<br>Home: today's ride on a postcard of your route, and your week |
| ![History](docs/history.png)<br>History: your rides month by month | |

## Install

Download PedalMate from the [Releases page](https://github.com/cdwilson127/pedalmate/releases/latest):

- **Ubuntu, Debian, Linux Mint, Pop!_OS:** the `.deb` file. Open it to install, or run `sudo apt install ./pedalmate_*_amd64.deb` in the download folder.
- **Other Linux (Fedora, Arch, openSUSE…):** the `linux-x64.tar.gz` file. Unpack it and run `./install.sh` in the `PedalMate` folder; it installs for your user, with an app-menu entry and icon. `./install.sh --uninstall` removes it again.
- **Windows:** the `windows-x64.zip` file (see [Windows](#windows-test-version) below).
- **macOS 11 or newer (Apple Silicon and Intel):** the `macos.dmg` file (see [macOS](#macos-test-version) below).

The Linux downloads need Ubuntu 22.04, Debian 12, Fedora 36 or newer. PedalMate tells you when a new version is out. **To update**, install the new version the same way; your settings, calendar and rides are kept. If you installed the `.tar.gz`, one command does it: `pedalmate-update` downloads the newest release, checks it against `SHA256SUMS` and installs it.

### Build it yourself

You need Rust (https://rustup.rs, or your distribution's `rust` and `cargo` packages) and the D-Bus headers that Bluetooth support needs:

```bash
# Fedora
sudo dnf install gcc pkgconf-pkg-config dbus-devel rust cargo
```

```bash
# Debian / Ubuntu / Mint / Pop!_OS
sudo apt install build-essential pkg-config libdbus-1-dev cargo
```

```bash
# Arch / Manjaro
sudo pacman -S base-devel pkgconf dbus rust
```

Then download PedalMate, build it and install it for your user, with an app-menu entry and icon:

```bash
git clone https://github.com/cdwilson127/pedalmate.git pedalmate
cd pedalmate
./install.sh
```

**To update:** `git pull && ./install.sh`. Your settings, calendar and rides are kept. `./install.sh --uninstall` removes PedalMate (not your rides).

Try it without any hardware:

```bash
pedalmate --demo             # free ride with the simulated trainer
pedalmate --demo --workout   # a sweet spot workout, starting just before the first interval
pedalmate --demo --workout cadence-builder   # any workout by its id
pedalmate --demo --pacer     # free ride alongside a pacer
pedalmate --demo --gears     # free ride with virtual shifting (+ and - shift)
```

Rides with the simulated trainer (also under **Devices**) are practice: they are not saved to History or Progress, uploaded, or counted for segment records.

### Windows (test version)

PedalMate also runs on Windows 10 and 11 (64-bit), with trainers and heart rate straps connected over Bluetooth as on Linux.

- **Run it:** download the `windows-x64.zip` file from the [Releases page](https://github.com/cdwilson127/pedalmate/releases), unzip it and double-click `pedalmate.exe`. Windows may warn that it "protected your PC" because the program is new and unsigned; click **More info**, then **Run anyway**. To try it without a trainer, run `pedalmate.exe --demo --workout` from a terminal in that folder.
- **Build it yourself:** install Rust from https://rustup.rs, then run `cargo build --release` in the downloaded folder. The program is `target\release\pedalmate.exe`.
- **Phone remote:** when Windows Firewall asks, allow PedalMate on private networks.

### macOS (test version)

PedalMate runs on macOS 11 Big Sur or newer, on Apple Silicon and Intel Macs (one universal app). This version is new and has not been tried on a real Mac with a trainer yet. Reports are welcome.

- **Install:** download the `macos.dmg` file from the [Releases page](https://github.com/cdwilson127/pedalmate/releases), open it and drag PedalMate onto Applications.
- **First start:** the app is not signed with an Apple developer certificate, so macOS stops it the first time. Open **System Settings → Privacy & Security**, scroll to the message about PedalMate and click **Open Anyway**. Or run `xattr -dr com.apple.quarantine /Applications/PedalMate.app` in Terminal.
- **Bluetooth:** allow it when macOS asks; it can be changed later in **System Settings → Privacy & Security → Bluetooth**.
- **Build it yourself:** install Rust from https://rustup.rs and the Xcode command-line tools (`xcode-select --install`), then run `cargo build --release`. `packaging/macos/package.sh` builds the `.app` and `.dmg`.

## Getting started

1. On first start, a short welcome asks for your units, weight, **FTP** and **max heart rate**, then sends you to connect your trainer or to try the simulator. If you don't know your FTP, start with 2.5 × your weight in kg and ride the **Ramp Test**.
2. Open **Devices**, pedal to wake your trainer, click **Scan**, then **Connect** next to it. Do the same for a heart rate strap. PedalMate remembers your devices and reconnects them automatically.
3. On **Home**, the bar along the bottom sets up the ride: choose **Workout**, **Free ride**, **Slope** or **Heart rate**, the workout, the route and who to ride with, then press **Ride**. Home also shows today's workout on a postcard of your route, your week, your last rides and what's coming up.
4. Press **Finish** when you're done. The ride goes to History and ticks off the planned workout in your calendar.

### Riding

| Mode | What happens |
|---|---|
| **Workout** | The trainer holds each step's target power. **+/−** (or ↑/↓) changes the intensity by 5%, **Skip step** (or N) moves on. "Free ride" steps hand control back to you. |
| **Free ride** | Resistance follows the road. **Trainer difficulty** sets how much of the real gradient you feel (50% by default). |
| **Slope** | A fixed gradient of your choice (↑/↓ changes it). |
| **Heart rate** | Choose a target heart rate (↑/↓ changes it by 2 bpm). The trainer's power is adjusted gently every few seconds to hold it. If the strap drops out, the power stays where it was. |

Shortcuts: **Space** start/pause, **↑/↓** intensity / slope / difficulty / target heart rate, **+/−** (or **]/[**) shift gear, **N** skip step, **V** 3D view ↔ dashboard, **C** camera.

**On screen**

- Left: your power with its zone, the target, cadence and heart rate. Right: speed, distance, time, gradient and climbing.
- Along the bottom: a map of the route and its profile, coloured by gradient. At the top: the controls you need on the bike.
- Each measure keeps one colour, here and on every screen: time yellow, distance blue, speed cyan, power green, cadence mint, heart rate red, training load purple, climbing green.
- **V** swaps the 3D view for a **dashboard** of big numbers. **C** watches from behind, close up, alongside or from above.
- The menu next to *3D* sets the time of day (day, sunset, or night with stars, a moon and a bike light) and the weather (clear, cloudy, fog or rain).

**Routes and riding with others**

- Ride a built-in route, make a **random route** (choose the scenery, length, how hilly and whether it loops), or import any `.gpx`, `.tcx` or `.fit` course, or the track of an outdoor ride in `.fit` (**Settings → Routes → Import a route…**).
- A route that ends away from its start, like a climb to a summit, is ridden **point to point**: it finishes at the top, and if your workout is still going the road carries on.
- Every climb is a timed **segment**: your time and your best show as you ride, a new record is cheered, and **Progress** keeps them.
- **Ride with** a **pacer** at a steady power, or against a **ghost** of one of your earlier rides on the route; the gap shows in metres or seconds. Sit a few metres behind and you **draft**: up to a third less air to push (switch it off in **Settings → Riding**).

**Your rider**

- Pedals with natural ankle movement, breathes harder as the effort rises, stands on steep climbs, tucks on descents and moves their hands between the hoods, the tops and the drops.
- Choose the aero or classic bike, its frame colour, and your jersey, helmet, gloves, socks and shoes in **Settings → Profile**.

**Sensors and sound**

- Heart rate, power and cadence sensors connect in **Devices**. With power pedals or a crank power meter connected alongside the trainer, your power comes from the power meter (choose **Power from: Trainer** in **Devices** to change it), and cadence from your pedals or cadence sensor. Heart rate zones come from your max or threshold heart rate (the 20-minute FTP test measures it), and a strap reading nonsense is ignored.
- A 3-2-1 countdown before each interval change, a chime at the end, and a warning if the trainer disconnects.

**Settings worth knowing** (in **Settings → Riding** unless noted)

- **Auto-pause** stops the clock when you stop pedalling (on by default). **Auto-start** starts a ride after 3 s of pedalling (on by default). A workout **finishes by itself** when it's done; press **Keep riding** to cool down first.
- **Speed** comes from the trainer's wheel speed when it reports one, or is worked out from your power, weight and the gradient.
- **Units**: metric or imperial, switch any time; everything is stored in metric.
- **Ride workouts and heart rate rides on the flat**: in a workout the trainer holds the power whatever the road does, so those hills don't count as climbing. Tick this to have speed and distance ignore them too, so rides of the same workout compare.
- **The screen stays awake** while you ride, since pedalling isn't keyboard or mouse input. Pausing, finishing or ten minutes without pedalling lets it sleep again (**Settings → Display → Ride screen**).

### Riding with others

1. Nothing to set up: PedalMate uses its own server (`wss://5-223-89-208.sslip.io/v1`), and Home connects to it straight away to show who is riding. To turn it all off, untick **Ride with others online** in **Settings → Connections → Group riding**. To use another server, type its address in the same place (for example `wss://rides.example.org/v1`, from whoever runs it, or your own: see [relay/README.md](relay/README.md)); clear the box to go back to the PedalMate one.
2. **Home** then shows **Ride with others**: how many are riding now, the busiest roads and a road of the day. Press **Join** on one. On an open road, **Start near the riders** puts you a few metres behind the bunch.
3. **Ride with a friend** starts a private ride and shows its code; read it out or text it. Your friend types it into **Join a friend** on Home and lands on the same road. Pick a rider in the list to start beside them.
4. While you ride, the list on the right shows who's near, their power and the gap. **All ▾** unfolds it, with a button on each row to hide that rider; **Names on** turns the name tags off. Riders coming the other way are marked *oncoming*; **U-turn** (or **U**) turns you round to ride with them.
5. If nobody else is on the road, a card offers **Ride with 3 virtual riders**. Your choice is for that ride only.

The server sees your name, kit and where you are on the road while you ride, passes them only to riders on the same road, and forgets them when you leave; nothing is written to disk (details in [relay/README.md](relay/README.md)). Home connects while it shows, to count who is riding (counts only, no room joined); it sends your name, kit and a number made for this install, and you join a room only when you press **Join**.

### Virtual shifting and the Zwift Click

For a bike with a single cog on the trainer, like a **Zwift Cog**. Leave it off if your bike has a real cassette.

- **Turn it on** in **Settings → Riding → Virtual shifting**. You get 15 gears from 34x34 to 50x11, starting in the middle and remembered from ride to ride. Try it without a trainer with `pedalmate --demo --gears`.
- **How it works**: from your cadence and the gear, PedalMate works out how fast you'd go on the road and asks the trainer for the power that needs, eased in over a second so nothing jolts. Stop pedalling and the trainer goes light. Your speed and distance still come from the power you actually ride.
- **It needs your cadence**, from the trainer or a cadence sensor; without one the trainer follows the road as usual, and the app says so. In a workout's power steps and in heart rate rides the trainer holds the power and the gears rest.
- **Shift** with **+/−** (or **]/[**), on the phone remote, or with a **Zwift Click**. The gear shows over the 3D view, on the dashboard and on the phone.

**Zwift Click**: close Zwift and Zwift Companion first (a Click talks to one app at a time), press a button to wake it, then **Scan** and **Connect** it in **Devices**. PedalMate reconnects it next time.

- **Click (v1)**: supported. **+** shifts up, **−** shifts down.
- **Click v2**: shows as two devices, one per half; connect both. Zwift locks the left half (−) to its own app until Zwift unlocks it, so meanwhile **B** on the right half shifts down.
- **Zwift Ride** shift buttons should work the same way but haven't been tried. The **Zwift Play** encrypts its buttons and isn't supported.
- Support is new: if it doesn't work, send the log (**Devices → Copy log**). PedalMate reads the Click's protocol as worked out by [zwiftplay](https://github.com/ajchellew/zwiftplay), [BikeControl](https://github.com/OpenBikeControl/bikecontrol) and [makinolo.com](https://www.makinolo.com/blog/2024/07/26/zwift-ride-protocol/).

### Workouts and plans

- **Workouts**: about 30 built in (recovery, endurance, tempo, sweet spot, threshold, VO2 max, sprints, ramp test, 20-minute test). Browse the library, see each workout's profile and training stress, click **Ride now**, or **Add to calendar**. Use **New** or **Copy to custom** to build your own: drag blocks to set their power and length, or to move them, with undo. Steps can have a cadence target, shown next to your live cadence (green when you're within 5 rpm). **Export as .zwo** saves any workout for other apps.
- **Calendar & Plan**: pick a goal (FTP builder, aerobic base or maintenance), a start date, the number of weeks and your riding days, then **Generate plan**: three build weeks, then a recovery week. Click any day to ride, move, tick off or remove a workout.
- **Missed and tired**: when you miss a planned workout, the calendar offers to move it to your next free day or skip it. When your form (Progress tab) shows you're very tired, the Ride screen suggests an easier ride for today.
- **intervals.icu**: in **Settings → Connections → intervals.icu**, enter your athlete ID and API key (on intervals.icu: Settings → Developer Settings). Rides you plan on intervals.icu for the next four weeks appear in the calendar, and finished rides are uploaded automatically (or with **Upload** in History).
- **Strava**: connect once in **Settings → Connections → Strava**, through your own free Strava API application (PedalMate shows you how). Finished rides then upload by themselves, as indoor rides.
- **Other sources**: download a workout as **Zwift (.zwo)**, **ERG/MRC** or **Garmin (.fit)** from intervals.icu, TrainerRoad, TrainingPeaks, Garmin Connect, WhatsOnZwift or elsewhere, and drag the file onto the PedalMate window. An `.erg` file in watts uses the FTP in the file, or yours; `.fit` steps that end by distance, heart rate or the lap button are left out (you're told how many).

### Phone remote

Turn it on in **Settings → Connections → Phone remote** and scan the QR code with your phone's camera (the phone must be on the same Wi-Fi). The page shows power, heart rate, target or speed, cadence, gradient and distance, the current interval, the climb you're on (with your best time) and how much you save drafting, and has big buttons to start, pause, skip a step, change the intensity, shift gear (with virtual shifting on), switch between the 3D view and the dashboard, change the camera and finish the ride. Messages from the app, such as "Ride saved", appear on the phone too. The link contains an access code, so other devices on your network can't control your ride; **New code** makes a new link.

If the phone can't connect, allow the port in the firewall:

```bash
sudo firewall-cmd --add-port=8642/tcp --permanent && sudo firewall-cmd --reload
```

<img src="docs/phone.png" alt="Phone remote" width="260">

### Calibration

Wheel-on trainers such as the KICKR SNAP read power more accurately after a **spindown**. Go to **Devices → Calibrate** next to your trainer, after about 10 minutes of riding so the tyre is warm. Trainers on older Wahoo firmware can only be calibrated in the Wahoo app; the result is stored in the trainer and applies in PedalMate too.

## Troubleshooting

- **Bluetooth unavailable**: `sudo systemctl enable --now bluetooth`, then `bluetoothctl power on`.
- **Scan finds nothing**: pedal to wake the trainer, and close the Wahoo app or Zwift on your phone, since a trainer accepts only one controlling app. If a device connects but shows no data, remove ("forget") it in your system's Bluetooth settings and connect again from PedalMate.
- **Heart rate is hidden or looks wrong**: check the strap's card in **Devices**. It shows skin contact and warns when the strap is measuring noise. Wet the electrodes, wear it snug, and replace its battery (CR2032) if it's old.
- **No sound**: install a player with `sudo dnf install pipewire-utils`, then test in **Settings → Sound**.
- **3D view is slow, or the graphics card runs hot**: set **Settings → Display → Frame rate** to *30 fps* (smooth enough for riding, and half the work), and/or lower **Settings → Display → Detail** or **Resolution**. *Medium* detail halves the shadow sharpness, grass and edge smoothing; *Low* drops shadows and grass, for older graphics cards. To set them one by one, turn down **Edge smoothing** first (least noticed on a sharp screen), then **Grass**, then **Resolution** 85%, and **Shadows** last. Edge smoothing Off and Grass Off each save about a sixth of the graphics card's work, Shadows Off a little more and Resolution 85% less. **Whole trees** makes little difference. *Resolution* draws the world at 75% or 50% and enlarges it with a sharpening filter (the numbers and panels stay sharp); on *Automatic* it is full on High and Medium and two thirds on Low.
- **Laptop with two graphics chips**: started from the app menu, PedalMate asks GNOME or KDE for the dedicated one. **Devices → Log** shows which one it got ("Graphics: …"). From a terminal, start it with `__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia pedalmate` (NVIDIA driver) or `DRI_PRIME=1 pedalmate` (AMD and other cards).
- **How fast does the 3D view draw?** Run `pedalmate --bench` (with the same graphics settings as usual). It rides the Valley Loop for a minute, then prints the frame rate and how long the graphics card spends on shadows, the scene (split into trees and objects, ground and road, grass, sky, water and the rest) and the finishing pass, and how busy it would be at 30 and 60 fps. The result is also saved as `bench.txt` next to your rides. Compare runs before and after changing **Detail** or **Resolution**.
- **3D view looks wrong**: choose **Settings → Display → Simple**, or try `VELOFORGE_POST=0 pedalmate`, which draws the world without the finishing pass (no glow, light shafts, frosted panels or smoothed edges). If the window doesn't open at all, run `VELOFORGE_GL=1 pedalmate` (simple view).
- **The screen dims during a ride anyway**: **Devices → Log** says how PedalMate kept it awake, or why the desktop refused. While you ride, KDE Plasma lists PedalMate in the battery and brightness applet as blocking sleep and screen locking; on GNOME, `gnome-session-inhibit --list` shows it.
- **Something else**: **Devices → Open full log** shows everything PedalMate did. Tick **Log raw sensor data** to record exactly what your devices send.

## Your data

Everything stays on your computer in `~/.local/share/pedalmate/` (on Windows: `%APPDATA%\pedalmate\data\`; on macOS: `~/Library/Application Support/pedalmate/`):

| File | Contents |
|---|---|
| `state.json` | settings, calendar, history, custom workouts, imported and random routes, FTP history, segment times |
| `credentials.json` | your intervals.icu athlete ID and API key (readable only by you) |
| `strava.json` | your Strava app's ID and secret and the access it was given (readable only by you) |
| `activities/*.fit`, `*.tcx` | your rides |
| `pedalmate.log` | the log, for troubleshooting |
| `install_id` | a random number that tells the server your app from others while you ride with them (made the first time the app talks to a server) |

Each ride is a `.fit` and a `.tcx` file, ready for Strava, Garmin Connect, intervals.icu, TrainingPeaks or GoldenCheetah, with a lap for each workout interval so every effort shows on its own. A ride survives crashes and power cuts and is recovered on the next start.

Deleting a ride in **History** moves its files to the Trash (the Recycle Bin on Windows), so you can restore it from there. Set `PEDALMATE_DATA=/some/dir` to use a different folder. PedalMate keeps its own folder, so it can be installed beside VeloForge; on the first start it offers once to copy your VeloForge settings and rides across (a copy: VeloForge is left as it was).

**Updates:** when it starts, PedalMate asks GitHub once whether a newer version has been released, and shows **Update** in the top bar if so. The request contains only the app's version, nothing about you or your rides. Turn it off in **Settings → Data & about**.

## For developers

PedalMate is written in Rust with [egui](https://github.com/emilk/egui) for the interface, [btleplug](https://github.com/deviceplug/btleplug) for Bluetooth and OpenGL for the 3D world. Run the tests with `cargo test`.

| File | Purpose |
|---|---|
| `src/protocol.rs` | Bluetooth GATT parsers and encoders: FTMS, cycling power, heart rate, CSC, Wahoo legacy |
| `src/devices.rs` | Bluetooth manager thread: scanning, connecting, reconnecting, trainer commands, simulator |
| `src/ride.rs` | Ride engine: virtual speed, drafting, ERG/gradient decisions, heart-rate control, pacer and ghost, recording, TCX export, summaries |
| `src/gears.rs` | Virtual shifting: the gears, and the power a cadence in a gear needs on the road |
| `src/zwift.rs` | The Zwift Click's Bluetooth messages: handshake, buttons, device types |
| `src/fit.rs` | FIT files: writing saved rides, reading workouts and courses |
| `src/workout.rs` | Workout model, built-in library, import (`.zwo`, `.erg`, `.mrc`, `.fit`), `.zwo` export, training load, interval cues |
| `src/builder.rs` | The visual workout builder |
| `src/plan.rs` | Plan generator, calendar helpers, missed workouts and easier options |
| `src/progress.rs` | Fitness, fatigue and form, power curves, weekly and monthly totals |
| `src/icu.rs` | intervals.icu client: planned workouts down, rides up |
| `src/strava.rs` | Strava connection and uploads |
| `src/remote.rs` | Phone remote: a small web server on the local network |
| `src/update.rs` | The check for a newer version |
| `src/group/` | Riding with others: the riders around you, the relay connection, codes, virtual riders, two-way roads |
| `relay-wire/` | Protocol v1: the messages apps and the relay trade, no dependencies |
| `relay/` | The relay: the small server riders connect to (`relay-bots` fills a road with test riders) |
| `src/route.rs` | Built-in routes (including the hairpin climb) and GPX, TCX and FIT course import |
| `src/routegen.rs` | Random routes: bends, hills and names from a seed |
| `src/scenery.rs` | Each scenery's settings in one entry: sky, water, land, fields, fences and walls, what grows, random routes, simple-view colours |
| `src/segment.rs` | Climbs found on each route, timing and personal records |
| `src/activity.rs` | Reading saved rides back (ride details, crash recovery) |
| `src/gfx/` | OpenGL 3D world: terrain generation, meshes, shaders, renderer (shadow maps, HDR, post-processing) |
| `src/gfx/terrain.rs` | The land and road bed, where trees and objects stand, and each kind of object (`OBJECTS`: its group, size and model) |
| `src/gfx/japanese.rs` | The Japanese countryside's models: cherry, Japanese maple, cedar, cloud-pruned black pine, thatched farmhouse, shrine gate, stone lantern, five-storey pagoda |
| `src/gfx/body.rs` | The rider: a sculpted body bent by a skeleton |
| `src/app/hud.rs` | The glass panels over the 3D view |
| `src/theme.rs` | Colours, typefaces (Inter, in `assets/fonts/`) and widget styling |
| `src/world.rs` | Simple software 3D view (fallback), time of day and weather |
| `src/sound.rs` | Audio cues |
| `src/charts.rs` | Charts and zone colours |
| `src/units.rs` | Metric and imperial units |
| `src/platform.rs` | The few differences between Linux, Windows and macOS |
| `src/store.rs` | Saved settings, routes and rides, and where they are kept |
| `build.rs` | Gives the Windows `.exe` its icon, name and version |
| `packaging/linux/` | Builds and tests the Linux `.deb` and `.tar.gz` downloads |
| `packaging/macos/` | Builds and tests the macOS `.app` in a `.dmg` |
| `src/app.rs`, `src/app/` | The user interface: the app's state and frame loop, and a file per screen |
| `src/demo_data.rs` | A made-up season of riding, for the screenshots in `docs/` |
| `tools/model-lab/` | A web page showing the app's own models and scenery, for looking at changes before they go into the app |

**Adding a scenery**: add it to `Scenery` and to `Scenery::ALL` in `src/route.rs` (saved routes name it; the menus and the tests go through `ALL`, and a test fails if it is missing there), and give it an entry in `src/scenery.rs`, which the compiler insists on. **Adding a kind of object**: give it a number and an entry in `OBJECTS` in `src/gfx/terrain.rs`, and place it where trees and objects are placed; the renderer draws it from its entry, and the ground tests say what they need to know about it.

**Screenshots**: the pictures in `docs/` show a made-up rider's season, generated with the app's own ride engine. To make it again:

```bash
VELOFORGE_DEMO_OUT=/tmp/demo cargo test make_demo_data -- --ignored
PEDALMATE_DATA=/tmp/demo cargo run --release -- --demo --workout
```

The interface is set in [Inter](https://rsms.me/inter/), used under the SIL Open Font License (`assets/fonts/LICENSE.txt`).

## License

PedalMate is released under the [MIT License](LICENSE).
