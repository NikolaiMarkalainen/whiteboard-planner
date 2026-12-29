//! The rubber duck: a small 3D model made of ellipsoids. Unturned, it looks at the user.

use eframe::egui::{Color32, ColorImage};
use std::ops::{Add, Mul, Sub};

/// The picture covers -EXTENT to EXTENT, where the duck is about 1.6 tall.
pub const EXTENT: f32 = 1.4;
/// The lowest point of the duck.
const FLOOR: f32 = -0.78;
/// Seen from slightly above, in radians.
const TILT: f32 = 0.24;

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

struct Part {
    center: Vec3,
    radii: Vec3,
    /// Colour in shadow and in light, from 0 to 1.
    dark: Vec3,
    lit: Vec3,
}

impl Part {
    /// Distance along the ray to where it enters.
    fn hit(&self, from: Vec3, direction: Vec3) -> Option<f32> {
        let (o, d) = (
            (from - self.center).per(self.radii),
            direction.per(self.radii),
        );
        let (a, b, c) = (d.dot(d), o.dot(d), o.dot(o) - 1.0);
        let root = b * b - a * c;
        (root >= 0.0).then(|| (-b - root.sqrt()) / a)
    }
}

fn parts(squeeze: f32) -> Vec<Part> {
    let yellow = (Vec3(0.74, 0.36, 0.02), Vec3(1.0, 0.82, 0.12));
    let orange = (Vec3(0.58, 0.14, 0.02), Vec3(1.0, 0.47, 0.08));
    let mouth = (Vec3(0.40, 0.07, 0.03), Vec3(0.80, 0.24, 0.06));
    let white = (Vec3(0.72, 0.72, 0.76), Vec3(1.0, 1.0, 1.0));
    let black = (Vec3(0.02, 0.02, 0.02), Vec3(0.09, 0.08, 0.08));
    let held = squeeze.clamp(0.0, 1.0);
    // The beak opens and the eyes pop as it squeaks.
    let (gape, pop, tall_pop) = (0.07 * held, 1.0 + 0.2 * held, 1.0 + 1.1 * held);

    let mut parts = vec![];
    let mut add = |center: Vec3, radii: Vec3, (dark, lit): (Vec3, Vec3)| {
        parts.push(Part {
            center,
            radii,
            dark,
            lit,
        });
    };
    add(Vec3(0.0, -0.28, 0.0), Vec3(0.72, 0.5, 0.85), yellow);
    add(Vec3(0.0, 0.42, 0.28), Vec3(0.48, 0.45, 0.45), yellow);
    add(
        Vec3(0.0, 0.36 + gape, 0.72),
        Vec3(0.25, 0.075, 0.25),
        orange,
    );
    add(Vec3(0.0, 0.27 - gape, 0.66), Vec3(0.19, 0.065, 0.2), mouth);
    add(Vec3(0.0, 0.04, -0.68), Vec3(0.3, 0.24, 0.32), yellow);
    add(Vec3(0.0, 0.17, -0.86), Vec3(0.17, 0.2, 0.18), yellow);
    for side in [-1.0, 1.0] {
        add(
            Vec3(0.6 * side, -0.22, -0.06),
            Vec3(0.16, 0.27, 0.48),
            yellow,
        );
        add(
            Vec3(0.2 * side, 0.57 + 0.1 * held, 0.63 + 0.03 * held),
            Vec3(0.105 * pop, 0.125 * tall_pop, 0.07),
            white,
        );
        add(
            Vec3(0.19 * side, 0.565 + 0.1 * held, 0.68 + 0.04 * held),
            Vec3(0.066 * pop, 0.085 * tall_pop, 0.045),
            black,
        );
        add(
            Vec3(0.19 * side - 0.025, 0.605 + 0.15 * held, 0.72 + 0.05 * held),
            Vec3(0.024, 0.028, 0.02),
            white,
        );
    }

    let (wide, tall) = (1.0 + 0.24 * squeeze, 1.0 - 0.42 * squeeze);
    for part in &mut parts {
        let (c, r) = (part.center, part.radii);
        part.center = Vec3(c.0 * wide, FLOOR + (c.1 - FLOOR) * tall, c.2 * wide);
        part.radii = Vec3(r.0 * wide, r.1 * tall, r.2 * wide);
    }
    parts
}

/// Draws the duck on a transparent square. `light` points towards the light; `squeeze`
/// squashes the duck, or stretches it below 0.
pub fn render(size: usize, squeeze: f32, pose: Pose, light: Vec3) -> ColorImage {
    let parts = parts(squeeze);
    let view = pose.to_duck(Vec3(0.0, 0.0, 1.0));
    let light = pose.to_duck(light.normalized());
    let halfway = (light + view).normalized();
    let mut pixels = Vec::with_capacity(size * size);
    for row in 0..size {
        for column in 0..size {
            let across = |i: usize| ((i as f32 + 0.5) / size as f32 * 2.0 - 1.0) * EXTENT;
            let from = pose.to_duck(Vec3(across(column), -across(row), 4.0));
            let hits = parts
                .iter()
                .filter_map(|p| Some((p.hit(from, view * -1.0)?, p)));
            let Some((distance, part)) = hits.min_by(|a, b| a.0.total_cmp(&b.0)) else {
                pixels.push(Color32::TRANSPARENT);
                continue;
            };
            let spot = from - view * distance;
            let normal = (spot - part.center)
                .per(part.radii)
                .per(part.radii)
                .normalized();
            let facing = normal.dot(view).clamp(0.0, 1.0);

            // Light bleeds a little way around the edge of soft rubber.
            let mut lit = ((normal.dot(light) + 0.35) / 1.35).clamp(0.0, 1.0);
            let start = spot + normal * 0.01;
            let shaded = |p: &Part| p.hit(start, light).is_some_and(|t| t > 0.0);
            let in_shadow = parts.iter().any(|p| !std::ptr::eq(p, part) && shaded(p));
            if in_shadow {
                lit *= 0.55;
            }
            let mut color = part.dark + (part.lit - part.dark) * lit;
            color = color * (0.72 + 0.28 * facing.sqrt());
            let gloss = normal.dot(halfway).max(0.0);
            let shine = 0.55 * gloss.powi(60) + 0.16 * gloss.powi(10);
            let shine = if in_shadow { shine * 0.2 } else { shine };
            color = color + (Vec3(1.0, 1.0, 0.94) - color) * shine;

            let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
            pixels.push(Color32::from_rgb(
                channel(color.0),
                channel(color.1),
                channel(color.2),
            ));
        }
    }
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

        // Turned to the right, the beak sticks out furthest at the height of the head.
        let right = shape(0.0, 1.57, 0.0);
        let row = |y: usize| right[y * 64..(y + 1) * 64].iter().rposition(|p| *p);
        assert!(row(24) > row(18), "{:?} {:?}", row(24), row(18));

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
