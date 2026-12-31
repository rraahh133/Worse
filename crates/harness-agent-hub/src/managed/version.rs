//! Version numbers of agent releases.

/// A version as its numeric parts (`v1.2.3-beta.1` → `[1, 2, 3]`); `None` for anything else.
pub(crate) fn parse(text: &str) -> Option<Vec<u64>> {
    let text = text.trim().trim_start_matches('v');
    let core = text.split(['-', '+']).next()?;
    core.split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

/// Whether `latest` is a later version than `installed` (missing parts count as 0).
pub(crate) fn is_newer(latest: &[u64], installed: &[u64]) -> bool {
    let part = |version: &[u64], i: usize| version.get(i).copied().unwrap_or(0);
    (0..latest.len().max(installed.len()))
        .map(|i| (part(latest, i), part(installed, i)))
        .find(|(new, old)| new != old)
        .is_some_and(|(new, old)| new > old)
}

/// Whether `latest` should replace `installed`; an unreadable installed version is replaced.
pub(crate) fn outdated(installed: &str, latest: &str) -> bool {
    match (parse(installed), parse(latest)) {
        (Some(old), Some(new)) => is_newer(&new, &old),
        (None, Some(_)) => true,
        _ => false,
    }
}
