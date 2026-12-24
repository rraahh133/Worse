//! Which shell commands are recursive text searches; the agent sends those to the `search` tool.

/// The commands of a shell line, each as its words: split at `|`, `;`, `&`, brackets and line ends that are
/// not inside quotes.
fn commands(line: &str) -> Vec<Vec<String>> {
    let mut out = vec![Vec::new()];
    let mut word = String::new();
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let ends_word = quote.is_none() && (c.is_whitespace() || "|;&(){}".contains(c));
        if ends_word {
            if !word.is_empty() {
                if let Some(command) = out.last_mut() {
                    command.push(std::mem::take(&mut word));
                }
            }
            if !matches!(c, ' ' | '\t') {
                out.push(Vec::new());
            }
            continue;
        }
        match quote {
            Some('"') if c == '\\' && chars.peek() == Some(&'"') => {
                chars.next();
                word.push('"');
            }
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => word.push(c),
        }
    }
    if let Some(command) = out.last_mut() {
        command.push(word);
    }
    out
}

/// `-r`, `-rn`, `-inR`, `--recursive`; not the value of another option (`-eerror`, `-A3`).
fn recursive_flag(word: &str) -> bool {
    if word == "--recursive" || word == "--dereference-recursive" {
        return true;
    }
    word.strip_prefix('-').is_some_and(|letters| {
        letters
            .chars()
            .take_while(|c| c.is_ascii_alphabetic() && !"efmABCdD".contains(*c))
            .any(|c| c == 'r' || c == 'R')
    })
}

/// Whether `command` searches a whole tree for text (`grep -r`, `findstr /s`, `Get-ChildItem -Recurse | sls`).
#[must_use]
pub fn shell_search(command: &str) -> bool {
    // 修复：原来在整条命令里找带 r 的参数，`rm -rf x; make | grep error` 这类只过滤输出的命令也被拒绝，
    // 连前面的 make 都没有执行。现在按单条命令判断，参数必须属于 grep 自己。
    let commands = commands(command);
    let at = |words: &[String], names: &[&str]| {
        words
            .iter()
            .position(|w| names.iter().any(|n| w.eq_ignore_ascii_case(n)))
    };
    let has = |words: &[String], names: &[&str]| at(words, names).is_some();
    let grep = commands.iter().any(|words| {
        at(words, &["grep", "egrep", "fgrep"]).is_some_and(|i| {
            words[i + 1..]
                .iter()
                .take_while(|w| *w != "--")
                .any(|w| recursive_flag(w))
        })
    });
    let findstr = commands
        .iter()
        .any(|words| has(words, &["findstr"]) && has(words, &["/s"]));
    let select = commands
        .iter()
        .any(|words| has(words, &["select-string", "sls"]));
    let listing = commands.iter().any(|words| {
        has(words, &["get-childitem", "gci", "dir", "ls"])
            && has(words, &["-recurse", "-r", "-rec", "-s", "/s"])
    });
    grep || findstr || (select && listing)
}
