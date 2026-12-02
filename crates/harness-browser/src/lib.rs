//! `harness-browser`: a browser of Harness's own for agents. One headless Chromium (Edge or Chrome with a
//! separate profile under `<home>/browser/profile`) is driven over the `DevTools` protocol, so the agent never
//! touches the user's mouse, keyboard or own browser. Agents use it through the `harness-browser` MCP server
//! (`run_mcp`, launched as `harness-slint --browser-mcp`); the app shows the active tab live in its Browser
//! widget and forwards the user's input to it (`live`).

mod actions;
pub mod capture;
mod cdp;
mod js;
mod keys;
mod launch;
pub mod live;
mod live_types;
mod mcp;
mod net_tools;
mod page;
mod run;
mod tools;

pub use launch::{browser_dir, find_browser, shutdown};
pub use mcp::run as run_mcp;
