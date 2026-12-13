//! Cluster defaults. Override in `~/.config/ksub/config.toml`.
use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub image: String,
    pub uid: i64,
    pub gid: i64,
    pub namespace: String,
    pub shared_dir: String,
    pub scratch_dir: String,
    pub log_dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            image: "ubuntu:26.04".into(),
            uid: 1000,
            gid: 1000,
            namespace: "default".into(),
            shared_dir: "/shared".into(),
            scratch_dir: "/scratch".into(),
            log_dir: "/shared/logs".into(),
        }
    }
}

impl Config {
    pub fn load() -> Result<Config> {
        let Ok(home) = std::env::var("HOME") else {
            return Ok(Config::default());
        };
        let path = format!("{home}/.config/ksub/config.toml");
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).with_context(|| format!("bad config {path}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {path}")),
        }
    }

    /// hostPaths mounted at the same path inside every pod.
    pub fn mounts(&self) -> [&str; 2] {
        [&self.shared_dir, &self.scratch_dir]
    }

    pub fn history_file(&self) -> String {
        format!("{}/ksub-history.jsonl", self.log_dir.trim_end_matches('/'))
    }
}
