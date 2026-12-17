use std::fs;
use std::process::Command;
use std::sync::OnceLock;

use crate::render::FBINK_BIN;

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub device_id: Option<u32>,
    pub device_name: String,
    pub touch_path: String,
    pub keys_path: String,
    pub touch_mirror_x: bool,
    pub touch_mirror_y: bool,
    pub touch_swap_axes: bool,
}

static INFO: OnceLock<DeviceInfo> = OnceLock::new();

pub fn info() -> &'static DeviceInfo {
    INFO.get_or_init(detect)
}

fn read_device_id_from_version() -> Option<u32> {
    let raw = fs::read_to_string("/mnt/onboard/.kobo/version").ok()?;
    let last = raw.trim().rsplit(',').next()?;
    let tail = last.rsplit('-').next()?;
    let trimmed = tail.trim_start_matches('0');
    if trimmed.is_empty() {
        Some(0)
    } else {
        trimmed.parse::<u32>().ok()
    }
}

fn scan_input_devices() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for i in 0..16 {
        let path = format!("/sys/class/input/event{}/device/name", i);
        if let Ok(name) = fs::read_to_string(&path) {
            out.push((format!("/dev/input/event{}", i), name.trim().to_string()));
        }
    }
    out
}

fn detect() -> DeviceInfo {
    let mut device_id = None;
    let mut device_name = String::new();
    let mut touch_mirror_x = None;
    let mut touch_mirror_y = None;
    let mut touch_swap_axes = None;

    if let Ok(out) = Command::new(FBINK_BIN).arg("-e").output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for token in text.split(';') {
            if let Some((k, v)) = token.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('\'');
                match key {
                    "deviceId" => device_id = val.parse::<u32>().ok(),
                    "deviceName" => device_name = val.to_string(),
                    "touchMirrorX" => touch_mirror_x = val.parse::<u32>().ok().map(|n| n != 0),
                    "touchMirrorY" => touch_mirror_y = val.parse::<u32>().ok().map(|n| n != 0),
                    "touchSwapAxes" => touch_swap_axes = val.parse::<u32>().ok().map(|n| n != 0),
                    _ => {}
                }
            }
        }
    }
    if device_id.is_none() {
        device_id = read_device_id_from_version();
    }

    // Fallbacks per known Kobo model.
    let (fallback_mirror_x, fallback_mirror_y) = match device_id {
        Some(390) => (false, true), // Kobo Libra Colour (Monza)
        _ => (true, false),         // Kobo Nia / most classic Kobo touch panels
    };
    let touch_mirror_x = touch_mirror_x.unwrap_or(fallback_mirror_x);
    let touch_mirror_y = touch_mirror_y.unwrap_or(fallback_mirror_y);
    let touch_swap_axes = touch_swap_axes.unwrap_or(true);

    let inputs = scan_input_devices();
    let mut touch_path = None;
    let mut keys_path = None;
    for (path, name) in &inputs {
        let lower = name.to_ascii_lowercase();
        if touch_path.is_none() && lower.contains("touch") {
            touch_path = Some(path.clone());
        }
    }
    for (path, name) in &inputs {
        let lower = name.to_ascii_lowercase();
        if lower.contains("pwrkey") || lower.contains("power") {
            keys_path = Some(path.clone());
            break;
        }
    }
    if keys_path.is_none() {
        for (path, name) in &inputs {
            if name.eq_ignore_ascii_case("gpio-keys") {
                keys_path = Some(path.clone());
                break;
            }
        }
    }
    if device_name.is_empty() {
        device_name = match device_id {
            Some(390) => "Kobo Libra Colour".to_string(),
            Some(382) => "Kobo Nia".to_string(),
            _ => "Kobo".to_string(),
        };
    }

    DeviceInfo {
        device_id,
        device_name,
        touch_path: touch_path.unwrap_or_else(|| "/dev/input/event1".to_string()),
        keys_path: keys_path.unwrap_or_else(|| "/dev/input/event0".to_string()),
        touch_mirror_x,
        touch_mirror_y,
        touch_swap_axes,
    }
}
