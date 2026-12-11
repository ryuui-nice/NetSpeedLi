//! 配置存储：%LOCALAPPDATA%\NetSpeedLite\config.toml（路径组装在调用方）。
use std::path::Path;

use serde::{Deserialize, Serialize};

fn default_opacity() -> u8 {
    85
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub monitor_id: String,
    #[serde(default)]
    pub dpi: u32,
    #[serde(default = "default_opacity")]
    pub opacity_percent: u8,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub autostart: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            monitor_id: String::new(),
            dpi: 0,
            opacity_percent: default_opacity(),
            locked: false,
            autostart: false,
        }
    }
}

pub fn clamp_opacity(v: u8) -> u8 {
    v.clamp(50, 100)
}

pub fn load(path: &Path) -> AppConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return AppConfig::default();
    };
    match toml::from_str::<AppConfig>(&text) {
        Ok(mut cfg) => {
            cfg.opacity_percent = clamp_opacity(cfg.opacity_percent);
            cfg
        }
        Err(_) => {
            // 损坏文件保留备份后回退默认，不删除证据。
            let bak = path.with_extension("bak");
            let _ = std::fs::copy(path, bak);
            AppConfig::default()
        }
    }
}

#[allow(dead_code)] // Task 7 菜单/退出保存时接入
pub fn save_atomic(path: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_path(label: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "netspeedlite-test-{}-{}-{label}.toml",
            std::process::id(),
            n
        ))
    }

    #[test]
    fn defaults_are_sane() {
        let c = AppConfig::default();
        assert_eq!(c.opacity_percent, 85);
        assert!(!c.locked);
        assert!(!c.autostart);
        assert_eq!((c.x, c.y, c.width, c.height, c.dpi), (0, 0, 0, 0, 0));
        assert!(c.monitor_id.is_empty());
        // 缺文件也应回退默认而不是报错
        let missing = temp_path("missing");
        assert_eq!(load(&missing), AppConfig::default());
    }

    #[test]
    fn save_load_roundtrip() {
        let path = temp_path("roundtrip");
        let cfg = AppConfig {
            x: 111,
            y: 222,
            width: 260,
            height: 120,
            monitor_id: "MON1".to_string(),
            dpi: 144,
            opacity_percent: 70,
            locked: true,
            autostart: true,
        };
        save_atomic(&path, &cfg).unwrap();
        assert_eq!(load(&path), cfg);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let path = temp_path("partial");
        fs::write(&path, "x = 42\nlocked = true\n").unwrap();
        let c = load(&path);
        assert_eq!(c.x, 42);
        assert!(c.locked);
        assert_eq!(c.opacity_percent, 85);
        assert_eq!(c.y, 0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn corrupt_backs_up_and_defaults() {
        let path = temp_path("corrupt");
        fs::write(&path, "this is [not toml").unwrap();
        assert_eq!(load(&path), AppConfig::default());
        let bak = path.with_extension("bak");
        assert!(bak.exists(), "损坏文件应留 .bak 备份");
        assert_eq!(fs::read_to_string(&bak).unwrap(), "this is [not toml");
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&bak);
    }

    #[test]
    fn clamp_opacity_bounds() {
        assert_eq!(clamp_opacity(0), 50);
        assert_eq!(clamp_opacity(49), 50);
        assert_eq!(clamp_opacity(85), 85);
        assert_eq!(clamp_opacity(100), 100);
        assert_eq!(clamp_opacity(101), 100);
        assert_eq!(clamp_opacity(255), 100);
    }
}
