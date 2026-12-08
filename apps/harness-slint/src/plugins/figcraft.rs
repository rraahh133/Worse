//! FigCraft plugin on the Plugins page. Install looks for FigCraft in its usual folders only (no disk search);
//! when it is not there the setup dialog asks for the folder and offers the download. The setup file belongs to
//! `harness_agent_hub::figcraft`; the on/off switch goes through the settings worker like every built-in.

use std::path::{Path, PathBuf};

use harness_agent_hub::figcraft::{self as fc, Setup};
use slint::ComponentHandle;

use super::actions::send_builtin;
use super::load::{block_on, run};
use super::{fail, rows, with};
use crate::ui::PluginsUi;

/// Row key of the FigCraft plugin.
pub(super) const KEY: &str = "builtin/figcraft";

fn ui(f: impl FnOnce(&PluginsUi)) {
    with(|s| {
        if let Some(window) = s.window.upgrade() {
            f(&window.global::<PluginsUi>());
        }
    });
}

fn current() -> Option<(PathBuf, Option<Setup>)> {
    with(|s| (s.data_dir.clone(), s.figcraft.clone()))
}

fn open_dialog(path: &str, headless: bool, error: &str) {
    with(|s| s.busy = None);
    ui(|ui| {
        ui.set_figcraft_path(path.into());
        ui.set_figcraft_headless(headless);
        ui.set_figcraft_error(error.into());
        ui.set_figcraft_open(true);
    });
    rows::push();
}

/// Install: use FigCraft from its usual folder, else open the setup dialog.
pub(super) fn install() {
    let Some((data_dir, old)) = current() else {
        return;
    };
    let headless = old.as_ref().is_some_and(|s| s.headless);
    with(|s| s.busy = Some(KEY.to_owned()));
    rows::push();
    run(fc::detect, move |found| {
        match found {
        Some(cli) => store(&data_dir, cli, headless),
        None => open_dialog(
            "",
            headless,
            "FigCraft was not found in its usual folders. Download it, or enter the folder you installed it in.",
        ),
    }
    });
}

/// "Settings…" of the installed row.
pub(super) fn settings() {
    let Some((_, setup)) = current() else { return };
    let path = setup
        .as_ref()
        .and_then(|s| s.cli.parent().map(|p| p.display().to_string()))
        .unwrap_or_default();
    open_dialog(&path, setup.is_some_and(|s| s.headless), "");
}

/// The dialog's Save: checks the folder, then stores the setup.
pub(super) fn save(path: &str, headless: bool) {
    let Some((data_dir, _)) = current() else {
        return;
    };
    match fc::check(Path::new(path.trim().trim_matches('"'))) {
        Ok(cli) => store(&data_dir, cli, headless),
        Err(error) => ui(|ui| ui.set_figcraft_error(error.into())),
    }
}

fn store(data_dir: &Path, cli: PathBuf, headless: bool) {
    let setup = Setup {
        cli,
        port: fc::DEFAULT_PORT,
        headless,
    };
    let dir = data_dir.to_path_buf();
    let saved = setup.clone();
    run(
        move || {
            block_on(fc::save(&dir, &saved)).map_or_else(
                || Err("runtime failed".to_owned()),
                |r| r.map_err(|e| e.to_string()),
            )
        },
        move |result| match result {
            Ok(()) => {
                with(|s| {
                    s.figcraft = Some(setup);
                    s.busy = Some(KEY.to_owned());
                });
                ui(|ui| ui.set_figcraft_open(false));
                // 开关由设置工作线程写入；完成后 finished() 刷新整页。
                send_builtin(fc::SERVER, true);
            }
            Err(error) => {
                with(|s| s.busy = None);
                ui(|ui| ui.set_figcraft_error(error.into()));
                rows::push();
            }
        },
    );
}

/// "Remove": forgets the setup (FigCraft itself stays installed).
pub(super) fn remove() {
    let Some((data_dir, _)) = current() else {
        return;
    };
    with(|s| s.busy = Some(KEY.to_owned()));
    rows::push();
    run(
        move || {
            block_on(fc::forget(&data_dir)).map_or_else(
                || Err("runtime failed".to_owned()),
                |r| r.map_err(|e| e.to_string()),
            )
        },
        |result| match result {
            Ok(()) => {
                with(|s| s.figcraft = None);
                super::finished(Ok(()));
            }
            Err(error) => fail(error),
        },
    );
}

/// "Download FigCraft".
pub(super) fn download() {
    crate::remote::open_url(fc::DOWNLOAD_URL);
}
