//! The crew: which sessions stand on the stage (`crate::crew`) and what they say. The lines are written here from what
//! the sessions do; no model is asked.

use crate::crew::{Kind, Line, Member, Motion};

pub(super) struct Actor<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub agent: String,
    /// Workspace folder; sessions with the same one talk to each other.
    pub place: &'a str,
    /// The tones of `ShellUi.tone`.
    pub tone: &'static str,
    /// Its last step.
    pub note: String,
}

fn rank(tone: &str) -> u8 {
    match tone {
        "turn" => 0,
        "run" => 1,
        "bad" => 2,
        "ok" => 3,
        _ => 4,
    }
}

/// The sessions on the stage, `places` at most: those that work or wait, the busiest first in. While nothing goes on,
/// the newest session of each agent. In a fixed order, so that who talks to whom stays the same. `all` comes newest
/// first.
fn cast(mut all: Vec<Actor<'_>>, places: usize) -> Vec<Actor<'_>> {
    if all.iter().any(|a| !a.tone.is_empty()) {
        all.retain(|a| !a.tone.is_empty());
        all.sort_by_key(|a| rank(a.tone));
    } else {
        let mut seen = Vec::new();
        all.retain(|a| {
            let kind = Kind::of(&a.agent);
            let new = !seen.contains(&kind);
            seen.push(kind);
            new
        });
    }
    all.truncate(places);
    all.sort_by(|a, b| a.id.cmp(b.id));
    all
}

/// The file a step names ("Edit src/queue.rs" gives "queue.rs").
fn file_of(note: &str) -> Option<&str> {
    note.split(|c: char| c.is_whitespace() || "/\\`'\"(),:;".contains(c))
        .rfind(|word| {
            word.rsplit_once('.').is_some_and(|(stem, ext)| {
                !stem.is_empty()
                    && (1..=5).contains(&ext.len())
                    && ext.starts_with(|c: char| c.is_ascii_alphabetic())
                    && ext.chars().all(|c| c.is_ascii_alphanumeric())
            })
        })
}

fn working(note: &str) -> String {
    if note.is_empty() {
        "Thinking about it.".into()
    } else {
        note.to_owned()
    }
}

/// What they say, in turn. Two that work in one project talk to each other.
fn talk(cast: &[Actor<'_>]) -> Vec<Line> {
    let mut lines = Vec::new();
    for (i, a) in cast.iter().enumerate() {
        let before = cast[..i].iter().rev().find(|b| {
            a.tone == "run" && b.tone == "run" && !a.place.is_empty() && a.place == b.place
        });
        let text = match a.tone {
            "turn" if a.note.is_empty() => "Your turn. I need an answer.".into(),
            "turn" => format!("Your turn: {}", a.note),
            "bad" => "That one failed. Have a look?".into(),
            "ok" => "Done. Come and check it.".into(),
            "run" => match before {
                Some(b) => match (file_of(&a.note), file_of(&b.note)) {
                    (Some(mine), Some(theirs)) if mine == theirs => {
                        format!("Hey {}, I'm in {mine} too. Who goes first?", b.agent)
                    }
                    _ => format!("You do that, {}. Me: {}", b.agent, working(&a.note)),
                },
                None => working(&a.note),
            },
            _ => continue,
        };
        lines.push(Line {
            who: a.id.into(),
            to: before.map(|b| b.id.into()),
            text,
        });
    }
    if let (true, Some(first)) = (lines.is_empty(), cast.first()) {
        lines.push(Line {
            who: first.id.into(),
            to: None,
            text: "Zzz. Nobody is working right now.".into(),
        });
    }
    lines
}

pub(super) fn publish(mut all: Vec<Actor<'_>>, places: usize) {
    all.retain(|a| crate::crew::shown(Kind::of(&a.agent)));
    let cast = cast(all, places);
    let lines = talk(&cast);
    let members = cast
        .into_iter()
        .map(|a| Member {
            id: a.id.into(),
            title: a.title.into(),
            agent: a.agent,
            tone: a.tone,
            doing: Motion::of_step(&a.note),
        })
        .collect();
    crate::crew::publish(members, lines);
}

#[cfg(test)]
mod tests {
    use super::{cast, file_of, talk, Actor};

    fn actor(
        id: &'static str,
        place: &'static str,
        tone: &'static str,
        note: &str,
    ) -> Actor<'static> {
        Actor {
            id,
            title: id,
            agent: id.into(),
            place,
            tone,
            note: note.into(),
        }
    }

    #[test]
    fn finds_the_file_a_step_names() {
        assert_eq!(file_of("Edit `src/queue.rs`"), Some("queue.rs"));
        assert_eq!(file_of("Read D:\\a\\app.slint (1-20)"), Some("app.slint"));
        assert_eq!(file_of("Running 1.18 tests..."), None);
    }

    #[test]
    fn same_file_in_one_project_is_an_argument() {
        let same = [
            actor("a", "/p", "run", "Edit x/q.rs"),
            actor("b", "/p", "run", "Read q.rs"),
        ];
        assert_eq!(
            talk(&same)[1].text,
            "Hey a, I'm in q.rs too. Who goes first?"
        );
        let apart = [
            actor("a", "/p", "run", "Edit x/q.rs"),
            actor("b", "/other", "run", "Read q.rs"),
        ];
        assert_eq!(talk(&apart)[1].text, "Read q.rs");
        assert_eq!(talk(&same)[1].to.as_deref(), Some("a"));
        assert_eq!(talk(&apart)[1].to, None);
    }

    #[test]
    fn busy_sessions_have_the_stage_for_themselves() {
        let all = vec![
            actor("d", "", "", ""),
            actor("c", "", "run", ""),
            actor("b", "", "ok", ""),
            actor("a", "", "turn", ""),
        ];
        let ids: Vec<_> = cast(all, 2).iter().map(|a| a.id).collect();
        assert_eq!(ids, ["a", "c"]);
    }

    #[test]
    fn idle_sessions_send_one_per_agent() {
        let mut all = vec![
            actor("a", "", "", ""),
            actor("b", "", "", ""),
            actor("c", "", "", ""),
        ];
        for (a, name) in all.iter_mut().zip(["Claude Code", "Codex", "Claude 2"]) {
            a.agent = name.into();
        }
        let ids: Vec<_> = cast(all, 3).iter().map(|a| a.id).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn all_asleep_says_so_once() {
        assert_eq!(
            talk(&[actor("a", "", "", ""), actor("b", "", "", "")]).len(),
            1
        );
        assert_eq!(talk(&[]), Vec::new());
    }
}
