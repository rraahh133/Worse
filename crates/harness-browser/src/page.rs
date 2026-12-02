//! Tabs of the shared browser and the page the agent and the live view work on ("active tab", kept in
//! `<home>/browser/active` so every process follows the same one).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::cdp::{Cdp, Events};
use crate::launch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub url: String,
}

pub struct Browser {
    pub cdp: Cdp,
    home: PathBuf,
}

fn active_file(home: &Path) -> PathBuf {
    launch::browser_dir(home).join("active")
}

/// The tab chosen last (by an agent or in the live view).
#[must_use]
pub fn active_id(home: &Path) -> Option<String> {
    std::fs::read_to_string(active_file(home))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn set_active_id(home: &Path, id: &str) {
    let _ = std::fs::create_dir_all(launch::browser_dir(home));
    let _ = std::fs::write(active_file(home), id);
}

/// What an agent just did in the browser, for the live view's caption (`{"seq", "text"}`).
pub fn note_action(home: &Path, text: &str) {
    let file = launch::browser_dir(home).join("last-action.json");
    let seq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let _ = std::fs::create_dir_all(launch::browser_dir(home));
    let _ = std::fs::write(
        file,
        json!({"seq": seq.to_string(), "text": text}).to_string(),
    );
}

/// `(seq, text)` of the last agent action.
#[must_use]
pub fn last_action(home: &Path) -> Option<(String, String)> {
    let text = std::fs::read_to_string(launch::browser_dir(home).join("last-action.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some((
        value.get("seq")?.as_str()?.to_owned(),
        value.get("text")?.as_str()?.to_owned(),
    ))
}

fn tab_of(info: &Value) -> Option<Tab> {
    (info.get("type").and_then(Value::as_str) == Some("page")).then(|| Tab {
        id: str_of(info, "targetId"),
        title: str_of(info, "title"),
        url: str_of(info, "url"),
    })
}

fn str_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

impl Browser {
    /// Connects to the shared browser, starting it when needed.
    ///
    /// # Errors
    /// The browser cannot be started or reached.
    pub async fn open(home: &Path) -> Result<(Self, Events), String> {
        let url = launch::ensure(home).await?;
        let (cdp, events) = Cdp::connect(&url).await?;
        Ok((
            Self {
                cdp,
                home: home.to_path_buf(),
            },
            events,
        ))
    }

    /// Open tabs, in the browser's order.
    ///
    /// # Errors
    /// The browser went away.
    pub async fn tabs(&self) -> Result<Vec<Tab>, String> {
        let result = self.cdp.call("Target.getTargets", json!({}), None).await?;
        Ok(result
            .get("targetInfos")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(tab_of)
            .collect())
    }

    /// The active tab; the first open one, or a new blank one, when none was chosen yet.
    ///
    /// # Errors
    /// The browser went away.
    pub async fn active(&self) -> Result<Tab, String> {
        let tabs = self.tabs().await?;
        let chosen = active_id(&self.home);
        if let Some(tab) = tabs.iter().find(|t| Some(&t.id) == chosen.as_ref()) {
            return Ok(tab.clone());
        }
        if let Some(tab) = tabs.into_iter().next() {
            set_active_id(&self.home, &tab.id);
            return Ok(tab);
        }
        self.new_tab("about:blank").await
    }

    /// Opens `url` in a new tab and makes it the active one.
    ///
    /// # Errors
    /// The browser refused.
    pub async fn new_tab(&self, url: &str) -> Result<Tab, String> {
        // 修复：先开空白页再导航，网络抓包才来得及挂上，首个文档请求不会漏录。
        let result = self
            .cdp
            .call("Target.createTarget", json!({"url": "about:blank"}), None)
            .await?;
        let id = str_of(&result, "targetId");
        set_active_id(&self.home, &id);
        if url != "about:blank" {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let session = self.attach(&id).await?;
            let go = self
                .cdp
                .call("Page.navigate", json!({"url": url}), Some(&session));
            let _ = go.await;
            self.detach(&session).await;
        }
        Ok(Tab {
            id,
            title: String::new(),
            url: url.to_owned(),
        })
    }

    /// Makes `id` the active tab.
    ///
    /// # Errors
    /// No such tab.
    pub async fn select(&self, id: &str) -> Result<Tab, String> {
        let tab = self
            .tabs()
            .await?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("no tab {id}"))?;
        let _ = self
            .cdp
            .call("Target.activateTarget", json!({"targetId": id}), None)
            .await;
        set_active_id(&self.home, id);
        Ok(tab)
    }

    /// Closes `id`; the active tab moves to another open one.
    ///
    /// # Errors
    /// The browser refused.
    pub async fn close(&self, id: &str) -> Result<(), String> {
        self.cdp
            .call("Target.closeTarget", json!({"targetId": id}), None)
            .await?;
        if active_id(&self.home).as_deref() == Some(id) {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if let Some(next) = self.tabs().await?.into_iter().find(|t| t.id != id) {
                set_active_id(&self.home, &next.id);
            }
        }
        Ok(())
    }

    /// Attaches to tab `id` (flat session) and prepares it: page events on, and a user agent without the
    /// "Headless" mark (sites treat a headless browser as a bot).
    ///
    /// # Errors
    /// The tab is gone.
    pub async fn attach(&self, id: &str) -> Result<String, String> {
        let result = self
            .cdp
            .call(
                "Target.attachToTarget",
                json!({"targetId": id, "flatten": true}),
                None,
            )
            .await?;
        let session = str_of(&result, "sessionId");
        self.cdp
            .call("Page.enable", json!({}), Some(&session))
            .await?;
        if let Ok(version) = self.cdp.call("Browser.getVersion", json!({}), None).await {
            let agent = str_of(&version, "userAgent").replace("HeadlessChrome", "Chrome");
            if !agent.is_empty() {
                let _ = self
                    .cdp
                    .call(
                        "Emulation.setUserAgentOverride",
                        json!({"userAgent": agent}),
                        Some(&session),
                    )
                    .await;
            }
        }
        Ok(session)
    }

    /// Ends a session made by [`Browser::attach`].
    pub async fn detach(&self, session: &str) {
        let _ = self
            .cdp
            .call(
                "Target.detachFromTarget",
                json!({"sessionId": session}),
                None,
            )
            .await;
    }
}
