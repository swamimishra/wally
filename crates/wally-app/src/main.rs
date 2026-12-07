//! Wally single-binary entrypoint: headless `--update` runner or `iced` UI.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod storage;
mod ui;
mod updater;

use std::process::ExitCode;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "wally", version, about = "Lightweight daily wallpaper app")]
struct Cli {
    /// Run background wallpaper update and exit immediately (0 MB idle mode).
    #[arg(long)]
    update: bool,

    /// Fetch and print photo metadata without downloading files or modifying wallpaper.
    #[arg(long)]
    dry_run: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.update || cli.dry_run {
        match updater::run_update(cli.dry_run) {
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
    } else if let Err(err) = ui::run() {
        eprintln!("wally UI failed: {err}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
