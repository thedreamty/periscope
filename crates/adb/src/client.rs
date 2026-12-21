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

    /// Restart the local ADB server (helpful when USB devices get stuck).
    pub async fn restart_server(&self) -> Result<(), AdbError> {
        let _ = self.run(&["kill-server"]).await;
        let _ = self.run(&["start-server"]).await?;
        Ok(())
    }

    /// Switch a USB-connected device to TCP/IP debugging on the given port.
    pub async fn enable_tcpip(&self, serial: &str, port: u16) -> Result<(), AdbError> {
        let port_str = port.to_string();
        let _ = self.run(&["-s", serial, "tcpip", &port_str]).await?;
        Ok(())
    }

    /// Detect the device's active Wi-Fi IPv4 address via `ip route` / `ip addr`.
    pub async fn device_ip(&self, serial: &str) -> Option<String> {
        if let Ok(out) = self.run(&["-s", serial, "shell", "ip", "route"]).await {
            if let Some(ip) = parse_ip_from_route(&out) {
                return Some(ip);
            }
        }
        if let Ok(out) = self
            .run(&[
                "-s", serial, "shell", "ip", "-f", "inet", "addr", "show", "wlan0",
            ])
            .await
        {
            if let Some(ip) = parse_ip_from_addr(&out) {
                return Some(ip);
            }
        }
        None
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

    /// Query the device's hardware serial (`ro.serialno`) to merge USB and Wi-Fi transports.
    pub async fn hardware_serial(&self, serial: &str) -> Option<String> {
        let out = self
            .run(&["-s", serial, "shell", "getprop", "ro.serialno"])
            .await
            .ok()?;
        let val = out.trim();
        if val.is_empty() {
            None
        } else {
            Some(val.to_string())
        }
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

    /// Install an APK file onto the device (replacing existing installation).
    pub async fn install_apk(&self, serial: &str, local: &Path) -> Result<(), AdbError> {
        let local_str = local.to_string_lossy();
        let _ = self
            .run(&["-s", serial, "install", "-r", &local_str])
            .await?;
        Ok(())
    }

    /// Query mDNS services discovered by ADB (used for QR pairing & auto-discovery).
    pub async fn mdns_services(&self) -> Result<Vec<MdnsService>, AdbError> {
        let out = self.run(&["mdns", "services"]).await?;
        Ok(parse_mdns_services(&out))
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

/// Discovered mDNS ADB endpoint reported by `adb mdns services`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub name: String,
    pub service_type: String,
    pub address: String,
}

impl MdnsService {
    pub fn is_pairing(&self) -> bool {
        self.service_type.contains("_adb-tls-pairing")
    }
}

/// Parse stdout of `adb mdns services`.
pub fn parse_mdns_services(output: &str) -> Vec<MdnsService> {
    let mut list = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of discovered") {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(name), Some(service_type), Some(address)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        list.push(MdnsService {
            name: name.to_string(),
            service_type: service_type.to_string(),
            address: address.to_string(),
        });
    }
    list
}

/// Extract the preferred local IPv4 address from Android `ip route` output.
pub fn parse_ip_from_route(output: &str) -> Option<String> {
    let mut fallback = None;
    for line in output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(src_idx) = tokens.iter().position(|&t| t == "src") else {
            continue;
        };
        let Some(&ip) = tokens.get(src_idx + 1) else {
            continue;
        };
        if !is_ipv4(ip) || ip.starts_with("127.") {
            continue;
        }
        if line.contains("wlan") {
            return Some(ip.to_string());
        }
        if fallback.is_none() {
            fallback = Some(ip.to_string());
        }
    }
    fallback
}

/// Extract the first non-loopback IPv4 address from `ip -f inet addr show` output.
pub fn parse_ip_from_addr(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("inet ") else {
            continue;
        };
        let Some(ip_cidr) = rest.split_whitespace().next() else {
            continue;
        };
        let ip = ip_cidr.split('/').next().unwrap_or(ip_cidr);
        if is_ipv4(ip) && !ip.starts_with("127.") {
            return Some(ip.to_string());
        }
    }
    None
}

fn is_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wlan_ip_from_ip_route() {
        let sample = "\
10.0.0.0/24 dev rmnet_data0 proto kernel scope link src 10.0.0.15
192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.42
";
        assert_eq!(parse_ip_from_route(sample).as_deref(), Some("192.168.1.42"));
    }

    #[test]
    fn parses_fallback_ip_from_ip_route() {
        let sample = "192.168.43.0/24 dev swlan0 proto kernel scope link src 192.168.43.10\n";
        assert_eq!(
            parse_ip_from_route(sample).as_deref(),
            Some("192.168.43.10")
        );
    }

    #[test]
    fn parses_ip_from_inet_addr() {
        let sample = "\
9: wlan0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet 192.168.0.108/24 brd 192.168.0.255 scope global wlan0
";
        assert_eq!(parse_ip_from_addr(sample).as_deref(), Some("192.168.0.108"));
    }

    #[test]
    fn parses_mdns_services_output() {
        let sample = "\
List of discovered mdns services
adb-66300DLKX00262-LxCidS\t_adb._tcp\t10.42.0.126:5555
studio-abc123\t_adb-tls-pairing._tcp\t10.42.0.126:37123
";
        let services = parse_mdns_services(sample);
        assert_eq!(services.len(), 2);
        assert!(!services[0].is_pairing());
        assert_eq!(services[0].address, "10.42.0.126:5555");
        assert!(services[1].is_pairing());
        assert_eq!(services[1].name, "studio-abc123");
    }
}
