//! Recording the agent's page to WebM (`record_start` / `record_stop`).
//!
//! One timer exists only while recording: every 66 ms it asks the recorded tab for a
//! snapshot (skipping the tick while the previous one has not come back) and hands the
//! RGBA pixels to the encoder, timestamped by the wall clock. Parar, closing the tab or
//! the agent window and quitting the app all finish the file (EOS), so it stays valid.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::record::encoder::Encoder;
use crate::record::{FPS, MAX_SECONDS, Recorder, fit, unique_path};

/// Capture period: ~15 frames per second.
const TICK: Duration = Duration::from_millis(66);
/// `finish_if_recording` cause that answers the agent itself (no notification).
pub(in crate::ui::window) const BY_RECORD_STOP: &str = "record_stop";
const RECORDING_NOTIFICATION_ID: &str = "agent-recording";
/// Answer when the recording ended before its first frame (the encoder deleted the file).
const NO_FRAMES: &str = "A gravação terminou sem nenhum quadro; espere um instante depois de record_start";

/// The agent window's recording (one at a time).
#[derive(Default)]
pub(in crate::ui::window) struct Recording {
    recorder: Recorder,
    session: Option<Session>,
    /// Why the last recording failed, answered by the next `record_stop`.
    error: Option<String>,
    /// The last recording ended without any frame: there is no file.
    no_frames: bool,
    /// Bumped on every start: a timer or snapshot of an older recording stops itself.
    generation: u64,
}

struct Session {
    encoder: Encoder,
    view: gtk::glib::WeakRef<webkit6::WebView>,
    tab: TabId,
    badge: bool,
    started: Instant,
    /// When the recording stops by itself (`MAX_SECONDS`, shorter in tests).
    limit: Duration,
    /// A capture (cursor step, then snapshot) was started and has not come back yet.
    pending: bool,
    generation: u64,
    /// The capture timer: removed when the recording ends, so none outlives it.
    timer: Option<gtk::glib::SourceId>,
}

/// What one capture tick does.
#[derive(Debug, PartialEq, Eq)]
enum Tick {
    Capture,
    Skip,
    Stop,
}

/// The recording's time limit in seconds.
fn max_seconds() -> u64 {
    limit_from(std::env::var("CESAR_RECORD_MAX_SECONDS").ok().as_deref())
}

/// Tests may only shorten the limit: missing, unreadable or 0 is `MAX_SECONDS`, and
/// nothing goes past it (users always get the full five minutes).
fn limit_from(var: Option<&str>) -> u64 {
    match var.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(s) if s > 0 => s.min(MAX_SECONDS),
        _ => MAX_SECONDS,
    }
}

/// Why the recording stopped at `limit`, in minutes when it is a whole number of them.
fn limit_reason(limit: Duration) -> String {
    let secs = limit.as_secs();
    match secs / 60 {
        1 if secs == 60 => "A gravação chegou ao limite de 1 minuto".to_string(),
        m if secs >= 60 && secs.is_multiple_of(60) => format!("A gravação chegou ao limite de {m} minutos"),
        _ => format!("A gravação chegou ao limite de {secs} s"),
    }
}

/// What `record_stop` answers. A stored error wins over the missing frames; without
/// frames the file was deleted, so no path is given.
fn stop_answer(path: &std::path::Path, error: Option<&str>, no_frames: bool) -> Result<String, String> {
    match (error, no_frames) {
        (Some(e), true) => Err(format!("A gravação falhou antes do primeiro quadro: {e}")),
        (Some(e), false) => Err(format!("A gravação em {} falhou: {e}", path.display())),
        (None, true) => Err(NO_FRAMES.to_string()),
        (None, false) => Ok(path.display().to_string()),
    }
}

/// Title of the notification for a recording that ended by itself (same precedence).
fn notification_title(path: &std::path::Path, error: Option<&str>, no_frames: bool) -> String {
    match (error, no_frames) {
        (Some(e), true) => format!("Gravação com erro ({e}); nenhum arquivo foi salvo"),
        (Some(e), false) => format!("Gravação com erro ({e}): {}", path.display()),
        (None, true) => "Gravação terminou sem nenhum quadro; nenhum arquivo foi salvo".to_string(),
        (None, false) => format!("Gravação salva em {}", path.display()),
    }
}

/// The time limit wins over everything; a snapshot still in flight skips the tick.
fn tick_action(elapsed: Duration, limit: Duration, snapshot_pending: bool) -> Tick {
    if elapsed >= limit {
        Tick::Stop
    } else if snapshot_pending {
        Tick::Skip
    } else {
        Tick::Capture
    }
}

/// `bytes` as rows of exactly `width * 4` bytes (copied only when rows are padded).
fn tight_rgba(bytes: &[u8], width: u32, height: u32, stride: usize) -> Option<Cow<'_, [u8]>> {
    let row = usize::try_from(width).ok()?.checked_mul(4)?;
    let rows = usize::try_from(height).ok()?;
    if stride < row || bytes.len() < stride.checked_mul(rows.checked_sub(1)?)?.checked_add(row)? {
        return None;
    }
    if stride == row {
        return Some(Cow::Borrowed(&bytes[..row * rows]));
    }
    Some(Cow::Owned(
        bytes
            .chunks(stride)
            .take(rows)
            .flat_map(|r| &r[..row])
            .copied()
            .collect(),
    ))
}

/// Video size from the page widget's size in CSS pixels (0 before it is laid out).
fn page_size(width: i32, height: i32) -> (u32, u32) {
    fit(u32::try_from(width).unwrap_or(0), u32::try_from(height).unwrap_or(0))
}

/// `__cesar.cursorStyle(<badge>)`; `None` restores the normal look.
fn cursor_style_expr(badge: Option<bool>) -> String {
    format!(
        "__cesar.cursorStyle({})",
        badge.map_or("null".to_string(), |b| b.to_string())
    )
}

/// The recording's cursor style, only for the recorded page (other tabs keep theirs).
fn style_for_view(badge: bool, is_recorded_view: bool) -> Option<String> {
    is_recorded_view.then(|| cursor_style_expr(Some(badge)))
}

/// `__cesar.cursorStyle(<badge>)` while `view` is being recorded: the page's JS world is
/// new after every load, so the style is re-applied before each cursor move.
pub(in crate::ui::window) fn cursor_style_js(inner: &Shared, view: &webkit6::WebView) -> Option<String> {
    let rec = inner.recording.borrow();
    let s = rec.session.as_ref()?;
    style_for_view(s.badge, s.view.upgrade().as_ref() == Some(view))
}

pub(in crate::ui::window) fn is_recording(inner: &Shared) -> bool {
    inner.recording.borrow().recorder.is_recording()
}

/// `record_start`: answers "Gravando em <caminho>", or an error leaving no recording.
pub(in crate::ui::window) fn start(inner: &Shared, tab: Option<u64>, badge: bool, done: Done) {
    done.send(match begin(inner, tab, badge) {
        Ok(path) => text_reply(format!("Gravando em {}", path.display())),
        Err(e) => Reply::Err(e),
    });
}

fn begin(inner: &Shared, tab: Option<u64>, badge: bool) -> Result<PathBuf, String> {
    if is_recording(inner) {
        return Err("O Cesar já está gravando; use record_stop antes".into());
    }
    let id = agent_tab(inner, tab)?;
    let view = agent_view(inner, id).ok_or("A aba não pôde ser carregada")?;
    // A page just woken up may not be laid out yet: it will get the backstage's size.
    let (width, height) = if view.width() > 0 {
        page_size(view.width(), view.height())
    } else {
        page_size(inner.backstage.width(), inner.backstage.height())
    };
    let path = new_file_path()?;
    let encoder = Encoder::start(&path, width, height, FPS)?;
    let generation = {
        let mut rec = inner.recording.borrow_mut();
        rec.recorder.start(path.clone(), id.0)?;
        rec.error = None;
        rec.no_frames = false;
        rec.generation += 1;
        rec.session = Some(Session {
            encoder,
            view: view.downgrade(),
            tab: id,
            badge,
            started: Instant::now(),
            limit: Duration::from_secs(max_seconds()),
            pending: false,
            generation: rec.generation,
            timer: None,
        });
        rec.generation
    };
    page_call(&view, &cursor_style_expr(Some(badge)), |_| {});
    if let Some(bar) = &inner.agent_bar {
        let weak = Rc::downgrade(inner);
        bar.connect_stop(move || {
            if let Some(inner) = weak.upgrade() {
                finish_if_recording(&inner, "O agente foi parado no Cesar");
            }
        });
    }
    finish_on_quit(inner);
    let weak = Rc::downgrade(inner);
    let timer = gtk::glib::timeout_add_local(TICK, move || tick(&weak, generation));
    if let Some(s) = inner.recording.borrow_mut().session.as_mut() {
        s.timer = Some(timer);
    }
    Ok(path)
}

/// `<Vídeos>/Cesar/cesar-AAAA-MM-DD-HHMMSS.webm`, creating the folder.
fn new_file_path() -> Result<PathBuf, String> {
    let videos = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Videos)
        .unwrap_or_else(|| gtk::glib::home_dir().join("Videos"));
    let dir = videos.join("Cesar");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Não foi possível criar a pasta {}: {e}", dir.display()))?;
    let stamp = gtk::glib::DateTime::now_local()
        .and_then(|d| d.format("%Y-%m-%d-%H%M%S"))
        .map_err(|e| format!("Não foi possível ler a hora local: {e}"))?;
    Ok(unique_path(&dir, &stamp))
}

/// Quitting the app finishes the recording too (registered once per process).
fn finish_on_quit(inner: &Shared) {
    thread_local!(static HOOKED: Cell<bool> = const { Cell::new(false) });
    let Some(app) = inner.window.application() else { return };
    if HOOKED.with(|h| h.replace(true)) {
        return;
    }
    app.connect_shutdown(|_| {
        if let Some(inner) = AGENT_WINDOW.with(|w| w.borrow().upgrade()) {
            finish_if_recording(&inner, "O Cesar foi fechado");
        }
    });
}

/// One timer tick: stop at the limit, skip while a snapshot is in flight, else capture.
fn tick(weak: &std::rc::Weak<Inner>, generation: u64) -> gtk::glib::ControlFlow {
    let Some(inner) = weak.upgrade() else {
        return gtk::glib::ControlFlow::Break;
    };
    let next = {
        let mut rec = inner.recording.borrow_mut();
        let Some(s) = rec.session.as_mut().filter(|s| s.generation == generation) else {
            return gtk::glib::ControlFlow::Break;
        };
        let view = match tick_action(s.started.elapsed(), s.limit, s.pending) {
            Tick::Skip => {
                crate::perf::count(|c| c.record_skipped += 1);
                return gtk::glib::ControlFlow::Continue;
            }
            Tick::Capture => s.view.upgrade().ok_or_else(|| "A aba gravada foi fechada".to_string()),
            Tick::Stop => Err(limit_reason(s.limit)),
        };
        match &view {
            Ok(_) => s.pending = true,
            // This callback ends by returning Break: finish must not remove its source.
            Err(_) => drop(s.timer.take()),
        }
        view
    };
    match next {
        Ok(view) => {
            capture(&inner, &view, generation);
            gtk::glib::ControlFlow::Continue
        }
        Err(reason) => {
            finish_if_recording(&inner, &reason);
            gtk::glib::ControlFlow::Break
        }
    }
}

/// The current recording is still the one with `generation`.
fn is_current(inner: &Shared, generation: u64) -> bool {
    let rec = inner.recording.borrow();
    rec.session.as_ref().is_some_and(|s| s.generation == generation)
}

/// Steps the cursor animation in JS (CSS transitions do not run while the agent window
/// is minimized), then snapshots the page. Only while recording; one call per tick.
fn capture(inner: &Shared, view: &webkit6::WebView, generation: u64) {
    let (weak, v) = (Rc::downgrade(inner), view.clone());
    page_call(view, "__cesar.cursorTick()", move |_| {
        if let Some(inner) = weak.upgrade()
            && is_current(&inner, generation)
        {
            snapshot(&inner, &v, generation);
        }
    });
}

/// Snapshots the page and pushes it to the encoder when it comes back. A failed snapshot
/// (a page in the middle of loading) only loses that frame; a failed push ends the recording.
fn snapshot(inner: &Shared, view: &webkit6::WebView, generation: u64) {
    let weak = Rc::downgrade(inner);
    view.snapshot(
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        None::<&gtk::gio::Cancellable>,
        move |r| {
            let Some(inner) = weak.upgrade() else { return };
            let failed = {
                let mut rec = inner.recording.borrow_mut();
                let Some(s) = rec.session.as_mut().filter(|s| s.generation == generation) else {
                    return;
                };
                s.pending = false;
                let Ok(texture) = r else {
                    crate::perf::count(|c| c.record_skipped += 1);
                    return;
                };
                push_texture(&mut s.encoder, texture, s.started.elapsed()).err()
            };
            match failed {
                None => crate::perf::count(|c| c.record_frames += 1),
                Some(e) => {
                    inner.recording.borrow_mut().error.get_or_insert(e);
                    finish_if_recording(&inner, "A gravação parou por um erro");
                }
            }
        },
    );
}

/// Downloads the texture as RGBA (device pixels; the encoder scales) and queues it. The
/// texture is released here; the downloaded bytes go to the encoder without a copy
/// unless their rows are padded.
fn push_texture(encoder: &mut Encoder, texture: gtk::gdk::Texture, at: Duration) -> Result<(), String> {
    let (width, height) = (
        u32::try_from(texture.width()).unwrap_or(0),
        u32::try_from(texture.height()).unwrap_or(0),
    );
    let (bytes, stride) = {
        let mut downloader = gtk::gdk::TextureDownloader::new(&texture);
        downloader.set_format(gtk::gdk::MemoryFormat::R8g8b8a8);
        downloader.download_bytes()
    };
    drop(texture);
    match tight_rgba(&bytes, width, height, stride).ok_or("Quadro da página em formato inesperado")? {
        Cow::Borrowed(rows) if rows.len() == bytes.len() => encoder.push_owned(width, height, at, bytes.clone()),
        rows => encoder.push_owned(width, height, at, rows.into_owned()),
    }
}

/// Ends a running recording: closes the file (EOS), restores the page's normal cursor and,
/// unless the agent asked (`BY_RECORD_STOP`), tells the user where the file is. The path
/// stays for the next `record_stop`. Does nothing when not recording.
pub(in crate::ui::window) fn finish_if_recording(inner: &Shared, reason: &str) {
    let (path, session) = {
        let mut rec = inner.recording.borrow_mut();
        let Some(path) = rec.recorder.finish() else { return };
        (path, rec.session.take())
    };
    if let Some(s) = session {
        // Taken out by `tick` when it is the caller (it returns Break itself).
        // Looked up rather than `SourceId::remove`, which panics on a source already gone.
        if let Some(source) = s
            .timer
            .and_then(|id| gtk::glib::MainContext::default().find_source_by_id(&id))
        {
            source.destroy();
        }
        let result = s.encoder.finish();
        if result == Ok(0) {
            inner.recording.borrow_mut().no_frames = true;
        }
        if let Some(view) = s.view.upgrade()
            && owns(inner, s.tab, &view)
        {
            page_call(&view, &cursor_style_expr(None), |_| {});
        }
        if let Err(e) = result {
            inner.recording.borrow_mut().error.get_or_insert(e);
        }
    }
    if reason != BY_RECORD_STOP {
        notify(inner, &path, reason);
    }
}

/// The recording ends when its tab's page goes away (closed, put to sleep, crashed).
pub(in crate::ui::window) fn view_dropped(inner: &Shared, id: TabId) {
    let recorded = inner.recording.borrow().recorder.recording_tab() == Some(id.0);
    if recorded {
        finish_if_recording(inner, "A aba gravada foi fechada");
    }
}

/// A desktop notification with the file's path: `record_stop` may stay blocked by Parar.
fn notify(inner: &Shared, path: &std::path::Path, reason: &str) {
    let Some(app) = inner.window.application() else { return };
    let (error, no_frames) = {
        let rec = inner.recording.borrow();
        (rec.error.clone(), rec.no_frames)
    };
    let n = gtk::gio::Notification::new(&notification_title(path, error.as_deref(), no_frames));
    n.set_body(Some(reason));
    n.set_default_action("app.show-agent");
    app.send_notification(Some(RECORDING_NOTIFICATION_ID), &n);
}

/// `record_stop`: finishes a running recording and answers the file's path (or the
/// error that broke it).
pub(in crate::ui::window) fn stop(inner: &Shared, done: Done) {
    finish_if_recording(inner, BY_RECORD_STOP);
    let mut rec = inner.recording.borrow_mut();
    let error = rec.error.take();
    let no_frames = std::mem::take(&mut rec.no_frames);
    let reply = match rec.recorder.stop() {
        Err(e) => Reply::Err(e),
        Ok(path) => match stop_answer(&path, error.as_deref(), no_frames) {
            Ok(text) => text_reply(text),
            Err(e) => Reply::Err(e),
        },
    };
    drop(rec);
    done.send(reply);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(MAX_SECONDS);

    #[test]
    fn the_limit_override_can_only_shorten() {
        assert_eq!(limit_from(None), 300);
        assert_eq!(limit_from(Some("abc")), 300);
        assert_eq!(limit_from(Some("0")), 300);
        assert_eq!(limit_from(Some("3")), 3);
        assert_eq!(limit_from(Some("3600")), 300);
    }

    #[test]
    fn limit_reason_names_the_actual_limit() {
        assert_eq!(limit_reason(LIMIT), "A gravação chegou ao limite de 5 minutos");
        assert_eq!(
            limit_reason(Duration::from_secs(60)),
            "A gravação chegou ao limite de 1 minuto"
        );
        assert_eq!(
            limit_reason(Duration::from_secs(8)),
            "A gravação chegou ao limite de 8 s"
        );
        assert_eq!(
            limit_reason(Duration::from_secs(90)),
            "A gravação chegou ao limite de 90 s"
        );
    }

    #[test]
    fn a_stored_error_wins_over_missing_frames() {
        let path = std::path::Path::new("/v/Cesar/cesar-x.webm");
        let e = stop_answer(path, Some("snapshot falhou"), true).unwrap_err();
        assert!(
            e.contains("snapshot falhou") && !e.contains("sem nenhum quadro") && !e.contains("cesar-x"),
            "{e}"
        );
        assert_eq!(stop_answer(path, None, true), Err(NO_FRAMES.to_string()));
        let e = stop_answer(path, Some("disco cheio"), false).unwrap_err();
        assert!(e.contains("disco cheio") && e.contains("/v/Cesar/cesar-x.webm"), "{e}");
        assert_eq!(stop_answer(path, None, false), Ok("/v/Cesar/cesar-x.webm".to_string()));
    }

    #[test]
    fn notification_title_follows_the_same_precedence() {
        let path = std::path::Path::new("/v/Cesar/cesar-x.webm");
        let t = notification_title(path, Some("snapshot falhou"), true);
        assert!(t.contains("snapshot falhou") && !t.contains("cesar-x"), "{t}");
        assert!(notification_title(path, None, true).contains("sem nenhum quadro"));
        assert!(notification_title(path, Some("disco cheio"), false).contains("/v/Cesar/cesar-x.webm"));
        assert_eq!(
            notification_title(path, None, false),
            "Gravação salva em /v/Cesar/cesar-x.webm"
        );
    }

    #[test]
    fn tick_captures_when_no_snapshot_is_pending() {
        assert_eq!(tick_action(Duration::from_secs(1), LIMIT, false), Tick::Capture);
    }

    #[test]
    fn tick_skips_while_the_previous_snapshot_is_pending() {
        assert_eq!(tick_action(Duration::from_secs(1), LIMIT, true), Tick::Skip);
    }

    #[test]
    fn tick_stops_at_the_time_limit_even_with_a_pending_snapshot() {
        assert_eq!(tick_action(LIMIT, LIMIT, false), Tick::Stop);
        assert_eq!(tick_action(LIMIT, LIMIT, true), Tick::Stop);
        assert_eq!(
            tick_action(LIMIT - Duration::from_millis(1), LIMIT, false),
            Tick::Capture
        );
    }

    #[test]
    fn tight_rgba_borrows_rows_without_padding() {
        let bytes = [1u8; 2 * 2 * 4];
        let out = tight_rgba(&bytes, 2, 2, 8).unwrap();
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(out.len(), 16);
    }

    #[test]
    fn tight_rgba_drops_row_padding() {
        // 1x2 image, stride 8: each row has 4 bytes of pixel and 4 of padding.
        let bytes = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
        let out = tight_rgba(&bytes, 1, 2, 8).unwrap();
        assert_eq!(&*out, &[1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn tight_rgba_rejects_short_buffers() {
        assert!(tight_rgba(&[0u8; 10], 2, 2, 8).is_none());
        assert!(tight_rgba(&[0u8; 32], 2, 2, 4).is_none());
    }

    #[test]
    fn cursor_style_expr_spells_badge_and_reset() {
        assert_eq!(cursor_style_expr(Some(false)), "__cesar.cursorStyle(false)");
        assert_eq!(cursor_style_expr(Some(true)), "__cesar.cursorStyle(true)");
        assert_eq!(cursor_style_expr(None), "__cesar.cursorStyle(null)");
    }

    #[test]
    fn recording_style_applies_only_to_the_recorded_view() {
        assert_eq!(style_for_view(true, true).as_deref(), Some("__cesar.cursorStyle(true)"));
        assert_eq!(style_for_view(true, false), None);
        assert_eq!(style_for_view(false, false), None);
    }

    #[test]
    fn page_size_fits_and_survives_unallocated_widgets() {
        assert_eq!(page_size(1281, 721), (1280, 720));
        assert_eq!(page_size(0, -1), (2, 2));
        assert_eq!(page_size(3840, 2160), (1920, 1080));
    }
}
