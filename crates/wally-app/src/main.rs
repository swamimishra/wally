//! Wally single-binary entrypoint: headless `--update`, scheduler CLI, or `iced` UI.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod compose;
mod folders;
mod i18n;
mod icon;
mod icons;
mod storage;
mod tray;
mod ui;
mod updater;

use std::process::ExitCode;

use clap::Parser;
use wally_platform::{signal_wake, try_acquire_instance_lock};

const GUI_MUTEX_NAME: &str = "Local\\wally-gui";
pub(crate) const GUI_WAKE_EVENT_NAME: &str = "Local\\wally-show";

#[derive(Debug, Parser)]
#[command(name = "wally", version, about = "Lightweight daily wallpaper app")]
struct Cli {
    /// Run background wallpaper update and exit immediately (0 MB idle mode).
    #[arg(long)]
    update: bool,

    /// Force network refresh even if checked recently today.
    #[arg(long)]
    force: bool,

    /// Fetch and print photo metadata without downloading files or modifying wallpaper.
    #[arg(long)]
    dry_run: bool,

    /// Register the per-user background daily update task (no UAC required).
    #[arg(long)]
    install_task: bool,

    /// Remove the per-user background daily update task.
    #[arg(long)]
    uninstall_task: bool,

    /// Persist opt-in background tray mode enabled/disabled before launching.
    #[arg(long)]
    enable_tray: Option<bool>,

    /// Start hidden in the system tray when background tray mode is enabled.
    #[arg(long)]
    minimized: bool,

    /// Save a PNG of each main screen into this folder, then exit (used to make README screenshots).
    #[arg(long, value_name = "DIR", hide = true)]
    screenshots: Option<std::path::PathBuf>,

    /// Set this picture as the wallpaper with the platform backend, then exit (used by the
    /// desktop tests).
    #[arg(long, value_name = "FILE", hide = true)]
    set_wallpaper: Option<std::path::PathBuf>,

    /// Fit mode for `--set-wallpaper`: fill, fit, blur, stretch, tile, center or span.
    #[arg(long, value_name = "MODE", hide = true, requires = "set_wallpaper")]
    fit: Option<String>,

    /// With `--set-wallpaper`, also set the lock screen picture.
    #[arg(long, hide = true, requires = "set_wallpaper")]
    lock_screen: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if let Some(enabled) = cli.enable_tray {
        if let Err(err) = apply_tray_preference(enabled) {
            eprintln!("wally failed to save tray preference: {err}");
            return ExitCode::FAILURE;
        }
        if !cli.update && !cli.dry_run && !cli.install_task && !cli.uninstall_task {
            return ExitCode::SUCCESS;
        }
    }

    if let Some(file) = cli.set_wallpaper.as_deref() {
        return set_wallpaper_command(file, cli.fit.as_deref(), cli.lock_screen);
    }

    if cli.install_task {
        return handle_task_command(true);
    }
    if cli.uninstall_task {
        return handle_task_command(false);
    }

    if cli.update || cli.dry_run {
        match updater::run_update(cli.dry_run, cli.force) {
            Ok(outcome) => {
                if let Some(summary) = outcome {
                    println!("{summary}");
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("wally update failed: {err}");
                ExitCode::FAILURE
            }
        }
    } else {
        let Ok(Some(_gui_guard)) = try_acquire_instance_lock(GUI_MUTEX_NAME) else {
            let _ = signal_wake(GUI_WAKE_EVENT_NAME);
            return ExitCode::SUCCESS;
        };
        if let Err(err) = ui::run(cli.minimized, cli.screenshots) {
            eprintln!("wally UI failed: {err}");
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

fn handle_task_command(install: bool) -> ExitCode {
    let rotation_hours = storage::AppStorage::open_default()
        .and_then(|s| s.load_settings())
        .map_or(0, |s| s.rotation_interval.hours());
    match updater::sync_task_schedule(install, rotation_hours) {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("wally schedule command failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn set_wallpaper_command(file: &std::path::Path, fit: Option<&str>, lock_screen: bool) -> ExitCode {
    let fit = match fit {
        None => wally_core::FitMode::default(),
        Some(name) => match wally_core::FitMode::ALL
            .into_iter()
            .find(|mode| mode.label().eq_ignore_ascii_case(name))
        {
            Some(mode) => mode,
            None => {
                eprintln!(
                    "unknown fit mode {name:?}; use fill, fit, blur, stretch, tile, center or span"
                );
                return ExitCode::FAILURE;
            }
        },
    };
    let path = match file.canonicalize() {
        Ok(path) => path,
        Err(err) => {
            eprintln!("cannot open {}: {err}", file.display());
            return ExitCode::FAILURE;
        }
    };
    let result = wally_platform::default_wallpaper_backend().and_then(|backend| {
        match storage::AppStorage::open_default() {
            Ok(store) => compose::set_wallpaper(&store, backend.as_ref(), &path, "cli", fit),
            Err(_) => backend.set_wallpaper(&path, fit),
        }
    });
    if let Err(err) = result {
        eprintln!("wallpaper not set: {err}");
        return ExitCode::FAILURE;
    }
    println!("wallpaper set ({fit})");
    if lock_screen {
        match wally_platform::default_lock_screen_setter().set_lock_screen(&path) {
            Ok(()) => println!("lock screen set"),
            Err(err) => {
                eprintln!("lock screen not set: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn apply_tray_preference(enabled: bool) -> Result<(), storage::StorageError> {
    let store = storage::AppStorage::open_default()?;
    let mut settings = store.load_settings()?;
    settings.background_tray_mode = enabled;
    store.save_settings(&settings)
}
