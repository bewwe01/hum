//! FX: effects with an on/off switch and an amount each, for the whole mix
//! or for one loop layer. Also the performance buttons on the Play screen:
//! FX, Drag, Stutter and Tape stop.

use eframe::egui::{self, pos2, vec2, Align2, Id, Painter, Rect, Stroke};
use hum_engine::engine::Cmd;
use hum_engine::fxchain::{self, FxAmounts, FX};

use crate::app::HumApp;
use crate::icons;
use crate::state::{DragDepth, FxSetting, FxSettings};
use crate::theme::{self, inter, GAP};
use crate::widgets;

/// What the FX screen edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FxTarget {
    /// Everything you hear.
    Mix,
    /// One loop layer.
    Layer(usize),
}

impl HumApp {
    /// The FX settings of a target (None if the layer is gone).
    pub(crate) fn fx_settings(&self, target: FxTarget) -> Option<FxSettings> {
        match target {
            FxTarget::Mix => Some(self.st.fx.clone()),
            FxTarget::Layer(slot) => self.layer(slot).map(|l| l.fx.clone()),
        }
    }

    /// Store changed FX settings and tell the engine.
    fn set_fx_settings(&mut self, target: FxTarget, fx: FxSettings) {
        match target {
            // The mix FX reach the engine with the next frame (push_fx).
            FxTarget::Mix => self.st.fx = fx,
            FxTarget::Layer(slot) => {
                let before = self.layer(slot).map(|l| l.fx.amounts());
                if let Some(Some(l)) = self
                    .st
                    .looper
                    .as_mut()
                    .and_then(|lp| lp.layers.get_mut(slot))
                {
                    l.fx = fx.clone();
                }
                let before = before.unwrap_or(FxAmounts([-1.0; fxchain::COUNT]));
                for (i, (&now, &was)) in fx.amounts().0.iter().zip(before.0.iter()).enumerate() {
                    if now != was {
                        self.send(Cmd::Fx {
                            slot: 1 + slot as u8,
                            fx: i as u8,
                            amount: now,
                        });
                    }
                }
            }
        }
    }

    pub(crate) fn fx_screen(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let target = self.fx_open.unwrap_or(FxTarget::Mix);
        let Some(mut fx) = self.fx_settings(target) else {
            self.fx_open = None;
            return;
        };
        let before = fx.clone();
        let p = ui.painter().clone();

        // ---- header ---------------------------------------------------------------
        let back = Rect::from_min_size(rect.min, vec2(48.0, 48.0));
        let tap = self.touches.button(Id::unique("fx-back"), back);
        widgets::surface(
            &p,
            back,
            16.0,
            widgets::pressed(theme::SURFACE, tap.down),
            theme::LINE,
        );
        icons::chevron_left(&p, back.center(), 24.0, theme::TEXT);
        if tap.clicked {
            self.fx_open = None;
            return;
        }
        let haunted = Rect::from_min_size(
            pos2(rect.right() - 108.0, rect.top() + 2.0),
            vec2(108.0, 44.0),
        );
        let off = Rect::from_min_size(
            pos2(haunted.left() - 72.0, rect.top() + 2.0),
            vec2(64.0, 44.0),
        );
        if self.pill_button(&p, haunted, "fx-haunted", "Haunted", true) {
            fx = FxSettings::from_amounts(&FxAmounts::HAUNTED);
        }
        if fx.count_on() > 0 && self.pill_button(&p, off, "fx-off", "All off", false) {
            fx.all_off();
        }
        let title_x = back.right() + 14.0;
        theme::text(
            &p,
            pos2(title_x, back.center().y - 1.0),
            Align2::LEFT_BOTTOM,
            "FX",
            theme::grotesk(22.0, 700),
            theme::TEXT,
        );
        let subtitle = match target {
            FxTarget::Mix => "Everything you hear".to_owned(),
            FxTarget::Layer(slot) => {
                let sound = self
                    .layer(slot)
                    .map(|l| self.catalog.get(&l.sound).name)
                    .unwrap_or_default();
                format!("Layer {} · {sound}", slot + 1)
            }
        };
        let on = fx.count_on();
        let subtitle = if on > 0 {
            format!("{subtitle} · {on} on")
        } else {
            subtitle
        };
        let sub_w = off.left() - 10.0 - title_x;
        theme::text(
            &p,
            pos2(title_x, back.center().y + 2.0),
            Align2::LEFT_TOP,
            &theme::fit(&p, &subtitle, inter(12.0, 500), sub_w),
            inter(12.0, 500),
            if matches!(target, FxTarget::Layer(_)) {
                theme::AMBER
            } else {
                theme::MUTED
            },
        );

        // ---- tiles ------------------------------------------------------------------
        let body = Rect::from_min_max(pos2(rect.left(), back.bottom() + GAP), rect.max);
        let mix = target == FxTarget::Mix;
        let options_h = if mix { 64.0 } else { 0.0 };
        let wide = body.width() >= 640.0;
        let cols = if wide { 5 } else { 2 };
        let rows = fxchain::COUNT.div_ceil(cols);
        let gap = 8.0;
        let room = body.height() - if mix { options_h + GAP } else { 0.0 };
        let tile_h = ((room - gap * (rows as f32 - 1.0)) / rows as f32).clamp(60.0, 92.0);
        let tile_w = (body.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        for i in 0..fxchain::COUNT {
            let r = Rect::from_min_size(
                pos2(
                    body.left() + (i % cols) as f32 * (tile_w + gap),
                    body.top() + (i / cols) as f32 * (tile_h + gap),
                ),
                vec2(tile_w, tile_h),
            );
            let s = fx.get(i);
            if let Some(new) = self.fx_tile(&p, r, i, s) {
                fx.set(i, new);
            }
        }

        // ---- Drag depth and stutter length (mix only) ------------------------------------
        if mix {
            let grid_bottom = body.top() + rows as f32 * (tile_h + gap) - gap;
            let row = Rect::from_min_size(
                pos2(body.left(), grid_bottom + GAP),
                vec2(body.width(), options_h),
            );
            let half = (row.width() - gap) / 2.0;
            let left = Rect::from_min_size(row.min, vec2(half, options_h));
            let right = Rect::from_min_size(
                pos2(row.left() + half + gap, row.top()),
                vec2(half, options_h),
            );
            for (r, label) in [(left, "DRAG"), (right, "STUTTER")] {
                theme::text(
                    &p,
                    pos2(r.left() + 4.0, r.top() + 8.0),
                    Align2::LEFT_CENTER,
                    label,
                    theme::SECTION,
                    theme::MUTED,
                );
            }
            let seg = |r: Rect| Rect::from_min_max(pos2(r.left(), r.top() + 20.0), r.max);
            if let Some(i) = self.segmented(
                &p,
                seg(left),
                "fx-drag",
                &["−3", "Deep −5"],
                usize::from(self.st.drag == DragDepth::Deep),
            ) {
                self.st.drag = if i == 0 {
                    DragDepth::Drag
                } else {
                    DragDepth::Deep
                };
                if self.drag_on {
                    self.send_drag();
                }
            }
            if let Some(i) = self.segmented(
                &p,
                seg(right),
                "fx-stutter",
                &["1/8", "1/16"],
                usize::from(self.st.stutter == 16),
            ) {
                self.st.stutter = if i == 0 { 8 } else { 16 };
            }
        }

        if fx != before {
            self.set_fx_settings(target, fx);
        }
    }

    /// One effect: tap to switch it on or off; while on, a slider sets the
    /// amount. Returns the new setting if it changed.
    fn fx_tile(&mut self, p: &Painter, r: Rect, i: usize, s: FxSetting) -> Option<FxSetting> {
        let info = &FX[i];
        let mut out = s;
        // The slider along the bottom (only while on) takes drags first.
        let track = Rect::from_min_max(
            pos2(r.left() + 14.0, r.bottom() - 30.0),
            pos2(r.right() - 56.0, r.bottom() - 6.0),
        );
        if s.on {
            let id = Id::unique(("fx-slider", i));
            self.touches.claim(id, track.expand2(vec2(10.0, 4.0)));
            let x = self
                .touches
                .owned(id)
                .filter(|t| !t.ended)
                .last()
                .map(|t| t.pos.x);
            if let Some(x) = x {
                out.amount = ((x - track.left()) / track.width()).clamp(0.01, 1.0);
            }
            let wheel = self.touches.wheel(r);
            if wheel != 0.0 {
                out.amount = (out.amount + wheel * 0.05).clamp(0.01, 1.0);
            }
        }
        let tap = self.touches.button(Id::unique(("fx-tile", i)), r);
        if tap.clicked {
            out.on = !s.on;
            self.haptic();
        }

        let lit = out.on;
        if lit {
            widgets::glow(p, r, 18.0, theme::alpha(theme::VIOLET, 0.22), 14.0);
            widgets::surface(
                p,
                r,
                18.0,
                widgets::pressed(theme::SURFACE_3, tap.down),
                theme::VIOLET,
            );
        } else {
            widgets::surface(
                p,
                r,
                18.0,
                widgets::pressed(theme::SURFACE, tap.down),
                theme::LINE,
            );
        }
        // Power dot.
        let dot = pos2(r.right() - 18.0, r.top() + 20.0);
        if lit {
            p.circle_filled(dot, 9.0, theme::alpha(theme::VIOLET, 0.35));
            p.circle_filled(dot, 5.5, theme::VIOLET_LIGHT);
        } else {
            p.circle_stroke(dot, 5.5, Stroke::new(1.5, theme::alpha(theme::MUTED, 0.7)));
        }
        let name = theme::fit(p, info.name, inter(15.0, 600), r.width() - 48.0);
        theme::text(
            p,
            pos2(r.left() + 14.0, r.top() + 20.0),
            Align2::LEFT_CENTER,
            &name,
            inter(15.0, 600),
            theme::TEXT,
        );
        if lit {
            let (x0, x1, cy) = (track.left(), track.right(), track.center().y);
            p.line_segment([pos2(x0, cy), pos2(x1, cy)], Stroke::new(4.0, theme::LINE));
            let xv = x0 + (x1 - x0) * out.amount;
            p.line_segment(
                [pos2(x0, cy), pos2(xv, cy)],
                Stroke::new(4.0, theme::VIOLET),
            );
            p.circle_filled(pos2(xv, cy), 8.0, theme::TEXT);
            theme::text(
                p,
                pos2(r.right() - 14.0, cy),
                Align2::RIGHT_CENTER,
                &format!("{}%", (out.amount * 100.0).round() as i32),
                theme::grotesk(14.0, 600),
                theme::TEXT,
            );
        } else {
            let about = theme::fit(p, info.about, inter(12.0, 400), r.width() - 28.0);
            theme::text(
                p,
                pos2(r.left() + 14.0, r.bottom() - 16.0),
                Align2::LEFT_CENTER,
                &about,
                inter(12.0, 400),
                theme::MUTED,
            );
        }
        (out != s).then_some(out)
    }

    fn pill_button(
        &mut self,
        p: &Painter,
        r: Rect,
        id: &'static str,
        label: &str,
        primary: bool,
    ) -> bool {
        let tap = self.touches.button(Id::unique(id), r);
        let (fill, border, color) = if primary {
            (theme::AMBER, theme::AMBER_LIGHT, theme::ON_AMBER)
        } else {
            (theme::SURFACE, theme::LINE, theme::TEXT)
        };
        widgets::surface(
            p,
            r,
            r.height() / 2.0,
            widgets::pressed(fill, tap.down),
            border,
        );
        theme::text(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            label,
            inter(14.0, 600),
            color,
        );
        tap.clicked
    }

    /// A segmented control; returns the newly picked index.
    fn segmented(
        &mut self,
        p: &Painter,
        track: Rect,
        id: &'static str,
        labels: &[&str],
        active: usize,
    ) -> Option<usize> {
        p.rect_filled(track, track.height() / 2.0, theme::SURFACE_2);
        let w = (track.width() - 8.0) / labels.len() as f32;
        let mut picked = None;
        for (i, label) in labels.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(track.left() + 4.0 + i as f32 * w, track.top() + 4.0),
                vec2(w, track.height() - 8.0),
            );
            let tap = self.touches.button(Id::unique((id, i)), r);
            let on = i == active;
            if on {
                p.rect_filled(r, r.height() / 2.0, theme::VIOLET);
            }
            let (style, color) = if on {
                (inter(14.0, 600), theme::ON_VIOLET)
            } else {
                (inter(14.0, 500), theme::TEXT)
            };
            theme::text(p, r.center(), Align2::CENTER_CENTER, label, style, color);
            if tap.clicked && !on {
                picked = Some(i);
            }
        }
        picked
    }

    /// FX, Drag, Stutter (hold) and Tape stop (hold), in a row or a
    /// column.
    pub(crate) fn fx_buttons(&mut self, p: &Painter, rect: Rect) {
        self.fx_seen = true;
        let vertical = rect.height() > rect.width() * 1.5;
        let gap = 8.0;
        let n = 4.0;
        let cell = |i: usize| {
            if vertical {
                let h = (rect.height() - gap * (n - 1.0)) / n;
                Rect::from_min_size(
                    pos2(rect.left(), rect.top() + i as f32 * (h + gap)),
                    vec2(rect.width(), h),
                )
            } else {
                let w = (rect.width() - gap * (n - 1.0)) / n;
                Rect::from_min_size(
                    pos2(rect.left() + i as f32 * (w + gap), rect.top()),
                    vec2(w, rect.height()),
                )
            }
        };
        let labels = ["FX", "Drag", "Stutter", "Tape stop"];
        for (i, label) in labels.iter().enumerate() {
            let r = cell(i);
            let tap = self.touches.button(Id::unique(("fx", i)), r);
            let lit = match i {
                0 => !self.st.fx.is_off(),
                1 => self.drag_on,
                2 => self.stutter_held || self.key_stutter,
                _ => self.tape_held || self.key_tape,
            };
            match i {
                0 if tap.clicked => self.fx_open = Some(crate::screens::FxTarget::Mix),
                1 if tap.clicked => {
                    self.drag_on = !self.drag_on;
                    self.send_drag();
                    self.haptic();
                }
                2 => {
                    if tap.pressed && !self.stutter_held {
                        self.stutter_held = true;
                        self.send(Cmd::Stutter(self.st.stutter));
                        self.haptic();
                    } else if self.stutter_held && !tap.down {
                        self.stutter_held = false;
                        if !self.key_stutter {
                            self.send(Cmd::Stutter(0));
                        }
                    }
                }
                3 => {
                    if tap.pressed && !self.tape_held {
                        self.tape_held = true;
                        self.send(Cmd::TapeStop(true));
                        self.haptic();
                    } else if self.tape_held && !tap.down {
                        self.tape_held = false;
                        if !self.key_tape {
                            self.send(Cmd::TapeStop(false));
                        }
                    }
                }
                _ => {}
            }
            let lit = lit || tap.down;
            let (fill, border, color) = if lit {
                (theme::VIOLET, theme::VIOLET_LIGHT, theme::ON_VIOLET)
            } else {
                (theme::SURFACE, theme::LINE, theme::TEXT)
            };
            if lit {
                widgets::glow(p, r, 14.0, theme::alpha(theme::VIOLET, 0.45), 16.0);
            }
            widgets::surface(p, r, 14.0, fill, border);
            let style = inter(if vertical { 12.0 } else { 13.0 }, 600);
            let text = theme::fit(p, label, style, r.width() - 8.0);
            theme::text(p, r.center(), Align2::CENTER_CENTER, &text, style, color);
        }
    }

    /// Let go of Stutter and Tape stop (their button left the screen).
    pub(crate) fn release_fx(&mut self) {
        if self.stutter_held {
            self.stutter_held = false;
            if !self.key_stutter {
                self.send(Cmd::Stutter(0));
            }
        }
        if self.tape_held {
            self.tape_held = false;
            if !self.key_tape {
                self.send(Cmd::TapeStop(false));
            }
        }
    }

    /// Hold 1 = Stutter, hold 4 = Tape stop (computer keyboard).
    pub(crate) fn key_fx(&mut self, tape: bool, down: bool) {
        let (key, touch) = if tape {
            (&mut self.key_tape, self.tape_held)
        } else {
            (&mut self.key_stutter, self.stutter_held)
        };
        if *key == down {
            return;
        }
        *key = down;
        if touch {
            return;
        }
        if tape {
            self.send(Cmd::TapeStop(down));
        } else {
            self.send(Cmd::Stutter(if down { self.st.stutter } else { 0 }));
        }
    }
}
