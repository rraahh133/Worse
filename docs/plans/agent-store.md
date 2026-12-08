# Agent store

Install more coding agents from inside Harness: OpenCode, Gemini CLI, GitHub Copilot CLI, goose, Kiro, Cursor,
Cline, Qwen Code, Kimi and the rest of the public **ACP Registry**. Users pick an agent and click Install. Harness
downloads it, adds it to the agent picker, and the agent then works like Claude Code or Codex: sticky per session,
queue, steer, rewind, subagents and phone.

Why: "support agent X" is the most requested theme across T3 Code, Orca, Happy and vibe-kanban (about 832 reactions,
see `research/harness-feature-requests/report.tex`). Harness can already run any ACP agent through
`<home>/agents.json`, but nobody writes that file by hand.

**ACP, not MCP.** MCP gives an agent more *tools*; ACP (Agent Client Protocol) is how Harness *drives* an agent.
A store of agents is therefore an ACP store. MCP servers have their own page already (Plugins / Connectors,
`docs/plans/connectors.md`).

## Rules

1. **The registry is the catalog.** Source:
   `https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json` (override `HARNESS_AGENT_STORE_URL` for
   tests and mirrors). Harness ships no list of its own.
2. **Third-party code needs an explicit yes.** Before installing, the dialog shows the repository, license, author,
   the distribution kind, and the download host. Harness checks `sha256` when the registry gives one. When it does
   not, the dialog shows "No checksum" and the user must confirm a second time. Harness never auto-installs and
   never auto-updates.
3. **One writer.** The hub module `agent_store/` is the only writer of `<home>/agent-store/`. The user's
   hand-written `agents.json` stays theirs and is never rewritten.
4. **No secrets in logs.** Env values a user adds (API keys for an agent) live in `installed.json`. That file joins
   the credentials deny list (`harness-settings/src/fsx.rs`), and its values are never logged or sent to the phone.

## Registry format (what we parse)

`{ version, agents: [ { id, name, version, description, repository, website?, authors, license, icon?, distribution } ] }`

| `distribution` | Shape | How Harness runs it |
| --- | --- | --- |
| `binary` | per platform `{ archive, sha256?, cmd, args?, env? }`. Platform keys: `windows-x86_64`, `windows-aarch64`, `darwin-*`, `linux-*`, `linux-*-musl` | Download, verify, extract to `<home>/agent-store/bin/<id>/<version>/`, run `cmd` (relative to that folder) with `args` |
| `npx` | `{ package, args? }` | `npm install --prefix <home>/agent-store/npm/<id> <package>@<version>` with Harness's npm (`tools.rs` `harness_npm`, Node ≥22 via `tools/cli.rs` `download_node`). Run the package's `bin` from `node_modules/.bin` (`.cmd` on Windows). This pins the version and works offline; it does not call `npx` on every launch |
| `uvx` | `{ package, args? }` | Needs `uv`. If `uvx` is on PATH: program `uvx`, args `<package>@<version>` + `args`. Otherwise the card says "Needs uv" with an install hint (phase 5 downloads uv itself) |

- Archives: `.zip`, `.tar.gz` and `.tgz` reuse `tools/fetch.rs` (`unzip`, `untar_gz`, `place`, `make_executable`,
  `sha256_hex`, `verify`). `.tar.bz2` and `.tbz2` need the `bzip2` crate; until it is added, such entries show
  "Not available on this system". A raw binary (no archive) is copied and made executable.
- Platform pick: reuse `os()`, `arm()` and `musl()` in `tools/cli.rs`. On musl, use only the `-musl` key.
- Preview releases are not in `registry.json`, so Harness never shows them.

## Files (`<HARNESS_HOME>/agent-store/`)

| File | Writer | Content |
| --- | --- | --- |
| `registry.json` | hub (`agent_store/registry.rs`) | the last fetched index + `fetchedAt` + `ETag` (refresh at most once per hour unless the user presses Refresh) |
| `installed.json` | hub (`agent_store/installed.rs`) | id → `{ source: "registry" \| "custom", version, kind, program, args, env, dialect, installedAt }` |
| `bin/<id>/<version>/`, `npm/<id>/` | hub (`agent_store/install.rs`) | the installed agent; the old version folder is removed after a successful update |
| `icons/<id>.svg` | hub | cached icon |

## Hub (`crates/harness-agent-hub/src/agent_store/`)

| File | Job |
| --- | --- |
| `mod.rs` | public fns used by `hub/api.rs`; the `loaded` check like `providers` / `accounts` |
| `registry.rs` | fetch + cache + parse; `fn entries(platform) -> Vec<StoreEntry>` with `available_here` / `unavailable_reason` |
| `install.rs` | binary / npx / uvx install with `Progress` (same callback as `tools/cli.rs`), uninstall, update |
| `installed.rs` | read/write `installed.json` (atomic write) |
| `specs.rs` | `HubConfig::apply_agent_store()`: turn `installed.json` into `AgentSpec`s at hub start. Call it right after `apply_agents_file()`. `Transport::Acp`, `ErrorDialect::Generic` |

**Ids and clashes.** The `AgentId` is the registry id. If that id is already a built-in or comes from `agents.json`,
the card shows "Already configured" and offers no Install button. Registry entries that wrap an agent Harness has
built in (the Claude Code and Codex adapters) show "Built in".

**Failover.** Store agents are appended to `default_fallback_order` the same way `providers/specs.rs:86` does it,
so the picker and Orchestra see them. They join automatic quota failover only when the user turns on "Use for
failover" on the card, because a stranger agent taking over a turn by surprise is worse than a pause.

**Restart.** `ctx.specs` (`hub.rs:60`, `pool.rs:26`, `start.rs:43`) is fixed at `Hub::start`. In v1 a new install
shows "Restart to activate", exactly like providers (`providers.slint:155/191`). Phase 5 makes specs hot-swappable.

## API (`harness-core-api`, additive; bump `API_VERSION` 0.29.0 → 0.30.0)

New module `agent_store.rs`:

- `agent_store_list(refresh: bool) -> StoreListing { fetchedAt, registryVersion, entries: Vec<StoreEntry> }`.
  `StoreEntry { id, name, version, description, repository, website, authors, license, iconSvg, kinds,
  availableHere, unavailableReason, checksum: bool, installed: Option<InstalledAgent> }`
- `agent_store_install(id) -> InstalledAgent`, with progress as `EventKind::AgentStoreProgress { id, phase,
  done, total }` (phases: download, verify, extract, npm)
- `agent_store_uninstall(id)`, `agent_store_update(id)`
- `InstalledAgent { id, version, latestVersion, loaded, failover, env: Vec<EnvKey> }`. Env shows key names only; a
  value is write-only from the UI
- `custom_agent_save(CustomAgent { id, displayName, program, args, env, dialect })`, `custom_agent_remove(id)`
- `agent_authenticate(agent, methodId)` (phase 4)

UI path, as usual: `src/core/mod.rs` `Command`/`Reply` → `src/core/hub.rs` → `src/settings/agents*.rs`.

## UI (Settings › Agents)

- New tab **Store** next to Accounts / Providers. Files `ui/settings/agents/store.slint` and
  `store_card.slint`. Rust side: `apps/harness-slint/src/settings/agent_store.rs`.
- Search box + filter chips (All, Installed, Updates). The card shows the icon (registry SVG through
  `Image::load_from_svg_data`; tint with `colorize` for monochrome icons), name, version, short description,
  license, kind badge (Binary / npm / uv), and status (Install, Installing 43 %, Restart to activate, Installed,
  Update to x.y, Needs uv, Not available on Windows ARM).
- The Install dialog follows rule 2. Installed cards get Remove, Update, "Use for failover", and "Environment…"
  (key/value, values masked).
- **Custom agent** button opens a form with name, command, args and env. It covers Orca #2284 and vibe-kanban #2365
  (Zed-style `agent_servers`) and writes `source: "custom"` into `installed.json`.
- The phone shows store agents in its agent picker like any other agent. Installing from the phone is out of scope.

## Sign-in (phase 4)

Every registry agent supports at least one ACP auth method:
- **Agent Auth**: the agent runs OAuth itself, using the browser and a local callback.
- **Terminal Auth**: the agent's `cmd` runs with the method's `args`/`env` as an interactive setup.

Today the hub only classifies `AUTH_REQUIRED` (`failure.rs:10`, code −32000) and never calls `authenticate`.

1. Keep `authMethods` from the `initialize` reply in the pool connection, and from the error data when `session/new`
   fails with −32000.
2. The chat error card for an auth failure gets a **Sign in** button. The agent's Store card gets one too.
3. Agent Auth: call ACP `authenticate { methodId }` on the live connection, wait, then retry `session/new`.
4. Terminal Auth: open the Harness terminal panel (`harness-pty`) running the agent's program with the method's
   args/env. When the process exits with 0, retry.

## Phases

| # | Scope | Done when |
| --- | --- | --- |
| 1 | Hub: `registry.rs`, `installed.rs`, `specs.rs`, binary install; API list/install/uninstall | unit tests: fixture `registry.json` (Windows/macOS/Linux/musl pick, missing sha256, bad sha256 rejected, zip-slip rejected via `fetch.rs` `safe`); merge order built-in → `agents.json` → store |
| 2 | Store tab + install dialog + progress + "Restart to activate" | gate `scripts/e2e/phase12-agent-store.mjs`: local HTTP fixture via `HARNESS_AGENT_STORE_URL` serves a registry plus a zip holding `harness-fake-agent`; install → restart hub → new session on that agent → `STEP agent-store OK` |
| 3 | npx install, custom agent form, env editor, failover toggle | gate step with a fixture npm tarball through a local registry, or `npm pack` of a tiny ACP stub |
| 4 | Sign-in (Agent Auth + Terminal Auth) | `harness-fake-agent` script mode that answers −32000 with `authMethods` until `authenticate` is called |
| 5 | Updates badge, hot-add without restart (`ctx.specs` → `Arc<RwLock<…>>` in hub + pool), download `uv`, `.tar.bz2`, import Zed `agent_servers` | — |

## Risks

- **Running unreviewed binaries.** Mitigations: rule 2; installs live only under `<home>/agent-store/`; Remove
  deletes the folder; the hub never runs a store agent's setup scripts (registry archives contain no installers).
- **Windows coverage.** Some entries have no `windows-*` binary, or only `uvx`. The card says why instead of
  hiding the entry.
- **Generic error dialect.** Quota detection is weaker for unknown agents (`ErrorDialect::Generic`). That is one
  more reason failover is opt-in per agent.
- **Registry outage.** The cached `registry.json` keeps the tab usable; installed agents never need the registry.
- **File size.** Keep every new `.rs` / `.slint` file ≤ 400 lines (`scripts/size-check.mjs`).
