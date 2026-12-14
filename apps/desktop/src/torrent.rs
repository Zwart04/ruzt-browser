//! Lazy librqbit session. Each magnet resolves independently of other transfers.
use std::path::PathBuf;
use std::sync::Arc;

use librqbit::{AddTorrent, Magnet, Session};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::{EventLoopProxy, UserEvent};

pub struct TorrentCmd {
    pub id: u64,
    pub magnet: String,
}

pub fn magnet_label(link: &str) -> Result<String, &'static str> {
    let invalid = "Paste a magnet link with a valid BitTorrent v1 hash.";
    if link.len() > 8192 || !link.starts_with("magnet:?") {
        return Err(invalid);
    }
    // librqbit expands file ranges into a Vec before checking the file count.
    let url = url::Url::parse(link).map_err(|_| invalid)?;
    if url.query_pairs().any(|(key, _)| key == "so") {
        return Err("Selective file ranges are not supported. Use a full torrent link.");
    }
    let parsed = Magnet::parse(link).map_err(|_| invalid)?;
    let id = parsed.as_id20().ok_or(invalid)?;
    Ok(parsed.name.unwrap_or_else(|| id.to_string()))
}

pub fn start(
    download_dir: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
) -> std::io::Result<UnboundedSender<TorrentCmd>> {
    let (tx, mut rx) = unbounded_channel::<TorrentCmd>();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("ruzt-torrent".into())
        .spawn(move || {
            runtime.block_on(async move {
                let mut session = None;
                while let Some(cmd) = rx.recv().await {
                    if session.is_none() {
                        match Session::new(download_dir.clone()).await {
                            Ok(ready) => session = Some(ready),
                            Err(err) => {
                                let _ = proxy.send_event(UserEvent::TorrentError {
                                    id: cmd.id,
                                    msg: err.to_string(),
                                });
                                continue;
                            }
                        }
                    }
                    if let Some(ready) = &session {
                        tokio::spawn(transfer(ready.clone(), cmd, proxy.clone()));
                    }
                }
            });
        })?;
    Ok(tx)
}

async fn transfer(session: Arc<Session>, cmd: TorrentCmd, proxy: EventLoopProxy<UserEvent>) {
    let TorrentCmd { id, magnet } = cmd;
    let handle = match session
        .add_torrent(AddTorrent::from_url(magnet), None)
        .await
    {
        Ok(librqbit::AddTorrentResponse::Added(_, handle)) => handle,
        other => {
            let msg = match other {
                Ok(librqbit::AddTorrentResponse::AlreadyManaged(..)) => {
                    "Already in Downloads".to_string()
                }
                Ok(_) => "Metadata unavailable".to_string(),
                Err(err) => err.to_string(),
            };
            let _ = proxy.send_event(UserEvent::TorrentError { id, msg });
            return;
        }
    };
    let label = handle
        .name()
        .unwrap_or_else(|| handle.info_hash().to_string());
    let mut last = String::new();
    loop {
        let stats = handle.stats();
        if let Some(msg) = stats.error {
            let _ = proxy.send_event(UserEvent::TorrentError { id, msg });
            break;
        }
        let status = if stats.finished {
            "Completed".to_string()
        } else {
            format!(
                "{:?} · {} · {} / {} bytes",
                stats.state,
                stats.progress_percent_human_readable(),
                stats.progress_bytes_human_readable(),
                stats.total_bytes
            )
        };
        if last != status {
            last.clone_from(&status);
            if proxy
                .send_event(UserEvent::TorrentProgress {
                    id,
                    label: label.clone(),
                    status,
                })
                .is_err()
            {
                break;
            }
        }
        if stats.finished {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_magnets_before_opening_a_session() {
        let link = "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862";
        assert_eq!(
            magnet_label(&format!("{link}&dn=My%20file")).unwrap(),
            "My file"
        );
        assert!(magnet_label("magnet:?xt=urn:btih:bad").is_err());
        assert!(magnet_label(&format!("{link}&so=0-999999999")).is_err());
        assert!(magnet_label("https://example.org").is_err());
    }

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
