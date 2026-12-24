//! The HTTP client of the agent: TLS roots come from the system, or from the bundled Mozilla list when the
//! system has none (minimal containers without `ca-certificates`).

use reqwest::{Certificate, Client, ClientBuilder};

/// Builds a client from `options`, which is called again for the second attempt.
pub(crate) fn build(options: impl Fn(ClientBuilder) -> ClientBuilder) -> Result<Client, String> {
    // reqwest 使用 rustls-no-provider：进程内先装 ring 作为默认加密实现，否则 HTTPS 请求会失败。
    let _ = rustls::crypto::ring::default_provider().install_default();
    // 精简容器里没有系统 CA 证书时，reqwest 在 build() 就报 "builder error"，agent 还没开始就退出；
    // 此时改用内置的 Mozilla 根证书。系统有证书时行为不变（企业自签 CA 仍然有效）。
    options(Client::builder())
        .build()
        .or_else(|_| options(Client::builder().tls_certs_only(bundled_roots())).build())
        .map_err(|error| format!("http client: {error}"))
}

fn bundled_roots() -> Vec<Certificate> {
    webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .filter_map(|der| Certificate::from_der(der).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_roots_are_enough_to_build_a_client() {
        let roots = bundled_roots();
        assert_eq!(roots.len(), webpki_root_certs::TLS_SERVER_ROOT_CERTS.len());
        assert!(roots.len() > 50);
        let _ = rustls::crypto::ring::default_provider().install_default();
        assert!(Client::builder().tls_certs_only(roots).build().is_ok());
    }

    #[test]
    fn options_that_never_build_are_reported() {
        let result = build(|client| client.user_agent("line\nbreak"));
        assert!(matches!(result, Err(error) if error.starts_with("http client: ")));
    }
}
