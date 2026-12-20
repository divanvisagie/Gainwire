//! Settings in `~/.config/gainwire/config.toml`, and the rig in
//! `~/.local/share/gainwire/rig.json`. Both are written off the UI thread.

use crate::audio::Settings;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub skin: Option<String>,
    pub system_title_bar: bool,
    pub audio: Settings,
    pub visualiser: crate::tuner::Settings,
}

fn config_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("gainwire").join("config.toml"))
}

fn rig_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("gainwire").join("rig.json"))
}

impl Config {
    pub fn load() -> Self {
        config_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let (Some(path), Ok(text)) = (config_path(), toml::to_string(self)) {
            write_later(path, text);
        }
    }
}

/// The saved rig, or the default one.
pub fn load_rig() -> Graph {
    rig_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Graph>(&s).ok())
        .map(Graph::repair)
        .unwrap_or_default()
}

pub fn save_rig(graph: &Graph) {
    if let (Some(path), Ok(text)) = (rig_path(), serde_json::to_string_pretty(graph)) {
        write_later(path, text);
    }
}

/// Writes through a temporary file, so a crash mid-write never leaves half a file.
fn write_later(path: PathBuf, text: String) {
    std::thread::spawn(move || {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, text)?;
            std::fs::rename(tmp, &path)
        };
        if let Err(e) = write() {
            eprintln!("gainwire: couldn't save {}: {e}", path.display());
        }
    });
}
