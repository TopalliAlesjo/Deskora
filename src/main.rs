//! Deskora: native VNC viewer for Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod args;
mod input;
mod platform;
mod preferences;
mod rfb;
mod session_window;
mod theme;
mod widgets;

use app::App;
use args::Args;
use eframe::egui;
use session_window::{HOME_MIN_SIZE, HOME_SIZE};

/// A release has no console: without this a fatal error would just close the window.
fn report_fatal_errors(interactive: bool) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let path = preferences::crash_log_path();
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let report = format!("Deskora {}\n{info}\n", env!("CARGO_PKG_VERSION"));
        let saved = std::fs::write(&path, report).is_ok();
        // A session thread ends only its session, and the interface explains it.
        if interactive && std::thread::current().name() == Some("main") {
            let details = if saved {
                format!("\n\nDettagli: {}", path.display())
            } else {
                String::new()
            };
            platform::show_error(&format!("Deskora si è chiuso per un errore.{details}"));
        }
    }));
}

fn main() -> eframe::Result {
    let args = Args::read();
    report_fatal_errors(!cfg!(debug_assertions) && args.screenshot.is_none());
    let size = if args.screenshot.is_some() {
        args.screenshot_size.unwrap_or(HOME_SIZE)
    } else {
        HOME_SIZE
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/deskora-icon.png"))
        .expect("Deskora window icon must be a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size(HOME_MIN_SIZE)
            .with_title("Deskora")
            .with_app_id("Deskora")
            .with_icon(icon),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Deskora",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, args)))),
    )
}
