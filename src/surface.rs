//! The look of the board: textures, light and shadow. Light comes from the top left.

use std::collections::HashMap;

use eframe::egui::{
    self, Color32, ColorImage, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};

use crate::board::Material;

/// Texture size in pixels, and how much board it covers at 100% zoom.
const SIDE: usize = 512;
const TILE: f32 = 420.0;
const RESIDUE_TILE: f32 = 1150.0;
/// Width of the wooden frame in board units.
pub const FRAME: f32 = 22.0;
/// Height of the glued strip of a sticky note in board units.
const NOTE_STRIP: f32 = 24.0;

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
            paint_reflection(
                &painter.with_clip_rect(rect.intersect(painter.clip_rect())),
                area,
            );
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

/// A sticky note: glued along the top, with the bottom corners curling off the board.
pub fn paint_note(painter: &Painter, rect: Rect, color: Color32, zoom: f32, lifted: bool) {
    paint_shadow(
        painter,
        rect.with_max_y(rect.max.y - 6.0 * zoom),
        zoom,
        lifted,
    );
    // The shadow deepens under the curl, mostly at the right.
    let size = |v: f32| (v * zoom).clamp(1.0, 100.0);
    let under = Rect::from_min_max(
        pos2(rect.min.x + 10.0 * zoom, rect.max.y - 30.0 * zoom),
        pos2(rect.max.x - 5.0 * zoom, rect.max.y - 3.0 * zoom),
    );
    let shadow = egui::Shadow {
        offset: [size(3.0) as i8, size(6.0) as i8],
        blur: size(9.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha(80),
    };
    painter.add(shadow.as_shape(under, 0.0));

    let shade = |amount: f32| match amount > 0.0 {
        true => color.lerp_to_gamma(Color32::WHITE, amount),
        false => color.lerp_to_gamma(Color32::BLACK, -amount),
    };
    let strip = (NOTE_STRIP * zoom / rect.height()).min(0.5);
    // Height down the note, and how light it is there: a darker glue strip, flat
    // paper, then a bend that turns the bottom edge towards the light.
    let rows = [
        (0.0, -0.05),
        (strip, -0.05),
        (strip, 0.10),
        (0.70, 0.0),
        (0.88, -0.035),
        (1.0, 0.20),
    ];
    const COLUMNS: u32 = 20;
    let mut mesh = Mesh::default();
    let mut bottom = vec![];
    for (down, light) in rows {
        for column in 0..=COLUMNS {
            let t = column as f32 / COLUMNS as f32;
            let curl = 7.0 * t.powi(4) + 3.0 * (1.0 - t).powi(4);
            let y = rect.min.y + rect.height() * down - curl * zoom * down.powi(6);
            let p = pos2(rect.min.x + rect.width() * t, y);
            // The bend fades out towards the middle, where the paper lies flatter.
            let bend = if down > 0.7 {
                0.4 + 0.6 * (2.0 * t - 1.0).abs()
            } else {
                1.0
            };
            mesh.colored_vertex(p, shade(light * bend));
            if down == 1.0 {
                bottom.push(p);
            }
        }
    }
    for row in 0..rows.len() as u32 - 1 {
        for column in 0..COLUMNS {
            let i = row * (COLUMNS + 1) + column;
            mesh.add_triangle(i, i + 1, i + COLUMNS + 1);
            mesh.add_triangle(i + 1, i + COLUMNS + 1, i + COLUMNS + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
    // Smooths the curved edge, which plain triangles would leave jagged.
    painter.line(bottom, Stroke::new(1.0, shade(0.12)));
}

/// The white card around a photo.
pub fn paint_photo_card(painter: &Painter, rect: Rect, zoom: f32, lifted: bool) {
    paint_shadow(painter, rect, zoom, lifted);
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
    paint_shadow(painter, at(ledge), zoom * 1.5, false);
    let (dark, mid, light) = (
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
    painter.rect_filled(lip, 2.0 * zoom, light);
    let under = Rect::from_min_max(pos2(ledge.min.x, ledge.max.y - 5.0 * zoom), ledge.max);
    painter.rect_filled(under, 2.0 * zoom, dark);
}

fn frame_color(material: Material) -> Color32 {
    match material {
        Material::Smooth => Color32::from_rgb(158, 163, 169),
        _ => Color32::from_rgb(104, 66, 38),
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
                    Color32::from_rgb((122.0 * v) as u8, (114.0 * v) as u8, (104.0 * v) as u8)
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
        );
    }
}

/// A frame around the board, casting a shadow onto it: aluminium for a smooth
/// whiteboard, wood for the rest.
pub fn paint_frame(painter: &Painter, inner: Rect, zoom: f32, material: Material) {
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
    ring(
        inner,
        inner.shrink(20.0 * zoom),
        [dark(120), dark(40), dark(40), dark(120)],
    );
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

fn paint_shadow(painter: &Painter, rect: Rect, zoom: f32, lifted: bool) {
    let (drop, blur, alpha) = if lifted {
        (13.0, 24.0, 95)
    } else {
        (4.0, 10.0, 120)
    };
    let size = |v: f32| (v * zoom).clamp(1.0, 100.0);
    let shadow = egui::Shadow {
        offset: [size(drop * 0.7) as i8, size(drop) as i8],
        blur: size(blur) as u8,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    };
    painter.add(shadow.as_shape(rect, 2.0 * zoom));
}

/// A round plastic pin head.
pub fn paint_pin(painter: &Painter, center: Pos2, r: f32) {
    for (size, alpha) in [(1.25, 35), (1.0, 60), (0.75, 60)] {
        painter.circle_filled(
            center + vec2(0.45, 0.7) * r,
            r * size,
            Color32::from_black_alpha(alpha),
        );
    }
    // Discs shrinking towards the light make it look like a ball.
    let (dark, light) = (
        Color32::from_rgb(120, 10, 18),
        Color32::from_rgb(245, 72, 70),
    );
    for i in 0..8 {
        let t = i as f32 / 7.0;
        let offset = vec2(-0.32, -0.36) * r * t;
        painter.circle_filled(
            center + offset,
            r * (1.0 - 0.8 * t),
            dark.lerp_to_gamma(light, t),
        );
    }
    painter.circle_filled(
        center + vec2(-0.38, -0.42) * r,
        r * 0.17,
        Color32::from_white_alpha(220),
    );
}

/// Twisted thread with a shadow under it.
pub fn paint_thread(painter: &Painter, points: Vec<Pos2>, color: Color32, width: f32) {
    let shifted = |by: Vec2| points.iter().map(|p| *p + by).collect::<Vec<_>>();
    let shadow = vec2(1.4, 2.2) * width;
    painter.line(
        shifted(shadow),
        Stroke::new(width * 1.8, Color32::from_black_alpha(30)),
    );
    painter.line(
        shifted(shadow),
        Stroke::new(width, Color32::from_black_alpha(65)),
    );
    painter.line(
        points.clone(),
        Stroke::new(width, color.lerp_to_gamma(Color32::BLACK, 0.3)),
    );
    let light = shifted(vec2(-0.12, -0.18) * width);
    painter.line(
        light,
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
                let fleck = if grain > 0.94 { -0.3 } else { 0.0 };
                let body = (grain - 0.5) * 0.17 + (small - 0.5) * 0.12 + fleck;
                body + edge.min(0.25) * 0.24
                    + small_edge.min(0.2) * 0.2
                    + (noise(x, y, 5, 3) - 0.5) * 0.12
            });
            emboss(&height, 0.9, 0.9)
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
