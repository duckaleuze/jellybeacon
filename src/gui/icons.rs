//! Icons drawn as shapes, so they stay sharp at any scale.

use super::theme;
use egui::{
    self, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Server,
    Film,
    Picture,
    Bubble,
    Settings,
    Plus,
    Minus,
    Cross,
}

/// Draws on a grid of 20x20.
struct Pen<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn points(&self, points: &[(f32, f32)]) -> Vec<Pos2> {
        points.iter().map(|p| self.at(*p)).collect()
    }

    /// With round ends.
    fn path(&self, points: Vec<Pos2>) {
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.painter
                .circle_filled(*end, self.stroke.width / 2.0, self.stroke.color);
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn line(&self, points: &[(f32, f32)]) {
        self.path(self.points(points));
    }

    fn outline(&self, points: &[(f32, f32)]) {
        self.painter
            .add(Shape::closed_line(self.points(points), self.stroke));
    }

    fn circle(&self, center: (f32, f32), radius: f32) {
        self.painter
            .circle_stroke(self.at(center), radius * self.scale, self.stroke);
    }

    fn dot(&self, center: (f32, f32), radius: f32) {
        self.painter
            .circle_filled(self.at(center), radius * self.scale, self.stroke.color);
    }

    fn rect(&self, min: (f32, f32), max: (f32, f32)) {
        let rect = Rect::from_min_max(self.at(min), self.at(max));
        self.painter
            .rect_stroke(rect, 2.0 * self.scale, self.stroke, StrokeKind::Middle);
    }
}

pub fn paint(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let pen = Pen {
        painter,
        origin: center - vec2(size, size) / 2.0,
        scale: size / 20.0,
        stroke: Stroke::new(1.6 * size / 20.0, color),
    };
    match icon {
        Icon::Server => {
            for y in [3.0, 11.0] {
                pen.rect((2.5, y), (17.5, y + 6.0));
                pen.dot((6.0, y + 3.0), 1.1);
                pen.line(&[(10.0, y + 3.0), (14.0, y + 3.0)]);
            }
        }
        Icon::Film => {
            pen.rect((2.5, 4.0), (17.5, 16.0));
            for (x, edge) in [(6.0, 2.5), (14.0, 17.5)] {
                pen.line(&[(x, 4.0), (x, 16.0)]);
                pen.line(&[(x, 8.0), (edge, 8.0)]);
                pen.line(&[(x, 12.0), (edge, 12.0)]);
            }
        }
        Icon::Picture => {
            pen.rect((2.5, 3.5), (17.5, 16.5));
            pen.circle((7.0, 7.6), 1.5);
            pen.line(&[
                (3.2, 14.6),
                (7.5, 11.2),
                (10.3, 13.4),
                (13.6, 9.6),
                (17.0, 13.0),
            ]);
        }
        Icon::Bubble => {
            pen.outline(&[
                (4.0, 3.5),
                (16.0, 3.5),
                (17.5, 5.0),
                (17.5, 12.5),
                (16.0, 14.0),
                (10.0, 14.0),
                (6.0, 17.5),
                (6.0, 14.0),
                (4.0, 14.0),
                (2.5, 12.5),
                (2.5, 5.0),
            ]);
            for x in [6.5, 10.0, 13.5] {
                pen.dot((x, 8.8), 1.1);
            }
        }
        Icon::Settings => {
            for (y, knob) in [(5.0, 11.0), (10.0, 7.0), (15.0, 13.0)] {
                pen.line(&[(3.0, y), (knob - 2.7, y)]);
                pen.line(&[(knob + 2.7, y), (17.0, y)]);
                pen.circle((knob, y), 2.0);
            }
        }
        Icon::Plus => {
            pen.line(&[(10.0, 4.0), (10.0, 16.0)]);
            pen.line(&[(4.0, 10.0), (16.0, 10.0)]);
        }
        Icon::Minus => pen.line(&[(4.0, 10.0), (16.0, 10.0)]),
        Icon::Cross => {
            pen.line(&[(5.0, 5.0), (15.0, 15.0)]);
            pen.line(&[(15.0, 5.0), (5.0, 15.0)]);
        }
    }
}

/// The focus ring for widgets that are drawn by hand.
pub fn focus_ring(painter: &Painter, rect: Rect, radius: CornerRadius) {
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(2.0, theme::get().accent),
        StrokeKind::Outside,
    );
}

/// Jellybeacon's own icon.
pub fn logo(ui: &egui::Ui, rect: Rect) {
    let pixels = (rect.width() * ui.pixels_per_point()).round().max(1.0) as usize;
    let id = egui::Id::unique(("logo", pixels));
    let stored = ui.data(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = stored.unwrap_or_else(|| {
        let image = shrink(&theme::icon(), pixels);
        let texture = ui
            .ctx()
            .load_texture("logo", image, egui::TextureOptions::LINEAR);
        ui.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(texture.id(), rect, all, Color32::WHITE);
}

/// Averages the pixels that end up in the same place. Graphics cards skip most of them.
fn shrink(file: &egui::IconData, size: usize) -> egui::ColorImage {
    let side = file.width as usize;
    let size = size.min(side);
    let range = |i: usize| i * side / size..((i + 1) * side).div_ceil(size);
    let mut pixels = Vec::with_capacity(size * size);
    for (y, x) in (0..size).flat_map(|y| (0..size).map(move |x| (y, x))) {
        let mut sum = [0_u32; 4];
        for (row, column) in range(y).flat_map(|row| range(x).map(move |column| (row, column))) {
            let at = (row * side + column) * 4;
            let alpha = u32::from(file.rgba[at + 3]);
            for (sum, part) in sum.iter_mut().zip(&file.rgba[at..at + 3]) {
                *sum += u32::from(*part) * alpha / 255;
            }
            sum[3] += alpha;
        }
        let count = (range(y).len() * range(x).len()) as u32;
        let [r, g, b, a] = sum.map(|sum| (sum / count) as u8);
        pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
    }
    egui::ColorImage::new([size, size], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_shrinks() {
        for size in [24, 36, 152, 500] {
            let logo = shrink(&theme::icon(), size);
            assert_eq!(logo.pixels().len(), size.min(256).pow(2));
            let middle = logo.height() / 2 * logo.width() + logo.width() / 2;
            assert!(logo.pixels()[0].a() < 5 && logo.pixels()[middle].a() > 250);
        }
    }
}
