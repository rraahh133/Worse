//! The provider's model list (`GET {base}/models`) and the model each session picked.
//!
//! The provider's configured model stays the default; the others are offered in the ACP `models`
//! advertisement so Harness's model picker can switch a session to any model the endpoint serves.

use std::time::Duration;

use serde_json::{json, Value};

use crate::Agent;

/// How long the one-time model listing may take before the agent settles for the configured model.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound of listed models (some aggregators serve thousands).
const MAX_MODELS: usize = 500;

/// Model ids from an OpenAI-style `/models` body (`{"data": [{"id": …}]}`, or a bare array).
pub(crate) fn parse_list(body: &Value) -> Vec<String> {
    let items = body
        .get("data")
        .or_else(|| body.get("models"))
        .unwrap_or(body)
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let id = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .or_else(|| item.as_str())
            .map(str::trim)
            .unwrap_or_default();
        if !id.is_empty() && !out.iter().any(|known| known == id) {
            out.push(id.to_owned());
        }
        if out.len() >= MAX_MODELS {
            break;
        }
    }
    out
}

impl Agent {
    fn with_default(&self, listed: &[String]) -> Vec<String> {
        let default = self.provider.model.clone();
        let mut out = Vec::with_capacity(listed.len() + 1);
        if !default.is_empty() {
            out.push(default.clone());
        }
        out.extend(listed.iter().filter(|m| **m != default).cloned());
        out
    }

    /// Re-fetches `/models` from the provider so deleted/added models stay current; falls back to the last
    /// known list if the request fails.
    pub(crate) async fn refresh_models(&self) -> Vec<String> {
        if crate::hermes::is_gateway(self).await {
            // A gateway is one agent: its model field picks nothing.
            *self.model_list.write().await = Some(Vec::new());
            return self.with_default(&[]);
        }
        if let Some(listed) = self.fetch_models().await {
            *self.model_list.write().await = Some(listed.clone());
            return self.with_default(&listed);
        }
        let guard = self.model_list.read().await;
        self.with_default(guard.as_deref().unwrap_or(&[]))
    }

    /// Every model the endpoint lists, the configured one first (uses cached list if already fetched).
    pub(crate) async fn models(&self) -> Vec<String> {
        if let Some(listed) = self.model_list.read().await.as_deref() {
            return self.with_default(listed);
        }
        self.refresh_models().await
    }

    async fn fetch_models(&self) -> Option<Vec<String>> {
        if self.provider.base_url.is_empty() {
            return Some(Vec::new());
        }
        let mut request = self
            .http
            .get(format!("{}/models", self.provider.base_url))
            .timeout(LIST_TIMEOUT);
        if !self.provider.api_key.is_empty() {
            request = request.bearer_auth(&self.provider.api_key);
        }
        let response = request.send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        response
            .json::<Value>()
            .await
            .ok()
            .map(|body| parse_list(&body))
    }

    /// The model `session` runs on: its pick, else the provider's configured model.
    pub(crate) fn model_of(&self, session: &str) -> String {
        self.picked
            .lock()
            .ok()
            .and_then(|picked| picked.get(session).cloned())
            .unwrap_or_else(|| self.provider.model.clone())
    }

    /// Remembers `session`'s pick (`None` = back to the configured model).
    pub(crate) fn pick_model(&self, session: &str, model: Option<String>) {
        if let Ok(mut picked) = self.picked.lock() {
            match model.filter(|m| !m.is_empty() && *m != self.provider.model) {
                Some(model) => {
                    picked.insert(session.to_owned(), model);
                }
                None => {
                    picked.remove(session);
                }
            }
        }
    }

    /// ACP `models` advertisement for `session`.
    pub(crate) async fn models_advertisement(&self, session: &str) -> Value {
        let available: Vec<Value> = self
            .refresh_models()
            .await
            .into_iter()
            .map(|m| json!({"modelId": m, "name": m}))
            .collect();
        json!({"currentModelId": self.model_of(session), "availableModels": available})
    }
}

#[cfg(test)]
mod tests {
    use super::parse_list;
    use serde_json::json;

    #[test]
    fn reads_openai_and_bare_lists() {
        let openai =
            json!({"object": "list", "data": [{"id": "a"}, {"id": "b"}, {"id": "a"}, {"id": " "}]});
        assert_eq!(parse_list(&openai), vec!["a", "b"]);
        let bare = json!(["x", {"name": "y"}]);
        assert_eq!(parse_list(&bare), vec!["x", "y"]);
        assert_eq!(parse_list(&json!({"error": "nope"})), Vec::<String>::new());
    }
}
