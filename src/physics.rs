//! Strings that hang, swing and react to clicks. Purely visual: nothing here is
//! saved or undone. All positions are in board coordinates.

use std::collections::HashMap;

use eframe::egui::{Pos2, Vec2, vec2};

use crate::board::CardId;

const SEGMENTS: usize = 24;
/// How much longer a string is than the gap it spans.
const SLACK: f32 = 1.04;
const STEP: f32 = 1.0 / 120.0;
const GRAVITY: f32 = 1500.0;
/// Speed kept after each step.
const DAMPING: f32 = 0.985;
const ITERATIONS: usize = 16;
/// A string moving less than this per step for a while is put to sleep, so an
/// idle board uses no CPU.
const STILL: f32 = 0.01;
const STILL_STEPS: u32 = 30;
const MAX_AWAKE_STEPS: u32 = 1200;

const RIPPLE_SECONDS: f32 = 0.9;

struct Rope {
    points: Vec<Pos2>,
    previous: Vec<Pos2>,
    awake: bool,
    still: u32,
    steps: u32,
}

impl Rope {
    fn new(from: Pos2, to: Pos2) -> Self {
        let sag = from.distance(to) * 0.12;
        let points: Vec<Pos2> = (0..=SEGMENTS)
            .map(|i| {
                let t = i as f32 / SEGMENTS as f32;
                from.lerp(to, t) + vec2(0.0, sag * 4.0 * t * (1.0 - t))
            })
            .collect();
        Self {
            previous: points.clone(),
            points,
            awake: true,
            still: 0,
            steps: 0,
        }
    }

    fn wake(&mut self) {
        self.awake = true;
        self.still = 0;
        self.steps = 0;
    }

    fn attach(&mut self, from: Pos2, to: Pos2) {
        if self.points[0] != from || self.points[SEGMENTS] != to {
            self.points[0] = from;
            self.points[SEGMENTS] = to;
            self.wake();
        }
    }

    fn step(&mut self) {
        let (from, to) = (self.points[0], self.points[SEGMENTS]);
        let before = self.points.clone();
        for i in 1..SEGMENTS {
            let velocity = (self.points[i] - self.previous[i]) * DAMPING;
            self.points[i] += velocity + vec2(0.0, GRAVITY * STEP * STEP);
        }
        let length = from.distance(to) * SLACK / SEGMENTS as f32;
        for _ in 0..ITERATIONS {
            for i in 0..SEGMENTS {
                let gap = self.points[i + 1] - self.points[i];
                let distance = gap.length();
                if distance > f32::EPSILON {
                    let fix = gap * (0.5 * (distance - length) / distance);
                    self.points[i] += fix;
                    self.points[i + 1] -= fix;
                }
            }
            self.points[0] = from;
            self.points[SEGMENTS] = to;
        }
        let moved = before.iter().zip(&self.points).map(|(a, b)| a.distance(*b));
        self.still = if moved.fold(0.0, f32::max) < STILL {
            self.still + 1
        } else {
            0
        };
        self.previous = before;
        self.steps += 1;
        if self.still >= STILL_STEPS || self.steps >= MAX_AWAKE_STEPS {
            self.awake = false;
            self.previous.clone_from(&self.points);
        }
    }
}

struct Ripple {
    center: Pos2,
    /// Board units per screen point when clicked, so clicks feel alike at any zoom.
    scale: f32,
    age: f32,
}

/// The two ends of a string. `None` is the loose end of one still being dragged.
pub type Key = (CardId, Option<CardId>);

#[derive(Default)]
pub struct Physics {
    ropes: HashMap<Key, Rope>,
    ripples: Vec<Ripple>,
    unspent: f32,
}

impl Physics {
    /// Matches the simulated strings to the ones on the board and advances time.
    /// Returns whether anything is still moving.
    pub fn update(&mut self, strings: &[(Key, Pos2, Pos2)], seconds: f32) -> bool {
        let mut old = std::mem::take(&mut self.ropes);
        for &(key, from, to) in strings {
            let mut rope = old
                .remove(&key)
                // A string that was just tied keeps the shape it had while dragged.
                .or_else(|| old.remove(&(key.0, None)))
                .unwrap_or_else(|| Rope::new(from, to));
            rope.attach(from, to);
            self.ropes.insert(key, rope);
        }

        self.unspent += seconds.min(0.1);
        while self.unspent >= STEP {
            self.unspent -= STEP;
            for rope in self.ropes.values_mut().filter(|r| r.awake) {
                rope.step();
            }
        }
        for ripple in &mut self.ripples {
            ripple.age += seconds.min(0.1);
        }
        self.ripples.retain(|r| r.age < RIPPLE_SECONDS);
        !self.ripples.is_empty() || self.ropes.values().any(|r| r.awake)
    }

    pub fn points(&self, key: Key) -> Option<&[Pos2]> {
        self.ropes.get(&key).map(|r| r.points.as_slice())
    }

    /// A shockwave from a click: kicks nearby strings away and ripples the board.
    pub fn push(&mut self, center: Pos2, scale: f32) {
        let reach = 280.0 * scale;
        for rope in self.ropes.values_mut() {
            let mut hit = false;
            for i in 1..SEGMENTS {
                let away = rope.points[i] - center;
                let strength = (1.0 - away.length() / reach).max(0.0);
                if strength > 0.0 {
                    // Dead centre has no direction, so pluck downwards.
                    let away = if away.length() > 0.01 {
                        away.normalized()
                    } else {
                        Vec2::DOWN
                    };
                    rope.previous[i] -= away * (1800.0 * scale * STEP * strength * strength);
                    hit = true;
                }
            }
            if hit {
                rope.wake();
            }
        }
        self.ripples.push(Ripple {
            center,
            scale,
            age: 0.0,
        });
    }

    pub fn rippling(&self) -> bool {
        !self.ripples.is_empty()
    }

    /// How far the ripples shift something drawn on the board at `p`.
    pub fn ripple_offset(&self, p: Pos2) -> Vec2 {
        let mut offset = Vec2::ZERO;
        for r in &self.ripples {
            let away = p - r.center;
            let distance = away.length();
            let front = 650.0 * r.scale * r.age;
            let behind = (distance - front) / (70.0 * r.scale);
            if distance > 0.01 && behind.abs() < 3.0 {
                let fade = 1.0 - r.age / RIPPLE_SECONDS;
                offset += away / distance * (14.0 * r.scale * fade * (-behind * behind).exp());
            }
        }
        offset
    }
}

/// How squashed the rubber duck is: 0 is its own shape, 1 is squeezed flat. It swings
/// past 0 when let go.
#[derive(Default)]
pub struct Squeeze {
    pub amount: f32,
    speed: f32,
}

impl Squeeze {
    /// Returns whether it is still moving.
    pub fn update(&mut self, held: bool, dt: f32) -> bool {
        let target = if held { 1.0 } else { 0.0 };
        let (stiffness, damping) = if held { (900.0, 45.0) } else { (420.0, 9.0) };
        const STEPS: usize = 8;
        let dt = dt.min(0.05) / STEPS as f32;
        for _ in 0..STEPS {
            self.speed += ((target - self.amount) * stiffness - self.speed * damping) * dt;
            self.amount += self.speed * dt;
        }
        if (self.amount - target).abs() < 0.002 && self.speed.abs() < 0.02 {
            (self.amount, self.speed) = (target, 0.0);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    const KEY: Key = (1, Some(2));
    const A: Pos2 = pos2(0.0, 0.0);
    const B: Pos2 = pos2(400.0, 100.0);

    fn settle(p: &mut Physics, from: Pos2, to: Pos2) -> f32 {
        let mut seconds = 0.0;
        while p.update(&[(KEY, from, to)], 0.016) {
            seconds += 0.016;
            assert!(p.points(KEY).unwrap().iter().all(|p| p.is_finite()));
            assert!(seconds < 11.0, "never came to rest");
        }
        seconds
    }

    #[test]
    fn hangs_below_its_pins_and_comes_to_rest() {
        for to in [B, pos2(3000.0, 0.0), pos2(0.0, 500.0), A] {
            let mut p = Physics::default();
            settle(&mut p, A, to);
            let points = p.points(KEY).unwrap();
            assert_eq!((points[0], points[SEGMENTS]), (A, to));
            let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!(
                length <= A.distance(to) * SLACK * 1.05 + 1.0,
                "stretched to {length}"
            );
            if to.x > 0.0 {
                assert!(points[SEGMENTS / 2].y > A.lerp(to, 0.5).y);
            }
        }
    }

    #[test]
    fn moving_a_pin_swings_the_string() {
        let mut p = Physics::default();
        settle(&mut p, A, B);
        assert!(p.update(&[(KEY, A, pos2(300.0, 200.0))], 0.016));
        settle(&mut p, A, pos2(300.0, 200.0));
    }

    #[test]
    fn a_push_moves_near_strings_only_and_they_return() {
        let mut p = Physics::default();
        settle(&mut p, A, B);
        let rest = p.points(KEY).unwrap()[12];
        p.push(rest + vec2(0.0, 1000.0), 1.0);
        p.update(&[(KEY, A, B)], 0.05);
        assert_eq!(p.points(KEY).unwrap()[12], rest);
        p.push(rest + vec2(0.0, 40.0), 1.0);
        p.update(&[(KEY, A, B)], 0.05);
        assert!(p.points(KEY).unwrap()[12].y < rest.y - 5.0);
        settle(&mut p, A, B);
        assert!(p.points(KEY).unwrap()[12].distance(rest) < 2.0);
    }

    #[test]
    fn ripples_travel_outwards_and_fade() {
        let mut p = Physics::default();
        p.push(A, 1.0);
        p.update(&[], 0.1);
        assert!(p.ripple_offset(pos2(65.0, 0.0)).x > 5.0);
        assert_eq!(p.ripple_offset(pos2(600.0, 0.0)), Vec2::ZERO);
        for _ in 0..10 {
            p.update(&[], 0.1);
        }
        assert_eq!(p.ripple_offset(pos2(65.0, 0.0)), Vec2::ZERO);
    }
}
