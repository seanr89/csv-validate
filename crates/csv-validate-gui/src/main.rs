//! `csv-validate` desktop client entry point.
//!
//! A cross-platform pure-Rust `egui`/`eframe` application that lets users pick a specification,
//! drag-and-drop a delimited file, validate records in-process, and inspect statistics and errors.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--smoke-test") {
        match run_smoke_test() {
            Ok(json) => {
                println!("{json}");
                return Ok(());
            }
            Err(err) => {
                eprintln!("Smoke test failed: {err:#}");
                std::process::exit(2);
            }
        }
    }

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("CSV Validate")
        .with_app_id("com.seanr89.csv-validate")
        .with_inner_size([1120.0, 740.0])
        .with_min_inner_size([860.0, 560.0])
        .with_drag_and_drop(true);
    match csv_validate_gui::load_app_icon() {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(err) => eprintln!("Warning: {err}"),
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "CSV Validate",
        options,
        Box::new(|cc| Ok(Box::new(app::ClientApp::new(cc)))),
    )
}

fn run_smoke_test() -> anyhow::Result<String> {
    let engine = csv_validate_gui::engine::Engine::discover()?;
    let report = engine.list_specs()?;
    Ok(serde_json::to_string_pretty(&report)?)
}
