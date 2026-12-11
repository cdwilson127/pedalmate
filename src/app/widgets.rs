//! Small pieces of interface the screens share: icons and buttons, tabs,
//! list rows, segmented choices, the date picker, number fields, tiles
//! and power zones.

use super::*;

/// Icons are painted as shapes so they never depend on installed fonts.
#[derive(Clone, Copy)]
pub(super) enum Icon {
    Left,
    Right,
    Play,
    Pause,
    Check,
    UTurn,
}

pub(super) fn paint_icon(painter: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let (x0, x1, y0, y1, cx, cy) = (
        r.left(),
        r.right(),
        r.top(),
        r.bottom(),
        r.center().x,
        r.center().y,
    );
    let tri = |pts: Vec<Pos2>| egui::Shape::convex_polygon(pts, c, Stroke::NONE);
    let w = (r.width() * 0.18).max(1.5);
    match icon {
        Icon::Left => {
            painter.add(tri(vec![
                Pos2::new(x1 - 2.0, y0 + 1.0),
                Pos2::new(x1 - 2.0, y1 - 1.0),
                Pos2::new(x0 + 2.0, cy),
            ]));
        }
        Icon::Right | Icon::Play => {
            painter.add(tri(vec![
                Pos2::new(x0 + 2.0, y0 + 1.0),
                Pos2::new(x1 - 2.0, cy),
                Pos2::new(x0 + 2.0, y1 - 1.0),
            ]));
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x0 + 2.0, y0 + 1.0), Pos2::new(cx - 1.5, y1 - 1.0)),
                1.0,
                c,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(cx + 1.5, y0 + 1.0), Pos2::new(x1 - 2.0, y1 - 1.0)),
                1.0,
                c,
            );
        }
        Icon::Check => {
            let pts = vec![
                Pos2::new(x0 + 1.0, cy),
                Pos2::new(cx - 1.0, y1 - 2.0),
                Pos2::new(x1 - 1.0, y0 + 2.0),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(w, c)));
        }
        Icon::UTurn => {
            // Up the left side, over the top and down the right, with an
            // arrowhead pointing down.
            let pts = vec![
                Pos2::new(x0 + 3.0, y1 - 1.0),
                Pos2::new(x0 + 3.0, y0 + 5.0),
                Pos2::new(cx, y0 + 1.5),
                Pos2::new(x1 - 3.0, y0 + 5.0),
                Pos2::new(x1 - 3.0, cy + 1.0),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(w, c)));
            painter.add(tri(vec![
                Pos2::new(x1 - 6.5, cy),
                Pos2::new(x1 + 0.5, cy),
                Pos2::new(x1 - 3.0, y1),
            ]));
        }
    }
}

/// A button with a painted icon and optional text and fill colour.
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    text: &str,
    fill: Option<Color32>,
) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let pad = ui.spacing().button_padding;
    let icon_w = galley.size().y.max(12.0) * 0.8;
    let gap = if text.is_empty() { 0.0 } else { 6.0 };
    let size = Vec2::new(
        pad.x * 2.0 + icon_w + gap + galley.size().x,
        (pad.y * 2.0 + galley.size().y).max(ui.spacing().interact_size.y),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let vis = ui.style().interact(&resp);
        let bg = match fill {
            Some(f) if resp.hovered() => f.gamma_multiply(1.2),
            Some(f) => f,
            None => vis.weak_bg_fill,
        };
        ui.painter().rect(
            rect,
            vis.corner_radius,
            bg,
            vis.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let c = if fill.is_some() {
            Color32::WHITE
        } else {
            vis.text_color()
        };
        // A forward arrow follows its word ("Later ▸"), so it never reads
        // as the play sign of a Ride button beside it.
        let trailing = matches!(icon, Icon::Right) && !text.is_empty();
        let (icon_x, text_x) = if trailing {
            let tx = rect.left() + pad.x;
            (tx + galley.size().x + gap + icon_w / 2.0, tx)
        } else {
            let ix = rect.left() + pad.x + icon_w / 2.0;
            (ix, ix + icon_w / 2.0 + gap)
        };
        let ir = Rect::from_center_size(Pos2::new(icon_x, rect.center().y), Vec2::splat(icon_w));
        paint_icon(ui.painter(), ir, icon, c);
        ui.painter().galley_with_override_text_color(
            Pos2::new(text_x, rect.center().y - galley.size().y / 2.0),
            galley,
            c,
        );
    }
    resp
}

/// A tab in the top bar: plain text, with an accent bar under the open one.
pub(super) fn nav_tab(
    ui: &mut egui::Ui,
    selected: bool,
    text: &str,
    compact: bool,
) -> egui::Response {
    let font = if selected {
        theme::semibold(14.0)
    } else {
        theme::medium(14.0)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let pad = if compact { 14.0 } else { 24.0 };
    let size = galley.size() + Vec2::new(pad, 12.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let color = if selected {
            Color32::WHITE
        } else if resp.hovered() {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        };
        if resp.hovered() && !selected {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(10));
        }
        ui.painter().galley_with_override_text_color(
            rect.center() - galley.size() / 2.0,
            galley,
            color,
        );
        if selected {
            let bar = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.bottom() + 6.5),
                Vec2::new(rect.width() - pad + 4.0, 3.0),
            );
            ui.painter()
                .with_clip_rect(ui.ctx().content_rect())
                .rect_filled(bar, CornerRadius::same(2), ACCENT);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row in a list that fills the width: a stripe of colour, a name, and
/// details set quieter on the right.
pub(super) fn list_row(
    ui: &mut egui::Ui,
    selected: bool,
    name: &str,
    meta: &str,
    colour: Color32,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(8), theme::CARD_HI);
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(9));
        }
        let stripe = Rect::from_center_size(
            Pos2::new(rect.left() + 7.0, rect.center().y),
            Vec2::new(3.0, if selected { 18.0 } else { 12.0 }),
        );
        p.rect_filled(
            stripe,
            CornerRadius::same(2),
            if selected {
                colour
            } else {
                colour.gamma_multiply(0.6)
            },
        );
        let m = p.text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            meta,
            theme::regular(12.0),
            if selected {
                theme::TEXT
            } else {
                theme::TEXT_FAINT
            },
        );
        // The name gives way to the details when the list is narrow.
        p.with_clip_rect(Rect::from_min_max(
            rect.min,
            Pos2::new(m.left() - 8.0, rect.bottom()),
        ))
        .text(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            if selected {
                theme::medium(13.5)
            } else {
                theme::regular(13.5)
            },
            if selected {
                Color32::WHITE
            } else {
                theme::TEXT
            },
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The one control for picking one of a few short choices (two to five):
/// a grey track with the chosen one in orange. Returns whether the choice
/// changed. Each option: value, label, hover text (may be empty).
pub(super) fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str, &str)],
) -> bool {
    segmented_some(ui, value, options, |_| true)
}

/// `segmented`, with some options greyed out (`allowed` false): shown, but
/// not picked by a click.
pub(super) fn segmented_some<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str, &str)],
    allowed: impl Fn(&T) -> bool,
) -> bool {
    let picked: Vec<bool> = options.iter().map(|o| *value == o.0).collect();
    let clicked = segment_row(ui, options, &picked, &allowed);
    match clicked {
        Some(i) if !picked[i] => {
            *value = options[i].0;
            true
        }
        _ => false,
    }
}

/// The same track for choosing several (days of the week): each option
/// turns on and off by itself. Returns whether any changed.
pub(super) fn segmented_many(ui: &mut egui::Ui, on: &mut [bool], labels: &[&str]) -> bool {
    let options: Vec<(usize, &str, &str)> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| (i, *l, ""))
        .collect();
    match segment_row(ui, &options, on, &|_| true) {
        Some(i) => {
            on[i] = !on[i];
            true
        }
        None => false,
    }
}

/// The track of `segmented`: paints the options with the `lit` ones in
/// orange and returns the one clicked.
fn segment_row<T>(
    ui: &mut egui::Ui,
    options: &[(T, &str, &str)],
    lit: &[bool],
    allowed: &dyn Fn(&T) -> bool,
) -> Option<usize> {
    let font = theme::medium(13.0);
    let galleys: Vec<_> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap(o.1.to_string(), font.clone(), Color32::WHITE)
        })
        .collect();
    let h = ui.spacing().interact_size.y;
    // Less space around each label where the row would not fit.
    let text: f32 = galleys.iter().map(|g| g.size().x).sum();
    let n = options.len().max(1) as f32;
    let pad = ((ui.available_width() - 6.0 - text) / n).clamp(8.0, 22.0);
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad).collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let (rect, track) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    let enabled = ui.is_enabled();
    ui.painter().rect(
        rect,
        CornerRadius::same(9),
        theme::TRACK,
        Stroke::new(1.0, Color32::from_white_alpha(12)),
        egui::StrokeKind::Inside,
    );
    let mut clicked = None;
    let mut x = rect.left() + 3.0;
    for (i, (o, galley)) in options.iter().zip(galleys).enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(x, rect.top() + 3.0),
            Vec2::new(widths[i], h - 6.0),
        );
        x += widths[i];
        let open = enabled && allowed(&o.0);
        let sense = if open { Sense::click() } else { Sense::hover() };
        let mut resp = ui.interact(r, track.id.with(("segment", i)), sense);
        if !o.2.is_empty() {
            resp = resp.on_hover_text(o.2);
        }
        if open {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
        let on = lit[i];
        let color = if !enabled || (!open && !on) {
            if on {
                theme::TEXT_DIM
            } else {
                Color32::from_gray(78)
            }
        } else if on {
            Color32::WHITE
        } else if resp.hovered() {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        };
        if on {
            ui.painter().rect_filled(
                r,
                CornerRadius::same(7),
                if enabled {
                    theme::CHOSEN
                } else {
                    Color32::from_rgb(58, 64, 82)
                },
            );
        } else if open && resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(7), Color32::from_white_alpha(10));
        }
        ui.painter().galley_with_override_text_color(
            r.center() - galley.size() / 2.0,
            galley,
            color,
        );
    }
    clicked
}

/// A checkbox with an outline, so one that is off still shows.
pub(super) fn checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.scope(|ui| {
        theme::outline_marks(ui.visuals_mut());
        ui.checkbox(checked, text)
    })
    .inner
}

/// A radio button for a choice whose options are sentences (where
/// `segmented` would be too wide), with an outline so an unpicked one
/// shows.
pub(super) fn radio_value<T: PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    alternative: T,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.scope(|ui| {
        theme::outline_marks(ui.visuals_mut());
        ui.radio_value(current, alternative, text)
    })
    .inner
}

/// Paint `text` as a QR code with `px`-sized modules on a white card.
pub(super) fn qr_code(ui: &mut egui::Ui, text: &str, px: f32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return;
    };
    let n = code.width();
    let quiet = 3;
    let size = (n + 2 * quiet) as f32 * px;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, Color32::WHITE);
    for (i, c) in code.to_colors().iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let (x, y) = ((i % n + quiet) as f32, (i / n + quiet) as f32);
            painter.rect_filled(
                Rect::from_min_size(rect.min + Vec2::new(x * px, y * px), Vec2::splat(px)),
                0.0,
                Color32::BLACK,
            );
        }
    }
}

/// A gap in metres as ("35", "m ahead"), or ("115", "ft ahead").
pub(super) fn gap_text(gap: f64, units: Units) -> (String, String) {
    let side = if gap >= 0.0 { "ahead" } else { "behind" };
    let feet = units.height(gap.abs());
    if units.imperial() && feet < 1000.0 {
        (format!("{feet:.0}"), format!("ft {side}"))
    } else if units.imperial() || gap.abs() >= 1000.0 {
        (
            format!("{:.2}", units.distance(gap.abs())),
            format!("{} {side}", units.distance_unit()),
        )
    } else {
        (format!("{:.0}", gap.abs()), format!("m {side}"))
    }
}

pub(super) fn date_picker(ui: &mut egui::Ui, date: &mut NaiveDate) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if icon_button(ui, Icon::Left, "", None)
            .on_hover_text("Previous day")
            .clicked()
        {
            *date -= Duration::days(1);
            changed = true;
        }
        fixed_value(
            ui,
            118.0,
            RichText::new(text::short_date(*date)).font(theme::medium(13.0)),
        );
        if icon_button(ui, Icon::Right, "", None)
            .on_hover_text("Next day")
            .clicked()
        {
            *date += Duration::days(1);
            changed = true;
        }
        if ui.small_button("Today").clicked() {
            *date = Local::now().date_naive();
            changed = true;
        }
    });
    changed
}

pub(crate) fn secs_edit(ui: &mut egui::Ui, secs: &mut u32) -> bool {
    ui.add(
        egui::DragValue::new(secs)
            .range(5..=4 * 3600)
            .speed(5.0)
            .custom_formatter(|v, _| text::duration(v as f32))
            .custom_parser(|s| {
                let parts: Vec<&str> = s.trim().split(':').collect();
                match parts.as_slice() {
                    [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
                    [v] => {
                        let v = v.trim_end_matches('s');
                        if let Some(m) = v.strip_suffix('m') {
                            Some(m.parse::<f64>().ok()? * 60.0)
                        } else {
                            v.parse().ok()
                        }
                    }
                    _ => None,
                }
            }),
    )
    .changed()
}

pub(crate) fn pct_edit(ui: &mut egui::Ui, frac: &mut f32) -> bool {
    let mut pct = *frac * 100.0;
    let changed = ui
        .add(
            egui::DragValue::new(&mut pct)
                .range(0.0..=300.0)
                .speed(1.0)
                .suffix("%")
                .max_decimals(0),
        )
        .changed();
    if changed {
        *frac = pct / 100.0;
    }
    changed
}

/// A step's cadence target in rpm; 0 ("any rpm") means none.
pub(crate) fn cadence_edit(ui: &mut egui::Ui, cadence: &mut Option<u32>) -> bool {
    let mut rpm = cadence.unwrap_or(0);
    let changed = ui
        .add(
            egui::DragValue::new(&mut rpm)
                .range(0..=200)
                .speed(1.0)
                .custom_formatter(|v, _| {
                    if v < 1.0 {
                        "any rpm".into()
                    } else {
                        format!("{v:.0} rpm")
                    }
                })
                .custom_parser(|s| {
                    let s = s.trim().trim_end_matches("rpm").trim();
                    if s.is_empty() || s == "-" || s.eq_ignore_ascii_case("any") {
                        Some(0.0)
                    } else {
                        s.parse().ok()
                    }
                }),
        )
        .on_hover_text("Target cadence for this step (0 = no target)")
        .changed();
    if changed {
        *cadence = (rpm > 0).then_some(rpm);
    }
    changed
}

/// A dashboard tile: caption, a big number with its unit in the measure's
/// colour, and a stripe of that colour down the left edge.
pub(super) fn tile(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    value: &str,
    unit: &str,
    accent: Color32,
) {
    theme::card(painter, rect, 12.0);
    painter.rect_filled(
        Rect::from_min_max(
            rect.left_top() + Vec2::new(0.0, 12.0),
            rect.left_bottom() + Vec2::new(3.0, -12.0),
        ),
        CornerRadius::same(2),
        accent,
    );
    theme::caption(
        painter,
        rect.left_top() + Vec2::new(16.0, 10.0),
        Align2::LEFT_TOP,
        label,
        theme::TEXT_DIM,
    );
    // theme::NO_VALUE while nothing is coming in: grey, unit dimmed.
    theme::value_or_none(
        painter,
        rect.left_bottom() + Vec2::new(14.0, -4.0),
        (value != theme::NO_VALUE).then_some(value),
        unit,
        (rect.height() * 0.52).min(rect.width() * 0.34),
        accent,
    );
}

pub(super) use charts::POWER_ZONE_NAMES;

pub(super) fn power_zone_color(z: usize) -> Color32 {
    charts::zone_color(charts::ZONE_MIDDLES[z.min(6)])
}

/// Time in power and heart rate zones as labelled bars, filling the width
/// they are given.
pub(super) fn zone_breakdown(ui: &mut egui::Ui, s: &Summary) {
    let rows = |ui: &mut egui::Ui,
                title: &str,
                secs: &[f32],
                names: &[&str],
                color: &dyn Fn(usize) -> Color32| {
        let total: f32 = secs.iter().sum();
        if total <= 0.0 {
            return;
        }
        ui.label(
            RichText::new(title)
                .font(theme::medium(13.0))
                .color(theme::TEXT_DIM),
        );
        ui.add_space(2.0);
        for (i, sec) in secs.iter().enumerate() {
            let (row, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
            let p = ui.painter();
            let (name_w, value_w) = (104.0, 104.0);
            p.text(
                Pos2::new(row.left(), row.center().y),
                Align2::LEFT_CENTER,
                names[i],
                theme::regular(13.0),
                theme::TEXT,
            );
            let bar = Rect::from_min_max(
                Pos2::new(row.left() + name_w, row.center().y - 5.0),
                Pos2::new(
                    (row.right() - value_w).max(row.left() + name_w + 20.0),
                    row.center().y + 5.0,
                ),
            );
            p.rect_filled(bar, 3.0, Color32::from_white_alpha(14));
            if *sec > 0.0 {
                p.rect_filled(
                    Rect::from_min_size(
                        bar.min,
                        Vec2::new((bar.width() * sec / total).max(3.0), bar.height()),
                    ),
                    3.0,
                    color(i),
                );
            }
            p.text(
                Pos2::new(row.right(), row.center().y),
                Align2::RIGHT_CENTER,
                format!("{}  ·  {:.0}%", text::total(*sec), sec / total * 100.0),
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
        }
        ui.add_space(8.0);
    };
    rows(
        ui,
        "Time in power zones",
        &s.power_zones,
        &POWER_ZONE_NAMES,
        &power_zone_color,
    );
    rows(
        ui,
        "Time in heart rate zones",
        &s.hr_zones,
        &charts::HR_ZONE_NAMES,
        &charts::hr_zone_color,
    );
}

/// A ride's figures as small tiles side by side, as many to a row as fit,
/// each a faint label over its value.
pub(super) fn stat_tiles(ui: &mut egui::Ui, items: &[(&str, String, Color32)]) {
    let gap = 8.0;
    let width = ui.available_width();
    let per_row = ((width + gap) / (118.0 + gap))
        .floor()
        .clamp(1.0, items.len().max(1) as f32) as usize;
    let w = (width - gap * (per_row - 1) as f32) / per_row as f32;
    for row in items.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, colour) in row {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 60.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(10), theme::WELL);
                p.text(
                    r.left_top() + Vec2::new(12.0, 10.0),
                    Align2::LEFT_TOP,
                    *label,
                    theme::regular(11.5),
                    theme::TEXT_FAINT,
                );
                p.text(
                    r.left_bottom() + Vec2::new(12.0, -9.0),
                    Align2::LEFT_BOTTOM,
                    value,
                    theme::semibold(19.0),
                    *colour,
                );
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
}

/// A card inside a window: a faint title over what `add` puts in it.
pub(super) fn inset_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let r = egui::Frame::new()
        .fill(theme::WELL)
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .font(theme::semibold(14.0))
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
            }
            add(ui)
        })
        .inner;
    ui.add_space(10.0);
    r
}

/// A space exactly `w` wide in a row, whatever is put in it: so a control
/// whose text changes (a value, a name, Pause and Resume) never moves the
/// ones after it. Its contents are centred in it.
pub(super) fn fixed_width<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    fixed_aligned(ui, w, egui::Align::Center, add)
}

/// As `fixed_width`, its contents from the left.
pub(super) fn fixed_left<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    fixed_aligned(ui, w, egui::Align::Min, add)
}

fn fixed_aligned<R>(
    ui: &mut egui::Ui,
    w: f32,
    align: egui::Align,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let h = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center).with_main_align(align)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child)
}

/// A value shown in a space `w` wide (see `fixed_width`).
pub(super) fn fixed_value(
    ui: &mut egui::Ui,
    w: f32,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    fixed_width(ui, w, |ui| ui.label(text))
}

/// A menu whose button is `w` wide, its label cut short to fit, with the
/// same down arrow at its right as a drop-down list.
pub(super) fn fixed_menu<R>(
    ui: &mut egui::Ui,
    w: f32,
    label: impl Into<egui::WidgetText>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let h = ui.spacing().interact_size.y;
    use egui::AtomExt as _;
    let arrow = egui::Atom::paint(Vec2::splat(ui.spacing().icon_width), |ui, args| {
        // As egui's drop-down list draws its arrow.
        let r = Rect::from_center_size(
            args.rect.center(),
            Vec2::new(args.rect.width() * 0.7, args.rect.height() * 0.45),
        );
        ui.painter().add(egui::Shape::convex_polygon(
            vec![r.left_top(), r.right_top(), r.center_bottom()],
            args.fallback_text_color,
            Stroke::NONE,
        ));
    })
    .atom_grow(true)
    .atom_align(Align2::RIGHT_CENTER);
    let button = egui::Button::new((label.into(), arrow))
        .min_size(Vec2::new(w, h))
        .truncate();
    let (resp, inner) = fixed_width(ui, w, |ui| {
        egui::containers::menu::MenuButton::from_button(button).ui(ui, add)
    });
    egui::InnerResponse::new(inner.map(|i| i.inner), resp)
}

/// A big green button with a play sign: the way into a ride. Glass, like
/// the panels over the 3D view: green you can see a little through, with a
/// light edge.
pub(super) fn big_play_button(ui: &mut egui::Ui, text: &str, size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let alpha = if resp.is_pointer_button_down_on() {
            215
        } else if resp.hovered() {
            200
        } else {
            165
        };
        let fill = Color32::from_rgba_unmultiplied(40, 168, 94, alpha);
        p.rect_filled(rect, CornerRadius::same(14), fill);
        p.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(1.0, Color32::from_white_alpha(46)),
            egui::StrokeKind::Inside,
        );
        let font = theme::semibold(18.0);
        let galley = p.layout_no_wrap(text.to_string(), font, Color32::WHITE);
        let icon = 16.0;
        let gap = 10.0;
        let w = icon + gap + galley.size().x;
        let x = rect.center().x - w / 2.0;
        paint_icon(
            p,
            Rect::from_center_size(
                Pos2::new(x + icon / 2.0, rect.center().y),
                Vec2::splat(icon),
            ),
            Icon::Play,
            Color32::WHITE,
        );
        p.galley(
            Pos2::new(x + icon + gap, rect.center().y - galley.size().y / 2.0),
            galley,
            Color32::WHITE,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small keyboard drawn in faint lines, brighter under the pointer: the
/// sign for the keys' help.
/// The shortcuts card's id (open or not is kept under it).
const SHORTCUTS: &str = "ride-shortcuts";

pub(super) fn keyboard_icon(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 18.0), egui::Sense::click());
    let open: bool = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::unique(SHORTCUTS)))
        .unwrap_or(false);
    let colour = if resp.hovered() || open {
        theme::TEXT
    } else {
        theme::TEXT_FAINT
    };
    let body = Rect::from_center_size(rect.center(), Vec2::new(20.0, 13.0));
    let p = ui.painter();
    p.rect_stroke(
        body,
        2.5,
        egui::Stroke::new(1.2, colour),
        egui::StrokeKind::Inside,
    );
    // Two rows of keys, and the space bar.
    for (row, keys) in [(0.0, 5), (1.0, 4)] {
        let y = body.top() + 3.5 + row * 2.8;
        let w = 14.0;
        for k in 0..keys {
            let x = body.center().x - w / 2.0 + w * k as f32 / (keys - 1) as f32;
            p.rect_filled(
                Rect::from_center_size(egui::pos2(x, y), Vec2::splat(1.6)),
                0.3,
                colour,
            );
        }
    }
    p.line_segment(
        [
            egui::pos2(body.center().x - 4.5, body.bottom() - 3.2),
            egui::pos2(body.center().x + 4.5, body.bottom() - 3.2),
        ],
        egui::Stroke::new(1.4, colour),
    );
    resp
}

/// A small "?" in a circle: hovering it shows `text`, an explanation kept
/// out of the way until it is wanted.
pub(super) fn help_tip(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let colour = if resp.hovered() {
        theme::TEXT
    } else {
        theme::TEXT_FAINT
    };
    let p = ui.painter();
    p.circle_stroke(rect.center(), 7.0, Stroke::new(1.2, colour));
    p.text(
        rect.center() + Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        "?",
        theme::semibold(10.5),
        colour,
    );
    resp.on_hover_ui(|ui| {
        ui.set_max_width(340.0);
        ui.label(text);
    })
}

/// What the ride just finished earned, kept while the finish window is open.
pub(super) struct FinishXp {
    pub gained: u64,
    /// Total XP before the ride.
    pub before: u64,
    /// When the window first showed it (egui time), to time the bar.
    pub shown_at: Option<f64>,
    /// What the XP was for, line by line (the awards are listed apart).
    pub lines: Vec<(&'static str, u64)>,
    /// Awards this ride earned: the award and its bonus XP.
    pub awards: Vec<&'static crate::awards::Award>,
    /// What the ride's level and awards opened in the Garage.
    pub unlocked: Vec<(crate::catalogue::Kind, &'static crate::catalogue::Item)>,
}

impl FinishXp {
    /// What a ride just saved earned: the totals before and after, the
    /// ride's own lines, and whatever else it tipped over (a weekly goal,
    /// a challenge, new awards).
    pub fn new(
        before: &crate::earn::Progress,
        after: &crate::earn::Progress,
        ride: &Summary,
        prev: Option<NaiveDate>,
    ) -> FinishXp {
        let mut lines: Vec<(&'static str, u64)> = crate::xp::ride_breakdown_after(ride, prev)
            .lines
            .iter()
            .map(|l| (l.label, l.xp))
            .collect();
        for (label, a, b) in [
            ("Weekly goal", after.goal_xp, before.goal_xp),
            ("Monthly challenge", after.challenge_xp, before.challenge_xp),
        ] {
            if a > b {
                lines.push((label, a - b));
            }
        }
        FinishXp {
            gained: after.total_xp.saturating_sub(before.total_xp),
            before: before.total_xp,
            shown_at: None,
            lines,
            awards: after.new_since(before).map(|e| e.award).collect(),
            unlocked: crate::catalogue::newly_open(
                &crate::catalogue::Reach::of(before),
                &crate::catalogue::Reach::of(after),
            ),
        }
    }
}

/// A level card: the level, a bar to the next one, and what is left. `note`
/// goes under the bar and `right` at the top right.
pub(super) fn level_card(
    ui: &mut egui::Ui,
    st: crate::xp::Standing,
    title: &str,
    right: &str,
    note: &str,
    fill: Color32,
) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(14), fill);
    let inner = r.shrink2(Vec2::new(16.0, 12.0));
    p.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        title,
        theme::semibold(26.0),
        ACCENT,
    );
    p.text(
        inner.right_top() + Vec2::new(0.0, 6.0),
        Align2::RIGHT_TOP,
        right,
        theme::medium(14.0),
        theme::TEXT_DIM,
    );
    let bar = Rect::from_min_size(
        Pos2::new(inner.left(), inner.top() + 44.0),
        Vec2::new(inner.width(), 10.0),
    );
    let track = if fill == theme::WELL {
        theme::CARD_HI
    } else {
        theme::WELL
    };
    p.rect_filled(bar, CornerRadius::same(5), track);
    if st.fraction() > 0.0 {
        let w = (bar.width() * st.fraction()).max(10.0);
        p.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(w, bar.height())),
            CornerRadius::same(5),
            ACCENT,
        );
    }
    p.text(
        inner.left_bottom(),
        Align2::LEFT_BOTTOM,
        note,
        theme::regular(13.0),
        theme::TEXT_DIM,
    );
}

/// The finish window's XP: "+N XP" and a bar that fills over under a second,
/// rolling over into the next level when the ride earned one.
pub(super) fn finish_xp_card(
    ui: &mut egui::Ui,
    fx: &mut FinishXp,
    icons: &mut super::garage::Icons,
    settings: &crate::store::Settings,
) {
    use crate::xp::{fmt_xp, Standing};
    let now = ui.ctx().input(|i| i.time);
    let t0 = *fx.shown_at.get_or_insert(now);
    // A short pause, then 0.8 s of filling.
    let t = (((now - t0) - 0.2) / 0.8).clamp(0.0, 1.0);
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    let ease = 1.0 - (1.0 - t).powi(3);
    let shown = fx.before + (fx.gained as f64 * ease) as u64;
    let st = Standing::of(shown);
    let after = Standing::of(fx.before + fx.gained);
    let up = after.level > Standing::of(fx.before).level;
    let title = if t >= 1.0 && up {
        format!("Level {}!", after.level)
    } else {
        format!("Level {}", st.level)
    };
    let note = match st.xp_left() {
        Some(n) => format!("{} XP to level {}", fmt_xp(n), st.level + 1),
        None => "Top level".to_string(),
    };
    level_card(
        ui,
        st,
        &title,
        &format!("+{} XP", fmt_xp(fx.gained)),
        &note,
        theme::WELL,
    );
    // "Distance and climbing 540 · With others +54 · Workout +100"
    let itemised = fx
        .lines
        .iter()
        .enumerate()
        .map(|(i, (label, xp))| {
            if i == 0 && *label == "Distance and climbing" {
                format!("{label} {}", fmt_xp(*xp))
            } else {
                format!("{label} +{}", fmt_xp(*xp))
            }
        })
        .collect::<Vec<_>>()
        .join("  ·  ");
    if !itemised.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(itemised).color(theme::TEXT_DIM));
    }
    for a in &fx.awards {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            super::awards_ui::paint_badge(ui.painter(), r.center(), 15.0, a, true);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new(format!("Award earned: {}", a.name))
                        .font(theme::semibold(14.0))
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new(format!("{}  ·  +{} XP", a.how, fmt_xp(a.xp())))
                        .font(theme::regular(12.5))
                        .color(theme::TEXT_DIM),
                );
            });
        });
    }
    if !fx.unlocked.is_empty() {
        ui.add_space(8.0);
        ui.label(
            RichText::new("Unlocked in the Garage")
                .font(theme::semibold(14.0))
                .color(theme::TEXT),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
            for (kind, item) in &fx.unlocked {
                let (r, _) = ui.allocate_exact_size(Vec2::new(96.0, 84.0), Sense::hover());
                ui.painter()
                    .rect_filled(r, CornerRadius::same(8), Color32::from_white_alpha(8));
                let pic = Rect::from_min_size(r.min + Vec2::new(6.0, 4.0), Vec2::new(84.0, 50.0));
                super::garage::item_picture(ui, icons, settings, *kind, item.id, pic);
                ui.painter().text(
                    Pos2::new(r.center().x, r.bottom() - 22.0),
                    Align2::CENTER_CENTER,
                    item.name,
                    theme::regular(12.5),
                    theme::TEXT,
                );
                ui.painter().text(
                    Pos2::new(r.center().x, r.bottom() - 8.0),
                    Align2::CENTER_CENTER,
                    item.unlock.label(),
                    theme::regular(11.0),
                    theme::TEXT_DIM,
                );
            }
        });
    }
    ui.add_space(8.0);
}

/// A menu of workouts under their categories, with a search box (in focus
/// when it opens; Enter takes the first match) and the workout chosen
/// scrolled into view. `shown` is the button's text. Gives the workout
/// picked.
pub(super) fn workout_picker(
    ui: &mut egui::Ui,
    id_salt: &str,
    width: f32,
    shown: impl Into<RichText>,
    selected: Option<&str>,
    lib: &[Workout],
) -> Option<String> {
    // Whether the menu was open last frame, kept here (the combo box's own
    // id is out of reach).
    let id = ui.make_persistent_id(id_salt);
    let open_id = id.with("open");
    let was_open: bool = ui.data(|d| d.get_temp(open_id)).unwrap_or(false);
    let search_id = id.with("search");
    // Frames since it opened: the chosen row is scrolled to for the first
    // few, as the first is only a sizing pass.
    let age_id = id.with("age");
    let age: u8 = if was_open {
        ui.data(|d| d.get_temp(age_id)).unwrap_or(0)
    } else {
        0
    };
    let mut pick = None;
    let shown_menu = egui::ComboBox::from_id_salt(id_salt)
        .width(width)
        .truncate()
        .selected_text(shown.into())
        // The list scrolls on its own below the search box.
        .height(f32::INFINITY)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(300.0);
            ui.data_mut(|d| d.insert_temp(age_id, age.saturating_add(1)));
            let mut filter: String = if was_open {
                ui.data(|d| d.get_temp(search_id)).unwrap_or_default()
            } else {
                String::new()
            };
            let field = ui.add(
                egui::TextEdit::singleline(&mut filter)
                    .hint_text("Search…")
                    .desired_width(f32::INFINITY),
            );
            if age < 2 {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.data_mut(|d| d.insert_temp(search_id, filter.clone()));
            let f = filter.trim().to_lowercase();
            let matches = |w: &Workout| {
                f.is_empty()
                    || w.name.to_lowercase().contains(&f)
                    || w.category.label().to_lowercase().contains(&f)
            };
            if enter {
                pick = lib.iter().find(|w| matches(w)).map(|w| w.id.clone());
            }
            ui.add_space(2.0);
            // Always the same height, so the menu keeps its size as a
            // search narrows the list and is cleared again.
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .min_scrolled_height(380.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut any = false;
                    for cat in Category::ALL {
                        let items: Vec<&Workout> = lib
                            .iter()
                            .filter(|w| w.category == cat && matches(w))
                            .collect();
                        if items.is_empty() {
                            continue;
                        }
                        any = true;
                        let colour = charts::category_color(cat);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(cat.label().to_uppercase())
                                .font(theme::semibold(10.5))
                                .color(theme::mix(colour, Color32::WHITE, 0.15)),
                        );
                        for w in items {
                            let sel = selected == Some(w.id.as_str());
                            let row = ui.selectable_label(
                                sel,
                                format!("{}  ·  {}", w.name, text::duration(w.duration())),
                            );
                            if sel && age < 3 && f.is_empty() {
                                row.scroll_to_me(Some(egui::Align::Center));
                            }
                            if row.clicked() {
                                pick = Some(w.id.clone());
                            }
                        }
                    }
                    if !any {
                        ui.label(RichText::new("No workout matches").color(theme::TEXT_FAINT));
                    }
                });
            if pick.is_some() {
                ui.close();
            }
        });
    let open = shown_menu.inner.is_some();
    ui.data_mut(|d| d.insert_temp(open_id, open));
    pick
}

/// The ride's keyboard shortcuts, in a card in the middle of the screen
/// that the keyboard icon (`icon`) opens and closes; any other click, or
/// Escape, closes it too.
pub(super) fn shortcuts_card(icon: &egui::Response) {
    const KEYS: [(&str, &str); 9] = [
        ("Space", "Start, pause or resume"),
        (
            "Up / Down",
            "Workout intensity, slope or trainer difficulty",
        ),
        ("+ / -", "Shift gear (or ] and [), with virtual shifting on"),
        ("N", "Skip to the next workout step"),
        ("V", "Switch between the 3D view and the dashboard"),
        ("C", "Change the camera in the 3D view"),
        ("F", "Show or hide the frame rate"),
        ("U", "Turn round on the road"),
        ("1 to 8", "Send a reaction, riding with others"),
    ];
    let ctx = icon.ctx.clone();
    let id = egui::Id::unique(SHORTCUTS);
    let mut open: bool = ctx.data(|d| d.get_temp(id)).unwrap_or(false);
    if icon.clicked() {
        open = !open;
    } else if open && ctx.input(|i| i.pointer.any_click() || i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
    if !open {
        return;
    }
    egui::Area::new(id.with("card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(&ctx, |ui| {
            egui::Frame::window(&ctx.global_style())
                .corner_radius(18)
                .inner_margin(egui::Margin::symmetric(28, 22))
                .show(ui, |ui| {
                    ui.set_width(440.0);
                    ui.label(
                        RichText::new("Keyboard shortcuts")
                            .font(theme::semibold(20.0))
                            .color(theme::TEXT),
                    );
                    ui.label(RichText::new("On the Ride screen.").color(theme::TEXT_DIM));
                    ui.add_space(12.0);
                    let row_h = 34.0;
                    for (i, (key, what)) in KEYS.into_iter().enumerate() {
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), row_h),
                            Sense::hover(),
                        );
                        let p = ui.painter();
                        if i > 0 {
                            p.line_segment(
                                [r.left_top(), r.right_top()],
                                Stroke::new(1.0, Color32::from_white_alpha(14)),
                            );
                        }
                        // The key, as a keycap.
                        let g =
                            p.layout_no_wrap(key.to_string(), theme::semibold(12.0), theme::TEXT);
                        let cap = Rect::from_min_size(
                            Pos2::new(r.left(), r.center().y - 11.0),
                            Vec2::new(g.size().x + 16.0, 22.0).max(Vec2::new(26.0, 22.0)),
                        );
                        p.rect_filled(cap, CornerRadius::same(6), theme::CARD_HI);
                        p.rect_stroke(
                            cap,
                            CornerRadius::same(6),
                            Stroke::new(1.0, Color32::from_white_alpha(26)),
                            egui::StrokeKind::Inside,
                        );
                        p.galley(cap.center() - g.size() / 2.0, g, theme::TEXT);
                        p.text(
                            Pos2::new(r.left() + 104.0, r.center().y),
                            Align2::LEFT_CENTER,
                            what,
                            theme::regular(13.5),
                            theme::TEXT_DIM,
                        );
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Click anywhere or press Escape to close.")
                            .font(theme::medium(11.5))
                            .color(theme::TEXT_FAINT),
                    );
                });
        });
}
