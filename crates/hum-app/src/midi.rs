//! MIDI keyboards (desktop). A background thread looks for MIDI inputs
//! every two seconds and connects to the chosen one (or the first one);
//! notes arrive on a channel the UI drains each frame and play through the
//! same path as the on-screen keys, so the looper records them.
//!
//! Android builds get a stub with no devices.

// The parser and events are only used by the desktop listener.
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::sync::mpsc::{Receiver, TryRecvError};

/// A MIDI message Hum understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    On {
        note: u8,
        velocity: u8,
    },
    Off {
        note: u8,
    },
    /// "All notes off" / "all sound off".
    AllOff,
}

/// Parse one MIDI message (any channel). Note-on with velocity 0 is a
/// note-off, as the MIDI spec allows.
pub fn parse(msg: &[u8]) -> Option<MidiEvent> {
    let (&status, data) = msg.split_first()?;
    let note = |d: &[u8]| d.first().copied().filter(|&n| n < 128);
    match status & 0xF0 {
        0x90 => {
            let note = note(data)?;
            match data.get(1).copied()? {
                0 => Some(MidiEvent::Off { note }),
                v if v < 128 => Some(MidiEvent::On { note, velocity: v }),
                _ => None,
            }
        }
        0x80 => Some(MidiEvent::Off { note: note(data)? }),
        0xB0 => match data.first().copied()? {
            120 | 123 => Some(MidiEvent::AllOff),
            _ => None,
        },
        _ => None,
    }
}

/// What the MIDI thread found.
#[derive(Clone, Debug, Default)]
pub struct MidiStatus {
    /// Every MIDI input, by name.
    pub ports: Vec<String>,
    /// The input Hum is listening to.
    pub connected: Option<String>,
    /// MIDI is available in this build.
    pub available: bool,
}

pub struct Midi {
    rx: Option<Receiver<MidiEvent>>,
    #[cfg(not(target_os = "android"))]
    shared: std::sync::Arc<std::sync::Mutex<desktop::Shared>>,
}

impl Midi {
    /// Start listening (desktop) or do nothing (Android). `preferred` is
    /// the saved device name ("" = the first one found).
    #[cfg(not(target_os = "android"))]
    pub fn start(repaint: eframe::egui::Context, preferred: String) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = desktop::spawn(tx, repaint, preferred);
        Self {
            rx: Some(rx),
            shared,
        }
    }

    #[cfg(target_os = "android")]
    pub fn start(_repaint: eframe::egui::Context, _preferred: String) -> Self {
        Self { rx: None }
    }

    /// The next message, if any.
    pub fn poll(&mut self) -> Option<MidiEvent> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(e) => Some(e),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }

    pub fn status(&self) -> MidiStatus {
        #[cfg(not(target_os = "android"))]
        {
            let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            MidiStatus {
                ports: s.ports.clone(),
                connected: s.connected.clone(),
                available: true,
            }
        }
        #[cfg(target_os = "android")]
        MidiStatus::default()
    }

    /// Listen to this device from now on.
    pub fn choose(&self, _name: &str) {
        #[cfg(not(target_os = "android"))]
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.preferred = _name.to_owned();
            s.reconnect = true;
        }
    }
}

#[cfg(not(target_os = "android"))]
mod desktop {
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::{parse, MidiEvent};

    #[derive(Default)]
    pub struct Shared {
        pub ports: Vec<String>,
        pub connected: Option<String>,
        pub preferred: String,
        pub reconnect: bool,
    }

    pub fn spawn(
        tx: Sender<MidiEvent>,
        repaint: eframe::egui::Context,
        preferred: String,
    ) -> Arc<Mutex<Shared>> {
        let shared = Arc::new(Mutex::new(Shared {
            preferred,
            ..Shared::default()
        }));
        let state = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("hum-midi".into())
            .spawn(move || run(&state, &tx, &repaint));
        if let Err(e) = spawned {
            log::warn!("MIDI thread failed to start: {e}");
        }
        shared
    }

    fn run(state: &Mutex<Shared>, tx: &Sender<MidiEvent>, repaint: &eframe::egui::Context) {
        let mut conn: Option<(String, midir::MidiInputConnection<()>)> = None;
        loop {
            match midir::MidiInput::new("Hum") {
                Ok(input) => {
                    let ports = input.ports();
                    let names: Vec<String> = ports
                        .iter()
                        .map(|p| input.port_name(p).unwrap_or_else(|_| "MIDI input".into()))
                        .collect();
                    let (preferred, reconnect) = {
                        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                        s.ports = names.clone();
                        (s.preferred.clone(), std::mem::take(&mut s.reconnect))
                    };
                    let gone = conn.as_ref().is_some_and(|(name, _)| !names.contains(name));
                    if gone || reconnect {
                        if let Some((name, c)) = conn.take() {
                            c.close();
                            log::info!("MIDI: closed {name}");
                        }
                    }
                    if conn.is_none() {
                        let pick = names
                            .iter()
                            .position(|n| *n == preferred)
                            .or((!names.is_empty()).then_some(0));
                        if let Some(i) = pick {
                            let name = names[i].clone();
                            let sender = tx.clone();
                            let ctx = repaint.clone();
                            match input.connect(
                                &ports[i],
                                "hum-in",
                                move |_, msg, _| {
                                    if let Some(e) = parse(msg) {
                                        if sender.send(e).is_ok() {
                                            ctx.request_repaint();
                                        }
                                    }
                                },
                                (),
                            ) {
                                Ok(c) => {
                                    log::info!("MIDI: listening to {name}");
                                    conn = Some((name, c));
                                }
                                Err(e) => log::warn!("MIDI: could not open {name}: {e}"),
                            }
                        }
                    }
                    let connected = conn.as_ref().map(|(n, _)| n.clone());
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.connected != connected {
                        s.connected = connected;
                        repaint.request_repaint();
                    }
                }
                Err(e) => log::warn!("MIDI unavailable: {e}"),
            }
            // A device choice reconnects right away; otherwise rescan slowly.
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(100));
                if state.lock().map(|s| s.reconnect).unwrap_or(false) {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_and_off() {
        assert_eq!(
            parse(&[0x90, 60, 100]),
            Some(MidiEvent::On {
                note: 60,
                velocity: 100
            })
        );
        // Any channel.
        assert_eq!(
            parse(&[0x9A, 36, 1]),
            Some(MidiEvent::On {
                note: 36,
                velocity: 1
            })
        );
        assert_eq!(parse(&[0x80, 60, 64]), Some(MidiEvent::Off { note: 60 }));
        // Velocity 0 means note off.
        assert_eq!(parse(&[0x93, 61, 0]), Some(MidiEvent::Off { note: 61 }));
    }

    #[test]
    fn controllers_and_junk() {
        assert_eq!(parse(&[0xB0, 123, 0]), Some(MidiEvent::AllOff));
        assert_eq!(parse(&[0xB5, 120, 0]), Some(MidiEvent::AllOff));
        assert_eq!(parse(&[0xB0, 7, 100]), None);
        assert_eq!(parse(&[0xE0, 0, 64]), None);
        assert_eq!(parse(&[0xF8]), None);
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[0x90, 60]), None);
        assert_eq!(parse(&[0x90, 200, 10]), None);
    }
}
