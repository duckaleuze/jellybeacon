//! Reading and writing `jellybeacon.ini`, by the rules of Python's
//! `configparser`.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::log::{Level, warning};

const TEMPLATE: &str = include_str!("../jellybeacon.ini");

enum Line {
    /// A comment, blank line, or anything else to be kept as it is.
    Other(String),
    Entry {
        key: String,
        value: String,
    },
}

/// The `[DEFAULT]` section of an INI file. Keys are not case sensitive.
pub struct Ini {
    lines: Vec<Line>,
    /// Other sections, kept as they are.
    rest: String,
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut ini = Ini {
            lines: Vec::new(),
            rest: String::new(),
        };
        let mut in_default = false;
        for raw in text.trim_start_matches('\u{feff}').lines() {
            let line = raw.trim();
            if line.starts_with('[') && line.ends_with(']') {
                in_default = line == "[DEFAULT]";
                if in_default {
                    continue;
                }
            }
            if !in_default {
                if !line.is_empty() || !ini.rest.is_empty() {
                    ini.rest.push_str(raw);
                    ini.rest.push('\n');
                }
                continue;
            }
            if line.is_empty() || line.starts_with(['#', ';']) {
                ini.lines.push(Line::Other(raw.to_owned()));
            } else if raw.starts_with([' ', '\t'])
                && let Some(Line::Entry { value, .. }) = ini.lines.last_mut()
            {
                // An indented line continues the value above it.
                value.push('\n');
                value.push_str(&line.replace("%%", "%"));
            } else if let Some((key, value)) = line.split_once(['=', ':']) {
                ini.lines.push(Line::Entry {
                    key: key.trim().to_lowercase(),
                    value: value.trim().replace("%%", "%"),
                });
            } else {
                ini.lines.push(Line::Other(raw.to_owned()));
            }
        }
        ini
    }

    /// Load the file, creating it first if necessary, and keep it private.
    pub fn load(path: &Path) -> io::Result<Ini> {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let ini = Ini::parse(TEMPLATE);
                ini.save(path)?;
                return Ok(ini);
            }
            other => other?,
        };
        if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            // Not possible if it belongs to someone else, which is fine.
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        Ok(Ini::parse(&text))
    }

    /// Replace the file in one step, readable by the user only, as it holds
    /// API keys.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        // Write through a symlink rather than replacing it.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut temp = path.as_os_str().to_owned();
        temp.push(format!(".{}.tmp", std::process::id()));
        let temp = PathBuf::from(temp);
        let _ = fs::remove_file(&temp);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = file
            .write_all(self.render().as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&temp, &path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    fn render(&self) -> String {
        let mut text = String::from("[DEFAULT]\n");
        for line in &self.lines {
            match line {
                Line::Other(raw) => text.push_str(raw),
                Line::Entry { key, value } => {
                    let value = value.replace('%', "%%").replace('\n', "\n\t");
                    text.push_str(&format!("{key} = {value}"));
                }
            }
            text.push('\n');
        }
        text.push_str(&self.rest);
        text
    }

    /// The value of a key, if it is there and not empty.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.raw(key).filter(|value| !value.is_empty())
    }

    fn raw(&self, name: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|line| match line {
            Line::Entry { key, value } if key.eq_ignore_ascii_case(name) => Some(value.as_str()),
            _ => None,
        })
    }

    pub fn set(&mut self, name: &str, new: &str) {
        let new = new.trim();
        for line in self.lines.iter_mut().rev() {
            if let Line::Entry { key, value } = line
                && key.eq_ignore_ascii_case(name)
            {
                new.clone_into(value);
                return;
            }
        }
        let entry = Line::Entry {
            key: name.to_lowercase(),
            value: new.to_owned(),
        };
        // Add it after the last entry, before any trailing blank lines.
        let at = self
            .lines
            .iter()
            .rposition(|line| matches!(line, Line::Entry { .. }))
            .map_or(self.lines.len(), |i| i + 1);
        self.lines.insert(at, entry);
    }

    pub fn boolean(&self, key: &str, default: bool) -> bool {
        match self.get(key).map(str::to_lowercase).as_deref() {
            Some("1" | "yes" | "true" | "on") => true,
            Some("0" | "no" | "false" | "off") => false,
            Some(_) => {
                warning!("Invalid Value in INI Config: {key}");
                default
            }
            None => default,
        }
    }

    pub fn number(&self, key: &str, default: i64) -> i64 {
        match self.get(key).map(str::parse) {
            Some(Ok(number)) => number,
            Some(Err(_)) => {
                warning!("Invalid Value in INI Config: {key}");
                default
            }
            None => default,
        }
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        split_list(self.get(key).unwrap_or(""))
    }
}

pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', ';', '|'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicField {
    Track,
    Artist,
    Album,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Padding {
    Off,
    Black,
    Transparent,
}

/// Which libraries or tags to show.
#[derive(Clone, Debug)]
pub struct Filter {
    pub allow: bool,
    pub items: Vec<String>,
}

impl Filter {
    pub fn permits(&self, matches: bool) -> bool {
        self.items.is_empty() || matches == self.allow
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub api_key: String,
    pub username: String,
    pub device_id: Option<String>,
    pub client_id: Option<String>,
    pub tmdb_key: Option<String>,
    pub tmdb_languages: Vec<String>,
    pub always_tmdb: bool,
    pub season_over_series: bool,
    pub textless_posters: bool,
    pub padding: Padding,
    pub search_musicbrainz: bool,
    pub always_coverart: bool,
    pub release_over_group: bool,
    /// Highest priority first.
    pub media_types: Vec<String>,
    pub libraries: Filter,
    pub tags: Filter,
    pub show_logo: bool,
    pub show_server_name: bool,
    pub generic_status: bool,
    pub music_field: MusicField,
    pub imdb_links: bool,
    pub polling_rate: f64,
    pub seek_threshold: f64,
    pub paused_timeout: f64,
    pub session_timeout: f64,
    pub stale_grace_period: f64,
    pub log_level: Level,
    pub log_level_file: Level,
    pub log_max_bytes: u64,
    pub log_max_files: u32,
    pub start_minimized: bool,
}

impl Config {
    /// Load the settings, applying any `KEY=VALUE` overrides.
    pub fn load(path: &Path, overrides: &[(String, String)]) -> io::Result<Config> {
        let mut ini = Ini::load(path)?;
        for (key, value) in overrides {
            ini.set(key, value);
        }
        Ok(Config::new(&ini))
    }

    pub fn new(ini: &Ini) -> Config {
        let text = |key| ini.get(key).unwrap_or("").to_owned();
        let upper = |key| ini.get(key).unwrap_or("").to_uppercase();
        let level = |key, default| ini.get(key).and_then(Level::parse).unwrap_or(default);
        let seconds = |key, default, min| ini.number(key, default).max(min) as f64;
        let filter = |mode, items| Filter {
            allow: matches!(upper(mode).as_str(), "ALLOWLIST" | "WHITELIST"),
            items: ini.list(items),
        };
        Config {
            host: text("JELLYFIN_HOST").trim_end_matches('/').to_owned(),
            api_key: text("JELLYFIN_API_KEY"),
            username: text("JELLYFIN_USERNAME"),
            device_id: ini.get("JELLYFIN_DEVICE_ID").map(str::to_owned),
            client_id: ini.get("DISCORD_CLIENT_ID").map(str::to_owned),
            tmdb_key: ini.get("TMDB_API_KEY").map(str::to_owned),
            tmdb_languages: ini.list("TMDB_LANGUAGES"),
            always_tmdb: ini.boolean("ALWAYS_USE_TMDB", false),
            season_over_series: ini.boolean("SEASON_OVER_SERIES", false),
            textless_posters: ini.boolean("TEXTLESS_POSTERS", false),
            padding: match upper("POSTER_PADDING").as_str() {
                "BLACK" => Padding::Black,
                "TRANSPARENT" => Padding::Transparent,
                _ => Padding::Off,
            },
            search_musicbrainz: ini.boolean("SEARCH_MUSICBRAINZ", true),
            always_coverart: ini.boolean("ALWAYS_USE_COVERART", false),
            release_over_group: ini.boolean("RELEASE_OVER_GROUP", false),
            media_types: match ini.raw("MEDIA_TYPES") {
                Some(types) => split_list(types),
                None => split_list("Movies,Shows,Music,LiveTV"),
            },
            libraries: filter("LIBRARY_FILTER_MODE", "SELECTED_LIBRARIES"),
            tags: filter("TAG_FILTER_MODE", "SELECTED_TAGS"),
            show_logo: ini.boolean("SHOW_JELLYFIN_LOGO", true),
            show_server_name: ini.boolean("SHOW_SERVER_NAME", false),
            generic_status: ini.boolean("SHOW_GENERIC_STATUS", false),
            music_field: match upper("MUSIC_STATUS_FIELD").as_str() {
                "ARTIST" => MusicField::Artist,
                "ALBUM" => MusicField::Album,
                _ => MusicField::Track,
            },
            imdb_links: ini.boolean("IMDB_EXTERNAL_LINKS", false),
            polling_rate: seconds("POLLING_RATE", 5, 1),
            seek_threshold: seconds("SEEK_THRESHOLD", 10, 1),
            paused_timeout: seconds("PAUSED_TIMEOUT", 300, 0),
            session_timeout: seconds("SESSION_TIMEOUT", 2, 1),
            stale_grace_period: seconds("STALE_GRACE_PERIOD", 5, 1),
            log_level: level("LOG_LEVEL", Level::Info),
            log_level_file: level("LOG_LEVEL_FILE", Level::Debug),
            log_max_bytes: ini.number("LOG_MAX_BYTES", 5_242_880).max(0) as u64,
            log_max_files: ini.number("LOG_MAX_FILES", 3).clamp(0, 1000) as u32,
            start_minimized: ini.boolean("START_MINIMIZED", true),
        }
    }
}

pub fn config_home() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => std::env::home_dir().unwrap_or_default().join(".config"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_like_configparser() {
        let ini = Ini::parse(
            "# hi\n[DEFAULT]\nJellyfin_Host = http://a:1/ \nempty =\nkey: 50%%\n; note\nlist = a,\n  b\n[x]\nkey = no\n",
        );
        assert_eq!(ini.get("JELLYFIN_HOST"), Some("http://a:1/"));
        assert_eq!(ini.get("empty"), None);
        assert_eq!(ini.get("KEY"), Some("50%"));
        assert_eq!(ini.list("list"), ["a", "b"]);
        assert_eq!(ini.get("missing"), None);
    }

    #[test]
    fn keeps_comments_and_other_sections() {
        let mut ini = Ini::parse("[DEFAULT]\n# note\na = 1\n\n[x]\nb = 2\n");
        ini.set("A", "100%");
        ini.set("new", "3");
        assert_eq!(
            ini.render(),
            "[DEFAULT]\n# note\na = 100%%\nnew = 3\n\n[x]\nb = 2\n"
        );
    }

    #[test]
    fn saves_privately_and_through_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.ini");
        let link = dir.path().join("link.ini");
        fs::write(&real, "[DEFAULT]\na = 1\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let ini = Ini::load(&link).unwrap();
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        ini.save(&link).unwrap();
        assert!(link.is_symlink());
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn template_has_the_defaults() {
        let config = Config::new(&Ini::parse(TEMPLATE));
        assert_eq!(config.media_types.len(), 4);
        assert!(config.host.is_empty() && config.search_musicbrainz && config.show_logo);
        assert_eq!(config.paused_timeout, 300.0);
    }

    #[test]
    fn filters() {
        let filter = |allow, items: &[&str]| Filter {
            allow,
            items: items.iter().map(ToString::to_string).collect(),
        };
        assert!(filter(true, &[]).permits(false));
        assert!(filter(true, &["a"]).permits(true) && !filter(true, &["a"]).permits(false));
        assert!(!filter(false, &["a"]).permits(true) && filter(false, &["a"]).permits(false));
    }
}
