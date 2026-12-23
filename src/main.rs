#![cfg_attr(
    all(windows, not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]
// The UI is Windows-only, so the core modules look unused when building the
// non-Windows test harness.
#![cfg_attr(not(windows), allow(dead_code))]

mod address;
mod config;
mod ipc;

#[cfg(windows)]
mod browser;

fn main() {
    #[cfg(windows)]
    {
        if let Err(error) = browser::run() {
            eprintln!("hare: {error}");
        }
    }

    #[cfg(not(windows))]
    {
        eprintln!(
            "hare is a Windows browser (UI uses tao + WebView2).\n\
             This build was compiled for a non-Windows host; run `cargo test` for the core logic."
        );
    }
}
