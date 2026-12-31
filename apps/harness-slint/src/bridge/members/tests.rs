use super::*;
use harness_core_api::{MemberChat, SessionId};

fn book() -> Book {
    Book {
        roster: crate::core::demo_roster(),
        ..Book::default()
    }
}

#[test]
fn the_leader_is_not_in_the_list_and_an_unnamed_member_has_its_agents_name() {
    let agents = vec![("codex".to_owned(), "Codex".to_owned(), true)];
    let (personal, team) = rows(&book(), &agents);
    assert_eq!(personal.len(), 2);
    assert_eq!(personal[0].session, "ui-check-05");
    assert_eq!(personal[1].note, "Codex");
    let names: Vec<_> = team.iter().map(|r| r.name.to_string()).collect();
    assert_eq!(names, ["Second pair of eyes", "Codex"]);
}

#[test]
fn a_member_at_work_shows_its_task() {
    let mut book = book();
    book.roster.members.chats.push(MemberChat {
        member: team_member("codex"),
        session_id: SessionId::new("kid"),
        task: true,
    });
    let (_, team) = rows(&book, &[]);
    assert_eq!(
        (team[0].task.as_str(), team[0].task_tone.as_str()),
        ("kid", "")
    );
    book.tasks.push(Task {
        session: "kid".into(),
        tone: "run",
        title: "Review the queue".into(),
    });
    let (_, team) = rows(&book, &[]);
    assert_eq!(team[0].task_tone, "run");
    assert_eq!(team[0].note, "Review the queue");
    assert_eq!(team[1].task_tone, "");
}
