//! Session persistence + folder sync.
//!
//! The whole session (tab metadata, active tab/space) is one small JSON
//! file. Default location: `<config>/Ruzt/session.json`. Set
//! `RUZT_SYNC_DIR` to a folder (iCloud Drive, Dropbox, Syncthing, USB…)
//! and the same file becomes the sync transport: whichever machine opens
//! Ruzt next loads it, and changes overwrite it (last-write-wins v1).
//! Cookies/history/extension storage are never part of this file.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionTab {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub space_id: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionData {
    pub version: u32,
    pub active_space: u64,
    #[serde(default = "crate::default_spaces")]
    pub spaces: Vec<crate::SpaceDef>,
    pub active_tab: Option<u64>,
    pub tabs: Vec<SessionTab>,
}

pub fn session_path() -> PathBuf {
    if let Ok(dir) = std::env::var("RUZT_SYNC_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir).join("ruzt-session.json");
        }
    }
    crate::config_dir_path().join("session.json")
}

pub fn load() -> Option<SessionData> {
    let text = std::fs::read_to_string(session_path()).ok()?;
    let data: SessionData = serde_json::from_str(&text).ok()?;
    if data.version != 1 || data.tabs.is_empty() {
        return None;
    }
    Some(data)
}

pub fn save(data: &SessionData) -> std::io::Result<()> {
    let path = session_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    use std::io::{BufWriter, Write};
    let tmp = path.with_extension("json.tmp");
    let mut out = BufWriter::new(std::fs::File::create(&tmp)?);
    serde_json::to_writer(&mut out, data)?;
    out.flush()?;
    drop(out);
    std::fs::rename(&tmp, &path)
}
