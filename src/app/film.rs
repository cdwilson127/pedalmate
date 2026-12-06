//! The capture mode the trailer is made with (`--film <dir>`), off unless
//! asked for. The app runs on a clock of its own, a frame at a time however
//! slowly it draws, and writes each frame to `<dir>/00000.ppm`,
//! `00001.ppm`... then quits. `tools/trailer/make.py` films every shot and
//! puts the trailer together. Nothing is saved to the data folder.
//!
//! With `--film <dir>`:
//!   --film-frames <n>    frames to write (1 unless given)
//!   --film-fps <n>       frames to a second of the ride (30)
//!   --film-cam <keys>    a camera moved by hand (below), else the setting's
//!   --film-fixed         the camera stays where the rider was at the first
//!                        frame, turning to follow them as they ride on
//!   --film-clean         the 3D world alone: no top bar, panels or controls
//!   --film-tab <tab>     open home, workouts, builder, plan, history,
//!                        progress, devices or settings instead of riding
//!   --film-preroll <s>   ride this many seconds before the first frame
//!   --film-km <km>       then be here (arriving at speed)
//!   --film-gap <m>       with your pacer or ghost this far ahead of you
//!   --film-watts <W>     the simulated trainer's rider pushes this hard
//!   --film-size <w>x<h>  the window's size in pixels (1920x1080)
//!
//! A camera is keys `u:angle,dist,height,along,side,up[,fov]` joined by
//! `;`, `u` running from 0 (the first frame) to 1 (the last). The eye is
//! `dist` metres from the rider, `angle` degrees round from straight behind
//! them (90 to their right, 180 in front, -90 to the left), `height` metres
//! above the road there. It looks at the point `along` metres ahead of the
//! rider, `side` metres to their right and `up` above the road, through a
//! lens `fov` degrees high (55, the ride's own). Between keys the camera
//! eases from one to the next.

use super::*;
use crate::world::Aim;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Frames drawn, the world ready, before the first is written (shadows,
/// poses and the panels' layout settle).
const WARM: u32 = 20;

/// One key of a camera move.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    u: f64,
    angle: f64,
    dist: f64,
    height: f64,
    along: f64,
    side: f64,
    up: f64,
    fov: f64,
}

pub(super) struct Film {
    dir: PathBuf,
    /// The frame's size in pixels (`--film-size`).
    size: [usize; 2],
    frames: u32,
    fps: f64,
    keys: Vec<Key>,
    fixed: bool,
    /// The 3D world alone, without the interface over it.
    pub clean: bool,
    pub tab: Option<String>,
    /// The simulated rider's power (`--film-watts`).
    pub watts: Option<f32>,
    /// Seconds still to ride before filming.
    preroll: f64,
    /// Where to be once the preroll is ridden, and the companion's lead.
    place: Option<(Option<f64>, Option<f64>)>,
    /// Frames drawn ready but not yet written.
    warm: u32,
    /// This frame is filmed (the world is ready and settled).
    rolling: bool,
    /// Frames filmed so far (the number of the next).
    asked: u32,
    /// The number of the frame being drawn, if it is filmed, for the
    /// screenshot to be named by: eframe takes a screenshot asked for in
    /// one frame after painting the next, so one is asked for every frame
    /// and each is kept or not as the frame it shows was filmed or not.
    painting: Arc<Mutex<Option<u32>>>,
    written: Arc<AtomicU32>,
    /// Where along the route the camera stays (`--film-fixed`).
    anchor: Option<f64>,
}

impl Film {
    /// `--film` and its options, if asked for.
    pub fn from_args(args: &[String]) -> Result<Option<Film>, String> {
        let Some(dir) = value(args, "--film") else {
            return Ok(None);
        };
        let num = |name: &str, default: f64| -> Result<f64, String> {
            value(args, name).map_or(Ok(default), |v| {
                v.parse().map_err(|_| format!("{name} {v:?}: not a number"))
            })
        };
        if let Some(v) = value(args, "--film-size").filter(|v| parse_size(v).is_none()) {
            return Err(format!("--film-size {v:?}: give it as 1920x1080"));
        }
        let maybe = |name: &str| value(args, name).map(|_| num(name, 0.0)).transpose();
        let (km, gap) = (maybe("--film-km")?, maybe("--film-gap")?);
        let keys = match value(args, "--film-cam") {
            None => Vec::new(),
            Some(v) => parse_keys(&v)?,
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("--film {dir}: {e}"))?;
        let [w, h] = window_size(args).unwrap_or([1920.0, 1080.0]);
        Ok(Some(Film {
            dir: dir.into(),
            size: [w as usize, h as usize],
            frames: num("--film-frames", 1.0)?.max(1.0) as u32,
            fps: num("--film-fps", 30.0)?.clamp(0.1, 240.0),
            keys,
            fixed: args.iter().any(|a| a == "--film-fixed"),
            clean: args.iter().any(|a| a == "--film-clean"),
            tab: value(args, "--film-tab"),
            watts: maybe("--film-watts")?.map(|w| w.clamp(50.0, 1500.0) as f32),
            preroll: num("--film-preroll", 0.0)?.max(0.0),
            place: (km.is_some() || gap.is_some()).then_some((km.map(|km| km * 1000.0), gap)),
            warm: 0,
            rolling: false,
            asked: 0,
            painting: Arc::new(Mutex::new(None)),
            written: Arc::new(AtomicU32::new(0)),
            anchor: None,
        }))
    }

    /// At the start of a frame: film it if the world is `ready` (and the
    /// rider has been `riding` through any preroll). The ride's time step
    /// for this frame.
    pub fn begin_frame(&mut self, ready: bool, riding: bool) -> f64 {
        if self.preroll > 0.0 {
            // Ride ahead in one go once the trainer gives power.
            if !riding {
                return 0.0;
            }
            return std::mem::take(&mut self.preroll);
        }
        if !ready {
            // Hold everything still while the land comes in.
            self.rolling = false;
            return 0.0;
        }
        if self.warm < WARM {
            self.warm += 1;
            return 0.0;
        }
        self.rolling = self.asked < self.frames;
        if self.rolling {
            1.0 / self.fps
        } else {
            0.0
        }
    }

    /// Once the preroll is ridden: where the rider should be (metres along
    /// the route) and how far ahead of them their companion, each if asked.
    pub fn take_place(&mut self) -> Option<(Option<f64>, Option<f64>)> {
        if self.preroll > 0.0 {
            return None;
        }
        self.place.take()
    }

    /// The 3D world's time step this frame.
    pub fn view_dt(&self) -> f64 {
        1.0 / self.fps
    }

    /// The camera for the rider `d` metres along `route` in lane `lane`,
    /// if the camera is moved by hand.
    pub fn aim(&mut self, route: &Route, d: f64, lane: f64) -> Option<Aim> {
        if self.keys.is_empty() {
            return None;
        }
        let u = if self.frames > 1 {
            self.asked.min(self.frames - 1) as f64 / (self.frames - 1) as f64
        } else {
            0.0
        };
        let k = between(&self.keys, u);
        let anchor = if self.fixed && self.rolling {
            *self.anchor.get_or_insert(d)
        } else {
            self.anchor.unwrap_or(d)
        };
        // The eye on a true circle round the anchor, in the road's heading.
        let p = route.at(anchor);
        let (sin, cos) = p.heading.sin_cos();
        let (back, right) = (
            -k.dist * k.angle.to_radians().cos(),
            k.dist * k.angle.to_radians().sin(),
        );
        let (fwd_x, fwd_z) = (sin, cos);
        let (right_x, right_z) = (cos, -sin);
        let (x, z) = (p.x + lane * right_x, p.z + lane * right_z);
        // Above the road abreast of the eye (it may climb or fall away).
        let eye = [
            x + back * fwd_x + right * right_x,
            route.at(anchor + back).ele + k.height,
            z + back * fwd_z + right * right_z,
        ];
        let t = route.at(d + k.along);
        let lat = lane + k.side;
        let target = [
            t.x + lat * t.heading.cos(),
            t.ele + k.up,
            t.z - lat * t.heading.sin(),
        ];
        Some(Aim {
            eye,
            target,
            fov: k.fov as f32,
        })
    }

    /// At the end of a frame: number it if it is filmed, have the next
    /// frame's screenshot taken, and quit once the last is on disk.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        let filmed = (self.rolling && self.asked < self.frames).then_some(self.asked);
        if let Ok(mut p) = self.painting.lock() {
            *p = filmed;
        }
        if filmed.is_some() {
            self.asked += 1;
        }
        if self.written.load(Ordering::SeqCst) >= self.frames {
            eprintln!(
                "veloforge: filmed {} frames into {}",
                self.frames,
                self.dir.display()
            );
            // Straight out: nothing of a filmed ride is saved.
            std::process::exit(0);
        }
        let (dir, size, painting, written, ctx2) = (
            self.dir.clone(),
            self.size,
            self.painting.clone(),
            self.written.clone(),
            ctx.clone(),
        );
        ctx.request_screenshot(move |image| {
            // The frame painted now, which drew after this was asked for.
            let Some(n) = painting.lock().ok().and_then(|mut p| p.take()) else {
                return;
            };
            // A window manager may have resized the window (maximised it,
            // say): stop rather than film the wrong frame.
            if image.size != size {
                eprintln!(
                    "veloforge: --film: the window is {}x{}, not the {}x{} asked for \
                     (resized by the window manager?)",
                    image.size[0], image.size[1], size[0], size[1]
                );
                std::process::exit(3);
            }
            let path = dir.join(format!("{n:05}.ppm"));
            if let Err(e) = write_ppm(&path, &image) {
                eprintln!("veloforge: --film {}: {e}", path.display());
                std::process::exit(1);
            }
            written.fetch_add(1, Ordering::SeqCst);
            ctx2.request_repaint();
        });
    }
}

/// The window's size in pixels when filming (`--film-size`, else 1080p).
pub(super) fn window_size(args: &[String]) -> Option<[f32; 2]> {
    value(args, "--film")?;
    Some(
        value(args, "--film-size")
            .and_then(|v| parse_size(&v))
            .unwrap_or([1920.0, 1080.0]),
    )
}

fn parse_size(v: &str) -> Option<[f32; 2]> {
    let (w, h) = v.split_once('x')?;
    let size = [w.parse().ok()?, h.parse().ok()?];
    (size[0] >= 64.0 && size[1] >= 64.0).then_some(size)
}

impl App {
    /// Filming the 3D world alone (`--film-clean`).
    pub(super) fn film_clean(&self) -> bool {
        self.film.as_ref().is_some_and(|f| f.clean)
    }

    /// Open the screen `--film-tab` names: a tab, `builder[:workout id]`
    /// (the editor, on a copy of that workout) or `progress:power` or
    /// `progress:records`.
    pub(super) fn film_tab(&mut self, name: &str) {
        let (name, what) = name.split_once(':').unwrap_or((name, ""));
        self.tab = match name {
            "home" => Tab::Home,
            "ride" => Tab::Ride,
            "workouts" | "builder" => Tab::Workouts,
            "plan" | "calendar" => Tab::Plan,
            "history" => Tab::History,
            "progress" => Tab::Progress,
            "devices" => Tab::Devices,
            "settings" => Tab::Settings,
            _ => {
                eprintln!("veloforge: --film-tab {name:?}: not a screen");
                std::process::exit(2);
            }
        };
        if name == "builder" {
            let id = if what.is_empty() { "ss-3x10" } else { what };
            let Some(mut w) = self.find_workout(id) else {
                eprintln!("veloforge: --film-tab builder:{id}: no such workout");
                std::process::exit(2);
            };
            w.id = format!("custom-film-{id}");
            w.category = Category::Custom;
            self.selected_workout = Some(w.id.clone());
            self.store.custom_workouts.push(w);
            self.editing = true;
        }
        if name == "progress" {
            self.progress_view = match what {
                "power" => progress_screen::ProgressView::Power,
                "records" => progress_screen::ProgressView::Records,
                _ => progress_screen::ProgressView::Overview,
            };
        }
    }
}

/// The argument after `name`.
fn value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn parse_keys(v: &str) -> Result<Vec<Key>, String> {
    let mut keys = Vec::new();
    for part in v.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || format!("--film-cam {part:?}: give u:angle,dist,height,along,side,up[,fov]");
        let (u, rest) = part.split_once(':').ok_or_else(bad)?;
        let n: Vec<f64> = rest
            .split(',')
            .map(|x| x.trim().parse::<f64>())
            .collect::<Result<_, _>>()
            .map_err(|_| bad())?;
        if !(6..=7).contains(&n.len()) {
            return Err(bad());
        }
        keys.push(Key {
            u: u.trim().parse().map_err(|_| bad())?,
            angle: n[0],
            dist: n[1],
            height: n[2],
            along: n[3],
            side: n[4],
            up: n[5],
            fov: n.get(6).copied().unwrap_or(55.0).clamp(5.0, 120.0),
        });
    }
    if keys.is_empty() {
        return Err("--film-cam: no keys".into());
    }
    keys.sort_by(|a, b| a.u.total_cmp(&b.u));
    Ok(keys)
}

/// The camera `u` of the way through, easing between the keys either side.
fn between(keys: &[Key], u: f64) -> Key {
    let first = keys[0];
    let last = keys[keys.len() - 1];
    if u <= first.u {
        return first;
    }
    if u >= last.u {
        return last;
    }
    let i = keys.iter().rposition(|k| k.u <= u).unwrap_or(0);
    let (a, b) = (keys[i], keys[i + 1]);
    let t = ((u - a.u) / (b.u - a.u).max(1e-9)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let mix = |x: f64, y: f64| x + (y - x) * t;
    Key {
        u,
        angle: mix(a.angle, b.angle),
        dist: mix(a.dist, b.dist),
        height: mix(a.height, b.height),
        along: mix(a.along, b.along),
        side: mix(a.side, b.side),
        up: mix(a.up, b.up),
        fov: mix(a.fov, b.fov),
    }
}

/// A frame as a binary PPM (RGB), which ffmpeg reads as it is.
fn write_ppm(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    use std::io::Write;
    let [w, h] = image.size;
    let mut out = Vec::with_capacity(w * h * 3 + 32);
    write!(out, "P6\n{w} {h}\n255\n")?;
    for p in &image.pixels {
        out.extend_from_slice(&[p.r(), p.g(), p.b()]);
    }
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse_and_ease() {
        let keys = parse_keys("1:90,6,1.5,0,0,1,40; 0:0,8,2.5,10,0,1").unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].u, 0.0);
        assert_eq!(keys[1].fov, 40.0);
        assert_eq!(keys[0].fov, 55.0);
        let mid = between(&keys, 0.5);
        assert!((mid.angle - 45.0).abs() < 1e-9);
        assert!((mid.dist - 7.0).abs() < 1e-9);
        assert_eq!(between(&keys, -1.0).angle, 0.0);
        assert_eq!(between(&keys, 2.0).angle, 90.0);
        assert!(parse_keys("0:1,2,3").is_err());
        assert!(parse_keys("").is_err());
    }

    #[test]
    fn the_eye_circles_the_rider() {
        let route = route::builtin().remove(0);
        let mut film = Film::from_args(&[
            "veloforge".into(),
            "--film".into(),
            std::env::temp_dir()
                .join("veloforge-film-test")
                .display()
                .to_string(),
            "--film-cam".into(),
            "0:0,8,2,0,0,1;1:90,8,2,0,0,1".into(),
            "--film-frames".into(),
            "3".into(),
        ])
        .unwrap()
        .unwrap();
        let d = 500.0;
        let rider = route.at(d);
        let lane = crate::world::LANE;
        let flat = |a: Aim| {
            let (x, z) = (
                rider.x + lane * rider.heading.cos(),
                rider.z - lane * rider.heading.sin(),
            );
            (a.eye[0] - x).hypot(a.eye[2] - z)
        };
        for frame in 0..3 {
            film.asked = frame;
            let a = film.aim(&route, d, lane).unwrap();
            assert!((flat(a) - 8.0).abs() < 1e-6, "{}", flat(a));
            // 2 m above the road abreast of the eye: 8 m back at first,
            // level with the rider at the end.
            let back = -8.0 * (45.0 * frame as f64).to_radians().cos();
            assert!((a.eye[1] - route.at(d + back).ele - 2.0).abs() < 1e-6);
        }
        // Straight behind at the start: the eye is back along the heading.
        film.asked = 0;
        let a = film.aim(&route, d, lane).unwrap();
        let ahead = (a.target[0] - a.eye[0]) * rider.heading.sin()
            + (a.target[2] - a.eye[2]) * rider.heading.cos();
        assert!(ahead > 7.0, "{ahead}");
    }
}
