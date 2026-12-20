use super::{
    hermes, json, session, text_param, Agent, Arc, CancellationToken, Reply, Session, Value,
};

impl Agent {
    pub(super) async fn handle(&self, method: &str, params: &Value) -> Reply {
        match method {
            "initialize" => {
                self.note_client(params);
                Ok(self.initialize_result())
            }
            "_session/async_task/stop" => {
                Ok(json!({"stopped": self.jobs.stop(&text_param(params, "asyncTaskId"))}))
            }
            "session/new" => Ok(self.new_session(params).await),
            "session/load" => self.load_session(params).await,
            "session/prompt" => self.prompt(params).await,
            "_session/steering" => Ok(self.steer(params)),
            "session/set_mode" => self.set_mode(params).await,
            "session/set_model" => self.set_model(params).await,
            "_agent/refresh_models" => Ok(json!({"models": self.models_advertisement("").await})),
            _ => Err(json!({"code": -32601, "message": format!("unknown method {method}")})),
        }
    }

    pub(super) fn initialize_result(&self) -> Value {
        json!({
                "protocolVersion": 1,
                "agentCapabilities": {
                    "loadSession": true,
                    "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true},
                    "mcpCapabilities": {"http": true, "sse": false}
                },
                "authMethods": [],
                "_meta": {"steering": {"supported": true}},
                "agentInfo": {"name": "harness-api-agent", "title": self.provider.label, "version": env!("CARGO_PKG_VERSION")}
        })
    }

    /// 修复：自定义 provider 只能用配置里的一个模型；现在列出端点 `/models` 的全部模型，会话可以在模型菜单里切换。
    pub(super) async fn advertisement(&self, mode: &str, session: &str) -> Value {
        let mut out = Self::modes_advertisement(mode);
        out["models"] = self.models_advertisement(session).await;
        out
    }

    fn modes_advertisement(mode: &str) -> Value {
        json!({
            "modes": {
                "currentModeId": mode,
                "availableModes": [
                    {"id": "default", "name": "Ask", "description": "Ask before every file change and command"},
                    {"id": "acceptEdits", "name": "Accept edits", "description": "Edit files in the project without asking; commands still ask"},
                    {"id": "readOnly", "name": "Read only", "description": "Read and search only; no changes, no commands"}
                ]
            }
        })
    }

    async fn set_model(&self, params: &Value) -> Reply {
        let id = text_param(params, "sessionId");
        let model = text_param(params, "modelId");
        if !self.models().await.contains(&model) {
            return Err(json!({"code": -32602, "message": format!("unknown model {model}")}));
        }
        let Some(session) = self.session(&id) else {
            return Err(json!({"code": -32002, "message": format!("session {id} not found")}));
        };
        let mut s = session.lock().await;
        s.model = (model != self.provider.model).then(|| model.clone());
        self.pick_model(&id, s.model.clone());
        s.persist(self.provider.state_dir.as_deref(), &id).await;
        Ok(json!({}))
    }

    pub(super) async fn new_session(&self, params: &Value) -> Value {
        let id = format!("api-{}", uuid::Uuid::new_v4().simple());
        let mcp = params
            .get("mcpServers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // 修复：hub 加载旧会话失败时会带上旧 id（_meta.harness.resumeFrom）；能读到就接着用旧的对话，
        // 不再从零开始（“重启后全忘了”）。
        let old = params
            .pointer("/_meta/harness/resumeFrom")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let resumed = if old.is_empty() {
            None
        } else {
            Session::restore(self.provider.state_dir.as_deref(), old, mcp.clone()).await
        };
        let carried = resumed.is_some();
        let session = resumed.unwrap_or_else(|| Session::new(text_param(params, "cwd"), mcp));
        let mut result = self.advertisement(&session.mode, &id).await;
        if carried {
            result["_meta"] = json!({"harness": {"resumed": true}});
        }
        if hermes::is_gateway(self).await {
            // A gateway decides approvals by its own rules: Harness's modes do not apply.
            result["modes"] = json!({"currentModeId": "default", "availableModes": []});
        }
        session
            .persist(self.provider.state_dir.as_deref(), &id)
            .await;
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(id.clone(), Arc::new(tokio::sync::Mutex::new(session)));
        }
        result["sessionId"] = json!(id);
        result
    }

    pub(super) async fn load_session(&self, params: &Value) -> Reply {
        let id = text_param(params, "sessionId");
        let mcp = params
            .get("mcpServers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let loaded = if let Some(existing) = self.session(&id) {
            let mut s = existing.lock().await;
            s.set_mcp(mcp);
            (s.transcript(), s.mode.clone(), s.model.clone())
        } else {
            let Some(session) =
                Session::restore(self.provider.state_dir.as_deref(), &id, mcp).await
            else {
                return Err(json!({"code": -32002, "message": format!("session {id} not found")}));
            };
            let out = (
                session.transcript(),
                session.mode.clone(),
                session.model.clone(),
            );
            if let Ok(mut sessions) = self.sessions.lock() {
                sessions.insert(id.clone(), Arc::new(tokio::sync::Mutex::new(session)));
            }
            out
        };
        let (transcript, mode, model) = loaded;
        self.pick_model(&id, model);
        let gateway = hermes::is_gateway(self).await;
        // ACP: replay the conversation as updates before answering.
        for (user, text) in transcript {
            let kind = if user {
                "user_message_chunk"
            } else {
                "agent_message_chunk"
            };
            self.update(
                &id,
                &json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}),
            );
        }
        let mut result = self.advertisement(&mode, &id).await;
        if gateway {
            result["modes"] = json!({"currentModeId": "default", "availableModes": []});
        }
        Ok(result)
    }

    pub(super) async fn set_mode(&self, params: &Value) -> Reply {
        let id = text_param(params, "sessionId");
        let mode = text_param(params, "modeId");
        if !matches!(mode.as_str(), "default" | "acceptEdits" | "readOnly") {
            return Err(json!({"code": -32602, "message": format!("invalid mode {mode}")}));
        }
        let Some(session) = self.session(&id) else {
            return Err(json!({"code": -32002, "message": format!("session {id} not found")}));
        };
        {
            let mut s = session.lock().await;
            s.mode.clone_from(&mode);
            s.persist(self.provider.state_dir.as_deref(), &id).await;
        }
        self.update(
            &id,
            &json!({"sessionUpdate": "current_mode_update", "currentModeId": mode}),
        );
        Ok(json!({}))
    }

    pub(super) async fn prompt(&self, params: &Value) -> Reply {
        let id = text_param(params, "sessionId");
        // A session this process has not loaded yet (e.g. after a restart of the agent): read it from disk.
        if self.session(&id).is_none() {
            if let Some(restored) =
                Session::restore(self.provider.state_dir.as_deref(), &id, Vec::new()).await
            {
                if let Ok(mut sessions) = self.sessions.lock() {
                    sessions
                        .entry(id.clone())
                        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(restored)));
                }
            }
        }
        let Some(session) = self.session(&id) else {
            return Err(json!({"code": -32002, "message": format!("session {id} not found")}));
        };
        let user = session::prompt_content(params.get("prompt"));
        let token = CancellationToken::new();
        if let Ok(mut map) = self.cancels.lock() {
            map.insert(id.clone(), token.clone());
        }
        let mut s = session.lock().await;
        let result = if hermes::is_gateway(self).await {
            hermes::run_turn(self, &id, &mut s, user, &token).await
        } else {
            session::run_turn(self, &id, &mut s, user, &token).await
        };
        self.close_steers(&id);
        s.persist(self.provider.state_dir.as_deref(), &id).await;
        drop(s);
        if let Ok(mut map) = self.cancels.lock() {
            map.remove(&id);
        }
        result
    }
}
