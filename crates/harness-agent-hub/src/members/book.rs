//! `MemberBook` for the hub: the list, saving and removing personal agents, and opening a member's chat.

use harness_core_api::{
    personal_member, ApiError, ApiResult, BoxFuture, CreateSession, EventKind, HarnessCore,
    MemberBook, MemberChat, MemberRef, Members, PersonalAgent, SessionSummary, MAX_MEMBER_NAME,
    MAX_ORCHESTRA_INSTRUCTIONS, MAX_PERSONAL_AGENTS,
};

use super::{live, mark_changed, read, write, Identity, Links, CHATS, PERSONAL, TASKS};
use crate::hub::Hub;
use crate::store;
use crate::util::new_id;

impl Hub {
    async fn do_members(&self) -> ApiResult<Members> {
        self.check_open()?;
        Ok(self
            .ctx
            .store
            .run(|c| {
                let mut chats = Vec::new();
                for (key, task) in [(CHATS, false), (TASKS, true)] {
                    for (member, session_id) in read::<Links>(c, key)? {
                        if live(c, &session_id)?.is_some() {
                            chats.push(MemberChat {
                                member,
                                session_id,
                                task,
                            });
                        }
                    }
                }
                Ok(Members {
                    personal: read(c, PERSONAL)?,
                    chats,
                })
            })
            .await?)
    }

    async fn do_save_personal(&self, mut agent: PersonalAgent) -> ApiResult<PersonalAgent> {
        self.check_open()?;
        let invalid = |text: String| Err(ApiError::InvalidArgument(text));
        agent.name = agent.name.trim().to_owned();
        agent.instructions = agent.instructions.trim().to_owned();
        if agent.name.is_empty() {
            return invalid("give the agent a name".into());
        }
        if agent.name.chars().count() > MAX_MEMBER_NAME {
            return invalid(format!("names are limited to {MAX_MEMBER_NAME} characters"));
        }
        if agent.instructions.chars().count() > MAX_ORCHESTRA_INSTRUCTIONS {
            return invalid(format!(
                "instructions are limited to {MAX_ORCHESTRA_INSTRUCTIONS} characters"
            ));
        }
        if !self.ctx.specs.contains_key(&agent.agent) {
            return invalid(format!("unknown agent {}", agent.agent));
        }
        if !agent.workspace_path.is_empty() && !std::path::Path::new(&agent.workspace_path).is_dir()
        {
            return invalid(format!("no such folder: {}", agent.workspace_path));
        }
        let new = agent.id.is_empty();
        if new {
            agent.id = new_id("agt");
        }
        let saved = agent.clone();
        // Outer error: the store. Inner: what the user asked for cannot be.
        let stored = self
            .ctx
            .store
            .run(move |c| {
                let mut list: Vec<PersonalAgent> = read(c, PERSONAL)?;
                let member = personal_member(&saved.id);
                let old = if new {
                    if list.len() >= MAX_PERSONAL_AGENTS {
                        return Ok(Err(format!("at most {MAX_PERSONAL_AGENTS} agents")));
                    }
                    list.push(saved);
                    None
                } else {
                    let Some(slot) = list.iter_mut().find(|a| a.id == saved.id) else {
                        return Ok(Err("this agent was removed".to_owned()));
                    };
                    if slot.name != saved.name || slot.instructions != saved.instructions {
                        mark_changed(c, &member)?;
                    }
                    Some(std::mem::replace(slot, saved))
                };
                write(c, PERSONAL, &list)?;
                let chat = match read::<Links>(c, CHATS)?.get(&member) {
                    Some(id) => live(c, id)?,
                    None => None,
                };
                Ok(Ok(old.zip(chat)))
            })
            .await?
            .map_err(ApiError::InvalidArgument)?;
        if let Some((old, chat)) = stored {
            self.follow(&agent, &old, chat).await?;
        }
        self.ctx.events.emit(None, EventKind::SessionsChanged);
        Ok(agent)
    }

    /// The agent's chat takes over what was changed.
    async fn follow(
        &self,
        new: &PersonalAgent,
        old: &PersonalAgent,
        chat: store::SessionRow,
    ) -> ApiResult<()> {
        if new.name != old.name && chat.title == old.name {
            self.rename_session(chat.id.clone(), new.name.clone())
                .await?;
        }
        let switched = new.agent != old.agent;
        if switched {
            self.set_active_agent(chat.id.clone(), new.agent.clone())
                .await?;
        }
        if !new.model.is_empty() && (switched || new.model != old.model) {
            self.set_model(chat.id, new.model.clone()).await?;
        }
        Ok(())
    }

    async fn do_delete_personal(&self, id: String) -> ApiResult<()> {
        self.check_open()?;
        self.ctx
            .store
            .run(move |c| {
                let mut list: Vec<PersonalAgent> = read(c, PERSONAL)?;
                list.retain(|a| a.id != id);
                write(c, PERSONAL, &list)?;
                let mut chats: Links = read(c, CHATS)?;
                if chats.remove(&personal_member(&id)).is_some() {
                    write(c, CHATS, &chats)?;
                }
                Ok(())
            })
            .await?;
        self.ctx.events.emit(None, EventKind::SessionsChanged);
        Ok(())
    }

    async fn do_open_member(
        &self,
        member: String,
        workspace_path: String,
        fresh: bool,
    ) -> ApiResult<SessionSummary> {
        self.check_open()?;
        let key = member.clone();
        let (who, chat) = self
            .ctx
            .store
            .run(move |c| {
                let chat = match read::<Links>(c, CHATS)?.get(&key) {
                    Some(id) if !fresh => live(c, id)?,
                    _ => None,
                };
                let chat = chat.map(|row| store::summary(c, &row)).transpose()?;
                Ok((Identity::load(c, &key)?, chat))
            })
            .await?;
        let who = who.ok_or_else(|| ApiError::InvalidArgument("this agent was removed".into()))?;
        if let Some(chat) = chat {
            return Ok(chat);
        }
        let workspace_path = match MemberRef::parse(&member) {
            Some(MemberRef::Personal(_)) if !who.workspace.is_empty() => who.workspace.clone(),
            Some(MemberRef::Personal(id)) => self.own_folder(id).await?,
            _ => workspace_path,
        };
        let title = if who.name.is_empty() {
            self.ctx.display_name(&who.agent)
        } else {
            who.name.clone()
        };
        let summary = self
            .create_session(CreateSession {
                workspace_path,
                workspace_identity: None,
                title: Some(title),
                agent: Some(who.agent.clone()),
                worktree: None,
            })
            .await?;
        let id = summary.id.clone();
        self.ctx
            .store
            .run(move |c| {
                let mut chats: Links = read(c, CHATS)?;
                chats.insert(member, id);
                write(c, CHATS, &chats)
            })
            .await?;
        if !who.model.is_empty() {
            if let Err(error) = self.set_model(summary.id.clone(), who.model).await {
                tracing::warn!(session = %summary.id, %error, "the agent's model was not applied");
            }
        }
        self.ctx.events.emit(None, EventKind::SessionsChanged);
        Ok(summary)
    }

    /// `<home>/agents/<id>`: where a personal agent without a folder works.
    async fn own_folder(&self, id: &str) -> ApiResult<String> {
        let dir = self.ctx.config.home.join("agents").join(id);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| ApiError::Internal(format!("{}: {e}", dir.display())))?;
        Ok(dir.to_string_lossy().into_owned())
    }
}

impl MemberBook for Hub {
    fn members(&self) -> BoxFuture<'_, ApiResult<Members>> {
        Box::pin(self.do_members())
    }

    fn save_personal_agent(&self, agent: PersonalAgent) -> BoxFuture<'_, ApiResult<PersonalAgent>> {
        Box::pin(self.do_save_personal(agent))
    }

    fn delete_personal_agent(&self, id: String) -> BoxFuture<'_, ApiResult<()>> {
        Box::pin(self.do_delete_personal(id))
    }

    fn open_member_chat(
        &self,
        member: String,
        workspace_path: String,
        fresh: bool,
    ) -> BoxFuture<'_, ApiResult<SessionSummary>> {
        Box::pin(self.do_open_member(member, workspace_path, fresh))
    }
}
