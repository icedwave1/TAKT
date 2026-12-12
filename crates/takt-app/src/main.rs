//! TAKT — Windows 11 system tuner (AMD / Intel + NVIDIA).
//!
//! The binary only wires the shell: all system access lives in `takt-core`.
//! Text modes live in `cli` so verification never depends on a window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cli;
mod settings;
mod theme;
mod views;
mod widgets;

use app::TaktApp;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::wants_cli(&args) {
        std::process::exit(cli::run(&args));
    }

    // UI start-up switches: handy for screenshots and for jumping to a module.
    let mut start_view: Option<app::View> = None;
    let mut expand_first = false;
    let mut confirm = false;
    for arg in &args {
        if let Some(value) = arg.strip_prefix("--view=") {
            start_view = parse_view(value);
        } else if arg == "--expand-first" {
            expand_first = true;
        } else if arg == "--confirm" {
            confirm = true;
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 860.0])
            .with_min_inner_size([1080.0, 700.0])
            .with_title("TAKT")
            .with_icon(theme::app_icon(256))
            .with_app_id("takt"),
        ..Default::default()
    };

    eframe::run_native(
        "TAKT",
        options,
        Box::new(move |cc| {
            let mut app = TaktApp::new(cc);
            app.apply_start_args(start_view, expand_first, confirm);
            Ok(Box::new(app))
        }),
    )
}

fn parse_view(value: &str) -> Option<app::View> {
    match value {
        "overview" | "обзор" => Some(app::View::Overview),
        "journal" | "журнал" => Some(app::View::Journal),
        other => {
            let rest = other
                .strip_prefix("module:")
                .or_else(|| other.strip_prefix("module"))?;
            let number: usize = rest.trim_start_matches(':').parse().ok()?;
            takt_core::types::ModuleId::ALL
                .get(number.saturating_sub(1))
                .copied()
                .map(app::View::Module)
        }
    }
}
