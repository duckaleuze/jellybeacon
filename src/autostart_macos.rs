//! Starting when the user logs in to the Mac, which reads this file then.

use std::fs;
use std::io;
use std::path::PathBuf;

const ID: &str = "io.github.duckaleuze.jellybeacon";

/// The path of this program.
pub fn current_exe() -> io::Result<PathBuf> {
    std::env::current_exe()
}

fn path() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(format!("Library/LaunchAgents/{ID}.plist"))
}

fn agent(exe: &str) -> String {
    let exe = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{ID}</string>
    <key>ProgramArguments</key><array><string>{exe}</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

fn own_agent() -> io::Result<String> {
    let exe = current_exe()?;
    let exe = exe
        .to_str()
        .ok_or_else(|| io::Error::other("the path of this program is not valid UTF-8"))?;
    Ok(agent(exe))
}

pub fn is_enabled() -> bool {
    own_agent().is_ok_and(|agent| fs::read_to_string(path()).is_ok_and(|text| text == agent))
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
    fs::write(path, own_agent()?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_the_path() {
        assert!(super::agent("/A & B/<c>").contains("<string>/A &amp; B/&lt;c&gt;</string>"));
    }
}
