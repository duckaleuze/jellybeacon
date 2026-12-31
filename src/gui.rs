//! The settings window, which runs as a process of its own.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Button, Color32, ComboBox, CornerRadius, Frame, Id, Layout, Margin, Modal,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, ViewportCommand,
    vec2,
};

use crate::config::{Config, Ini, split_list};
use crate::jellyfin::{Jellyfin, Library};
use crate::log::Level;
use crate::{Options, autostart, daemon};

const BACKGROUND: Color32 = Color32::from_rgb(36, 36, 36);
const PANEL: Color32 = Color32::from_rgb(43, 43, 43);
const FIELD: Color32 = Color32::from_rgb(52, 54, 56);
const FIELD_OFF: Color32 = Color32::from_rgb(42, 45, 46);
const BORDER: Color32 = Color32::from_rgb(86, 91, 94);
const TEXT: Color32 = Color32::from_rgb(220, 228, 232);
const TEXT_OFF: Color32 = Color32::from_rgb(122, 132, 137);
const ACCENT: Color32 = Color32::from_rgb(31, 106, 165);
const ACCENT_DARK: Color32 = Color32::from_rgb(20, 72, 112);
const HOVER: Color32 = Color32::from_rgb(61, 174, 233);
const ROW: f32 = 28.0;

/// Changes made in quick succession are applied together.
const APPLY_DELAY: Duration = Duration::from_millis(800);
const MAX_LOG: usize = 500;

const FIELDS: [&str; 5] = [
    "JELLYFIN_HOST",
    "JELLYFIN_API_KEY",
    "JELLYFIN_USERNAME",
    "TMDB_API_KEY",
    "TMDB_LANGUAGES",
];

const SWITCHES: [(&str, bool); 12] = [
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
    ("MINIMIZE_ON_CLOSE", true),
];

const MEDIA: [(&str, &str); 4] = [
    ("Movies", "Display Movies"),
    ("Shows", "Display Shows"),
    ("Music", "Display Music"),
    ("LiveTV", "Display Live TV"),
];

struct Number {
    key: &'static str,
    label: &'static str,
    default: i64,
    min: i64,
}

const NUMBERS: [Number; 3] = [
    Number {
        key: "POLLING_RATE",
        label: "Polling Rate",
        default: 5,
        min: 1,
    },
    Number {
        key: "SEEK_THRESHOLD",
        label: "Seek Threshold",
        default: 10,
        min: 1,
    },
    Number {
        key: "PAUSED_TIMEOUT",
        label: "Paused Timeout",
        default: 300,
        min: 0,
    },
];

fn tooltip(key: &str) -> &'static str {
    match key {
        "JELLYFIN_HOST" => {
            "Jellyfin server address (e.g., https://jellyfin.example.com or http://localhost:8096)."
        }
        "JELLYFIN_API_KEY" => "Generated automatically when authenticating with Quick Connect.",
        "JELLYFIN_USERNAME" => {
            "Jellyfin username whose playback sessions are displayed in Discord."
        }
        "LIBRARY_FILTER_MODE" => {
            "Filter behavior for selected libraries. Controls whether these libraries are allowed or blocked."
        }
        "TAG_FILTER_MODE" => {
            "Filter behavior for selected tags. Controls whether these tags are allowed or blocked."
        }
        "TMDB_API_KEY" => "Required for posters if your Jellyfin server is hosted locally.",
        "TMDB_LANGUAGES" => {
            "Comma-separated list of languages for posters. Uses TMDB's default image order when unset."
        }
        "ALWAYS_USE_TMDB" => {
            "Uses TMDB as the primary source for posters over local Jellyfin artwork."
        }
        "SEASON_OVER_SERIES" => "Prioritizes season posters over series posters for TV shows.",
        "TEXTLESS_POSTERS" => "Prioritizes textless TMDB posters over language-specific posters.",
        "POSTER_PADDING" => "Pads posters to a 1:1 square so that Discord displays the full image.",
        "SEARCH_MUSICBRAINZ" => {
            "Searches MusicBrainz by artist and album title when IDs are missing in Jellyfin."
        }
        "ALWAYS_USE_COVERART" => {
            "Uses the Cover Art Archive as the primary source for album covers over local Jellyfin artwork."
        }
        "RELEASE_OVER_GROUP" => "Prioritizes release artwork over release group artwork for music.",
        "SHOW_JELLYFIN_LOGO" => {
            "Shows a small Jellyfin logo in the bottom right of the poster or album cover."
        }
        "SHOW_SERVER_NAME" => {
            "Shows your Jellyfin server name as the activity name instead of \"Jellyfin\"."
        }
        "SHOW_GENERIC_STATUS" => {
            "Shows a generic Discord status for Jellyfin instead of the playing media."
        }
        "MUSIC_STATUS_FIELD" => {
            "Controls which metadata field is shown in your Discord status for music."
        }
        "IMDB_EXTERNAL_LINKS" => {
            "Prioritizes IMDb for external links over other metadata providers."
        }
        "POLLING_RATE" => {
            "Interval in seconds to poll Jellyfin sessions, or the minimum delay between Discord updates."
        }
        "SEEK_THRESHOLD" => {
            "Playback jump in seconds required to resync Discord's elapsed timer when seeking."
        }
        "PAUSED_TIMEOUT" => {
            "Delay in seconds before clearing the activity when paused. Set to 0 to clear immediately."
        }
        "MINIMIZE_ON_CLOSE" => {
            "Keeps running in the system tray when this window is closed. Otherwise, closing it quits."
        }
        _ => "",
    }
}

/// The settings as shown in the window.
#[derive(Clone, PartialEq)]
struct Form {
    fields: [String; 5],
    switches: [bool; 12],
    media: [bool; 4],
    numbers: [i64; 3],
    library_allow: bool,
    libraries: Vec<String>,
    tag_allow: bool,
    tags: Vec<String>,
    padding: &'static str,
    music_field: &'static str,
    log_level: Level,
}

const PADDINGS: [&str; 3] = ["Off", "Black", "Transparent"];
const MUSIC_FIELDS: [&str; 3] = ["Track", "Artist", "Album"];

fn one_of(options: &[&'static str], value: Option<&str>) -> &'static str {
    let value = value.unwrap_or("");
    options
        .iter()
        .find(|option| option.eq_ignore_ascii_case(value))
        .unwrap_or(&options[0])
}

impl Form {
    fn new(ini: &Ini) -> Form {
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
        }
    }

    /// Save into the current file, which may have been changed by others.
    fn save(&self, path: &Path, with_fields: bool) -> std::io::Result<()> {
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

    fn switch(&mut self, key: &str) -> &mut bool {
        let index = SWITCHES.iter().position(|(name, _)| *name == key);
        &mut self.switches[index.expect("known setting")]
    }
}

enum Dialog {
    Libraries {
        loading: Option<Receiver<Result<Vec<Library>, String>>>,
        found: Result<Vec<Library>, String>,
        selected: Vec<String>,
    },
    Tags {
        input: String,
        tags: Vec<String>,
    },
}

struct App {
    options: Options,
    form: Form,
    saved: Form,
    output: UnixStream,
    input: Receiver<String>,
    log: VecDeque<(Level, String)>,
    connected: bool,
    has_tray: bool,
    autostart: bool,
    apply_at: Option<Instant>,
    dialog: Option<Dialog>,
    closing: bool,
}

pub fn run(options: Options) -> ExitCode {
    let ini = match Ini::load(&options.ini_path) {
        Ok(ini) => ini,
        Err(e) => {
            eprintln!("jellybeacon: cannot read {:?}: {e}", options.ini_path);
            return ExitCode::FAILURE;
        }
    };
    let stream = daemon::socket_path().and_then(UnixStream::connect);
    let stream = stream.and_then(|mut stream| {
        stream.write_all(b"window\n")?;
        Ok((stream.try_clone()?, stream))
    });
    let Ok((reader, output)) = stream else {
        eprintln!("jellybeacon: it is not running; start it without --settings");
        return ExitCode::FAILURE;
    };

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"));
    let viewport = egui::ViewportBuilder::default()
        .with_title(concat!("Jellybeacon v", env!("CARGO_PKG_VERSION")))
        .with_app_id("jellybeacon")
        .with_icon(icon.unwrap_or_default())
        .with_inner_size([880.0, 660.0])
        .with_min_inner_size([880.0, 660.0]);
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "jellybeacon",
        native,
        Box::new(move |cc| {
            set_style(&cc.egui_ctx);
            let (sender, input) = mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || {
                for line in BufReader::new(reader).lines().map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                drop(sender);
                ctx.request_repaint();
            });
            let form = Form::new(&ini);
            Ok(Box::new(App {
                options,
                saved: form.clone(),
                form,
                output,
                input,
                log: VecDeque::new(),
                connected: false,
                has_tray: true,
                autostart: autostart::is_enabled(),
                apply_at: None,
                dialog: None,
                closing: false,
            }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("jellybeacon: cannot open the window: {e}");
            ExitCode::FAILURE
        }
    }
}

fn set_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        for (kind, font) in &mut style.text_styles {
            font.size = match kind {
                egui::TextStyle::Small => 11.0,
                egui::TextStyle::Heading => 15.0,
                _ => 13.0,
            };
        }
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = ROW;
        style.spacing.tooltip_width = 320.0;
        style.interaction.selectable_labels = false;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = BACKGROUND;
        visuals.window_stroke = Stroke::new(1.0, BORDER);
        visuals.extreme_bg_color = PANEL;
        visuals.override_text_color = None;
        visuals.hyperlink_color = HOVER;
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        let widgets = &mut visuals.widgets;
        for (widget, fill, border) in [
            (&mut widgets.noninteractive, PANEL, BORDER),
            (&mut widgets.inactive, FIELD, BORDER),
            (&mut widgets.hovered, FIELD, HOVER),
            (&mut widgets.active, ACCENT, ACCENT),
            (&mut widgets.open, FIELD, ACCENT),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = CornerRadius::same(4);
            widget.expansion = 0.0;
        }
    });
}

fn header(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).heading().color(Color32::WHITE));
    });
}

fn with_tooltip(response: Response, key: &str) -> Response {
    match tooltip(key) {
        "" => response,
        text => response.on_hover_text(text),
    }
}

/// A blue button.
fn button(ui: &mut Ui, text: &str, size: Vec2) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, ACCENT),
            (&mut widgets.hovered, ACCENT_DARK),
            (&mut widgets.active, ACCENT_DARK),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke.color = Color32::WHITE;
        }
        ui.add_sized(size, Button::new(text))
    })
    .inner
}

fn wide_button(ui: &mut Ui, text: &str) -> Response {
    let size = vec2(ui.available_width(), ROW);
    button(ui, text, size)
}

fn checkbox(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    const BOX: f32 = 20.0;
    let color = ui.visuals().widgets.inactive.fg_stroke.color;
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    let size = vec2(BOX + 7.0 + galley.size().x, BOX.max(galley.size().y));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, text)
    });

    let square = egui::Rect::from_min_size(rect.min, Vec2::splat(BOX));
    let highlighted = response.hovered() || response.has_focus();
    let (fill, border) = match (*on, highlighted) {
        (true, false) => (ACCENT, ACCENT),
        (true, true) => (ACCENT, HOVER),
        (false, false) => (FIELD, BORDER),
        (false, true) => (FIELD, HOVER),
    };
    let painter = ui.painter();
    painter.rect(
        square,
        4.0,
        fill,
        Stroke::new(1.5, border),
        StrokeKind::Inside,
    );
    if *on {
        let at = |x: f32, y: f32| square.min + vec2(x, y) * BOX;
        let points = vec![at(0.27, 0.52), at(0.43, 0.68), at(0.74, 0.34)];
        painter.line(points, Stroke::new(2.0, Color32::WHITE));
    }
    let text_at = egui::pos2(square.max.x + 7.0, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_at, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Two buttons side by side, of which one is chosen.
fn segmented(ui: &mut Ui, allow: &mut bool, key: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let size = vec2(ui.available_width() / 2.0, ROW);
        for (value, text) in [(false, "Denylist"), (true, "Allowlist")] {
            let chosen = *allow == value;
            let (left, right) = if value { (0, 4) } else { (4, 0) };
            let button = Button::new(RichText::new(text).color(if chosen {
                Color32::WHITE
            } else {
                TEXT_OFF
            }))
            .fill(if chosen { ACCENT } else { PANEL })
            .stroke(Stroke::new(1.0, if chosen { ACCENT } else { BORDER }))
            .corner_radius(CornerRadius {
                nw: left,
                sw: left,
                ne: right,
                se: right,
            });
            if with_tooltip(ui.add_sized(size, button), key).clicked() {
                *allow = value;
            }
        }
    });
}

fn log_color(level: Level) -> Color32 {
    match level {
        Level::Debug => Color32::from_rgb(149, 165, 166),
        Level::Verbose => Color32::from_rgb(155, 89, 182),
        Level::Info => HOVER,
        Level::Warning => Color32::from_rgb(246, 116, 0),
        Level::Error | Level::Critical => Color32::from_rgb(218, 68, 83),
    }
}

/// Open a file in the default application.
fn open_file(path: &Path) -> std::io::Result<()> {
    let mut child = Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}

impl App {
    fn send(&mut self, command: &str) {
        if let Err(e) = writeln!(self.output, "{command}") {
            self.report(format!("Lost Connection ({e})"));
        }
    }

    fn report(&mut self, message: String) {
        self.add_log(Level::Error, message);
    }

    fn add_log(&mut self, level: Level, message: String) {
        if self.log.len() == MAX_LOG {
            self.log.pop_front();
        }
        self.log.push_back((level, message));
    }

    fn save(&mut self) {
        // While connected, the fields are locked and may be out of date.
        match self.form.save(&self.options.ini_path, !self.connected) {
            Ok(()) => self.saved = self.form.clone(),
            Err(e) => self.report(format!("Failed to Save INI Config: {e}")),
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        loop {
            let line = match self.input.try_recv() {
                Ok(line) => line,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.close(ctx);
                    break;
                }
            };
            let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
            match command {
                "log" => {
                    let (level, message) = rest.split_once(' ').unwrap_or((rest, ""));
                    let level = Level::parse(level).unwrap_or(Level::Info);
                    self.add_log(level, message.to_owned());
                }
                "connected" => self.connected = rest == "true",
                "tray" => self.has_tray = rest == "true",
                "config" => {
                    if let Ok(ini) = Ini::load(&self.options.ini_path) {
                        self.form.fields = Form::new(&ini).fields;
                        self.saved.fields = self.form.fields.clone();
                    }
                }
                "focus" => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    let attention = egui::UserAttentionType::Informational;
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(attention));
                }
                "close" => self.close(ctx),
                _ => {}
            }
        }
    }

    /// Close the window without quitting.
    fn close(&mut self, ctx: &egui::Context) {
        self.closing = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn handle_close(&mut self) {
        if self.form != self.saved {
            self.save();
            if self.connected {
                self.send("reload");
            }
        } else if self.apply_at.is_some() {
            self.send("reload");
        }
        self.apply_at = None;
        if !self.closing {
            self.closing = true;
            if !self.has_tray || !*self.form.switch("MINIMIZE_ON_CLOSE") {
                self.send("quit");
            }
        }
    }

    /// Save changes, and apply them once there are no more for a moment.
    fn apply_changes(&mut self, ctx: &egui::Context) {
        let mut before = self.saved.clone();
        // These are saved when connecting or closing.
        before.fields.clone_from(&self.form.fields);
        if self.form != before {
            // These don't affect a running connection.
            for key in ["START_MINIMIZED", "MINIMIZE_ON_CLOSE"] {
                *before.switch(key) = *self.form.switch(key);
            }
            if self.form != before {
                self.apply_at = Some(Instant::now() + APPLY_DELAY);
            }
            self.save();
        }
        if let Some(at) = self.apply_at {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.apply_at = None;
                self.send("reload");
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }

    fn field(&mut self, ui: &mut Ui, key: &str, label: &str, hint: &str, secret: bool) {
        let index = FIELDS.iter().position(|name| *name == key);
        let text = &mut self.form.fields[index.expect("known setting")];
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            with_tooltip(ui.label(label), key);
            let locked = self.connected;
            let color = if locked { TEXT_OFF } else { TEXT };
            let edit = TextEdit::singleline(text)
                .hint_text(RichText::new(hint).color(TEXT_OFF))
                .password(secret && (locked || !ui.ctx().memory(|m| m.has_focus(Id::unique(key)))))
                .id(Id::unique(key))
                .interactive(!locked)
                .text_color(color)
                .background_color(if locked { FIELD_OFF } else { FIELD })
                .align(egui::Align2::LEFT_CENTER)
                .margin(Margin::symmetric(8, 4))
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, ROW));
            with_tooltip(ui.add(edit), key);
        });
    }

    fn switch(&mut self, ui: &mut Ui, key: &str, text: &str) {
        with_tooltip(checkbox(ui, self.form.switch(key), text), key);
    }

    fn jellyfin_column(&mut self, ui: &mut Ui) {
        header(ui, "Jellyfin Settings");
        let hint = "Leave Blank for Quick Connect";
        self.field(ui, "JELLYFIN_HOST", "Jellyfin Host", "", false);
        self.field(ui, "JELLYFIN_API_KEY", "Jellyfin API Key", hint, true);
        self.field(ui, "JELLYFIN_USERNAME", "Jellyfin Username", hint, false);

        let group = Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6)
            .inner_margin(6);
        group.show(ui, |ui| {
            segmented(ui, &mut self.form.library_allow, "LIBRARY_FILTER_MODE");
            if wide_button(ui, "Select Libraries").clicked() {
                self.open_libraries(ui.ctx());
            }
        });
        group.show(ui, |ui| {
            segmented(ui, &mut self.form.tag_allow, "TAG_FILTER_MODE");
            if wide_button(ui, "Select Tags").clicked() {
                self.dialog = Some(Dialog::Tags {
                    input: String::new(),
                    tags: self.form.tags.clone(),
                });
            }
        });

        group.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.style_mut().interaction.selectable_labels = true;
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (level, message) in &self.log {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.spacing_mut().interact_size.y = 0.0;
                            ui.colored_label(log_color(*level), level.name());
                            if message.starts_with("http") && !message.contains(' ') {
                                ui.label(": ");
                                ui.hyperlink(message);
                            } else {
                                ui.label(format!(": {message}"));
                            }
                        });
                    }
                });
        });
    }

    fn artwork_column(&mut self, ui: &mut Ui) {
        header(ui, "TMDB Settings");
        let hint = "Leave Blank to Disable";
        self.field(ui, "TMDB_API_KEY", "TMDB API Key", hint, true);
        self.field(ui, "TMDB_LANGUAGES", "TMDB Language(s)", hint, false);

        header(ui, "Poster Settings");
        self.switch(ui, "ALWAYS_USE_TMDB", "Always Use The Movie Database");
        self.switch(ui, "SEASON_OVER_SERIES", "Prefer Season Poster Over Series");
        self.switch(ui, "TEXTLESS_POSTERS", "Prefer Textless TMDB Posters");
        ui.horizontal(|ui| {
            ui.label("Poster Padding");
            let combo = ComboBox::from_id_salt("padding")
                .selected_text(self.form.padding)
                .width(126.0)
                .show_ui(ui, |ui| {
                    for option in PADDINGS {
                        ui.selectable_value(&mut self.form.padding, option, option);
                    }
                });
            with_tooltip(combo.response, "POSTER_PADDING");
        });

        header(ui, "Album Cover Settings");
        let text = "Search MusicBrainz for Missing IDs";
        self.switch(ui, "SEARCH_MUSICBRAINZ", text);
        let text = "Always Use The Cover Art Archive";
        self.switch(ui, "ALWAYS_USE_COVERART", text);
        let text = "Prefer Release Cover Over Group";
        self.switch(ui, "RELEASE_OVER_GROUP", text);

        header(ui, "Media Type Settings");
        egui::Grid::new("media")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                for (i, (_, text)) in MEDIA.iter().enumerate() {
                    checkbox(ui, &mut self.form.media[i], text);
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    fn system_column(&mut self, ui: &mut Ui) {
        header(ui, "Discord Settings");
        self.switch(ui, "SHOW_JELLYFIN_LOGO", "Show Small Jellyfin Logo");
        self.switch(ui, "SHOW_SERVER_NAME", "Show Jellyfin Server Name");
        self.switch(ui, "SHOW_GENERIC_STATUS", "Show Generic Status Only");
        self.switch(ui, "IMDB_EXTERNAL_LINKS", "Prefer IMDb External Links");
        ui.horizontal(|ui| {
            ui.label("Music Status Display");
            let name = |field: &str| format!("{field} Name");
            let combo = ComboBox::from_id_salt("music")
                .selected_text(name(self.form.music_field))
                .width(126.0)
                .show_ui(ui, |ui| {
                    for option in MUSIC_FIELDS {
                        ui.selectable_value(&mut self.form.music_field, option, name(option));
                    }
                });
            with_tooltip(combo.response, "MUSIC_STATUS_FIELD");
        });

        header(ui, "System Settings");
        if checkbox(ui, &mut self.autostart, "Open Jellybeacon on Startup").changed()
            && let Err(e) = autostart::set(self.autostart)
        {
            self.report(format!("Failed to Change Startup: {e}"));
            self.autostart = autostart::is_enabled();
        }
        self.switch(ui, "START_MINIMIZED", "Start Minimized (If Connected)");
        ui.add_enabled_ui(self.has_tray, |ui| {
            let text = "Close Button Minimizes to Tray";
            self.switch(ui, "MINIMIZE_ON_CLOSE", text);
        })
        .response
        .on_disabled_hover_text("This desktop environment does not have a system tray.");

        header(ui, "Advanced Settings");
        egui::Grid::new("advanced")
            .num_columns(2)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                for (number, value) in NUMBERS.iter().zip(&mut self.form.numbers) {
                    with_tooltip(ui.label(number.label), number.key);
                    ui.horizontal(|ui| {
                        if button(ui, "-", Vec2::splat(ROW)).clicked() {
                            *value = (*value - 1).max(number.min);
                        }
                        let drag = egui::DragValue::new(value)
                            .range(number.min..=9999)
                            .suffix("s")
                            .update_while_editing(false);
                        with_tooltip(ui.add_sized([54.0, ROW], drag), number.key);
                        if button(ui, "+", Vec2::splat(ROW)).clicked() {
                            *value = (*value + 1).min(9999);
                        }
                    });
                    ui.end_row();
                }
                ui.label("Console Log Level");
                ComboBox::from_id_salt("level")
                    .selected_text(self.form.log_level.name())
                    .width(126.0)
                    .show_ui(ui, |ui| {
                        for level in Level::ALL {
                            ui.selectable_value(&mut self.form.log_level, level, level.name());
                        }
                    });
                ui.end_row();
            });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let size = vec2((ui.available_width() - 8.0) / 2.0, ROW);
            for (text, is_log) in [("Open INI", false), ("Open Log", true)] {
                if button(ui, text, size).clicked() {
                    let path = if is_log {
                        &self.options.log_path
                    } else {
                        &self.options.ini_path
                    };
                    if let Err(e) = open_file(path) {
                        self.report(format!("Failed to Open File: {e}"));
                    }
                }
            }
        });
    }

    fn open_libraries(&mut self, ctx: &egui::Context) {
        let [host, api_key, ..] = &self.form.fields;
        if host.trim().is_empty() {
            self.report("Missing Jellyfin Host".to_owned());
            return;
        }
        if api_key.trim().is_empty() {
            self.report("Missing Jellyfin API Key".to_owned());
            return;
        }
        let mut ini = Ini::parse("");
        for (key, value) in FIELDS.iter().zip(&self.form.fields) {
            ini.set(key, value);
        }
        let config = Config::new(&ini);
        let ctx = ctx.clone();
        let (sender, loading) = mpsc::channel();
        thread::spawn(move || {
            let result = Jellyfin::new(&config).libraries();
            let _ = sender.send(result.map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.dialog = Some(Dialog::Libraries {
            loading: Some(loading),
            found: Ok(Vec::new()),
            selected: self.form.libraries.clone(),
        });
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut save = false;
        let response = Modal::new(Id::unique("dialog")).show(ctx, |ui| {
            ui.set_width(250.0);
            let allow = match dialog {
                Dialog::Libraries { .. } => self.form.library_allow,
                Dialog::Tags { .. } => self.form.tag_allow,
            };
            header(ui, if allow { "Allowlist" } else { "Denylist" });
            match &mut dialog {
                Dialog::Libraries {
                    loading,
                    found,
                    selected,
                } => {
                    if let Some(result) = loading.as_ref().and_then(|l| l.try_recv().ok()) {
                        *found = result;
                        *loading = None;
                    }
                    let list = ScrollArea::vertical().max_height(260.0);
                    list.auto_shrink([false, true]).show(ui, |ui| match found {
                        _ if loading.is_some() => {
                            ui.label("Loading...");
                        }
                        Ok(libraries) if libraries.is_empty() => {
                            ui.label("No Libraries Found");
                        }
                        Ok(libraries) => {
                            for library in libraries {
                                let mut on = selected.contains(&library.id);
                                if checkbox(ui, &mut on, &library.name).changed() {
                                    selected.retain(|id| *id != library.id);
                                    if on {
                                        selected.push(library.id.clone());
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            ui.label(format!("Error Retrieving Libraries ({e})"));
                        }
                    });
                    let ready = loading.is_none() && found.is_ok();
                    ui.add_enabled_ui(ready, |ui| {
                        save = wide_button(ui, "Save Selection").clicked();
                    });
                }
                Dialog::Tags { input, tags } => {
                    let edit = TextEdit::singleline(input)
                        .hint_text("Type Tag and Press Enter...")
                        .margin(Margin::symmetric(8, 4))
                        .align(egui::Align2::LEFT_CENTER)
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(0.0, ROW));
                    let edit = ui.add(edit);
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        for tag in split_list(input) {
                            if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                                tags.push(tag);
                            }
                        }
                        input.clear();
                        edit.request_focus();
                    }
                    let list = ScrollArea::vertical().max_height(260.0);
                    list.auto_shrink([false, true]).show(ui, |ui| {
                        tags.retain(|tag| {
                            let mut keep = true;
                            checkbox(ui, &mut keep, tag);
                            keep
                        });
                    });
                    save = wide_button(ui, "Save Selection").clicked();
                }
            }
        });
        if save {
            match dialog {
                Dialog::Libraries { selected, .. } => self.form.libraries = selected,
                Dialog::Tags { tags, .. } => self.form.tags = tags,
            }
        } else if !response.should_close() {
            self.dialog = Some(dialog);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.handle_close();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let margin = Margin {
            left: 25,
            right: 25,
            top: 6,
            bottom: 14,
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(margin))
            .show(ui, |ui| {
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    let text = if self.connected {
                        "Disconnect"
                    } else {
                        "Connect"
                    };
                    if button(ui, text, vec2(130.0, ROW)).clicked() {
                        if self.connected {
                            self.send("disconnect");
                        } else {
                            self.save();
                            self.apply_at = None;
                            self.send("connect");
                        }
                    }
                    ui.add_space(4.0);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        ui.columns(3, |columns| {
                            for ui in columns.iter_mut() {
                                ui.spacing_mut().item_spacing.x = 8.0;
                            }
                            self.jellyfin_column(&mut columns[0]);
                            self.artwork_column(&mut columns[1]);
                            self.system_column(&mut columns[2]);
                        });
                    });
                });
            });
        let ctx = ui.ctx().clone();
        self.show_dialog(&ctx);
        self.apply_changes(&ctx);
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
            "[DEFAULT]\njellyfin_host = h\nmedia_types = LiveTV,Movies,Music\nposter_padding = transparent\nsession_timeout = 7\n",
        )
        .unwrap();
        let mut form = Form::new(&Ini::load(&path).unwrap());
        assert_eq!(form.fields[0], "h");
        assert_eq!(form.media, [true, false, true, true]);
        assert_eq!(form.padding, "Transparent");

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
