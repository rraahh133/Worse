#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn json_round_trip() {
    let mut file = AgyFile::default();
    file.add("Sek 2", 5).unwrap();
    let text = serde_json::to_string(&file).unwrap();
    let back: AgyFile = serde_json::from_str(&text).unwrap();
    assert_eq!(back, file);
}

#[test]
fn the_default_account_is_always_first_and_stays() {
    let mut file = AgyFile::default();
    file.normalize();
    assert_eq!(file.accounts[0].id, DEFAULT);
    let id = file.add("Main", 1).unwrap();
    assert_eq!(file.order, vec![DEFAULT.to_owned(), id.clone()]);
    assert!(file.remove(DEFAULT).is_err());
    file.remove(&id).unwrap();
    assert_eq!(file.order, vec![DEFAULT.to_owned()]);
}

#[test]
fn names_order_and_old_pending_state() {
    let mut file = AgyFile {
        pending: Some("ghost".into()),
        active: Some("ghost".into()),
        ..AgyFile::default()
    };
    let a = file.add("Work", 1).unwrap();
    let b = file.add("Work", 2).unwrap();
    assert_ne!(a, b);
    assert!(file.add("  ", 3).is_err());
    // An account may not take the default profile's id.
    assert_ne!(file.add("default", 4).unwrap(), DEFAULT);
    file.set_order(vec![b.clone(), "nope".into()]);
    assert_eq!(file.order[0], b);
    assert_eq!(file.order.len(), file.accounts.len());
    assert!(file.pending.is_none() && file.active.is_none());
}

#[test]
fn signed_in_comes_from_the_profile_token_file() {
    let home = std::env::temp_dir().join(format!("harness-agy-view-{}", std::process::id()));
    let mut file = AgyFile::default();
    let id = file.add("Sek2", 1).unwrap();
    let token = crate::agy_profile::token_path(&home, &id);
    std::fs::create_dir_all(token.parent().unwrap()).unwrap();
    std::fs::write(&token, b"{}").unwrap();
    let view = view(&home, &file, &HashSet::new());
    let signed: Vec<(String, bool)> = view
        .accounts
        .iter()
        .map(|a| (a.id.clone(), a.signed_in))
        .collect();
    assert_eq!(signed, vec![(DEFAULT.to_owned(), false), (id, true)]);
    assert!(!view.live_signed_in && view.pending.is_none());
    let _ = std::fs::remove_dir_all(home);
}
