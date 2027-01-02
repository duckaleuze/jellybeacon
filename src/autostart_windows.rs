//! Starting together with Windows.

use std::io;
use std::path::PathBuf;
use windows_registry::CURRENT_USER;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Jellybeacon";

/// The path of this program.
pub fn current_exe() -> io::Result<PathBuf> {
    std::env::current_exe()
}

fn command() -> io::Result<String> {
    Ok(format!("\"{}\"", current_exe()?.display()))
}

pub fn is_enabled() -> bool {
    let saved = CURRENT_USER
        .open(KEY)
        .and_then(|key| key.get_string(NAME))
        .ok();
    saved.is_some_and(|saved| command().is_ok_and(|command| command == saved))
}

pub fn set(enabled: bool) -> io::Result<()> {
    let key = CURRENT_USER.create(KEY).map_err(io::Error::other)?;
    if enabled {
        key.set_string(NAME, &command()?).map_err(io::Error::other)
    } else if key.get_string(NAME).is_ok() {
        key.remove_value(NAME).map_err(io::Error::other)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn turns_on_and_off() {
        super::set(false).unwrap();
        assert!(!super::is_enabled());
        super::set(true).unwrap();
        assert!(super::is_enabled());
        super::set(false).unwrap();
        super::set(false).unwrap();
        assert!(!super::is_enabled());
    }
}
