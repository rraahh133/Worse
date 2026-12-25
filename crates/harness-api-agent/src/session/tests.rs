#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn a_headless_run_hears_which_files_of_its_task_are_missing() {
    let dir = std::env::temp_dir().join(format!("harness-nudge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.csv"), "").unwrap();
    let mut session = Session::new(dir.to_string_lossy().into_owned(), Vec::new());
    UNATTENDED.clone_into(&mut session.mode);
    // Notes on the first answer stand behind the task: what they name was not asked for.
    let task = "Write a.csv, b.csv and d.csv.\n\n[Harness] Your notes on this so far: c.csv";
    let arguments = json!({"command": "date > /srv/d.csv"}).to_string();
    session.messages = vec![
        json!({"role": "user", "content": task}),
        json!({"role": "assistant", "content": "", "tool_calls": [
            {"id": "1", "type": "function", "function": {"name": "run_command", "arguments": arguments}}
        ]}),
        json!({"role": "tool", "tool_call_id": "1", "content": "ok"}),
    ];
    let last = |session: &Session| session.messages[2]["content"].as_str().unwrap().to_owned();
    session.nudge();
    assert_eq!(last(&session), "ok");
    session.clock.look_now();
    session.nudge();
    let note = last(&session);
    assert!(
        note.starts_with("ok\n\n[Harness] 0 min") && note.contains("do not exist yet: b.csv. "),
        "{note}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
