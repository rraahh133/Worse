//! How one character moves: it stands on ledges, walks, leaps, climbs the walls and can be picked up and thrown.
//! Plain arithmetic on window coordinates (y points down); what it does next is decided in `mod.rs`.

use std::f32::consts::{FRAC_PI_2, TAU};

const GRAVITY: f32 = 1500.0;
const WALK: f32 = 46.0;
const RUSH: f32 = 105.0;
const CLIMB: f32 = 52.0;
/// The fastest a throw can be.
const THROW: f32 = 1700.0;

/// Something to stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ledge {
    pub id: u8,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

#[derive(Clone, Default)]
pub(super) struct World {
    pub w: f32,
    pub h: f32,
    pub ledges: Vec<Ledge>,
}

impl World {
    pub fn ledge(&self, id: u8) -> Option<&Ledge> {
        self.ledges.iter().find(|l| l.id == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Rest,
    Walk {
        to: f32,
        rush: bool,
    },
    Air,
    /// Up the wall on the `right` or left side, to this height.
    Climb {
        right: bool,
        to: f32,
    },
    Held,
}

pub(super) struct Body {
    /// The point between the feet.
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// Where it looks (0 = at the viewer, positive = to the right) and where it wants to look.
    pub yaw: f32,
    pub aim: f32,
    /// Lean of the whole body; feet on the right wall = -90 degrees.
    pub roll: f32,
    spin: f32,
    /// Height of the body, 1 = as drawn; dips after a landing.
    pub squash: f32,
    /// Seconds in the present act and on the walk clock.
    pub since: f32,
    pub gait: f32,
    pub act: Act,
    pub ledge: Option<u8>,
    pub half: f32,
    pub tall: f32,
}

impl Body {
    pub fn new(x: f32, y: f32, half: f32, tall: f32) -> Self {
        Self {
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            yaw: 0.0,
            aim: 0.0,
            roll: 0.0,
            spin: 0.0,
            squash: 1.0,
            since: 0.0,
            gait: 0.0,
            act: Act::Air,
            ledge: None,
            half,
            tall,
        }
    }

    pub fn set(&mut self, act: Act) {
        self.act = act;
        self.since = 0.0;
    }

    /// The middle of the body.
    pub fn center(&self) -> (f32, f32) {
        let up = self.tall / 2.0;
        match self.act {
            Act::Climb { right: true, .. } => (self.x - up, self.y),
            Act::Climb { right: false, .. } => (self.x + up, self.y),
            _ => (self.x, self.y - up * self.squash),
        }
    }

    pub fn walk(&mut self, to: f32, rush: bool) {
        self.set(Act::Walk { to, rush });
    }

    /// A small jump on the spot.
    pub fn hop(&mut self, height: f32) {
        self.vx = 0.0;
        self.vy = -(2.0 * GRAVITY * height).sqrt();
        self.spin = 0.0;
        self.set(Act::Air);
    }

    /// Jumps so that it comes down at `(x, y)`.
    pub fn leap(&mut self, x: f32, y: f32) {
        self.leave_wall();
        let top = (self.y.min(y) - 46.0).max(self.tall + 6.0);
        let rise = (self.y - top).max(8.0);
        let fall = (y - (self.y - rise)).max(1.0);
        let up = (2.0 * GRAVITY * rise).sqrt();
        let time = up / GRAVITY + (2.0 * fall / GRAVITY).sqrt();
        self.vy = -up;
        self.vx = (x - self.x) / time;
        let far = (x - self.x).abs() > 220.0;
        // A long jump is a somersault.
        self.spin = if far {
            TAU / time * self.vx.signum()
        } else {
            0.0
        };
        self.set(Act::Air);
    }

    pub fn climb(&mut self, right: bool, to: f32) {
        self.ledge = None;
        self.set(Act::Climb { right, to });
    }

    fn leave_wall(&mut self) {
        if let Act::Climb { right, .. } = self.act {
            let (x, y) = self.center();
            self.x = x;
            self.y = y + self.tall / 2.0;
            self.roll = if right { -FRAC_PI_2 } else { FRAC_PI_2 };
        }
    }

    pub fn grab(&mut self) {
        self.leave_wall();
        self.ledge = None;
        self.vx = 0.0;
        self.vy = 0.0;
        self.set(Act::Held);
    }

    /// Lets go with the speed the pointer had.
    pub fn throw(&mut self, vx: f32, vy: f32) {
        self.vx = vx.clamp(-THROW, THROW);
        self.vy = vy.clamp(-THROW, THROW);
        self.spin = if self.vx.abs() > 260.0 {
            self.vx / 90.0
        } else {
            0.0
        };
        self.set(Act::Air);
    }

    /// Nothing about it changes from one frame to the next.
    pub fn still(&self) -> bool {
        self.act == Act::Rest
            && (self.yaw - self.aim).abs() < 0.02
            && (self.squash - 1.0).abs() < 0.01
    }

    pub fn step(&mut self, dt: f32, world: &World, pointer: (f32, f32)) {
        self.since += dt;
        let ease = 1.0 - (-dt * 9.0).exp();
        self.squash += (1.0 - self.squash) * ease;
        match self.act {
            Act::Rest => self.stand(world),
            Act::Walk { to, rush } => {
                self.stand(world);
                if self.act != (Act::Walk { to, rush }) {
                    return;
                }
                let speed = if rush { RUSH } else { WALK };
                self.gait += dt * if rush { 2.0 } else { 1.0 };
                let left = to - self.x;
                self.aim = 1.1 * left.signum();
                if left.abs() <= speed * dt {
                    self.x = to;
                    self.aim = 0.0;
                    self.set(Act::Rest);
                } else {
                    self.x += speed * dt * left.signum();
                }
            }
            Act::Air => self.fly(dt, world),
            Act::Climb { right, to } => {
                self.gait += dt;
                self.x = if right { world.w } else { 0.0 };
                self.roll = if right { -FRAC_PI_2 } else { FRAC_PI_2 };
                // Its own "forward" along the wall.
                self.aim = if right { 1.1 } else { -1.1 };
                self.y -= CLIMB * dt;
                if self.y <= to {
                    self.y = to;
                }
            }
            Act::Held => {
                let (cx, cy) = self.center();
                let (nx, ny) = (pointer.0 - cx, pointer.1 - cy);
                self.x += nx;
                self.y += ny;
                self.gait += dt * 2.0;
                self.aim = (nx * 0.12).clamp(-1.2, 1.2);
                let swing = (nx * 0.05).clamp(-0.6, 0.6);
                self.roll += (swing - self.roll) * ease;
            }
        }
        if matches!(self.act, Act::Rest | Act::Walk { .. }) {
            self.roll = 0.0;
        }
        self.yaw += (self.aim - self.yaw) * ease;
    }

    /// Keeps to its ledge, which can move or go away under it.
    fn stand(&mut self, world: &World) {
        let Some(ledge) = self.ledge.and_then(|id| world.ledge(id)) else {
            self.fall();
            return;
        };
        if self.x < ledge.x0 - 2.0 || self.x > ledge.x1 + 2.0 {
            self.fall();
            return;
        }
        self.y = ledge.y;
    }

    fn fall(&mut self) {
        self.ledge = None;
        self.vx = 0.0;
        self.vy = 0.0;
        self.spin = 0.0;
        self.set(Act::Air);
    }

    fn fly(&mut self, dt: f32, world: &World) {
        let before = self.y;
        self.vy += GRAVITY * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;
        self.aim = (self.vx / 160.0).clamp(-1.1, 1.1);
        if self.spin == 0.0 {
            self.roll *= (-dt * 8.0).exp();
        } else {
            self.roll = (self.roll + self.spin * dt) % TAU;
        }
        if self.x < self.half || self.x > world.w - self.half {
            self.x = self
                .x
                .clamp(self.half, (world.w - self.half).max(self.half));
            self.vx *= -0.55;
            self.spin *= -0.5;
        }
        if self.vy <= 0.0 {
            return;
        }
        let under = world
            .ledges
            .iter()
            .filter(|l| (l.x0..=l.x1).contains(&self.x) && before <= l.y + 0.5 && self.y >= l.y)
            .min_by(|a, b| a.y.total_cmp(&b.y));
        if let Some(l) = under {
            self.y = l.y;
            self.ledge = Some(l.id);
            // Only a throw comes down this fast sideways: it bounces before it stands.
            if self.vy > 620.0 && self.spin != 0.0 && self.vx.abs() > 260.0 {
                self.vy *= -0.42;
                self.vx *= 0.5;
                self.spin *= 0.6;
                self.squash = 0.7;
                return;
            }
            self.squash = (1.0 - self.vy / 2600.0).clamp(0.62, 0.95);
            self.vx = 0.0;
            self.vy = 0.0;
            self.spin = 0.0;
            self.roll = 0.0;
            self.aim = 0.0;
            self.set(Act::Rest);
        } else if self.y > world.h + self.tall {
            // Nothing below: back up to the nearest ledge.
            self.y = world.h + self.tall;
            let near = world.ledges.iter().min_by(|a, b| {
                let gap = |l: &Ledge| (l.x0 - self.x).max(self.x - l.x1).max(0.0);
                gap(a).total_cmp(&gap(b))
            });
            if let Some(l) = near.copied() {
                self.leap(self.x.clamp(l.x0, l.x1), l.y);
            } else {
                self.vy = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, Body, Ledge, World};

    fn world() -> World {
        World {
            w: 1000.0,
            h: 700.0,
            ledges: vec![
                Ledge {
                    id: 0,
                    x0: 20.0,
                    x1: 240.0,
                    y: 600.0,
                },
                Ledge {
                    id: 1,
                    x0: 400.0,
                    x1: 800.0,
                    y: 560.0,
                },
            ],
        }
    }

    fn run(body: &mut Body, world: &World, seconds: f32) {
        let mut left = seconds;
        while left > 0.0 {
            body.step(1.0 / 30.0, world, (0.0, 0.0));
            left -= 1.0 / 30.0;
        }
    }

    #[test]
    fn a_leap_lands_on_the_other_ledge() {
        let world = world();
        let mut body = Body::new(100.0, 500.0, 20.0, 40.0);
        run(&mut body, &world, 1.0);
        assert_eq!((body.act, body.ledge), (Act::Rest, Some(0)));
        body.leap(600.0, 560.0);
        run(&mut body, &world, 3.0);
        assert_eq!((body.act, body.ledge), (Act::Rest, Some(1)));
        assert!((body.x - 600.0).abs() < 25.0, "{}", body.x);
    }

    #[test]
    fn thrown_anywhere_it_ends_on_a_ledge() {
        let world = world();
        for (vx, vy) in [
            (1700.0, -900.0),
            (-1700.0, 300.0),
            (0.0, 1700.0),
            (320.0, -100.0),
        ] {
            let mut body = Body::new(300.0, 300.0, 20.0, 40.0);
            body.throw(vx, vy);
            run(&mut body, &world, 12.0);
            assert_eq!(body.act, Act::Rest, "{vx} {vy}");
            assert!(body.ledge.is_some());
        }
    }

    #[test]
    fn a_ledge_that_moves_or_goes_takes_it_along_or_drops_it() {
        let mut world = world();
        let mut body = Body::new(500.0, 500.0, 20.0, 40.0);
        run(&mut body, &world, 1.0);
        world.ledges[1].y = 480.0;
        run(&mut body, &world, 0.1);
        assert!((body.y - 480.0).abs() < 0.1);
        world.ledges.remove(1);
        run(&mut body, &world, 5.0);
        assert_eq!((body.act, body.ledge), (Act::Rest, Some(0)));
    }
}
