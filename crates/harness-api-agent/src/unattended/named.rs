//! The files a task names. A run that studies for long and writes nothing is told which of them are not there:
//! a plain question whether everything is in place was passed over again and again.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::llm::content_text;

/// Directory entries looked at for names without a full path. In a larger place such names are left out.
const LOOK: usize = 20_000;
/// Names in one note.
const SHOWN: usize = 6;
/// Endings a name without a full path must have. Others are most often a call, a module or an address
/// (`json.load`, `os.path`, `example.com`).
const ENDINGS: &str = "7z adoc asm avi awk bam bash bat bed bib bin bmp bz2 c cbl cc cer cfg cif clj cmake cob conf \
    cpp cpy crt cs csr css csv cxx dat db deb der diff dll doc docx eml epub erl exe f90 fa fasta fastq flac fq gcode \
    geojson gff gguf gif go gpg gql gradle graphql gz h h5 hdf5 hex hpp hs htm html ics img ini ipynb iso jar java jl \
    jpeg jpg js json jsonc jsonl jsx key kt lean lisp lock log lst lua md mjs mk ml mov mp3 mp4 mps npy npz obj odt ogg \
    onnx out parquet pas patch pcap pdb pdf pem pgn php pkl pl ply png ppm pptx properties proto ps1 pt pth pub py pyi \
    pyx qcow2 r rar rb rkt rpm rs rst rtf safetensors sam sass scala scm scss sdf service sh so sol sql sqlite sqlite3 \
    srt stl sv svelte svg swift tar tcl tex tf tgz tif tiff toml ts tsv tsx ttf txt v vb vcf vhd vhdl vim vtt vue wasm \
    wat wav webm webp whl woff2 xls xlsx xml xsd xsl xz yaml yml zig zip zst";

/// The files that the task, the first of `messages`, names and that are not there.
pub fn missing_files(messages: &[Value], cwd: &Path) -> Vec<String> {
    let first = task_text(messages);
    let task = first.as_str();
    let used = |name: &str| {
        messages
            .iter()
            .filter_map(|m| m["tool_calls"].as_array())
            .flatten()
            .filter_map(|call| call["function"]["arguments"].as_str())
            .any(|arguments| arguments.contains(name))
    };
    missing(task, cwd, used)
}

/// The task, the first of `messages`, without the notes that were appended to it.
fn task_text(messages: &[Value]) -> String {
    let first = messages
        .first()
        .and_then(|m| content_text(m.get("content")))
        .unwrap_or_default();
    first
        .split("\n\n[Harness]")
        .next()
        .unwrap_or_default()
        .into()
}

/// How long ago a file last changed: below `cwd`, among those the task names or among those a file tool wrote. A
/// command changes files as well, so looking at what the file tools wrote is not enough. `None` when that is not
/// known: the task was dropped from `messages`, or there is too much to look at.
pub fn last_change(messages: &[Value], cwd: &Path) -> Option<Duration> {
    messages.first()?;
    let task = task_text(messages);
    // A directory changes when something in it is made, renamed or removed.
    let newest = below(VecDeque::from([cwd.to_path_buf()]))?
        .into_iter()
        .chain([cwd.to_path_buf()])
        .chain(named(&task).iter().map(|name| cwd.join(name)))
        .chain(written(messages).map(|path| cwd.join(path)))
        .filter_map(|path| path.metadata().ok()?.modified().ok())
        .max()?;
    SystemTime::now().duration_since(newest).ok()
}

/// Whether a file tool was used on anything but a temporary file.
pub fn begun(messages: &[Value]) -> bool {
    written(messages).next().is_some()
}

/// The paths the run wrote itself, scratch files aside.
fn written(messages: &[Value]) -> impl Iterator<Item = PathBuf> + '_ {
    messages
        .iter()
        .filter_map(|m| m["tool_calls"].as_array())
        .flatten()
        .map(|call| &call["function"])
        .filter(|function| matches!(function["name"].as_str(), Some("edit_file" | "write_file")))
        .filter_map(|function| serde_json::from_str::<Value>(function["arguments"].as_str()?).ok())
        .filter_map(|arguments| arguments["path"].as_str().map(PathBuf::from))
        .filter(|path| !path.starts_with("/tmp") && !path.starts_with(std::env::temp_dir()))
}

/// The files `task` names that do not exist, in its order. One without a full path may be meant anywhere: it counts
/// as there when it is below `cwd` or below a directory the task names, or once a call has `used` its name.
fn missing(task: &str, cwd: &Path, used: impl Fn(&str) -> bool) -> Vec<String> {
    let names = named(task);
    let mut gone: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !cwd.join(name).exists() && !elsewhere(name))
        .filter(|name| name.starts_with('/') || !used(name))
        .collect();
    if gone.iter().any(|name| !name.starts_with('/')) {
        let places = names
            .iter()
            .map(|name| cwd.join(name))
            .filter(|path| path.is_dir());
        let found = below(std::iter::once(cwd.to_path_buf()).chain(places).collect());
        gone.retain(|name| {
            name.starts_with('/')
                || found
                    .as_ref()
                    .is_some_and(|found| !found.iter().any(|path| path.ends_with(name)))
        });
    }
    // Of `/app/ssl/`, `/app/ssl/a.key` and `a.key` only the one in the middle says something.
    let more = |name: &str, other: &str| {
        other != name && (Path::new(other).starts_with(name) || Path::new(other).ends_with(name))
    };
    gone.iter()
        .filter(|name| !gone.iter().any(|other| more(name, other)))
        .take(SHOWN)
        .map(|name| (*name).to_owned())
        .collect()
}

/// The routes of a server look like paths too (`/api/users`): a real one starts at a directory that exists.
fn elsewhere(name: &str) -> bool {
    let first = name
        .strip_prefix('/')
        .and_then(|rest| rest.split('/').next());
    first.is_some_and(|dir| !Path::new("/").join(dir).is_dir())
}

/// The words of `task` that look like a path or a file name.
fn named(task: &str) -> Vec<&str> {
    let ends = |c: char| c.is_whitespace() || "\"'`()[]{}<>,;=|*$".contains(c);
    let mut names = Vec::new();
    let mut before = ' ';
    for piece in task.split_inclusive(ends) {
        let word = piece.trim_end_matches(ends);
        let after = piece[word.len()..].chars().next().unwrap_or(' ');
        // `np.log(` is a call; `/app/run-*`, `$HOME/a.txt` and `out_<n>.txt` are patterns.
        let part = "(<{*$".contains(after) || ">}*$".contains(before);
        before = after;
        let word = word.trim_end_matches(['.', '!', '?', ':']);
        if !part && is_file(word) && !names.contains(&word) {
            names.push(word);
        }
    }
    names
}

fn is_file(word: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || "/._+-".contains(c);
    if !word.starts_with(|c: char| c.is_alphanumeric() || c == '/' || c == '.')
        || !word.chars().all(plain)
        || word.contains("//")
    {
        return false;
    }
    if let Some(path) = word.strip_prefix('/') {
        return path.trim_end_matches('/').contains('/');
    }
    let (dirs, name) = word.rsplit_once('/').unwrap_or(("", word));
    let Some((stem, end)) = name.rsplit_once('.') else {
        return false;
    };
    // `github.com/a/b.py` is an address, `Node.js` a product and `threading.Lock` a class.
    let address = dirs
        .split('/')
        .next()
        .is_some_and(|first| first.trim_start_matches('.').contains('.'));
    let product = end == "js" && dirs.is_empty() && stem.starts_with(char::is_uppercase);
    let small = end.to_ascii_lowercase();
    let one_case = end == small || end == end.to_ascii_uppercase();
    !stem.is_empty()
        && !address
        && !product
        && one_case
        && ENDINGS.split(' ').any(|known| known == small)
}

/// Files and directories below `dirs` without hidden ones; `None` when there are too many to look at.
fn below(mut dirs: VecDeque<PathBuf>) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop_front() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if found.len() == LOOK {
                return None;
            }
            // A link to a directory is not followed.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                dirs.push_back(entry.path());
            }
            found.push(entry.path());
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn paths_and_file_names_are_found_in_a_task() {
        let task = "Rewrite /app/src/main.cbl in Python, save it as `/app/main.py`. It reads data/IN.DAT (see \
                    https://example.com/a/b.html). Put logs in /var/log/x/ and call it vm.js: `node vm.js`. \
                    /app/main.py must take --out=/tmp/x/out.csv! archive.tar.gz stays.";
        assert_eq!(
            named(task),
            [
                "/app/src/main.cbl",
                "/app/main.py",
                "data/IN.DAT",
                "/var/log/x/",
                "vm.js",
                "/tmp/x/out.csv",
                "archive.tar.gz"
            ]
        );
    }

    #[test]
    fn calls_addresses_versions_and_patterns_are_no_files() {
        let task = "Fix it, i.e. all of v1.2, e.g. with json.load(f), np.log(x), pathlib.Path, threading.Lock or \
                    json.load; ask me@example.com or github.com/a/b.py. Node.js writes one out_<n>.txt, \
                    run-*.log, $HOME/a.txt, {name}.csv and ${DIR}/b.txt per run. GET /status answers and/or \
                    waits at 5 p.m. ... done.";
        assert_eq!(named(task), Vec::<&str>::new());
    }

    #[test]
    fn a_scratch_file_is_no_beginning() {
        let call = |name: &str, path: &str| {
            let arguments = serde_json::json!({"path": path, "content": "x"}).to_string();
            serde_json::json!({"role": "assistant", "tool_calls": [
                {"function": {"name": name, "arguments": arguments}}
            ]})
        };
        assert!(!begun(&[
            call("read_file", "src/a.rs"),
            call("write_file", "/tmp/try.py")
        ]));
        assert!(begun(&[call("edit_file", "src/a.rs")]));
        assert!(begun(&[call("write_file", "/app/a.py")]));
    }

    #[test]
    fn a_change_is_seen_whoever_made_it() {
        let root = std::env::temp_dir().join(format!("harness-change-{}", std::process::id()));
        let (cwd, away) = (root.join("app"), root.join("away.csv"));
        let deep = cwd.join("src/a.rs");
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        std::fs::write(&deep, "").unwrap();
        std::fs::write(&away, "").unwrap();
        // A time ahead of now gives no age: that shows here which files are looked at.
        let ahead = |path: &Path, seconds: u64| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            let time = SystemTime::now() + Duration::from_secs(seconds);
            file.set_modified(time).unwrap();
        };
        let task = |text: &str| vec![serde_json::json!({"role": "user", "content": text})];
        let plain = task("Nothing is named here.");
        let since = last_change(&plain, &cwd).unwrap();
        assert!(since < Duration::from_secs(60), "{since:?}");
        assert_eq!(last_change(&[], &cwd), None);
        // One that no task names and no file tool wrote, as a command leaves it.
        ahead(&deep, 3600);
        assert_eq!(last_change(&plain, &cwd), None);
        std::fs::remove_file(&deep).unwrap();
        // One elsewhere counts when the task names it or a file tool wrote it.
        ahead(&away, 3600);
        assert!(last_change(&plain, &cwd).is_some());
        assert_eq!(last_change(&task("Write ../away.csv now."), &cwd), None);
        let arguments = serde_json::json!({"path": "../away.csv", "content": "x"}).to_string();
        let mut wrote = plain;
        wrote.push(serde_json::json!({"role": "assistant", "tool_calls": [
            {"function": {"name": "write_file", "arguments": arguments}}
        ]}));
        assert_eq!(last_change(&wrote, &cwd), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_files_that_are_nowhere_are_missing() {
        let dir = std::env::temp_dir().join(format!("harness-named-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("src/deep/IN.DAT"), "").unwrap();
        std::fs::write(dir.join(".git/hidden.txt"), "").unwrap();
        let task = "Read IN.DAT and deep/IN.DAT, write out/a.csv, a.csv, vm.js and hidden.txt; \
                    /no-such-root/x.txt is a route.";
        let list = |used: &str| missing(task, &dir, |name| name == used);
        assert_eq!(list(""), ["out/a.csv", "vm.js", "hidden.txt"]);
        assert_eq!(list("hidden.txt"), ["out/a.csv", "vm.js"]);
        std::fs::write(dir.join("vm.js"), "").unwrap();
        assert_eq!(list(""), ["out/a.csv", "hidden.txt"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
