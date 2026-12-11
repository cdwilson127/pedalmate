//! PedalMate's own heads-up display over the 3D ride view, in two layouts.
//!
//! * Free ride: the road gets the screen. Power on the left, speed on the
//!   right, and under the speed a compact list of the riders around you
//!   that opens to a full list on a click.
//! * Workout: current power, target power, cadence and the interval clock
//!   are large enough to read from the bike; the group is one line.
//!
//! Sizes and colours come from `theme::scale` and the rider palette. The
//! controls' spot for the U-turn button is marked in `ride_screen.rs`.
//! `PEDALMATE_OLD_HUD=1` brings VeloForge's HUD back (`hud.rs`).

use super::hud::{HudPlan, Line, MARGIN};
use super::*;
use crate::group::riders::Listed;
use crate::theme::scale;
use eframe::egui::StrokeKind;
use std::sync::OnceLock;

/// Panel widths, free ride and workout.
const FREE_W: f32 = 256.0;
const WORK_W: f32 = 304.0;
const PAD: f32 = 14.0;
/// The strip with the map and the profile: low, to leave the road.
const STRIP: f32 = 80.0;
/// The workout panel's rows of numbers (speed and time, distance and XP) are
/// this far apart, and the XP notes under them need this much more room.
const WORK_ROW_H: f32 = 54.0;
const WORK_EXTRA_H: f32 = WORK_ROW_H + 40.0;
/// On a short window the distance and XP share one line of this height, so
/// the riders list keeps its rows.
const WORK_TIGHT_H: f32 = 28.0;
/// A row of the riders list.
const ROW_H: f32 = 24.0;
/// The Hide / Show button on a row of the unfolded list, and the Names
/// button in the header: wide enough to hit while riding.
const HIDE_W: f32 = 52.0;
const NAMES_W: f32 = 72.0;
/// Rows shown folded: you and this many others (free ride, workout).
const FOLDED_FREE: usize = 4;
const FOLDED_WORKOUT: usize = 2;
/// The list's header: "RIDERS · 14" and the fold control.
const HEAD_H: f32 = 30.0;
/// The least room a row's name keeps when its club chip is drawn.
const NAME_MIN_W: f32 = 20.0;
/// A name keeps at least this much room (about five letters): the words
/// "virtual" and "oncoming" shrink to "V" and "O" before it gets less.
const NAME_KEEP_W: f32 = 48.0;

/// What a pill takes beyond its text: 4 before it, 4 each side of the
/// outline's room, and 10 after.
const PILL_W_EXTRA: f32 = 14.0;

/// Whether the pills' words in full (`pills_w` wide in all) leave the name
/// its room (`room` is what the pills and the name share).
fn pills_fit(room: f32, pills_w: f32) -> bool {
    room - pills_w >= NAME_KEEP_W
}

/// A club chip's room besides its text: the dot and the padding.
const CHIP_PAD: f32 = 9.0;
/// Room kept for the fold control ("Fewer ▴") at the header's right.
const FOLD_W: f32 = 56.0;

/// Which layout is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    Free,
    Workout,
}

/// What the plan adds for this HUD: the layout and the riders list.
pub(super) struct Extra {
    layout: Layout,
    /// A workout panel on a window too short for the distance and XP rows.
    tight: bool,
    pub(super) list: Option<ListPlan>,
}

/// Where the riders list is and how much of it shows.
pub(super) struct ListPlan {
    /// The header: click it to fold or unfold the list.
    pub(super) header: Rect,
    /// The rows' space.
    pub(super) rows: Rect,
    expanded: bool,
    /// Rows that fit at once.
    fits: usize,
    /// Rows altogether when unfolded.
    total: usize,
}

/// Whether to paint VeloForge's HUD instead (`PEDALMATE_OLD_HUD`).
pub(super) fn old_hud() -> bool {
    static OLD: OnceLock<bool> = OnceLock::new();
    *OLD.get_or_init(|| std::env::var_os("PEDALMATE_OLD_HUD").is_some())
}

/// One line of the riders list.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// The rider's id in the room; none for you.
    id: Option<u32>,
    /// Hidden from the road (dimmed in the list).
    hidden: bool,
    name: String,
    /// A virtual rider.
    virt: bool,
    /// Riding the other way from you.
    oncoming: bool,
    /// Metres ahead of you (negative: behind); none for you.
    gap: Option<f64>,
    power: Option<f32>,
    colour: Color32,
    /// Their club, if it is one this app knows: its short name and jersey
    /// colour, for a small chip.
    club: Option<(&'static str, Color32)>,
    /// What they just said (their reaction's label), for a few seconds.
    reaction: Option<&'static str>,
    /// Riding a workout.
    workout: bool,
}

impl Row {
    fn you(&self) -> bool {
        self.gap.is_none()
    }
}

/// The chip for a rider's club id: its short name and jersey colour. None
/// for no club and for one this app does not know.
fn club_chip(id: u16) -> Option<(&'static str, Color32)> {
    let c = relay_wire::club_of(id)?;
    let [r, g, b] = c.jersey;
    Some((c.short, Color32::from_rgb(r, g, b)))
}

/// Everyone, you included, front of the bunch first (the front is the way
/// you ride: `back` is true after a U-turn). A rider coming the other way
/// has their metres ahead of you counted the same way, so they read as
/// nearing (+) and then passing (−).
fn rows_of(me: f64, back: bool, you: Row, others: Vec<Listed>) -> Vec<Row> {
    let way = if back { -1.0 } else { 1.0 };
    let mut rows: Vec<(f64, Row)> = others
        .into_iter()
        .map(|o| {
            (
                way * o.d,
                Row {
                    id: Some(o.id),
                    hidden: o.hidden,
                    colour: o.jersey.map_or(theme::rider_colour(o.id), |[r, g, b]| {
                        Color32::from_rgb(r, g, b)
                    }),
                    name: o.name,
                    virt: o.virt,
                    oncoming: o.back != back,
                    gap: Some(way * (o.d - me)),
                    power: Some(o.power),
                    club: club_chip(o.club),
                    reaction: o.reaction,
                    workout: o.workout,
                },
            )
        })
        .collect();
    rows.push((way * me, you));
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    rows.into_iter().map(|r| r.1).collect()
}

/// The folded list: you and the `others` nearest, in the same order.
fn folded(rows: &[Row], others: usize) -> Vec<Row> {
    let mut near: Vec<usize> = (0..rows.len()).filter(|&i| !rows[i].you()).collect();
    near.sort_by(|&a, &b| {
        let (ga, gb) = (rows[a].gap.unwrap_or(0.0), rows[b].gap.unwrap_or(0.0));
        ga.abs().total_cmp(&gb.abs())
    });
    near.truncate(others);
    (0..rows.len())
        .filter(|&i| rows[i].you() || near.contains(&i))
        .map(|i| rows[i].clone())
        .collect()
}

/// "+4 m", "−12 m", "+1.3 km".
fn fmt_gap(m: f64) -> String {
    let sign = if m < 0.0 { '−' } else { '+' };
    let a = m.abs();
    if a < 0.5 {
        "0 m".to_string()
    } else if a < 999.5 {
        format!("{sign}{a:.0} m")
    } else {
        format!("{sign}{:.1} km", a / 1000.0)
    }
}

/// Text on one line that ends in "…" where it would pass `max_w`.
fn fit_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(8.0));
    let g = painter.layout_job(job);
    let at = pos - Vec2::new(0.0, g.size().y / 2.0);
    let r = Rect::from_min_size(at, g.size());
    painter.galley(at, g, color);
    r
}

/// The header's Names button: left of the fold control.
fn names_rect(list: &ListPlan) -> Rect {
    let h = list.header;
    Rect::from_center_size(
        Pos2::new(h.right() - 8.0 - FOLD_W - NAMES_W / 2.0, h.center().y),
        Vec2::new(NAMES_W, HEAD_H - 6.0),
    )
}

/// The Hide / Show button of the `i`th row shown.
fn hide_rect(list: &ListPlan, i: usize) -> Rect {
    let cy = list.rows.top() + (i as f32 + 0.5) * ROW_H;
    Rect::from_center_size(
        Pos2::new(list.header.right() - 8.0 - HIDE_W / 2.0, cy),
        Vec2::new(HIDE_W, ROW_H - 3.0),
    )
}

/// A small pill button with a word in it; lit when the pointer is over it.
fn pill(painter: &egui::Painter, r: Rect, text: &str, colour: Color32, dim: bool) {
    let over = painter
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| r.contains(p));
    let fill = Color32::from_white_alpha(if over { 46 } else { 22 });
    painter.rect_filled(r, CornerRadius::same(7), fill);
    painter.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        theme::semibold(scale::LABEL),
        if dim {
            colour.gamma_multiply(0.6)
        } else {
            colour
        },
    );
}

fn open_id() -> egui::Id {
    egui::Id::unique("pedalmate-riders-open")
}

fn scroll_id() -> egui::Id {
    egui::Id::unique("pedalmate-riders-scroll")
}

impl App {
    fn fork_layout(&self) -> Layout {
        if self.ride.mode == Mode::Workout && self.ride.workout.is_some() {
            Layout::Workout
        } else {
            Layout::Free
        }
    }

    /// Everyone around you, front first (empty when you ride alone and
    /// group riding is off: with it on, the list stays, so the connection's
    /// state has somewhere to be said).
    fn fork_rows(&self) -> Vec<Row> {
        let others = self.others.listing();
        if others.is_empty() && self.group_status_text().is_none() {
            return Vec::new();
        }
        let worn = crate::group::me::kit_from(&self.worn);
        let [r, g, b] = worn.jersey;
        let you = Row {
            id: None,
            hidden: false,
            name: "You".into(),
            virt: false,
            oncoming: false,
            gap: None,
            power: self.metrics.power3s(),
            colour: Color32::from_rgb(r, g, b),
            club: club_chip(worn.club),
            reaction: None,
            workout: self.group.active() && self.ride.on_workout(),
        };
        rows_of(self.ride.route_pos(), self.ride.going_back, you, others)
    }

    fn fork_open(&self) -> bool {
        self.egui_ctx
            .data(|d| d.get_temp::<bool>(open_id()))
            .unwrap_or(false)
    }

    /// The plan: where each panel goes.
    pub(super) fn fork_plan(&self, view: Rect, controls: Vec2) -> HudPlan {
        let layout = self.fork_layout();
        let side = match layout {
            Layout::Free => FREE_W,
            Layout::Workout => WORK_W,
        };
        let top = view.top() + MARGIN;
        let controls =
            Rect::from_min_size(Pos2::new(view.center().x - controls.x / 2.0, top), controls);
        let strip_top = view.bottom() - MARGIN - STRIP;
        // On a short window the side panels give way to the strip.
        let room = (strip_top - 10.0 - top).max(120.0);

        let mut left_h: f32 = match layout {
            Layout::Free => 196.0,
            Layout::Workout => 334.0,
        };
        if layout == Layout::Free && self.hud_target().is_some() {
            left_h += 40.0;
        }
        let rows = self.fork_rows();
        let status = self.status_plan(view.right() - MARGIN, top);
        let below = Self::status_room(&status);
        let room_right = room - below;
        // The workout panel's distance and XP rows go to one line when the
        // list could not keep its folded rows beside them.
        let list_h = if rows.is_empty() {
            0.0
        } else {
            HEAD_H + (FOLDED_WORKOUT + 1).min(rows.len()) as f32 * ROW_H + 10.0
        };
        let tight = layout == Layout::Workout && 212.0 + WORK_EXTRA_H + list_h > room_right;
        let mut right_h = match layout {
            Layout::Free => 158.0,
            Layout::Workout if tight => 212.0 + WORK_TIGHT_H,
            Layout::Workout => 212.0 + WORK_EXTRA_H,
        };
        if layout == Layout::Free && self.companion_status().is_some() {
            right_h += 50.0;
        }

        // The readouts sit at the top right, the panel under them.
        let right_top = top + below;
        let mut list = None;
        if !rows.is_empty() {
            let expanded = self.fork_open();
            let folded_n = match layout {
                Layout::Free => FOLDED_FREE + 1,
                Layout::Workout => FOLDED_WORKOUT + 1,
            }
            .min(rows.len());
            let head_top = right_top + right_h;
            let left_over = ((room_right - right_h - HEAD_H - 10.0) / ROW_H)
                .floor()
                .max(2.0) as usize;
            // When the list is longer than the room, its last line says
            // there is more, and the wheel scrolls it.
            let (shown, fits) = if expanded {
                let n = if rows.len() <= left_over {
                    rows.len()
                } else {
                    left_over - 1
                };
                (n, n)
            } else {
                (folded_n.min(left_over), folded_n)
            };
            let header = Rect::from_min_size(
                Pos2::new(view.right() - MARGIN - side + 6.0, head_top),
                Vec2::new(side - 12.0, HEAD_H),
            );
            let footer = usize::from(expanded && rows.len() > shown);
            let rows_rect = Rect::from_min_size(
                Pos2::new(header.left(), header.bottom()),
                Vec2::new(header.width(), (shown + footer) as f32 * ROW_H),
            );
            right_h += HEAD_H + (shown + footer) as f32 * ROW_H + 10.0;
            list = Some(ListPlan {
                header,
                rows: rows_rect,
                expanded,
                fits: fits.min(shown),
                total: rows.len(),
            });
        }

        let left = Rect::from_min_size(
            Pos2::new(view.left() + MARGIN, top),
            Vec2::new(side, left_h.min(room)),
        );
        let right = Rect::from_min_size(
            Pos2::new(view.right() - MARGIN - side, right_top),
            Vec2::new(side, right_h.min(room_right)),
        );
        let map = Rect::from_min_size(
            Pos2::new(view.left() + MARGIN, strip_top),
            Vec2::new(STRIP * 1.25, STRIP),
        );
        let profile = Rect::from_min_max(
            Pos2::new(map.right() + 10.0, strip_top),
            Pos2::new(view.right() - MARGIN, strip_top + STRIP),
        );
        let banner = self.banner_rect_for(&self.fork_banner_lines(layout), view, controls, side);
        HudPlan {
            controls,
            left,
            right,
            map,
            profile,
            banner,
            warning: self
                .trainer_message()
                .map(|_| Self::banner_rect(view, true)),
            middle: (view.width() - 2.0 * (side + MARGIN + 6.0)).max(300.0),
            fork: Some(Extra {
                layout,
                tight,
                list,
            }),
            status,
        }
    }

    /// The notices in the middle. A workout's steps are in the side panels,
    /// so only its start hint, its ending and segment news show here.
    fn fork_banner_lines(&self, layout: Layout) -> Vec<Line> {
        if layout == Layout::Free {
            return self.banner_lines();
        }
        let mut lines = Vec::new();
        if self.ride.workout_done() {
            lines = self.banner_lines();
        } else if self.ride.state == ride::State::Ready {
            let text = self.start_hint("Press Start (or Space) when you're ready");
            lines.push((text, 14.0, theme::WARN, false));
            lines.extend(self.segment_lines());
        } else {
            lines.extend(self.segment_lines());
        }
        lines
    }

    /// Click the list's header to fold or unfold it; scroll the unfolded
    /// list with the wheel. Nothing here needs a right-click.
    pub(super) fn fork_hud_input(&mut self, ui: &mut egui::Ui, plan: &HudPlan) {
        let Some(extra) = plan.fork.as_ref() else {
            return;
        };
        let Some(list) = extra.list.as_ref() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        let resp = ui
            .interact(
                list.header,
                ui.scope_id().with("pedalmate-riders-toggle"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if list.expanded {
                "Show fewer riders"
            } else {
                "Show everyone around you"
            });
        if resp.clicked() {
            ctx.data_mut(|d| d.insert_temp(open_id(), !list.expanded));
        }
        // The buttons sit over the header and the rows, so they come after.
        let names = ui
            .interact(
                names_rect(list),
                ui.scope_id().with("pedalmate-riders-names"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if self.store.settings.show_names {
                "Turn off the names over riders"
            } else {
                "Show each rider's name over them"
            });
        if names.clicked() {
            self.store.settings.show_names = !self.store.settings.show_names;
            self.mark_dirty();
        }
        if list.expanded {
            let rows = self.fork_rows();
            for (i, row) in self
                .shown_rows(list, &rows, extra.layout)
                .iter()
                .enumerate()
            {
                let Some(id) = row.id else { continue };
                let r = hide_rect(list, i);
                let tip = if row.hidden {
                    format!("Show {} on the road again", row.name)
                } else {
                    format!("Hide {} from the road", row.name)
                };
                let resp = ui
                    .interact(
                        r,
                        ui.scope_id().with(("pedalmate-riders-hide", id)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip);
                if resp.clicked() {
                    if row.hidden {
                        self.others.show(id);
                    } else {
                        self.others.hide(id);
                    }
                }
            }
        }
        if list.expanded && list.total > list.fits {
            let over = ui.rect_contains_pointer(list.rows.union(list.header));
            let wheel = if over {
                ctx.input(|i| i.smooth_scroll_delta.y)
            } else {
                0.0
            };
            let max = (list.total - list.fits) as f32;
            let now = ctx.data(|d| d.get_temp::<f32>(scroll_id())).unwrap_or(0.0);
            let next = (now - wheel / ROW_H).clamp(0.0, max);
            if next != now {
                ctx.data_mut(|d| d.insert_temp(scroll_id(), next));
            }
        }
    }

    /// Paint the HUD.
    pub(super) fn fork_hud(
        &self,
        painter: &egui::Painter,
        view: Rect,
        plan: &HudPlan,
        frosted: bool,
    ) {
        let Some(extra) = &plan.fork else { return };
        for (r, radius) in plan.glass() {
            theme::hud_glass(painter, r, radius, frosted);
        }
        let rows = self.fork_rows();
        match extra.layout {
            Layout::Free => {
                self.fork_power(&painter.with_clip_rect(plan.left), plan.left);
                self.fork_speed(&painter.with_clip_rect(plan.right), plan.right);
            }
            Layout::Workout => {
                self.fork_workout_effort(&painter.with_clip_rect(plan.left), plan.left);
                self.fork_workout_interval(
                    &painter.with_clip_rect(plan.right),
                    plan.right,
                    extra.tight,
                );
            }
        }
        if let Some(list) = &extra.list {
            self.fork_list(painter, plan.right, list, &rows, extra.layout);
        }
        self.hud_map(painter, plan.map);
        self.hud_profile(painter, plan.profile);
        self.paint_react_sent(painter, plan.profile);
        if let Some(b) = plan.banner {
            Self::paint_banner(painter, b, self.fork_banner_lines(extra.layout));
        }
        self.paint_status(painter, &plan.status);
        self.paint_overlays(painter, view, plan);
    }

    /// A thin rule across a panel.
    fn fork_rule(painter: &egui::Painter, x0: f32, x1: f32, y: f32) {
        painter.line_segment(
            [Pos2::new(x0, y), Pos2::new(x1, y)],
            Stroke::new(1.0, Color32::from_white_alpha(28)),
        );
    }

    /// A caption over a number.
    fn fork_caption(painter: &egui::Painter, pos: Pos2, align: Align2, text: &str) {
        painter.text(
            pos,
            align,
            text,
            theme::medium(scale::LABEL),
            theme::HUD_DIM,
        );
    }

    /// The six power zones with yours lit.
    fn fork_zone_bar(painter: &egui::Painter, x0: f32, x1: f32, y: f32, zone: Option<usize>) {
        let seg_w = (x1 - x0 - 5.0 * 3.0) / 6.0;
        for z in 0..6 {
            let c = charts::zone_color([0.5, 0.65, 0.85, 1.0, 1.15, 1.4][z]);
            let on = zone == Some(z);
            let bar = Rect::from_min_size(
                Pos2::new(
                    x0 + z as f32 * (seg_w + 3.0),
                    y + if on { 0.0 } else { 1.5 },
                ),
                Vec2::new(seg_w, if on { 7.0 } else { 4.0 }),
            );
            painter.rect_filled(
                bar,
                CornerRadius::same(3),
                if on { c } else { c.gamma_multiply(0.4) },
            );
        }
    }

    /// Free ride, left: power, then cadence and heart rate.
    fn fork_power(&self, painter: &egui::Painter, r: Rect) {
        let s = &self.store.settings;
        let ftp = s.ftp.max(1.0);
        let power = self.metrics.power3s();
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let y0 = r.top() + 12.0;
        Self::fork_caption(painter, Pos2::new(x0, y0), Align2::LEFT_TOP, "POWER · 3 S");
        let frac = power.map(|p| p / ftp);
        if let Some(f) = frac {
            theme::pill(
                painter,
                Pos2::new(x1, y0 - 3.0),
                Align2::RIGHT_TOP,
                charts::zone_name(f),
                theme::mix(charts::zone_color(f), Color32::WHITE, 0.3),
            );
        }
        let big = theme::value(
            painter,
            Pos2::new(x0 - 2.0, y0 + 84.0),
            &power.map(|p| format!("{p:.0}")).unwrap_or("—".into()),
            "W",
            scale::DISPLAY,
            theme::measure::POWER,
        );
        if let Some(p) = power {
            painter.text(
                Pos2::new(x1, big.bottom() - 6.0),
                Align2::RIGHT_BOTTOM,
                format!("{:.1} W/kg", p / s.rider_kg.max(1.0)),
                theme::semibold(scale::BODY),
                theme::TEXT,
            );
        }
        Self::fork_zone_bar(painter, x0, x1, y0 + 94.0, frac.map(charts::power_zone));
        let mut y = y0 + 116.0;
        if let Some(t) = self.hud_target() {
            Self::fork_rule(painter, x0, x1, y);
            Self::fork_caption(
                painter,
                Pos2::new(x0, y + 20.0),
                Align2::LEFT_CENTER,
                "TARGET",
            );
            let tr = painter.text(
                Pos2::new(x1, y + 20.0),
                Align2::RIGHT_CENTER,
                format!("{t:.0} W"),
                theme::semibold(scale::VALUE),
                charts::zone_color(t / ftp),
            );
            if let Some(p) = power.filter(|_| self.ride.state == ride::State::Running) {
                let d = p - t;
                let close = d.abs() <= (t * 0.05).max(8.0);
                painter.text(
                    Pos2::new(tr.left() - 8.0, y + 20.0),
                    Align2::RIGHT_CENTER,
                    format!("{d:+.0}"),
                    theme::medium(scale::BODY),
                    if close { theme::GOOD } else { theme::WARN },
                );
            }
            y += 40.0;
        }
        Self::fork_rule(painter, x0, x1, y);
        let half = (x1 - x0) / 2.0;
        self.fork_cadence_hr(painter, x0, y + 10.0, half, scale::VALUE);
    }

    /// Cadence (with its target) and heart rate, side by side.
    fn fork_cadence_hr(&self, painter: &egui::Painter, x0: f32, y: f32, half: f32, size: f32) {
        let s = &self.store.settings;
        Self::fork_caption(painter, Pos2::new(x0, y), Align2::LEFT_TOP, "CADENCE");
        let cadence = fresh(&self.metrics.cadence).filter(|_| self.has_cadence());
        if let Some(t) = self.ride.target_cadence() {
            painter.text(
                Pos2::new(x0 + half - 6.0, y),
                Align2::RIGHT_TOP,
                format!("→ {t:.0}"),
                theme::semibold(scale::LABEL),
                charts::cadence_colour(cadence, t),
            );
        }
        let bottom = y + 18.0 + size * 1.2;
        theme::value(
            painter,
            Pos2::new(x0 - 1.0, bottom),
            &cadence.map(|c| format!("{c:.0}")).unwrap_or("—".into()),
            "rpm",
            size,
            theme::measure::CADENCE,
        );
        let hx = x0 + half + 6.0;
        let hr = fresh(&self.metrics.hr);
        Self::fork_caption(painter, Pos2::new(hx, y), Align2::LEFT_TOP, "HEART RATE");
        if let Some(h) = hr {
            painter.text(
                Pos2::new(hx + half - 6.0, y),
                Align2::RIGHT_TOP,
                format!("Z{}", s.hr_zones().zone(h) + 1),
                theme::semibold(scale::LABEL),
                theme::HUD_DIM,
            );
        }
        theme::value(
            painter,
            Pos2::new(hx - 1.0, bottom),
            &hr.map(|h| format!("{h:.0}")).unwrap_or("—".into()),
            "bpm",
            size,
            theme::measure::HEART,
        );
    }

    /// Free ride, right: speed, distance, time, and what the ride is
    /// racing or pacing against.
    fn fork_speed(&self, painter: &egui::Painter, r: Rect) {
        let units = self.store.settings.units;
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let y0 = r.top() + 12.0;
        let route = &self.routes[self.route_idx];
        let grade = if self.ride.mode == Mode::Slope {
            self.ride.manual_grade as f64
        } else {
            self.ride.road_grade(route)
        };
        Self::fork_caption(
            painter,
            Pos2::new(x0, y0),
            Align2::LEFT_TOP,
            if self.ride.speed_from_trainer {
                "SPEED · TRAINER"
            } else {
                "SPEED"
            },
        );
        theme::pill(
            painter,
            Pos2::new(x1, y0 - 3.0),
            Align2::RIGHT_TOP,
            &format!("{grade:+.1}%"),
            theme::mix(charts::grade_color(grade as f32), Color32::WHITE, 0.3),
        );
        theme::value(
            painter,
            Pos2::new(x0 - 2.0, y0 + 66.0),
            &format!("{:.1}", units.speed(self.ride.speed * 3.6)),
            units.speed_unit(),
            scale::BIG,
            theme::measure::SPEED,
        );
        let mut y = y0 + 78.0;
        Self::fork_rule(painter, x0, x1, y);
        y += 8.0;
        let half = (x1 - x0) / 2.0;
        let cell = |col: usize, y: f32, label: &str, text: String, unit: &str, c: Color32| {
            let x = x0 + col as f32 * (half + 4.0);
            Self::fork_caption(painter, Pos2::new(x, y), Align2::LEFT_TOP, label);
            theme::value(
                painter,
                Pos2::new(x - 1.0, y + 18.0 + scale::VALUE * 1.2),
                &text,
                unit,
                scale::VALUE,
                c,
            );
        };
        cell(
            0,
            y,
            "DISTANCE",
            format!("{:.2}", units.distance(self.ride.distance)),
            units.distance_unit(),
            theme::measure::DISTANCE,
        );
        cell(
            1,
            y,
            "TIME",
            crate::workout::fmt_clock(self.ride.elapsed),
            "",
            theme::measure::TIME,
        );
        y += 62.0;
        if let Some((title, text, unit, col)) = self.companion_status() {
            Self::fork_rule(painter, x0, x1, y - 4.0);
            Self::fork_caption(painter, Pos2::new(x0, y + 4.0), Align2::LEFT_TOP, &title);
            theme::value(
                painter,
                Pos2::new(x0 - 1.0, y + 22.0 + scale::VALUE * 1.2),
                &text,
                &unit,
                scale::VALUE,
                col,
            );
        }
    }

    /// Workout, left: current power, target power, cadence.
    fn fork_workout_effort(&self, painter: &egui::Painter, r: Rect) {
        let ftp = self.store.settings.ftp.max(1.0);
        let power = self.metrics.power3s();
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let y0 = r.top() + 12.0;
        Self::fork_caption(painter, Pos2::new(x0, y0), Align2::LEFT_TOP, "POWER · 3 S");
        let frac = power.map(|p| p / ftp);
        if let Some(f) = frac {
            theme::pill(
                painter,
                Pos2::new(x1, y0 - 3.0),
                Align2::RIGHT_TOP,
                charts::zone_name(f),
                theme::mix(charts::zone_color(f), Color32::WHITE, 0.3),
            );
        }
        theme::value(
            painter,
            Pos2::new(x0 - 3.0, y0 + 112.0),
            &power.map(|p| format!("{p:.0}")).unwrap_or("—".into()),
            "W",
            scale::HERO,
            theme::measure::POWER,
        );
        Self::fork_zone_bar(painter, x0, x1, y0 + 120.0, frac.map(charts::power_zone));
        let mut y = y0 + 140.0;
        Self::fork_rule(painter, x0, x1, y);
        y += 10.0;
        Self::fork_caption(painter, Pos2::new(x0, y), Align2::LEFT_TOP, "TARGET");
        match self.hud_target() {
            Some(t) => {
                let tc = charts::zone_color(t / ftp);
                theme::value(
                    painter,
                    Pos2::new(x0 - 2.0, y + 18.0 + scale::BIG * 1.2),
                    &format!("{t:.0}"),
                    "W",
                    scale::BIG,
                    tc,
                );
                if let Some(p) = power.filter(|_| self.ride.state == ride::State::Running) {
                    let d = p - t;
                    let close = d.abs() <= (t * 0.05).max(8.0);
                    theme::pill(
                        painter,
                        Pos2::new(x1, y + 24.0),
                        Align2::RIGHT_TOP,
                        &format!("{d:+.0} W"),
                        if close { theme::GOOD } else { theme::WARN },
                    );
                }
            }
            None => {
                painter.text(
                    Pos2::new(x0, y + 18.0 + scale::BIG * 0.6),
                    Align2::LEFT_CENTER,
                    "Free ride",
                    theme::semibold(scale::VALUE),
                    theme::TEXT,
                );
            }
        }
        y += 18.0 + scale::BIG * 1.2 + 10.0;
        Self::fork_rule(painter, x0, x1, y);
        // Cadence at the large size beside a smaller heart rate.
        let half = (x1 - x0) * 0.6;
        self.fork_cadence_hr_workout(painter, x0, y + 10.0, half, x1);
    }

    /// Workout cadence large (with its target), heart rate at the side.
    fn fork_cadence_hr_workout(&self, painter: &egui::Painter, x0: f32, y: f32, w: f32, x1: f32) {
        Self::fork_caption(painter, Pos2::new(x0, y), Align2::LEFT_TOP, "CADENCE");
        let cadence = fresh(&self.metrics.cadence).filter(|_| self.has_cadence());
        if let Some(t) = self.ride.target_cadence() {
            painter.text(
                Pos2::new(x0 + w - 8.0, y),
                Align2::RIGHT_TOP,
                format!("→ {t:.0}"),
                theme::semibold(scale::BODY),
                charts::cadence_colour(cadence, t),
            );
        }
        theme::value(
            painter,
            Pos2::new(x0 - 2.0, y + 18.0 + scale::BIG * 1.2),
            &cadence.map(|c| format!("{c:.0}")).unwrap_or("—".into()),
            "rpm",
            scale::BIG,
            theme::measure::CADENCE,
        );
        let hr = fresh(&self.metrics.hr);
        let hx = x0 + w + 6.0;
        Self::fork_caption(painter, Pos2::new(hx, y), Align2::LEFT_TOP, "HR");
        theme::value(
            painter,
            Pos2::new(hx - 1.0, y + 18.0 + scale::BIG * 1.2),
            &hr.map(|h| format!("{h:.0}")).unwrap_or("—".into()),
            "",
            scale::VALUE,
            theme::measure::HEART,
        );
        let _ = x1;
    }

    /// Workout, right: the interval clock and what comes next.
    fn fork_workout_interval(&self, painter: &egui::Painter, r: Rect, tight: bool) {
        let s = &self.store.settings;
        let (x0, x1) = (r.left() + PAD, r.right() - PAD);
        let y0 = r.top() + 12.0;
        let (Some(w), true) = (&self.ride.workout, !self.ride.segs.is_empty()) else {
            return;
        };
        let t = self.ride.workout_time() as f32;
        let idx = workout::segment_index(&self.ride.segs, t);
        let done = self.ride.workout_done();
        let label = match (idx, done) {
            (_, true) => "DONE".to_string(),
            (Some(i), _) => format!("INTERVAL {} OF {}", i + 1, self.ride.segs.len()),
            _ => "INTERVAL".to_string(),
        };
        Self::fork_caption(painter, Pos2::new(x0, y0), Align2::LEFT_TOP, &label);
        let name_w = (x1 - x0) * 0.5;
        fit_text(
            painter,
            Pos2::new(x1 - name_w, y0 + 7.0),
            &w.name,
            theme::medium(scale::LABEL),
            theme::HUD_DIM,
            name_w,
        );
        if let (Some(i), false) = (idx, done) {
            let seg = self.ride.segs[i];
            let left = seg.end() - t;
            theme::value(
                painter,
                Pos2::new(x0 - 2.0, y0 + 88.0),
                &format!("{}:{:02}", left.ceil() as u32 / 60, left.ceil() as u32 % 60),
                "left",
                scale::DISPLAY,
                Color32::WHITE,
            );
            // The interval's progress.
            let bar = Rect::from_min_size(Pos2::new(x0, y0 + 98.0), Vec2::new(x1 - x0, 6.0));
            painter.rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(36));
            let f = ((t - seg.start) / seg.secs.max(1e-3)).clamp(0.0, 1.0);
            painter.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(bar.width() * f, bar.height())),
                CornerRadius::same(3),
                theme::ACCENT,
            );
            let next = match self.ride.segs.get(i + 1) {
                Some(n) if n.free => format!("Next: {} free ride", crate::text::duration(n.secs)),
                Some(n) => format!(
                    "Next: {} at {:.0} W",
                    crate::text::duration(n.secs),
                    n.from * self.ride.intensity * s.ftp
                ),
                None => "Last interval".to_string(),
            };
            fit_text(
                painter,
                Pos2::new(x0, y0 + 120.0),
                &next,
                theme::regular(scale::BODY),
                theme::HUD_DIM,
                x1 - x0,
            );
        } else {
            painter.text(
                Pos2::new(x0, y0 + 60.0),
                Align2::LEFT_CENTER,
                "Workout complete",
                theme::semibold(scale::VALUE),
                theme::GOOD,
            );
        }
        Self::fork_rule(painter, x0, x1, y0 + 138.0);
        let units = s.units;
        let half = (x1 - x0) / 2.0;
        let cell = |col: usize, row: usize, label: &str, text: String, unit: &str, c: Color32| {
            let y = y0 + 146.0 + row as f32 * WORK_ROW_H;
            let x = x0 + col as f32 * (half + 4.0);
            Self::fork_caption(painter, Pos2::new(x, y), Align2::LEFT_TOP, label);
            theme::value(
                painter,
                Pos2::new(x - 1.0, y + 18.0 + scale::VALUE * 1.2),
                &text,
                unit,
                scale::VALUE,
                c,
            );
        };
        cell(
            0,
            0,
            "SPEED",
            format!("{:.1}", units.speed(self.ride.speed * 3.6)),
            units.speed_unit(),
            theme::measure::SPEED,
        );
        cell(
            1,
            0,
            "TIME",
            crate::workout::fmt_clock(self.ride.elapsed),
            "",
            theme::measure::TIME,
        );
        if tight {
            // One line: the distance, and the XP so far.
            let y = y0 + 146.0 + WORK_ROW_H + 4.0;
            let xp = self.live_xp().filter(|x| x.earns);
            fit_text(
                painter,
                Pos2::new(x0, y + 9.0),
                &format!(
                    "{:.2} {}",
                    units.distance(self.ride.distance),
                    units.distance_unit()
                ),
                theme::medium(scale::BODY),
                theme::measure::DISTANCE,
                half - 4.0,
            );
            fit_text(
                painter,
                Pos2::new(x0 + half + 4.0, y + 9.0),
                &format!(
                    "Ride XP so far {}",
                    xp.map_or("—".to_string(), |x| crate::xp::fmt_xp(x.earned))
                ),
                theme::medium(scale::BODY),
                theme::ACCENT,
                half - 4.0,
            );
            return;
        }
        cell(
            0,
            1,
            "DISTANCE",
            format!("{:.2}", units.distance(self.ride.distance)),
            units.distance_unit(),
            theme::measure::DISTANCE,
        );
        let xp = self.live_xp();
        cell(
            1,
            1,
            "RIDE XP SO FAR",
            xp.as_ref()
                .filter(|x| x.earns)
                .map_or("—".to_string(), |x| crate::xp::fmt_xp(x.earned)),
            "",
            theme::ACCENT,
        );
        // What is still to come, in small print under the numbers.
        for (i, note) in xp.iter().flat_map(LiveXp::notes).enumerate() {
            fit_text(
                painter,
                Pos2::new(x0, y0 + 146.0 + 2.0 * WORK_ROW_H + 2.0 + i as f32 * 16.0),
                &note,
                theme::regular(scale::LABEL),
                theme::HUD_DIM,
                x1 - x0,
            );
        }
    }

    /// The rows on show: the nearest few when folded, or the scrolled window
    /// of everyone.
    fn shown_rows(&self, list: &ListPlan, rows: &[Row], layout: Layout) -> Vec<Row> {
        if list.expanded {
            let max = list.total.saturating_sub(list.fits) as f32;
            let at = self
                .egui_ctx
                .data(|d| d.get_temp::<f32>(scroll_id()))
                .unwrap_or(0.0)
                .clamp(0.0, max) as usize;
            rows.iter().skip(at).take(list.fits).cloned().collect()
        } else {
            let others = match layout {
                Layout::Free => FOLDED_FREE,
                Layout::Workout => FOLDED_WORKOUT,
            };
            // Short of room, fewer others, never your own row.
            folded(rows, others.min(list.fits.saturating_sub(1)))
                .into_iter()
                .take(list.fits.max(1))
                .collect()
        }
    }

    /// The riders list under the speed: folded to the nearest few, or all.
    fn fork_list(
        &self,
        painter: &egui::Painter,
        panel: Rect,
        list: &ListPlan,
        rows: &[Row],
        layout: Layout,
    ) {
        let painter = painter.with_clip_rect(panel);
        let (x0, x1) = (list.header.left() + 8.0, list.header.right() - 8.0);
        let mid = list.header.center().y;
        Self::fork_rule(&painter, x0, x1, list.header.top());
        let hover = painter.ctx().pointer_hover_pos();
        if hover.is_some_and(|p| list.header.contains(p)) {
            painter.rect_filled(
                list.header.shrink2(Vec2::new(2.0, 3.0)),
                CornerRadius::same(6),
                Color32::from_white_alpha(18),
            );
        }
        // Group riding on: what the connection is doing, in words. A count
        // of riders is only ever said by a live connection.
        let title = match (self.group_status_text(), layout) {
            (Some(status), _) => status,
            (None, Layout::Free) => format!("RIDERS · {}", rows.len()),
            (None, Layout::Workout) => format!("Group · {} riding", rows.len()),
        };
        let names = names_rect(list);
        fit_text(
            &painter,
            Pos2::new(x0, mid),
            &title,
            theme::semibold(match layout {
                Layout::Free => scale::LABEL,
                Layout::Workout => scale::BODY,
            }),
            match layout {
                Layout::Free => theme::HUD_DIM,
                Layout::Workout => theme::TEXT,
            },
            names.left() - 6.0 - x0,
        );
        let on = self.store.settings.show_names;
        pill(
            &painter,
            names,
            if on { "Names on" } else { "Names off" },
            theme::TEXT,
            !on,
        );
        // Unfolding is a plain button, not a right-click.
        painter.text(
            Pos2::new(x1, mid),
            Align2::RIGHT_CENTER,
            if list.expanded {
                "Fewer ▴"
            } else {
                "All ▾"
            },
            theme::medium(scale::LABEL),
            theme::YOU,
        );
        for (i, row) in self.shown_rows(list, rows, layout).iter().enumerate() {
            let cy = list.rows.top() + (i as f32 + 0.5) * ROW_H;
            self.fork_row(&painter, row, cy, x0, x1, list.expanded);
        }
        if list.expanded && list.total > list.fits {
            let max = list.total - list.fits;
            let at = self
                .egui_ctx
                .data(|d| d.get_temp::<f32>(scroll_id()))
                .unwrap_or(0.0)
                .clamp(0.0, max as f32) as usize;
            // A hint that more is above or below.
            let label = match (at > 0, at < max) {
                (true, true) => "▴ more ▾",
                (true, false) => "▴ more",
                _ => "more ▾",
            };
            painter.text(
                Pos2::new(x1, list.rows.bottom() - ROW_H / 2.0),
                Align2::RIGHT_CENTER,
                label,
                theme::regular(scale::LABEL),
                theme::HUD_DIM,
            );
        }
    }

    /// One rider: a colour chip, the name (cut with "…" if long), power
    /// and how far ahead or behind; in the unfolded list, a button to hide
    /// them from the road (a hidden rider's row is dimmed, with Show).
    fn fork_row(
        &self,
        painter: &egui::Painter,
        row: &Row,
        cy: f32,
        x0: f32,
        x1: f32,
        buttons: bool,
    ) {
        let dim = |c: Color32| {
            if row.hidden {
                c.gamma_multiply(0.45)
            } else {
                c
            }
        };
        let full_x1 = x1;
        // Everyone's numbers stop short of the buttons' column.
        let x1 = if buttons { x1 - HIDE_W - 6.0 } else { x1 };
        if row.you() {
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x0 - 6.0, cy - ROW_H / 2.0 + 1.0),
                    Pos2::new(x1 + 6.0, cy + ROW_H / 2.0 - 1.0),
                ),
                CornerRadius::same(5),
                theme::YOU.gamma_multiply(0.22),
            );
        }
        let chip = Rect::from_center_size(Pos2::new(x0 + 5.0, cy), Vec2::splat(10.0));
        painter.rect_filled(chip, CornerRadius::same(3), dim(row.colour));
        painter.rect_stroke(
            chip,
            CornerRadius::same(3),
            Stroke::new(1.0, dim(Color32::from_white_alpha(90))),
            StrokeKind::Inside,
        );
        let gap = match row.gap {
            Some(g) => painter.text(
                Pos2::new(x1, cy),
                Align2::RIGHT_CENTER,
                fmt_gap(g),
                theme::semibold(scale::BODY),
                dim(theme::TEXT),
            ),
            None => painter.text(
                Pos2::new(x1, cy),
                Align2::RIGHT_CENTER,
                "▶",
                theme::semibold(scale::LABEL),
                theme::YOU,
            ),
        };
        let mut right = gap.left() - 8.0;
        if let Some(said) = row.reaction.filter(|_| !row.you()) {
            // What they said stands in for their power for a few seconds.
            let w = painter.text(
                Pos2::new(right, cy),
                Align2::RIGHT_CENTER,
                said,
                theme::semibold(scale::LABEL),
                dim(theme::YOU),
            );
            right = w.left() - 8.0;
        } else if let Some(p) = row.power {
            let w = painter.text(
                Pos2::new(right, cy),
                Align2::RIGHT_CENTER,
                format!("{p:.0} W"),
                theme::regular(scale::LABEL),
                dim(theme::HUD_DIM),
            );
            right = w.left() - 8.0;
        }
        let pill_font = theme::regular(scale::LABEL - 2.0);
        let words = [
            (row.virt, "virtual", "V"),
            (row.oncoming, "oncoming", "O"),
            (row.workout, "workout", "W"),
        ];
        let full_w: f32 = words
            .iter()
            .filter(|w| w.0)
            .map(|w| {
                painter
                    .layout_no_wrap(w.1.to_string(), pill_font.clone(), Color32::WHITE)
                    .size()
                    .x
                    + PILL_W_EXTRA
            })
            .sum();
        let spelt_out = pills_fit(right - (x0 + 16.0), full_w);
        for (on, word, letter) in words {
            if !on {
                continue;
            }
            let w = painter.text(
                Pos2::new(right - 4.0, cy),
                Align2::RIGHT_CENTER,
                if spelt_out { word } else { letter },
                pill_font.clone(),
                dim(theme::HUD_DIM),
            );
            painter.rect_stroke(
                w.expand2(Vec2::new(4.0, 1.0)),
                CornerRadius::same(4),
                Stroke::new(1.0, dim(theme::HUD_DIM.gamma_multiply(0.6))),
                StrokeKind::Inside,
            );
            right = w.left() - 10.0;
        }
        // A small chip after the name: the club's jersey colour as a dot,
        // then its short name. The name gives up room for it, and the chip
        // is left off if the name would be left with too little.
        let font = if row.you() {
            theme::bold(scale::BODY)
        } else {
            theme::medium(scale::BODY)
        };
        let room = right - (x0 + 16.0);
        let chip_font = theme::semibold(scale::LABEL - 2.0);
        let chip = row.club.and_then(|(short, jersey)| {
            let w = painter
                .layout_no_wrap(short.to_string(), chip_font.clone(), Color32::WHITE)
                .size()
                .x
                + CHIP_PAD;
            (room - w - 5.0 >= NAME_MIN_W).then_some((short, jersey, w))
        });
        let name = fit_text(
            painter,
            Pos2::new(x0 + 16.0, cy),
            &row.name,
            font,
            dim(if row.you() { theme::YOU } else { theme::TEXT }),
            room - chip.map_or(0.0, |c| c.2 + 5.0),
        );
        if let Some((short, jersey, _)) = chip {
            let dot = Pos2::new(name.right() + 8.0, cy);
            painter.circle_filled(dot, 3.0, dim(jersey));
            painter.circle_stroke(
                dot,
                3.0,
                Stroke::new(1.0, dim(Color32::from_white_alpha(90))),
            );
            painter.text(
                Pos2::new(dot.x + 5.0, cy),
                Align2::LEFT_CENTER,
                short,
                chip_font,
                dim(theme::HUD_DIM),
            );
        }
        if buttons && row.id.is_some() {
            let r = Rect::from_center_size(
                Pos2::new(full_x1 - HIDE_W / 2.0, cy),
                Vec2::new(HIDE_W, ROW_H - 3.0),
            );
            pill(
                painter,
                r,
                if row.hidden { "Show" } else { "Hide" },
                if row.hidden { theme::YOU } else { theme::TEXT },
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: u32, d: f64) -> Listed {
        Listed {
            id,
            name: format!("R{id}"),
            d,
            power: 200.0,
            jersey: None,
            club: 0,
            hidden: false,
            virt: false,
            back: false,
            reaction: None,
            workout: false,
        }
    }

    #[test]
    fn the_pills_give_way_to_letters_before_the_name_gets_less_than_five_letters() {
        // Room for the name and the pills together.
        assert!(pills_fit(160.0, 60.0), "100 px left for the name");
        assert!(pills_fit(108.0, 60.0), "exactly 48 px");
        assert!(!pills_fit(107.0, 60.0), "a pixel short: letters instead");
        // The narrow list with the Hide column on: about 100 px in all.
        assert!(!pills_fit(100.0, 56.0));
        // Letters ("V" and "O") are far narrower and leave the name 48 px.
        assert!(pills_fit(100.0, 2.0 * (6.0 + PILL_W_EXTRA)));
        // No pills, nothing to give way.
        assert!(pills_fit(NAME_KEEP_W, 0.0));
    }

    fn you() -> Row {
        Row {
            id: None,
            hidden: false,
            name: "You".into(),
            virt: false,
            oncoming: false,
            gap: None,
            power: Some(180.0),
            colour: theme::YOU,
            club: None,
            reaction: None,
            workout: false,
        }
    }

    #[test]
    fn after_a_u_turn_the_front_is_down_the_road_and_oncoming_riders_are_marked() {
        let mut oncoming = listed(2, 88.0);
        oncoming.back = false;
        let mut going_my_way = listed(3, 70.0);
        going_my_way.back = true;
        let rows = rows_of(100.0, true, you(), vec![oncoming, going_my_way]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["R3", "R2", "You"]);
        assert_eq!(rows[0].gap, Some(30.0), "ahead of you, down the road");
        assert_eq!(rows[1].gap, Some(12.0));
        assert!(!rows[0].oncoming && rows[1].oncoming);
        // Riding forward the same riders read the other way round.
        let rows = rows_of(100.0, false, you(), vec![listed(2, 88.0)]);
        assert!(!rows[1].oncoming);
        assert_eq!(rows[1].gap, Some(-12.0));
    }

    #[test]
    fn rows_run_front_to_back_with_you_in_place() {
        let rows = rows_of(
            100.0,
            false,
            you(),
            vec![listed(1, 104.0), listed(2, 88.0), listed(3, 140.0)],
        );
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["R3", "R1", "You", "R2"]);
        assert_eq!(rows[1].gap, Some(4.0));
        assert_eq!(rows[3].gap, Some(-12.0));
    }

    #[test]
    fn the_folded_list_keeps_you_and_the_nearest() {
        let others: Vec<Listed> = (0..20)
            .map(|i| listed(i, 100.0 + i as f64 * 3.0 - 20.0))
            .collect();
        let rows = rows_of(100.0, false, you(), others);
        assert_eq!(rows.len(), 21);
        let f = folded(&rows, 4);
        assert_eq!(f.len(), 5);
        assert!(f.iter().any(Row::you));
        for r in f.iter().filter(|r| !r.you()) {
            assert!(r.gap.unwrap().abs() <= 6.0, "{:?}", r.gap);
        }
        // Still front to back.
        let gaps: Vec<f64> = f.iter().map(|r| r.gap.unwrap_or(0.0)).collect();
        assert!(gaps.windows(2).all(|w| w[0] >= w[1]));
        assert_eq!(folded(&rows, 2).len(), 3);
        assert_eq!(folded(&rows_of(0.0, false, you(), vec![]), 4).len(), 1);
    }

    #[test]
    fn a_known_club_gets_a_chip_and_no_club_or_an_unknown_one_does_not() {
        let with = |club| {
            let mut l = listed(7, 90.0);
            l.club = club;
            rows_of(100.0, false, you(), vec![l])
                .into_iter()
                .find(|r| !r.you())
                .unwrap()
        };
        let chip = with(1).club.expect("Harbour Road Club has a chip");
        let club = relay_wire::club_of(1).unwrap();
        assert_eq!(chip.0, club.short);
        assert_eq!(
            chip.1,
            Color32::from_rgb(club.jersey[0], club.jersey[1], club.jersey[2])
        );
        assert!(with(0).club.is_none());
        assert!(with(999).club.is_none());
    }

    #[test]
    fn a_chip_is_never_longer_than_its_short_name_however_long_the_club() {
        for c in &relay_wire::CLUBS {
            let (text, _) = club_chip(c.id).unwrap();
            assert_eq!(text, c.short);
            assert!(text.chars().count() <= relay_wire::SHORT_MAX, "{}", c.name);
            assert!(text.len() < c.name.len());
        }
    }

    #[test]
    fn gaps_read_in_metres_then_kilometres() {
        assert_eq!(fmt_gap(4.2), "+4 m");
        assert_eq!(fmt_gap(-12.0), "−12 m");
        assert_eq!(fmt_gap(-0.3), "0 m");
        assert_eq!(fmt_gap(1340.0), "+1.3 km");
    }
}
