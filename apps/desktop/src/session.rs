//! Session persistence + folder sync.
//!
//! The whole session (tab metadata, active tab/space) is one small JSON
//! file. Default location: `<config>/Ruzt/session.json`. Set
//! `RUZT_SYNC_DIR` to a folder (iCloud Drive, Dropbox, Syncthing, USB…)
//! and the same file becomes the sync transport: whichever machine opens
//! Ruzt next loads it, and changes overwrite it (last-write-wins v1).
//! Cookies/history/extension storage are never part of this file.

use std::path::{Path, PathBuf};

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

pub fn load() -> std::io::Result<Option<SessionData>> {
    let text = match std::fs::read(session_path()) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let data: SessionData = serde_json::from_slice(&text)?;
    if data.version != 1 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Unsupported session version",
        ));
    }
    Ok(Some(data))
}

pub fn save(data: &SessionData) -> std::io::Result<()> {
    save_to(&session_path(), data)
}

fn save_to(path: &Path, data: &SessionData) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    use std::io::{BufWriter, Write};
    // PIDs repeat after crashes and across machines sharing the sync folder.
    let nonce = getrandom::u64().map_err(std::io::Error::other)?;
    let tmp = path.with_extension(format!("json.{nonce:016x}.tmp"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&tmp)?;
    let result = (|| {
        let mut out = BufWriter::new(file);
        serde_json::to_writer(&mut out, data)?;
        out.flush()?;
        drop(out);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_snapshot_with_same_pid_does_not_block_saving() {
        let dir = std::env::temp_dir().join(format!("ruzt-session-{}", getrandom::u64().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("ruzt-session.json");
        let pending = path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&pending, b"other writer").unwrap();
        let data = SessionData {
            version: 1,
            active_space: 2,
            spaces: crate::default_spaces(),
            active_tab: None,
            tabs: Vec::new(),
        };

        save_to(&path, &data).unwrap();
        let saved: SessionData = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved.active_space, 2);
        assert_eq!(std::fs::read(pending).unwrap(), b"other writer");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
