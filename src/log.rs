//! Logging to the console, a rotating file and any open settings windows.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::config::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Verbose,
    Info,
    Warning,
    Error,
    Critical,
}

impl Level {
    pub const ALL: [Level; 6] = [
        Level::Debug,
        Level::Verbose,
        Level::Info,
        Level::Warning,
        Level::Error,
        Level::Critical,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Verbose => "VERBOSE",
            Level::Info => "INFO",
            Level::Warning => "WARNING",
            Level::Error => "ERROR",
            Level::Critical => "CRITICAL",
        }
    }

    pub fn parse(name: &str) -> Option<Level> {
        let name = name.trim();
        Level::ALL
            .into_iter()
            .find(|level| level.name().eq_ignore_ascii_case(name))
    }
}

/// Lines kept for a settings window that is opened later.
const HISTORY: usize = 200;

struct LogFile {
    path: PathBuf,
    file: File,
    size: u64,
    level: Level,
    max_bytes: u64,
    max_files: u32,
}

struct State {
    console: Level,
    file: Option<LogFile>,
    history: VecDeque<String>,
    windows: Vec<Sender<String>>,
}

static STATE: Mutex<State> = Mutex::new(State {
    console: Level::Info,
    file: None,
    history: VecDeque::new(),
    windows: Vec::new(),
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // The log says what you watch, so keep it private.
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

fn numbered(path: &Path, n: u32) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{n}"));
    name.into()
}

impl LogFile {
    fn rotate(&mut self) -> std::io::Result<()> {
        for n in (1..self.max_files).rev() {
            let _ = fs::rename(numbered(&self.path, n), numbered(&self.path, n + 1));
        }
        if self.max_files > 0 {
            fs::rename(&self.path, numbered(&self.path, 1))?;
        }
        self.file = open(&self.path)?;
        self.size = self.file.metadata()?.len();
        Ok(())
    }

    fn write(&mut self, line: &str) {
        let len = line.len() as u64;
        if self.max_bytes > 0
            && self.max_files > 0
            && self.size > 0
            && self.size + len > self.max_bytes
        {
            let _ = self.rotate();
        }
        if self.file.write_all(line.as_bytes()).is_ok() {
            self.size += len;
        }
    }
}

pub fn configure(config: &Config, path: &Path) {
    let file = open(path).and_then(|file| {
        let size = file.metadata()?.len();
        Ok(LogFile {
            path: path.to_owned(),
            file,
            size,
            level: config.log_level_file,
            max_bytes: config.log_max_bytes,
            max_files: config.log_max_files,
        })
    });
    let error = file.as_ref().err().map(ToString::to_string);
    {
        let mut state = state();
        state.console = config.log_level;
        state.file = file.ok();
    }
    if let Some(e) = error {
        write(Level::Warning, format!("Cannot Write Log File: {e}"));
    }
}

/// Send a settings window everything logged from now on, preceded by the
/// recent history.
pub fn subscribe(window: Sender<String>) {
    let mut state = state();
    for line in &state.history {
        let _ = window.send(line.clone());
    }
    state.windows.push(window);
}

/// Send a line other than a log message to all settings windows.
pub fn broadcast(line: &str) {
    state()
        .windows
        .retain(|window| window.send(line.to_owned()).is_ok());
}

pub fn write(level: Level, message: String) {
    let mut state = state();
    let to_console = level >= state.console;
    let to_file = state.file.as_ref().is_some_and(|f| level >= f.level);
    if !to_console && !to_file {
        return;
    }
    let message = message.replace(['\n', '\r'], " ");
    let time = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S,%3f");
    let line = format!("{time} {} RPC {message}\n", level.name());

    if to_file && let Some(file) = &mut state.file {
        file.write(&line);
    }
    if to_console {
        let _ = std::io::stdout().lock().write_all(line.as_bytes());
        let line = format!("log {} {message}", level.name());
        state
            .windows
            .retain(|window| window.send(line.clone()).is_ok());
        if state.history.len() == HISTORY {
            state.history.pop_front();
        }
        state.history.push_back(line);
    }
}

macro_rules! debug { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Debug, format!($($t)*)) } }
macro_rules! verbose { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Verbose, format!($($t)*)) } }
macro_rules! info { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Info, format!($($t)*)) } }
macro_rules! warning { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Warning, format!($($t)*)) } }
macro_rules! error { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Error, format!($($t)*)) } }
pub(crate) use {debug, error, info, verbose, warning};
