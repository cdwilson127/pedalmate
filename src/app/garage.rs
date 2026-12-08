//! The Garage in Settings → Profile: a grid of tiles for each kind of look
//! (jersey design, frame, wheels), with a small picture of each. Open ones
//! are clicked to wear; locked ones are greyed with what opens them and
//! can be hovered to see them on the preview (no riding). What is open is
//! worked out in `catalogue`; the pictures are drawn here (the jersey
//! designs from the same sums as the shader's, `JERSEY_MASK`).

use super::*;
use crate::catalogue::{self, Item, Kind, Reach};
use crate::store::Settings;
use eframe::egui::{Align2, ColorImage, CornerRadius, Stroke, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// The tile the pointer is over, shown on the preview.
pub(super) type Hover = Option<(Kind, u8)>;

/// The jersey pictures made so far (one per design and pair of colours).
#[derive(Default)]
pub(super) struct Icons {
    designs: HashMap<(u8, [u8; 3], [u8; 3]), TextureHandle>,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn band(x: f32, lo: f32, hi: f32, w: f32) -> f32 {
    smoothstep(lo - w, lo + w, x) * (1.0 - smoothstep(hi - w, hi + w, x))
}

fn stripes(x: f32, period: f32, duty: f32, w: f32) -> f32 {
    let f = (x / period).rem_euclid(1.0);
    1.0 - smoothstep(
        duty * 0.5 - w / period,
        duty * 0.5 + w / period,
        (f - 0.5).abs(),
    )
}

/// How much of the second colour a jersey design puts at `u` metres along
/// the torso from the pelvis and `s` across it: `JERSEY_MASK`'s numbers.
pub(super) fn design_mask(design: u8, u: f32, s: f32) -> f32 {
    let a = s.abs();
    let (wu, ws) = (0.004, 0.004);
    match design {
        1 => stripes(u - 0.06, 0.09, 0.5, wu),
        2 => band(u, 0.30, 0.44, wu),
        3 => smoothstep(0.1 - ws, 0.1 + ws, a),
        4 => stripes(s, 0.04, 0.3, ws),
        5 => band(u - 1.1 * a, 0.24, 0.34, wu),
        6 => band(u - 1.6 * s, 0.25, 0.35, wu),
        7 => 1.0 - smoothstep(0.08, 0.5, u),
        8 => smoothstep(0.3 + 0.6 * a - wu, 0.3 + 0.6 * a + wu, u),
        9 => smoothstep(-ws, ws, s),
        _ => 0.0,
    }
}

const ICON_W: usize = 40;
const ICON_H: usize = 44;

/// A jersey from behind in two colours: the torso, shoulders sloping.
fn design_image(design: u8, c1: [u8; 3], c2: [u8; 3]) -> ColorImage {
    let mut px = Vec::with_capacity(ICON_W * ICON_H * 4);
    for j in 0..ICON_H {
        for i in 0..ICON_W {
            let s = (i as f32 + 0.5) / ICON_W as f32 * 0.46 - 0.23;
            let u = 0.60 - (j as f32 + 0.5) / ICON_H as f32 * 0.56;
            // The shoulders slope in, and a little neck is cut out.
            let half = if u > 0.5 {
                0.23 - (u - 0.5) * 1.2
            } else {
                0.23
            };
            let neck = u > 0.55 && s.abs() < 0.04;
            let inside = s.abs() <= half && !neck;
            let m = design_mask(design, u, s);
            let c = |k: usize| (c1[k] as f32 * (1.0 - m) + c2[k] as f32 * m) as u8;
            px.extend_from_slice(&[c(0), c(1), c(2), if inside { 255 } else { 0 }]);
        }
    }
    ColorImage::from_rgba_unmultiplied([ICON_W, ICON_H], &px)
}

impl Icons {
    pub(super) fn design(
        &mut self,
        ctx: &egui::Context,
        design: u8,
        c1: [u8; 3],
        c2: [u8; 3],
    ) -> &TextureHandle {
        if self.designs.len() > 64 {
            self.designs.clear();
        }
        self.designs.entry((design, c1, c2)).or_insert_with(|| {
            ctx.load_texture(
                format!("design-{design}"),
                design_image(design, c1, c2),
                TextureOptions::LINEAR,
            )
        })
    }
}

/// A side view of a bike's frame in `paint` on its wheels, from simple
/// lines in a box of half-size `s` round `c`: thick for the aero, thin
/// and straight for the classic, thinner still for the climbing.
fn frame_glyph(p: &egui::Painter, c: Pos2, s: f32, frame: u8, paint: Color32, ink: Color32) {
    let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
    let w = match frame {
        catalogue::AERO => s * 0.20,
        catalogue::CLIMBING => s * 0.085,
        _ => s * 0.11,
    };
    let tyre = Stroke::new(s * 0.09, ink);
    let (rear, front) = (at(-0.62, 0.35), at(0.62, 0.35));
    p.circle_stroke(rear, s * 0.42, tyre);
    p.circle_stroke(front, s * 0.42, tyre);
    let line = Stroke::new(w, paint);
    let (bb, seat_top, head_top, head_bot) = (
        at(-0.1, 0.35),
        at(-0.3, -0.35),
        at(0.38, -0.3),
        at(0.45, -0.05),
    );
    for (a, b) in [
        (bb, seat_top),
        (seat_top, head_top),
        (bb, head_bot),
        (head_bot, head_top),
        (bb, rear),
        (seat_top, rear),
        (head_bot, front),
    ] {
        p.line_segment([a, b], line);
    }
    // Saddle and bars.
    let thin = Stroke::new(s * 0.07, ink);
    p.line_segment([at(-0.42, -0.4), at(-0.2, -0.4)], thin);
    p.line_segment([at(0.38, -0.34), at(0.58, -0.3)], thin);
}

/// A wheel with the rim as deep as the set's and as many spokes.
fn wheels_glyph(p: &egui::Painter, c: Pos2, s: f32, wheels: u8, ink: Color32) {
    // Rim depth in millimetres and spokes drawn: alloy, 30 mm carbon, deep
    // carbon, climbing.
    let (depth, spokes) = match wheels {
        0 => (20.0, 10),
        1 => (30.0, 12),
        2 => (51.0, 8),
        _ => (15.0, 7),
    };
    let r = s * 0.8;
    let rim = depth / 51.0 * s * 0.34;
    p.circle_stroke(c, r - rim * 0.5, Stroke::new(rim, ink));
    p.circle_stroke(
        c,
        r + s * 0.04,
        Stroke::new(s * 0.1, Color32::from_gray(30)),
    );
    let thin = Stroke::new(1.0, theme::mix(ink, Color32::BLACK, 0.3));
    for k in 0..spokes {
        let a = k as f32 / spokes as f32 * std::f32::consts::TAU;
        p.line_segment([c, c + Vec2::angled(a) * (r - rim)], thin);
    }
    p.circle_filled(c, s * 0.07, ink);
}

/// The picture of `item` in `rect`.
pub(super) fn item_picture(
    ui: &egui::Ui,
    icons: &mut Icons,
    s: &Settings,
    kind: Kind,
    id: u8,
    rect: Rect,
) {
    let p = ui.painter_at(rect);
    let ink = Color32::from_rgb(200, 205, 215);
    match kind {
        Kind::Design => {
            let tex = icons.design(ui.ctx(), id, s.jersey, s.jersey_second);
            let h = rect.height();
            let r = Rect::from_center_size(rect.center(), Vec2::new(h * 0.9, h));
            p.image(
                tex.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        Kind::Frame => {
            let b = s.bike_colour;
            frame_glyph(
                &p,
                rect.center(),
                rect.height() * 0.5,
                id,
                Color32::from_rgb(b[0], b[1], b[2]),
                ink,
            );
        }
        Kind::Wheels => wheels_glyph(&p, rect.center(), rect.height() * 0.5, id, ink),
    }
}

/// What the tile says under a locked item: the level or the award.
fn lock_label(item: &Item) -> String {
    item.unlock.label()
}

/// One row of tiles for `kind`. True when the choice changed.
fn tiles(
    ui: &mut egui::Ui,
    icons: &mut Icons,
    s: &mut Settings,
    reach: &Reach,
    kind: Kind,
    hover: &mut Hover,
) -> bool {
    let mut changed = false;
    // What is worn, not what is saved: a locked choice shows no tick.
    let (design, frame, wheels) = s.worn_choices(reach);
    let worn = match kind {
        Kind::Design => design,
        Kind::Frame => frame,
        Kind::Wheels => wheels,
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        for item in kind.items() {
            let open = reach.opens(item.unlock);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(112.0, 104.0), Sense::click());
            let on = worn == item.id;
            let painter = ui.painter();
            let fill = if on {
                theme::ACCENT.gamma_multiply(0.22)
            } else if resp.hovered() {
                Color32::from_white_alpha(14)
            } else {
                Color32::from_white_alpha(6)
            };
            painter.rect_filled(rect, CornerRadius::same(8), fill);
            if on {
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(8),
                    Stroke::new(1.5, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            let pic = Rect::from_min_size(rect.min + Vec2::new(12.0, 6.0), Vec2::new(88.0, 58.0));
            item_picture(ui, icons, s, kind, item.id, pic);
            let painter = ui.painter();
            if !open {
                painter.rect_filled(rect, CornerRadius::same(8), Color32::from_black_alpha(120));
            }
            painter.text(
                Pos2::new(rect.center().x, rect.bottom() - 30.0),
                Align2::CENTER_CENTER,
                item.name,
                theme::regular(12.5),
                if open { theme::TEXT } else { theme::TEXT_DIM },
            );
            painter.text(
                Pos2::new(rect.center().x, rect.bottom() - 13.0),
                Align2::CENTER_CENTER,
                if open {
                    if on {
                        "Wearing".to_string()
                    } else {
                        String::new()
                    }
                } else {
                    lock_label(item)
                },
                theme::regular(11.5),
                if open {
                    theme::ACCENT
                } else {
                    theme::TEXT_FAINT
                },
            );
            if resp.hovered() {
                *hover = Some((kind, item.id));
            }
            if open && resp.clicked() && !on {
                match kind {
                    Kind::Design => s.jersey_design = item.id,
                    Kind::Frame => s.set_frame(item.id),
                    Kind::Wheels => s.wheels = Some(item.id),
                }
                changed = true;
            }
            let tip = if open {
                String::new()
            } else {
                format!(
                    "Locked: {} to unlock. Hover to see it on the preview.",
                    lock_label(item)
                )
            };
            let resp = if tip.is_empty() {
                resp
            } else {
                resp.on_hover_text(tip)
            };
            resp.on_hover_cursor(if open {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::NotAllowed
            });
        }
    });
    changed
}

/// What a frame or a wheel set does, in words, by the same physics the ride
/// uses (`catalogue::describe`): "Aero: rides as today's bikes do".
fn effect_line(kind: Kind, item: &Item) -> String {
    let g = match kind {
        Kind::Frame => catalogue::gear(item.id, 0),
        _ => catalogue::gear(catalogue::CLASSIC, item.id),
    };
    format!("{}: {}", item.name, catalogue::describe(g))
}

/// The same for the frame and wheels being worn together.
fn setup_line(s: &Settings, reach: &Reach) -> String {
    let (_, frame, wheels) = s.worn_choices(reach);
    format!(
        "Your setup: {}",
        catalogue::describe(catalogue::gear(frame, wheels))
    )
}

/// A line for each frame or wheel set, under its tiles.
fn effect_lines(ui: &mut egui::Ui, kind: Kind) {
    for item in kind.items() {
        ui.label(RichText::new(effect_line(kind, item)).color(theme::TEXT_FAINT));
    }
}

/// The Garage's rows. True when something was chosen. `hover` is set to
/// the tile under the pointer (for the preview), or left alone if none.
pub(super) fn garage(
    ui: &mut egui::Ui,
    icons: &mut Icons,
    s: &mut Settings,
    reach: &Reach,
    hover: &mut Hover,
) -> bool {
    let mut changed = false;
    ui.label(RichText::new("Jersey design").color(theme::TEXT_DIM));
    if relay_wire::club_of(s.club).is_some() {
        ui.label(
            RichText::new(
                "A club kit is on, so its jersey is worn. Your design is kept for later.",
            )
            .color(theme::TEXT_FAINT),
        );
    }
    changed |= tiles(ui, icons, s, reach, Kind::Design, hover);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Second colour").color(theme::TEXT_DIM));
        changed |= ui.color_edit_button_srgb(&mut s.jersey_second).changed();
    });
    ui.add_space(6.0);
    ui.label(RichText::new("Frame").color(theme::TEXT_DIM));
    changed |= tiles(ui, icons, s, reach, Kind::Frame, hover);
    effect_lines(ui, Kind::Frame);
    ui.add_space(6.0);
    ui.label(RichText::new("Wheels").color(theme::TEXT_DIM));
    changed |= tiles(ui, icons, s, reach, Kind::Wheels, hover);
    effect_lines(ui, Kind::Wheels);
    ui.add_space(4.0);
    ui.label(RichText::new(setup_line(s, reach)).color(theme::TEXT_DIM));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each design puts the second colour somewhere and the first
    /// somewhere else on the torso; plain never shows the second.
    #[test]
    fn every_design_uses_both_colours_but_plain() {
        let torso = || {
            (0..60).flat_map(|i| {
                (0..40).map(move |j| (0.08 + i as f32 * 0.0077, -0.18 + j as f32 * 0.009))
            })
        };
        for item in &catalogue::DESIGNS {
            let masks: Vec<f32> = torso().map(|(u, s)| design_mask(item.id, u, s)).collect();
            let (lo, hi) = (
                masks.iter().cloned().fold(1.0, f32::min),
                masks.iter().cloned().fold(0.0, f32::max),
            );
            if item.id == 0 {
                assert_eq!(hi, 0.0);
            } else {
                assert!(lo < 0.1 && hi > 0.9, "{}: {lo}..{hi}", item.name);
            }
        }
    }

    /// The Garage's words are the physics' numbers, not their own.
    #[test]
    fn the_lines_say_what_the_physics_does() {
        use catalogue::{gear, CLASSIC, CLIMBING};
        let frame = |id: u8| effect_line(Kind::Frame, Kind::Frame.get(id).unwrap());
        let wheels = |id: u8| effect_line(Kind::Wheels, Kind::Wheels.get(id).unwrap());
        assert_eq!(frame(1), "Aero: rides as today's bikes do");
        assert_eq!(wheels(2), "Deep carbon: rides as today's bikes do");
        assert_eq!(
            frame(CLIMBING),
            format!("Climbing: {}", catalogue::describe(gear(CLIMBING, 0)))
        );
        assert!(frame(CLIMBING).contains("faster up a 7% climb"));
        assert!(frame(CLIMBING).contains("more effort at 35 km/h"));
        assert_eq!(
            wheels(3),
            format!("Climbing wheels: {}", catalogue::describe(gear(CLASSIC, 3)))
        );
        // The whole setup, worn: a rider with the awards and the climbing
        // pair; and one without them, whose choice stands in as today's.
        let mut s = Settings::default();
        s.set_frame(CLIMBING);
        s.wheels = Some(3);
        let all = Reach::new(1, &["climb_ride_1000", "climb_8848"]);
        assert_eq!(
            setup_line(&s, &all),
            format!("Your setup: {}", catalogue::describe(gear(CLIMBING, 3)))
        );
        assert_eq!(
            setup_line(&s, &Reach::new(1, &[])),
            "Your setup: rides as today's bikes do"
        );
    }

    #[test]
    fn a_picture_is_the_torso_in_the_two_colours() {
        let img = design_image(1, [200, 0, 0], [0, 0, 200]);
        assert_eq!(img.size, [ICON_W, ICON_H]);
        let seen: std::collections::HashSet<[u8; 4]> =
            img.pixels.iter().map(|c| c.to_array()).collect();
        assert!(seen.contains(&[200, 0, 0, 255]) && seen.contains(&[0, 0, 200, 255]));
        assert!(seen.iter().any(|p| p[3] == 0), "the corners are clear");
    }
}
