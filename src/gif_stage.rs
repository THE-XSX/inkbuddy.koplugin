use crate::render::PartialWave;
use gif::{ColorOutput, DecodeOptions, DisposalMethod};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

/// Folder where users can drop their own `.gif` files (via USB / SSH / KOReader file transfer).
pub const GIF_DIR: &str = "/mnt/onboard/.adds/alpine/gifs";
/// Inner display area of the GIF card on the work dashboard.
pub const GIF_INNER_MAX_W: u32 = 690;
pub const GIF_INNER_MAX_H: u32 = 482;

const MAX_SOURCE_SIDE: u32 = 2048;
const MAX_GIF_FILE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_OUTPUT_FRAMES: usize = 300;

#[derive(Debug, Clone)]
pub struct GifFileInfo {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct GifDeviceProfile {
    /// Maximum animation frame rate this device can sustain with its fastest partial waveform.
    pub max_fps: u32,
    /// Human readable waveform name shown in settings.
    pub waveform: &'static str,
    pub product: String,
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

/// Pick the per-device GIF playback ceiling.
///
/// Kobo Nia (`luna`, product id 382) was measured with FBInk: `-W A2` completes a
/// 714x450 partial refresh in ~184 ms (~5.4 fps), `DU` in ~320 ms, `GL16` in ~567 ms.
/// Kobo Libra Colour (`monza`, product id 390) refreshes an A2 region in ~43 ms and
/// sustains a much higher animation rate, so it gets a 12 fps ceiling.
/// Other e-ink devices fall back to a conservative A2 ceiling.
pub fn device_profile() -> GifDeviceProfile {
    let product = std::env::var("PRODUCT").unwrap_or_default().to_lowercase();
    let version = fs::read_to_string("/mnt/onboard/.kobo/version").unwrap_or_default();
    let model = fs::read_to_string("/proc/device-tree/model")
        .or_else(|_| fs::read_to_string("/sys/firmware/devicetree/base/model"))
        .unwrap_or_default()
        .to_lowercase();
    let product_id = kobo_product_id(&version);
    let is_nia = product.contains("luna") || product_id == Some(382) || model.contains("nia");
    let is_libra_colour =
        product.contains("monza") || product_id == Some(390) || model.contains("libra colour");
    if is_nia {
        GifDeviceProfile {
            max_fps: 5,
            waveform: "A2",
            product: if product.is_empty() { "luna".to_string() } else { product },
        }
    } else if is_libra_colour {
        GifDeviceProfile {
            max_fps: 12,
            waveform: "A2",
            product: if product.is_empty() { "monza".to_string() } else { product },
        }
    } else {
        GifDeviceProfile {
            max_fps: 4,
            waveform: "A2",
            product: if product.is_empty() { "kobo".to_string() } else { product },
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
    match GifPlayer::load_for_config(cfg_path) {
        Ok(Some(player)) => (Some(player), None),
        Ok(None) => (None, None),
        Err(e) => (None, Some(e)),
    }
}

#[derive(Debug, Clone)]
pub struct GifFrame {
    /// 1-bit packed pixels, 1 = black, 0 = white, row-major.
    pub pixels: Vec<u8>,
    pub hold_ms: u64,
}

#[derive(Debug, Clone)]
pub struct GifPlayer {
    pub path: String,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub frames: Vec<GifFrame>,
    pub total_ms: u64,
    pub target_fps: u32,
    pub waveform: &'static str,
    pub frame_idx: usize,
    pub paused: bool,
    pub next_frame_at: Instant,
    pub frames_shown: u64,
}

impl GifPlayer {
    pub fn load_for_config(cfg_path: &str) -> Result<Option<Self>, String> {
        let trimmed = cfg_path.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let path = resolve_gif_path(trimmed);
        if !path.is_file() {
            return Err(format!("找不到 GIF 文件：{}", trimmed));
        }
        Self::load_file(&path).map(Some)
    }

    pub fn load_file(path: &Path) -> Result<Self, String> {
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
        Self::decode_bytes(&bytes, path.to_string_lossy().to_string(), profile)
    }

    pub fn decode_bytes(bytes: &[u8], path: String, profile: GifDeviceProfile) -> Result<Self, String> {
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

        let max_fps = profile.max_fps.max(1);
        let interval_ms = (1000u64 / max_fps as u64).max(50);
        let max_w = GIF_INNER_MAX_W;
        let max_h = GIF_INNER_MAX_H;
        let scale = (max_w as f32 / sw as f32)
            .min(max_h as f32 / sh as f32)
            .min(2.0)
            .max(0.01);
        let tw = ((sw as f32 * scale).round() as u32).clamp(1, max_w);
        let th = ((sh as f32 * scale).round() as u32).clamp(1, max_h);

        let screen_pixels = (sw as usize) * (sh as usize);
        let mut canvas = vec![255u8; screen_pixels * 4];

        let mut frames: Vec<GifFrame> = Vec::new();
        let mut elapsed_ms: u64 = 0;
        let mut next_tick_ms: u64 = 0;

        while let Some(frame) = decoder
            .read_next_frame()
            .map_err(|e| format!("GIF 解码失败: {}", e))?
        {
            if frames.len() >= MAX_OUTPUT_FRAMES {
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
                        if a < 16 {
                            continue;
                        }
                        let di = ((dy * sw + dx) * 4) as usize;
                        canvas[di] = buf[si];
                        canvas[di + 1] = buf[si + 1];
                        canvas[di + 2] = buf[si + 2];
                        canvas[di + 3] = 255;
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
                let packed = render_frame_packed(&canvas, sw, sh, tw, th);
                let hold_ms = ticks as u64 * interval_ms;
                if let Some(last) = frames.last_mut() {
                    if last.pixels == packed {
                        last.hold_ms = last.hold_ms.saturating_add(hold_ms);
                    } else {
                        frames.push(GifFrame {
                            pixels: packed,
                            hold_ms,
                        });
                    }
                } else {
                    frames.push(GifFrame {
                        pixels: packed,
                        hold_ms,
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

        let total_ms: u64 = frames.iter().map(|f| f.hold_ms).sum();
        let hold0 = frames[0].hold_ms.max(20);
        let file_name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&path)
            .to_string();
        Ok(Self {
            path,
            file_name,
            width: tw,
            height: th,
            frames,
            total_ms,
            target_fps: max_fps,
            waveform: profile.waveform,
            frame_idx: 0,
            paused: false,
            next_frame_at: Instant::now() + Duration::from_millis(hold0),
            frames_shown: 0,
        })
    }

    pub fn has_animation(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn current_frame(&self) -> &GifFrame {
        &self.frames[self.frame_idx.min(self.frames.len() - 1)]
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
        self.next_frame_at = now + Duration::from_millis(hold);
    }

    pub fn advance_if_due(&mut self, now: Instant) -> bool {
        if self.paused || !self.has_animation() {
            return false;
        }
        if now < self.next_frame_at {
            return false;
        }
        self.frame_idx = (self.frame_idx + 1) % self.frames.len();
        self.frames_shown += 1;
        let hold = self.frames[self.frame_idx].hold_ms.max(20);
        let mut next = self.next_frame_at + Duration::from_millis(hold);
        if next <= now {
            next = now + Duration::from_millis(hold);
        }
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

fn render_frame_packed(canvas: &[u8], sw: u32, sh: u32, tw: u32, th: u32) -> Vec<u8> {
    let src_pixels = (sw as usize) * (sh as usize);
    let mut luma = vec![0u8; src_pixels];
    for i in 0..src_pixels {
        let r = canvas[i * 4] as u32;
        let g = canvas[i * 4 + 1] as u32;
        let b = canvas[i * 4 + 2] as u32;
        luma[i] = ((r * 77 + g * 150 + b * 29) >> 8) as u8;
    }

    let mut x0s = vec![0u32; tw as usize];
    let mut x1s = vec![0u32; tw as usize];
    let mut wxs = vec![0.0f32; tw as usize];
    for x in 0..tw {
        let fx = (((x as f32) + 0.5) * sw as f32 / tw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
        let x0 = fx.floor() as u32;
        x0s[x as usize] = x0;
        x1s[x as usize] = (x0 + 1).min(sw - 1);
        wxs[x as usize] = fx - x0 as f32;
    }

    // Crisp 1-bit conversion: pixel art / flat-color GIFs look much cleaner with a
    // fixed midpoint threshold than with error-diffusion dithering on E-Ink.
    const BLACK_THRESHOLD: f32 = 135.0;
    let row_bytes = ((tw + 7) / 8) as usize;
    let mut out = vec![0u8; row_bytes * th as usize];

    for y in 0..th {
        let fy = (((y as f32) + 0.5) * sh as f32 / th as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = fy.floor() as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = fy - y0 as f32;
        let row0 = (y0 * sw) as usize;
        let row1 = (y1 * sw) as usize;
        let out_row = (y as usize) * row_bytes;
        for x in 0..tw {
            let xi = x as usize;
            let sx0 = x0s[xi] as usize;
            let sx1 = x1s[xi] as usize;
            let wx = wxs[xi];
            let p00 = luma[row0 + sx0] as f32;
            let p10 = luma[row0 + sx1] as f32;
            let p01 = luma[row1 + sx0] as f32;
            let p11 = luma[row1 + sx1] as f32;
            let top = p00 + (p10 - p00) * wx;
            let bottom = p01 + (p11 - p01) * wx;
            let gray = top + (bottom - top) * wy;
            if gray < BLACK_THRESHOLD {
                out[out_row + xi / 8] |= 1 << (7 - (xi % 8));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn test_decode_demo_gif_resamples_to_device_cap() {
        let p = Path::new("docs/demo.gif");
        if !p.is_file() {
            return;
        }
        let bytes = fs::read(p).unwrap();
        let profile = GifDeviceProfile {
            max_fps: 5,
            waveform: "A2",
            product: "test".to_string(),
        };
        let mut g = GifPlayer::decode_bytes(&bytes, "demo.gif".to_string(), profile).unwrap();
        assert!(g.width > 0 && g.width <= GIF_INNER_MAX_W);
        assert!(g.height > 0 && g.height <= GIF_INNER_MAX_H);
        assert!(g.frames.len() >= 2);
        let row_bytes = ((g.width + 7) / 8) as usize;
        for f in &g.frames {
            assert_eq!(f.pixels.len(), row_bytes * g.height as usize);
            assert!(f.hold_ms >= 200);
        }
        let now = Instant::now();
        g.next_frame_at = now;
        assert!(g.advance_if_due(now));
        assert_eq!(g.frame_idx, 1 % g.frames.len());
        let mut pm = Pixmap::new(g.width, g.height).unwrap();
        blit_frame_to_pixmap(&mut pm, g.current_frame(), g.width, g.height, 0, 0);
        assert!(pm.data().iter().any(|&v| v == 0));
    }
}

pub fn blit_frame_to_pixmap(pm: &mut Pixmap, frame: &GifFrame, width: u32, height: u32, x: u32, y: u32) {
    let m = crate::render::ui_metrics();
    let pm_w = pm.width();
    let pm_h = pm.height();
    let row_bytes = ((width + 7) / 8) as usize;
    if width == 0 || height == 0 || pm_w == 0 || pm_h == 0 {
        return;
    }

    // Map the logical GIF rectangle to physical pixels (nearest-neighbor keeps 1-bit art crisp).
    let dst_x0 = (m.off_x + x as f32 * m.scale)
        .round()
        .clamp(0.0, pm_w as f32) as u32;
    let dst_y0 = (m.off_y + y as f32 * m.scale)
        .round()
        .clamp(0.0, pm_h as f32) as u32;
    let dst_x1 = (m.off_x + (x + width) as f32 * m.scale)
        .round()
        .clamp(dst_x0 as f32, pm_w as f32) as u32;
    let dst_y1 = (m.off_y + (y + height) as f32 * m.scale)
        .round()
        .clamp(dst_y0 as f32, pm_h as f32) as u32;
    let dst_w = dst_x1.saturating_sub(dst_x0);
    let dst_h = dst_y1.saturating_sub(dst_y0);
    if dst_w == 0 || dst_h == 0 {
        return;
    }

    // Precompute horizontal source columns once per frame instead of doing float math
    // for every destination pixel (especially noticeable at 12 fps on 1264x1680 screens).
    let sx_scale = width as f32 / dst_w as f32;
    let mut x_src = vec![0u32; dst_w as usize];
    for (dx, slot) in x_src.iter_mut().enumerate() {
        *slot = ((((dx as f32) + 0.5) * sx_scale).floor() as u32).min(width - 1);
    }
    let sy_scale = height as f32 / dst_h as f32;
    let pm_w_usize = pm_w as usize;
    let data = pm.data_mut();
    const BLACK: u32 = u32::from_ne_bytes([0, 0, 0, 255]);
    const WHITE: u32 = u32::from_ne_bytes([255, 255, 255, 255]);

    for dy in 0..dst_h {
        let py = dst_y0 + dy;
        let fy = (((dy as f32 + 0.5) * sy_scale).floor() as u32).min(height - 1);
        let row_start = (fy as usize) * row_bytes;
        if row_start + row_bytes > frame.pixels.len() {
            break;
        }
        let src_row = &frame.pixels[row_start..row_start + row_bytes];
        let mut idx = ((py as usize) * pm_w_usize + dst_x0 as usize) * 4;
        for &fx in &x_src {
            let bit = (src_row[(fx >> 3) as usize] >> (7 - (fx & 7))) & 1;
            let px = if bit != 0 { BLACK } else { WHITE };
            // SAFETY: dst_x1/dst_y1 are clamped to the pixmap, so this pixel is in bounds
            // and the 4 bytes start at a multiple of 4 (write_unaligned tolerates alignment).
            unsafe {
                std::ptr::write_unaligned(data.as_mut_ptr().add(idx) as *mut u32, px);
            }
            idx += 4;
        }
    }
}
