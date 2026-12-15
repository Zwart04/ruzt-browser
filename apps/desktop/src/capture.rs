use std::io::Write;
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
use wry::WebViewExtUnix;

/// Capture the document, not the toolbar or other windows. Reject large
/// surfaces before requesting a native allocation, including scaled displays.
pub(super) fn start(view: &wry::WebView, proxy: super::EventLoopProxy<super::UserEvent>) {
    let page = view.webview();
    gtk::glib::MainContext::default().spawn_local(async move {
        let result = capture(&page).await;
        let _ = proxy.send_event(super::UserEvent::CaptureDone(result));
    });
}

async fn capture(page: &webkit2gtk::WebView) -> Result<String, String> {
    let uri = page.uri().ok_or("Page not loaded")?;
    let dimensions = page.run_javascript_in_world_future(
        "(() => {const e=document.scrollingElement || document.documentElement; return JSON.stringify([e.scrollWidth,e.scrollHeight,devicePixelRatio])})()",
        "ruzt-snapshot",
    ).await.map_err(|e| e.to_string())?.js_value().ok_or("Cannot measure this page")?;
    let (w, h, scale): (u32, u32, f64) =
        serde_json::from_str(&dimensions.to_string()).map_err(|_| "Cannot measure this page")?;
    if !fits(w, h, scale) {
        return Err("Page too large for a safe capture. Reduce zoom and retry.".into());
    }
    if page.uri().as_ref() != Some(&uri) {
        return Err("Page changed during capture".into());
    }
    let surface = page
        .snapshot_future(SnapshotRegion::FullDocument, SnapshotOptions::NONE)
        .await
        .map_err(|e| e.to_string())?;
    if page.uri().as_ref() != Some(&uri) {
        return Err("Page changed during capture".into());
    }
    let dir = super::downloads_dir();
    let path = dir.join(format!(
        "Ruzt-{}.png",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis()
    ));
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let mut output = std::io::BufWriter::new(file);
    if let Err(err) = surface
        .write_to_png(&mut output)
        .map_err(|e| e.to_string())
        .and_then(|_| output.flush().map_err(|e| e.to_string()))
    {
        drop(output);
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(path.display().to_string())
}

fn fits(width: u32, height: u32, scale: f64) -> bool {
    let w = width as f64 * scale.max(1.0);
    let h = height as f64 * scale.max(1.0);
    width > 0 && height > 0 && w <= 32767. && h <= 32767. && w * h <= 16_000_000.
}

#[test]
fn scaled_snapshot_budget() {
    assert!(fits(1000, 16000, 1.));
    assert!(!fits(1000, 16000, 2.));
    assert!(!fits(10, 32768, 1.));
    assert!(!fits(0, 400, 1.));
}
