//! Messages between the UI thread and the background worker (installer + server supervisor).

use std::sync::mpsc::Sender;

use crate::config::Config;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Runtime,
    Package,
    Weights,
    Launch,
}

impl Stage {
    pub const ALL: [Stage; 4] = [Stage::Runtime, Stage::Package, Stage::Weights, Stage::Launch];

    pub fn index(self) -> usize {
        match self {
            Stage::Runtime => 0,
            Stage::Package => 1,
            Stage::Weights => 2,
            Stage::Launch => 3,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Stage::Runtime => "Среда выполнения",
            Stage::Package => "Fermion Runtime",
            Stage::Weights => "Веса модели",
            Stage::Launch => "Запуск сервера",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Stage::Runtime => "uv и Python 3.12 · около 0,1 ГБ",
            Stage::Package => "пакет fermion-research · около 0,85 ГБ",
            Stage::Weights => "Neutrino-2 и draft-голова · 4,98 ГБ",
            Stage::Launch => "загрузка модели в память",
        }
    }

    /// Detail label shown once the stage has completed successfully.
    pub fn done_detail(self) -> &'static str {
        match self {
            Stage::Runtime => "uv и Python 3.12 готовы",
            Stage::Package => "fermion-research установлен",
            Stage::Weights => "Веса загружены",
            Stage::Launch => "Сервер готов",
        }
    }
}

/// Detail label for weights that are already present on disk (no download needed).
pub const WEIGHTS_ON_DISK: &str = "Веса уже на диске";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StageStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SpeedSample {
    pub tps: f64,
    pub out_tokens: u64,
    pub in_tokens: u64,
    pub cached_tokens: u64,
    pub duration_s: f64,
    pub path: String,
    pub status: u16,
}

#[derive(Clone, Debug)]
pub struct BenchmarkOk {
    pub tokens: u64,
    pub seconds: f64,
    /// Decode rate implied by wall-clock request time (lower than server decode tok/s).
    pub tps_wall: f64,
}

#[derive(Debug)]
pub enum Command {
    /// Inspect the installation and detect an already running server.
    /// Never downloads anything: the user starts setup with the «Скачать» button.
    Bootstrap,
    /// Download and install missing components (environment, package, weights).
    /// Does not start the server.
    Setup,
    Start { config: Config },
    Stop,
    Benchmark { port: u16 },
    Shutdown { ack: Option<Sender<()>> },
}

#[derive(Clone, Debug)]
pub enum Event {
    Log(String),
    InstallChecked {
        deps: bool,
        weights: bool,
        bytes: u64,
    },
    Stage {
        stage: Stage,
        status: StageStatus,
        detail: Option<String>,
    },
    ModelProgress {
        bytes: u64,
        total: Option<u64>,
        speed_bps: f64,
    },
    ServiceStarting {
        downloading: bool,
    },
    ServiceRunning {
        owned: bool,
    },
    ServiceStopping,
    ServiceStopped,
    /// Components downloaded and installed; the server is still stopped.
    SetupFinished,
    ServiceFailed(String),
    Speed(SpeedSample),
    BenchmarkDone(Result<BenchmarkOk, String>),
}

/// Parse one request log line written by `fermion serve`:
/// `[fermion] POST /v1/chat/completions 200 · 510 in · 3 out · 35.5 tok/s · 1.36s`
pub fn parse_request_log(line: &str) -> Option<SpeedSample> {
    let (_, rest) = line.split_once("POST ")?;
    let (path, rest) = rest.trim_start().split_once(' ')?;
    let rest = rest.trim_start();
    let (status, rest) = match rest.split_once(' ') {
        Some((status, rest)) => (status, rest),
        None => (rest, ""),
    };
    let status: u16 = status.trim().parse().ok()?;
    let rest = rest.trim_start().strip_prefix('·').unwrap_or(rest).trim_start();

    let mut tps = None;
    let mut out_tokens = 0u64;
    let mut in_tokens = 0u64;
    let mut cached_tokens = 0u64;
    let mut duration_s = 0.0f64;

    for raw in rest.split(" · ") {
        let seg = raw.trim();
        if let Some(value) = seg.strip_suffix(" tok/s") {
            tps = value.trim().parse::<f64>().ok();
        } else if let Some(value) = seg.strip_suffix(" out") {
            out_tokens = value.trim().replace(',', "").parse().unwrap_or(0);
        } else if seg.ends_with(" in") || seg.contains(" in (") {
            let mut parts = seg.split(" in");
            in_tokens = parts
                .next()
                .unwrap_or("")
                .trim()
                .replace(',', "")
                .parse()
                .unwrap_or(0);
            if let Some(inner) = seg.split('(').nth(1) {
                cached_tokens = inner
                    .trim_end_matches(')')
                    .trim_end_matches(" cached")
                    .trim()
                    .replace(',', "")
                    .parse()
                    .unwrap_or(0);
            }
        } else if let Some(value) = seg.strip_suffix('s')
            && let Ok(seconds) = value.trim().parse::<f64>()
        {
            duration_s = seconds;
        }
    }

    Some(SpeedSample {
        tps: tps?,
        out_tokens,
        in_tokens,
        cached_tokens,
        duration_s,
        path: path.to_string(),
        status,
    })
}

/// Remove ANSI escape sequences and control characters from child output.
pub fn clean_line(raw: &str) -> String {
    let raw = raw.rsplit('\r').next().unwrap_or(raw);
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{07}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
        } else if ch == '\t' {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Shorten a line for one-line detail labels.
pub fn clip_line(line: &str, max_chars: usize) -> String {
    let mut out: String = line.chars().take(max_chars).collect();
    if line.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// Replace the decimal point with a Russian decimal comma.
pub fn decimal_comma(text: impl Into<String>) -> String {
    text.into().replace('.', ",")
}

pub fn format_gb(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    decimal_comma(format!("{gb:.2}"))
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{} ГБ", format_gb(bytes))
    } else if bytes >= 1_000_000 {
        decimal_comma(format!("{:.0} МБ", bytes as f64 / 1e6))
    } else if bytes >= 1_000 {
        decimal_comma(format!("{} КБ", bytes / 1_000))
    } else {
        format!("{bytes} Б")
    }
}

pub fn format_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= 1_000_000_000.0 {
        decimal_comma(format!("{:.2} ГБ/с", bytes_per_sec / 1e9))
    } else if bytes_per_sec >= 1_000_000.0 {
        decimal_comma(format!("{:.1} МБ/с", bytes_per_sec / 1e6))
    } else if bytes_per_sec >= 1_000.0 {
        decimal_comma(format!("{:.0} КБ/с", bytes_per_sec / 1e3))
    } else {
        decimal_comma(format!("{:.0} Б/с", bytes_per_sec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_regular_request_log_line() {
        let line = "[fermion] POST /v1/chat/completions 200 · 510 in · 3 out · 35.5 tok/s · 1.36s";
        let s = parse_request_log(line).expect("speed sample");
        assert_eq!(s.status, 200);
        assert_eq!(s.path, "/v1/chat/completions");
        assert_eq!(s.in_tokens, 510);
        assert_eq!(s.out_tokens, 3);
        assert_eq!(s.cached_tokens, 0);
        assert!((s.tps - 35.5).abs() < 1e-9);
        assert!((s.duration_s - 1.36).abs() < 1e-9);
    }

    #[test]
    fn parses_cached_prompt_counts() {
        let line = "[fermion] POST /v1/chat/completions 200 · 11,324 in (10,240 cached) · 373 out · 39.5 tok/s · 12.95s";
        let s = parse_request_log(line).expect("speed sample");
        assert_eq!(s.in_tokens, 11324);
        assert_eq!(s.cached_tokens, 10240);
        assert_eq!(s.out_tokens, 373);
        assert!((s.tps - 39.5).abs() < 1e-9);
        assert!((s.duration_s - 12.95).abs() < 1e-9);
    }

    #[test]
    fn ignores_lines_without_a_speed_and_cancelled_requests() {
        assert!(parse_request_log("[fermion] OpenAI API : http://127.0.0.1:8008/v1").is_none());
        assert!(parse_request_log("[fermion] POST /v1/chat/completions 499 · the client disconnected · 28.66s").is_none());
        assert!(parse_request_log("[neutrino-2] prefill: 512 new tokens").is_none());
    }

    #[test]
    fn cleans_ansi_and_carriage_returns() {
        let raw = "\u{1b}[32mhello\u{1b}[0m\rworld";
        assert_eq!(clean_line(raw), "world");
        assert_eq!(clean_line("  plain text  "), "plain text");
    }

    #[test]
    fn formats_russian_units() {
        assert_eq!(format_gb(MAC_TOTAL), "4,98");
        assert_eq!(format_rate(48_300_000.0), "48,3 МБ/с");
    }

    const MAC_TOTAL: u64 = 4_979_460_352;
}
