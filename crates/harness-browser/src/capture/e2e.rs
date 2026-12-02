//! End-to-end check with a real browser (ignored by default: needs Edge or Chrome).
//! `cargo test -p harness-browser -- --ignored records_a_post`
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{record, store};
use crate::page::Browser;

const PAGE: &str =
    "<html><body>hi<script>fetch('/api', {method: 'POST', headers: {'content-type': \
'application/json'}, body: JSON.stringify({a: 1})})</script></body></html>";

async fn serve(listener: tokio::net::TcpListener) {
    loop {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        tokio::spawn(async move {
            let mut buf = vec![0_u8; 8192];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let (kind, body, extra) = if head.starts_with("POST /api") {
                (
                    "application/json",
                    "{\"ok\":true}",
                    "Set-Cookie: sid=abc\r\n",
                )
            } else {
                ("text/html", PAGE, "")
            };
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(reply.as_bytes()).await;
        });
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "starts a real browser"]
async fn records_a_post() {
    let home = std::env::temp_dir().join(format!("hb-e2e-{}", std::process::id()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener));
    let (browser, _events) = Browser::open(&home).await.unwrap();
    let recording = home.clone();
    tokio::spawn(async move { record(&recording).await });
    tokio::time::sleep(Duration::from_secs(3)).await;
    browser
        .new_tab(&format!("http://127.0.0.1:{port}/"))
        .await
        .unwrap();
    let mut found = None;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        found = store::entries(&home)
            .into_iter()
            .find(|e| e["method"] == "POST" && e["url"].as_str().unwrap_or("").ends_with("/api"));
        if found.is_some() {
            break;
        }
    }
    let _ = browser.cdp.call("Browser.close", json!({}), None).await;
    let api = found.expect("the POST was recorded");
    let id = store::id_of(&api);
    let documents = store::entries(&home);
    assert!(
        documents.iter().any(|e| e["type"] == "Document"),
        "{documents:?}"
    );
    assert_eq!(api["status"], 200);
    assert_eq!(store::read_body(&home, id, "req").unwrap(), b"{\"a\":1}");
    assert_eq!(
        store::read_body(&home, id, "res").unwrap(),
        b"{\"ok\":true}"
    );
    let cookie = api["resHeaders"]
        .as_object()
        .unwrap()
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("set-cookie") && v == &Value::from("sid=abc"));
    assert!(cookie, "{api}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "starts a real browser"]
async fn shutdown_closes_the_browser() {
    let home = std::env::temp_dir().join(format!("hb-close-{}", std::process::id()));
    let (browser, _events) = Browser::open(&home).await.unwrap();
    browser.new_tab("about:blank").await.unwrap();
    assert!(crate::launch::running(&home).await.is_some());
    crate::launch::shutdown(home.clone());
    let mut gone = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if crate::launch::running(&home).await.is_none() {
            gone = true;
            break;
        }
    }
    assert!(gone, "the browser still runs");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let _ = std::fs::remove_dir_all(&home);
}
