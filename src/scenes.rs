//! Demo scenes for `--snap` / `--scene`: fill the state without touching the worker.

use rune::TextEdit;

use crate::config::Config;
use crate::paths;
use crate::protocol::{Stage, StageStatus};
use crate::state::{Service, State};

pub fn mark_installed(s: &mut State) {
    s.installed = true;
    s.deps_installed = true;
    s.weights_ready = true;
    s.setup_active = false;
    for stage in Stage::ALL {
        let info = &mut s.stages[stage.index()];
        info.status = StageStatus::Done;
        info.detail = stage.done_detail().into();
    }
    s.model_total = paths::model_total_bytes();
    s.model_bytes = s.model_total.unwrap_or(0);
    s.config = Config::default();
    s.port_edit = TextEdit::new("8008");
    s.port_invalid = false;
}

pub fn demo_logs(s: &mut State) {
    s.logs = vec![
        "[fermion] Neutrino-2 ready · Fermion-KV (Compact) · 131K ctx · draft head (tree)".into(),
        "[fermion] Studio UI  : http://127.0.0.1:8008/".into(),
        "[fermion] OpenAI API : http://127.0.0.1:8008/v1".into(),
        "[neutrino-2] prefill: 512 new tokens at position 0 (cache Fermion-KV (Compact), context 131072)"
            .into(),
        "[fermion] POST /v1/chat/completions 200 · 512 in (256 cached) · 132 out · 47.3 tok/s · 2.79s"
            .into(),
    ];
}

pub fn demo_speed(s: &mut State) {
    s.history = vec![38.4, 41.2, 44.8, 43.1, 46.5, 45.2, 48.9, 47.3];
    s.requests = 12;
    s.speed = Some(crate::protocol::SpeedSample {
        tps: 47.3,
        out_tokens: 132,
        in_tokens: 512,
        cached_tokens: 256,
        duration_s: 2.79,
        path: "/v1/chat/completions".into(),
        status: 200,
    });
}

pub fn scene_stopped(s: &mut State) {
    mark_installed(s);
    s.service = Service::Stopped;
}

pub fn scene_stopped_light(s: &mut State) {
    scene_stopped(s);
    s.theme_override = Some(false);
}

pub fn scene_running(s: &mut State) {
    mark_installed(s);
    s.service = Service::Running { owned: true };
    demo_speed(s);
    demo_logs(s);
}

pub fn scene_running_light(s: &mut State) {
    scene_running(s);
    s.theme_override = Some(false);
}

pub fn scene_starting(s: &mut State) {
    mark_installed(s);
    s.service = Service::Starting { downloading: false };
    let launch = &mut s.stages[Stage::Launch.index()];
    launch.status = StageStatus::Running;
    launch.detail = "Загрузка модели в память…".into();
    s.logs = vec![
        "Запуск: fermion serve neutrino-2 --port 8008 --ctx 131k --effort medium".into(),
        "[Fermion Studio] Loaded Neutrino-2 + speculative decoding (KV=Fermion-KV (Compact) 813.7 MB, ctx=131072)…"
            .into(),
    ];
}

pub fn scene_stopping(s: &mut State) {
    mark_installed(s);
    s.service = Service::Stopping;
    s.stages[Stage::Launch.index()].detail = "Завершаем процесс fermion…".into();
}

pub fn scene_failed(s: &mut State) {
    mark_installed(s);
    s.service = Service::Failed(
        "Сервер завершился (код 1): OSError: [Errno 48] Address already in use".into(),
    );
    s.logs = vec![
        "Запуск: fermion serve neutrino-2 --port 8008 --ctx 131k --effort medium".into(),
        "OSError: [Errno 48] Address already in use".into(),
    ];
}

pub fn scene_first_run(s: &mut State) {
    s.installed = false;
    s.deps_installed = false;
    s.weights_ready = false;
    s.setup_active = false;
    s.service = Service::Stopped;
    s.model_total = paths::model_total_bytes();
}

pub fn scene_installing(s: &mut State) {
    s.installed = false;
    s.deps_installed = false;
    s.weights_ready = false;
    s.setup_active = true;
    s.service = Service::Unknown;
    let runtime = &mut s.stages[Stage::Runtime.index()];
    runtime.status = StageStatus::Running;
    runtime.detail = "Создание окружения Python 3.12…".into();
    s.logs = vec![
        "Скачиваем менеджер пакетов uv с GitHub…".into(),
        "uv готов.".into(),
        "Создаём окружение Python 3.12…".into(),
    ];
}

pub fn scene_setup(s: &mut State) {
    s.installed = false;
    s.deps_installed = true;
    s.weights_ready = false;
    s.setup_active = true;
    s.stages[Stage::Runtime.index()].status = StageStatus::Done;
    s.stages[Stage::Runtime.index()].detail = Stage::Runtime.done_detail().into();
    s.stages[Stage::Package.index()].status = StageStatus::Done;
    s.stages[Stage::Package.index()].detail = Stage::Package.done_detail().into();
    s.stages[Stage::Weights.index()].status = StageStatus::Running;
    s.stages[Stage::Weights.index()].detail = "2,94 из 4,98 ГБ · 48,3 МБ/с".into();
    s.service = Service::Starting { downloading: true };
    s.model_total = paths::model_total_bytes();
    s.model_bytes = 2_940_000_000;
    s.model_speed_bps = 48_300_000.0;
    s.logs = vec![
        "Устанавливаем пакет fermion-research…".into(),
        "[fermion] Downloading Neutrino-2 weights from https://huggingface.co/FermionResearch/Neutrino-2…"
            .into(),
    ];
}

pub fn scene_setup_error(s: &mut State) {
    s.installed = false;
    s.deps_installed = false;
    s.weights_ready = false;
    s.setup_active = false;
    s.stages[Stage::Runtime.index()].status = StageStatus::Done;
    s.stages[Stage::Runtime.index()].detail = Stage::Runtime.done_detail().into();
    s.stages[Stage::Package.index()].status = StageStatus::Failed;
    s.stages[Stage::Package.index()].detail =
        "Не удалось установить fermion-research: ошибка соединения с pypi.org".into();
    s.service = Service::Failed(
        "Не удалось установить fermion-research: ошибка соединения с pypi.org".into(),
    );
}
