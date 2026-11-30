//! BOING SYNTH editor: the instrument's parameters in seven sections,
//! envelope drawings that follow the values, presets and audition keys.

use eframe::egui::{self, pos2, vec2, Align2, Color32, Id, Painter, Pos2, Rect, Shape, Stroke};
use hum_engine::boing::{self, Unit, PARAMS, SECTIONS};
use hum_engine::engine::Cmd;

use crate::app::{HumApp, Sheet};
use crate::catalog;
use crate::icons;
use crate::keyboard::PlayMode;
use crate::state::{boing_base, BoingPreset};
use crate::theme::{self, grotesk, inter};
use crate::widgets;

const SHORT: [&str; 7] = ["OSC", "FM", "PITCH", "FILTER", "AMP", "TRANS", "FX"];
const DOUBLE_TAP: f64 = 0.35;

/// Knob travel (0..1) for a value.
fn norm(i: usize, v: f32) -> f32 {
    let d = &PARAMS[i];
    if d.log {
        let (lo, hi) = (d.min.max(1.0e-4), d.max);
        ((v.max(lo) / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
    } else {
        ((v - d.min) / (d.max - d.min)).clamp(0.0, 1.0)
    }
}

fn denorm(i: usize, n: f32) -> f32 {
    let d = &PARAMS[i];
    let n = n.clamp(0.0, 1.0);
    if d.log {
        let lo = d.min.max(1.0e-4);
        lo * (d.max / lo).powf(n)
    } else {
        d.min + (d.max - d.min) * n
    }
}

/// "430 Hz", "+12.0 st", "260 ms", "62 %"...
pub fn format_value(i: usize, v: f32) -> String {
    let d = &PARAMS[i];
    match d.unit {
        Unit::Choice => d
            .choices
            .get(v.round() as usize)
            .copied()
            .unwrap_or("")
            .to_owned(),
        Unit::Percent => format!("{:.0}%", v * 100.0),
        Unit::Semitones => format!("{v:+.1} st"),
        Unit::Seconds if v < 1.0 => format!("{:.0} ms", v * 1000.0),
        Unit::Seconds => format!("{v:.2} s"),
        Unit::Hz if v >= 1000.0 => format!("{:.1} kHz", v / 1000.0),
        Unit::Hz => format!("{v:.0} Hz"),
        Unit::Db => format!("{v:+.1} dB"),
        Unit::Octaves => format!("{v:+.1} oct"),
        Unit::Ratio => format!("{v:.2}"),
        Unit::Cycles => format!("{:.0}°", v * 360.0),
        Unit::Plain => format!("{v:.2}"),
    }
}

impl HumApp {
    /// The BOING SYNTH slot of the chosen sound, if it is one.
    pub(crate) fn boing_slot(&self) -> Option<usize> {
        catalog::parse_boing(&self.st.sound)
    }

    pub(crate) fn boing_params(&self, slot: usize) -> boing::Params {
        match self.st.boing.get(slot).and_then(Option::as_ref) {
            Some(p) => p.params(slot),
            None => boing_base(slot),
        }
    }

    /// Send every parameter of every slot to the engine.
    pub(crate) fn send_boing_all(&self) {
        for slot in 0..boing::SLOTS {
            self.send_boing_slot(slot);
        }
    }

    fn send_boing_slot(&self, slot: usize) {
        let v = self.boing_params(slot);
        for (i, value) in v.iter().enumerate() {
            self.send(Cmd::BoingParam {
                slot: slot as u8,
                param: i as u8,
                value: *value,
            });
        }
    }

    /// Show the user's presets in the Sounds list.
    pub(crate) fn refresh_boing_catalog(&mut self) {
        let user: Vec<(usize, String)> = self
            .st
            .boing
            .iter()
            .enumerate()
            .skip(boing::FACTORY.len())
            .filter_map(|(slot, p)| p.as_ref().map(|p| (slot, p.name.clone())))
            .collect();
        self.catalog.set_boing_user(&user);
    }

    fn set_boing_param(&mut self, slot: usize, i: usize, value: f32) {
        let mut v = self.boing_params(slot);
        let value = boing::clamp_param(i, value);
        if (v[i] - value).abs() < 1.0e-7 {
            return;
        }
        v[i] = value;
        let preset = self.st.boing[slot].get_or_insert_with(|| BoingPreset {
            name: format!("My Boing {}", slot + 1),
            ..BoingPreset::default()
        });
        preset.set_params(slot, &v);
        self.send(Cmd::BoingParam {
            slot: slot as u8,
            param: i as u8,
            value,
        });
    }

    fn select_boing_slot(&mut self, slot: usize) {
        if let Some(index) = self.catalog.index_of(&catalog::boing_key(slot)) {
            self.select_sound(index);
        }
    }

    // ------------------------------------------------------------------
    // Screen

    pub(crate) fn boing_screen(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(slot) = self.boing_slot() else {
            self.boing_open = false;
            return;
        };
        let p = ui.painter().clone();
        let wide = self.landscape;
        let v = self.boing_params(slot);
        let name = self.st.boing[slot]
            .as_ref()
            .map_or_else(|| "Boing".to_owned(), |b| b.name.clone());

        // ---- header ---------------------------------------------------------
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
        let back = Rect::from_min_size(header.min, vec2(44.0, 44.0));
        let tap = self.touches.button(Id::unique("boing-back"), back);
        widgets::circle(
            &p,
            back.center(),
            22.0,
            widgets::pressed(theme::SURFACE, tap.down),
            theme::LINE,
        );
        icons::chevron_left(&p, back.center(), 24.0, theme::TEXT);
        if tap.clicked {
            self.boing_open = false;
            return;
        }
        let presets =
            Rect::from_min_size(pos2(header.right() - 92.0, header.top()), vec2(92.0, 44.0));
        let tap = self.touches.button(Id::unique("boing-presets"), presets);
        widgets::surface(
            &p,
            presets,
            22.0,
            widgets::pressed(theme::SURFACE_3, tap.down),
            theme::VIOLET,
        );
        theme::text(
            &p,
            presets.center(),
            Align2::CENTER_CENTER,
            "Presets",
            inter(14.0, 600),
            theme::TEXT,
        );
        if tap.clicked {
            self.sheet = Some(Sheet::BoingPresets);
        }
        let title_x = back.right() + 12.0;
        theme::text(
            &p,
            pos2(title_x, header.center().y - 1.0),
            Align2::LEFT_BOTTOM,
            "BOING SYNTH",
            grotesk(17.0, 700),
            theme::AMBER,
        );
        let title_w = if wide {
            150.0
        } else {
            presets.left() - 8.0 - title_x
        };
        let shown = theme::fit(&p, &name, inter(13.0, 500), title_w);
        theme::text(
            &p,
            pos2(title_x, header.center().y + 1.0),
            Align2::LEFT_TOP,
            &shown,
            inter(13.0, 500),
            theme::MUTED,
        );

        // ---- layout ---------------------------------------------------------
        let keys_h = if self.desktop {
            110.0
        } else if wide {
            92.0
        } else {
            120.0
        };
        let keys = Rect::from_min_max(pos2(rect.left(), rect.bottom() - keys_h), rect.max);
        let (chips, graph, body);
        if wide {
            chips = Rect::from_min_max(
                pos2(title_x + title_w + 12.0, header.top() + 4.0),
                pos2(presets.left() - 10.0, header.bottom() - 4.0),
            );
            let mid = Rect::from_min_max(
                pos2(rect.left(), header.bottom() + 10.0),
                pos2(rect.right(), keys.top() - 10.0),
            );
            graph = Rect::from_min_max(pos2(mid.right() - mid.width() * 0.28, mid.top()), mid.max);
            body = Rect::from_min_max(mid.min, pos2(graph.left() - 12.0, mid.bottom()));
        } else {
            graph = Rect::from_min_size(
                pos2(rect.left(), header.bottom() + 10.0),
                vec2(rect.width(), 92.0),
            );
            chips = Rect::from_min_size(
                pos2(rect.left(), graph.bottom() + 10.0),
                vec2(rect.width(), 38.0),
            );
            body = Rect::from_min_max(
                pos2(rect.left(), chips.bottom() + 12.0),
                pos2(rect.right(), keys.top() - 10.0),
            );
        }
        if self.desktop {
            // Every section at once: OSC | FM | PITCH, FILTER | AMP | TRANS,
            // FX | envelopes.
            let mid = Rect::from_min_max(
                pos2(rect.left(), header.bottom() + 12.0),
                pos2(rect.right(), keys.top() - 12.0),
            );
            let gap = 12.0;
            let cw = (mid.width() - 3.0 * gap) / 4.0;
            // The first two rows hold two rows of knobs; effects need one.
            let big = ((mid.height() - 2.0 * gap) * 0.37).min(250.0);
            let heights = [big, big, mid.height() - 2.0 * gap - 2.0 * big];
            let cell = |col: usize, row: usize, span: usize| {
                let top = mid.top() + heights[..row].iter().sum::<f32>() + row as f32 * gap;
                Rect::from_min_size(
                    pos2(mid.left() + col as f32 * (cw + gap), top),
                    vec2(cw * span as f32 + gap * (span - 1) as f32, heights[row]),
                )
            };
            let layout = [
                (0, cell(0, 0, 1)),
                (1, cell(1, 0, 1)),
                (2, cell(2, 0, 2)),
                (3, cell(0, 1, 2)),
                (4, cell(2, 1, 1)),
                (5, cell(3, 1, 1)),
                (6, cell(0, 2, 2)),
            ];
            for (section, r) in layout {
                widgets::surface(&p, r, 20.0, theme::SURFACE, theme::LINE);
                self.boing_section(&p, r.shrink(12.0), slot, &v, section);
            }
            self.boing_graph(&p, cell(2, 2, 2), &v);
        } else {
            self.boing_graph(&p, graph, &v);
            self.boing_chips(&p, chips);
            self.boing_section(&p, body, slot, &v, self.boing_section);
        }
        self.keyboard_mode(&p, keys, false, PlayMode::Piano);
    }

    fn boing_chips(&mut self, p: &Painter, rect: Rect) {
        p.rect_filled(rect, rect.height() / 2.0, theme::SURFACE_2);
        let w = (rect.width() - 6.0) / SHORT.len() as f32;
        for (i, label) in SHORT.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + 3.0 + i as f32 * w, rect.top() + 3.0),
                vec2(w, rect.height() - 6.0),
            );
            let tap = self.touches.button(Id::unique(("boing-section", i)), r);
            let on = self.boing_section == i;
            if on {
                p.rect_filled(r, r.height() / 2.0, theme::VIOLET);
            }
            let style = inter(11.0, if on { 700 } else { 600 });
            let text = theme::fit(p, label, style, r.width() - 2.0);
            theme::text(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                &text,
                style,
                if on { theme::ON_VIOLET } else { theme::TEXT },
            );
            if tap.clicked {
                self.boing_section = i;
            }
        }
    }

    /// Pitch (amber line) and amplitude (violet area) over 0.8 s, with the
    /// key released at 0.5 s; both come from the engine's own envelope
    /// functions.
    fn boing_graph(&self, p: &Painter, rect: Rect, v: &boing::Params) {
        widgets::surface(p, rect, 16.0, theme::SURFACE, theme::LINE);
        let clip = p.with_clip_rect(rect.shrink(2.0));
        let p = &clip;
        let inner = rect.shrink2(vec2(12.0, 10.0));
        let total = 0.8;
        let release = 0.5;
        let n = 120;
        let x_of = |t: f32| inner.left() + inner.width() * t / total;
        // Release marker.
        let xr = x_of(release);
        p.line_segment(
            [pos2(xr, inner.top()), pos2(xr, inner.bottom())],
            Stroke::new(1.0, theme::LINE),
        );
        // Amplitude.
        let mut area = vec![pos2(inner.left(), inner.bottom())];
        for k in 0..=n {
            let t = total * k as f32 / n as f32;
            let a = boing::amp_env(v, t, release).clamp(0.0, 1.0);
            area.push(pos2(x_of(t), inner.bottom() - a * inner.height()));
        }
        area.push(pos2(inner.right(), inner.bottom()));
        let line: Vec<Pos2> = area[1..area.len() - 1].to_vec();
        for w in line.windows(2) {
            let quad = vec![
                w[0],
                w[1],
                pos2(w[1].x, inner.bottom()),
                pos2(w[0].x, inner.bottom()),
            ];
            p.add(Shape::convex_polygon(
                quad,
                theme::alpha(theme::VIOLET, 0.28),
                Stroke::NONE,
            ));
        }
        icons::polyline(p, &line, 2.0, theme::VIOLET);
        // Pitch, scaled to the largest offset.
        let pts: Vec<f32> = (0..=n)
            .map(|k| boing::pitch_offset(v, total * k as f32 / n as f32, release))
            .collect();
        let span = pts.iter().fold(1.0f32, |m, x| m.max(x.abs()));
        let mid = if pts.iter().any(|x| *x < -0.01) {
            inner.center().y
        } else {
            inner.bottom()
        };
        let scale = if mid == inner.bottom() {
            inner.height()
        } else {
            inner.height() / 2.0
        };
        let pitch: Vec<Pos2> = pts
            .iter()
            .enumerate()
            .map(|(k, x)| {
                pos2(
                    x_of(total * k as f32 / n as f32),
                    mid - x / span * scale * 0.95,
                )
            })
            .collect();
        icons::polyline(p, &pitch, 2.5, theme::AMBER);
        let peak = pts
            .iter()
            .copied()
            .fold(0.0f32, |m, x| if x.abs() > m.abs() { x } else { m });
        theme::text(
            p,
            pos2(inner.left(), inner.top()),
            Align2::LEFT_TOP,
            &format!("PITCH {peak:+.1} st"),
            inter(10.0, 700).tracked(0.04),
            theme::AMBER,
        );
        theme::text(
            p,
            pos2(inner.right(), inner.top()),
            Align2::RIGHT_TOP,
            "AMP",
            inter(10.0, 700).tracked(0.04),
            theme::VIOLET_LIGHT,
        );
        theme::text(
            p,
            pos2(xr + 4.0, inner.bottom()),
            Align2::LEFT_BOTTOM,
            "key up",
            inter(9.0, 500),
            theme::MUTED,
        );
    }

    fn boing_section(
        &mut self,
        p: &Painter,
        rect: Rect,
        slot: usize,
        v: &boing::Params,
        index: usize,
    ) {
        let section = index as u8;
        theme::text(
            p,
            rect.left_top(),
            Align2::LEFT_TOP,
            SECTIONS[index],
            theme::SECTION,
            theme::MUTED,
        );
        let mut y = rect.top() + 20.0;
        let ids: Vec<usize> = (0..PARAMS.len())
            .filter(|&i| PARAMS[i].section == section)
            .collect();
        // Choices first (segmented), then knobs.
        for &i in ids.iter().filter(|&&i| PARAMS[i].unit == Unit::Choice) {
            let d = &PARAMS[i];
            let label_w = 74.0;
            theme::text(
                p,
                pos2(rect.left(), y + 18.0),
                Align2::LEFT_CENTER,
                d.name,
                inter(12.0, 600),
                theme::TEXT,
            );
            let track =
                Rect::from_min_max(pos2(rect.left() + label_w, y), pos2(rect.right(), y + 36.0));
            p.rect_filled(track, 18.0, theme::SURFACE_2);
            let w = (track.width() - 6.0) / d.choices.len() as f32;
            for (k, c) in d.choices.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(track.left() + 3.0 + k as f32 * w, track.top() + 3.0),
                    vec2(w, 30.0),
                );
                let tap = self.touches.button(Id::unique(("boing-choice", i, k)), r);
                let on = v[i].round() as usize == k;
                if on {
                    p.rect_filled(r, 15.0, theme::VIOLET);
                }
                let style = inter(12.0, if on { 700 } else { 500 });
                theme::text(
                    p,
                    r.center(),
                    Align2::CENTER_CENTER,
                    c,
                    style,
                    if on { theme::ON_VIOLET } else { theme::TEXT },
                );
                if tap.clicked {
                    self.set_boing_param(slot, i, k as f32);
                }
            }
            y += 44.0;
        }
        let knobs: Vec<usize> = ids
            .into_iter()
            .filter(|&i| PARAMS[i].unit != Unit::Choice)
            .collect();
        let cols = ((rect.width() / 76.0).floor() as usize).clamp(3, 8);
        let cell_w = rect.width() / cols as f32;
        let cell_h = 78.0f32.min((rect.bottom() - y) / knobs.len().div_ceil(cols).max(1) as f32);
        for (k, &i) in knobs.iter().enumerate() {
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + (k % cols) as f32 * cell_w,
                    y + (k / cols) as f32 * cell_h,
                ),
                vec2(cell_w, cell_h),
            );
            self.boing_knob(p, cell, slot, i, v[i]);
        }
    }

    fn boing_knob(&mut self, p: &Painter, cell: Rect, slot: usize, i: usize, value: f32) {
        let d = &PARAMS[i];
        let id = Id::unique(("boing-knob", i));
        self.touches.claim(id, cell);
        let mut delta = 0.0;
        let mut tapped = false;
        let mut active = false;
        for t in self.touches.owned(id) {
            if t.is_tap() {
                tapped = true;
            } else if !t.ended {
                delta -= t.delta().y / 200.0;
                active = true;
            }
        }
        delta += self.touches.wheel(cell) * 0.04;
        if delta != 0.0 {
            let n = norm(i, value) + delta;
            self.set_boing_param(slot, i, denorm(i, n));
        }
        if tapped {
            if self.boing_tap.0 == i && self.now - self.boing_tap.1 < DOUBLE_TAP {
                // Double tap: back to the preset's base value.
                self.set_boing_param(slot, i, boing_base(slot)[i]);
                self.boing_tap = (usize::MAX, 0.0);
            } else {
                self.boing_tap = (i, self.now);
            }
        }
        let value = self.boing_params(slot)[i];
        let r = (cell.height() * 0.24).clamp(14.0, 20.0);
        let c = pos2(cell.center().x, cell.top() + r + 4.0);
        let accent = match d.section {
            2 => theme::AMBER,
            6 => theme::VIOLET_LIGHT,
            _ => theme::VIOLET,
        };
        knob(
            p,
            c,
            r,
            norm(i, value),
            d.min < 0.0 && d.max > 0.0,
            accent,
            active,
        );
        let label = theme::fit(p, d.name, inter(11.0, 600), cell.width() - 4.0);
        theme::text(
            p,
            pos2(c.x, c.y + r + 5.0),
            Align2::CENTER_TOP,
            &label,
            inter(11.0, 600),
            theme::TEXT,
        );
        theme::text(
            p,
            pos2(c.x, c.y + r + 19.0),
            Align2::CENTER_TOP,
            &format_value(i, value),
            grotesk(11.0, 500),
            theme::MUTED,
        );
    }

    // ------------------------------------------------------------------
    // Presets sheet

    /// Copy the slot's sound into the first free user slot and select it.
    /// Returns false (with a message) when every user slot is taken.
    pub(crate) fn save_boing_as_new(&mut self, current: usize) -> bool {
        let free = (boing::FACTORY.len()..boing::SLOTS).find(|&s| self.st.boing[s].is_none());
        let Some(slot) = free else {
            self.show_toast("All 4 preset slots are full: delete one first");
            return false;
        };
        let v = self.boing_params(current);
        let mut preset = BoingPreset {
            name: format!("My Boing {}", slot - boing::FACTORY.len() + 1),
            ..BoingPreset::default()
        };
        preset.set_params(slot, &v);
        self.st.boing[slot] = Some(preset);
        self.send_boing_slot(slot);
        self.refresh_boing_catalog();
        self.select_boing_slot(slot);
        true
    }

    pub(crate) fn boing_presets_height(&self) -> f32 {
        let rows = if self.landscape { 2.0 } else { 4.0 };
        20.0 + 28.0 + 14.0 + rows * 44.0 + (rows - 1.0) * 8.0 + 12.0 + 44.0 + 12.0 + 48.0 + 20.0
    }

    pub(crate) fn boing_presets_sheet(
        &mut self,
        ui: &mut egui::Ui,
        p: &Painter,
        inner: Rect,
        top: f32,
    ) -> bool {
        let current = self.boing_slot().unwrap_or(0);
        let cols = if self.landscape { 4 } else { 2 };
        let gap = 8.0;
        let w = (inner.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut close = false;
        for slot in 0..boing::SLOTS {
            let r = Rect::from_min_size(
                pos2(
                    inner.left() + (slot % cols) as f32 * (w + gap),
                    top + (slot / cols) as f32 * (44.0 + gap),
                ),
                vec2(w, 44.0),
            );
            let preset = self.st.boing.get(slot).cloned().flatten();
            let on = slot == current;
            match &preset {
                Some(b) => {
                    let tap = self.touches.button(Id::unique(("boing-slot", slot)), r);
                    let (fill, border, color) = if on {
                        (theme::VIOLET, theme::VIOLET_LIGHT, theme::ON_VIOLET)
                    } else {
                        (
                            widgets::pressed(theme::SURFACE_2, tap.down),
                            theme::LINE,
                            theme::TEXT,
                        )
                    };
                    widgets::surface(p, r, 22.0, fill, border);
                    let text = theme::fit(p, &b.name, inter(13.0, 600), r.width() - 16.0);
                    theme::text(
                        p,
                        r.center(),
                        Align2::CENTER_CENTER,
                        &text,
                        inter(13.0, 600),
                        color,
                    );
                    if tap.clicked && !on {
                        self.select_boing_slot(slot);
                    }
                }
                None => {
                    widgets::dashed_round_rect(p, r, 22.0, Stroke::new(1.0, theme::DASHED_EMPTY));
                    theme::text(
                        p,
                        r.center(),
                        Align2::CENTER_CENTER,
                        "Empty",
                        inter(12.0, 500),
                        theme::MUTED,
                    );
                }
            }
        }
        let rows = boing::SLOTS.div_ceil(cols);
        let mut y = top + rows as f32 * (44.0 + gap) - gap + 12.0;
        // Name field (user presets) or a note (factory presets).
        let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 44.0));
        if current >= boing::FACTORY.len() {
            if let Some(Some(b)) = self.st.boing.get_mut(current) {
                let before = b.name.clone();
                ui.put(
                    field,
                    egui::TextEdit::singleline(&mut b.name)
                        .hint_text("Preset name")
                        .char_limit(40)
                        .font(egui::FontId::new(15.0, egui::FontFamily::Proportional))
                        .margin(vec2(12.0, 10.0)),
                );
                if b.name != before {
                    self.refresh_boing_catalog();
                }
            }
        } else {
            widgets::wrapped(
                p,
                pos2(field.left(), field.top() + 4.0),
                field.width(),
                "Factory preset: your edits are kept. Save as new to keep a copy under your own name.",
                inter(12.0, 400),
                theme::MUTED,
            );
        }
        y += 44.0 + 12.0;
        let bw = (inner.width() - gap) / 2.0;
        let save = Rect::from_min_size(pos2(inner.left(), y), vec2(bw, 48.0));
        let reset = Rect::from_min_size(pos2(inner.left() + bw + gap, y), vec2(bw, 48.0));
        let tap = self.touches.button(Id::unique("boing-save"), save);
        widgets::surface(
            p,
            save,
            24.0,
            widgets::pressed(theme::AMBER, tap.down),
            theme::AMBER_LIGHT,
        );
        theme::text(
            p,
            save.center(),
            Align2::CENTER_CENTER,
            "Save as new",
            inter(14.0, 600),
            theme::ON_AMBER,
        );
        if tap.clicked && self.save_boing_as_new(current) {
            self.show_toast("Saved: rename it here if you like");
        }
        let factory = current < boing::FACTORY.len();
        let tap = self.touches.button(Id::unique("boing-reset"), reset);
        widgets::surface(
            p,
            reset,
            24.0,
            widgets::pressed(theme::SURFACE_2, tap.down),
            theme::LINE,
        );
        theme::text(
            p,
            reset.center(),
            Align2::CENTER_CENTER,
            if factory {
                "Reset to factory"
            } else {
                "Delete preset"
            },
            inter(14.0, 600),
            theme::TEXT,
        );
        if tap.clicked {
            if factory {
                if let Some(Some(b)) = self.st.boing.get_mut(current) {
                    b.values.clear();
                }
                self.send_boing_slot(current);
                self.show_toast("Back to the factory sound");
            } else {
                self.st.boing[current] = None;
                self.send_boing_slot(current);
                self.select_boing_slot(0);
                self.refresh_boing_catalog();
                close = true;
            }
        }
        close
    }
}

/// A small knob: 270° track, value arc (from the centre for bipolar
/// values) and a pointer dot.
fn knob(p: &Painter, c: Pos2, r: f32, n: f32, bipolar: bool, accent: Color32, active: bool) {
    let start = 135.0f32;
    let sweep = 270.0f32;
    let arc = |from: f32, to: f32| icons::arc_points(c, r, from, to);
    p.circle_filled(
        c,
        r - 5.0,
        if active {
            theme::SURFACE_3
        } else {
            theme::SURFACE_2
        },
    );
    icons::polyline(p, &arc(start, start + sweep), 4.0, theme::LINE);
    let at = start + sweep * n;
    let from = if bipolar { start + sweep * 0.5 } else { start };
    if (at - from).abs() > 0.5 {
        icons::polyline(p, &arc(from.min(at), from.max(at)), 4.0, accent);
    }
    let a = at.to_radians();
    p.circle_filled(
        pos2(c.x + (r - 9.0) * a.cos(), c.y + (r - 9.0) * a.sin()),
        2.5,
        theme::TEXT,
    );
}
