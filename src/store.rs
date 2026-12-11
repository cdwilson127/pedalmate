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
    /// The jersey's design (`catalogue::DESIGNS`; 0 plain) and the second
    /// colour it is drawn with.
    pub jersey_design: u8,
    pub jersey_second: [u8; 3],
    /// The frame (`catalogue::FRAMES`). None, as in a file from before
    /// frames could be chosen: the aero or the classic by `aero_bike`.
    pub frame: Option<u8>,
    /// The wheels (`catalogue::WHEELS`). None: the frame's own.
    pub wheels: Option<u8>,
    /// The rest of the kit: helmet, gloves, socks and shoes.
    pub helmet_colour: [u8; 3],
    pub glove_colour: [u8; 3],
    pub sock_colour: [u8; 3],
    pub shoe_colour: [u8; 3],
    /// The water bottle on the bike (its cap is the jersey's colour).
    pub bottle_colour: [u8; 3],
    /// A club kit (`relay_wire::CLUBS`) worn instead of the colours above,
    /// which stay as they are underneath. 0: none.
    pub club: u16,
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
    /// Show frames a second at the top right of the 3D ride view.
    pub show_fps: bool,
    /// Show how the network link (the phone remote) is doing there.
    pub show_link: bool,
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
    /// The name other riders see when riding with others (empty: "Rider N").
    pub rider_name: String,
    /// A relay of the rider's own (`wss://host` or `host`). Empty: the
    /// PedalMate server (`group::DEFAULT_SERVER`).
    pub group_server: String,
    /// Ride with others online. Off: nothing connects, Home included.
    pub group_online: bool,
    /// Name tags over the other riders in the 3D view.
    pub show_names: bool,
    /// Reactions from other riders (bubbles over them, a line in the
    /// riders list, a toast when one is for you).
    pub show_reactions: bool,
    /// Every change of the weekly goal, each with its date, so past weeks
    /// are judged by the goal that was in force (`goals`). Empty until the
    /// rider sets one.
    pub goal_history: Vec<crate::goals::GoalChange>,
    /// "Set a weekly goal" on Home was dismissed for good.
    pub goal_prompt_dismissed: bool,
    /// Which side of the road riders keep to: `Some(true)` the left,
    /// `Some(false)` the right; unset follows the computer's region.
    #[serde(default)]
    pub keep_left: Option<bool>,
    /// Virtual riders on an empty road: ask, never, or fill it to a number.
    pub virtual_riders: VirtualRiders,
    /// Riding close behind another rider on the road saves effort, as it
    /// does behind the pacer. Off unless you turn it on.
    pub draft_others: bool,
}

impl Settings {
    /// The mass the trainer is told: rider and bike only. The frame and
    /// wheels change the virtual speed (`Physics::with_gear`), not this.
    pub fn trainer_mass(&self) -> f32 {
        self.rider_kg + self.bike_kg
    }

    /// The frame ridden: the one chosen, else the aero or the classic.
    pub fn frame_id(&self) -> u8 {
        self.frame.unwrap_or(if self.aero_bike {
            crate::catalogue::AERO
        } else {
            crate::catalogue::CLASSIC
        })
    }

    /// The wheels ridden: the ones chosen, else the frame's own.
    pub fn wheels_id(&self) -> u8 {
        self.wheels
            .unwrap_or_else(|| crate::catalogue::default_wheels(self.frame_id()))
    }

    /// Choose a frame (and keep the aero/classic switch older code reads in
    /// step with it).
    pub fn set_frame(&mut self, id: u8) {
        self.frame = Some(id);
        self.aero_bike = id != crate::catalogue::CLASSIC;
    }

    /// The design, frame and wheels this rider wears today: the saved
    /// choice if it exists and is unlocked, else Plain, the aero frame and
    /// that frame's own wheels. Worked out every time from what is earned;
    /// the saved choice is never changed, so it comes back when it is
    /// unlocked again (rides deleted, then earned back).
    pub fn worn_choices(&self, reach: &crate::catalogue::Reach) -> (u8, u8, u8) {
        use crate::catalogue::{allowed, default_wheels, Kind, AERO};
        let design = allowed(Kind::Design, self.jersey_design, reach, 0);
        let frame = allowed(Kind::Frame, self.frame_id(), reach, AERO);
        let wheels = match self.wheels {
            Some(w) => allowed(Kind::Wheels, w, reach, default_wheels(frame)),
            None => default_wheels(frame),
        };
        (design, frame, wheels)
    }

    /// These settings as worn: the same, with a locked design, frame or
    /// wheels replaced (see `worn_choices`). For the ride, the preview and
    /// the wire; never saved.
    pub fn worn_to(&self, reach: &crate::catalogue::Reach) -> Settings {
        let (design, frame, wheels) = self.worn_choices(reach);
        let mut w = self.clone();
        w.jersey_design = design;
        if frame != self.frame_id() {
            w.set_frame(frame);
        }
        if self.wheels.is_some() {
            w.wheels = Some(wheels);
        }
        w
    }

    /// Which side of the road riders keep to.
    pub fn side(&self) -> crate::group::two_way::Side {
        use crate::group::two_way::Side;
        match self.keep_left {
            Some(true) => Side::Left,
            Some(false) => Side::Right,
            None => crate::group::two_way::system_side(),
        }
    }
}

/// What heart rate zones are worked out from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HrBasis {
    #[default]
    Max,
    Threshold,
}

/// What to do about riding on a road with few or no other riders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VirtualRiders {
    /// Offer three virtual riders on an empty road (the card).
    #[default]
    Ask,
    /// No card and no virtual riders.
    Never,
    /// Keep the road at 3 riders (real ones first), no card.
    Fill3,
    Fill5,
    Fill10,
}

impl VirtualRiders {
    pub const ALL: [VirtualRiders; 5] = [
        VirtualRiders::Ask,
        VirtualRiders::Never,
        VirtualRiders::Fill3,
        VirtualRiders::Fill5,
        VirtualRiders::Fill10,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VirtualRiders::Ask => "Ask me",
            VirtualRiders::Never => "Never",
            VirtualRiders::Fill3 => "Fill to 3",
            VirtualRiders::Fill5 => "Fill to 5",
            VirtualRiders::Fill10 => "Fill to 10",
        }
    }

    /// The number of riders to keep the road at, in the Fill choices.
    pub fn fill_target(self) -> Option<usize> {
        match self {
            VirtualRiders::Fill3 => Some(3),
            VirtualRiders::Fill5 => Some(5),
            VirtualRiders::Fill10 => Some(10),
            VirtualRiders::Ask | VirtualRiders::Never => None,
        }
    }

    /// Whether the Empty road card is offered.
    pub fn asks(self) -> bool {
        self == VirtualRiders::Ask
    }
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

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ftp: 200.0,
            rider_kg: 75.0,
            bike_kg: 9.0,
            difficulty: 0.5,
            auto_pause: true,
            auto_start: true,
            jersey: [230, 90, 40],
            aero_bike: true,
            bike_colour: [236, 237, 240],
            jersey_design: 0,
            jersey_second: [240, 240, 242],
            frame: None,
            wheels: None,
            helmet_colour: [238, 238, 240],
            glove_colour: [44, 44, 48],
            sock_colour: [233, 233, 233],
            shoe_colour: [238, 238, 239],
            bottle_colour: [238, 238, 235],
            club: 0,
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
            show_fps: true,
            show_link: true,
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
            rider_name: String::new(),
            group_server: String::new(),
            group_online: true,
            show_names: true,
            show_reactions: true,
            goal_history: Vec::new(),
            goal_prompt_dismissed: false,
            keep_left: None,
            virtual_riders: VirtualRiders::Ask,
            draft_others: false,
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
        let data = std::env::var_os(crate::brand::DATA_ENV)
            .map(PathBuf::from)
            .or_else(|| {
                directories::ProjectDirs::from("", "", crate::brand::ID)
                    .map(|p| p.data_dir().to_path_buf())
            })
            .unwrap_or_else(|| PathBuf::from(format!(".{}", crate::brand::ID)));
        let activities = data.join("activities");
        Paths { data, activities }
    }

    pub fn state_file(&self) -> PathBuf {
        self.data.join("state.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.data.join(format!("{}.log", crate::brand::ID))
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
                eprintln!("pedalmate: could not read all of {}: {e}", path.display());
                let backup = path.with_extension("json.bak");
                let _ = std::fs::copy(path, backup);
                let (store, lost) = Store::from_readable(&text);
                for part in &lost {
                    eprintln!("pedalmate: left out {part} (kept in state.json.bak)");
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

    /// A locked frame or wheels never reach the physics: the saved choice
    /// stands in as today's bike.
    #[test]
    fn a_locked_choice_rides_as_neutral() {
        use crate::catalogue::{gear, Gear, Reach, CLIMBING};
        let mut s = Settings::default();
        s.set_frame(CLIMBING);
        s.wheels = Some(3);
        let w = s.worn_to(&Reach::new(1, &[]));
        assert_eq!(gear(w.frame_id(), w.wheels_id()), Gear::NEUTRAL);
        let w = s.worn_to(&Reach::new(1, &["climb_ride_1000", "climb_8848"]));
        assert_ne!(gear(w.frame_id(), w.wheels_id()), Gear::NEUTRAL);
        // The 30 mm carbon wheels open at level 12.
        s.wheels = Some(1);
        let w = s.worn_to(&Reach::new(11, &["climb_ride_1000"]));
        assert_eq!(gear(w.frame_id(), w.wheels_id()), gear(CLIMBING, 0));
    }

    #[test]
    fn the_trainer_is_told_rider_and_bike_only() {
        let mut s = Settings::default();
        let before = s.trainer_mass();
        assert_eq!(before, s.rider_kg + s.bike_kg);
        s.set_frame(crate::catalogue::CLIMBING);
        s.wheels = Some(3);
        assert_eq!(s.trainer_mass().to_bits(), before.to_bits());
    }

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

    /// Settings saved before the weekly goal load with no goal, and a goal
    /// with its history survives saving and loading.
    #[test]
    fn the_weekly_goal_history_is_saved_and_old_settings_load() {
        use crate::goals::{GoalChange, GoalKind, WeeklyGoal};
        let old: Settings = serde_json::from_str(r#"{"ftp": 250.0}"#).unwrap();
        assert!(old.goal_history.is_empty());
        assert!(!old.goal_prompt_dismissed);
        let mut s = Settings::default();
        s.goal_history.push(GoalChange {
            date: chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(),
            goal: Some(WeeklyGoal {
                kind: GoalKind::Hours,
                amount: 5.0,
            }),
        });
        s.goal_history.push(GoalChange {
            date: chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            goal: None,
        });
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.goal_history, s.goal_history);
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

    /// The club kit is saved with the settings; a state.json from before
    /// club kits has no `club` and reads as none, the rider's own colours
    /// untouched.
    #[test]
    fn the_club_is_saved_and_an_old_file_reads_as_none() {
        let mut store = Store::default();
        store.settings.club = 7;
        store.settings.jersey = [1, 2, 3];
        let text = serde_json::to_string(&store).unwrap();
        let back: Store = serde_json::from_str(&text).unwrap();
        assert_eq!(back.settings.club, 7);
        assert_eq!(back.settings.jersey, [1, 2, 3]);

        let mut v = serde_json::to_value(&store).unwrap();
        v["settings"].as_object_mut().unwrap().remove("club");
        assert!(v["settings"].get("club").is_none());
        let old: Store = serde_json::from_value(v).expect("an old file reads");
        assert_eq!(old.settings.club, 0);
        assert_eq!(old.settings.jersey, [1, 2, 3]);
        assert_eq!(Settings::default().club, 0);
    }

    /// Virtual riders on an empty road is saved; a state.json from before
    /// it reads as Ask me, today's card.
    #[test]
    fn virtual_riders_is_saved_and_an_old_file_reads_as_ask_me() {
        let mut store = Store::default();
        for choice in VirtualRiders::ALL {
            store.settings.virtual_riders = choice;
            let text = serde_json::to_string(&store).unwrap();
            let back: Store = serde_json::from_str(&text).unwrap();
            assert_eq!(back.settings.virtual_riders, choice);
        }
        let mut v = serde_json::to_value(&store).unwrap();
        v["settings"]
            .as_object_mut()
            .unwrap()
            .remove("virtual_riders");
        let old: Store = serde_json::from_value(v).expect("an old file reads");
        assert_eq!(old.settings.virtual_riders, VirtualRiders::Ask);
        assert_eq!(Settings::default().virtual_riders, VirtualRiders::Ask);
    }

    /// Drafting behind other riders is saved, off by default, and a
    /// state.json from before it reads as off.
    #[test]
    fn draft_others_is_saved_and_an_old_file_reads_as_off() {
        let mut store = Store::default();
        assert!(!store.settings.draft_others);
        store.settings.draft_others = true;
        let text = serde_json::to_string(&store).unwrap();
        let back: Store = serde_json::from_str(&text).unwrap();
        assert!(back.settings.draft_others);
        let mut v = serde_json::to_value(&store).unwrap();
        v["settings"]
            .as_object_mut()
            .unwrap()
            .remove("draft_others");
        let old: Store = serde_json::from_value(v).expect("an old file reads");
        assert!(!old.settings.draft_others);
    }

    /// Only Ask me shows the card; the Fill choices have a target and Never
    /// has none.
    #[test]
    fn only_ask_me_shows_the_card() {
        let asks: Vec<_> = VirtualRiders::ALL.iter().map(|c| c.asks()).collect();
        assert_eq!(asks, [true, false, false, false, false]);
        let targets: Vec<_> = VirtualRiders::ALL.iter().map(|c| c.fill_target()).collect();
        assert_eq!(targets, [None, None, Some(3), Some(5), Some(10)]);
    }

    /// The Garage's choices are saved, and a state.json from before them
    /// reads as the plain jersey on today's frame and wheels.
    #[test]
    fn the_garage_is_saved_and_an_old_file_reads_as_today() {
        use crate::catalogue::{AERO, CLASSIC, CLIMBING};
        let mut store = Store::default();
        store.settings.jersey_design = 5;
        store.settings.jersey_second = [1, 2, 3];
        store.settings.set_frame(CLIMBING);
        store.settings.wheels = Some(1);
        let text = serde_json::to_string(&store).unwrap();
        let back: Store = serde_json::from_str(&text).unwrap();
        let s = &back.settings;
        assert_eq!((s.jersey_design, s.jersey_second), (5, [1, 2, 3]));
        assert_eq!((s.frame_id(), s.wheels_id()), (CLIMBING, 1));
        assert!(s.aero_bike, "the older switch follows the frame");

        // A file from before: none of the new keys.
        let mut v = serde_json::to_value(&store).unwrap();
        for k in ["jersey_design", "jersey_second", "frame", "wheels"] {
            v["settings"].as_object_mut().unwrap().remove(k);
        }
        v["settings"]["aero_bike"] = false.into();
        let old: Store = serde_json::from_value(v.clone()).expect("an old file reads");
        let s = &old.settings;
        assert_eq!(s.jersey_design, 0);
        assert_eq!((s.frame_id(), s.wheels_id()), (CLASSIC, 0));
        v["settings"]["aero_bike"] = true.into();
        let old: Store = serde_json::from_value(v).unwrap();
        assert_eq!(
            (old.settings.frame_id(), old.settings.wheels_id()),
            (AERO, 2)
        );
        let d = Settings::default();
        assert_eq!((d.jersey_design, d.frame_id(), d.wheels_id()), (0, AERO, 2));
    }

    /// A locked choice (a hand-edited state.json, or rides deleted since)
    /// is not worn: Plain and today's frame and wheels stand in. It stays
    /// saved as it was, and is worn again once it is unlocked; an open one
    /// is worn as chosen.
    #[test]
    fn a_locked_choice_stays_saved_and_is_not_worn() {
        use crate::catalogue::{Reach, AERO, CLIMBING};
        let mut v = serde_json::to_value(Store::default()).unwrap();
        v["settings"]["jersey_design"] = 8.into(); // Yoke: an award
        v["settings"]["frame"] = (CLIMBING as u64).into(); // an award
        v["settings"]["wheels"] = 3.into(); // an award
        let s = serde_json::from_value::<Store>(v).unwrap().settings;
        let none = Reach::new(1, &[]);
        assert_eq!(s.worn_choices(&none), (0, AERO, 2));
        let w = s.worn_to(&none);
        assert_eq!((w.jersey_design, w.frame_id(), w.wheels_id()), (0, AERO, 2));
        assert!(w.aero_bike);
        // The saved choice is untouched.
        assert_eq!(
            (s.jersey_design, s.frame_id(), s.wheels_id()),
            (8, CLIMBING, 3)
        );

        // Earned, it is worn as chosen.
        let s = Settings {
            jersey_design: 8,
            wheels: Some(1),
            ..Settings::default()
        };
        let mut s = s;
        s.set_frame(CLIMBING);
        let got = Reach::new(12, &["ride_100km", "climb_ride_1000"]);
        assert_eq!(s.worn_choices(&got), (8, CLIMBING, 1));
        // A design id that does not exist is plain.
        s.jersey_design = 77;
        assert_eq!(s.worn_choices(&got).0, 0);
    }

    /// Delete rides, drop below the level, earn it back: the choice made
    /// is still there.
    #[test]
    fn a_choice_comes_back_when_it_is_unlocked_again() {
        use crate::catalogue::{Reach, AERO};
        let wheels = crate::catalogue::Kind::Wheels
            .items()
            .iter()
            .find(|i| matches!(i.unlock, crate::catalogue::Unlock::Level(n) if n > 1))
            .expect("a wheel set that opens at a level");
        let crate::catalogue::Unlock::Level(n) = wheels.unlock else {
            unreachable!()
        };
        let s = Settings {
            wheels: Some(wheels.id),
            ..Settings::default()
        };
        assert_eq!(s.worn_choices(&Reach::new(n, &[])).2, wheels.id);
        assert_ne!(s.worn_choices(&Reach::new(n - 1, &[])).2, wheels.id);
        assert_eq!(s.worn_choices(&Reach::new(n - 1, &[])).1, AERO);
        assert_eq!(s.wheels, Some(wheels.id), "still saved");
        assert_eq!(s.worn_choices(&Reach::new(n, &[])).2, wheels.id, "and back");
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
        let dir = std::env::temp_dir().join(format!("pedalmate-store-{}", std::process::id()));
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
