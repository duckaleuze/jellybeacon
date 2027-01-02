//! Building blocks of the window.

use super::icons::{self, Icon};
use super::theme;
use egui::{
    self, Color32, CursorIcon, Painter, Pos2, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo,
    pos2, text::LayoutJob, vec2,
};

/// Draws one line of text, cut off with "…" at `max_width`.
pub fn text_line(
    painter: &Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    max_width: f32,
) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), theme::font(size), color);
    job.wrap.max_width = max_width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.galley(pos, painter.layout_job(job), color);
}

/// Quiet until it's pointed at.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: Vec2, label: &str) -> Response {
    let c = theme::get();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter()
            .rect_filled(rect, c.radius(7.0), c.text.gamma_multiply(0.1));
    }
    if response.has_focus() {
        icons::focus_ring(ui.painter(), rect.shrink(1.0), c.radius(7.0));
    }
    let color = if hot { c.text } else { c.muted };
    icons::paint(ui.painter(), icon, rect.center(), 14.0, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A button in the accent color, for the main thing to do.
pub fn main_button(ui: &mut Ui, label: &str) -> Response {
    let c = theme::get();
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(label.to_owned(), theme::font(13.5), c.on_accent);
    let size = vec2(galley.size().x + 28.0, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let fill = if response.hovered() {
        c.accent.lerp_to_gamma(Color32::WHITE, 0.15)
    } else {
        c.accent
    };
    let painter = ui.painter();
    painter.rect_filled(rect, c.radius(7.0), fill);
    if response.has_focus() {
        icons::focus_ring(painter, rect.expand(2.0), c.radius(9.0));
    }
    painter.galley(rect.center() - galley.size() / 2.0, galley, c.on_accent);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row of options of which one is chosen. Returns the one that was clicked.
pub fn segments(ui: &mut Ui, labels: &[&str], current: usize) -> Option<usize> {
    let c = theme::get();
    let mut clicked = None;
    let frame = egui::Frame::new()
        .fill(c.button)
        .corner_radius(c.radius(8.0))
        .inner_margin(3.0);
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, label) in labels.iter().enumerate() {
                let color = if i == current { c.text } else { c.muted };
                let galley =
                    ui.painter()
                        .layout_no_wrap((*label).to_owned(), theme::font(13.5), color);
                let size = vec2(galley.size().x + 22.0, 26.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                response
                    .widget_info(|| WidgetInfo::selected(Role::Tab, true, i == current, *label));
                let painter = ui.painter();
                if i == current {
                    let fill = c.bg.lerp_to_gamma(c.accent, 0.34);
                    painter.rect_filled(rect, c.radius(6.0), fill);
                } else if response.hovered() {
                    painter.rect_filled(rect, c.radius(6.0), c.text.gamma_multiply(0.06));
                }
                if response.has_focus() {
                    icons::focus_ring(painter, rect.shrink(1.0), c.radius(6.0));
                }
                painter.galley(rect.center() - galley.size() / 2.0, galley, color);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked.filter(|i| *i != current)
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let c = theme::get();
    let width = ui.available_width() - 42.0;
    let galley = ui
        .painter()
        .layout(label.to_owned(), theme::font(13.5), c.text, width);
    let size = vec2(42.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), vec2(32.0, 18.0));
    let (fill, knob, x) = if *on {
        (c.accent, c.on_accent, track.right() - 9.0)
    } else {
        (c.border, c.muted, track.left() + 9.0)
    };
    let painter = ui.painter();
    painter.rect_filled(track, c.radius(9.0), fill);
    if response.has_focus() {
        icons::focus_ring(painter, track, c.radius(9.0));
    }
    let knob_rect = Rect::from_center_size(pos2(x, track.center().y), vec2(12.0, 12.0));
    painter.rect_filled(knob_rect, c.radius(6.0), knob);
    let text = pos2(rect.left() + 42.0, rect.center().y - galley.size().y / 2.0);
    painter.galley(text, galley, c.text);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Text that opens a page when it's clicked.
pub fn link(ui: &mut Ui, label: &str, url: &str) {
    let color = theme::get().section;
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(label.to_owned(), theme::font(13.5), color);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, label));
    ui.painter().galley(rect.min, galley, color);
    if response.hovered() || response.has_focus() {
        let line = egui::Stroke::new(1.0, color);
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.0, line);
    }
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

/// An entry of the sidebar. Returns whether it was clicked.
pub fn nav(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> bool {
    let c = theme::get();
    let size = vec2(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    let painter = ui.painter();
    let hovered = response.hovered();
    if selected {
        painter.rect_filled(rect, c.radius(8.0), c.select_chrome);
        let bar = Rect::from_min_max(
            rect.min + vec2(0.0, 9.0),
            pos2(rect.left() + 3.0, rect.bottom() - 9.0),
        );
        painter.rect_filled(bar, c.radius(2.0), c.accent);
    } else if hovered {
        let fill = c.chrome.lerp_to_gamma(c.text, 0.08);
        painter.rect_filled(rect, c.radius(8.0), fill);
    }
    if response.has_focus() {
        icons::focus_ring(painter, rect.shrink(2.0), c.radius(7.0));
    }
    let text = if selected || hovered { c.text } else { c.muted };
    let center = pos2(rect.left() + 21.0, rect.center().y);
    let ink = if selected { c.section } else { text };
    icons::paint(painter, icon, center, 17.0, ink);
    let at = pos2(rect.left() + 42.0, rect.center().y - 9.0);
    text_line(painter, at, label, 13.5, text, rect.right() - at.x - 6.0);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
