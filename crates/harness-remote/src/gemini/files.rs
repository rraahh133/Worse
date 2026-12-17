//! File tools of the Gemini Web app, confined to the chosen project folder.

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

const READ_LINES: usize = 2000;
const LINE_MAX: usize = 2000;
const READ_BYTES_MAX: u64 = 10 * 1024 * 1024;
const LIST_MAX: usize = 1000;
const SEARCH_MAX: usize = 200;

pub(crate) fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Canonical form of `path`, also for files that do not exist yet (deepest existing ancestor).
fn canonical(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
            break;
        };
        rest.push(name);
        if !existing.pop() {
            break;
        }
    }
    let mut out = std::fs::canonicalize(&existing).unwrap_or(existing);
    for name in rest.into_iter().rev() {
        out.push(name);
    }
    out
}

/// `path` (absolute or relative to `root`) when it stays inside `root` after links are resolved.
pub(crate) fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let given = Path::new(path.trim());
    let joined = if given.is_absolute() {
        normalize(given)
    } else {
        normalize(&root.join(given))
    };
    let real = canonical(&joined);
    if real.starts_with(canonical(root)) {
        let secret = real.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some(".ssh" | ".git-credentials" | ".env")
            )
        });
        if secret {
            return Err(format!("{path} is off limits"));
        }
        Ok(joined)
    } else {
        Err(format!("{path} is outside the project folder"))
    }
}

pub(crate) fn read_file(root: &Path, args: &Value) -> Result<String, String> {
    let path = inside(root, str_arg(args, "path").ok_or("path is required")?)?;
    let meta = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > READ_BYTES_MAX {
        return Err("file is larger than 10 MB".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Err("binary file".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    let offset = args
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(READ_LINES, |n| usize::try_from(n).unwrap_or(READ_LINES));
    let mut out = String::new();
    let skip = usize::try_from(offset - 1).unwrap_or(usize::MAX);
    for (n, line) in text.lines().enumerate().skip(skip).take(limit) {
        let line: String = line.chars().take(LINE_MAX).collect();
        let _ = writeln!(out, "{:>6}\t{line}", n + 1);
    }
    if out.is_empty() {
        out.push_str("(no lines in that range)");
    }
    Ok(out)
}

/// Folders a tree listing does not open (build output, dependencies, VCS data).
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    "__pycache__",
    ".venv",
];

/// Sorted entries of one folder: `(name, is_dir)`.
fn entries(path: &Path) -> std::io::Result<Vec<(String, bool)>> {
    let mut names: Vec<(String, bool)> = std::fs::read_dir(path)?
        .filter_map(Result::ok)
        .map(|e| {
            let dir = e.file_type().is_ok_and(|t| t.is_dir());
            (e.file_name().to_string_lossy().into_owned(), dir)
        })
        .collect();
    names.sort_unstable();
    Ok(names)
}

fn tree(path: &Path, prefix: &str, depth: u64, out: &mut Vec<String>) {
    let Ok(names) = entries(path) else { return };
    for (name, dir) in names {
        if out.len() > LIST_MAX {
            return;
        }
        if !dir {
            out.push(format!("{prefix}{name}"));
            continue;
        }
        out.push(format!("{prefix}{name}/"));
        if depth > 1 && !SKIP_DIRS.contains(&name.as_str()) {
            tree(
                &path.join(&name),
                &format!("{prefix}{name}/"),
                depth - 1,
                out,
            );
        }
    }
}

pub(crate) fn list_directory(root: &Path, args: &Value) -> Result<String, String> {
    let path = inside(root, str_arg(args, "path").unwrap_or("."))?;
    entries(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // 只列一层时模型很少继续深入，回答就很浅：默认列两层。
    let depth = args
        .get("depth")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .clamp(1, 4);
    let mut names = Vec::new();
    tree(&path, "", depth, &mut names);
    let more = names.len() > LIST_MAX;
    names.truncate(LIST_MAX);
    let mut out = names.join("\n");
    if more {
        let _ = write!(
            out,
            "\n… more entries; list a subfolder or use a smaller depth"
        );
    }
    Ok(out)
}

pub(crate) fn write_file(root: &Path, args: &Value) -> Result<String, String> {
    let path = inside(root, str_arg(args, "path").ok_or("path is required")?)?;
    let content = str_arg(args, "content").ok_or("content is required")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(format!(
        "Wrote {} ({} bytes)",
        path.display(),
        content.len()
    ))
}

pub(crate) fn edit_file(root: &Path, args: &Value) -> Result<String, String> {
    let path = inside(root, str_arg(args, "path").ok_or("path is required")?)?;
    let old = str_arg(args, "old_string").ok_or("old_string is required")?;
    let new = str_arg(args, "new_string").ok_or("new_string is required")?;
    if old.is_empty() {
        return Err("old_string is empty".into());
    }
    let all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let count = text.matches(old).count();
    let replaced = match count {
        0 => return Err("old_string was not found; read the file again".into()),
        1 => text.replacen(old, new, 1),
        _ if all => text.replace(old, new),
        n => {
            return Err(format!(
                "old_string matches {n} times; add context or set replace_all"
            ))
        }
    };
    std::fs::write(&path, replaced).map_err(|e| e.to_string())?;
    Ok(format!(
        "Edited {} ({count} replacement(s))",
        path.display()
    ))
}

/// Text search over the project (respects .gitignore); `path` narrows it to a sub folder or file.
pub(crate) fn search(root: &Path, args: &Value) -> Result<String, String> {
    let pattern = str_arg(args, "pattern").ok_or("pattern is required")?;
    let scope = match str_arg(args, "path") {
        Some(p) => Some(inside(root, p)?),
        None => None,
    };
    let root_text = root.to_string_lossy().into_owned();
    let cancel = harness_search::CancellationToken::new();
    let index = harness_search::build_index(&root_text, &cancel).map_err(|e| e.to_string())?;
    let options = harness_search::TextSearchOptions {
        query: pattern.to_owned(),
        is_regex: args.get("regex").and_then(Value::as_bool).unwrap_or(true),
        case_sensitive: args
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        max_results: if scope.is_some() {
            SEARCH_MAX * 20
        } else {
            SEARCH_MAX
        },
        max_file_bytes: 2 * 1024 * 1024,
    };
    let mut found = Vec::new();
    let summary =
        harness_search::search_text(&index, &root_text, &options, &cancel, &mut |batch| {
            found.extend(batch);
        })
        .map_err(|e| e.to_string())?;
    let mut out = String::new();
    let mut shown = 0;
    for m in &found {
        if let Some(scope) = &scope {
            if !normalize(&root.join(&m.relative_path)).starts_with(scope) {
                continue;
            }
        }
        if shown == SEARCH_MAX {
            out.push_str("… more matches; narrow the pattern or path\n");
            break;
        }
        let _ = writeln!(out, "{}:{}: {}", m.relative_path, m.line, m.text.trim_end());
        shown += 1;
    }
    if out.is_empty() {
        out.push_str("No matches.");
    } else if summary.truncated && shown < SEARCH_MAX {
        out.push_str("… stopped early; narrow the pattern or path\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn files_stay_inside_the_project() {
        let root =
            std::env::temp_dir().join(format!("harness-gemini-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert!(
            super::write_file(&root, &json!({"path": "a/b.txt", "content": "one\ntwo\n"})).is_ok()
        );
        assert!(super::read_file(&root, &json!({"path": "a/b.txt"}))
            .unwrap()
            .contains("2\ttwo"));
        assert!(super::edit_file(
            &root,
            &json!({"path": "a/b.txt", "old_string": "two", "new_string": "three"})
        )
        .is_ok());
        let tree = super::list_directory(&root, &json!({})).unwrap();
        assert!(tree.contains("a/\na/b.txt"), "{tree}");
        let top = super::list_directory(&root, &json!({"depth": 1})).unwrap();
        assert!(!top.contains("b.txt"), "{top}");
        assert!(super::read_file(&root, &json!({"path": "../x"})).is_err());
        assert!(super::write_file(&root, &json!({"path": ".ssh/k", "content": ""})).is_err());
        let found = super::search(&root, &json!({"pattern": "thr"})).unwrap();
        assert!(found.contains("a/b.txt:2: three"), "{found}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
