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
}
