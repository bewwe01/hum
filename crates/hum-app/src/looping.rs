//! Capture-looper actions: the UI keeps the master copy of every layer
//! (for saving, tidy timing, undo/redo and changing a layer's sound) and
//! reloads a layer into the engine whenever it changes.

use eframe::egui::{pos2, vec2, Align2, Painter, Rect};
use hum_engine::engine::{Cmd, LAYERS};

use crate::app::HumApp;
use crate::state::{LoopLayer, Looper};
use crate::theme::{self, inter};
use crate::widgets;

impl HumApp {
    /// The engine commands that load layer `slot` (or clear it if empty).
    pub(crate) fn layer_cmds(&self, slot: usize) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        let Some(looper) = &self.st.looper else {
            return cmds;
        };
        let Some(Some(layer)) = looper.layers.get(slot) else {
            cmds.push(Cmd::ClearLayer(slot as u8));
            return cmds;
        };
        let steps = f32::from(looper.steps);
        let layer_id = slot as u8;
        let sound = self.catalog.get(&layer.sound).sound;
        cmds.push(Cmd::BeginLayer {
            layer: layer_id,
            sound,
            muted: layer.muted,
            volume: layer.volume,
        });
        cmds.push(Cmd::LayerPan {
            layer: layer_id,
            pan: layer.pan,
        });
        cmds.push(Cmd::LayerReverb {
            layer: layer_id,
            reverb: layer.reverb,
        });
        for n in &layer.notes {
            let (mut on, mut off) = (n.on, n.off);
            if layer.tidy {
                // Snap the start to the nearest sixteenth, keep the length.
                let length = (n.off - n.on).rem_euclid(steps).max(0.25);
                on = on.round().rem_euclid(steps);
                off = (on + length).rem_euclid(steps);
            }
            cmds.push(Cmd::LoadNote {
                layer: layer_id,
                note: n.note,
                velocity: n.velocity,
                on,
                off,
            });
        }
        cmds.push(Cmd::EndLayer(layer_id));
        // The layer's FX (after the layer: loading it resets them).
        for (fx, &amount) in layer.fx.amounts().0.iter().enumerate() {
            cmds.push(Cmd::Fx {
                slot: 1 + layer_id,
                fx: fx as u8,
                amount,
            });
        }
        cmds
    }

    /// Send layer `slot` to the engine.
    pub(crate) fn send_layer(&self, slot: usize) {
        for cmd in self.layer_cmds(slot) {
            self.send(cmd);
        }
    }

    /// Turn what was just played into a layer (the engine replies with
    /// LoopStarted / LayerCaptured / LayerNote or CaptureFailed).
    pub(crate) fn capture(&mut self) {
        self.send(Cmd::Capture);
    }

    /// A new layer with the same sound, mix and FX as `slot` (and its
    /// notes, or none). Returns the new layer's slot.
    pub(crate) fn duplicate_layer(&mut self, slot: usize, with_notes: bool) -> Option<usize> {
        let mut copy = self.layer(slot)?.clone();
        if !with_notes {
            copy.notes.clear();
        }
        copy.muted = false;
        let looper = self.st.looper.as_mut()?;
        let Some(free) = looper.layers.iter().position(Option::is_none) else {
            self.show_toast("All 8 layers are full: delete one first");
            return None;
        };
        looper.layers[free] = Some(copy);
        looper.order.push(free as u8);
        self.redo.clear();
        self.send_layer(free);
        Some(free)
    }

    pub(crate) fn layer(&self, slot: usize) -> Option<&LoopLayer> {
        self.st.looper.as_ref()?.layers.get(slot)?.as_ref()
    }

    fn layer_mut(&mut self, slot: usize) -> Option<&mut LoopLayer> {
        self.st.looper.as_mut()?.layers.get_mut(slot)?.as_mut()
    }

    /// Remove a layer, keeping it for redo.
    pub(crate) fn delete_layer(&mut self, slot: usize) {
        let bpm = self.st.bpm;
        let Some(looper) = self.st.looper.as_mut() else {
            return;
        };
        let Some(layer) = looper.layers.get_mut(slot).and_then(Option::take) else {
            return;
        };
        looper.order.retain(|&l| usize::from(l) != slot);
        self.redo.push((slot, layer, looper.steps, bpm));
        if looper.count() == 0 {
            self.st.looper = None;
        }
        self.send(Cmd::ClearLayer(slot as u8));
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.st.looper.as_ref().is_some_and(|l| l.count() > 0)
    }

    /// Remove the most recently captured layer.
    pub(crate) fn undo(&mut self) {
        let Some(looper) = &self.st.looper else {
            return;
        };
        let slot = looper
            .order
            .iter()
            .rev()
            .map(|&l| usize::from(l))
            .find(|&l| looper.layers.get(l).is_some_and(Option::is_some))
            .or_else(|| {
                (0..LAYERS)
                    .rev()
                    .find(|&l| looper.layers.get(l).is_some_and(Option::is_some))
            });
        if let Some(slot) = slot {
            self.delete_layer(slot);
        }
    }

    /// Bring back the last removed layer.
    pub(crate) fn redo(&mut self) {
        let Some((slot, layer, steps, bpm)) = self.redo.pop() else {
            return;
        };
        if self.st.looper.is_none() {
            self.st.looper = Some(Looper::new(steps));
            self.st.bpm = bpm;
            self.send(Cmd::SetBpm(bpm));
            self.send(Cmd::SetLoopSteps(steps));
        }
        let Some(looper) = self.st.looper.as_mut() else {
            return;
        };
        // Use the original slot if it is free, otherwise any free slot.
        let slot = if looper.layers[slot].is_none() {
            slot
        } else if let Some(free) = looper.layers.iter().position(Option::is_none) {
            free
        } else {
            self.redo.push((slot, layer, steps, bpm));
            return;
        };
        looper.layers[slot] = Some(layer);
        looper.order.push(slot as u8);
        self.send_layer(slot);
        self.send(Cmd::LoopPlay(true));
    }

    pub(crate) fn toggle_layer(&mut self, slot: usize) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.muted = !layer.muted;
            let muted = layer.muted;
            self.send(Cmd::MuteLayer {
                layer: slot as u8,
                muted,
            });
        }
    }

    pub(crate) fn set_layer_volume(&mut self, slot: usize, volume: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.volume = volume.clamp(0.0, 1.0);
            let volume = layer.volume;
            self.send(Cmd::LayerVolume {
                layer: slot as u8,
                volume,
            });
        }
    }

    /// Give layer `slot` catalog entry `index` as its sound.
    pub(crate) fn set_layer_sound(&mut self, slot: usize, index: usize) {
        let Some(inst) = self.catalog.items.get(index).cloned() else {
            return;
        };
        if let Some(layer) = self.layer_mut(slot) {
            layer.sound = inst.key;
            self.send(Cmd::LayerSound {
                layer: slot as u8,
                sound: inst.sound,
            });
        }
    }

    pub(crate) fn set_layer_pan(&mut self, slot: usize, pan: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.pan = pan.clamp(-1.0, 1.0);
            let pan = layer.pan;
            self.send(Cmd::LayerPan {
                layer: slot as u8,
                pan,
            });
        }
    }

    pub(crate) fn set_layer_reverb(&mut self, slot: usize, reverb: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.reverb = reverb.clamp(0.0, 1.0);
            let reverb = layer.reverb;
            self.send(Cmd::LayerReverb {
                layer: slot as u8,
                reverb,
            });
        }
    }

    pub(crate) fn toggle_tidy(&mut self, slot: usize) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.tidy = !layer.tidy;
            self.send_layer(slot);
        }
    }

    pub(crate) fn draw_toast(&self, p: &Painter, safe: Rect, text: &str) {
        let style = inter(14.0, 500);
        let w =
            (theme::galley(p, text, style, theme::TEXT).size().x + 40.0).min(safe.width() - 32.0);
        let rect = Rect::from_center_size(
            pos2(safe.center().x, safe.top() + 20.0 + 22.0),
            vec2(w, 44.0),
        );
        widgets::surface(p, rect, 22.0, theme::SURFACE_3, theme::VIOLET);
        let label = theme::fit(p, text, style, w - 32.0);
        theme::text(
            p,
            rect.center(),
            Align2::CENTER_CENTER,
            &label,
            style,
            theme::TEXT,
        );
    }
}
