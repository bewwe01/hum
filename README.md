# Hum

A synth and instrument playground for complete beginners. Open it, pick a
sound, play. Notes can be locked to a scale, so nothing sounds wrong.
Runs on Android (an APK for arm64 phones) and Windows (`Hum.exe`).

- **239 sounds:** pianos, keys, guitars, basses, strings, brass and wind,
  choirs, world instruments and 13 drum kits from the bundled GeneralUser
  GS SoundFont, plus Hum's own 73 synth sounds: an Ocarina, the **Crystal**
  pack (12 eerie, broken, euphoric sounds in the witch house mood) and an
  808 drum kit.
- **Synth:** a fully editable instrument (oscillators with a detuned
  second oscillator, FM, pitch envelope with glide and vibrato, filter
  with body resonance and notch, amp envelope, transient, effects with
  chorus), with envelope drawings, presets (save, rename, reset) and
  audition keys. Tap **Synth** on the Play screen with any sound: Synth
  sounds open directly, Hum's own synth sounds become an editable Synth
  version, and recorded (SoundFont) instruments, which can't be reshaped,
  start from the closest classic sound. Factory sounds: ten classic analog
  sounds in the style of 70s-80s poly- and monosynths (Analog Brass, Chorus
  Pad, String Machine, Fat Bass, Mono Lead, Acid Line, Growl, Poly Keys,
  Dream Sweep, Round Bass, and **JUNO-60**: a resonant bass modelled on the
  Roland Juno-60's voice, with saw plus a square sub, a 24 dB resonant
  low-pass and one envelope for filter and amp; in Sounds → Synth), ten psychedelic-pop and
  house sounds (Runway House, Velvet Phaser Pad, Lucid Lead, Liquid Bass,
  Tape Wobble Keys, Sunset Strings, Neon Arp Pluck, Sweep Chords, Fuzz
  Bass, Halo Choir Synth; in Sounds → Psych; original sounds in the spirit
  of late-2020s psych-pop and R&B production, not copies of any product's
  presets), and the boing sounds
  (Sounds → Boing): **GHANAPIANO**, matched by analysis to the rising
  "boing" in DopeNation's "Kakalika", and Boing Deep, Hard and Soft.
  The Synth also has a phaser and a filter LFO for slow sweeps.
  Details: [docs/BOING_SYNTH.md](docs/BOING_SYNTH.md).
- **Piano roll:** open any loop layer (or start a new one) and draw,
  move, resize, slice and delete notes, with snap (down to 1/32 and
  triplets), a velocity lane, the other layers as faint ghost notes, scale
  or drum-name rows, a chord stamp, quantize, humanize, duplicate,
  transpose and loop length. Every sound works in it, and the loop keeps
  playing while you edit.
- **FX:** ten effects, each switched on with a tap and set with a
  slider: Distortion, Crush (8-bit), Tape (wobble, hiss, crackle), Muffle
  (low-pass), Chorus, Chop (1/16 gate), Echo (dotted 1/8), Space (big
  reverb), Shimmer (reverb an octave up) and Pump (ducks on every beat).
  One set works on everything you hear (the FX button on Play); every loop
  layer has its own set too (the FX button in the piano roll or the layer's
  sheet), so only that instrument is affected. *Haunted* turns on a dark
  mix at once. Exports include them.
- **Copy notes between layers:** select notes in the piano roll (Select
  tool, or long-press and drag) and a bar appears: *Copy*, then open another
  layer and *Paste* (same beat positions, still selected so you can move
  them), or *To layer…* to copy them straight into another layer or a new
  one with the same sound. Ctrl+C / Ctrl+V on Windows.
- **Several layers, one instrument:** *Copy layer* (layer sheet) and *New
  layer with this sound* (piano roll Tools) make another layer with the
  same sound, mix and FX.
- **Drag, Stutter, Tape stop:** buttons on the Play screen. Drag takes
  everything, loops included, down 3 semitones at 80 % speed (or 5 at
  70 %). Hold Stutter to repeat the last 1/8 or 1/16 note; hold Tape stop
  to wind the music down like a stopping tape.
- **Capture looping:** play first, then tap **Loop** and what you just
  played repeats. The first loop sets the length and the tempo. Each
  later tap adds what you played over the loop as a new layer, up to 8.
  Every layer has its own on/off switch, volume, pan, reverb, "tidy
  timing", and a sound you can change after recording. There is undo
  and redo, the loop is saved, and you can export it as a WAV file to
  Downloads/Hum.
- **Four ways to play:** scale-locked keys, piano keys, chord pads and
  drum pads. Where you touch a key sets how loud it plays. Turn the phone
  sideways for a wider piano (two octaves or more) and 14 scale keys.
- **Legato** (Settings): one note at a time with glides between notes.
  *Auto* turns it on for wind instruments.
- A 16-step beat maker on the same clock, with a classic or 808 kit,
  triplet rolls, half-time, swing and three starter beats (Witch, Drag,
  Rave).

Hum is a personal Android app for a Pixel (arm64) running GrapheneOS. It
**requests zero permissions**, has no network code and no analytics, and
needs no Google Play Services. The looper records the notes you play, never
microphone audio.

Everything is Rust: the UI, the audio and the synth. The only other files are
the small Gradle project and manifest needed to package the APK.

```
crates/
  hum-engine/   pure DSP: oscillators, filters, envelopes, effects, limiter,
                presets (the 73-sound table), scales, arpeggiator, beat
                sequencer, looper, FX chains, drag, stutter, tape stop. No platform code, fully host-testable.
  hum-app/      egui UI + cpal audio glue. cdylib for Android, binary for desktop.
  hum-tools/    `render`: renders sounds to .wav and prints measurements.
android/        minimal NativeActivity Gradle project (no Java/Kotlin code)
docs/RELEASING.md   signing setup, tagging, installing
```

## Build and run

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.97.0). `rustup`
picks it up automatically.

### Windows

Download `hum-<version>-windows-x64.zip` from the
[latest release](https://github.com/bewwe01/hum/releases/latest), unzip it
and run `Hum.exe` (keep `GeneralUser-GS.sf2` next to it: without it only the
synth sounds play). Hum is not code-signed, so SmartScreen may warn the first
time: **More info → Run anyway**. Settings, loops and presets live in
`%APPDATA%\hum`; exported loops go to `Downloads\Hum`.

A window at least 1000 points wide gets the desktop layout: a sidebar
instead of the tab bar, a big pad with the knobs beside it, all four drum
rows at once and every Synth section at once. Narrower windows use
the phone layouts.

| Keys | Does |
|---|---|
| `Z S X D C V G B H N J M` | one octave (Z = C, S = C#, …) |
| `Q 2 W 3 E R 5 T 6 Y 7 U I` | the next octave |
| Page Up / Page Down | octave up / down |
| F1 … F7 | Play, Sounds, Loop, Beats, Piano roll, Synth, FX |
| Space | Loop (capture what you just played) |
| Ctrl+Z / Ctrl+Y | undo / redo (loop layers, or the piano roll when it is open) |
| Ctrl+C / Ctrl+V | copy / paste selected notes in the piano roll |
| Ctrl+F | search sounds |
| Ctrl+S | save the current Synth sound as a new preset |
| hold 1 / hold 4 | Stutter / Tape stop |
| Esc | back |
| mouse wheel | turns knobs (double-click resets); scrolls lists; Ctrl+wheel zooms the piano roll |

In Scale, Chords and Drums mode only the letter keys play (one scale key,
chord or pad each). Stutter and Tape stop sit on 1 and 4 because 2 and 3
are sharps. Typing in a text field never plays notes.

**MIDI keyboards** (USB) are found automatically, every two seconds: notes
play the current sound with their velocity and the looper records them.
Pick the device in Settings → MIDI keyboard.

### Desktop development

```sh
# Linux needs the ALSA headers once: sudo apt install libasound2-dev pkg-config
cargo run -p hum-app
```

This opens a 1440x900 window (then the size you left it at) where the mouse
acts as one finger. Settings are stored in `~/.config/hum/hum-state.json`
(`%APPDATA%\hum` on Windows); set `HUM_DATA_DIR` to use another directory.
With no audio device, the engine runs silently so the beat and loop clocks
still move. Escape works like the Android back button.

To screenshot every screen without clicking around:

```sh
HUM_SHOTS=shots/ cargo run -p hum-app                  # phone, 390x844; writes shots/*.ppm and exits
HUM_SHOTS=shots/ HUM_LANDSCAPE=1 cargo run -p hum-app  # phone landscape, 844x390
HUM_SHOTS=shots/ HUM_SIZE=1440x900 cargo run -p hum-app # desktop layout
```

### Android APK

CI builds a debug APK on every run (see below). To build one locally you need
the Android SDK with NDK `27.3.13750724`, `platforms;android-36` and
`build-tools;36.0.0`, plus JDK 17 or 21:

```sh
rustup target add aarch64-linux-android        # already in rust-toolchain.toml
cargo install cargo-ndk --locked --version 4.1.2
export ANDROID_HOME=~/Android/Sdk ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.3.13750724

cargo ndk --target arm64-v8a --platform 26 \
  --output-dir android/app/src/main/jniLibs \
  build --package hum-app --lib --release --locked
(cd android && ./gradlew assembleDebug)
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

`scripts/check-apk.sh <apk>` prints the APK's permissions (there must be
none), SDK levels and native libraries.

The application id `com.example.hum` is defined in exactly one place:
`humApplicationId` in [`android/gradle.properties`](android/gradle.properties).
Change it there before your first real release, because changing it later
installs as a different app.

## Test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
# Type-check the Android JNI glue on the host:
cargo clippy -p hum-app --features jni-check -- -D warnings
```

The engine tests (`crates/hum-engine/tests/engine.rs` plus the unit tests in
each module) check:

- every one of the 73 sounds renders finite, non-silent audio,
- the output never exceeds 0 dBFS, even with every key held on every sound
  with all controls at their extremes (the limiter ceiling is 0.95),
- note-off always decays to silence and frees its voices (25-second check),
- voice stealing and "all notes off" never jump more than 0.05 between
  samples (a click detector on a pure low sine),
- scales map degrees to the right semitones for every root, scale and octave,
- the sequencer starts each step on the exact sample at 60, 97, 110, 120,
  133 and 160 BPM,
- the looper replays recorded notes on the recorded sample, mutes, clears,
  discards empty takes, and keeps each layer's own sound,
- the arpeggiator walks the scale in time with the shared clock,
- Synth presets stay below 0 dBFS, every built-in sound converts to valid Synth settings, glide slides, free their voices, rise by the
  set pitch amount, and parameter changes on a sounding note don't click,
- a previewed note plays in any sound and stops by itself, and editing a
  layer while the loop plays leaves no note hanging,
- the piano roll's edits (add, slice, quantize, humanize, duplicate,
  transpose, chords, loop resizing) do what they say,
- legato keeps one voice,
- half-time, swing and triplet rolls put drum hits on the right sample,
- Drag lowers pitch by the right amount and keeps the user's tempo,
- every FX effect at full stays below 0 dBFS and the shimmer's feedback
  dies away, a layer's FX change only that layer, Stutter repeats its slice exactly and Tape stop ends silent.

## Listen to the sounds

I can't hear, so the sounds have been measured but never listened to. The
render tool exists so you can listen:

```sh
cargo run --release -p hum-tools --bin render -- --sound 'Warm Cloud' --note C4 --out out.wav
cargo run --release -p hum-tools --bin render -- --all --outdir renders/
cargo run --release -p hum-tools --bin render -- --list
```

`--all` writes `renders/01-laser-lead.wav` … `73-haze-clap.wav` and prints
peak, RMS, spectral centroid ("brightness") and tail length for each sound.
`--x` and `--y` set the XY pad position and `--hold` sets the note length.

Preset gains were levelled from those measurements: sustained sounds sit
near -19 dBFS RMS and percussive sounds peak near -7 dBFS. Whether they
*sound* good, and whether each one matches its description, still needs your
ears.

## Release

**Actions → Release → Run workflow**, then type a version or leave it empty
to bump the patch number. The workflow builds, zipaligns, signs and verifies
the APK, checks it has no permissions, builds `Hum.exe` on Windows, creates
the tag and publishes `hum-<tag>-arm64-v8a.apk` and
`hum-<tag>-windows-x64.zip`, each with a `.sha256`. Without signing secrets it signs
with a temporary key, so you uninstall before each update. With your own
keystore (see **[docs/RELEASING.md](docs/RELEASING.md)**) updates install in
place. Pushing a `vX.Y.Z` tag yourself works too.

## CI

- `.github/workflows/ci.yml`: on pushes to `main`, pull requests and manual
  runs. Runs fmt, clippy, the tests and a debug arm64 APK build, which is
  uploaded as the `hum-debug-arm64-v8a` artifact, and on Windows clippy,
  the tests and a release `Hum.exe`, uploaded as `hum-windows-x64`.
- `.github/workflows/release.yml`: started from the Actions tab (it
  creates the tag) or by pushing a `v*.*.*` tag.
- Third-party actions are pinned to commit SHAs, the default permission is
  `contents: read`, and Dependabot watches the actions and the crates.

## How it works

**Audio thread.** The cpal output callback owns the `Engine`. The UI sends
notes and other discrete changes through a lock-free SPSC queue (`rtrb`).
Knobs and the XY pad are atomics, and status comes back through atomics too.
The callback never allocates, locks or does I/O. All buffers are allocated
up front, and denormals are flushed (the FZ bit on arm64, plus explicit
flushing in feedback paths). When the stream closes (app in the background,
headphones unplugged, buffer setting changed) the engine is handed back to
the UI thread, so loops and beats survive.

**Engine.** 24 voices with click-free stealing (4 ms fade). Each voice has up
to three oscillator layers (PolyBLEP saw and pulse, triangle, sine, noise),
up to 7 unison voices, a sub, 2-op FM, ring mod, a state-variable filter
(LP/BP/HP, 24 dB cascade, formant mode) with key tracking and an envelope,
amp, filter and pitch envelopes, one LFO (tempo-sync option), glide, drive and
a bit-crusher. Shared bus: chorus, tempo-aware ping-pong delay,
Freeverb-style reverb (the REVERB knob is the send), then the mix FX chain
(shimmer in the reverb's feedback), stutter / tape stop
from a 2-second history of the mix, a bus compressor and a soft limiter with
an instant-attack peak follower, which bounds the output below 0 dBFS by
construction. Control changes are smoothed every 16 samples.

**FX per layer.** A loop layer with FX on renders into its own buses and
goes through its own chain (Muffle, Distortion, Crush, Tape, Chorus, Chop,
Echo, Pump; Space and Shimmer feed the shared reverb) before the mix. Each
layer has its own SoundFont player so SoundFont instruments can be treated
alone; a player only renders while its layer has notes or a tail.

**One clock.** Beats, the looper and the arpeggiator share one transport,
counted in sixteenth-note steps from an exact sample position. The engine
splits each audio block at event boundaries, so events land on exact samples.

**Presets are data.** `crates/hum-engine/src/presets.rs` is one table of 73
`Preset` structs. The engine has no per-sound code paths.

**UI.** egui (eframe, OpenGL ES via glow) on `android-activity`'s
NativeActivity. All widgets are custom-painted from the design tokens in
`crates/hum-app/src/theme.rs`. A small multi-touch layer
(`crates/hum-app/src/input.rs`) lets several fingers play chords while
another moves the pad. The app repaints only while something moves or is
being touched.

## Decisions and deviations

- **Windows uses the same code as Android.** One egui UI, laid out for a
  sidebar when the window is wide; cpal uses WASAPI there. MIDI input uses
  `midir` (WinMM on Windows, ALSA on Linux) and is not built for Android.
  The window and taskbar icon is drawn in code; `Hum.exe` itself carries no
  embedded icon resource (that needs a resource compiler step), and it is
  not code-signed.

- **cpal talks to AAudio directly, not Oboe.** cpal 0.18 replaced its Oboe
  backend with direct AAudio, which is what Oboe uses on Android 8.1+ anyway.
  With cpal's `realtime` feature the stream asks for the low-latency
  performance mode. Hum requests 48 kHz. *Auto* lets AAudio size and tune the
  buffer, *Low* asks for 96-frame callbacks and *Safe* for 960. Settings shows
  the latency measured from the stream's timestamps.
- **glow instead of wgpu.** It gives a smaller APK and fewer moving parts.
  egui's OpenGL ES backend is mature on Android.
- **minSdk 26** (Android 8.0) is the floor for AAudio. **targetSdk 36** is
  the current Google Play requirement (from 31 August 2026).
- **Haptics use `View.performHapticFeedback(KEYBOARD_TAP)`,** which needs no
  permission. The Vibrator service would need `VIBRATE`, which Hum does not
  request. The buzz follows the system's "Touch feedback" setting: if that is
  off in Android settings, Hum's switch has no effect.
- **Audio focus.** Hum requests focus while its stream is open, so other
  music pauses, and abandons it in the background. It cannot react to
  *losing* focus (for example a phone call), because that needs a Java
  listener class and the app has no Java code. Hum closes its stream whenever
  it leaves the foreground, which covers the common case.
- **Back button.** It closes an open sheet, then leaves Settings, then
  returns to Play. On Play it moves the app to the background.
- **Fonts.** Space Grotesk (variable, weights picked per style) and Inter
  400/500/600 are bundled from their upstream repositories with their OFL
  licence texts (`assets/fonts/`). Neither font has a ♭ glyph, so the flat
  sign is drawn as a vector.
- **Key and scale pickers** are bottom sheets. The design shows the pills
  but not what happens when you tap them.
- **Landscape** keeps the keyboard big: the XY pad and the four knobs are
  only on the upright Play screen.
- **Narrow phones.** The keyboard fills the leftover height. On short
  screens the XY pad shrinks (minimum 120) before the keyboard drops below
  its minimum of 140.

## Licence of bundled assets

GeneralUser GS v2.0.3 by S. Christian Collins
(`assets/soundfonts/GeneralUser-GS-LICENSE.txt`): free to use in music and
in software projects.

Space Grotesk: SIL Open Font License 1.1 (`assets/fonts/SpaceGrotesk-OFL.txt`).
Inter: SIL Open Font License 1.1 (`assets/fonts/Inter-LICENSE.txt`).
