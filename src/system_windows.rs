//! What Windows does in its own way: folders, opening things, and the console.
#![allow(unsafe_code)]

use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW,
};
use windows::core::{HSTRING, w};

/// Where programs keep their settings. Other users cannot read it.
pub fn config_home() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// Files are as private as the folder they are in.
pub fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

pub fn make_private(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Open a file in the text editor, as nothing else knows these files.
pub fn open_file(path: &Path) -> io::Result<()> {
    Command::new("notepad.exe").arg(path).spawn().map(drop)
}

/// Tell the user that the program cannot go on. There is no console to write to.
pub fn show_error(message: &str) {
    eprintln!("jellybeacon: {message}");
    let message = HSTRING::from(format!("Jellybeacon has a problem: {message}"));
    // SAFETY: Both strings are valid.
    unsafe { MessageBoxW(None, &message, w!("Jellybeacon"), MB_OK | MB_ICONERROR) };
}

/// Write to the terminal this was started from, if there is one.
pub fn attach_console() {
    // SAFETY: No preconditions.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Let the next window come to the front, even if it belongs to another process.
pub fn allow_focus() {
    // SAFETY: No preconditions.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}
