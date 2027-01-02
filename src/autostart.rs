//! Starting together with the desktop session on Linux.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::system::config_home;

fn path() -> PathBuf {
    config_home().join("autostart/jellybeacon.desktop")
}

/// The path of this program.
pub fn current_exe() -> io::Result<PathBuf> {
    std::env::current_exe().map(without_deleted)
}

/// Linux adds a note to the path once the file has been replaced by an update.
fn without_deleted(exe: PathBuf) -> PathBuf {
    match exe
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
    {
        Some(path) if !exe.exists() => path.into(),
        _ => exe,
    }
}

/// The file to start. An AppImage runs from a temporary folder, so in that case
/// it is the AppImage itself.
fn program(exe: PathBuf, appdir: Option<OsString>, appimage: Option<OsString>) -> PathBuf {
    match (appdir, appimage) {
        // These may also come from another AppImage that started this.
        (Some(dir), Some(image)) if !dir.is_empty() && exe.starts_with(&dir) => image.into(),
        _ => exe,
    }
}

fn exec_line() -> io::Result<String> {
    let exe = program(
        current_exe()?,
        std::env::var_os("APPDIR"),
        std::env::var_os("APPIMAGE"),
    );
    let exe = exe
        .to_str()
        .ok_or_else(|| io::Error::other("the path of this program is not valid UTF-8"))?;
    Ok(format!("Exec={}", quote(exe)))
}

/// Quote an argument as the Desktop Entry Specification asks for.
fn quote(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            // Backslashes are unescaped twice: in strings and in arguments.
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

pub fn is_enabled() -> bool {
    let Ok(exec) = exec_line() else {
        return false;
    };
    fs::read_to_string(path()).is_ok_and(|text| text.lines().any(|line| line == exec))
}

pub fn set(enabled: bool) -> io::Result<()> {
    let path = path();
    if !enabled {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Jellybeacon\n\
         Comment=Discord Rich Presence for Jellyfin\n\
         {}\n\
         Icon=jellybeacon\n\
         Terminal=false\n\
         StartupNotify=false\n",
        exec_line()?
    );
    fs::write(path, entry)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_program_after_an_update() {
        let clean = |path: &str| super::without_deleted(path.into());
        assert_eq!(clean("/no/such/j (deleted)").to_str(), Some("/no/such/j"));
        assert_eq!(clean("/no/such/j").to_str(), Some("/no/such/j"));
    }

    #[test]
    fn starts_the_appimage_itself() {
        let program = |exe: &str, dir: Option<&str>| {
            super::program(
                exe.into(),
                dir.map(Into::into),
                Some("/a/J.AppImage".into()),
            )
        };
        let inside = "/tmp/.mount_J/usr/bin/jellybeacon";
        assert_eq!(
            program(inside, Some("/tmp/.mount_J")).to_str(),
            Some("/a/J.AppImage")
        );
        assert_eq!(
            program(inside, Some("/tmp/.mount_X")).to_str(),
            Some(inside)
        );
        assert_eq!(program(inside, Some("")).to_str(), Some(inside));
        assert_eq!(program(inside, None).to_str(), Some(inside));
    }

    #[test]
    fn quoting() {
        assert_eq!(super::quote("/a b/c"), r#""/a b/c""#);
        assert_eq!(super::quote(r#"/50%/$x"\"#), r#""/50%%/\\$x\\"\\\\""#);
    }
}
