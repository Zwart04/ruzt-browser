//! Lazy librqbit session. Each magnet resolves independently of other transfers.
use std::path::PathBuf;
use std::sync::Arc;

use librqbit::{AddTorrent, Magnet, Session, SessionOptions};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::{EventLoopProxy, UserEvent};

pub struct TorrentCmd {
    pub id: u64,
    pub source: Source,
}

pub enum Source {
    Magnet(String),
    Private(Vec<u8>),
}

pub fn private_file(encoded: &str) -> Result<Source, &'static str> {
    use base64::Engine;
    const MAX: usize = 4 * 1024 * 1024;
    let invalid = "Choose a valid private BitTorrent v1 file (up to 4 MiB).";
    if encoded.len() > MAX.div_ceil(3) * 4 {
        return Err(invalid);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| invalid)?;
    if bytes.len() > MAX {
        return Err(invalid);
    }
    let meta = librqbit::torrent_from_bytes(&bytes).map_err(|_| invalid)?;
    if !meta.info.data.private {
        return Err("Not marked private. Use a public magnet for public torrents.");
    }
    let tracker = meta
        .iter_announce()
        .next()
        .ok_or("Private torrent has no tracker.")?;
    let url = std::str::from_utf8(tracker.as_ref())
        .ok()
        .and_then(|s| url::Url::parse(s).ok())
        .ok_or(invalid)?;
    if !url.has_host() || !matches!(url.scheme(), "http" | "https" | "udp") {
        return Err("Unsupported tracker URL.");
    }
    meta.info.data.validate().map_err(|_| invalid)?;
    Ok(Source::Private(bytes))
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
    Ok(parsed.name.unwrap_or_else(|| id.as_string()))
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
                let mut public = None;
                let mut private = None;
                while let Some(cmd) = rx.recv().await {
                    let restricted = matches!(cmd.source, Source::Private(_));
                    let session = if restricted {
                        &mut private
                    } else {
                        &mut public
                    };
                    if session.is_none() {
                        let mut options = SessionOptions::default();
                        if restricted {
                            options.dht = None;
                            options.disable_local_service_discovery = true;
                        }
                        match Session::new_with_opts(download_dir.clone(), options).await {
                            Ok(ready) => *session = Some(ready),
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
    let TorrentCmd { id, source } = cmd;
    let restricted = matches!(source, Source::Private(_));
    let input = match source {
        Source::Magnet(link) => AddTorrent::from_url(link),
        Source::Private(bytes) => AddTorrent::from_bytes(bytes),
    };
    let handle = match session.add_torrent(input, None).await {
        Ok(librqbit::AddTorrentResponse::Added(_, handle)) => handle,
        other => {
            let msg = match other {
                Ok(librqbit::AddTorrentResponse::AlreadyManaged(..)) => {
                    "Already in Downloads".to_string()
                }
                Ok(_) => "Metadata unavailable".to_string(),
                Err(_) if restricted => {
                    "Could not start private torrent. Check the file and tracker.".into()
                }
                Err(err) => err.to_string(),
            };
            let _ = proxy.send_event(UserEvent::TorrentError { id, msg });
            return;
        }
    };
    let label = handle
        .name()
        .unwrap_or_else(|| handle.info_hash().as_string());
    let mut last = String::new();
    loop {
        let stats = handle.stats();
        if let Some(msg) = stats.error {
            let msg = if restricted {
                "Private transfer failed.".into()
            } else {
                msg
            };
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
    fn private_import_requires_private_metadata_and_tracker() {
        use base64::Engine;
        let encode = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let file = "d8:announce19:http://localhost/tr4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:012345678901234567897:privatei1eee";
        assert!(private_file(&encode(file)).is_ok());
        assert!(private_file(&encode(&file.replace("privatei1", "privatei0"))).is_err());
        assert!(private_file(&encode(
            &file.replace("8:announce19:http://localhost/tr", "")
        ))
        .is_err());
        assert!(private_file("not base64").is_err());
        assert!(private_file(&encode("malformed")).is_err());
    }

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
