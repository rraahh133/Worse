//! Antigravity account operations on the hub, one at a time. Each account is an isolated agy profile
//! ([`crate::agy_profile`]): signing in runs agy's Google login inside that profile, nothing is swapped and the
//! user's own agy login is never read.

use std::collections::HashSet;
use std::sync::Arc;

use harness_agent_config::AgentKind;
use harness_core_api::{AgentId, AgyAccountOp, AgyAccounts, ApiError, ApiResult, QuotaState};

use crate::agy_accounts::{self as accounts, AgyFile};
use crate::agy_agents::{agent_of, BASE_AGY};
use crate::agy_profile;
use crate::hub::HubCtx;
use crate::util::now_ms;

#[derive(Default)]
pub(crate) struct AgyState {
    pub(crate) lock: tokio::sync::Mutex<()>,
    exhausted: std::sync::Mutex<HashSet<String>>,
}

impl AgyState {
    fn exhausted(&self) -> HashSet<String> {
        self.exhausted.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn mark(&self, id: &str, on: bool) {
        if let Ok(mut set) = self.exhausted.lock() {
            if on {
                set.insert(id.to_owned());
            } else {
                set.remove(id);
            }
        }
    }
}

pub(crate) fn is_agy(ctx: &HubCtx, agent: &AgentId) -> bool {
    agent.as_str() == BASE_AGY || ctx.live().config.agent_kinds.get(agent) == Some(&AgentKind::Agy)
}

fn render(ctx: &HubCtx, file: &AgyFile) -> AgyAccounts {
    accounts::view(&ctx.config.home, file, &ctx.agy.exhausted())
}

async fn clear_quota(ctx: &HubCtx, id: &str) {
    ctx.agy.mark(id, false);
    ctx.set_quota(&agent_of(id), QuotaState::Ok).await;
}

/// Runs one account operation and answers with the fresh list.
pub(crate) async fn run(ctx: &Arc<HubCtx>, op: AgyAccountOp) -> ApiResult<AgyAccounts> {
    let _guard = ctx.agy.lock.lock().await;
    let home = ctx.config.home.clone();
    let mut file = accounts::load(&home).await?;
    let before = file.clone();
    match op {
        AgyAccountOp::List | AgyAccountOp::FinishSignIn => {}
        AgyAccountOp::Add { name } => {
            let id = file
                .add(&name, now_ms())
                .map_err(ApiError::InvalidArgument)?;
            agy_profile::prepare(&home, &id);
        }
        // Default 账号属于内置 agy：删除只表示登出（删掉它 profile 里的登录文件）。
        AgyAccountOp::Remove { id } if id == agy_profile::DEFAULT => {
            ctx.pool.stop_agent(&agent_of(&id)).await;
            agy_profile::sign_out(&home, &id)
                .map_err(|e| ApiError::Storage(format!("sign out: {e}")))?;
        }
        AgyAccountOp::Remove { id } => {
            file.remove(&id).map_err(ApiError::InvalidArgument)?;
            ctx.pool.stop_agent(&agent_of(&id)).await;
            ctx.agy.mark(&id, false);
            let profile = agy_profile::dir(&home, &id);
            if let Err(error) = tokio::fs::remove_dir_all(&profile).await {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(%error, "agy profile not deleted");
                }
            }
        }
        AgyAccountOp::SetOrder { order } => file.set_order(order),
        AgyAccountOp::SignIn { id } => {
            file.require(&id).map_err(ApiError::InvalidArgument)?;
            sign_in(ctx, &id).await?;
            clear_quota(ctx, &id).await;
        }
        AgyAccountOp::Use { id } => {
            file.require(&id).map_err(ApiError::InvalidArgument)?;
            file.active = Some(id.clone());
            clear_quota(ctx, &id).await;
        }
        AgyAccountOp::Import { .. } => {
            return Err(ApiError::InvalidArgument(
                "Harness no longer imports your own agy login. Add an account and press Sign in instead."
                    .into(),
            ));
        }
    }
    if file != before {
        accounts::save(&home, &file).await?;
        // 账号增删后立即重建 agent 列表，无需重启 Harness。
        ctx.reload_agents().await;
    }
    Ok(render(ctx, &file))
}

/// Google sign-in of account `id` inside its own profile; its agent is stopped first so only one agy process
/// uses the profile's login file.
async fn sign_in(ctx: &Arc<HubCtx>, id: &str) -> ApiResult<()> {
    let base = ctx
        .specs
        .get(&AgentId::new(BASE_AGY))
        .ok_or_else(|| ApiError::AgentUnavailable("Antigravity (agy) is not set up".into()))?;
    // 登录页空白的版本：先装 Harness 自己的最新版；装不了时 sign_in 会说明要更新。
    if let Some(program) = crate::agents::resolve_program(&base.program) {
        if agy_profile::blank_page(&agy_profile::version_of(&program).await) {
            if let Some(known) = crate::setup::known_cli("agy") {
                let result =
                    crate::managed::install_newest(ctx, known, &base, &|_: String| {}).await;
                if let Err(error) = result {
                    tracing::warn!(%error, "agy not updated before the sign-in");
                }
            }
        }
    }
    ctx.pool.stop_agent(&agent_of(id)).await;
    agy_profile::sign_in(&ctx.config.home, id, &base.program, &base.args)
        .await
        .map_err(ApiError::AgentUnavailable)
}
