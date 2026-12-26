#![allow(clippy::unwrap_used)]

use super::*;

fn messages() -> Vec<Value> {
    vec![
        json!({"role": "system", "content": "be brief"}),
        json!({"role": "user", "content": "hi"}),
        json!({"role": "assistant", "content": ""}),
    ]
}

#[test]
fn system_message_gets_breakpoint() {
    let out = with_cache_breakpoints(&messages());
    assert_eq!(
        out[0]["content"],
        json!([{"type": "text", "text": "be brief", "cache_control": {"type": "ephemeral"}}])
    );
}

#[test]
fn exactly_one_non_system_breakpoint() {
    let out = with_cache_breakpoints(&messages());
    let marked = out
        .iter()
        .skip(1)
        .filter(|m| m.to_string().contains("cache_control"))
        .count();
    assert_eq!(marked, 1);
    // The empty assistant message is skipped: the user message before it holds the breakpoint.
    assert_eq!(
        out[1]["content"],
        json!([{"type": "text", "text": "hi", "cache_control": {"type": "ephemeral"}}])
    );
}

#[test]
fn array_content_marks_last_part() {
    let out = with_cache_breakpoints(&[
        json!({"role": "user", "content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}),
        json!({"role": "assistant", "content": null}),
    ]);
    assert!(out[0]["content"][0].get("cache_control").is_none());
    assert_eq!(
        out[0]["content"][1]["cache_control"],
        json!({"type": "ephemeral"})
    );
}

#[test]
fn input_slice_is_unchanged() {
    let input = messages();
    let before = json!(input);
    let _ = with_cache_breakpoints(&input);
    assert_eq!(json!(input), before);
}

#[test]
fn cache_tokens_parses_provider_spellings() {
    assert_eq!(
        cache_tokens(&json!({"prompt_tokens_details": {"cached_tokens": 12}})),
        (12, 0)
    );
    assert_eq!(
        cache_tokens(&json!({"prompt_cache_hit_tokens": 34})),
        (34, 0)
    );
    assert_eq!(
        cache_tokens(&json!({"cache_read_input_tokens": 56, "cache_creation_input_tokens": 7})),
        (56, 7)
    );
    assert_eq!(cache_tokens(&json!({"prompt_tokens": 3})), (0, 0));
}

#[test]
fn images_strip_to_plain_text() {
    let m = vec![json!({"role": "user", "content": [
        {"type": "text", "text": "look"}, image_part("image/png", "AAAA")]})];
    assert!(has_images(&m));
    let out = strip_images(&m);
    assert!(!has_images(&out));
    assert!(out[0]["content"]
        .as_str()
        .is_some_and(|c| c.starts_with("look") && c.contains("cannot view")));
    assert!(has_images(&m));
}

#[test]
fn prune_keeps_newest_images() {
    let img = |t: &str| json!({"role": "user", "content": [{"type": "text", "text": t}, image_part("image/png", "AAAA")]});
    let mut m = vec![img("a"), img("b"), img("c"), img("d")];
    prune_images(&mut m, 2);
    assert!(
        m.iter().all(|m| m["content"].is_array()),
        "no change before there are twice as many, so the cached prefix stays"
    );
    m.push(img("e"));
    prune_images(&mut m, 2);
    assert!(m[..3].iter().all(|m| m["content"].is_string()));
    assert!(m[3..].iter().all(|m| m["content"].is_array()));
}

#[test]
fn mcp_images_become_image_parts() {
    let result = json!({"content": [
        {"type": "text", "text": "Screenshot 1280x720 px"},
        {"type": "image", "data": "QUJD", "mimeType": "image/jpeg"},
        {"type": "image", "mimeType": "image/png"}
    ]});
    let parts = mcp_images(&result);
    assert_eq!(parts.len(), 1, "an image without data is skipped");
    assert_eq!(parts[0]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
    assert_eq!(
        mcp_images(&json!({"content": [{"type": "text", "text": "x"}]})),
        Vec::<Value>::new()
    );
}

#[test]
fn image_size_is_fixed_cost() {
    let big = "A".repeat(500_000);
    let m = json!({"role": "user", "content": [image_part("image/png", &big)]});
    assert!(message_size(&m) < 5_000);
}

#[test]
fn rejection_needs_image_hint() {
    assert!(image_rejection(
        400,
        "unknown variant `image_url`, expected `text`"
    ));
    assert!(!image_rejection(400, "cache_control is not supported"));
    assert!(!image_rejection(500, "image"));
}

#[test]
fn streamed_tool_names_are_not_doubled() {
    let merged = |pieces: &[&str]| {
        let mut name = String::new();
        for piece in pieces {
            super::stream::merge_name(&mut name, piece);
        }
        name
    };
    // DeepSeek repeats the whole name in every chunk.
    assert_eq!(
        merged(&["run_command", "run_command", "run_command"]),
        "run_command"
    );
    // OpenAI sends it once; others send real fragments or the name so far.
    assert_eq!(merged(&["read_file", "", ""]), "read_file");
    assert_eq!(merged(&["run_", "command"]), "run_command");
    assert_eq!(merged(&["run_", "run_command"]), "run_command");
}

fn agent(base_url: String) -> std::sync::Arc<Agent> {
    let provider = crate::Provider {
        base_url,
        model: "test".into(),
        api_key: "key".into(),
        label: "Test".into(),
        state_dir: None,
        max_tokens: 1_000,
        prompt_cache: true,
        system_role: crate::SystemRole::System,
        kind: crate::Kind::OpenAi,
        effort: String::new(),
    };
    let (out, _) = tokio::sync::mpsc::unbounded_channel();
    crate::server::agent(provider, out, None).unwrap()
}

#[test]
fn an_error_inside_the_answer_says_whether_it_can_pass() {
    let agent = agent("http://127.0.0.1:1/v1".into());
    let broke_off = |error: Value| {
        let mut acc = Accumulator {
            agent: &agent,
            session: "s",
            out: Completion::default(),
            calls: Vec::new(),
        };
        let error = acc.chunk(&json!({"error": error})).unwrap_err();
        assert!(error["message"].as_str().unwrap().starts_with("Test: "));
        error["data"][BROKE_OFF] == true
    };
    assert!(broke_off(json!({"message": "upstream failed"})));
    assert!(broke_off(json!({"message": "overloaded", "code": 503})));
    assert!(broke_off(json!("something went wrong")));
    assert!(!broke_off(
        json!({"message": "too long", "code": "context_length_exceeded"})
    ));
    assert!(!broke_off(
        json!({"message": "no", "type": "invalid_request_error"})
    ));
    assert!(!broke_off(json!({"message": "no", "code": 400})));
}

/// Answers two requests on one connection. The end of each response comes a little after `[DONE]`.
fn one_connection() -> (String, std::thread::JoinHandle<usize>) {
    use std::io::{BufRead as _, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        for answered in 0..2 {
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return answered;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let chunk = json!({"choices": [{"delta": {"content": "ok"}, "finish_reason": "stop"}]});
            let body = format!("data: {chunk}\n\ndata: [DONE]\n\n");
            let head = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
            write!(stream, "{head}{:x}\r\n{body}\r\n", body.len()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            let _ = stream.write_all(b"0\r\n\r\n");
        }
        2
    });
    (url, thread)
}

#[tokio::test]
async fn the_connection_of_an_answer_is_used_again() {
    let (url, server) = one_connection();
    let (agent, token) = (agent(url), CancellationToken::new());
    let task = [json!({"role": "user", "content": "hi"})];
    for _ in 0..2 {
        let answer = complete(&agent, "s", &task, &[], &token).await;
        assert_eq!(answer.ok().unwrap().content, "ok");
    }
    assert_eq!(server.join().unwrap(), 2);
}

#[tokio::test]
async fn a_response_that_never_ends_is_not_waited_for() {
    super::stream::read_to_end(&mut futures_util::stream::pending::<()>()).await;
}
