//! Desktop entry point: `cargo run -p hum-app` opens Hum in a window (the
//! sidebar layout when it is wide, the phone layout when it is narrow).

// Release builds on Windows open no console window.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

fn main() {
    #[cfg(not(target_os = "android"))]
    hum_app::desktop_main();
}
