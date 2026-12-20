use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

use async_channel::Sender;
use periscope_adb::AdbClient;
use periscope_scrcpy_proto::{
    parse_device_name, AudioCodec, ControlMessage, DeviceMessage, PacketHeader, ServerOptions,
    VideoCodec, DEVICE_NAME_FIELD_LEN, HEADER_LEN,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tracing::{error, info, warn};

const REMOTE_SERVER_PATH: &str = "/data/local/tmp/scrcpy-server.jar";

/// Events sent from the background session runtime to the GTK main thread.
#[derive(Debug)]
pub enum SessionEvent {
    Status(String),
    Connected {
        device_name: String,
        video_codec: VideoCodec,
        audio_enabled: bool,
    },
    VideoSize {
        width: u32,
        height: u32,
    },
    VideoPacket {
        data: Vec<u8>,
        config: bool,
        key_frame: bool,
    },
    AudioPacket {
        data: Vec<u8>,
        config: bool,
    },
    AudioDisabled,
    DeviceClipboard(String),
    Error(String),
    Closed,
}

/// Handle held by the UI to issue control messages or stop the session cleanly.
pub struct SessionHandle {
    control_tx: mpsc::UnboundedSender<ControlMessage>,
    shutdown_tx: watch::Sender<bool>,
}

impl SessionHandle {
    pub fn send(&self, msg: ControlMessage) {
        let _ = self.control_tx.send(msg);
    }

    pub fn stop(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

pub fn start_session(
    rt: &tokio::runtime::Handle,
    adb: AdbClient,
    serial: String,
    server_jar: String,
    options: ServerOptions,
    turn_screen_off: bool,
    event_tx: Sender<SessionEvent>,
) -> SessionHandle {
    let (control_tx, control_rx) = mpsc::unbounded_channel();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    rt.spawn(async move {
        if let Err(err) = run_session(
            adb,
            serial,
            server_jar,
            options,
            turn_screen_off,
            event_tx.clone(),
            control_rx,
            shutdown_rx,
        )
        .await
        {
            error!("Session error: {err}");
            let _ = event_tx.send(SessionEvent::Error(err)).await;
        }
        let _ = event_tx.send(SessionEvent::Closed).await;
    });

    SessionHandle {
        control_tx,
        shutdown_tx,
    }
}

fn pick_free_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("failed to pick local port: {e}"))?;
    Ok(listener
        .local_addr()
        .map_err(|e| format!("failed to read port: {e}"))?
        .port())
}

async fn connect_with_retry(port: u16, expect_dummy: bool) -> Result<TcpStream, String> {
    let addr = format!("127.0.0.1:{port}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);

    loop {
        if let Ok(mut stream) = TcpStream::connect(&addr).await {
            let _ = stream.set_nodelay(true);
            if !expect_dummy {
                return Ok(stream);
            }
            let mut dummy = [0u8; 1];
            match tokio::time::timeout(Duration::from_secs(4), stream.read_exact(&mut dummy)).await
            {
                Ok(Ok(_)) => return Ok(stream),
                Ok(Err(_)) | Err(_) => {
                    // Server may not have finished accepting yet; retry briefly.
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("timed out waiting for scrcpy-server socket".into());
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_session(
    adb: AdbClient,
    serial: String,
    server_jar: String,
    options: ServerOptions,
    turn_screen_off: bool,
    event_tx: Sender<SessionEvent>,
    mut control_rx: mpsc::UnboundedReceiver<ControlMessage>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let jar_path = Path::new(&server_jar);
    if !jar_path.exists() {
        return Err(format!(
            "scrcpy-server not found at '{server_jar}'. Configure the path in Preferences."
        ));
    }

    let _ = event_tx
        .send(SessionEvent::Status("Pushing scrcpy-server…".into()))
        .await;
    adb.push(&serial, jar_path, REMOTE_SERVER_PATH)
        .await
        .map_err(|e| format!("Failed to push scrcpy-server: {e}"))?;

    let local_port = pick_free_port()?;
    let socket_name = options.socket_name();
    adb.forward(&serial, local_port, &socket_name)
        .await
        .map_err(|e| format!("Failed to forward port: {e}"))?;

    let result = async {
        let _ = event_tx
            .send(SessionEvent::Status("Starting server on device…".into()))
            .await;

        let server_args = options.to_server_args();
        let mut child = adb
            .spawn_server(&serial, REMOTE_SERVER_PATH, &server_args)
            .map_err(|e| format!("Failed to spawn scrcpy-server: {e}"))?;

        let _ = event_tx
            .send(SessionEvent::Status("Connecting streams…".into()))
            .await;

        let mut video_stream = connect_with_retry(local_port, true).await?;
        let audio_stream = if options.audio {
            Some(connect_with_retry(local_port, false).await?)
        } else {
            None
        };
        let control_stream = if options.control {
            Some(connect_with_retry(local_port, false).await?)
        } else {
            None
        };

        // Read 64-byte device name sent on the first socket (video).
        let mut name_buf = [0u8; DEVICE_NAME_FIELD_LEN];
        video_stream
            .read_exact(&mut name_buf)
            .await
            .map_err(|e| format!("Failed to read device metadata: {e}"))?;
        let device_name = parse_device_name(&name_buf);

        // Read 4-byte video codec ID.
        let mut codec_buf = [0u8; 4];
        video_stream
            .read_exact(&mut codec_buf)
            .await
            .map_err(|e| format!("Failed to read video codec header: {e}"))?;
        let video_codec = VideoCodec::from_id(u32::from_be_bytes(codec_buf))
            .map_err(|e| format!("Video stream error: {e}"))?;

        info!(%device_name, codec = video_codec.as_str(), "Connected to scrcpy-server");

        let _ = event_tx
            .send(SessionEvent::Connected {
                device_name,
                video_codec,
                audio_enabled: audio_stream.is_some(),
            })
            .await;

        // Spawn video reader loop.
        let video_tx = event_tx.clone();
        let mut video_task = tokio::spawn(async move {
            read_video_loop(video_stream, video_tx).await;
        });

        // Spawn audio reader loop if enabled.
        let audio_task = audio_stream.map(|stream| {
            let audio_tx = event_tx.clone();
            tokio::spawn(async move {
                read_audio_loop(stream, audio_tx).await;
            })
        });

        // Spawn control writer + device message reader if enabled.
        let (ctrl_write_task, ctrl_read_task) = if let Some(stream) = control_stream {
            let (mut reader, mut writer) = stream.into_split();

            // Optionally turn physical device screen off right away.
            if turn_screen_off {
                let bytes = ControlMessage::SetDisplayPower { on: false }.serialize();
                let _ = writer.write_all(&bytes).await;
                let _ = writer.flush().await;
            }

            let write_task = tokio::spawn(async move {
                while let Some(msg) = control_rx.recv().await {
                    let bytes = msg.serialize();
                    if writer.write_all(&bytes).await.is_err() {
                        break;
                    }
                    if writer.flush().await.is_err() {
                        break;
                    }
                }
            });

            let read_tx = event_tx.clone();
            let read_task = tokio::spawn(async move {
                let mut acc = Vec::with_capacity(4096);
                let mut chunk = [0u8; 4096];
                while let Ok(n) = reader.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    acc.extend_from_slice(&chunk[..n]);
                    loop {
                        match DeviceMessage::parse_from_slice(&acc) {
                            Ok(Some((msg, consumed))) => {
                                acc.drain(..consumed);
                                if let DeviceMessage::Clipboard(text) = msg {
                                    let _ = read_tx.send(SessionEvent::DeviceClipboard(text)).await;
                                }
                            }
                            Ok(None) => break,
                            Err(err) => {
                                warn!("Failed parsing device message: {err}");
                                return;
                            }
                        }
                    }
                }
            });

            (Some(write_task), Some(read_task))
        } else {
            (None, None)
        };

        // Wait until either user disconnects or the video stream terminates.
        tokio::select! {
            _ = shutdown_rx.changed() => {
                info!("Session stop requested by user");
            }
            _ = &mut video_task => {
                info!("Video stream task ended");
            }
        }

        video_task.abort();
        if let Some(t) = audio_task {
            t.abort();
        }
        if let Some(t) = ctrl_write_task {
            t.abort();
        }
        if let Some(t) = ctrl_read_task {
            t.abort();
        }
        let _ = child.kill().await;

        Ok::<(), String>(())
    }
    .await;

    let _ = adb.forward_remove(&serial, local_port).await;
    result
}

async fn read_video_loop(mut stream: TcpStream, tx: Sender<SessionEvent>) {
    let mut header = [0u8; HEADER_LEN];
    loop {
        if stream.read_exact(&mut header).await.is_err() {
            break;
        }
        match PacketHeader::parse(header) {
            Ok(PacketHeader::Session(meta)) => {
                let _ = tx
                    .send(SessionEvent::VideoSize {
                        width: meta.width,
                        height: meta.height,
                    })
                    .await;
            }
            Ok(PacketHeader::Frame {
                config,
                key_frame,
                size,
                ..
            }) => {
                let mut data = vec![0u8; size];
                if stream.read_exact(&mut data).await.is_err() {
                    break;
                }
                if tx
                    .send(SessionEvent::VideoPacket {
                        data,
                        config,
                        key_frame,
                    })
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Err(err) => {
                warn!("Invalid video header: {err}");
                break;
            }
        }
    }
}

async fn read_audio_loop(mut stream: TcpStream, tx: Sender<SessionEvent>) {
    let mut codec_buf = [0u8; 4];
    if stream.read_exact(&mut codec_buf).await.is_err() {
        let _ = tx.send(SessionEvent::AudioDisabled).await;
        return;
    }
    match AudioCodec::from_id(u32::from_be_bytes(codec_buf)) {
        Ok(AudioCodec::Opus) => {}
        Ok(other) => {
            warn!(
                codec = other.as_str(),
                "Unsupported audio codec, disabling audio"
            );
            let _ = tx.send(SessionEvent::AudioDisabled).await;
            return;
        }
        Err(err) => {
            info!("Audio stream disabled by device: {err}");
            let _ = tx.send(SessionEvent::AudioDisabled).await;
            return;
        }
    }

    let mut header = [0u8; HEADER_LEN];
    loop {
        if stream.read_exact(&mut header).await.is_err() {
            break;
        }
        match PacketHeader::parse(header) {
            Ok(PacketHeader::Session(_)) => {
                // Ignore any session metadata on audio stream.
            }
            Ok(PacketHeader::Frame { config, size, .. }) => {
                let mut data = vec![0u8; size];
                if stream.read_exact(&mut data).await.is_err() {
                    break;
                }
                if tx
                    .send(SessionEvent::AudioPacket { data, config })
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Err(err) => {
                warn!("Invalid audio header: {err}");
                break;
            }
        }
    }
}
