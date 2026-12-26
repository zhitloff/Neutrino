//! Persistent launch options for the local Neutrino-2 server.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctx {
    Ctx32,
    Ctx65,
    Ctx131,
}

impl Ctx {
    pub const ALL: [Ctx; 3] = [Ctx::Ctx32, Ctx::Ctx65, Ctx::Ctx131];

    pub fn flag(self) -> &'static str {
        match self {
            Ctx::Ctx32 => "32k",
            Ctx::Ctx65 => "65k",
            Ctx::Ctx131 => "131k",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Ctx::Ctx32 => "32K",
            Ctx::Ctx65 => "65K",
            Ctx::Ctx131 => "131K",
        }
    }

    fn parse(value: &str) -> Option<Ctx> {
        match value.trim().to_ascii_lowercase().as_str() {
            "32k" => Some(Ctx::Ctx32),
            "65k" => Some(Ctx::Ctx65),
            "131k" => Some(Ctx::Ctx131),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effort {
    None,
    Low,
    Medium,
    High,
}

impl Effort {
    pub const ALL: [Effort; 4] = [Effort::None, Effort::Low, Effort::Medium, Effort::High];

    pub fn flag(self) -> &'static str {
        match self {
            Effort::None => "none",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Effort::None => "Выкл",
            Effort::Low => "Низко",
            Effort::Medium => "Средне",
            Effort::High => "Высоко",
        }
    }

    fn parse(value: &str) -> Option<Effort> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Effort::None),
            "low" => Some(Effort::Low),
            "medium" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub port: u16,
    pub ctx: Ctx,
    pub effort: Effort,
    pub speculative: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            port: 8008,
            ctx: Ctx::Ctx131,
            effort: Effort::Medium,
            speculative: true,
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Config {
        let mut cfg = Config::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "port" => {
                    if let Some(port) = parse_port(value) {
                        cfg.port = port;
                    }
                }
                "ctx" => {
                    if let Some(ctx) = Ctx::parse(value) {
                        cfg.ctx = ctx;
                    }
                }
                "effort" => {
                    if let Some(effort) = Effort::parse(value) {
                        cfg.effort = effort;
                    }
                }
                "speculative" => {
                    cfg.speculative = !matches!(
                        value.to_ascii_lowercase().as_str(),
                        "0" | "false" | "off" | "no"
                    );
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn to_text(&self) -> String {
        format!(
            "port={}\nctx={}\neffort={}\nspeculative={}\n",
            self.port,
            self.ctx.flag(),
            self.effort.flag(),
            if self.speculative { "true" } else { "false" }
        )
    }

    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path)
            .map(|text| Config::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.to_text());
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    pub fn studio_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

/// Ports below 1024 need root on Unix, so the launcher accepts 1024..=65535.
pub fn parse_port(value: &str) -> Option<u16> {
    let port: u16 = value.trim().parse().ok()?;
    (port >= 1024).then_some(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_field() {
        let cfg = Config {
            port: 9123,
            ctx: Ctx::Ctx65,
            effort: Effort::High,
            speculative: false,
        };
        assert_eq!(Config::parse(&cfg.to_text()), cfg);
    }

    #[test]
    fn rejects_privileged_and_malformed_ports() {
        assert_eq!(parse_port("8008"), Some(8008));
        assert_eq!(parse_port(" 65535 "), Some(65535));
        assert_eq!(parse_port("80"), None);
        assert_eq!(parse_port("abc"), None);
        assert_eq!(parse_port("70000"), None);
    }

    #[test]
    fn unknown_keys_keep_defaults() {
        let cfg = Config::parse("port=9000\nctx=bogus\n");
        assert_eq!(cfg.port, 9000);
        assert_eq!(cfg.ctx, Ctx::Ctx131);
        assert_eq!(cfg.effort, Effort::Medium);
    }
}
