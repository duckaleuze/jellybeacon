//! What Linux and Macs do in their own way: folders, private files and opening things.

use std::fs::{self, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

/// Where programs keep their settings.
pub fn config_home() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => std::env::home_dir()
            .unwrap_or_default()
            .join(if cfg!(target_os = "macos") {
                "Library/Application Support"
            } else {
                ".config"
            }),
    }
}

/// A folder for the socket, private to the user, unlike /tmp.
#[cfg(target_os = "linux")]
pub fn runtime_dir() -> io::Result<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set; try --headless"))
}

#[cfg(target_os = "macos")]
pub fn runtime_dir() -> io::Result<PathBuf> {
    let dir = config_home().join("jellybeacon");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Only the user may read and write a new file.
pub fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options.mode(0o600)
}

/// Do the same to a file that exists.
pub fn make_private(path: &Path) -> io::Result<()> {
    if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Open a file in the default application.
pub fn open_file(path: &Path) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        // In the text editor, as nothing else knows these files.
        command.arg("-t");
        command
    } else {
        Command::new("xdg-open")
    };
    let mut child = command
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}

/// Tell the user that the program cannot go on.
pub fn show_error(message: &str) {
    eprintln!("jellybeacon: {message}");
}

pub fn attach_console() {}

pub fn allow_focus() {}
