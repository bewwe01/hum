//! Synth (first built as BOING SYNTH): a fully editable subtractive / FM
//! instrument. Its factory sounds are the bouncy, pitch-swept "boing"
//! sounds and classic analog synth sounds.
//!
//! Signal path per voice:
//!
//! ```text
//! oscillator (sine/tri/saw/square, phase-modulated by an FM operator)
//!   + detuned second oscillator + sine layer + sub (glide, vibrato)  ->  filter (LP 24 dB / BP / HP, own envelope)
//!   -> body (peaking resonance) -> notch  ->  amp envelope
//!   + transient (pitched click + tuned noise)
//!   -> drive -> distortion -> soft clip -> DC blocker -> pan
//! ```
//!
//! Voices of one slot are mixed and compressed together, then sent to the
//! shared dry, reverb and delay buses. Pitch follows a dedicated envelope:
//! a start offset that glides away, an ADSR with depth and curve, and a
//! damped "bounce" wobble.
//!
//! Parameters live in [`SLOTS`] editable slots (factory presets and user
//! presets) and are read every block, so edits are heard immediately, also
//! on sounding notes. Nothing here allocates after [`BoingSynth::new`].

use crate::dsp::{self, flush, Rng, Svf, PI, TAU};
use crate::voice::{Buses, Macros, MAX_BLOCK};

/// Editable parameter slots (each one is a sound): factory presets and
/// the user's own (see [`USER_SLOTS`]).
pub const SLOTS: usize = 35;
/// Sound id of slot 0; slot `i` is `BASE + i` (below the SoundFont range).
pub const BASE: u16 = 800;
/// Factory presets in slots 0..FACTORY.len(); the rest hold user presets.
const VOICES: usize = 12;

/// Is `sound` a BOING SYNTH slot?
pub fn slot_of(sound: u16) -> Option<usize> {
    (BASE..BASE + SLOTS as u16)
        .contains(&sound)
        .then(|| usize::from(sound - BASE))
}

// ---------------------------------------------------------------------------
// Parameters

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Plain,
    Percent,
    Semitones,
    Seconds,
    Hz,
    Db,
    Octaves,
    Ratio,
    Cycles,
    Cents,
    Choice,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    /// Stable key (used when saving presets).
    pub key: &'static str,
    pub name: &'static str,
    /// Index into [`SECTIONS`].
    pub section: u8,
    pub min: f32,
    pub max: f32,
    pub unit: Unit,
    /// Knob travel is logarithmic (times and frequencies).
    pub log: bool,
    /// Names of the choices for [`Unit::Choice`].
    pub choices: &'static [&'static str],
}

pub const SECTIONS: [&str; 7] = [
    "OSCILLATORS",
    "FM / MODULATION",
    "PITCH ENVELOPE",
    "FILTER / RESONANCE",
    "AMP ENVELOPE",
    "TRANSIENT",
    "EFFECTS",
];

/// Parameter indices.
pub mod p {
    pub const WAVE: usize = 0;
    pub const OSC_LEVEL: usize = 1;
    pub const SINE: usize = 2;
    pub const SUB: usize = 3;
    pub const PHASE: usize = 4;
    pub const TUNE: usize = 5;
    pub const FM_AMOUNT: usize = 6;
    pub const FM_RATIO: usize = 7;
    pub const FM_WAVE: usize = 8;
    pub const FM_DECAY: usize = 9;
    pub const FM_SUSTAIN: usize = 10;
    pub const P_START: usize = 11;
    pub const P_START_TIME: usize = 12;
    pub const P_DEPTH: usize = 13;
    pub const P_ATTACK: usize = 14;
    pub const P_DECAY: usize = 15;
    pub const P_SUSTAIN: usize = 16;
    pub const P_RELEASE: usize = 17;
    pub const P_CURVE: usize = 18;
    pub const BOUNCE: usize = 19;
    pub const BOUNCE_RATE: usize = 20;
    pub const F_MODE: usize = 21;
    pub const F_CUTOFF: usize = 22;
    pub const F_RES: usize = 23;
    pub const F_ENV: usize = 24;
    pub const F_DECAY: usize = 25;
    pub const F_TRACK: usize = 26;
    pub const BODY_FREQ: usize = 27;
    pub const BODY_GAIN: usize = 28;
    pub const BODY_Q: usize = 29;
    pub const NOTCH_FREQ: usize = 30;
    pub const NOTCH_DEPTH: usize = 31;
    pub const A_ATTACK: usize = 32;
    pub const A_DECAY: usize = 33;
    pub const A_SUSTAIN: usize = 34;
    pub const A_RELEASE: usize = 35;
    pub const A_CURVE: usize = 36;
    pub const VELOCITY: usize = 37;
    pub const T_LEVEL: usize = 38;
    pub const T_PITCH: usize = 39;
    pub const T_DECAY: usize = 40;
    pub const T_NOISE: usize = 41;
    pub const T_TONE: usize = 42;
    pub const DRIVE: usize = 43;
    pub const CLIP: usize = 44;
    pub const DIST: usize = 45;
    pub const COMP: usize = 46;
    pub const REVERB: usize = 47;
    pub const DELAY: usize = 48;
    pub const VOLUME: usize = 49;
    pub const OSC2_LEVEL: usize = 50;
    pub const OSC2_DETUNE: usize = 51;
    pub const OSC2_OCT: usize = 52;
    pub const GLIDE: usize = 53;
    pub const VIB_DEPTH: usize = 54;
    pub const VIB_RATE: usize = 55;
    pub const CHORUS: usize = 56;
    pub const PHASER: usize = 57;
    pub const PHASER_RATE: usize = 58;
    pub const F_LFO: usize = 59;
    pub const F_LFO_RATE: usize = 60;
    pub const SUB_WAVE: usize = 61;
}

pub const PARAM_COUNT: usize = 62;
pub type Params = [f32; PARAM_COUNT];

const WAVES: &[&str] = &["Sine", "Tri", "Saw", "Square"];
const MOD_WAVES: &[&str] = &["Sine", "Tri"];
const MODES: &[&str] = &["Low", "Band", "High"];
const OCTAVES: &[&str] = &["-1", "0", "+1"];
const SUB_WAVES: &[&str] = &["Sine", "Square"];

const fn def(
    key: &'static str,
    name: &'static str,
    section: u8,
    min: f32,
    max: f32,
    unit: Unit,
    log: bool,
) -> ParamDef {
    ParamDef {
        key,
        name,
        section,
        min,
        max,
        unit,
        log,
        choices: &[],
    }
}

const fn choice(
    key: &'static str,
    name: &'static str,
    section: u8,
    choices: &'static [&'static str],
) -> ParamDef {
    ParamDef {
        key,
        name,
        section,
        min: 0.0,
        max: (choices.len() - 1) as f32,
        unit: Unit::Choice,
        log: false,
        choices,
    }
}

use Unit::*;

pub static PARAMS: [ParamDef; PARAM_COUNT] = [
    // OSCILLATORS
    choice("wave", "Wave", 0, WAVES),
    def("osc_level", "Level", 0, 0.0, 1.0, Percent, false),
    def("sine", "Sine", 0, 0.0, 1.0, Percent, false),
    def("sub", "Sub", 0, 0.0, 1.0, Percent, false),
    def("phase", "Phase", 0, 0.0, 1.0, Cycles, false),
    def("tune", "Tune", 0, -24.0, 24.0, Semitones, false),
    // FM / MODULATION
    def("fm_amount", "Amount", 1, 0.0, 8.0, Plain, false),
    def("fm_ratio", "Ratio", 1, 0.5, 8.0, Ratio, false),
    choice("fm_wave", "Mod wave", 1, MOD_WAVES),
    def("fm_decay", "Decay", 1, 0.005, 2.0, Seconds, true),
    def("fm_sustain", "Sustain", 1, 0.0, 1.0, Percent, false),
    // PITCH ENVELOPE
    def("p_start", "Start", 2, -48.0, 48.0, Semitones, false),
    def("p_start_time", "Start time", 2, 0.001, 1.0, Seconds, true),
    def("p_depth", "Depth", 2, -48.0, 48.0, Semitones, false),
    def("p_attack", "Attack", 2, 0.0, 2.0, Seconds, false),
    def("p_decay", "Decay", 2, 0.005, 3.0, Seconds, true),
    def("p_sustain", "Sustain", 2, 0.0, 1.0, Percent, false),
    def("p_release", "Release", 2, 0.005, 3.0, Seconds, true),
    def("p_curve", "Curve", 2, -1.0, 1.0, Plain, false),
    def("bounce", "Bounce", 2, 0.0, 12.0, Semitones, false),
    def("bounce_rate", "Bounce rate", 2, 1.0, 30.0, Hz, true),
    // FILTER / RESONANCE
    choice("f_mode", "Mode", 3, MODES),
    def("f_cutoff", "Cutoff", 3, 40.0, 12_000.0, Hz, true),
    def("f_res", "Resonance", 3, 0.0, 1.0, Percent, false),
    def("f_env", "Env depth", 3, -4.0, 4.0, Octaves, false),
    def("f_decay", "Env decay", 3, 0.005, 2.0, Seconds, true),
    def("f_track", "Key track", 3, 0.0, 1.0, Percent, false),
    def("body_freq", "Body", 3, 60.0, 4000.0, Hz, true),
    def("body_gain", "Body gain", 3, -18.0, 18.0, Db, false),
    def("body_q", "Body width", 3, 0.3, 8.0, Ratio, true),
    def("notch_freq", "Notch", 3, 40.0, 4000.0, Hz, true),
    def("notch_depth", "Notch depth", 3, 0.0, 24.0, Db, false),
    // AMP ENVELOPE
    def("a_attack", "Attack", 4, 0.0005, 1.0, Seconds, true),
    def("a_decay", "Decay", 4, 0.01, 4.0, Seconds, true),
    def("a_sustain", "Sustain", 4, 0.0, 1.0, Percent, false),
    def("a_release", "Release", 4, 0.005, 4.0, Seconds, true),
    def("a_curve", "Curve", 4, 0.0, 1.0, Plain, false),
    def("velocity", "Velocity", 4, 0.0, 1.0, Percent, false),
    // TRANSIENT
    def("t_level", "Level", 5, 0.0, 1.0, Percent, false),
    def("t_pitch", "Pitch", 5, 100.0, 8000.0, Hz, true),
    def("t_decay", "Decay", 5, 0.001, 0.1, Seconds, true),
    def("t_noise", "Noise", 5, 0.0, 1.0, Percent, false),
    def("t_tone", "Tone", 5, 300.0, 16_000.0, Hz, true),
    // EFFECTS
    def("drive", "Saturate", 6, 0.0, 1.0, Percent, false),
    def("clip", "Soft clip", 6, 0.0, 1.0, Percent, false),
    def("dist", "Distort", 6, 0.0, 1.0, Percent, false),
    def("comp", "Compress", 6, 0.0, 1.0, Percent, false),
    def("reverb", "Room", 6, 0.0, 1.0, Percent, false),
    def("delay", "Delay", 6, 0.0, 1.0, Percent, false),
    def("volume", "Volume", 6, 0.0, 1.5, Percent, false),
    // Added for classic analog sounds (keys keep older presets valid).
    def("osc2_level", "Osc 2", 0, 0.0, 1.0, Percent, false),
    def("osc2_detune", "Detune", 0, 0.0, 50.0, Cents, false),
    choice("osc2_oct", "Osc 2 octave", 0, OCTAVES),
    def("glide", "Glide", 2, 0.0, 1.0, Seconds, false),
    def("vib_depth", "Vibrato", 2, 0.0, 1.0, Semitones, false),
    def("vib_rate", "Vib rate", 2, 0.5, 12.0, Hz, true),
    def("chorus", "Chorus", 6, 0.0, 1.0, Percent, false),
    def("phaser", "Phaser", 6, 0.0, 1.0, Percent, false),
    def("phaser_rate", "Phase rate", 6, 0.05, 5.0, Hz, true),
    def("f_lfo", "Filter LFO", 3, 0.0, 3.0, Octaves, false),
    def("f_lfo_rate", "LFO rate", 3, 0.05, 10.0, Hz, true),
    choice("sub_wave", "Sub wave", 0, SUB_WAVES),
];

/// GHANAPIANO: the reference-matched preset (see the README for how it was
/// derived from the reference recording).
pub const GHANAPIANO: Params = {
    let mut v = [0.0f32; PARAM_COUNT];
    v[p::WAVE] = 2.0; // saw
    v[p::OSC_LEVEL] = 0.67;
    v[p::SINE] = 0.09;
    v[p::SUB] = 0.0;
    v[p::PHASE] = 0.0;
    v[p::TUNE] = 0.0;
    v[p::FM_AMOUNT] = 0.21;
    v[p::FM_RATIO] = 1.0;
    v[p::FM_WAVE] = 0.0;
    v[p::FM_DECAY] = 0.052;
    v[p::FM_SUSTAIN] = 0.0;
    v[p::P_START] = 0.0;
    v[p::P_START_TIME] = 0.02;
    v[p::P_DEPTH] = 12.0;
    v[p::P_ATTACK] = 0.26;
    v[p::P_DECAY] = 0.5;
    v[p::P_SUSTAIN] = 1.0;
    v[p::P_RELEASE] = 0.3;
    v[p::P_CURVE] = 0.0;
    v[p::BOUNCE] = 0.0;
    v[p::BOUNCE_RATE] = 9.0;
    v[p::F_MODE] = 0.0;
    v[p::F_CUTOFF] = 600.0;
    v[p::F_RES] = 0.7;
    v[p::F_ENV] = 0.0;
    v[p::F_DECAY] = 0.2;
    v[p::F_TRACK] = 0.0;
    v[p::BODY_FREQ] = 420.0;
    v[p::BODY_GAIN] = 11.9;
    v[p::BODY_Q] = 1.13;
    v[p::NOTCH_FREQ] = 244.0;
    v[p::NOTCH_DEPTH] = 3.2;
    v[p::A_ATTACK] = 0.005;
    v[p::A_DECAY] = 0.45;
    v[p::A_SUSTAIN] = 0.0;
    v[p::A_RELEASE] = 0.15;
    v[p::A_CURVE] = 1.0;
    v[p::VELOCITY] = 0.6;
    v[p::T_LEVEL] = 0.35;
    v[p::T_PITCH] = 900.0;
    v[p::T_DECAY] = 0.008;
    v[p::T_NOISE] = 0.3;
    v[p::T_TONE] = 5000.0;
    v[p::DRIVE] = 0.1;
    v[p::CLIP] = 0.0;
    v[p::DIST] = 0.0;
    v[p::COMP] = 0.0;
    v[p::REVERB] = 0.12;
    v[p::DELAY] = 0.0;
    v[p::VOLUME] = 1.0;
    v[p::OSC2_LEVEL] = 0.0;
    v[p::OSC2_DETUNE] = 7.0;
    v[p::OSC2_OCT] = 1.0;
    v[p::GLIDE] = 0.0;
    v[p::VIB_DEPTH] = 0.0;
    v[p::VIB_RATE] = 5.5;
    v[p::CHORUS] = 0.0;
    v[p::PHASER] = 0.0;
    v[p::PHASER_RATE] = 0.3;
    v[p::F_LFO] = 0.0;
    v[p::F_LFO_RATE] = 0.5;
    v[p::SUB_WAVE] = 0.0;
    v
};

/// A plain analog-style starting point: saw through a low-pass, no pitch
/// sweep, body, notch or transient. The classic sounds build on it.
pub const ANALOG: Params = {
    let mut v = GHANAPIANO;
    v[p::OSC_LEVEL] = 0.7;
    v[p::SINE] = 0.0;
    v[p::FM_AMOUNT] = 0.0;
    v[p::P_START_TIME] = 0.01;
    v[p::P_DEPTH] = 0.0;
    v[p::P_ATTACK] = 0.0;
    v[p::F_CUTOFF] = 2000.0;
    v[p::F_RES] = 0.2;
    v[p::F_DECAY] = 0.4;
    v[p::F_TRACK] = 0.5;
    v[p::BODY_GAIN] = 0.0;
    v[p::NOTCH_DEPTH] = 0.0;
    v[p::A_ATTACK] = 0.005;
    v[p::A_DECAY] = 0.4;
    v[p::A_SUSTAIN] = 0.8;
    v[p::A_RELEASE] = 0.3;
    v[p::A_CURVE] = 0.5;
    v[p::VELOCITY] = 0.5;
    v[p::T_LEVEL] = 0.0;
    v[p::DRIVE] = 0.0;
    v[p::REVERB] = 0.15;
    v[p::VOLUME] = 0.8;
    v
};

/// Where a factory preset shows up in Sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The reference-matched "boing" sounds.
    Boing,
    /// Classic analog synth sounds.
    Classic,
    /// Psychedelic pop and house sounds (phasers, wobble, glide).
    Psych,
}

/// A factory preset: a base and the parameters that differ from it.
pub struct Factory {
    pub name: &'static str,
    pub family: Family,
    pub values: &'static [(usize, f32)],
}

const fn boing(name: &'static str, values: &'static [(usize, f32)]) -> Factory {
    Factory {
        name,
        family: Family::Boing,
        values,
    }
}

const fn classic(name: &'static str, values: &'static [(usize, f32)]) -> Factory {
    Factory {
        name,
        family: Family::Classic,
        values,
    }
}

const fn psych(name: &'static str, values: &'static [(usize, f32)]) -> Factory {
    Factory {
        name,
        family: Family::Psych,
        values,
    }
}

/// Slots of the user's own presets. (Slots 0-3 held the first factory
/// presets and 4-7 the user's before the classic sounds came; those stay
/// where they were so saved presets keep their place.)
pub const USER_SLOTS: [usize; 10] = [4, 5, 6, 7, 18, 19, 20, 21, 22, 23];

/// The factory preset in a slot, if it holds one.
pub fn factory_of(slot: usize) -> Option<&'static Factory> {
    match slot {
        0..=3 => FACTORY.get(slot),
        8..=17 => FACTORY.get(slot - 4),
        24..=34 => FACTORY.get(slot - 10),
        _ => None,
    }
}

/// The slot of factory preset `index`.
pub fn factory_slot(index: usize) -> usize {
    match index {
        0..=3 => index,
        4..=13 => index + 4,
        _ => index + 10,
    }
}

/// The parameters a slot starts from: its factory preset, or GHANAPIANO
/// for a user slot (user presets store their changes from it).
pub fn slot_base(slot: usize) -> Params {
    match factory_of(slot) {
        Some(f) => {
            let mut v = if f.family == Family::Boing {
                GHANAPIANO
            } else {
                ANALOG
            };
            for &(i, x) in f.values.iter() {
                v[i] = x;
            }
            v
        }
        None => GHANAPIANO,
    }
}

/// Factory presets: the four boing sounds (on GHANAPIANO), then the
/// classic analog sounds (on [`ANALOG`]), in the style of 1970s-80s
/// polysynths, monosynths and bass machines.
pub const FACTORY: [Factory; 25] = [
    boing("GHANAPIANO", &[]),
    boing(
        "Boing Deep",
        &[
            (p::SINE, 0.35),
            (p::SUB, 0.4),
            (p::F_CUTOFF, 420.0),
            (p::F_RES, 0.6),
            (p::BODY_FREQ, 300.0),
            (p::BODY_GAIN, 8.0),
            (p::NOTCH_FREQ, 180.0),
            (p::P_DEPTH, 10.0),
            (p::P_ATTACK, 0.3),
            (p::A_DECAY, 0.6),
            (p::T_LEVEL, 0.2),
            (p::DRIVE, 0.25),
            (p::VOLUME, 0.68),
        ],
    ),
    boing(
        "Boing Hard",
        &[
            (p::FM_AMOUNT, 1.8),
            (p::FM_RATIO, 2.0),
            (p::FM_DECAY, 0.08),
            (p::F_CUTOFF, 900.0),
            (p::F_RES, 0.75),
            (p::F_ENV, 1.0),
            (p::F_DECAY, 0.1),
            (p::BODY_GAIN, 13.0),
            (p::T_LEVEL, 0.7),
            (p::T_NOISE, 0.5),
            (p::T_PITCH, 1600.0),
            (p::DRIVE, 0.45),
            (p::DIST, 0.25),
            (p::COMP, 0.5),
            (p::VOLUME, 0.52),
        ],
    ),
    boing(
        "Boing Soft",
        &[
            (p::WAVE, 1.0),
            (p::SINE, 0.4),
            (p::FM_AMOUNT, 0.0),
            (p::F_CUTOFF, 450.0),
            (p::F_RES, 0.5),
            (p::BODY_GAIN, 8.0),
            (p::NOTCH_DEPTH, 0.0),
            (p::P_ATTACK, 0.32),
            (p::P_CURVE, 0.35),
            (p::BOUNCE, 0.6),
            (p::BOUNCE_RATE, 7.0),
            (p::A_ATTACK, 0.012),
            (p::A_DECAY, 0.6),
            (p::T_LEVEL, 0.05),
            (p::DRIVE, 0.0),
            (p::REVERB, 0.25),
            (p::VOLUME, 0.95),
        ],
    ),
    // Big brass stabs: two detuned saws, a filter that opens and settles.
    classic(
        "Analog Brass",
        &[
            (p::OSC2_LEVEL, 0.6),
            (p::OSC2_DETUNE, 9.0),
            (p::F_CUTOFF, 700.0),
            (p::F_RES, 0.15),
            (p::F_ENV, 2.2),
            (p::F_DECAY, 0.45),
            (p::A_ATTACK, 0.035),
            (p::A_DECAY, 0.5),
            (p::A_SUSTAIN, 0.85),
            (p::A_RELEASE, 0.35),
            (p::CHORUS, 0.25),
            (p::REVERB, 0.2),
        ],
    ),
    // The lush 80s pad: saw and sub through a soft filter, heavy chorus.
    classic(
        "Chorus Pad",
        &[
            (p::SUB, 0.35),
            (p::F_CUTOFF, 1300.0),
            (p::F_RES, 0.12),
            (p::F_ENV, 0.6),
            (p::F_DECAY, 1.2),
            (p::A_ATTACK, 0.55),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 1.3),
            (p::CHORUS, 0.85),
            (p::REVERB, 0.35),
            (p::VOLUME, 0.68),
        ],
    ),
    // A string machine: an octave of detuned saws, slow attack, ensemble.
    classic(
        "String Machine",
        &[
            (p::OSC2_LEVEL, 0.55),
            (p::OSC2_DETUNE, 14.0),
            (p::OSC2_OCT, 2.0),
            (p::F_CUTOFF, 3200.0),
            (p::F_RES, 0.05),
            (p::F_TRACK, 0.3),
            (p::A_ATTACK, 0.3),
            (p::A_SUSTAIN, 0.95),
            (p::A_RELEASE, 0.9),
            (p::VIB_DEPTH, 0.08),
            (p::VIB_RATE, 5.0),
            (p::CHORUS, 1.0),
            (p::REVERB, 0.3),
            (p::VOLUME, 0.6),
        ],
    ),
    // The classic three-oscillator mono bass: fat, a snappy filter.
    classic(
        "Fat Bass",
        &[
            (p::OSC2_LEVEL, 0.7),
            (p::OSC2_DETUNE, 6.0),
            (p::OSC2_OCT, 0.0),
            (p::SUB, 0.3),
            (p::F_CUTOFF, 280.0),
            (p::F_RES, 0.35),
            (p::F_ENV, 2.6),
            (p::F_DECAY, 0.25),
            (p::F_TRACK, 0.4),
            (p::A_DECAY, 0.35),
            (p::A_SUSTAIN, 0.7),
            (p::A_RELEASE, 0.12),
            (p::DRIVE, 0.2),
            (p::REVERB, 0.05),
        ],
    ),
    // A singing mono lead with glide and delayed vibrato.
    classic(
        "Mono Lead",
        &[
            (p::OSC2_LEVEL, 0.5),
            (p::OSC2_DETUNE, 5.0),
            (p::F_CUTOFF, 1600.0),
            (p::F_RES, 0.4),
            (p::F_ENV, 1.2),
            (p::F_DECAY, 0.35),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 0.25),
            (p::GLIDE, 0.07),
            (p::VIB_DEPTH, 0.25),
            (p::VIB_RATE, 5.5),
            (p::DRIVE, 0.15),
            (p::DELAY, 0.2),
            (p::VOLUME, 0.72),
        ],
    ),
    // A squelchy acid bassline: high resonance, a fast envelope, slides.
    classic(
        "Acid Line",
        &[
            (p::F_CUTOFF, 320.0),
            (p::F_RES, 0.85),
            (p::F_ENV, 3.0),
            (p::F_DECAY, 0.18),
            (p::F_TRACK, 0.3),
            (p::A_DECAY, 0.28),
            (p::A_SUSTAIN, 0.45),
            (p::A_RELEASE, 0.08),
            (p::GLIDE, 0.06),
            (p::DRIVE, 0.3),
            (p::REVERB, 0.05),
        ],
    ),
    // A screaming, overdriven resonant filter.
    classic(
        "Growl",
        &[
            (p::OSC2_LEVEL, 0.4),
            (p::OSC2_DETUNE, 3.0),
            (p::OSC2_OCT, 0.0),
            (p::F_CUTOFF, 550.0),
            (p::F_RES, 0.9),
            (p::F_ENV, 2.0),
            (p::F_DECAY, 0.3),
            (p::A_SUSTAIN, 0.75),
            (p::A_RELEASE, 0.2),
            (p::DRIVE, 0.55),
            (p::DIST, 0.15),
            (p::VOLUME, 0.7),
        ],
    ),
    // Polyphonic square-wave keys with a plucky filter and ensemble.
    classic(
        "Poly Keys",
        &[
            (p::WAVE, 3.0),
            (p::OSC2_LEVEL, 0.35),
            (p::OSC2_DETUNE, 8.0),
            (p::F_CUTOFF, 1500.0),
            (p::F_RES, 0.15),
            (p::F_ENV, 1.5),
            (p::F_DECAY, 0.5),
            (p::A_DECAY, 1.2),
            (p::A_SUSTAIN, 0.35),
            (p::A_RELEASE, 0.45),
            (p::CHORUS, 0.5),
            (p::REVERB, 0.2),
            (p::VOLUME, 0.62),
        ],
    ),
    // A pad whose filter sweeps down slowly from bright.
    classic(
        "Dream Sweep",
        &[
            (p::OSC2_LEVEL, 0.6),
            (p::OSC2_DETUNE, 16.0),
            (p::F_CUTOFF, 380.0),
            (p::F_RES, 0.45),
            (p::F_ENV, 3.2),
            (p::F_DECAY, 2.0),
            (p::A_ATTACK, 0.4),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 1.6),
            (p::CHORUS, 0.6),
            (p::REVERB, 0.45),
            (p::VOLUME, 0.66),
        ],
    ),
    // A round, warm triangle bass with a sub.
    classic(
        "Round Bass",
        &[
            (p::WAVE, 1.0),
            (p::SUB, 0.5),
            (p::F_CUTOFF, 900.0),
            (p::F_RES, 0.1),
            (p::F_TRACK, 0.2),
            (p::A_DECAY, 0.6),
            (p::A_SUSTAIN, 0.75),
            (p::A_RELEASE, 0.15),
            (p::DRIVE, 0.1),
            (p::REVERB, 0.0),
            (p::VOLUME, 0.67),
        ],
    ),
    // Psych pop and house: original sounds in the spirit of 2020s
    // psychedelic pop production (phased pads, wobbling leads, glide bass,
    // house stabs). Not copies of any product's presets.
    psych(
        "Runway House",
        &[
            (p::WAVE, 3.0),
            (p::OSC2_LEVEL, 0.5),
            (p::OSC2_DETUNE, 7.0),
            (p::OSC2_OCT, 2.0),
            (p::F_CUTOFF, 900.0),
            (p::F_RES, 0.3),
            (p::F_ENV, 2.0),
            (p::F_DECAY, 0.22),
            (p::A_DECAY, 0.3),
            (p::A_SUSTAIN, 0.0),
            (p::A_RELEASE, 0.2),
            (p::CHORUS, 0.4),
            (p::DELAY, 0.25),
            (p::REVERB, 0.25),
            (p::VOLUME, 0.75),
        ],
    ),
    psych(
        "Velvet Phaser Pad",
        &[
            (p::OSC2_LEVEL, 0.6),
            (p::OSC2_DETUNE, 11.0),
            (p::SUB, 0.2),
            (p::F_CUTOFF, 1100.0),
            (p::F_RES, 0.2),
            (p::A_ATTACK, 0.5),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 1.5),
            (p::PHASER, 0.7),
            (p::PHASER_RATE, 0.15),
            (p::CHORUS, 0.5),
            (p::REVERB, 0.4),
            (p::VOLUME, 0.62),
        ],
    ),
    psych(
        "Lucid Lead",
        &[
            (p::OSC2_LEVEL, 0.55),
            (p::OSC2_DETUNE, 14.0),
            (p::F_CUTOFF, 1800.0),
            (p::F_RES, 0.35),
            (p::F_ENV, 0.8),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 0.4),
            (p::GLIDE, 0.12),
            (p::VIB_DEPTH, 0.35),
            (p::VIB_RATE, 4.5),
            (p::PHASER, 0.4),
            (p::PHASER_RATE, 0.4),
            (p::DELAY, 0.3),
            (p::REVERB, 0.3),
            (p::VOLUME, 0.66),
        ],
    ),
    psych(
        "Liquid Bass",
        &[
            (p::WAVE, 1.0),
            (p::OSC2_LEVEL, 0.5),
            (p::OSC2_DETUNE, 4.0),
            (p::OSC2_OCT, 1.0),
            (p::SUB, 0.5),
            (p::F_CUTOFF, 420.0),
            (p::F_RES, 0.3),
            (p::F_ENV, 1.6),
            (p::F_DECAY, 0.3),
            (p::A_DECAY, 0.5),
            (p::A_SUSTAIN, 0.7),
            (p::A_RELEASE, 0.12),
            (p::GLIDE, 0.05),
            (p::DRIVE, 0.25),
            (p::REVERB, 0.03),
            (p::VOLUME, 0.75),
        ],
    ),
    psych(
        "Tape Wobble Keys",
        &[
            (p::WAVE, 1.0),
            (p::SINE, 0.4),
            (p::FM_AMOUNT, 0.8),
            (p::FM_RATIO, 2.0),
            (p::FM_DECAY, 0.4),
            (p::FM_SUSTAIN, 0.1),
            (p::F_CUTOFF, 2600.0),
            (p::F_RES, 0.1),
            (p::A_DECAY, 1.4),
            (p::A_SUSTAIN, 0.3),
            (p::A_RELEASE, 0.5),
            (p::VIB_DEPTH, 0.12),
            (p::VIB_RATE, 0.9),
            (p::PHASER, 0.3),
            (p::PHASER_RATE, 0.25),
            (p::CHORUS, 0.4),
            (p::REVERB, 0.3),
            (p::VOLUME, 0.72),
        ],
    ),
    psych(
        "Sunset Strings",
        &[
            (p::OSC2_LEVEL, 0.6),
            (p::OSC2_DETUNE, 16.0),
            (p::OSC2_OCT, 2.0),
            (p::F_CUTOFF, 2800.0),
            (p::F_RES, 0.05),
            (p::A_ATTACK, 0.35),
            (p::A_SUSTAIN, 0.95),
            (p::A_RELEASE, 1.2),
            (p::VIB_DEPTH, 0.06),
            (p::PHASER, 0.6),
            (p::PHASER_RATE, 0.1),
            (p::CHORUS, 0.8),
            (p::REVERB, 0.4),
            (p::VOLUME, 0.58),
        ],
    ),
    psych(
        "Neon Arp Pluck",
        &[
            (p::OSC2_LEVEL, 0.4),
            (p::OSC2_DETUNE, 8.0),
            (p::F_CUTOFF, 600.0),
            (p::F_RES, 0.45),
            (p::F_ENV, 2.8),
            (p::F_DECAY, 0.16),
            (p::A_DECAY, 0.35),
            (p::A_SUSTAIN, 0.0),
            (p::A_RELEASE, 0.25),
            (p::DELAY, 0.45),
            (p::REVERB, 0.25),
            (p::VOLUME, 0.75),
        ],
    ),
    psych(
        "Sweep Chords",
        &[
            (p::OSC2_LEVEL, 0.6),
            (p::OSC2_DETUNE, 9.0),
            (p::F_CUTOFF, 700.0),
            (p::F_RES, 0.5),
            (p::F_LFO, 1.6),
            (p::F_LFO_RATE, 0.25),
            (p::A_ATTACK, 0.1),
            (p::A_SUSTAIN, 0.85),
            (p::A_RELEASE, 0.8),
            (p::CHORUS, 0.5),
            (p::REVERB, 0.35),
            (p::VOLUME, 0.66),
        ],
    ),
    psych(
        "Fuzz Bass",
        &[
            (p::WAVE, 3.0),
            (p::SUB, 0.4),
            (p::F_CUTOFF, 650.0),
            (p::F_RES, 0.25),
            (p::F_ENV, 1.2),
            (p::F_DECAY, 0.25),
            (p::A_SUSTAIN, 0.75),
            (p::A_RELEASE, 0.1),
            (p::DRIVE, 0.6),
            (p::DIST, 0.3),
            (p::REVERB, 0.02),
            (p::VOLUME, 0.6),
        ],
    ),
    psych(
        "Halo Choir Synth",
        &[
            (p::WAVE, 1.0),
            (p::SINE, 0.5),
            (p::OSC2_LEVEL, 0.5),
            (p::OSC2_DETUNE, 12.0),
            (p::OSC2_OCT, 2.0),
            (p::F_MODE, 1.0),
            (p::F_CUTOFF, 1200.0),
            (p::F_RES, 0.35),
            (p::F_LFO, 0.6),
            (p::F_LFO_RATE, 0.12),
            (p::A_ATTACK, 0.6),
            (p::A_SUSTAIN, 0.9),
            (p::A_RELEASE, 1.6),
            (p::VIB_DEPTH, 0.08),
            (p::PHASER, 0.5),
            (p::PHASER_RATE, 0.2),
            (p::CHORUS, 0.7),
            (p::REVERB, 0.5),
            (p::VOLUME, 1.4),
        ],
    ),
    // JUNO-60: modelled on the Roland Juno-60's voice architecture, set up
    // as its classic resonant bass. One DCO: saw plus the square sub an
    // octave down; a 24 dB resonant low-pass with key follow; ONE envelope
    // for filter and amp (fast attack, medium decay, low-medium sustain,
    // short release); no velocity (the Juno-60 has none); a slow, very
    // subtle LFO on pitch and cutoff; light saturation; chorus off.
    // The filter envelope here decays to zero, so the Juno's sustain is
    // folded in: cutoff = base * 2^(env * S) and env depth = env * (1 - S).
    classic(
        "JUNO-60",
        &[
            (p::WAVE, 2.0),
            (p::OSC_LEVEL, 0.7),
            (p::SUB, 0.4),
            (p::SUB_WAVE, 1.0),
            (p::F_MODE, 0.0),
            // Base 330 Hz, env +3 oct, sustain 0.3: 330 * 2^0.9 = 616 Hz.
            (p::F_CUTOFF, 616.0),
            (p::F_ENV, 2.1),
            (p::F_DECAY, 0.55),
            (p::F_RES, 0.68),
            (p::F_TRACK, 0.5),
            (p::A_ATTACK, 0.002),
            (p::A_DECAY, 0.55),
            (p::A_SUSTAIN, 0.3),
            (p::A_RELEASE, 0.12),
            (p::A_CURVE, 1.0),
            (p::VELOCITY, 0.0),
            (p::VIB_DEPTH, 0.04),
            (p::VIB_RATE, 4.5),
            (p::F_LFO, 0.06),
            (p::F_LFO_RATE, 4.5),
            (p::DRIVE, 0.15),
            (p::CHORUS, 0.0),
            (p::REVERB, 0.04),
            (p::VOLUME, 0.9),
        ],
    ),
];

/// An editable Synth version of one of Hum's built-in synth sounds: the
/// closest settings this instrument has (oscillators, filter, envelopes,
/// glide, vibrato, effects). It is an approximation, not a copy.
pub fn from_preset(pr: &crate::preset::Preset) -> Params {
    use crate::preset::{FilterMode, LfoDest, Wave};
    let wave_index = |w: Wave| match w {
        Wave::Sine => 0.0,
        Wave::Triangle => 1.0,
        Wave::Saw | Wave::Noise => 2.0,
        Wave::Square => 3.0,
    };
    let mut v = ANALOG;
    let [o1, o2, _] = pr.osc;
    v[p::WAVE] = wave_index(o1.wave);
    v[p::OSC_LEVEL] = o1.level.clamp(0.0, 1.0) * 0.7;
    v[p::TUNE] = f32::from(o1.octave) * 12.0;
    if o2.level > 0.0 {
        v[p::OSC2_LEVEL] = o2.level.clamp(0.0, 1.0) * 0.7;
        v[p::OSC2_DETUNE] = (o2.detune - o1.detune).abs().min(50.0);
        v[p::OSC2_OCT] = f32::from((o2.octave - o1.octave).clamp(-1, 1) + 1);
    } else if pr.unison > 1 {
        // Unison: a detuned second oscillator gets close.
        v[p::OSC2_LEVEL] = v[p::OSC_LEVEL];
        v[p::OSC2_DETUNE] = pr.spread.clamp(4.0, 30.0);
    }
    v[p::SUB] = pr.sub.clamp(0.0, 1.0);
    if pr.fm_index > 0.0 {
        v[p::FM_AMOUNT] = pr.fm_index.min(8.0);
        v[p::FM_RATIO] = pr.fm_ratio.clamp(0.5, 8.0);
        if pr.fm_decay > 0.0 {
            v[p::FM_DECAY] = pr.fm_decay.clamp(0.005, 2.0);
            v[p::FM_SUSTAIN] = 0.0;
        } else {
            v[p::FM_SUSTAIN] = 1.0;
        }
    }
    let f = pr.filter;
    v[p::F_MODE] = match f.mode {
        FilterMode::LowPass => 0.0,
        FilterMode::BandPass | FilterMode::Formant => 1.0,
        FilterMode::HighPass => 2.0,
    };
    v[p::F_CUTOFF] = f.cutoff.clamp(40.0, 12_000.0);
    v[p::F_RES] = f.resonance.clamp(0.0, 1.0);
    v[p::F_TRACK] = f.key_track.clamp(0.0, 1.0);
    v[p::F_ENV] = f.env.clamp(-4.0, 4.0);
    v[p::F_DECAY] = pr.fenv.d.clamp(0.005, 2.0);
    v[p::A_ATTACK] = pr.amp.a.clamp(0.0005, 1.0);
    v[p::A_DECAY] = pr.amp.d.clamp(0.01, 4.0);
    v[p::A_SUSTAIN] = pr.amp.s.clamp(0.0, 1.0);
    v[p::A_RELEASE] = pr.amp.r.clamp(0.005, 4.0);
    if pr.pitch_env != 0.0 {
        v[p::P_START] = pr.pitch_env.clamp(-48.0, 48.0);
        v[p::P_START_TIME] = pr.pitch_time.clamp(0.001, 1.0);
    }
    if pr.lfo.dest == LfoDest::Pitch && pr.lfo.depth > 0.0 {
        v[p::VIB_DEPTH] = pr.lfo.depth.clamp(0.0, 1.0);
        v[p::VIB_RATE] = pr.lfo.rate.clamp(0.5, 12.0);
    }
    v[p::GLIDE] = pr.glide.clamp(0.0, 1.0);
    v[p::DRIVE] = pr.drive.clamp(0.0, 1.0);
    v[p::T_LEVEL] = (pr.click * 0.5).clamp(0.0, 1.0);
    v[p::CHORUS] = pr.chorus.clamp(0.0, 1.0);
    v[p::DELAY] = pr.delay.clamp(0.0, 1.0);
    v[p::REVERB] = pr.reverb.clamp(0.0, 1.0);
    v
}

/// Clamp a value into a parameter's range (choices are rounded).
pub fn clamp_param(index: usize, value: f32) -> f32 {
    let d = &PARAMS[index];
    let v = if value.is_finite() { value } else { d.min };
    let v = v.clamp(d.min, d.max);
    if d.unit == Unit::Choice {
        v.round()
    } else {
        v
    }
}

// ---------------------------------------------------------------------------
// Envelope shapes

/// Shape a 0..1 progress with a -1..1 curve: 0 linear, positive moves fast
/// first (exponential-like), negative starts slow.
#[inline]
pub fn shape(x: f32, curve: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if curve >= 0.0 {
        1.0 - (1.0 - x).powf(1.0 + 5.0 * curve)
    } else {
        x.powf(1.0 - 5.0 * curve)
    }
}

/// Pitch envelope level (0..1, times depth) at time `t`, released at
/// `released` (seconds, or negative while held). Shared with the UI's
/// envelope drawing.
pub fn pitch_env(v: &Params, t: f32, released: f32) -> f32 {
    let (a, d, s, r, c) = (
        v[p::P_ATTACK],
        v[p::P_DECAY],
        v[p::P_SUSTAIN],
        v[p::P_RELEASE],
        v[p::P_CURVE],
    );
    let held = |t: f32| {
        if t < a {
            shape(t / a.max(1.0e-4), c)
        } else {
            let x = (t - a) / d.max(1.0e-4);
            1.0 - (1.0 - s) * shape(x, c)
        }
    };
    if released < 0.0 || t < released {
        held(t)
    } else {
        held(released) * (1.0 - shape((t - released) / r.max(1.0e-4), c))
    }
}

/// Start-offset glide: 1 at the start, falling to 0 over `time`.
pub fn start_glide(t: f32, time: f32) -> f32 {
    (-5.0 * t / time.max(1.0e-4)).exp()
}

/// Total pitch offset in semitones at time `t` (start glide, envelope and
/// bounce), shared by the voice and the UI.
pub fn pitch_offset(v: &Params, t: f32, released: f32) -> f32 {
    let bounce = if v[p::BOUNCE] > 0.0 {
        let rate = v[p::BOUNCE_RATE];
        v[p::BOUNCE] * (-t * rate * 0.35).exp() * (TAU * rate * t).sin()
    } else {
        0.0
    };
    v[p::P_START] * start_glide(t, v[p::P_START_TIME])
        + v[p::P_DEPTH] * pitch_env(v, t, released)
        + bounce
}

/// Amplitude envelope at time `t` (UI drawing; the voice runs the same
/// shape incrementally).
pub fn amp_env(v: &Params, t: f32, released: f32) -> f32 {
    let held = |t: f32| amp_held(v, t);
    if released < 0.0 || t < released {
        held(t)
    } else {
        held(released) * release_shape(v, t - released)
    }
}

fn amp_held(v: &Params, t: f32) -> f32 {
    let (a, d, s, c) = (
        v[p::A_ATTACK],
        v[p::A_DECAY],
        v[p::A_SUSTAIN],
        v[p::A_CURVE],
    );
    if t < a {
        let x = t / a.max(1.0e-5);
        // Curve 1: fast (concave) attack; 0: linear.
        x + (1.0 - (1.0 - x) * (1.0 - x) - x) * c
    } else {
        let x = ((t - a) / d.max(1.0e-4)).min(1.0);
        // Curve 0: linear fall; 1: exponential (60 dB over the decay time).
        let lin = 1.0 - x;
        s + (1.0 - s) * (lin + (exp_fall(x) - lin) * c)
    }
}

fn release_shape(v: &Params, t: f32) -> f32 {
    let x = (t / v[p::A_RELEASE].max(1.0e-4)).min(1.0);
    let c = v[p::A_CURVE];
    let lin = 1.0 - x;
    (lin + (exp_fall(x) - lin) * c).max(0.0)
}

/// Exponential fall from 1 to exactly 0 over x = 0..1 (60 dB of curve).
#[inline]
fn exp_fall(x: f32) -> f32 {
    const FLOOR: f32 = 0.001;
    (((-6.907_755 * x).exp() - FLOOR) / (1.0 - FLOOR)).max(0.0)
}

// ---------------------------------------------------------------------------
// Biquad (peaking EQ, used for the body resonance and the notch)

#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    fn peaking(freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w = TAU * freq.clamp(10.0, sr * 0.45) / sr;
        let alpha = w.sin() / (2.0 * q.max(0.1));
        let cw = w.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * cw / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * cw / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    #[inline]
    fn step(&mut self, c: &Biquad, x: f32) -> f32 {
        let y = c.b0 * x + self.z1;
        self.z1 = flush(c.b1 * x - c.a1 * y + self.z2);
        self.z2 = flush(c.b2 * x - c.a2 * y);
        y
    }
}

// ---------------------------------------------------------------------------
// Voices

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AmpStage {
    Idle,
    Held,
    Release,
}

#[derive(Clone, Copy, Debug)]
struct Start {
    slot: usize,
    part: u8,
    note: u8,
    velocity: f32,
    /// Semitones from the part's previous note (glide), 0 for none.
    glide_from: f32,
}

#[derive(Clone, Copy, Debug)]
struct BVoice {
    active: bool,
    gate: bool,
    slot: usize,
    part: u8,
    note: u8,
    velocity: f32,
    age: u64,
    t: f32,
    released: f32,
    amp_stage: AmpStage,
    /// Amplitude when the release began.
    release_from: f32,
    amp: f32,
    phase: f32,
    sub_phase: f32,
    mod_phase: f32,
    tr_phase: f32,
    tr_lp: f32,
    osc2_phase: f32,
    vib_phase: f32,
    flfo_phase: f32,
    ph_phase: f32,
    /// Phaser: four all-pass stages (x1, y1), coefficient, feedback.
    ph: [(f32, f32); 4],
    ph_g: f32,
    ph_last: f32,
    /// Glide: semitones still to slide (decays to 0).
    glide: f32,
    rng: Rng,
    filt: [Svf; 2],
    body: BiquadState,
    notch: BiquadState,
    g: f32,
    k: f32,
    /// Smoothed output gain and cutoff (click-free parameter changes).
    gain: f32,
    cutoff: f32,
    dc_x: f32,
    dc_y: f32,
    /// Fade-out gain for click-free voice stealing (1 = not fading).
    fade: f32,
    pending: Option<Start>,
}

impl BVoice {
    fn new(seed: u32) -> Self {
        Self {
            active: false,
            gate: false,
            slot: 0,
            part: 0,
            note: 60,
            velocity: 1.0,
            age: 0,
            t: 0.0,
            released: -1.0,
            amp_stage: AmpStage::Idle,
            release_from: 0.0,
            amp: 0.0,
            phase: 0.0,
            sub_phase: 0.0,
            mod_phase: 0.0,
            tr_phase: 0.0,
            tr_lp: 0.0,
            osc2_phase: 0.0,
            vib_phase: 0.0,
            flfo_phase: 0.0,
            ph_phase: 0.0,
            ph: [(0.0, 0.0); 4],
            ph_g: 0.0,
            ph_last: 0.0,
            glide: 0.0,
            rng: Rng::new(seed),
            filt: [Svf::default(); 2],
            body: BiquadState::default(),
            notch: BiquadState::default(),
            g: 0.1,
            k: 2.0,
            gain: 0.0,
            cutoff: 0.0,
            dc_x: 0.0,
            dc_y: 0.0,
            fade: 1.0,
            pending: None,
        }
    }

    fn start(&mut self, s: Start, params: &Params) {
        self.active = true;
        self.gate = true;
        self.slot = s.slot;
        self.part = s.part;
        self.note = s.note;
        self.velocity = s.velocity;
        self.t = 0.0;
        self.released = -1.0;
        self.amp_stage = AmpStage::Held;
        self.amp = 0.0;
        self.phase = params[p::PHASE];
        self.sub_phase = params[p::PHASE] * 0.5;
        self.mod_phase = 0.0;
        self.tr_phase = 0.0;
        self.tr_lp = 0.0;
        self.osc2_phase = params[p::PHASE] + 0.25;
        self.vib_phase = 0.0;
        self.flfo_phase = 0.0;
        self.ph_phase = 0.0;
        self.ph = [(0.0, 0.0); 4];
        self.ph_last = 0.0;
        self.glide = s.glide_from;
        self.filt = [Svf::default(); 2];
        self.body = BiquadState::default();
        self.notch = BiquadState::default();
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.fade = 1.0;
        self.pending = None;
        self.gain = -1.0; // set on the first sample
        self.cutoff = 0.0;
    }

    fn release(&mut self) {
        self.gate = false;
        if self.amp_stage == AmpStage::Held {
            self.amp_stage = AmpStage::Release;
            self.released = self.t;
            self.release_from = self.amp;
        }
    }
}

/// Per-slot coefficients, recomputed every block from the slot's
/// parameters (so edits apply at once).
#[derive(Clone, Copy, Debug, Default)]
struct SlotCoefs {
    body: Biquad,
    notch: Biquad,
    /// Smoothed body/notch settings: [freq, q, gain, notch freq, depth].
    eq: [f32; 5],
    ready: bool,
}

/// A gentle RMS compressor per slot.
#[derive(Clone, Copy, Debug, Default)]
struct Comp {
    env: f32,
}

pub struct BoingSynth {
    sample_rate: f32,
    pub params: [Params; SLOTS],
    voices: [BVoice; VOICES],
    coefs: [SlotCoefs; SLOTS],
    /// One mix bus per (slot, route) "lane"; see [`ROUTES`].
    bus: [[[f32; 2]; MAX_BLOCK]; LANES],
    comp: [Comp; LANES],
    used: [bool; SLOTS],
    lane_used: [bool; LANES],
    /// Last note played on each part (for glide).
    last_note: [f32; 32],
}

/// Output buses the engine can route a part to (the mix, then one per loop
/// layer with FX on).
pub const ROUTES: usize = 9;
const LANES: usize = SLOTS * ROUTES;

impl BoingSynth {
    pub fn new(sample_rate: f32) -> Box<Self> {
        let mut params = [GHANAPIANO; SLOTS];
        for (i, slot) in params.iter_mut().enumerate() {
            *slot = slot_base(i);
        }
        let mut voices = [BVoice::new(1); VOICES];
        for (i, v) in voices.iter_mut().enumerate() {
            *v = BVoice::new(0x1234_5678 ^ (i as u32).wrapping_mul(0x9E37_79B9));
        }
        Box::new(Self {
            sample_rate,
            params,
            voices,
            coefs: [SlotCoefs::default(); SLOTS],
            bus: [[[0.0; 2]; MAX_BLOCK]; LANES],
            comp: [Comp::default(); LANES],
            used: [false; SLOTS],
            lane_used: [false; LANES],
            last_note: [-1.0; 32],
        })
    }

    pub fn set_param(&mut self, slot: usize, index: usize, value: f32) {
        if slot < SLOTS && index < PARAM_COUNT {
            self.params[slot][index] = clamp_param(index, value);
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    pub fn note_on(&mut self, slot: usize, part: u8, note: u8, velocity: u8, age: u64) {
        let slot = slot.min(SLOTS - 1);
        let last = &mut self.last_note[usize::from(part) % 32];
        let glide_from = if *last >= 0.0 && self.params[slot][p::GLIDE] > 0.001 {
            *last - f32::from(note)
        } else {
            0.0
        };
        *last = f32::from(note);
        let start = Start {
            slot,
            part,
            note,
            velocity: f32::from(velocity.clamp(1, 127)) / 127.0,
            glide_from,
        };
        // A free voice, else the oldest released one, else the oldest.
        let mut best = 0;
        let mut rank = (3u8, u64::MAX);
        for (i, v) in self.voices.iter().enumerate() {
            let r = if !v.active {
                (0, 0)
            } else if !v.gate {
                (1, v.age)
            } else {
                (2, v.age)
            };
            if r < rank {
                rank = r;
                best = i;
            }
        }
        let params = self.params[start.slot];
        let v = &mut self.voices[best];
        v.age = age;
        if v.active {
            // Fade the old note out over ~3 ms, then start the new one.
            v.pending = Some(start);
            v.gate = true;
            v.part = part;
            v.note = note;
        } else {
            v.start(start, &params);
        }
    }

    pub fn note_off(&mut self, part: u8, note: u8) {
        for v in self.voices.iter_mut() {
            if v.active && v.gate && v.part == part && v.note == note {
                if let Some(pending) = v.pending.as_mut() {
                    // Released while the stolen voice fades: start, then release.
                    let _ = pending;
                    v.gate = false;
                } else {
                    v.release();
                }
            }
        }
    }

    pub fn release_part(&mut self, part: u8) {
        for v in self.voices.iter_mut() {
            if v.active && v.part == part {
                v.release();
            }
        }
    }

    pub fn kill_all(&mut self) {
        for v in self.voices.iter_mut() {
            if v.active {
                v.pending = None;
                v.fade = v.fade.min(0.999);
            }
        }
    }

    /// Render `n` frames and add them to the buses. `route(part)` picks
    /// the bus (index into `buses`, below [`ROUTES`]), `macros(part)` gives
    /// each part's mix settings; `pitch` is a global pitch offset (Drag).
    pub fn render(
        &mut self,
        n: usize,
        buses: &mut [Buses],
        route: impl Fn(u8) -> usize,
        pitch: f32,
        macros: impl Fn(u8) -> Macros,
    ) {
        let n = n.min(MAX_BLOCK);
        let sr = self.sample_rate;
        self.used = [false; SLOTS];
        self.lane_used = [false; LANES];
        for v in self.voices.iter() {
            if v.active {
                self.used[v.slot] = true;
                let lane = v.slot * ROUTES + route(v.part).min(ROUTES - 1);
                if !self.lane_used[lane] {
                    self.lane_used[lane] = true;
                    self.bus[lane][..n].fill([0.0; 2]);
                }
            }
        }
        for s in 0..SLOTS {
            if !self.used[s] {
                continue;
            }
            let pr = &self.params[s];
            let target = [
                pr[p::BODY_FREQ].ln(),
                pr[p::BODY_Q].ln(),
                pr[p::BODY_GAIN],
                pr[p::NOTCH_FREQ].ln(),
                pr[p::NOTCH_DEPTH],
            ];
            let c = &mut self.coefs[s];
            if !c.ready {
                c.eq = target;
                c.ready = true;
            }
            // ~5 ms smoothing of the resonance settings.
            let k = 1.0 - (-(n as f32) / (0.005 * sr)).exp();
            for (e, t) in c.eq.iter_mut().zip(target) {
                *e += (t - *e) * k;
            }
            c.body = Biquad::peaking(c.eq[0].exp(), c.eq[1].exp(), c.eq[2], sr);
            c.notch = Biquad::peaking(c.eq[3].exp(), 2.5, -c.eq[4], sr);
        }
        let dt_s = 1.0 / sr;
        let fade_step = 1.0 / (0.003 * sr);
        for vi in 0..VOICES {
            if !self.voices[vi].active {
                continue;
            }
            let slot = self.voices[vi].slot;
            let pr = self.params[slot];
            let c = self.coefs[slot];
            let m = macros(self.voices[vi].part);
            let lane = slot * ROUTES + route(self.voices[vi].part).min(ROUTES - 1);
            let v = &mut self.voices[vi];
            let pan = m.pan.clamp(-1.0, 1.0);
            let (pl, prr) = (
                ((pan + 1.0) * PI * 0.25).cos(),
                ((pan + 1.0) * PI * 0.25).sin(),
            );
            let vel_gain = 1.0 - pr[p::VELOCITY] * (1.0 - v.velocity);
            let gain_target = vel_gain * pr[p::VOLUME] * m.gain * 0.85;
            if v.gain < 0.0 {
                v.gain = gain_target;
            }
            let gain_k = 1.0 - (-1.0 / (0.004 * sr)).exp();
            let wave = pr[p::WAVE] as u8;
            let res_k = dsp::svf_k(pr[p::F_RES]);
            let glide_k = if pr[p::GLIDE] > 0.001 {
                (-1.0 / (pr[p::GLIDE] * sr)).exp()
            } else {
                0.0
            };
            let osc2_ratio = (pr[p::OSC2_DETUNE] / 1200.0 + (pr[p::OSC2_OCT] - 1.0)).exp2();
            let vib_inc = pr[p::VIB_RATE] / sr;
            let flfo_inc = pr[p::F_LFO_RATE] / sr;
            let ph_inc = pr[p::PHASER_RATE] / sr;
            for i in 0..n {
                // ---- pitch and control (filter coefficients every 8 samples)
                let offset = pitch_offset(&pr, v.t, v.released);
                // Vibrato fades in over 0.4 s, like a player's.
                let vib = if pr[p::VIB_DEPTH] > 0.0 {
                    pr[p::VIB_DEPTH] * (v.t / 0.4).min(1.0) * dsp::sine(v.vib_phase)
                } else {
                    0.0
                };
                v.vib_phase = (v.vib_phase + vib_inc).fract();
                v.flfo_phase = (v.flfo_phase + flfo_inc).fract();
                v.ph_phase = (v.ph_phase + ph_inc).fract();
                v.glide *= glide_k;
                let note = f32::from(v.note) + pr[p::TUNE] + offset + pitch + vib + v.glide;
                let hz = dsp::midi_to_hz(note);
                let dt = (hz / sr).min(0.45);
                if i % 8 == 0 || v.t == 0.0 {
                    let fenv = (-6.907_755 * v.t / pr[p::F_DECAY].max(1.0e-3)).exp();
                    let track = pr[p::F_TRACK] * (note - 60.0) / 12.0;
                    let lfo = pr[p::F_LFO] * dsp::sine(v.flfo_phase);
                    let cutoff =
                        (pr[p::F_CUTOFF] * (pr[p::F_ENV] * fenv + track + lfo).exp2()).ln();
                    if pr[p::PHASER] > 0.0 {
                        // All-pass corner sweeping ~250 Hz .. 3.5 kHz.
                        let fc = 250.0 * 14.0f32.powf(0.5 + 0.5 * dsp::sine(v.ph_phase));
                        let t = (PI * fc / sr).tan();
                        v.ph_g = (1.0 - t) / (1.0 + t);
                    }
                    // The envelope moves the cutoff at once; knob changes glide.
                    v.cutoff = if v.cutoff == 0.0 {
                        cutoff
                    } else {
                        v.cutoff + (cutoff - v.cutoff) * 0.35
                    };
                    v.g = dsp::svf_g(v.cutoff.exp(), sr);
                    v.k = res_k;
                }
                // ---- oscillators
                let fm_env = pr[p::FM_SUSTAIN]
                    + (1.0 - pr[p::FM_SUSTAIN])
                        * (-6.907_755 * v.t / pr[p::FM_DECAY].max(1.0e-3)).exp();
                let index = pr[p::FM_AMOUNT] * fm_env * (0.5 + 0.5 * v.velocity);
                let modv = if pr[p::FM_WAVE] < 0.5 {
                    dsp::sine(v.mod_phase)
                } else {
                    dsp::triangle(v.mod_phase)
                };
                let pm = index * modv / TAU;
                let ph = (v.phase + pm).rem_euclid(1.0);
                let carrier = match wave {
                    0 => dsp::sine(ph),
                    1 => dsp::triangle(ph),
                    // Falling saw: its fundamental is in phase with the
                    // sine layer (a rising saw would cancel it).
                    2 => -dsp::saw(ph, dt),
                    _ => dsp::pulse(ph, dt, 0.5),
                };
                let sine_layer = dsp::sine(v.phase);
                // Sine sub, or a square an octave down (as on 80s
                // polysynths' sub oscillators).
                let sub = if pr[p::SUB_WAVE] >= 0.5 {
                    dsp::pulse(v.sub_phase, dt * 0.5, 0.5)
                } else {
                    dsp::sine(v.sub_phase)
                };
                let mut osc =
                    pr[p::OSC_LEVEL] * carrier + pr[p::SINE] * sine_layer + pr[p::SUB] * sub;
                if pr[p::OSC2_LEVEL] > 0.0 {
                    let dt2 = (dt * osc2_ratio).min(0.45);
                    let ph2 = v.osc2_phase;
                    let second = match wave {
                        0 => dsp::sine(ph2),
                        1 => dsp::triangle(ph2),
                        2 => -dsp::saw(ph2, dt2),
                        _ => dsp::pulse(ph2, dt2, 0.5),
                    };
                    osc += pr[p::OSC2_LEVEL] * second;
                    v.osc2_phase += dt2;
                    if v.osc2_phase >= 1.0 {
                        v.osc2_phase -= 1.0;
                    }
                }
                v.phase += dt;
                if v.phase >= 1.0 {
                    v.phase -= 1.0;
                }
                v.sub_phase += dt * 0.5;
                if v.sub_phase >= 1.0 {
                    v.sub_phase -= 1.0;
                }
                v.mod_phase += (dt * pr[p::FM_RATIO]).min(0.45);
                if v.mod_phase >= 1.0 {
                    v.mod_phase -= 1.0;
                }

                // ---- filter, body, notch
                let a = v.filt[0].step(osc, v.g, v.k);
                let mut x = match pr[p::F_MODE] as u8 {
                    0 => v.filt[1].step(a.lp, v.g, core::f32::consts::SQRT_2).lp,
                    1 => a.bp * v.k,
                    _ => a.hp,
                };
                if pr[p::BODY_GAIN].abs() > 0.05 {
                    x = v.body.step(&c.body, x);
                }
                if pr[p::NOTCH_DEPTH] > 0.05 {
                    x = v.notch.step(&c.notch, x);
                }

                // ---- amplitude envelope
                let target = match v.amp_stage {
                    AmpStage::Held => amp_held(&pr, v.t),
                    AmpStage::Release => v.release_from * release_shape(&pr, v.t - v.released),
                    AmpStage::Idle => 0.0,
                };
                // A tiny smoothing keeps parameter jumps click-free.
                v.amp += (target - v.amp) * 0.03;
                let mut y = x * v.amp;

                // ---- transient
                if pr[p::T_LEVEL] > 0.0 && v.t < pr[p::T_DECAY] * 8.0 {
                    let env = (-6.907_755 * v.t / pr[p::T_DECAY].max(1.0e-4)).exp();
                    let click = dsp::sine(v.tr_phase);
                    v.tr_phase += (pr[p::T_PITCH] * (1.0 + 2.0 * env) / sr).min(0.45);
                    if v.tr_phase >= 1.0 {
                        v.tr_phase -= 1.0;
                    }
                    let a_lp = 1.0 - (-TAU * pr[p::T_TONE] / sr).exp();
                    v.tr_lp += (v.rng.bipolar() - v.tr_lp) * a_lp;
                    let noise = pr[p::T_NOISE];
                    y += pr[p::T_LEVEL] * env * ((1.0 - noise) * click + noise * v.tr_lp * 2.0);
                }

                // ---- saturation, distortion, soft clip
                if pr[p::DRIVE] > 0.0 {
                    let d = 1.0 + pr[p::DRIVE] * 6.0;
                    y = (y * d).tanh() / d.sqrt();
                }
                if pr[p::DIST] > 0.0 {
                    let d = 1.0 + pr[p::DIST] * 30.0;
                    let hard = (y * d).clamp(-1.0, 1.0);
                    y += (hard * 0.5 - y) * pr[p::DIST];
                }
                if pr[p::CLIP] > 0.0 {
                    let d = 1.0 + pr[p::CLIP] * 2.0;
                    y = dsp::soft_sat(y * d) / d.powf(0.6);
                }
                // ---- phaser: four swept all-pass stages mixed with the dry
                // signal make moving notches; a little feedback deepens them.
                if pr[p::PHASER] > 0.0 {
                    let g = v.ph_g;
                    let mut a = y + 0.4 * pr[p::PHASER] * v.ph_last;
                    for st in v.ph.iter_mut() {
                        let out = -g * a + st.0 + g * st.1;
                        st.0 = a;
                        st.1 = flush(out);
                        a = out;
                    }
                    v.ph_last = a;
                    y = (y + a * pr[p::PHASER]) / (1.0 + 0.5 * pr[p::PHASER]);
                }
                // ---- DC blocker (~10 Hz)
                let hp = y - v.dc_x + 0.9987 * v.dc_y;
                v.dc_x = y;
                v.dc_y = flush(hp);
                v.gain += (gain_target - v.gain) * gain_k;
                let mut out = hp * v.gain;

                // ---- voice stealing fade
                if v.fade < 1.0 || v.pending.is_some() {
                    v.fade -= fade_step;
                    if v.fade <= 0.0 {
                        out = 0.0;
                        if let Some(start) = v.pending.take() {
                            let gate = v.gate;
                            v.start(start, &self.params[start.slot]);
                            if !gate {
                                v.release();
                            }
                        } else {
                            v.active = false;
                        }
                    } else {
                        out *= v.fade;
                    }
                }
                let bus = &mut self.bus[lane][i];
                bus[0] += out * pl;
                bus[1] += out * prr;
                v.t += dt_s;
                if !v.active {
                    break;
                }
            }
            // Finished: envelope silent and the transient gone.
            if v.active && v.pending.is_none() && v.t > 0.02 {
                let done = match v.amp_stage {
                    AmpStage::Held => {
                        pr[p::A_SUSTAIN] < 1.0e-4 && v.t > pr[p::A_ATTACK] + pr[p::A_DECAY] * 1.6
                    }
                    AmpStage::Release => v.t - v.released > pr[p::A_RELEASE] * 1.6,
                    AmpStage::Idle => true,
                };
                if done && v.amp < 1.0e-4 {
                    v.active = false;
                }
            }
            for s in v.filt.iter_mut() {
                s.flush();
            }
        }

        // ---- per-slot compression and sends
        for lane in 0..LANES {
            if !self.lane_used[lane] {
                continue;
            }
            let (s, r) = (lane / ROUTES, lane % ROUTES);
            let Some(buses) = buses.get_mut(r) else {
                continue;
            };
            let pr = &self.params[s];
            let amount = pr[p::COMP];
            let threshold = 0.5 - 0.42 * amount; // ~ -6 .. -22 dBFS
            let ratio = 1.0 + 5.0 * amount;
            let makeup = 1.0 + amount * 1.2;
            let att = 1.0 - (-1.0 / (0.004 * sr)).exp();
            let rel = 1.0 - (-1.0 / (0.12 * sr)).exp();
            let comp = &mut self.comp[lane];
            for i in 0..n {
                let [l, r] = self.bus[lane][i];
                let mut g = 1.0;
                if amount > 0.0 {
                    let lvl = l.abs().max(r.abs());
                    let k = if lvl > comp.env { att } else { rel };
                    comp.env = flush(comp.env + (lvl - comp.env) * k);
                    if comp.env > threshold {
                        let over = comp.env / threshold;
                        g = over.powf(1.0 / ratio - 1.0);
                    }
                    g *= makeup;
                }
                let (l, r) = (l * g, r * g);
                buses.dry[i][0] += l;
                buses.dry[i][1] += r;
                buses.reverb[i][0] += l * pr[p::REVERB];
                buses.reverb[i][1] += r * pr[p::REVERB];
                buses.delay[i][0] += l * pr[p::DELAY];
                buses.delay[i][1] += r * pr[p::DELAY];
                buses.chorus[i][0] += l * pr[p::CHORUS];
                buses.chorus[i][1] += r * pr[p::CHORUS];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_in_range() {
        for (i, f) in FACTORY.iter().enumerate() {
            let slot = factory_slot(i);
            assert_eq!(factory_of(slot).map(|g| g.name), Some(f.name));
            assert!(!USER_SLOTS.contains(&slot), "{}", f.name);
            let v = slot_base(slot);
            for (k, d) in PARAMS.iter().enumerate() {
                assert!(v[k] >= d.min && v[k] <= d.max, "{} {}", f.name, d.key);
            }
        }
        // Every slot is either a factory preset or a user slot.
        for slot in 0..SLOTS {
            assert!(
                factory_of(slot).is_some() != USER_SLOTS.contains(&slot),
                "{slot}"
            );
        }
        // Every built-in synth sound converts to valid settings.
        for pr in crate::presets::PRESETS.iter() {
            let v = from_preset(pr);
            for (k, d) in PARAMS.iter().enumerate() {
                assert!(v[k] >= d.min && v[k] <= d.max, "{} {}", pr.name, d.key);
            }
        }
        let keys: Vec<&str> = PARAMS.iter().map(|d| d.key).collect();
        for (i, k) in keys.iter().enumerate() {
            assert!(!keys[i + 1..].contains(k), "duplicate key {k}");
        }
    }

    #[test]
    fn pitch_envelope_rises_and_releases() {
        let v = GHANAPIANO;
        assert!(pitch_offset(&v, 0.0, -1.0).abs() < 1e-3);
        let mid = pitch_offset(&v, 0.13, -1.0);
        assert!((mid - 6.0).abs() < 0.2, "{mid}");
        assert!((pitch_offset(&v, 0.4, -1.0) - 12.0).abs() < 1e-3);
        assert!(pitch_offset(&v, 1.0, 0.4) < 0.01, "released back to 0");
        assert!((amp_held(&v, v[p::A_ATTACK]) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn glide_slides_and_classic_sounds_play() {
        let mut synth = BoingSynth::new(48_000.0);
        let mut buses = vec![Buses::new(); ROUTES];
        let mono_lead = factory_slot(FACTORY.iter().position(|f| f.name == "Mono Lead").unwrap());
        synth.note_on(mono_lead, 0, 60, 100, 1);
        synth.note_off(0, 60);
        synth.note_on(mono_lead, 0, 67, 100, 2);
        // The second note starts 7 semitones away and slides there.
        let v = synth.voices.iter().find(|v| v.active && v.gate).unwrap();
        assert!(v.glide < -6.9 || v.pending.is_some_and(|s| s.glide_from < -6.9));
        let mut peak = 0.0f32;
        for _ in 0..3000 {
            for b in buses.iter_mut() {
                b.clear();
            }
            synth.render(16, &mut buses, |_| 0, 0.0, |_| Macros::NEUTRAL);
            for f in &buses[0].dry[..16] {
                assert!(f[0].is_finite());
                peak = peak.max(f[0].abs());
            }
        }
        assert!(peak > 0.01 && peak < 2.0, "{peak}");
    }
}
