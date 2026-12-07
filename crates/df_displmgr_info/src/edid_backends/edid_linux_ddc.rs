// edid_linux_ddc.rs
use crate::edid_trait::EdidControl;
use crate::edid_types::{
    AudioMuteState, DeepDdcStats, InputSource, MonitorCapabilities, PowerState,
};
use crate::error::EdidError;
use std::collections::HashMap;
use std::process::Command;
use std::{thread, time::Duration};

/// Reads EDID data and live DDC/CI telemetry on Linux by delegating to the
/// `ddcutil` userspace tool, targeted at a specific I2C bus.
pub struct LinuxDdcBackend {
    /// Targeted I2C bus number (e.g. `4` for `/dev/i2c-4`); `None` makes the
    /// backend scan for the first DDC-capable bus via `ddcutil detect`.
    pub bus_id: Option<u32>,
}

impl EdidControl for LinuxDdcBackend {
    fn get_edid_raw(&self) -> Result<Vec<u8>, EdidError> {
        // If no bus ID is provided, attempt to scan for the first available bus using ddcutil
        let target_bus = match self.bus_id {
            Some(id) => id.to_string(),
            None => self.find_first_ddc_bus()?,
        };

        // DDC is prone to failure: 3 attempts with increasing delay
        for attempt in 0..3 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(200 * attempt));
            }

            let output = Command::new("ddcutil")
                .args(["-b", &target_bus, "getedid", "--hex", "--noverify"])
                .output();

            if let Ok(out) = output {
                if out.status.success() {
                    let raw = self.parse_hex(&String::from_utf8_lossy(&out.stdout));
                    if raw.len() >= 128 {
                        return Ok(raw);
                    }
                }
            }
        }

        Err(EdidError::CommunicationFailed)
    }
}

impl LinuxDdcBackend {
    fn find_first_ddc_bus(&self) -> Result<String, EdidError> {
        let out = Command::new("ddcutil")
            .arg("detect")
            .output()
            .map_err(|_| EdidError::BackendNotAvailable)?;
        let stdout = String::from_utf8_lossy(&out.stdout);

        // Search for pattern "I2C bus: /dev/i2c-X"
        for line in stdout.lines() {
            if line.contains("I2C bus:") {
                if let Some(bus) = line.split('-').next_back() {
                    return Ok(bus.trim().to_string());
                }
            }
        }
        Err(EdidError::NotFound)
    }

    fn parse_hex(&self, hex_str: &str) -> Vec<u8> {
        let mut raw = Vec::new();
        // Extract hex characters and ignore metadata/headers in ddcutil output
        for word in hex_str.split_whitespace() {
            if word.len() == 2 && word.chars().all(|c| c.is_ascii_hexdigit()) {
                if let Ok(byte) = u8::from_str_radix(word, 16) {
                    raw.push(byte);
                }
            }
        }
        raw
    }
}

impl LinuxDdcBackend {
    /// Builds a map from DRM connector names (e.g. `card0-HDMI-A-1`) to their
    /// dedicated I2C bus number, based on `ddcutil detect --edid`.
    ///
    /// Each monitor section of the `ddcutil` output is matched against the
    /// raw EDID blobs exposed in `/sys/class/drm/*/edid`, which keeps
    /// multi-monitor setups correct: every connector is later queried on
    /// *its own* bus. If `ddcutil` is unavailable or reports nothing, an
    /// empty map is returned and callers fall back to the first
    /// DDC-capable bus.
    pub fn detect_connector_bus_map() -> HashMap<String, u32> {
        // Collect the sysfs side of the matching table first.
        let mut sysfs_edids: Vec<(String, Vec<u8>)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm/") {
            for entry in entries.flatten() {
                let mut data = match std::fs::read(entry.path().join("edid")) {
                    Ok(data) if data.len() >= 128 => data,
                    _ => continue,
                };
                data.truncate(128);
                let connector = entry.file_name().to_string_lossy().into_owned();
                sysfs_edids.push((connector, data));
            }
        }

        let mut map = HashMap::new();
        let Ok(out) = Command::new("ddcutil").args(["detect", "--edid"]).output() else {
            return map;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);

        let mut section_edid: Vec<u8> = Vec::new();
        let mut section_bus: Option<u32> = None;
        for line in stdout.lines() {
            if line.starts_with("Display ") {
                Self::flush_section(&mut map, &sysfs_edids, &section_edid, section_bus);
                section_edid.clear();
                section_bus = None;
            } else if line.contains("I2C bus:") {
                section_bus = line
                    .rsplit('-')
                    .next()
                    .and_then(|tail| tail.trim().parse().ok());
            } else if line.len() > 2
                && line
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || c.is_whitespace())
            {
                // Hex payload lines of the EDID dump inside a section.
                section_edid.extend(Self::extract_hex_bytes(line));
            }
        }
        Self::flush_section(&mut map, &sysfs_edids, &section_edid, section_bus);
        map
    }

    /// Matches one parsed `ddcutil` section against the sysfs EDIDs.
    fn flush_section(
        map: &mut HashMap<String, u32>,
        sysfs_edids: &[(String, Vec<u8>)],
        section_edid: &[u8],
        section_bus: Option<u32>,
    ) {
        let Some(bus) = section_bus else { return };
        if section_edid.len() < 128 {
            return;
        }
        for (connector, sysfs_edid) in sysfs_edids {
            let prefix = sysfs_edid.len().min(section_edid.len());
            if sysfs_edid[..prefix] == section_edid[..prefix] {
                map.insert(connector.clone(), bus);
            }
        }
    }

    /// Extracts all two-character hex tokens from a line.
    fn extract_hex_bytes(line: &str) -> Vec<u8> {
        line.split_whitespace()
            .filter(|tok| tok.len() == 2 && tok.chars().all(|c| c.is_ascii_hexdigit()))
            .filter_map(|tok| u8::from_str_radix(tok, 16).ok())
            .collect()
    }

    /// Queries live DDC/CI telemetry (`DeepDdcStats`) for the configured bus.
    ///
    /// Reads the common color and audio controls through `ddcutil getvcp`;
    /// statistics that cannot be read stay `None`/`Unknown`. Errors are mapped
    /// to [`EdidError`] variants and callers commonly absorb them via `.ok()`.
    pub fn query_hardware_stats(&self) -> Result<DeepDdcStats, EdidError> {
        let target_bus = match self.bus_id {
            Some(id) => id.to_string(),
            None => self.find_first_ddc_bus()?,
        };

        let read_vcp = |code: &str| -> Option<(u32, u32)> {
            let out = Command::new("ddcutil")
                .args(["-b", &target_bus, "getvcp", code])
                .output()
                .ok()?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            stdout.lines().find_map(parse_vcp_line)
        };

        let brightness = read_vcp("10");
        let contrast = read_vcp("12");
        let volume = read_vcp("62");
        let input = read_vcp("60");
        let power = read_vcp("D6");
        let mute = read_vcp("8D");
        let red = read_vcp("16");
        let green = read_vcp("18");
        let blue = read_vcp("1A");

        if brightness.is_none() && contrast.is_none() && input.is_none() && power.is_none() {
            return Err(EdidError::CommunicationFailed);
        }

        Ok(DeepDdcStats {
            core_caps: MonitorCapabilities {
                brightness: brightness.map(|(c, _)| c).unwrap_or(0),
                brightness_min: 0,
                brightness_max: brightness.map(|(_, m)| m).unwrap_or(0),
                contrast: contrast.map(|(c, _)| c).unwrap_or(0),
                contrast_min: 0,
                contrast_max: contrast.map(|(_, m)| m).unwrap_or(0),
            },
            input_source: input
                .map(|(code, _)| input_source_from_code(code))
                .unwrap_or(InputSource::Unknown),
            power_state: power
                .map(|(code, _)| power_state_from_code(code))
                .unwrap_or_default(),
            volume,
            audio_mute: match mute.map(|(code, _)| code) {
                Some(0x01) => AudioMuteState::Muted,
                Some(0x02) => AudioMuteState::Unmuted,
                _ => AudioMuteState::Unknown,
            },
            color_gains: match (red, green, blue) {
                (Some((r, _)), Some((g, _)), Some((b, _))) => Some((r, g, b)),
                _ => None,
            },
            horizontal_freq_hz: None,
            vertical_freq_centihz: None,
            operating_hours: None,
            osd_language_code: None,
            panel_type_code: None,
        })
    }
}

/// Extracts the first `(current, max)` pair from a `ddcutil getvcp` line.
///
/// Supports the modern compact form (`... VALUE=58, MAX=100`) as well as the
/// legacy verbose form (`current value = 58, max value = 100`).
fn parse_vcp_line(line: &str) -> Option<(u32, u32)> {
    let first_number_after = |marker: &str| -> Option<u32> {
        let (_, tail) = line.split_once(marker)?;
        let digits: String = tail
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse().ok()
    };

    if let (Some(current), Some(max)) = (first_number_after("VALUE="), first_number_after("MAX=")) {
        return Some((current, max));
    }
    let current = first_number_after("current value")?;
    let max = first_number_after("max value")?;
    Some((current, max))
}

/// Maps a raw VCP 0x60 value to an `InputSource`.
fn input_source_from_code(code: u32) -> InputSource {
    match code {
        0x01 => InputSource::AnalogVga,
        0x03 => InputSource::Dvi,
        0x05 => InputSource::Composite,
        0x06 => InputSource::SVideo,
        0x0F => InputSource::DisplayPort1,
        0x10 => InputSource::DisplayPort2,
        0x11 => InputSource::Hdmi1,
        0x12 => InputSource::Hdmi2,
        0x13 => InputSource::UsbC,
        _ => InputSource::Unknown,
    }
}

/// Maps a raw VCP 0xD6 value to a `PowerState`.
fn power_state_from_code(code: u32) -> PowerState {
    match code {
        0x02 => PowerState::Standby,
        0x03 => PowerState::Suspend,
        0x04 => PowerState::Off,
        _ => PowerState::On,
    }
}
