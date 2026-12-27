use rune::{Env, Runtime, TextEdit};
use std::path::PathBuf;

use crate::config::{Config, Ctx, Effort};
use crate::paths::Paths;
use crate::protocol::{Event, SpeedSample, Stage, StageStatus};
use crate::scenes::{demo_logs, demo_speed, mark_installed, scene_setup, scene_setup_error};
use crate::state::{Service, State, poll};
use crate::view;

fn temp_paths(tag: &str) -> Paths {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "neutrino-test-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Paths::at(dir)
}

fn runtime_with(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, view, (780.0, 860.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn installed_state(tag: &str) -> State {
    let mut s = State::with_paths(temp_paths(tag));
    mark_installed(&mut s);
    s
}

#[test]
fn stopped_scene_shows_launch_button_address_and_parameters() {
    let mut s = installed_state("stopped");
    s.service = Service::Stopped;
    let rt = runtime_with(s);
    rt.find_by_role("button", "Запустить сервис").expect("launch button");
    rt.find("address").expect("API address block");
    rt.find("speed-value").expect("speed readout");
    rt.find("port-input").expect("port input");
    rt.find("spec-switch").expect("speculative switch");
}

#[test]
fn running_scene_shows_stop_button_speed_and_endpoint() {
    let mut s = installed_state("running");
    s.service = Service::Running { owned: true };
    demo_speed(&mut s);
    demo_logs(&mut s);
    let rt = runtime_with(s);
    rt.find_by_role("button", "Остановить сервер").expect("stop button");
    rt.find_by_role("button", "Открыть Studio").expect("studio button");
    rt.find_by_role("button", "Замерить скорость").expect("benchmark button");
    rt.find("address").expect("address");
    rt.find("speed-value").expect("speed value");
    assert_eq!(rt.state.config.address(), "http://127.0.0.1:8008/v1");
}

#[test]
fn setup_scene_shows_progress_and_pause_control() {
    let mut s = State::with_paths(temp_paths("setup"));
    scene_setup(&mut s);
    let rt = runtime_with(s);
    rt.find_by_role("button", "Приостановить загрузку").expect("pause button");
    rt.find("download-progress").expect("progress bar");
    rt.find("stage-2").expect("weights stage row");
}

#[test]
fn setup_error_scene_offers_retry() {
    let mut s = State::with_paths(temp_paths("setup-error"));
    scene_setup_error(&mut s);
    let rt = runtime_with(s);
    rt.find_by_role("button", "Повторить").expect("retry button");
}

#[test]
fn copy_button_shows_a_toast() {
    let mut s = installed_state("copy");
    s.service = Service::Stopped;
    let mut rt = runtime_with(s);
    rt.click_by_role("button", "Копировать");
    rt.frame(0.1);
    assert_eq!(rt.state.toast.as_deref(), Some("Адрес скопирован"));
    assert!(rt.find("toast").is_some());
}

#[test]
fn parameter_changes_persist_to_config_file() {
    let mut s = installed_state("params");
    s.service = Service::Stopped;
    let config_file = s.paths.config_file();
    let mut rt = runtime_with(s);
    rt.click_by_role("radio", "65K");
    rt.frame(0.0);
    rt.click_by_role("radio", "Высоко");
    rt.frame(0.0);
    let (x, y) = rt.find("spec-switch").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.config.ctx, Ctx::Ctx65);
    assert_eq!(rt.state.config.effort, Effort::High);
    assert!(!rt.state.config.speculative);
    let saved = Config::load(&config_file);
    assert_eq!(saved, rt.state.config);
}

#[test]
fn port_edits_validate_before_saving() {
    let mut s = installed_state("port");
    s.service = Service::Stopped;
    s.port_edit = TextEdit::new("9123");
    s.commit_port();
    assert_eq!(s.config.port, 9123);
    assert!(!s.port_invalid);
    assert_eq!(Config::load(&s.paths.config_file()).port, 9123);
    s.port_edit = TextEdit::new("80");
    s.commit_port();
    assert!(s.port_invalid);
    assert_eq!(s.config.port, 9123);
}

#[test]
fn parameters_are_locked_while_running() {
    let mut s = installed_state("locked");
    s.service = Service::Running { owned: true };
    let mut rt = runtime_with(s);
    rt.click_by_role("radio", "32K");
    rt.frame(0.0);
    assert_eq!(rt.state.config.ctx, Ctx::Ctx131, "контекст не меняется на ходу");
}

#[test]
fn speed_events_fill_history_and_requests() {
    let mut s = installed_state("speed");
    s.service = Service::Running { owned: true };
    let mut rt = runtime_with(s);
    let sample = SpeedSample {
        tps: 42.5,
        out_tokens: 100,
        in_tokens: 512,
        cached_tokens: 0,
        duration_s: 2.35,
        path: "/v1/chat/completions".into(),
        status: 200,
    };
    rt.update(|s, tx| {
        s.apply_event(Event::Speed(sample.clone()), 1.0, tx);
        s.apply_event(Event::Speed(sample), 1.1, tx);
    });
    rt.frame(0.0);
    assert_eq!(rt.state.requests, 2);
    assert_eq!(rt.state.history.len(), 2);
    assert!((rt.state.speed.as_ref().unwrap().tps - 42.5).abs() < 1e-9);
}

#[test]
fn benchmark_toast_waits_for_the_server_log_sample() {
    let mut s = installed_state("bench");
    s.service = Service::Running { owned: true };
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.benchmarking = true;
        s.bench_mark = s.requests;
        s.apply_event(
            Event::BenchmarkDone(Ok(crate::protocol::BenchmarkOk {
                tokens: 12,
                seconds: 0.5,
                tps_wall: 24.0,
            })),
            0.0,
            tx,
        );
    });
    assert!(!rt.state.benchmarking);
    assert!(rt.state.bench_pending.is_some());
    rt.update(|s, tx| {
        s.apply_event(
            Event::Speed(SpeedSample {
                tps: 47.3,
                out_tokens: 12,
                in_tokens: 20,
                cached_tokens: 0,
                duration_s: 0.25,
                path: "/v1/chat/completions".into(),
                status: 200,
            }),
            0.2,
            tx,
        );
    });
    assert!(rt.state.bench_pending.is_none());
    assert_eq!(rt.state.toast.as_deref(), Some("Замер скорости: 47.3 ток/с"));
}

#[test]
fn service_failure_marks_the_running_stage_failed() {
    let mut s = State::with_paths(temp_paths("fail"));
    scene_setup(&mut s);
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.apply_event(Event::ServiceFailed("boom".into()), 0.0, tx);
    });
    assert!(matches!(rt.state.service, Service::Failed(_)));
    assert!(!rt.state.setup_active);
    assert_eq!(rt.state.stages[Stage::Weights.index()].status, StageStatus::Failed);
}

#[test]
fn pipeline_events_move_from_setup_to_running() {
    let s = State::with_paths(temp_paths("pipeline"));
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.apply_event(
            Event::InstallChecked {
                deps: false,
                weights: false,
                bytes: 0,
            },
            0.0,
            tx,
        );
        s.apply_event(
            Event::ServiceStarting { downloading: true },
            0.01,
            tx,
        );
        s.apply_event(
            Event::ModelProgress {
                bytes: 4_979_460_352,
                total: Some(4_979_460_352),
                speed_bps: 50.0e6,
            },
            2.0,
            tx,
        );
        s.apply_event(
            Event::ServiceRunning { owned: true },
            3.0,
            tx,
        );
    });
    rt.frame(0.0);
    assert!(rt.state.installed);
    assert!(!rt.state.setup_active);
    assert!(rt.state.service.is_running());
    assert_eq!(rt.state.stages[Stage::Launch.index()].status, StageStatus::Done);
    assert!(rt.state.toast.is_some());
}

#[test]
fn stopping_during_download_keeps_setup_available() {
    let mut s = State::with_paths(temp_paths("pause"));
    scene_setup(&mut s);
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.apply_event(Event::ServiceStopping, 1.0, tx);
        s.apply_event(Event::ServiceStopped, 1.2, tx);
    });
    assert!(!rt.state.installed);
    assert!(!rt.state.setup_active);
    assert_eq!(rt.state.service, Service::Stopped);
    assert_eq!(rt.state.stages[Stage::Weights.index()].status, StageStatus::Pending);
    rt.frame(0.0);
    rt.find_by_role("button", "Скачать").expect("download button");
}

#[test]
fn first_launch_shows_download_list_and_button_without_downloading() {
    let s = State::with_paths(temp_paths("first-launch"));
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.apply_event(
            Event::InstallChecked {
                deps: false,
                weights: false,
                bytes: 0,
            },
            0.0,
            tx,
        );
        s.apply_event(Event::ServiceStopped, 0.1, tx);
    });
    rt.frame(0.0);
    assert!(!rt.state.installed);
    assert!(!rt.state.setup_active);
    assert_eq!(rt.state.service, Service::Stopped);
    rt.find_by_role("button", "Скачать").expect("download button");
    rt.find("stage-0").expect("runtime stage row");
    rt.find("stage-1").expect("package stage row");
    rt.find("stage-2").expect("weights stage row");
    assert!(rt.find_by_role("button", "Приостановить загрузку").is_err());
}

#[test]
fn finished_download_stays_stopped_and_offers_launch() {
    let mut s = State::with_paths(temp_paths("download-done"));
    scene_setup(&mut s);
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        s.apply_event(Event::SetupFinished, 1.0, tx);
    });
    rt.frame(0.0);
    assert!(rt.state.installed);
    assert!(!rt.state.setup_active);
    assert_eq!(rt.state.service, Service::Stopped);
    rt.find_by_role("button", "Запустить сервис").expect("launch button");
    assert!(rt.find_by_role("button", "Остановить сервер").is_err());
}

#[test]
fn poll_is_at_rest_when_nothing_happens() {
    let mut s = installed_state("idle");
    s.service = Service::Stopped;
    let mut rt = runtime_with(s);
    rt.update(|s, tx| {
        assert!(!poll(s, 0.0, tx));
    });
}
