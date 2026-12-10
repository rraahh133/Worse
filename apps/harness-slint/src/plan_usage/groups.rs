//! Settings › Usage page model: plan rows grouped per subscription family (Claude Code, Codex,
//! Antigravity), with per-account status and bar tones (FigCraft Usage frames 7138 / 7473).

use std::time::Instant;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::agy_usage::AGY_ID;
use crate::ui::{AppWindow, PlanLimit, UsageAccount, UsageBar, UsageGroup, UsageUi};

/// (logo/agent id, title, provider).
const FAMILIES: [(&str, &str, &str); 3] = [
    ("claude-code", "Claude Code", "Anthropic"),
    ("codex", "Codex", "OpenAI"),
    (AGY_ID, "Antigravity", "Google"),
];

const HIGH: f32 = 0.75;
const NEAR: f32 = 0.9;

fn family(id: &str) -> Option<usize> {
    if id == "claude-code" || id.starts_with("claude-code-") {
        Some(0)
    } else if id == "codex" {
        Some(1)
    } else if id == AGY_ID || id.starts_with("agy:") {
        Some(2)
    } else {
        None
    }
}

/// Rows of accounts that are simply not signed in (or a CLI that is not installed) are not shown.
fn hidden(error: &str) -> bool {
    // 修复：以前直接比对各模块里写死的错误文字，文字一改这些行就不再隐藏；改用共享常量。
    error == super::NOT_SIGNED_IN
        || error == super::NO_CODEX_LOGIN
        || error.starts_with(super::CODEX_START_FAILED)
}

fn tone(value: f32) -> i32 {
    if value >= NEAR {
        2
    } else {
        i32::from(value >= HIGH)
    }
}

fn bar(label: &str, value: f32, reset: &str) -> UsageBar {
    let value = value.clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation)]
    let pct = (value * 100.0).round() as i32;
    UsageBar {
        label: label.into(),
        value,
        pct: format!("{pct}%").into(),
        reset: reset.into(),
        tone: tone(value),
    }
}

fn bars(p: &PlanLimit) -> Vec<UsageBar> {
    let mut out = Vec::new();
    // Codex ships its 5-hour / weekly windows as `bars` too; show them once with the page's labels.
    if p.id == "codex" {
        for b in p.bars.iter() {
            let label = match b.label.as_str() {
                "5-hour" => "5-hour limit",
                "Weekly" => "Weekly · all models",
                other => other,
            };
            out.push(bar(label, b.value, &b.reset));
        }
        return out;
    }
    let or = |label: &SharedString, fallback: &str| {
        if label.is_empty() {
            fallback.to_owned()
        } else {
            label.to_string()
        }
    };
    if p.known {
        out.push(bar(
            &or(&p.five_label, "5-hour limit"),
            p.five,
            &p.five_reset,
        ));
        out.push(bar(
            &or(&p.week_label, "Weekly · all models"),
            p.week,
            &p.week_reset,
        ));
        if p.has_opus {
            out.push(bar(
                &or(&p.opus_label, "Weekly · Opus"),
                p.opus,
                &p.opus_reset,
            ));
        }
    }
    out.extend(p.bars.iter().map(|b| bar(&b.label, b.value, &b.reset)));
    out
}

/// Account name inside its family card: "Claude Code" -> "Default", "Antigravity · rkp" -> "rkp".
fn account_name(p: &PlanLimit, title: &str) -> String {
    let label = p.label.as_str();
    if p.id == "codex" || label == title || label.is_empty() {
        return "Default".to_owned();
    }
    label
        .strip_prefix(&format!("{title} · "))
        .unwrap_or(label)
        .to_owned()
}

fn account(p: &PlanLimit, title: &str) -> UsageAccount {
    let bars = bars(p);
    let peak = bars.iter().map(|b| b.value).fold(0.0_f32, f32::max);
    let error = p.error.as_str();
    let status = if error.starts_with("Login expired") {
        3
    } else if !error.is_empty() && bars.is_empty() {
        4
    } else {
        tone(peak)
    };
    // agy 缓存数字时 summary 以 "(as of 5m ago)" 结尾；只把这一段作为提示显示。
    let note = p
        .summary
        .split_once("(as of ")
        .map(|(_, rest)| format!("Last known numbers, as of {}", rest.trim_end_matches(')')))
        .unwrap_or_default();
    UsageAccount {
        id: p.id.clone(),
        name: account_name(p, title).into(),
        plan: p.plan.clone(),
        email: p.email.clone(),
        status,
        detail: p.error.clone(),
        note: note.into(),
        codex: p.id == "codex",
        reset_count: p.reset_count,
        reset_eligible: p.reset_eligible,
        bars: ModelRc::new(VecModel::from(bars)),
    }
}

fn note(provider: &str, accounts: &[UsageAccount]) -> String {
    let count = |status: i32| accounts.iter().filter(|a| a.status == status).count();
    let resets: i32 = accounts.iter().map(|a| a.reset_count.max(0)).sum();
    let mut parts = vec![provider.to_owned()];
    for (n, one, many) in [
        (count(2), "near limit", "near limit"),
        (count(1), "high use", "high use"),
        (
            usize::try_from(resets).unwrap_or(0),
            "saved reset",
            "saved resets",
        ),
        (count(3), "expired", "expired"),
        (count(4), "unavailable", "unavailable"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {}", if n == 1 { one } else { many }));
        }
    }
    parts.join(" · ")
}

pub(super) fn groups(all: &[PlanLimit]) -> Vec<UsageGroup> {
    FAMILIES
        .iter()
        .enumerate()
        .filter_map(|(index, (id, title, provider))| {
            let accounts: Vec<UsageAccount> = all
                .iter()
                .filter(|p| family(&p.id) == Some(index) && !hidden(&p.error))
                .map(|p| account(p, title))
                .collect();
            if accounts.is_empty() {
                return None;
            }
            Some(UsageGroup {
                id: (*id).into(),
                title: (*title).into(),
                note: note(provider, &accounts).into(),
                accounts: ModelRc::new(VecModel::from(accounts)),
            })
        })
        .collect()
}

pub(super) fn updated_text(last: Option<Instant>) -> String {
    let Some(last) = last else {
        return String::new();
    };
    let secs = last.elapsed().as_secs();
    match secs {
        0..=9 => "Updated just now".to_owned(),
        10..=59 => format!("Updated {secs}s ago"),
        60..=3599 => format!("Updated {}m ago", secs / 60),
        _ => format!("Updated {}h ago", secs / 3600),
    }
}

/// Writes the Usage page state; `last` is the end of the last finished fetch.
pub(super) fn render(
    window: &AppWindow,
    all: &[PlanLimit],
    loading: bool,
    redeeming: bool,
    last: Option<Instant>,
) {
    let ui = window.global::<UsageUi>();
    ui.set_groups(ModelRc::new(VecModel::from(groups(all))));
    ui.set_loading(loading);
    ui.set_redeeming(redeeming);
    ui.set_fetched(last.is_some());
    ui.set_updated(updated_text(last).into());
}

pub(super) fn tick(window: &AppWindow, last: Option<Instant>) {
    window
        .global::<UsageUi>()
        .set_updated(updated_text(last).into());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, label: &str, error: &str, five: f32) -> PlanLimit {
        PlanLimit {
            id: id.into(),
            label: label.into(),
            error: error.into(),
            known: error.is_empty(),
            five,
            reset_count: -1,
            ..PlanLimit::default()
        }
    }

    #[test]
    fn groups_by_family_and_hides_signed_out() {
        let all = [
            row("claude-code", "Claude Code", "", 0.92),
            row("claude-code-work", "Main", "Login expired; run it", 0.0),
            row("codex", "Codex", "Cannot find Codex login", 0.0),
            row("agy:a", "Antigravity · rkp", "Usage unavailable", 0.0),
        ];
        let out = groups(&all);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].title.as_str(), "Claude Code");
        let claude: Vec<UsageAccount> = out[0].accounts.iter().collect();
        assert_eq!(claude[0].name.as_str(), "Default");
        assert_eq!(claude[0].status, 2);
        assert_eq!(claude[1].status, 3);
        assert_eq!(out[0].note.as_str(), "Anthropic · 1 near limit · 1 expired");
        let agy: Vec<UsageAccount> = out[1].accounts.iter().collect();
        assert_eq!(agy[0].name.as_str(), "rkp");
        assert_eq!(agy[0].status, 4);
    }

    #[test]
    fn tones_follow_thresholds() {
        assert_eq!(tone(0.5), 0);
        assert_eq!(tone(0.78), 1);
        assert_eq!(tone(0.92), 2);
    }
}
