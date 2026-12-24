<p align="center">
  <img src="docs/brand/banner.svg" alt="Worse Harness: one harness for every coding agent" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-f4f4f5?style=flat-square&labelColor=08090a"></a>
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-f4f4f5?style=flat-square&labelColor=08090a">
  <img alt="Platforms: Windows, macOS, Linux" src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-c8f04a?style=flat-square&labelColor=08090a">
  <a href="https://github.com/rraahh133/Worse/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/rraahh133/Worse?style=flat-square&labelColor=08090a&color=f4f4f5"></a>
  <a href="https://github.com/rraahh133/Worse/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/rraahh133/Worse/total?style=flat-square&labelColor=08090a&color=f4f4f5"></a>
</p>

<h1 align="center">Every coding agent. One window. No waiting on limits.</h1>

<p align="center">
  <b>Worse Harness</b> runs Claude Code, Codex, Antigravity, Command Code and any OpenAI-compatible model<br>
  side by side in one native Rust app, hands a session to the next agent when one hits its usage limit,<br>
  and lets agents delegate work to each other while you watch.
</p>

<p align="center">
  <a href="https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-windows-x64-setup.exe"><img alt="Download for Windows" src="https://img.shields.io/badge/Download-Windows%20x64-c8f04a?style=for-the-badge&labelColor=08090a"></a>
  <a href="https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-macos-universal.dmg"><img alt="Download for macOS" src="https://img.shields.io/badge/Download-macOS-f4f4f5?style=for-the-badge&labelColor=08090a"></a>
  <a href="https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-linux-x64.tar.gz"><img alt="Download for Linux" src="https://img.shields.io/badge/Download-Linux%20x64-f4f4f5?style=for-the-badge&labelColor=08090a"></a>
  <br><sub><a href="https://rraahh133.github.io/Worse/">Website</a> · <a href="#showcase">Showcase</a> · <a href="#why-not-just-use-the-cli">Why not just use the CLI?</a> · <a href="https://github.com/rraahh133/Worse/discussions">Discussions</a></sub>
</p>

<p align="center">
  <a href="https://rraahh133.github.io/Worse/promo.mp4"><img src="docs/screenshots/promo.webp" alt="Preview of the Worse Harness video: pick an agent, a session moving from Claude Code to Codex at a usage limit, a team of subagents, live code and the phone client" width="100%"></a>
  <br><sub>▶ <a href="https://rraahh133.github.io/Worse/promo.mp4"><b>Watch the full video</b></a> (75 seconds, with sound)</sub>
</p>

<p align="center">
  <img src="docs/screenshots/hero-blackhole.webp" alt="A session over a black hole wallpaper: the plan, a code block, the team of subagents and the side panel, all on frosted glass" width="100%">
</p>

<table>
  <tr>
    <td align="center" width="25%"><b>🔀 Failover</b><br><sub>A limit hit moves the session to the next agent or account, transcript intact.</sub></td>
    <td align="center" width="25%"><b>🧩 Widget grid</b><br><sub>Chats, live code, terminal, git, browser: drag them where you want.</sub></td>
    <td align="center" width="25%"><b>🎼 Orchestra</b><br><sub>Agents spawn subagents; you see the whole team as a live diagram.</sub></td>
    <td align="center" width="25%"><b>🌌 Live wallpapers</b><br><sub>Pictures, GIFs or looping videos behind frosted-glass panes.</sub></td>
  </tr>
</table>

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" alt="Made with Slint" height="44"></a>

> Worse Harness is an independent project. It started as a Rust remake of
> [ZCode](https://github.com/zai-org/ZCode) and builds on many open-source projects; see
> [Credits](#credits).

---

## Contents

- [Showcase](#showcase)
- [Concept](#concept)
- [Why not just use the CLI?](#why-not-just-use-the-cli)
- [Features](#features)
- [Supported agents](#supported-agents)
- [Getting started](#getting-started)
- [Remote access from your phone](#remote-access-from-your-phone)
- [How it works](#how-it-works)
- [Configuration and data](#configuration-and-data)
- [Development](#development)
- [Credits](#credits)
- [License](#license)

---

## Showcase

### Your desk, your layout

<p align="center">
  <img src="docs/screenshots/widgets-grid.webp" alt="The widget grid: sessions, the chat, a terminal and the overview with running subagents, each a glass widget over a monochrome wallpaper" width="100%">
</p>

Switch from the classic three-pane window to a **widget grid**: sessions, chat, live code, terminal, git,
files, overview, work documents and Harness's own **browser** are widgets you drag by their header and
resize on a 12×12 grid. Pin **extra chat widgets** to other sessions and follow several agents at once;
drop a subagent card on a chat widget to watch it there. Presets (Classic, IDE, Studio, Code focus) are
one click away in the top bar.

### A wallpaper engine, not just a background

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home-blackhole.webp" alt="The empty session over a black hole wallpaper"></td>
    <td width="50%"><img src="docs/screenshots/appearance-wallpaper.webp" alt="Appearance settings: theme, accent colour, font, density and the wallpaper card with blur"></td>
  </tr>
</table>

Pick a picture, an animated GIF/WebP or a **looping video** (MP4, WebM, MOV, MKV, …). Videos play like
a wallpaper engine: on Windows they are decoded on the GPU through Media Foundation at their own frame
rate (up to 30 fps), elsewhere through ffmpeg. Blur and dim are sliders, the panes turn into frosted
glass, and playback rests while the window is in the background. Accent colour, fonts, density, ten
"thinking" animations and five unicode fields (Dither, Rain, Stars, Circuit, none) finish the look.

### Orchestra: the team on one canvas

<p align="center">
  <img src="docs/screenshots/orchestra-diagram.webp" alt="Orchestra: two orchestrator sessions with their subagents as cards, progress bars, a subagent waiting for approval and the detail pane" width="100%">
</p>

Any agent can delegate: Claude Code hands routine edits to DeepSeek, Codex runs the tests, and the
**Orchestra** draws who works for whom, live: progress, the step in flight, who waits for your approval.
Message or stop a subagent from its card and set how many run at once. In PRD mode the agent writes a
plan as phases and task cards, and the **PRD** page shows their status live while the team works.

### Watch the agents work

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/live-code-dark.webp" alt="The Live tab follows the file the agent is about to change; the chat shows the changed lines under each edit"><br><sub><b>Live code</b>: the side pane follows the file the agent reads or edits and marks the lines.</sub></td>
    <td width="50%"><img src="docs/screenshots/screen-live-dark.webp" alt="The Screen view: the agent's last screenshot with its named pointer and a list of its actions"><br><sub><b>Computer use</b>: the screen the agent sees, its named pointer, and what it clicked and typed.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/agents-settings.webp" alt="Agents settings: installed agents with their state, more agents to set up and custom API endpoints"><br><sub><b>Agents</b>: every CLI and API endpoint in one list, with login state and the fallback order.</sub></td>
    <td width="50%"><img src="docs/screenshots/remote-phone.webp" alt="The phone client: pairing screen and a session"><br><sub><b>Phone</b>: pair once, then follow and steer sessions from anywhere.</sub></td>
  </tr>
</table>

The look is monochrome on purpose: near-black, white primary actions, glass panes with a light rim and
one small accent. The texture is type: a dither field of `# % * :` behind the chat, a block wordmark
whose lit letter walks through the name, and glyph spinners (`░▒▓█`) instead of rotating icons. With
reduced motion on, the art stays and the animation stops.

<p align="center">
  <img src="docs/brand/mascot-hero.svg" alt="The Worse Harness bunny, unimpressed by a carrot on a stick" width="150"><br>
  <sub>The mascot: a deadpan bunny in a hi-vis harness. In the app it lives as <code>( -.-)</code> and naps in empty lists.</sub>
</p>

## Concept

Modern coding agents are powerful but scattered: each one has its own CLI, its own login, its own
history and its own usage limits. Harness puts a single desktop app in front of all of them.

- **One workspace, many agents.** Every chat session has a *sticky* agent. You pick the agent in
  the composer; Harness remembers it for that session.
- **Failover instead of waiting.** When an agent hits its usage limit, Harness can continue the same
  session on the next agent in your fallback order (another Claude account, Codex, Antigravity, an
  API model), with the transcript intact.
- **Harness owns the transcript.** Conversations are stored in a local SQLite database, not inside
  one vendor's CLI, so you can search, resume, fork and import them regardless of which agent wrote
  them.
- **Agents talk a standard protocol.** Harness does not embed an LLM runtime. It drives external
  agent CLIs over the [Agent Client Protocol (ACP)](https://github.com/agentclientprotocol/agent-client-protocol)
  on stdio, and ships its own small ACP agent for OpenAI-compatible APIs.
- **Agents can delegate to agents.** Through a built-in MCP server, an agent can spawn subagents
  (for example, a cheap API model for routine edits), receive their results automatically and
  coordinate who edits which files.
- **Native and fast.** The product is a single Rust executable with a [Slint](https://slint.dev)
  UI: no Electron, no webview for the main window, low memory and instant start.

## Why not just use the CLI?

Harness does not replace the Claude Code, Codex or Antigravity CLIs: it runs them. What it adds is
what one CLI per terminal cannot do on its own.

| | Agent CLIs in terminals | Worse Harness |
| --- | --- | --- |
| Several agents on one project | one terminal each, separate histories | one window, one session list, agent picker per session |
| Usage limit reached | stop and wait for the reset, or start over elsewhere | the session continues on the next agent or account, transcript intact |
| History | stored by each CLI in its own format | one local SQLite store: search, resume, fork, import |
| Agents helping each other | copy and paste between terminals | subagents through MCP, results pushed back to the parent |
| Several accounts or API keys | swap logins by hand | Claude accounts, Antigravity accounts and key pools in turn |
| Seeing what the agent does | scrolling text | live code view, diff, git, terminal and the agent's screen beside the chat |
| Away from the desk | SSH into the machine | pair your phone and steer sessions from it |
| Cheaper models (DeepSeek, OpenRouter, Ollama, …) | a separate tool per provider | any OpenAI-compatible endpoint as a full agent with tools |

If you only ever use one agent with one account, the CLI is enough. Harness is for when you switch
between agents, hit limits, or want them to work as a team.

## Features

**Chat and sessions**
- Multiple sessions per project, grouped by workspace folder in the Projects tree.
- Composer with agent picker, model and mode selection, `@` file mentions, image and file
  attachments, slash commands and a command palette.
- Steer a running turn, queue follow-ups, find in transcript, pin, archive, fork sessions.
- "Open folder…" starts a new session whose workspace is that folder.
- Git worktree sessions for isolated changes.
- Import history from ZCode and Claude Code, with native resume where the agent supports it.

**Watch the work**
- **Live code**: tool rows show the lines they covered (`L40–96`) and, for edits, the first changed
  lines; the **Live** tab of the side pane follows the file the agent reads or edits, marks the
  lines (read, about to change, written) and keeps a trail of the files of the turn.
- **Live screen**: in Machine mode the Live tab also shows the agent's last screenshot with its
  pointer, named after the agent, a ripple where it clicked and what it typed or pressed; the real
  pointer glides to its target instead of jumping.
- **Fast computer use**: every click, key, scroll or typed text returns the screen once it settled
  (JPEG, and no image when nothing changed), so the agent sees the result without another
  screenshot call; `actions` runs several steps in one call. `type` presses real keys (Shift for
  capitals) so games, remote desktops and terminals get the text. Settings › General ›
  Pointer speed: Watch (glide, typing at a person's pace), Fast (default) or Instant.
- **Team strip**: a session that delegated work shows one lane per subagent with its current
  step, the steps before it and the time it has been at it.
- **Generation speed**: tokens per second beside the working line (an estimate while the agent
  writes) and under each answer (exact for agents that report token counts); switchable.

**Agents and accounts**
- Built-in adapters for Claude Code, Codex, Antigravity (`agy`) and Command Code, plus custom API
  providers and Hermes gateways.
- Provider presets: pick Command Code API, OpenRouter, OpenAI, DeepSeek, Gemini, xAI, Mistral, Groq,
  Kimi, Z.ai GLM, Qwen, MiniMax, Together, Fireworks, Cerebras, NVIDIA NIM, Hugging Face, Vercel AI
  Gateway, OpenCode Zen, Ollama or LM Studio, and paste the key: the endpoint and a model are filled in,
  and "List models" shows the endpoint's own models to pick from.
- Local memory shared by every agent and session: saved facts, preferences and decisions, plus an
  automatic digest of each session. A new session, or another agent, starts with what is pinned, what
  relates to the request and what the project's latest sessions did. One local file, word search, no
  embedding model ([docs](docs/specs/harness/local-memory.md)).
- Decision model: a small, cheap model (any API provider, for example OpenRouter or Command Code API)
  picks the agent and model of a delegated task that names none, instead of "the first available"
  ([docs](docs/specs/harness/decision-model.md)).
- [Graphify](https://github.com/Graphify-Labs/graphify) support: build the project's knowledge graph
  from Settings (code only, no model; one button installs the tool first when it is missing), and every
  agent gets the graph's query tools and a note on how to use them. The graph is drawn in the app in two
  styles: a simple solar system, and a galaxy of stars around a black hole with a camera you can turn
  ([docs](docs/specs/harness/graphify.md)).
- Several API keys for one service (all Command Code keys; providers with the same endpoint and
  model) form a pool: new sessions and subagents take the keys in turn (round robin), and a key at
  its usage limit is skipped until it resets.
- Multiple Claude Code accounts (separate `CLAUDE_CONFIG_DIR` profiles) and multiple Antigravity
  accounts (credential swap through the OS credential store).
- Quota detection per agent dialect and automatic failover in a configurable order.
- Login detection without ever reading credential files.
- First-run setup that finds installed CLIs and installs missing ACP adapters.

**Orchestration**
- **Orchestra**: route work between agents, background tasks, live subagent panel.
- **Subagents** (`harness-delegate` MCP): as many concurrent children as you allow (Settings ›
  Orchestra), results pushed back to the parent, path claims to avoid edit conflicts.
- **PRD mode**: the agent writes the plan as phases and task cards; the PRD page shows their status live.
- **Board**: kanban cards linked to sessions, optional GitHub Project sync.
- **Inbox**: turn incoming items (for example GitHub issues) into agent tasks.
- **Scheduled prompts**: run a prompt on a schedule.

**Tools for agents**
- **Harness MCP registry**: one MCP server list for every agent, with import from Claude Code,
  Codex and Antigravity configs, plus built-in servers:
  - `harness-memory` (project and global `MEMORY.md`),
  - `harness-delegate` (subagents),
  - `harness-computer` (screenshots, mouse and keyboard for computer use).
- Shared skills and instructions (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`) editable in Settings.
- The built-in API agent loads `AGENTS.md`/`CLAUDE.md` from the project automatically and keeps
  its system prompt stable for prompt caching.

**Workspace and widgets**
- Snap layouts (Classic, Sessions on the right, Focus, IDE, Studio, Code focus) and a free **widget
  grid**: sessions, chat, live code, terminal, git, files, overview, work documents and a browser as
  widgets you drag and resize; extra chat widgets pinned to other sessions.
- **Browser widget**: Harness's own browser (separate profile) that agents drive, shown live, with the
  network requests it made.
- Diff ("turn changes"), Git, file tree with fast search, integrated terminal (PTY), plan usage.
- Codex plan usage from the signed-in local Codex account; percentages show quota used.

**Look**
- Ten unicode "thinking" animations (Scan, Bars, Pulse, Quads, Charge, Moon, Cipher, Chevrons,
  Bunny, or a different one every turn) and plain or playful status words.
- Unicode field at the window edges: Dither, Rain, Stars, Circuit or none; moving on the home
  screen only, always, or never.
- Wallpaper: a picture, an animated GIF / WebP or a looping video (MP4, WebM, MOV, MKV, AVI, M4V)
  behind the window with blur and dim sliders. Videos are decoded on the GPU with Media Foundation on
  Windows and through ffmpeg elsewhere; playback rests while the window is not focused. The panes show
  a frosted copy, so they read as glass.

**App**
- Live update on Windows: the app runs from a shadow copy, so a new build can be installed while
  it runs; a "New build ready · Restart" pill appears.
- Native Windows title bar option, dark "Midnight Glass" theme, keyboard shortcuts editor.
- Remote access from a phone (see below).

## How it works

```mermaid
flowchart LR
  subgraph App["harness-slint (single exe)"]
    UI["Slint UI<br/>(main thread)"]
    Adapter["core adapter<br/>Command / Event"]
    Remote["harness-remote<br/>HTTP + WebSocket"]
  end
  Hub["harness-agent-hub<br/>sessions · turns · quota · failover"]
  Store[("SQLite<br/>transcripts")]
  CC["claude-agent-acp<br/>(Claude Code)"]
  CX["codex-acp<br/>(Codex)"]
  AGY["agy acp<br/>(Antigravity)"]
  API["harness-api-agent<br/>(OpenAI-compatible)"]
  MCP["MCP servers<br/>memory · delegate · computer · yours"]
  Phone["Phone / browser"]

  UI <--> Adapter <--> Hub
  Remote <--> Hub
  Phone <-->|"Cloudflare tunnel"| Remote
  Hub --> Store
  Hub <-->|"ACP over stdio"| CC
  Hub <-->|"ACP"| CX
  Hub <-->|"ACP"| AGY
  Hub <-->|"ACP"| API
  CC & CX & AGY & API --> MCP
```

1. A Slint callback sends a `Command` to the core thread.
2. The adapter turns it into a call on the `HarnessCore` API (`crates/harness-core-api`).
3. `harness-agent-hub` runs one actor per session, spawns agent processes on demand, streams ACP
   updates and writes the transcript (it is the only SQLite writer).
4. Hub events flow back to the UI and to connected phones.

The same executable also serves helper modes selected by a leading flag (`--api-agent`,
`--memory-mcp`, `--delegate`, `--computer-mcp`), so Harness ships as one file.

## Supported agents

| Agent | How Harness runs it | Requirements |
| --- | --- | --- |
| Claude Code | [`claude-agent-acp`](https://github.com/agentclientprotocol/claude-agent-acp) | `npm i -g @agentclientprotocol/claude-agent-acp`, signed-in `claude` |
| Codex | [`codex-acp`](https://github.com/agentclientprotocol/codex-acp) | `npm i -g @agentclientprotocol/codex-acp`, signed-in `codex` |
| Antigravity | `agy acp` | Antigravity CLI 1.5+, signed in by running `agy` |
| Command Code | `command-code acp` | `npm i -g command-code`, then `command-code login`, or API keys with the "Command Code CLI" preset (Settings → Agents → API providers → Add provider) |
| Command Code API | built-in `harness-api-agent` against `https://api.commandcode.ai/provider/v1` | a Command Code key with the "Command Code API" preset; no CLI needed (Claude models are not served on this endpoint) |
| Hermes Agent | built-in `harness-api-agent` against the gateway's API server | `hermes gateway` with `API_SERVER_KEY`; add it with the "Hermes gateway" preset |
| Any OpenAI-compatible API (OpenRouter, DeepSeek, Ollama, …) | built-in `harness-api-agent` | a preset and its key in Settings → Agents → API providers → Add provider, or "Other endpoint" with a URL |

A Hermes gateway is a whole agent, not a model: it runs its own tools on its host. Harness sends the
message, shows Hermes's replies, tool progress and approval requests, and lets other agents delegate to
it; nothing is installed on the Hermes side.

Harness never reads or logs credential files; API keys are kept in `providers.json` and only sent
in the `Authorization` header.

## Platforms

| Platform | Status |
| --- | --- |
| Windows 10/11 | Primary target (live update, Credential Manager accounts, native title bar) |
| macOS 11+ | Universal build (arm64 + x86_64) from CI, ad-hoc signed |
| Linux | Builds; GTK3 needed for the file dialog |
| Android | Remote client only (WebView app in `apps/harness-mobile`) |

## Getting started

### Download

Prebuilt binaries are on the [latest release](https://github.com/rraahh133/Worse/releases/latest):

| Platform | File | Run |
| --- | --- | --- |
| Windows 10/11 x64 | [`Worse-Harness-windows-x64-setup.exe`](https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-windows-x64-setup.exe) | run the installer (no admin needed); start **Worse Harness** from the Start menu |
| macOS 11+ (Apple silicon and Intel) | [`Worse-Harness-macos-universal.dmg`](https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-macos-universal.dmg) | drag **Worse Harness** onto Applications; right-click → **Open** the first time |
| Linux x64 | [`Worse-Harness-linux-x64.tar.gz`](https://github.com/rraahh133/Worse/releases/latest/download/Worse-Harness-linux-x64.tar.gz) | extract, run `./install.sh` (app menu entry + `~/.local/bin/worse-harness`; needs GTK3) |

Like other desktop apps, Harness installs per user: `%LOCALAPPDATA%\Programs\Worse Harness` on
Windows, `/Applications` (or `~/Applications`) on macOS, `~/.local/share/worse-harness` on Linux, so
system search and the app menu find it. Your data stays in `~/.harness` and survives uninstalling.
A portable copy (the Windows `.zip`, or an unpacked app) shows **Install Harness** under Settings ›
General. The app checks for new releases and updates itself. You still need at least one agent from
[Supported agents](#supported-agents); the first-run setup finds installed CLIs and installs missing
ACP adapters.

### Build from source

#### Prerequisites

- Rust stable (pinned by `rust-toolchain.toml`).
- At least one agent from [Supported agents](#supported-agents).
- Linux: GTK3 development packages.

#### Build and run

```powershell
git clone https://github.com/rraahh133/Worse.git
cd Worse
cargo build --release -p harness-slint --bins
./target/release/harness-slint          # harness-slint.exe on Windows
```

Faster local iteration (unoptimized app, optimized dependencies):

```powershell
cargo build -p harness-slint --profile quick   # target/quick/harness-slint
```

Harness opens the current directory (or the last workspace) as the project. Use
**New session ▾ → Open folder…** to work in another folder.

## Remote access from your phone

Harness can serve a small mobile web client from inside the app:

1. **Settings → Remote**: enable the server (loopback `127.0.0.1:7878` by default).
2. Optionally point it at a tunnel helper (for example a wrapper around
   [cloudflared](https://github.com/cloudflare/cloudflared)) to get a public `https://` URL.
3. Pair a device by scanning the QR code or entering the 8-character code.

Security model: per-device tokens (constant-time comparison), rate-limited pairing, Host/Origin
checks, an RPC allowlist and body size caps. The Android app in `apps/harness-mobile` is a thin
WebView around the same client. Details: [docs/plans/remote-contract.md](docs/plans/remote-contract.md).

## Configuration and data

<details>
<summary>Data folder and environment switches</summary>

All state lives under `HARNESS_HOME` (default `~/.harness`):

| Path | Contents |
| --- | --- |
| `settings.json` | app settings |
| `providers.json` | custom API providers and Command Code keys (contains API keys); `"rotation": "off"` stops the round robin |
| `accounts.json`, `agy_accounts.json` | Claude / Antigravity account lists (no secrets) |
| `mcp.json` | Harness MCP registry |
| `remote.json` | paired device tokens |
| `harness.sqlite` | sessions, turns, board, inbox, schedules |
| `bin/` | live-update shadow copies |
| `machine-live/` | what an agent using this computer last saw and did (for the Live › Screen view); removed at startup |
| `MEMORY.md` | global memory (projects use `<project>/.harness/MEMORY.md`) |

Useful environment switches:

| Variable | Effect |
| --- | --- |
| `HARNESS_HOME` | data directory root |
| `HARNESS_WORKSPACE` | force the workspace folder |
| `HARNESS_UI_CORE=fake` | scripted in-process core, no agent CLIs (demos, UI tests) |
| `HARNESS_NO_SHADOW=1` | disable the live-update shadow copy |
| `HARNESS_RENDERER=cpu\|gpu\|femtovg\|software` | renderer, overriding Settings → General → GPU rendering (`cpu` = Skia on the CPU, the default; `gpu` = GPU Skia) |
| `HARNESS_KEY_ROTATION=off` | do not rotate over several API keys of one service (failover still walks them) |
| `HARNESS_MACHINE_GLIDE=0` | in computer use, force the Instant pointer speed (jump, no pauses) |
| `HARNESS_PROVIDER_KIND=hermes\|openai` | for one provider process: skip the question whether its endpoint is a Hermes gateway |

</details>

## Project layout

<details>
<summary>Crates and apps in this repository</summary>

```text
apps/
  harness-slint/        The product: Slint UI + every helper mode, one executable
  harness-mobile/       Android WebView remote client
  harness-app/          Legacy Tauri v2 + React prototype (reference only)
crates/
  harness-core-api/     HarnessCore trait and wire types (the contract)
  harness-agent-hub/    Sessions, turns, quota, failover, accounts, subagents, MCP servers
  harness-api-agent/    ACP agent for OpenAI-compatible APIs
  harness-agent-config/ Agent CLI config, login detection, MCP registry and import
  harness-settings/     Settings model and single writer
  harness-remote/       Phone HTTP/WebSocket server and pairing
  harness-workspace/    PTY, file watch, search (harness-pty, -watch, -search, -fs, -git)
  harness-import/       Read-only import of ZCode and Claude Code history
  harness-store/ …      Storage and platform helpers
  harness-fake-agent/   Scripted ACP agent for tests
  harness-core-gate/    End-to-end gate driver
docs/
  specs/harness/        Design specs (phase 8+ describe the current product)
  plans/                Remote access and APK plans
scripts/e2e/            End-to-end gates (Node)
```

</details>

## Development

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p harness-agent-hub            # per crate; cargo test --workspace for all
node scripts/e2e/phase9-chat.mjs           # example end-to-end gate
```

Android client: JDK 17+, then `cd apps/harness-mobile && ./gradlew assembleDebug`.

## Design principles

- **One owner per piece of state.** Transcript: the hub store. Settings: `SettingsStore`. Subagent
  status: the delegate registry. No second writers.
- **Contracts are additive.** `harness-core-api` changes bump `API_VERSION`.
- **No secrets in logs.** Credentials are checked for presence only; keys travel only in headers.
- **Typed errors, no panics.** `unwrap`/`expect` are denied outside tests; `unsafe` is forbidden
  except in the one Win32 credential module.
- **Small modules.** Files stay roughly under 300 lines, split by responsibility.

## Credits

<details>
<summary>The projects, fonts and icons Harness builds on</summary>

Worse Harness stands on the shoulders of these projects. Thank you to their authors and contributors.

**Origin and concepts**
- [ZCode](https://github.com/zai-org/ZCode) by Z.ai (Apache-2.0): Harness began as a Rust remake of
  ZCode. Its product behaviour served as the parity reference for sessions, settings, remote
  control, history import and UI flows, and its file-type icons are reused (see below).
- [Agent Client Protocol](https://github.com/agentclientprotocol/agent-client-protocol)
  (Apache-2.0): the protocol Harness speaks to every agent.
- [claude-agent-acp](https://github.com/agentclientprotocol/claude-agent-acp) and
  [codex-acp](https://github.com/agentclientprotocol/codex-acp): ACP adapters for Claude Code and
  Codex.
- [Model Context Protocol](https://github.com/modelcontextprotocol/modelcontextprotocol): the tool
  protocol behind the Harness MCP registry and built-in servers.
- [Zed](https://github.com/zed-industries/zed): the editor that introduced ACP and the original ACP
  adapters.
- [billion-context](https://github.com/ranxianglei/billion-context) by ranxianglei (MIT): the
  reversible, model-driven context folding (compress, decompress, search, status) that the Harness
  API agent's context compaction is modelled on.

**Agents Harness integrates with** (used as external tools, not bundled)
- [Claude Code](https://github.com/anthropics/claude-code) by Anthropic
- [Codex CLI](https://github.com/openai/codex) by OpenAI
- [Antigravity](https://antigravity.google) by Google
- Any OpenAI-compatible API, for example [DeepSeek](https://github.com/deepseek-ai)

**Frameworks and libraries**
- [Slint](https://github.com/slint-ui/slint): the native UI toolkit (royalty-free license with
  attribution).
- [Tauri](https://github.com/tauri-apps/tauri): used by the legacy `apps/harness-app` prototype.
- [Tokio](https://github.com/tokio-rs/tokio), [rusqlite](https://github.com/rusqlite/rusqlite),
  [portable-pty](https://github.com/wezterm/wezterm) (WezTerm),
  [ignore / grep](https://github.com/BurntSushi/ripgrep) (ripgrep),
  [notify](https://github.com/notify-rs/notify), [rfd](https://github.com/PolyMeilex/rfd),
  [xcap](https://github.com/nashaofu/xcap), [enigo](https://github.com/enigo-rs/enigo),
  [qrcode](https://github.com/kennytm/qrcode-rust), [toml_edit](https://github.com/toml-rs/toml),
  [image](https://github.com/image-rs/image), [chrono](https://github.com/chronotope/chrono),
  [uuid](https://github.com/uuid-rs/uuid), [serde](https://github.com/serde-rs/serde) and the rest
  of the crates listed in `Cargo.lock`.
- [cloudflared](https://github.com/cloudflare/cloudflared): Cloudflare Tunnel, used through a
  user-provided helper for phone access.

**Icons** (details and license texts in
[`apps/harness-slint/ui/icons/LICENSES.md`](apps/harness-slint/ui/icons/LICENSES.md))
- [Hugeicons](https://github.com/hugeicons/hugeicons) (MIT)
- [Phosphor Icons](https://github.com/phosphor-icons/core) (MIT)
- [Solar icon set](https://www.figma.com/community/file/1166831539721848736) by 480 Design (CC BY 4.0)
- [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) by
  Philipp Kief (MIT), via ZCode
- Icon data packaged by [Iconify](https://github.com/iconify/icon-sets)

**Fonts** (SIL Open Font License 1.1, license texts in `apps/harness-slint/ui/fonts`)
- [Plus Jakarta Sans](https://github.com/tokotype/PlusJakartaSans) by Tokotype and
  [Inter](https://github.com/rsms/inter) by Rasmus Andersson: interface text
- [Syne](https://gitlab.com/bonjour-monde/fonderie/syne-typeface) by Bonjour Monde: display headings
- [Instrument Serif](https://github.com/Instrument/instrument-serif): italic taglines
- [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono): glyph art and mono labels

**Mascot**: the deadpan bunny in the hi-vis harness (`docs/brand`, `apps/harness-slint/ui/brand`) is
original artwork for this project, as is its ASCII form `( -.-)` that naps in empty lists. The glyph
art frames are generated by `scripts/ui/gen-ascii-art.mjs`.

Product names and trademarks belong to their owners. Worse Harness is not affiliated with or endorsed by
Anthropic, OpenAI, Google, Z.ai, DeepSeek, Cloudflare or Zed Industries.

</details>

## License

Worse Harness is licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for attribution:
portions are derived from [ZCode](https://github.com/zai-org/ZCode) (Apache-2.0), and third-party
components keep their own licenses as listed above.
