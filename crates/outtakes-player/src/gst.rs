use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSinkCallbacks};

use crate::{Frame, VideoPlayer};

struct Inner {
    pipeline: gst::Pipeline,
    app_sink: AppSink,
    frame_thread: Option<JoinHandle<()>>,
    bus_thread: Option<JoinHandle<()>>,
    latest_frame: Arc<Mutex<Option<Frame>>>,
    error: Arc<Mutex<Option<String>>>,
    eos: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    uri_path: Option<std::path::PathBuf>,
}

pub struct GstPlayer {
    inner: Option<Inner>,
    fake_audio: bool,
}

impl std::fmt::Debug for GstPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GstPlayer").finish_non_exhaustive()
    }
}

fn init_gst() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let _ = gst::init();
    });
}

impl GstPlayer {
    pub fn new(fake_audio: bool) -> Result<Self, String> {
        init_gst();
        // The pipeline is built in load() where the option is read again.
        Ok(Self {
            inner: None,
            fake_audio,
        })
    }

    fn build_pipeline(
        &self,
        fake_audio: bool,
        preview_size: Option<(u32, u32)>,
    ) -> Result<(gst::Pipeline, AppSink), String> {
        let pipeline = gst::Pipeline::default();
        let playbin = gst::ElementFactory::make("playbin")
            .build()
            .map_err(|e| format!("create playbin: {e}"))?;
        let mut caps_builder = gst::Caps::builder("video/x-raw");
        caps_builder = caps_builder.field("format", "RGBA");
        if let Some((width, height)) = preview_size {
            caps_builder = caps_builder
                .field("width", width as i32)
                .field("height", height as i32);
        }
        let caps = caps_builder.build();
        let app_sink = AppSink::builder()
            .caps(&caps)
            .max_buffers(2)
            .drop(true)
            .sync(true)
            .build();
        // Playbin expects the sink as an element property.
        playbin.set_property("video-sink", app_sink.upcast_ref::<gst::Element>());
        if preview_size.is_some() {
            // Ensure the preview is downscaled after decode and before the
            // RGBA conversion, so the UI uploads at display size.
            if let Ok(scale) = gst::ElementFactory::make("videoscale").build() {
                playbin.set_property("video-filter", &scale);
            }
        }
        if fake_audio {
            if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
                playbin.set_property("audio-sink", &fakesink);
            }
        }
        pipeline
            .add(&playbin)
            .map_err(|e| format!("add playbin: {e}"))?;
        Ok((pipeline, app_sink))
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl VideoPlayer for GstPlayer {
    fn load(&mut self, path: &Path, preview_size: Option<(u32, u32)>) -> Result<(), String> {
        self.stop();
        let fake_audio = self.fake_audio;
        let (pipeline, app_sink) = self.build_pipeline(fake_audio, preview_size)?;
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let uri =
            gstreamer::glib::filename_to_uri(&path, None).map_err(|e| format!("file URI: {e}"))?;
        let playbin = pipeline
            .children()
            .into_iter()
            .next()
            .ok_or_else(|| "playbin missing".to_string())?;
        playbin.set_property("uri", uri.as_str());
        // Start paused so the first frame prerolls without autoplay.
        pipeline
            .set_state(gst::State::Paused)
            .map_err(|e| format!("load video: {e}"))?;
        let latest_frame = Arc::new(Mutex::new(None));
        let error = Arc::new(Mutex::new(None));
        let eos = Arc::new(AtomicBool::new(false));
        let playing = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let frame_latest = Arc::clone(&latest_frame);
        let frame_eos = Arc::clone(&eos);
        let frame_stop = Arc::clone(&stop);
        app_sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    if frame_stop.load(Ordering::Relaxed) {
                        return Err(gstreamer::FlowError::Eos);
                    }
                    let sample = sink
                        .pull_sample()
                        .map_err(|_| gstreamer::FlowError::Error)?;
                    store_sample_frame(&sample, &frame_latest);
                    Ok(gstreamer::FlowSuccess::Ok)
                })
                .eos(move |_| {
                    frame_eos.store(true, Ordering::SeqCst);
                })
                .build(),
        );

        let bus = pipeline
            .bus()
            .ok_or_else(|| "pipeline bus missing".to_string())?;
        let bus_error = Arc::clone(&error);
        let bus_eos = Arc::clone(&eos);
        let bus_stop = Arc::clone(&stop);
        let bus_thread = std::thread::Builder::new()
            .name("outtakes-player-bus".to_string())
            .spawn(move || {
                while !bus_stop.load(Ordering::Relaxed) {
                    if let Some(msg) = bus.timed_pop_filtered(
                        gst::ClockTime::from_mseconds(100),
                        &[gst::MessageType::Error, gst::MessageType::Eos],
                    ) {
                        match msg.view() {
                            gst::MessageView::Error(err) => {
                                let text = format!("{} ({:?})", err.error(), err.debug());
                                if let Ok(mut slot) = bus_error.lock() {
                                    *slot = Some(text);
                                }
                                break;
                            }
                            gst::MessageView::Eos(_) => {
                                bus_eos.store(true, Ordering::SeqCst);
                            }
                            _ => {}
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        // Poll preroll samples while paused so the first frame and paused
        // seeks update the surface without starting playback.
        let preroll_latest = Arc::clone(&latest_frame);
        let preroll_stop = Arc::clone(&stop);
        let preroll_playing = Arc::clone(&playing);
        let preroll_sink = app_sink.clone();
        let frame_thread = std::thread::Builder::new()
            .name("outtakes-player-preroll".to_string())
            .spawn(move || {
                while !preroll_stop.load(Ordering::Relaxed) {
                    if preroll_playing.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    if let Some(sample) =
                        preroll_sink.try_pull_preroll(gst::ClockTime::from_mseconds(50))
                    {
                        store_sample_frame(&sample, &preroll_latest);
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        self.inner = Some(Inner {
            pipeline,
            app_sink,
            frame_thread: Some(frame_thread),
            bus_thread: Some(bus_thread),
            latest_frame,
            error,
            eos,
            playing,
            stop,
            uri_path: Some(path),
        });
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        let Some(inner) = &self.inner else {
            return Err("no video loaded".to_string());
        };
        inner
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| format!("play: {e}"))?;
        inner.eos.store(false, Ordering::SeqCst);
        inner.playing.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        inner
            .pipeline
            .set_state(gst::State::Paused)
            .map_err(|e| format!("pause: {e}"))?;
        inner.playing.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        let seconds = seconds.max(0.0);
        let pos = gst::ClockTime::from_nseconds((seconds * 1e9) as u64);
        inner
            .pipeline
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, pos)
            .map_err(|e| format!("seek: {e}"))?;
        inner.eos.store(false, Ordering::SeqCst);
        // Keep the latest frame until a new one arrives to avoid a blank
        // flash; GStreamer will replace it after the flush.
        let _ = &inner.latest_frame;
        Ok(())
    }

    fn position(&self) -> Option<f64> {
        let inner = self.inner.as_ref()?;
        inner
            .pipeline
            .query_position::<gst::ClockTime>()
            .map(|t| t.nseconds() as f64 / 1e9)
    }

    fn duration(&self) -> Option<f64> {
        let inner = self.inner.as_ref()?;
        inner
            .pipeline
            .query_duration::<gst::ClockTime>()
            .map(|t| t.nseconds() as f64 / 1e9)
    }

    fn is_playing(&self) -> bool {
        self.inner
            .as_ref()
            .map(|inner| inner.playing.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    fn take_frame(&mut self) -> Option<Frame> {
        let inner = self.inner.as_ref()?;
        inner.latest_frame.lock().ok()?.take()
    }

    fn error(&self) -> Option<String> {
        let inner = self.inner.as_ref()?;
        inner.error.lock().ok()?.clone()
    }

    fn eos(&self) -> bool {
        self.inner
            .as_ref()
            .map(|inner| inner.eos.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    fn stop(&mut self) {
        if let Some(mut inner) = self.inner.take() {
            inner.stop.store(true, Ordering::SeqCst);
            let _ = inner.pipeline.set_state(gst::State::Null);
            if let Some(handle) = inner.bus_thread.take() {
                let _ = handle.join();
            }
            if let Some(handle) = inner.frame_thread.take() {
                let _ = handle.join();
            }
            let _ = inner.app_sink;
            let _ = inner.uri_path;
        }
    }
}

fn store_sample_frame(sample: &gst::Sample, slot: &Arc<Mutex<Option<Frame>>>) {
    let Some(caps) = sample.caps() else {
        return;
    };
    let Ok(info) = gstreamer_video::VideoInfo::from_caps(caps) else {
        return;
    };
    let Some(buffer) = sample.buffer() else {
        return;
    };
    let Ok(map) = buffer.map_readable() else {
        return;
    };
    let data = map.as_slice();
    let expected = (info.width() * info.height() * 4) as usize;
    if data.len() < expected {
        return;
    }
    let frame = Frame {
        width: info.width(),
        height: info.height(),
        rgba: data[..expected].to_vec(),
    };
    if let Ok(mut latest) = slot.lock() {
        *latest = Some(frame);
    }
}

// Keep unused imports quiet when APIs evolve.
#[allow(dead_code)]
fn _keep(_: Duration) {}
