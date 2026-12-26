//! UI state, actions and how worker events update the screen.

use std::time::Duration;

use rune::{LiveRegion, TextEdit, Tx};

use crate::backend::Backend;
use crate::config::{Config, Ctx, Effort, parse_port};
use crate::paths::Paths;
use crate::protocol::{
    BenchmarkOk, Command, Event, SpeedSample, Stage, StageStatus, clip_line, format_bytes,
    format_gb, format_rate,
};

#[derive(Clone, Debug)]
pub struct StageInfo {
    pub status: StageStatus,
    pub detail: String,
}

impl StageInfo {
    fn new() -> Self {
        StageInfo {
            status: StageStatus::Pending,
            detail: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Service {
    Unknown,
    Stopped,
    Starting { downloading: bool },
    Running { owned: bool },
    Stopping,
    Failed(String),
}

impl Service {
    pub fn is_running(&self) -> bool {
        matches!(self, Service::Running { .. })
    }

    /// Starting, running or stopping: launch options are locked.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Service::Starting { .. } | Service::Running { .. } | Service::Stopping
        )
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Service::Starting { .. } | Service::Stopping)
    }
}

pub struct State {
    pub paths: Paths,
    pub config: Config,
    pub port_edit: TextEdit,
    pub port_invalid: bool,
    pub service: Service,
    pub stages: [StageInfo; 4],
    pub installed: bool,
    pub setup_active: bool,
    pub deps_installed: bool,
    pub weights_ready: bool,
    pub model_bytes: u64,
    pub model_total: Option<u64>,
    pub model_speed_bps: f64,
    pub speed: Option<SpeedSample>,
    pub history: Vec<f64>,
    pub requests: u64,
    pub benchmarking: bool,
    pub bench_error: Option<String>,
    pub bench_mark: u64,
    pub bench_pending: Option<(BenchmarkOk, f64)>,
    pub logs: Vec<String>,
    pub logs_open: bool,
    pub toast: Option<String>,
    pub toast_until: Option<f64>,
    pub spinner: f32,
    pub backend: Backend,
    pub started: bool,
    /// `None` follows the system appearance; scenes set this for light/dark snapshots.
    pub theme_override: Option<bool>,
}

impl Default for State {
    fn default() -> Self {
        State::with_paths(Paths::detect())
    }
}

impl State {
    pub fn with_paths(paths: Paths) -> State {
        let config = Config::load(&paths.config_file());
        let port_edit = TextEdit::new(config.port.to_string());
        let backend = Backend::new(paths.clone());
        State {
            paths,
            config,
            port_edit,
            port_invalid: false,
            service: Service::Unknown,
            stages: std::array::from_fn(|_| StageInfo::new()),
            installed: false,
            setup_active: false,
            deps_installed: false,
            weights_ready: false,
            model_bytes: 0,
            model_total: None,
            model_speed_bps: 0.0,
            speed: None,
            history: Vec::new(),
            requests: 0,
            benchmarking: false,
            bench_error: None,
            bench_mark: 0,
            bench_pending: None,
            logs: Vec::new(),
            logs_open: false,
            toast: None,
            toast_until: None,
            spinner: 0.0,
            backend,
            started: false,
            theme_override: None,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.service.is_active()
    }

    pub fn is_animating(&self) -> bool {
        self.service.is_busy()
            || self.benchmarking
            || (self.setup_active
                && self
                    .stages
                    .iter()
                    .any(|stage| stage.status == StageStatus::Running))
    }

    pub fn downloading(&self) -> bool {
        matches!(self.service, Service::Starting { downloading: true }) && self.setup_active
    }

    pub fn weights_fraction(&self) -> f32 {
        match self.model_total {
            Some(total) if total > 0 => (self.model_bytes as f32 / total as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn eta_seconds(&self) -> Option<f64> {
        let total = self.model_total?;
        if self.model_speed_bps <= 1.0 || self.model_bytes >= total {
            return None;
        }
        Some((total - self.model_bytes) as f64 / self.model_speed_bps)
    }

    // ---- actions -------------------------------------------------------

    pub fn request_bootstrap(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.backend.send(Command::Bootstrap);
    }

    pub fn request_setup(&mut self, tx: &mut Tx) {
        if self.setup_active && matches!(self.service, Service::Starting { .. }) {
            return;
        }
        self.setup_active = true;
        self.service = Service::Starting {
            downloading: !self.weights_ready,
        };
        self.bench_error = None;
        for stage in &mut self.stages {
            stage.status = StageStatus::Pending;
            stage.detail.clear();
        }
        if self.deps_installed {
            self.stages[Stage::Runtime.index()].status = StageStatus::Done;
            self.stages[Stage::Runtime.index()].detail = "uv и Python 3.12 готовы".into();
            self.stages[Stage::Package.index()].status = StageStatus::Done;
            self.stages[Stage::Package.index()].detail = "fermion-research установлен".into();
        }
        if self.weights_ready {
            self.stages[Stage::Weights.index()].status = StageStatus::Done;
            self.stages[Stage::Weights.index()].detail = "Веса уже на диске".into();
        }
        self.reset_speed();
        self.backend.send(Command::Setup);
        tx.announce("Загрузка запущена", LiveRegion::Polite);
    }

    pub fn request_start(&mut self, tx: &mut Tx) {
        if self.is_locked() {
            return;
        }
        if !self.installed {
            self.request_setup(tx);
            return;
        }
        self.service = Service::Starting {
            downloading: !self.weights_ready,
        };
        self.setup_active = false;
        self.bench_error = None;
        self.reset_speed();
        self.backend.send(Command::Start {
            config: self.config.clone(),
        });
        tx.announce("Запуск сервера", LiveRegion::Polite);
    }

    pub fn request_stop(&mut self, tx: &mut Tx) {
        if !self.service.is_active() {
            return;
        }
        self.service = Service::Stopping;
        self.backend.send(Command::Stop);
        tx.announce("Остановка сервера", LiveRegion::Polite);
    }

    pub fn request_benchmark(&mut self, tx: &mut Tx) {
        if !self.service.is_running() || self.benchmarking {
            return;
        }
        self.benchmarking = true;
        self.bench_error = None;
        self.bench_mark = self.requests;
        self.backend.send(Command::Benchmark {
            port: self.config.port,
        });
        tx.announce("Замер скорости", LiveRegion::Polite);
    }

    pub fn commit_port(&mut self) {
        if self.is_locked() {
            return;
        }
        let text = self.port_edit.text.trim().to_string();
        match parse_port(&text) {
            Some(port) => {
                self.port_invalid = false;
                if self.config.port != port {
                    self.config.port = port;
                    self.save_config();
                }
            }
            None => self.port_invalid = true,
        }
    }

    pub fn set_ctx(&mut self, ctx: Ctx) {
        if self.is_locked() || self.config.ctx == ctx {
            return;
        }
        self.config.ctx = ctx;
        self.save_config();
    }

    pub fn set_effort(&mut self, effort: Effort) {
        if self.is_locked() || self.config.effort == effort {
            return;
        }
        self.config.effort = effort;
        self.save_config();
    }

    pub fn toggle_speculative(&mut self) {
        if self.is_locked() {
            return;
        }
        self.config.speculative = !self.config.speculative;
        self.save_config();
    }

    pub fn save_config(&self) {
        self.config.save(&self.paths.config_file());
    }

    pub fn show_toast(&mut self, text: impl Into<String>, now: f64, tx: &mut Tx) {
        let text = text.into();
        self.toast = Some(text);
        self.toast_until = Some(now + 2.2);
        tx.wake_after(Duration::from_millis(2300));
    }

    fn reset_speed(&mut self) {
        self.speed = None;
        self.history.clear();
        self.requests = 0;
        self.benchmarking = false;
        self.bench_pending = None;
    }

    fn push_speed(&mut self, sample: SpeedSample) {
        if self.history.len() >= 24 {
            self.history.remove(0);
        }
        self.history.push(sample.tps);
        self.requests = self.requests.saturating_add(1);
        self.speed = Some(sample);
    }

    pub fn shutdown(&self) {
        self.backend.shutdown();
    }

    // ---- worker events -------------------------------------------------

    pub fn apply_event(&mut self, event: Event, now: f64, tx: &mut Tx) {
        match event {
            Event::Log(line) => {
                self.logs.push(line);
                if self.logs.len() > 400 {
                    self.logs.drain(..100);
                }
            }
            Event::InstallChecked {
                deps,
                weights,
                bytes,
            } => {
                self.deps_installed = deps;
                self.weights_ready = weights;
                self.model_bytes = bytes;
                if deps {
                    let runtime = &mut self.stages[Stage::Runtime.index()];
                    if runtime.status == StageStatus::Pending {
                        runtime.status = StageStatus::Done;
                        runtime.detail = "uv и Python 3.12 готовы".into();
                    }
                    let package = &mut self.stages[Stage::Package.index()];
                    if package.status == StageStatus::Pending {
                        package.status = StageStatus::Done;
                        package.detail = "fermion-research установлен".into();
                    }
                }
                if weights {
                    let w = &mut self.stages[Stage::Weights.index()];
                    if w.status == StageStatus::Pending {
                        w.status = StageStatus::Done;
                        w.detail = "Веса уже на диске".into();
                    }
                    let l = &mut self.stages[Stage::Launch.index()];
                    if l.status == StageStatus::Pending {
                        l.status = StageStatus::Done;
                        l.detail.clear();
                    }
                }
                self.installed = deps && weights;
            }
            Event::Stage {
                stage,
                status,
                detail,
            } => {
                let info = &mut self.stages[stage.index()];
                info.status = status;
                if status == StageStatus::Pending {
                    info.detail.clear();
                } else if let Some(detail) = detail {
                    info.detail = detail;
                }
            }
            Event::ModelProgress {
                bytes,
                total,
                speed_bps,
            } => {
                self.model_bytes = bytes;
                self.model_total = total;
                self.model_speed_bps = speed_bps;
                let info = &mut self.stages[Stage::Weights.index()];
                if info.status != StageStatus::Done {
                    info.status = StageStatus::Running;
                    info.detail = match total {
                        Some(total) => format!(
                            "{} из {} ГБ · {}",
                            format_gb(bytes),
                            format_gb(total),
                            format_rate(speed_bps)
                        ),
                        None => format!("{} · {}", format_bytes(bytes), format_rate(speed_bps)),
                    };
                }
            }
            Event::ServiceStarting { downloading } => {
                self.service = Service::Starting { downloading };
                self.reset_speed();
                self.bench_error = None;
                if !self.installed {
                    self.setup_active = true;
                    if downloading {
                        let w = &mut self.stages[Stage::Weights.index()];
                        if w.status != StageStatus::Done {
                            w.status = StageStatus::Running;
                            if w.detail.is_empty() {
                                w.detail = "Ожидание потока данных…".into();
                            }
                        }
                        let l = &mut self.stages[Stage::Launch.index()];
                        l.status = StageStatus::Pending;
                        l.detail.clear();
                    } else {
                        let w = &mut self.stages[Stage::Weights.index()];
                        w.status = StageStatus::Done;
                        w.detail = "Веса уже на диске".into();
                        let l = &mut self.stages[Stage::Launch.index()];
                        l.status = StageStatus::Running;
                        l.detail = "Загрузка модели в память…".into();
                    }
                }
            }
            Event::ServiceRunning { owned } => {
                let was_setup = self.setup_active || !self.installed;
                self.service = Service::Running { owned };
                self.installed = true;
                self.setup_active = false;
                self.deps_installed = true;
                self.weights_ready = true;
                for stage in Stage::ALL {
                    let info = &mut self.stages[stage.index()];
                    info.status = StageStatus::Done;
                }
                self.stages[Stage::Weights.index()].detail = "Веса загружены".into();
                self.stages[Stage::Launch.index()].detail = "Сервер готов".into();
                if was_setup {
                    self.show_toast("Первый запуск завершён — сервер работает", now, tx);
                }
            }
            Event::ServiceStopping => {
                self.service = Service::Stopping;
            }
            Event::ServiceStopped => {
                self.service = Service::Stopped;
                self.setup_active = false;
                self.benchmarking = false;
                self.bench_pending = None;
                if !self.installed {
                    let w = &mut self.stages[Stage::Weights.index()];
                    if w.status == StageStatus::Running {
                        w.status = StageStatus::Pending;
                        w.detail = "Загрузка приостановлена".into();
                    }
                    let l = &mut self.stages[Stage::Launch.index()];
                    if matches!(l.status, StageStatus::Running | StageStatus::Done) {
                        l.status = StageStatus::Pending;
                        l.detail.clear();
                    }
                }
            }
            Event::SetupFinished => {
                self.installed = true;
                self.deps_installed = true;
                self.weights_ready = true;
                self.setup_active = false;
                self.service = Service::Stopped;
                self.benchmarking = false;
                self.bench_pending = None;
                if let Some(total) = self.model_total {
                    self.model_bytes = total;
                }
                for stage in Stage::ALL {
                    let info = &mut self.stages[stage.index()];
                    info.status = StageStatus::Done;
                    info.detail.clear();
                }
                self.stages[Stage::Runtime.index()].detail = "uv и Python 3.12 готовы".into();
                self.stages[Stage::Package.index()].detail = "fermion-research установлен".into();
                self.stages[Stage::Weights.index()].detail = "Веса загружены".into();
                self.stages[Stage::Launch.index()].status = StageStatus::Pending;
                self.show_toast(
                    "Загрузка завершена — нажмите «Запустить сервис»",
                    now,
                    tx,
                );
            }
            Event::ServiceFailed(message) => {
                self.service = Service::Failed(message.clone());
                self.setup_active = false;
                self.benchmarking = false;
                self.bench_pending = None;
                let failed_mark = clip_line(&message, 150);
                if let Some(stage) = self
                    .stages
                    .iter_mut()
                    .find(|stage| stage.status == StageStatus::Running)
                {
                    stage.status = StageStatus::Failed;
                    stage.detail = failed_mark;
                }
            }
            Event::Speed(sample) => {
                self.push_speed(sample);
                if let Some((_, _)) = self.bench_pending.take() {
                    let tps = self.speed.as_ref().map(|s| s.tps).unwrap_or(0.0);
                    self.show_toast(format!("Замер скорости: {tps:.1} ток/с"), now, tx);
                }
            }
            Event::BenchmarkDone(Ok(ok)) => {
                self.benchmarking = false;
                let fresh = self.requests > self.bench_mark && self.speed.is_some();
                if fresh {
                    let tps = self.speed.as_ref().map(|s| s.tps).unwrap_or(0.0);
                    self.show_toast(format!("Замер скорости: {tps:.1} ток/с"), now, tx);
                } else {
                    self.bench_pending = Some((ok, now));
                }
            }
            Event::BenchmarkDone(Err(message)) => {
                self.benchmarking = false;
                self.bench_error = Some(message);
            }
        }
    }
}

/// Called at the start of every frame; returns false when the window is at rest.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let events = s.backend.drain();
    if !events.is_empty() {
        for event in events {
            s.apply_event(event, now, tx);
        }
        changed = true;
    }
    if let Some((_, at)) = &s.bench_pending
        && now - *at >= 1.5
        && let Some((ok, _)) = s.bench_pending.take()
    {
        let tps = if ok.tokens > 0 && ok.seconds > 0.0 {
            ok.tps_wall
        } else {
            0.0
        };
        if ok.tokens > 0 {
            s.push_speed(SpeedSample {
                tps,
                out_tokens: ok.tokens,
                in_tokens: 0,
                cached_tokens: 0,
                duration_s: ok.seconds,
                path: "/v1/chat/completions".into(),
                status: 200,
            });
        }
        s.show_toast(format!("Замер скорости: {tps:.1} ток/с"), now, tx);
        changed = true;
    }
    if let Some(until) = s.toast_until
        && now >= until
    {
        s.toast = None;
        s.toast_until = None;
        changed = true;
    }
    if s.is_animating() {
        s.spinner = ((now * 5.2) as f32) % std::f32::consts::TAU;
        changed = true;
    }
    if changed {
        tx.instant();
    }
    changed
}
