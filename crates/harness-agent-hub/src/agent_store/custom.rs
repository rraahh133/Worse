//! Custom agents (any ACP program the registry does not list) and per-agent environment variables.

use std::collections::BTreeMap;
use std::path::Path;

use harness_core_api::{ApiError, ApiResult, StoreSource};

use super::installed::{self, Record};
use super::{configured_as, load_installed, registry};
use crate::hub::Hub;

const NAME_MAX: usize = 80;
const KEY_MAX: usize = 128;
const VALUE_MAX: usize = 8192;

/// Records a custom agent; it becomes an agent at the next hub start.
pub(super) async fn add(
    hub: &Hub,
    store_dir: &Path,
    id: &str,
    name: &str,
    program: &str,
    args: Vec<String>,
) -> ApiResult<()> {
    let (id, name, program) = (id.trim(), name.trim(), program.trim());
    if !registry::valid_id(id) {
        return Err(ApiError::InvalidArgument(
            "id: use lowercase letters, digits, '.', '_' or '-' (up to 64)".into(),
        ));
    }
    if name.is_empty() || name.chars().count() > NAME_MAX {
        return Err(ApiError::InvalidArgument(format!(
            "name: 1 to {NAME_MAX} characters"
        )));
    }
    if program.is_empty() {
        return Err(ApiError::InvalidArgument("program is empty".into()));
    }
    if crate::agents::resolve_program(program).is_none() {
        return Err(ApiError::InvalidArgument(format!(
            "{program} was not found (give a full path or a command on PATH)"
        )));
    }
    let mut file = load_installed(store_dir).await?;
    if file.get(id).is_some() {
        return Err(ApiError::Conflict(format!("{id} is already installed")));
    }
    if let Some(existing) = configured_as(hub, &file, id) {
        return Err(ApiError::Conflict(format!(
            "{id} is already an agent ({existing})"
        )));
    }
    file.agents.push(Record {
        id: id.to_owned(),
        name: name.to_owned(),
        version: String::new(),
        kind: None,
        source: StoreSource::Custom,
        program: program.to_owned(),
        args: args.into_iter().filter(|a| !a.is_empty()).collect(),
        env: BTreeMap::new(),
        failover: false,
        installed_at: crate::util::now_ms(),
        dir: None,
    });
    installed::save(store_dir, &file)
        .await
        .map_err(ApiError::Storage)
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    key.len() <= KEY_MAX
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Sets or removes one variable; applies at the next start of the agent's process.
pub(super) async fn set_env(
    store_dir: &Path,
    id: &str,
    key: &str,
    value: Option<String>,
) -> ApiResult<()> {
    let key = key.trim();
    if !valid_key(key) {
        return Err(ApiError::InvalidArgument(format!(
            "{key:?} is not a valid variable name"
        )));
    }
    if value.as_ref().is_some_and(|v| v.len() > VALUE_MAX) {
        return Err(ApiError::InvalidArgument("value is too long".into()));
    }
    let mut file = load_installed(store_dir).await?;
    let record = file
        .agents
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::NotFound(format!("installed agent {id}")))?;
    match value {
        Some(value) => {
            record.env.insert(key.to_owned(), value);
        }
        None => {
            record.env.remove(key);
        }
    }
    installed::save(store_dir, &file)
        .await
        .map_err(ApiError::Storage)
}

#[cfg(test)]
mod tests {
    use super::valid_key;

    #[test]
    fn env_keys() {
        assert!(valid_key("OPENAI_API_KEY"));
        assert!(valid_key("_X1"));
        assert!(!valid_key("1X"));
        assert!(!valid_key("A-B"));
        assert!(!valid_key(""));
        assert!(!valid_key("A=B"));
    }
}
