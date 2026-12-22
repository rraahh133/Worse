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

/// What a web model may mean by `path`, most literal first: as given, then relative to the project with any
/// leading `/` dropped, then without the project's own folder name in front (`Worse/src` = `src`). A bare
/// `/`, `D:` or empty path is the project itself.
fn meanings(root: &Path, path: &str) -> Vec<PathBuf> {
    let path = path.trim().trim_matches(['"', '\'', '`']);
    let given = Path::new(path);
    let bare = given.components().all(|c| {
        matches!(
            c,
            Component::Prefix(_) | Component::RootDir | Component::CurDir
        )
    });
    if bare {
        return vec![root.to_path_buf()];
    }
    let mut out = vec![if given.is_absolute() {
        given.to_path_buf()
    } else {
        root.join(given)
    }];
    if !given.is_absolute() {
        let rel: PathBuf = given
            .components()
            .filter(|c| matches!(c, Component::Normal(_) | Component::ParentDir))
            .collect();
        if let Some(rest) = root
            .file_name()
            .and_then(|name| rel.strip_prefix(name).ok())
        {
            out.push(root.join(rest));
        }
        out.insert(1, root.join(rel));
    }
    out
}

/// `path` (absolute or relative to `root`) when it stays inside `root` after links are resolved.
pub(crate) fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let top = canonical(root);
    let options: Vec<PathBuf> = meanings(root, path).iter().map(|p| normalize(p)).collect();
    // 网页模型常写 "/"、"D:"、"Worse/src" 或 "/src"：优先取项目里真实存在的那个解释。
    let joined = options
        .iter()
        .find(|p| p.exists() && canonical(p).starts_with(&top))
        .or_else(|| options.iter().find(|p| canonical(p).starts_with(&top)))
        .unwrap_or(&options[0])
        .clone();
    let real = canonical(&joined);
    if let Ok(below) = real.strip_prefix(&top) {
        if harness_config::secrets::is_secret(below) || harness_config::secrets::in_git_dir(below) {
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
        for secret in [
            ".ssh/k",
            ".env",
            ".env.local",
            "a/server.pem",
            ".git/hooks/pre-commit",
        ] {
            assert!(super::inside(&root, secret).is_err(), "{secret}");
        }
        assert!(super::inside(&root, ".env.example").is_ok());
        assert!(super::inside(&root, ".gitignore").is_ok());
        // 网页模型的各种写法都指向项目内。
        let name = root.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(super::inside(&root, "/").unwrap(), root);
        assert_eq!(super::inside(&root, "").unwrap(), root);
        assert_eq!(super::inside(&root, "/a").unwrap(), root.join("a"));
        assert_eq!(
            super::inside(&root, &format!("{name}/a/b.txt")).unwrap(),
            root.join("a").join("b.txt")
        );
        assert_eq!(
            super::inside(&root, "\"a/b.txt\"").unwrap(),
            root.join("a").join("b.txt")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
