//! The look of the board: textures, light and shadow. Light comes from the top left.

use std::collections::HashMap;

use eframe::egui::TextureId;
use eframe::egui::{
    self, Color32, ColorImage, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};

use crate::board::Material;
use crate::color_wheel::Hsv;
use crate::duck::{EXTENT, Vec3};

/// Texture size in pixels, and how much board it covers at 100% zoom.
const SIDE: usize = 512;
const TILE: f32 = 420.0;
const RESIDUE_TILE: f32 = 1150.0;
/// Width of the frame in board units.
pub const FRAME: f32 = 12.0;
/// Height of the coloured band of a note in board units.
const NOTE_BAND: f32 = 5.0;

/// What lights the board: a lamp at a screen position, or plain daylight from the
/// top left.
#[derive(Clone, Copy)]
pub struct Light {
    pub lamp: Option<Pos2>,
    /// Length of lamp shadows; 1 is normal.
    pub shadows: f32,
    /// Shadows are never cast further than this many points, or far ones look detached.
    pub longest: f32,
}

impl Light {
    /// Where the shadow of a point falls, relative to it. Lamp shadows point away from
    /// the lamp and grow with distance; `height` is how far off the board the point is.
    fn cast(self, p: Pos2, height: f32, daylight: Vec2) -> Vec2 {
        self.lamp.map_or(daylight, |lamp| {
            let away = p - lamp;
            away * (height * self.shadows).min(self.longest / away.length().max(1.0))
        })
    }

    /// Direction towards the light.
    fn from(self, p: Pos2) -> Vec2 {
        let away = self.lamp.map_or(vec2(0.66, 0.75), |lamp| p - lamp);
        -away.normalized()
    }
}

#[derive(Default)]
pub struct Surface {
    /// Brightness of each texture pixel, before the board colour is applied.
    shades: HashMap<Material, Vec<f32>>,
    board: Option<(Material, Color32, TextureHandle)>,
    /// Ghosts of old marker that never quite wiped off.
    residue: Option<TextureHandle>,
    wall: Option<TextureHandle>,
}

impl Surface {
    /// Draws the board surface. `area` is the whole board on screen and `view` the part of
    /// the screen it may cover. `ripple` says how far the surface at a screen
    /// position is currently shifted; pass `None` when it is at rest.
    pub fn paint_board(
        &mut self,
        painter: &Painter,
        (area, view): (Rect, Rect),
        (pan, zoom): (Vec2, f32),
        (color, material): (Color32, Material),
        ripple: Option<&dyn Fn(Pos2) -> Vec2>,
        light: Light,
    ) {
        if self
            .board
            .as_ref()
            .is_none_or(|(m, c, _)| (*m, *c) != (material, color))
        {
            let shades = self
                .shades
                .entry(material)
                .or_insert_with(|| shades(material));
            let tint = |v: u8, shade: f32| (v as f32 * shade).clamp(0.0, 255.0) as u8;
            let pixels = shades
                .iter()
                .map(|s| {
                    Color32::from_rgb(
                        tint(color.r(), *s),
                        tint(color.g(), *s),
                        tint(color.b(), *s),
                    )
                })
                .collect();
            let image = ColorImage::new([SIDE, SIDE], pixels);
            self.board = Some((material, color, load(painter.ctx(), "board", image)));
        }
        let Some((_, _, texture)) = &self.board else {
            return;
        };
        let rect = area.intersect(view);
        if !rect.is_positive() {
            return;
        }

        // Blend between texture sizes while zooming, so the grain always looks about
        // the same size and never turns into an obvious repeating pattern.
        let level = -zoom.log2();
        for (level, alpha) in [
            (level.floor(), 1.0),
            (level.floor() + 1.0, level - level.floor()),
        ] {
            if alpha <= 0.0 {
                continue;
            }
            let tile = TILE * level.exp2() * zoom;
            let origin = ((rect.min.to_vec2() - pan) / tile).floor();
            let vertex = |p: Pos2| {
                let shift = ripple.map_or(Vec2::ZERO, |f| f(p));
                let uv = (p.to_vec2() - pan - shift) / tile - origin;
                // Shade the slope of the wave that faces away from the light.
                let shadow = ((shift.x + shift.y) * 0.02).clamp(0.0, 0.3);
                let light = ((1.0 - shadow) * alpha * 255.0) as u8;
                let tint =
                    Color32::from_rgba_premultiplied(light, light, light, (alpha * 255.0) as u8);
                egui::epaint::Vertex {
                    pos: p,
                    uv: uv.to_pos2(),
                    color: tint,
                }
            };
            let cells = match ripple {
                Some(_) => (rect.size() / 16.0).ceil(),
                None => Vec2::splat(1.0),
            };
            let (columns, rows) = (cells.x.max(1.0) as u32, cells.y.max(1.0) as u32);
            let mut mesh = Mesh::with_texture(texture.id());
            for y in 0..=rows {
                for x in 0..=columns {
                    let t = vec2(x as f32 / columns as f32, y as f32 / rows as f32);
                    mesh.vertices.push(vertex(rect.min + t * rect.size()));
                }
            }
            for y in 0..rows {
                for x in 0..columns {
                    let i = y * (columns + 1) + x;
                    mesh.add_triangle(i, i + 1, i + columns + 1);
                    mesh.add_triangle(i + 1, i + columns + 1, i + columns + 2);
                }
            }
            painter.add(Shape::mesh(mesh));
        }
        if material == Material::Smooth {
            let residue = self.residue.get_or_insert_with(|| {
                load(
                    painter.ctx(),
                    "residue",
                    ColorImage::new([SIDE, SIDE], residue()),
                )
            });
            let uv = uv_rect(rect, pan, RESIDUE_TILE * zoom);
            painter.image(residue.id(), rect, uv, Color32::WHITE);
            if light.lamp.is_none() {
                paint_reflection(
                    &painter.with_clip_rect(rect.intersect(painter.clip_rect())),
                    area,
                );
            }
        }
        if light.lamp.is_some() {
            return; // The lamp does its own shading, over everything on the board.
        }
        // Lit from one corner.
        let glow = Color32::from_white_alpha(18);
        // White shows shade far more than the darker, rougher surfaces do.
        let (dusk, between) = if material == Material::Smooth {
            (30, 6)
        } else {
            (60, 12)
        };
        let (dusk, between) = (
            Color32::from_black_alpha(dusk),
            Color32::from_black_alpha(between),
        );
        quad(painter, corners(area), [glow, between, dusk, between]);
    }
}

/// Off-white paper with a hint of a note's colour, which itself is only a band on top.
pub fn paint_note(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    zoom: f32,
    lifted: bool,
    light: Light,
) {
    paint_shadow(painter, rect, zoom, lifted, light);
    let paper = Color32::from_rgb(248, 247, 244).lerp_to_gamma(color, 0.10);
    painter.rect_filled(rect, 1.5 * zoom, paper);
    let color = color.lerp_to_gamma(Color32::BLACK, 0.12);
    let band = rect.with_max_y(rect.min.y + NOTE_BAND * zoom);
    painter.rect_filled(band, 1.5 * zoom, color);
    let edge = Stroke::new((2.0 * zoom).max(1.0), color);
    painter.rect_stroke(rect, 1.5 * zoom, edge, egui::StrokeKind::Inside);
}

/// A note without paper: a coloured line, and just enough of an edge to find it by.
pub fn paint_clear_note(painter: &Painter, rect: Rect, color: Color32, zoom: f32) {
    let edge = Stroke::new((1.2 * zoom).clamp(0.6, 2.0), color.gamma_multiply(0.8));
    painter.rect_stroke(rect, 1.5 * zoom, edge, egui::StrokeKind::Inside);
    let band = rect.with_max_y(rect.min.y + NOTE_BAND * zoom);
    painter.rect_filled(band, 1.5 * zoom, color);
}

/// The white card around a photo.
pub fn paint_photo_card(painter: &Painter, rect: Rect, zoom: f32, lifted: bool, light: Light) {
    paint_shadow(painter, rect, zoom, lifted, light);
    let radius = 2.5 * zoom;
    painter.rect_filled(rect, radius, Color32::from_rgb(253, 253, 251));
    let edge = Stroke::new(1.0, Color32::from_black_alpha(28));
    painter.rect_stroke(rect, radius, edge, egui::StrokeKind::Inside);
}

/// Texture coordinates that keep a repeating texture fixed to the board.
fn uv_rect(rect: Rect, pan: Vec2, tile: f32) -> Rect {
    let min = (rect.min.to_vec2() - pan) / tile;
    let min = min - min.floor();
    Rect::from_min_size(min.to_pos2(), rect.size() / tile)
}

fn load(ctx: &egui::Context, name: &str, image: ColorImage) -> TextureHandle {
    let options = TextureOptions::LINEAR_REPEAT.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture(name, image, options)
}

/// Lights up the sides of the frame that a drag would move.
pub fn highlight_frame(painter: &Painter, inner: Rect, zoom: f32, sides: Vec2) {
    let outer = inner.expand(FRAME * zoom);
    let glow = Color32::from_rgba_unmultiplied(90, 170, 255, 110);
    if sides.x != 0.0 {
        let (a, b) = if sides.x < 0.0 {
            (outer.min.x, inner.min.x)
        } else {
            (inner.max.x, outer.max.x)
        };
        painter.rect_filled(Rect::from_x_y_ranges(a..=b, outer.y_range()), 0.0, glow);
    }
    if sides.y != 0.0 {
        let (a, b) = if sides.y < 0.0 {
            (outer.min.y, inner.min.y)
        } else {
            (inner.max.y, outer.max.y)
        };
        painter.rect_filled(Rect::from_x_y_ranges(outer.x_range(), a..=b), 0.0, glow);
    }
}

/// Daylight from a window, mirrored softly in the glossy surface.
fn paint_reflection(painter: &Painter, area: Rect) {
    let (w, h) = (area.width(), area.height());
    let lean = h * 0.35;
    for (left, width) in [(0.10, 0.13), (0.25, 0.13), (0.70, 0.05)] {
        let x = area.min.x + w * left + lean;
        let soft = w * 0.012;
        let edges = [
            (0.0, 0),
            (soft, 120),
            (w * width - soft, 120),
            (w * width, 0),
        ];
        for pair in edges.windows(2) {
            let ((x0, a0), (x1, a1)) = (pair[0], pair[1]);
            let points = [
                pos2(x + x0, area.min.y),
                pos2(x + x1, area.min.y),
                pos2(x + x1 - lean, area.max.y),
                pos2(x + x0 - lean, area.max.y),
            ];
            let light = Color32::from_white_alpha;
            quad(
                painter,
                points,
                [light(a0), light(a1), light(a1 / 5), light(a0 / 5)],
            );
        }
    }
}

/// Height of the marker tray and its markers in board units.
pub const TRAY: f32 = 30.0;

/// Whether this kind of board has a tray, and what lies on it: where, and which
/// colour. `None` is the eraser.
pub fn tray_items(area: Rect, material: Material) -> Vec<(Rect, Option<Color32>)> {
    let colors = match material {
        Material::Smooth => MARKERS,
        Material::Chalkboard => CHALKS,
        _ => return vec![],
    };
    let (length, gap) = (78.0, 16.0);
    let total = (length + gap) * (colors.len() as f32 + 1.0);
    let mut x = area.center().x - total / 2.0;
    let floor = area.max.y + FRAME + TRAY * 0.45;
    let mut items = vec![];
    for (i, color) in colors.into_iter().map(Some).chain([None]).enumerate() {
        // Nobody puts them back in a perfectly straight row.
        let nudge = (hash(i as i32, 0, 77) - 0.5) * 10.0;
        let height = if color.is_some() { 13.0 } else { 22.0 };
        let min = pos2(x + nudge, floor - height);
        items.push((Rect::from_min_size(min, vec2(length, height)), color));
        x += length + gap;
    }
    items
}

const MARKERS: [Color32; 4] = [
    Color32::from_rgb(35, 32, 28),
    Color32::from_rgb(40, 100, 210),
    Color32::from_rgb(200, 30, 36),
    Color32::from_rgb(40, 140, 70),
];
const CHALKS: [Color32; 4] = [
    Color32::from_rgb(245, 243, 236),
    Color32::from_rgb(250, 222, 120),
    Color32::from_rgb(244, 160, 176),
    Color32::from_rgb(150, 200, 236),
];

/// The tray under the board. `at` turns board positions into screen positions.
pub fn paint_tray(
    painter: &Painter,
    area: Rect,
    material: Material,
    zoom: f32,
    at: &dyn Fn(Rect) -> Rect,
    light: Light,
) {
    let items = tray_items(area, material);
    let Some(span) = items.iter().map(|(r, _)| *r).reduce(|a, b| a.union(b)) else {
        return;
    };
    let base = frame_color(material);
    let top = area.max.y + FRAME;
    let ledge = Rect::from_min_max(
        pos2(span.min.x - 34.0, top + TRAY * 0.4),
        pos2(span.max.x + 34.0, top + TRAY),
    );
    let back = Rect::from_min_max(pos2(ledge.min.x, top - 4.0), pos2(ledge.max.x, ledge.min.y));
    paint_shadow(painter, at(ledge), zoom * 1.5, false, light);
    let (dark, mid, bright) = (
        base.lerp_to_gamma(Color32::BLACK, 0.4),
        base.lerp_to_gamma(Color32::BLACK, 0.12),
        base.lerp_to_gamma(Color32::WHITE, 0.4),
    );
    quad(painter, corners(at(back)), [dark, dark, mid, mid]);

    for (rect, color) in &items {
        let r = at(*rect);
        let part = |from: f32, to: f32| {
            Rect::from_min_max(
                pos2(r.min.x + r.width() * from, r.min.y),
                pos2(r.min.x + r.width() * to, r.max.y),
            )
        };
        // A cylinder: bright just above the middle, dark underneath.
        let round = |rect: Rect, color: Color32| {
            painter.rect_filled(rect, 3.0 * zoom, color.lerp_to_gamma(Color32::BLACK, 0.35));
            let upper = Rect::from_min_max(
                rect.min,
                pos2(rect.max.x, rect.min.y + rect.height() * 0.72),
            );
            painter.rect_filled(upper, 3.0 * zoom, color);
            let shine = Rect::from_min_max(
                pos2(rect.min.x + 2.0 * zoom, rect.min.y + rect.height() * 0.18),
                pos2(rect.max.x - 2.0 * zoom, rect.min.y + rect.height() * 0.36),
            );
            painter.rect_filled(shine, 2.0 * zoom, Color32::from_white_alpha(90));
        };
        match (color, material) {
            (Some(color), Material::Smooth) => {
                round(part(0.0, 1.0), Color32::from_rgb(238, 238, 236));
                round(part(0.62, 1.0), *color);
                round(part(0.0, 0.05), *color);
            }
            (Some(color), _) => round(part(0.0, 0.8), *color),
            (None, _) => {
                let felt = Color32::from_rgb(70, 72, 78);
                painter.rect_filled(r, 2.0 * zoom, felt);
                let grip = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + r.height() * 0.6));
                round(grip, Color32::from_rgb(58, 104, 168));
            }
        }
    }
    let ledge = at(ledge);
    painter.rect_filled(ledge, 3.0 * zoom, mid);
    let lip = Rect::from_min_max(ledge.min, pos2(ledge.max.x, ledge.min.y + 4.0 * zoom));
    painter.rect_filled(lip, 2.0 * zoom, bright);
    let under = Rect::from_min_max(pos2(ledge.min.x, ledge.max.y - 5.0 * zoom), ledge.max);
    painter.rect_filled(under, 2.0 * zoom, dark);
}

fn frame_color(material: Material) -> Color32 {
    match material {
        Material::Smooth => Color32::from_rgb(158, 163, 169),
        _ => Color32::from_rgb(48, 49, 52),
    }
}

impl Surface {
    /// A plastered wall behind the board, and the shadow the board casts on it.
    pub fn paint_wall(
        &mut self,
        painter: &Painter,
        view: Rect,
        area: Rect,
        (pan, zoom): (Vec2, f32),
        light: Light,
    ) {
        let wall = self.wall.get_or_insert_with(|| {
            let plaster = shades(Material::Felt)
                .into_iter()
                .enumerate()
                .map(|(i, shade)| {
                    let (x, y) = (
                        (i % SIDE) as f32 / SIDE as f32,
                        (i / SIDE) as f32 / SIDE as f32,
                    );
                    let v = shade * (0.94 + 0.12 * noise(x, y, 3, 3));
                    Color32::from_rgb((66.0 * v) as u8, (67.0 * v) as u8, (70.0 * v) as u8)
                });
            load(
                painter.ctx(),
                "wall",
                ColorImage::new([SIDE, SIDE], plaster.collect()),
            )
        });
        painter.image(
            wall.id(),
            view,
            uv_rect(view, pan, TILE * 1.7 * zoom),
            Color32::WHITE,
        );
        let dim = Color32::from_black_alpha;
        quad(
            painter,
            corners(view),
            [dim(20), dim(70), dim(135), dim(70)],
        );
        paint_shadow(
            painter,
            area.expand(FRAME * zoom),
            zoom.max(0.4) * 1.6,
            true,
            light,
        );
    }
}

/// A frame around the board, casting a shadow onto it: aluminium for a smooth
/// whiteboard, wood for the rest.
pub fn paint_frame(painter: &Painter, inner: Rect, zoom: f32, material: Material, light: Light) {
    let frame = FRAME * zoom;
    let rect = inner.expand(frame);
    let base = frame_color(material);
    let shade = |amount: f32| match amount > 0.0 {
        true => base.lerp_to_gamma(Color32::WHITE, amount),
        false => base.lerp_to_gamma(Color32::BLACK, -amount),
    };
    let ring = |outer: Rect, inner: Rect, sides: [[Color32; 2]; 4]| {
        let (o, i) = (corners(outer), corners(inner));
        for (side, [out, inn]) in sides.into_iter().enumerate() {
            let next = (side + 1) % 4;
            quad(
                painter,
                [o[side], o[next], i[next], i[side]],
                [out, out, inn, inn],
            );
        }
    };
    let dark = |a| [Color32::from_black_alpha(a), Color32::TRANSPARENT];
    // The top and left sides block the light, so their shadows are deeper.
    // Under a lamp, only sides standing between it and the board do.
    let depth = |blocks: bool| dark(if blocks { 130 } else { 22 });
    let shadows = match light.lamp {
        None => [dark(120), dark(40), dark(40), dark(120)],
        Some(l) => [
            depth(l.y < inner.min.y),
            depth(l.x > inner.max.x),
            depth(l.y > inner.max.y),
            depth(l.x < inner.min.x),
        ],
    };
    ring(inner, inner.shrink(20.0 * zoom), shadows);
    let ridge = rect.shrink(frame * 0.45);
    let up = |a: f32, b: f32| [shade(a), shade(b)];
    ring(
        rect,
        ridge,
        [
            up(0.05, 0.26),
            up(-0.35, 0.0),
            up(-0.45, -0.05),
            up(0.0, 0.2),
        ],
    );
    ring(
        ridge,
        inner,
        [
            up(0.0, -0.45),
            up(0.2, 0.05),
            up(0.26, 0.08),
            up(-0.05, -0.4),
        ],
    );
}

fn paint_shadow(painter: &Painter, rect: Rect, zoom: f32, lifted: bool, light: Light) {
    let (drop, blur, alpha, height) = if lifted {
        (13.0, 24.0, 95, 0.075)
    } else {
        (3.0, 9.0, 90, 0.028)
    };
    let mut blur = blur * zoom;
    let shadow = match light.lamp {
        None => rect.translate(vec2(drop * 0.7, drop) * zoom),
        // Projected from the lamp, so it spreads out and softens with distance.
        Some(lamp) => {
            let distance = rect.center().distance(lamp).max(1.0);
            let height = (height * light.shadows).min(light.longest / distance);
            blur *= 0.7 + (rect.center().distance(lamp) / zoom / 900.0).min(1.6);
            Rect::from_min_max(
                rect.min + (rect.min - lamp) * height,
                rect.max + (rect.max - lamp) * height,
            )
        }
    };
    let style = egui::Shadow {
        offset: [0, 0],
        blur: blur.clamp(1.0, 100.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    painter.add(style.as_shape(shadow, 2.0 * zoom));
}

/// Lamplight over everything on the board: a pool of colour that fades into the dark.
pub fn paint_lamplight(
    painter: &Painter,
    view: Rect,
    lamp: Pos2,
    zoom: f32,
    light: Color32,
    area: Rect,
) {
    const SPOKES: u32 = 64;
    let hsv = Hsv::from(light);
    let (power, vivid) = (hsv.v, hsv.s);
    let farthest = corners(area)
        .iter()
        .map(|c| c.distance(lamp))
        .fold(0.0, f32::max);
    let board = farthest / zoom;
    let bulb = Hsv { v: 1.0, ..hsv }
        .color()
        .to_array()
        .map(|c| c as f32 / 255.0);
    // Far enough to keep the other end of the board readable.
    let reach = (500.0 + 600.0 * power).max(board * (0.8 + 0.4 * power));
    let steps = 24;
    let color = |t: f32| {
        // A dim lamp leaves even the middle of its pool in half-darkness.
        let gloom = (1.0 - power) * 0.45;
        let dark = gloom + t * t * (3.0 - 2.0 * t) * (0.58 - gloom);
        // Strong colours wash further over the board than white light does.
        let wash = (1.0 - t).powf(3.0 - 1.6 * vivid) * (0.10 + 0.28 * vivid) * power;
        let alpha = wash + dark * (1.0 - wash);
        let channel = |c: f32| {
            let night = 0.02 + 0.09 * c * vivid * power;
            ((c * wash + night * dark * (1.0 - wash)) * 255.0) as u8
        };
        let [r, g, b, _] = bulb;
        Color32::from_rgba_premultiplied(channel(r), channel(g), channel(b), (alpha * 255.0) as u8)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(lamp, color(0.0));
    // The last ring reaches past the corners of the view, however far away they are.
    let far = corners(view)
        .iter()
        .map(|c| c.distance(lamp))
        .fold(0.0, f32::max)
        * 1.1;
    for step in 1..=steps + 1 {
        let t = (step as f32 / steps as f32).min(1.0);
        let radius = if step > steps {
            far.max(reach * zoom * 1.01)
        } else {
            reach * zoom * t
        };
        for spoke in 0..SPOKES {
            let angle = spoke as f32 / SPOKES as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(lamp + Vec2::angled(angle) * radius, color(t));
        }
    }
    for spoke in 0..SPOKES {
        let next = (spoke + 1) % SPOKES;
        mesh.add_triangle(0, 1 + spoke, 1 + next);
        for ring in 0..steps {
            let (a, b) = (1 + ring as u32 * SPOKES, 1 + (ring as u32 + 1) * SPOKES);
            mesh.add_triangle(a + spoke, a + next, b + spoke);
            mesh.add_triangle(a + next, b + spoke, b + next);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Half the width of the rubber duck, in board units.
pub const DUCK: f32 = 100.0;

/// The spot closest to `p` for the duck to stand on: on top of the frame, or inside on
/// its lower edge.
pub fn perch(area: Rect, p: Pos2) -> Pos2 {
    let x = p.x.clamp(
        area.min.x + DUCK,
        (area.max.x - DUCK).max(area.min.x + DUCK),
    );
    let above = area.min.y - FRAME * 0.8 - 0.8 * DUCK;
    let inside = area.max.y + FRAME * 0.3 - 0.8 * DUCK;
    let closest = if (p.y - above).abs() < (p.y - inside).abs() {
        above
    } else {
        inside
    };
    pos2(x, closest)
}

/// Which way the light comes from, for the 3D duck.
pub fn light_on_duck(center: Pos2, light: Light) -> Vec3 {
    let towards = light
        .lamp
        .map_or(vec2(-0.6, -0.8), |lamp| (lamp - center).normalized());
    // Rounded, so that it isn't drawn again for every tiny change.
    let round = |v: f32| (v * 20.0).round() / 20.0;
    Vec3(round(towards.x * 0.85), round(-towards.y * 0.85), 0.75)
}

/// The square that a picture made by `duck::render` fills. `breath` makes it a little
/// taller, from its feet up.
fn duck_rect(center: Pos2, zoom: f32, breath: f32) -> Rect {
    let mut rect = Rect::from_center_size(center, Vec2::splat(2.0 * EXTENT * DUCK * zoom));
    rect.min.y -= breath * rect.height();
    rect
}

const WHOLE_PICTURE: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2::new(1.0, 1.0),
};

/// The duck's own outline in black, blurred by spreading copies of it around.
pub fn paint_duck_shadow(
    painter: &Painter,
    center: Pos2,
    zoom: f32,
    light: Light,
    breath: f32,
    duck: TextureId,
) {
    const COPIES: usize = 48;
    let rect = duck_rect(center, zoom, breath);
    let shadow = light.cast(center, 0.08, vec2(11.0, 13.0) * zoom);
    for i in 0..COPIES {
        let out = ((i as f32 + 0.5) / COPIES as f32).sqrt();
        let spread = Vec2::angled(i as f32 * 2.4) * out * 15.0 * zoom;
        let faint = Color32::from_black_alpha(6);
        painter.image(duck, rect.translate(shadow + spread), WHOLE_PICTURE, faint);
    }
}

/// `lamp` is where the lamp hangs and its colour. It tints the duck itself, because
/// `paint_lamplight` on top would turn it muddy.
pub fn paint_duck(
    painter: &Painter,
    center: Pos2,
    zoom: f32,
    lamp: Option<(Pos2, Color32)>,
    breath: f32,
    duck: TextureId,
) {
    let tint = lamp.map_or(Color32::WHITE, |(lamp, color)| {
        let hsv = Hsv::from(color);
        let away = (center.distance(lamp) / (1500.0 * zoom)).min(1.0);
        let level = (0.75 + 0.25 * hsv.v) * (1.0 - 0.3 * away);
        let tinted = Hsv {
            s: hsv.s * 0.45,
            v: level,
            ..hsv
        };
        tinted.color()
    });
    painter.image(duck, duck_rect(center, zoom, breath), WHOLE_PICTURE, tint);
}

/// How far the lampshade reaches around the bulb, in board units.
pub const LAMP: f32 = 48.0;
/// From the bulb to the back of the lampshade, in board units.
const SHADE: f32 = 88.0;

/// The side of the frame the lamp is clamped to.
fn lamp_side(area: Rect, lamp: Pos2) -> Vec2 {
    let sides = [
        (lamp.y - area.min.y, vec2(0.0, -1.0)),
        (area.max.x - lamp.x, vec2(1.0, 0.0)),
        (area.max.y - lamp.y, vec2(0.0, 1.0)),
        (lamp.x - area.min.x, vec2(-1.0, 0.0)),
    ];
    let nearest = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map_or(vec2(0.0, -1.0), |(_, side)| side)
}

/// Where the back of the shade is. The lamp points away from its clamp, and towards the
/// middle of the board. Works for board and screen positions alike.
pub fn lamp_back(area: Rect, lamp: Pos2, zoom: f32) -> Pos2 {
    let to_middle = (area.center() - lamp) / area.size().max_elem().max(1.0);
    let aim = (to_middle - lamp_side(area, lamp) * 0.4).normalized();
    lamp - aim * SHADE * zoom
}

/// A desk lamp clamped to the frame. `lamp` is where the bulb is.
pub fn paint_lamp(painter: &Painter, lamp: Pos2, inner: Rect, zoom: f32, light: Color32) {
    let hsv = Hsv::from(light);
    let bulb = Hsv { v: 1.0, ..hsv }.color();
    let power = 0.35 + 0.65 * hsv.v;
    let back = lamp_back(inner, lamp, zoom);
    let aim = (lamp - back).normalized();
    paint_lamp_arm(painter, back, lamp_side(inner, lamp), inner, zoom);

    // The shade: a bell, shaded as something round and glossy.
    let across = aim.rot90();
    let half_width = |t: f32| 16.0 + 34.0 * (1.0 - t.powf(2.2)).max(0.0).sqrt();
    let enamel = |u: f32, t: f32| {
        let normal = across * u;
        let bright = 0.62 + 0.30 * normal.dot(vec2(-0.6, -0.8)) + 0.16 * (1.0 - u * u).sqrt();
        let gloss = (1.0 - ((u - across.dot(vec2(-0.6, -0.8)) * 0.5) / 0.16).abs()).max(0.0);
        let level = (bright + 0.22 * gloss * gloss) * (1.0 - 0.18 * t);
        let base = Color32::from_rgb(232, 226, 212);
        let [r, g, b, _] = base.to_array().map(|c| (c as f32 * level).min(255.0) as u8);
        Color32::from_rgb(r, g, b)
    };
    const ROWS: u32 = 18;
    const COLUMNS: u32 = 24;
    let shape = |grow: f32, shift: Vec2, color: &dyn Fn(f32, f32) -> Color32| {
        let mut mesh = Mesh::default();
        for row in 0..=ROWS {
            let t = row as f32 / ROWS as f32;
            for column in 0..=COLUMNS {
                let u = column as f32 / COLUMNS as f32 * 2.0 - 1.0;
                let side = across * u * (half_width(t) + grow);
                let p = lamp + (side - aim * t * (SHADE - 16.0)) * zoom + shift;
                mesh.colored_vertex(p, color(u, t));
                if row > 0 && column > 0 {
                    let i = row * (COLUMNS + 1) + column;
                    let above = i - COLUMNS - 1;
                    mesh.add_triangle(above - 1, above, i);
                    mesh.add_triangle(above - 1, i, i - 1);
                }
            }
        }
        painter.add(Shape::mesh(mesh));
    };
    for i in 0..5 {
        let shift = vec2(5.0, 8.0) * zoom;
        shape(i as f32 * 2.0, shift, &|_, _| Color32::from_black_alpha(16));
    }
    let edge = Color32::from_rgb(104, 98, 88);
    shape(1.2, Vec2::ZERO, &|_, _| edge);

    // The cap at the back, which the arm holds on to.
    let cap = |half: f32, from: f32, to: f32, color: Color32| {
        let (from, to) = (lamp - aim * from * zoom, lamp - aim * to * zoom);
        painter.line_segment([from, to], Stroke::new(2.0 * half * zoom, color));
    };
    cap(16.5, 68.0, 84.0, edge);
    for i in 0..12 {
        let u = i as f32 / 5.5 - 1.0;
        let offset = across * u * 14.2 * zoom;
        let (from, to) = (lamp - aim * 68.0 * zoom, lamp - aim * 83.0 * zoom);
        let stroke = Stroke::new(3.0 * zoom, enamel(u, 0.5));
        painter.line_segment([from + offset, to + offset], stroke);
    }
    shape(0.0, Vec2::ZERO, &enamel);
    // Smooths the outline.
    for u in [-1.0, 1.0] {
        let outline = (0..=ROWS * 2).map(|i| {
            let t = i as f32 / (ROWS * 2) as f32;
            lamp + (across * u * half_width(t) - aim * t * (SHADE - 16.0)) * zoom
        });
        let stroke = Stroke::new((1.6 * zoom).max(1.0), edge);
        painter.add(Shape::line(outline.collect(), stroke));
    }

    // Looking into the shade, lit up by the bulb.
    let opening = |size: f32, middle: Color32, rim: Color32| {
        const SPOKES: u32 = 48;
        let mut mesh = Mesh::default();
        mesh.colored_vertex(lamp, middle);
        for i in 0..SPOKES {
            let around = Vec2::angled(i as f32 / SPOKES as f32 * std::f32::consts::TAU);
            let offset = across * around.x + aim * around.y * 0.42;
            mesh.colored_vertex(lamp + offset * size * zoom, rim);
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SPOKES);
        }
        painter.add(Shape::mesh(mesh));
    };
    let pale = Hsv {
        s: hsv.s * 0.35,
        v: 1.0,
        ..hsv
    }
    .color();
    let dim =
        |color: Color32, level: f32| Color32::from_rgb(40, 36, 32).lerp_to_gamma(color, level);
    opening(51.5, edge, edge);
    opening(50.0, Color32::WHITE, Color32::from_rgb(246, 242, 232));
    opening(46.5, dim(pale, power), dim(bulb, power * 0.72));

    // The bulb and its glow.
    for i in 0..14 {
        let t = i as f32 / 13.0;
        let glow = bulb.gamma_multiply(0.055 * power);
        painter.circle_filled(lamp, (74.0 - 56.0 * t) * zoom, glow);
    }
    let glass = lamp + aim * 3.0 * zoom;
    painter.circle_filled(glass, 15.0 * zoom, dim(bulb, 0.3 + 0.7 * power));
    for i in 0..8 {
        let t = i as f32 / 7.0;
        let core = pale.lerp_to_gamma(Color32::WHITE, t);
        painter.circle_filled(glass, (14.0 - 7.0 * t) * zoom, dim(core, 0.3 + 0.7 * power));
    }
}

/// Radius of the lamp's head when it is seen from above, in board units.
pub const LAMP_ABOVE: f32 = 34.0;

/// The lamp as you see it looking straight down on its round shade.
pub fn paint_lamp_above(painter: &Painter, lamp: Pos2, inner: Rect, zoom: f32, light: Color32) {
    let bulb = Hsv {
        v: 1.0,
        ..Hsv::from(light)
    };
    let power = Hsv::from(light).v;
    let r = LAMP_ABOVE * zoom;
    // Clamped to whichever side of the frame is closest.
    let sides = [
        (lamp.y - inner.min.y, vec2(0.0, -1.0)),
        (inner.max.x - lamp.x, vec2(1.0, 0.0)),
        (inner.max.y - lamp.y, vec2(0.0, 1.0)),
        (lamp.x - inner.min.x, vec2(-1.0, 0.0)),
    ];
    let nearest = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    let out = nearest.map_or(vec2(0.0, -1.0), |(_, side)| side);
    let along = |v: f32, min: f32, max: f32| {
        let shifted = if v + 130.0 * zoom < max - r {
            v + 130.0 * zoom
        } else {
            v - 130.0 * zoom
        };
        shifted.clamp(min + r, (max - r).max(min + r))
    };
    let edge = inner.center() + out * (inner.size() / 2.0 + Vec2::splat(FRAME * zoom * 0.5));
    let foot = if out.x == 0.0 {
        pos2(along(lamp.x, inner.min.x, inner.max.x), edge.y)
    } else {
        pos2(edge.x, along(lamp.y, inner.min.y, inner.max.y))
    };
    let reach = lamp - foot;
    let elbow =
        foot + reach * 0.5 + reach.normalized().rot90() * (30.0 * zoom + reach.length() * 0.18);
    let (dark, metal, shine) = (
        Color32::from_rgb(24, 30, 34),
        Color32::from_rgb(46, 66, 72),
        Color32::from_rgb(128, 156, 160),
    );
    let arm = [foot, elbow, lamp];
    let below = vec2(5.0, 9.0) * zoom;
    for pair in arm.windows(2) {
        let faint = Stroke::new(8.0 * zoom, Color32::from_black_alpha(50));
        painter.line_segment([pair[0] + below, pair[1] + below], faint);
    }
    for pair in arm.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(7.0 * zoom, dark));
        painter.line_segment([pair[0], pair[1]], Stroke::new(4.5 * zoom, metal));
        let edge = Vec2::splat(-1.0) * zoom;
        painter.line_segment(
            [pair[0] + edge, pair[1] + edge],
            Stroke::new(1.2 * zoom, shine),
        );
    }
    let base = Rect::from_center_size(foot, vec2(34.0, 26.0) * zoom);
    painter.rect_filled(base, 4.0 * zoom, dark);
    painter.rect_filled(base.shrink(2.5 * zoom), 3.0 * zoom, metal);
    painter.circle_filled(elbow, 7.5 * zoom, dark);
    painter.circle_filled(elbow, 4.5 * zoom, shine);

    // Light spilling out around the shade.
    for i in 0..12 {
        let t = i as f32 / 11.0;
        let glow = bulb.color().gamma_multiply(0.07 * (0.3 + 0.7 * power));
        painter.circle_filled(lamp, r * (2.1 - 1.0 * t), glow);
    }
    painter.circle_filled(
        lamp,
        r * 1.07,
        Hsv {
            s: bulb.s * 0.6,
            ..bulb
        }
        .color(),
    );
    for i in 0..14 {
        let t = i as f32 / 13.0;
        let offset = vec2(-0.26, -0.3) * r * t;
        painter.circle_filled(
            lamp + offset,
            r * (1.0 - 0.86 * t),
            dark.lerp_to_gamma(shine, t * t),
        );
    }
    painter.circle_stroke(lamp, r * 0.99, Stroke::new(1.5 * zoom, dark));
}

/// The jointed arm from a clamp on the frame to the back of the lampshade.
fn paint_lamp_arm(painter: &Painter, back: Pos2, side: Vec2, inner: Rect, zoom: f32) {
    let margin = 34.0 * zoom;
    let inside = inner.contains(back);
    let along = |v: f32, min: f32, max: f32| {
        let step = if inside { 185.0 } else { 130.0 } * zoom;
        let shifted = if v + step < max - margin {
            v + step
        } else {
            v - step
        };
        shifted.clamp(min + margin, (max - margin).max(min + margin))
    };
    let edge = inner.center() + side * (inner.size() / 2.0 + Vec2::splat(FRAME * zoom * 0.5));
    let foot = if side.x == 0.0 {
        pos2(along(back.x, inner.min.x, inner.max.x), edge.y)
    } else {
        pos2(edge.x, along(back.y, inner.min.y, inner.max.y))
    };
    // Outside the board it bends away from it, to cover less of it. Inside it bends
    // inwards, or it would stick out past the top of the window.
    let reach = back - foot;
    let bend = reach.normalized().rot90();
    let bend = if (bend.dot(side) < 0.0) != inside {
        -bend
    } else {
        bend
    };
    let elbow = foot + reach * 0.5 + bend * (34.0 * zoom + reach.length() * 0.2);

    let (dark, metal, shine) = (
        Color32::from_rgb(52, 56, 60),
        Color32::from_rgb(138, 144, 150),
        Color32::from_rgb(226, 230, 234),
    );
    let below = vec2(6.0, 10.0) * zoom;
    for (a, b) in [(foot, elbow), (elbow, back)] {
        let faint = Stroke::new(13.0 * zoom, Color32::from_black_alpha(38));
        painter.line_segment([a + below, b + below], faint);
    }
    for (a, b) in [(foot, elbow), (elbow, back)] {
        let direction = (b - a).normalized();
        let apart = direction.rot90() * 5.0 * zoom;
        // A spring between the two rods.
        let length = (b - a).length();
        let turns = (length * 0.5 / (4.5 * zoom)).clamp(4.0, 60.0) as usize;
        let coil: Vec<Pos2> = (0..=turns * 2)
            .map(|i| {
                let t = 0.12 + 0.5 * i as f32 / (turns * 2) as f32;
                a + (b - a) * t + apart * if i % 2 == 0 { 0.62 } else { -0.62 }
            })
            .collect();
        painter.add(Shape::line(coil, Stroke::new(1.5 * zoom, shine)));
        for rod in [apart, -apart] {
            let ends = [a + rod, b + rod];
            painter.line_segment(ends, Stroke::new(4.6 * zoom, dark));
            painter.line_segment(ends, Stroke::new(3.2 * zoom, metal));
            let lit = Vec2::splat(-0.6) * zoom;
            painter.line_segment(ends.map(|p| p + lit), Stroke::new(1.0 * zoom, shine));
        }
    }
    let knob = |center: Pos2, radius: f32| {
        painter.circle_filled(center, (radius + 1.2) * zoom, dark);
        for i in 0..6 {
            let t = i as f32 / 5.0;
            let at = center + Vec2::splat(-0.3 * radius * t) * zoom;
            let color = metal.lerp_to_gamma(shine, t);
            painter.circle_filled(at, radius * (1.0 - 0.75 * t) * zoom, color);
        }
        painter.circle_filled(center, 2.2 * zoom, dark);
    };
    let clamp = Rect::from_center_size(foot, vec2(38.0, 30.0) * zoom);
    let shadow = clamp.translate(vec2(3.0, 5.0) * zoom);
    painter.rect_filled(shadow, 5.0 * zoom, Color32::from_black_alpha(70));
    painter.rect_filled(clamp, 5.0 * zoom, dark);
    painter.rect_filled(clamp.shrink(1.5 * zoom), 4.0 * zoom, metal);
    let top = clamp.shrink(3.5 * zoom);
    let top = top.with_max_y(top.min.y + 5.0 * zoom);
    painter.rect_filled(top, 2.0 * zoom, metal.lerp_to_gamma(shine, 0.6));
    knob(foot, 9.0);
    knob(elbow, 9.0);
    knob(back, 7.5);
}

/// A round plastic pin head.
pub fn paint_pin(painter: &Painter, center: Pos2, r: f32, light: Light) {
    let shadow = light.cast(center, 0.035, vec2(0.45, 0.7) * r);
    if light.lamp.is_some() {
        // The stalk stretches the shadow out from under the head.
        let stalk = Stroke::new(r * 0.7, Color32::from_black_alpha(70));
        painter.line_segment([center, center + shadow], stalk);
    }
    let towards = light.from(center);
    for (size, alpha) in [(1.25, 35), (1.0, 60), (0.75, 60)] {
        painter.circle_filled(center + shadow, r * size, Color32::from_black_alpha(alpha));
    }
    // Discs shrinking towards the light make it look like a ball.
    let (dark, bright) = (
        Color32::from_rgb(38, 40, 44),
        Color32::from_rgb(128, 132, 138),
    );
    for i in 0..8 {
        let t = i as f32 / 7.0;
        let offset = towards * 0.48 * r * t;
        painter.circle_filled(
            center + offset,
            r * (1.0 - 0.8 * t),
            dark.lerp_to_gamma(bright, t),
        );
    }
    painter.circle_filled(
        center + towards * 0.56 * r,
        r * 0.13,
        Color32::from_white_alpha(120),
    );
}

/// Twisted thread with a shadow under it.
pub fn paint_thread(
    painter: &Painter,
    points: Vec<Pos2>,
    color: Color32,
    width: f32,
    light: Light,
) {
    let shifted = |by: Vec2| points.iter().map(|p| *p + by).collect::<Vec<_>>();
    let shadow: Vec<Pos2> = points
        .iter()
        .map(|p| *p + light.cast(*p, 0.03, vec2(1.4, 2.2) * width))
        .collect();
    let soft = Stroke::new(width * 1.8, Color32::from_black_alpha(30));
    painter.line(shadow.clone(), soft);
    painter.line(shadow, Stroke::new(width, Color32::from_black_alpha(65)));
    painter.line(
        points.clone(),
        Stroke::new(width, color.lerp_to_gamma(Color32::BLACK, 0.3)),
    );
    painter.line(
        shifted(vec2(-0.12, -0.18) * width),
        Stroke::new(width * 0.55, color.lerp_to_gamma(Color32::WHITE, 0.12)),
    );
    if width < 2.0 {
        return;
    }
    let twist = Stroke::new(width * 0.22, color.lerp_to_gamma(Color32::BLACK, 0.55));
    let mut until_next = 0.0;
    for w in points.windows(2) {
        let (gap, length) = (w[1] - w[0], w[0].distance(w[1]));
        if length <= f32::EPSILON {
            continue;
        }
        let along = gap / length;
        while until_next < length {
            let p = w[0] + along * until_next;
            let half = (along * 0.7 + along.rot90()) * width * 0.42;
            painter.line_segment([p - half, p + half], twist);
            until_next += width * 1.6;
        }
        until_next -= length;
    }
}

fn corners(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn quad(painter: &Painter, points: [Pos2; 4], colors: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (p, c) in points.into_iter().zip(colors) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Brightness of every texture pixel, around 1.0. The edges match up when tiled.
fn shades(material: Material) -> Vec<f32> {
    let each = |f: &dyn Fn(f32, f32) -> f32| -> Vec<f32> {
        (0..SIDE * SIDE)
            .map(|i| {
                f(
                    (i % SIDE) as f32 / SIDE as f32,
                    (i / SIDE) as f32 / SIDE as f32,
                )
            })
            .collect()
    };
    match material {
        Material::Cork => {
            let height = each(&|x, y| {
                let (edge, grain) = granule(x, y, 64);
                let (small_edge, small) = granule(x, y, 150);
                let fleck = if grain > 0.94 { -0.22 } else { 0.0 };
                let body = (grain - 0.5) * 0.15 + (small - 0.5) * 0.11 + fleck;
                body + edge.min(0.25) * 0.24
                    + small_edge.min(0.2) * 0.2
                    + (noise(x, y, 5, 3) - 0.5) * 0.12
            });
            emboss(&height, 0.92, 0.75)
        }
        Material::Felt => {
            let height = each(&|x, y| {
                let fibres = noise(x, y, 160, 1) + noise(x + 0.3 * y.sin(), y, 90, 2);
                fibres * 0.08 + (noise(x, y, 4, 2) - 0.5) * 0.06
            });
            emboss(&height, 0.92, 0.8)
        }
        Material::Chalkboard => each(&|x, y| {
            let smudge = (noise(x, y, 3, 4) - 0.45).max(0.0) * 0.9;
            1.0 + smudge + (noise(x, y, 200, 1) - 0.5) * 0.12
        }),
        Material::Smooth => each(&|x, y| {
            // Long, slightly bent streaks left by wiping.
            let bent = y + 0.012 * (x * std::f32::consts::TAU).sin();
            let streaks = noise_xy(x, bent.rem_euclid(1.0), (2, 48), 2) - 0.5;
            0.995 + streaks * 0.012 + (noise(x, y, 3, 2) - 0.5) * 0.025
        }),
    }
}

/// Half-erased marker: thin scribbles and broad smears, all very faint.
fn residue() -> Vec<Color32> {
    let mut pixels = vec![(0.0f32, Color32::BLACK); SIDE * SIDE];
    for stroke in 0..26 {
        let random = |i| hash(stroke, i, 9);
        let smear = stroke % 3 == 0;
        let color = MARKERS[(random(0) * 3.99) as usize];
        let (radius, strength) = match smear {
            true => (12.0 + 14.0 * random(1), 0.035 + 0.03 * random(2)),
            false => (1.3 + 1.2 * random(1), 0.07 + 0.09 * random(2)),
        };
        let mut p = pos2(random(3), random(4)) * SIDE as f32;
        let mut angle = random(5) * std::f32::consts::TAU;
        let turn = (random(6) - 0.5) * if smear { 0.02 } else { 0.09 };
        let length = 50 + (random(7) * 130.0) as usize;
        for step in 0..length {
            p += Vec2::angled(angle);
            angle += turn;
            // Fades in and out along the stroke, as if wiped in places.
            let along = (step as f32 / length as f32 * std::f32::consts::PI).sin();
            let worn = noise(step as f32 / length as f32, random(8), 7, 2);
            let reach = (radius * 1.5).ceil() as i32;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let distance = vec2(dx as f32, dy as f32).length() / radius;
                    let alpha = strength * along * worn * (-distance * distance * 1.6).exp();
                    let x = (p.x as i32 + dx).rem_euclid(SIDE as i32) as usize;
                    let y = (p.y as i32 + dy).rem_euclid(SIDE as i32) as usize;
                    let pixel = &mut pixels[y * SIDE + x];
                    if alpha > pixel.0 {
                        *pixel = (alpha, color);
                    }
                }
            }
        }
    }
    let faint = |(a, c): (f32, Color32)| {
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
    };
    pixels.into_iter().map(faint).collect()
}

/// Lights a height map from the top left.
fn emboss(height: &[f32], base: f32, strength: f32) -> Vec<f32> {
    let at = |x: usize, y: usize| height[(y % SIDE) * SIDE + x % SIDE];
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let slope = at(x + 1, y + 1) - at(x + SIDE - 1, y + SIDE - 1);
            base + at(x, y) + (slope * strength).clamp(-0.2, 0.2)
        })
        .collect()
}

fn hash(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (seed as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise from 0 to 1 with `cells` bumps across the texture.
fn noise(x: f32, y: f32, cells: i32, octaves: i32) -> f32 {
    noise_xy(x, y, (cells, cells), octaves)
}

fn noise_xy(x: f32, y: f32, cells: (i32, i32), octaves: i32) -> f32 {
    let (mut sum, mut weight, mut total) = (0.0, 1.0, 0.0);
    for octave in 0..octaves {
        let (nx, ny) = (cells.0 << octave, cells.1 << octave);
        let (px, py) = (x * nx as f32, y * ny as f32);
        let (ix, iy) = (px.floor(), py.floor());
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (ease(px - ix), ease(py - iy));
        let corner = |dx: i32, dy: i32| {
            hash(
                (ix as i32 + dx).rem_euclid(nx),
                (iy as i32 + dy).rem_euclid(ny),
                octave + nx,
            )
        };
        let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * tx;
        let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * tx;
        sum += (top + (bottom - top) * ty) * weight;
        total += weight;
        weight *= 0.5;
    }
    sum / total
}

/// Irregular granules: distance from the nearest border, and a random value per granule.
fn granule(x: f32, y: f32, cells: i32) -> (f32, f32) {
    let (px, py) = (x * cells as f32, y * cells as f32);
    let (ix, iy) = (px.floor() as i32, py.floor() as i32);
    let (mut nearest, mut second, mut value) = (f32::MAX, f32::MAX, 0.0);
    for cy in iy - 1..=iy + 1 {
        for cx in ix - 1..=ix + 1 {
            let (wx, wy) = (cx.rem_euclid(cells), cy.rem_euclid(cells));
            let point = pos2(cx as f32 + hash(wx, wy, 1), cy as f32 + hash(wx, wy, 2));
            let distance = point.distance(pos2(px, py));
            if distance < nearest {
                second = nearest;
                nearest = distance;
                value = hash(wx, wy, 3);
            } else {
                second = second.min(distance);
            }
        }
    }
    (second - nearest, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_keep_the_board_close_to_its_colour() {
        for material in Material::ALL {
            let shades = shades(material);
            let mean = shades.iter().sum::<f32>() / shades.len() as f32;
            assert!((mean - 1.0).abs() < 0.12, "{material:?} averages {mean}");
        }
    }
}
