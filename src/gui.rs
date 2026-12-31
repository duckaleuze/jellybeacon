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
    self, Align, Button, Color32, ComboBox, CornerRadius, Frame, Id, Layout, Margin, Modal, Panel,
    Rect, Response, RichText, ScrollArea, Sense, Shadow, Stroke, StrokeKind, TextEdit,
    TextureHandle, Ui, Vec2, ViewportCommand, vec2,
};

use crate::config::{Config, Ini, split_list};
use crate::jellyfin::{Jellyfin, Library};
use crate::log::Level;
use crate::{Options, autostart, daemon};

// The colors of the logo: orange on black. Orange marks what is active.
const BAR: Color32 = Color32::from_rgb(9, 10, 11);
const BACKGROUND: Color32 = Color32::from_rgb(14, 15, 17);
const FIELD: Color32 = Color32::from_rgb(22, 24, 27);
const RAISED: Color32 = Color32::from_rgb(33, 36, 40);
const BORDER: Color32 = Color32::from_rgb(42, 45, 50);
const BORDER_HOVER: Color32 = Color32::from_rgb(82, 88, 97);
const TEXT: Color32 = Color32::from_rgb(230, 232, 235);
const TEXT_OFF: Color32 = Color32::from_rgb(139, 146, 155);
const ACCENT: Color32 = Color32::from_rgb(246, 77, 0);
const ACCENT_HOVER: Color32 = Color32::from_rgb(255, 112, 41);
const RUNNING: Color32 = Color32::from_rgb(63, 185, 80);
const ROW: f32 = 28.0;
const COMBO: f32 = 112.0;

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
    ("Movies", "Movies"),
    ("Shows", "Shows"),
    ("Music", "Music"),
    ("LiveTV", "Live TV"),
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
    logo: Option<TextureHandle>,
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
        .with_inner_size([940.0, 710.0])
        .with_min_inner_size([880.0, 480.0]);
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
                logo: load_logo(&cc.egui_ctx),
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

fn load_logo(ctx: &egui::Context) -> Option<TextureHandle> {
    let data = include_bytes!("../assets/tray_active.png");
    let icon = eframe::icon_data::from_png_bytes(data).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("logo", image, egui::TextureOptions::LINEAR))
}

fn set_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        for (kind, font) in &mut style.text_styles {
            font.size = match kind {
                egui::TextStyle::Small => 11.0,
                egui::TextStyle::Monospace => 12.0,
                egui::TextStyle::Heading => 16.0,
                _ => 13.0,
            };
        }
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = ROW;
        style.spacing.tooltip_width = 320.0;
        style.interaction.selectable_labels = false;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = FIELD;
        visuals.window_stroke = Stroke::new(1.0, BORDER_HOVER);
        visuals.window_corner_radius = CornerRadius::ZERO;
        visuals.menu_corner_radius = CornerRadius::ZERO;
        visuals.window_shadow = Shadow::NONE;
        visuals.popup_shadow = Shadow::NONE;
        visuals.extreme_bg_color = FIELD;
        visuals.override_text_color = None;
        visuals.hyperlink_color = ACCENT_HOVER;
        visuals.text_cursor.stroke = Stroke::new(1.0, ACCENT);
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        let widgets = &mut visuals.widgets;
        for (widget, fill, border) in [
            (&mut widgets.noninteractive, BACKGROUND, BORDER),
            (&mut widgets.inactive, FIELD, BORDER),
            (&mut widgets.hovered, RAISED, BORDER_HOVER),
            (&mut widgets.active, RAISED, ACCENT),
            (&mut widgets.open, RAISED, ACCENT),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = CornerRadius::ZERO;
            widget.expansion = 0.0;
        }
    });
}

/// The title of a group of settings, with a line below.
fn section(ui: &mut Ui, text: &str) {
    if ui.cursor().top() > ui.max_rect().top() {
        ui.add_space(12.0);
    }
    ui.label(RichText::new(text).strong().color(Color32::WHITE));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER);
    ui.add_space(2.0);
}

/// A name on the left, and what `add` adds on the right.
fn row(ui: &mut Ui, text: &str, key: &str, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), ROW);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        with_tooltip(ui.label(text), key);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

fn with_tooltip(response: Response, key: &str) -> Response {
    match tooltip(key) {
        "" => response,
        text => response.on_hover_text(text),
    }
}

/// The main button, which stands out.
fn accent_button(ui: &mut Ui, text: &str, size: Vec2) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, ACCENT),
            (&mut widgets.hovered, ACCENT_HOVER),
            (&mut widgets.active, ACCENT),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
        }
        // Dark text is easier to read on orange than white.
        let text = RichText::new(text).strong().color(BAR);
        ui.add_sized(size, Button::new(text))
    })
    .inner
}

fn button(ui: &mut Ui, text: &str, size: Vec2) -> Response {
    ui.add_sized(size, Button::new(text))
}

fn save_button(ui: &mut Ui) -> Response {
    let size = vec2(ui.available_width(), ROW);
    accent_button(ui, "Save Selection", size)
}

fn wide_button(ui: &mut Ui, text: &str) -> Response {
    let size = vec2(ui.available_width(), ROW);
    button(ui, text, size)
}

/// A name on the left and a switch on the right.
fn toggle(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    const SWITCH: Vec2 = vec2(32.0, 16.0);
    const KNOB: f32 = 10.0;
    let size = vec2(ui.available_width(), 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, text)
    });

    let highlighted = response.hovered() || response.has_focus();
    let position = ui.ctx().animate_bool_responsive(response.id, *on);
    let track = Rect::from_min_size(
        egui::pos2(rect.right() - SWITCH.x, rect.center().y - SWITCH.y / 2.0),
        SWITCH,
    );
    let (fill, border, knob) = match (*on, highlighted) {
        (true, false) => (ACCENT, ACCENT, BAR),
        (true, true) => (ACCENT_HOVER, ACCENT_HOVER, BAR),
        (false, false) => (FIELD, BORDER, TEXT_OFF),
        (false, true) => (RAISED, BORDER_HOVER, TEXT),
    };
    let color = if highlighted { Color32::WHITE } else { TEXT };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = track.left() - rect.left() - 8.0;
    let galley = ui.fonts_mut(|fonts| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        fonts.layout_job(job)
    });
    let painter = ui.painter();
    let text_at = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    painter.galley(text_at, galley, color);
    painter.rect(
        track,
        0.0,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let margin = (SWITCH.y - KNOB) / 2.0;
    let x = track.left() + margin + position * (SWITCH.x - 2.0 * margin - KNOB);
    let knob_rect = Rect::from_min_size(egui::pos2(x, track.top() + margin), Vec2::splat(KNOB));
    painter.rect_filled(knob_rect, 0.0, knob);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One of several buttons side by side, underlined if chosen.
fn choice(ui: &mut Ui, text: &str, size: Vec2, chosen: bool) -> Response {
    let text = RichText::new(text).color(if chosen { TEXT } else { TEXT_OFF });
    let mut button = Button::new(text);
    if chosen {
        button = button.fill(RAISED);
    }
    let response = ui.add_sized(size, button);
    if chosen {
        let mut line = response.rect;
        line.min.y = line.max.y - 2.0;
        ui.painter().rect_filled(line, 0.0, ACCENT);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Whether the chosen items are allowed or denied.
fn filter_mode(ui: &mut Ui, allow: &mut bool, key: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let size = vec2(ui.available_width() / 2.0, ROW);
        for (value, text) in [(false, "Denylist"), (true, "Allowlist")] {
            if with_tooltip(choice(ui, text, size, *allow == value), key).clicked() {
                *allow = value;
            }
        }
    });
}

/// A list to pick one option from.
fn combo<T: PartialEq + Copy>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    options: &[T],
    name: impl Fn(T) -> String,
) -> Response {
    ComboBox::from_id_salt(id)
        .selected_text(name(*value))
        .width(COMBO)
        .icon(|ui, rect, visuals, _| {
            let at = |x: f32, y: f32| rect.center() + vec2(x, y);
            let points = vec![at(-4.0, -2.0), at(0.0, 2.0), at(4.0, -2.0)];
            ui.painter()
                .line(points, Stroke::new(1.5, visuals.fg_stroke.color));
        })
        .show_ui(ui, |ui| {
            ui.visuals_mut().selection.bg_fill = RAISED;
            ui.visuals_mut().selection.stroke.color = ACCENT_HOVER;
            for option in options {
                ui.selectable_value(value, *option, name(*option));
            }
        })
        .response
}

fn log_color(level: Level) -> Color32 {
    match level {
        Level::Debug | Level::Verbose => TEXT_OFF,
        Level::Info => RUNNING,
        Level::Warning => Color32::from_rgb(230, 180, 60),
        Level::Error | Level::Critical => Color32::from_rgb(255, 92, 92),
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
            with_tooltip(ui.label(RichText::new(label).color(TEXT_OFF)), key);
            let locked = self.connected;
            let color = if locked { TEXT_OFF } else { TEXT };
            let edit = TextEdit::singleline(text)
                .hint_text(RichText::new(hint).color(TEXT_OFF))
                .password(secret && (locked || !ui.ctx().memory(|m| m.has_focus(Id::unique(key)))))
                .id(Id::unique(key))
                .interactive(!locked)
                .text_color(color)
                .background_color(if locked { BACKGROUND } else { FIELD })
                .align(egui::Align2::LEFT_CENTER)
                .margin(Margin::symmetric(8, 4))
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, ROW));
            with_tooltip(ui.add(edit), key);
        });
    }

    fn switch(&mut self, ui: &mut Ui, key: &str, text: &str) {
        with_tooltip(toggle(ui, self.form.switch(key), text), key);
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(logo) = &self.logo {
                ui.image((logo.id(), Vec2::splat(28.0)));
            }
            ui.label(RichText::new("Jellybeacon").heading().color(Color32::WHITE));
            ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(TEXT_OFF));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let size = vec2(COMBO, 30.0);
                if self.connected {
                    if button(ui, "Disconnect", size).clicked() {
                        self.send("disconnect");
                    }
                } else if accent_button(ui, "Connect", size).clicked() {
                    self.save();
                    self.apply_at = None;
                    self.send("connect");
                }
                ui.add_space(8.0);
                let (text, color) = if self.connected {
                    ("Running", RUNNING)
                } else {
                    ("Stopped", TEXT_OFF)
                };
                ui.label(RichText::new(text).color(TEXT_OFF));
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, color);
            });
        });
    }

    fn log_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log").strong().color(Color32::WHITE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (text, is_log) in [("Open Log", true), ("Open INI", false)] {
                    if button(ui, text, vec2(84.0, ROW)).clicked() {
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
        });
        ScrollArea::vertical()
            .id_salt("log")
            .stick_to_bottom(true)
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.spacing_mut().interact_size.y = 0.0;
                for (level, message) in &self.log {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let name = RichText::new(level.name()).monospace();
                        ui.label(name.color(log_color(*level)));
                        let text = RichText::new(message).monospace();
                        if message.starts_with("http") && !message.contains(' ') {
                            ui.hyperlink_to(text, message);
                        } else {
                            ui.label(text.color(TEXT));
                        }
                    });
                }
            });
    }

    fn jellyfin_column(&mut self, ui: &mut Ui) {
        section(ui, "Jellyfin");
        let hint = "Leave Blank for Quick Connect";
        self.field(ui, "JELLYFIN_HOST", "Host", "", false);
        self.field(ui, "JELLYFIN_API_KEY", "API Key", hint, true);
        self.field(ui, "JELLYFIN_USERNAME", "Username", hint, false);

        section(ui, "Media Types");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let size = vec2((ui.available_width() - 12.0) / 4.0, ROW);
            for ((_, text), on) in MEDIA.iter().zip(&mut self.form.media) {
                if choice(ui, text, size, *on).clicked() {
                    *on = !*on;
                }
            }
        });

        section(ui, "Libraries");
        filter_mode(ui, &mut self.form.library_allow, "LIBRARY_FILTER_MODE");
        let text = format!("Select Libraries ({})", self.form.libraries.len());
        if wide_button(ui, &text).clicked() {
            self.open_libraries(ui.ctx());
        }

        section(ui, "Tags");
        filter_mode(ui, &mut self.form.tag_allow, "TAG_FILTER_MODE");
        let text = format!("Select Tags ({})", self.form.tags.len());
        if wide_button(ui, &text).clicked() {
            self.dialog = Some(Dialog::Tags {
                input: String::new(),
                tags: self.form.tags.clone(),
            });
        }
    }

    fn artwork_column(&mut self, ui: &mut Ui) {
        section(ui, "TMDB");
        let hint = "Leave Blank to Disable";
        self.field(ui, "TMDB_API_KEY", "API Key", hint, true);
        self.field(ui, "TMDB_LANGUAGES", "Languages", hint, false);

        section(ui, "Posters");
        self.switch(ui, "ALWAYS_USE_TMDB", "Always Use TMDB");
        self.switch(ui, "SEASON_OVER_SERIES", "Prefer Season Over Series");
        self.switch(ui, "TEXTLESS_POSTERS", "Prefer Textless");
        row(ui, "Padding", "POSTER_PADDING", |ui| {
            let value = &mut self.form.padding;
            let response = combo(ui, "padding", value, &PADDINGS, str::to_owned);
            with_tooltip(response, "POSTER_PADDING");
        });

        section(ui, "Album Covers");
        self.switch(ui, "SEARCH_MUSICBRAINZ", "Search MusicBrainz for IDs");
        self.switch(ui, "ALWAYS_USE_COVERART", "Always Use Cover Art Archive");
        self.switch(ui, "RELEASE_OVER_GROUP", "Prefer Release Over Group");
    }

    fn system_column(&mut self, ui: &mut Ui) {
        section(ui, "Discord");
        self.switch(ui, "SHOW_JELLYFIN_LOGO", "Show Small Jellyfin Logo");
        self.switch(ui, "SHOW_SERVER_NAME", "Show Server Name");
        self.switch(ui, "SHOW_GENERIC_STATUS", "Show Generic Status Only");
        self.switch(ui, "IMDB_EXTERNAL_LINKS", "Prefer IMDb Links");
        row(ui, "Music Status", "MUSIC_STATUS_FIELD", |ui| {
            let value = &mut self.form.music_field;
            let name = |field| format!("{field} Name");
            let response = combo(ui, "music", value, &MUSIC_FIELDS, name);
            with_tooltip(response, "MUSIC_STATUS_FIELD");
        });

        section(ui, "System");
        if toggle(ui, &mut self.autostart, "Open on Startup").changed()
            && let Err(e) = autostart::set(self.autostart)
        {
            self.report(format!("Failed to Change Startup: {e}"));
            self.autostart = autostart::is_enabled();
        }
        self.switch(ui, "START_MINIMIZED", "Start Minimized (If Connected)");
        ui.add_enabled_ui(self.has_tray, |ui| {
            self.switch(ui, "MINIMIZE_ON_CLOSE", "Close to Tray");
        })
        .response
        .on_disabled_hover_text("This desktop environment does not have a system tray.");

        section(ui, "Advanced");
        for (number, value) in NUMBERS.iter().zip(&mut self.form.numbers) {
            row(ui, number.label, number.key, |ui| {
                // From right to left.
                ui.spacing_mut().item_spacing.x = 0.0;
                if button(ui, "+", Vec2::splat(ROW)).clicked() {
                    *value = (*value + 1).min(9999);
                }
                let drag = egui::DragValue::new(value)
                    .range(number.min..=9999)
                    .suffix("s")
                    .update_while_editing(false);
                let size = [COMBO - 2.0 * ROW, ROW];
                with_tooltip(ui.add_sized(size, drag), number.key);
                if button(ui, "\u{2212}", Vec2::splat(ROW)).clicked() {
                    *value = (*value - 1).max(number.min);
                }
            });
        }
        row(ui, "Log Level", "", |ui| {
            let name = |level: Level| level.name().to_owned();
            combo(ui, "level", &mut self.form.log_level, &Level::ALL, name);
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
        let frame = Frame::popup(&ctx.global_style()).inner_margin(16);
        let modal = Modal::new(Id::unique("dialog")).frame(frame);
        let response = modal.show(ctx, |ui| {
            ui.set_width(300.0);
            let title = match (&dialog, self.form.library_allow, self.form.tag_allow) {
                (Dialog::Libraries { .. }, false, _) => "Library Denylist",
                (Dialog::Libraries { .. }, true, _) => "Library Allowlist",
                (Dialog::Tags { .. }, _, false) => "Tag Denylist",
                (Dialog::Tags { .. }, _, true) => "Tag Allowlist",
            };
            section(ui, title);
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
                                if toggle(ui, &mut on, &library.name).changed() {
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
                        save = save_button(ui).clicked();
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
                            row(ui, tag, "", |ui| {
                                keep = !button(ui, "Remove", vec2(72.0, ROW)).clicked();
                            });
                            keep
                        });
                    });
                    save = save_button(ui).clicked();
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
        let bar = Frame::new()
            .fill(BAR)
            .inner_margin(Margin::symmetric(24, 0));
        Panel::top("bar")
            .exact_size(54.0)
            .resizable(false)
            .frame(bar)
            .show(ui, |ui| self.top_bar(ui));
        Panel::bottom("log")
            .exact_size(136.0)
            .resizable(false)
            .frame(bar.inner_margin(Margin::symmetric(24, 8)))
            .show(ui, |ui| self.log_panel(ui));
        let margin = Margin {
            left: 24,
            right: 24,
            top: 16,
            bottom: 8,
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(margin))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 40.0;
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
