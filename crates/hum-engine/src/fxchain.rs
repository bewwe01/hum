//! FX: a chain of ten effects with an amount (0..1, 0 = off) each. One
//! chain runs on the whole mix (slot 0) and one on each loop layer.
//!
//! Order: Muffle (low-pass) -> Distortion -> Crush -> Tape -> Chorus ->
//! Chop (1/16 gate) -> Echo -> Pump. Space and Shimmer are reverb sends:
//! the chain returns them for the shared reverb.
//!
//! Every buffer is allocated in `new`; `process` is real-time safe.

// Stereo loops index several per-channel arrays at once.
#![allow(clippy::needless_range_loop)]

use std::f32::consts::{PI, TAU};

use crate::dsp::flush;

/// What an effect is called and does (for the UI).
#[derive(Clone, Copy, Debug)]
pub struct FxInfo {
    /// Stable key for saved settings.
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Amount used when the effect is first switched on.
    pub default: f32,
}

pub const DRIVE: usize = 0;
pub const CRUSH: usize = 1;
pub const TAPE: usize = 2;
pub const MUFFLE: usize = 3;
pub const CHORUS: usize = 4;
pub const CHOP: usize = 5;
pub const ECHO: usize = 6;
pub const SPACE: usize = 7;
pub const SHIMMER: usize = 8;
pub const PUMP: usize = 9;
pub const COUNT: usize = 10;

pub const FX: [FxInfo; COUNT] = [
    FxInfo {
        key: "drive",
        name: "Distortion",
        about: "Warm to wrecked",
        default: 0.35,
    },
    FxInfo {
        key: "crush",
        name: "Crush",
        about: "Lo-fi 8-bit grit",
        default: 0.3,
    },
    FxInfo {
        key: "tape",
        name: "Tape",
        about: "Wobble, hiss, crackle",
        default: 0.5,
    },
    FxInfo {
        key: "muffle",
        name: "Muffle",
        about: "Dark, through a wall",
        default: 0.5,
    },
    FxInfo {
        key: "chorus",
        name: "Chorus",
        about: "Thick and wide",
        default: 0.5,
    },
    FxInfo {
        key: "chop",
        name: "Chop",
        about: "Gates on every 1/16",
        default: 0.6,
    },
    FxInfo {
        key: "echo",
        name: "Echo",
        about: "Dotted 1/8 repeats",
        default: 0.4,
    },
    FxInfo {
        key: "space",
        name: "Space",
        about: "A big room",
        default: 0.5,
    },
    FxInfo {
        key: "shimmer",
        name: "Shimmer",
        about: "Glassy, an octave up",
        default: 0.5,
    },
    FxInfo {
        key: "pump",
        name: "Pump",
        about: "Ducks on every beat",
        default: 0.4,
    },
];

/// Amounts for every effect, 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxAmounts(pub [f32; COUNT]);

impl FxAmounts {
    /// "Haunted": tape, shimmer and a little of everything dark.
    pub const HAUNTED: FxAmounts = {
        let mut a = [0.0; COUNT];
        a[DRIVE] = 0.35;
        a[CRUSH] = 0.2;
        a[TAPE] = 0.5;
        a[SHIMMER] = 0.6;
        a[PUMP] = 0.3;
        FxAmounts(a)
    };

    pub fn is_off(&self) -> bool {
        self.0.iter().all(|&a| a <= 0.0)
    }
}

/// Base delay of the tape path (seconds) and its wobble depths.
const TAPE_DELAY: f32 = 0.008;
const WOW_DEPTH: f32 = 0.0035;
const WOW_HZ: f32 = 0.55;
const FLUTTER_DEPTH: f32 = 0.00025;
const FLUTTER_HZ: f32 = 6.5;
/// Octave-up pitch shifter window (seconds).
const SHIFT_WINDOW: f32 = 0.045;
/// Chorus delay line (seconds).
const CHORUS_MAX: f32 = 0.03;
/// Longest echo: a dotted eighth at the slowest tempo (60 BPM) is 0.75 s.
const ECHO_MAX: f32 = 0.8;

/// A stereo delay line.
struct Line {
    buf: [Vec<f32>; 2],
    pos: usize,
}

impl Line {
    fn new(seconds: f32, sample_rate: f32) -> Self {
        let len = (seconds * sample_rate) as usize + 8;
        Self {
            buf: [vec![0.0; len], vec![0.0; len]],
            pos: 0,
        }
    }

    fn len(&self) -> usize {
        self.buf[0].len()
    }

    fn write(&mut self, x: [f32; 2]) {
        self.buf[0][self.pos] = flush(x[0]);
        self.buf[1][self.pos] = flush(x[1]);
    }

    fn advance(&mut self) {
        self.pos = (self.pos + 1) % self.len();
    }

    /// Read `delay` samples back (fractional), on one channel.
    fn read(&self, ch: usize, delay: f32) -> f32 {
        let len = self.len();
        let delay = delay.clamp(1.0, (len - 2) as f32);
        let read = self.pos as f32 + len as f32 - delay;
        let i0 = read as usize % len;
        let i1 = (i0 + 1) % len;
        let b = &self.buf[ch];
        b[i0] + (b[i1] - b[i0]) * read.fract()
    }
}

/// The time base the beat-synced effects follow.
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    /// Position within the current beat, 0..1.
    pub phase: f32,
    /// Samples per beat.
    pub samples: f32,
}

pub struct FxChain {
    sample_rate: f32,
    /// Smoothed amounts (follow the targets set with `set`).
    now: [f32; COUNT],
    target: [f32; COUNT],
    rng: u32,

    // Muffle: two one-pole low-passes per channel (12 dB/oct).
    lp: [[f32; 2]; 2],
    // Distortion tone filter.
    tone: [f32; 2],
    // Crush sample-and-hold.
    held: [f32; 2],
    hold_phase: f32,
    // Tape.
    tape: Line,
    wow: f32,
    flutter: f32,
    tape_mix: f32,
    tape_lp: [f32; 2],
    hiss_lp: f32,
    crackle: f32,
    // Chorus.
    chorus: Line,
    chorus_lfo: f32,
    // Chop gain (smoothed).
    chop_gain: f32,
    // Echo.
    echo: Line,
    // Shimmer pitch shifter.
    shift: Line,
    shift_phase: f32,
    // Pump gain (smoothed).
    pump_gain: f32,
}

impl FxChain {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            now: [0.0; COUNT],
            target: [0.0; COUNT],
            rng: 0x1234_5678,
            lp: [[0.0; 2]; 2],
            tone: [0.0; 2],
            held: [0.0; 2],
            hold_phase: 0.0,
            tape: Line::new(TAPE_DELAY + WOW_DEPTH + FLUTTER_DEPTH, sample_rate),
            wow: 0.0,
            flutter: 0.0,
            tape_mix: 0.0,
            tape_lp: [0.0; 2],
            hiss_lp: 0.0,
            crackle: 0.0,
            chorus: Line::new(CHORUS_MAX, sample_rate),
            chorus_lfo: 0.0,
            chop_gain: 1.0,
            echo: Line::new(ECHO_MAX, sample_rate),
            shift: Line::new(SHIFT_WINDOW, sample_rate),
            shift_phase: 0.0,
            pump_gain: 1.0,
        }
    }

    /// Set one effect's amount (0 = off). Changes glide; no clicks.
    pub fn set(&mut self, fx: usize, amount: f32) {
        if fx < COUNT {
            self.target[fx] = amount.clamp(0.0, 1.0);
        }
    }

    pub fn set_all(&mut self, a: &FxAmounts) {
        for (fx, &v) in a.0.iter().enumerate() {
            self.set(fx, v);
        }
    }

    pub fn targets(&self) -> FxAmounts {
        FxAmounts(self.target)
    }

    /// The smoothed amount of one effect.
    pub fn amount(&self, fx: usize) -> f32 {
        self.now[fx]
    }

    /// True while any effect is on or still fading out.
    pub fn active(&self) -> bool {
        self.target.iter().any(|&t| t > 0.0) || self.now.iter().any(|&a| a > 1.0e-4)
    }

    /// Move the amounts towards their targets (once per block).
    pub fn glide(&mut self, coef: f32) {
        for (n, &t) in self.now.iter_mut().zip(self.target.iter()) {
            *n += (t - *n) * coef;
            if t == 0.0 && *n < 1.0e-4 {
                *n = 0.0;
            }
        }
    }

    #[inline]
    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Octave-up copy of `input` (two crossfaded read heads sweeping the
    /// window twice as fast as the write head).
    #[inline]
    pub fn octave_up(&mut self, input: [f32; 2], amount: f32) -> [f32; 2] {
        self.shift.write(input);
        if amount <= 0.0 {
            self.shift.advance();
            return [0.0; 2];
        }
        let window = (self.shift.len() - 4) as f32;
        let mut out = [0.0f32; 2];
        for k in 0..2 {
            let phase = (self.shift_phase + 0.5 * k as f32).fract();
            let gain = (PI * phase).sin();
            for (ch, o) in out.iter_mut().enumerate() {
                *o += self.shift.read(ch, window * (1.0 - phase) + 1.0) * gain;
            }
        }
        self.shift_phase = (self.shift_phase + 1.0 / window).fract();
        self.shift.advance();
        [out[0] * 0.7, out[1] * 0.7]
    }

    /// Process one frame. Returns the output and the reverb send (Space;
    /// plus Shimmer when `shimmer_send` is true; the mix chain does its
    /// shimmer inside the reverb's feedback instead).
    #[inline]
    pub fn process(
        &mut self,
        input: [f32; 2],
        beat: Beat,
        shimmer_send: bool,
    ) -> ([f32; 2], [f32; 2]) {
        let a = self.now;
        let sr = self.sample_rate;
        let mut x = input;

        // ---- muffle -----------------------------------------------------------
        if a[MUFFLE] > 0.0 {
            let cutoff = 18_000.0 * (250.0f32 / 18_000.0).powf(a[MUFFLE]);
            let k = 1.0 - (-TAU * cutoff / sr).exp();
            for ch in 0..2 {
                self.lp[0][ch] = flush(self.lp[0][ch] + (x[ch] - self.lp[0][ch]) * k);
                self.lp[1][ch] = flush(self.lp[1][ch] + (self.lp[0][ch] - self.lp[1][ch]) * k);
                // A touch of gain back: low-passing makes things quieter.
                let wet = self.lp[1][ch] * (1.0 + 0.4 * a[MUFFLE]);
                x[ch] += (wet - x[ch]) * (a[MUFFLE] * 6.0).min(1.0);
            }
        }

        // ---- distortion ---------------------------------------------------------
        if a[DRIVE] > 0.0 {
            let d = a[DRIVE];
            let pre = 1.0 + d * 24.0;
            let comp = 1.0 / (1.0 + d * 4.0);
            let mix = (d * 4.0).min(1.0);
            // The tone darkens as the drive goes up (tames the fizz).
            let cutoff = 12_000.0 - 7_000.0 * d;
            let k = 1.0 - (-TAU * cutoff / sr).exp();
            for ch in 0..2 {
                let shaped = (x[ch] * pre).tanh() * comp;
                self.tone[ch] = flush(self.tone[ch] + (shaped - self.tone[ch]) * k);
                x[ch] += (self.tone[ch] - x[ch]) * mix;
            }
        }

        // ---- crush ----------------------------------------------------------------
        if a[CRUSH] > 0.0 {
            let c = a[CRUSH];
            let steps = 2.0f32.powf(15.0 - c * 12.0);
            // Hold each sample for up to ~10 samples (lower sample rate).
            let hold = 1.0 + c * c * 9.0;
            self.hold_phase += 1.0;
            if self.hold_phase >= hold {
                self.hold_phase -= hold;
                for ch in 0..2 {
                    self.held[ch] = (x[ch] * steps).round() / steps;
                }
            }
            let mix = (c * 4.0).min(1.0);
            for ch in 0..2 {
                x[ch] += (self.held[ch] - x[ch]) * mix;
            }
        }

        // ---- tape -------------------------------------------------------------------
        self.tape.write(x);
        let target = if a[TAPE] > 0.0 { 1.0 } else { 0.0 };
        self.tape_mix += (target - self.tape_mix) * (1.0 / (0.03 * sr));
        if self.tape_mix > 1.0e-4 {
            let t = a[TAPE];
            self.wow = (self.wow + WOW_HZ / sr).fract();
            self.flutter = (self.flutter + FLUTTER_HZ / sr).fract();
            let delay = (TAPE_DELAY
                + t * WOW_DEPTH * (TAU * self.wow).sin()
                + t * FLUTTER_DEPTH * (TAU * self.flutter).sin())
                * sr;
            // Worn tape loses its top end.
            let cutoff = 16_000.0 - 9_000.0 * t;
            let k = 1.0 - (-TAU * cutoff / sr).exp();
            let hiss = {
                let n = self.noise();
                self.hiss_lp += (n - self.hiss_lp) * 0.35;
                (n - self.hiss_lp) * 0.006 * t
            };
            // Sparse crackle: a few random clicks per second.
            if self.noise().abs() > 1.0 - 4.0 * t / sr {
                self.crackle = 0.12 * t * self.noise().signum();
            }
            let pop = self.crackle;
            self.crackle *= 0.6;
            for ch in 0..2 {
                let wet = self.tape.read(ch, delay);
                self.tape_lp[ch] = flush(self.tape_lp[ch] + (wet - self.tape_lp[ch]) * k);
                let tape = self.tape_lp[ch] + hiss + pop;
                x[ch] += (tape - x[ch]) * self.tape_mix;
            }
        }
        self.tape.advance();

        // ---- chorus -------------------------------------------------------------------
        self.chorus.write(x);
        if a[CHORUS] > 0.0 {
            let c = a[CHORUS];
            self.chorus_lfo = (self.chorus_lfo + 0.8 / sr).fract();
            let base = 0.012 * sr;
            let depth = 0.004 * sr * c;
            // Opposite modulation left and right makes it wide.
            let s = (TAU * self.chorus_lfo).sin();
            let wet = [
                self.chorus.read(0, base + depth * s),
                self.chorus.read(1, base - depth * s),
            ];
            let mix = 0.6 * c;
            for ch in 0..2 {
                x[ch] = x[ch] * (1.0 - 0.3 * c) + wet[ch] * mix;
            }
        }
        self.chorus.advance();

        // ---- chop ---------------------------------------------------------------------
        let sixteenth = (beat.phase * 4.0).fract();
        let open = if sixteenth < 0.5 { 1.0 } else { 0.0 };
        let target = 1.0 - a[CHOP] * (1.0 - open);
        self.chop_gain += (target - self.chop_gain) * (1.0 / (0.002 * sr));
        x = [x[0] * self.chop_gain, x[1] * self.chop_gain];

        // ---- echo -----------------------------------------------------------------------
        if a[ECHO] > 0.0 {
            let e = a[ECHO];
            let delay = 0.75 * beat.samples;
            let wet = [self.echo.read(0, delay), self.echo.read(1, delay)];
            let fb = 0.25 + 0.45 * e;
            // Cross feedback: the repeats bounce between the sides.
            self.echo.write([x[0] + wet[1] * fb, x[1] + wet[0] * fb]);
            let mix = 0.7 * e;
            x = [x[0] + wet[0] * mix, x[1] + wet[1] * mix];
        } else {
            self.echo.write([0.0; 2]);
        }
        self.echo.advance();

        // ---- pump -------------------------------------------------------------------------
        let duck = 1.0 - beat.phase.clamp(0.0, 1.0);
        let target = 1.0 - a[PUMP] * 0.75 * duck * duck;
        // ~3 ms smoothing: no click when the beat comes round.
        self.pump_gain += (target - self.pump_gain) * (1.0 / (0.003 * sr));
        x = [x[0] * self.pump_gain, x[1] * self.pump_gain];

        // ---- sends ------------------------------------------------------------------------
        let mut send = [x[0] * a[SPACE] * 0.9, x[1] * a[SPACE] * 0.9];
        if shimmer_send {
            let up = self.octave_up(x, a[SHIMMER]);
            send[0] += up[0] * a[SHIMMER] * 1.2;
            send[1] += up[1] * a[SHIMMER] * 1.2;
        }
        (x, send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    const BEAT: Beat = Beat {
        phase: 0.1,
        samples: 24_000.0,
    };

    fn run(chain: &mut FxChain, frames: usize, f: impl Fn(usize) -> f32) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|i| {
                let x = f(i);
                let beat = Beat {
                    phase: (i as f32 / BEAT.samples).fract(),
                    ..BEAT
                };
                chain.process([x, x], beat, true).0
            })
            .collect()
    }

    #[test]
    fn off_is_transparent() {
        let mut c = FxChain::new(SR);
        let out = run(&mut c, 2000, |i| (i as f32 * 0.05).sin() * 0.5);
        for (i, y) in out.iter().enumerate() {
            let x = (i as f32 * 0.05).sin() * 0.5;
            assert!((y[0] - x).abs() < 1.0e-6 && (y[1] - x).abs() < 1.0e-6);
        }
        assert!(!c.active());
    }

    #[test]
    fn every_effect_stays_finite_and_bounded() {
        for fx in 0..COUNT {
            let mut c = FxChain::new(SR);
            c.set(fx, 1.0);
            for _ in 0..200 {
                c.glide(0.5);
            }
            let out = run(&mut c, (SR * 2.0) as usize, |i| {
                ((i as f32 * 0.031).sin() + (i as f32 * 0.0071).sin()) * 0.5
            });
            for y in &out {
                assert!(y[0].is_finite() && y[1].is_finite(), "{}", FX[fx].name);
                assert!(y[0].abs() < 4.0 && y[1].abs() < 4.0, "{}", FX[fx].name);
            }
            // Each effect changes the sound.
            let mut plain = FxChain::new(SR);
            let dry = run(&mut plain, (SR * 2.0) as usize, |i| {
                ((i as f32 * 0.031).sin() + (i as f32 * 0.0071).sin()) * 0.5
            });
            let diff: f32 = out.iter().zip(&dry).map(|(a, b)| (a[0] - b[0]).abs()).sum();
            let sends = matches!(fx, SPACE | SHIMMER);
            assert_eq!(diff > 1.0, !sends, "{} diff {diff}", FX[fx].name);
        }
    }

    #[test]
    fn space_and_shimmer_feed_the_reverb() {
        let mut c = FxChain::new(SR);
        c.set(SPACE, 0.5);
        c.set(SHIMMER, 0.5);
        for _ in 0..200 {
            c.glide(0.5);
        }
        let mut energy = 0.0;
        for i in 0..10_000 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            let (_, send) = c.process([x, x], BEAT, true);
            energy += send[0].abs();
        }
        assert!(energy > 100.0, "{energy}");
    }
}
