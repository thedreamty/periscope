/// Connection state reported by `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    Online,
    Unauthorized,
    NoPermissions,
    Offline,
    Other(String),
}

impl DeviceState {
    pub fn from_raw(raw: &str) -> Self {
        match raw {
            "device" => Self::Online,
            "unauthorized" => Self::Unauthorized,
            "no" | "no_permissions" => Self::NoPermissions,
            "offline" => Self::Offline,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self, Self::Online)
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Online => "Ready",
            Self::Unauthorized => "Unauthorized",
            Self::NoPermissions => "No permissions",
            Self::Offline => "Offline",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Metadata about a discovered Android device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: DeviceState,
    pub model: Option<String>,
    pub product: Option<String>,
    pub transport_id: Option<String>,
    pub is_wireless: bool,
}

impl Device {
    /// Human-friendly title for UI rows.
    pub fn display_name(&self) -> String {
        if let Some(model) = &self.model {
            model.replace('_', " ")
        } else if let Some(product) = &self.product {
            product.replace('_', " ")
        } else {
            self.serial.clone()
        }
    }

    /// Return which wireless mechanism this entry uses, if wireless.
    pub fn wireless_kind(&self) -> Option<WirelessKind> {
        if self.serial.contains("_adb-tls-connect") {
            Some(WirelessKind::MdnsTls)
        } else if self.serial.contains(':') {
            Some(WirelessKind::TcpIp)
        } else {
            None
        }
    }

    /// Best-effort hardware serial extracted from the ADB serial string itself.
    pub fn inferred_hw_serial(&self) -> Option<String> {
        if !self.is_wireless && !self.serial.is_empty() && !self.serial.starts_with("???") {
            return Some(self.serial.clone());
        }
        // Android 11+ wireless debugging names look like:
        // `adb-66300DLKX00262-LxCidS._adb-tls-connect._tcp`
        if let Some(rest) = self.serial.strip_prefix("adb-") {
            if let Some((before_dot, _)) = rest.split_once("._adb-tls-connect") {
                if let Some((serial_part, _suffix)) = before_dot.rsplit_once('-') {
                    if !serial_part.is_empty() {
                        return Some(serial_part.to_string());
                    }
                }
            }
        }
        None
    }

    /// Parse the stdout of `adb devices -l`.
    pub fn parse_devices_output(output: &str) -> Vec<Self> {
        let mut devices = Vec::new();
        for line in output.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("List of devices attached")
                || trimmed.starts_with('*')
            {
                continue;
            }

            let mut parts = trimmed.split_whitespace();
            let Some(serial) = parts.next() else {
                continue;
            };
            let Some(raw_state) = parts.next() else {
                continue;
            };
            let state = if raw_state == "no" && parts.clone().next() == Some("permissions") {
                parts.next();
                DeviceState::NoPermissions
            } else {
                DeviceState::from_raw(raw_state)
            };

            let mut model = None;
            let mut product = None;
            let mut transport_id = None;

            for field in parts {
                if let Some(val) = field.strip_prefix("model:") {
                    model = Some(val.to_string());
                } else if let Some(val) = field.strip_prefix("product:") {
                    product = Some(val.to_string());
                } else if let Some(val) = field.strip_prefix("transport_id:") {
                    transport_id = Some(val.to_string());
                }
            }

            let is_wireless = serial.contains(':') || serial.contains("_adb-tls-connect");

            devices.push(Self {
                serial: serial.to_string(),
                state,
                model,
                product,
                transport_id,
                is_wireless,
            });
        }
        devices
    }
}

/// Wireless ADB transport kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessKind {
    TcpIp,
    MdnsTls,
}

/// One physical Android device with its best available USB and Wi-Fi transports merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceGroup {
    pub key: String,
    pub display_name: String,
    pub usb: Option<Device>,
    pub wifi: Option<Device>,
}

impl DeviceGroup {
    /// Preferred transport to open by default (online USB > online Wi-Fi > any USB > any Wi-Fi).
    pub fn preferred(&self) -> Option<&Device> {
        if let Some(u) = &self.usb {
            if u.state.is_online() {
                return Some(u);
            }
        }
        if let Some(w) = &self.wifi {
            if w.state.is_online() {
                return Some(w);
            }
        }
        self.usb.as_ref().or(self.wifi.as_ref())
    }

    pub fn is_online(&self) -> bool {
        self.usb.as_ref().is_some_and(|d| d.state.is_online())
            || self.wifi.as_ref().is_some_and(|d| d.state.is_online())
    }
}

fn state_rank(state: &DeviceState) -> u8 {
    match state {
        DeviceState::Online => 3,
        DeviceState::Unauthorized | DeviceState::NoPermissions => 2,
        DeviceState::Offline => 1,
        DeviceState::Other(_) => 0,
    }
}

fn prefer_wifi<'a>(current: Option<&'a Device>, candidate: &'a Device) -> &'a Device {
    let Some(cur) = current else {
        return candidate;
    };
    let cur_rank = state_rank(&cur.state);
    let cand_rank = state_rank(&candidate.state);
    if cand_rank != cur_rank {
        return if cand_rank > cur_rank { candidate } else { cur };
    }
    // When both Wi-Fi entries have the same state, prefer explicit host:port TCP/IP
    // over ephemeral mDNS TLS ports (more stable across reconnects).
    match (cur.wireless_kind(), candidate.wireless_kind()) {
        (Some(WirelessKind::MdnsTls), Some(WirelessKind::TcpIp)) => candidate,
        _ => cur,
    }
}

fn prefer_usb<'a>(current: Option<&'a Device>, candidate: &'a Device) -> &'a Device {
    let Some(cur) = current else {
        return candidate;
    };
    if state_rank(&candidate.state) > state_rank(&cur.state) {
        candidate
    } else {
        cur
    }
}

/// Merge multiple ADB entries belonging to the same physical phone into one `DeviceGroup`.
///
/// `hw_serials` maps an ADB transport serial (e.g. `192.168.1.42:5555`) to its `ro.serialno`.
pub fn group_devices(
    devices: &[Device],
    hw_serials: &std::collections::HashMap<String, String>,
) -> Vec<DeviceGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut map: std::collections::HashMap<String, (Option<Device>, Option<Device>)> =
        std::collections::HashMap::new();

    for dev in devices {
        let key = hw_serials
            .get(&dev.serial)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .or_else(|| dev.inferred_hw_serial())
            .unwrap_or_else(|| dev.serial.clone());

        let entry = map.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            (None, None)
        });

        if dev.is_wireless {
            let best = prefer_wifi(entry.1.as_ref(), dev).clone();
            entry.1 = Some(best);
        } else {
            let best = prefer_usb(entry.0.as_ref(), dev).clone();
            entry.0 = Some(best);
        }
    }

    order
        .into_iter()
        .filter_map(|key| {
            let (usb, wifi) = map.remove(&key)?;
            // Pick the nicest human-readable name from either transport.
            let display_name = [&usb, &wifi]
                .into_iter()
                .flatten()
                .find(|d| d.model.is_some() || d.product.is_some())
                .map(Device::display_name)
                .or_else(|| usb.as_ref().or(wifi.as_ref()).map(Device::display_name))
                .unwrap_or_else(|| key.clone());
            Some(DeviceGroup {
                key,
                display_name,
                usb,
                wifi,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_and_wireless_devices() {
        let sample = "\
* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
1A2B3C4D5E\tdevice usb:1-2 product:tokay model:Pixel_9 device:tokay transport_id:1
192.168.1.42:5555\tunauthorized transport_id:2
adb-XYZ._adb-tls-connect._tcp\toffline product:dm3q model:SM_S918B transport_id:3
";
        let devices = Device::parse_devices_output(sample);
        assert_eq!(devices.len(), 3);

        assert_eq!(devices[0].serial, "1A2B3C4D5E");
        assert!(devices[0].state.is_online());
        assert_eq!(devices[0].display_name(), "Pixel 9");
        assert!(!devices[0].is_wireless);

        assert_eq!(devices[1].state, DeviceState::Unauthorized);
        assert!(devices[1].is_wireless);
        assert_eq!(devices[1].display_name(), "192.168.1.42:5555");

        assert_eq!(devices[2].state, DeviceState::Offline);
        assert!(devices[2].is_wireless);
        assert_eq!(devices[2].display_name(), "SM S918B");
    }

    #[test]
    fn parses_no_permissions_state() {
        let sample = "????????????\tno permissions (missing udev rules?) usb:1-3 transport_id:4\n";
        let devices = Device::parse_devices_output(sample);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].state, DeviceState::NoPermissions);
        assert!(!devices[0].is_wireless);
    }

    #[test]
    fn groups_usb_tcpip_and_mdns_into_single_phone() {
        let sample = "\
List of devices attached
66300DLKX00262\tdevice usb:1-2 product:tokay model:Pixel_9_Pro transport_id:1
192.168.1.42:5555\tdevice product:tokay model:Pixel_9_Pro transport_id:2
adb-66300DLKX00262-LxCidS._adb-tls-connect._tcp\tdevice product:tokay model:Pixel_9_Pro transport_id:3
";
        let devices = Device::parse_devices_output(sample);
        let mut hw = std::collections::HashMap::new();
        hw.insert("192.168.1.42:5555".into(), "66300DLKX00262".into());

        let groups = group_devices(&devices, &hw);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g.key, "66300DLKX00262");
        assert_eq!(g.display_name, "Pixel 9 Pro");
        assert_eq!(g.usb.as_ref().unwrap().serial, "66300DLKX00262");
        // Collapses two online Wi-Fi entries into one, preferring TCP/IP host:port.
        assert_eq!(g.wifi.as_ref().unwrap().serial, "192.168.1.42:5555");
        assert_eq!(g.preferred().unwrap().serial, "66300DLKX00262");
    }

    #[test]
    fn prefers_online_wifi_over_offline_and_separates_phones() {
        let sample = "\
List of devices attached
192.168.1.42:5555\toffline transport_id:1
adb-66300DLKX00262-LxCidS._adb-tls-connect._tcp\tdevice model:Pixel_9 transport_id:2
OTHER999\tdevice model:Galaxy_S24 transport_id:3
";
        let devices = Device::parse_devices_output(sample);
        let mut hw = std::collections::HashMap::new();
        hw.insert("192.168.1.42:5555".into(), "66300DLKX00262".into());

        let groups = group_devices(&devices, &hw);
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0].wifi.as_ref().unwrap().serial,
            "adb-66300DLKX00262-LxCidS._adb-tls-connect._tcp"
        );
        assert_eq!(groups[1].key, "OTHER999");
    }
}
