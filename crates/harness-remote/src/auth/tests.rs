use super::*;

fn temp_auth(tag: &str) -> Auth {
    let dir =
        std::env::temp_dir().join(format!("harness-remote-auth-{}-{tag}", std::process::id()));
    Auth::load(&dir)
}

#[test]
fn short_codes_use_the_alphabet() {
    for _ in 0..64 {
        let code = short_code();
        assert_eq!(code.len(), 8);
        assert!(code.bytes().all(|byte| CODE_ALPHABET.contains(&byte)));
    }
}

#[test]
fn constant_time_compare_matches_equality() {
    assert!(ct_eq("abc", "abc"));
    assert!(!ct_eq("abc", "abd"));
    assert!(!ct_eq("abc", "ab"));
    assert!(!ct_eq("", "a"));
}

#[test]
fn rate_limit_allows_ten_then_blocks() {
    let auth = temp_auth("rate");
    let ip: IpAddr = "127.0.0.1".parse().unwrap();
    for _ in 0..RATE_LIMIT {
        assert!(auth.allow(ip));
        assert!(auth.fail(ip));
    }
    assert!(!auth.allow(ip));
    assert!(!auth.fail(ip));
}

#[test]
fn offer_is_single_use_and_expires() {
    let auth = temp_auth("offer");
    let offer = auth.new_offer("Pixel");
    assert_eq!(offer.token.len(), 64);
    assert_eq!(offer.code.len(), 8);
    let (id, token) = auth
        .pair(None, Some(&offer.code.to_lowercase()), None)
        .unwrap();
    assert_eq!(auth.device_for_token(&token).as_deref(), Some(id.as_str()));
    assert!(auth.pair(None, Some(&offer.code), None).is_none());
    let stale = auth.new_offer("Old");
    auth.expire(&stale.token);
    assert!(auth.pair(Some(&stale.token), None, None).is_none());
}

#[test]
fn full_device_list_unpairs_the_oldest() {
    let auth = temp_auth("cap");
    let mut tokens = Vec::new();
    for _ in 0..=MAX_DEVICES {
        let offer = auth.new_offer("Phone");
        let (_, token) = auth.pair(None, Some(&offer.code), None).unwrap();
        tokens.push(token);
    }
    assert!(auth.device_for_token(&tokens[0]).is_none());
    assert!(auth.device_for_token(&tokens[MAX_DEVICES]).is_some());
}

#[test]
fn connected_tracking_counts_open_connections() {
    let auth = temp_auth("online");
    let offer = auth.new_offer("Phone");
    let (id, _) = auth.pair(None, Some(&offer.code), None).unwrap();
    let online = |auth: &Auth| auth.devices().iter().any(|d| d.id == id && d.online);
    assert!(!online(&auth));
    auth.connected(&id);
    auth.connected(&id);
    assert!(online(&auth));
    auth.disconnected(&id);
    assert!(online(&auth), "still one connection open");
    auth.disconnected(&id);
    assert!(!online(&auth));
    // An unknown id (never connected) is harmless.
    auth.disconnected("nope");
    assert!(!online(&auth));
}

#[test]
fn device_kind_comes_from_the_recorded_name() {
    use crate::DeviceKind;
    let info = |name: &str| DeviceInfo {
        id: String::new(),
        name: name.to_owned(),
        created_ms: 0,
        last_seen_ms: 0,
        online: false,
    };
    assert_eq!(info("Android · Chrome").kind(), DeviceKind::Phone);
    assert_eq!(info("Phone").kind(), DeviceKind::Phone);
    assert_eq!(info("Windows · Edge").kind(), DeviceKind::Desktop);
    assert_eq!(info("macOS · Safari").kind(), DeviceKind::Desktop);
    assert_eq!(info("Studio").kind(), DeviceKind::Unknown);
}

/// A revoked phone used to come back after a restart when `remote.json` could not be written.
#[test]
fn a_revoke_that_cannot_be_saved_is_reported_and_saved_later() {
    let dir = std::env::temp_dir().join(format!("harness-remote-revoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let auth = Auth::load(&dir);
    let offer = auth.new_offer("Phone");
    let (id, token) = auth.pair(Some(&offer.token), None, None).unwrap();
    let file = dir.join("remote.json");
    let paired = std::fs::read(&file).unwrap();

    // 用同名目录挡住写入，模拟磁盘或权限问题。
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("x")).unwrap();
    assert!(auth.revoke(&id).is_err());
    assert!(auth.device_for_token(&token).is_none());

    std::fs::remove_dir_all(&file).unwrap();
    std::fs::write(&file, paired).unwrap();
    auth.file.retry_now();
    assert_eq!(auth.devices().len(), 0);
    assert!(Auth::load(&dir).device_for_token(&token).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_failures_are_forgotten() {
    let auth = temp_auth("prune");
    for n in 0..50_u8 {
        auth.fail(IpAddr::from([100, 64, 0, n]));
    }
    for window in auth.rates().values_mut() {
        window.start_ms = 0;
    }
    assert!(auth.allow("127.0.0.1".parse().unwrap()));
    assert!(auth.rates().is_empty());
}
