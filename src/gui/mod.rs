//! The settings window, which runs as a process of its own.

mod form;
mod icons;
mod presets;
mod settings;
mod theme;
mod widgets;
#[cfg_attr(windows, path = "window_windows.rs")]
mod window;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use egui::{
    self, Align, Frame, Id, Layout, Margin, Modal, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use crate::config::{Config, Ini, split_list};
use crate::jellyfin::{Jellyfin, Library};
use crate::link::{self, Writer};
use crate::log::Level;
use crate::{Options, autostart, system};
use form::{FIELDS, Form, MEDIA, MUSIC_FIELDS, PADDINGS};
use icons::Icon;
use settings::Tab;
use widgets::{icon_button, main_button, nav, segments, switch, text_line};

/// Changes made in quick succession are applied together.
const APPLY_DELAY: Duration = Duration::from_millis(800);
const MAX_LOG: usize = 500;

const SIDEBAR: f32 = 170.0;
/// Of the column with the names of the settings.
const LABEL: f32 = 138.0;
const FIELD: f32 = 360.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Connection,
    Media,
    Artwork,
    Discord,
}

impl Page {
    const ALL: [(Page, Icon, &str); 4] = [
        (Page::Connection, Icon::Server, "Connection"),
        (Page::Media, Icon::Film, "What to show"),
        (Page::Artwork, Icon::Picture, "Artwork"),
        (Page::Discord, Icon::Bubble, "Discord"),
    ];
}

/// More about a setting, for those whose name doesn't say it all.
fn tooltip(key: &str) -> &'static str {
    match key {
        "JELLYFIN_HOST" => "For example https://jellyfin.example.com or http://192.168.1.10:8096",
        "JELLYFIN_API_KEY" => "Filled in when you sign in with Quick Connect.",
        "JELLYFIN_USERNAME" => "Whose playback to show in Discord.",
        "TMDB_LANGUAGES" => "The languages of posters, separated by commas. For example: en, es",
        "ALWAYS_USE_TMDB" => "Instead of the posters on your server.",
        "TEXTLESS_POSTERS" => "For posters from TMDB.",
        "SEARCH_MUSICBRAINZ" => {
            "Searches by artist and album when your server doesn't know the album's ID."
        }
        "ALWAYS_USE_COVERART" => "Instead of the album covers on your server.",
        "RELEASE_OVER_GROUP" => {
            "Uses the cover of the exact release, not the usual one of the album."
        }
        "SHOW_JELLYFIN_LOGO" => "In the corner of the poster or album cover.",
        "IMDB_EXTERNAL_LINKS" => "Instead of other sites.",
        "POLLING_RATE" => {
            "How often to ask Jellyfin what is playing, and the least time between updates in Discord."
        }
        "SEEK_THRESHOLD" => "How far you have to jump before the time in Discord is corrected.",
        "PAUSED_TIMEOUT" => "How long a paused status stays. With 0, it's cleared at once.",
        _ => "",
    }
}

fn tip(response: Response, key: &str) -> Response {
    match tooltip(key) {
        "" => response,
        text => response.on_hover_text(text),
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
    output: Writer,
    input: Receiver<String>,
    log: VecDeque<(Level, String)>,
    connected: bool,
    has_tray: bool,
    autostart: bool,
    apply_at: Option<Instant>,
    dialog: Option<Dialog>,
    closing: bool,
    page: Page,
    settings: Option<Tab>,
    /// The theme, accent color and corners in use.
    look: Option<(&'static str, String, bool)>,
}

pub fn run(options: Options) -> ExitCode {
    let ini = match Ini::load(&options.ini_path) {
        Ok(ini) => ini,
        Err(e) => {
            system::show_error(&format!("cannot read {:?}: {e}", options.ini_path));
            return ExitCode::FAILURE;
        }
    };
    let link = link::connect().and_then(|(reader, mut writer)| {
        writer.write_all(b"window\n")?;
        Ok((reader, writer))
    });
    let Ok((reader, output)) = link else {
        eprintln!("jellybeacon: it is not running; start it without --settings");
        return ExitCode::FAILURE;
    };

    let viewport = egui::ViewportBuilder::default()
        .with_title("Jellybeacon")
        .with_app_id("jellybeacon")
        .with_inner_size([900.0, 600.0])
        .with_min_inner_size([720.0, 480.0]);
    let result = window::run(viewport, move |ctx| {
        theme::install_font(ctx);
        let (sender, input) = mpsc::channel();
        let ctx = ctx.clone();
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
        App {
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
            page: Page::Connection,
            settings: None,
            look: None,
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            system::show_error(&format!("cannot open the window: {e}"));
            ExitCode::FAILURE
        }
    }
}

impl App {
    fn send(&mut self, command: &str) {
        let sent = writeln!(self.output, "{command}").and_then(|()| self.output.flush());
        if let Err(e) = sent {
            self.report(format!("Lost connection: {e}"));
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
            Err(e) => self.report(format!("Cannot save the settings: {e}")),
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
            before.copy_window_settings(&mut self.form);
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
}

/// A setting with its name on the left.
fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    let c = theme::get();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL, 32.0), Sense::hover());
        let at = pos2(rect.left(), rect.center().y - 9.0);
        text_line(ui.painter(), at, label, 13.5, c.text, LABEL - 8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
            content(ui);
        });
    });
    ui.add_space(8.0);
}

/// Several switches, the first of which lines up with the name on the left.
fn switches(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    row(ui, label, |ui| {
        ui.add_space(6.0);
        content(ui);
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.set_max_width(ui.available_width().min(430.0));
    ui.label(RichText::new(text).color(theme::get().muted));
}

impl App {
    fn field(&mut self, ui: &mut Ui, key: &str, label: &str, placeholder: &str, secret: bool) {
        let index = FIELDS.iter().position(|name| *name == key);
        let text = &mut self.form.fields[index.expect("known setting")];
        let c = theme::get();
        let locked = self.connected;
        row(ui, label, |ui| {
            let focused = ui.ctx().memory(|m| m.has_focus(Id::unique(key)));
            let edit = TextEdit::singleline(text)
                .hint_text(RichText::new(placeholder).color(c.muted))
                .password(secret && (locked || !focused))
                .id(Id::unique(key))
                .interactive(!locked)
                .text_color(if locked { c.muted } else { c.text })
                .background_color(if locked { c.surface } else { c.button })
                .margin(Margin::symmetric(11, 7))
                .desired_width(FIELD.min(ui.available_width()));
            tip(ui.add(edit), key);
        });
    }

    fn switch(&mut self, ui: &mut Ui, key: &str, text: &str) {
        tip(switch(ui, self.form.switch(key), text), key);
    }

    fn sidebar(&mut self, ui: &mut Ui, area: Rect) {
        let c = theme::get();
        let mark = Rect::from_min_size(area.min + vec2(15.0, 14.0), vec2(32.0, 32.0));
        icons::logo(ui, mark);
        let at = pos2(mark.right() + 8.0, mark.center().y - 13.0);
        text_line(
            ui.painter(),
            at,
            "Jellybeacon",
            19.0,
            c.text,
            area.right() - at.x,
        );

        let inner = Rect::from_min_max(area.min + vec2(8.0, 60.0), area.max - vec2(8.0, 8.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (page, icon, name) in Page::ALL {
                if nav(ui, icon, name, self.page == page) {
                    self.page = page;
                }
            }
        });
        let foot = inner.with_min_y(inner.bottom() - 34.0);
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| {
            if nav(ui, Icon::Settings, "Settings", self.settings.is_some()) {
                self.settings = Some(Tab::General);
            }
        });
        // The state at a glance, on every page.
        let (text, color) = if self.connected {
            ("Running", c.good)
        } else {
            ("Stopped", c.muted)
        };
        let dot = pos2(foot.left() + 21.0, foot.top() - 20.0);
        ui.painter().circle_filled(dot, 4.5, color);
        let at = pos2(foot.left() + 42.0, dot.y - 9.0);
        text_line(ui.painter(), at, text, 13.5, c.muted, 100.0);
    }

    fn top_bar(&mut self, ui: &mut Ui, title: &str) {
        ui.label(RichText::new(title).heading());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.connected {
                if ui.button("Disconnect").clicked() {
                    self.send("disconnect");
                }
            } else if main_button(ui, "Connect").clicked() {
                self.save();
                self.apply_at = None;
                // This is where the code of Quick Connect appears.
                self.page = Page::Connection;
                self.send("connect");
            }
        });
    }

    fn connection(&mut self, ui: &mut Ui) {
        let optional = "Empty for Quick Connect";
        self.field(ui, "JELLYFIN_HOST", "Server address:", "", false);
        self.field(ui, "JELLYFIN_API_KEY", "API key:", optional, true);
        self.field(ui, "JELLYFIN_USERNAME", "Username:", optional, false);
        row(ui, "", |ui| {
            ui.add_space(-6.0);
            hint(
                ui,
                if self.connected {
                    "Disconnect to change these."
                } else {
                    "Enter the address and click Connect. To sign in with Quick Connect, leave the \
                     other two empty."
                },
            );
        });

        ui.horizontal(|ui| {
            ui.label(RichText::new("Log").size(15.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Open log file").clicked() {
                    let path = self.options.log_path.clone();
                    self.open(&path);
                }
            });
        });
        self.log_lines(ui);
    }

    fn open(&mut self, path: &Path) {
        if let Err(e) = system::open_file(path) {
            self.report(format!("Cannot open the file: {e}"));
        }
    }

    fn log_lines(&mut self, ui: &mut Ui) {
        let c = theme::get();
        let frame = Frame::new()
            .fill(c.surface)
            .corner_radius(c.radius(8.0))
            .inner_margin(Margin::symmetric(12, 9));
        frame.show(ui, |ui| {
            let list = ScrollArea::vertical().stick_to_bottom(true);
            list.auto_shrink(false).show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.spacing_mut().interact_size.y = 0.0;
                for (level, message) in &self.log {
                    ui.horizontal_wrapped(|ui| {
                        let color = match level {
                            Level::Debug | Level::Verbose => c.muted,
                            Level::Info => c.text,
                            Level::Warning => c.warning,
                            Level::Error | Level::Critical => c.error,
                        };
                        if message.starts_with("http") && !message.contains(' ') {
                            ui.hyperlink(message);
                        } else {
                            ui.label(RichText::new(message).color(color));
                        }
                    });
                }
            });
        });
    }

    fn media(&mut self, ui: &mut Ui) {
        switches(ui, "Media:", |ui| {
            for ((_, text), on) in MEDIA.iter().zip(&mut self.form.media) {
                switch(ui, on, text);
            }
        });
        for (label, button, is_libraries) in [
            ("Libraries:", "Choose libraries", true),
            ("Tags:", "Choose tags", false),
        ] {
            row(ui, label, |ui| {
                let (allow, count) = if is_libraries {
                    (&mut self.form.library_allow, self.form.libraries.len())
                } else {
                    (&mut self.form.tag_allow, self.form.tags.len())
                };
                let modes = ["Hide the chosen ones", "Show only the chosen ones"];
                if let Some(i) = segments(ui, &modes, usize::from(*allow)) {
                    *allow = i == 1;
                }
                ui.horizontal(|ui| {
                    if ui.button(button).clicked() {
                        if is_libraries {
                            self.open_libraries(ui.ctx());
                        } else {
                            self.dialog = Some(Dialog::Tags {
                                input: String::new(),
                                tags: self.form.tags.clone(),
                            });
                        }
                    }
                    let text = match count {
                        0 => "None chosen, so everything is shown".to_owned(),
                        n => format!("{n} chosen"),
                    };
                    ui.label(RichText::new(text).color(theme::get().muted));
                });
            });
        }
    }

    fn artwork(&mut self, ui: &mut Ui) {
        self.field(
            ui,
            "TMDB_API_KEY",
            "TMDB API key:",
            "Empty to not use TMDB",
            true,
        );
        self.field(ui, "TMDB_LANGUAGES", "TMDB languages:", "Any", false);
        row(ui, "", |ui| {
            ui.add_space(-6.0);
            hint(
                ui,
                if self.connected {
                    "Posters need this if your server can't be reached from the internet. \
                     Disconnect to change it."
                } else {
                    "Posters need this if your server can't be reached from the internet."
                },
            );
        });
        switches(ui, "Posters:", |ui| {
            self.switch(ui, "ALWAYS_USE_TMDB", "Always use TMDB");
            self.switch(
                ui,
                "SEASON_OVER_SERIES",
                "Use the season's poster for shows",
            );
            self.switch(ui, "TEXTLESS_POSTERS", "Prefer posters without text");
        });
        row(ui, "Square posters:", |ui| {
            let names = ["No", "Black sides", "Transparent sides"];
            let at = PADDINGS.iter().position(|p| *p == self.form.padding);
            if let Some(i) = segments(ui, &names, at.unwrap_or(0)) {
                self.form.padding = PADDINGS[i];
            }
            hint(
                ui,
                "Discord cuts off the top and bottom of posters that aren't square.",
            );
        });
        switches(ui, "Album covers:", |ui| {
            self.switch(ui, "SEARCH_MUSICBRAINZ", "Search for albums on MusicBrainz");
            self.switch(
                ui,
                "ALWAYS_USE_COVERART",
                "Always use the Cover Art Archive",
            );
            self.switch(
                ui,
                "RELEASE_OVER_GROUP",
                "Prefer the cover of the exact release",
            );
        });
    }

    fn discord(&mut self, ui: &mut Ui) {
        switches(ui, "Status:", |ui| {
            self.switch(ui, "SHOW_JELLYFIN_LOGO", "Small Jellyfin logo");
            let text = "Name of your server instead of \u{201c}Jellyfin\u{201d}";
            self.switch(ui, "SHOW_SERVER_NAME", text);
            let text = "Only say that Jellyfin is in use, not what's playing";
            self.switch(ui, "SHOW_GENERIC_STATUS", text);
            self.switch(ui, "IMDB_EXTERNAL_LINKS", "Link to IMDb when possible");
        });
        row(ui, "Music:", |ui| {
            let at = MUSIC_FIELDS
                .iter()
                .position(|f| *f == self.form.music_field);
            if let Some(i) = segments(ui, &MUSIC_FIELDS, at.unwrap_or(0)) {
                self.form.music_field = MUSIC_FIELDS[i];
            }
            hint(ui, "What comes after \u{201c}Listening to\u{201d}.");
        });
    }

    fn open_libraries(&mut self, ctx: &egui::Context) {
        let [host, api_key, ..] = &self.form.fields;
        if host.trim().is_empty() {
            self.report("Enter the address of your server first".to_owned());
            self.page = Page::Connection;
            return;
        }
        if api_key.trim().is_empty() {
            self.report("Connect to your server first".to_owned());
            self.page = Page::Connection;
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
        let (mut save, mut cancel) = (false, false);
        let response = modal("dialog", 18).show(ctx, |ui| {
            let c = theme::get();
            ui.set_width(320.0);
            let title = match (&dialog, self.form.library_allow, self.form.tag_allow) {
                (Dialog::Libraries { .. }, false, _) => "Libraries to hide",
                (Dialog::Libraries { .. }, true, _) => "Libraries to show",
                (Dialog::Tags { .. }, _, false) => "Tags to hide",
                (Dialog::Tags { .. }, _, true) => "Tags to show",
            };
            ui.label(RichText::new(title).size(18.0));
            ui.add_space(6.0);
            let mut ready = true;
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
                            ui.label(RichText::new("Loading\u{2026}").color(c.muted));
                        }
                        Ok(libraries) if libraries.is_empty() => {
                            ui.label(RichText::new("There are no libraries.").color(c.muted));
                        }
                        Ok(libraries) => {
                            for library in libraries {
                                let mut on = selected.contains(&library.id);
                                if switch(ui, &mut on, &library.name).changed() {
                                    selected.retain(|id| *id != library.id);
                                    if on {
                                        selected.push(library.id.clone());
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let text = format!("Cannot get the libraries: {e}");
                            ui.label(RichText::new(text).color(c.error));
                        }
                    });
                    ready = loading.is_none() && found.is_ok();
                }
                Dialog::Tags { input, tags } => {
                    let edit = TextEdit::singleline(input)
                        .hint_text(RichText::new("Type a tag and press Enter").color(c.muted))
                        .margin(Margin::symmetric(11, 7))
                        .desired_width(f32::INFINITY);
                    let edit = ui.add(edit);
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        add_tags(tags, input);
                        edit.request_focus();
                    }
                    let list = ScrollArea::vertical().max_height(260.0);
                    list.auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        tags.retain(|tag| {
                            let mut keep = true;
                            ui.horizontal(|ui| {
                                ui.label(tag);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let size = vec2(30.0, 30.0);
                                    keep = !icon_button(ui, Icon::Cross, size, "Remove").clicked();
                                });
                            });
                            keep
                        });
                    });
                }
            }
            ui.add_space(8.0);
            let size = vec2(ui.available_width(), 32.0);
            let layout = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                cancel = ui.button("Cancel").clicked();
                ui.add_enabled_ui(ready, |ui| save = main_button(ui, "Save").clicked());
            });
        });
        if save {
            match dialog {
                Dialog::Libraries { selected, .. } => self.form.libraries = selected,
                Dialog::Tags { mut tags, input } => {
                    // Typed, but without pressing Enter.
                    add_tags(&mut tags, &mut input.clone());
                    self.form.tags = tags;
                }
            }
        } else if !cancel && !response.should_close() {
            self.dialog = Some(dialog);
        }
    }
}

fn add_tags(tags: &mut Vec<String>, input: &mut String) {
    for tag in split_list(input) {
        if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
            tags.push(tag);
        }
    }
    input.clear();
}

/// A window in front of everything else.
fn modal(id: &str, margin: i8) -> Modal {
    let c = theme::get();
    let frame = Frame::new()
        .fill(c.bg)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(c.radius(12.0))
        .inner_margin(Margin::symmetric(20, margin));
    let shade = egui::Color32::from_black_alpha(128);
    Modal::new(Id::unique(id))
        .frame(frame)
        .backdrop_color(shade)
}

impl App {
    /// What doesn't draw anything. This also runs while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context) {
        self.receive(ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.handle_close();
        }
        let rounded = *self.form.switch("ROUNDED_CORNERS");
        let look = Some((self.form.theme, self.form.accent.clone(), rounded));
        if self.look != look {
            theme::apply(ctx, self.form.theme, &self.form.accent, rounded);
            self.look = look;
            ctx.request_repaint();
        }
    }

    /// Once the window is gone. On a Mac, quitting from the menu leads here directly.
    fn on_exit(&mut self) {
        if !self.closing {
            self.handle_close();
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        let c = theme::get();
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0.0, c.chrome);
        self.sidebar(ui, window.with_max_x(window.left() + SIDEBAR));

        // The page is a panel lying on the window.
        let mut panel = window.shrink(8.0);
        panel.min.x = window.left() + SIDEBAR;
        ui.painter().rect_filled(panel, c.radius(12.0), c.bg);
        let inner = panel.shrink2(vec2(22.0, 0.0));
        let bar = inner.with_max_y(panel.top() + 60.0);
        let layout = Layout::left_to_right(Align::Center);
        let page = self.page;
        let title = Page::ALL.iter().find(|p| p.0 == page).map_or("", |p| p.2);
        ui.scope_builder(UiBuilder::new().max_rect(bar).layout(layout), |ui| {
            self.top_bar(ui, title);
        });
        let body = Rect::from_min_max(
            pos2(inner.left(), bar.bottom() + 4.0),
            inner.max - vec2(0.0, 18.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| match page {
            Page::Connection => self.connection(ui),
            _ => {
                let list = ScrollArea::vertical().id_salt(page as u8);
                list.auto_shrink(false).show(ui, |ui| match page {
                    Page::Media => self.media(ui),
                    Page::Artwork => self.artwork(ui),
                    _ => self.discord(ui),
                });
            }
        });

        let ctx = ui.ctx().clone();
        self.show_settings(&ctx);
        self.show_dialog(&ctx);
        self.apply_changes(&ctx);
    }
}
