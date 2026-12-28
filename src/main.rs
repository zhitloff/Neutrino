#![forbid(unsafe_code)]

mod backend;
mod config;
mod http;
mod paths;
mod protocol;
mod scenes;
mod state;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

use rune::{App, AppSpec, Cx, El, QuitResponse};

use crate::scenes::{
    scene_failed, scene_first_run, scene_installing, scene_running, scene_running_light,
    scene_setup, scene_setup_error, scene_starting, scene_stopped, scene_stopped_light,
    scene_stopping,
};
use crate::state::{State, poll};

fn view(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

#[cfg(windows)]
fn handle_windows_installer() {
    use rune_update::win_install::{ProductSpec, cli::run_if_asked_with_product};

    run_if_asked_with_product(
        || {
            Some(ProductSpec::new(
                "Neutrino",
                "dev.neutrino.launcher",
                "neutrino.exe",
                env!("CARGO_PKG_VERSION"),
            ))
        },
        || Some(paths::Paths::detect().root),
    );
}

fn main() {
    #[cfg(windows)]
    handle_windows_installer();
    rune::prewarm_gpu();
    rune::set_app_id("dev.neutrino.launcher");
    let _ = rune::set_app_icon(include_bytes!("../assets/icon.png").to_vec());
    let spec = AppSpec::<State> {
        min_size: Some((640.0, 620.0)),
        scenes: &[
            ("stopped", scene_stopped),
            ("stopped-light", scene_stopped_light),
            ("running", scene_running),
            ("running-light", scene_running_light),
            ("starting", scene_starting),
            ("stopping", scene_stopping),
            ("failed", scene_failed),
            ("first-run", scene_first_run),
            ("setup", scene_setup),
            ("installing", scene_installing),
            ("setup-error", scene_setup_error),
        ],
        setup: Some(|s: &mut State, waker| s.backend.set_waker(waker)),
        poll: Some(poll),
        ..AppSpec::new("Neutrino", (780.0, 860.0), State::default, view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    let ready = handle.clone();
    app.on_ready(move |_| {
        ready.update(|s, tx| {
            s.request_bootstrap();
            tx.instant();
        });
    })
    .on_quit_request(|s, _tx| {
        s.shutdown();
        QuitResponse::Quit
    })
    .run();
}
