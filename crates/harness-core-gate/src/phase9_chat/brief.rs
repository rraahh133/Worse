//! What every agent is told once per session (`harness_agent_hub` `session/brief.rs`): as its system prompt when
//! it takes one, else in the first message and again after a compaction; the switches in the memory settings
//! apply to the next session.

use std::time::{Duration, Instant};

use harness_agent_hub::recall::{Config, Store};
use harness_core_api::AgentRuntimeState;
use serde_json::Value;

use super::{check, create, io, run_turn, step, write, Env, EventKind, Gate, B, C, R};

const ABOUT: &str = "<harness>";
const STYLE: &str = "<harness-style>";
const RULES: &str = "<harness-work>";

/// The system prompt of the newest `event` ("new" or "load") of fake-c.
fn system_prompt(env: &Env, event: &str) -> R<Option<String>> {
    let entry = env
        .log_entries()
        .into_iter()
        .rev()
        .find(|e| e["event"] == event && e["agent"] == C)
        .ok_or(format!("fake-c logged no {event}"))?;
    Ok(entry
        .get("systemPrompt")
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// Everything fake `agent` got with the message `user`.
fn message(env: &Env, agent: &str, user: &str) -> R<String> {
    Ok(env
        .prompts(agent, user)
        .pop()
        .ok_or(format!("{agent} got no {user:?}"))?
        .join("\n"))
}

fn whole(text: &str) -> bool {
    [ABOUT, STYLE, RULES]
        .iter()
        .all(|tag| text.matches(tag).count() == 1)
}

fn none(text: &str) -> bool {
    ![ABOUT, STYLE, RULES].iter().any(|tag| text.contains(tag))
}

fn stops(gate: &Gate) -> usize {
    gate.events()
        .iter()
        .filter(|e| {
            matches!(&e.kind, EventKind::AgentRuntime { agent, state: AgentRuntimeState::Stopped, .. }
                if agent.as_str() == C)
        })
        .count()
}

/// Waits until the idle fake-c process is stopped once more than `before`.
async fn stopped(gate: &Gate, before: usize) -> R<()> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while stops(gate) <= before {
        check(Instant::now() < deadline, "fake-c was not stopped")?;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

pub(super) async fn brief(env: &Env, gate: &Gate) -> R<()> {
    // An agent that takes a system prompt: the brief is there and not in the message.
    let before = stops(gate);
    let c = create(gate, &env.workspace, C, "brief system").await?;
    run_turn(gate, &c, "brief one").await?;
    let first = system_prompt(env, "new")?.ok_or("fake-c got no system prompt")?;
    check(whole(&first), format!("system prompt: {first}"))?;
    let text = message(env, C, "brief one")?;
    check(
        none(&text) && text.contains("<harness-memory"),
        "the brief came twice, or the memory not at all",
    )?;
    // After a compaction it still has it; the memory comes again.
    run_turn(gate, &c, "[[compact]] brief two").await?;
    run_turn(gate, &c, "brief three").await?;
    let text = message(env, C, "brief three")?;
    check(
        none(&text) && text.contains("<harness-memory"),
        "after a compaction the brief came with the message",
    )?;

    // Loaded in a new process: the same system prompt again.
    stopped(gate, before).await?;
    let before = stops(gate);
    run_turn(gate, &c, "brief four").await?;
    check(
        system_prompt(env, "load")?.as_ref() == Some(&first),
        "the loaded session has another system prompt",
    )?;
    check(none(&message(env, C, "brief four")?), "brief four")?;

    // An agent that refuses to change the system prompt of an earlier session: the session is kept.
    stopped(gate, before).await?;
    let flag = env.state.join(format!("{C}.nosystem"));
    write(&flag, "")?;
    let news = |env: &Env| {
        env.log_entries()
            .iter()
            .filter(|e| e["event"] == "new" && e["agent"] == C)
            .count()
    };
    let known = news(env);
    run_turn(gate, &c, "brief five").await?;
    check(news(env) == known, "the earlier session was given up")?;
    check(
        system_prompt(env, "load")?.is_none() && whole(&message(env, C, "brief five")?),
        "without a system prompt the brief has to come with the message",
    )?;
    let refused = create(gate, &env.workspace, C, "brief refused").await?;
    run_turn(gate, &refused, "brief six").await?;
    check(
        system_prompt(env, "new")?.is_none() && whole(&message(env, C, "brief six")?),
        "a new session without a system prompt",
    )?;
    io("rm flag", std::fs::remove_file(&flag))?;

    // An agent without one: first message, then only after a compaction.
    let b = create(gate, &env.workspace, B, "brief message").await?;
    run_turn(gate, &b, "brief one").await?;
    check(whole(&message(env, B, "brief one")?), "first message")?;
    run_turn(gate, &b, "[[compact]] brief two").await?;
    let text = message(env, B, "[[compact]] brief two")?;
    check(none(&text), "the brief came with every message")?;
    run_turn(gate, &b, "brief three").await?;
    check(
        whole(&message(env, B, "brief three")?),
        "the brief is lost after a compaction",
    )?;

    // The switch applies to the next session.
    let store = Store::new(&env.home);
    let config = store.config();
    let off = Config {
        work_rules: false,
        ..config
    };
    io("memory config", store.set_config(off))?;
    let b = create(gate, &env.workspace, B, "brief off").await?;
    run_turn(gate, &b, "brief seven").await?;
    let text = message(env, B, "brief seven")?;
    io("memory config", store.set_config(config))?;
    check(
        text.contains(ABOUT) && !text.contains(RULES),
        "the rules came although they are switched off",
    )?;
    step("brief");
    Ok(())
}
