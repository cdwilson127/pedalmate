//! Persistent state: settings, calendar, history, custom workouts and routes,
//! stored as JSON in the XDG data directory.

use crate::plan::PlannedWorkout;
use crate::ride::Summary;
use crate::route::GpxRoute;
use crate::workout::Workout;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ftp: f32,
    pub rider_kg: f32,
    pub bike_kg: f32,
    /// Fraction of the route grade sent to the trainer.
    pub difficulty: f32,
    pub auto_pause: bool,
    /// Start the ride by itself once you have pedalled for `AUTO_START` s.
    pub auto_start: bool,
    pub jersey: [u8; 3],
    /// Ride the aero bike (true) or the classic one.
    pub aero_bike: bool,
    /// The aero bike's frame colour.
    pub bike_colour: [u8; 3],
    /// The rest of the kit: helmet, gloves, socks and shoes.
    pub helmet_colour: [u8; 3],
    pub glove_colour: [u8; 3],
    pub sock_colour: [u8; 3],
    pub shoe_colour: [u8; 3],
    /// The club kit worn (`kit::CLUB_KITS` id), or empty for your own
    /// colours; and your own colours, kept while a club kit is worn.
    pub club_kit: String,
    pub own_kit: Option<crate::kit::Colours>,
    /// The water bottle on the bike (its cap is the jersey's colour).
    pub bottle_colour: [u8; 3],
    pub cda: f32,
    pub crr: f32,
    pub route_id: String,
    pub auto_connect: Vec<String>,
    /// Ride screen: 3D world (true) or numbers dashboard (false).
    pub view_3d: bool,
    /// How big the screens' text and controls are (1 is as designed).
    pub ui_scale: f32,
    /// Show the trainer's wheel speed rather than virtual speed.
    pub trainer_speed: bool,
    /// Riding close behind the pacer or a ghost saves effort.
    pub drafting: bool,
    /// Take power from the trainer even when a power meter (pedals, a crank)
    /// is connected too. Off: the power meter's reading is used.
    pub power_from_trainer: bool,
    /// Ride workouts as if the road were flat.
    pub flat_workouts: bool,
    /// Ease the power the trainer holds (ERG) while your cadence is low.
    pub ease_low_cadence: bool,
    /// Metric or imperial units on screen.
    pub units: crate::units::Units,
    pub max_hr: f32,
    /// Threshold heart rate (LTHR) in bpm, 0 while unknown.
    pub lthr: f32,
    /// What the heart rate zones are worked out from.
    pub hr_basis: HrBasis,
    /// Audio cues during workouts.
    pub sounds: bool,
    pub volume: f32,
    /// Render the 3D world on the GPU (false: simple software view).
    pub gpu_3d: bool,
    /// How much detail the GPU view draws.
    pub gfx_quality: crate::gfx::Quality,
    /// Shadows, grass, smooth edges and trees set on their own (Custom),
    /// or `None` to follow `gfx_quality`.
    pub gfx_custom: Option<crate::gfx::Graphics>,
    /// How sharply the 3D world is drawn, in percent of the view; 0 picks
    /// by `gfx_quality`.
    pub resolution: u8,
    /// Most frames per second on the ride screen; 0 = as often as the
    /// screen refreshes.
    pub fps_limit: u32,
    /// Show the frame rate over the ride's 3D view.
    pub show_fps: bool,
    /// On Linux, how the window reaches the screen (`window::AUTOMATIC`,
    /// `WAYLAND` or `X11`), from the next start.
    pub window_system: u8,
    /// The first-run welcome has been completed.
    pub onboarded: bool,
    /// Download planned workouts from intervals.icu into the calendar.
    pub icu_sync_plan: bool,
    /// Upload finished rides to intervals.icu.
    pub icu_upload: bool,
    /// Upload finished rides to Strava (once connected).
    pub strava_upload: bool,
    /// Time of day and weather in the 3D world.
    pub time_of_day: crate::world::TimeOfDay,
    pub camera: crate::world::Camera,
    pub weather: crate::world::Weather,
    /// Serve the phone remote on the local network.
    pub remote_enabled: bool,
    pub remote_port: u16,
    /// Access code the phone must present (part of the QR code link).
    pub remote_token: String,
    /// Ask GitHub at start-up whether a newer version has been released.
    pub check_updates: bool,
    /// Ask the system not to dim or blank the screen during a ride.
    pub keep_awake: bool,
    /// What the next random route is made of (its seed is new each time).
    pub random_route: crate::routegen::RandomRoute,
    /// Virtual shifting, for a bike with one fixed cog on the trainer (a
    /// Zwift Cog): the gears are the app's, and set the trainer's power.
    pub virtual_shifting: bool,
    /// The virtual gear you are in (an index into `gears::GEARS`), kept
    /// from ride to ride.
    pub gear: usize,
}

/// What heart rate zones are worked out from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HrBasis {
    #[default]
    Max,
    Threshold,
}

impl Settings {
    /// Heart rate zones from max heart rate, or from threshold heart rate
    /// when chosen and known.
    pub fn hr_zones(&self) -> crate::charts::HrZones {
        match self.hr_basis {
            HrBasis::Threshold if self.lthr > 0.0 => {
                crate::charts::HrZones::from_threshold(self.lthr, self.max_hr)
            }
            _ => crate::charts::HrZones::from_max(self.max_hr),
        }
    }
}

impl Settings {
    /// Shadows, grass, smooth edges and trees as the 3D view draws them.
    pub fn graphics(&self) -> crate::gfx::Graphics {
        self.gfx_custom
            .unwrap_or_else(|| self.gfx_quality.graphics())
    }

    /// The level of detail's name, or Custom with what it is.
    pub fn detail_label(&self) -> String {
        let g = self.graphics();
        match g.level() {
            Some(q) => q.label().to_string(),
            None => format!("Custom ({})", g.describe()),
        }
    }
}

impl Settings {
    /// The five kit colours worn: jersey, helmet, gloves, socks, shoes.
    pub fn kit(&self) -> crate::kit::Colours {
        [
            self.jersey,
            self.helmet_colour,
            self.glove_colour,
            self.sock_colour,
            self.shoe_colour,
        ]
    }

    pub fn set_kit(&mut self, c: crate::kit::Colours) {
        [
            self.jersey,
            self.helmet_colour,
            self.glove_colour,
            self.sock_colour,
            self.shoe_colour,
        ] = c;
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ftp: 200.0,
            rider_kg: 75.0,
            bike_kg: 9.0,
            difficulty: 0.5,
            auto_pause: true,
            auto_start: false,
            jersey: [230, 90, 40],
            aero_bike: true,
            bike_colour: [236, 237, 240],
            helmet_colour: [238, 238, 240],
            glove_colour: [44, 44, 48],
            sock_colour: [233, 233, 233],
            shoe_colour: [238, 238, 239],
            club_kit: String::new(),
            own_kit: None,
            bottle_colour: [238, 238, 235],
            cda: 0.32,
            crr: 0.004,
            route_id: "valley-loop".into(),
            auto_connect: Vec::new(),
            view_3d: true,
            ui_scale: 1.0,
            trainer_speed: true,
            drafting: true,
            power_from_trainer: false,
            flat_workouts: false,
            ease_low_cadence: true,
            units: Default::default(),
            max_hr: 185.0,
            lthr: 0.0,
            hr_basis: HrBasis::Max,
            sounds: true,
            volume: 0.6,
            gpu_3d: true,
            gfx_quality: Default::default(),
            gfx_custom: None,
            resolution: 0,
            fps_limit: 60,
            show_fps: false,
            window_system: crate::window::AUTOMATIC,
            onboarded: false,
            icu_sync_plan: true,
            icu_upload: true,
            strava_upload: true,
            time_of_day: Default::default(),
            camera: Default::default(),
            weather: Default::default(),
            remote_enabled: false,
            remote_port: crate::remote::DEFAULT_PORT,
            remote_token: String::new(),
            check_updates: true,
            keep_awake: true,
            random_route: Default::default(),
            virtual_shifting: false,
            gear: crate::gears::START_GEAR,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub settings: Settings,
    pub plan: Vec<PlannedWorkout>,
    pub history: Vec<Summary>,
    pub custom_workouts: Vec<Workout>,
    pub gpx_routes: Vec<GpxRoute>,
    /// Random routes made, kept by what they were made from.
    pub random_routes: Vec<crate::routegen::RandomRoute>,
    /// FTP over time, one entry per day it changed.
    pub ftp_history: Vec<crate::progress::FtpEntry>,
    /// Every timed ride of a route's segments.
    pub efforts: Vec<crate::segment::Effort>,
}

pub struct Paths {
    pub data: PathBuf,
    pub activities: PathBuf,
}

impl Paths {
    pub fn new() -> Paths {
        let data = std::env::var_os("VELOFORGE_DATA")
            .map(PathBuf::from)
            .or_else(|| {
                directories::ProjectDirs::from("", "", "veloforge")
                    .map(|p| p.data_dir().to_path_buf())
            })
            .unwrap_or_else(|| PathBuf::from(".veloforge"));
        let activities = data.join("activities");
        Paths { data, activities }
    }

    pub fn state_file(&self) -> PathBuf {
        self.data.join("state.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.data.join("veloforge.log")
    }

    /// intervals.icu credentials, kept apart from the rest and private.
    pub fn credentials_file(&self) -> PathBuf {
        self.data.join("credentials.json")
    }

    pub fn strava_file(&self) -> PathBuf {
        self.data.join("strava.json")
    }
}

/// Keep a log on disk for troubleshooting, rotated at 2 MB.
pub fn append_log(path: &Path, line: &str) {
    use std::io::Write;
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = std::fs::rename(path, path.with_extension("log.old"));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

impl Store {
    /// Forget climb times set in workouts (rides with a workout), from
    /// before climbs were timed only on free rides: the trainer held the
    /// workout's power, not the road, so they are no records. Gives how many
    /// were forgotten.
    pub fn drop_workout_efforts(&mut self) -> usize {
        let workouts: std::collections::HashSet<(i64, &str)> = self
            .history
            .iter()
            .filter(|h| h.workout_id.is_some())
            .filter_map(|h| Some((h.start.timestamp(), h.route_id.as_deref()?)))
            .collect();
        let before = self.efforts.len();
        self.efforts
            .retain(|e| !workouts.contains(&(e.date.timestamp(), e.route_id.as_str())));
        before - self.efforts.len()
    }

    pub fn load(path: &Path) -> Store {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Store::default();
        };
        match serde_json::from_str(&text) {
            Ok(store) => store,
            Err(e) => {
                // Keep the file as it was, then read what can be read.
                eprintln!("veloforge: could not read all of {}: {e}", path.display());
                let backup = path.with_extension("json.bak");
                let _ = std::fs::copy(path, backup);
                let (store, lost) = Store::from_readable(&text);
                for part in &lost {
                    eprintln!("veloforge: left out {part} (kept in state.json.bak)");
                }
                store
            }
        }
    }

    /// The state in `text`, leaving out only the parts that cannot be
    /// read (each named in the list returned): a setting, or an entry in a
    /// list (a ride, a route, a workout), rather than everything. Every
    /// field has a default, so each part can be tried on its own.
    fn from_readable(text: &str) -> (Store, Vec<String>) {
        use serde_json::{Map, Value};
        let Ok(Value::Object(all)) = serde_json::from_str::<Value>(text) else {
            return (Store::default(), vec!["all of it (not JSON)".into()]);
        };
        let reads = |key: &str, v: Value| {
            let mut m = Map::new();
            m.insert(key.to_string(), v);
            serde_json::from_value::<Store>(Value::Object(m)).is_ok()
        };
        let mut kept = Map::new();
        let mut lost = Vec::new();
        for (key, v) in all {
            if reads(&key, v.clone()) {
                kept.insert(key, v);
                continue;
            }
            match v {
                // A list: keep the entries that read.
                Value::Array(items) => {
                    let mut good = Vec::new();
                    for (i, item) in items.into_iter().enumerate() {
                        if reads(&key, Value::Array(vec![item.clone()])) {
                            good.push(item);
                        } else {
                            lost.push(format!("{key}[{i}]"));
                        }
                    }
                    kept.insert(key, Value::Array(good));
                }
                // The settings: keep the ones that read.
                Value::Object(fields) => {
                    let mut good = Map::new();
                    for (field, x) in fields {
                        let mut one = Map::new();
                        one.insert(field.clone(), x.clone());
                        if reads(&key, Value::Object(one)) {
                            good.insert(field, x);
                        } else {
                            lost.push(format!("{key}.{field}"));
                        }
                    }
                    kept.insert(key, Value::Object(good));
                }
                _ => lost.push(key),
            }
        }
        let store = serde_json::from_value(Value::Object(kept)).unwrap_or_default();
        (store, lost)
    }

    /// The saved state, as written to `state.json` (through
    /// `crate::disk`, so a crash never leaves it half written).
    pub fn to_json(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::Scenery;

    /// Saved settings from before the separate graphics settings keep their
    /// level; changing one part shows Custom, and matching a level again
    /// names it.
    #[test]
    fn graphics_follow_the_level_until_set_on_their_own() {
        use crate::gfx::{Graphics, Quality};
        let old: Settings =
            serde_json::from_value(serde_json::json!({ "gfx_quality": "Medium" })).unwrap();
        assert_eq!(old.gfx_custom, None);
        assert_eq!(old.graphics(), Quality::Medium.graphics());
        assert_eq!(old.detail_label(), "Medium");
        let mut s = old.clone();
        let mut g = s.graphics();
        g.grass = Graphics::OFF;
        s.gfx_custom = Some(g);
        assert_eq!(
            s.detail_label(),
            "Custom (shadows Soft, grass Off, edge smoothing 2×, whole trees Middle)"
        );
        // Each level is told apart from the others by its settings.
        for q in Quality::ALL {
            assert_eq!(q.graphics().level(), Some(q));
        }
        s.gfx_custom = Some(Quality::Low.graphics());
        assert_eq!(s.detail_label(), "Low");
    }

    /// Climb times set in a workout are forgotten; a free ride's stay.
    #[test]
    fn climb_times_from_workouts_are_forgotten() {
        let ride = |start: &str, workout: Option<&str>| -> crate::ride::Summary {
            serde_json::from_value(serde_json::json!({
                "start": start, "name": "ride", "workout_id": workout, "secs": 3600.0,
                "distance_m": 30000.0, "ascent_m": 200.0, "avg_power": 200.0, "np": 210.0,
                "tss": 60.0, "kj": 700.0, "avg_hr": null, "avg_cadence": null, "file": "",
                "route_id": "col-loop"
            }))
            .unwrap()
        };
        let effort = |h: &crate::ride::Summary, secs: f32| crate::segment::Effort {
            route_id: "col-loop".into(),
            key: "climb-1".into(),
            name: "Col".into(),
            date: h.start,
            secs,
            avg_power: 250.0,
            avg_hr: None,
        };
        let workout = ride("2026-11-19T11:07:00+00:00", Some("ftp20"));
        let free = ride("2026-11-20T18:00:00+00:00", None);
        let mut store = Store {
            efforts: vec![effort(&workout, 300.0), effort(&free, 420.0)],
            history: vec![workout, free],
            ..Default::default()
        };
        assert_eq!(store.drop_workout_efforts(), 1);
        assert_eq!(store.efforts.len(), 1);
        assert_eq!(store.efforts[0].secs, 420.0);
        // Nothing more the second time.
        assert_eq!(store.drop_workout_efforts(), 0);
    }

    /// State saved by a newer version, with a scenery this one does not
    /// know, keeps everything: the routes with that scenery read as
    /// farmland and hills.
    #[test]
    fn a_scenery_from_a_newer_version_keeps_everything_else() {
        let mut store = Store::default();
        store.settings.ftp = 287.0;
        let spec = crate::routegen::RandomRoute::default();
        store.random_routes.push(spec.clone());
        store.settings.random_route = spec;
        store.gpx_routes.push(GpxRoute {
            id: "gpx-1".into(),
            name: "Somewhere".into(),
            pts: vec![(0.0, 100.0, 0.0, 0.0), (5.0, 100.0, 5.0, 0.0)],
            scenery: Some(Scenery::Coast),
            shape: None,
        });
        let text = serde_json::to_string(&store)
            .unwrap()
            .replace("\"Hills\"", "\"Desert\"")
            .replace("\"Coast\"", "\"Desert\"");
        assert!(text.contains("Desert"));
        let back: Store = serde_json::from_str(&text).expect("reads it all");
        assert_eq!(back.settings.ftp, 287.0);
        assert_eq!(back.random_routes.len(), 1);
        assert_eq!(back.random_routes[0].scenery, Scenery::Hills);
        assert_eq!(back.settings.random_route.scenery, Scenery::Hills);
        assert_eq!(back.gpx_routes[0].scenery, Some(Scenery::Hills));
    }

    /// Anything else that cannot be read loses only itself: one setting,
    /// one entry in a list; and the file is kept as it was.
    #[test]
    fn what_cannot_be_read_loses_only_itself() {
        let mut store = Store::default();
        store.settings.ftp = 301.0;
        store.settings.rider_kg = 71.5;
        let spec = crate::routegen::RandomRoute::default();
        store.random_routes = vec![spec.clone(), spec.clone(), spec];
        let mut v = serde_json::to_value(&store).unwrap();
        // A setting with a value no version knows, and a random route
        // spoiled beyond reading.
        v["settings"]["time_of_day"] = "Twilight".into();
        v["random_routes"][1] = "not a route".into();
        let dir = std::env::temp_dir().join(format!("veloforge-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, v.to_string()).unwrap();
        let back = Store::load(&path);
        assert_eq!(back.settings.ftp, 301.0);
        assert_eq!(back.settings.rider_kg, 71.5);
        assert_eq!(back.settings.time_of_day, Settings::default().time_of_day);
        assert_eq!(back.random_routes.len(), 2);
        let kept = std::fs::read_to_string(dir.join("state.json.bak")).unwrap();
        assert!(kept.contains("Twilight") && kept.contains("not a route"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
