//! The rubber duck: a small 3D model, drawn by following a ray of sight for each pixel.
//! Unturned, it looks at the user.

use eframe::egui::{Color32, ColorImage};
use std::ops::{Add, Mul, Sub};

/// The picture covers -EXTENT to EXTENT, where the duck is about 1.6 tall.
pub const EXTENT: f32 = 1.4;
/// The lowest point of the duck.
const FLOOR: f32 = -0.73;
/// Seen from slightly above, in radians.
const TILT: f32 = 0.14;

/// x points right, y up and z towards the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3(pub f32, pub f32, pub f32);

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self(self.0 * k, self.1 * k, self.2 * k)
    }
}

impl Vec3 {
    fn dot(self, o: Self) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }

    fn per(self, o: Self) -> Self {
        Self(self.0 / o.0, self.1 / o.1, self.2 / o.2)
    }

    pub fn normalized(self) -> Self {
        self * (1.0 / self.dot(self).sqrt().max(1e-6))
    }
}

/// How the duck is turned, in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// Spun around, with its beak going right.
    pub turn: f32,
    /// Tipped forwards.
    pub tip: f32,
}

impl Pose {
    /// From directions the user sees to directions on the upright duck.
    fn to_duck(self, v: Vec3) -> Vec3 {
        let (sin, cos) = (self.tip + TILT).sin_cos();
        let v = Vec3(v.0, v.1 * cos + v.2 * sin, v.2 * cos - v.1 * sin);
        let (sin, cos) = self.turn.sin_cos();
        Vec3(v.0 * cos - v.2 * sin, v.1, v.0 * sin + v.2 * cos)
    }
}

/// Blends two shapes into one, rounding the seam over about `k`.
fn blend(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn length(v: Vec3) -> f32 {
    v.dot(v).sqrt()
}

/// Distance to an ellipsoid; exact enough near its surface.
fn ellipsoid(p: Vec3, center: Vec3, radii: Vec3) -> f32 {
    let q = (p - center).per(radii);
    let far = length(q);
    far * (far - 1.0) / length(q.per(radii)).max(1e-6)
}

/// Distance to a rod with a different thickness at each end.
fn rod(p: Vec3, a: Vec3, b: Vec3, thick_a: f32, thick_b: f32) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.dot(along)).clamp(0.0, 1.0);
    let taper = t * t * (3.0 - 2.0 * t);
    length(p - a - along * t) - (thick_a + (thick_b - thick_a) * taper)
}

/// The duck before it is squashed, turned or lit, moulded in one piece like a real one.
/// `held` runs from 0 to 1 as it is squeezed.
#[derive(Clone, Copy)]
struct Model {
    held: f32,
}

impl Model {
    fn body(self, p: Vec3) -> f32 {
        // Left and right are the same.
        let side = Vec3(p.0.abs(), p.1, p.2);
        let belly = ellipsoid(p, Vec3(0.0, -0.31, -0.03), Vec3(0.66, 0.47, 0.76));
        let head = ellipsoid(p, Vec3(0.0, 0.45, 0.2), Vec3(0.42, 0.43, 0.42));
        // The tail sweeps up to a rounded point.
        let raised = Vec3(p.0, p.1 + 0.8 * (p.2 + 0.6), p.2);
        let tail = ellipsoid(raised, Vec3(0.0, -0.08, -0.6), Vec3(0.25, 0.18, 0.37)) * 0.75;
        // The back of the wing sweeps up.
        let swept = Vec3(side.0, side.1 + 0.28 * (side.2 + 0.1), side.2);
        let wing = ellipsoid(swept, Vec3(0.55, -0.25, -0.12), Vec3(0.12, 0.17, 0.36));
        let tuft = rod(p, Vec3(0.0, 0.82, 0.18), Vec3(0.0, 0.885, 0.1), 0.09, 0.065);
        let shape = blend(blend(belly, tail, 0.25), head, 0.24);
        let shape = blend(blend(shape, wing, 0.09), tuft, 0.1);
        // Cut flat underneath, with a rounded edge.
        -blend(-shape, p.1 - FLOOR, 0.12)
    }

    /// Distance to the bill, and whether that is the inside of the mouth.
    fn bill(self, p: Vec3) -> (f32, bool) {
        let gape = 0.05 * self.held;
        let out = (p.2 - 0.6).max(0.0);
        // The upper half arches over, the lower is a scoop, and both curl at the tip.
        let bent = Vec3(p.0, p.1 + 0.9 * p.0 * p.0 - 1.3 * out * out, p.2);
        let upper = ellipsoid(bent, Vec3(0.0, 0.45 + gape, 0.58), Vec3(0.31, 0.065, 0.3));
        let bent = Vec3(p.0, p.1 - 1.0 * p.0 * p.0 + 0.5 * out * out, p.2);
        let lower = ellipsoid(bent, Vec3(0.0, 0.265 - gape, 0.55), Vec3(0.29, 0.06, 0.25));
        let inside = Vec3(0.23, 0.085 + gape, 0.17);
        let mouth = ellipsoid(p, Vec3(0.0, 0.36, 0.52), inside);
        let bill = blend(upper, lower, 0.05);
        (mouth.min(bill), mouth < bill)
    }

    fn distance(self, p: Vec3) -> f32 {
        self.body(p).min(self.bill(p).0)
    }

    /// Never too long, and quicker: away from the bill, a ball around it will do.
    fn rough_distance(self, p: Vec3) -> f32 {
        let ball = length(p - Vec3(0.0, 0.36, 0.6)) - 0.45;
        match ball > 0.15 {
            true => self.body(p).min(ball),
            false => self.distance(p),
        }
    }

    fn normal(self, p: Vec3) -> Vec3 {
        let corners = [
            Vec3(1.0, -1.0, -1.0),
            Vec3(-1.0, -1.0, 1.0),
            Vec3(-1.0, 1.0, -1.0),
            Vec3(1.0, 1.0, 1.0),
        ];
        let slopes = corners.map(|c| c * self.distance(p + c * 0.003));
        slopes
            .into_iter()
            .fold(Vec3(0.0, 0.0, 0.0), |a, b| a + b)
            .normalized()
    }

    /// Colour in shadow and in light from 0 to 1, and how shiny it is.
    fn paint(self, p: Vec3) -> (Vec3, Vec3, f32) {
        let (bill, mouth) = self.bill(p);
        if bill < self.body(p) {
            return match mouth {
                true => (Vec3(0.24, 0.03, 0.02), Vec3(0.60, 0.13, 0.06), 0.3),
                false => (Vec3(0.62, 0.13, 0.04), Vec3(0.98, 0.40, 0.13), 1.0),
            };
        }
        let yellow = (Vec3(0.70, 0.39, 0.03), Vec3(1.0, 0.83, 0.20), 0.45);
        if p.2 < 0.25 || p.1 < 0.35 {
            return yellow;
        }
        // Painted-on eyes, which go wide with a squeeze.
        let (wide, tall) = (1.0 + 0.25 * self.held, 1.0 + 1.0 * self.held);
        let spot = |x: f32, y: f32, w: f32, h: f32| {
            let edge = (((p.0.abs() - x) / w).powi(2) + ((p.1 - y) / h).powi(2)).sqrt();
            // Soft over about a hundredth, so the outline isn't jagged.
            ((1.0 - edge) * w / 0.012 + 0.5).clamp(0.0, 1.0)
        };
        let y = 0.62 + 0.03 * self.held;
        let white = spot(0.215, y, 0.078 * wide, 0.105 * tall);
        let black = spot(0.21, y, 0.056 * wide, 0.08 * tall);
        let glint = (p.0 - 0.21 * p.0.signum() + 0.014).hypot((p.1 - y - 0.025 * tall) / tall);
        let glint = ((0.021 - glint) / 0.012 + 0.5).clamp(0.0, 1.0);
        let mix = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
        let layer = |base: (Vec3, Vec3, f32), dark, lit, t| {
            (
                mix(base.0, dark, t),
                mix(base.1, lit, t),
                base.2 + (0.9 - base.2) * t,
            )
        };
        let paper = (Vec3(0.66, 0.64, 0.62), Vec3(1.0, 1.0, 0.98));
        let eye = layer(yellow, paper.0, paper.1, white);
        let eye = layer(eye, Vec3(0.01, 0.01, 0.01), Vec3(0.07, 0.06, 0.06), black);
        layer(eye, paper.0, paper.1, glint)
    }
}

struct Scene {
    model: Model,
    /// How much wider and taller squeezing makes the duck.
    stretch: Vec3,
    view: Vec3,
    light: Vec3,
}

impl Scene {
    /// To where a point would be on the duck before it was squashed.
    fn relax(&self, p: Vec3) -> Vec3 {
        let floor = Vec3(0.0, FLOOR, 0.0);
        (p - floor).per(self.stretch) + floor
    }

    /// Colour seen along a ray, and how much of the pixel it covers.
    fn look(&self, from: Vec3, pixel: f32) -> Option<(Vec3, f32)> {
        let (start, direction) = (self.relax(from), (self.view * -1.0).per(self.stretch));
        let speed = length(direction);
        let (mut t, mut closest, mut closest_t) = (0.0, f32::MAX, 0.0);
        for _ in 0..70 {
            let distance = self.model.rough_distance(start + direction * t);
            if distance < closest {
                (closest, closest_t) = (distance, t);
            }
            if distance < 0.0015 {
                closest = 0.0;
                break;
            }
            // Bending the bill makes distances there slightly too long.
            t += distance * 0.85 / speed;
            if t > 4.6 {
                break;
            }
        }
        // A near miss covers part of the pixel, which gives smooth outlines.
        let cover = 1.0 - closest / pixel;
        (cover > 0.0).then(|| (self.shade(start + direction * closest_t), cover))
    }

    fn shade(&self, spot: Vec3) -> Vec3 {
        let normal = self.model.normal(spot);
        let (dark, lit, shiny) = self.model.paint(spot);
        // Crevices get less light from the room.
        let open =
            |reach: f32| (self.model.distance(spot + normal * reach) / reach).clamp(0.0, 1.0);
        let open = 0.4 + 0.6 * (open(0.06) * 0.4 + open(0.2) * 0.6);
        // Shadows are softer the further away what casts them is.
        let toward = self.light.per(self.stretch).normalized();
        let (mut t, mut sun) = (0.04f32, 1.0f32);
        for _ in 0..16 {
            let distance = self.model.distance(spot + normal * 0.01 + toward * t);
            sun = sun.min(0.5 + 5.0 * distance / t);
            t += distance.clamp(0.03, 0.25);
            if sun <= 0.0 || t > 1.6 {
                break;
            }
        }
        let sun = sun.clamp(0.0, 1.0);

        let normal = normal.per(self.stretch).normalized();
        let facing = normal.dot(self.view).clamp(0.0, 1.0);
        // Soft vinyl lets light through, so it fades gently into the shadow side.
        let wrap = ((normal.dot(self.light) + 0.45) / 1.45).clamp(0.0, 1.0);
        let glow = wrap * (0.45 + 0.55 * sun);
        let sky = 0.18 * (0.5 + 0.5 * normal.1);
        let color = dark + (lit - dark) * (glow + sky).min(1.0);
        let color = color * ((0.62 + 0.38 * open) * (0.8 + 0.2 * facing.sqrt()));
        let gloss = normal.dot((self.light + self.view).normalized()).max(0.0);
        let sheen = 0.16 * gloss.powi(9) + 0.5 * shiny * gloss.powi(70);
        let rim = 0.12 * (1.0 - facing).powi(4) * open;
        color + (Vec3(1.0, 0.99, 0.93) - color) * (sheen * (0.15 + 0.85 * sun) + rim)
    }
}

/// Draws the duck on a transparent square. `light` points towards the light; `squeeze`
/// squashes the duck, or stretches it below 0.
pub fn render(size: usize, squeeze: f32, pose: Pose, light: Vec3) -> ColorImage {
    let (wide, tall) = (1.0 + 0.24 * squeeze, 1.0 - 0.42 * squeeze);
    let scene = Scene {
        model: Model {
            held: squeeze.clamp(0.0, 1.0),
        },
        stretch: Vec3(wide, tall, wide),
        view: pose.to_duck(Vec3(0.0, 0.0, 1.0)),
        light: pose.to_duck(light.normalized()),
    };
    let pixel = 2.0 * EXTENT / size as f32;
    let across = |i: usize| (i as f32 + 0.5) * pixel - EXTENT;
    let look = |row: usize, column: usize| {
        let from = pose.to_duck(Vec3(across(column), -across(row), 3.0));
        let Some((color, cover)) = scene.look(from, pixel) else {
            return Color32::TRANSPARENT;
        };
        let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [r, g, b] = [color.0, color.1, color.2].map(channel);
        Color32::from_rgba_unmultiplied(r, g, b, channel(cover))
    };
    // Shared between processor cores, to keep turning and squeezing smooth.
    let mut pixels = vec![Color32::TRANSPARENT; size * size];
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    std::thread::scope(|scope| {
        let mut shares: Vec<Vec<_>> = (0..cores).map(|_| vec![]).collect();
        for (row, line) in pixels.chunks_mut(size).enumerate() {
            shares[row % cores].push((row, line));
        }
        for share in shares {
            scope.spawn(|| {
                for (row, line) in share {
                    for (column, pixel) in line.iter_mut().enumerate() {
                        *pixel = look(row, column);
                    }
                }
            });
        }
    });
    ColorImage::new([size, size], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_straight_ahead_squashes_and_turns() {
        let light = Vec3(0.0, 1.0, 1.0);
        let shape = |squeeze, turn, tip| -> Vec<bool> {
            let image = render(64, squeeze, Pose { turn, tip }, light);
            image.pixels().iter().map(|p| p.a() > 0).collect()
        };
        let duck = shape(0.0, 0.0, 0.0);
        for row in duck.chunks(64) {
            assert!(
                row.iter().eq(row.iter().rev()),
                "left and right should match"
            );
        }
        let height = |shape: &[bool]| shape.chunks(64).filter(|r| r.contains(&true)).count();
        assert!(height(&shape(1.0, 0.0, 0.0)) < height(&duck) * 3 / 4);

        // Turned to the right, the bill sticks out furthest, and the tail to the left.
        let right = shape(0.0, 1.57, 0.0);
        let filled = |x: usize| (0..64).filter(|y| right[y * 64 + x]).sum::<usize>();
        let count = |x: usize| (0..64).filter(|y| right[y * 64 + x]).count();
        let height_at = |x: usize| filled(x) / count(x);
        let columns: Vec<usize> = (0..64).filter(|x| count(*x) > 0).collect();
        let (tail, bill) = (columns[0], columns[columns.len() - 1]);
        assert!(height_at(bill) < height_at(tail), "the bill is higher up");

        // It fits in the picture whichever way it is held.
        for squeeze in [-0.4, 0.0, 1.0] {
            for step in 0..64 {
                let (turn, tip) = ((step % 8) as f32 * 0.785, (step / 8) as f32 * 0.785);
                let image = shape(squeeze, turn, tip);
                let edge = |i: usize| i < 64 || i >= 63 * 64 || i % 64 == 0 || i % 64 == 63;
                assert!(!image.iter().enumerate().any(|(i, p)| *p && edge(i)));
            }
        }
    }
}
