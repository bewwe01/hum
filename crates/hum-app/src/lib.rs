//! Hum: UI and audio glue. The synth itself lives in `hum-engine`.

mod app;
mod audio;
mod catalog;
mod desktop;
#[cfg(not(target_os = "android"))]
mod devshots;
mod export;
mod icons;
mod input;
mod keyboard;
mod looping;
mod midi;
mod platform;
mod roll;
mod screens;
mod state;
mod theme;
mod watchdog;
mod widgets;

pub use app::HumApp;

use std::rc::Rc;

use app::Hooks;
use platform::Platform;

/// Version shown in Settings. Release builds set `HUM_VERSION` from the git
/// tag; other builds fall back to the crate version.
pub const VERSION: &str = match option_env!("HUM_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[cfg(not(target_os = "android"))]
use eframe::egui;
use winit::application::ApplicationHandler;
use winit::event_loop::{ActiveEventLoop, EventLoop};

/// Wraps eframe's winit application so we can see lifecycle events
/// (suspend / resume) that eframe does not forward to the app.
struct Lifecycle<'a> {
    inner: eframe::EframeWinitApplication<'a>,
    hooks: Rc<Hooks>,
}

impl ApplicationHandler<eframe::UserEvent> for Lifecycle<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        log::info!("lifecycle: resumed");
        self.hooks.watchdog.set_foreground(true);
        // Back in the foreground: reopen the audio stream. (On the very
        // first resume the app does not exist yet; it opens the stream
        // itself when it is created.)
        if let Some(audio) = self.hooks.audio.borrow_mut().as_mut() {
            audio.start();
        }
        self.inner.resumed(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        log::info!("lifecycle: suspended");
        self.hooks.watchdog.set_foreground(false);
        // In the background: stop making sound and release the audio device.
        if let Some(audio) = self.hooks.audio.borrow_mut().as_mut() {
            audio.stop();
        }
        self.hooks.was_suspended.set(true);
        self.hooks.flush_save();
        self.inner.suspended(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        self.inner.window_event(event_loop, window_id, event);
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: winit::event::StartCause) {
        self.inner.new_events(event_loop, cause);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: eframe::UserEvent) {
        self.inner.user_event(event_loop, event);
    }

    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        self.inner.device_event(event_loop, device_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.about_to_wait(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.hooks.flush_save();
        self.inner.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.memory_warning(event_loop);
    }
}

fn run(
    event_loop: EventLoop<eframe::UserEvent>,
    options: eframe::NativeOptions,
    platform: Platform,
) {
    let hooks = Rc::new(Hooks::default());
    let app_hooks = hooks.clone();
    let inner = eframe::create_native(
        "Hum",
        options,
        Box::new(move |cc| Ok(Box::new(HumApp::new(cc, platform, app_hooks)))),
        &event_loop,
    );
    let mut app = Lifecycle {
        inner,
        hooks: hooks.clone(),
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop ended with an error: {err}");
    }
    // Save, and close the audio stream, before the process winds down.
    hooks.flush_save();
    hooks.audio.borrow_mut().take();
}

/// Desktop dev mode: a 390x844 window (844x390 with `HUM_LANDSCAPE=1`),
/// the mouse acts as a finger.
#[cfg(not(target_os = "android"))]
pub fn desktop_main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Hum")
            .with_inner_size(window_size())
            .with_min_inner_size([360.0, 560.0])
            .with_icon(std::sync::Arc::new(window_icon())),
        ..Default::default()
    };
    let event_loop = EventLoop::<eframe::UserEvent>::with_user_event()
        .build()
        .expect("failed to create the event loop");
    run(event_loop, options, Platform::desktop());
}

/// Android entry point, called by android-activity's NativeActivity glue.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid as _;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("hum"),
    );
    let options = eframe::NativeOptions {
        android_app: Some(app.clone()),
        ..Default::default()
    };
    let platform = Platform::android(app.clone());
    let event_loop = EventLoop::<eframe::UserEvent>::with_user_event()
        .with_android_app(app)
        .build()
        .expect("failed to create the event loop");
    run(event_loop, options, platform);
}

/// The window's first size: `HUM_SIZE=WxH` (screenshots), a phone shape for
/// `HUM_LANDSCAPE` / `HUM_SHOTS`, otherwise the size it had last time
/// (1440 x 900 the first time).
#[cfg(not(target_os = "android"))]
fn window_size() -> [f32; 2] {
    if let Some(size) = std::env::var("HUM_SIZE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
    }) {
        return size;
    }
    if std::env::var_os("HUM_LANDSCAPE").is_some() {
        return [844.0, 390.0];
    }
    if std::env::var_os("HUM_SHOTS").is_some() {
        return [390.0, 844.0];
    }
    let saved = state::Store::new(Platform::desktop().data_dir())
        .load()
        .window
        .filter(|[w, h]| (360.0..=8000.0).contains(w) && (560.0..=8000.0).contains(h));
    saved.unwrap_or([1440.0, 900.0])
}

/// Hum's icon, drawn in code: an amber wave on a dark rounded square.
#[cfg(not(target_os = "android"))]
fn window_icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    let bg = [0x0Eu8, 0x0B, 0x1A];
    let amber = [0xFFu8, 0xB5, 0x47];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square, radius 14, with a soft edge.
            let r = 14.0;
            let dx = (fx - fx.clamp(r, N as f32 - r)).abs();
            let dy = (fy - fy.clamp(r, N as f32 - r)).abs();
            let inside = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            // One and a half periods of a sine wave across the middle.
            let t = (fx - 10.0) / 44.0;
            let wave_y = 32.0 - 13.0 * (t * std::f32::consts::TAU * 1.5).sin();
            let on_wave = if (0.0..=1.0).contains(&t) {
                (3.6 - (fy - wave_y).abs()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let i = (y * N + x) * 4;
            for c in 0..3 {
                let v = f32::from(bg[c]) * (1.0 - on_wave) + f32::from(amber[c]) * on_wave;
                rgba[i + c] = v.round() as u8;
            }
            rgba[i + 3] = (inside * 255.0).round() as u8;
        }
    }
    egui::IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
}
