//! One character: the session it stands for, its body, and what it does next. The state of the session decides (a
//! working one stays at its work, one that waits for the user comes to the message box); only free time is by chance.

use super::art::{Kind, Size};
use super::body::{Act, Body, Ledge, World};
use super::motion::{Motion, HOBBIES};

/// The ledge on top of the message box.
pub(super) const DOCK: u8 = 1;

/// A session on the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    pub id: String,
    pub title: String,
    pub agent: String,
    /// The tones of `ShellUi.tone`; "" = nothing going on.
    pub tone: &'static str,
    /// What the step it is at looks like.
    pub doing: Motion,
}

/// A small generator (xorshift): the walks need no better chance.
pub(super) struct Dice(pub u32);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f32::from(u16::try_from(self.0 >> 16).unwrap_or_default()) / f32::from(u16::MAX)
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    /// Up the wall once it stands at the end of its ledge.
    Climb { right: bool },
    /// Stands beside somebody: a hop as a greeting.
    Greet { right: bool },
}

pub(super) struct Actor {
    pub member: Member,
    pub kind: Kind,
    pub body: Body,
    pub size: Size,
    /// 0 = not there yet, 1 = full size.
    pub grown: f32,
    pub leaving: bool,
    /// What it does with its free time just now.
    pub hobby: Option<Motion>,
    /// What it is seen doing, and for how long.
    pub motion: Motion,
    pub beat: f32,
    /// Looks this way while it talks with somebody.
    pub face: Option<f32>,
    /// Rests this long before the next idea.
    wait: f32,
    goal: Option<Goal>,
}

impl Actor {
    pub fn new(member: Member, size: Size, half: f32, at: (f32, f32)) -> Self {
        Self {
            kind: Kind::of(&member.agent),
            body: Body::new(at.0, at.1, half, size.feet * 2.0),
            member,
            size,
            grown: 0.0,
            leaving: false,
            hobby: None,
            motion: Motion::Rest,
            beat: 0.0,
            face: None,
            wait: 1.0,
            goal: None,
        }
    }

    pub fn busy(&self) -> bool {
        !self.body.still() || self.leaving || self.grown < 1.0
    }

    /// New facts about the session; a change wakes it up.
    pub fn update(&mut self, member: Member) {
        if member.tone != self.member.tone {
            self.hobby = None;
            self.wait = 0.0;
            if member.tone == "ok" && self.body.act == Act::Rest {
                self.body.hop(26.0);
            }
        }
        self.leaving = false;
        self.member = member;
    }

    pub fn wake(&mut self) {
        self.hobby = None;
        self.goal = None;
        self.wait = 1.5;
    }

    /// Goes to stand beside `(x, ledge)`.
    pub fn visit(&mut self, x: f32, ledge: &Ledge) {
        if !matches!(self.body.act, Act::Rest | Act::Walk { .. }) {
            return;
        }
        let gap = self.body.half * 2.3;
        // On the side it comes from, or the other one where the ledge ends.
        let left = self.body.x < x;
        let left = if left {
            x - gap >= ledge.x0
        } else {
            x + gap > ledge.x1
        };
        let to = (if left { x - gap } else { x + gap }).clamp(ledge.x0, ledge.x1);
        self.hobby = None;
        self.goal = Some(Goal::Greet { right: left });
        self.wait = 0.0;
        if self.body.ledge == Some(ledge.id) {
            self.body.walk(to, true);
        } else {
            self.body.leap(to, ledge.y);
        }
    }

    /// Away from somebody at `x` who stands on the same spot, to the side with room.
    pub fn step_aside(&mut self, x: f32, ledge: &Ledge) {
        let gap = self.body.half * 2.4;
        let (left, right) = (x - gap, x + gap);
        let to = if (self.body.x < x && left >= ledge.x0) || right > ledge.x1 {
            left
        } else {
            right
        };
        self.body.walk(to.clamp(ledge.x0, ledge.x1), false);
    }

    /// The next thing to do, once it has rested enough.
    pub fn think(&mut self, world: &World, dice: &mut Dice) {
        if let Act::Climb { to, .. } = self.body.act {
            if self.body.y <= to {
                if let Some(l) = pick(world, None, dice) {
                    self.body.leap(dice.between(l.x0, l.x1), l.y);
                }
            }
            return;
        }
        if self.body.act != Act::Rest {
            return;
        }
        match self.goal.take() {
            Some(Goal::Climb { right }) => {
                let top = dice.between(world.h * 0.2, world.h * 0.6);
                self.body.climb(right, top);
                return;
            }
            Some(Goal::Greet { right }) => {
                self.body.aim = if right { 0.9 } else { -0.9 };
                self.body.hop(16.0);
                self.wait = 3.0;
                return;
            }
            None => {}
        }
        if self.body.since < self.wait {
            return;
        }
        let Some(ledge) = self.body.ledge.and_then(|id| world.ledge(id)).copied() else {
            return;
        };
        self.body.since = 0.0;
        self.hobby = None;
        match self.member.tone {
            "run" => {
                self.wait = dice.between(5.0, 11.0);
                if dice.roll() < 0.3 {
                    let to = self.body.x + dice.between(-90.0, 90.0);
                    self.body.walk(to.clamp(ledge.x0, ledge.x1), false);
                }
            }
            "turn" => {
                self.wait = dice.between(3.5, 6.0);
                match world.ledge(DOCK) {
                    Some(dock) if ledge.id != DOCK => {
                        self.body.leap(dice.between(dock.x0, dock.x1), dock.y);
                    }
                    _ => self.body.hop(18.0),
                }
            }
            "bad" => self.wait = 20.0,
            _ => self.stroll(world, ledge, dice),
        }
    }

    fn stroll(&mut self, world: &World, ledge: Ledge, dice: &mut Dice) {
        self.wait = dice.between(2.0, 7.0);
        let chance = dice.roll();
        if chance < 0.34 {
            self.body.walk(dice.between(ledge.x0, ledge.x1), false);
        } else if chance < 0.52 {
            if let Some(l) = pick(world, Some(ledge.id), dice) {
                self.body.leap(dice.between(l.x0, l.x1), l.y);
            }
        } else if chance < 0.64 {
            let near = self.body.half * 2.0;
            let right = world.w - ledge.x1 < near;
            if right || ledge.x0 < near {
                self.goal = Some(Goal::Climb { right });
                self.body
                    .walk(if right { ledge.x1 } else { ledge.x0 }, false);
            }
        } else if chance < 0.7 {
            self.body.hop(14.0);
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let hobby = HOBBIES.get((dice.roll() * 8.0) as usize).copied();
            self.hobby = hobby.filter(|_| self.member.tone.is_empty());
            self.wait = dice.between(8.0, 18.0);
        }
    }

    /// Keeps `motion` in line with what it does and lets its clip run on.
    pub fn play(&mut self, dt: f32) {
        let now = match self.body.act {
            Act::Held => Motion::Startled,
            Act::Air | Act::Walk { .. } | Act::Climb { .. } => Motion::Walk,
            Act::Rest => match self.member.tone {
                "run" => self.member.doing,
                "turn" => Motion::Ask,
                "bad" => Motion::Dizzy,
                "ok" => Motion::Done,
                _ => self.hobby.unwrap_or(Motion::Rest),
            },
        };
        // A greeting while it is talked to.
        let now = match (now, self.face) {
            (Motion::Rest | Motion::Done, Some(_)) => Motion::Wave,
            _ => now,
        };
        if now == self.motion {
            self.beat += dt;
        } else {
            self.motion = now;
            self.beat = 0.0;
        }
    }
}

fn pick(world: &World, not: Option<u8>, dice: &mut Dice) -> Option<Ledge> {
    let mut best = None;
    let mut most = -1.0;
    for l in world.ledges.iter().filter(|l| Some(l.id) != not) {
        let score = dice.roll();
        if score > most {
            most = score;
            best = Some(*l);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::{Act, Actor, Dice, Ledge, Member, Motion, Size, World, DOCK};

    fn stage(tone: &'static str) -> (World, Actor, Dice) {
        let world = World {
            w: 1200.0,
            h: 800.0,
            ledges: vec![
                Ledge {
                    id: 0,
                    x0: 20.0,
                    x1: 240.0,
                    y: 660.0,
                },
                Ledge {
                    id: DOCK,
                    x0: 500.0,
                    x1: 900.0,
                    y: 640.0,
                },
                Ledge {
                    id: 3,
                    x0: 920.0,
                    x1: 1180.0,
                    y: 790.0,
                },
            ],
        };
        let member = Member {
            id: "a".into(),
            title: "a".into(),
            agent: "Codex".into(),
            tone,
            doing: Motion::Type,
        };
        let size = Size {
            w: 60.0,
            h: 50.0,
            feet: 20.0,
        };
        (
            world,
            Actor::new(member, size, 20.0, (100.0, 600.0)),
            Dice(7),
        )
    }

    #[test]
    fn free_time_takes_it_all_over_the_window() {
        let (world, mut actor, mut dice) = stage("");
        let (mut ledges, mut climbed) = (std::collections::HashSet::new(), false);
        for _ in 0..30 * 900 {
            actor.body.step(1.0 / 30.0, &world, (0.0, 0.0));
            actor.think(&world, &mut dice);
            ledges.extend(actor.body.ledge);
            climbed |= matches!(actor.body.act, Act::Climb { .. });
            assert!((-40.0..=1240.0).contains(&actor.body.x) && actor.body.y < 900.0);
        }
        assert_eq!(ledges.len(), 3);
        assert!(climbed);
    }

    #[test]
    fn a_session_that_waits_for_the_user_comes_to_the_message_box() {
        let (world, mut actor, mut dice) = stage("turn");
        for _ in 0..30 * 5 {
            actor.body.step(1.0 / 30.0, &world, (0.0, 0.0));
            actor.think(&world, &mut dice);
        }
        assert!(actor.body.ledge == Some(DOCK) || actor.body.act == Act::Air);
        assert!((500.0..=900.0).contains(&actor.body.x));
    }

    #[test]
    fn a_visit_ends_beside_the_other_one() {
        let (world, mut actor, mut dice) = stage("ok");
        for _ in 0..30 {
            actor.body.step(1.0 / 30.0, &world, (0.0, 0.0));
        }
        actor.visit(700.0, &world.ledges[1]);
        for _ in 0..50 {
            actor.body.step(1.0 / 30.0, &world, (0.0, 0.0));
            actor.think(&world, &mut dice);
        }
        assert!(
            (actor.body.x - (700.0 - 46.0)).abs() < 25.0,
            "{}",
            actor.body.x
        );
    }

    #[test]
    fn the_state_of_the_session_is_what_it_is_seen_doing() {
        for (tone, motion) in [
            ("run", Motion::Type),
            ("turn", Motion::Ask),
            ("bad", Motion::Dizzy),
            ("", Motion::Rest),
        ] {
            let (_, mut actor, _) = stage(tone);
            actor.body.act = Act::Rest;
            actor.play(0.1);
            actor.play(0.1);
            assert_eq!(actor.motion, motion);
            assert!((actor.beat - 0.1).abs() < 0.11);
            actor.body.grab();
            actor.play(0.1);
            assert_eq!(actor.motion, Motion::Startled);
        }
    }

    #[test]
    fn two_on_one_spot_part() {
        let (world, mut actor, _) = stage("");
        for (x, other) in [(500.0, 505.0), (895.0, 900.0), (700.0, 700.0)] {
            actor.body.x = x;
            actor.step_aside(other, &world.ledges[1]);
            let Act::Walk { to, .. } = actor.body.act else {
                panic!("stands still");
            };
            assert!((to - other).abs() >= 40.0 && (500.0..=900.0).contains(&to));
        }
    }
}
