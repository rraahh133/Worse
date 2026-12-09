//! `GET /api/v1/file?path=<abs>[&download=1][&stat=1]`: workspace files for the phone's inline media and
//! full-screen viewer, with single `Range: bytes=` requests (video seeking, chunked relay downloads).
//!
//! Only files inside a project the desktop knows (or a session worktree) and the phone's own uploads are
//! served. The path is canonicalised first (no `..` or link escapes), `<HARNESS_HOME>` outside
//! `remote-uploads` is refused, and so are VCS/credential folders and secret-looking file names. Anything that
//! is not plain media goes out as an `application/octet-stream` attachment under a `sandbox` CSP, so a
//! workspace HTML/SVG file never runs script on this origin.

use std::path::{Path, PathBuf};

use harness_core_api::{ListProjects, ListSessions};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};

use super::{
    authenticate, empty, header, header_str, json, json_response, Arc, Body, Bytes, HeaderValue,
    Incoming, Inner, Request, Response, SocketAddr, StatusCode,
};

/// Largest body without a `Range` header.
const MAX_WHOLE: u64 = 32 * 1024 * 1024;
/// Largest slice answered for one `Range` request (open ranges are cut here; clients ask again).
const MAX_SLICE: u64 = 8 * 1024 * 1024;

/// Folders never served, whatever the root (compared case-insensitively).
const DENY_DIRS: &[&str] = &[
    ".git", ".ssh", ".aws", ".gnupg", ".azure", ".kube", ".docker",
];
/// File names never served.
const DENY_FILES: &[&str] = &[
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".git-credentials",
    "providers.json",
    "remote.json",
    "accounts.json",
    "auth.json",
    "credentials.json",
    "credentials",
    ".credentials.json",
    "decision.json",
];
const DENY_EXT: &[&str] = &["pem", "key", "p12", "pfx", "keystore", "jks", "kdbx", "ppk"];

/// Types a browser may show inline.
const INLINE: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("pdf", "application/pdf"),
];

pub(super) async fn file(
    inner: &Arc<Inner>,
    peer: SocketAddr,
    req: &Request<Incoming>,
) -> Response<Body> {
    if let Err(status) = authenticate(inner, peer, req.headers()) {
        return empty(status);
    }
    let query = req.uri().query().unwrap_or_default();
    let Some(raw) = param(query, "path").filter(|p| !p.is_empty()) else {
        return empty(StatusCode::BAD_REQUEST);
    };
    let path = match allowed(inner, &raw).await {
        Ok(path) => path,
        Err(status) => return empty(status),
    };
    let Ok(meta) = tokio::fs::metadata(&path).await else {
        return empty(StatusCode::NOT_FOUND);
    };
    let size = meta.len();
    let (mime, inline) = mime_of(&path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if param(query, "stat").is_some() {
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis());
        return json_response(
            StatusCode::OK,
            &json!({ "ok": true, "name": name, "size": size, "mime": mime, "inline": inline,
                     "modified": u64::try_from(modified).unwrap_or(0) }),
        );
    }
    let range = header_str(req.headers(), header::RANGE).map(|value| parse_range(value, size));
    let (start, end, partial) = match range {
        Some(Some((start, end))) => (start, end.min(start + MAX_SLICE - 1), true),
        Some(None) => {
            let mut res = empty(StatusCode::RANGE_NOT_SATISFIABLE);
            put(&mut res, header::CONTENT_RANGE, &format!("bytes */{size}"));
            return res;
        }
        None if size > MAX_WHOLE => {
            return json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                &json!({ "ok": false, "error": "file too large; request a byte range" }),
            );
        }
        None => (0, size.saturating_sub(1), false),
    };
    let bytes = if size == 0 {
        Vec::new()
    } else {
        match read_slice(&path, start, end).await {
            Ok(bytes) => bytes,
            Err(_) => return empty(StatusCode::NOT_FOUND),
        }
    };
    let mut res = Response::new(Body::from(Bytes::from(bytes)));
    if partial {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
        put(
            &mut res,
            header::CONTENT_RANGE,
            &format!("bytes {start}-{end}/{size}"),
        );
    }
    put(&mut res, header::CONTENT_TYPE, mime);
    put(&mut res, header::ACCEPT_RANGES, "bytes");
    put(&mut res, header::CACHE_CONTROL, "private, max-age=300");
    put(&mut res, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    let download = param(query, "download").is_some();
    if !inline || download {
        put(
            &mut res,
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'",
        );
        let ascii: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() && c != '"' && c != '\\' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        put(
            &mut res,
            header::CONTENT_DISPOSITION,
            &format!("attachment; filename=\"{ascii}\""),
        );
    }
    res
}

fn put(res: &mut Response<Body>, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        res.headers_mut().insert(name, value);
    }
}

async fn read_slice(path: &Path, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(std::io::SeekFrom::Start(start)).await?;
    let len = usize::try_from(end - start + 1).unwrap_or(0);
    let mut buf = vec![0_u8; len];
    file.read_exact(&mut buf).await?;
    Ok(buf)
}

/// `(mime, may be shown inline)`.
pub(crate) fn mime_of(path: &Path) -> (&'static str, bool) {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    INLINE
        .iter()
        .find(|(e, _)| *e == ext)
        .map_or(("application/octet-stream", false), |(_, mime)| {
            (mime, true)
        })
}

/// One `bytes=` range → inclusive `(start, end)`; `None` when unsatisfiable or malformed.
pub(crate) fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let spec = value.trim().strip_prefix("bytes=")?.trim();
    if spec.contains(',') || size == 0 {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        let suffix: u64 = last.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some((size.saturating_sub(suffix), size - 1));
    }
    let start: u64 = first.parse().ok()?;
    let end = if last.is_empty() {
        size - 1
    } else {
        last.parse::<u64>().ok()?.min(size - 1)
    };
    (start <= end && start < size).then_some((start, end))
}

/// Value of `key` in a query string, percent-decoded (`+` stays a plus).
pub(crate) fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (k == key).then(|| percent_decode(v)).flatten()
    })
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// True when a name on the way to the file is a credential folder or the file looks like a secret.
pub(crate) fn denied(path: &Path) -> bool {
    let lower = |s: &std::ffi::OsStr| s.to_string_lossy().to_ascii_lowercase();
    if path.components().any(|c| {
        let name = lower(c.as_os_str());
        DENY_DIRS.contains(&name.as_str())
    }) {
        return true;
    }
    let Some(name) = path.file_name().map(lower) else {
        return true;
    };
    let ext = path.extension().map(lower).unwrap_or_default();
    DENY_FILES.contains(&name.as_str())
        || DENY_EXT.contains(&ext.as_str())
        || name == ".env"
        || name.starts_with(".env.")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
}

/// Canonical path of `raw` when it may be served.
async fn allowed(inner: &Arc<Inner>, raw: &str) -> Result<PathBuf, StatusCode> {
    let wanted = Path::new(raw);
    if raw.contains('\0') || !wanted.is_absolute() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let real = tokio::fs::canonicalize(wanted)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !tokio::fs::metadata(&real).await.is_ok_and(|m| m.is_file()) || denied(&real) {
        return Err(StatusCode::FORBIDDEN);
    }
    let uploads = canonical(&inner.state_dir.join("remote-uploads")).await;
    if uploads.as_ref().is_some_and(|dir| real.starts_with(dir)) {
        return Ok(real);
    }
    // 安全：HARNESS_HOME 里有密钥和设备令牌，即使它恰好在某个项目目录下也不提供。
    if let Some(home) = canonical(&inner.state_dir).await {
        if real.starts_with(&home) {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    for root in roots(inner).await {
        if canonical(Path::new(&root))
            .await
            .is_some_and(|dir| real.starts_with(&dir))
        {
            return Ok(real);
        }
    }
    Err(StatusCode::FORBIDDEN)
}

async fn canonical(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    tokio::fs::canonicalize(path).await.ok()
}

/// Known project folders plus the worktrees of recent sessions.
async fn roots(inner: &Arc<Inner>) -> Vec<String> {
    let mut out: Vec<String> = inner
        .core
        .list_projects(ListProjects::default())
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.workspace_path)
        .collect();
    let sessions = inner
        .core
        .list_sessions(ListSessions {
            limit: Some(500),
            ..ListSessions::default()
        })
        .await
        .unwrap_or_default();
    for session in sessions {
        out.push(session.workspace_path);
        if let Some(tree) = session.worktree {
            out.push(tree.path);
        }
    }
    out.retain(|root| !root.trim().is_empty());
    out.sort();
    out.dedup();
    out
}
