//! Everything the app remembers between launches, stored as JSON in the
//! app's private files directory.

use std::path::{Path, PathBuf};

use hum_engine::engine::{
    ATTACK_DEFAULT, LAYERS, PAD_X_DEFAULT, PAD_Y_DEFAULT, RELEASE_DEFAULT, VOLUME_DEFAULT,
};
use hum_engine::fxchain;
use hum_engine::presets::{self, PRESETS};
use hum_engine::scale::{KeyMap, Scale, DEFAULT_OCTAVE, MAX_OCTAVE, MIN_OCTAVE};
use hum_engine::transport::{DEFAULT_BPM, DEFAULT_PATTERNS, MAX_BPM, MIN_BPM};
use serde::{Deserialize, Serialize};

use crate::audio::BufferMode;

const FILE_NAME: &str = "hum-state.json";

/// One looped note. Positions are in sixteenth steps within the loop; `off`
/// can be smaller than `on` when the note crosses the loop point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoopNote {
    pub note: u8,
    pub velocity: u8,
    pub on: f32,
    pub off: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoopLayer {
    /// Sound name (stable across versions).
    pub sound: String,
    pub muted: bool,
    pub volume: f32,
    /// Snap notes to the nearest sixteenth when playing back.
    pub tidy: bool,
    /// -1 (left) .. 1 (right).
    pub pan: f32,
    /// Reverb send, 0..1.
    pub reverb: f32,
    pub notes: Vec<LoopNote>,
    /// This layer's own FX.
    pub fx: FxSettings,
}

impl Default for LoopLayer {
    fn default() -> Self {
        Self {
            sound: String::new(),
            muted: false,
            volume: 1.0,
            tidy: false,
            pan: 0.0,
            reverb: 0.3,
            notes: Vec::new(),
            fx: FxSettings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looper {
    /// Loop length in sixteenth steps (16, 32, 64 or 128).
    pub steps: u16,
    /// One slot per engine layer.
    pub layers: Vec<Option<LoopLayer>>,
    /// Slots in the order they were captured (for undo).
    pub order: Vec<u8>,
}

impl Default for Looper {
    fn default() -> Self {
        Self {
            steps: 64,
            layers: vec![None; LAYERS],
            order: Vec::new(),
        }
    }
}

impl Looper {
    pub fn new(steps: u16) -> Self {
        Self {
            steps,
            ..Self::default()
        }
    }

    pub fn count(&self) -> usize {
        self.layers.iter().flatten().count()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    /// Sound name (names are stable; indices might not be).
    pub sound: String,
    /// Root note, 0 = C .. 11 = B.
    pub key: u8,
    pub scale: String,
    pub locked: bool,
    pub octave: i8,
    pub attack: f32,
    pub release: f32,
    pub reverb: f32,
    pub volume: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub bpm: f32,
    pub metronome: bool,
    /// Beat patterns (Kick, Snare, Hat, Clap); bit i = step i + 1.
    pub patterns: [u16; 4],
    pub buffer: BufferMode,
    pub show_note_names: bool,
    pub haptics: bool,
    pub keep_screen_on: bool,
    /// The loop layers (None until the first capture).
    pub looper: Option<Looper>,
    /// How the keyboard area plays (scale keys, piano, chords, drum pads).
    pub play_mode: crate::keyboard::PlayMode,
    /// One note at a time with glides between notes.
    pub legato: Legato,
    /// FX on the whole mix.
    pub fx: FxSettings,
    /// Haze amounts from before FX (read once, then moved into `fx`).
    #[serde(skip_serializing)]
    pub haze: Haze,
    /// How deep the Drag button drags.
    pub drag: DragDepth,
    /// Stutter slice: 1/8 or 1/16 note.
    pub stutter: u8,
    /// Beat maker: kit (0 classic, 1 808), triplet rolls, half-time, swing.
    pub kit: u8,
    pub rolls: [u16; 4],
    pub half_time: bool,
    pub swing: f32,
    /// BOING SYNTH slots: factory presets (possibly edited) and the user's
    /// own presets; `None` is an empty user slot.
    pub boing: Vec<Option<BoingPreset>>,
    /// Desktop: the window's size, and the MIDI keyboard to listen to
    /// ("" = the first one found).
    pub window: Option<[f32; 2]>,
    pub midi_port: String,
}

/// A BOING SYNTH preset: its name and the values that differ from its
/// base (the factory preset for factory slots, GHANAPIANO otherwise).
/// Values are stored by parameter key so presets survive new versions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoingPreset {
    pub name: String,
    pub values: std::collections::BTreeMap<String, f32>,
}

/// The base parameters of a slot (before the saved changes).
pub fn boing_base(slot: usize) -> hum_engine::boing::Params {
    use hum_engine::boing;
    if slot < boing::FACTORY.len() {
        boing::factory(slot)
    } else {
        boing::GHANAPIANO
    }
}

impl BoingPreset {
    pub fn params(&self, slot: usize) -> hum_engine::boing::Params {
        use hum_engine::boing;
        let mut v = boing_base(slot);
        for (i, d) in boing::PARAMS.iter().enumerate() {
            if let Some(x) = self.values.get(d.key) {
                v[i] = boing::clamp_param(i, *x);
            }
        }
        v
    }

    /// Store `v` as the changes from the slot's base.
    pub fn set_params(&mut self, slot: usize, v: &hum_engine::boing::Params) {
        use hum_engine::boing;
        let base = boing_base(slot);
        self.values.clear();
        for (i, d) in boing::PARAMS.iter().enumerate() {
            if (v[i] - base[i]).abs() > 1.0e-6 {
                self.values.insert(d.key.to_owned(), v[i]);
            }
        }
    }
}

pub fn default_boing() -> Vec<Option<BoingPreset>> {
    use hum_engine::boing;
    (0..boing::SLOTS)
        .map(|slot| {
            boing::FACTORY.get(slot).map(|(name, _)| BoingPreset {
                name: (*name).to_owned(),
                ..BoingPreset::default()
            })
        })
        .collect()
}

/// The five Haze amounts (saved by versions before 0.8; see `FxSettings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Haze {
    pub drive: f32,
    pub crush: f32,
    pub tape: f32,
    pub shimmer: f32,
    pub pump: f32,
}

impl Haze {
    pub fn values_mut(&mut self) -> [&mut f32; 5] {
        [
            &mut self.drive,
            &mut self.crush,
            &mut self.tape,
            &mut self.shimmer,
            &mut self.pump,
        ]
    }

    pub fn is_off(&self) -> bool {
        [self.drive, self.crush, self.tape, self.shimmer, self.pump]
            .iter()
            .all(|&v| v <= 0.0)
    }
}

/// One effect: switched on or off, and its amount (kept while off).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FxSetting {
    pub on: bool,
    pub amount: f32,
}

impl Default for FxSetting {
    fn default() -> Self {
        Self {
            on: false,
            amount: 0.5,
        }
    }
}

/// FX settings, stored by effect key so they survive new effects.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FxSettings {
    pub fx: std::collections::BTreeMap<String, FxSetting>,
}

impl FxSettings {
    pub fn get(&self, i: usize) -> FxSetting {
        let info = &fxchain::FX[i];
        self.fx.get(info.key).copied().unwrap_or(FxSetting {
            on: false,
            amount: info.default,
        })
    }

    pub fn set(&mut self, i: usize, value: FxSetting) {
        self.fx.insert(fxchain::FX[i].key.to_owned(), value);
    }

    /// What the engine plays: the amount of each effect that is on.
    pub fn amounts(&self) -> fxchain::FxAmounts {
        let mut a = fxchain::FxAmounts::default();
        for (i, v) in a.0.iter_mut().enumerate() {
            let s = self.get(i);
            *v = if s.on { s.amount } else { 0.0 };
        }
        a
    }

    pub fn is_off(&self) -> bool {
        self.amounts().is_off()
    }

    pub fn count_on(&self) -> usize {
        (0..fxchain::COUNT).filter(|&i| self.get(i).on).count()
    }

    /// Switch every effect off (amounts are kept).
    pub fn all_off(&mut self) {
        for i in 0..fxchain::COUNT {
            let s = self.get(i);
            self.set(i, FxSetting { on: false, ..s });
        }
    }

    /// Turn on exactly the effects with an amount in `a`.
    pub fn from_amounts(a: &fxchain::FxAmounts) -> Self {
        let mut s = Self::default();
        for (i, &v) in a.0.iter().enumerate() {
            if v > 0.0 {
                s.set(
                    i,
                    FxSetting {
                        on: true,
                        amount: v,
                    },
                );
            }
        }
        s
    }

    pub fn from_haze(h: &Haze) -> Self {
        let mut a = fxchain::FxAmounts::default();
        a.0[fxchain::DRIVE] = h.drive;
        a.0[fxchain::CRUSH] = h.crush;
        a.0[fxchain::TAPE] = h.tape;
        a.0[fxchain::SHIMMER] = h.shimmer;
        a.0[fxchain::PUMP] = h.pump;
        Self::from_amounts(&a)
    }

    /// Drop unknown effects and clamp amounts.
    pub fn sanitize(&mut self) {
        self.fx
            .retain(|k, _| fxchain::FX.iter().any(|info| info.key == k));
        for v in self.fx.values_mut() {
            v.amount = if v.amount.is_finite() {
                v.amount.clamp(0.0, 1.0)
            } else {
                0.5
            };
        }
    }
}

/// Drag: down 3 semitones at 80 % speed, or (Deep) 5 semitones at 70 %.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum DragDepth {
    #[default]
    Drag,
    Deep,
}

impl DragDepth {
    pub fn semis_tempo(self) -> (f32, f32) {
        match self {
            DragDepth::Drag => (-3.0, 0.8),
            DragDepth::Deep => (-5.0, 0.7),
        }
    }
}

/// Legato (mono) playing: automatic for wind instruments.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Legato {
    #[default]
    Auto,
    On,
    Off,
}

impl Legato {
    pub const ALL: [Legato; 3] = [Legato::Auto, Legato::On, Legato::Off];

    pub fn label(self) -> &'static str {
        match self {
            Legato::Auto => "Auto",
            Legato::On => "On",
            Legato::Off => "Off",
        }
    }
}

impl Default for Saved {
    fn default() -> Self {
        let preset = &PRESETS[presets::DEFAULT_PRESET];
        Self {
            version: 1,
            sound: preset.name.to_owned(),
            key: 0,
            scale: Scale::MinorPentatonic.name().to_owned(),
            locked: true,
            octave: DEFAULT_OCTAVE,
            attack: ATTACK_DEFAULT,
            release: RELEASE_DEFAULT,
            reverb: preset.reverb,
            volume: VOLUME_DEFAULT,
            pad_x: PAD_X_DEFAULT,
            pad_y: PAD_Y_DEFAULT,
            bpm: DEFAULT_BPM,
            metronome: true,
            patterns: DEFAULT_PATTERNS,
            buffer: BufferMode::Auto,
            show_note_names: true,
            haptics: true,
            keep_screen_on: false,
            looper: None,
            play_mode: crate::keyboard::PlayMode::Scale,
            legato: Legato::Auto,
            fx: FxSettings::default(),
            haze: Haze::default(),
            drag: DragDepth::Drag,
            stutter: 8,
            kit: 0,
            rolls: [0; 4],
            half_time: false,
            swing: 0.0,
            boing: default_boing(),
            window: None,
            midi_port: String::new(),
        }
    }
}

fn unit(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

impl Saved {
    /// Clamp everything into its valid range (the file may be hand-edited
    /// or come from an older version).
    pub fn sanitized(mut self) -> Self {
        let d = Saved::default();
        if !crate::catalog::is_valid_key(&self.sound) {
            self.sound = d.sound.clone();
        }
        if !Scale::ALL.iter().any(|s| s.name() == self.scale) {
            self.scale = d.scale.clone();
        }
        self.key %= 12;
        self.octave = self.octave.clamp(MIN_OCTAVE, MAX_OCTAVE);
        self.attack = unit(self.attack, d.attack);
        self.release = unit(self.release, d.release);
        self.reverb = unit(self.reverb, d.reverb);
        self.volume = unit(self.volume, d.volume);
        self.pad_x = unit(self.pad_x, d.pad_x);
        self.pad_y = unit(self.pad_y, d.pad_y);
        if let Some(looper) = &mut self.looper {
            looper.layers.resize(LAYERS, None);
            for layer in looper.layers.iter_mut().flatten() {
                if !crate::catalog::is_valid_key(&layer.sound) {
                    layer.sound = d.sound.clone();
                }
                layer.volume = unit(layer.volume, 1.0);
                layer.reverb = unit(layer.reverb, 0.3);
                layer.pan = if layer.pan.is_finite() {
                    layer.pan.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                layer
                    .notes
                    .retain(|n| n.on.is_finite() && n.off.is_finite());
            }
            looper.order.retain(|&i| usize::from(i) < LAYERS);
            if ![16, 32, 64, 128].contains(&looper.steps) || looper.count() == 0 {
                self.looper = None;
            }
        }
        for v in self.haze.values_mut() {
            *v = unit(*v, 0.0);
        }
        // Haze (before 0.8) becomes the mix FX.
        if !self.haze.is_off() && self.fx.fx.is_empty() {
            self.fx = FxSettings::from_haze(&self.haze);
        }
        self.haze = Haze::default();
        self.fx.sanitize();
        if let Some(looper) = self.looper.as_mut() {
            for layer in looper.layers.iter_mut().flatten() {
                layer.fx.sanitize();
            }
        }
        if ![8, 16].contains(&self.stutter) {
            self.stutter = 8;
        }
        self.kit = self.kit.min(1);
        // Factory slots always exist (with their names); others are optional.
        let defaults = default_boing();
        self.boing.resize(defaults.len(), None);
        for (slot, d) in defaults.into_iter().enumerate() {
            if let Some(d) = d {
                let p = self.boing[slot].get_or_insert_with(|| d.clone());
                p.name = d.name;
            }
            if let Some(p) = self.boing[slot].as_mut() {
                p.values.retain(|_, v| v.is_finite());
                if p.name.trim().is_empty() {
                    p.name = format!("My Boing {}", slot + 1);
                }
                p.name.truncate(40);
            }
        }
        self.swing = unit(self.swing, 0.0);
        self.bpm = if self.bpm.is_finite() {
            self.bpm.clamp(MIN_BPM, MAX_BPM)
        } else {
            d.bpm
        };
        self
    }

    pub fn scale(&self) -> Scale {
        Scale::ALL
            .iter()
            .copied()
            .find(|s| s.name() == self.scale)
            .unwrap_or_default()
    }

    pub fn keymap(&self) -> KeyMap {
        KeyMap {
            root: self.key % 12,
            scale: self.scale(),
            locked: self.locked,
            octave: self.octave,
        }
    }

    pub fn from_json(text: &str) -> Self {
        serde_json::from_str::<Saved>(text)
            .unwrap_or_default()
            .sanitized()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// Loads and saves [`Saved`].
#[derive(Clone)]
pub struct Store {
    path: Option<PathBuf>,
}

impl Store {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            path: dir.map(|d| d.join(FILE_NAME)),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn load(&self) -> Saved {
        let Some(path) = &self.path else {
            return Saved::default();
        };
        match std::fs::read_to_string(path) {
            Ok(text) => Saved::from_json(&text),
            Err(_) => Saved::default(),
        }
    }

    pub fn save(&self, saved: &Saved) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Write to a temporary file first so a crash cannot corrupt the state.
        let tmp = path.with_extension("json.tmp");
        let result =
            std::fs::write(&tmp, saved.to_json()).and_then(|()| std::fs::rename(&tmp, path));
        if let Err(err) = result {
            log::warn!("could not save state to {}: {err}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_launch_defaults_match_the_spec() {
        let s = Saved::default();
        assert_eq!(s.sound, "Warm Cloud");
        assert_eq!(s.key, 0);
        assert_eq!(s.scale(), Scale::MinorPentatonic);
        assert!(s.locked);
        assert_eq!(s.octave, 3);
        assert_eq!(s.bpm, 110.0);
        assert_eq!(
            (s.attack, s.release, s.reverb, s.volume),
            (0.2, 0.6, 0.45, 0.75)
        );
        assert!(s.show_note_names && s.haptics && !s.keep_screen_on);
        assert_eq!(s.buffer, BufferMode::Auto);
        assert_eq!(s.patterns, DEFAULT_PATTERNS);
    }

    #[test]
    fn round_trips_through_json() {
        let s = Saved {
            sound: "Acid Squelch".to_owned(),
            key: 3,
            scale: Scale::Dorian.name().to_owned(),
            locked: false,
            patterns: [1, 2, 3, 0xFFFF],
            buffer: BufferMode::Safe,
            bpm: 142.0,
            ..Saved::default()
        };
        assert_eq!(Saved::from_json(&s.to_json()), s);
    }

    #[test]
    fn bad_or_partial_files_fall_back_safely() {
        assert_eq!(Saved::from_json("not json"), Saved::default());
        let s = Saved::from_json(
            r#"{"sound":"Nope","key":40,"octave":99,"bpm":9000,"volume":-3,"scale":"Whatever"}"#,
        );
        assert_eq!(s.sound, "Warm Cloud");
        assert_eq!(s.key, 4);
        assert_eq!(s.octave, 6);
        assert_eq!(s.bpm, 160.0);
        assert_eq!(s.volume, 0.0);
        assert_eq!(s.scale(), Scale::MinorPentatonic);
        // Missing fields take their defaults.
        assert!(s.locked && s.haptics);
    }

    #[test]
    fn store_saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("hum-test-{}", std::process::id()));
        let store = Store::new(Some(dir.clone()));
        assert_eq!(store.load(), Saved::default());
        let s = Saved {
            sound: "Zap".to_owned(),
            ..Saved::default()
        };
        store.save(&s);
        assert_eq!(store.load(), s);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod fx_tests {
    use super::*;

    #[test]
    fn haze_moves_into_fx() {
        let json = r#"{"haze":{"drive":0.4,"shimmer":0.6}}"#;
        let st: Saved = serde_json::from_str(json).unwrap();
        let st = st.sanitized();
        let a = st.fx.amounts();
        assert_eq!(a.0[fxchain::DRIVE], 0.4);
        assert_eq!(a.0[fxchain::SHIMMER], 0.6);
        assert_eq!(st.fx.count_on(), 2);
        let saved = serde_json::to_string(&st).unwrap();
        assert!(!saved.contains("haze"), "{saved}");
    }

    #[test]
    fn off_keeps_the_amount() {
        let mut fx = FxSettings::default();
        fx.set(
            fxchain::ECHO,
            FxSetting {
                on: true,
                amount: 0.7,
            },
        );
        assert_eq!(fx.amounts().0[fxchain::ECHO], 0.7);
        fx.all_off();
        assert!(fx.is_off());
        assert_eq!(fx.get(fxchain::ECHO).amount, 0.7);
    }
}
