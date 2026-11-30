//! Render BOING SYNTH notes to a WAV file (for listening and for comparing
//! against a reference recording).
//!
//! ```sh
//! cargo run --release -p hum-tools --bin boing -- --slot 0 --note 37 --out boing.wav
//! cargo run --release -p hum-tools --bin boing -- --set f_cutoff=500 --set f_res=0.7 --out x.wav
//! ```
//!
//! Options: `--slot N` (factory preset 0..3), `--note N` (MIDI, repeatable:
//! one note after another), `--velocity N`, `--hold S` (note length),
//! `--gap S` (time between notes), `--rate HZ`, `--set key=value`
//! (parameter override, repeatable), `--out PATH`, `--list` (parameters).

use std::sync::Arc;

use hum_engine::boing::{self, PARAMS};
use hum_engine::engine::{Cmd, Engine, Shared};

fn main() {
    let mut slot = 0u8;
    let mut notes: Vec<u8> = Vec::new();
    let mut velocity = 110u8;
    let mut hold = 0.35f32;
    let mut gap = 0.6f32;
    let mut rate = 48_000u32;
    let mut out = String::from("boing.wav");
    let mut sets: Vec<(usize, f32)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--slot" => slot = val().parse().expect("slot"),
            "--note" => notes.push(val().parse().expect("note")),
            "--velocity" => velocity = val().parse().expect("velocity"),
            "--hold" => hold = val().parse().expect("hold"),
            "--gap" => gap = val().parse().expect("gap"),
            "--rate" => rate = val().parse().expect("rate"),
            "--out" => out = val(),
            "--set" => {
                let s = val();
                let (k, v) = s.split_once('=').expect("key=value");
                let i = PARAMS
                    .iter()
                    .position(|d| d.key == k)
                    .unwrap_or_else(|| panic!("no parameter {k}"));
                sets.push((i, v.parse().expect("value")));
            }
            "--list" => {
                let v = boing::slot_base(usize::from(slot));
                for (i, d) in PARAMS.iter().enumerate() {
                    println!(
                        "{:12} {:>9.3}  ({} .. {})  {}",
                        d.key, v[i], d.min, d.max, d.name
                    );
                }
                return;
            }
            other => panic!("unknown option {other}"),
        }
    }
    if notes.is_empty() {
        notes.push(37);
    }
    let mut e = Engine::new(rate as f32, Arc::new(Shared::default()));
    for &(i, v) in &sets {
        e.handle(Cmd::BoingParam {
            slot,
            param: i as u8,
            value: v,
        });
    }
    e.handle(Cmd::SetSound(boing::BASE + u16::from(slot)));
    let mut samples = Vec::new();
    let mut block = vec![0.0f32; 2 * 256];
    let mut run = |e: &mut Engine, secs: f32, samples: &mut Vec<f32>| {
        let mut left = (secs * rate as f32) as usize;
        while left > 0 {
            let k = left.min(256);
            e.process(&mut block[..2 * k]);
            samples.extend_from_slice(&block[..2 * k]);
            left -= k;
        }
    };
    for &note in &notes {
        e.handle(Cmd::NoteOn { note, velocity });
        run(&mut e, hold, &mut samples);
        e.handle(Cmd::NoteOff { note });
        run(&mut e, (gap - hold).max(0.0), &mut samples);
    }
    run(&mut e, 0.5, &mut samples);
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    std::fs::write(&out, hum_engine::wav::encode(&samples, 2, rate)).expect("write");
    println!(
        "wrote {out}: {:.2} s, peak {:.1} dBFS",
        samples.len() as f32 / 2.0 / rate as f32,
        20.0 * peak.max(1e-9).log10()
    );
}
