//! The playing surface: four modes sharing one multi-touch engine.
//!
//! * Scale: seven keys (fourteen on wide screens) locked to the scale (they go through the engine's
//!   key map, so arpeggiator sounds arpeggiate).
//! * Piano: as many keys as fit (an octave and one note on a phone held
//!   upright, two octaves or more in landscape), with black keys.
//! * Chords: one triad per scale degree.
//! * Drums: eight pads on the General MIDI drum notes.
//!
//! Every finger plays the zone under it and sliding plays each new zone.
//! The notes a zone started are remembered, so changing mode, octave or
//! key while fingers are down never leaves a note hanging.

use eframe::egui::{pos2, vec2, Align2, Id, Key, Painter, Rect};
use hum_engine::engine::Cmd;
use hum_engine::scale::{KeyMap, Scale};
use serde::{Deserialize, Serialize};

use crate::app::HumApp;
use crate::theme::{self, grotesk, inter};
use crate::widgets;

pub const MAX_ZONES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PlayMode {
    #[default]
    Scale,
    Piano,
    Chords,
    Drums,
}

impl PlayMode {
    pub const ALL: [PlayMode; 4] = [
        PlayMode::Scale,
        PlayMode::Piano,
        PlayMode::Chords,
        PlayMode::Drums,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PlayMode::Scale => "Scale",
            PlayMode::Piano => "Piano",
            PlayMode::Chords => "Chords",
            PlayMode::Drums => "Drums",
        }
    }
}

/// What a pressed zone is playing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    /// Scale mode: the on-screen key sent through the engine's key map.
    key: Option<u8>,
    notes: [u8; 3],
    count: usize,
}

#[derive(Clone, Copy, Debug)]
enum Label {
    Note(u8),
    Chord(u8, &'static str),
    Text(&'static str),
}

#[derive(Clone, Copy, Debug)]
struct Zone {
    rect: Rect,
    held: Held,
    label: Label,
    black: bool,
    root: bool,
    in_scale: bool,
}

/// General MIDI drum notes for the eight pads.
const DRUM_PADS: [(u8, &str); 8] = [
    (36, "Kick"),
    (38, "Snare"),
    (39, "Clap"),
    (37, "Rim"),
    (42, "Hat"),
    (46, "Open hat"),
    (47, "Tom"),
    (49, "Crash"),
];

/// The seven-note scale chords are built from (pentatonic and blues
/// scales borrow the chords of their parent scale).
fn chord_scale(s: Scale) -> Scale {
    match s {
        Scale::MinorPentatonic | Scale::Blues => Scale::NaturalMinor,
        Scale::MajorPentatonic => Scale::Major,
        other => other,
    }
}

fn chord_suffix(third: u8, fifth: u8) -> &'static str {
    match (third, fifth) {
        (4, 7) => "",
        (3, 7) => "m",
        (3, 6) => "°",
        (4, 8) => "+",
        _ => "",
    }
}

fn zones(mode: PlayMode, map: KeyMap, rect: Rect) -> Vec<Zone> {
    let scale_notes = |note: u8| {
        let rel = (note + 120 - map.root) % 12;
        (map.scale.intervals().contains(&rel), rel == 0)
    };
    let mut out = Vec::with_capacity(MAX_ZONES);
    match mode {
        PlayMode::Scale | PlayMode::Chords => {
            let gap = 6.0;
            let n: u8 = if mode == PlayMode::Scale && rect.width() >= 600.0 {
                14
            } else {
                7
            };
            let w = (rect.width() - gap * f32::from(n - 1)) / f32::from(n);
            let chord_map = KeyMap {
                scale: chord_scale(map.scale),
                locked: true,
                ..map
            };
            for k in 0..n {
                let r = Rect::from_min_size(
                    pos2(rect.left() + f32::from(k) * (w + gap), rect.top()),
                    vec2(w, rect.height()),
                );
                if mode == PlayMode::Scale {
                    let note = map.note(i32::from(k));
                    out.push(Zone {
                        rect: r,
                        held: Held {
                            key: Some(k),
                            notes: [note, 0, 0],
                            count: 1,
                        },
                        label: Label::Note(note),
                        black: false,
                        root: map.is_root(i32::from(k)),
                        in_scale: true,
                    });
                } else {
                    let d = i32::from(k);
                    let n = [
                        chord_map.note(d),
                        chord_map.note(d + 2),
                        chord_map.note(d + 4),
                    ];
                    out.push(Zone {
                        rect: r,
                        held: Held {
                            key: None,
                            notes: n,
                            count: 3,
                        },
                        label: Label::Chord(n[0], chord_suffix(n[1] - n[0], n[2] - n[0])),
                        black: false,
                        root: n[0] % 12 == map.root % 12,
                        in_scale: true,
                    });
                }
            }
        }
        PlayMode::Piano => {
            const STEPS: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
            // White keys at least ~44 points wide: 8 on a phone held upright,
            // 15 or more (two octaves) in landscape.
            let whites = ((rect.width() / 44.0) as usize).clamp(8, 36);
            let lower = if whites >= 15 { 1 } else { 0 };
            let octave = (map.octave.clamp(1, 6) - lower).max(0) as u8;
            let base = 12 * (octave + 1);
            let white_note = |i: usize| (base + 12 * (i / 7) as u8 + STEPS[i % 7]).min(127);
            let gap = 3.0;
            let w = (rect.width() - gap * (whites as f32 - 1.0)) / whites as f32;
            // Black keys first: they sit on top and win the hit test.
            for after in 0..whites - 1 {
                if !matches!(after % 7, 0 | 1 | 3 | 4 | 5) {
                    continue;
                }
                let note = white_note(after) + 1;
                let x = rect.left() + (after as f32 + 1.0) * (w + gap) - gap / 2.0;
                let (in_scale, root) = scale_notes(note);
                out.push(Zone {
                    rect: Rect::from_center_size(
                        pos2(x, rect.top() + rect.height() * 0.3),
                        vec2(w * 0.62, rect.height() * 0.6),
                    ),
                    held: Held {
                        key: None,
                        notes: [note, 0, 0],
                        count: 1,
                    },
                    label: Label::Note(note),
                    black: true,
                    root,
                    in_scale,
                });
            }
            for i in 0..whites {
                let note = white_note(i);
                let (in_scale, root) = scale_notes(note);
                out.push(Zone {
                    rect: Rect::from_min_size(
                        pos2(rect.left() + i as f32 * (w + gap), rect.top()),
                        vec2(w, rect.height()),
                    ),
                    held: Held {
                        key: None,
                        notes: [note, 0, 0],
                        count: 1,
                    },
                    label: Label::Note(note),
                    black: false,
                    root,
                    in_scale,
                });
            }
        }
        PlayMode::Drums => {
            let gap = 8.0;
            let w = (rect.width() - gap * 3.0) / 4.0;
            let h = (rect.height() - gap) / 2.0;
            for (i, (note, name)) in DRUM_PADS.iter().enumerate() {
                out.push(Zone {
                    rect: Rect::from_min_size(
                        pos2(
                            rect.left() + (i % 4) as f32 * (w + gap),
                            rect.top() + (i / 4) as f32 * (h + gap),
                        ),
                        vec2(w, h),
                    ),
                    held: Held {
                        key: None,
                        notes: [*note, 0, 0],
                        count: 1,
                    },
                    label: Label::Text(name),
                    black: false,
                    root: false,
                    in_scale: true,
                });
            }
        }
    }
    out
}

/// Computer keys as semitones above the current octave's C: the bottom
/// letter row plays one octave (Z = C, S = C#, X = D ... M = B), the top
/// row the next (Q = C, 2 = C#, W = D ... I = C).
pub const KEY_SLOTS: [(Key, &str); 25] = [
    (Key::Z, "Z"),
    (Key::S, "S"),
    (Key::X, "X"),
    (Key::D, "D"),
    (Key::C, "C"),
    (Key::V, "V"),
    (Key::G, "G"),
    (Key::B, "B"),
    (Key::H, "H"),
    (Key::N, "N"),
    (Key::J, "J"),
    (Key::M, "M"),
    (Key::Q, "Q"),
    (Key::Num2, "2"),
    (Key::W, "W"),
    (Key::Num3, "3"),
    (Key::E, "E"),
    (Key::R, "R"),
    (Key::Num5, "5"),
    (Key::T, "T"),
    (Key::Num6, "6"),
    (Key::Y, "Y"),
    (Key::Num7, "7"),
    (Key::U, "U"),
    (Key::I, "I"),
];

/// The semitone slot a computer key plays, if any.
pub fn key_slot(key: Key) -> Option<u8> {
    KEY_SLOTS
        .iter()
        .position(|(k, _)| *k == key)
        .map(|i| i as u8)
}

/// What a computer key plays in a mode. Scale, Chords and Drums use the
/// letter keys only (Z X C V B N M, then Q W E R T Y U), one key or pad
/// each, like the on-screen keys.
pub(crate) fn computer_held(mode: PlayMode, map: KeyMap, slot: u8) -> Option<Held> {
    const WHITE: [u8; 15] = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17, 19, 21, 23, 24];
    let one = |note: u8| Held {
        key: None,
        notes: [note, 0, 0],
        count: 1,
    };
    if mode == PlayMode::Piano {
        let base = 12 * (map.octave.clamp(1, 6) as u8 + 1);
        return Some(one((base + slot).min(127)));
    }
    let degree = WHITE.iter().position(|&w| w == slot)? as u8;
    match mode {
        PlayMode::Scale if degree < 14 => Some(Held {
            key: Some(degree),
            notes: [map.note(i32::from(degree)), 0, 0],
            count: 1,
        }),
        PlayMode::Chords if degree < 14 => {
            let chord_map = KeyMap {
                scale: chord_scale(map.scale),
                locked: true,
                ..map
            };
            let d = i32::from(degree);
            Some(Held {
                key: None,
                notes: [
                    chord_map.note(d),
                    chord_map.note(d + 2),
                    chord_map.note(d + 4),
                ],
                count: 3,
            })
        }
        PlayMode::Drums => DRUM_PADS.get(usize::from(degree)).map(|(n, _)| one(*n)),
        _ => None,
    }
}

impl Held {
    fn same(&self, other: &Held) -> bool {
        self.key == other.key && self.count == other.count && self.notes == other.notes
    }
}

impl HumApp {
    /// Draw the playing surface for the current mode and play it.
    pub(crate) fn keyboard(&mut self, p: &Painter, rect: Rect, root_dots: bool) {
        self.keyboard_mode(p, rect, root_dots, self.st.play_mode);
    }

    /// The playing surface in a given mode (the synth editor always shows
    /// piano keys).
    pub(crate) fn keyboard_mode(
        &mut self,
        p: &Painter,
        rect: Rect,
        root_dots: bool,
        mode: PlayMode,
    ) {
        self.keyboard_seen = true;
        let zones = zones(mode, self.st.keymap(), rect);
        let id = Id::unique("keyboard");
        self.touches.claim(id, rect);

        let touches: Vec<(u64, eframe::egui::Pos2, bool)> = self
            .touches
            .owned(id)
            .map(|t| (t.id, t.pos, t.ended))
            .collect();
        for (touch, pos, ended) in touches {
            let current = self.zone_of_touch.iter().position(|(t, _)| *t == touch);
            if ended {
                if let Some(i) = current {
                    let (_, zone) = self.zone_of_touch.swap_remove(i);
                    self.zone_release(zone);
                }
                continue;
            }
            let Some(z) = zones.iter().position(|z| z.rect.contains(pos)) else {
                continue;
            };
            // Loudness follows where the key is touched: soft at the top.
            let r = zones[z].rect;
            let velocity = if mode == PlayMode::Drums {
                110
            } else {
                (55.0 + 72.0 * ((pos.y - r.top()) / r.height()).clamp(0.0, 1.0)) as u8
            };
            match current {
                Some(i) if self.zone_of_touch[i].1 == z => {}
                Some(i) => {
                    let old = self.zone_of_touch[i].1;
                    self.zone_of_touch[i].1 = z;
                    self.zone_press(z, zones[z].held, velocity);
                    self.zone_release(old);
                }
                None => {
                    self.zone_of_touch.push((touch, z));
                    self.zone_press(z, zones[z].held, velocity);
                }
            }
        }

        // White keys and pads first, black keys on top.
        let mut order: Vec<usize> = (0..zones.len()).filter(|&i| !zones[i].black).collect();
        order.extend((0..zones.len()).filter(|&i| zones[i].black));
        let labels = self.desktop;
        for i in order {
            let z = zones[i];
            let down = self.zone_down[i] > 0
                || self.key_held.iter().any(|(_, h)| h.same(&z.held))
                || (z.held.count == 1 && self.midi_down[usize::from(z.held.notes[0] & 127)]);
            let r = z.rect;
            let radius = if z.black { 10.0 } else { 16.0 };
            if down {
                widgets::glow(p, r, radius, theme::alpha(theme::VIOLET, 0.55), 26.0);
                widgets::surface(p, r, radius, theme::VIOLET, theme::VIOLET_LIGHT);
            } else if z.black {
                widgets::surface(p, r, radius, theme::BG, theme::LINE);
            } else {
                widgets::surface(p, r, radius, theme::SURFACE_2, theme::LINE);
            }
            let text_color = if down { theme::ON_VIOLET } else { theme::TEXT };
            match z.label {
                Label::Note(note) if self.st.show_note_names && r.height() > 44.0 && !z.black => {
                    let style = grotesk(
                        if mode == PlayMode::Piano { 13.0 } else { 15.0 },
                        if down { 700 } else { 600 },
                    );
                    widgets::note_label(
                        p,
                        pos2(r.center().x, r.bottom() - 12.0),
                        Align2::CENTER_BOTTOM,
                        note,
                        style,
                        text_color,
                    );
                }
                Label::Chord(note, suffix) if r.height() > 44.0 => {
                    let style = grotesk(15.0, if down { 700 } else { 600 });
                    let at = pos2(r.center().x, r.bottom() - 12.0);
                    let w = widgets::note_label_width(p, note, style);
                    let sw = theme::galley(p, suffix, style, text_color).size().x;
                    let left = at.x - (w + sw) / 2.0;
                    widgets::note_label(
                        p,
                        pos2(left, at.y),
                        Align2::LEFT_BOTTOM,
                        note,
                        style,
                        text_color,
                    );
                    theme::text(
                        p,
                        pos2(left + w, at.y),
                        Align2::LEFT_BOTTOM,
                        suffix,
                        style,
                        text_color,
                    );
                }
                Label::Text(name) => {
                    theme::text(
                        p,
                        pos2(r.left() + 12.0, r.bottom() - 10.0),
                        Align2::LEFT_BOTTOM,
                        name,
                        inter(13.0, 600),
                        text_color,
                    );
                }
                _ => {}
            }
            if labels {
                let letter = KEY_SLOTS.iter().enumerate().find_map(|(slot, (_, l))| {
                    computer_held(mode, self.st.keymap(), slot as u8)
                        .filter(|h| h.same(&z.held))
                        .map(|_| *l)
                });
                if let Some(letter) = letter {
                    let color = if down {
                        theme::ON_VIOLET
                    } else {
                        theme::alpha(theme::MUTED, 0.8)
                    };
                    let (at, align) = if mode == PlayMode::Piano && z.black {
                        (pos2(r.center().x, r.top() + 8.0), Align2::CENTER_TOP)
                    } else if mode == PlayMode::Piano {
                        // White keys: just above the note name.
                        (pos2(r.center().x, r.bottom() - 32.0), Align2::CENTER_BOTTOM)
                    } else {
                        (r.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP)
                    };
                    theme::text(p, at, align, letter, inter(11.0, 600), color);
                }
            }
            if root_dots || mode == PlayMode::Piano {
                let dot = pos2(
                    r.center().x,
                    if z.black {
                        r.bottom() - 10.0
                    } else {
                        r.top() + 14.0
                    },
                );
                if z.root && mode != PlayMode::Drums {
                    p.circle_filled(dot, 4.0, if down { theme::ON_VIOLET } else { theme::AMBER });
                } else if mode == PlayMode::Piano && z.in_scale && self.st.locked {
                    p.circle_filled(
                        dot,
                        3.0,
                        if down {
                            theme::ON_VIOLET
                        } else {
                            theme::alpha(theme::VIOLET, 0.8)
                        },
                    );
                }
            }
        }
    }

    fn zone_press(&mut self, zone: usize, held: Held, velocity: u8) {
        if zone >= MAX_ZONES {
            return;
        }
        self.zone_down[zone] += 1;
        if self.zone_down[zone] > 1 {
            return;
        }
        self.zone_held[zone] = held;
        self.held_on(&held, velocity);
        self.haptic();
    }

    fn zone_release(&mut self, zone: usize) {
        if zone >= MAX_ZONES || self.zone_down[zone] == 0 {
            return;
        }
        self.zone_down[zone] -= 1;
        if self.zone_down[zone] == 0 {
            let held = self.zone_held[zone];
            self.held_off(&held);
        }
    }

    /// Lift every finger (mode, octave or key changes; leaving the screen).
    pub(crate) fn release_all_keys(&mut self) {
        self.zone_of_touch.clear();
        for zone in 0..MAX_ZONES {
            if self.zone_down[zone] > 0 {
                self.zone_down[zone] = 1;
                self.zone_release(zone);
            }
        }
    }

    /// The mode computer keys play in (the synth editor shows piano keys).
    pub(crate) fn key_mode(&self) -> PlayMode {
        if self.boing_open {
            PlayMode::Piano
        } else {
            self.st.play_mode
        }
    }

    /// A computer key went down or up. Returns false if it plays nothing.
    pub(crate) fn computer_key(&mut self, key: Key, pressed: bool) -> bool {
        let Some(slot) = key_slot(key) else {
            return false;
        };
        let held_at = self.key_held.iter().position(|(k, _)| *k == key);
        if pressed {
            if held_at.is_none() {
                if let Some(held) = computer_held(self.key_mode(), self.st.keymap(), slot) {
                    self.held_on(&held, 100);
                    self.key_held.push((key, held));
                }
            }
        } else if let Some(i) = held_at {
            let (_, held) = self.key_held.swap_remove(i);
            self.held_off(&held);
        }
        true
    }

    /// Let go of every computer key.
    pub(crate) fn release_computer_keys(&mut self) {
        for (_, held) in std::mem::take(&mut self.key_held) {
            self.held_off(&held);
        }
    }

    fn held_on(&self, held: &Held, velocity: u8) {
        match held.key {
            Some(key) => self.send(Cmd::KeyDown { key, velocity }),
            None => {
                for &note in &held.notes[..held.count] {
                    self.send(Cmd::NoteOn { note, velocity });
                }
            }
        }
    }

    fn held_off(&self, held: &Held) {
        match held.key {
            Some(key) => self.send(Cmd::KeyUp { key }),
            None => {
                for &note in &held.notes[..held.count] {
                    self.send(Cmd::NoteOff { note });
                }
            }
        }
    }

    pub(crate) fn set_play_mode(&mut self, mode: PlayMode) {
        if self.st.play_mode != mode {
            self.release_all_keys();
            self.release_computer_keys();
            self.st.play_mode = mode;
        }
    }

    /// The mode switch above the keyboard.
    pub(crate) fn mode_switch(&mut self, p: &Painter, rect: Rect) {
        p.rect_filled(rect, rect.height() / 2.0, theme::SURFACE_2);
        let w = (rect.width() - 6.0) / 4.0;
        for (i, mode) in PlayMode::ALL.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + 3.0 + i as f32 * w, rect.top() + 3.0),
                vec2(w, rect.height() - 6.0),
            );
            let tap = self.touches.button(Id::unique(("play-mode", i)), r);
            let active = self.st.play_mode == *mode;
            if active {
                p.rect_filled(r, r.height() / 2.0, theme::VIOLET);
            }
            let (style, color) = if active {
                (inter(13.0, 600), theme::ON_VIOLET)
            } else {
                (inter(13.0, 500), theme::TEXT)
            };
            theme::text(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                mode.label(),
                style,
                color,
            );
            if tap.clicked {
                self.set_play_mode(*mode);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(octave: i8) -> KeyMap {
        KeyMap {
            root: 0,
            scale: Scale::Major,
            locked: true,
            octave,
        }
    }

    #[test]
    fn key_rows_are_chromatic() {
        assert_eq!(key_slot(Key::Z), Some(0));
        assert_eq!(key_slot(Key::S), Some(1));
        assert_eq!(key_slot(Key::M), Some(11));
        assert_eq!(key_slot(Key::Q), Some(12));
        assert_eq!(key_slot(Key::Num2), Some(13));
        assert_eq!(key_slot(Key::I), Some(24));
        // Shortcut keys never play notes.
        for k in [Key::Num1, Key::Num4, Key::Space, Key::F, Key::A] {
            assert_eq!(key_slot(k), None, "{k:?}");
        }
    }

    #[test]
    fn piano_follows_octave() {
        let z = computer_held(PlayMode::Piano, map(4), 0).unwrap();
        assert_eq!(z.notes[0], 60);
        let i = computer_held(PlayMode::Piano, map(4), 24).unwrap();
        assert_eq!(i.notes[0], 84);
        let s = computer_held(PlayMode::Piano, map(3), 1).unwrap();
        assert_eq!(s.notes[0], 49);
    }

    #[test]
    fn scale_chords_drums_use_letter_keys() {
        let m = map(4);
        // X is the second scale key; S (a sharp) plays nothing here.
        assert_eq!(computer_held(PlayMode::Scale, m, 2).unwrap().key, Some(1));
        assert!(computer_held(PlayMode::Scale, m, 1).is_none());
        // Q is scale key 8 (the next octave).
        assert_eq!(computer_held(PlayMode::Scale, m, 12).unwrap().key, Some(7));
        let c = computer_held(PlayMode::Chords, m, 0).unwrap();
        assert_eq!(c.count, 3);
        assert_eq!(c.notes[1] - c.notes[0], 4);
        assert_eq!(computer_held(PlayMode::Drums, m, 0).unwrap().notes[0], 36);
        assert!(computer_held(PlayMode::Drums, m, 14).is_none());
    }
}
