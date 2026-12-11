//! Torrent support via librqbit, on its own thread with its own Tokio
//! runtime so magnet metadata fetching never blocks the UI thread.
//!
//! The UI talks to this module with plain strings/ids through the winit
//! `EventLoopProxy` (see `UserEvent::TorrentProgress` in main.rs):
//! - App assigns each torrent a UI id and sends `TorrentCmd::AddMagnet`.
//! - This thread echoes progress back as fully formatted label/status
//!   strings, so the UI stays a dumb renderer.
//!
//! Honest scope: magnet links and .torrent URLs via librqbit. No fake
//! progress — percentages come from `TorrentStats` of the real engine.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use librqbit::{AddTorrent, Session};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

pub enum TorrentCmd {
    AddMagnet { id: u64, magnet: String },
}

fn magnet_label(magnet: &str) -> String {
    // Short, recognizable label until metadata provides a real name.
    let hex: String = magnet
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(8)
        .collect();
    if hex.is_empty() {
        "Torrent".to_string()
    } else {
        format!("Torrent · {hex}…")
    }
}

/// Start the torrent thread. Returns a sender for AddMagnet commands.
/// The thread owns the librqbit Session for its whole lifetime.
pub fn start(download_dir: PathBuf, proxy: EventLoopProxy<UserEvent>) -> Sender<TorrentCmd> {
    let (tx, rx) = channel::<TorrentCmd>();
    std::thread::Builder::new()
        .name("ruzt-torrent".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = proxy.send_event(UserEvent::TorrentError {
                        id: 0,
                        msg: format!("torrent runtime: {e}"),
                    });
                    return;
                }
            };
            runtime.block_on(run_loop(download_dir, rx, proxy));
        })
        .expect("spawn torrent thread");
    tx
}

async fn run_loop(
    download_dir: PathBuf,
    rx: Receiver<TorrentCmd>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let session = match Session::new(download_dir).await {
        Ok(s) => s,
        Err(e) => {
            let _ = proxy.send_event(UserEvent::TorrentError {
                id: 0,
                msg: format!("torrent session: {e}"),
            });
            return;
        }
    };
    // (ui id, handle, label)
    let mut handles: Vec<(u64, std::sync::Arc<librqbit::ManagedTorrent>, String)> = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(TorrentCmd::AddMagnet { id, magnet }) => {
                let label = magnet_label(&magnet);
                let _ = proxy.send_event(UserEvent::TorrentProgress {
                    id,
                    label: label.clone(),
                    status: "fetching metadata…".to_string(),
                });
                match session
                    .add_torrent(AddTorrent::from_url(magnet), None)
                    .await
                {
                    Ok(resp) => match resp.into_handle() {
                        Some(handle) => handles.push((id, handle, label)),
                        None => {
                            let _ = proxy.send_event(UserEvent::TorrentError {
                                id,
                                msg: "metadata not ready yet (ListOnly)".to_string(),
                            });
                        }
                    },
                    Err(e) => {
                        let _ = proxy.send_event(UserEvent::TorrentError {
                            id,
                            msg: format!("add_torrent: {e}"),
                        });
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        for (id, handle, label) in &handles {
            let st = handle.stats();
            let status = if st.finished {
                "completed".to_string()
            } else if let Some(err) = &st.error {
                format!("error: {err}")
            } else {
                format!(
                    "{:?} · {} · {} / {}",
                    st.state,
                    st.progress_percent_human_readable(),
                    st.progress_bytes_human_readable(),
                    st.total_bytes
                )
            };
            let _ = proxy.send_event(UserEvent::TorrentProgress {
                id: *id,
                label: label.clone(),
                status,
            });
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live-network test (ignored by default): adds the librqbit docs
    /// example magnet and asserts the engine reaches a non-error state
    /// with metadata (total_bytes > 0). This exercises the same public
    /// librqbit API (Session::new + add_torrent from_url) that the
    /// service thread uses in production.
    /// Run manually: cargo test -p ruzt-desktop live_torrent -- --ignored --nocapture
    #[test]
    #[ignore = "requires network/DHT; run manually"]
    fn live_torrent_metadata_fetch() {
        let dir = std::env::temp_dir().join("ruzt-torrent-live-test");
        let _ = std::fs::remove_dir_all(&dir);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle = runtime.block_on(async {
            let session = Session::new(dir.clone()).await.unwrap();
            let resp = session
                .add_torrent(
                    AddTorrent::from_url(
                        "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862",
                    ),
                    None,
                )
                .await
                .unwrap();
            resp.into_handle().expect("handle after metadata")
        });
        let stats = handle.stats();
        eprintln!(
            "live torrent stats: state={:?} total={} progress={}",
            stats.state,
            stats.total_bytes,
            stats.progress_bytes_human_readable()
        );
        assert!(stats.error.is_none(), "torrent error: {:?}", stats.error);
        assert!(
            stats.total_bytes > 0,
            "metadata not fetched (total_bytes=0)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
