//! Names of secret files in a word, also written so that they do not look like one.

use std::path::Path;

use super::Verdict;

/// Names a wildcard is tried against: `cat .e*` reads what `cat .env` reads.
const SECRET_SAMPLES: &[&str] = &[
    ".env",
    ".env.local",
    ".npmrc",
    "auth.json",
    "credentials.json",
    "id_rsa",
    "server.key",
    "server.pem",
];
/// Parts of a word that can be a path: the word itself, then what is left between characters paths rarely have,
/// also after a `:` (`HEAD:.env`).
pub(super) fn parts(word: &str) -> Vec<&str> {
    let mut out = vec![word];
    let keep = |c: char| c.is_alphanumeric() || "._~/-+@:$*?".contains(c);
    for part in word.split(|c| !keep(c)).filter(|p| !p.is_empty()) {
        out.push(part);
        match part.split_once(':') {
            Some((head, rest)) if head.len() > 1 && !rest.starts_with("//") => {
                out.extend([head, rest]);
            }
            _ => {}
        }
    }
    out
}

/// `*` and `?` match as in a shell.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            glob(&pattern[1..], text) || (!text.is_empty() && glob(pattern, &text[1..]))
        }
        (Some(b'?'), Some(_)) => glob(&pattern[1..], &text[1..]),
        (Some(a), Some(b)) if a == b => glob(&pattern[1..], &text[1..]),
        _ => false,
    }
}

/// `.[e]nv` as `.?nv`: a character class counts as any character.
fn classes(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((_, after)) = after.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push('?');
        rest = after;
    }
    out + rest
}

pub(super) fn secret(part: &str) -> Verdict {
    let part = part.to_lowercase();
    // Windows 会忽略文件名末尾的点和空格：`auth.json.` 打开的就是 auth.json。
    let part = part.trim_end_matches(['.', ' ']);
    let name = part.rsplit('/').next().unwrap_or_default();
    if part.split('/').any(|dir| dir == ".harness") {
        return Verdict::Blocked("Harness's own data is off limits");
    }
    if harness_config::secrets::is_login(Path::new(part)) {
        return Verdict::Blocked("logins, tokens and SSH keys are off limits");
    }
    // 单独的 "credentials" 多半是搜索词，不是文件。
    if name.contains('.') && harness_config::secrets::is_secret(Path::new(name)) {
        return Verdict::Confirm("names a file that usually holds secrets");
    }
    let name = classes(name);
    if name.contains(['*', '?'])
        && name.bytes().any(|b| b != b'*')
        && SECRET_SAMPLES
            .iter()
            .any(|s| glob(name.as_bytes(), s.as_bytes()))
    {
        return Verdict::Confirm("uses a wildcard that can match secret files");
    }
    Verdict::Run
}

/// The strictest verdict on what `text` names.
pub(super) fn word(text: &str) -> Verdict {
    parts(text)
        .into_iter()
        .fold(Verdict::Run, |worst, part| worst.max(secret(part)))
}

/// `AUTH~1.JSO`: the short name Windows keeps for a long one.
pub(super) fn short_name(part: &str) -> bool {
    let name = part.rsplit('/').next().unwrap_or_default();
    name.split_once('~').is_some_and(|(head, rest)| {
        !head.is_empty() && rest.starts_with(|c: char| c.is_ascii_digit())
    })
}
