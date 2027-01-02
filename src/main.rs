//! Shows what you are playing on Jellyfin in your Discord status.

// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg_attr(windows, path = "autostart_windows.rs")]
#[cfg_attr(target_os = "macos", path = "autostart_macos.rs")]
mod autostart;
mod config;
mod daemon;
mod discord;
mod gui;
mod http;
mod jellyfin;
#[cfg_attr(windows, path = "link_windows.rs")]
mod link;
mod log;
mod metadata;
#[cfg_attr(windows, path = "pipe_windows.rs")]
mod pipe;
mod presence;
mod signal;
#[cfg_attr(windows, path = "system_windows.rs")]
mod system;
#[cfg_attr(not(target_os = "linux"), path = "tray_desktop.rs")]
mod tray;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use lexopt::prelude::*;

use crate::config::Config;
use crate::signal::Signal;

const HELP: &str = "\
Shows what you are playing on Jellyfin in your Discord status

Usage: jellybeacon [OPTIONS]

Without options, it runs in the background with a tray icon. Run it again to
open the settings window.

Options:
      --headless            Run in the terminal, without a tray icon or window
  -i, --ini-path PATH       Path to the INI file
  -l, --log-path PATH       Path to the log file
  -o, --override KEY=VALUE  Override a setting (e.g., -o LOG_LEVEL=DEBUG)
  -h, --help                Show this help
      --version             Show the version";

pub struct Options {
    pub ini_path: PathBuf,
    pub log_path: PathBuf,
    pub overrides: Vec<(String, String)>,
}

enum Mode {
    Background,
    Headless,
    Settings,
}

fn parse_args() -> Result<Option<(Mode, Options)>, lexopt::Error> {
    let dir = system::config_home().join("jellybeacon");
    let mut mode = Mode::Background;
    let mut options = Options {
        ini_path: dir.join("jellybeacon.ini"),
        log_path: dir.join("jellybeacon.log"),
        overrides: Vec::new(),
    };
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            Short('h') | Long("help") => {
                system::attach_console();
                println!("{HELP}");
                return Ok(None);
            }
            Long("version") => {
                system::attach_console();
                println!("jellybeacon {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Short('i') | Long("ini-path") => options.ini_path = parser.value()?.into(),
            Short('l') | Long("log-path") => options.log_path = parser.value()?.into(),
            Short('o') | Long("override") => {
                let value = parser.value()?.string()?;
                match value.split_once('=') {
                    Some((key, value)) if !key.trim().is_empty() => {
                        let entry = (key.trim().to_owned(), value.trim().to_owned());
                        options.overrides.push(entry);
                    }
                    _ => return Err(format!("invalid override '{value}'").into()),
                }
            }
            Long("headless") => mode = Mode::Headless,
            // Used internally to open the window.
            Long("settings") => mode = Mode::Settings,
            _ => return Err(arg.unexpected()),
        }
    }
    // The window is another process, so it needs absolute paths.
    options.ini_path = std::path::absolute(&options.ini_path)
        .map_err(|e| lexopt::Error::from(format!("invalid INI path: {e}")))?;
    options.log_path = std::path::absolute(&options.log_path)
        .map_err(|e| lexopt::Error::from(format!("invalid log path: {e}")))?;
    Ok(Some((mode, options)))
}

fn run_headless(options: &Options) -> ExitCode {
    system::attach_console();
    match Config::load(&options.ini_path, &options.overrides) {
        Ok(config) => {
            log::configure(&config, &options.log_path);
            presence::run(config, &options.ini_path, &Arc::new(Signal::default()));
        }
        Err(e) => eprintln!("jellybeacon: cannot read {:?}: {e}", options.ini_path),
    }
    // It only ever returns because of an error.
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let (mode, options) = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            system::attach_console();
            eprintln!("jellybeacon: {e}\nTry --help.");
            return ExitCode::from(2);
        }
    };
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        system::show_error("cannot set up encryption");
        return ExitCode::FAILURE;
    }
    match mode {
        Mode::Background => daemon::run(options),
        Mode::Headless => run_headless(&options),
        Mode::Settings => gui::run(options),
    }
}
