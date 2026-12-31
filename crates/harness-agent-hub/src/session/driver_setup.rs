use super::{
    brief, json, store, AcpConnection, ActorMsg, ActorTx, AgentErrorInfo, AgentId, Arc, HubCtx,
    Prefs, Ready, RouteSink, TurnId, Value,
};

/// Takes the turn's efore snapshot and stores it (never fails the turn: errors are recorded).
pub(super) async fn take_before_snapshot(ctx: &Arc<HubCtx>, turn_id: &TurnId, workspace: &str) {
    let tmp = ctx.config.home.join("tmp");
    let result = crate::snapshot::take(&tmp, std::path::Path::new(workspace)).await;
    let (tree, error) = match result {
        Ok(Some(tree)) => (Some(tree), None),
        Ok(None) => (None, Some("workspace is not a git repository".to_owned())),
        Err(error) => {
            tracing::warn!(turn = %turn_id, %error, "turn snapshot (before) failed");
            (None, Some(error))
        }
    };
    let turn_id = turn_id.clone();
    if let Err(error) = ctx
        .store
        .run(move |c| store::set_snapshot_before(c, &turn_id, tree.as_deref(), error.as_deref()))
        .await
    {
        tracing::warn!(%error, "storing turn snapshot failed");
    }
}

/// Takes the turn's fter snapshot when a efore exists.
pub(super) async fn take_after_snapshot(ctx: &Arc<HubCtx>, turn_id: &TurnId, workspace: &str) {
    let lookup = turn_id.clone();
    let before = ctx
        .store
        .run(move |c| store::load_snapshot(c, &lookup))
        .await
        .ok()
        .flatten()
        .and_then(|row| row.before_tree);
    if before.is_none() {
        return;
    }
    let tmp = ctx.config.home.join("tmp");
    let (tree, error) = match crate::snapshot::take(&tmp, std::path::Path::new(workspace)).await {
        Ok(tree) => (tree, None),
        Err(error) => {
            tracing::warn!(turn = %turn_id, %error, "turn snapshot (after) failed");
            (None, Some(error))
        }
    };
    let turn_id = turn_id.clone();
    if let Err(error) = ctx
        .store
        .run(move |c| store::set_snapshot_after(c, &turn_id, tree.as_deref(), error.as_deref()))
        .await
    {
        tracing::warn!(%error, "storing turn snapshot failed");
    }
}

/// What the driver needs to bring a native session to the session's choices.
pub(super) struct PrefPlan {
    pub(super) own: Prefs,
    pub(super) defaults: Option<harness_core_api::AgentDefaults>,
    pub(super) applied: Option<Prefs>,
}

/// JSON-RPC `invalid_params`.
const INVALID_PARAMS: i64 = -32602;

/// Appends one line to `<home>/logs/agent-sessions.log`: Harness has no log subscriber, so a native session
/// that would not load was invisible. No prompt text or secrets, only ids and the agent's error message.
fn note_load_failure(ctx: &HubCtx, agent: &AgentId, native: &str, what: &str) {
    use std::io::Write as _;
    let dir = ctx.config.home.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let at = crate::util::now_ms();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("agent-sessions.log"))
    {
        let _ = writeln!(file, "{at} {agent} session/load {native}: {what}");
    }
    tracing::warn!(%agent, native, what, "native session did not load");
}

/// `params` with the brief as the agent's system prompt, when it takes one.
fn with_system(params: &Value, system: Option<&Value>) -> Value {
    let mut params = params.clone();
    if let Some(system) = system {
        params["systemPrompt"] = system.clone();
    }
    params
}

/// `session/load` of `native`, tried twice (not again when the agent exited); each failure is noted. The second
/// try goes without the system prompt: Codex refuses to change the one of a session it still has open, and the
/// conversation counts more. Returns the result and whether the agent has the system prompt.
async fn load(
    ctx: &HubCtx,
    connection: &AcpConnection,
    agent: &AgentId,
    native: &str,
    params: &Value,
    system: Option<&Value>,
) -> Option<(Value, bool)> {
    for attempt in 0..2 {
        let system = system.filter(|_| attempt == 0);
        let params = with_system(params, system);
        match connection.call("session/load", params).await {
            Ok(result) => return Some((result, system.is_some())),
            Err(error) => {
                note_load_failure(ctx, agent, native, &error.info().message);
                if attempt == 1 || error.code == crate::acp::RpcError::EXITED {
                    return None;
                }
            }
        }
    }
    None
}

/// `session/new`: the native id, the result and whether the agent has the system prompt. An agent that calls
/// the system prompt invalid gets the session without it.
async fn start(
    connection: &AcpConnection,
    params: &Value,
    system: Option<&Value>,
) -> Result<(String, Value, bool), AgentErrorInfo> {
    let mut told = system.is_some();
    let mut answer = connection
        .call("session/new", with_system(params, system))
        .await;
    if told && matches!(&answer, Err(error) if error.code == INVALID_PARAMS) {
        told = false;
        answer = connection.call("session/new", params.clone()).await;
    }
    let result = answer.map_err(|error| error.info())?;
    let Some(native) = result.get("sessionId").and_then(Value::as_str) else {
        return Err(plain_error("session/new returned no sessionId".into()));
    };
    Ok((native.to_owned(), result, told))
}

fn plain_error(message: String) -> AgentErrorInfo {
    AgentErrorInfo {
        code: None,
        message,
        data: None,
    }
}

/// Acquires the agent process and establishes the native session (new, reused or loaded).
#[allow(clippy::too_many_arguments)]
pub(super) async fn drive_setup(
    ctx: &Arc<HubCtx>,
    tx: &ActorTx,
    agent: &AgentId,
    handle: Option<(String, Option<u64>)>,
    cwd: &str,
    plan: PrefPlan,
    session: &harness_core_api::SessionId,
    code_mode: bool,
) -> Result<Ready, AgentErrorInfo> {
    let connection = ctx
        .pool
        .acquire(agent, code_mode)
        .await
        .map_err(plain_error)?;
    let sink: RouteSink = {
        let tx = tx.clone();
        Arc::new(move |inbound| {
            let _ = tx.send(ActorMsg::Inbound(inbound));
        })
    };
    let mcp_servers = ctx
        .mcp_servers(agent, cwd, connection.mcp_capabilities(), session)
        .await;
    log_mcp_servers(agent, &mcp_servers);
    let live = matches!(&handle, Some((_, g)) if *g == Some(connection.generation()));
    // What the agent is told about Harness once per session; a session it still has open knows it already.
    let brief = if live {
        None
    } else {
        Some(brief::text(ctx, agent, session, cwd).await)
    };
    let system = brief
        .as_deref()
        .filter(|_| connection.supports_system_prompt())
        .map(brief::system_prompt);
    // The agent has the brief: as its system prompt or, in a session that goes on, from its first message.
    let mut told = system.is_none();
    // (native, fresh, advertisement, choices already in effect)
    let mut established: Option<(String, bool, Option<Value>, Prefs)> = None;
    // The agent's earlier session when it could not be loaded: the new one is asked to carry it on.
    let mut lost: Option<String> = None;
    if let Some((native, generation)) = handle {
        if generation == Some(connection.generation()) {
            connection.register_route(&native, sink.clone());
            let applied = plan.applied.clone().unwrap_or_default();
            established = Some((native, false, None, applied));
        } else if connection.supports_load() {
            // 修复：重启后 session/load 失败时原来静默新建一个空会话（自定义提供商“全忘了”），错误也被丢掉。
            // 现在记录错误、重试一次；仍失败则在 session/new 里带上旧会话 id，让代理接着用旧的对话。
            let params = json!({"sessionId": native, "cwd": cwd, "mcpServers": mcp_servers});
            match load(ctx, &connection, agent, &native, &params, system.as_ref()).await {
                Some((result, taken)) => {
                    told |= taken;
                    // Route only after the load response: replayed history is dropped (spec §7).
                    connection.register_route(&native, sink.clone());
                    established = Some((native, false, Some(result), Prefs::default()));
                }
                None => lost = Some(native),
            }
        }
    }
    let mut new_params = json!({"cwd": cwd, "mcpServers": mcp_servers});
    if let Some(old) = &lost {
        new_params["_meta"] = json!({"harness": {"resumeFrom": old}});
    }
    let (native, fresh, advertised, applied) = match established {
        Some(found) => found,
        None => match start(&connection, &new_params, system.as_ref()).await {
            Ok((native, result, taken)) => {
                connection.register_route(&native, sink);
                // An agent that carried the old conversation on is not fresh: no seed of earlier turns.
                let resumed = result
                    .pointer("/_meta/harness/resumed")
                    .and_then(Value::as_bool)
                    == Some(true);
                if let Some(old) = &lost {
                    let outcome = if resumed { "resumed" } else { "started empty" };
                    note_load_failure(ctx, agent, old, &format!("new session {native} {outcome}"));
                }
                told = taken || resumed;
                (native, !resumed, Some(result), Prefs::default())
            }
            Err(error) => {
                ctx.pool.release(agent, connection.generation()).await;
                return Err(error);
            }
        },
    };
    // Defaults only for a fresh native session; a loaded one keeps its state except its mode and own choices.
    let target = if fresh {
        plan.own.over_defaults(plan.defaults.as_ref())
    } else {
        plan.own.over_default_mode(plan.defaults.as_ref(), &applied)
    };
    let strict_mode = crate::codex_delegate::is_codex(ctx, agent);
    let applied = match apply_prefs(&connection, &native, &target, applied, strict_mode).await {
        Ok(applied) => applied,
        Err(error) => {
            // Keep the fresh mode list so the UI does not keep offering the mode that was just refused.
            if let Some(result) = &advertised {
                ctx.record_advertised(agent, |a| a.merge_response(result))
                    .await;
            }
            ctx.pool.release(agent, connection.generation()).await;
            return Err(error);
        }
    };
    Ok(Ready {
        agent: agent.clone(),
        connection,
        native,
        fresh,
        advertised,
        applied,
        brief: brief.filter(|_| !told),
    })
}

/// 修复（issue #4）：每个 MCP 服务器的工具定义都会进每次请求，记录下来便于核对上下文开销。
fn log_mcp_servers(agent: &AgentId, mcp_servers: &Value) {
    let names: Vec<&str> = mcp_servers
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|s| s.get("name").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    tracing::info!(agent = %agent.as_str(), servers = ?names, "MCP servers for agent session");
}

/// Sends the set calls that bring the native session from `applied` to `target`, awaiting each before the
/// prompt is sent. A refused call is logged and stays pending (retried before the next turn).
async fn apply_prefs(
    connection: &Arc<AcpConnection>,
    native: &str,
    target: &Prefs,
    mut applied: Prefs,
    strict_mode: bool,
) -> Result<Prefs, AgentErrorInfo> {
    for (method, params) in target.calls_from(&applied, native) {
        match connection.call(method, params.clone()).await {
            Ok(_) => {
                if let Some(mode) = params.get("modeId").and_then(Value::as_str) {
                    applied.mode = Some(mode.to_owned());
                } else if let Some(model) = params.get("modelId").and_then(Value::as_str) {
                    applied.model = Some(model.to_owned());
                } else if let (Some(id), Some(value)) = (
                    params.get("configId").and_then(Value::as_str),
                    params.get("value").and_then(Value::as_str),
                ) {
                    applied.config.insert(id.to_owned(), value.to_owned());
                }
            }
            Err(error) => {
                if strict_mode && method == "session/set_mode" {
                    return Err(AgentErrorInfo {
                        code: Some(error.code),
                        message: format!(
                            "Codex refused the requested permission mode: {}",
                            error.message
                        ),
                        data: error.data,
                    });
                }
                // Newer agents (Claude Code ACP) list their models only as the `model` config option.
                if let Some(model) = params.get("modelId").and_then(Value::as_str) {
                    let retry = json!({"sessionId": native, "configId": "model", "value": model});
                    if connection
                        .call("session/set_config_option", retry)
                        .await
                        .is_ok()
                    {
                        applied.model = Some(model.to_owned());
                        continue;
                    }
                }
                tracing::warn!(method, code = error.code, message = %error.message, "agent refused option");
            }
        }
    }
    Ok(applied)
}
