use super::{
    known_cli, npm_command, resolve_program, AdapterInstallResult, AdapterInstallStatus, AgentId,
    ApiError, ApiResult, Availability, EventKind, GhSetup, HashSet, Hub, SetupAgent, SetupState,
    SetupStatus, NPM_STEPS,
};

impl Hub {
    pub(crate) fn do_setup_status(&self) -> SetupStatus {
        let mut agents: Vec<SetupAgent> = Vec::new();
        let mut seen = HashSet::new();
        let live = self.ctx.live();
        for spec in &live.config.agents {
            let Some(known) = known_cli(&spec.program) else {
                continue;
            };
            if !seen.insert(known.program) {
                continue;
            }
            let cli_path = resolve_program(known.cli).map(|p| p.to_string_lossy().into_owned());
            let state = match spec.probe() {
                Availability::Available { .. } => SetupState::Ready,
                Availability::AdapterMissing { .. } => SetupState::AdapterMissing,
                Availability::NotInstalled { .. } => SetupState::CliMissing,
            };
            agents.push(SetupAgent {
                agent: spec.id.clone(),
                display_name: spec.display_name.clone(),
                cli: known.cli.to_owned(),
                cli_path,
                package: known.package.map(str::to_owned),
                state,
            });
        }
        SetupStatus {
            npm_path: npm_command().map(|p| p.to_string_lossy().into_owned()),
            npm_steps: NPM_STEPS.to_owned(),
            agents,
            gh: crate::gh::resolve_gh().map_or_else(GhSetup::default, |(path, bundled)| GhSetup {
                path: Some(path.to_string_lossy().into_owned()),
                bundled,
            }),
        }
    }

    pub(crate) async fn do_install_gh(&self) -> ApiResult<()> {
        let agent = AgentId::new("gh");
        let package = "cli/cli";
        if crate::gh::resolve_gh().is_some() {
            self.install_event(
                &agent,
                package,
                AdapterInstallStatus::Succeeded,
                None,
                Some("GitHub CLI is already installed".to_owned()),
            );
            return Ok(());
        }
        let Some(_guard) = crate::gh::InstallGuard::take() else {
            return Err(ApiError::Busy(
                "GitHub CLI is already being installed".to_owned(),
            ));
        };
        tracing::info!("gh install started");
        let result = crate::gh::install(|line| {
            self.install_event(
                &agent,
                package,
                AdapterInstallStatus::Running,
                Some(line),
                None,
            );
        })
        .await;
        match result {
            Ok(path) => {
                tracing::info!(path = %path.display(), "gh install finished");
                self.install_event(
                    &agent,
                    package,
                    AdapterInstallStatus::Succeeded,
                    None,
                    Some(format!("GitHub CLI installed at {}", path.display())),
                );
            }
            Err(message) => {
                tracing::warn!(%message, "gh install failed");
                self.install_event(
                    &agent,
                    package,
                    AdapterInstallStatus::Failed,
                    None,
                    Some(message),
                );
            }
        }
        if let Ok(mut slot) = self.inbox.gh.lock() {
            *slot = None;
        }
        self.ctx.events.emit(None, EventKind::InboxChanged);
        Ok(())
    }

    pub(crate) fn install_event(
        &self,
        agent: &AgentId,
        package: &str,
        status: AdapterInstallStatus,
        line: Option<String>,
        message: Option<String>,
    ) {
        self.ctx.events.emit(
            None,
            EventKind::AdapterInstall {
                agent: agent.clone(),
                package: package.to_owned(),
                status,
                line,
                message,
            },
        );
    }

    pub(super) fn install_done(
        &self,
        agent: &AgentId,
        package: &str,
        ok: bool,
        message: String,
    ) -> AdapterInstallResult {
        let status = if ok {
            AdapterInstallStatus::Succeeded
        } else {
            AdapterInstallStatus::Failed
        };
        self.install_event(agent, package, status, None, Some(message.clone()));
        AdapterInstallResult {
            agent: agent.clone(),
            ok,
            message,
        }
    }

    pub(crate) async fn do_install_adapter(
        &self,
        agent: AgentId,
    ) -> ApiResult<AdapterInstallResult> {
        let spec = self
            .ctx
            .specs
            .get(&agent)
            .ok_or_else(|| ApiError::NotFound(format!("agent {agent}")))?;
        let known = known_cli(&spec.program).ok_or_else(|| {
            ApiError::InvalidArgument(format!("Harness cannot install {}", spec.display_name))
        })?;
        let label = known.package.unwrap_or(known.cli);
        match spec.probe() {
            Availability::Available { .. } => {
                return Ok(AdapterInstallResult {
                    agent,
                    ok: true,
                    message: format!("{} is already installed", spec.display_name),
                })
            }
            // agy 本身就是 agent，由下面的安装处理；其他 CLI 缺失时先下载它。
            Availability::NotInstalled { .. }
                if known.package.is_some() && resolve_program(known.cli).is_none() =>
            {
                if let Err(message) = self.download_cli(&agent, label, known.cli).await {
                    return Ok(self.install_done(&agent, label, false, message));
                }
            }
            Availability::NotInstalled { .. } | Availability::AdapterMissing { .. } => {}
        }
        if !crate::managed::can_own(known) {
            let message = format!("install the `{}` CLI first", known.cli);
            return Ok(self.install_done(&agent, label, false, message));
        }
        let progress = self.progress_sink(&agent, label);
        let result = crate::managed::install_newest(&self.ctx, known, &spec, &progress).await;
        drop(progress);
        Ok(match result {
            Ok(version) => {
                let message = format!("{} {version} installed", spec.display_name);
                self.install_done(&agent, label, true, message)
            }
            Err(message) => self.install_done(&agent, label, false, message),
        })
    }
}
