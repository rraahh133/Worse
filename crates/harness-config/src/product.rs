use std::sync::OnceLock;

use serde::Deserialize;

const PRODUCT_TOML: &str = include_str!("../assets/product.toml");

/// Services and identities of this build (`assets/product.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub relay_url: String,
    pub release_repo: String,
    pub executor_agent: String,
    pub executor_model: String,
    pub claude_oauth_client_id: String,
    pub agy_cli_version: String,
    pub agy_cli_build: String,
    pub agy_separate_quota: String,
}

#[must_use]
pub fn product() -> &'static Product {
    static PRODUCT: OnceLock<Product> = OnceLock::new();
    PRODUCT.get_or_init(|| toml::from_str(PRODUCT_TOML).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_embedded_file_is_complete() {
        let parsed: Product = toml::from_str(PRODUCT_TOML).unwrap();
        assert_eq!(&parsed, product());
        assert!(parsed.relay_url.starts_with("https://") && !parsed.relay_url.ends_with('/'));
        assert_eq!(parsed.release_repo.split('/').count(), 2);
        let values = toml::from_str::<toml::Table>(PRODUCT_TOML).unwrap();
        assert!(values
            .values()
            .all(|v| v.as_str().is_some_and(|s| !s.is_empty())));
    }

    #[test]
    fn the_relay_is_deployed_where_the_app_looks_for_it() {
        let wrangler = concat!(env!("CARGO_MANIFEST_DIR"), "/../../relay/wrangler.toml");
        let wrangler: toml::Table = std::fs::read_to_string(wrangler).unwrap().parse().unwrap();
        let route = wrangler["routes"][0]["pattern"].as_str().unwrap();
        assert_eq!(product().relay_url, format!("https://{route}"));
    }
}
