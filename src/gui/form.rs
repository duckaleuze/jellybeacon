//! The settings that the window shows, and how they are saved.

use std::path::Path;

use super::theme;
use crate::config::{Config, Ini};
use crate::log::Level;

pub const FIELDS: [&str; 5] = [
    "JELLYFIN_HOST",
    "JELLYFIN_API_KEY",
    "JELLYFIN_USERNAME",
    "TMDB_API_KEY",
    "TMDB_LANGUAGES",
];

pub const SWITCHES: [(&str, bool); 13] = [
    ("SHOW_SERVER_NAME", false),
    ("SHOW_JELLYFIN_LOGO", true),
    ("SHOW_GENERIC_STATUS", false),
    ("IMDB_EXTERNAL_LINKS", false),
    ("ALWAYS_USE_TMDB", false),
    ("TEXTLESS_POSTERS", false),
    ("SEASON_OVER_SERIES", false),
    ("SEARCH_MUSICBRAINZ", true),
    ("ALWAYS_USE_COVERART", false),
    ("RELEASE_OVER_GROUP", false),
    ("START_MINIMIZED", true),
    ("ROUNDED_CORNERS", true),
    ("MINIMIZE_ON_CLOSE", true),
];

pub const MEDIA: [(&str, &str); 4] = [
    ("Movies", "Movies"),
    ("Shows", "Shows"),
    ("Music", "Music"),
    ("LiveTV", "Live TV"),
];

/// A number of seconds.
pub struct Number {
    pub key: &'static str,
    pub label: &'static str,
    pub default: i64,
    pub min: i64,
}

pub const NUMBERS: [Number; 3] = [
    Number {
        key: "POLLING_RATE",
        label: "Update every:",
        default: 5,
        min: 1,
    },
    Number {
        key: "SEEK_THRESHOLD",
        label: "Seek threshold:",
        default: 10,
        min: 1,
    },
    Number {
        key: "PAUSED_TIMEOUT",
        label: "Clear after pause:",
        default: 300,
        min: 0,
    },
];

/// The settings as shown in the window.
#[derive(Clone, PartialEq)]
pub struct Form {
    pub fields: [String; 5],
    pub switches: [bool; 13],
    pub media: [bool; 4],
    pub numbers: [i64; 3],
    pub library_allow: bool,
    pub libraries: Vec<String>,
    pub tag_allow: bool,
    pub tags: Vec<String>,
    pub padding: &'static str,
    pub music_field: &'static str,
    pub log_level: Level,
    pub theme: &'static str,
    /// Empty for the one of the theme.
    pub accent: String,
}

pub const PADDINGS: [&str; 3] = ["Off", "Black", "Transparent"];
pub const MUSIC_FIELDS: [&str; 3] = ["Track", "Artist", "Album"];

fn one_of(options: &[&'static str], value: Option<&str>) -> &'static str {
    let value = value.unwrap_or("");
    options
        .iter()
        .find(|option| option.eq_ignore_ascii_case(value))
        .unwrap_or(&options[0])
}

impl Form {
    pub fn new(ini: &Ini) -> Form {
        let config = Config::new(ini);
        Form {
            fields: FIELDS.map(|key| ini.get(key).unwrap_or("").to_owned()),
            switches: SWITCHES.map(|(key, default)| ini.boolean(key, default)),
            media: MEDIA.map(|(name, _)| config.media_types.iter().any(|t| t == name)),
            numbers: NUMBERS.map(|n| ini.number(n.key, n.default).clamp(n.min, 9999)),
            library_allow: config.libraries.allow,
            libraries: config.libraries.items,
            tag_allow: config.tags.allow,
            tags: config.tags.items,
            padding: one_of(&PADDINGS, ini.get("POSTER_PADDING")),
            music_field: one_of(&MUSIC_FIELDS, ini.get("MUSIC_STATUS_FIELD")),
            log_level: config.log_level,
            theme: theme::find(ini.get("THEME").unwrap_or("")).id,
            accent: ini.get("ACCENT_COLOR").unwrap_or("").to_owned(),
        }
    }

    /// Save into the current file, which may have been changed by others.
    pub fn save(&self, path: &Path, with_fields: bool) -> std::io::Result<()> {
        let mut ini = Ini::load(path)?;
        if with_fields {
            for (key, value) in FIELDS.iter().zip(&self.fields) {
                ini.set(key, value);
            }
        }
        for ((key, _), on) in SWITCHES.iter().zip(self.switches) {
            ini.set(key, if on { "true" } else { "false" });
        }
        for (number, value) in NUMBERS.iter().zip(self.numbers) {
            ini.set(number.key, &value.to_string());
        }
        let mode = |allow| if allow { "Allowlist" } else { "Denylist" };
        ini.set("LIBRARY_FILTER_MODE", mode(self.library_allow));
        ini.set("SELECTED_LIBRARIES", &self.libraries.join(","));
        ini.set("TAG_FILTER_MODE", mode(self.tag_allow));
        ini.set("SELECTED_TAGS", &self.tags.join(","));
        ini.set("POSTER_PADDING", self.padding);
        ini.set("MUSIC_STATUS_FIELD", self.music_field);
        ini.set("LOG_LEVEL", self.log_level.name());
        ini.set("THEME", self.theme);
        ini.set("ACCENT_COLOR", &self.accent);

        // The order is the priority, so keep it.
        let mut media = Config::new(&ini).media_types;
        for ((name, _), on) in MEDIA.iter().zip(self.media) {
            if !on {
                media.retain(|m| m != name);
            } else if !media.iter().any(|m| m == name) {
                media.push((*name).to_owned());
            }
        }
        ini.set("MEDIA_TYPES", &media.join(","));
        ini.save(path)
    }

    /// What doesn't affect a running connection.
    pub fn copy_window_settings(&mut self, from: &mut Form) {
        for key in ["START_MINIMIZED", "MINIMIZE_ON_CLOSE", "ROUNDED_CORNERS"] {
            *self.switch(key) = *from.switch(key);
        }
        self.theme = from.theme;
        self.accent.clone_from(&from.accent);
    }

    pub fn switch(&mut self, key: &str) -> &mut bool {
        let index = SWITCHES.iter().position(|(name, _)| *name == key);
        &mut self.switches[index.expect("known setting")]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ini");
        std::fs::write(
            &path,
            "[DEFAULT]\njellyfin_host = h\nmedia_types = LiveTV,Movies,Music\nposter_padding = transparent\nsession_timeout = 7\ntheme = nord\n",
        )
        .unwrap();
        let mut form = Form::new(&Ini::load(&path).unwrap());
        assert_eq!(form.fields[0], "h");
        assert_eq!(form.media, [true, false, true, true]);
        assert_eq!(form.padding, "Transparent");
        assert_eq!(form.theme, "nord");

        form.media = [true, true, false, true];
        form.numbers[2] = 0;
        form.tags = vec!["a b".to_owned(), "c".to_owned()];
        "changed".clone_into(&mut form.fields[0]);
        form.save(&path, false).unwrap();
        let ini = Ini::load(&path).unwrap();
        assert_eq!(ini.get("MEDIA_TYPES"), Some("LiveTV,Movies,Shows"));
        assert_eq!(ini.get("SESSION_TIMEOUT"), Some("7"));
        assert_eq!(ini.get("JELLYFIN_HOST"), Some("h"));
        "h".clone_into(&mut form.fields[0]);
        assert!(Form::new(&ini) == form);
    }
}
