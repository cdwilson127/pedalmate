//! Reactions on the rider's side: sending (keys 1 to 8, the React button
//! and the bar it folds out, the phone remote's buttons), your own last
//! send on your HUD, a toast when one is for you, and the simulated riders
//! that speak under `--reactions`. What the relay carries is in `relay-wire`;
//! the eight, the send limit and who "Thanks for the pull" goes to are in
//! `group::reactions`; the bubbles and list lines come from the rider store.

use super::*;
use crate::group::reactions as r;

/// What the app remembers about reactions.
#[derive(Default)]
pub(super) struct ReactState {
    /// The bar of eight is folded out.
    open: bool,
    limit: r::Limiter,
    pull: r::Pull,
    /// `Link::joins` when the thanks memory was last cleared.
    joins_seen: u32,
    /// Your last send and when (egui's clock, seconds).
    sent: Option<(u8, f64)>,
    /// `--reactions`: the simulated riders speak, one a second.
    pub(super) sim: bool,
    sim_next: f64,
    sim_count: u32,
}

impl App {
    fn react_time(&self) -> f64 {
        self.egui_ctx.input(|i| i.time)
    }

    /// Whether a reaction can go now, or why not. Off with nobody to ride
    /// with (solo, or only the virtual riders): they never send or receive.
    pub(super) fn react_rule(&self) -> Result<(), &'static str> {
        self.group.can_react()?;
        if !self.react.limit.ready(self.react_time()) {
            return Err("Wait a moment");
        }
        Ok(())
    }

    /// Send a reaction to the riders near you: aimed by `Pull::target`.
    pub(super) fn send_reaction(&mut self, kind: u8) {
        if !r::known(kind) {
            return;
        }
        if let Err(why) = self.react_rule() {
            self.notify(why);
            return;
        }
        let now = self.react_time();
        let ahead = self
            .others
            .nearest_ahead(self.ride.route_pos(), self.ride.going_back);
        let target = self
            .react
            .pull
            .target(kind, ahead, now, |id| self.others.contains(id));
        self.react.limit.take(now);
        self.group.react(kind, target);
        self.ride_stats.reactions += 1;
        self.react.sent = Some((kind, now));
        self.react.open = false;
    }

    /// Keys 1 to 8, on the Ride tab, when the window has focus and no text
    /// field is taking keys.
    pub(super) fn react_keys(&mut self, ctx: &egui::Context) {
        if self.tab != Tab::Ride || !ctx.input(|i| i.focused) {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let running = self.ride.state == ride::State::Running;
        for key in r::KEYS {
            let Some(kind) = r::kind_for_key(key, typing, running) else {
                continue;
            };
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                // A key that can't send says nothing: the button's hover
                // text says why.
                if self.react_rule().is_ok() {
                    self.send_reaction(kind);
                }
            }
        }
    }

    /// Once a frame: who you are close behind, the toast for a reaction
    /// that is for you, and the simulated riders' voices.
    pub(super) fn react_tick(&mut self) {
        let now = self.react_time();
        self.others
            .set_reactions_shown(self.store.settings.show_reactions);
        // Slots can belong to other people after a fresh join.
        if self.group.joins() != self.react.joins_seen {
            self.react.joins_seen = self.group.joins();
            self.react.pull.clear();
        }
        if self.group.active() {
            let ahead = self
                .others
                .nearest_ahead(self.ride.route_pos(), self.ride.going_back);
            self.react.pull.observe(ahead, now);
        } else {
            self.react.pull.clear();
        }
        if self.group.can_react().is_err() {
            self.react.open = false;
        }
        for (name, kind) in self.group.take_aimed() {
            if let Some(what) = r::label(kind) {
                self.notify(format!("{name}: {what}"));
            }
        }
        if self.react.sim && now >= self.react.sim_next {
            if let Some(n) = self.crowd.as_ref().map(|c| c.size()).filter(|&n| n > 0) {
                self.react.sim_next = now + 1.0;
                let i = self.react.sim_count;
                self.react.sim_count += 1;
                let who = i as usize % n;
                self.others.react(who as u32, (i % 8) as u8 + 1);
            }
        }
    }

    /// The React button, with the ride's controls.
    pub(super) fn react_button(&mut self, ui: &mut egui::Ui) {
        let rule = self.group.can_react();
        let open = self.react.open && rule.is_ok();
        let resp = ui
            .add_enabled_ui(rule.is_ok(), |ui| {
                // Never wrap the word letter by letter when the row is full.
                ui.add(
                    egui::Button::new("React")
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .selected(open),
                )
            })
            .inner;
        let resp = match rule {
            Ok(()) => {
                resp.on_hover_text("Wave, say thanks and more to the riders near you (keys 1 to 8)")
            }
            Err(why) => resp.on_disabled_hover_text(why),
        };
        if resp.clicked() {
            self.react.open = !self.react.open;
        }
    }

    /// The bar of eight, folded out under the controls: the number is the
    /// key. It folds back after one is sent, or on a second press of React.
    pub(super) fn reaction_bar(&mut self, ctx: &egui::Context, top: Pos2, max_w: f32) {
        if !self.react.open || self.group.can_react().is_err() {
            return;
        }
        let rule = self.react_rule();
        let mut pick = None;
        egui::Area::new(egui::Id::unique("pedalmate-reaction-bar"))
            .order(egui::Order::Middle)
            .fixed_pos(top)
            .pivot(Align2::CENTER_TOP)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((max_w - 24.0).max(200.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for kind in r::kinds() {
                            let label = format!("{kind}  {}", r::label(kind).unwrap_or(""));
                            let resp = ui.add_enabled(rule.is_ok(), egui::Button::new(label));
                            let resp = match rule {
                                Ok(()) => resp.on_hover_text(r::hint(kind).unwrap_or("")),
                                Err(why) => resp.on_disabled_hover_text(why),
                            };
                            if resp.clicked() {
                                pick = Some(kind);
                            }
                        }
                    });
                });
            });
        if let Some(kind) = pick {
            self.send_reaction(kind);
        }
    }

    /// "You: Wave" for a few seconds after you send one, over the strip.
    pub(super) fn paint_react_sent(&self, painter: &egui::Painter, strip: Rect) {
        let Some((kind, at)) = self.react.sent else {
            return;
        };
        let now = self.react_time();
        let Some(what) = r::label(kind).filter(|_| now - at < r::SENT_SECS) else {
            return;
        };
        let left = (r::SENT_SECS - (now - at)).min(0.4) / 0.4;
        let fade = left.clamp(0.0, 1.0) as f32;
        let font = theme::semibold(theme::scale::LABEL);
        let g = painter.layout_no_wrap(
            format!("You: {what}"),
            font,
            Color32::WHITE.gamma_multiply(fade),
        );
        let rect = Rect::from_center_size(
            Pos2::new(strip.center().x, strip.top() - 16.0),
            g.size() + Vec2::new(18.0, 8.0),
        );
        painter.rect_filled(
            rect,
            CornerRadius::same(9),
            Color32::from_black_alpha((160.0 * fade) as u8),
        );
        painter.galley(rect.center() - g.size() / 2.0, g, Color32::WHITE);
        self.egui_ctx.request_repaint();
    }

    /// What the phone's Reactions buttons need: on or off, with the reason.
    pub(super) fn react_phone_state(&self) -> serde_json::Value {
        let rule = self.react_rule();
        serde_json::json!({
            "allowed": rule.is_ok(),
            "reason": rule.err(),
        })
    }
}
