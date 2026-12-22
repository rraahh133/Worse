use std::path::Path;

use super::{
    authenticate, empty, header_str, json, json_response, origin_ok, read_body, Arc, Body,
    Incoming, Inner, Request, Response, SocketAddr, StatusCode, MAX_UPLOAD_BODY,
};

/// `POST /api/v1/upload`: raw body saved under `state_dir/remote-uploads/<yyyymmdd>/`, returning the
/// absolute path so the phone can attach it as `ContextItem::File`.
pub(super) async fn upload(
    inner: &Arc<Inner>,
    peer: SocketAddr,
    req: Request<Incoming>,
) -> Response<Body> {
    if let Err(status) = authenticate(inner, peer, req.headers()) {
        return empty(status);
    }
    if !origin_ok(inner, req.headers()) {
        return empty(StatusCode::FORBIDDEN);
    }
    let requested = header_str(req.headers(), "x-file-name").unwrap_or("file");
    let name = sanitize_file_name(requested);
    let Some(body) = read_body(req, MAX_UPLOAD_BODY).await else {
        return empty(StatusCode::PAYLOAD_TOO_LARGE);
    };
    if body.is_empty() {
        return json_response(
            StatusCode::OK,
            &json!({ "ok": false, "error": "empty file" }),
        );
    }
    // 上传目录以前只增不减，手机可以把磁盘写满。
    let (uploads, today) = (inner.state_dir.join("remote-uploads"), utc_day());
    let dir = uploads.join(&today);
    let max = harness_config::Limits::DEFAULT.remote_uploads_max_bytes;
    let size = body.len() as u64;
    let room = tokio::task::spawn_blocking(move || make_room(&uploads, &today, size, max)).await;
    if !room.unwrap_or(true) {
        return json_response(
            StatusCode::OK,
            &json!({ "ok": false, "error": "the phone upload folder on the computer is full for today" }),
        );
    }
    if let Err(error) = tokio::fs::create_dir_all(&dir).await {
        return json_response(
            StatusCode::OK,
            &json!({ "ok": false, "error": format!("cannot create upload dir: {error}") }),
        );
    }
    let path = dir.join(format!("{}-{name}", crate::random::hex::<8>()));
    if let Err(error) = tokio::fs::write(&path, &body).await {
        return json_response(
            StatusCode::OK,
            &json!({ "ok": false, "error": format!("cannot write upload: {error}") }),
        );
    }
    let absolute = std::path::absolute(&path).unwrap_or(path);
    json_response(
        StatusCode::OK,
        &json!({ "ok": true, "path": absolute.to_string_lossy() }),
    )
}

/// Basename only, no `..`, no separators, no control chars, at most 100 chars.
pub(super) fn sanitize_file_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = base
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '{' && *ch != '}')
        .collect();
    while name.contains("..") {
        name = name.replace("..", ".");
    }
    let trimmed = name.trim_matches(|ch: char| ch == '.' || ch.is_whitespace());
    let clipped: String = trimmed.chars().take(100).collect();
    if clipped.is_empty() {
        "file".to_owned()
    } else {
        clipped
    }
}

/// UTC `yyyymmdd` without pulling in a date crate.
pub(super) fn utc_day() -> String {
    let secs = crate::auth::now_ms() / 1000;
    let (year, month, day) = civil_from_days(i64::try_from(secs / 86_400).unwrap_or(0));
    format!("{year:04}{month:02}{day:02}")
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (year, month, day).
pub(super) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

/// Makes room for `add` bytes: while the day folders in `uploads` hold more than `max`, the oldest one goes.
/// `today` is never removed; `false` when it alone is too full.
fn make_room(uploads: &Path, today: &str, add: u64, max: u64) -> bool {
    let mut days: Vec<(String, u64)> = std::fs::read_dir(uploads)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.len() == 8 && name.bytes().all(|b| b.is_ascii_digit()))
        .map(|name| {
            let size = folder_size(&uploads.join(&name));
            (name, size)
        })
        .collect();
    days.sort_unstable();
    let mut total = days.iter().map(|(_, size)| size).sum::<u64>() + add;
    for (name, size) in days {
        if total <= max || name == today {
            break;
        }
        if std::fs::remove_dir_all(uploads.join(&name)).is_ok() {
            total -= size;
        }
    }
    total <= max
}

#[cfg(test)]
mod tests {
    use super::make_room;

    #[test]
    fn the_oldest_days_make_room_and_nothing_else_is_touched() {
        let dir = std::env::temp_dir().join(format!("harness-uploads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for day in ["20260101", "20260102", "20260103", "notes"] {
            std::fs::create_dir_all(dir.join(day)).unwrap();
            std::fs::write(dir.join(day).join("a"), [0; 100]).unwrap();
        }
        assert!(make_room(&dir, "20260103", 0, 300));
        assert!(dir.join("20260101").exists());
        assert!(make_room(&dir, "20260103", 50, 300));
        assert!(!dir.join("20260101").exists() && dir.join("20260102").exists());
        assert!(!make_room(&dir, "20260103", 300, 300));
        assert!(dir.join("20260103").exists() && dir.join("notes").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
