//! Finishing and saving rides: finishing on its own at the end of a route,
//! checkpoints a ride can be recovered from, importing and opening files,
//! and putting activities in the trash.

use super::*;

/// How long after Finish the ride can still be resumed, in seconds.
const RESUME_SECS: f32 = 30.0;

/// A ride just finished, kept so a Finish pressed by mistake can be taken
/// back.
pub(super) struct Finished {
    ride: Ride,
    tracker: crate::segment::Tracker,
    /// A practice ride's segment times (a saved ride's are in the store).
    efforts: Vec<crate::segment::Effort>,
    simulated: bool,
    route_idx: usize,
    at: Instant,
    /// What saving it did, to undo; None for a practice ride.
    saved: Option<SavedRide>,
    /// Its time with others, reactions and finish line, for the awards.
    stats: super::RideStats,
}

pub(super) struct SavedRide {
    summary: Summary,
    /// Where its segment times start in the store's.
    efforts_from: usize,
    /// The calendar entry it ticked off.
    plan_ticked: Option<usize>,
    /// Uploads waiting until it can no longer be resumed.
    icu: bool,
    strava: bool,
}

/// "Resume ride", counting down the seconds left to.
pub(super) fn resume_button(ui: &mut egui::Ui, left: f32) -> egui::Response {
    ui.button(format!("Resume ride ({:.0} s)", left.ceil()))
        .on_hover_text("Finished by mistake? Carry on with the same ride")
}

impl App {
    /// Open the system's file dialog for a workout or route, as `filters`
    /// (a name and its extensions) allow, and import what is chosen. Each
    /// extension is matched in capitals too (a Garmin writes `.FIT`). The dialog runs on a thread of its own so the rest keeps
    /// going (on macOS it must be the main thread: there it waits).
    pub(crate) fn pick_file(&mut self, title: &str, filters: &[(&str, &[&str])]) {
        if self.picking.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title(title);
        for (name, exts) in filters {
            let both: Vec<String> = exts
                .iter()
                .flat_map(|e| [e.to_string(), e.to_ascii_uppercase()])
                .collect();
            dialog = dialog.add_filter(*name, &both);
        }
        if let Some(dir) =
            directories::UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let run = move || {
            let opened = Instant::now();
            let picked =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dialog.pick_file()))
                    .map_err(|_| "no file dialog is available".to_string())
                    .and_then(|p| {
                        // No answer at once with nothing chosen: no dialog
                        // came up (no desktop portal on Linux), not a cancel.
                        if p.is_none() && opened.elapsed() < std::time::Duration::from_millis(300) {
                            Err("no file dialog came up".to_string())
                        } else {
                            Ok(p)
                        }
                    });
            let _ = tx.send(picked);
        };
        if cfg!(target_os = "macos") {
            run();
        } else if std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(run)
            .is_err()
        {
            self.notify("Could not open the file dialog");
            return;
        }
        self.picking = Some(rx);
    }

    /// Import the file chosen in the file dialog, once it is chosen.
    pub(super) fn check_picked_file(&mut self) {
        let Some(rx) = &self.picking else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(Some(path))) => {
                self.picking = None;
                self.import_file(&path, None);
            }
            Ok(Ok(None)) => self.picking = None,
            Ok(Err(e)) => {
                self.picking = None;
                self.notify(format!(
                    "Could not open the file dialog ({e}): type the file's path in Workouts instead"
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking = None,
        }
    }

    /// Finish the ride by itself once its workout is done, or (riding
    /// without one) once a point-to-point route's finish is crossed, unless
    /// "Keep riding" was chosen. A workout still going at a point-to-point
    /// finish carries on along the road beyond it.
    pub(super) fn check_auto_finish(&mut self) {
        if !self.ride_active() {
            self.auto_finish = None;
            self.keep_riding = false;
            self.last_route_pos = self.ride.route_pos();
            return;
        }
        let route = &self.routes[self.route_idx];
        let (looped, finish) = (route.is_loop(), route.length);
        let pos = self.ride.route_pos();
        let going_back = self.ride.going_back;
        let crossed = !going_back && !looped && self.last_route_pos < finish && pos >= finish;
        self.last_route_pos = pos;
        if crossed {
            self.ride_stats.crossed_finish = true;
        }
        let workout = self.ride.mode == Mode::Workout && self.ride.workout.is_some();
        if crossed && workout && !self.ride.workout_done() {
            self.notify("Finish line! The road carries on for the rest of your workout");
        }
        if self.keep_riding || self.ride.state != ride::State::Running {
            return;
        }
        match self.auto_finish {
            None => {
                let why = if workout && self.ride.workout_done() {
                    Some("Workout complete!")
                } else if !workout && finish_reached(looped, going_back, pos, finish) {
                    Some("You reached the finish!")
                } else {
                    None
                };
                if let Some(why) = why {
                    self.auto_finish = Some((Instant::now(), why));
                }
            }
            Some((since, _)) if since.elapsed().as_secs_f32() >= Self::AUTO_FINISH_SECS => {
                self.auto_finish = None;
                self.finish_ride();
            }
            Some(_) => {}
        }
    }

    /// The card counting down to the ride finishing by itself, with Finish
    /// now and Keep riding.
    pub(super) fn auto_finish_card(&mut self, ctx: &egui::Context) {
        let Some((since, why)) = self.auto_finish else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        let left = (Self::AUTO_FINISH_SECS - since.elapsed().as_secs_f32())
            .ceil()
            .max(0.0);
        let practice = self.ride_simulated || self.demo;
        let mut finish = false;
        let mut keep = false;
        egui::Area::new(egui::Id::unique("auto-finish"))
            .anchor(Align2::CENTER_CENTER, [0.0, -60.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(18)
                    .show(ui, |ui| {
                        ui.set_min_width(320.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(why)
                                    .size(22.0)
                                    .strong()
                                    .color(Color32::from_rgb(120, 220, 140)),
                            );
                            ui.add_space(4.0);
                            ui.label(RichText::new(if practice {
                                format!("Finishing in {left:.0} s")
                            } else {
                                format!("Saving your ride in {left:.0} s")
                            }));
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Finish now").color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(44, 112, 196)),
                                    )
                                    .clicked()
                                {
                                    finish = true;
                                }
                                if ui
                                    .button("Keep riding")
                                    .on_hover_text(
                                        "Cool down or ride on; press Finish when you are done",
                                    )
                                    .clicked()
                                {
                                    keep = true;
                                }
                            });
                        });
                    });
            });
        if finish {
            self.auto_finish = None;
            self.finish_ride();
        } else if keep {
            self.auto_finish = None;
            self.keep_riding = true;
        }
    }

    pub(super) fn finish_ride(&mut self) {
        // A ride finished before this one can no longer be resumed.
        self.settle_finish();
        if self.ride.samples.len() < 10 {
            self.notify("Ride too short to save");
            self.reset_ride();
            return;
        }
        if self.ride_simulated || self.demo {
            // Practice with the simulator: no History, Progress, uploads or
            // segment records.
            self.log_line("Finished a simulated ride (not saved)".into());
            let simulated = self.ride_simulated;
            let tracker = std::mem::take(&mut self.seg_tracker);
            let efforts = std::mem::take(&mut self.ride_efforts);
            let stats = self.ride_stats;
            let ride = self.reset_ride();
            self.finished = Some(Finished {
                ride,
                tracker,
                efforts,
                simulated,
                route_idx: self.route_idx,
                at: Instant::now(),
                saved: None,
                stats,
            });
            return;
        }
        let ftp = self.store.settings.ftp;
        let started = self.ride.started.unwrap_or_else(Local::now);
        let file = self.activity_path(started, &self.ride.title());
        if let Err(e) = crate::disk::write(&file, self.ride.to_tcx().as_bytes()) {
            self.notify(format!("Could not write activity: {e}"));
            return;
        }
        // The same ride as a FIT file, which Strava and others read best.
        if let Err(e) = crate::disk::write(&file.with_extension("fit"), &self.ride.to_fit()) {
            self.log_line(format!("Could not write the FIT file: {e}"));
        }
        let zones = self.store.settings.hr_zones();
        let mut summary = self.ride.summary(ftp, &zones, file.display().to_string());
        summary.route_id = Some(self.routes[self.route_idx].id.clone());
        // The gear worn now: a swap mid-ride records the last one, as the
        // physics follows the live gear.
        summary.frame = Some(self.worn.frame_id());
        summary.wheels = Some(self.worn.wheels_id());
        self.ride_extras().apply(&mut summary);
        let plan_ticked = self.tick_off_plan(
            summary.workout_id.as_deref(),
            self.ride.plan_date,
            started.date_naive(),
        );
        let prev = self.last_ridden_day();
        let before = self.earned().clone();
        self.store.history.push(summary.clone());
        self.xp_cache = None;
        self.finish_xp = Some(widgets::FinishXp::new(
            &before,
            self.earned(),
            &summary,
            prev,
        ));
        let efforts_from = self.store.efforts.len();
        self.store.efforts.append(&mut self.ride_efforts);
        self.finish_hr = self.heart_rate_findings();
        self.save_now();
        self.modal = Some(Modal::Saved(Box::new(summary.clone())));
        let tracker = std::mem::take(&mut self.seg_tracker);
        let stats = self.ride_stats;
        let ride = self.reset_ride();
        // Uploads wait until the ride can no longer be resumed, so a ride
        // taken back never reaches Strava or intervals.icu half done.
        let set = &self.store.settings;
        self.finished = Some(Finished {
            ride,
            tracker,
            efforts: Vec::new(),
            simulated: false,
            route_idx: self.route_idx,
            at: Instant::now(),
            saved: Some(SavedRide {
                icu: set.icu_upload,
                strava: set.strava_upload,
                summary,
                efforts_from,
                plan_ticked,
            }),
            stats,
        });
    }

    /// What the heart rate of the ride just finished found, for a workout only.
    fn heart_rate_findings(&self) -> Option<crate::hr::Findings> {
        let w = self.ride.workout.as_ref()?;
        if self.ride.mode != ride::Mode::Workout {
            return None;
        }
        crate::hr::analyse(&crate::hr::Ride {
            samples: &self.ride.samples,
            segs: &self.ride.segs,
            ftp: self.store.settings.ftp,
            max_hr: self.store.settings.max_hr,
            is_test: matches!(w.id.as_str(), "ftp-20" | "ramp-test"),
        })
    }

    /// What the saved rides have earned, worked out again only after rides,
    /// the weekly goal or the day change.
    pub(super) fn earned(&mut self) -> &crate::earn::Progress {
        let today = Local::now().date_naive();
        if self.xp_cache.as_ref().is_some_and(|p| p.today != today) {
            self.xp_cache = None;
        }
        self.xp_cache.get_or_insert_with(|| {
            crate::earn::Progress::compute(
                &self.store.history,
                &self.store.settings.goal_history,
                today,
            )
        })
    }

    /// The settings as worn: a jersey design, frame or wheels the rider has
    /// not unlocked (a hand-edited file, or rides deleted since) stands in
    /// as Plain and today's frame and wheels, but stays saved as chosen. Taken
    /// again every frame; the ride, the preview and the wire read this.
    pub(super) fn refresh_worn(&mut self) {
        let reach = crate::catalogue::Reach::of(self.earned());
        self.worn = self.store.settings.worn_to(&reach);
    }

    /// Total XP: the rides, awards, weekly goal and challenges.
    pub(super) fn xp_total(&mut self) -> u64 {
        self.earned().total_xp
    }

    pub(super) fn xp_standing(&mut self) -> crate::xp::Standing {
        crate::xp::Standing::of(self.xp_total())
    }

    /// Start a fresh ride in place of this one, and give back the old one.
    pub(super) fn reset_ride(&mut self) -> Ride {
        let mode = self.ride.mode;
        let w = self.ride.workout.clone();
        let old = self.replace_ride(Ride::new(mode, w, None));
        self.dev.send(Cmd::Control(devices::Control::Grade(0.0)));
        self.clear_checkpoint();
        old
    }

    /// Seconds left to resume the ride just finished, if it still can be:
    /// nothing has been started or chosen since in its place.
    pub(super) fn resume_left(&self) -> Option<f32> {
        let f = self.finished.as_ref()?;
        let left = RESUME_SECS - f.at.elapsed().as_secs_f32();
        let untouched = self.ride.state == ride::State::Ready
            && self.ride.samples.is_empty()
            && self.route_idx == f.route_idx
            && self.ride.mode == f.ride.mode
            && self.ride.workout.as_ref().map(|w| &w.id) == f.ride.workout.as_ref().map(|w| &w.id);
        (left > 0.0 && untouched).then_some(left)
    }

    /// While the ride just finished can still be resumed, put it on screen
    /// in place of the fresh one, so its numbers stay up behind the card
    /// instead of reading zero. Always followed by `hide_finished`.
    pub(super) fn show_finished(&mut self) {
        if self.resume_left().is_none() {
            return;
        }
        if let Some(f) = self.finished.as_mut() {
            std::mem::swap(&mut self.ride, &mut f.ride);
            self.showing_finished = true;
        }
    }

    /// The fresh ride back in place after `show_finished`.
    pub(super) fn hide_finished(&mut self) {
        if std::mem::take(&mut self.showing_finished) {
            if let Some(f) = self.finished.as_mut() {
                std::mem::swap(&mut self.ride, &mut f.ride);
            }
        }
    }

    /// The file the ride just finished was saved to.
    pub(super) fn finished_file(&self) -> Option<&str> {
        let s = self.finished.as_ref()?.saved.as_ref()?;
        Some(s.summary.file.as_str())
    }

    /// Once the ride just finished can no longer be resumed, let it go:
    /// send it to Strava and intervals.icu if they are set to take it.
    pub(super) fn check_resume_window(&mut self) {
        if self.finished.is_some() && self.resume_left().is_none() {
            self.settle_finish();
        }
    }

    /// The ride just finished is final: send its uploads.
    pub(super) fn settle_finish(&mut self) {
        let Some(f) = self.finished.take() else {
            return;
        };
        let Some(s) = f.saved else {
            return;
        };
        // Deleted from History meanwhile: nothing to send.
        if !self.store.history.iter().any(|h| h.file == s.summary.file) {
            return;
        }
        if s.icu {
            self.icu_upload(s.summary.file.clone(), s.summary.name.clone());
        }
        if s.strava && !self.strava_pending.contains(&s.summary.file) {
            self.strava_upload(&s.summary);
        }
    }

    /// Take back a Finish pressed by mistake: the ride comes back paused
    /// where it stopped, and what saving it did is undone.
    pub(super) fn resume_ride(&mut self) {
        if self.resume_left().is_none() {
            return;
        }
        let Some(f) = self.finished.take() else {
            return;
        };
        if let Some(s) = f.saved {
            let file = Path::new(&s.summary.file);
            for p in [file.to_path_buf(), file.with_extension("fit")] {
                if let Err(e) = std::fs::remove_file(&p) {
                    self.log_line(format!("Could not remove {}: {e}", p.display()));
                }
            }
            self.store.history.retain(|h| h.file != s.summary.file);
            self.xp_cache = None;
            let from = s.efforts_from.min(self.store.efforts.len());
            self.ride_efforts = self.store.efforts.split_off(from);
            if let (Some(i), Some(wid)) = (s.plan_ticked, s.summary.workout_id.as_deref()) {
                if let Some(p) = self.store.plan.get_mut(i) {
                    if p.done && p.workout_id == wid {
                        p.done = false;
                    }
                }
            }
            if matches!(&self.modal, Some(Modal::Saved(m)) if m.file == s.summary.file) {
                self.modal = None;
            }
            self.save_now();
        } else {
            self.ride_efforts = f.efforts;
        }
        let mut ride = f.ride;
        ride.resume();
        // Keep the companion and heart rate target chosen since.
        ride.companion = self.ride.companion.take().or(ride.companion);
        ride.hr_control.target_bpm = self.ride.hr_control.target_bpm;
        self.ride = ride;
        self.seg_tracker = f.tracker;
        self.ride_simulated = f.simulated;
        self.ride_stats = f.stats;
        // Finished where it would finish by itself (a workout done, the end
        // of a point-to-point route): ride on until Finish is pressed.
        let route = &self.routes[self.route_idx];
        let workout = self.ride.mode == Mode::Workout && self.ride.workout.is_some();
        self.keep_riding = if workout {
            self.ride.workout_done()
        } else {
            !route.is_loop() && self.ride.route_pos() >= route.length
        };
        self.auto_finish = None;
        self.last_route_pos = self.ride.route_pos();
        if self.ride.samples.len() >= 10 && !(self.ride_simulated || self.demo) {
            self.checkpoint();
        }
        self.log_line(format!("Resumed “{}”", self.ride.title()));
        self.notify("Ride resumed: press Resume (or Space) to carry on");
    }

    /// A practice ride just finished: says it was not saved, with Resume
    /// while it can still be taken back.
    pub(super) fn resume_card(&mut self, ctx: &egui::Context) {
        if self.finished.as_ref().is_none_or(|f| f.saved.is_some()) {
            return;
        }
        let Some(left) = self.resume_left() else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        let mut resume = false;
        let mut close = false;
        egui::Area::new(egui::Id::unique("resume-practice"))
            .anchor(Align2::CENTER_CENTER, [0.0, -60.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(18)
                    .show(ui, |ui| {
                        ui.set_min_width(320.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Ride finished").size(22.0).strong());
                            ui.add_space(4.0);
                            ui.label("Practice rides with the simulated trainer are not saved.");
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                resume = resume_button(ui, left).clicked();
                                if ui.button("Done").clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
            });
        if resume {
            self.resume_ride();
        } else if close {
            self.settle_finish();
        }
    }

    /// Move a deleted ride's file to the Trash (Recycle Bin): only files in the
    /// activities folder that no other ride in History still uses.
    pub(super) fn trash_activity(&mut self, file: &str) {
        let path = Path::new(file);
        let ours = match (
            path.parent().and_then(|p| p.canonicalize().ok()),
            self.paths.activities.canonicalize().ok(),
        ) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        let shared = self.store.history.iter().any(|h| h.file == file);
        if !ours || shared || !path.exists() {
            return;
        }
        // The ride's .tcx, and the .fit saved next to it.
        let fit = path.with_extension("fit");
        for p in [path, fit.as_path()] {
            if p != path && !p.exists() {
                continue;
            }
            match crate::activity::move_to_trash(p) {
                Ok(()) => self.log_line(format!("Moved {} to the {TRASH}", p.display())),
                Err(e) => {
                    self.log_line(format!(
                        "Could not move {} to the {TRASH}: {e}",
                        p.display()
                    ));
                    self.notify(format!(
                        "The ride was removed, but its files could not be moved to the {TRASH}"
                    ));
                }
            }
        }
    }

    fn activity_path(&self, started: chrono::DateTime<Local>, title: &str) -> std::path::PathBuf {
        let slug: String = title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        self.paths.activities.join(format!(
            "{}_{}.tcx",
            started.format("%Y-%m-%d_%H%M%S"),
            slug
        ))
    }

    /// Tick off the calendar entry a ride came from, or today's match.
    /// Matched by date and workout (not by position) so editing the calendar
    /// mid-ride cannot tick off the wrong entry.
    fn tick_off_plan(
        &mut self,
        workout_id: Option<&str>,
        plan_date: Option<NaiveDate>,
        ride_date: NaiveDate,
    ) -> Option<usize> {
        let wid = workout_id?;
        let find = |date: NaiveDate| {
            self.store
                .plan
                .iter()
                .position(|p| p.date == date && !p.done && p.workout_id == wid)
        };
        let i = plan_date.and_then(find).or_else(|| find(ride_date))?;
        self.store.plan[i].done = true;
        Some(i)
    }

    fn checkpoint_paths(&self) -> (std::path::PathBuf, std::path::PathBuf) {
        (
            self.paths.activities.join("in-progress.tcx"),
            self.paths.activities.join("in-progress.json"),
        )
    }

    /// What this ride adds up to for the awards so far.
    fn ride_extras(&self) -> crate::earn::RideExtras {
        let route = &self.routes[self.route_idx];
        crate::earn::RideExtras {
            with_others_secs: self.ride_stats.with_others_secs,
            reactions_sent: self.ride_stats.reactions,
            workout_done: self.ride.mode == Mode::Workout && self.ride.workout_done(),
            route_done: crate::earn::route_ridden(
                route.is_loop(),
                route.length,
                self.ride.start_pos,
                self.ride.distance,
                self.ride_stats.crossed_finish,
            ),
        }
    }

    /// The day of the latest ridden ride saved, for the welcome-back bonus.
    fn last_ridden_day(&self) -> Option<chrono::NaiveDate> {
        self.store
            .history
            .iter()
            .filter(|h| h.source == ride::RideSource::Ridden)
            .map(|h| h.start.date_naive())
            .max()
    }

    /// A workout's XP so far, worked out by `xp::ride_breakdown` on the ride
    /// as it stands (the finish screen's own lines, so the two agree), with
    /// what is still to come. None outside a workout, and on a ride that
    /// earns nothing (the demo trainer).
    pub(super) fn live_xp(&self) -> Option<LiveXp> {
        if self.ride.mode != Mode::Workout || self.ride.workout.is_none() {
            return None;
        }
        if !self.ride_earns() {
            return Some(LiveXp::default());
        }
        let mut s = self.ride.xp_summary(&self.store.settings.hr_zones());
        let extras = self.ride_extras();
        extras.apply(&mut s);
        let with_others = extras.with_others_secs >= crate::xp::WITH_OTHERS_SECS;
        Some(LiveXp {
            earns: true,
            earned: crate::xp::ride_breakdown_after(&s, self.last_ridden_day()).total(),
            finish_bonus: (!extras.workout_done).then_some(crate::xp::WORKOUT_XP),
            with_others,
            others_pending: !with_others && self.group.active(),
        })
    }

    /// Save the ride so far, so a crash or power cut loses at most a minute.
    pub(super) fn checkpoint(&mut self) {
        let started = Instant::now();
        let (tcx, meta) = self.checkpoint_paths();
        let info = serde_json::json!({
            "name": self.ride.title(),
            "workout_id": self.ride.workout.as_ref().map(|w| w.id.clone()),
            "plan_date": self.ride.plan_date,
            "started": self.ride.started,
            "route_id": self.routes[self.route_idx].id,
            "simulated": self.ride_simulated || self.demo,
            "extras": self.ride_extras(),
        });
        // Written off the frame loop, each file whole or not at all; the
        // time below is only the frame loop's part.
        self.disk.write(tcx, self.ride.to_tcx().into_bytes());
        self.disk.write(meta, info.to_string().into_bytes());
        self.last_checkpoint = Instant::now();
        if let Some(b) = &mut self.bench {
            b.checkpoint_saved(started.elapsed().as_secs_f32() * 1000.0);
        }
    }

    fn clear_checkpoint(&self) {
        // After any checkpoint still being written.
        let (tcx, meta) = self.checkpoint_paths();
        self.disk.remove(tcx);
        self.disk.remove(meta);
    }

    /// Turn a ride left behind by a crash into a normal saved ride.
    pub(super) fn recover_checkpoint(&mut self) {
        let (tcx, meta) = self.checkpoint_paths();
        let Ok(xml) = std::fs::read_to_string(&tcx) else {
            return;
        };
        let info: serde_json::Value = std::fs::read_to_string(&meta)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let activity = match crate::activity::parse_tcx(&xml) {
            Ok(a) if a.samples.len() >= 10 && info["simulated"].as_bool() != Some(true) => a,
            _ => {
                self.clear_checkpoint();
                return;
            }
        };
        let started = info["started"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&Local))
            .unwrap_or_else(|| activity.samples[0].time.with_timezone(&Local));
        let name = info["name"]
            .as_str()
            .map(String::from)
            .or(activity.name)
            .unwrap_or_else(|| "Ride".into());
        let workout_id = info["workout_id"].as_str().map(String::from);
        let plan_date = info["plan_date"]
            .as_str()
            .and_then(|s| s.parse::<NaiveDate>().ok());
        let file = self.activity_path(started, &name);
        if crate::disk::rename(&tcx, &file).is_err() {
            return;
        }
        let _ = std::fs::remove_file(meta);
        let meta = ride::SummaryMeta {
            start: started,
            name: name.clone(),
            workout_id: workout_id.clone(),
        };
        let s = &self.store.settings;
        let mut summary = ride::summarize(
            &activity.samples,
            meta,
            s.ftp,
            &s.hr_zones(),
            file.display().to_string(),
        );
        let _ = crate::disk::write(
            &file.with_extension("fit"),
            &crate::fit::activity(&activity.samples, &[0], summary.np),
        );
        summary.route_id = info["route_id"].as_str().map(String::from);
        crate::earn::RideExtras::from_checkpoint(&info).apply(&mut summary);
        self.tick_off_plan(workout_id.as_deref(), plan_date, started.date_naive());
        if self.store.settings.icu_upload {
            self.icu_upload(summary.file.clone(), summary.name.clone());
        }
        if self.store.settings.strava_upload {
            self.strava_upload(&summary);
        }
        self.store.history.push(summary);
        self.store.history.sort_by_key(|h| h.start);
        self.xp_cache = None;
        self.save_now();
        self.notify(format!(
            "Recovered your unfinished ride “{name}” from {}",
            text::short_date_time(started.naive_local())
        ));
    }

    pub(super) fn import_file(&mut self, path: &Path, bytes: Option<&[u8]>) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let read;
        let bytes = match bytes {
            Some(b) => b,
            None => match std::fs::read(path) {
                Ok(b) => {
                    read = b;
                    &read[..]
                }
                Err(e) => return self.notify(format!("Cannot read {}: {e}", path.display())),
            },
        };
        let text = String::from_utf8_lossy(bytes);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("import")
            .to_string();
        // A route is called by its file's name ("Alpe_d_Huez.gpx": "Alpe d
        // Huez"), not the name inside it, often an app's placeholder.
        let title = stem.replace('_', " ");
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = if title.is_empty() {
            stem.clone()
        } else {
            title
        };
        let id = format!(
            "{}-{}",
            ext,
            stem.to_lowercase()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
        );
        let ftp = self.store.settings.ftp;
        match ext.as_str() {
            "zwo" => {
                let w = workout::parse_zwo(&text, &id);
                self.add_workout(w.map(|w| (w, 0)));
            }
            "erg" | "mrc" => {
                let w = workout::parse_erg(&text, &id, &title, ftp, ext == "mrc");
                self.add_workout(w.map(|w| (w, 0)));
            }
            "gpx" => self.add_route(route::parse_gpx(&text, &id, &title)),
            "tcx" => self.add_route(route::parse_tcx(&text, &id, &title)),
            // A FIT file is a workout, or a course (or a ride outdoors,
            // whose track is ridden as a route).
            "fit" => match crate::fit::read(bytes) {
                Ok(m) if crate::fit::file_type(&m) == Some(5) => {
                    self.add_workout(workout::parse_fit_workout(&m, &id, &title, ftp))
                }
                Ok(m) => self.add_route(route::parse_fit_course(&m, &id, &title)),
                Err(e) => self.notify(format!("Could not import {}: {e:#}", path.display())),
            },
            _ => {
                self.notify("Drop a workout (.zwo, .erg, .mrc, .fit) or a route (.gpx, .tcx, .fit)")
            }
        }
    }

    /// Keep an imported workout (and how many of its steps were left out)
    /// and show it in the Workouts tab.
    fn add_workout(&mut self, w: anyhow::Result<(workout::Workout, usize)>) {
        match w {
            Ok((w, skipped)) => {
                let (id, name) = (w.id.clone(), w.name.clone());
                self.store.custom_workouts.retain(|x| x.id != id);
                self.store.custom_workouts.push(w);
                self.selected_workout = Some(id);
                self.tab = Tab::Workouts;
                self.mark_dirty();
                self.notify(match skipped {
                    0 => format!("Imported workout “{name}”"),
                    1 => format!(
                        "Imported workout “{name}”, leaving out 1 step that doesn't end by time"
                    ),
                    n => format!(
                        "Imported workout “{name}”, leaving out {n} steps that don't end by time"
                    ),
                });
            }
            Err(e) => self.notify(format!("Could not import workout: {e:#}")),
        }
    }

    /// Keep an imported route and choose it.
    fn add_route(&mut self, g: anyhow::Result<route::GpxRoute>) {
        match g {
            Ok(g) => {
                let (id, name) = (g.id.clone(), g.name.clone());
                self.store.gpx_routes.retain(|x| x.id != id);
                self.store.gpx_routes.push(g);
                self.store.settings.route_id = id;
                self.rebuild_routes();
                self.mark_dirty();
                self.notify(format!("Imported route “{name}”"));
            }
            Err(e) => self.notify(format!("Could not import route: {e:#}")),
        }
    }
}

/// Whether a ride has reached a point-to-point road's finish: only while
/// riding towards it, never on the way back.
fn finish_reached(looped: bool, going_back: bool, pos: f64, finish: f64) -> bool {
    !looped && !going_back && pos >= finish
}

#[cfg(test)]
mod finish_tests {
    use super::finish_reached;

    #[test]
    fn the_finish_only_counts_when_riding_towards_it() {
        assert!(finish_reached(false, false, 5000.0, 5000.0));
        assert!(!finish_reached(false, true, 5000.0, 5000.0));
        assert!(!finish_reached(false, true, 0.0, 5000.0));
        assert!(!finish_reached(true, false, 5000.0, 5000.0));
    }
}
