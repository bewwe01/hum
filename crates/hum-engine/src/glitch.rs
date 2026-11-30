//! Stutter and tape stop: performance effects on the whole mix.
//!
//! All buffers are allocated in `new`; `process` is real-time safe.

// Stereo loops index several per-channel arrays at once.
#![allow(clippy::needless_range_loop)]

/// Seconds of the mix kept for the tape stop.
const HISTORY: f32 = 2.0;
/// Longest stutter slice (a quarter note at 60 BPM).
const MAX_SLICE: f32 = 1.0;
/// How long the tape takes to wind down.
const STOP_TIME: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Live,
    /// Repeating `len` samples of `slice`.
    Stutter {
        len: usize,
        pos: usize,
    },
    /// Reading the history at a falling speed.
    TapeStop {
        read: f64,
        rate: f64,
    },
}

/// Replaces the mix with a repeating slice (stutter) or a slowing copy of
/// it (tape stop) while the engine keeps time underneath.
pub struct Glitch {
    sample_rate: f32,
    history: [Vec<f32>; 2],
    write: usize,
    slice: [Vec<f32>; 2],
    mode: Mode,
    /// 0 = live, 1 = glitched (smoothed, for click-free changes).
    mix: f32,
    /// Last glitched frame, held while fading back to live.
    last: [f32; 2],
}

impl Glitch {
    pub fn new(sample_rate: f32) -> Self {
        let h = (HISTORY * sample_rate) as usize;
        let s = (MAX_SLICE * sample_rate) as usize;
        Self {
            sample_rate,
            history: [vec![0.0; h], vec![0.0; h]],
            write: 0,
            slice: [vec![0.0; s], vec![0.0; s]],
            mode: Mode::Live,
            mix: 0.0,
            last: [0.0; 2],
        }
    }

    pub fn is_live(&self) -> bool {
        self.mode == Mode::Live && self.mix <= 0.0
    }

    /// Start repeating the last `seconds` of the mix (0 stops).
    pub fn stutter(&mut self, seconds: f32) {
        if seconds <= 0.0 {
            if matches!(self.mode, Mode::Stutter { .. }) {
                self.mode = Mode::Live;
            }
            return;
        }
        let len = ((seconds * self.sample_rate) as usize).clamp(64, self.slice[0].len());
        let h = self.history[0].len();
        for ch in 0..2 {
            for i in 0..len {
                self.slice[ch][i] = self.history[ch][(self.write + h - len + i) % h];
            }
        }
        self.mode = Mode::Stutter { len, pos: 0 };
    }

    pub fn tape_stop(&mut self, on: bool) {
        if on {
            let h = self.history[0].len();
            self.mode = Mode::TapeStop {
                read: ((self.write + h - 1) % h) as f64,
                rate: 1.0,
            };
        } else if matches!(self.mode, Mode::TapeStop { .. }) {
            self.mode = Mode::Live;
        }
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let h = self.history[0].len();
        self.history[0][self.write] = input[0];
        self.history[1][self.write] = input[1];
        self.write = (self.write + 1) % h;

        let fade = 1.0 / (0.004 * self.sample_rate);
        let wet = match &mut self.mode {
            Mode::Live => None,
            Mode::Stutter { len, pos } => {
                // A 2 ms fade at both ends of the slice keeps it click-free.
                let edge = (0.002 * self.sample_rate).max(1.0);
                let i = *pos;
                let g = (i as f32 / edge).min((*len - i) as f32 / edge).min(1.0);
                let out = [self.slice[0][i] * g, self.slice[1][i] * g];
                *pos = (i + 1) % *len;
                Some(out)
            }
            Mode::TapeStop { read, rate } => {
                let r = *read;
                let i0 = r as usize % h;
                let i1 = (i0 + 1) % h;
                let frac = r.fract() as f32;
                let g = (*rate as f32).sqrt();
                let out = [
                    (self.history[0][i0] + (self.history[0][i1] - self.history[0][i0]) * frac) * g,
                    (self.history[1][i0] + (self.history[1][i1] - self.history[1][i0]) * frac) * g,
                ];
                *read = (r + *rate) % h as f64;
                *rate = (*rate - 1.0 / f64::from(STOP_TIME * self.sample_rate)).max(0.0);
                Some(out)
            }
        };
        match wet {
            Some(w) => {
                self.mix = (self.mix + fade).min(1.0);
                self.last = w;
            }
            None => {
                self.mix = (self.mix - fade).max(0.0);
                self.last = [self.last[0] * 0.999, self.last[1] * 0.999];
            }
        }
        let w = self.last;
        [
            input[0] + (w[0] - input[0]) * self.mix,
            input[1] + (w[1] - input[1]) * self.mix,
        ]
    }
}
