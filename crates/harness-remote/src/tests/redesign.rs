//! Phone redesign routes (API 0.33.0): `/api/v1/file` and the new RPC methods.

use std::fmt::Write as _;

use super::*;

async fn rpc(server: &Server, cookie: &str, method: &str, params: Value) -> Value {
    let reply = call(
        server.addr,
        "POST",
        "/api/v1/rpc",
        &server.host(),
        &cookie_header(cookie),
        &json!({ "method": method, "params": params }).to_string(),
    )
    .await;
    assert_eq!(reply.status, 200);
    reply.json()
}

fn file_path(path: &std::path::Path) -> String {
    let mut out = String::from("/api/v1/file?path=");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

async fn get(server: &Server, path: &str, extra: &[(&str, String)]) -> Reply {
    call(server.addr, "GET", path, &server.host(), extra, "").await
}

/// Removes the project folder (it lives next to, not inside, the state dir).
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl std::ops::Deref for Project {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

/// A project folder the stub core reports, with one image, one secret and one HTML file.
fn project(server: &Server) -> Project {
    let dir = PathBuf::from(format!("{}-project", server.dir.display()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("shot.png"), b"0123456789").unwrap();
    std::fs::write(dir.join(".env"), b"KEY=1").unwrap();
    std::fs::write(dir.join(".git").join("config"), b"[remote]").unwrap();
    std::fs::write(dir.join("page.html"), b"<script>1</script>").unwrap();
    *server.core.project.lock().unwrap() = Some(dir.to_string_lossy().into_owned());
    Project(dir)
}

#[tokio::test]
async fn file_route_needs_a_device_token() {
    let server = Server::start().await;
    let dir = project(&server);
    let reply = get(&server, &file_path(&dir.join("shot.png")), &[]).await;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.body.len(), 0);
}

#[tokio::test]
async fn file_route_serves_project_media_with_ranges() {
    let server = Server::start().await;
    let (_id, cookie) = server.pair("Pixel").await;
    let dir = project(&server);
    let path = file_path(&dir.join("shot.png"));

    let whole = get(&server, &path, &cookie_header(&cookie)).await;
    assert_eq!(whole.status, 200, "{}", whole.head);
    assert_eq!(whole.body, b"0123456789");
    let head = whole.head.to_ascii_lowercase();
    assert!(head.contains("content-type: image/png"), "{head}");
    assert!(head.contains("accept-ranges: bytes"));
    assert!(!head.contains("content-disposition"));

    let mut extra = cookie_header(&cookie);
    extra.push(("Range", "bytes=2-5".to_owned()));
    let part = get(&server, &path, &extra).await;
    assert_eq!(part.status, 206);
    assert_eq!(part.body, b"2345");
    assert!(part
        .head
        .to_ascii_lowercase()
        .contains("content-range: bytes 2-5/10"));

    let mut extra = cookie_header(&cookie);
    extra.push(("Range", "bytes=40-".to_owned()));
    assert_eq!(get(&server, &path, &extra).await.status, 416);

    let stat = get(&server, &format!("{path}&stat=1"), &cookie_header(&cookie)).await;
    let value = stat.json();
    assert_eq!(value["size"], json!(10));
    assert_eq!(value["inline"], json!(true));
}

#[tokio::test]
async fn file_route_refuses_secrets_traversal_and_outside_paths() {
    let server = Server::start().await;
    let (_id, cookie) = server.pair("Pixel").await;
    let dir = project(&server);
    let auth = cookie_header(&cookie);
    for denied in [dir.join(".env"), dir.join(".git").join("config")] {
        assert_eq!(
            get(&server, &file_path(&denied), &auth).await.status,
            403,
            "{denied:?}"
        );
    }
    // `..` resolves outside the project (into the state dir with remote.json).
    std::fs::write(server.dir.join("remote-note.txt"), b"x").unwrap();
    let escape = dir
        .join("..")
        .join(server.dir.file_name().unwrap())
        .join("remote-note.txt");
    assert_eq!(get(&server, &file_path(&escape), &auth).await.status, 403);
    // Relative paths and folders are refused.
    assert_eq!(
        get(&server, "/api/v1/file?path=shot.png", &auth)
            .await
            .status,
        400
    );
    assert_eq!(get(&server, &file_path(&dir), &auth).await.status, 403);

    // HTML is never served inline: attachment + sandbox CSP.
    let html = get(&server, &file_path(&dir.join("page.html")), &auth).await;
    assert_eq!(html.status, 200);
    let head = html.head.to_ascii_lowercase();
    assert!(
        head.contains("content-type: application/octet-stream"),
        "{head}"
    );
    assert!(head.contains("content-disposition: attachment"));
    assert!(head.contains("content-security-policy: sandbox"));
}

#[tokio::test]
async fn file_route_serves_the_phones_own_uploads() {
    let server = Server::start().await;
    let (_id, cookie) = server.pair("Pixel").await;
    let uploads = server.dir.join("remote-uploads").join("20261210");
    std::fs::create_dir_all(&uploads).unwrap();
    std::fs::write(uploads.join("a-photo.jpg"), b"jpeg").unwrap();
    let reply = get(
        &server,
        &file_path(&uploads.join("a-photo.jpg")),
        &cookie_header(&cookie),
    )
    .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, b"jpeg");
}

#[tokio::test]
async fn redesign_rpcs_are_allowlisted_and_checked() {
    let server = Server::start().await;
    let (_id, cookie) = server.pair("Pixel").await;

    let activity = rpc(&server, &cookie, "session_activity", json!({})).await;
    assert_eq!(activity["ok"], json!(true), "{activity}");
    assert_eq!(activity["value"][0]["sessionId"], json!("s1"));
    assert_eq!(activity["value"][0]["running"], json!(true));

    // The stub knows no agents, so every graph node is unknown.
    let graph =
        json!({ "nodes": [{ "id": "a", "agent": "nope", "role": "orchestrator" }], "edges": [] });
    let set = rpc(&server, &cookie, "set_orchestra", graph).await;
    assert_eq!(set["ok"], json!(false));
    assert!(
        set["error"].as_str().unwrap().contains("unknown agent"),
        "{set}"
    );
    let broken = json!({ "nodes": [], "edges": [{ "from": "a", "to": "b" }] });
    assert_eq!(
        rpc(&server, &cookie, "set_orchestra", broken).await["ok"],
        json!(false)
    );

    // A subagent call must name a real child of the parent (the stub cannot open sessions).
    let stop = rpc(
        &server,
        &cookie,
        "stop_subagent",
        json!({ "sessionId": "s1", "parentId": "x" }),
    )
    .await;
    assert_eq!(stop["ok"], json!(false));
    let empty = rpc(
        &server,
        &cookie,
        "message_subagent",
        json!({ "sessionId": "s1", "parentId": "x", "text": "  " }),
    )
    .await;
    assert!(empty["error"].as_str().unwrap().contains("text is empty"));

    let options = rpc(&server, &cookie, "agent_options", json!({ "agent": "" })).await;
    assert!(options["error"]
        .as_str()
        .unwrap()
        .contains("agent is required"));

    // Without a desktop settings view the plan-limit actions answer with an error, not a panic.
    let redeem = rpc(&server, &cookie, "redeem_codex_reset", json!({})).await;
    assert_eq!(redeem["ok"], json!(false));
    let config = rpc(&server, &cookie, "orchestra_config", json!({})).await;
    assert_eq!(config["ok"], json!(true));
}

#[test]
fn ranges_and_query_params_parse() {
    use crate::http::files::{param, parse_range};
    assert_eq!(parse_range("bytes=0-", 10), Some((0, 9)));
    assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
    assert_eq!(parse_range("bytes=4-100", 10), Some((4, 9)));
    assert_eq!(parse_range("bytes=9-2", 10), None);
    assert_eq!(parse_range("bytes=0-1,4-5", 10), None);
    assert_eq!(parse_range("items=0-1", 10), None);
    assert_eq!(
        param("a=1&path=C%3A%5Cx%20y.png", "path").as_deref(),
        Some("C:\\x y.png")
    );
    assert_eq!(param("path=%zz", "path"), None);
}
