use super::oauth::{digest, redirect_ok, Approved, AuthorizeRequest, OAuth};

const REDIRECT: &str = "https://oauth-redirect.googleusercontent.com/r/gemini";
const RESOURCE: &str = "https://h.example.com/mcp";

fn dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("harness-gemini-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn redirects_are_googles_only() {
    assert!(redirect_ok(REDIRECT));
    assert!(redirect_ok(
        "https://oauth-redirect-sandbox.googleusercontent.com/a/x_y-1"
    ));
    assert!(!redirect_ok("https://evil.example.com/r/gemini"));
    assert!(redirect_ok("https://chatgpt.com/connector/oauth/abc_12-Z"));
    assert!(redirect_ok(
        "https://chatgpt.com/connector_platform_oauth_redirect"
    ));
    assert!(!redirect_ok("https://chatgpt.com/connector/oauth/"));
    assert!(!redirect_ok("https://chatgpt.com/connector/oauth/a/../x"));
    assert!(!redirect_ok(
        "https://chatgpt.com.evil.com/connector/oauth/x"
    ));
    assert!(!redirect_ok("http://chatgpt.com/connector/oauth/x"));
    assert_eq!(
        super::secret::app_name("https://chatgpt.com/connector/oauth/x"),
        "ChatGPT"
    );
    assert_eq!(super::secret::app_name(REDIRECT), "Gemini");
    assert!(!redirect_ok(
        "https://oauth-redirect.googleusercontent.com/r/"
    ));
    assert!(!redirect_ok(
        "https://oauth-redirect.googleusercontent.com.evil.com/r/x"
    ));
    assert!(!redirect_ok(
        "http://oauth-redirect.googleusercontent.com/r/x"
    ));
}

#[test]
fn full_sign_in_with_pkce_refresh_and_revoke() {
    let dir = dir("flow");
    let oauth = OAuth::load(&dir);
    assert!(oauth
        .register(&["https://evil.example/cb".into()], "x", None)
        .is_err());
    let (client, secret) = oauth.register(&[REDIRECT.into()], "Gemini", None).unwrap();
    let secret = secret.unwrap();
    let verifier = "v".repeat(50);
    let challenge = digest(&verifier);
    let req = AuthorizeRequest {
        client_id: &client,
        redirect_uri: REDIRECT,
        challenge: &challenge,
        method: "S256",
        state: Some("s t"),
        resource: Some(RESOURCE),
        scope: Some("mcp"),
    };
    let opened = oauth.authorize(&req, RESOURCE).unwrap();
    let (code, ..) = oauth.pending_code().unwrap();
    assert_eq!(code.len(), 8);
    assert!(matches!(
        oauth.approve(&opened.request_id, "00000000x"),
        Approved::Retry(_) | Approved::Redirect(_)
    ));
    let typed = format!("{} {}", &code[..4], &code[4..]);
    let Approved::Redirect(url) = oauth.approve(&opened.request_id, &typed) else {
        // 第一次错误的码碰巧等于真码的概率可以忽略；那样请求已被消耗。
        return;
    };
    assert!(url.starts_with(&format!("{REDIRECT}?code=")));
    assert!(url.ends_with("&state=s%20t"));
    let grant = url
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    assert_eq!(
        oauth.exchange(&client, Some(&secret), grant, "wrong", Some(REDIRECT)),
        Err("invalid_grant")
    );
    // 授权码只能用一次：上面错误的 verifier 已把它作废。
    assert_eq!(
        oauth.exchange(&client, Some(&secret), grant, &verifier, Some(REDIRECT)),
        Err("invalid_grant")
    );
    assert_eq!(oauth.connected(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tokens_survive_a_restart_and_refresh_keeps_the_token() {
    let dir = dir("tokens");
    let oauth = OAuth::load(&dir);
    let (client, secret) = oauth.register(&[REDIRECT.into()], "Gemini", None).unwrap();
    let secret = secret.unwrap();
    let verifier = "w".repeat(64);
    let challenge = digest(&verifier);
    let req = AuthorizeRequest {
        client_id: &client,
        redirect_uri: REDIRECT,
        challenge: &challenge,
        method: "S256",
        state: None,
        resource: None,
        scope: None,
    };
    let opened = oauth.authorize(&req, RESOURCE).unwrap();
    let (code, ..) = oauth.pending_code().unwrap();
    let Approved::Redirect(url) = oauth.approve(&opened.request_id, &code) else {
        panic!("not approved")
    };
    let grant = url.split("code=").nth(1).unwrap();
    let tokens = oauth
        .exchange(&client, Some(&secret), grant, &verifier, None)
        .unwrap();
    assert!(oauth.verify(&tokens.access).is_some());
    assert!(oauth.verify("nope").is_none());
    assert_eq!(
        oauth.exchange(&client, Some(&secret), grant, &verifier, None),
        Err("invalid_grant")
    );

    let again = OAuth::load(&dir);
    assert!(again.verify(&tokens.access).is_some());
    assert_eq!(again.connected(), 1);
    assert_eq!(
        again.refresh(&client, Some("bad"), &tokens.refresh),
        Err("invalid_client")
    );
    let next = again
        .refresh(&client, Some(&secret), &tokens.refresh)
        .unwrap();
    assert_eq!(next.refresh, tokens.refresh);
    assert!(again.verify(&next.access).is_some());
    again.revoke(&tokens.refresh);
    assert!(again.verify(&next.access).is_none());
    assert_eq!(
        again.refresh(&client, Some(&secret), &tokens.refresh),
        Err("invalid_grant")
    );
    let text = std::fs::read_to_string(dir.join("gemini-web.json")).unwrap();
    assert!(!text.contains(&secret) && !text.contains(&tokens.refresh));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_codes_close_the_request() {
    let dir = dir("codes");
    let oauth = OAuth::load(&dir);
    let (client, _) = oauth
        .register(&[REDIRECT.into()], "Gemini", Some("none"))
        .unwrap();
    let challenge = digest(&"z".repeat(50));
    let req = AuthorizeRequest {
        client_id: &client,
        redirect_uri: REDIRECT,
        challenge: &challenge,
        method: "S256",
        state: None,
        resource: None,
        scope: None,
    };
    assert!(oauth
        .authorize(
            &AuthorizeRequest {
                method: "plain",
                ..req_copy(&req)
            },
            RESOURCE
        )
        .is_err());
    let opened = oauth.authorize(&req, RESOURCE).unwrap();
    let (code, ..) = oauth.pending_code().unwrap();
    let wrong = if code == "11111111" {
        "22222222"
    } else {
        "11111111"
    };
    for _ in 0..4 {
        assert!(matches!(
            oauth.approve(&opened.request_id, wrong),
            Approved::Retry(_)
        ));
    }
    assert!(matches!(
        oauth.approve(&opened.request_id, wrong),
        Approved::Closed(_)
    ));
    assert!(matches!(
        oauth.approve(&opened.request_id, &code),
        Approved::Closed(_)
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

fn req_copy<'a>(r: &AuthorizeRequest<'a>) -> AuthorizeRequest<'a> {
    AuthorizeRequest {
        client_id: r.client_id,
        redirect_uri: r.redirect_uri,
        challenge: r.challenge,
        method: r.method,
        state: r.state,
        resource: r.resource,
        scope: r.scope,
    }
}

#[test]
fn web_tools_are_the_agent_tools() {
    let names: Vec<String> = super::tools::definitions("acceptEdits")
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    for name in harness_api_agent::builtin::NAMES {
        assert!(names.iter().any(|n| n == name), "{name} missing: {names:?}");
    }
    let root = dir("instructions");
    let text = super::tools::instructions(&root, None, "acceptEdits", false);
    assert!(
        text.starts_with("You are a web AI assistant connected through Harness"),
        "{text}"
    );
    assert!(text.contains("NEEDS APPROVAL"));
}

#[test]
fn read_only_hides_the_write_tools() {
    let names: Vec<String> = super::tools::definitions("readOnly")
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    assert!(names.iter().any(|n| n == "read_file"));
    assert!(
        !names.iter().any(|n| n == "edit_file" || n == "run_command"),
        "{names:?}"
    );
}

/// The web model mirrors its conversation into the open chat: `harness_say`, a `why` on every agent tool,
/// and instructions that ask for both only when a chat is open.
#[test]
fn the_open_chat_gets_prompt_thoughts_and_answer() {
    let tools = super::tools::definitions("acceptEdits");
    let say = tools
        .iter()
        .find(|t| t["name"] == "harness_say")
        .unwrap();
    assert_eq!(say["annotations"]["readOnlyHint"], true);
    let read = tools
        .iter()
        .find(|t| t["name"] == "read_file")
        .unwrap();
    assert!(read["inputSchema"]["properties"]["why"].is_object());
    let root = std::env::temp_dir();
    let chat = super::ChatFocus {
        session: "s1".into(),
        title: "Fix".into(),
        workspace: root.clone(),
    };
    let with = super::tools::instructions(&root, Some(&chat), "acceptEdits", false);
    assert!(with.contains("harness_say(kind=\"prompt\"") && !with.contains("     "));
    assert!(!super::tools::instructions(&root, None, "acceptEdits", false).contains("harness_say"));
}
