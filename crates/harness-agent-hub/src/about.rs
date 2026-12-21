//! What a fresh agent session is told about Harness itself.
//!
//! An agent gets Harness's tools through MCP servers, but nothing said what "Harness" is: asked "what can you
//! do in this harness?", a model went looking through the application's files instead of naming its tools.
//! This block names the servers attached to the session and what each is for.

/// Which optional servers this session has.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attached {
    /// `harness-delegate` with the `delegate` tool (top-level sessions).
    pub delegate: bool,
    /// `harness-delegate` as a subagent: it can only report to its parent.
    pub child: bool,
    /// `harness-computer` (the shipped app).
    pub computer: bool,
    /// The project's Graphify graph server.
    pub graph: bool,
    /// The FigCraft plugin (`figcraft` server).
    pub figcraft: bool,
    /// FigCraft attached to the window the user watches (false = headless).
    pub figcraft_live: bool,
}

/// The block for the first prompt of a fresh agent session.
#[must_use]
pub fn block(attached: Attached) -> String {
    let mut text = String::from(
        "<harness>\nYou are running inside Worse Harness, a desktop app that runs coding agents side by \
side; another agent may continue this session later. Besides your own tools, Harness gives you these \
through MCP servers:\n\
- harness-memory: `memory_search`, `memory_add`, `memory_forget`, `memory_recent`, `memory_session` (a \
local memory shared by every agent and session), `memory_read` / `memory_write` (the MEMORY.md documents), \
`session_notes_read` / `session_notes_write` (working notes of this session, handed to whoever continues \
it).\n",
    );
    if attached.delegate {
        text.push_str(
            "- harness-delegate: `list_agents`, `delegate`, `subagent_wait`, `subagent_message`: give a \
sub-task to another agent or model as a subagent and collect its result; `claim_paths` / `release_paths` \
keep parallel subagents off the same files.\n",
        );
    } else if attached.child {
        text.push_str(
            "- harness-delegate: you are a subagent here. `notify_parent` reports to the session that \
started you; `claim_paths` / `release_paths` reserve the files you edit.\n",
        );
    }
    if attached.computer {
        text.push_str(
            "- harness-computer: `screenshot`, `open`, `click`, `type`, `key`, `scroll`, `drag`, `actions`, \
`windows`, `elements`: see and control this computer. It works only while the session's mode is Machine. Every action \
returns the screen after it, so do not take a screenshot after an action; batch predictable steps with \
`actions`; start apps, URLs and files with `open` (one step, e.g. a search URL) instead of clicking through \
menus; on Windows `elements` lists the clickable controls of the window in front with their centres, so \
you can click a control by its number (`mark: N`) instead of reading it off the image.\n",
        );
        if attached.delegate {
            text.push_str(
                "  For a goal of several screen steps, call harness-delegate `computer_task` with the goal: a fast \
executor model does the clicking and typing and reports back, which is quicker than steering each step \
yourself.\n",
            );
        }
        // 内置浏览器与电脑操作同时提供（同一个程序的辅助模式）。
        text.push_str(
            "- harness-browser: `browser_navigate`, `browser_snapshot`, `browser_click`, `browser_type`, \
`browser_screenshot`, `browser_tabs` …: a browser of Harness's own that the user watches in the Browser \
widget. Use it for web tasks (it never touches the user's mouse, keyboard or own browser).\n",
        );
    }
    if attached.graph {
        text.push_str(
            "- graphify: `query_graph`, `get_node`, `get_neighbors`, `shortest_path`, `god_nodes`: the \
knowledge graph of this project.\n",
        );
    }
    if attached.figcraft {
        // FigCraft 插件：告诉 agent 设计工作用 figcraft，并说明用户是否在实时看窗口。
        text.push_str(if attached.figcraft_live {
            "- figcraft: the user's FigCraft design app (interface design: frames, components, auto layout, \
styles). Every call edits the document open in the FigCraft window the user is watching live, so design work \
belongs there, not in an HTML mock-up. Build with `batch` / `create_node` / `set_properties` and components, \
check with `inspect_document` and `screenshot`, and read the server's own instructions first. Do not save or \
export unless asked; `agent_folders` says where files go.\n"
        } else {
            "- figcraft: FigCraft design engine without a window (headless), limited to this project folder: \
create and edit .figcraft designs, check them with `inspect_document` and `screenshot`, then `save_file` or \
`export` into the project. Read the server's own instructions first.\n"
        });
    }
    text.push_str(
        "When the user asks what you can do in Harness or which tools you have, answer from this list \
and your own tool list; do not inspect the application's files to find out.\n</harness>",
    );
    text
}

pub const STYLE: &str = "<harness-style>\n\
Replies: put the answer or result first. No greeting, preamble, restating the request, narration of your \
steps or closing offer. Status and concept questions get one or two sentences. After editing files, name \
them with file:line and say what changed; do not paste the code back. Never shorten code with `// ...` and \
never drop error handling or validation to save space. Keep one-line warnings about security, data loss \
and unverified assumptions.\n\
Input: search before reading and give every search a path or glob, never the drive root or home folder; \
list matching files first when you only need where something is. Read line ranges, not whole large files. \
Use compact commands (`git status -s`, `git log --oneline -n 10`). From a failing build or test read only \
the error lines. Do not open lockfiles, build output or vendored dependencies.\n</harness-style>";

#[cfg(test)]
mod tests {
    use super::{block, Attached, STYLE};

    #[test]
    fn style_block_stays_small() {
        assert!(STYLE.starts_with("<harness-style>") && STYLE.ends_with("</harness-style>"));
        assert!(STYLE.len() < 1400, "{}", STYLE.len());
    }

    #[test]
    fn names_only_the_servers_the_session_has() {
        let all = block(Attached {
            delegate: true,
            child: false,
            computer: true,
            graph: true,
            figcraft: true,
            figcraft_live: true,
        });
        assert!(all.starts_with("<harness>") && all.ends_with("</harness>"));
        for name in [
            "harness-memory",
            "`delegate`",
            "harness-computer",
            "graphify: `query_graph`",
            "figcraft: the user's FigCraft",
        ] {
            assert!(all.contains(name), "{name}");
        }
        let bare = block(Attached::default());
        assert!(bare.contains("harness-memory"));
        for name in [
            "harness-delegate",
            "harness-computer",
            "graphify",
            "figcraft",
        ] {
            assert!(!bare.contains(name), "{name}");
        }
        let child = block(Attached {
            child: true,
            ..Attached::default()
        });
        assert!(child.contains("you are a subagent") && !child.contains("`delegate`,"));
    }
}
