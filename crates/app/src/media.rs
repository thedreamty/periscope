use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gtk4::gdk;
use periscope_scrcpy_proto::{AudioCodec, VideoCodec};
use std::path::Path;
use std::time::Instant;
use thiserror::Error;
use tracing::{info, warn};

use crate::config::RecordFormat;

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("GStreamer error: {0}")]
    Gst(#[from] gst::glib::Error),

    #[error("GStreamer bool error: {0}")]
    GstBool(#[from] gst::glib::BoolError),

    #[error("missing GStreamer element '{0}'")]
    MissingElement(&'static str),

    #[error("unsupported codec: {0}")]
    UnsupportedCodec(String),
}

/// Low-latency GStreamer video pipeline rendering straight into a `gdk::Paintable`.
pub struct VideoPipeline {
    pipeline: gst::Pipeline,
    appsrc: gst_app::AppSrc,
    paintable: gdk::Paintable,
    codec: VideoCodec,
    pending_config: Option<Vec<u8>>,
    last_config: Option<Vec<u8>>,
}

impl VideoPipeline {
    pub fn new(codec: VideoCodec) -> Result<Self, MediaError> {
        let pipeline = gst::Pipeline::new();

        let appsrc = gst_app::AppSrc::builder()
            .name("periscope-video-src")
            .is_live(true)
            .do_timestamp(true)
            .format(gst::Format::Time)
            .build();
        appsrc.set_property("block", false);

        let caps = video_caps(codec);
        appsrc.set_caps(Some(&caps));

        let decoder = gst::ElementFactory::make("decodebin3")
            .build()
            .map_err(|_| MediaError::MissingElement("decodebin3"))?;
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|_| MediaError::MissingElement("videoconvert"))?;
        let sink = gst::ElementFactory::make("gtk4paintablesink")
            .build()
            .map_err(|_| MediaError::MissingElement("gtk4paintablesink"))?;
        sink.set_property("sync", false);

        let paintable: gdk::Paintable = sink.property("paintable");

        pipeline.add_many([appsrc.upcast_ref(), &decoder, &convert, &sink])?;

        if let Some(name) = video_parser_name(codec) {
            let parser = gst::ElementFactory::make(name)
                .build()
                .map_err(|_| MediaError::MissingElement(name))?;
            if name == "h264parse" || name == "h265parse" {
                parser.set_property("config-interval", -1i32);
            }
            pipeline.add(&parser)?;
            gst::Element::link_many([appsrc.upcast_ref(), &parser, &decoder])?;
        } else {
            appsrc.upcast_ref::<gst::Element>().link(&decoder)?;
        }

        convert.link(&sink)?;

        let convert_weak = convert.downgrade();
        decoder.connect_pad_added(move |_src, pad| {
            let Some(convert) = convert_weak.upgrade() else {
                return;
            };
            let Some(sink_pad) = convert.static_pad("sink") else {
                return;
            };
            if sink_pad.is_linked() {
                return;
            }
            if let Err(err) = pad.link(&sink_pad) {
                warn!("Failed to link decodebin3 pad: {err}");
            }
        });

        pipeline.set_state(gst::State::Playing).map_err(|err| {
            MediaError::UnsupportedCodec(format!("failed to start video pipeline: {err}"))
        })?;

        info!(codec = codec.as_str(), "Started GStreamer video pipeline");

        Ok(Self {
            pipeline,
            appsrc,
            paintable,
            codec,
            pending_config: None,
            last_config: None,
        })
    }

    pub fn paintable(&self) -> gdk::Paintable {
        self.paintable.clone()
    }

    pub fn last_config(&self) -> Option<&[u8]> {
        self.last_config.as_deref()
    }

    pub fn push_packet(&mut self, data: Vec<u8>, config: bool, key_frame: bool) {
        if config && matches!(self.codec, VideoCodec::H264 | VideoCodec::H265) {
            self.last_config = Some(data.clone());
            self.pending_config = Some(data);
            return;
        }

        let payload = if let Some(mut cfg) = self.pending_config.take() {
            cfg.extend_from_slice(&data);
            cfg
        } else {
            data
        };

        let mut buffer = gst::Buffer::from_mut_slice(payload);
        if !key_frame && !config {
            if let Some(buf_ref) = buffer.get_mut() {
                buf_ref.set_flags(gst::BufferFlags::DELTA_UNIT);
            }
        }
        if let Err(err) = self.appsrc.push_buffer(buffer) {
            warn!("video appsrc push failed: {err:?}");
        }
    }

    pub fn stop(&self) {
        let _ = self.appsrc.end_of_stream();
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Drop for VideoPipeline {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Separate zero-reencode GStreamer pipeline recording encoded video (+ optional Opus audio) to MP4/MKV.
pub struct RecorderPipeline {
    pipeline: gst::Pipeline,
    appsrc: gst_app::AppSrc,
    audio_appsrc: Option<gst_app::AppSrc>,
    pending_config: Option<Vec<u8>>,
    waiting_keyframe: bool,
    start_instant: Option<Instant>,
    frame_count: u64,
}

impl RecorderPipeline {
    pub fn new(
        codec: VideoCodec,
        format: RecordFormat,
        output_path: &Path,
        initial_config: Option<&[u8]>,
        audio_config: Option<&[u8]>,
    ) -> Result<Self, MediaError> {
        let pipeline = gst::Pipeline::new();
        let appsrc = gst_app::AppSrc::builder()
            .name("periscope-record-src")
            .is_live(true)
            .do_timestamp(false)
            .format(gst::Format::Time)
            .build();
        appsrc.set_property("block", false);
        appsrc.set_caps(Some(&video_caps(codec)));

        let mux_name = match format {
            RecordFormat::Mp4 => "mp4mux",
            RecordFormat::Mkv => "matroskamux",
        };
        let mux = gst::ElementFactory::make(mux_name)
            .build()
            .map_err(|_| MediaError::MissingElement(mux_name))?;
        if mux_name == "mp4mux" {
            mux.set_property("faststart", true);
        }
        let sink = gst::ElementFactory::make("filesink")
            .build()
            .map_err(|_| MediaError::MissingElement("filesink"))?;
        sink.set_property("location", output_path.to_string_lossy().to_string());

        pipeline.add_many([appsrc.upcast_ref(), &mux, &sink])?;

        if let Some(parser_name) = video_parser_name(codec) {
            let parser = gst::ElementFactory::make(parser_name)
                .build()
                .map_err(|_| MediaError::MissingElement(parser_name))?;
            if parser_name == "h264parse" || parser_name == "h265parse" {
                parser.set_property("config-interval", -1i32);
            }
            pipeline.add(&parser)?;
            gst::Element::link_many([appsrc.upcast_ref(), &parser, &mux, &sink])?;
        } else {
            gst::Element::link_many([appsrc.upcast_ref(), &mux, &sink])?;
        }

        // Optional Opus audio track (only when OpusHead config is already available).
        let audio_appsrc = if let Some(opus_cfg) = audio_config {
            let a_src = gst_app::AppSrc::builder()
                .name("periscope-record-audio-src")
                .is_live(true)
                .do_timestamp(false)
                .format(gst::Format::Time)
                .build();
            a_src.set_property("block", false);
            a_src.set_caps(Some(&opus_caps(Some(opus_cfg))));

            if let Ok(opus_parse) = gst::ElementFactory::make("opusparse").build() {
                pipeline.add_many([a_src.upcast_ref(), &opus_parse])?;
                if gst::Element::link_many([a_src.upcast_ref(), &opus_parse, &mux]).is_ok() {
                    Some(a_src)
                } else {
                    let _ = pipeline.remove_many([a_src.upcast_ref(), &opus_parse]);
                    warn!("Failed to link audio recording branch");
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        pipeline.set_state(gst::State::Playing).map_err(|err| {
            MediaError::UnsupportedCodec(format!("failed to start recorder: {err}"))
        })?;

        Ok(Self {
            pipeline,
            appsrc,
            audio_appsrc,
            pending_config: initial_config.map(|c| c.to_vec()),
            waiting_keyframe: matches!(codec, VideoCodec::H264 | VideoCodec::H265),
            start_instant: None,
            frame_count: 0,
        })
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.start_instant
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0)
    }

    pub fn push_packet(&mut self, data: &[u8], config: bool, key_frame: bool) {
        if config {
            self.pending_config = Some(data.to_vec());
            return;
        }
        if self.waiting_keyframe {
            if !key_frame {
                return;
            }
            self.waiting_keyframe = false;
        }

        let payload = if let Some(mut cfg) = self.pending_config.take() {
            cfg.extend_from_slice(data);
            cfg
        } else {
            data.to_vec()
        };

        let start = *self.start_instant.get_or_insert_with(Instant::now);
        let elapsed_ns = start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let mut buffer = gst::Buffer::from_mut_slice(payload);
        if let Some(buf_ref) = buffer.get_mut() {
            buf_ref.set_pts(gst::ClockTime::from_nseconds(elapsed_ns));
            if !key_frame {
                buf_ref.set_flags(gst::BufferFlags::DELTA_UNIT);
            }
        }
        if self.appsrc.push_buffer(buffer).is_ok() {
            self.frame_count += 1;
        } else {
            warn!("record appsrc push failed");
        }
    }

    pub fn push_audio(&mut self, data: &[u8], config: bool) {
        if config {
            return;
        }
        let Some(a_src) = &self.audio_appsrc else {
            return;
        };
        let Some(start) = self.start_instant else {
            // Wait until the first video keyframe anchors t=0 so A/V stays synced.
            return;
        };
        let elapsed_ns = start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        let mut buffer = gst::Buffer::from_mut_slice(data.to_vec());
        if let Some(buf_ref) = buffer.get_mut() {
            buf_ref.set_pts(gst::ClockTime::from_nseconds(elapsed_ns));
        }
        let _ = a_src.push_buffer(buffer);
    }

    /// Finalize the recording container. Returns `true` if at least one frame was written.
    pub fn finish(&self) -> bool {
        if self.frame_count == 0 {
            let _ = self.pipeline.set_state(gst::State::Null);
            return false;
        }
        let _ = self.appsrc.end_of_stream();
        if let Some(a_src) = &self.audio_appsrc {
            let _ = a_src.end_of_stream();
        }
        if let Some(bus) = self.pipeline.bus() {
            let _ = bus.timed_pop_filtered(
                gst::ClockTime::from_seconds(5),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
        }
        let _ = self.pipeline.set_state(gst::State::Null);
        true
    }
}

impl Drop for RecorderPipeline {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn video_caps(codec: VideoCodec) -> gst::Caps {
    match codec {
        VideoCodec::H264 => gst::Caps::builder("video/x-h264")
            .field("stream-format", "byte-stream")
            .field("alignment", "au")
            .build(),
        VideoCodec::H265 => gst::Caps::builder("video/x-h265")
            .field("stream-format", "byte-stream")
            .field("alignment", "au")
            .build(),
        VideoCodec::Av1 => gst::Caps::builder("video/x-av1").build(),
        VideoCodec::Vp8 => gst::Caps::builder("video/x-vp8").build(),
        VideoCodec::Vp9 => gst::Caps::builder("video/x-vp9").build(),
    }
}

const fn video_parser_name(codec: VideoCodec) -> Option<&'static str> {
    match codec {
        VideoCodec::H264 => Some("h264parse"),
        VideoCodec::H265 => Some("h265parse"),
        VideoCodec::Av1 => Some("av1parse"),
        VideoCodec::Vp8 => None,
        VideoCodec::Vp9 => Some("vp9parse"),
    }
}

fn opus_caps(stream_header: Option<&[u8]>) -> gst::Caps {
    let mut builder = gst::Caps::builder("audio/x-opus")
        .field("rate", 48_000i32)
        .field("channels", 2i32)
        .field("channel-mapping-family", 0i32);
    if let Some(header) = stream_header {
        let mut header_buf = gst::Buffer::from_mut_slice(header.to_vec());
        if let Some(buf_ref) = header_buf.get_mut() {
            buf_ref.set_flags(gst::BufferFlags::HEADER);
        }
        builder = builder.field("stream-header", gst::Array::new([header_buf]));
    }
    builder.build()
}

/// Low-latency GStreamer audio pipeline forwarding Opus packets to PipeWire.
pub struct AudioPipeline {
    pipeline: gst::Pipeline,
    appsrc: gst_app::AppSrc,
    volume: gst::Element,
    codec: AudioCodec,
    configured: bool,
    last_config: Option<Vec<u8>>,
}

impl AudioPipeline {
    pub fn new(codec: AudioCodec) -> Result<Self, MediaError> {
        if codec != AudioCodec::Opus {
            return Err(MediaError::UnsupportedCodec(codec.as_str().into()));
        }

        let pipeline = gst::Pipeline::new();
        let appsrc = gst_app::AppSrc::builder()
            .name("periscope-audio-src")
            .is_live(true)
            .do_timestamp(true)
            .format(gst::Format::Time)
            .build();
        appsrc.set_property("block", false);

        let dec = gst::ElementFactory::make("opusdec")
            .build()
            .map_err(|_| MediaError::MissingElement("opusdec"))?;
        let convert = gst::ElementFactory::make("audioconvert")
            .build()
            .map_err(|_| MediaError::MissingElement("audioconvert"))?;
        let resample = gst::ElementFactory::make("audioresample")
            .build()
            .map_err(|_| MediaError::MissingElement("audioresample"))?;
        let volume = gst::ElementFactory::make("volume")
            .build()
            .map_err(|_| MediaError::MissingElement("volume"))?;
        let sink = gst::ElementFactory::make("pipewiresink")
            .build()
            .or_else(|_| gst::ElementFactory::make("autoaudiosink").build())
            .map_err(|_| MediaError::MissingElement("pipewiresink/autoaudiosink"))?;
        sink.set_property("sync", false);

        pipeline.add_many([
            appsrc.upcast_ref(),
            &dec,
            &convert,
            &resample,
            &volume,
            &sink,
        ])?;
        gst::Element::link_many([
            appsrc.upcast_ref(),
            &dec,
            &convert,
            &resample,
            &volume,
            &sink,
        ])?;

        Ok(Self {
            pipeline,
            appsrc,
            volume,
            codec,
            configured: false,
            last_config: None,
        })
    }

    pub fn last_config(&self) -> Option<&[u8]> {
        self.last_config.as_deref()
    }

    pub fn set_muted(&self, muted: bool) {
        self.volume.set_property("mute", muted);
    }

    pub fn push_packet(&mut self, data: Vec<u8>, config: bool) {
        if self.codec != AudioCodec::Opus {
            return;
        }

        if config {
            self.last_config = Some(data.clone());
            self.appsrc.set_caps(Some(&opus_caps(Some(&data))));
            let _ = self.pipeline.set_state(gst::State::Playing);
            self.configured = true;
            return;
        }

        if !self.configured {
            self.appsrc.set_caps(Some(&opus_caps(None)));
            let _ = self.pipeline.set_state(gst::State::Playing);
            self.configured = true;
        }

        let buffer = gst::Buffer::from_mut_slice(data);
        if let Err(err) = self.appsrc.push_buffer(buffer) {
            warn!("audio appsrc push failed: {err:?}");
        }
    }

    pub fn stop(&self) {
        let _ = self.appsrc.end_of_stream();
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Drop for AudioPipeline {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
