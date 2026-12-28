//! Background worker: installs the runtime, supervises `fermion serve`, tails its log and
//! turns request log lines into token/s samples.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rune::Waker;

use crate::config::Config;
use crate::http;
use crate::paths;
use crate::paths::{Paths, draft_present, find_on_path, model_total_bytes, weights_present};
use crate::protocol::{
    Command, Event, Stage, StageStatus, clean_line, clip_line, parse_request_log,
};

const WORKER_TICK: Duration = Duration::from_millis(90);
const PROGRESS_EVERY: Duration = Duration::from_millis(350);
const PROBE_EVERY: Duration = Duration::from_millis(450);
const STOP_GRACE: Duration = Duration::from_secs(4);
const STOP_POLL: Duration = Duration::from_millis(60);
const DRAIN_SETTLE: Duration = Duration::from_millis(25);
const BENCH_LOG_DELAY: Duration = Duration::from_millis(180);
const TAIL_CAP: usize = 24;
const TAIL_CLIP: usize = 240;

type Events = Arc<Mutex<Vec<Event>>>;
type Wake = Arc<Mutex<Option<Waker>>>;

/// Shared handle for queuing worker events and waking the UI thread.
#[derive(Clone)]
struct EventSink {
    events: Events,
    wake: Wake,
}

impl EventSink {
    fn emit(&self, event: Event) {
        self.events.lock().unwrap().push(event);
        let waker = self.wake.lock().unwrap().clone();
        if let Some(wake) = waker {
            wake();
        }
    }
}

/// UI-thread handle to the background worker.
pub struct Backend {
    cmd_tx: Sender<Command>,
    sink: EventSink,
}

impl Backend {
    pub fn new(paths: Paths) -> Backend {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let sink = EventSink {
            events: Arc::new(Mutex::new(Vec::new())),
            wake: Arc::new(Mutex::new(None)),
        };
        let worker = Worker {
            paths,
            sink: sink.clone(),
            child: None,
            download: None,
            active_port: paths::DEFAULT_PORT,
        };
        let _ = thread::Builder::new()
            .name("neutrino-worker".into())
            .spawn(move || worker.run(cmd_rx));
        Backend { cmd_tx, sink }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn set_waker(&self, waker: Waker) {
        *self.sink.wake.lock().unwrap() = Some(waker);
    }

    pub fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.sink.events.lock().unwrap())
    }

    /// Stop the server (and any external instance we started earlier) and wait briefly.
    pub fn shutdown(&self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        self.send(Command::Shutdown { ack: Some(ack_tx) });
        let _ = ack_rx.recv_timeout(Duration::from_secs(5));
    }
}

/// Child stdout/stderr lines with a bounded tail kept for error messages.
struct Output {
    lines: Receiver<String>,
    tail: VecDeque<String>,
}

impl Output {
    fn new(lines: Receiver<String>) -> Self {
        Self {
            lines,
            tail: VecDeque::new(),
        }
    }

    /// Drain available lines, cleaning/filtering them and updating the tail.
    fn poll(&mut self, mut on_line: impl FnMut(&str)) {
        while let Ok(raw) = self.lines.try_recv() {
            let line = clean_line(&raw);
            if line.is_empty() {
                continue;
            }
            self.tail.push_back(clip_line(&line, TAIL_CLIP));
            if self.tail.len() > TAIL_CAP {
                self.tail.pop_front();
            }
            on_line(&line);
        }
    }

    fn tail(&self) -> Vec<String> {
        self.tail.iter().cloned().collect()
    }
}

/// Smoothed download speed estimated from files growing on disk.
struct ProgressTracker {
    last_progress: Instant,
    last_at: Instant,
    last_bytes: u64,
    speed_bps: f64,
}

impl ProgressTracker {
    fn new(now: Instant, bytes: u64) -> Self {
        Self {
            last_progress: now - Duration::from_secs(1),
            last_at: now,
            last_bytes: bytes,
            speed_bps: 0.0,
        }
    }

    fn due(&self, now: Instant) -> bool {
        now.duration_since(self.last_progress) >= PROGRESS_EVERY
    }

    /// Record the current on-disk size and return the exponentially smoothed speed.
    fn record(&mut self, now: Instant, bytes: u64) -> f64 {
        let dt = now.duration_since(self.last_at).as_secs_f64().max(0.001);
        let instant = bytes.saturating_sub(self.last_bytes) as f64 / dt;
        self.speed_bps = if self.speed_bps <= 0.0 {
            instant
        } else {
            self.speed_bps * 0.55 + instant * 0.45
        };
        self.last_progress = now;
        self.last_at = now;
        self.last_bytes = bytes;
        self.speed_bps
    }

    fn speed_bps(&self) -> f64 {
        self.speed_bps
    }
}

struct ChildState {
    child: Child,
    out: Output,
    port: u16,
    ready: bool,
    saw_ready: bool,
    stopping: bool,
    downloading: bool,
    progress: ProgressTracker,
    last_probe: Instant,
}

struct DownloadState {
    child: Child,
    out: Output,
    progress: ProgressTracker,
}

struct Worker {
    paths: Paths,
    sink: EventSink,
    child: Option<ChildState>,
    download: Option<DownloadState>,
    active_port: u16,
}

impl Worker {
    fn emit(&self, event: Event) {
        self.sink.emit(event);
    }

    fn log(&self, message: impl Into<String>) {
        self.emit(Event::Log(message.into()));
    }

    fn run(mut self, cmd_rx: Receiver<Command>) {
        loop {
            match cmd_rx.recv_timeout(WORKER_TICK) {
                Ok(Command::Shutdown { ack }) => {
                    self.stop_all();
                    if let Some(ack) = ack {
                        let _ = ack.send(());
                    }
                    return;
                }
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.stop_all();
                    return;
                }
            }
            self.poll_child();
            self.poll_download();
        }
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Bootstrap => {
                let deps = self.deps_installed();
                let weights = weights_present(&self.paths) && draft_present(&self.paths);
                let bytes = paths::dir_size(&self.paths.models_dir());
                let config = Config::load(&self.paths.config_file());
                self.active_port = config.port;
                self.emit(Event::InstallChecked {
                    deps,
                    weights,
                    bytes,
                });
                if deps && weights {
                    if self.child.is_none() && http::probe(config.port) {
                        self.emit(Event::ServiceRunning { owned: false });
                    } else if self.child.is_none() {
                        self.emit(Event::ServiceStopped);
                    }
                } else {
                    self.emit(Event::ServiceStopped);
                }
            }
            Command::Setup => {
                self.run_setup();
            }
            Command::Start { config } => {
                self.active_port = config.port;
                if !self.deps_installed() {
                    self.emit(Event::ServiceFailed(
                        "Компоненты ещё не установлены. Запустите установку.".into(),
                    ));
                    return;
                }
                if self.child.is_none() && http::probe(config.port) {
                    self.emit(Event::ServiceRunning { owned: false });
                    return;
                }
                self.start_child(config);
            }
            Command::Stop => {
                if self.download.is_some() {
                    self.stop_download();
                } else {
                    self.stop_child();
                }
            }
            Command::Benchmark { port } => {
                let sink = self.sink.clone();
                let _ = thread::Builder::new()
                    .name("neutrino-bench".into())
                    .spawn(move || {
                        let result = http::benchmark(port, Duration::from_secs(180));
                        if result.is_ok() {
                            // Let the server's request log line reach the worker first.
                            thread::sleep(BENCH_LOG_DELAY);
                        }
                        sink.emit(Event::BenchmarkDone(result));
                    });
            }
            Command::Shutdown { .. } => {}
        }
    }

    fn uv_available(&self) -> Option<PathBuf> {
        let local = self.paths.uv_bin();
        if local.is_file() {
            return Some(local);
        }
        find_on_path("uv")
    }

    fn deps_installed(&self) -> bool {
        self.uv_available().is_some() && self.paths.fermion_bin().is_file()
    }

    fn fail_stage(&self, stage: Stage, message: &str) {
        self.emit(Event::Stage {
            stage,
            status: StageStatus::Failed,
            detail: Some(clip_line(message, 140)),
        });
        self.emit(Event::Log(format!("Ошибка: {message}")));
        self.emit(Event::ServiceFailed(message.to_string()));
    }

    fn run_setup(&mut self) {
        if self.child.is_some() {
            self.stop_child();
        }
        if self.download.is_some() {
            self.stop_download();
        }
        self.log("Проверка компонентов…");

        let uv = match self.ensure_uv() {
            Ok(uv) => uv,
            Err(message) => return self.fail_stage(Stage::Runtime, &message),
        };
        if let Err(message) = self.ensure_venv(&uv) {
            return self.fail_stage(Stage::Runtime, &message);
        }
        self.emit(Event::Stage {
            stage: Stage::Runtime,
            status: StageStatus::Done,
            detail: Some("uv и Python 3.12 готовы".into()),
        });

        if let Err(message) = self.ensure_package(&uv) {
            return self.fail_stage(Stage::Package, &message);
        }

        if weights_present(&self.paths) && draft_present(&self.paths) {
            self.emit(Event::Stage {
                stage: Stage::Weights,
                status: StageStatus::Done,
                detail: Some("Веса уже на диске".into()),
            });
            self.emit(Event::SetupFinished);
        } else {
            self.start_download();
        }
    }

    /// Downloads the weights with the same Hugging Face helper `fermion serve` uses,
    /// but in its own process so the server itself is not started.
    fn start_download(&mut self) {
        let python = self.paths.python_bin();
        if !python.is_file() {
            return self.fail_stage(
                Stage::Weights,
                "Не найдено окружение Python для загрузки весов модели",
            );
        }
        let removed = paths::clean_incomplete(&self.paths.models_dir());
        if removed > 0 {
            self.log(format!(
                "Удалено незавершённых загрузок: {removed}. Загрузка начнётся заново."
            ));
        }
        self.emit(Event::ServiceStarting { downloading: true });
        self.emit(Event::Stage {
            stage: Stage::Weights,
            status: StageStatus::Running,
            detail: Some("Скачивание весов модели…".into()),
        });
        self.log("Скачиваем веса Neutrino-2 и draft-голову с Hugging Face…");

        let script = r#"
import sys
from fermion._neutrino2.profiles import ensure_weights

model, spec = ensure_weights(need_spec=True, auto_download=True)
if not model or not spec:
    sys.exit("не удалось скачать веса модели")
print("Веса модели загружены.")
"#;
        let mut cmd = hidden_command(&python);
        cmd.arg("-c")
            .arg(script)
            .env("FERMION_HOME", self.paths.fermion_home())
            .env("HF_HOME", self.paths.hf_home())
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("HF_HUB_DISABLE_PROGRESS_BARS", "1")
            .env("PYTHONUNBUFFERED", "1")
            .current_dir(&self.paths.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                let message = format!("Не удалось запустить загрузку весов: {err}");
                return self.fail_stage(Stage::Weights, &message);
            }
        };
        let now = Instant::now();
        let out = spawn_output(&mut child);
        let progress = ProgressTracker::new(now, paths::dir_size(&self.paths.models_dir()));
        self.download = Some(DownloadState {
            child,
            out,
            progress,
        });
    }

    fn poll_download(&mut self) {
        let finished = {
            let Self {
                paths,
                sink,
                download,
                ..
            } = self;
            let Some(d) = download.as_mut() else {
                return;
            };
            drain_log(&mut d.out, sink);

            match d.child.try_wait() {
                Ok(Some(status)) => {
                    thread::sleep(DRAIN_SETTLE);
                    drain_log(&mut d.out, sink);
                    Some((status, d.out.tail(), d.progress.speed_bps()))
                }
                Ok(None) => {
                    let now = Instant::now();
                    if d.progress.due(now) {
                        let bytes = paths::dir_size(&paths.models_dir());
                        let speed_bps = d.progress.record(now, bytes);
                        sink.emit(Event::ModelProgress {
                            bytes,
                            total: model_total_bytes(),
                            speed_bps,
                        });
                    }
                    None
                }
                Err(_) => None,
            }
        };
        let Some((status, tail, speed)) = finished else {
            return;
        };
        self.download = None;
        if status.success() && weights_present(&self.paths) && draft_present(&self.paths) {
            let bytes = paths::dir_size(&self.paths.models_dir());
            let total = model_total_bytes().or(Some(bytes));
            self.emit(Event::ModelProgress {
                bytes,
                total,
                speed_bps: speed,
            });
            self.emit(Event::Stage {
                stage: Stage::Weights,
                status: StageStatus::Done,
                detail: Some(Stage::Weights.done_detail().into()),
            });
            self.log("Загрузка завершена. Сервер не запущен — нажмите «Запустить сервис».");
            self.emit(Event::SetupFinished);
        } else {
            let message = if status.success() {
                "Загрузка весов завершилась, но файлы модели не найдены".to_string()
            } else {
                download_error_message(&status, &tail)
            };
            self.fail_stage(Stage::Weights, &message);
        }
    }

    fn stop_download(&mut self) {
        self.emit(Event::ServiceStopping);
        let Some(mut d) = self.download.take() else {
            self.emit(Event::ServiceStopped);
            return;
        };
        let sink = self.sink.clone();
        terminate_child(&mut d.child, || drain_log(&mut d.out, &sink));
        drain_log(&mut d.out, &sink);
        thread::sleep(DRAIN_SETTLE);
        drain_log(&mut d.out, &sink);
        self.emit(Event::Log("Загрузка приостановлена.".into()));
        self.emit(Event::ServiceStopped);
    }

    fn stop_all(&mut self) {
        if self.download.is_some() {
            self.stop_download();
        }
        self.stop_child();
    }

    fn ensure_uv(&mut self) -> Result<PathBuf, String> {
        let local = self.paths.uv_bin();
        if local.is_file() {
            return Ok(local);
        }
        self.emit(Event::Stage {
            stage: Stage::Runtime,
            status: StageStatus::Running,
            detail: Some("Скачивание uv с GitHub…".into()),
        });
        self.log("Скачиваем менеджер пакетов uv с GitHub…");
        match self.download_uv() {
            Ok(path) => {
                self.log("uv готов.");
                Ok(path)
            }
            Err(err) => match find_on_path("uv") {
                Some(system) => {
                    self.log(format!(
                        "Не удалось скачать uv ({err}); используем системный uv."
                    ));
                    Ok(system)
                }
                None => Err(format!("Не удалось скачать uv: {err}")),
            },
        }
    }

    fn download_uv(&self) -> Result<PathBuf, String> {
        let (triple, extension, tar_flag) = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => ("aarch64-apple-darwin", "tar.gz", "-xzf"),
            ("macos", "x86_64") => ("x86_64-apple-darwin", "tar.gz", "-xzf"),
            ("linux", "aarch64") => ("aarch64-unknown-linux-gnu", "tar.gz", "-xzf"),
            ("linux", "x86_64") => ("x86_64-unknown-linux-gnu", "tar.gz", "-xzf"),
            ("windows", "x86_64") => ("x86_64-pc-windows-msvc", "zip", "-xf"),
            ("windows", "aarch64") => ("aarch64-pc-windows-msvc", "zip", "-xf"),
            _ => return Err("нет готовой сборки uv для этой платформы".into()),
        };
        let filename = format!("uv-{triple}.{extension}");
        let url = format!("https://github.com/astral-sh/uv/releases/latest/download/{filename}");
        let downloads = self.paths.downloads_dir();
        std::fs::create_dir_all(&downloads)
            .map_err(|e| format!("не удалось создать {}: {e}", downloads.display()))?;
        let archive = downloads.join(&filename);

        let mut curl = hidden_command("curl");
        curl.args([
            "-fL",
            "--retry",
            "3",
            "--connect-timeout",
            "20",
            "--max-time",
            "300",
            "-sS",
            "-o",
        ])
        .arg(&archive)
        .arg(&url);
        let mut curl_error = String::new();
        run_streaming(&mut curl, |line| curl_error = line.to_string())
            .map_err(|e| join_error(e, &curl_error))?;

        let extract = downloads.join("uv-extract");
        let _ = std::fs::remove_dir_all(&extract);
        std::fs::create_dir_all(&extract)
            .map_err(|e| format!("не удалось создать {}: {e}", extract.display()))?;
        let mut tar = hidden_command("tar");
        tar.arg(tar_flag).arg(&archive).arg("-C").arg(&extract);
        let mut tar_error = String::new();
        run_streaming(&mut tar, |line| tar_error = line.to_string())
            .map_err(|e| join_error(e, &tar_error))?;

        let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let mut uv_file = extract.join(format!("uv-{triple}")).join(uv_name);
        if !uv_file.is_file() {
            uv_file = paths::find_file_named(&extract, uv_name, 6)
                .ok_or_else(|| "в архиве uv не найден бинарник".to_string())?;
        }
        std::fs::create_dir_all(self.paths.bin_dir())
            .map_err(|e| format!("не удалось создать {}: {e}", self.paths.bin_dir().display()))?;
        let target = self.paths.uv_bin();
        std::fs::copy(&uv_file, &target)
            .map_err(|e| format!("не удалось установить uv: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
        }
        let _ = std::fs::remove_dir_all(&extract);
        Ok(target)
    }

    fn ensure_venv(&self, uv: &Path) -> Result<(), String> {
        let python = self.paths.python_bin();
        if python.is_file() {
            return Ok(());
        }
        self.emit(Event::Stage {
            stage: Stage::Runtime,
            status: StageStatus::Running,
            detail: Some("Создание окружения Python 3.12…".into()),
        });
        self.log("Создаём окружение Python 3.12…");
        let venv = self.paths.venv_dir();
        if let Some(parent) = venv.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut cmd = hidden_command(uv);
        cmd.arg("venv")
            .arg("--python")
            .arg("3.12")
            .arg("--seed")
            .arg(&venv)
            .env("UV_PYTHON_INSTALL_DIR", self.paths.uv_python_dir())
            .env("UV_CACHE_DIR", self.paths.uv_cache_dir())
            .env("UV_PYTHON_DOWNLOADS", "automatic");
        let mut last = String::new();
        run_streaming(&mut cmd, |line| {
            last = line.to_string();
            let detail = clip_line(line, 92);
            self.emit(Event::Stage {
                stage: Stage::Runtime,
                status: StageStatus::Running,
                detail: Some(detail),
            });
        })
        .map_err(|e| join_error(e, &last))?;
        if !python.is_file() {
            return Err("uv venv завершился, но Python не найден в окружении".into());
        }
        self.log("Окружение Python готово.");
        Ok(())
    }

    fn ensure_package(&self, uv: &Path) -> Result<(), String> {
        let fermion = self.paths.fermion_bin();
        if fermion.is_file() {
            self.emit(Event::Stage {
                stage: Stage::Package,
                status: StageStatus::Done,
                detail: Some("Пакет уже установлен".into()),
            });
            return Ok(());
        }
        self.emit(Event::Stage {
            stage: Stage::Package,
            status: StageStatus::Running,
            detail: Some("Установка fermion-research (около 0,85 ГБ)…".into()),
        });
        self.log("Устанавливаем пакет fermion-research…");
        let mut cmd = hidden_command(uv);
        cmd.arg("pip")
            .arg("install")
            .arg("--python")
            .arg(self.paths.python_bin())
            .arg("fermion-research")
            .env("UV_PYTHON_INSTALL_DIR", self.paths.uv_python_dir())
            .env("UV_CACHE_DIR", self.paths.uv_cache_dir());
        let mut last = String::new();
        run_streaming(&mut cmd, |line| {
            last = line.to_string();
            self.log(line);
            self.emit(Event::Stage {
                stage: Stage::Package,
                status: StageStatus::Running,
                detail: Some(clip_line(line, 92)),
            });
        })
        .map_err(|e| join_error(e, &last))?;
        if !fermion.is_file() {
            return Err("fermion-research установлен, но команда fermion не найдена".into());
        }
        self.log("fermion-research установлен.");
        self.emit(Event::Stage {
            stage: Stage::Package,
            status: StageStatus::Done,
            detail: Some("fermion-research установлен".into()),
        });
        Ok(())
    }

    fn start_child(&mut self, config: Config) {
        let fermion = self.paths.fermion_bin();
        if !fermion.is_file() {
            self.emit(Event::ServiceFailed(
                "Fermion Runtime не установлен. Запустите установку.".into(),
            ));
            return;
        }
        let downloading = !(weights_present(&self.paths) && draft_present(&self.paths));
        if downloading {
            let removed = paths::clean_incomplete(&self.paths.models_dir());
            if removed > 0 {
                self.log(format!(
                    "Удалено незавершённых загрузок: {removed}. Загрузка начнётся заново."
                ));
            }
        }
        self.emit(Event::ServiceStarting { downloading });

        let mut cmd = hidden_command(&fermion);
        cmd.arg("serve")
            .arg("neutrino-2")
            .arg("--port")
            .arg(config.port.to_string())
            .arg("--ctx")
            .arg(config.ctx.flag())
            .arg("--effort")
            .arg(config.effort.flag());
        if !config.speculative {
            cmd.arg("--no-spec");
        }
        cmd.env("FERMION_HOME", self.paths.fermion_home())
            .env("HF_HOME", self.paths.hf_home())
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("PYTHONUNBUFFERED", "1")
            .current_dir(&self.paths.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                let message = format!("Не удалось запустить сервер: {err}");
                return self.fail_stage(Stage::Launch, &message);
            }
        };
        let out = spawn_output(&mut child);

        self.emit(Event::Log(format!(
            "Запуск: fermion serve neutrino-2 --port {} --ctx {} --effort {}{}",
            config.port,
            config.ctx.flag(),
            config.effort.flag(),
            if config.speculative { "" } else { " --no-spec" }
        )));
        if downloading {
            self.emit(Event::Log(
                "Модель ещё не скачана — fermion загрузит веса с Hugging Face.".into(),
            ));
        }
        let now = Instant::now();
        let progress = ProgressTracker::new(now, paths::dir_size(&self.paths.models_dir()));
        self.child = Some(ChildState {
            child,
            out,
            port: config.port,
            ready: false,
            saw_ready: false,
            stopping: false,
            downloading,
            progress,
            last_probe: now - Duration::from_secs(1),
        });
    }

    fn poll_child(&mut self) {
        let Self {
            paths,
            sink,
            child,
            ..
        } = self;
        let Some(ch) = child.as_mut() else {
            return;
        };
        drain_child_lines(ch, sink);

        // 1. Process exit (checked before readiness probes).
        match ch.child.try_wait() {
            Ok(Some(status)) => {
                thread::sleep(DRAIN_SETTLE);
                drain_child_lines(ch, sink);
                let was_stopping = ch.stopping;
                let tail = ch.out.tail();
                *child = None;
                if was_stopping {
                    sink.emit(Event::ServiceStopped);
                } else {
                    let message = exit_message(&status, &tail);
                    sink.emit(Event::Log(format!("Ошибка: {message}")));
                    sink.emit(Event::ServiceFailed(message));
                }
                return;
            }
            Ok(None) => {}
            Err(_) => {}
        }

        let now = Instant::now();
        if ch.ready {
            return;
        }

        // 2. Weight download progress, measured from the files growing on disk.
        if ch.downloading && ch.progress.due(now) {
            let bytes = paths::dir_size(&paths.models_dir());
            let speed_bps = ch.progress.record(now, bytes);
            let total = model_total_bytes();
            let weights_ok = weights_present(paths) && draft_present(paths);
            if weights_ok {
                ch.downloading = false;
                sink.emit(Event::ModelProgress {
                    bytes: total.unwrap_or(bytes).max(bytes),
                    total,
                    speed_bps,
                });
                sink.emit(Event::Stage {
                    stage: Stage::Weights,
                    status: StageStatus::Done,
                    detail: Some(Stage::Weights.done_detail().into()),
                });
                sink.emit(Event::Stage {
                    stage: Stage::Launch,
                    status: StageStatus::Running,
                    detail: Some("Загрузка модели в память…".into()),
                });
            } else {
                sink.emit(Event::ModelProgress {
                    bytes,
                    total,
                    speed_bps,
                });
            }
        }

        // 3. Readiness probe once the server says it is listening (or weights are on disk).
        if now.duration_since(ch.last_probe) >= PROBE_EVERY {
            ch.last_probe = now;
            let maybe_up = ch.saw_ready || (!ch.downloading && weights_present(paths));
            if maybe_up && http::probe(ch.port) {
                ch.ready = true;
                sink.emit(Event::Stage {
                    stage: Stage::Launch,
                    status: StageStatus::Done,
                    detail: Some(Stage::Launch.done_detail().into()),
                });
                sink.emit(Event::ServiceRunning { owned: true });
            }
        }
    }

    fn stop_child(&mut self) {
        self.emit(Event::ServiceStopping);
        if let Some(mut ch) = self.child.take() {
            let sink = self.sink.clone();
            {
                let ChildState {
                    child,
                    out,
                    saw_ready,
                    downloading,
                    ..
                } = &mut ch;
                terminate_child(child, || {
                    drain_child_output(out, saw_ready, *downloading, &sink)
                });
            }
            drain_child_lines(&mut ch, &sink);
            thread::sleep(DRAIN_SETTLE);
            drain_child_lines(&mut ch, &sink);
            self.emit(Event::Log("Сервер остановлен.".into()));
            self.emit(Event::ServiceStopped);
            return;
        }
        // No child of ours: maybe a server from a previous app run is still alive.
        if self.stop_external(self.active_port) {
            self.emit(Event::Log("Внешний сервер Fermion остановлен.".into()));
        }
        self.emit(Event::ServiceStopped);
    }

    fn stop_external(&self, port: u16) -> bool {
        let Ok(text) = std::fs::read_to_string(self.paths.pid_file(port)) else {
            return false;
        };
        let Ok(pid) = text.trim().parse::<u32>() else {
            return false;
        };
        if !process_alive(pid) {
            return false;
        }
        signal_pid(pid, "TERM");
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if !process_alive(pid) {
                return true;
            }
            thread::sleep(Duration::from_millis(80));
        }
        signal_pid(pid, "KILL");
        true
    }
}

/// Create a child process that never opens a console window on Windows.
///
/// The GUI process has no console of its own, so Windows would otherwise allocate
/// a visible one for every console child (curl, tar, uv, python, fermion) and for
/// the processes those spawn. `CREATE_NO_WINDOW` gives the child an invisible
/// console that its descendants inherit.
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Process {
    let mut cmd = Process::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Spawn background line readers for the child's stdout and stderr.
fn spawn_output(child: &mut Child) -> Output {
    let (lines_tx, lines_rx) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        spawn_line_reader(stdout, lines_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_line_reader(stderr, lines_tx.clone());
    }
    drop(lines_tx);
    Output::new(lines_rx)
}

fn drain_log(out: &mut Output, sink: &EventSink) {
    out.poll(|line| sink.emit(Event::Log(line.to_string())));
}

fn drain_child_output(
    out: &mut Output,
    saw_ready: &mut bool,
    downloading: bool,
    sink: &EventSink,
) {
    out.poll(|line| {
        if line.contains("OpenAI API") {
            *saw_ready = true;
        }
        if downloading && line.contains("Downloading ") {
            sink.emit(Event::Stage {
                stage: Stage::Weights,
                status: StageStatus::Running,
                detail: Some(clip_line(line, 110)),
            });
        }
        if let Some(sample) = parse_request_log(line) {
            sink.emit(Event::Speed(sample));
        }
        sink.emit(Event::Log(line.to_string()));
    });
}

fn drain_child_lines(ch: &mut ChildState, sink: &EventSink) {
    drain_child_output(&mut ch.out, &mut ch.saw_ready, ch.downloading, sink);
}

/// Ask the child to exit, wait up to `STOP_GRACE`, then kill it. `on_tick` is called
/// while waiting so pending output can still be drained.
fn terminate_child(child: &mut Child, mut on_tick: impl FnMut()) -> bool {
    signal_pid(child.id(), "TERM");
    let deadline = Instant::now() + STOP_GRACE;
    let mut exited = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        on_tick();
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(STOP_POLL);
    }
    if !exited {
        let _ = child.kill();
        let _ = child.wait();
    }
    exited
}

fn download_error_message(status: &ExitStatus, tail: &[String]) -> String {
    let code = match status.code() {
        Some(code) => format!("код {code}"),
        None => "сигнал".into(),
    };
    match tail.iter().rev().find(|line| !line.is_empty()) {
        Some(line) => format!("Загрузка весов прервалась ({code}): {}", clip_line(line, 180)),
        None => format!("Загрузка весов прервалась ({code})."),
    }
}

fn exit_message(status: &ExitStatus, tail: &[String]) -> String {
    let code = match status.code() {
        Some(code) => format!("код {code}"),
        None => "сигнал".into(),
    };
    let interesting = tail.iter().rev().find(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("error")
            || lower.contains("could not")
            || lower.contains("traceback")
            || lower.contains("address already in use")
            || lower.contains("не удалось")
    });
    match interesting {
        Some(line) => format!("Сервер завершился ({code}): {}", clip_line(line, 180)),
        None => format!("Сервер завершился ({code})."),
    }
}

fn join_error(error: String, last: &str) -> String {
    if last.is_empty() {
        error
    } else {
        format!("{last} ({error})")
    }
}

fn run_streaming(
    cmd: &mut Process,
    mut on_line: impl FnMut(&str),
) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("не удалось запустить {}: {e}", cmd.get_program().to_string_lossy()))?;
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(out) = child.stdout.take() {
        spawn_line_reader(out, tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        spawn_line_reader(err, tx.clone());
    }
    drop(tx);
    let mut last = String::new();
    for raw in rx {
        let line = clean_line(&raw);
        if line.is_empty() {
            continue;
        }
        last = line.clone();
        on_line(&line);
    }
    let status = child
        .wait()
        .map_err(|e| format!("ошибка ожидания процесса: {e}"))?;
    if status.success() {
        Ok(())
    } else if last.is_empty() {
        Err(format!("процесс завершился с кодом {status}"))
    } else {
        Err(last)
    }
}

fn spawn_line_reader<R: Read + Send + 'static>(mut reader: R, tx: Sender<String>) {
    let _ = thread::Builder::new()
        .name("neutrino-pipe".into())
        .spawn(move || {
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for &byte in &buf[..n] {
                            if byte == b'\n' {
                                let line = String::from_utf8_lossy(&pending).to_string();
                                pending.clear();
                                if tx.send(line).is_err() {
                                    return;
                                }
                            } else if byte != b'\r' {
                                pending.push(byte);
                                if pending.len() > 64 * 1024 {
                                    let keep = pending.len() - 8192;
                                    pending.drain(..keep);
                                }
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            if !pending.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&pending).to_string());
            }
        });
}

#[cfg(unix)]
fn signal_pid(pid: u32, signal: &str) {
    let _ = hidden_command("kill")
        .arg(format!("-{signal}"))
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn signal_pid(pid: u32, _signal: &str) {
    let _ = hidden_command("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    hidden_command("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(windows)]
fn process_alive(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_cleans_lines_and_caps_tail() {
        let (tx, rx) = mpsc::channel();
        tx.send("\u{1b}[32mhello\u{1b}[0m".to_string()).unwrap();
        tx.send("   ".to_string()).unwrap();
        tx.send("world".to_string()).unwrap();
        let mut out = Output::new(rx);
        let mut seen = Vec::new();
        out.poll(|line| seen.push(line.to_string()));
        assert_eq!(seen, vec!["hello", "world"]);
        assert_eq!(out.tail(), vec!["hello", "world"]);
        for i in 0..(TAIL_CAP + 5) {
            tx.send(format!("line {i}")).unwrap();
        }
        out.poll(|_| {});
        assert_eq!(out.tail().len(), TAIL_CAP);
        assert_eq!(out.tail().last().unwrap(), &format!("line {}", TAIL_CAP + 4));
    }

    #[test]
    fn progress_tracker_smooths_speed() {
        let now = Instant::now();
        let mut tracker = ProgressTracker::new(now, 0);
        assert!(tracker.due(now));
        let first = tracker.record(now + Duration::from_millis(400), 1_000);
        assert!((first - 2_500.0).abs() < 1e-6);
        assert!(!tracker.due(now + Duration::from_millis(500)));
        let second = tracker.record(now + Duration::from_millis(800), 2_000);
        assert!((second - 2_500.0).abs() < 1e-6);
        assert_eq!(tracker.speed_bps(), second);
    }

    #[test]
    fn join_error_appends_context() {
        assert_eq!(join_error("failed".into(), ""), "failed");
        assert_eq!(join_error("failed".into(), "last line"), "last line (failed)");
    }

    #[cfg(unix)]
    #[test]
    fn exit_message_picks_the_most_relevant_line() {
        use std::os::unix::process::ExitStatusExt;
        let status = ExitStatus::from_raw(1 << 8);
        let tail = vec![
            "starting".to_string(),
            "OSError: [Errno 48] Address already in use".to_string(),
            "done".to_string(),
        ];
        let message = exit_message(&status, &tail);
        assert!(message.contains("код 1"));
        assert!(message.contains("Address already in use"));
        let plain = exit_message(&status, &["starting".to_string()]);
        assert_eq!(plain, "Сервер завершился (код 1).");
        let dl = download_error_message(&status, &tail);
        assert!(dl.contains("Загрузка весов прервалась"));
        assert!(dl.contains("done"));
    }
}
