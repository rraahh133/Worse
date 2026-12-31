use super::{Event, Item, UiState};
use crate::core::{Elsewhere, TurnStatus};
use crate::ui::{AppWindow, GlassUi, RecentRow, ShellUi};
use chrono::Timelike;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
    rc::Rc,
    time::Duration,
};

/// `Activity.waiting` entry of a question asked while no chat of the session is on screen (it has no request number).
const ELSEWHERE: u64 = u64::MAX;

fn result_of(status: TurnStatus) -> &'static str {
    match status {
        TurnStatus::Done => "ok",
        TurnStatus::Failed => "bad",
        _ => "",
    }
}

#[derive(Default)]
struct Activity {
    steps: i32,
    running: bool,
    waiting: HashSet<u64>,
    result: &'static str,
    note: String,
    minutes: [i64; 30],
}

impl Activity {
    fn tone(&self) -> &'static str {
        if !self.waiting.is_empty() {
            "turn"
        } else if self.running {
            "run"
        } else {
            self.result
        }
    }

    fn set_running(&mut self, running: bool) {
        if running && !self.running {
            self.result = "";
            self.steps = 0;
            self.note.clear();
        }
        self.running = running;
        if !running {
            self.waiting.clear();
        }
    }

    fn step(&mut self, title: &str, new: bool) {
        self.steps += i32::from(new);
        self.note = title
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(96)
            .collect();
    }

    fn elsewhere(&mut self, doing: &Elsewhere) {
        match doing {
            Elsewhere::Started => self.set_running(true),
            Elsewhere::Ended(status) => {
                self.set_running(false);
                self.result = status.map_or("", result_of);
            }
            Elsewhere::Asks(title) => {
                self.waiting.insert(ELSEWHERE);
                self.note = title.chars().take(160).collect();
            }
            Elsewhere::Answered => self.waiting.clear(),
            Elsewhere::Step { title, new } => self.step(title, *new),
            Elsewhere::Edit { .. } => {}
        }
    }

    fn mark(&mut self, minute: i64) {
        self.minutes[usize::try_from(minute.rem_euclid(30)).unwrap_or_default()] = minute;
    }

    fn cells(&self, now: i64) -> Vec<i32> {
        (now - 29..=now)
            .map(|m| {
                if m == now && !self.waiting.is_empty() {
                    3
                } else if m == now && self.running {
                    2
                } else {
                    i32::from(self.minutes.contains(&m))
                }
            })
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Live {
    rows: Rc<RefCell<HashMap<String, Activity>>>,
    clock: Timer,
}

fn minute() -> i64 {
    chrono::Utc::now().timestamp().div_euclid(60)
}

impl Live {
    pub(super) fn install(window: &AppWindow) -> Self {
        let live = Self::default();
        let ui = window.global::<ShellUi>();
        let rows = live.rows.clone();
        ui.on_steps(move |id, _| rows.borrow().get(id.as_str()).map_or(0, |a| a.steps));
        let rows = live.rows.clone();
        ui.on_tone(move |id, _| {
            rows.borrow()
                .get(id.as_str())
                .map_or("", Activity::tone)
                .into()
        });
        let weak = window.as_weak();
        ui.on_plan_used(move |id, _| {
            weak.upgrade().map_or(0, |w| {
                crate::plan_view::rows_for(&w, &id)
                    .1
                    .iter()
                    .filter(|p| p.known)
                    .map(|p| crate::plan_view::pct(p.value) + 1)
                    .max()
                    .unwrap_or_default()
            })
        });
        let weak = window.as_weak();
        ui.on_plan_name(move |id, _| {
            weak.upgrade()
                .and_then(|w| {
                    crate::plan_view::rows_for(&w, &id)
                        .0
                        .into_iter()
                        .find(|p| !p.plan.is_empty())
                        .map(|p| p.plan)
                })
                .unwrap_or_default()
        });
        live.clock
            .start(TimerMode::Repeated, Duration::from_secs(60), || {
                super::with_state(|s| s.publish_live());
            });
        live
    }

    pub(super) fn observe(&self, event: &Event) -> bool {
        let mut rows = self.rows.borrow_mut();
        let id = match event {
            Event::Elsewhere {
                doing: Elsewhere::Edit { .. },
                ..
            } => return false,
            Event::Running { session, .. }
            | Event::Elsewhere { session, .. }
            | Event::PermissionRequested { session, .. }
            | Event::PermissionCleared { session, .. }
            | Event::TurnEnded { session, .. }
            | Event::ItemAdded {
                session,
                item: Item::Tool { .. },
                ..
            }
            | Event::ToolTitle { session, .. } => session,
            Event::Sessions(list) => {
                let ids: HashSet<_> = list.iter().map(|s| &s.id).collect();
                rows.retain(|k, _| ids.contains(k));
                return true;
            }
            Event::SessionOpened { .. } => return true,
            _ => return false,
        };
        let row = rows.entry(id.clone()).or_default();
        match event {
            Event::Running { running, .. } => row.set_running(*running),
            Event::Elsewhere { doing, .. } => row.elsewhere(doing),
            Event::PermissionRequested { request, title, .. } => {
                row.waiting.remove(&ELSEWHERE);
                row.waiting.insert(*request);
                row.note = title.chars().take(160).collect();
            }
            Event::PermissionCleared { request, .. } => {
                row.waiting.remove(request);
            }
            Event::ItemAdded {
                item: Item::Tool { title, .. },
                ..
            }
            | Event::ToolTitle { title, .. } => {
                row.step(title, matches!(event, Event::ItemAdded { .. }));
            }
            Event::TurnEnded { status, .. } => {
                row.result = result_of(*status);
            }
            _ => return false,
        }
        if row.running || matches!(event, Event::TurnEnded { .. } | Event::Elsewhere { .. }) {
            row.mark(minute());
        }
        true
    }
}

impl UiState {
    /// An edit of another session, for the Live tab.
    pub(super) fn live_elsewhere(&self, session: &str, doing: &Elsewhere) {
        let Elsewhere::Edit {
            subagent,
            kind,
            content,
            locations,
        } = doing
        else {
            return;
        };
        if self.is_active(session) {
            return;
        }
        if let Some(s) = self.summaries.iter().find(|s| s.id == session) {
            crate::live::touch_session(
                &self.window,
                (&s.title, Path::new(&s.workspace_path), *subagent),
                kind.as_deref(),
                content,
                locations,
            );
        }
    }

    pub(super) fn publish_live(&self) {
        let now = chrono::Local::now();
        self.window
            .global::<GlassUi>()
            .set_minute(i32::try_from(now.num_seconds_from_midnight() / 60).unwrap_or_default());
        let ui = self.window.global::<ShellUi>();
        let stamp = minute();
        let mut rows = self.live.rows.borrow_mut();
        let (mut working, mut waiting) = (0, 0);
        for row in rows.values_mut() {
            if row.running {
                working += 1;
                row.mark(stamp);
            }
            if !row.waiting.is_empty() {
                waiting += 1;
            }
        }
        let doing = self
            .active
            .as_ref()
            .and_then(|id| rows.get(id))
            .filter(|r| r.running)
            .map(|r| SharedString::from(r.note.as_str()))
            .unwrap_or_default();
        let mut list: Vec<_> = self.summaries.iter().collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_ms));
        let mut recent = Vec::new();
        let mut requests = Vec::new();
        let mut crew = Vec::new();
        for s in list {
            let row = rows.get(&s.id);
            let tone = row.map_or("", Activity::tone);
            crew.push(super::crew::Actor {
                id: &s.id,
                title: &s.title,
                agent: s
                    .agents_used
                    .last()
                    .map(|id| self.agent_name(id))
                    .unwrap_or_default(),
                place: &s.workspace_path,
                tone,
                note: row.map(|r| r.note.clone()).unwrap_or_default(),
            });
            if recent.len() >= 3 && tone != "turn" {
                continue;
            }
            let (_, unit, ago) = crate::chat::timeline(s.updated_ms);
            let item = RecentRow {
                id: s.id.as_str().into(),
                title: s.title.as_str().into(),
                agent: s
                    .agents_used
                    .last()
                    .map(|id| self.agent_name(id))
                    .unwrap_or_default()
                    .into(),
                project: s
                    .workspace_path
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .into(),
                tone: tone.into(),
                note: row.map(|r| r.note.as_str()).unwrap_or_default().into(),
                ago_unit: unit.into(),
                ago_n: ago,
                minutes: ModelRc::from(
                    row.map_or_else(|| vec![0; 30], |r| r.cells(stamp))
                        .as_slice(),
                ),
            };
            if tone == "turn" {
                requests.push(item.clone());
            }
            if recent.len() < 3 {
                recent.push(item);
            }
        }
        drop(rows);
        let places = self.window.global::<crate::ui::Look>().get_crew_count();
        super::crew::publish(crew, usize::try_from(places).unwrap_or(3));
        ui.set_working(working);
        ui.set_your_turn(waiting);
        ui.set_doing(doing);
        ui.set_recents(ModelRc::from(recent.as_slice()));
        ui.set_requests(ModelRc::from(requests.as_slice()));
        ui.set_tick(ui.get_tick().wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, Elsewhere, TurnStatus};

    #[test]
    fn a_session_without_a_chat_works_asks_and_ends() {
        let mut a = Activity::default();
        a.elsewhere(&Elsewhere::Started);
        a.elsewhere(&Elsewhere::Step {
            title: "Edit src/q.rs".into(),
            new: true,
        });
        assert_eq!(
            (a.tone(), a.steps, a.note.as_str()),
            ("run", 1, "Edit src/q.rs")
        );
        a.elsewhere(&Elsewhere::Asks("Run tests".into()));
        assert_eq!(a.tone(), "turn");
        a.elsewhere(&Elsewhere::Answered);
        assert_eq!(a.tone(), "run");
        a.elsewhere(&Elsewhere::Ended(Some(TurnStatus::Done)));
        assert_eq!(a.tone(), "ok");
    }

    #[test]
    fn activity_cells_expire_and_permission_wins() {
        let mut a = Activity {
            running: true,
            ..Activity::default()
        };
        a.mark(100);
        a.waiting.insert(7);
        assert_eq!(a.tone(), "turn");
        assert_eq!(a.cells(101)[28..], [1, 3]);
        a.waiting.clear();
        assert_eq!(a.cells(130)[0], 0);
        assert_eq!(a.cells(130)[29], 2);
    }
}
