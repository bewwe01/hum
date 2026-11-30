# Synth (BOING SYNTH) and the GHANAPIANO preset

> Since 0.8 this instrument is simply called **Synth**. It gained a
> detuned second oscillator, glide, vibrato and a chorus send, ten classic
> analog factory sounds, and it opens for any sound (see the README). The
> analysis below is unchanged: GHANAPIANO does not use the new controls,
> so it sounds as before.

BOING SYNTH is a dedicated, fully editable instrument in Hum's engine
(`crates/hum-engine/src/boing.rs`). Its reference-matched preset,
**GHANAPIANO**, recreates the bouncing, rising "boing" heard throughout
"Kakalika" (DopeNation, instrumental) and prominently from about 0:55.
Three variations share the same architecture: **Boing Deep**, **Boing
Hard** and **Boing Soft**.

Nothing is sampled: every note is synthesised in real time.

## 1. Reference analysis

The reference is a mastered mix, so the target was never analysed on its
own. Instead:

1. **Tempo and grid.** Spectral-flux autocorrelation gives 119.2 BPM. The
   target sounds on beat 2 of most bars, and on beat 4 of some.
2. **Finding the events.** Every beat was scanned for a rising harmonic
   pitch track. 41 events in the song match the same pitch and shape, from
   0:41 to 2:40.
3. **Isolating the sound.** The log-magnitude spectrograms of the 41
   events were averaged, time-aligned to the beat. The repeating BOING adds
   up while the drums, bass and chords around it, which differ from event
   to event, average out.
4. **Measurements** on the average:
   - pitch, from harmonic-peak spacing;
   - harmonic levels along the measured pitch curve;
   - a spectral envelope, pooling every harmonic by absolute frequency;
   - an amplitude envelope, with the power between harmonics subtracted so
     that broadband sounds such as the clap don't count.

### What the sound is

| Question | Finding |
|---|---|
| Sinusoidal, harmonic, inharmonic or noise? | **Harmonic**: a full harmonic series, visible up to about 800 Hz. |
| Pitch movement | It **rises** and does not fall. It starts at about 69.4 Hz (C#2) and climbs about 44 semitones per second, linear in pitch rather than in Hz: about +10 semitones by 230 ms. Most of its identity comes from this glide. |
| Amplitude | Attack under 10 ms, peak at about 20–40 ms, then a steady decay of about 10–11 dB per 100 ms. The audible part lasts about 250 ms. |
| Resonance / formant | A **fixed** resonance near 400–430 Hz (almost as loud as the fundamental), a dip near 250 Hz, and a steep fall above about 500 Hz. The partials sweep through this fixed resonance as the pitch rises. That gives the hollow, woody "vowel" and much of the boing. |
| Synthesis type | A bright oscillator through a **resonant low-pass at a fixed frequency (no key tracking)**, with an extra peaking resonance. FM is not needed for the main timbre; a small, fast-decaying FM burst helps the attack. |
| Layers | One harmonic voice. A short transient may be present, but it can't be separated from the clap on the same beat. |
| Processing | No sign of heavy distortion or pumping on this part; light saturation at most. |

## 2. How the sound is generated

Per voice:

```
saw (falling) + sine layer + sub ─► 24 dB low-pass (fixed cutoff, resonance)
   ─► body: peaking resonance ─► notch ─► amp envelope
   + transient (pitched click + tuned noise)
   ─► saturation ─► distortion ─► soft clip ─► DC blocker ─► pan
voices of a preset ─► compressor ─► dry / room reverb / delay
```

- **Pitch**: note + tune + start offset (glides away over "start time") +
  depth × ADSR pitch envelope (with a curve) + a damped "bounce" wobble.
  The pitch is computed every sample, so fast sweeps stay smooth.
- **Oscillators**: PolyBLEP saw and square (low aliasing), triangle, sine.
  The FM operator phase-modulates the main oscillator.
- **Live editing**: every parameter is read each block, also by notes that
  are already sounding. Gain, cutoff, body/notch settings and envelope
  levels are smoothed, so turning a knob doesn't click (an engine test
  checks this).
- **Voices**: 12, with the oldest stolen after a 3 ms fade. Velocity
  scales the level (by the Velocity amount) and the FM depth.
- **Real-time safety**: no allocation, locking or I/O in the audio
  callback. Everything works at 44.1 and 48 kHz (time constants are in
  seconds).

## 3. Final GHANAPIANO settings

| Section | Settings |
|---|---|
| Oscillators | Wave **Saw**, Level 67 %, Sine 9 %, Sub 0, Phase 0, Tune 0 |
| FM | Amount 0.21, Ratio 1.00, Mod wave Sine, Decay 52 ms, Sustain 0 |
| Pitch envelope | Start 0 st, Start time 20 ms, **Depth +12 st**, **Attack 260 ms**, Decay 500 ms, Sustain 100 %, Release 300 ms, Curve 0 (linear in semitones), Bounce 0 |
| Filter / resonance | **Low-pass 600 Hz**, Resonance 70 %, Env 0, Key track 0, **Body 420 Hz +11.9 dB**, width 1.13, **Notch 244 Hz −3.2 dB** |
| Amp envelope | Attack 5 ms, **Decay 450 ms (exponential)**, Sustain 0, Release 150 ms, Velocity 60 % |
| Transient | Level 35 %, Pitch 900 Hz, Decay 8 ms, Noise 30 %, Tone 5 kHz |
| Effects | Saturate 10 %, Soft clip 0, Distort 0, Compress 0, Room 12 %, Delay 0, Volume 100 % |

Play it on **C#2** (MIDI 37) for the pitch of the reference. Hum's preview
button uses that note.

### Variations

- **Boing Deep**: more sine, a sub an octave down, lower filter and body
  (420 / 300 Hz), notch at 180 Hz, a slightly smaller and slower glide,
  longer decay, more saturation.
- **Boing Hard**: an FM burst (ratio 2, amount 1.8), filter at 900 Hz with
  an envelope, a stronger body, a loud noisy transient, saturation,
  distortion and compression.
- **Boing Soft**: triangle wave, more sine, lower and gentler resonance,
  no notch, an eased glide (curve +0.35), a slight bounce, a softer
  attack, more room.

All four are level-matched (about −23.6 dBFS RMS on the first note).

## 4. How close is it?

The final GHANAPIANO render was analysed with the same pipeline as the
reference:

| Measure | Reference | GHANAPIANO |
|---|---|---|
| Start pitch | 69.4 Hz | 69.3 Hz (C#2; measured within 0.7 st, with onset-alignment error) |
| Pitch slope | 43.9 st/s | 42.8 st/s |
| Spectral envelope, 60–700 Hz | — | 1.8 dB RMS difference |
| Clean amplitude envelope, 40–240 ms | — | 1.5 dB RMS difference |

These numbers come from measurements, not listening: whether it *sounds*
the same is for your ears.

## 5. Limitations

- **Isolation**: the target was never available on its own. Averaging 41
  events removes most of the mix, but the clap on the same beats adds
  energy at the onset. The attack and transient are therefore the least
  certain part of the match.
- **The tail is hidden**: an offbeat drum at about 270 ms covers the end of
  each event. Whether the original keeps rising after that is unknown; the
  preset holds at +12 semitones from 260 ms.
- **One pitch**: the reference only plays C#2. Other notes follow the same
  model (fixed resonance, so the vowel changes with pitch, as on a real
  resonant body). Whether the original behaves the same way on other notes
  can't be known from this recording.
- **Above ~800 Hz** the reference sits at the mix's noise floor, so the
  synth's top end isn't matched there.
- **Plugin export**: Hum is a standalone Android app, so there is no VST3 or
  AU host to export to. The instrument is plain Rust data and DSP
  (`boing.rs`), so porting it into a plugin framework later would be
  straightforward.
- **Offline rendering**:
  `cargo run --release -p hum-tools --bin boing -- --slot 0 --note 37 --out ghanapiano.wav`
  renders notes; `--set key=value` overrides parameters and `--list` shows
  them.
