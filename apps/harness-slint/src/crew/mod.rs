//! The crew: sessions as small solid characters that live in the window. They walk on the sidebar foot, the message
//! box and the floor, leap between them, climb the walls, visit each other, and can be picked up and thrown.
//!
//! `bridge/crew.rs` says who is there and what they say; this module moves them. It ticks fast only while something
//! moves, and not at all in a hidden window; with reduced motion they stand still.

mod actor;
mod art;
mod body;
mod clawd;
mod motion;
mod outfit;
mod scene;
mod voxel;

pub(crate) use actor::Member;
pub(crate) use art::Kind;
pub(crate) use motion::Motion;
pub(crate) use outfit::Outfit;

use crate::ui::{AppWindow, ArtClock, CrewActor, CrewUi, Look, Theme};
use actor::{Actor, Dice};
use body::{Act, World};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const FAST: Duration = Duration::from_millis(33);
const SLOW: Duration = Duration::from_millis(250);
/// One picture of a clip at a time.
const CLIP: Duration = Duration::from_millis(125);
/// The pointer moves this far before a press picks the character up instead of opening its session.
const SLACK: f32 = 5.0;

/// Something said, by session id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub who: String,
    /// Said to this one: the speaker goes there first.
    pub to: Option<String>,
    pub text: String,
}

struct Press {
    id: String,
    at: (f32, f32),
    held: bool,
}

struct Stage {
    window: slint::Weak<AppWindow>,
    timer: Timer,
    pace: Duration,
    last: Instant,
    art: art::Gallery,
    actors: Vec<Actor>,
    lines: Vec<Line>,
    /// The line of now, and for how long it has been.
    turn: usize,
    said: f32,
    world: World,
    unit: f32,
    pointer: (f32, f32),
    /// Pointer speed and when it last moved.
    speed: (f32, f32),
    moved: Instant,
    press: Option<Press>,
    dice: Dice,
    rows: Rc<VecModel<CrewActor>>,
}

thread_local! {
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
}

fn with<R>(run: impl FnOnce(&mut Stage) -> R) -> Option<R> {
    STAGE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(run))
}

pub(crate) fn install(window: &AppWindow) {
    let rows = Rc::new(VecModel::default());
    let ui = window.global::<CrewUi>();
    ui.set_actors(ModelRc::from(rows.clone()));
    ui.on_press(|id, x, y| {
        with(|s| {
            s.pointer = (x, y);
            s.press = Some(Press {
                id: id.into(),
                at: (x, y),
                held: false,
            });
        });
    });
    ui.on_release(|| with(Stage::release).unwrap_or_default());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, SLOW, || {
        with(Stage::tick);
    });
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() | 1);
    let now = Instant::now();
    STAGE.with(|s| {
        *s.borrow_mut() = Some(Stage {
            window: window.as_weak(),
            timer,
            pace: SLOW,
            last: now,
            art: art::Gallery::default(),
            actors: Vec::new(),
            lines: Vec::new(),
            turn: 0,
            said: 0.0,
            world: World::default(),
            unit: 0.0,
            pointer: (-1000.0, -1000.0),
            speed: (0.0, 0.0),
            moved: now,
            press: None,
            dice: Dice(seed),
            rows,
        });
    });
}

/// Who is on the stage now and what they say.
pub(crate) fn publish(cast: Vec<Member>, lines: Vec<Line>) {
    with(|s| s.publish(cast, lines));
}

/// A character looks like this pet from now on; `None` = like itself.
pub(crate) fn dress(kind: Kind, outfit: Option<Outfit>) {
    with(|s| {
        s.art.dress(kind, outfit);
        // The next tick takes the sizes anew.
        s.unit = 0.0;
    });
}

/// Whether the user kept the default pet of this kind.
pub(crate) fn keep(kind: Kind, keep: bool) {
    with(|s| s.art.keep(kind, keep));
}

/// Whether sessions of this kind have a character at all.
pub(crate) fn shown(kind: Kind) -> bool {
    with(|s| s.art.shown(kind)).unwrap_or(true)
}

/// The default pet of this kind, for the Pets page.
pub(crate) fn portrait(kind: Kind) -> slint::Image {
    let mut art = art::Gallery::default();
    art.view(kind, Motion::Rest, 0.0, 0.0, 5.0).image
}

/// The left button went up anywhere: a character whose element went away while it was held is let go as well.
pub(crate) fn released() {
    with(|s| {
        if s.press.as_ref().is_some_and(|p| p.held) {
            s.release();
        }
    });
}

/// The pointer moved, in window units.
pub(crate) fn pointer(x: f32, y: f32) {
    with(|s| s.pointer_moved(x, y));
}

impl Stage {
    fn publish(&mut self, cast: Vec<Member>, lines: Vec<Line>) {
        for actor in &mut self.actors {
            if !cast.iter().any(|m| m.id == actor.member.id) {
                actor.leaving = true;
            }
        }
        for member in cast {
            if let Some(actor) = self.actors.iter_mut().find(|a| a.member.id == member.id) {
                actor.update(member);
            } else {
                // The size and the place come with the first tick.
                let size = self.art.size(Kind::of(&member.agent), self.unit.max(1.0));
                self.actors
                    .push(Actor::new(member, size, 1.0, (f32::NAN, 0.0)));
            }
        }
        if lines != self.lines {
            // The same speaker with new words keeps its bubble; somebody else starts over.
            let speaker = |lines: &[Line], turn: usize| lines.get(turn).map(|l| l.who.clone());
            if speaker(&self.lines, self.turn) != speaker(&lines, self.turn) {
                self.turn = 0;
                self.said = 0.0;
            }
            self.lines = lines;
        }
    }

    fn pointer_moved(&mut self, x: f32, y: f32) {
        let dt = self.moved.elapsed().as_secs_f32().max(0.004);
        let (vx, vy) = ((x - self.pointer.0) / dt, (y - self.pointer.1) / dt);
        self.speed = (self.speed.0 * 0.6 + vx * 0.4, self.speed.1 * 0.6 + vy * 0.4);
        self.moved = Instant::now();
        self.pointer = (x, y);
        let Some(press) = self.press.as_mut().filter(|p| !p.held) else {
            return;
        };
        if (x - press.at.0).hypot(y - press.at.1) > SLACK {
            press.held = true;
            if let Some(a) = self.actors.iter_mut().find(|a| a.member.id == press.id) {
                a.wake();
                a.body.grab();
            }
            self.set_pace(FAST);
        }
    }

    /// Returns whether it was a click.
    fn release(&mut self) -> bool {
        let Some(press) = self.press.take() else {
            return false;
        };
        if press.held {
            let still = self.moved.elapsed() > Duration::from_millis(90);
            let (vx, vy) = if still { (0.0, 0.0) } else { self.speed };
            if let Some(a) = self.actors.iter_mut().find(|a| a.member.id == press.id) {
                a.body.throw(vx, vy);
            }
        }
        !press.held
    }

    fn set_pace(&mut self, pace: Duration) {
        if self.pace != pace {
            self.pace = pace;
            self.timer.set_interval(pace);
        }
    }

    fn tick(&mut self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let elapsed = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        let look = window.global::<Look>();
        let clock = window.global::<ArtClock>();
        let ui = window.global::<CrewUi>();
        if !clock.get_visible() {
            self.set_pace(SLOW);
            return;
        }
        self.look_around(&window);
        if !look.get_crew() || self.world.ledges.is_empty() {
            self.rows.set_vec(Vec::new());
            ui.set_bubble("".into());
            self.set_pace(SLOW);
            return;
        }
        let calm = window.global::<Theme>().get_reduce_motion();
        let lively = clock.get_focused() && !calm;
        self.settle(calm);
        let moving = self.actors.iter().any(Actor::busy);
        let dt = elapsed.min(if moving { 0.05 } else { 0.5 });
        let (world, pointer) = (&self.world, self.pointer);
        for a in &mut self.actors {
            a.grown = if a.leaving {
                (a.grown - dt * 4.0).max(0.0)
            } else {
                (a.grown + dt * 4.0).min(1.0)
            };
            if calm {
                a.grown = 1.0;
                continue;
            }
            // Somebody at rest looks at a pointer that comes near.
            if a.body.act == Act::Rest && a.hobby != Some(Motion::Sleep) {
                let (cx, cy) = a.body.center();
                let near = (pointer.0 - cx).hypot(pointer.1 - cy) < 260.0;
                a.body.aim = match a.face {
                    Some(yaw) => yaw,
                    None if near => ((pointer.0 - cx) / 130.0).clamp(-0.9, 0.9),
                    None => 0.0,
                };
            }
            a.body.step(dt, world, pointer);
            if lively {
                a.think(world, &mut self.dice);
            }
        }
        self.actors
            .retain(|a| !a.leaving || (a.grown > 0.0 && !calm));
        if lively {
            self.make_room();
        }
        self.speak(&ui, dt, lively);
        for a in &mut self.actors {
            a.play(if calm { 0.0 } else { dt });
        }
        self.show(&window);
        let fast = !calm && (self.press.is_some() || self.actors.iter().any(Actor::busy));
        let clips = lively && self.actors.iter().any(|a| self.art.clips(a.kind));
        self.set_pace(match (fast, clips) {
            (true, _) => FAST,
            (_, true) => CLIP,
            _ => SLOW,
        });
    }

    /// Two that stopped on the same spot: the later one steps aside.
    fn make_room(&mut self) {
        for i in 1..self.actors.len() {
            let (before, rest) = self.actors.split_at_mut(i);
            let a = &mut rest[0];
            let near = a.body.half * 2.0;
            let other = before.iter().find(|b| {
                b.body.act == Act::Rest
                    && b.body.ledge == a.body.ledge
                    && (b.body.x - a.body.x).abs() < near
            });
            let ledge = a.body.ledge.and_then(|id| self.world.ledge(id));
            if let (Act::Rest, Some(other), Some(ledge)) = (a.body.act, other, ledge) {
                a.step_aside(other.body.x, ledge);
            }
        }
    }

    /// Gives newcomers their place; with `calm` everybody stands in a row.
    fn settle(&mut self, calm: bool) {
        let Some(home) = self.world.ledges.first().copied() else {
            return;
        };
        let count = self.actors.len().max(1);
        for (i, a) in self.actors.iter_mut().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let place = home.x0 + (home.x1 - home.x0) * (i as f32 + 0.5) / count as f32;
            if a.body.x.is_nan() {
                a.size = self.art.size(a.kind, self.unit);
                a.body = body::Body::new(place, home.y - 34.0, self.unit * 8.0, a.size.feet * 2.0);
            }
            if calm {
                (a.body.x, a.body.y) = (place, home.y);
                a.body.ledge = Some(home.id);
                a.body.act = Act::Rest;
            }
        }
    }

    /// The bubble: one line at a time, with a pause between; nobody at work says so only now and then.
    fn speak(&mut self, ui: &CrewUi<'_>, dt: f32, lively: bool) {
        for a in &mut self.actors {
            a.face = None;
        }
        let idle = self.actors.iter().all(|a| a.member.tone.is_empty());
        let (long, pause) = if idle { (4.0, 45.0) } else { (6.0, 2.5) };
        let before = self.said;
        self.said += dt;
        if self.said > long + pause {
            self.said = 0.0;
            self.turn = (self.turn + 1) % self.lines.len().max(1);
        }
        let line = self.lines.get(self.turn).cloned();
        let at = |id: &str| self.actors.iter().position(|a| a.member.id == id);
        let speaker = line.as_ref().and_then(|l| at(&l.who));
        let (Some(line), Some(who)) = (line, speaker) else {
            ui.set_bubble("".into());
            return;
        };
        let other = line.to.as_deref().and_then(at).filter(|o| *o != who);
        if let Some(other) = other {
            let spot = self.actors[other].body.x;
            let on = self.actors[other].body.ledge;
            let (here, there) = (self.actors[who].body.x, spot);
            if self.said <= long {
                self.actors[who].face = Some(0.9 * (there - here).signum());
                self.actors[other].face = Some(0.9 * (here - there).signum());
            }
            if before == 0.0 && lively {
                if let Some(ledge) = on.and_then(|id| self.world.ledge(id)).copied() {
                    self.actors[who].visit(spot, &ledge);
                }
            }
        }
        let a = &self.actors[who];
        let shown = self.said <= long && a.grown >= 1.0 && a.body.act != Act::Held;
        ui.set_bubble(if shown { line.text.as_str() } else { "" }.into());
        let (x, y) = a.body.center();
        ui.set_bubble_x(x);
        ui.set_bubble_y(y - a.body.tall / 2.0 - self.unit * 2.0);
    }
}
