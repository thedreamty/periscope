use std::path::Path;
use std::process::Stdio;
use tokio::process::{Child, Command};

use crate::{AdbError, Device};

/// Thin async wrapper around the system `adb` binary.
#[derive(Debug, Clone)]
pub struct AdbClient {
    binary: String,
}

impl Default for AdbClient {
    fn default() -> Self {
        Self::new("adb")
    }
}

impl AdbClient {
    pub fn new(binary: impl Into<String>) -> Self {
        Self {
            binary: binary.into(),
        }
    }

    pub fn binary(&self) -> &str {
        &self.binary
    }

    async fn run(&self, args: &[&str]) -> Result<String, AdbError> {
        let output = Command::new(&self.binary)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        if !output.status.success() {
            let msg = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else if !stdout.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                format!("exit code {:?}", output.status.code())
            };
            return Err(AdbError::CommandFailed { message: msg });
        }

        Ok(stdout)
    }

    /// List all attached and wireless Android devices.
    pub async fn list_devices(&self) -> Result<Vec<Device>, AdbError> {
        let out = self.run(&["devices", "-l"]).await?;
        Ok(Device::parse_devices_output(&out))
    }

    /// Connect to a wireless ADB endpoint (`host:port`).
    pub async fn connect(&self, address: &str) -> Result<String, AdbError> {
        let out = self.run(&["connect", address]).await?;
        let trimmed = out.trim().to_string();
        if trimmed.to_ascii_lowercase().contains("failed")
            || trimmed.to_ascii_lowercase().contains("cannot connect")
        {
            return Err(AdbError::CommandFailed { message: trimmed });
        }
        Ok(trimmed)
    }

    /// Pair with an Android 11+ wireless debugging device using a 6-digit code.
    pub async fn pair(&self, address: &str, code: &str) -> Result<String, AdbError> {
        let out = self.run(&["pair", address, code]).await?;
        let trimmed = out.trim().to_string();
        if trimmed.to_ascii_lowercase().contains("failed") {
            return Err(AdbError::CommandFailed { message: trimmed });
        }
        Ok(trimmed)
    }

    /// Disconnect a wireless ADB endpoint.
    pub async fn disconnect(&self, address: &str) -> Result<(), AdbError> {
        let _ = self.run(&["disconnect", address]).await?;
        Ok(())
    }

    /// Switch a USB-connected device to TCP/IP debugging on the given port.
    pub async fn enable_tcpip(&self, serial: &str, port: u16) -> Result<(), AdbError> {
        let port_str = port.to_string();
        let _ = self.run(&["-s", serial, "tcpip", &port_str]).await?;
        Ok(())
    }

    /// Push a local file (e.g. `scrcpy-server`) onto the device.
    pub async fn push(&self, serial: &str, local: &Path, remote: &str) -> Result<(), AdbError> {
        let local_str = local.to_string_lossy();
        let _ = self
            .run(&["-s", serial, "push", &local_str, remote])
            .await?;
        Ok(())
    }

    /// Create a forward tunnel from a local TCP port to an Android abstract socket.
    pub async fn forward(
        &self,
        serial: &str,
        local_port: u16,
        remote_socket: &str,
    ) -> Result<(), AdbError> {
        let local = format!("tcp:{local_port}");
        let remote = format!("localabstract:{remote_socket}");
        let _ = self
            .run(&["-s", serial, "forward", &local, &remote])
            .await?;
        Ok(())
    }

    /// Remove a previously created forward tunnel.
    pub async fn forward_remove(&self, serial: &str, local_port: u16) -> Result<(), AdbError> {
        let local = format!("tcp:{local_port}");
        let _ = self
            .run(&["-s", serial, "forward", "--remove", &local])
            .await?;
        Ok(())
    }

    /// Query the device battery percentage if available.
    pub async fn battery_level(&self, serial: &str) -> Option<u8> {
        let out = self
            .run(&["-s", serial, "shell", "dumpsys", "battery"])
            .await
            .ok()?;
        for line in out.lines() {
            if let Some(val) = line.trim().strip_prefix("level:") {
                if let Ok(level) = val.trim().parse::<u8>() {
                    return Some(level.min(100));
                }
            }
        }
        None
    }

    /// Spawn `scrcpy-server` on the device using `app_process`.
    pub fn spawn_server(
        &self,
        serial: &str,
        remote_jar: &str,
        server_args: &[String],
    ) -> Result<Child, AdbError> {
        let mut cmd = Command::new(&self.binary);
        cmd.arg("-s")
            .arg(serial)
            .arg("shell")
            .arg(format!("CLASSPATH={remote_jar}"))
            .arg("app_process")
            .arg("/")
            .arg("com.genymobile.scrcpy.Server");
        for arg in server_args {
            cmd.arg(arg);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        Ok(cmd.spawn()?)
    }

    /// Capture a PNG screenshot directly from the device framebuffer.
    pub async fn screenshot_png(&self, serial: &str) -> Result<Vec<u8>, AdbError> {
        let output = Command::new(&self.binary)
            .args(["-s", serial, "exec-out", "screencap", "-p"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AdbError::CommandFailed { message: err });
        }
        Ok(output.stdout)
    }
}
