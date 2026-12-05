//! Offscreen renders of the agent window's page frame (`perf_stats` `frames`/`picture`).
//! The compositor suspends covered or minimized windows, so a visible-window benchmark
//! only works on an idle desktop; rendering the frame's node to a texture measures the
//! same GSK work (clips, masks, uploads) without showing anything.

use super::*;

/// Renders the page frame `frames` times (at least once). Returns the timing JSON and,
/// with `picture`, the last frame as PNG bytes.
pub(in crate::ui::window) fn render_frames(
    inner: &Shared,
    frames: u32,
    picture: bool,
) -> Result<(serde_json::Value, Option<Vec<u8>>), String> {
    let frame: gtk::Widget = inner.frame.clone().upcast();
    let paintable = gtk::WidgetPaintable::new(Some(&frame));
    let (w, h) = (f64::from(frame.width()), f64::from(frame.height()));
    let renderer = inner.window.renderer().ok_or("a janela ainda não tem renderizador")?;
    let mut times = crate::perf::Histogram::default();
    let mut last = None;
    for _ in 0..frames.max(1) {
        // Drops the frame's cached node so its snapshot (and the clip) is rebuilt, as on a
        // new video frame.
        frame.queue_draw();
        let started = std::time::Instant::now();
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, w, h);
        let node = snapshot.to_node().ok_or_else(|| {
            format!(
                "o quadro da página está vazio ({w}×{h}, mapeado: {})",
                frame.is_mapped()
            )
        })?;
        let texture = renderer.render_texture(&node, None);
        times.record(started.elapsed().as_micros() as u64);
        last = Some(texture);
    }
    let s = times.summary();
    let json = serde_json::json!({
        "frames": s.count,
        "frame_p50_us": s.p50,
        "frame_p95_us": s.p95,
        "frame_max_us": s.max,
        "width": frame.width(),
        "height": frame.height(),
    });
    let png = picture.then(|| last.map(|t| t.save_to_png_bytes().to_vec())).flatten();
    Ok((json, png))
}
