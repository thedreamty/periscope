use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gtk4::gdk;
use periscope_scrcpy_proto::{AudioCodec, VideoCodec};
use thiserror::Error;
use tracing::{info, warn};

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

        let caps = match codec {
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
        };
        appsrc.set_caps(Some(&caps));

        let parser_name = match codec {
            VideoCodec::H264 => Some("h264parse"),
            VideoCodec::H265 => Some("h265parse"),
            VideoCodec::Av1 => Some("av1parse"),
            VideoCodec::Vp8 => None,
            VideoCodec::Vp9 => Some("vp9parse"),
        };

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

        // Link appsrc -> optional parser -> decodebin3.
        if let Some(name) = parser_name {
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

        // Convert -> sink.
        convert.link(&sink)?;

        // Dynamically link decodebin3 video pad to videoconvert once caps are negotiated.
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
        })
    }

    pub fn paintable(&self) -> gdk::Paintable {
        self.paintable.clone()
    }

    /// Push a raw packet from `scrcpy-server` into GStreamer.
    /// Codec config packets (SPS/PPS/VPS) are prepended to the next key frame so
    /// parsers always receive them cleanly together.
    pub fn push_packet(&mut self, data: Vec<u8>, config: bool, key_frame: bool) {
        if config && matches!(self.codec, VideoCodec::H264 | VideoCodec::H265) {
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

/// Low-latency GStreamer audio pipeline forwarding Opus packets to PipeWire.
pub struct AudioPipeline {
    pipeline: gst::Pipeline,
    appsrc: gst_app::AppSrc,
    volume: gst::Element,
    codec: AudioCodec,
    configured: bool,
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
        })
    }

    pub fn set_muted(&self, muted: bool) {
        self.volume.set_property("mute", muted);
    }

    pub fn push_packet(&mut self, data: Vec<u8>, config: bool) {
        if self.codec != AudioCodec::Opus {
            return;
        }

        if config {
            let mut header_buf = gst::Buffer::from_mut_slice(data);
            if let Some(buf_ref) = header_buf.get_mut() {
                buf_ref.set_flags(gst::BufferFlags::HEADER);
            }
            let headers = gst::Array::new([header_buf]);
            let caps = gst::Caps::builder("audio/x-opus")
                .field("rate", 48_000i32)
                .field("channels", 2i32)
                .field("channel-mapping-family", 0i32)
                .field("stream-header", headers)
                .build();
            self.appsrc.set_caps(Some(&caps));
            let _ = self.pipeline.set_state(gst::State::Playing);
            self.configured = true;
            return;
        }

        if !self.configured {
            let caps = gst::Caps::builder("audio/x-opus")
                .field("rate", 48_000i32)
                .field("channels", 2i32)
                .field("channel-mapping-family", 0i32)
                .build();
            self.appsrc.set_caps(Some(&caps));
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
