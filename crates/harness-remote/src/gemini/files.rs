//! Project-folder confinement and the tree listing of the web AI apps. The file tools themselves are the
//! API agent's (`harness_api_agent::builtin`), so web models read, search and edit exactly like it.

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

const LIST_MAX: usize = 1000;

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

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn paths_stay_inside_the_project() {
        let root =
            std::env::temp_dir().join(format!("harness-gemini-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(
            root.join("a/b.txt"),
            "one
",
        )
        .unwrap();
        let tree = super::list_directory(&root, &json!({})).unwrap();
        assert!(
            tree.contains(
                "a/
a/b.txt"
            ),
            "{tree}"
        );
        let top = super::list_directory(&root, &json!({"depth": 1})).unwrap();
        assert!(!top.contains("b.txt"), "{top}");
        assert!(super::inside(&root, "a/b.txt").is_ok());
        assert!(super::inside(&root, "../x").is_err());
        assert!(super::inside(&root, ".ssh/k").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
