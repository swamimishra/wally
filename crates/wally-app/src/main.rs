//! Wally single-binary entrypoint: headless `--update`, scheduler CLI, or `iced` UI.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

fn apply_tray_preference(enabled: bool) -> Result<(), storage::StorageError> {
    let store = storage::AppStorage::open_default()?;
    let mut settings = store.load_settings()?;
    settings.background_tray_mode = enabled;
    store.save_settings(&settings)
}
