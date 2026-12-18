#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Stash - an instant, offline scratchpad for Windows.

mod app;
mod platform;
mod state;
mod ui;

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use stash_core::Store;

use crate::platform::paths::AppPaths;
use crate::platform::single_instance::SingleInstance;
use crate::platform::window;

struct FileLogger {
    file: Mutex<File>,
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{} [{}] {}", utc_hms(), record.level(), record.args());
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

fn utc_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = secs % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

fn init_logging(paths: &AppPaths) {
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(&paths.log_path)
    {
        Ok(file) => {
            let logger = FileLogger {
                file: Mutex::new(file),
            };
            if log::set_boxed_logger(Box::new(logger)).is_ok() {
                log::set_max_level(log::LevelFilter::Info);
            }
        }
        Err(err) => {
            eprintln!(
                "stash: could not open log file {}: {err}",
                paths.log_path.display()
            );
        }
    }
}

fn main() {
    // Installer/uninstaller helper: ask the running instance to exit cleanly
    // without taking the single-instance mutex or touching user data.
    if std::env::args().skip(1).any(|arg| arg == "--quit") {
        app::request_quit();
        return;
    }

    let paths = match AppPaths::resolve() {
        Ok(paths) => paths,
        Err(err) => {
            window::error_box(
                "Stash",
                &format!("Stash could not find its data folders:\n\n{err:#}"),
            );
            return;
        }
    };
    if let Err(err) = paths.ensure_dirs() {
        window::error_box(
            "Stash",
            &format!("Stash could not create its data folders:\n\n{err:#}"),
        );
        return;
    }
    init_logging(&paths);
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
    }));
    log::info!("--- Stash {} starting ---", env!("CARGO_PKG_VERSION"));

    if let Err(err) = run(paths) {
        log::error!("fatal: {err:#}");
        window::error_box("Stash", &format!("Stash could not start:\n\n{err:#}"));
    }
}

fn run(paths: AppPaths) -> Result<()> {
    let instance = SingleInstance::acquire()?;
    if !instance.is_single() {
        log::info!("another instance is already running; exiting this launch");
        return Ok(());
    }

    let store = Store::open(&paths.db_path).map_err(|err| {
        anyhow::anyhow!("opening the database {}: {err}", paths.db_path.display())
    })?;
    let count = store.count_entries().unwrap_or_else(|err| {
        log::warn!("could not count entries: {err}");
        0
    });
    log::info!(
        "database ready: {} ({count} entries)",
        paths.db_path.display()
    );

    let recovered = state::recover_editor(&store, Instant::now());
    if recovered.is_some() {
        log::info!("restoring an unsaved draft from the last session");
    }

    app::run(store, recovered)
}
