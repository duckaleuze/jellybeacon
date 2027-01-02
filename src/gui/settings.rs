//! The Settings window. Every change takes effect at once.

use super::form::NUMBERS;
use super::icons::{self, Icon};
use super::presets::{PRESETS, Preset};
use super::widgets::{icon_button, link, segments, switch, text_line};
use super::{App, hint, modal, row, switches, theme, tip};
use crate::autostart;
use crate::log::Level;
use egui::{
    self, Button, ComboBox, CursorIcon, DragValue, Frame, Grid, Rect, Response, RichText, Role,
    ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, color_picker, pos2, vec2,
};

const REPOSITORY: &str = "https://github.com/duckaleuze/jellybeacon";
const CHANGELOG: &str = "https://github.com/duckaleuze/jellybeacon/blob/main/CHANGELOG.md";
const ISSUES: &str = "https://github.com/duckaleuze/jellybeacon/issues";
const MORE_SETTINGS: &str =
    "https://github.com/duckaleuze/jellybeacon/blob/main/docs/settings.md#advanced-settings";
const DEVELOPER: &str = "https://github.com/duckaleuze";

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    General,
    Appearance,
    Advanced,
    About,
}

impl Tab {
    const ALL: [(Tab, &str); 4] = [
        (Tab::General, "General"),
        (Tab::Appearance, "Appearance"),
        (Tab::Advanced, "Advanced"),
        (Tab::About, "About"),
    ];
}

impl App {
    pub fn show_settings(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.settings else {
            return;
        };
        let space = ctx.content_rect().size() - vec2(64.0, 60.0);
        let mut close = false;
        let response = modal("settings", 18).show(ctx, |ui| {
            let size = vec2(600.0, 464.0).min(space);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.label(RichText::new("Settings").size(18.0));
                ui.add_space(4.0);
                let current = Tab::ALL.iter().position(|(t, _)| *t == tab).unwrap_or(0);
                if let Some(i) = segments(ui, &Tab::ALL.map(|(_, name)| name), current) {
                    self.settings = Some(Tab::ALL[i].0);
                }
                ui.add_space(12.0);
                let content = Rect::from_min_max(ui.cursor().min, area.max - vec2(0.0, 44.0));
                ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
                    let list = ScrollArea::vertical().id_salt(current);
                    list.auto_shrink(false).show(ui, |ui| match tab {
                        Tab::General => self.general(ui),
                        Tab::Appearance => self.appearance(ui),
                        Tab::Advanced => self.advanced(ui),
                        Tab::About => about(ui),
                    });
                });
            });
            let button = Rect::from_min_max(area.max - vec2(84.0, 32.0), area.max);
            close = ui.put(button, Button::new("Close")).clicked();
        });
        if close || response.should_close() {
            self.settings = None;
        }
    }

    fn general(&mut self, ui: &mut Ui) {
        switches(ui, "Startup:", |ui| {
            if switch(ui, &mut self.autostart, "Open Jellybeacon when I log in").changed()
                && let Err(e) = autostart::set(self.autostart)
            {
                self.report(format!("Cannot change what opens at login: {e}"));
                self.autostart = autostart::is_enabled();
            }
            self.switch(
                ui,
                "START_MINIMIZED",
                "Don't show this window when it opens",
            );
        });
        switches(ui, "Window:", |ui| {
            let tray = self.has_tray;
            let text = "Keep running when I close this window";
            ui.add_enabled_ui(tray, |ui| self.switch(ui, "MINIMIZE_ON_CLOSE", text));
            if tray {
                hint(
                    ui,
                    if cfg!(target_os = "macos") {
                        "You can open it again from the menu bar."
                    } else {
                        "You can open it again from the tray icon."
                    },
                );
            } else {
                hint(
                    ui,
                    "This desktop has no system tray, so closing the window quits.",
                );
            }
        });
    }

    fn appearance(&mut self, ui: &mut Ui) {
        row(ui, "Theme:", |ui| {
            // Cuts a row in half, so it's clear that there are more.
            let list = ScrollArea::vertical().id_salt("themes").max_height(198.0);
            list.show(ui, |ui| {
                let width = (ui.available_width() - 20.0) / 2.0;
                let grid = Grid::new("themes").num_columns(2);
                grid.spacing(vec2(8.0, 8.0)).show(ui, |ui| {
                    for (i, preset) in PRESETS.iter().enumerate() {
                        let selected = preset.id == self.form.theme;
                        if theme_button(ui, preset, width, selected).clicked() {
                            self.form.theme = preset.id;
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            });
        });
        row(ui, "Accent color:", |ui| {
            ui.horizontal(|ui| {
                let mut color = theme::get().accent;
                let opaque = color_picker::Alpha::Opaque;
                let picker = color_picker::color_edit_button_srgba(ui, &mut color, opaque);
                if picker.on_hover_cursor(CursorIcon::PointingHand).changed() {
                    self.form.accent = theme::color_to_hex(color);
                }
                if theme::parse_color(&self.form.accent).is_none() {
                    let text = RichText::new("From the theme");
                    ui.label(text.color(theme::get().muted));
                } else if ui.button("Use the theme's color").clicked() {
                    self.form.accent.clear();
                }
            });
        });
        switches(ui, "", |ui| {
            self.switch(ui, "ROUNDED_CORNERS", "Rounded corners");
        });
    }

    fn advanced(&mut self, ui: &mut Ui) {
        for (number, value) in NUMBERS.iter().zip(&mut self.form.numbers) {
            row(ui, number.label, |ui| {
                seconds(ui, value, number.min, number.key);
            });
        }
        row(ui, "Log level:", |ui| {
            let list = ComboBox::from_id_salt("level").width(120.0);
            let list = list.selected_text(level_name(self.form.log_level));
            let list = list.show_ui(ui, |ui| {
                for level in Level::ALL {
                    ui.selectable_value(&mut self.form.log_level, level, level_name(level));
                }
            });
            list.response.on_hover_cursor(CursorIcon::PointingHand);
        });
        row(ui, "", |ui| {
            if ui.button("Open settings file").clicked() {
                let path = self.options.ini_path.clone();
                self.open(&path);
            }
            ui.horizontal(|ui| {
                let text = RichText::new("It has a few more settings.");
                ui.label(text.color(theme::get().muted));
                link(ui, "What they do", MORE_SETTINGS);
            });
        });
    }
}

fn level_name(level: Level) -> String {
    let name = level.name();
    name[..1].to_owned() + &name[1..].to_lowercase()
}

/// A number of seconds, with buttons for less and more.
fn seconds(ui: &mut Ui, value: &mut i64, min: i64, key: &str) {
    let c = theme::get();
    let frame = Frame::new().fill(c.button).corner_radius(c.radius(7.0));
    let response = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let size = vec2(32.0, 32.0);
            if icon_button(ui, Icon::Minus, size, "Less").clicked() {
                *value = (*value - 1).max(min);
            }
            let drag = DragValue::new(value)
                .range(min..=9999)
                .suffix(" s")
                .update_while_editing(false);
            tip(ui.add_sized(vec2(64.0, 32.0), drag), key);
            if icon_button(ui, Icon::Plus, size, "More").clicked() {
                *value = (*value + 1).min(9999);
            }
        });
    });
    tip(response.response, key);
}

fn theme_button(ui: &mut Ui, preset: &Preset, width: f32, selected: bool) -> Response {
    let c = theme::get();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, preset.name));
    let fill = if selected {
        c.select
    } else if response.hovered() {
        c.button_hover
    } else {
        c.button
    };
    ui.painter().rect_filled(rect, c.radius(7.0), fill);
    if response.has_focus() {
        icons::focus_ring(ui.painter(), rect.shrink(2.0), c.radius(5.0));
    }
    let middle = pos2(rect.left() + 20.0, rect.center().y);
    let swatch = Rect::from_center_size(middle, vec2(20.0, 20.0));
    theme::swatch(ui.painter(), swatch, preset);
    let at = pos2(swatch.right() + 10.0, rect.center().y - 9.0);
    let width = rect.right() - at.x - 6.0;
    text_line(ui.painter(), at, preset.name, 13.5, c.text, width);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn about(ui: &mut Ui) {
    let c = theme::get();
    let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let logo = Rect::from_min_size(top.min - vec2(6.0, 6.0), vec2(76.0, 76.0));
    icons::logo(ui, logo);
    let at = top.min + vec2(80.0, 9.0);
    text_line(ui.painter(), at, "Jellybeacon", 21.0, c.text, 300.0);
    let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
    let at = at + vec2(0.0, 28.0);
    text_line(ui.painter(), at, version, 13.5, c.muted, 300.0);
    ui.add_space(10.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, c.line);
    ui.add_space(8.0);

    // Rows of text, which are lower than rows of buttons.
    ui.spacing_mut().interact_size.y = 18.0;
    let fact = |ui: &mut Ui, name: &str, content: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(124.0, 18.0), Sense::hover());
            text_line(ui.painter(), rect.min, name, 13.5, c.muted, rect.width());
            content(ui);
        });
    };
    fact(ui, "Developed by:", &mut |ui| {
        link(ui, "duckaleuze", DEVELOPER)
    });
    fact(ui, "License:", &mut |ui| _ = ui.label("GPL-3.0"));
    fact(ui, "Links:", &mut |ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        link(ui, "Source code", REPOSITORY);
        link(ui, "What's new", CHANGELOG);
        link(ui, "Report a problem", ISSUES);
    });
    ui.add_space(10.0);
    let text = "Not affiliated with or endorsed by Jellyfin or Discord. This product uses the TMDB \
                API but is not endorsed or certified by TMDB.";
    ui.label(RichText::new(text).color(c.muted));
}
