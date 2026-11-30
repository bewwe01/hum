//! Desktop: the sidebar, computer keyboard (notes and shortcuts) and MIDI
//! keyboards. The phone layouts are untouched; this only runs when the
//! window is wide enough (`HumApp::desktop`), except key and MIDI input,
//! which work in any layout.

use eframe::egui::{self, pos2, vec2, Align2, Event, Id, Key, Painter, Rect, Stroke};
use hum_engine::engine::Cmd;

use crate::app::{HumApp, Sheet, Tab};
use crate::icons;
use crate::midi::MidiEvent;
use crate::theme::{self, grotesk, inter};
use crate::widgets;
use hum_engine::scale::{MAX_OCTAVE, MIN_OCTAVE};

/// A place the sidebar (or F1–F7) goes to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nav {
    Tab(Tab),
    Roll,
    Synth,
    Fx,
    Settings,
}

const NAV: [(Nav, &str, &str); 7] = [
    (Nav::Tab(Tab::Play), "Play", "F1"),
    (Nav::Tab(Tab::Sounds), "Sounds", "F2"),
    (Nav::Tab(Tab::Loop), "Loop", "F3"),
    (Nav::Tab(Tab::Beats), "Beats", "F4"),
    (Nav::Roll, "Piano roll", "F5"),
    (Nav::Synth, "Synth", "F6"),
    (Nav::Fx, "FX", "F7"),
];

impl HumApp {
    /// The place on screen now.
    pub(crate) fn nav_active(&self) -> Nav {
        if self.settings_open {
            Nav::Settings
        } else if self.fx_open.is_some() {
            Nav::Fx
        } else if self.boing_open {
            Nav::Synth
        } else if self.roll.is_some() && self.assign_layer.is_none() {
            Nav::Roll
        } else {
            Nav::Tab(self.tab)
        }
    }

    /// Go somewhere, closing whatever is open.
    pub(crate) fn nav(&mut self, to: Nav) {
        if self.nav_active() == to {
            return;
        }
        self.sheet = None;
        self.settings_open = false;
        self.fx_open = None;
        self.boing_open = false;
        if to != Nav::Roll && self.roll.is_some() {
            self.assign_layer = None;
            self.close_roll();
        }
        match to {
            Nav::Tab(tab) => {
                self.tab = tab;
                self.assign_layer = None;
            }
            Nav::Settings => self.settings_open = true,
            Nav::Fx => self.fx_open = Some(crate::screens::FxTarget::Mix),
            Nav::Synth => {
                if self.boing_slot().is_none() {
                    // Start from GHANAPIANO.
                    if let Some(i) = self.catalog.index_of(&crate::catalog::boing_key(0)) {
                        self.select_sound(i);
                    }
                }
                self.boing_open = self.boing_slot().is_some();
            }
            Nav::Roll => {
                if self.roll.is_some() {
                    self.assign_layer = None;
                    return;
                }
                // The newest layer, or a new one.
                let newest = self.st.looper.as_ref().and_then(|l| {
                    l.order
                        .iter()
                        .rev()
                        .map(|&s| usize::from(s))
                        .find(|&s| l.layers.get(s).is_some_and(Option::is_some))
                });
                match newest {
                    Some(slot) => self.open_roll(slot),
                    None if self.st.looper.is_some() => self.new_roll_layer(4),
                    None => {
                        self.tab = Tab::Loop;
                        self.sheet = Some(Sheet::NewLayer);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Sidebar

    pub(crate) fn sidebar(&mut self, p: &Painter, rect: Rect) {
        widgets::surface(p, rect, 24.0, theme::SURFACE, theme::LINE);
        let inner = rect.shrink(12.0);
        theme::text(
            p,
            pos2(inner.left() + 8.0, inner.top() + 8.0),
            Align2::LEFT_TOP,
            "Hum",
            grotesk(26.0, 700),
            theme::AMBER,
        );
        theme::text(
            p,
            pos2(inner.right() - 8.0, inner.top() + 20.0),
            Align2::RIGHT_CENTER,
            crate::VERSION,
            inter(11.0, 500),
            theme::MUTED,
        );
        let active = self.nav_active();
        let mut y = inner.top() + 56.0;
        for (i, (to, label, key)) in NAV.iter().enumerate() {
            let r = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 44.0));
            self.nav_item(p, r, ("nav", i), *to, label, key, active == *to);
            y += 48.0;
        }

        // Settings at the bottom, the loop above it.
        let settings = Rect::from_min_size(
            pos2(inner.left(), inner.bottom() - 44.0),
            vec2(inner.width(), 44.0),
        );
        self.nav_item(
            p,
            settings,
            ("nav", 99),
            Nav::Settings,
            "Settings",
            "",
            active == Nav::Settings,
        );
        let card = Rect::from_min_max(
            pos2(inner.left(), settings.top() - 12.0 - 132.0),
            pos2(inner.right(), settings.top() - 12.0),
        );
        if card.top() > y + 8.0 {
            self.sidebar_loop(p, card);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_item(
        &mut self,
        p: &Painter,
        r: Rect,
        id: (&'static str, usize),
        to: Nav,
        label: &str,
        key: &str,
        on: bool,
    ) {
        let tap = self.touches.button(Id::unique(id), r);
        if on {
            p.rect_filled(r, 14.0, theme::SURFACE_3);
        } else if tap.down {
            p.rect_filled(r, 14.0, theme::SURFACE_2);
        }
        let color = if on { theme::AMBER } else { theme::TEXT };
        let ic = pos2(r.left() + 24.0, r.center().y);
        let icon_color = if on { theme::AMBER } else { theme::MUTED };
        match to {
            Nav::Tab(Tab::Play) => icons::keys(p, ic, 20.0, icon_color),
            Nav::Tab(Tab::Sounds) => icons::bars(p, ic, 20.0, icon_color),
            Nav::Tab(Tab::Loop) => icons::loop_arrows(p, ic, 20.0, icon_color),
            Nav::Tab(Tab::Beats) => icons::grid(p, ic, 20.0, icon_color),
            Nav::Roll => icons::roll(p, ic, 20.0, icon_color),
            Nav::Synth => icons::wave(
                p,
                Rect::from_center_size(ic, vec2(20.0, 12.0)),
                hum_engine::Wave::Saw,
                icon_color,
            ),
            Nav::Fx => {
                for k in 0..3 {
                    let a = 0.35 + 0.3 * k as f32;
                    p.circle_stroke(
                        ic,
                        3.0 + 3.0 * k as f32,
                        Stroke::new(1.6, theme::alpha(icon_color, a)),
                    );
                }
            }
            Nav::Settings => icons::sliders(p, ic, 20.0, icon_color),
        }
        theme::text(
            p,
            pos2(r.left() + 46.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            inter(14.0, if on { 600 } else { 500 }),
            color,
        );
        if !key.is_empty() {
            theme::text(
                p,
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                key,
                inter(11.0, 500),
                theme::alpha(theme::MUTED, 0.8),
            );
        }
        if tap.clicked {
            self.nav(to);
        }
    }

    /// The loop at a glance: the Loop button, play/pause and a summary.
    fn sidebar_loop(&mut self, p: &Painter, card: Rect) {
        widgets::surface(p, card, 20.0, theme::SURFACE_2, theme::LINE);
        theme::text(
            p,
            card.left_top() + vec2(14.0, 12.0),
            Align2::LEFT_TOP,
            "LOOP",
            theme::SECTION,
            theme::MUTED,
        );
        theme::text(
            p,
            pos2(card.right() - 14.0, card.top() + 12.0),
            Align2::RIGHT_TOP,
            "Space",
            inter(11.0, 500),
            theme::alpha(theme::MUTED, 0.8),
        );
        let cy = card.top() + 38.0 + 32.0;
        let loop_c = pos2(card.left() + 14.0 + 30.0, cy);
        self.loop_button(p, loop_c, 30.0, "side-loop");

        let count = self.st.looper.as_ref().map_or(0, |l| l.count());
        let playing = self.status.loop_on && self.status.running && count > 0;
        let play_c = pos2(card.right() - 14.0 - 22.0, cy);
        let tap = self.touches.button(
            Id::unique("side-loop-toggle"),
            Rect::from_center_size(play_c, vec2(44.0, 44.0)),
        );
        widgets::circle(
            p,
            play_c,
            22.0,
            widgets::pressed(theme::SURFACE, tap.down),
            if playing { theme::VIOLET } else { theme::LINE },
        );
        if playing {
            icons::pause(p, play_c, 22.0, theme::TEXT);
        } else {
            let color = if count > 0 {
                theme::TEXT
            } else {
                theme::alpha(theme::MUTED, 0.45)
            };
            icons::play(p, play_c + vec2(1.0, 0.0), 22.0, color);
        }
        if tap.clicked && count > 0 {
            self.send(Cmd::LoopPlay(!playing));
        }
        let (line1, line2) = match &self.st.looper {
            None => ("No loop".to_owned(), "Play, then Loop".to_owned()),
            Some(l) => {
                let bars = l.steps / 16;
                (
                    format!("{count} layer{}", if count == 1 { "" } else { "s" }),
                    format!("{bars} bar{}", if bars == 1 { "" } else { "s" }),
                )
            }
        };
        let x = loop_c.x + 30.0 + 10.0;
        let w = play_c.x - 22.0 - 8.0 - x;
        theme::text(
            p,
            pos2(x, cy - 1.0),
            Align2::LEFT_BOTTOM,
            &theme::fit(p, &line1, inter(13.0, 600), w),
            inter(13.0, 600),
            theme::TEXT,
        );
        theme::text(
            p,
            pos2(x, cy + 2.0),
            Align2::LEFT_TOP,
            &theme::fit(p, &line2, inter(12.0, 400), w),
            inter(12.0, 400),
            theme::MUTED,
        );
        if playing {
            if let Some(l) = &self.st.looper {
                let f = (self.status.pos / f32::from(l.steps)).clamp(0.0, 1.0);
                let y = card.bottom() - 12.0;
                let (x0, x1) = (card.left() + 14.0, card.right() - 14.0);
                p.line_segment(
                    [pos2(x0, y), pos2(x1, y)],
                    Stroke::new(2.0, theme::LINE_FAINT),
                );
                p.line_segment(
                    [pos2(x0, y), pos2(x0 + (x1 - x0) * f, y)],
                    Stroke::new(2.0, theme::AMBER),
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Computer keyboard

    /// Notes, shortcuts and held effects from the computer keyboard.
    pub(crate) fn key_input(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        let typing = ctx.egui_wants_keyboard_input();
        for event in events {
            match event {
                Event::WindowFocused(false) => {
                    // Key releases can get lost while another window has focus.
                    self.release_computer_keys();
                    self.key_fx(false, false);
                    self.key_fx(true, false);
                }
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } => {
                    // Notes follow the key's position (so AZERTY and QWERTZ
                    // keyboards play the same layout); shortcuts follow its
                    // letter.
                    let place = physical_key.unwrap_or(key);
                    if !pressed {
                        self.computer_key(place, false);
                        match place {
                            Key::Num1 => self.key_fx(false, false),
                            Key::Num4 => self.key_fx(true, false),
                            _ => {}
                        }
                        continue;
                    }
                    if typing || repeat {
                        continue;
                    }
                    if modifiers.command {
                        self.shortcut(key, modifiers.shift);
                        continue;
                    }
                    if modifiers.alt || self.sheet.is_some() {
                        continue;
                    }
                    match key {
                        Key::F1 => self.nav(Nav::Tab(Tab::Play)),
                        Key::F2 => self.nav(Nav::Tab(Tab::Sounds)),
                        Key::F3 => self.nav(Nav::Tab(Tab::Loop)),
                        Key::F4 => self.nav(Nav::Tab(Tab::Beats)),
                        Key::F5 => self.nav(Nav::Roll),
                        Key::F6 => self.nav(Nav::Synth),
                        Key::F7 => self.nav(Nav::Fx),
                        Key::Space => self.capture(),
                        Key::PageUp => self.step_octave(1),
                        Key::PageDown => self.step_octave(-1),
                        _ => match place {
                            Key::Num1 => self.key_fx(false, true),
                            Key::Num4 => self.key_fx(true, true),
                            _ => {
                                self.computer_key(place, true);
                            }
                        },
                    }
                }
                _ => {}
            }
        }
    }

    fn shortcut(&mut self, key: Key, shift: bool) {
        match key {
            Key::Z if !shift => self.undo_any(false),
            Key::Y | Key::Z => self.undo_any(true),
            Key::F => {
                self.nav(Nav::Tab(Tab::Sounds));
                self.focus_search = true;
            }
            Key::S => match self.boing_slot() {
                Some(slot) => {
                    if self.save_boing_as_new(slot) {
                        self.show_toast("Synth preset saved");
                    }
                }
                None => self.show_toast("Pick a Boing sound to save a synth preset"),
            },
            _ => {}
        }
    }

    /// Ctrl+Z / Ctrl+Y: the piano roll's history when it is open, the
    /// loop's layers otherwise.
    fn undo_any(&mut self, redo: bool) {
        if self.roll.is_some() && self.assign_layer.is_none() {
            if !self.roll_history(redo) {
                self.show_toast(if redo {
                    "Nothing to redo"
                } else {
                    "Nothing to undo"
                });
            }
        } else if redo {
            if self.redo.is_empty() {
                self.show_toast("Nothing to redo");
            } else {
                self.redo();
                self.show_toast("Layer back");
            }
        } else if self.can_undo() {
            self.undo();
            self.show_toast("Layer undone");
        } else {
            self.show_toast("Nothing to undo");
        }
    }

    fn step_octave(&mut self, delta: i8) {
        let next = self.st.octave + delta;
        if (MIN_OCTAVE..=MAX_OCTAVE).contains(&next) {
            self.st.octave = next;
            self.set_keymap_changed();
            self.show_toast(&format!("Octave {next}"));
        }
    }

    // ------------------------------------------------------------------
    // MIDI

    /// Play what the MIDI keyboard sent since the last frame.
    pub(crate) fn pump_midi(&mut self) {
        while let Some(event) = self.midi.poll() {
            match event {
                MidiEvent::On { note, velocity } => {
                    let n = usize::from(note);
                    if self.midi_down[n] {
                        self.send(Cmd::NoteOff { note });
                    }
                    self.midi_down[n] = true;
                    self.send(Cmd::NoteOn { note, velocity });
                }
                MidiEvent::Off { note } => {
                    let n = usize::from(note);
                    if self.midi_down[n] {
                        self.midi_down[n] = false;
                        self.send(Cmd::NoteOff { note });
                    }
                }
                MidiEvent::AllOff => {
                    for note in 0..128u8 {
                        if std::mem::take(&mut self.midi_down[usize::from(note)]) {
                            self.send(Cmd::NoteOff { note });
                        }
                    }
                }
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
impl HumApp {
    /// Keep the window's size for the next start.
    pub(crate) fn remember_window(&mut self, ctx: &egui::Context) {
        if self.shots.is_some() {
            return;
        }
        let size = ctx.input(|i| {
            let v = i.viewport();
            if v.maximized == Some(true) || v.fullscreen == Some(true) {
                None
            } else {
                v.inner_rect.map(|r| r.size())
            }
        });
        if let Some(size) = size {
            let size = [size.x.round(), size.y.round()];
            if self.st.window != Some(size) {
                self.st.window = Some(size);
            }
        }
    }
}
