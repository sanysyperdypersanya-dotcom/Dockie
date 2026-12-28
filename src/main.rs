//! Dockie: a small desktop browser built on the Servo engine with an egui
//! interface (toolbar on top, tabs at the bottom).

// Release builds are GUI applications: Windows does not attach a console
// (Windows Terminal / conhost) when Dockie or its content processes start.
// Debug builds keep the console so logs stay visible during development.
#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod app;
mod compat;
mod cookies_bridge;
mod engine;
mod keymap;
mod start_page;
mod ui;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Servo 0.9 ships Stylo with `:has()` and `:nth-child(... of ...)`
    // disabled by default, while modern sites rely on them. Enable them
    // before any stylesheet is parsed. (`@container` rules are not compiled
    // into Servo's Stylo build at all; Google's are translated to `@media`
    // by the user script in `compat.rs`.)
    stylo_static_prefs::set_pref!("layout.css.has-selector.enabled", true);
    stylo_static_prefs::set_pref!("layout.css.nth-child-of.enabled", true);

    let args: Vec<String> = std::env::args().collect();

    // Servo starts each page process by running this same executable again.
    if args.get(1).map(String::as_str) == Some("--content-process") {
        let Some(token) = args.get(2) else {
            eprintln!("dockie: --content-process needs a token");
            return ExitCode::from(2);
        };
        servo::run_content_process(token.clone());
        return ExitCode::SUCCESS;
    }

    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        eprintln!("dockie: could not install the TLS crypto provider");
    }

    // Every non-flag argument is an address to open in its own tab.
    let initial_urls: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .cloned()
        .collect();

    let event_loop = match winit::event_loop::EventLoop::<app::UserEvent>::with_user_event().build()
    {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("dockie: could not start the event loop: {error}");
            return ExitCode::FAILURE;
        },
    };
    let proxy = event_loop.create_proxy();
    let mut app = app::App::new(proxy, initial_urls);
    match event_loop.run_app(&mut app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("dockie: event loop error: {error}");
            ExitCode::FAILURE
        },
    }
}
