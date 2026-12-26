//! Where the launcher keeps its private runtime, model weights and configuration.

use std::path::{Path, PathBuf};

/// Expected download size of the Apple silicon weights plus the v4 draft head.
pub const MAC_WEIGHTS_BYTES: u64 = 4_841_920_896;
pub const MAC_DRAFT_BYTES: u64 = 137_539_456;
pub const MAC_TOTAL_BYTES: u64 = MAC_WEIGHTS_BYTES + MAC_DRAFT_BYTES;

pub const DEFAULT_PORT: u16 = 8008;

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `NEUTRINO_DATA_DIR` overrides the location (used by tests and power users).
    pub fn detect() -> Paths {
        if let Ok(dir) = std::env::var("NEUTRINO_DATA_DIR") {
            let dir = dir.trim();
            if !dir.is_empty() {
                return Paths {
                    root: PathBuf::from(dir),
                };
            }
        }
        let root = platform_data_dir().join("Neutrino");
        Paths { root }
    }

    #[cfg(test)]
    pub fn at(root: impl Into<PathBuf>) -> Paths {
        Paths { root: root.into() }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    pub fn uv_bin(&self) -> PathBuf {
        self.bin_dir().join(if cfg!(windows) { "uv.exe" } else { "uv" })
    }

    pub fn venv_dir(&self) -> PathBuf {
        self.root.join("venv")
    }

    pub fn python_bin(&self) -> PathBuf {
        if cfg!(windows) {
            self.venv_dir().join("Scripts").join("python.exe")
        } else {
            self.venv_dir().join("bin").join("python")
        }
    }

    pub fn fermion_bin(&self) -> PathBuf {
        if cfg!(windows) {
            self.venv_dir().join("Scripts").join("fermion.exe")
        } else {
            self.venv_dir().join("bin").join("fermion")
        }
    }

    /// `FERMION_HOME`: weights in `models/`, server state in `studio/`.
    pub fn fermion_home(&self) -> PathBuf {
        self.root.join("fermion")
    }

    pub fn models_dir(&self) -> PathBuf {
        self.fermion_home().join("models")
    }

    pub fn studio_dir(&self) -> PathBuf {
        self.fermion_home().join("studio")
    }

    pub fn hf_home(&self) -> PathBuf {
        self.root.join("cache").join("huggingface")
    }

    pub fn uv_cache_dir(&self) -> PathBuf {
        self.root.join("cache").join("uv")
    }

    pub fn uv_python_dir(&self) -> PathBuf {
        self.root.join("python")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.root.join("cache").join("downloads")
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.txt")
    }

    /// PID file written by `fermion serve` for the given port.
    pub fn pid_file(&self, port: u16) -> PathBuf {
        if port == 8000 {
            self.studio_dir().join("server.pid")
        } else {
            self.studio_dir().join(format!("server_{port}.pid"))
        }
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> PathBuf {
    home_dir()
        .join("Library")
        .join("Application Support")
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let xdg = PathBuf::from(xdg);
        if xdg.is_absolute() {
            return xdg;
        }
    }
    home_dir().join(".local").join("share")
}

pub fn is_apple_silicon() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

pub fn main_weight_names() -> &'static [&'static str] {
    if is_apple_silicon() {
        &["neutrino-2-mac.weights"]
    } else {
        &["neutrino-2-server.weights"]
    }
}

pub fn draft_weight_names() -> &'static [&'static str] {
    if is_apple_silicon() {
        &[
            "neutrino-2-draft-mac-v4.weights",
            "neutrino-2-draft-mac.weights",
        ]
    } else {
        &["neutrino-2-draft-server.weights"]
    }
}

fn magic_for(name: &str) -> &'static [u8] {
    if name.contains("-draft-") {
        if name.contains("-mac-") {
            b"FEAG3M0"
        } else {
            b"FERMSPC1"
        }
    } else if name.contains("-mac") {
        b"FV51MAC1"
    } else {
        b"FERMV510"
    }
}

fn has_magic(path: &Path, magic: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 8];
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    n >= magic.len() && &header[..magic.len()] == magic
}

fn any_present(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|name| {
        let path = dir.join(name);
        path.is_file() && has_magic(&path, magic_for(name))
    })
}

/// Main weights are on disk and have a valid container header.
pub fn weights_present(paths: &Paths) -> bool {
    any_present(&paths.models_dir(), main_weight_names())
}

/// Optional speculative-decoding head is on disk and valid.
pub fn draft_present(paths: &Paths) -> bool {
    any_present(&paths.models_dir(), draft_weight_names())
}

/// Expected total bytes of the model download, when known.
pub fn model_total_bytes() -> Option<u64> {
    is_apple_silicon().then_some(MAC_TOTAL_BYTES)
}

/// Sum of regular files under `path` (follows symlinks, bounded depth).
pub fn dir_size(path: &Path) -> u64 {
    fn walk(path: &Path, depth: u8) -> u64 {
        if depth > 8 {
            return 0;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return 0;
        };
        let mut total = 0;
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            if meta.is_dir() {
                total += walk(&p, depth + 1);
            } else if meta.is_file() {
                total += meta.len();
            }
        }
        total
    }
    walk(path, 0)
}

/// Remove aborted Hugging Face downloads (`*.incomplete`) left by an interrupted first run.
/// `hf_hub_download` starts over when `fermion serve` restarts, so stale partials would only
/// inflate the download-size readout and waste disk space.
pub fn clean_incomplete(models_dir: &Path) -> usize {
    fn walk(dir: &Path, depth: u8, removed: &mut usize) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, depth + 1, removed);
            } else if meta.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".incomplete"))
                && std::fs::remove_file(&path).is_ok()
            {
                *removed += 1;
            }
        }
    }
    let mut removed = 0;
    walk(models_dir, 0, &mut removed);
    removed
}

/// Look up an executable on `PATH`.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let candidate = dir.join(format!("{name}.exe"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_size_sums_nested_files() {
        let dir = std::env::temp_dir().join(format!("neutrino-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models").join(".cache")).unwrap();
        std::fs::write(dir.join("models").join("a.bin"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("models").join(".cache").join("b.tmp"), [0u8; 7]).unwrap();
        assert_eq!(dir_size(&dir.join("models")), 17);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removes_only_aborted_incomplete_downloads() {
        let dir = std::env::temp_dir().join(format!("neutrino-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = dir.join(".cache").join("huggingface").join("download");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("weights.incomplete"), [0u8; 5]).unwrap();
        std::fs::write(cache.join("weights.lock"), []).unwrap();
        std::fs::write(dir.join("neutrino-2-mac.weights"), [0u8; 3]).unwrap();
        assert_eq!(clean_incomplete(&dir), 1);
        assert!(!cache.join("weights.incomplete").exists());
        assert!(cache.join("weights.lock").exists());
        assert!(dir.join("neutrino-2-mac.weights").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pid_file_matches_fermion_naming() {
        let p = Paths::at("/tmp/neutrino-test");
        assert_eq!(p.pid_file(8000), PathBuf::from("/tmp/neutrino-test/fermion/studio/server.pid"));
        assert_eq!(p.pid_file(8008), PathBuf::from("/tmp/neutrino-test/fermion/studio/server_8008.pid"));
    }
}
