use crate::render::{PartialWave, FBINK_BIN};
use gif::{ColorOutput, DecodeOptions, DisposalMethod};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

/// Folder where users can drop their own `.gif` files (via USB / SSH / KOReader file transfer).
pub const GIF_DIR: &str = "/mnt/onboard/.adds/alpine/gifs";
/// Inner display area of the GIF card on the work dashboard (logical coordinates).
pub const GIF_INNER_MAX_W: u32 = 690;
pub const GIF_INNER_MAX_H: u32 = 482;

const MAX_SOURCE_SIDE: u32 = 2048;
const MAX_GIF_FILE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_OUTPUT_FRAMES: usize = 300;
const MAX_FRAME_MEM_BYTES: usize = 24 * 1024 * 1024;

/// 32x32 Void-and-Cluster Blue Noise rank table (values 0..=255) for organic,
/// grid-free, temporally stable 1-bit dithering on E-Ink A2 displays.
#[rustfmt::skip]
const BLUE_NOISE_32: [[u8; 32]; 32] = [
    [ 85, 240,  28,  78, 164,  22, 204, 160, 113, 183, 218, 155, 241,  32, 114, 221, 190, 129,  70, 217, 146, 195, 239,   7, 158,  27, 119,  42, 100,  25, 122, 220],
    [150, 175, 103, 224,  52, 123, 231,  61,  40, 133,  24,  51, 121, 181,  88, 161,  60, 102, 166,  13, 110,  36,  77, 124, 225,  83, 206, 154, 235,  67, 162,  38],
    [ 62,  14, 202, 143, 190,   1, 148,  99, 195, 254,  91, 190, 232,  73,  17, 249,  28, 197, 243,  86, 230, 136, 211,  50, 185, 138,  63,   0, 184,  93, 248, 191],
    [129, 244,  71,  34,  93, 249,  75, 216,  11, 163,  65, 147,   6, 135, 202, 107, 140,  44, 152,  56, 178,  18, 165,  97,  15, 253, 104, 227,  45, 141,  11, 105],
    [ 46, 158, 112, 216, 132, 169,  46, 180, 120,  37, 207, 105, 221,  46, 165, 226,  75, 213,   7, 126, 204,  67, 243, 148, 204,  36, 159, 124, 200,  72, 223, 206],
    [ 80, 226,   5, 180,  59,  23, 110, 242,  83, 138, 237,  25, 173,  93,  63,  19, 120, 185,  92, 254, 110,  41,  86, 120,  60, 181,  79,  23, 167, 113,  32, 172],
    [ 21, 191, 138,  84, 233, 206, 155,  15, 196,  56, 183,  81, 122, 252, 194, 155, 238,  52, 171,  24, 154, 189, 228,   4, 218, 101, 241, 209,  54, 250, 146,  97],
    [124,  55, 253,  37, 103, 141,  69, 228, 100, 160,   2, 215,  36, 137,  11, 102,  34, 143, 229,  81, 210,  30, 140, 172,  44, 129,  14, 144,  89,   4, 186, 232],
    [157, 210, 115, 175,  13, 186,  47, 127,  32, 248, 115, 152,  67, 176, 220,  77, 201, 113,   2, 132,  54, 106,  71, 250, 156, 194,  70, 176, 219, 134,  65,  41],
    [ 90,   8,  72, 147, 237,  90, 220, 165, 202,  88,  51, 234, 199, 109,  48, 246, 166,  64, 212, 161, 245, 186,  13, 115,  88,  30, 212, 104,  20, 238, 111, 205],
    [247, 167, 222,  53, 198,  29, 109,   7,  74, 176, 135,  27,  92,   8, 149, 126,  17, 189,  96,  32,  87, 126, 225, 199,  57, 230, 125,  52, 160,  80, 174,  28],
    [141, 108,  20, 126,  79, 137, 252, 153, 215,  18, 226, 187, 162, 238, 213,  85,  41, 232, 140, 219, 179,  48,  24, 166, 143,   1, 184, 255,  35, 198, 127,  58],
    [183,  39, 192, 244, 168,  43, 188,  59, 121, 101,  43,  66, 122,  33,  57, 185, 159, 113,  61,  10,  76, 207, 134,  67, 236, 107,  76, 147,  98, 223,   7, 235],
    [ 97, 217,  61,  89,   0, 229,  95,  26, 240, 197, 151, 251,  82, 208, 142,  99, 255,  27, 174, 242, 149, 109, 252,  96,  30, 171, 209,  16,  60, 119, 154,  75],
    [ 16, 132, 158, 117, 205, 150, 125, 175,  70, 137,  12, 171, 106,   4, 192,  20,  73, 204, 130,  94,  38, 164,   6, 187, 218,  46, 131, 241, 193, 174,  45, 208],
    [177, 239,  25, 222,  49,  74,  19, 218,  39,  90, 233,  53, 216, 128, 229, 167, 122,  48, 225,  69, 195, 227,  59,  84, 151, 116,  69, 159,  29,  84, 251, 112],
    [ 68,  42,  85, 170, 103, 196, 237, 158, 188, 119, 203,  31, 156,  65,  40,  86, 240, 152,   0, 179,  26, 117, 142,  19, 246, 200,  10,  94, 214, 138,   2, 152],
    [231, 193, 142, 255,   9, 131,  44, 101,   3, 144,  77, 177,  99, 248, 183, 112,  18, 201, 100, 139, 211,  88, 235, 172, 101,  41, 181, 233, 114,  39, 202,  95],
    [127,  16, 115,  55, 185, 151,  80, 247,  62, 214, 242,  22, 133,   9, 145, 210,  57, 171,  74, 251,  53, 162,  33,  64, 221, 125,  72, 164,  54, 245, 182,  58],
    [215, 168, 207,  76, 234,  29, 199, 116, 168,  35, 107,  56, 197, 223,  70,  30, 228, 123,  37, 114,  10, 203, 134, 192,   3, 150, 209,  21, 135,  82, 156,  27],
    [ 87,  40, 102,  12, 161,  94, 224,  16, 130, 191, 148, 229,  84, 117, 169,  95, 140, 189, 236, 159, 220,  78, 106, 249,  91,  52, 237, 102, 199,   9, 116, 236],
    [133, 245, 145, 221, 128,  64, 175,  49, 211,  68,   6, 163,  37, 187,  49, 253,   5,  82,  26,  62, 130,  17, 179,  39, 166, 118, 182,  35, 145, 226, 178,  66],
    [  5, 173,  55, 193,  38, 248, 110, 146,  87, 252,  98, 123, 240,  14, 151, 206, 109, 165, 210,  98, 187, 227, 147,  68, 231,  17,  78, 254,  64,  97,  44, 196],
    [212,  78, 118,  23,  90, 184,   1, 230,  26, 170, 201,  58, 214,  80, 129,  60, 232,  36, 145, 243,  45,  86,  28, 198, 136, 214, 160, 121, 205,  24, 161, 107],
    [ 31, 149, 234, 203, 156, 136,  77, 196, 116,  42, 135,  22, 174, 105, 194,  18, 178,  74, 118,   1, 173, 123, 245, 112,  49,  96,   5,  53, 176, 231, 137, 249],
    [189, 100,  15,  63, 241,  43, 215,  57, 154, 239,  83, 224, 153,  43, 246,  92, 136, 222, 197,  59, 155, 211,  72,  20, 168, 194, 244, 131,  89,  12,  81,  50],
    [ 71, 224, 131, 179, 106,  12, 124, 177,  93,   8, 190, 114,  68,   3, 217, 163,  50,  23, 104, 255,  91,  14, 188, 148, 225,  79,  31, 153, 223, 186, 117, 157],
    [  2, 169,  47, 217,  81, 163, 250,  31, 222, 139,  51, 253, 182, 141, 118,  73, 239, 153, 182,  35, 139, 230,  45,  99, 125,  56, 178, 108,  65,  42, 242, 208],
    [ 91, 254, 119,  25, 200, 134,  69, 103, 198,  75, 164,  21,  89, 209,  34, 193,  15, 127,  82, 201,  63, 111, 173, 250,   3, 205, 236,  22, 212, 149,  19, 132],
    [ 34,  66, 157,  98, 233,  40, 188,  11, 121, 235,  38, 111, 228,  58, 167, 105, 213,  54, 227,   9, 157, 208,  76,  33, 144,  94, 162, 128,  87, 192, 104, 181],
    [146, 213, 195,   8,  62, 143, 219, 170,  55, 144, 207, 177, 133,  13, 247,  83, 142, 172,  96, 120, 246,  21, 130, 219, 191,  47,  73,  10, 251,  48,  71, 234],
    [111,  50, 128, 180, 247, 108,  85,  29, 244,  79,   4,  95,  66, 200, 150,  47,   0, 238,  33, 184,  51,  92, 169,  61, 108, 243, 180, 216, 139, 170, 203,   6],
];

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GifDisplayMode {
    /// 32x32 Blue-Noise ordered dithering + unsharp sharpening + E-Ink tone curve at A2 speed.
    #[default]
    Dither,
    /// 16-level E-Ink grayscale (or Kaleido color on color panels) using GL16 partial refresh.
    Quality,
    /// High-contrast 1-bit threshold + unsharp sharpening at A2 speed (for pure B&W line art).
    Crisp,
}

impl GifDisplayMode {
    pub fn label(self, has_color: bool) -> &'static str {
        match self {
            GifDisplayMode::Dither => "智能网点",
            GifDisplayMode::Quality => {
                if has_color {
                    "高清彩色"
                } else {
                    "高清灰阶"
                }
            }
            GifDisplayMode::Crisp => "锐利黑白",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GifFileInfo {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct GifDeviceProfile {
    /// Maximum animation frame rate this device can sustain with its fastest partial waveform (A2).
    pub max_fps: u32,
    /// Minimum safe A2 frame interval in milliseconds for this panel/EPDC.
    pub min_interval_ms: u64,
    /// Sustainable frame rate for grayscale/color partial refresh (GL16).
    pub quality_fps: u32,
    /// Minimum safe GL16 frame interval in milliseconds.
    pub quality_interval_ms: u64,
    /// Human readable waveform name shown in settings.
    pub waveform: &'static str,
    pub device_name: String,
    pub product: String,
    pub has_color: bool,
}

fn kobo_product_id(version: &str) -> Option<u32> {
    let last = version.trim().rsplit(',').next()?;
    let tail = last.rsplit('-').next()?;
    let trimmed = tail.trim_start_matches('0');
    if trimmed.is_empty() {
        Some(0)
    } else {
        trimmed.parse::<u32>().ok()
    }
}

#[derive(Debug, Clone)]
struct FbinkCaps {
    device_id: Option<u32>,
    device_name: String,
    is_mtk: bool,
    is_sunxi: bool,
    has_color: bool,
}

fn probe_fbink_caps() -> &'static FbinkCaps {
    static CAPS: OnceLock<FbinkCaps> = OnceLock::new();
    CAPS.get_or_init(|| {
        let mut caps = FbinkCaps {
            device_id: None,
            device_name: String::new(),
            is_mtk: false,
            is_sunxi: false,
            has_color: false,
        };
        if let Ok(out) = Command::new(FBINK_BIN).arg("-e").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for token in text.split(';') {
                if let Some((k, v)) = token.split_once('=') {
                    let key = k.trim();
                    let val = v.trim().trim_matches('\'');
                    match key {
                        "deviceId" => caps.device_id = val.parse::<u32>().ok(),
                        "deviceName" => caps.device_name = val.to_string(),
                        "isMTK" => caps.is_mtk = val.parse::<u32>().unwrap_or(0) != 0,
                        "isSunxi" => caps.is_sunxi = val.parse::<u32>().unwrap_or(0) != 0,
                        "hasColorPanel" => caps.has_color = val.parse::<u32>().unwrap_or(0) != 0,
                        _ => {}
                    }
                }
            }
        }
        caps
    })
}

fn known_kobo_name(product_id: Option<u32>) -> &'static str {
    match product_id {
        Some(376) => "Kobo Clara HD",
        Some(377) => "Kobo Forma",
        Some(382) => "Kobo Nia",
        Some(384) => "Kobo Libra H2O",
        Some(385) => "Kobo Elipsa",
        Some(386) => "Kobo Clara 2E",
        Some(387) => "Kobo Sage",
        Some(388) => "Kobo Libra 2",
        Some(389) => "Kobo Elipsa 2E",
        Some(390) => "Kobo Libra Colour",
        Some(391) => "Kobo Clara Colour",
        Some(393) | Some(395) => "Kobo Clara BW",
        _ => "Kobo",
    }
}

/// Automatically match the per-device GIF playback ceiling across Kobo models.
///
/// - MediaTek (`isMTK=1` / `hwtcon`: Libra Colour 390, Clara Colour 391, Elipsa 2E 389, Clara BW):
///   hardware A2 waveform completes in ~170 ms (~5.8 fps) and GL16 in ~322 ms (~3.1 fps),
///   so 180 ms (~5.5 fps) / 333 ms (3 fps) keeps zero EPDC collision.
/// - Allwinner Sunxi (`isSunxi=1`: Elipsa 385, Sage 387) & newer NXP Mark 7/8
///   (Clara HD 376, Forma 377, Libra H2O 384, Clara 2E 386, Libra 2 388):
///   6 fps (165 ms) A2, 3 fps GL16.
/// - Entry NXP (`Nia` 382): 5 fps (200 ms) A2, 2 fps (560 ms) GL16.
/// - Older/unknown Kobo fallback: conservative 4 fps (250 ms) A2, 2 fps GL16.
pub fn device_profile() -> GifDeviceProfile {
    let product = std::env::var("PRODUCT").unwrap_or_default().to_lowercase();
    let version = fs::read_to_string("/mnt/onboard/.kobo/version").unwrap_or_default();
    let model = fs::read_to_string("/proc/device-tree/model")
        .or_else(|_| fs::read_to_string("/sys/firmware/devicetree/base/model"))
        .unwrap_or_default()
        .to_lowercase();
    let caps = probe_fbink_caps();
    let product_id = caps.device_id.or_else(|| kobo_product_id(&version));

    let is_nia = product.contains("luna") || product_id == Some(382) || model.contains("nia");
    let has_color = caps.has_color
        || product.contains("monza")
        || matches!(product_id, Some(390) | Some(391))
        || model.contains("colour");
    let is_mtk = caps.is_mtk
        || has_color
        || matches!(product_id, Some(389..=395))
        || product.contains("monza")
        || product.contains("condor")
        || product.contains("spa");
    let is_sunxi_or_fast_nxp = caps.is_sunxi
        || matches!(product_id, Some(376 | 377 | 384 | 385 | 386 | 387 | 388))
        || model.contains("libra")
        || model.contains("clara")
        || product.contains("io")
        || product.contains("cadmus")
        || product.contains("goldfinch");

    let device_name = if !caps.device_name.is_empty() {
        caps.device_name.clone()
    } else {
        known_kobo_name(product_id).to_string()
    };

    if is_nia {
        GifDeviceProfile {
            max_fps: 5,
            min_interval_ms: 200,
            quality_fps: 2,
            quality_interval_ms: 560,
            waveform: "A2",
            device_name,
            product: if product.is_empty() { "luna".to_string() } else { product },
            has_color: false,
        }
    } else if is_mtk {
        GifDeviceProfile {
            max_fps: 5,
            min_interval_ms: 180,
            quality_fps: 3,
            quality_interval_ms: 333,
            waveform: "A2",
            device_name,
            product: if product.is_empty() { "mtk".to_string() } else { product },
            has_color,
        }
    } else if is_sunxi_or_fast_nxp {
        GifDeviceProfile {
            max_fps: 6,
            min_interval_ms: 165,
            quality_fps: 3,
            quality_interval_ms: 333,
            waveform: "A2",
            device_name,
            product: if product.is_empty() { "nxp".to_string() } else { product },
            has_color: false,
        }
    } else {
        GifDeviceProfile {
            max_fps: 4,
            min_interval_ms: 250,
            quality_fps: 2,
            quality_interval_ms: 500,
            waveform: "A2",
            device_name,
            product: if product.is_empty() { "kobo".to_string() } else { product },
            has_color: false,
        }
    }
}

pub fn ensure_gif_dir() {
    let _ = fs::create_dir_all(GIF_DIR);
}

pub fn list_gif_files() -> Vec<GifFileInfo> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(GIF_DIR) {
        for entry in rd.flatten() {
            let path = entry.path();
            let is_gif = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("gif"))
                .unwrap_or(false);
            if !is_gif {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(GifFileInfo {
                    name: name.to_string(),
                    size_bytes,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn resolve_gif_path(cfg_path: &str) -> PathBuf {
    let p = Path::new(cfg_path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(GIF_DIR).join(p)
    }
}

pub fn load_for_config(cfg_path: &str) -> (Option<GifPlayer>, Option<String>) {
    load_for_config_with_mode(cfg_path, GifDisplayMode::Dither)
}

pub fn load_for_config_with_mode(
    cfg_path: &str,
    mode: GifDisplayMode,
) -> (Option<GifPlayer>, Option<String>) {
    match GifPlayer::load_for_config_with_mode(cfg_path, mode) {
        Ok(Some(player)) => (Some(player), None),
        Ok(None) => (None, None),
        Err(e) => (None, Some(e)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GifFramePixels {
    /// 1-bit packed pixels, 1 = black, 0 = white, row-major.
    Mono1Bit(Vec<u8>),
    /// 4-bit packed grayscale (0..=15 mapped to 0..=255), 2 pixels per byte, high nibble first.
    Gray4Bit(Vec<u8>),
    /// RGB565 little-endian (2 bytes per pixel) for color E-Ink panels (`has_color == true`).
    Color565(Vec<u8>),
}

impl GifFramePixels {
    pub fn byte_len(&self) -> usize {
        match self {
            Self::Mono1Bit(v) | Self::Gray4Bit(v) | Self::Color565(v) => v.len(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GifFrame {
    pub pixels: GifFramePixels,
    pub hold_ms: u64,
    /// Changed bounding box `(x, y, w, h)` relative to the preceding frame in buffer coords.
    pub dirty: (u32, u32, u32, u32),
}

#[derive(Debug, Clone)]
pub struct GifPlayer {
    pub path: String,
    pub file_name: String,
    /// Decoded pixel buffer width (physical pixels for 1-bit/4-bit, logical for Color565).
    pub width: u32,
    /// Decoded pixel buffer height.
    pub height: u32,
    /// Target logical width on the 758x1024 UI canvas.
    pub logical_width: f32,
    /// Target logical height on the 758x1024 UI canvas.
    pub logical_height: f32,
    pub frames: Vec<GifFrame>,
    pub total_ms: u64,
    pub target_fps: u32,
    pub waveform: &'static str,
    pub mode: GifDisplayMode,
    pub is_quality: bool,
    pub frame_idx: usize,
    pub paused: bool,
    pub next_frame_at: Instant,
    pub frames_shown: u64,
    pub force_full_next: bool,
}

impl GifPlayer {
    #[allow(dead_code)]
    pub fn load_for_config(cfg_path: &str) -> Result<Option<Self>, String> {
        Self::load_for_config_with_mode(cfg_path, GifDisplayMode::Dither)
    }

    pub fn load_for_config_with_mode(
        cfg_path: &str,
        mode: GifDisplayMode,
    ) -> Result<Option<Self>, String> {
        let trimmed = cfg_path.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let path = resolve_gif_path(trimmed);
        if !path.is_file() {
            return Err(format!("找不到 GIF 文件：{}", trimmed));
        }
        Self::load_file_with_mode(&path, mode).map(Some)
    }

    pub fn load_file(path: &Path) -> Result<Self, String> {
        Self::load_file_with_mode(path, GifDisplayMode::Dither)
    }

    pub fn load_file_with_mode(path: &Path, mode: GifDisplayMode) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("读取 GIF 失败: {}", e))?;
        if meta.len() > MAX_GIF_FILE_BYTES {
            return Err("GIF 文件过大（上限 12 MB）".to_string());
        }
        let profile = device_profile();
        let mut reader = File::open(path).map_err(|e| format!("打开 GIF 失败: {}", e))?;
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| format!("读取 GIF 失败: {}", e))?;
        Self::decode_bytes_with_mode(&bytes, path.to_string_lossy().to_string(), profile, mode)
    }

    #[allow(dead_code)]
    pub fn decode_bytes(bytes: &[u8], path: String, profile: GifDeviceProfile) -> Result<Self, String> {
        Self::decode_bytes_with_mode(bytes, path, profile, GifDisplayMode::Dither)
    }

    pub fn decode_bytes_with_mode(
        bytes: &[u8],
        path: String,
        profile: GifDeviceProfile,
        mode: GifDisplayMode,
    ) -> Result<Self, String> {
        let mut opts = DecodeOptions::new();
        opts.set_color_output(ColorOutput::RGBA);
        let mut decoder = opts
            .read_info(bytes)
            .map_err(|e| format!("GIF 解析失败: {}", e))?;
        let sw = decoder.width() as u32;
        let sh = decoder.height() as u32;
        if sw == 0 || sh == 0 {
            return Err("GIF 尺寸无效".to_string());
        }
        if sw > MAX_SOURCE_SIDE || sh > MAX_SOURCE_SIDE {
            return Err(format!("GIF 尺寸过大（{}×{}，单边上限 {}）", sw, sh, MAX_SOURCE_SIDE));
        }

        let is_quality_mode = mode == GifDisplayMode::Quality;
        let use_color = is_quality_mode && profile.has_color;
        let max_fps = if is_quality_mode {
            profile.quality_fps.max(1)
        } else {
            profile.max_fps.max(1)
        };
        let interval_ms = if is_quality_mode {
            profile.quality_interval_ms.max(50)
        } else {
            profile.min_interval_ms.max(50)
        };

        let ui = crate::render::ui_metrics();
        let lscale = (GIF_INNER_MAX_W as f32 / sw as f32)
            .min(GIF_INNER_MAX_H as f32 / sh as f32)
            .min(6.0)
            .max(0.01);
        let logical_w = (sw as f32 * lscale)
            .round()
            .clamp(1.0, GIF_INNER_MAX_W as f32);
        let logical_h = (sh as f32 * lscale)
            .round()
            .clamp(1.0, GIF_INNER_MAX_H as f32);
        let render_scale = if use_color { 1.0 } else { ui.scale.max(0.1) };
        let max_tw = (GIF_INNER_MAX_W as f32 * render_scale).round().max(1.0) as u32;
        let max_th = (GIF_INNER_MAX_H as f32 * render_scale).round().max(1.0) as u32;
        let tw = ((logical_w * render_scale).round() as u32).clamp(1, max_tw);
        let th = ((logical_h * render_scale).round() as u32).clamp(1, max_th);

        let screen_pixels = (sw as usize) * (sh as usize);
        let mut canvas = vec![255u8; screen_pixels * 4];
        let mut first_canvas: Option<Vec<u8>> = None;
        let mut second_canvas: Option<Vec<u8>> = None;

        let mut frames: Vec<GifFrame> = Vec::new();
        let mut total_mem: usize = 0;
        let mut elapsed_ms: u64 = 0;
        let mut next_tick_ms: u64 = 0;

        while let Some(frame) = decoder
            .read_next_frame()
            .map_err(|e| format!("GIF 解码失败: {}", e))?
        {
            if frames.len() >= MAX_OUTPUT_FRAMES || total_mem >= MAX_FRAME_MEM_BYTES {
                break;
            }
            let delay_ms = if frame.delay == 0 {
                100
            } else {
                (frame.delay as u64 * 10).max(20)
            };
            let backup = if frame.dispose == DisposalMethod::Previous {
                Some(canvas.clone())
            } else {
                None
            };

            let fw = frame.width as u32;
            let fh = frame.height as u32;
            let left = frame.left as u32;
            let top = frame.top as u32;
            let buf = &frame.buffer;
            if buf.len() >= (fw as usize) * (fh as usize) * 4 {
                for fy in 0..fh {
                    let dy = top + fy;
                    if dy >= sh {
                        break;
                    }
                    for fx in 0..fw {
                        let dx = left + fx;
                        if dx >= sw {
                            break;
                        }
                        let si = ((fy * fw + fx) * 4) as usize;
                        let a = buf[si + 3];
                        if a == 0 {
                            continue;
                        }
                        let di = ((dy * sw + dx) * 4) as usize;
                        if a == 255 {
                            canvas[di] = buf[si];
                            canvas[di + 1] = buf[si + 1];
                            canvas[di + 2] = buf[si + 2];
                            canvas[di + 3] = 255;
                        } else {
                            let a32 = a as u32;
                            let inv = 255 - a32;
                            canvas[di] = ((buf[si] as u32 * a32 + canvas[di] as u32 * inv + 127) / 255) as u8;
                            canvas[di + 1] =
                                ((buf[si + 1] as u32 * a32 + canvas[di + 1] as u32 * inv + 127) / 255) as u8;
                            canvas[di + 2] =
                                ((buf[si + 2] as u32 * a32 + canvas[di + 2] as u32 * inv + 127) / 255) as u8;
                            canvas[di + 3] = 255;
                        }
                    }
                }
            }

            if first_canvas.is_none() {
                first_canvas = Some(canvas.clone());
            } else if second_canvas.is_none() {
                if let Some(ref c0) = first_canvas {
                    if *c0 != canvas {
                        second_canvas = Some(canvas.clone());
                    }
                }
            }

            let frame_end = elapsed_ms + delay_ms;
            let mut ticks = 0u32;
            while next_tick_ms < frame_end {
                ticks += 1;
                next_tick_ms += interval_ms;
            }
            if ticks > 0 {
                let packed = render_frame_pixels(&canvas, sw, sh, tw, th, mode, profile.has_color);
                let hold_ms = ticks as u64 * interval_ms;
                if let Some(last) = frames.last_mut() {
                    if last.pixels == packed {
                        last.hold_ms = last.hold_ms.saturating_add(hold_ms);
                    } else {
                        total_mem += packed.byte_len();
                        frames.push(GifFrame {
                            pixels: packed,
                            hold_ms,
                            dirty: (0, 0, tw, th),
                        });
                    }
                } else {
                    total_mem += packed.byte_len();
                    frames.push(GifFrame {
                        pixels: packed,
                        hold_ms,
                        dirty: (0, 0, tw, th),
                    });
                }
            }
            elapsed_ms = frame_end;

            match frame.dispose {
                DisposalMethod::Background => {
                    for fy in 0..fh {
                        let dy = top + fy;
                        if dy >= sh {
                            break;
                        }
                        for fx in 0..fw {
                            let dx = left + fx;
                            if dx >= sw {
                                break;
                            }
                            let di = ((dy * sw + dx) * 4) as usize;
                            canvas[di] = 255;
                            canvas[di + 1] = 255;
                            canvas[di + 2] = 255;
                            canvas[di + 3] = 255;
                        }
                    }
                }
                DisposalMethod::Previous => {
                    if let Some(prev) = backup {
                        canvas = prev;
                    }
                }
                _ => {}
            }
        }

        if frames.is_empty() {
            return Err("GIF 没有可播放的帧".to_string());
        }

        // Preserve short 2-frame animations (e.g. 80ms + 80ms) on 4-5 fps devices
        // instead of dropping frame 1 and freezing as a static image.
        if frames.len() == 1 {
            if let Some(ref c2) = second_canvas {
                let packed2 = render_frame_pixels(c2, sw, sh, tw, th, mode, profile.has_color);
                if packed2 != frames[0].pixels {
                    frames[0].hold_ms = interval_ms;
                    frames.push(GifFrame {
                        pixels: packed2,
                        hold_ms: interval_ms,
                        dirty: (0, 0, tw, th),
                    });
                }
            }
        }

        let mut actual_quality = is_quality_mode;
        let mut final_tw = tw;
        let mut final_th = th;
        // Static 1-frame GIFs never animate, so render them at crisp 16-level GL16 quality
        // unless the user explicitly requested Crisp B&W line-art thresholding.
        if frames.len() == 1 && second_canvas.is_none() && mode == GifDisplayMode::Dither {
            if let Some(ref c0) = first_canvas {
                let static_color = profile.has_color;
                let s_scale = if static_color { 1.0 } else { ui.scale.max(0.1) };
                let stw = ((logical_w * s_scale).round() as u32)
                    .clamp(1, (GIF_INNER_MAX_W as f32 * s_scale).round().max(1.0) as u32);
                let sth = ((logical_h * s_scale).round() as u32)
                    .clamp(1, (GIF_INNER_MAX_H as f32 * s_scale).round().max(1.0) as u32);
                frames[0].pixels =
                    render_frame_pixels(c0, sw, sh, stw, sth, GifDisplayMode::Quality, profile.has_color);
                final_tw = stw;
                final_th = sth;
                actual_quality = true;
            }
        }

        let n = frames.len();
        if n > 1 {
            let mut dirties = Vec::with_capacity(n);
            for i in 0..n {
                let prev = &frames[(i + n - 1) % n].pixels;
                dirties.push(compute_dirty_rect(prev, &frames[i].pixels, final_tw, final_th));
            }
            for (i, d) in dirties.into_iter().enumerate() {
                frames[i].dirty = d;
            }
        } else {
            frames[0].dirty = (0, 0, final_tw, final_th);
        }

        let total_ms: u64 = frames.iter().map(|f| f.hold_ms).sum();
        let hold0 = frames[0].hold_ms.max(20);
        let file_name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&path)
            .to_string();
        let waveform = if actual_quality {
            "GL16"
        } else {
            profile.waveform
        };
        Ok(Self {
            path,
            file_name,
            width: final_tw,
            height: final_th,
            logical_width: logical_w,
            logical_height: logical_h,
            frames,
            total_ms,
            target_fps: max_fps,
            waveform,
            mode,
            is_quality: actual_quality,
            frame_idx: 0,
            paused: false,
            next_frame_at: Instant::now() + Duration::from_millis(hold0),
            frames_shown: 0,
            force_full_next: true,
        })
    }

    pub fn has_animation(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn current_frame(&self) -> &GifFrame {
        &self.frames[self.frame_idx.min(self.frames.len() - 1)]
    }

    pub fn current_dirty_logical_rect(&self) -> Option<(f32, f32, f32, f32)> {
        if self.force_full_next || self.paused || !self.has_animation() || self.current_wave() == PartialWave::Gc16 {
            return Some((0.0, 0.0, self.logical_width, self.logical_height));
        }
        let (dx, dy, dw, dh) = self.current_frame().dirty;
        if dw == 0 || dh == 0 {
            return None;
        }
        let sx = self.logical_width / self.width.max(1) as f32;
        let sy = self.logical_height / self.height.max(1) as f32;
        Some((dx as f32 * sx, dy as f32 * sy, dw as f32 * sx, dh as f32 * sy))
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if self.paused || !self.has_animation() {
            None
        } else {
            Some(self.next_frame_at)
        }
    }

    pub fn resync(&mut self, now: Instant) {
        let hold = self
            .frames
            .get(self.frame_idx)
            .map(|f| f.hold_ms)
            .unwrap_or(200)
            .max(20);
        self.force_full_next = true;
        self.next_frame_at = now + Duration::from_millis(hold);
    }

    pub fn advance_if_due(&mut self, now: Instant) -> bool {
        if self.paused || !self.has_animation() {
            return false;
        }
        if now < self.next_frame_at {
            return false;
        }
        let n = self.frames.len();
        let mut next = self.next_frame_at;
        let mut steps = 0usize;
        while next <= now && steps < n {
            self.frame_idx = (self.frame_idx + 1) % n;
            let hold = self.frames[self.frame_idx].hold_ms.max(20);
            next += Duration::from_millis(hold);
            steps += 1;
        }
        if next <= now {
            let hold = self.frames[self.frame_idx].hold_ms.max(20);
            next = now + Duration::from_millis(hold);
        }
        self.force_full_next = steps > 1;
        self.frames_shown += 1;
        self.next_frame_at = next;
        true
    }

    /// Returns true when animation was paused.
    pub fn toggle_pause(&mut self, now: Instant) -> bool {
        self.paused = !self.paused;
        if self.paused {
            true
        } else {
            self.resync(now);
            false
        }
    }

    pub fn current_wave(&self) -> PartialWave {
        if self.is_quality {
            let every = (self.target_fps as u64).saturating_mul(10).max(24);
            if self.frames_shown > 0 && self.frames_shown % every == 0 {
                PartialWave::Gc16
            } else {
                PartialWave::Gl16
            }
        } else {
            // Periodically request a grayscale partial update to wash out A2 ghosting,
            // roughly every 15 seconds regardless of the device's frame-rate ceiling.
            let every = (self.target_fps as u64).saturating_mul(15).max(60);
            if self.frames_shown > 0 && self.frames_shown % every == 0 {
                PartialWave::Gc16
            } else {
                PartialWave::A2
            }
        }
    }
}

/// Separable resampling for single-channel f32 image (`sw x sh` -> `tw x th`).
/// Uses exact box/area averaging when downscaling, nearest-neighbor for small pixel-art upscaling,
/// and bilinear interpolation for smooth upscaling.
fn resample_plane(src: &[f32], sw: u32, sh: u32, tw: u32, th: u32, pixel_art: bool) -> Vec<f32> {
    if sw == tw && sh == th {
        return src.to_vec();
    }
    let sw_u = sw as usize;
    let sh_u = sh as usize;
    let tw_u = tw as usize;
    let th_u = th as usize;

    // Horizontal pass: sw x sh -> tw x sh
    let mut tmp = vec![0.0f32; tw_u * sh_u];
    if tw == sw {
        tmp.copy_from_slice(src);
    } else if tw < sw {
        let ratio = sw as f32 / tw as f32;
        for dx in 0..tw_u {
            let x0_f = dx as f32 * ratio;
            let x1_f = (dx + 1) as f32 * ratio;
            let ix0 = (x0_f.floor() as usize).min(sw_u - 1);
            let ix1 = ((x1_f.ceil() as usize).saturating_sub(1)).clamp(ix0, sw_u - 1);
            let mut weights = [0.0f32; 64];
            let span = ix1 - ix0 + 1;
            if span <= weights.len() {
                let mut wsum = 0.0f32;
                for (k, sx) in (ix0..=ix1).enumerate() {
                    let lo = (sx as f32).max(x0_f);
                    let hi = ((sx + 1) as f32).min(x1_f);
                    let w = (hi - lo).max(0.0);
                    weights[k] = w;
                    wsum += w;
                }
                let inv = if wsum > 0.0 { 1.0 / wsum } else { 1.0 };
                for y in 0..sh_u {
                    let row = y * sw_u;
                    let mut acc = 0.0f32;
                    for (k, sx) in (ix0..=ix1).enumerate() {
                        acc += src[row + sx] * weights[k];
                    }
                    tmp[y * tw_u + dx] = acc * inv;
                }
            } else {
                for y in 0..sh_u {
                    let row = y * sw_u;
                    let mut acc = 0.0f32;
                    let mut wsum = 0.0f32;
                    for sx in ix0..=ix1 {
                        let lo = (sx as f32).max(x0_f);
                        let hi = ((sx + 1) as f32).min(x1_f);
                        let w = (hi - lo).max(0.0);
                        acc += src[row + sx] * w;
                        wsum += w;
                    }
                    tmp[y * tw_u + dx] = if wsum > 0.0 { acc / wsum } else { 0.0 };
                }
            }
        }
    } else if pixel_art {
        let ratio = sw as f32 / tw as f32;
        for dx in 0..tw_u {
            let sx = (((dx as f32 + 0.5) * ratio).floor() as usize).min(sw_u - 1);
            for y in 0..sh_u {
                tmp[y * tw_u + dx] = src[y * sw_u + sx];
            }
        }
    } else {
        for dx in 0..tw_u {
            let fx = (((dx as f32 + 0.5) * sw as f32 / tw as f32) - 0.5)
                .clamp(0.0, (sw - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw_u - 1);
            let wx = fx - x0 as f32;
            for y in 0..sh_u {
                let row = y * sw_u;
                let p0 = src[row + x0];
                let p1 = src[row + x1];
                tmp[y * tw_u + dx] = p0 + (p1 - p0) * wx;
            }
        }
    }

    // Vertical pass: tw x sh -> tw x th
    if th == sh {
        return tmp;
    }
    let mut out = vec![0.0f32; tw_u * th_u];
    if th < sh {
        let ratio = sh as f32 / th as f32;
        for dy in 0..th_u {
            let y0_f = dy as f32 * ratio;
            let y1_f = (dy + 1) as f32 * ratio;
            let iy0 = (y0_f.floor() as usize).min(sh_u - 1);
            let iy1 = ((y1_f.ceil() as usize).saturating_sub(1)).clamp(iy0, sh_u - 1);
            let mut wsum = 0.0f32;
            for sy in iy0..=iy1 {
                let lo = (sy as f32).max(y0_f);
                let hi = ((sy + 1) as f32).min(y1_f);
                wsum += (hi - lo).max(0.0);
            }
            let inv = if wsum > 0.0 { 1.0 / wsum } else { 1.0 };
            let out_row = dy * tw_u;
            for sy in iy0..=iy1 {
                let lo = (sy as f32).max(y0_f);
                let hi = ((sy + 1) as f32).min(y1_f);
                let w = (hi - lo).max(0.0) * inv;
                let src_row = sy * tw_u;
                for x in 0..tw_u {
                    out[out_row + x] += tmp[src_row + x] * w;
                }
            }
        }
    } else if pixel_art {
        let ratio = sh as f32 / th as f32;
        for dy in 0..th_u {
            let sy = (((dy as f32 + 0.5) * ratio).floor() as usize).min(sh_u - 1);
            let src_row = sy * tw_u;
            let dst_row = dy * tw_u;
            out[dst_row..dst_row + tw_u].copy_from_slice(&tmp[src_row..src_row + tw_u]);
        }
    } else {
        for dy in 0..th_u {
            let fy = (((dy as f32 + 0.5) * sh as f32 / th as f32) - 0.5)
                .clamp(0.0, (sh - 1) as f32);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(sh_u - 1);
            let wy = fy - y0 as f32;
            let r0 = y0 * tw_u;
            let r1 = y1 * tw_u;
            let dst = dy * tw_u;
            for x in 0..tw_u {
                let p0 = tmp[r0 + x];
                let p1 = tmp[r1 + x];
                out[dst + x] = p0 + (p1 - p0) * wy;
            }
        }
    }
    out
}

/// Fast separable 3x3 `[1, 2, 1]/4` unsharp mask to preserve crisp outlines & fine details.
fn unsharp_plane(src: &[f32], w: usize, h: usize, amount: f32) -> Vec<f32> {
    if w < 3 || h < 3 || amount <= 0.0 {
        return src.to_vec();
    }
    let mut hblur = vec![0.0f32; w * h];
    for y in 0..h {
        let row = y * w;
        hblur[row] = (src[row] * 3.0 + src[row + 1]) * 0.25;
        for x in 1..w - 1 {
            hblur[row + x] = (src[row + x - 1] + 2.0 * src[row + x] + src[row + x + 1]) * 0.25;
        }
        hblur[row + w - 1] = (src[row + w - 2] + src[row + w - 1] * 3.0) * 0.25;
    }

    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        let ym = y.saturating_sub(1) * w;
        let y0 = y * w;
        let yp = (y + 1).min(h - 1) * w;
        for x in 0..w {
            let blur = (hblur[ym + x] + 2.0 * hblur[y0 + x] + hblur[yp + x]) * 0.25;
            out[y0 + x] = (src[y0 + x] + amount * (src[y0 + x] - blur)).clamp(0.0, 255.0);
        }
    }
    out
}

fn render_frame_pixels(
    canvas: &[u8],
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    mode: GifDisplayMode,
    has_color: bool,
) -> GifFramePixels {
    let pixel_art = sw <= 192 && sh <= 192 && (tw >= sw * 2 || th >= sh * 2);
    let src_pixels = (sw as usize) * (sh as usize);
    let tw_u = tw as usize;
    let th_u = th as usize;

    if mode == GifDisplayMode::Quality && has_color {
        let mut r_src = vec![0.0f32; src_pixels];
        let mut g_src = vec![0.0f32; src_pixels];
        let mut b_src = vec![0.0f32; src_pixels];
        for i in 0..src_pixels {
            r_src[i] = canvas[i * 4] as f32;
            g_src[i] = canvas[i * 4 + 1] as f32;
            b_src[i] = canvas[i * 4 + 2] as f32;
        }
        let r_rs = resample_plane(&r_src, sw, sh, tw, th, pixel_art);
        let g_rs = resample_plane(&g_src, sw, sh, tw, th, pixel_art);
        let b_rs = resample_plane(&b_src, sw, sh, tw, th, pixel_art);

        let mut luma_rs = vec![0.0f32; tw_u * th_u];
        for i in 0..tw_u * th_u {
            luma_rs[i] = (r_rs[i] * 77.0 + g_rs[i] * 150.0 + b_rs[i] * 29.0) / 256.0;
        }
        let luma_sharp = unsharp_plane(&luma_rs, tw_u, th_u, 0.28);

        let mut out = Vec::with_capacity(tw_u * th_u * 2);
        const SAT_BOOST: f32 = 1.28;
        for i in 0..tw_u * th_u {
            let l0 = luma_rs[i];
            let l1 = luma_sharp[i];
            let dl = l1 - l0;
            // Boost saturation slightly for Kaleido 3 pastel color panels and lift gamma softly.
            let mut r = (l0 + (r_rs[i] - l0) * SAT_BOOST + dl).clamp(0.0, 255.0);
            let mut g = (l0 + (g_rs[i] - l0) * SAT_BOOST + dl).clamp(0.0, 255.0);
            let mut b = (l0 + (b_rs[i] - l0) * SAT_BOOST + dl).clamp(0.0, 255.0);

            if r >= 242.0 && g >= 242.0 && b >= 242.0 {
                r = 255.0;
                g = 255.0;
                b = 255.0;
            } else if r <= 12.0 && g <= 12.0 && b <= 12.0 {
                r = 0.0;
                g = 0.0;
                b = 0.0;
            } else {
                r = 255.0 * (r / 255.0).powf(0.88);
                g = 255.0 * (g / 255.0).powf(0.88);
                b = 255.0 * (b / 255.0).powf(0.88);
            }

            let r5 = ((r.round() as u16) >> 3).min(31);
            let g6 = ((g.round() as u16) >> 2).min(63);
            let b5 = ((b.round() as u16) >> 3).min(31);
            let rgb565 = (r5 << 11) | (g6 << 5) | b5;
            out.push((rgb565 & 0xFF) as u8);
            out.push((rgb565 >> 8) as u8);
        }
        return GifFramePixels::Color565(out);
    }

    // Luminance plane for Dither, Gray4Bit, or Crisp modes.
    // In Dither mode, subtract a subtle fraction of chroma so saturated pastel colors
    // (like pink hearts or gold blocks) retain crisp E-Ink contrast while white stays pure.
    let mut luma_src = vec![0.0f32; src_pixels];
    let chroma_weight = if mode == GifDisplayMode::Dither { 0.14 } else { 0.0 };
    for i in 0..src_pixels {
        let r = canvas[i * 4] as f32;
        let g = canvas[i * 4 + 1] as f32;
        let b = canvas[i * 4 + 2] as f32;
        let l = (r * 77.0 + g * 150.0 + b * 29.0) / 256.0;
        if chroma_weight > 0.0 {
            let cmax = r.max(g).max(b);
            let cmin = r.min(g).min(b);
            luma_src[i] = (l - chroma_weight * (cmax - cmin)).max(0.0);
        } else {
            luma_src[i] = l;
        }
    }
    let luma_rs = resample_plane(&luma_src, sw, sh, tw, th, pixel_art);

    match mode {
        GifDisplayMode::Quality => {
            let sharp = unsharp_plane(&luma_rs, tw_u, th_u, 0.30);
            let row_bytes = (tw_u + 1) / 2;
            let mut out = vec![0xFFu8; row_bytes * th_u];
            for y in 0..th_u {
                let s_row = y * tw_u;
                let d_row = y * row_bytes;
                for x in 0..tw_u {
                    let norm = ((sharp[s_row + x] - 8.0) / (242.0 - 8.0)).clamp(0.0, 1.0);
                    let toned = norm.powf(0.85);
                    let q = (toned * 15.0).round().clamp(0.0, 15.0) as u8;
                    let slot = d_row + (x >> 1);
                    if (x & 1) == 0 {
                        out[slot] = (q << 4) | 0x0F;
                    } else {
                        out[slot] = (out[slot] & 0xF0) | q;
                    }
                }
            }
            GifFramePixels::Gray4Bit(out)
        }
        GifDisplayMode::Crisp => {
            let sharp = unsharp_plane(&luma_rs, tw_u, th_u, 0.45);
            const BLACK_THRESHOLD: f32 = 135.0;
            let row_bytes = (tw_u + 7) / 8;
            let mut out = vec![0u8; row_bytes * th_u];
            for y in 0..th_u {
                let s_row = y * tw_u;
                let d_row = y * row_bytes;
                for x in 0..tw_u {
                    if sharp[s_row + x] < BLACK_THRESHOLD {
                        out[d_row + (x >> 3)] |= 1 << (7 - (x & 7));
                    }
                }
            }
            GifFramePixels::Mono1Bit(out)
        }
        GifDisplayMode::Dither => {
            let sharp = unsharp_plane(&luma_rs, tw_u, th_u, 0.40);
            let row_bytes = (tw_u + 7) / 8;
            let mut out = vec![0u8; row_bytes * th_u];
            for y in 0..th_u {
                let s_row = y * tw_u;
                let d_row = y * row_bytes;
                let bn_row = &BLUE_NOISE_32[y & 31];
                for x in 0..tw_u {
                    let norm = ((sharp[s_row + x] - 12.0) / (238.0 - 12.0)).clamp(0.0, 1.0);
                    let toned = norm.powf(0.78);
                    let thresh = (bn_row[x & 31] as f32 + 0.5) / 256.0;
                    if toned <= thresh {
                        out[d_row + (x >> 3)] |= 1 << (7 - (x & 7));
                    }
                }
            }
            GifFramePixels::Mono1Bit(out)
        }
    }
}

pub fn blit_frame_to_pixmap(
    pm: &mut Pixmap,
    frame: &GifFrame,
    width: u32,
    height: u32,
    logical_x: f32,
    logical_y: f32,
    logical_w: f32,
    logical_h: f32,
) {
    let m = crate::render::ui_metrics();
    let pm_w = pm.width();
    let pm_h = pm.height();
    if width == 0 || height == 0 || pm_w == 0 || pm_h == 0 {
        return;
    }

    let dst_x0 = (m.off_x + logical_x * m.scale)
        .round()
        .clamp(0.0, pm_w as f32) as u32;
    let dst_y0 = (m.off_y + logical_y * m.scale)
        .round()
        .clamp(0.0, pm_h as f32) as u32;
    let dst_x1 = (m.off_x + (logical_x + logical_w) * m.scale)
        .round()
        .clamp(dst_x0 as f32, pm_w as f32) as u32;
    let dst_y1 = (m.off_y + (logical_y + logical_h) * m.scale)
        .round()
        .clamp(dst_y0 as f32, pm_h as f32) as u32;
    let dst_w = dst_x1.saturating_sub(dst_x0);
    let dst_h = dst_y1.saturating_sub(dst_y0);
    if dst_w == 0 || dst_h == 0 {
        return;
    }

    let pm_w_usize = pm_w as usize;
    let data = pm.data_mut();
    let is_one_to_one = dst_w == width && dst_h == height;

    match &frame.pixels {
        GifFramePixels::Mono1Bit(pixels) => {
            let row_bytes = ((width + 7) / 8) as usize;
            const BLACK: u32 = u32::from_ne_bytes([0, 0, 0, 255]);
            const WHITE: u32 = u32::from_ne_bytes([255, 255, 255, 255]);

            if is_one_to_one {
                let full_bytes = (dst_w >> 3) as usize;
                let rem_bits = (dst_w & 7) as usize;
                for dy in 0..dst_h {
                    let row_start = (dy as usize) * row_bytes;
                    if row_start + row_bytes > pixels.len() {
                        break;
                    }
                    let src_row = &pixels[row_start..row_start + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    let dst_ptr = data.as_mut_ptr();
                    for &b in &src_row[..full_bytes] {
                        if b == 0 {
                            for k in 0..8 {
                                unsafe {
                                    std::ptr::write_unaligned(dst_ptr.add(idx + k * 4) as *mut u32, WHITE);
                                }
                            }
                        } else if b == 0xFF {
                            for k in 0..8 {
                                unsafe {
                                    std::ptr::write_unaligned(dst_ptr.add(idx + k * 4) as *mut u32, BLACK);
                                }
                            }
                        } else {
                            for k in 0..8 {
                                let px = if ((b >> (7 - k)) & 1) != 0 { BLACK } else { WHITE };
                                unsafe {
                                    std::ptr::write_unaligned(dst_ptr.add(idx + k * 4) as *mut u32, px);
                                }
                            }
                        }
                        idx += 32;
                    }
                    if rem_bits > 0 {
                        let b = src_row[full_bytes];
                        for k in 0..rem_bits {
                            let px = if ((b >> (7 - k)) & 1) != 0 { BLACK } else { WHITE };
                            unsafe {
                                std::ptr::write_unaligned(dst_ptr.add(idx + k * 4) as *mut u32, px);
                            }
                        }
                    }
                }
            } else {
                let sx_scale = width as f32 / dst_w as f32;
                let mut x_src = vec![0u32; dst_w as usize];
                for (dx, slot) in x_src.iter_mut().enumerate() {
                    *slot = ((((dx as f32) + 0.5) * sx_scale).floor() as u32).min(width - 1);
                }
                let sy_scale = height as f32 / dst_h as f32;
                for dy in 0..dst_h {
                    let fy = (((dy as f32 + 0.5) * sy_scale).floor() as u32).min(height - 1);
                    let row_start = (fy as usize) * row_bytes;
                    if row_start + row_bytes > pixels.len() {
                        break;
                    }
                    let src_row = &pixels[row_start..row_start + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    for &fx in &x_src {
                        let bit = (src_row[(fx >> 3) as usize] >> (7 - (fx & 7))) & 1;
                        let px = if bit != 0 { BLACK } else { WHITE };
                        unsafe {
                            std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
                        }
                        idx += 4;
                    }
                }
            }
        }
        GifFramePixels::Gray4Bit(pixels) => {
            let row_bytes = ((width + 1) / 2) as usize;
            if is_one_to_one {
                for dy in 0..dst_h {
                    let row_start = (dy as usize) * row_bytes;
                    if row_start + row_bytes > pixels.len() {
                        break;
                    }
                    let src_row = &pixels[row_start..row_start + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    for fx in 0..dst_w as usize {
                        let b = src_row[fx >> 1];
                        let q = if (fx & 1) == 0 { b >> 4 } else { b & 0x0F };
                        let g = q * 17;
                        let px = u32::from_ne_bytes([g, g, g, 255]);
                        unsafe {
                            std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
                        }
                        idx += 4;
                    }
                }
            } else {
                let sx_scale = width as f32 / dst_w as f32;
                let mut x_src = vec![0usize; dst_w as usize];
                for (dx, slot) in x_src.iter_mut().enumerate() {
                    *slot = ((((dx as f32) + 0.5) * sx_scale).floor() as usize).min(width as usize - 1);
                }
                let sy_scale = height as f32 / dst_h as f32;
                for dy in 0..dst_h {
                    let fy = (((dy as f32 + 0.5) * sy_scale).floor() as usize).min(height as usize - 1);
                    let row_start = fy * row_bytes;
                    if row_start + row_bytes > pixels.len() {
                        break;
                    }
                    let src_row = &pixels[row_start..row_start + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    for &fx in &x_src {
                        let b = src_row[fx >> 1];
                        let q = if (fx & 1) == 0 { b >> 4 } else { b & 0x0F };
                        let g = q * 17;
                        let px = u32::from_ne_bytes([g, g, g, 255]);
                        unsafe {
                            std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
                        }
                        idx += 4;
                    }
                }
            }
        }
        GifFramePixels::Color565(pixels) => {
            let row_bytes = (width as usize) * 2;
            let decode_rgb = |lo: u8, hi: u8| -> u32 {
                let v = (lo as u16) | ((hi as u16) << 8);
                let r5 = (v >> 11) & 0x1F;
                let g6 = (v >> 5) & 0x3F;
                let b5 = v & 0x1F;
                let r = ((r5 << 3) | (r5 >> 2)) as u8;
                let g = ((g6 << 2) | (g6 >> 4)) as u8;
                let b = ((b5 << 3) | (b5 >> 2)) as u8;
                u32::from_ne_bytes([r, g, b, 255])
            };

            if is_one_to_one {
                for dy in 0..dst_h {
                    let row_start = (dy as usize) * row_bytes;
                    if row_start + row_bytes > pixels.len() {
                        break;
                    }
                    let src_row = &pixels[row_start..row_start + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    for fx in 0..dst_w as usize {
                        let px = decode_rgb(src_row[fx * 2], src_row[fx * 2 + 1]);
                        unsafe {
                            std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
                        }
                        idx += 4;
                    }
                }
            } else {
                // Bilinear upscale from logical Color565 buffer to physical screen pixels.
                let mut x0s = vec![0usize; dst_w as usize];
                let mut x1s = vec![0usize; dst_w as usize];
                let mut wxs = vec![0.0f32; dst_w as usize];
                for dx in 0..dst_w as usize {
                    let fx = (((dx as f32 + 0.5) * width as f32 / dst_w as f32) - 0.5)
                        .clamp(0.0, (width - 1) as f32);
                    let x0 = fx.floor() as usize;
                    x0s[dx] = x0;
                    x1s[dx] = (x0 + 1).min(width as usize - 1);
                    wxs[dx] = fx - x0 as f32;
                }
                let unpack = |row: &[u8], x: usize| -> (f32, f32, f32) {
                    let v = (row[x * 2] as u16) | ((row[x * 2 + 1] as u16) << 8);
                    let r5 = (v >> 11) & 0x1F;
                    let g6 = (v >> 5) & 0x3F;
                    let b5 = v & 0x1F;
                    (
                        ((r5 << 3) | (r5 >> 2)) as f32,
                        ((g6 << 2) | (g6 >> 4)) as f32,
                        ((b5 << 3) | (b5 >> 2)) as f32,
                    )
                };
                for dy in 0..dst_h {
                    let fy = (((dy as f32 + 0.5) * height as f32 / dst_h as f32) - 0.5)
                        .clamp(0.0, (height - 1) as f32);
                    let y0 = fy.floor() as usize;
                    let y1 = (y0 + 1).min(height as usize - 1);
                    let wy = fy - y0 as f32;
                    let r0_off = y0 * row_bytes;
                    let r1_off = y1 * row_bytes;
                    if r1_off + row_bytes > pixels.len() {
                        break;
                    }
                    let row0 = &pixels[r0_off..r0_off + row_bytes];
                    let row1 = &pixels[r1_off..r1_off + row_bytes];
                    let mut idx = (((dst_y0 + dy) as usize) * pm_w_usize + dst_x0 as usize) * 4;
                    for dx in 0..dst_w as usize {
                        let wx = wxs[dx];
                        let (r00, g00, b00) = unpack(row0, x0s[dx]);
                        let (r10, g10, b10) = unpack(row0, x1s[dx]);
                        let (r01, g01, b01) = unpack(row1, x0s[dx]);
                        let (r11, g11, b11) = unpack(row1, x1s[dx]);
                        let r = (r00 + (r10 - r00) * wx) * (1.0 - wy) + (r01 + (r11 - r01) * wx) * wy;
                        let g = (g00 + (g10 - g00) * wx) * (1.0 - wy) + (g01 + (g11 - g01) * wx) * wy;
                        let b = (b00 + (b10 - b00) * wx) * (1.0 - wy) + (b01 + (b11 - b01) * wx) * wy;
                        let px = u32::from_ne_bytes([
                            r.round().clamp(0.0, 255.0) as u8,
                            g.round().clamp(0.0, 255.0) as u8,
                            b.round().clamp(0.0, 255.0) as u8,
                            255,
                        ]);
                        unsafe {
                            std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
                        }
                        idx += 4;
                    }
                }
            }
        }
    }
}

fn compute_dirty_rect(
    prev: &GifFramePixels,
    cur: &GifFramePixels,
    w: u32,
    h: u32,
) -> (u32, u32, u32, u32) {
    if w == 0 || h == 0 {
        return (0, 0, 0, 0);
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    match (prev, cur) {
        (GifFramePixels::Mono1Bit(a), GifFramePixels::Mono1Bit(b)) => {
            let rb = ((w + 7) / 8) as usize;
            for y in 0..h {
                let off = (y as usize) * rb;
                if off + rb > a.len() || off + rb > b.len() {
                    break;
                }
                let ra = &a[off..off + rb];
                let rb_s = &b[off..off + rb];
                if ra == rb_s {
                    continue;
                }
                if y < min_y {
                    min_y = y;
                }
                if y + 1 > max_y {
                    max_y = y + 1;
                }
                for bx in 0..rb {
                    if ra[bx] != rb_s[bx] {
                        let x0 = (bx as u32) * 8;
                        let x1 = ((bx as u32 + 1) * 8).min(w);
                        if x0 < min_x {
                            min_x = x0;
                        }
                        if x1 > max_x {
                            max_x = x1;
                        }
                    }
                }
            }
        }
        (GifFramePixels::Gray4Bit(a), GifFramePixels::Gray4Bit(b)) => {
            let rb = ((w + 1) / 2) as usize;
            for y in 0..h {
                let off = (y as usize) * rb;
                if off + rb > a.len() || off + rb > b.len() {
                    break;
                }
                let ra = &a[off..off + rb];
                let rb_s = &b[off..off + rb];
                if ra == rb_s {
                    continue;
                }
                if y < min_y {
                    min_y = y;
                }
                if y + 1 > max_y {
                    max_y = y + 1;
                }
                for bx in 0..rb {
                    if ra[bx] != rb_s[bx] {
                        let x0 = (bx as u32) * 2;
                        let x1 = ((bx as u32 + 1) * 2).min(w);
                        if x0 < min_x {
                            min_x = x0;
                        }
                        if x1 > max_x {
                            max_x = x1;
                        }
                    }
                }
            }
        }
        (GifFramePixels::Color565(a), GifFramePixels::Color565(b)) => {
            let rb = (w as usize) * 2;
            for y in 0..h {
                let off = (y as usize) * rb;
                if off + rb > a.len() || off + rb > b.len() {
                    break;
                }
                let ra = &a[off..off + rb];
                let rb_s = &b[off..off + rb];
                if ra == rb_s {
                    continue;
                }
                if y < min_y {
                    min_y = y;
                }
                if y + 1 > max_y {
                    max_y = y + 1;
                }
                for px in 0..w as usize {
                    if ra[px * 2] != rb_s[px * 2] || ra[px * 2 + 1] != rb_s[px * 2 + 1] {
                        let x = px as u32;
                        if x < min_x {
                            min_x = x;
                        }
                        if x + 1 > max_x {
                            max_x = x + 1;
                        }
                    }
                }
            }
        }
        _ => return (0, 0, w, h),
    }

    if min_x >= max_x || min_y >= max_y {
        return (0, 0, 0, 0);
    }
    let pad = 2u32;
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let x1 = (max_x + pad).min(w);
    let y1 = (max_y + pad).min(h);
    (x0, y0, x1 - x0, y1 - y0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_profile(has_color: bool) -> GifDeviceProfile {
        GifDeviceProfile {
            max_fps: 5,
            min_interval_ms: 200,
            quality_fps: 3,
            quality_interval_ms: 333,
            waveform: "A2",
            device_name: "Test Kobo".to_string(),
            product: "test".to_string(),
            has_color,
        }
    }

    #[test]
    fn test_kobo_product_id_parsing() {
        assert_eq!(
            kobo_product_id("N428525255661,4.9.77,4.46.23852,4.9.77,4.9.77,00000000-0000-0000-0000-000000000390"),
            Some(390)
        );
        assert_eq!(
            kobo_product_id("N3060A0113269,4.1.15,4.38.23852,4.1.15,4.1.15,00000000-0000-0000-0000-000000000382"),
            Some(382)
        );
        assert_eq!(kobo_product_id("garbage"), None);
    }

    #[test]
    fn test_decode_demo_gif_all_modes() {
        let p = Path::new("docs/demo.gif");
        if !p.is_file() {
            return;
        }
        let bytes = fs::read(p).unwrap();

        for (mode, has_color) in [
            (GifDisplayMode::Dither, false),
            (GifDisplayMode::Crisp, false),
            (GifDisplayMode::Quality, false),
            (GifDisplayMode::Quality, true),
        ] {
            let mut g = GifPlayer::decode_bytes_with_mode(
                &bytes,
                "demo.gif".to_string(),
                test_profile(has_color),
                mode,
            )
            .unwrap();
            assert!(g.width > 0 && g.width <= GIF_INNER_MAX_W);
            assert!(g.height > 0 && g.height <= GIF_INNER_MAX_H);
            assert!(g.frames.len() >= 2);
            // Demo GIF has static background, so at least one frame dirty box is smaller than full.
            assert!(g.frames.iter().any(|f| f.dirty.2 * f.dirty.3 < g.width * g.height));
            let now = Instant::now();
            g.next_frame_at = now;
            assert!(g.advance_if_due(now));
            assert_eq!(g.frame_idx, 1 % g.frames.len());
            let mut pm = Pixmap::new(g.width, g.height).unwrap();
            blit_frame_to_pixmap(
                &mut pm,
                g.current_frame(),
                g.width,
                g.height,
                0.0,
                0.0,
                g.logical_width,
                g.logical_height,
            );
            assert!(pm.data().iter().any(|&v| v < 255));
        }
    }

    #[test]
    fn test_short_two_frame_gif_does_not_freeze() {
        use gif::{Encoder, Frame, Repeat};
        let mut buf = Vec::new();
        {
            let mut enc = Encoder::new(&mut buf, 16, 16, &[255, 255, 255, 0, 0, 0]).unwrap();
            enc.set_repeat(Repeat::Infinite).unwrap();
            let mut f0 = Frame::from_indexed_pixels(16, 16, vec![0u8; 256], None);
            f0.delay = 6; // 60ms
            enc.write_frame(&f0).unwrap();
            let mut f1 = Frame::from_indexed_pixels(16, 16, vec![1u8; 256], None);
            f1.delay = 6; // 60ms (total 120ms < 200ms interval on 5fps Nia)
            enc.write_frame(&f1).unwrap();
        }
        let g = GifPlayer::decode_bytes_with_mode(
            &buf,
            "blink.gif".to_string(),
            test_profile(false),
            GifDisplayMode::Dither,
        )
        .unwrap();
        assert_eq!(g.frames.len(), 2, "short 2-frame GIF must retain both frames");
        assert!(g.has_animation());
        assert_eq!(g.width, 96); // 16 * 6.0 upscale
    }
}
