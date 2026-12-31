//! Between the stage and the window: where the ledges are, and the characters as rows of `CrewUi.actors`.

use super::actor::DOCK;
use super::body::{Act, Ledge, World};
use super::Stage;
use crate::ui::{AppWindow, CrewActor, CrewUi, Look};
use slint::{ComponentHandle, Model};

impl Stage {
    /// The window as it is now: its size and what can be stood on.
    pub(super) fn look_around(&mut self, window: &AppWindow) {
        let ui = window.global::<CrewUi>();
        let look = window.global::<Look>();
        let unit = match look.get_crew_size().as_str() {
            "small" => 2.0,
            "large" => 4.0,
            _ => 3.0,
        };
        if (unit - self.unit).abs() > 0.01 {
            self.unit = unit;
            for a in &mut self.actors {
                a.size = self.art.size(a.kind, unit);
                a.body.half = unit * 8.0;
                a.body.tall = a.size.feet * 2.0;
            }
        }
        let size = window
            .window()
            .size()
            .to_logical(window.window().scale_factor());
        let (w, h) = (size.width, size.height);
        let inset = unit * 9.0;
        let mut ledges = Vec::new();
        let mut add = |id: u8, x0: f32, x1: f32, y: f32| {
            if x1 - x0 > inset * 3.0 && y > inset * 3.0 {
                ledges.push(Ledge {
                    id,
                    x0: x0 + inset,
                    x1: x1 - inset,
                    y,
                });
            }
        };
        if ui.get_foot_shown() {
            let x = ui.get_foot_x();
            add(0, x, x + ui.get_foot_w(), ui.get_foot_y());
        }
        if look.get_crew_roam() {
            let (x, y) = (ui.get_dock_x(), ui.get_dock_y());
            let (end, bottom) = (x + ui.get_dock_w(), y + ui.get_dock_h());
            let (left, right) = (ui.get_floor_x(), ui.get_floor_x() + ui.get_floor_w());
            let floor = h - 9.0;
            let dock = ui.get_dock_shown() && end > x;
            if dock {
                add(DOCK, x, end, y);
            }
            // The floor has a gap where the message box stands on it.
            if dock && bottom > h - 80.0 {
                add(2, left, x, floor);
                add(3, end, right, floor);
            } else {
                add(2, left, right, floor);
            }
        }
        self.world = World { w, h, ledges };
    }

    pub(super) fn show(&mut self, window: &AppWindow) {
        let scale = window.window().scale_factor() * self.unit;
        let mut rows = Vec::with_capacity(self.actors.len());
        for a in &self.actors {
            let b = &a.body;
            let (cx, cy) = b.center();
            let bob = match b.act {
                Act::Walk { .. } => (b.gait * 11.0).sin().abs() * self.unit * 0.6,
                _ => 0.0,
            };
            let (w, h) = (a.size.w * a.grown, a.size.h * a.grown * b.squash);
            let art = self.art.view(a.kind, a.motion, a.beat, b.yaw, scale);
            let below = self
                .world
                .ledges
                .iter()
                .filter(|l| (l.x0 - b.half..=l.x1 + b.half).contains(&b.x) && l.y >= b.y - 1.0)
                .map(|l| l.y)
                .min_by(f32::total_cmp);
            let (ground, near) = match below {
                Some(y) if !matches!(b.act, Act::Climb { .. }) => {
                    (y, (1.0 - (y - b.y) / 160.0).clamp(0.0, 1.0))
                }
                _ => (0.0, 0.0),
            };
            rows.push(CrewActor {
                id: a.member.id.as_str().into(),
                title: a.member.title.as_str().into(),
                agent: a.member.agent.as_str().into(),
                picture: art.image,
                picture_w: w * art.w,
                picture_h: h * art.h,
                picture_up: h * art.up,
                x: cx,
                y: cy - bob,
                w,
                h,
                lean: b.roll.to_degrees(),
                ground,
                shadow: near * a.grown,
            });
        }
        // Rows keep their place: a character that is held must stay the same element.
        for (i, row) in rows.iter().enumerate() {
            match self.rows.row_data(i) {
                Some(old) if old == *row => {}
                Some(_) => self.rows.set_row_data(i, row.clone()),
                None => self.rows.push(row.clone()),
            }
        }
        while self.rows.row_count() > rows.len() {
            self.rows.remove(self.rows.row_count() - 1);
        }
    }
}
