#![allow(clippy::unwrap_used)]

use super::{environment, run};
#[cfg(unix)]
use super::{Duration, Instant};
use tokio_util::sync::CancellationToken;

async fn sh(command: &str, secs: u64) -> Result<String, String> {
    let token = CancellationToken::new();
    run(&std::env::temp_dir(), &token, command, Some(secs)).await
}

#[tokio::test]
async fn output_and_exit_code_are_reported() {
    assert_eq!(sh("echo one; echo two", 60).await.unwrap(), "one\ntwo");
    let failed = sh("echo one; exit 3", 60).await.unwrap_err();
    assert_eq!(failed, "one\n[exit code 3]");
}

#[tokio::test]
async fn long_output_is_shortened_and_kept_in_a_file() {
    let command = if cfg!(windows) {
        "1..20000 | % { \"line $_\" }"
    } else {
        "seq -f 'line %.0f' 20000"
    };
    let text = sh(command, 60).await.unwrap();
    assert!(text.len() < 13_000, "{}", text.len());
    assert!(text.starts_with("line 1\n") && text.ends_with("line 20000"));
    let file = text.split("All of it is in ").nth(1).unwrap();
    let file = file.split(": grep").next().unwrap();
    let all = std::fs::read_to_string(file).unwrap();
    assert_eq!(all.lines().count(), 20_000);
    std::fs::remove_file(file).unwrap();
}

#[tokio::test]
async fn output_a_little_too_long_is_shown_whole() {
    let command = if cfg!(windows) {
        "1..1500 | % { \"line $_\" }"
    } else {
        "seq -f 'line %.0f' 1500"
    };
    let text = sh(command, 60).await.unwrap();
    assert!(text.len() > 13_000, "{}", text.len());
    assert_eq!(text.lines().count(), 1_500);
}

/// A server left running, with nothing done about its output, must neither hold the call nor die after it.
#[cfg(unix)]
#[tokio::test]
async fn a_background_job_outlives_the_call() {
    let marker = std::env::temp_dir().join(format!("job-{}", uuid::Uuid::new_v4().simple()));
    let started = Instant::now();
    let command = format!(
        "(sleep 1; echo noise; echo noise; echo late > {}) & echo ready",
        marker.display()
    );
    assert_eq!(sh(&command, 60).await.unwrap(), "ready");
    assert!(started.elapsed() < Duration::from_secs(1));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(marker.exists());
    let _ = std::fs::remove_file(marker);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_timeout_stops_the_foreground_only() {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let file = |name: &str| std::env::temp_dir().join(format!("{name}-{id}"));
    let command = format!(
        "(sleep 3; echo x > {}) & echo started; sh -c 'sleep 3; echo x > {}'; true",
        file("background").display(),
        file("foreground").display()
    );
    let text = sh(&command, 1).await.unwrap_err();
    assert!(text.starts_with("started\n[stopped after 1 s"), "{text}");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(
        file("background").exists(),
        "the background job was stopped"
    );
    assert!(!file("foreground").exists(), "the foreground went on");
    let _ = std::fs::remove_file(file("background"));
}

#[test]
fn commands_do_not_see_the_provider_and_git_has_an_address() {
    let changed = |vars: &[(&str, &str)], name: &str| {
        let mut process = tokio::process::Command::new("sh");
        environment(
            &mut process,
            vars.iter().map(|(name, value)| (name.into(), value.into())),
        );
        let found = process.as_std().get_envs().find(|(n, _)| *n == name);
        found.map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
    };
    let vars = [
        ("HARNESS_PROVIDER_API_KEY", "key"),
        ("HARNESS_PROVIDER_BASE_URL", "http://model"),
        ("HOME", "/root"),
    ];
    assert_eq!(changed(&vars, "HARNESS_PROVIDER_API_KEY"), Some(None));
    assert_eq!(changed(&vars, "HARNESS_PROVIDER_BASE_URL"), Some(None));
    assert_eq!(changed(&vars, "HOME"), None);
    let address = |vars: &[(&str, &str)]| changed(vars, "EMAIL").flatten().unwrap();
    assert_eq!(address(&vars), "worse-harness@localhost");
    // One the user has set stays.
    assert_eq!(address(&[("EMAIL", "ada@example.org")]), "ada@example.org");
}
