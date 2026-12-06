//! Pasted image data of a turn, written to files so the stored items keep only paths.

use std::path::Path;

use base64::Engine as _;
use harness_core_api::{ApiError, ApiResult, ContextItem, TurnId};

/// Writes pasted image data to `<home>/attachments/<turn>/<n>.<ext>`; the stored items keep only the path.
pub(crate) async fn store_images(
    home: &Path,
    turn: &TurnId,
    items: Vec<ContextItem>,
) -> ApiResult<Vec<ContextItem>> {
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        match item {
            ContextItem::Image {
                data_base64: Some(data),
                mime,
                ..
            } => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data.trim())
                    .map_err(|e| ApiError::InvalidArgument(format!("context item {index}: {e}")))?;
                let ext = mime.rsplit('/').next().unwrap_or("bin");
                let dir = home.join("attachments").join(turn.as_str());
                tokio::fs::create_dir_all(&dir)
                    .await
                    .map_err(|e| ApiError::Storage(e.to_string()))?;
                let path = dir.join(format!("{index}.{ext}"));
                tokio::fs::write(&path, &bytes)
                    .await
                    .map_err(|e| ApiError::Storage(e.to_string()))?;
                out.push(ContextItem::Image {
                    path: Some(path.to_string_lossy().into_owned()),
                    data_base64: None,
                    mime,
                });
            }
            other => out.push(other),
        }
    }
    Ok(out)
}
