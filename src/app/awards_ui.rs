//! Awards on screen: the badge pictures and Progress's Awards view. What
//! they are worked out from is in `earn` and `awards` (pure).

use super::*;
use crate::awards::{Award, Family, Tier, AWARDS};
use eframe::egui::{Painter, Shape, Stroke};

/// The colour of a tier's badge.
pub(super) fn tier_colour(t: Tier) -> Color32 {
    match t {
        Tier::Bronze => Color32::from_rgb(196, 124, 70),
        Tier::Silver => Color32::from_rgb(178, 188, 204),
        Tier::Gold => Color32::from_rgb(242, 192, 64),
        Tier::Special => Color32::from_rgb(168, 112, 244),
    }
}

/// A badge: a disc in the tier's colour with a picture for the kind of
/// award, drawn from simple shapes. Locked ones are grey.
pub(super) fn paint_badge(p: &Painter, c: Pos2, r: f32, award: &Award, earned: bool) {
    let (rim, face, ink) = if earned {
        let t = tier_colour(award.tier);
        (
            theme::mix(t, Color32::BLACK, 0.35),
            t,
            theme::mix(t, Color32::BLACK, 0.7),
        )
    } else {
        (
            Color32::from_rgb(44, 48, 58),
            Color32::from_rgb(56, 61, 73),
            Color32::from_rgb(98, 105, 120),
        )
    };
    p.circle_filled(c, r, rim);
    p.circle_filled(c, r * 0.86, face);
    if award.tier == Tier::Special {
        // A ring of dots: the rare ones.
        for i in 0..12 {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            p.circle_filled(c + Vec2::angled(a) * r * 0.93, r * 0.05, rim);
        }
    }
    glyph(p, c, r * 0.5, award.metric.family(), ink);
}

/// One picture for each kind of award, in a box of half-size `s`.
fn glyph(p: &Painter, c: Pos2, s: f32, family: Family, ink: Color32) {
    let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
    let line = Stroke::new((s * 0.22).max(1.5), ink);
    match family {
        // A road ahead: an arrow.
        Family::Distance => {
            p.line_segment([at(-1.0, 0.0), at(0.5, 0.0)], line);
            p.add(Shape::convex_polygon(
                vec![at(0.1, -0.8), at(1.0, 0.0), at(0.1, 0.8)],
                ink,
                Stroke::NONE,
            ));
        }
        // A stopwatch.
        Family::OneRide => {
            p.circle_stroke(at(0.0, 0.1), s * 0.85, line);
            p.line_segment([at(0.0, 0.1), at(0.0, -0.5)], line);
            p.line_segment([at(0.0, 0.1), at(0.4, 0.3)], line);
            p.line_segment([at(-0.25, -1.0), at(0.25, -1.0)], line);
        }
        // Two peaks.
        Family::Climbing => {
            p.add(Shape::convex_polygon(
                vec![at(-1.1, 0.8), at(-0.3, -0.7), at(0.5, 0.8)],
                ink,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![at(0.0, 0.8), at(0.6, -0.2), at(1.2, 0.8)],
                ink,
                Stroke::NONE,
            ));
        }
        // A flag on a pole.
        Family::Routes => {
            p.line_segment([at(-0.6, 1.0), at(-0.6, -1.0)], line);
            p.add(Shape::convex_polygon(
                vec![at(-0.6, -1.0), at(0.9, -0.4), at(-0.6, 0.2)],
                ink,
                Stroke::NONE,
            ));
        }
    }
}

impl App {
    /// Progress → Awards: the shelf of badges.
    pub(super) fn awards_view(&mut self, ui: &mut egui::Ui) {
        let prog = self.earned();
        ui.label(
            RichText::new(format!(
                "{} of {} awards  ·  {} XP from awards",
                prog.awards.len(),
                AWARDS.len(),
                crate::xp::fmt_xp(prog.award_xp)
            ))
            .color(theme::TEXT_DIM),
        );
        ui.add_space(10.0);
        let cell = Vec2::new(188.0, 168.0);
        let per_row = ((ui.available_width() + 10.0) / (cell.x + 10.0))
            .floor()
            .max(1.0) as usize;
        for row in AWARDS.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for a in row {
                    let (r, resp) = ui.allocate_exact_size(cell, Sense::hover());
                    let e = prog.earned(a.id);
                    paint_award_cell(
                        ui.painter(),
                        r,
                        a,
                        e.map(|e| e.at),
                        prog.tally.value(a.metric),
                    );
                    resp.on_hover_text(format!(
                        "{} · {} · +{} XP",
                        a.how,
                        a.tier.label(),
                        crate::xp::fmt_xp(a.xp())
                    ));
                }
            });
            ui.add_space(10.0 - ui.spacing().item_spacing.y.min(10.0));
        }
    }
}

/// One shelf cell: the badge, the name, and either the date it was earned
/// or how to earn it with the progress so far.
fn paint_award_cell(
    p: &Painter,
    r: Rect,
    a: &Award,
    earned_at: Option<chrono::DateTime<Local>>,
    have: f64,
) {
    p.rect_filled(r, CornerRadius::same(14), CARD);
    let c = Pos2::new(r.center().x, r.top() + 42.0);
    paint_badge(p, c, 28.0, a, earned_at.is_some());
    p.text(
        Pos2::new(r.center().x, r.top() + 82.0),
        Align2::CENTER_TOP,
        a.name,
        theme::semibold(14.0),
        if earned_at.is_some() {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        },
    );
    let wrap = r.width() - 24.0;
    match earned_at {
        Some(at) => {
            p.text(
                Pos2::new(r.center().x, r.top() + 104.0),
                Align2::CENTER_TOP,
                at.format("%-d %b %Y").to_string(),
                theme::regular(12.5),
                theme::TEXT_DIM,
            );
            p.text(
                Pos2::new(r.center().x, r.top() + 124.0),
                Align2::CENTER_TOP,
                format!("{}  ·  +{} XP", a.tier.label(), crate::xp::fmt_xp(a.xp())),
                theme::medium(12.0),
                tier_colour(a.tier),
            );
        }
        None => {
            let g = p.layout(
                a.how.to_string(),
                theme::regular(12.0),
                theme::TEXT_FAINT,
                wrap,
            );
            let pos = Pos2::new(r.center().x - g.size().x / 2.0, r.top() + 102.0);
            p.galley(pos, g, theme::TEXT_FAINT);
            // Progress where it is a count, with a bar.
            if a.target > 1.0 {
                let frac = (have / a.target).clamp(0.0, 1.0) as f32;
                let bar = Rect::from_min_size(
                    Pos2::new(r.left() + 16.0, r.bottom() - 25.0),
                    Vec2::new(r.width() - 32.0, 5.0),
                );
                p.rect_filled(bar, CornerRadius::same(3), theme::WELL);
                if frac > 0.0 {
                    p.rect_filled(
                        Rect::from_min_size(bar.min, Vec2::new((bar.width() * frac).max(5.0), 5.0)),
                        CornerRadius::same(3),
                        theme::TEXT_FAINT,
                    );
                }
                p.text(
                    Pos2::new(r.center().x, r.bottom() - 7.0),
                    Align2::CENTER_BOTTOM,
                    a.metric.progress(have.min(a.target), a.target),
                    theme::medium(12.0),
                    theme::TEXT_DIM,
                );
            }
        }
    }
}
