//! The Settings tab: a sidebar of pages, each made of a few cards with one
//! setting per row (its name on the left, with a "?" to hover for an
//! explanation where one is needed, and the control on the right).

use super::*;
use crate::store::HrBasis;
use crate::units::Units;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsPage {
    #[default]
    Profile,
    Riding,
    Display,
    Sound,
    Connections,
    Routes,
    Data,
}

/// The services on the Connections page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Connection {
    #[default]
    Remote,
    Icu,
    Strava,
    Group,
}

impl SettingsPage {
    const ALL: [SettingsPage; 7] = [
        SettingsPage::Profile,
        SettingsPage::Riding,
        SettingsPage::Display,
        SettingsPage::Sound,
        SettingsPage::Connections,
        SettingsPage::Routes,
        SettingsPage::Data,
    ];

    fn title(self) -> &'static str {
        match self {
            SettingsPage::Profile => "Profile",
            SettingsPage::Riding => "Riding",
            SettingsPage::Display => "Display",
            SettingsPage::Sound => "Sound",
            SettingsPage::Connections => "Connections",
            SettingsPage::Routes => "Routes",
            SettingsPage::Data => "Data & about",
        }
    }
}

const LABEL_WIDTH: f32 = 220.0;
/// A page's width as one column, and the room it needs to go to two (its
/// cards side by side, so a wide window isn't half empty).
const ONE_COLUMN: f32 = 820.0;
const TWO_COLUMNS: f32 = 1180.0;
const MAX_TWO_COLUMNS: f32 = 1500.0;

/// One half of a page that goes to two columns on a wide window.
type Half = fn(&mut App, &mut egui::Ui);

/// A titled group of settings.
pub(super) fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_tip(ui, title, "", add)
}

/// `card`, with a "?" by its title explaining the group.
fn card_tip<R>(
    ui: &mut egui::Ui,
    title: &str,
    tip: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let r = egui::Frame::new()
        .fill(CARD)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).strong().size(15.0));
                    if !tip.is_empty() {
                        help_tip(ui, tip);
                    }
                });
                ui.add_space(8.0);
            }
            ui.spacing_mut().item_spacing.y = 10.0;
            add(ui)
        })
        .inner;
    ui.add_space(12.0);
    r
}

/// A weight kept in kg, edited in the chosen units.
pub(super) fn weight_value(
    ui: &mut egui::Ui,
    kg: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    units: Units,
) -> bool {
    let mut w = units.weight(*kg as f64);
    let lo = units.weight(*range.start() as f64);
    let hi = units.weight(*range.end() as f64);
    let changed = ui
        .add(
            egui::DragValue::new(&mut w)
                .range(lo..=hi)
                .speed(0.1)
                .fixed_decimals(1)
                .suffix(format!(" {}", units.weight_unit())),
        )
        .changed();
    if changed {
        *kg = units.weight_to_kg(w) as f32;
    }
    changed
}

/// One setting: its name on the left (with a "?" to hover for `tip`, if
/// any), the control on the right.
pub(super) fn row<R>(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(LABEL_WIDTH, 0.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_width(LABEL_WIDTH);
                ui.horizontal(|ui| {
                    ui.label(label);
                    if !tip.is_empty() {
                        help_tip(ui, tip);
                    }
                });
            },
        );
        ui.add_space(12.0);
        ui.vertical(add).inner
    })
    .inner
}

/// The club kit chooser: "None (my own colours)" and each club with a small
/// swatch of its kit (jersey, helmet, socks). Sets `club` (0: none); true
/// when it changed.
fn club_chooser(ui: &mut egui::Ui, club: &mut u16) -> bool {
    let before = *club;
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
    ui.horizontal_wrapped(|ui| {
        let own = (0u16, "None (my own colours)", None);
        let clubs = relay_wire::CLUBS.iter().map(|c| (c.id, c.name, Some(c)));
        for (id, name, kit) in std::iter::once(own).chain(clubs) {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(236.0, 30.0), Sense::click());
            let on = *club == id || (id == 0 && relay_wire::club_of(*club).is_none());
            let painter = ui.painter();
            let fill = if on {
                theme::ACCENT.gamma_multiply(0.22)
            } else if resp.hovered() {
                Color32::from_white_alpha(14)
            } else {
                Color32::from_white_alpha(6)
            };
            painter.rect_filled(rect, CornerRadius::same(6), fill);
            if on {
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            let swatch = Rect::from_min_size(rect.min + Vec2::new(8.0, 6.0), Vec2::new(36.0, 18.0));
            match kit {
                Some(c) => {
                    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
                    painter.rect_filled(swatch, CornerRadius::same(4), rgb(c.jersey));
                    // The helmet and socks beside the jersey, as seen from
                    // behind they are what tells clubs apart.
                    for (x, col) in [(22.0, c.helmet), (29.0, c.socks)] {
                        let r = Rect::from_min_size(
                            swatch.min + Vec2::new(x, 0.0),
                            Vec2::new(7.0, swatch.height()),
                        );
                        painter.rect_filled(r, CornerRadius::ZERO, rgb(col));
                    }
                    painter.rect_stroke(
                        swatch,
                        CornerRadius::same(4),
                        Stroke::new(1.0, Color32::from_white_alpha(70)),
                        egui::StrokeKind::Inside,
                    );
                }
                None => {
                    painter.text(
                        swatch.center(),
                        Align2::CENTER_CENTER,
                        "–",
                        theme::regular(14.0),
                        theme::TEXT_DIM,
                    );
                }
            }
            painter.text(
                Pos2::new(swatch.right() + 10.0, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                theme::regular(13.5),
                if on { theme::TEXT } else { theme::TEXT_DIM },
            );
            if resp.clicked() {
                *club = id;
            }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    });
    *club != before
}

/// A colour to click and change, outlined so a dark one shows on a card.
fn colour_button(ui: &mut egui::Ui, c: &mut [u8; 3]) -> egui::Response {
    ui.scope(|ui| {
        theme::outline_marks(ui.visuals_mut());
        ui.color_edit_button_srgb(c)
    })
    .inner
}

fn zone_list(ui: &mut egui::Ui, rows: impl Iterator<Item = (Color32, String)>) {
    for (color, text) in rows {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, 3.0, color);
            ui.label(text);
        });
    }
}

impl App {
    /// The Connections page: the phone remote, intervals.icu, Strava and
    /// group riding, one at a time.
    fn settings_connections(&mut self, ui: &mut egui::Ui) {
        let mut which = self.connection;
        if segmented(
            ui,
            &mut which,
            &[
                (
                    Connection::Remote,
                    "Phone remote",
                    "Your phone as a remote and a second screen",
                ),
                (
                    Connection::Icu,
                    "intervals.icu",
                    "Plans from intervals.icu, and rides to it",
                ),
                (Connection::Strava, "Strava", "Rides to Strava"),
                (
                    Connection::Group,
                    "Group riding",
                    "Ride with others on the same road",
                ),
            ],
        ) {
            self.connection = which;
        }
        ui.add_space(12.0);
        match self.connection {
            Connection::Remote => self.settings_remote(ui),
            Connection::Icu => self.settings_icu(ui),
            Connection::Strava => self.settings_strava(ui),
            Connection::Group => self.settings_group(ui),
        }
    }

    /// Profile: a preview of your rider and bike, and your kit.
    fn settings_look(&mut self, ui: &mut egui::Ui) {
        card(ui, "Preview", |ui| self.rider_preview(ui));
        let reach = crate::catalogue::Reach::of(self.earned());
        let s = &mut self.store.settings;
        let mut changed = false;
        card(ui, "Club kit", |ui| {
            changed |= club_chooser(ui, &mut s.club);
        });
        card(ui, "Your kit", |ui| {
            if relay_wire::club_of(s.club).is_some() {
                ui.label(
                    RichText::new(
                        "A club kit is on, so these colours are kept for later. \
                         Pick \"None\" above to ride in them.",
                    )
                    .color(theme::TEXT_DIM),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                for (name, colour) in [
                    ("Jersey", &mut s.jersey),
                    ("Helmet", &mut s.helmet_colour),
                    ("Gloves", &mut s.glove_colour),
                    ("Socks", &mut s.sock_colour),
                    ("Shoes", &mut s.shoe_colour),
                ] {
                    ui.allocate_ui_with_layout(
                        Vec2::new(64.0, 52.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            changed |= ui.color_edit_button_srgb(colour).changed();
                            ui.label(RichText::new(name).color(theme::TEXT_DIM));
                        },
                    );
                }
            });
            let d = crate::store::Settings::default();
            if ui
                .small_button("Back to the usual kit")
                .on_hover_text("Jersey, helmet, gloves, socks and shoes as they first were")
                .clicked()
            {
                s.jersey = d.jersey;
                s.helmet_colour = d.helmet_colour;
                s.glove_colour = d.glove_colour;
                s.sock_colour = d.sock_colour;
                s.shoe_colour = d.shoe_colour;
                changed = true;
            }
        });
        let mut hover = None;
        card(ui, "Garage", |ui| {
            changed |= garage::garage(ui, &mut self.garage_icons, s, &reach, &mut hover);
        });
        // The preview shows the tile under the pointer until it moves off.
        if hover != self.garage_hover {
            self.garage_hover = hover;
            ui.ctx().request_repaint();
        }
        if changed {
            self.mark_dirty();
        }
    }

    /// Profile: your bike.
    fn settings_bike(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        let mut changed = false;
        card(ui, "Your bike", |ui| {
            if self.worn.frame_id() != crate::catalogue::CLASSIC {
                changed |= row(ui, "Frame colour", "", |ui| {
                    colour_button(ui, &mut s.bike_colour).changed()
                });
            }
            changed |= row(ui, "Water bottle", "", |ui| {
                colour_button(ui, &mut s.bottle_colour).changed()
            });
        });
        if changed {
            self.mark_dirty();
        }
    }

    /// Your rider and bike on their own, in the colours chosen here: turn
    /// them by dragging, or see them from the side, three-quarters or the
    /// front.
    fn rider_preview(&mut self, ui: &mut egui::Ui) {
        segmented(
            ui,
            &mut self.preview_yaw,
            &[
                (0.0, "Side", ""),
                (0.7, "¾", "Three-quarters"),
                (std::f32::consts::FRAC_PI_2, "Front", ""),
            ],
        );
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 380.0), Sense::drag());
        if resp.dragged() {
            self.preview_yaw =
                (self.preview_yaw + resp.drag_delta().x * 0.01).rem_euclid(std::f32::consts::TAU);
        }
        let painter = ui.painter_at(rect);
        let s = &self.store.settings;
        // What you wear on the road: your club's kit if you chose one, and
        // whatever Garage tile the pointer is over.
        let tried = self.garage_hover.map(|(kind, id)| {
            let mut t = self.worn.clone();
            match kind {
                crate::catalogue::Kind::Design => t.jersey_design = id,
                crate::catalogue::Kind::Frame => t.set_frame(id),
                crate::catalogue::Kind::Wheels => t.wheels = Some(id),
            }
            t
        });
        let worn = crate::group::me::kit_from(tried.as_ref().unwrap_or(&self.worn));
        if s.gpu_3d && self.gpu_capable && self.gpu.error().is_none() {
            let look = crate::gfx::Preview {
                jersey: worn.jersey,
                kit: [worn.helmet, worn.gloves, worn.socks, worn.shoes],
                bike: crate::group::bike_of(worn.bike),
                paint: worn.frame,
                look: crate::group::look_of(&worn),
                bottle: worn.bottle,
                yaw: self.preview_yaw,
                time: ui.input(|i| i.time),
            };
            self.gpu.draw_preview(&painter, rect, &look);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "The preview needs the detailed 3D graphics (Settings › Display).",
                theme::regular(13.0),
                theme::TEXT_DIM,
            );
        }
        painter.text(
            Pos2::new(rect.center().x, rect.bottom() - 14.0),
            Align2::CENTER_CENTER,
            "Drag to turn",
            theme::regular(12.5),
            theme::TEXT_FAINT,
        );
        resp.on_hover_cursor(egui::CursorIcon::Grab);
    }

    pub(super) fn settings_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("settings-nav")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 0,
                right: 14,
                top: 6,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 8.0);
                    for p in SettingsPage::ALL {
                        let selected = self.settings_page == p;
                        if ui
                            .selectable_label(selected, RichText::new(p.title()).size(15.0))
                            .clicked()
                        {
                            self.settings_page = p;
                        }
                    }
                });
            });

        let page = self.settings_page;
        egui::ScrollArea::vertical()
            .id_salt(("settings-page", page as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Clear of the scroll bar floating over the right edge.
                let wide = ui.available_width() - 14.0 >= TWO_COLUMNS;
                let halves: Option<(Half, Half)> = match page {
                    SettingsPage::Profile => Some((Self::profile_left, Self::settings_look)),
                    SettingsPage::Riding => Some((Self::riding_main, Self::riding_more)),
                    SettingsPage::Display => Some((Self::display_main, Self::display_more)),
                    SettingsPage::Routes => Some((Self::routes_random, Self::routes_imported)),
                    _ => None,
                };
                ui.set_max_width(if wide && halves.is_some() {
                    (ui.available_width() - 14.0).min(MAX_TWO_COLUMNS)
                } else {
                    ONE_COLUMN
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(page.title())
                        .size(22.0)
                        .strong()
                        .color(Color32::from_gray(235)),
                );
                ui.add_space(10.0);
                match (halves, page) {
                    (Some((left, right)), _) if wide => {
                        // Side by side, with the gap between cards.
                        let gap = ui.spacing().item_spacing.x;
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.columns(2, |cols| {
                            let [l, r] = cols else { return };
                            for c in [&mut *l, &mut *r] {
                                c.spacing_mut().item_spacing.x = gap;
                            }
                            // Columns stretch what is in them; cards don't.
                            l.vertical(|ui| left(self, ui));
                            r.vertical(|ui| right(self, ui));
                        });
                    }
                    (Some((first, second)), _) => {
                        first(self, ui);
                        second(self, ui);
                    }
                    (None, SettingsPage::Sound) => self.settings_sound(ui),
                    (None, SettingsPage::Connections) => self.settings_connections(ui),
                    (None, _) => self.settings_data(ui),
                }
            });
    }

    /// Profile's first half: you, your zones and your bike.
    fn profile_left(&mut self, ui: &mut egui::Ui) {
        self.profile_you(ui);
        self.settings_bike(ui);
    }

    /// Profile: you, and your zones from that.
    fn profile_you(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        let mut changed = false;
        let mut mass_changed = false;
        card(ui, "You", |ui| {
            changed |= row(
                ui,
                "FTP",
                "Functional threshold power: what you can hold for about an hour. Workout targets \
                 and power zones follow it. Not sure? Ride the Ramp Test.",
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.ftp)
                            .range(50.0..=600.0)
                            .suffix(" W"),
                    )
                    .changed()
                },
            );
            changed |= row(ui, "Max heart rate", "", |ui| {
                ui.add(
                    egui::DragValue::new(&mut s.max_hr)
                        .range(120.0..=230.0)
                        .suffix(" bpm"),
                )
                .changed()
            });
            changed |= row(
                ui,
                "Threshold heart rate",
                "The heart rate you can hold for about an hour (LTHR). The 20-minute FTP test \
                 measures it with a heart rate strap.",
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.lthr)
                            .range(0.0..=220.0)
                            .custom_formatter(|v, _| {
                                if v < 1.0 {
                                    "not set".into()
                                } else {
                                    format!("{v:.0} bpm")
                                }
                            })
                            .custom_parser(|t| {
                                let t = t.trim().trim_end_matches("bpm").trim();
                                if t.is_empty() || t.starts_with("not") {
                                    Some(0.0)
                                } else {
                                    t.parse().ok()
                                }
                            }),
                    )
                    .changed()
                },
            );
            changed |= row(
                ui,
                "Heart rate zones from",
                "Max heart rate: 50 to 100% of it. Threshold heart rate (needs one above): \
                 Coggan's cycling zones, which follow your fitness more closely.",
                |ui| {
                    let lthr = s.lthr > 0.0;
                    segmented_some(
                        ui,
                        &mut s.hr_basis,
                        &[
                            (HrBasis::Max, "Max heart rate", ""),
                            (
                                HrBasis::Threshold,
                                "Threshold heart rate",
                                if lthr {
                                    ""
                                } else {
                                    "Set your threshold heart rate above first"
                                },
                            ),
                        ],
                        |b| *b == HrBasis::Max || lthr,
                    )
                },
            );
            let units = s.units;
            mass_changed |= row(ui, "Your weight", "", |ui| {
                weight_value(ui, &mut s.rider_kg, 30.0..=200.0, units)
            });
            mass_changed |= row(ui, "Bike weight", "", |ui| {
                weight_value(ui, &mut s.bike_kg, 3.0..=30.0, units)
            });
        });
        if mass_changed {
            self.dev.send(Cmd::SetMass(s.trainer_mass()));
        }
        if changed || mass_changed {
            self.mark_dirty();
        }
        let set = &self.store.settings;
        let ftp = set.ftp;
        let hr_zones = set.hr_zones();
        let basis = match set.hr_basis {
            HrBasis::Threshold if set.lthr > 0.0 => "threshold heart rate",
            _ => "max heart rate",
        };
        let tip = format!("Worked out from your FTP and {basis}.");
        card_tip(ui, "Your zones", &tip, |ui| {
            ui.columns(2, |cols| {
                cols[0].label(RichText::new("Power").strong());
                zone_list(
                    &mut cols[0],
                    charts::power_zone_watts(ftp)
                        .into_iter()
                        .enumerate()
                        .map(|(z, (lo, hi))| {
                            let name = POWER_ZONE_NAMES[z];
                            let watts = match hi {
                                Some(hi) => format!("{lo}–{hi} W"),
                                None => format!("{lo} W and up"),
                            };
                            (power_zone_color(z), format!("{name}: {watts}"))
                        }),
                );
                cols[1].label(RichText::new("Heart rate").strong());
                zone_list(
                    &mut cols[1],
                    charts::HR_ZONE_NAMES.iter().enumerate().map(|(i, name)| {
                        let (lo, hi) = hr_zones.range(i);
                        (
                            charts::hr_zone_color(i),
                            format!("{name}: {lo:.0}–{hi:.0} bpm"),
                        )
                    }),
                );
            });
        });
    }

    /// Riding: the free ride, speed and the clock, and how the trainer rides.
    fn riding_main(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        let mut changed = false;
        card(ui, "Free ride", |ui| {
            changed |= row(
                ui,
                "Trainer difficulty",
                "How much of the road's gradient you feel: 100% is the real hill, 0% feels flat.",
                |ui| {
                    ui.add(
                        egui::Slider::new(&mut s.difficulty, 0.0..=1.0)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    )
                    .changed()
                },
            );
        });
        card(ui, "Speed and clock", |ui| {
            changed |= row(ui, "Units", "", |ui| {
                segmented(
                    ui,
                    &mut s.units,
                    &[
                        (Units::Metric, "Metric", "km/h, km, m, kg"),
                        (Units::Imperial, "Imperial", "mph, mi, ft, lb"),
                    ],
                )
            });
            changed |= row(
                ui,
                "Speed",
                "Wheel-on trainers like the KICKR SNAP report their wheel's speed. Virtual \
                 speed is the same on any trainer.",
                |ui| {
                    let a = radio_value(
                        ui,
                        &mut s.trainer_speed,
                        true,
                        "From the trainer when it reports one",
                    )
                    .changed();
                    let b = radio_value(
                        ui,
                        &mut s.trainer_speed,
                        false,
                        "Virtual: calculated from power, weight and gradient",
                    )
                    .changed();
                    a || b
                },
            );
            changed |= row(ui, "Auto-pause", "", |ui| {
                checkbox(
                    ui,
                    &mut s.auto_pause,
                    "Pause the clock when you stop pedalling",
                )
                .changed()
            });
            changed |= row(ui, "Auto-start", "", |ui| {
                checkbox(
                    ui,
                    &mut s.auto_start,
                    "Start the ride after 3 s of pedalling",
                )
                .changed()
            });
        });
        card(ui, "How it rides", |ui| {
            changed |= row(
                ui,
                "Drafting",
                "Close behind the pacer or a ghost you push less air: up to a third less \
                 at half a metre, fading out by 15 m.",
                |ui| checkbox(ui, &mut s.drafting, "Riding behind someone saves effort").changed(),
            );
            changed |= row(
                ui,
                "Workouts",
                "The trainer holds a power in workouts and heart rate rides, whatever the \
                 road does, so their hills never count as climbing. On the flat, the hills \
                 don't slow you on screen either, so your speed and distance compare from \
                 ride to ride. A workout's free-ride steps ride flat too.",
                |ui| {
                    checkbox(
                        ui,
                        &mut s.flat_workouts,
                        "Ride workouts and heart rate rides on the flat",
                    )
                    .changed()
                },
            );
            changed |= row(
                ui,
                "Low cadence",
                "Holding a power, the trainer pushes harder on each pedal stroke as your \
                 legs slow, until you grind to a stop. With this on, below 55 rpm (or 10 rpm \
                 under a slower cadence the workout asks for) the power eases so each stroke \
                 is no harder, and comes back over a few seconds as you spin up.",
                |ui| {
                    checkbox(
                        ui,
                        &mut s.ease_low_cadence,
                        "Ease the power when your cadence drops",
                    )
                    .changed()
                },
            );
        });
        if changed {
            self.mark_dirty();
        }
    }

    /// Riding: virtual shifting, and the numbers behind virtual speed.
    fn riding_more(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        card_tip(
            ui,
            "Virtual shifting",
            "For a bike with one fixed sprocket on the trainer, like a Zwift Cog. PedalMate gives it \
                 gears (a 34/50 chainset with an 11-34 cassette): your cadence in the gear you are in \
                 sets how fast you would go, and the trainer is asked for the power that speed needs, so \
                 the same pedalling is harder in a bigger gear and up a steeper hill. Shift with + and - \
                 on the keyboard, the phone remote, or a Zwift Click (connect it in Devices). In a \
                 workout's power targets (ERG) the trainer holds the power and the gears rest. Leave \
                 it off if your bike has a real cassette.",
            |ui| self.shifting_section(ui),
        );
        let s = &mut self.store.settings;
        card_tip(
            ui,
            "Advanced: virtual speed",
            "Only used when speed is calculated rather than read from the trainer.",
            |ui| {
                changed |= row(
                    ui,
                    "Aero drag (CdA)",
                    "Drag area in m²: about 0.32 on the hoods, 0.25 in a tuck.",
                    |ui| {
                        ui.add(
                            egui::DragValue::new(&mut s.cda)
                                .range(0.15..=0.6)
                                .speed(0.005)
                                .max_decimals(3),
                        )
                        .changed()
                    },
                );
                changed |= row(
                    ui,
                    "Rolling resistance (Crr)",
                    "About 0.004 for good road tyres.",
                    |ui| {
                        ui.add(
                            egui::DragValue::new(&mut s.crr)
                                .range(0.001..=0.02)
                                .speed(0.0002)
                                .max_decimals(4),
                        )
                        .changed()
                    },
                );
                let d = crate::store::Settings::default();
                let off = s.cda != d.cda || s.crr != d.crr;
                ui.add_space(4.0);
                if ui
                    .add_enabled(off, egui::Button::new("Back to the usual values").small())
                    .on_hover_text(format!(
                        "CdA {:.2} and Crr {:.3}, as they first were",
                        d.cda, d.crr
                    ))
                    .on_disabled_hover_text("These are the usual values")
                    .clicked()
                {
                    (s.cda, s.crr) = (d.cda, d.crr);
                    changed = true;
                }
            },
        );
        if changed {
            self.mark_dirty();
        }
        self.settings_goal(ui);
    }

    /// Display: the 3D graphics.
    fn display_main(&mut self, ui: &mut egui::Ui) {
        let gpu_note = if !self.gpu_capable || self.gpu.error().is_some() {
            Some("Detailed graphics aren't available on this computer, so the simple view is used.")
        } else {
            None
        };
        let s = &mut self.store.settings;
        let mut changed = false;
        card(ui, "3D graphics", |ui| {
            changed |= row(
                ui,
                "Renderer",
                "Choose Simple if the 3D view looks wrong or won't start.",
                |ui| {
                    let a = radio_value(
                        ui,
                        &mut s.gpu_3d,
                        true,
                        "Detailed (uses your graphics card)",
                    )
                    .changed();
                    let b = radio_value(
                        ui,
                        &mut s.gpu_3d,
                        false,
                        "Simple (for slow or unsupported graphics)",
                    )
                    .changed();
                    if let Some(note) = gpu_note {
                        ui.colored_label(Color32::from_rgb(240, 150, 80), note);
                    }
                    a || b
                },
            );
            changed |= row(
                ui,
                "Detail",
                "Sets the four settings below. Changing one of them makes it Custom.",
                |ui| {
                    ui.add_enabled_ui(s.gpu_3d, |ui| {
                        let mut level = s.graphics().level();
                        let mut options: Vec<_> = crate::gfx::Quality::ALL
                            .iter()
                            .map(|&q| (Some(q), q.label(), ""))
                            .collect();
                        // Shown, not picked: it is what changing one of the
                        // settings below makes.
                        if level.is_none() {
                            options.push((None, "Custom", "Your own mix of the settings below"));
                        }
                        let c = segmented_some(ui, &mut level, &options, |l| l.is_some());
                        if let (true, Some(q)) = (c, level) {
                            s.gfx_quality = q;
                            s.gfx_custom = None;
                        }
                        c
                    })
                    .inner
                },
            );
            let mut g = s.graphics();
            let before = g;
            let choices = |ui: &mut egui::Ui, value: &mut u8, names: &[(u8, &str)]| {
                let options: Vec<_> = names.iter().map(|&(v, l)| (v, l, "")).collect();
                ui.add_enabled_ui(s.gpu_3d, |ui| segmented(ui, value, &options))
                    .inner
            };
            let three = |names: [&'static str; 3]| [(0, names[0]), (1, names[1]), (2, names[2])];
            use crate::gfx::Graphics;
            row(
                ui,
                "Shadows",
                "Soft shadows are blurrier and lighter work than Sharp.",
                |ui| choices(ui, &mut g.shadows, &three(Graphics::SHADOWS)),
            );
            row(
                ui,
                "Grass",
                "Grass along the road. Full has over twice as much as Some.",
                |ui| choices(ui, &mut g.grass, &three(Graphics::GRASS)),
            );
            row(
                ui,
                "Edge smoothing",
                "Smooths jagged edges. Matters less on a sharp screen.",
                |ui| choices(ui, &mut g.smoothing, &Graphics::SMOOTHING),
            );
            row(
                ui,
                "Whole trees",
                "How far trees are drawn in full before they turn into flat \
                 pictures: 150, 200 or 300 m.",
                |ui| choices(ui, &mut g.trees, &three(Graphics::TREES)),
            );
            if g != before {
                // Back on a level when the four match one.
                match g.level() {
                    Some(q) => {
                        s.gfx_quality = q;
                        s.gfx_custom = None;
                    }
                    None => s.gfx_custom = Some(g),
                }
                changed = true;
            }
            changed |= row(
                ui,
                "Resolution",
                "Draws the 3D world at fewer pixels; the panels stay sharp. \
                 Automatic: 100%, or 67% on Low.",
                |ui| {
                    ui.add_enabled_ui(s.gpu_3d, |ui| {
                        segmented(
                            ui,
                            &mut s.resolution,
                            &[
                                (0, "Automatic", ""),
                                (100, "100%", ""),
                                (85, "85%", ""),
                                (75, "75%", ""),
                                (50, "50%", ""),
                            ],
                        )
                    })
                    .inner
                },
            );
            #[cfg(target_os = "linux")]
            {
                use crate::window::{AUTOMATIC, WAYLAND, X11};
                let now = crate::window::CHOSEN.get().map_or("", |s| s.as_str());
                let tip = format!(
                    "Takes effect on the next start. Automatic uses X11 on laptops with \
                     NVIDIA offload, where Wayland can hold the frame rate to 30.\n\nNow: {now}."
                );
                changed |= row(ui, "Window", &tip, |ui| {
                    segmented(
                        ui,
                        &mut s.window_system,
                        &[
                            (AUTOMATIC, "Automatic", ""),
                            (WAYLAND, "Wayland", ""),
                            (X11, "X11 (XWayland)", ""),
                        ],
                    )
                });
            }
            changed |= row(
                ui,
                "Frame rate",
                "30 FPS is smooth enough for riding and halves the work.",
                |ui| {
                    segmented(
                        ui,
                        &mut s.fps_limit,
                        &[
                            (30, "30 FPS", ""),
                            (60, "60 FPS", ""),
                            (0, "Screen rate", "As many as your screen shows"),
                        ],
                    )
                },
            );
        });
        if changed {
            self.mark_dirty();
        }
    }

    /// Display: the interface, the ride screen and the sky.
    fn display_more(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.store.settings;
        let mut changed = false;
        let mut scale = s.ui_scale;
        card(ui, "Interface", |ui| {
            row(ui, "Interface size", "", |ui| {
                egui::ComboBox::from_id_salt("ui-scale")
                    .selected_text(format!("{:.0}%", scale * 100.0))
                    .show_ui(ui, |ui| {
                        for pct in [75, 80, 90, 100, 110, 125, 150, 175, 200] {
                            ui.selectable_value(&mut scale, pct as f32 / 100.0, format!("{pct}%"));
                        }
                    });
            });
        });
        if scale != s.ui_scale {
            s.ui_scale = scale;
            ui.ctx().set_zoom_factor(scale);
            changed = true;
        }
        card(ui, "Ride screen", |ui| {
            changed |= row(ui, "Show", "Press V while riding to switch.", |ui| {
                segmented(
                    ui,
                    &mut s.view_3d,
                    &[
                        (true, "3D view", "The 3D world"),
                        (false, "Dashboard", "Numbers and charts"),
                    ],
                )
            });
            changed |= row(
                ui,
                "Screen",
                "Pausing, finishing or ten minutes without pedalling lets it sleep as usual.",
                |ui| {
                    checkbox(ui, &mut s.keep_awake, "Keep the screen awake while riding").changed()
                },
            );
            changed |= row(
                ui,
                "Readouts",
                "At the top right of the 3D view. The network link is the phone remote's \
                 (good, fair or poor from the round trip the phone measures), so it shows \
                 while the phone remote is on.",
                |ui| {
                    let a = ui.checkbox(&mut s.show_fps, "Frames a second").changed();
                    let b = ui
                        .checkbox(&mut s.show_link, "Network link quality")
                        .changed();
                    a || b
                },
            );
        });
        card(ui, "Sky", |ui| {
            changed |= row(ui, "Time of day", "", |ui| {
                let options = TimeOfDay::ALL.map(|t| (t, t.label(), ""));
                segmented(ui, &mut s.time_of_day, &options)
            });
            changed |= row(ui, "Weather", "", |ui| {
                let options = Weather::ALL.map(|w| (w, w.label(), ""));
                segmented(ui, &mut s.weather, &options)
            });
        });
        if changed {
            self.mark_dirty();
        }
    }

    fn settings_sound(&mut self, ui: &mut egui::Ui) {
        let player = self.sound.player();
        let s = &mut self.store.settings;
        let mut changed = false;
        let mut test = false;
        let mut volume = None;
        card(ui, "Audio cues", |ui| {
            changed |= row(
                ui,
                "Beeps",
                "A 3-2-1 countdown before each interval, a chime at the end, and a warning if \
                 the trainer disconnects.",
                |ui| checkbox(ui, &mut s.sounds, "Play audio cues").changed(),
            );
            row(ui, "Volume", "", |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Slider::new(&mut s.volume, 0.05..=1.0)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        )
                        .changed()
                    {
                        volume = Some(s.volume);
                    }
                    test = ui.button("Test").clicked();
                });
                if player.is_none() {
                    ui.colored_label(
                        Color32::from_rgb(240, 150, 80),
                        crate::sound::install_hint(),
                    );
                }
            });
        });
        if let Some(v) = volume {
            self.sound.set_volume(v);
            changed = true;
        }
        if test {
            self.sound.play(Cue::Done);
        }
        if changed {
            self.mark_dirty();
        }
    }

    fn settings_remote(&mut self, ui: &mut egui::Ui) {
        let mut on = self.store.settings.remote_enabled;
        let mut toggled = false;
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                toggled = checkbox(
                    ui,
                    &mut on,
                    RichText::new("Turn on the phone remote").size(15.0),
                )
                .changed();
                help_tip(
                    ui,
                    "See your numbers on your phone and start, pause, skip steps or change \
                     the intensity from it. Your phone must be on the same Wi-Fi as this \
                     computer.",
                );
            });
        });
        if toggled {
            self.store.settings.remote_enabled = on;
            self.mark_dirty();
            if on {
                self.start_remote();
            } else {
                self.remote = None;
                self.remote_error = None;
            }
        }
        if !on {
            return;
        }
        if let Some(e) = self.remote_error.clone() {
            let mut retry = false;
            card(ui, "Couldn't start", |ui| {
                ui.colored_label(Color32::from_rgb(240, 130, 90), e);
                retry = ui.button("Try again").clicked();
            });
            if retry {
                self.start_remote();
            }
            return;
        }
        if self.remote.is_none() {
            return;
        }
        let url = self.remote_url.clone();
        let connected = self.remote.as_ref().is_some_and(|r| r.phone_connected());
        let port = self.store.settings.remote_port;
        let mut rotate = false;
        card(ui, "Connect your phone", |ui| {
            ui.horizontal_top(|ui| {
                qr_code(ui, &url, 4.0);
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label("Scan with your phone, or open:");
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(&url).monospace()).selectable(true));
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(url.clone());
                        }
                    });
                    if connected {
                        ui.colored_label(Color32::from_rgb(110, 210, 130), "● Phone connected");
                    } else {
                        ui.label(RichText::new("Waiting for your phone…").weak());
                    }
                    rotate = ui
                        .button("New code")
                        .on_hover_text("Make a new link; phones using the old one stop working")
                        .clicked();
                });
            });
        });
        card(ui, "", |ui| {
            egui::CollapsingHeader::new("Phone can't connect?")
                .default_open(false)
                .show(ui, |ui| {
                    let (why, cmd) = crate::platform::firewall_hint(port);
                    ui.label(RichText::new(why).weak());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&cmd).monospace().size(12.5))
                                .selectable(true),
                        );
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(cmd.clone());
                        }
                    });
                });
        });
        if rotate {
            self.store.settings.remote_token = crate::remote::new_token();
            self.mark_dirty();
            self.start_remote();
        }
    }

    fn settings_strava(&mut self, ui: &mut egui::Ui) {
        let mut connect = false;
        let mut disconnect = false;
        let connected = self.strava_creds.is_connected();
        card(ui, "Connect", |ui| {
            if !connected {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Set up once, in two minutes:").weak());
                    help_tip(
                        ui,
                        "Strava lets each person connect apps through their own free Strava \
                         API application.",
                    );
                });
                for (i, step) in [
                    "Open strava.com/settings/api (the button below) and sign in.",
                    "Fill in the form: any name (e.g. PedalMate), category Training, any \
                     website (e.g. https://github.com/cdwilson127/pedalmate), and \
                     Authorization Callback Domain: localhost. Upload any icon.",
                    "Copy the Client ID and Client Secret it shows into the boxes below.",
                    "Press Connect, then Authorize on the Strava page that opens.",
                ]
                .iter()
                .enumerate()
                {
                    ui.label(RichText::new(format!("{}. {step}", i + 1)).size(12.5));
                }
                ui.add_space(4.0);
                if ui.button("Open strava.com/settings/api").clicked() {
                    crate::platform::open(crate::strava::API_SETTINGS);
                }
                ui.add_space(6.0);
            }
            row(ui, "Client ID", "", |ui| {
                ui.add_enabled(
                    !connected,
                    egui::TextEdit::singleline(&mut self.strava_edit.client_id)
                        .hint_text("e.g. 123456")
                        .desired_width(240.0),
                );
            });
            row(ui, "Client Secret", "Kept only on this computer.", |ui| {
                ui.add_enabled(
                    !connected,
                    egui::TextEdit::singleline(&mut self.strava_edit.client_secret)
                        .password(true)
                        .hint_text("paste the Client Secret")
                        .desired_width(240.0),
                );
            });
            ui.horizontal(|ui| {
                if connected {
                    disconnect = ui.button("Disconnect").clicked();
                } else {
                    let can = self.strava_edit.has_app() && !self.strava_busy;
                    connect = ui.add_enabled(can, egui::Button::new("Connect")).clicked();
                }
                if self.strava_busy {
                    ui.spinner();
                    ui.label("Waiting for you to press Authorize on Strava…");
                }
                match &self.strava_status {
                    Some(Ok(m)) => {
                        ui.colored_label(Color32::from_rgb(110, 210, 130), m);
                    }
                    Some(Err(e)) => {
                        ui.colored_label(Color32::from_rgb(240, 130, 90), e);
                    }
                    None if connected => {
                        let who = &self.strava_creds.athlete;
                        ui.colored_label(
                            Color32::from_rgb(110, 210, 130),
                            if who.is_empty() {
                                "Connected".to_string()
                            } else {
                                format!("Connected as {who}")
                            },
                        );
                    }
                    None => {}
                }
            });
        });
        if connect {
            self.strava_busy = true;
            self.strava_status = None;
            self.strava
                .send(crate::strava::Request::Connect(self.strava_edit.clone()));
        }
        if disconnect {
            // Keep the app's ID and secret for reconnecting; forget the tokens.
            self.strava_creds = crate::strava::Credentials {
                client_id: self.strava_creds.client_id.clone(),
                client_secret: self.strava_creds.client_secret.clone(),
                ..Default::default()
            };
            self.strava_edit = self.strava_creds.clone();
            self.strava_status = None;
            let _ = self.strava_creds.save(&self.paths.strava_file());
        }
        if !self.strava_creds.is_connected() {
            return;
        }
        let s = &mut self.store.settings;
        let mut changed = false;
        card(ui, "Uploads", |ui| {
            changed |= row(
                ui,
                "Finished rides",
                "Sent as indoor (trainer) rides.",
                |ui| checkbox(ui, &mut s.strava_upload, "Upload when I press Finish").changed(),
            );
        });
        if changed {
            self.mark_dirty();
        }
    }

    fn settings_icu(&mut self, ui: &mut egui::Ui) {
        let mut connect = false;
        let mut disconnect = false;
        card_tip(
            ui,
            "Account",
            "Bring the rides you plan on intervals.icu into your calendar, and upload your rides \
             there. Find your athlete ID and API key on intervals.icu under Settings › \
             Developer Settings.",
            |ui| {
                row(ui, "Athlete ID", "", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.icu_edit.athlete)
                            .hint_text("e.g. i12345 (or 0)")
                            .desired_width(240.0),
                    );
                });
                row(ui, "API key", "Kept only on this computer.", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.icu_edit.key)
                            .password(true)
                            .hint_text("paste your API key")
                            .desired_width(240.0),
                    );
                });
                ui.horizontal(|ui| {
                    let can = self.icu_edit.is_set() && !self.icu_busy;
                    let label = if self.icu_creds.is_set() {
                        "Reconnect"
                    } else {
                        "Connect"
                    };
                    connect = ui.add_enabled(can, egui::Button::new(label)).clicked();
                    if self.icu_creds.is_set() {
                        disconnect = ui.button("Disconnect").clicked();
                    }
                    if self.icu_busy {
                        ui.spinner();
                    }
                    match &self.icu_status {
                        Some(Ok(m)) => {
                            ui.colored_label(Color32::from_rgb(110, 210, 130), m);
                        }
                        Some(Err(e)) => {
                            ui.colored_label(Color32::from_rgb(240, 130, 90), e);
                        }
                        None => {}
                    }
                });
            },
        );
        if connect {
            self.icu_busy = true;
            self.icu_status = None;
            self.icu
                .send(crate::icu::Request::Test(self.icu_edit.clone()));
        }
        if disconnect {
            self.icu_creds = Default::default();
            self.icu_edit = Default::default();
            self.icu_athlete = None;
            self.icu_status = None;
            let _ = std::fs::remove_file(self.paths.credentials_file());
        }
        if !self.icu_creds.is_set() {
            return;
        }
        let icu_ftp = self.icu_athlete.as_ref().and_then(|a| a.ftp);
        let s = &mut self.store.settings;
        let mut changed = false;
        let mut sync_now = false;
        card(ui, "Sync", |ui| {
            changed |= row(
                ui,
                "Planned rides",
                "The next four weeks, checked every 30 minutes.",
                |ui| {
                    let c = checkbox(ui, &mut s.icu_sync_plan, "Add them to my calendar").changed();
                    sync_now = ui.button("Sync now").clicked();
                    c
                },
            );
            changed |= row(ui, "Finished rides", "", |ui| {
                checkbox(ui, &mut s.icu_upload, "Upload when I press Finish").changed()
            });
            if let Some(ftp) = icu_ftp.filter(|f| (f - s.ftp).abs() >= 1.0) {
                row(ui, "FTP", "", |ui| {
                    ui.label(format!(
                        "intervals.icu has {ftp:.0} W, PedalMate {:.0} W.",
                        s.ftp
                    ));
                    if ui.button(format!("Use {ftp:.0} W")).clicked() {
                        s.ftp = ftp;
                        changed = true;
                    }
                });
            }
        });
        if changed {
            self.mark_dirty();
        }
        if sync_now {
            self.icu_sync();
        }
    }

    /// Routes: making random ones.
    fn routes_random(&mut self, ui: &mut egui::Ui) {
        let mut make = false;
        let mut forget = None;
        let mut changed = false;
        let units = self.store.settings.units;
        card_tip(
            ui,
            "Random routes",
            "A new road each time, with its own bends, hills, farms and forest. You can also \
             make one from the route menu (+ New random route).",
            |ui| {
                let r = &mut self.store.settings.random_route;
                changed |= row(ui, "Scenery", "", |ui| {
                    let mut c = false;
                    egui::ComboBox::from_id_salt("random-scenery")
                        .width(130.0)
                        .truncate()
                        .selected_text(r.scenery.label())
                        .show_ui(ui, |ui| {
                            for option in route::Scenery::ALL {
                                c |= ui
                                    .selectable_value(&mut r.scenery, option, option.label())
                                    .changed();
                            }
                        });
                    c
                });
                changed |= row(ui, "Length", "", |ui| {
                    let mut km = r.km as f64;
                    let lo = *crate::routegen::KM_RANGE.start() as f64;
                    let hi = *crate::routegen::KM_RANGE.end() as f64;
                    let c = ui
                        .add(
                            egui::Slider::new(&mut km, lo..=hi)
                                .step_by(1.0)
                                .custom_formatter(|v, _| units.route_name(&format!("{v:.0} km"))),
                        )
                        .changed();
                    r.km = km.round() as u32;
                    c
                });
                changed |= row(
                ui,
                "Shape",
                "A loop is ridden lap after lap. Point to point finishes somewhere else; the road \
                 carries on past the finish if your workout is still going.",
                |ui| {
                    let options = route::Shape::ALL.map(|s| (s, s.label(), ""));
                    segmented(ui, &mut r.shape, &options)
                },
            );
                changed |= row(
                ui,
                "Hills",
                "Flat: under 2 %. Rolling: up to 5 %. Hilly: up to 8.5 %. Mountains: long climbs \
                 up to 10 %.",
                |ui| {
                    let options = crate::routegen::Hills::ALL.map(|h| (h, h.label(), ""));
                    segmented(ui, &mut r.hills, &options)
                },
            );
                row(ui, "", "", |ui| {
                    if ui.button("Make a new route and ride it").clicked() {
                        make = true;
                    }
                });
                if !self.store.random_routes.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Made so far").strong());
                }
                for (i, spec) in self.store.random_routes.iter().enumerate() {
                    let id = spec.id();
                    let name = self
                        .routes
                        .iter()
                        .find(|r| r.base_id() == id)
                        .map(|r| units.route_name(&r.name))
                        .unwrap_or_default();
                    row(ui, &name, "", |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(spec.scenery.label()).color(theme::TEXT_DIM));
                            if ui.small_button("Remove").clicked() {
                                forget = Some(i);
                            }
                        });
                    });
                }
            },
        );
        if changed {
            self.mark_dirty();
        }
        if make {
            self.new_random_route();
            self.tab = super::Tab::Ride;
        }
        if let Some(i) = forget {
            self.store.random_routes.remove(i);
            self.rebuild_routes();
            self.mark_dirty();
        }
    }

    /// Routes: the ones you imported.
    fn routes_imported(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        let mut rebuild = false;
        let mut renamed = None;
        let mut pick = false;
        let picking = self.picking.is_some();
        card_tip(
            ui,
            "Imported routes",
            "Ride a real route: import a .gpx, .tcx or .fit file from Strava, Komoot, \
             RideWithGPS, Garmin Connect… or drop one onto the window. A route that ends away from its start is ridden point to \
             point.",
            |ui| {
                if ui
                    .add_enabled(!picking, egui::Button::new("Import a route…"))
                    .clicked()
                {
                    pick = true;
                }
                if self.store.gpx_routes.is_empty() {
                    ui.label(RichText::new("None yet.").color(theme::TEXT_DIM));
                }
                for (i, g) in self.store.gpx_routes.iter_mut().enumerate() {
                    ui.horizontal_top(|ui| {
                        // Its name, to change as you like.
                        if ui
                            .add(egui::TextEdit::singleline(&mut g.name).desired_width(LABEL_WIDTH))
                            .on_hover_text("The route's name")
                            .changed()
                        {
                            renamed = Some((g.id.clone(), g.name.clone()));
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let mut sc = g.scenery.unwrap_or(route::Scenery::Hills);
                            egui::ComboBox::from_id_salt(("scenery", i))
                                .width(130.0)
                                .truncate()
                                .selected_text(sc.label())
                                .show_ui(ui, |ui| {
                                    for option in route::Scenery::ALL {
                                        ui.selectable_value(&mut sc, option, option.label());
                                    }
                                });
                            if Some(sc) != g.scenery
                                && !(g.scenery.is_none() && sc == route::Scenery::Hills)
                            {
                                g.scenery = Some(sc);
                                rebuild = true;
                            }
                            let mut shape = g.shape();
                            let options = route::Shape::ALL.map(|s| (s, s.label(), ""));
                            if segmented(ui, &mut shape, &options) {
                                g.shape = Some(shape);
                                rebuild = true;
                            }
                            if ui.small_button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
            },
        );
        if pick {
            self.pick_file(
                "Import a route",
                &[("Routes (.gpx, .tcx, .fit)", &["gpx", "tcx", "fit"])],
            );
        }
        if let Some((id, name)) = renamed {
            for r in self.routes.iter_mut().filter(|r| r.base_id() == id) {
                r.name = if r.is_reversed() {
                    route::reversed_name(&name, None)
                } else {
                    name.clone()
                };
            }
            self.mark_dirty();
        }
        if rebuild {
            self.rebuild_routes();
            self.mark_dirty();
        }
        if let Some(i) = remove {
            self.store.gpx_routes.remove(i);
            self.rebuild_routes();
            self.mark_dirty();
        }
    }

    /// Ride files in the activities folder that no ride in History uses
    /// (left behind by rides deleted before deleting also moved the file).
    fn orphan_activity_files(&self) -> Vec<std::path::PathBuf> {
        let used: std::collections::HashSet<std::path::PathBuf> = self
            .store
            .history
            .iter()
            .filter_map(|h| Path::new(&h.file).canonicalize().ok())
            .collect();
        std::fs::read_dir(&self.paths.activities)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| e == "tcx")
                    && p.file_name().is_some_and(|n| n != "in-progress.tcx")
                    && p.canonicalize().is_ok_and(|c| !used.contains(&c))
            })
            .collect()
    }

    fn settings_data(&mut self, ui: &mut egui::Ui) {
        let data = self.paths.data.clone();
        let remembered = self.store.settings.auto_connect.len();
        let orphans = self.orphan_activity_files();
        let mut forget = false;
        let mut clean = false;
        card(ui, "Your data", |ui| {
            row(
                ui,
                "Folder",
                "Settings, calendar, rides (.tcx) and the log. Nothing about you or your rides \
                 leaves your computer unless you connect intervals.icu or Strava.",
                |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(data.display().to_string()).monospace())
                            .selectable(true),
                    );
                    if ui.button("Open data folder").clicked() {
                        let _ = std::fs::create_dir_all(&data);
                        crate::platform::open(&data);
                    }
                },
            );
        });
        if !orphans.is_empty() {
            card(ui, "Leftover ride files", |ui| {
                row(
                    ui,
                    &match orphans.len() {
                        1 => "1 file".to_string(),
                        n => format!("{n} files"),
                    },
                    "Ride files that aren't in History any more, from rides you deleted earlier.",
                    |ui| {
                        clean = ui.button(format!("Move them to the {TRASH}")).clicked();
                    },
                );
            });
        }
        card(ui, "Devices", |ui| {
            row(
                ui,
                "Remembered devices",
                "PedalMate reconnects these when it starts.",
                |ui| {
                    ui.label(match remembered {
                        0 => "None".to_string(),
                        1 => "1 device".to_string(),
                        n => format!("{n} devices"),
                    });
                    forget = ui
                        .add_enabled(
                            remembered > 0,
                            egui::Button::new("Forget remembered devices"),
                        )
                        .clicked();
                },
            );
        });
        let mut check_now = false;
        let mut changed = false;
        card(ui, "About", |ui| {
            ui.label(format!(
                "PedalMate {} — free, local indoor cycling.",
                env!("CARGO_PKG_VERSION")
            ));
            ui.label(format!(
                "Based on {} {} by hmaltawil. Not made or endorsed by the {} author.",
                crate::brand::UPSTREAM_NAME,
                crate::brand::UPSTREAM_VERSION,
                crate::brand::UPSTREAM_NAME
            ));
            ui.hyperlink_to("Source code on GitHub", crate::brand::REPO_URL);
            row(
                ui,
                "Updates",
                "Asks GitHub once at start-up whether a newer version exists. Nothing about you \
                 or your rides is sent.",
                |ui| {
                    changed |= checkbox(
                        ui,
                        &mut self.store.settings.check_updates,
                        "Check for new versions",
                    )
                    .changed();
                    use crate::update::Status;
                    let checking = matches!(self.update, Some(Status::Checking));
                    match &self.update {
                        None => {}
                        Some(Status::Checking) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Checking…").weak());
                            });
                        }
                        Some(Status::UpToDate) => {
                            ui.label(RichText::new("You have the latest version.").weak());
                        }
                        Some(Status::Available(r)) => {
                            ui.colored_label(
                                ACCENT,
                                format!("PedalMate {} is available.", r.version),
                            );
                            ui.hyperlink_to("Open the download page", &r.url);
                        }
                        Some(Status::Failed(e)) => {
                            ui.colored_label(
                                Color32::from_rgb(240, 150, 80),
                                format!("Could not check: {e}"),
                            );
                        }
                    }
                    check_now = ui
                        .add_enabled(!checking, egui::Button::new("Check now"))
                        .clicked();
                },
            );
        });
        if check_now {
            self.check_for_update();
        }
        if changed {
            self.mark_dirty();
        }
        if clean {
            let mut failed = 0;
            for f in &orphans {
                if crate::activity::move_to_trash(f).is_err() {
                    failed += 1;
                }
            }
            let moved = orphans.len() - failed;
            self.log_line(format!("Moved {moved} leftover ride files to the {TRASH}"));
            self.notify(if failed == 0 {
                format!("Moved {moved} leftover ride files to the {TRASH}")
            } else {
                format!("Moved {moved} files to the {TRASH}; {failed} could not be moved")
            });
        }
        if forget {
            self.store.settings.auto_connect.clear();
            self.dev.send(Cmd::AutoConnect(vec![]));
            self.mark_dirty();
        }
    }
}
