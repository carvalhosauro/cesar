//! WebM (VP9) encoder on GStreamer. The only place that touches GStreamer.
//!
//! RGBA frames go into an `appsrc`; the video size is fixed at `start`, so frames of another
//! size are scaled to it. GStreamer is initialised lazily on the first `start`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

const FINISH_TIMEOUT: gst::ClockTime = gst::ClockTime::from_seconds(10);

/// One RGBA frame (row-major, no padding) captured `at` after the recording started.
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub at: Duration,
}

/// A running pipeline writing a WebM file.
pub struct Encoder {
    pipeline: gst::Pipeline,
    src: gst_app::AppSrc,
    fps: u32,
    current: (u32, u32),
    path: PathBuf,
    /// The file did not exist before `start`: only then may an empty recording delete it.
    created: bool,
    /// Frames handed to the source so far.
    frames: u64,
}

fn init_gstreamer() -> Result<(), String> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| gst::init().map_err(|e| format!("Não foi possível iniciar o GStreamer: {e}")))
        .clone()
}

fn raw_caps(width: u32, height: u32, fps: u32) -> Result<gst::Caps, String> {
    let (w, h, f) = (to_i32(width)?, to_i32(height)?, to_i32(fps)?);
    Ok(gst::Caps::builder("video/x-raw")
        .field("format", "RGBA")
        .field("width", w)
        .field("height", h)
        .field("framerate", gst::Fraction::new(f, 1))
        .build())
}

fn to_i32(v: u32) -> Result<i32, String> {
    i32::try_from(v).map_err(|_| format!("Valor de vídeo grande demais: {v}"))
}

fn bus_error(pipeline: &gst::Pipeline) -> Option<String> {
    let bus = pipeline.bus()?;
    let msg = bus.pop_filtered(&[gst::MessageType::Error])?;
    match msg.view() {
        gst::MessageView::Error(e) => Some(e.error().to_string()),
        _ => None,
    }
}

impl Encoder {
    /// Starts a VP9/WebM encoder writing to `path`.
    pub fn start(path: &Path, width: u32, height: u32, fps: u32) -> Result<Encoder, String> {
        Self::start_with_encoder(path, width, height, fps, "vp9enc")
    }

    /// Same as [`Encoder::start`] with another encoder element (used to test a missing plugin).
    pub fn start_with_encoder(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        encoder_element: &str,
    ) -> Result<Encoder, String> {
        init_gstreamer()?;
        let created = !path.exists();
        let desc = format!(
            "appsrc name=src is-live=true format=time do-timestamp=false \
             ! videoconvert ! videoscale ! capsfilter name=size \
             ! {encoder_element} deadline=1 cpu-used=8 end-usage=cbr target-bitrate=2500000 \
               lag-in-frames=0 threads=2 \
             ! webmmux ! filesink name=sink"
        );
        let pipeline = gst::parse::launch(&desc)
            .map_err(|e| format!("Falta o plugin GStreamer `{encoder_element}` (ou outro da cadeia): {e}"))?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "Pipeline GStreamer inválido".to_string())?;
        let src = pipeline
            .by_name("src")
            .and_then(|e| e.downcast::<gst_app::AppSrc>().ok())
            .ok_or("Pipeline GStreamer sem appsrc")?;
        let size = pipeline.by_name("size").ok_or("Pipeline GStreamer sem capsfilter")?;
        let sink = pipeline.by_name("sink").ok_or("Pipeline GStreamer sem filesink")?;

        let frame_bytes = u64::from(width) * u64::from(height) * 4;
        src.set_caps(Some(&raw_caps(width, height, fps)?));
        src.set_max_bytes(frame_bytes * 2);
        src.set_block(false);
        src.set_property_from_str("leaky-type", "downstream");
        let (w, h) = (to_i32(width)?, to_i32(height)?);
        size.set_property(
            "caps",
            gst::Caps::builder("video/x-raw")
                .field("width", w)
                .field("height", h)
                .build(),
        );
        sink.set_property("location", path.to_string_lossy().as_ref());

        if pipeline.set_state(gst::State::Playing).is_err() {
            let reason = bus_error(&pipeline).unwrap_or_else(|| "falha ao iniciar".to_string());
            // Best effort: the pipeline is discarded anyway.
            let _ = pipeline.set_state(gst::State::Null);
            return Err(format!("Não foi possível criar o arquivo {}: {reason}", path.display()));
        }
        Ok(Encoder {
            pipeline,
            src,
            fps,
            current: (width, height),
            path: path.to_path_buf(),
            created,
            frames: 0,
        })
    }

    /// Queues a copy of one frame. Never blocks; the source drops old frames when the
    /// encoder lags.
    pub fn push(&mut self, frame: &Frame<'_>) -> Result<(), String> {
        self.push_owned(frame.width, frame.height, frame.at, frame.rgba.to_vec())
    }

    /// Same as [`Encoder::push`], handing over pixels the caller owns (no copy).
    pub fn push_owned<T>(&mut self, width: u32, height: u32, at: Duration, rgba: T) -> Result<(), String>
    where
        T: AsRef<[u8]> + Send + 'static,
    {
        let expected = u64::from(width) * u64::from(height) * 4;
        if rgba.as_ref().len() as u64 != expected {
            return Err("Quadro com tamanho de pixels inconsistente".to_string());
        }
        if (width, height) != self.current {
            self.src.set_caps(Some(&raw_caps(width, height, self.fps)?));
            self.current = (width, height);
        }
        let pts = gst::ClockTime::try_from(at).map_err(|_| "Instante do quadro grande demais".to_string())?;
        let mut buffer = gst::Buffer::from_slice(rgba);
        if let Some(b) = buffer.get_mut() {
            b.set_pts(pts);
        }
        self.src
            .push_buffer(buffer)
            .map_err(|e| format!("Falha ao enviar quadro ao codificador: {e}"))?;
        self.frames += 1;
        Ok(())
    }

    /// Flushes the encoder (EOS), waits for the file to be finalised and stops the pipeline.
    /// Returns the number of frames pushed. Without any, a WebM cannot be written: the
    /// file is deleted and the count is 0.
    pub fn finish(self) -> Result<u64, String> {
        if self.frames == 0 {
            // Best effort: nothing was encoded, the pipeline only holds the empty file.
            let _ = self.pipeline.set_state(gst::State::Null);
            if !self.created {
                return Ok(0);
            }
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!(
                    "Não foi possível apagar o arquivo vazio {}: {e}",
                    self.path.display()
                )),
                _ => Ok(0),
            };
        }
        let end = self.src.end_of_stream();
        let result = match self.pipeline.bus() {
            None => Err("Pipeline sem barramento".to_string()),
            Some(bus) => {
                match bus.timed_pop_filtered(FINISH_TIMEOUT, &[gst::MessageType::Eos, gst::MessageType::Error]) {
                    Some(msg) => match msg.view() {
                        gst::MessageView::Error(e) => Err(format!("Erro ao finalizar o vídeo: {}", e.error())),
                        _ => Ok(()),
                    },
                    None => Err("Tempo esgotado ao finalizar o vídeo".to_string()),
                }
            }
        };
        // Best effort: the file is already finalised (or lost).
        let _ = self.pipeline.set_state(gst::State::Null);
        end.map_err(|e| format!("Falha ao encerrar o vídeo: {e}"))?;
        result.map(|()| self.frames)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // Best effort: release the file and threads when dropped without `finish`.
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
