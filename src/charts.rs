//! Small painter-based charts: workout profiles, elevation, fitness trends.

use crate::route::Route;
use crate::theme;
use crate::workout::{Category, Segment};
use eframe::egui::{Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke};

/// The colour of the power zone a share of FTP is in.
pub fn zone_color(frac: f32) -> Color32 {
    [
        Color32::from_rgb(130, 136, 150),
        Color32::from_rgb(58, 132, 222),
        Color32::from_rgb(64, 178, 96),
        Color32::from_rgb(236, 196, 52),
        Color32::from_rgb(240, 128, 48),
        Color32::from_rgb(222, 58, 58),
        Color32::from_rgb(214, 80, 190),
    ][power_zone(frac)]
}

/// Where power zones 2 to 7 start, as shares of FTP (Coggan's seven zones).
pub const ZONE_STARTS: [f32; 6] = [0.56, 0.76, 0.91, 1.06, 1.21, 1.51];

/// The seven power zones' names, in order.
pub const POWER_ZONE_NAMES: [&str; 7] = [
    "Z1 Recovery",
    "Z2 Endurance",
    "Z3 Tempo",
    "Z4 Threshold",
    "Z5 VO2 max",
    "Z6 Anaerobic",
    "Z7 Neuromuscular",
];

/// A share of FTP in the middle of each power zone (for its colour).
pub const ZONE_MIDDLES: [f32; 7] = [0.5, 0.65, 0.85, 1.0, 1.15, 1.35, 1.7];

/// A workout block from `x0` to `x1`, rising from power `p0` to `p1` (shares
/// of FTP) above `bottom`, in its zone's colour. A ramp is drawn in thin
/// slices so its colour changes as it crosses zones. `tint` adjusts the
/// colour (selection, done, dimmed); free-ride blocks are grey at `free`.
#[allow(clippy::too_many_arguments)]
pub fn block_mesh(
    mesh: &mut Mesh,
    (x0, x1): (f32, f32),
    (p0, p1): (f32, f32),
    y: impl Fn(f32) -> f32,
    bottom: f32,
    free: Option<f32>,
    tint: impl Fn(Color32) -> Color32,
) {
    let slices = if free.is_none() && (p1 - p0).abs() > 1e-3 {
        (((x1 - x0) / 3.0).ceil() as usize).clamp(1, 400)
    } else {
        1
    };
    for k in 0..slices {
        let (u0, u1) = (k as f32 / slices as f32, (k + 1) as f32 / slices as f32);
        let (a, b) = (p0 + (p1 - p0) * u0, p0 + (p1 - p0) * u1);
        let (xa, xb) = (x0 + (x1 - x0) * u0, x0 + (x1 - x0) * u1);
        let col = tint(match free {
            Some(_) => Color32::from_rgb(110, 116, 128),
            None => zone_color((a + b) / 2.0),
        });
        let foot = col.gamma_multiply(0.8);
        let (ha, hb) = match free {
            Some(h) => (h, h),
            None => (a, b),
        };
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(xa, y(ha)), col);
        mesh.colored_vertex(Pos2::new(xb, y(hb)), col);
        mesh.colored_vertex(Pos2::new(xb, bottom), foot);
        mesh.colored_vertex(Pos2::new(xa, bottom), foot);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
}

pub fn category_color(c: Category) -> Color32 {
    match c {
        Category::Recovery => zone_color(0.5),
        Category::Endurance => zone_color(0.7),
        Category::Tempo => zone_color(0.85),
        Category::SweetSpot => Color32::from_rgb(200, 190, 60),
        Category::Threshold => zone_color(1.0),
        Category::Vo2Max => zone_color(1.15),
        Category::Anaerobic => zone_color(1.35),
        Category::Test => Color32::from_rgb(170, 90, 220),
        Category::Custom => Color32::from_rgb(90, 170, 190),
        Category::Intervals => Color32::from_rgb(120, 150, 230),
    }
}

/// Colour for a road gradient in percent: blue downhill, green on the
/// flat, through yellow and orange to red and purple on the steepest climbs.
pub fn grade_color(grade: f32) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 7] = [
        (-8.0, [84, 120, 190]),
        (-3.0, [86, 150, 168]),
        (0.0, [84, 176, 118]),
        (2.5, [150, 196, 84]),
        (5.0, [238, 180, 60]),
        (8.0, [230, 84, 62]),
        (13.0, [168, 72, 186]),
    ];
    let g = grade.clamp(STOPS[0].0, STOPS[STOPS.len() - 1].0);
    let i = STOPS
        .windows(2)
        .position(|w| g <= w[1].0)
        .unwrap_or(STOPS.len() - 2);
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    let t = (g - a.0) / (b.0 - a.0);
    let f = |k: usize| (a.1[k] as f32 + (b.1[k] as f32 - a.1[k] as f32) * t).round() as u8;
    Color32::from_rgb(f(0), f(1), f(2))
}

/// Workout profile with optional progress marker and actual power overlay.
/// Without a background it is drawn for a glass panel.
#[allow(clippy::too_many_arguments)]
pub fn workout_profile(
    painter: &Painter,
    rect: Rect,
    segs: &[Segment],
    ftp: f32,
    intensity: f32,
    progress: Option<f32>,
    actual: &[(f32, f32)],
    bg: Option<Color32>,
) {
    if let Some(bg) = bg {
        painter.rect_filled(rect, 10.0, bg);
    }
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let plot = rect.shrink2(eframe::egui::vec2(10.0, 8.0));
    let total = segs.last().map(|s| s.end()).unwrap_or(1.0).max(1.0);
    let max = segs.iter().map(|s| s.from.max(s.to)).fold(1.3f32, f32::max) * intensity * 1.08;
    let x = |t: f32| plot.left() + t / total * plot.width();
    let y = |p: f32| plot.bottom() - (p / max).clamp(0.0, 1.0) * plot.height();
    let mut mesh = Mesh::default();
    // A hair of space between steps, where they are wide enough to spare it.
    let gap = if plot.width() / segs.len().max(1) as f32 > 6.0 {
        0.75
    } else {
        0.0
    };
    for s in segs {
        let done = progress.is_some_and(|p| p >= s.end());
        block_mesh(
            &mut mesh,
            (x(s.start) + gap, x(s.end()) - gap),
            (s.from * intensity, s.to * intensity),
            y,
            plot.bottom(),
            s.free.then_some(0.5),
            |c| if done { c.gamma_multiply(0.45) } else { c },
        );
    }
    painter.add(Shape::mesh(mesh));
    // FTP line.
    let fy = y(1.0);
    painter.extend(Shape::dashed_line(
        &[Pos2::new(plot.left(), fy), Pos2::new(plot.right(), fy)],
        Stroke::new(1.0, Color32::from_white_alpha(80)),
        4.0,
        4.0,
    ));
    // (Not on a thumbnail, where it would cover the workout.)
    if plot.width() > 160.0 && plot.height() > 30.0 {
        painter.text(
            Pos2::new(plot.left() + 2.0, fy - 2.0),
            Align2::LEFT_BOTTOM,
            format!("FTP {ftp:.0} W"),
            crate::theme::medium(10.0),
            Color32::from_white_alpha(170),
        );
    }
    if !actual.is_empty() && ftp > 0.0 {
        let step = (actual.len() / 600).max(1);
        // "Skip step" jumps the workout clock: the line breaks there rather
        // than joining across the time skipped.
        for run in power_runs(actual) {
            let mut pts: Vec<Pos2> = run
                .iter()
                .step_by(step)
                .map(|&(t, p)| Pos2::new(x(t), y(p / ftp)))
                .collect();
            if let Some(&(t, p)) = run.last().filter(|_| (run.len() - 1) % step != 0) {
                pts.push(Pos2::new(x(t), y(p / ftp)));
            }
            painter.add(Shape::line(
                pts.clone(),
                Stroke::new(3.5, Color32::from_black_alpha(90)),
            ));
            painter.add(Shape::line(pts, Stroke::new(1.5, Color32::WHITE)));
        }
    }
    if let Some(p) = progress {
        let px = x(p.min(total));
        painter.line_segment(
            [
                Pos2::new(px, rect.top() + 3.0),
                Pos2::new(px, rect.bottom() - 3.0),
            ],
            Stroke::new(2.0, Color32::WHITE),
        );
    }
}

/// Power samples (workout second, watts), one a second, split wherever the
/// workout clock jumps ahead ("skip step").
fn power_runs(actual: &[(f32, f32)]) -> impl Iterator<Item = &[(f32, f32)]> {
    actual.chunk_by(|a, b| b.0 - a.0 < 1.5)
}

/// The route's elevation, coloured by gradient, with the rider's position.
/// Without a background it is drawn for a glass panel.
pub fn elevation_profile(
    painter: &Painter,
    rect: Rect,
    route: &Route,
    d: Option<f64>,
    bg: Option<Color32>,
    units: crate::units::Units,
) {
    if let Some(bg) = bg {
        painter.rect_filled(rect, 10.0, bg);
    }
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 22.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 6.0),
    );
    let samples = (plot.width() / 2.5).clamp(60.0, 600.0) as usize;
    let prof = route.profile(samples);
    // The course's own heights (not those of the road beyond a finish).
    let (lo, hi) = prof.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
        (lo.min(p.1), hi.max(p.1))
    });
    let span = (hi - lo).max(30.0);
    let x = |dist: f64| plot.left() + (dist / route.length) as f32 * plot.width();
    let y = |e: f64| plot.bottom() - 3.0 - ((e - lo) / span) as f32 * (plot.height() - 5.0);
    let here = d.map(|d| route.along(d).min(route.length));
    let mut mesh = Mesh::default();
    let mut crest = Vec::with_capacity(prof.len());
    // Gradient over a few samples, so single bumps do not flicker in colour.
    let reach = (samples / 60).max(1);
    let colour = |i: usize| {
        let (a, b) = (i.saturating_sub(reach), (i + reach).min(prof.len() - 1));
        let g = (prof[b].1 - prof[a].1) / (prof[b].0 - prof[a].0).max(1.0) * 100.0;
        let c = grade_color(g as f32);
        // What is already behind you fades back.
        if here.is_some_and(|h| prof[i].0 < h) {
            c.gamma_multiply(0.45)
        } else {
            c
        }
    };
    for (i, p) in prof.iter().enumerate() {
        let c = colour(i);
        let top = Pos2::new(x(p.0), y(p.1));
        crest.push(top);
        mesh.colored_vertex(top, c.gamma_multiply(0.85));
        mesh.colored_vertex(Pos2::new(top.x, plot.bottom()), c.gamma_multiply(0.18));
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 2, b + 1);
            mesh.add_triangle(b + 1, b + 2, b + 3);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(
        crest,
        Stroke::new(1.5, Color32::from_white_alpha(150)),
    ));
    painter.text(
        rect.left_top() + eframe::egui::vec2(12.0, 6.0),
        Align2::LEFT_TOP,
        units.route_name(&route.name),
        crate::theme::medium(11.5),
        Color32::from_white_alpha(225),
    );
    let per = if route.is_loop() { " per lap" } else { "" };
    // Where you are is the marker; the distance itself is in the numbers
    // (ridden, and on the dashboard what is left), not a third time here.
    let stats = format!(
        "{}  ·  {} climbing{per}",
        units.fmt_ride_distance(route.length),
        units.fmt_height(route.ascent)
    );
    painter.text(
        rect.right_top() + eframe::egui::vec2(-12.0, 6.0),
        Align2::RIGHT_TOP,
        stats,
        crate::theme::regular(11.0),
        Color32::from_white_alpha(160),
    );
    if let Some(dd) = here {
        let p = Pos2::new(x(dd), y(route.at(dd).ele));
        painter.line_segment(
            [
                Pos2::new(p.x, plot.top() - 2.0),
                Pos2::new(p.x, plot.bottom()),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(110)),
        );
        painter.circle_filled(p, 8.0, Color32::from_white_alpha(40));
        painter.circle_filled(p, 4.5, Color32::WHITE);
        painter.circle_stroke(p, 4.5, Stroke::new(1.5, Color32::from_black_alpha(160)));
    }
}

/// Simple multi-series line chart with a shared y range, a few values up
/// the side and `x_labels` (point, text: a month, say) along the bottom.
/// `hover`: the pointer, if over the chart; `describe` gives the label's
/// title (a date, say) and any lines below the series' values for point `i`.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn lines(
    painter: &Painter,
    rect: Rect,
    series: &[(&str, Color32, Vec<f32>)],
    x_labels: &[(usize, String)],
    bg: Color32,
    text: Color32,
    hover: Option<Pos2>,
    describe: &dyn Fn(usize) -> (String, Vec<String>),
) {
    painter.rect_filled(rect, 4.0, bg);
    let n = series.iter().map(|s| s.2.len()).max().unwrap_or(0);
    if n < 2 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Ride a few times to see trends",
            FontId::proportional(13.0),
            text,
        );
        return;
    }
    let lo = series
        .iter()
        .flat_map(|s| s.2.iter().copied())
        .fold(0.0f32, f32::min);
    let hi = series
        .iter()
        .flat_map(|s| s.2.iter().copied())
        .fold(10.0f32, f32::max);
    // Room for the values on the left and the labels along the bottom.
    let inner = Rect::from_min_max(
        rect.min + eframe::egui::vec2(36.0, 22.0),
        rect.max - eframe::egui::vec2(10.0, 20.0),
    );
    let x = |i: usize| inner.left() + i as f32 / (n - 1) as f32 * inner.width();
    let y = |v: f32| inner.bottom() - (v - lo) / (hi - lo) * inner.height();
    let small = FontId::proportional(11.0);
    let axis_text = Color32::from_gray(140);
    // A faint line at each round value, at most about four of them, and a
    // brighter one at zero.
    let step = [5.0, 10.0, 20.0, 25.0, 50.0, 100.0]
        .into_iter()
        .find(|s| (hi - lo) / s <= 4.0)
        .unwrap_or(200.0);
    let mut v = (lo / step).ceil() * step;
    while v <= hi {
        let zero = v == 0.0;
        painter.line_segment(
            [
                Pos2::new(inner.left(), y(v)),
                Pos2::new(inner.right(), y(v)),
            ],
            Stroke::new(
                1.0,
                if zero {
                    text.gamma_multiply(0.3)
                } else {
                    Color32::from_white_alpha(14)
                },
            ),
        );
        painter.text(
            Pos2::new(inner.left() - 8.0, y(v)),
            Align2::RIGHT_CENTER,
            crate::text::number(v, 0),
            small.clone(),
            axis_text,
        );
        v += step;
    }
    // Each label starts at its point, with a faint line up the chart.
    for (i, label) in x_labels {
        if *i >= n {
            continue;
        }
        let lx = x(*i);
        let g = painter.layout_no_wrap(label.clone(), small.clone(), axis_text);
        if lx + g.size().x > rect.right() - 4.0 {
            continue;
        }
        painter.line_segment(
            [
                Pos2::new(lx, inner.top()),
                Pos2::new(lx, inner.bottom() + 4.0),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(14)),
        );
        painter.galley(Pos2::new(lx + 3.0, inner.bottom() + 4.0), g, axis_text);
    }
    let mut lx = inner.left();
    for (name, col, vals) in series {
        let pts: Vec<Pos2> = vals
            .iter()
            .enumerate()
            .map(|(i, &v)| Pos2::new(x(i), y(v)))
            .collect();
        painter.add(Shape::line(pts, Stroke::new(2.0, *col)));
        let last = vals.last().copied().unwrap_or(0.0);
        let r = painter.text(
            Pos2::new(lx, rect.top() + 4.0),
            Align2::LEFT_TOP,
            format!("{name} {}", crate::text::number(last, 0)),
            FontId::proportional(12.0),
            *col,
        );
        lx = r.right() + 14.0;
    }
    // Under the pointer: that day's values.
    let Some(at) = hover.filter(|p| rect.contains(*p)) else {
        return;
    };
    let i = (((at.x - inner.left()) / inner.width() * (n - 1) as f32).round() as i64)
        .clamp(0, n as i64 - 1) as usize;
    let px = x(i);
    hover_line(painter, px, inner.top(), inner.bottom());
    let (title, extra) = describe(i);
    let mut card = vec![(title, Color32::from_gray(210))];
    for (name, col, vals) in series {
        if let Some(&v) = vals.get(i) {
            painter.circle_filled(Pos2::new(px, y(v)), 4.0, *col);
            card.push((format!("{name}: {}", crate::text::number(v, 0)), *col));
        }
    }
    card.extend(extra.into_iter().map(|t| (t, Color32::from_gray(170))));
    hover_card(painter, rect, px, inner.top(), &card);
}

pub fn zone_name(frac: f32) -> &'static str {
    POWER_ZONE_NAMES[power_zone(frac)]
}

/// The watt lines and labels at half, one and one and a half times FTP
/// (those under `pmax`, on the left) and the heart rate labels at 100 and
/// 150 bpm (on the right), for the live and the whole-ride chart: `yp` and
/// `yh` place watts and bpm.
fn power_hr_axes(
    painter: &Painter,
    inner: Rect,
    ftp: f32,
    pmax: f32,
    grid: Color32,
    yp: &dyn Fn(f32) -> f32,
    yh: &dyn Fn(f32) -> f32,
) {
    let label = |p: Pos2, a: Align2, t: String, c: Color32| {
        painter.text(p, a, t, FontId::proportional(11.0), c);
    };
    for w in [ftp * 0.5, ftp, ftp * 1.5] {
        if w < pmax {
            painter.line_segment(
                [
                    Pos2::new(inner.left(), yp(w)),
                    Pos2::new(inner.right(), yp(w)),
                ],
                Stroke::new(1.0, grid),
            );
            label(
                Pos2::new(inner.left() - 6.0, yp(w)),
                Align2::RIGHT_CENTER,
                format!("{w:.0}"),
                crate::theme::measure::POWER.gamma_multiply(0.8),
            );
        }
    }
    for h in [100.0, 150.0] {
        label(
            Pos2::new(inner.right() + 6.0, yh(h)),
            Align2::LEFT_CENTER,
            format!("{h:.0}"),
            crate::theme::measure::HEART,
        );
    }
}

/// Rolling chart of the last `window` seconds: power (white), target
/// (zone-coloured steps) and heart rate (red, right axis).
#[allow(clippy::too_many_arguments)]
pub fn live_chart(
    painter: &Painter,
    rect: Rect,
    power: &[f32],
    target: &[Option<f32>],
    hr: &[Option<f32>],
    ftp: f32,
    window: usize,
    bg: Color32,
) {
    painter.rect_filled(rect, 6.0, bg);
    let inner = rect.shrink2(eframe::egui::vec2(44.0, 24.0));
    let label = |p: Pos2, a: Align2, t: String, c: Color32| {
        painter.text(p, a, t, FontId::proportional(11.0), c);
    };
    if power.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Power and heart rate chart appears once you start riding",
            FontId::proportional(14.0),
            Color32::from_gray(140),
        );
        return;
    }
    let n = power.len();
    let from = n.saturating_sub(window);
    let span = window.max(60) as f32;
    let pmax = power[from..]
        .iter()
        .copied()
        .chain(target[from..].iter().flatten().copied())
        .fold(ftp * 1.3, f32::max)
        * 1.08;
    let x = |i: usize| inner.right() - (n - 1 - i) as f32 / span * inner.width();
    let yp = |p: f32| inner.bottom() - (p / pmax).clamp(0.0, 1.0) * inner.height();
    let yh = |h: f32| inner.bottom() - ((h - 50.0) / 150.0).clamp(0.0, 1.0) * inner.height();
    // Grid: FTP line and watt labels.
    let grid = Color32::from_white_alpha(25);
    power_hr_axes(painter, inner, ftp, pmax, grid, &yp, &yh);
    // Target steps.
    let mut i = from;
    while i < n {
        if let Some(t) = target[i] {
            let mut j = i;
            while j + 1 < n && target[j + 1] == Some(t) {
                j += 1;
            }
            let r = Rect::from_min_max(
                Pos2::new(x(i), yp(t)),
                Pos2::new(x(j).max(x(i) + 1.0), inner.bottom()),
            );
            painter.rect_filled(r, 0.0, zone_color(t / ftp).gamma_multiply(0.35));
            painter.line_segment(
                [r.left_top(), r.right_top()],
                Stroke::new(2.0, zone_color(t / ftp)),
            );
            i = j + 1;
        } else {
            i += 1;
        }
    }
    let pts: Vec<Pos2> = (from..n).map(|i| Pos2::new(x(i), yp(power[i]))).collect();
    painter.add(Shape::line(
        pts,
        Stroke::new(1.8, crate::theme::measure::POWER),
    ));
    let mut seg: Vec<Pos2> = Vec::new();
    for (i, h) in hr.iter().enumerate().skip(from) {
        match *h {
            Some(h) => seg.push(Pos2::new(x(i), yh(h))),
            None => {
                if seg.len() > 1 {
                    painter.add(Shape::line(
                        std::mem::take(&mut seg),
                        Stroke::new(1.8, crate::theme::measure::HEART),
                    ));
                }
                seg.clear();
            }
        }
    }
    if seg.len() > 1 {
        painter.add(Shape::line(
            seg,
            Stroke::new(1.8, crate::theme::measure::HEART),
        ));
    }
    label(
        Pos2::new(rect.left() + 10.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        format!("Last {} min", window / 60),
        Color32::from_gray(170),
    );
    label(
        Pos2::new(rect.left() + 90.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        "Power (W)".into(),
        crate::theme::measure::POWER,
    );
    label(
        Pos2::new(rect.left() + 160.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        "Heart rate (bpm)".into(),
        crate::theme::measure::HEART,
    );
    label(
        Pos2::new(rect.left() + 270.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        "Target".into(),
        Color32::from_gray(200),
    );
}

pub const HR_ZONE_NAMES: [&str; 5] = [
    "Z1 Recovery",
    "Z2 Endurance",
    "Z3 Tempo",
    "Z4 Threshold",
    "Z5 Maximum",
];

/// Heart rate zones in bpm: where each of the five starts, and the top of
/// the last. Anything below Z2 counts as Z1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HrZones {
    pub starts: [f32; 5],
    pub top: f32,
}

impl HrZones {
    /// As shares of max heart rate: from 50, 60, 70, 80 and 90%.
    pub fn from_max(max_hr: f32) -> HrZones {
        HrZones {
            starts: [0.5, 0.6, 0.7, 0.8, 0.9].map(|f| f * max_hr),
            top: max_hr,
        }
    }

    /// As shares of threshold heart rate (Coggan's cycling zones): from
    /// 69, 84, 95 and 106% for zones 2 to 5.
    pub fn from_threshold(lthr: f32, max_hr: f32) -> HrZones {
        let starts = [0.55, 0.69, 0.84, 0.95, 1.06].map(|f| f * lthr);
        HrZones {
            starts,
            top: max_hr.max(starts[4] + 1.0),
        }
    }

    /// Zone index (0-4) for a heart rate.
    pub fn zone(&self, hr: f32) -> usize {
        self.starts.iter().rposition(|&s| hr >= s).unwrap_or(0)
    }

    /// The bpm range of zone `z`.
    pub fn range(&self, z: usize) -> (f32, f32) {
        let hi = self.starts.get(z + 1).copied().unwrap_or(self.top);
        (self.starts[z.min(4)], hi)
    }
}

pub fn hr_zone_color(z: usize) -> Color32 {
    [
        Color32::from_rgb(130, 136, 150),
        Color32::from_rgb(58, 132, 222),
        Color32::from_rgb(64, 178, 96),
        Color32::from_rgb(240, 150, 48),
        Color32::from_rgb(222, 58, 58),
    ][z.min(4)]
}

/// Power zone index (0-6) for a fraction of FTP, matching `zone_color`.
pub fn power_zone(frac: f32) -> usize {
    ZONE_STARTS.iter().filter(|&&t| frac >= t).count()
}

/// The whole watts each power zone covers at `ftp`, counted the way a ride
/// counts them (`power_zone`): the first and last watt of each zone, each
/// zone starting one watt above the last one's top, and no top for Z7.
pub fn power_zone_watts(ftp: f32) -> [(u32, Option<u32>); 7] {
    let ftp = ftp.max(1.0);
    // The lowest whole watt in zone `z` or above.
    let first = |z: usize| -> u32 {
        if z == 0 {
            return 0;
        }
        let mut w = ((ZONE_STARTS[z - 1] * ftp).floor() as u32).saturating_sub(1);
        while power_zone(w as f32 / ftp) < z {
            w += 1;
        }
        w
    };
    std::array::from_fn(|z| (first(z), (z < 6).then(|| first(z + 1) - 1)))
}

/// Horizontal stacked bar of seconds per zone.
pub fn zone_bar(painter: &Painter, rect: Rect, secs: &[f32], color: impl Fn(usize) -> Color32) {
    let total: f32 = secs.iter().sum();
    painter.rect_filled(rect, 2.0, Color32::from_white_alpha(20));
    if total <= 0.0 {
        return;
    }
    let mut x = rect.left();
    for (i, s) in secs.iter().enumerate() {
        let w = rect.width() * s / total;
        if w > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + w, rect.bottom())),
                0.0,
                color(i),
            );
        }
        x += w;
    }
}

/// A workout step drawn behind a ride's power: start and end in seconds
/// into the ride, target watts at each end, and whether it was free ride.
pub struct TargetBlock {
    pub start: f32,
    pub end: f32,
    pub from: f32,
    pub to: f32,
    pub free: bool,
}

/// Whole-ride chart: elevation (shaded) or, for a workout, its target steps
/// (coloured by zone), with power (white, 30 s average over a faint raw
/// trace) and heart rate (red, right axis).
///
/// `hover`: the pointer, if over the chart; the label gives that moment's
/// time, power, heart rate, cadence and target.
pub fn ride_chart(
    painter: &Painter,
    rect: Rect,
    samples: &[crate::ride::Sample],
    ftp: f32,
    targets: Option<&[TargetBlock]>,
    bg: Color32,
    hover: Option<Pos2>,
) {
    painter.rect_filled(rect, 6.0, bg);
    let n = samples.len();
    if n < 2 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No data recorded",
            FontId::proportional(14.0),
            Color32::from_gray(140),
        );
        return;
    }
    let inner = rect.shrink2(eframe::egui::vec2(46.0, 26.0));
    let x = |i: usize| inner.left() + i as f32 / (n - 1) as f32 * inner.width();
    let step = (n / 800).max(1);
    let idx: Vec<usize> = (0..n).step_by(step).chain([n - 1]).collect();
    let power: Vec<f32> = samples.iter().map(|s| s.power).collect();
    let top = targets
        .unwrap_or_default()
        .iter()
        .filter(|b| b.start < n as f32)
        .map(|b| b.from.max(b.to))
        .fold(ftp * 1.3, f32::max);
    let pmax = power.iter().copied().fold(top, f32::max) * 1.05;
    let yp = |p: f32| inner.bottom() - (p / pmax).clamp(0.0, 1.0) * inner.height();
    if let Some(blocks) = targets {
        // The workout's steps, up to where the ride stopped.
        let end = (n - 1) as f32;
        let xt = |t: f32| inner.left() + (t / end).clamp(0.0, 1.0) * inner.width();
        for b in blocks.iter().filter(|b| b.start < end) {
            let e = b.end.min(end);
            let to = b.from + (b.to - b.from) * ((e - b.start) / (b.end - b.start).max(1e-3));
            let (from, to) = if b.free {
                (ftp * 0.5, ftp * 0.5)
            } else {
                (b.from, to)
            };
            let col = if b.free {
                Color32::from_white_alpha(18)
            } else {
                let c = zone_color(0.5 * (from + to) / ftp.max(1.0));
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 70)
            };
            let pts = vec![
                Pos2::new(xt(b.start), inner.bottom()),
                Pos2::new(xt(b.start), yp(from)),
                Pos2::new(xt(e), yp(to)),
                Pos2::new(xt(e), inner.bottom()),
            ];
            painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
    }
    // Elevation backdrop.
    let (lo, hi) = samples.iter().fold((f64::MAX, f64::MIN), |(a, b), s| {
        (a.min(s.ele), b.max(s.ele))
    });
    let span = (hi - lo).max(20.0);
    let ye = |e: f64| inner.bottom() - ((e - lo) / span) as f32 * inner.height() * 0.45;
    let mut mesh = Mesh::default();
    let ecol = Color32::from_rgb(52, 66, 58);
    for w in idx.windows(2).filter(|_| targets.is_none()) {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(x(w[0]), ye(samples[w[0]].ele)), ecol);
        mesh.colored_vertex(Pos2::new(x(w[1]), ye(samples[w[1]].ele)), ecol);
        mesh.colored_vertex(Pos2::new(x(w[1]), inner.bottom()), ecol);
        mesh.colored_vertex(Pos2::new(x(w[0]), inner.bottom()), ecol);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    painter.add(Shape::mesh(mesh));

    let yh = |h: f32| inner.bottom() - ((h - 50.0) / 150.0).clamp(0.0, 1.0) * inner.height();
    let grid = Color32::from_white_alpha(22);
    let label = |p: Pos2, a: Align2, t: String, c: Color32| {
        painter.text(p, a, t, FontId::proportional(11.0), c);
    };
    power_hr_axes(painter, inner, ftp, pmax, grid, &yp, &yh);
    // Time axis every 10 or 30 minutes.
    let tick = if n > 3 * 3600 {
        1800
    } else if n > 3600 {
        900
    } else {
        600
    };
    for t in (tick..n).step_by(tick) {
        let px = x(t);
        painter.line_segment(
            [Pos2::new(px, inner.top()), Pos2::new(px, inner.bottom())],
            Stroke::new(1.0, grid),
        );
        label(
            Pos2::new(px, inner.bottom() + 4.0),
            Align2::CENTER_TOP,
            axis_time(t as u32),
            Color32::from_gray(150),
        );
    }
    let raw: Vec<Pos2> = idx.iter().map(|&i| Pos2::new(x(i), yp(power[i]))).collect();
    painter.add(Shape::line(
        raw,
        Stroke::new(1.0, crate::theme::measure::POWER.gamma_multiply(0.22)),
    ));
    // 30 s rolling average.
    let mut avg = Vec::with_capacity(n);
    let mut sum = 0.0;
    for i in 0..n {
        sum += power[i];
        if i >= 30 {
            sum -= power[i - 30];
        }
        avg.push(sum / (i + 1).min(30) as f32);
    }
    let smooth: Vec<Pos2> = idx.iter().map(|&i| Pos2::new(x(i), yp(avg[i]))).collect();
    painter.add(Shape::line(
        smooth,
        Stroke::new(1.8, crate::theme::measure::POWER),
    ));
    let mut seg: Vec<Pos2> = Vec::new();
    for &i in &idx {
        match samples[i].hr.filter(|h| *h > 0.0) {
            Some(h) => seg.push(Pos2::new(x(i), yh(h))),
            None => {
                if seg.len() > 1 {
                    painter.add(Shape::line(
                        std::mem::take(&mut seg),
                        Stroke::new(1.6, crate::theme::measure::HEART),
                    ));
                }
                seg.clear();
            }
        }
    }
    if seg.len() > 1 {
        painter.add(Shape::line(
            seg,
            Stroke::new(1.6, crate::theme::measure::HEART),
        ));
    }
    label(
        Pos2::new(rect.left() + 10.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        "Power (W, 30 s average)".into(),
        crate::theme::measure::POWER,
    );
    label(
        Pos2::new(rect.left() + 170.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        "Heart rate (bpm)".into(),
        crate::theme::measure::HEART,
    );
    let (what, col) = if targets.is_some() {
        ("Workout target", Color32::from_gray(200))
    } else {
        (
            "Elevation",
            crate::theme::measure::CLIMB.gamma_multiply(0.8),
        )
    };
    label(
        Pos2::new(rect.left() + 285.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        what.into(),
        col,
    );
    // Under the pointer: that moment of the ride.
    let Some(at) = hover.filter(|p| rect.contains(*p)) else {
        return;
    };
    let i = (((at.x - inner.left()) / inner.width() * (n - 1) as f32).round() as i64)
        .clamp(0, n as i64 - 1) as usize;
    let px = x(i);
    hover_line(painter, px, inner.top(), inner.bottom());
    let s = &samples[i];
    painter.circle_filled(Pos2::new(px, yp(avg[i])), 4.0, crate::theme::measure::POWER);
    let red = crate::theme::measure::HEART;
    let mut card = vec![(crate::workout::fmt_clock(i as f64), Color32::from_gray(210))];
    // The bright line is the 30 s average, so it leads, in the power colour;
    // the faint line's second-by-second figure follows, faint too.
    card.push((
        format!("Power {:.0} W (30 s average)", avg[i]),
        crate::theme::measure::POWER,
    ));
    card.push((
        format!("This second {:.0} W", s.power),
        Color32::from_gray(170),
    ));
    if let Some(h) = s.hr.filter(|h| *h > 0.0) {
        painter.circle_filled(Pos2::new(px, yh(h)), 4.0, red);
        card.push((format!("Heart rate {h:.0} bpm"), red));
    }
    if let Some(c) = s.cadence.filter(|c| *c > 0.0) {
        card.push((
            format!("Cadence {c:.0} rpm"),
            crate::theme::measure::CADENCE,
        ));
    }
    if let Some(b) = targets
        .unwrap_or_default()
        .iter()
        .find(|b| b.start <= i as f32 && (i as f32) < b.end)
    {
        let gold = Color32::from_gray(200);
        if b.free {
            card.push(("Target: free ride".to_string(), gold));
        } else {
            let f = ((i as f32 - b.start) / (b.end - b.start).max(1e-3)).clamp(0.0, 1.0);
            let w = b.from + (b.to - b.from) * f;
            card.push((
                format!("Target {w:.0} W  ({:.0}% of FTP)", w / ftp.max(1.0) * 100.0),
                gold,
            ));
        }
    }
    hover_card(painter, rect, px, inner.top() + 18.0, &card);
}

/// Vertical bars with a label under each and a value above. With
/// `last_unfinished`, the last bar is a period still going on (this week,
/// say), drawn striped so it doesn't read as a poor one.
/// `hover`: the pointer, if over the chart; `describe` gives the label's
/// lines for bar `i`.
#[allow(clippy::too_many_arguments)]
pub fn bars(
    painter: &Painter,
    rect: Rect,
    items: &[(String, f32, String)],
    last_unfinished: bool,
    color: Color32,
    bg: Color32,
    hover: Option<Pos2>,
    describe: &dyn Fn(usize) -> Vec<String>,
) {
    painter.rect_filled(rect, 6.0, bg);
    let inner = rect.shrink2(eframe::egui::vec2(12.0, 22.0));
    let max = items.iter().map(|i| i.1).fold(0.0f32, f32::max);
    if items.is_empty() || max <= 0.0 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No rides in this period yet",
            FontId::proportional(13.0),
            Color32::from_gray(140),
        );
        return;
    }
    let slot = inner.width() / items.len() as f32;
    let w = (slot * 0.62).min(46.0);
    let hovered = hover.filter(|p| rect.contains(*p)).map(|p| {
        (((p.x - inner.left()) / slot).floor() as i64).clamp(0, items.len() as i64 - 1) as usize
    });
    for (i, (label, v, top)) in items.iter().enumerate() {
        let cx = inner.left() + slot * (i as f32 + 0.5);
        let h = (v / max) * (inner.height() - 14.0);
        let r = Rect::from_min_max(
            Pos2::new(cx - w / 2.0, inner.bottom() - h),
            Pos2::new(cx + w / 2.0, inner.bottom()),
        );
        if hovered == Some(i) {
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(cx, inner.center().y + 7.0),
                    eframe::egui::vec2(slot - 4.0, inner.height() + 22.0),
                ),
                4.0,
                Color32::from_white_alpha(8),
            );
        }
        if *v > 0.0 {
            let c = if hovered == Some(i) {
                color.linear_multiply(1.25)
            } else {
                color
            };
            if last_unfinished && i + 1 == items.len() {
                unfinished_bar(painter, r, c);
            } else {
                painter.rect_filled(r, 3.0, c);
            }
            painter.text(
                Pos2::new(cx, r.top() - 3.0),
                Align2::CENTER_BOTTOM,
                top,
                FontId::proportional(10.5),
                Color32::from_gray(200),
            );
        }
        painter.text(
            Pos2::new(cx, inner.bottom() + 4.0),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(10.5),
            Color32::from_gray(140),
        );
    }
    if let Some(i) = hovered {
        let cx = inner.left() + slot * (i as f32 + 0.5);
        let lines: Vec<(String, Color32)> = describe(i)
            .into_iter()
            .enumerate()
            .map(|(k, t)| {
                (
                    t,
                    if k == 0 {
                        Color32::from_gray(210)
                    } else {
                        Color32::WHITE
                    },
                )
            })
            .collect();
        hover_card(
            painter,
            rect,
            cx + w / 2.0 - 12.0 + 6.0,
            inner.top(),
            &lines,
        );
    }
}

/// A bar for a period still going on: faint, striped across, and outlined.
fn unfinished_bar(painter: &Painter, r: Rect, c: Color32) {
    painter.rect_filled(r, 3.0, c.gamma_multiply(0.22));
    let clip = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let gap = 6.0;
    let mut x0 = r.left() - r.height();
    while x0 < r.right() {
        clip.line_segment(
            [
                Pos2::new(x0, r.bottom()),
                Pos2::new(x0 + r.height(), r.top()),
            ],
            Stroke::new(1.5, c.gamma_multiply(0.7)),
        );
        x0 += gap;
    }
    painter.rect_stroke(
        r,
        3.0,
        Stroke::new(1.0, c),
        eframe::egui::StrokeKind::Inside,
    );
}

/// A time along a chart's axis, written out so it can't be read as metres:
/// "10 min", "1 h", "1 h 30".
fn axis_time(secs: u32) -> String {
    let (h, m) = (secs / 3600, (secs / 60) % 60);
    match (h, m) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

/// A named power curve: (name, colour, dashed, (seconds, watts) points).
pub type PowerCurveSeries<'a> = (&'a str, Color32, bool, Vec<(u32, f32)>);

/// Power curve on a logarithmic duration axis: `curves` are (name, colour,
/// dashed, points). Later curves are drawn over earlier ones, so a dashed
/// one after a solid one still shows where the two are the same.
pub fn power_curve(
    painter: &Painter,
    rect: Rect,
    curves: &[PowerCurveSeries],
    ftp: f32,
    bg: Color32,
    hover: Option<Pos2>,
) {
    painter.rect_filled(rect, 6.0, bg);
    let inner = rect.shrink2(eframe::egui::vec2(46.0, 26.0));
    let pts: Vec<f32> = curves
        .iter()
        .flat_map(|c| c.3.iter().map(|p| p.1))
        .collect();
    if pts.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Ride with a power meter or smart trainer to build your power curve",
            FontId::proportional(13.0),
            Color32::from_gray(140),
        );
        return;
    }
    let (t0, t1) = (5f32.ln(), 7200f32.ln());
    let x = |s: u32| inner.left() + ((s as f32).ln() - t0) / (t1 - t0) * inner.width();
    let pmax = pts.iter().copied().fold(ftp * 1.2, f32::max) * 1.08;
    let y = |w: f32| inner.bottom() - (w / pmax).clamp(0.0, 1.0) * inner.height();
    let grid = Color32::from_white_alpha(22);
    for (s, label) in [
        (5, "5 s"),
        (60, "1 min"),
        (300, "5 min"),
        (1200, "20 min"),
        (3600, "1 h"),
        (7200, "2 h"),
    ] {
        painter.line_segment(
            [
                Pos2::new(x(s), inner.top()),
                Pos2::new(x(s), inner.bottom()),
            ],
            Stroke::new(1.0, grid),
        );
        painter.text(
            Pos2::new(x(s), inner.bottom() + 4.0),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(11.0),
            Color32::from_gray(150),
        );
    }
    let step = if pmax > 800.0 { 200.0 } else { 100.0 };
    let mut w = step;
    while w < pmax {
        painter.line_segment(
            [
                Pos2::new(inner.left(), y(w)),
                Pos2::new(inner.right(), y(w)),
            ],
            Stroke::new(1.0, grid),
        );
        painter.text(
            Pos2::new(inner.left() - 6.0, y(w)),
            Align2::RIGHT_CENTER,
            format!("{w:.0}"),
            FontId::proportional(11.0),
            Color32::from_gray(150),
        );
        w += step;
    }
    painter.line_segment(
        [
            Pos2::new(inner.left(), y(ftp)),
            Pos2::new(inner.right(), y(ftp)),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(70)),
    );
    painter.text(
        Pos2::new(inner.right(), y(ftp) - 3.0),
        Align2::RIGHT_BOTTOM,
        format!("FTP {ftp:.0} W"),
        FontId::proportional(11.0),
        crate::theme::measure::POWER,
    );
    let draw = |line: Vec<Pos2>, col: Color32, dashed: bool| {
        if dashed {
            painter.extend(Shape::dashed_line(&line, Stroke::new(2.0, col), 7.0, 5.0));
        } else {
            // A little wider, so it edges a dashed line drawn over it.
            painter.add(Shape::line(line, Stroke::new(3.0, col)));
        }
    };
    for (_, col, dashed, points) in curves {
        if points.len() > 1 {
            let line: Vec<Pos2> = points.iter().map(|&(s, w)| Pos2::new(x(s), y(w))).collect();
            draw(line, *col, *dashed);
        }
        for &(s, w) in points {
            let r = if *dashed { 2.2 } else { 3.0 };
            painter.circle_filled(Pos2::new(x(s), y(w)), r, *col);
        }
    }
    // The key: a short stretch of each line, then its name.
    let mut lx = inner.left();
    for (name, col, dashed, _) in curves {
        let ly = rect.top() + 13.0;
        draw(
            vec![Pos2::new(lx, ly), Pos2::new(lx + 24.0, ly)],
            *col,
            *dashed,
        );
        let r = painter.text(
            Pos2::new(lx + 30.0, ly),
            Align2::LEFT_CENTER,
            *name,
            FontId::proportional(12.0),
            *col,
        );
        lx = r.right() + 18.0;
    }
    // Under the pointer: the nearest duration, each curve's best there.
    let Some(at) = hover.filter(|p| inner.expand(12.0).contains(*p)) else {
        return;
    };
    let Some(secs) = crate::progress::CURVE_SECS
        .iter()
        .copied()
        .filter(|s| curves.iter().any(|c| c.3.iter().any(|p| p.0 == *s)))
        .min_by(|a, b| (x(*a) - at.x).abs().total_cmp(&(x(*b) - at.x).abs()))
    else {
        return;
    };
    let px = x(secs);
    painter.line_segment(
        [Pos2::new(px, inner.top()), Pos2::new(px, inner.bottom())],
        Stroke::new(1.0, Color32::from_white_alpha(90)),
    );
    let mut lines = vec![(duration_label(secs), Color32::from_gray(200))];
    for (name, col, _, points) in curves {
        if let Some(&(_, w)) = points.iter().find(|p| p.0 == secs) {
            painter.circle_filled(Pos2::new(px, y(w)), 5.0, *col);
            let share = if ftp > 0.0 {
                format!(" · {:.0}% FTP", w / ftp * 100.0)
            } else {
                String::new()
            };
            lines.push((format!("{name}: {w:.0} W{share}"), *col));
        }
    }
    hover_card(painter, rect, px, inner.top() + 4.0, &lines);
}

/// The label a chart shows by the pointer: its lines in a small dark
/// card beside the vertical line at `x`, on whichever side has room in
/// `bounds`, its top at `top`.
pub fn hover_card(painter: &Painter, bounds: Rect, x: f32, top: f32, lines: &[(String, Color32)]) {
    let font = FontId::proportional(12.5);
    let galleys: Vec<_> = lines
        .iter()
        .map(|(t, c)| painter.layout_no_wrap(t.clone(), font.clone(), *c))
        .collect();
    let w = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max) + 20.0;
    let h = galleys.iter().map(|g| g.size().y + 3.0).sum::<f32>() + 14.0;
    let left = if x + 12.0 + w < bounds.right() {
        x + 12.0
    } else {
        (x - 12.0 - w).max(bounds.left())
    };
    let card = Rect::from_min_size(Pos2::new(left, top), eframe::egui::vec2(w, h));
    painter.rect_filled(card, 8.0, Color32::from_rgba_unmultiplied(20, 22, 28, 238));
    painter.rect_stroke(
        card,
        8.0,
        Stroke::new(1.0, Color32::from_white_alpha(30)),
        eframe::egui::StrokeKind::Inside,
    );
    let mut ty = card.top() + 7.0;
    for g in galleys {
        let gh = g.size().y;
        painter.galley(Pos2::new(card.left() + 10.0, ty), g, Color32::WHITE);
        ty += gh + 3.0;
    }
}

/// The thin line a chart draws at the pointer, from `top` to `bottom`.
fn hover_line(painter: &Painter, x: f32, top: f32, bottom: f32) {
    painter.line_segment(
        [Pos2::new(x, top), Pos2::new(x, bottom)],
        Stroke::new(1.0, Color32::from_white_alpha(90)),
    );
}

/// "5 seconds", "1 minute", "20 minutes", "1 hour" and so on.
fn duration_label(secs: u32) -> String {
    match secs {
        s if s < 60 => format!("{s} seconds"),
        60 => "1 minute".to_string(),
        s if s < 3600 => format!("{} minutes", s / 60),
        3600 => "1 hour".to_string(),
        s => format!("{} hours", s / 3600),
    }
}

/// Step line of FTP over time.
/// `hover`: the pointer, if over the chart (the label gives that day's FTP).
pub fn ftp_history(
    painter: &Painter,
    rect: Rect,
    entries: &[crate::progress::FtpEntry],
    today: chrono::NaiveDate,
    bg: Color32,
    hover: Option<Pos2>,
) {
    painter.rect_filled(rect, 6.0, bg);
    if entries.is_empty() {
        return;
    }
    let inner = rect.shrink2(eframe::egui::vec2(46.0, 24.0));
    // From a little before the first entry (a fortnight at least shown).
    let from = entries[0].date.min(today - chrono::Duration::days(14));
    let first = from - chrono::Duration::days(((today - from).num_days() / 30).max(2));
    let span = (today - first).num_days().max(1) as f32;
    let x =
        |d: chrono::NaiveDate| inner.left() + (d - first).num_days() as f32 / span * inner.width();
    let lo = entries.iter().map(|e| e.ftp).fold(f32::MAX, f32::min) * 0.9;
    let hi = entries.iter().map(|e| e.ftp).fold(0.0f32, f32::max) * 1.08;
    let y = |f: f32| inner.bottom() - (f - lo) / (hi - lo).max(1.0) * inner.height();
    let col = crate::theme::measure::POWER;
    let mut pts = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if i > 0 {
            pts.push(Pos2::new(x(e.date), y(entries[i - 1].ftp)));
        }
        pts.push(Pos2::new(x(e.date), y(e.ftp)));
    }
    pts.push(Pos2::new(x(today), y(entries[entries.len() - 1].ftp)));
    painter.add(Shape::line(pts, Stroke::new(2.0, col)));
    for e in entries {
        let p = Pos2::new(x(e.date), y(e.ftp));
        painter.circle_filled(p, 3.5, col);
        // Beside the point, clear of the step line through it.
        painter.text(
            p + eframe::egui::vec2(6.0, -5.0),
            Align2::LEFT_BOTTOM,
            format!("{:.0}", e.ftp),
            FontId::proportional(11.0),
            Color32::from_gray(210),
        );
    }
    painter.text(
        Pos2::new(inner.left(), inner.bottom() + 4.0),
        Align2::LEFT_TOP,
        crate::text::short_date(first),
        FontId::proportional(11.0),
        Color32::from_gray(140),
    );
    painter.text(
        Pos2::new(inner.right(), inner.bottom() + 4.0),
        Align2::RIGHT_TOP,
        "today",
        FontId::proportional(11.0),
        Color32::from_gray(140),
    );
    // Under the pointer: the FTP that day, and the change made on it.
    if let Some(at) = hover.filter(|p| rect.contains(*p)) {
        let t = ((at.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
        let day = first + chrono::Duration::days((t * span).round() as i64);
        let k = entries.iter().rposition(|e| e.date <= day);
        let px = x(day);
        hover_line(painter, px, inner.top(), inner.bottom());
        let mut lines = vec![(crate::text::long_date(day), Color32::from_gray(210))];
        match k {
            Some(k) => {
                let f = entries[k].ftp;
                painter.circle_filled(Pos2::new(px, y(f)), 4.0, col);
                if entries[k].date == day && k > 0 {
                    lines.push((format!("FTP {:.0} → {f:.0} W", entries[k - 1].ftp), col));
                } else {
                    lines.push((format!("FTP {f:.0} W"), col));
                }
            }
            None => lines.push(("No FTP set yet".to_string(), Color32::from_gray(160))),
        }
        hover_card(painter, rect, px, inner.top(), &lines);
    }
}

/// Colour for a cadence target: green within 5 rpm of it, amber further off,
/// dim when there is no cadence reading.
pub fn cadence_colour(live: Option<f32>, target: f32) -> Color32 {
    match live {
        Some(c) if (c - target).abs() <= 5.0 => theme::GOOD,
        Some(_) => theme::WARN,
        None => theme::TEXT_DIM,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_power_line_breaks_where_a_step_was_skipped() {
        // Seconds 0-9, a skip from 10 s to 120 s, then 120-124 and another
        // skip to 300 s.
        let mut p: Vec<(f32, f32)> = (0..10).map(|t| (t as f32 + 0.02, 100.0)).collect();
        p.extend((0..5).map(|t| (120.0 + t as f32, 150.0)));
        p.push((300.0, 90.0));
        let runs: Vec<_> = super::power_runs(&p).map(|r| r.len()).collect();
        assert_eq!(runs, vec![10, 5, 1]);
        assert_eq!(super::power_runs(&[]).count(), 0);
    }

    #[test]
    fn axis_times_read_as_times() {
        assert_eq!(super::axis_time(600), "10 min");
        assert_eq!(super::axis_time(3600), "1 h");
        assert_eq!(super::axis_time(5400), "1 h 30");
    }

    use super::*;

    #[test]
    fn grade_colours_run_from_blue_to_red() {
        let down = grade_color(-8.0);
        let flat = grade_color(0.0);
        let steep = grade_color(8.0);
        assert!(down.b() > down.r() && down.b() > down.g());
        assert!(flat.g() > flat.r() && flat.g() > flat.b());
        assert!(steep.r() > steep.g() && steep.r() > steep.b());
        // Out-of-range gradients clamp to the ends of the scale.
        assert_eq!(grade_color(-40.0), grade_color(-8.0));
        assert_eq!(grade_color(40.0), grade_color(13.0));
    }

    #[test]
    fn zones() {
        let by_max = HrZones::from_max(190.0);
        assert_eq!(by_max.zone(80.0), 0);
        assert_eq!(by_max.zone(120.0), 1); // 63%
        assert_eq!(by_max.zone(160.0), 3); // 84%
        assert_eq!(by_max.zone(185.0), 4);
        assert_eq!(by_max.range(4), (171.0, 190.0));
        // Threshold 165 bpm: Z2 from 114, Z3 from 139, Z4 from 157, Z5 from 175.
        let by_lthr = HrZones::from_threshold(165.0, 190.0);
        assert_eq!(by_lthr.zone(110.0), 0);
        assert_eq!(by_lthr.zone(120.0), 1);
        assert_eq!(by_lthr.zone(150.0), 2);
        assert_eq!(by_lthr.zone(165.0), 3);
        assert_eq!(by_lthr.zone(180.0), 4);
        assert_eq!(by_lthr.range(4).1, 190.0);
        assert_eq!(power_zone(0.5), 0);
        assert_eq!(power_zone(0.88), 2);
        assert_eq!(power_zone(1.0), 3);
        assert_eq!(power_zone(1.5), 5);
        assert_eq!(power_zone(1.51), 6);
        // FTP 245: no watt left out, every watt in the zone the ride counts.
        let zones = power_zone_watts(245.0);
        assert_eq!(zones[0], (0, Some(137)));
        assert_eq!(zones[1], (138, Some(186)));
        assert_eq!(zones[5], (297, Some(369)));
        assert_eq!(zones[6], (370, None));
        for ftp in [100.0, 200.0, 245.0, 250.0, 333.0] {
            let zones = power_zone_watts(ftp);
            for z in 0..6 {
                assert_eq!(zones[z].1.unwrap() + 1, zones[z + 1].0);
            }
            for (z, (lo, hi)) in zones.into_iter().enumerate() {
                assert_eq!(power_zone(lo as f32 / ftp), z, "ftp {ftp} zone {z}");
                if let Some(hi) = hi {
                    assert_eq!(power_zone(hi as f32 / ftp), z, "ftp {ftp} zone {z}");
                }
            }
        }
        // Same thresholds as the zone colours.
        for f in [0.3, 0.6, 0.8, 0.95, 1.1, 1.3, 1.8] {
            assert_eq!(
                zone_name(f),
                [
                    "Z1 Recovery",
                    "Z2 Endurance",
                    "Z3 Tempo",
                    "Z4 Threshold",
                    "Z5 VO2 max",
                    "Z6 Anaerobic",
                    "Z7 Neuromuscular"
                ][power_zone(f)]
            );
        }
    }
}
