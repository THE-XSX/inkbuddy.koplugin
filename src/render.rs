use crate::weather::{
    now_cn, read_battery_info, wmo_desc, CityCandidate, LocMode, WeatherData, PRESET_CITIES,
};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use chrono::{Datelike, NaiveDate, Timelike};
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

pub const WIDTH: u32 = 758;
pub const HEIGHT: u32 = 1024;
pub const STRIDE_PX: u32 = 768;

pub const FB_PATH: &str = "/dev/fb0";
pub const FBINK_BIN: &str = "/mnt/onboard/.adds/koreader/fbink";

const FONT_CJK_PATH: &str = "/mnt/onboard/.adds/koreader/fonts/noto/NotoSansCJKsc-Regular.otf";
const FONT_CJK_BOLD_CANDIDATES: [&str; 2] = [
    "/mnt/onboard/.adds/koreader/fonts/noto/NotoSansCJKsc-Bold.otf",
    "/mnt/onboard/.adds/koreader/fonts/noto/NotoSansCJKsc-Medium.otf",
];
const FONT_BOLD_PATH: &str = "/mnt/onboard/.adds/koreader/fonts/noto/NotoSans-Bold.ttf";
const FONT_MONO_PATH: &str = "/mnt/onboard/.adds/koreader/fonts/droid/DroidSansMono.ttf";

const WEEKDAYS_CN: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

// High-contrast E-Ink palette: soft tonal zones + selective hairline anchors
pub(crate) const INK: u8 = 0; // #000000 pure black
pub(crate) const INK_SUB: u8 = 36; // #242424 dark charcoal (crisp on E-Ink)
pub(crate) const INK_MUTED: u8 = 64; // #404040 auxiliary text
pub(crate) const INK_DISABLED: u8 = 152; // #989898 disabled label
pub(crate) const LINE_LIGHT: u8 = 204; // #CCCCCC light hairline divider
pub(crate) const SURFACE_KEY: u8 = 218; // #DADADA function keys
pub(crate) const SURFACE_TRAY: u8 = 234; // #EAEAEA keyboard tray background
pub(crate) const SURFACE: u8 = 242; // #F2F2F2 soft tonal card/tile
pub(crate) const SURFACE_ALT: u8 = 246; // #F6F6F6 subtle chart/future-day tint
pub(crate) const PAPER: u8 = 255; // #FFFFFF pure white

pub(crate) const MARGIN: f32 = 22.0;
pub(crate) const CONTENT_W: f32 = WIDTH as f32 - 2.0 * MARGIN; // 714.0

/// Physical canvas mapping: the whole UI keeps using the 758x1024 logical layout,
/// but drawing is rasterized directly at the detected physical resolution.
#[derive(Copy, Clone, Debug)]
pub(crate) struct UiMetrics {
    pub scale: f32,
    pub off_x: f32,
    pub off_y: f32,
    pub phys_w: u32,
    pub phys_h: u32,
}

static UI_METRICS: OnceLock<UiMetrics> = OnceLock::new();

fn detect_ui_metrics() -> UiMetrics {
    let fallback = UiMetrics {
        scale: 1.0,
        off_x: 0.0,
        off_y: 0.0,
        phys_w: WIDTH,
        phys_h: HEIGHT,
    };
    #[cfg(unix)]
    {
        if let Ok(file) = OpenOptions::new().read(true).write(true).open(FB_PATH) {
            let layout = query_fb_layout(&file);
            if layout.fb_w > 0 && layout.fb_h > 0 {
                let scale = (layout.fb_w as f32 / WIDTH as f32)
                    .min(layout.fb_h as f32 / HEIGHT as f32)
                    .max(0.1);
                let draw_w = (WIDTH as f32 * scale).round() as u32;
                let draw_h = (HEIGHT as f32 * scale).round() as u32;
                let off_x = ((layout.fb_w.saturating_sub(draw_w)) as f32 * 0.5).round();
                let off_y = ((layout.fb_h.saturating_sub(draw_h)) as f32 * 0.5).round();
                return UiMetrics {
                    scale,
                    off_x,
                    off_y,
                    phys_w: layout.fb_w,
                    phys_h: layout.fb_h,
                };
            }
        }
    }
    fallback
}

pub(crate) fn ui_metrics() -> UiMetrics {
    *UI_METRICS.get_or_init(detect_ui_metrics)
}

pub(crate) fn ui_transform() -> Transform {
    let m = ui_metrics();
    Transform::from_row(m.scale, 0.0, 0.0, m.scale, m.off_x, m.off_y)
}

pub(crate) fn new_screen_pixmap() -> Pixmap {
    let m = ui_metrics();
    Pixmap::new(m.phys_w, m.phys_h).unwrap()
}

// Dashboard tap regions (used by main.rs)
pub const DASH_HEADER_MAX_X: u32 = 540;
pub const DASH_HEADER_MAX_Y: u32 = 118;
pub const DASH_FOOTER_MIN_Y: u32 = 918;

// Partial framebuffer refresh regions (top, left, width, height) for CityEdit and Clock
pub const RECT_IP_STATUS: (u32, u32, u32, u32) = (572, 22, 714, 44);
pub const RECT_SEARCH_BAR: (u32, u32, u32, u32) = (168, 22, 714, 62);
pub const RECT_MANUAL_HEADER_AND_BODY: (u32, u32, u32, u32) = (168, 22, 714, 524);
pub const RECT_MANUAL_MIDDLE: (u32, u32, u32, u32) = (238, 22, 714, 454);
pub const RECT_RESULTS_ONLY: (u32, u32, u32, u32) = (280, 22, 714, 412);
#[allow(dead_code)]
#[allow(dead_code)]
pub const RECT_HERO_COUNTDOWN: (u32, u32, u32, u32) = (60, 16, 726, 298);
pub const RECT_HERO_FULL: (u32, u32, u32, u32) = (58, 16, 726, 334);
pub const RECT_CLOCK_GIF: (u32, u32, u32, u32) = (404, 16, 726, 514);
pub const RECT_CLOCK_TOAST: (u32, u32, u32, u32) = (848, 22, 714, 56);
pub const RECT_FS_TIMER: (u32, u32, u32, u32) = (18, 480, 260, 46);

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum FooterBtn {
    Refresh,
    Clock,
    Exit,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum PartialWave {
    /// 含灰阶的局部卡片（比 GC16 更少闪烁）
    Gl16,
    /// 高灰阶保真局刷（也用于清除 A2 残影）
    Gc16,
    /// 黑白文字/按键/圆点极速局刷
    Du,
    /// 黑白动画极速局刷（GIF 逐帧播放）
    A2,
}

pub(crate) fn read_battery_cached() -> crate::weather::BatteryInfo {
    static CACHE: OnceLock<Mutex<(Instant, crate::weather::BatteryInfo)>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| {
        Mutex::new((Instant::now() - Duration::from_secs(60), read_battery_info()))
    });
    let mut g = lock.lock().unwrap();
    if g.0.elapsed() >= Duration::from_secs(30) {
        g.1 = read_battery_info();
        g.0 = Instant::now();
    }
    g.1.clone()
}

pub struct Fonts {
    #[allow(dead_code)]
    pub cjk: FontArc,
    pub cjk_bold: FontArc,
    pub has_native_cjk_bold: bool,
    pub bold: FontArc,
    pub mono: FontArc,
}

impl Fonts {
    pub fn load() -> Result<Self, String> {
        let cjk_bytes = fs::read(FONT_CJK_PATH).map_err(|e| format!("无法读取中文字体: {}", e))?;
        let cjk_bold_bytes = FONT_CJK_BOLD_CANDIDATES
            .iter()
            .find_map(|p| fs::read(p).ok());
        let bold_bytes = fs::read(FONT_BOLD_PATH).ok();
        let mono_bytes = fs::read(FONT_MONO_PATH).ok();
        Self::from_bytes_with_cjk_bold(
            &cjk_bytes,
            cjk_bold_bytes.as_deref(),
            bold_bytes.as_deref(),
            mono_bytes.as_deref(),
        )
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_bytes(
        cjk_bytes: &[u8],
        bold_bytes: Option<&[u8]>,
        mono_bytes: Option<&[u8]>,
    ) -> Result<Self, String> {
        Self::from_bytes_with_cjk_bold(cjk_bytes, None, bold_bytes, mono_bytes)
    }

    pub fn from_bytes_with_cjk_bold(
        cjk_bytes: &[u8],
        cjk_bold_bytes: Option<&[u8]>,
        bold_bytes: Option<&[u8]>,
        mono_bytes: Option<&[u8]>,
    ) -> Result<Self, String> {
        let cjk = FontArc::try_from_vec(cjk_bytes.to_vec())
            .map_err(|e| format!("解析中文字体失败: {}", e))?;
        let cjk_bold_parsed = cjk_bold_bytes.and_then(|b| FontArc::try_from_vec(b.to_vec()).ok());
        let has_native_cjk_bold = cjk_bold_parsed.is_some();
        let cjk_bold = cjk_bold_parsed.unwrap_or_else(|| cjk.clone());
        let bold = bold_bytes
            .and_then(|b| FontArc::try_from_vec(b.to_vec()).ok())
            .unwrap_or_else(|| cjk_bold.clone());
        let mono = mono_bytes
            .and_then(|b| FontArc::try_from_vec(b.to_vec()).ok())
            .unwrap_or_else(|| cjk.clone());
        Ok(Self {
            cjk,
            cjk_bold,
            has_native_cjk_bold,
            bold,
            mono,
        })
    }
}

#[derive(Copy, Clone)]
pub enum RefreshMode {
    Flash,
    Gc16,
}

#[derive(Clone)]
pub struct EditState {
    pub tab: LocMode,
    pub cur_mode: LocMode,
    pub cur_city: String,
    pub cur_lat: f64,
    pub cur_lon: f64,
    pub city_input: String,
    pub searched: bool,
    pub candidates: Vec<CityCandidate>,
    pub cand_page: usize,
    pub status_msg: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditHit {
    Cancel,
    SwitchTab(LocMode),
    ApplyAutoIp,
    SearchCity,
    InlineClear,
    BackToHot,
    PresetCity(usize),
    SelectCandidate(usize),
    PrevPage,
    NextPage,
    KeyChar(char),
    KeyBackspace,
    KeyClear,
}

#[derive(Copy, Clone)]
pub(crate) struct RectF {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl RectF {
    pub(crate) const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub(crate) fn gray_paint(v: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(v, v, v, 255);
    p.anti_alias = true;
    p
}

pub(crate) fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

pub(crate) fn fill_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    fill: Option<u8>,
    stroke: Option<(u8, f32)>,
) {
    if let Some(path) = round_rect_path(x, y, w, h, r) {
        let tf = ui_transform();
        if let Some(fv) = fill {
            pm.fill_path(&path, &gray_paint(fv), FillRule::Winding, tf, None);
        }
        if let Some((sv, sw)) = stroke {
            let st = Stroke {
                width: sw,
                ..Stroke::default()
            };
            pm.stroke_path(&path, &gray_paint(sv), &st, tf, None);
        }
    }
}

/// Fills a rounded rectangle with a crisp 45-degree diagonal hatch pattern suitable for E-Ink.
fn fill_hatched_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke_w: f32,
) {
    fill_round_rect(pm, x, y, w, h, r, Some(PAPER), None);

    let pad = 0.8;
    let rx0 = x + pad;
    let ry0 = y + pad;
    let rx1 = x + w - pad;
    let ry1 = y + h - pad;
    if rx1 > rx0 && ry1 > ry0 {
        let step = 8.4f32;
        let c_min = rx0 + ry0;
        let c_max = rx1 + ry1;
        let mut c = c_min + 3.0;
        while c < c_max {
            let x_start = rx0.max(c - ry1);
            let x_end = rx1.min(c - ry0);
            if x_end > x_start + 0.3 {
                stroke_line_butt(pm, x_start, c - x_start, x_end, c - x_end, INK, 1.6);
            }
            c += step;
        }
    }

    fill_round_rect(pm, x, y, w, h, r, None, Some((INK, stroke_w)));
}

pub(crate) fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, v: u8) {
    if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w.max(0.5), h.max(0.5)) {
        pm.fill_rect(rect, &gray_paint(v), ui_transform(), None);
    }
}

/// Fills an opaque axis-aligned rectangle directly in physical pixel memory.
/// Used for large paper clears (e.g. the GIF stage) where anti-aliasing is irrelevant.
pub(crate) fn fill_rect_fast(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, v: u8) {
    let m = ui_metrics();
    let pm_w = pm.width();
    let pm_h = pm.height();
    let px0 = ((m.off_x + x * m.scale).floor() as i32).clamp(0, pm_w as i32) as u32;
    let px1 = ((m.off_x + (x + w) * m.scale).ceil() as i32).clamp(px0 as i32, pm_w as i32) as u32;
    let py0 = ((m.off_y + y * m.scale).floor() as i32).clamp(0, pm_h as i32) as u32;
    let py1 = ((m.off_y + (y + h) * m.scale).ceil() as i32).clamp(py0 as i32, pm_h as i32) as u32;
    if px1 <= px0 || py1 <= py0 {
        return;
    }
    let bytes = [v, v, v, 255u8];
    let data = pm.data_mut();
    let row_start = px0 as usize * 4;
    let row_end = px1 as usize * 4;
    for row in py0..py1 {
        let off = row as usize * pm_w as usize * 4;
        for chunk in data[off + row_start..off + row_end].chunks_exact_mut(4) {
            chunk.copy_from_slice(&bytes);
        }
    }
}

pub(crate) fn stroke_line(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, v: u8, width: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(v), &st, ui_transform(), None);
    }
}

pub(crate) fn stroke_line_butt(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, v: u8, width: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width,
            line_cap: LineCap::Butt,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(v), &st, ui_transform(), None);
    }
}

pub(crate) fn fill_circle(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    fill: Option<u8>,
    stroke: Option<(u8, f32)>,
) {
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy, r);
    if let Some(path) = pb.finish() {
        let tf = ui_transform();
        if let Some(fv) = fill {
            pm.fill_path(&path, &gray_paint(fv), FillRule::Winding, tf, None);
        }
        if let Some((sv, sw)) = stroke {
            let st = Stroke {
                width: sw,
                ..Stroke::default()
            };
            pm.stroke_path(&path, &gray_paint(sv), &st, tf, None);
        }
    }
}

pub(crate) fn measure_text(font: &FontArc, fallback: &FontArc, size: f32, text: &str) -> f32 {
    let scale = PxScale::from(size);
    let scaled_main = font.as_scaled(scale);
    let scaled_fb = fallback.as_scaled(scale);
    let mut x = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let mut gid = scaled_main.glyph_id(ch);
        let use_fb = gid.0 == 0 && ch != ' ';
        let adv = if use_fb {
            gid = scaled_fb.glyph_id(ch);
            prev = None;
            scaled_fb.h_advance(gid)
        } else {
            if let Some(p) = prev {
                x += scaled_main.kern(p, gid);
            }
            prev = Some(gid);
            scaled_main.h_advance(gid)
        };
        x += adv;
    }
    x
}

/// Renders crisp, E-Ink bold text using optional faux-bold horizontal thickening
/// and gamma-boosted coverage so thin Regular CJK fonts stay dark and sharp.
fn draw_text_raw(
    pm: &mut Pixmap,
    font: &FontArc,
    fallback: &FontArc,
    size: f32,
    x: f32,
    top_y: f32,
    text: &str,
    gray: u8,
    faux_bold: bool,
) {
    let m = ui_metrics();
    let logical_size = size;
    let size = size * m.scale;
    let x = x * m.scale + m.off_x;
    let top_y = top_y * m.scale + m.off_y;
    let scale = PxScale::from(size);
    let scaled_main = font.as_scaled(scale);
    let scaled_fb = fallback.as_scaled(scale);
    let baseline = top_y + scaled_main.ascent();

    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let data = pm.data_mut();

    // Embolden strokes horizontally (and subtly vertically for large sizes) when no native bold font
    let offsets: &[(f32, f32)] = if faux_bold {
        if logical_size >= 30.0 {
            &[(0.0, 0.0), (1.1, 0.0), (0.0, 0.5)]
        } else {
            &[(0.0, 0.0), (0.85, 0.0)]
        }
    } else {
        &[(0.0, 0.0)]
    };

    let mut cursor_x = x;
    let mut prev = None;

    for ch in text.chars() {
        let mut gid = scaled_main.glyph_id(ch);
        let use_fb = gid.0 == 0 && ch != ' ';
        let (f_ref, adv) = if use_fb {
            gid = scaled_fb.glyph_id(ch);
            (fallback, scaled_fb.h_advance(gid))
        } else {
            if let Some(p) = prev {
                cursor_x += scaled_main.kern(p, gid);
            }
            (font, scaled_main.h_advance(gid))
        };
        prev = if use_fb { None } else { Some(gid) };

        for &(ox_shift, oy_shift) in offsets {
            let glyph = gid.with_scale_and_position(
                scale,
                ab_glyph::point(
                    cursor_x + ox_shift * m.scale,
                    baseline + oy_shift * m.scale,
                ),
            );
            if let Some(outlined) = f_ref.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let ox = bounds.min.x.floor() as i32;
                let oy = bounds.min.y.floor() as i32;
                outlined.draw(|gx, gy, cov| {
                    let px = ox + gx as i32;
                    let py = oy + gy as i32;
                    if px >= 0 && px < pw && py >= 0 && py < ph && cov > 0.02 {
                        // Boost coverage slightly for crisp E-Ink contrast
                        let c = (cov * 1.25).min(1.0);
                        let idx = ((py * pw + px) * 4) as usize;
                        let bg = data[idx] as f32;
                        let out = (bg * (1.0 - c) + (gray as f32) * c)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        // Avoid darkening/lightening less than an earlier pass
                        let final_v = if (gray as f32) < bg {
                            out.min(data[idx])
                        } else {
                            out.max(data[idx])
                        };
                        data[idx] = final_v;
                        data[idx + 1] = final_v;
                        data[idx + 2] = final_v;
                        data[idx + 3] = 255;
                    }
                });
            }
        }
        cursor_x += adv;
    }
}

/// Draws bold CJK-first text (uses native CJK bold if available, otherwise faux-bold).
pub(crate) fn draw_bold_cjk(pm: &mut Pixmap, fonts: &Fonts, size: f32, x: f32, top_y: f32, text: &str, gray: u8) {
    draw_text_raw(
        pm,
        &fonts.cjk_bold,
        &fonts.bold,
        size,
        x,
        top_y,
        text,
        gray,
        !fonts.has_native_cjk_bold,
    );
}

/// Draws bold Latin/numeric-first text with CJK fallback.
pub(crate) fn draw_bold_num(pm: &mut Pixmap, fonts: &Fonts, size: f32, x: f32, top_y: f32, text: &str, gray: u8) {
    draw_text_raw(
        pm,
        &fonts.bold,
        &fonts.cjk_bold,
        size,
        x,
        top_y,
        text,
        gray,
        !fonts.has_native_cjk_bold,
    );
}

/// Draws bold monospace text (coordinates, time ticks).
fn draw_bold_mono(pm: &mut Pixmap, fonts: &Fonts, size: f32, x: f32, top_y: f32, text: &str, gray: u8) {
    draw_text_raw(pm, &fonts.mono, &fonts.cjk_bold, size, x, top_y, text, gray, true);
}

pub(crate) fn draw_centered_bold_cjk(
    pm: &mut Pixmap,
    fonts: &Fonts,
    size: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: &str,
    gray: u8,
) {
    let tw = measure_text(&fonts.cjk_bold, &fonts.bold, size, text);
    let scaled = fonts.cjk_bold.as_scaled(PxScale::from(size));
    let tx = x + (w - tw) * 0.5;
    let ty = y + (h - scaled.ascent() + scaled.descent()) * 0.5;
    draw_bold_cjk(pm, fonts, size, tx, ty, text, gray);
}

pub(crate) fn draw_centered_bold_num(
    pm: &mut Pixmap,
    fonts: &Fonts,
    size: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: &str,
    gray: u8,
) {
    let tw = measure_text(&fonts.bold, &fonts.cjk_bold, size, text);
    let scaled = fonts.bold.as_scaled(PxScale::from(size));
    let cap_h = scaled.ascent() * 0.73;
    let tx = x + (w - tw) * 0.5;
    let ty = y + (h + cap_h) * 0.5 - scaled.ascent();
    draw_bold_num(pm, fonts, size, tx, ty, text, gray);
}

pub(crate) fn fit_text_size(font: &FontArc, fb: &FontArc, pref: f32, min_sz: f32, text: &str, max_w: f32) -> f32 {
    let w0 = measure_text(font, fb, pref, text);
    if w0 <= max_w || w0 <= 0.1 {
        return pref;
    }
    let mut sz = (pref * (max_w / w0)).floor().clamp(min_sz, pref);
    while sz > min_sz && measure_text(font, fb, sz, text) > max_w {
        sz -= 1.0;
    }
    sz
}

pub(crate) fn truncate_text(font: &FontArc, fb: &FontArc, size: f32, text: &str, max_w: f32) -> String {
    if measure_text(font, fb, size, text) <= max_w {
        return text.to_string();
    }
    let ell_w = measure_text(font, fb, size, "…");
    let limit = (max_w - ell_w).max(0.0);
    let scale = PxScale::from(size);
    let sm = font.as_scaled(scale);
    let sf = fb.as_scaled(scale);

    let mut out = String::with_capacity(text.len());
    let mut x = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let mut gid = sm.glyph_id(ch);
        let use_fb = gid.0 == 0 && ch != ' ';
        let step = if use_fb {
            gid = sf.glyph_id(ch);
            prev = None;
            sf.h_advance(gid)
        } else {
            let k = prev.map(|p| sm.kern(p, gid)).unwrap_or(0.0);
            prev = Some(gid);
            k + sm.h_advance(gid)
        };
        if x + step > limit {
            break;
        }
        x += step;
        out.push(ch);
    }
    out.push('…');
    out
}

// =========================================================================
// Crisp Vector Icons
// =========================================================================

fn draw_pin_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy + 0.50 * s);
    pb.cubic_to(
        cx - 0.36 * s,
        cy + 0.14 * s,
        cx - 0.36 * s,
        cy - 0.10 * s,
        cx - 0.36 * s,
        cy - 0.16 * s,
    );
    pb.cubic_to(
        cx - 0.36 * s,
        cy - 0.38 * s,
        cx - 0.20 * s,
        cy - 0.48 * s,
        cx,
        cy - 0.48 * s,
    );
    pb.cubic_to(
        cx + 0.20 * s,
        cy - 0.48 * s,
        cx + 0.36 * s,
        cy - 0.38 * s,
        cx + 0.36 * s,
        cy - 0.16 * s,
    );
    pb.cubic_to(
        cx + 0.36 * s,
        cy - 0.10 * s,
        cx + 0.36 * s,
        cy + 0.14 * s,
        cx,
        cy + 0.50 * s,
    );
    pb.close();
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
    }
    fill_circle(pm, cx, cy - 0.15 * s, 0.13 * s, None, Some((color, stroke_w)));
}

fn draw_search_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let r = 0.32 * s;
    let ccx = cx - 0.08 * s;
    let ccy = cy - 0.08 * s;
    fill_circle(pm, ccx, ccy, r, None, Some((color, stroke_w)));
    stroke_line(pm, ccx + r * 0.72, ccy + r * 0.72, cx + 0.42 * s, cy + 0.42 * s, color, stroke_w);
}

fn draw_wifi_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let base_y = cy + 0.32 * s;
    fill_circle(pm, cx, base_y, 0.08 * s, Some(color), None);
    for (r, dy) in [(0.34 * s, 0.22 * s), (0.58 * s, 0.38 * s)] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx - r * 0.78, base_y - dy);
        pb.quad_to(cx, base_y - dy - r * 0.48, cx + r * 0.78, base_y - dy);
        if let Some(path) = pb.finish() {
            let st = Stroke {
                width: stroke_w,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
        }
    }
}

fn draw_target_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    fill_circle(pm, cx, cy, 0.18 * s, None, Some((color, stroke_w)));
    let inner = 0.30 * s;
    let outer = 0.48 * s;
    stroke_line(pm, cx, cy - outer, cx, cy - inner, color, stroke_w);
    stroke_line(pm, cx, cy + inner, cx, cy + outer, color, stroke_w);
    stroke_line(pm, cx - outer, cy, cx - inner, cy, color, stroke_w);
    stroke_line(pm, cx + inner, cy, cx + outer, cy, color, stroke_w);
}

fn draw_refresh_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let r = 0.36 * s;
    let mut pb = PathBuilder::new();
    let steps = 24;
    for i in 0..=steps {
        let ang = (25.0 + (i as f32) * 290.0 / (steps as f32)).to_radians();
        let px = cx + r * ang.cos();
        let py = cy + r * ang.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
    }
    let end_ang = 315.0f32.to_radians();
    let tip_x = cx + r * end_ang.cos();
    let tip_y = cy + r * end_ang.sin();
    stroke_line(pm, tip_x, tip_y, tip_x, tip_y - 0.25 * s, color, stroke_w);
    stroke_line(pm, tip_x, tip_y, tip_x - 0.25 * s, tip_y, color, stroke_w);
}

fn draw_close_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let d = 0.34 * s;
    stroke_line(pm, cx - d, cy - d, cx + d, cy + d, color, stroke_w);
    stroke_line(pm, cx + d, cy - d, cx - d, cy + d, color, stroke_w);
}

fn draw_backspace_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let hw = 0.56 * s;
    let hh = 0.38 * s;
    let tip = cx - hw;
    let left_body = cx - 0.16 * s;
    let right = cx + hw;
    let mut pb = PathBuilder::new();
    pb.move_to(tip, cy);
    pb.line_to(left_body, cy - hh);
    pb.line_to(right, cy - hh);
    pb.line_to(right, cy + hh);
    pb.line_to(left_body, cy + hh);
    pb.close();
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width: stroke_w,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
    }
    let xd = 0.16 * s;
    let xcx = cx + 0.18 * s;
    stroke_line(pm, xcx - xd, cy - xd, xcx + xd, cy + xd, color, stroke_w);
    stroke_line(pm, xcx + xd, cy - xd, xcx - xd, cy + xd, color, stroke_w);
}

pub(crate) fn draw_clock_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let r = 0.44 * s;
    fill_circle(pm, cx, cy, r, None, Some((color, stroke_w)));
    stroke_line(pm, cx, cy, cx, cy - 0.24 * s, color, stroke_w);
    stroke_line(pm, cx, cy, cx + 0.20 * s, cy + 0.08 * s, color, stroke_w);
}

pub(crate) fn draw_arrow_right_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8, stroke_w: f32) {
    let half = 0.36 * s;
    stroke_line(pm, cx - half, cy, cx + half, cy, color, stroke_w);
    stroke_line(pm, cx + 0.04 * s, cy - 0.30 * s, cx + half, cy, color, stroke_w);
    stroke_line(pm, cx + 0.04 * s, cy + 0.30 * s, cx + half, cy, color, stroke_w);
}

pub(crate) fn draw_droplet_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - 0.44 * s);
    pb.cubic_to(
        cx + 0.36 * s,
        cy - 0.02 * s,
        cx + 0.38 * s,
        cy + 0.42 * s,
        cx,
        cy + 0.42 * s,
    );
    pb.cubic_to(
        cx - 0.38 * s,
        cy + 0.42 * s,
        cx - 0.36 * s,
        cy - 0.02 * s,
        cx,
        cy - 0.44 * s,
    );
    pb.close();
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width: 2.0,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
    }
}

fn draw_wind_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8) {
    let sw = 2.0;
    stroke_line(pm, cx - 0.42 * s, cy - 0.14 * s, cx + 0.18 * s, cy - 0.14 * s, color, sw);
    fill_circle(pm, cx + 0.22 * s, cy - 0.26 * s, 0.12 * s, None, Some((color, sw)));
    stroke_line(pm, cx - 0.42 * s, cy + 0.12 * s, cx + 0.38 * s, cy + 0.12 * s, color, sw);
    stroke_line(pm, cx - 0.42 * s, cy + 0.36 * s, cx + 0.12 * s, cy + 0.36 * s, color, sw);
}

fn draw_sun_small_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8) {
    let sw = 2.0;
    let r = 0.20 * s;
    fill_circle(pm, cx, cy, r, None, Some((color, sw)));
    for deg in (0..360).step_by(45) {
        let rad = (deg as f32).to_radians();
        stroke_line(
            pm,
            cx + rad.cos() * (0.31 * s),
            cy + rad.sin() * (0.31 * s),
            cx + rad.cos() * (0.44 * s),
            cy + rad.sin() * (0.44 * s),
            color,
            sw,
        );
    }
}

fn draw_sunrise_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8) {
    let sw = 2.0;
    let hy = cy + 0.18 * s;
    stroke_line(pm, cx - 0.46 * s, hy, cx + 0.46 * s, hy, color, sw);
    stroke_line(pm, cx - 0.32 * s, hy + 0.20 * s, cx + 0.32 * s, hy + 0.20 * s, color, sw);
    let mut pb = PathBuilder::new();
    let r = 0.24 * s;
    for i in 0..=12 {
        let ang = (180.0 + (i as f32) * 180.0 / 12.0).to_radians();
        let px = cx + r * ang.cos();
        let py = hy + r * ang.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(path) = pb.finish() {
        let st = Stroke {
            width: sw,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(color), &st, ui_transform(), None);
    }
    stroke_line(pm, cx, hy - 0.30 * s, cx, hy - 0.44 * s, color, sw);
}

pub(crate) fn draw_battery_icon(pm: &mut Pixmap, x: f32, y: f32, percent: Option<u8>, charging: bool) {
    fill_round_rect(pm, x, y + 1.0, 30.0, 16.0, 3.0, None, Some((INK, 2.2)));
    stroke_line(pm, x + 33.0, y + 5.5, x + 33.0, y + 12.5, INK, 2.4);
    if let Some(pct) = percent {
        let max_w = 22.0f32;
        let fill_w = (max_w * (pct as f32 / 100.0)).clamp(if pct > 0 { 2.5 } else { 0.0 }, max_w);
        if fill_w > 0.0 {
            fill_round_rect(pm, x + 4.0, y + 4.5, fill_w, 9.0, 1.2, Some(INK), None);
        }
    }
    if charging {
        stroke_line(pm, x + 16.0, y - 1.0, x + 13.0, y + 9.0, INK, 2.0);
        stroke_line(pm, x + 13.0, y + 9.0, x + 17.5, y + 9.0, INK, 2.0);
        stroke_line(pm, x + 17.5, y + 9.0, x + 14.5, y + 19.0, INK, 2.0);
    }
}

fn draw_clean_cloud(pm: &mut Pixmap, cx: f32, cy: f32, w: f32, stroke_w: f32, fill_v: u8) {
    let left_x = cx - w * 0.28;
    let right_x = cx + w * 0.28;
    let bot_y = cy + w * 0.22;

    let mut pb = PathBuilder::new();
    pb.move_to(left_x, bot_y);
    pb.line_to(right_x, bot_y);
    pb.cubic_to(
        cx + w * 0.50,
        bot_y,
        cx + w * 0.50,
        cy - w * 0.14,
        cx + w * 0.24,
        cy - w * 0.16,
    );
    pb.cubic_to(
        cx + w * 0.20,
        cy - w * 0.44,
        cx - w * 0.18,
        cy - w * 0.44,
        cx - w * 0.22,
        cy - w * 0.12,
    );
    pb.cubic_to(
        cx - w * 0.48,
        cy - w * 0.12,
        cx - w * 0.48,
        bot_y,
        left_x,
        bot_y,
    );
    pb.close();

    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &gray_paint(fill_v), FillRule::Winding, ui_transform(), None);
        let st = Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &gray_paint(INK), &st, ui_transform(), None);
    }
}

fn draw_weather_icon(pm: &mut Pixmap, cx: f32, cy: f32, size: f32, code: i32, is_day: i32) {
    let w = (size * 0.05).clamp(2.4, 4.4);
    let r = size * 0.22;

    let draw_sun = |pm: &mut Pixmap, ox: f32, oy: f32, sr: f32| {
        fill_circle(pm, ox, oy, sr, Some(PAPER), Some((INK, w)));
        for deg in (0..360).step_by(45) {
            let rad = (deg as f32).to_radians();
            stroke_line(
                pm,
                ox + rad.cos() * (sr * 1.32),
                oy + rad.sin() * (sr * 1.32),
                ox + rad.cos() * (sr * 1.72),
                oy + rad.sin() * (sr * 1.72),
                INK,
                w,
            );
        }
    };

    match code {
        0 | 1 => {
            if is_day != 0 {
                draw_sun(pm, cx, cy, r * 0.92);
            } else {
                fill_circle(pm, cx, cy, r, Some(INK), Some((INK, w)));
                fill_circle(pm, cx + r * 0.44, cy - r * 0.30, r * 0.78, Some(PAPER), None);
            }
        }
        2 => {
            draw_sun(pm, cx - size * 0.16, cy - size * 0.16, r * 0.68);
            draw_clean_cloud(pm, cx + size * 0.08, cy + size * 0.10, size * 0.78, w, PAPER);
        }
        3 | 45 | 48 => {
            let cy_off = if code == 3 { 0.0 } else { -size * 0.08 };
            draw_clean_cloud(pm, cx, cy + cy_off, size * 0.88, w, PAPER);
            if code == 45 || code == 48 {
                stroke_line(
                    pm,
                    cx - size * 0.32,
                    cy + size * 0.22,
                    cx + size * 0.32,
                    cy + size * 0.22,
                    INK_SUB,
                    w,
                );
                stroke_line(
                    pm,
                    cx - size * 0.26,
                    cy + size * 0.35,
                    cx + size * 0.26,
                    cy + size * 0.35,
                    INK_SUB,
                    w,
                );
            }
        }
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => {
            draw_clean_cloud(pm, cx, cy - size * 0.10, size * 0.82, w, PAPER);
            let drops: &[f32] = if matches!(code, 63 | 65 | 81 | 82) {
                &[-0.18, 0.0, 0.18]
            } else {
                &[-0.14, 0.02, 0.18]
            };
            for dx in drops {
                let x0 = cx + size * dx;
                let y0 = cy + size * 0.20;
                stroke_line(pm, x0, y0, x0 - size * 0.06, y0 + size * 0.17, INK, w);
            }
        }
        71 | 73 | 75 | 77 | 85 | 86 => {
            draw_clean_cloud(pm, cx, cy - size * 0.10, size * 0.82, w, PAPER);
            for dx in [-0.18f32, 0.0, 0.18] {
                fill_circle(
                    pm,
                    cx + size * dx,
                    cy + size * 0.28,
                    (size * 0.052).max(2.4),
                    Some(INK),
                    None,
                );
            }
        }
        95..=99 => {
            draw_clean_cloud(pm, cx, cy - size * 0.12, size * 0.82, w, PAPER);
            let p1 = (cx + size * 0.04, cy + size * 0.14);
            let p2 = (cx - size * 0.08, cy + size * 0.28);
            let p3 = (cx + size * 0.03, cy + size * 0.28);
            let p4 = (cx - size * 0.06, cy + size * 0.44);
            stroke_line(pm, p1.0, p1.1, p2.0, p2.1, INK, w);
            stroke_line(pm, p2.0, p2.1, p3.0, p3.1, INK, w);
            stroke_line(pm, p3.0, p3.1, p4.0, p4.1, INK, w);
        }
        _ => draw_clean_cloud(pm, cx, cy, size * 0.84, w, PAPER),
    }
}

// =========================================================================
// Page 1: Weather Dashboard (High-Contrast, Large Bold E-Ink Typography)
// =========================================================================

pub fn render_dashboard(
    fonts: &Fonts,
    city: &str,
    data: Option<&WeatherData>,
    _refresh_min: u64,
    err_msg: Option<&str>,
    status_note: Option<&str>,
    mode_tag: &str,
) -> Pixmap {
    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);

    let now = now_cn();
    let wd_idx = now.weekday().num_days_from_monday() as usize;
    let bat = read_battery_cached();
    let wf = WIDTH as f32;

    // 1. Header: Open whitespace layout (no heavy divider, no badge box)
    let city_sz = if city.chars().count() > 6 { 34.0 } else { 44.0 };
    let max_city_w = 340.0;
    let disp_city = truncate_text(&fonts.cjk_bold, &fonts.bold, city_sz, city, max_city_w);
    let city_y = if city.chars().count() > 6 { 22.0 } else { 15.0 };
    draw_bold_cjk(&mut pm, fonts, city_sz, MARGIN, city_y, &disp_city, INK);

    let city_w = measure_text(&fonts.cjk_bold, &fonts.bold, city_sz, &disp_city);
    let pill_x = (MARGIN + city_w + 14.0).min(388.0);
    let pill_w = 136.0;
    let pill_h = 40.0;
    let pill_y = 18.0;
    fill_round_rect(
        &mut pm,
        pill_x,
        pill_y,
        pill_w,
        pill_h,
        20.0,
        Some(SURFACE),
        Some((LINE_LIGHT, 1.2)),
    );
    draw_pin_icon(&mut pm, pill_x + 20.0, pill_y + 20.0, 19.0, INK, 2.2);
    draw_centered_bold_cjk(
        &mut pm,
        fonts,
        21.0,
        pill_x + 28.0,
        pill_y,
        pill_w - 32.0,
        pill_h,
        "切换城市",
        INK,
    );

    let date_line = format!(
        "{}月{}日 {}  ·  {}",
        now.month(),
        now.day(),
        WEEKDAYS_CN[wd_idx],
        mode_tag
    );
    draw_bold_cjk(&mut pm, fonts, 23.0, MARGIN, 72.0, &date_line, INK_SUB);

    // Right status block
    let bat_txt_w = measure_text(&fonts.bold, &fonts.cjk_bold, 23.0, &bat.label);
    let bat_tot_w = 35.0 + 8.0 + bat_txt_w;
    let bat_x = wf - MARGIN - bat_tot_w;
    draw_battery_icon(&mut pm, bat_x, 22.0, bat.percent, bat.charging);
    draw_bold_num(&mut pm, fonts, 23.0, bat_x + 42.0, 19.0, &bat.label, INK);

    let upd = status_note
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("更新 {:02}:{:02}", now.hour(), now.minute()));
    let upd_w = measure_text(&fonts.cjk_bold, &fonts.bold, 22.0, &upd);
    draw_bold_cjk(&mut pm, fonts, 22.0, wf - MARGIN - upd_w, 64.0, &upd, INK_SUB);

    // Single crisp anchor rule separating header from weather content
    stroke_line_butt(&mut pm, MARGIN, 108.0, wf - MARGIN, 108.0, INK, 2.0);

    if let (None, Some(w)) = (err_msg, data) {
        let cur = &w.current;
        let daily = &w.daily;
        let hourly = &w.hourly;

        let temp = cur.temperature_2m.round() as i32;
        let apparent = cur.apparent_temperature.round() as i32;
        let hum = cur.relative_humidity_2m.round() as i32;
        let wind = cur.wind_speed_10m.round() as i32;
        let desc = wmo_desc(cur.weather_code);

        let hi_today = daily.temperature_2m_max.first().copied().unwrap_or(0.0).round() as i32;
        let lo_today = daily.temperature_2m_min.first().copied().unwrap_or(0.0).round() as i32;
        let uv_today = daily.uv_index_max.first().copied().unwrap_or(0.0);
        let rain_today = daily
            .precipitation_probability_max
            .first()
            .and_then(|x| *x)
            .unwrap_or(0);
        let sunrise = daily
            .sunrise
            .first()
            .and_then(|s| s.split('T').nth(1))
            .map(|s| &s[..5.min(s.len())])
            .unwrap_or("--:--");
        let sunset = daily
            .sunset
            .first()
            .and_then(|s| s.split('T').nth(1))
            .map(|s| &s[..5.min(s.len())])
            .unwrap_or("--:--");

        // 2. Hero Block (Open typography, single subtle vertical anchor)
        let t_str = format!("{}", temp);
        let t_sz = if t_str.len() >= 3 { 120.0 } else { 150.0 };
        let t_y = if t_str.len() >= 3 { 134.0 } else { 120.0 };
        draw_bold_num(&mut pm, fonts, t_sz, MARGIN, t_y, &t_str, INK);
        let tw = measure_text(&fonts.bold, &fonts.cjk_bold, t_sz, &t_str);
        draw_bold_num(&mut pm, fonts, 46.0, MARGIN + 4.0 + tw, 136.0, "°C", INK);
        let uw = measure_text(&fonts.bold, &fonts.cjk_bold, 46.0, "°C");

        let det_bar_x = (MARGIN + 4.0 + tw + uw + 20.0).clamp(234.0, 326.0);
        stroke_line_butt(&mut pm, det_bar_x, 140.0, det_bar_x, 272.0, INK, 2.5);
        let det_x = det_bar_x + 20.0;
        let icon_cx = wf - MARGIN - 58.0;
        let max_det_w = (icon_cx - 62.0) - det_x;

        let cond_sz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 40.0, 28.0, desc, max_det_w);
        draw_bold_cjk(&mut pm, fonts, cond_sz, det_x, 134.0, desc, INK);

        let feel_txt = format!("体感 {}°", apparent);
        draw_bold_cjk(&mut pm, fonts, 27.0, det_x, 192.0, &feel_txt, INK);

        let range_txt = format!("最高 {}° / 最低 {}°", hi_today, lo_today);
        let range_sz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 27.0, 22.0, &range_txt, max_det_w);
        draw_bold_cjk(&mut pm, fonts, range_sz, det_x, 236.0, &range_txt, INK);

        draw_weather_icon(&mut pm, icon_cx, 206.0, 118.0, cur.weather_code, cur.is_day);

        // 3. 4-Column Soft Tonal Metrics Strip (borderless soft panel + subtle internal hairlines)
        let y_m = 294.0f32;
        let h_m = 112.0f32;
        let col_w = CONTENT_W / 4.0;
        fill_round_rect(&mut pm, MARGIN, y_m, CONTENT_W, h_m, 14.0, Some(SURFACE), None);
        for c in 1..4 {
            let vx = MARGIN + (c as f32) * col_w;
            stroke_line_butt(&mut pm, vx, y_m + 18.0, vx, y_m + h_m - 18.0, LINE_LIGHT, 1.2);
        }

        let metrics = [
            ("相对湿度", format!("{}%", hum), 36.0),
            ("风速", format!("{} km/h", wind), 32.0),
            ("降水/UV", format!("{}% · {:.1}", rain_today, uv_today), 28.0),
            ("日出日落", format!("{}-{}", sunrise, sunset), 26.0),
        ];
        for (idx, (label, val, pref_vsz)) in metrics.iter().enumerate() {
            let x0 = MARGIN + (idx as f32) * col_w;
            let icon_cx = x0 + 22.0;
            let icon_cy = y_m + 28.0;
            match idx {
                0 => draw_droplet_icon(&mut pm, icon_cx, icon_cy, 19.0, INK),
                1 => draw_wind_icon(&mut pm, icon_cx, icon_cy, 19.0, INK),
                2 => draw_sun_small_icon(&mut pm, icon_cx, icon_cy, 19.0, INK),
                _ => draw_sunrise_icon(&mut pm, icon_cx, icon_cy, 19.0, INK),
            }
            let lbl_sz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 22.0, 18.0, label, col_w - 48.0);
            draw_bold_cjk(&mut pm, fonts, lbl_sz, x0 + 38.0, y_m + 15.0, label, INK_SUB);

            let vsz = fit_text_size(&fonts.bold, &fonts.cjk_bold, *pref_vsz, 20.0, val, col_w - 20.0);
            let vy = y_m + 54.0 + (36.0 - vsz) * 0.4;
            draw_bold_num(&mut pm, fonts, vsz, x0 + 12.0, vy, val, INK);
        }

        // 4. 24-Hour Trend Chart (Soft tinted zone + clean baseline, zero outer box stroke)
        let y_c_head = 424.0f32;
        draw_bold_cjk(&mut pm, fonts, 26.0, MARGIN, y_c_head, "未来 24 小时趋势", INK);

        let leg_pop = "降水概率";
        let leg_temp = "气温";
        let pop_w = measure_text(&fonts.cjk_bold, &fonts.bold, 20.0, leg_pop);
        let temp_w = measure_text(&fonts.cjk_bold, &fonts.bold, 20.0, leg_temp);
        let pop_lbl_x = wf - MARGIN - pop_w;
        let pop_swatch_x = pop_lbl_x - 24.0;
        let temp_lbl_x = pop_swatch_x - 18.0 - temp_w;
        let temp_line_x = temp_lbl_x - 26.0;

        stroke_line_butt(&mut pm, temp_line_x, y_c_head + 15.0, temp_line_x + 20.0, y_c_head + 15.0, INK, 3.5);
        draw_bold_cjk(&mut pm, fonts, 20.0, temp_lbl_x, y_c_head + 3.0, leg_temp, INK_SUB);
        fill_hatched_round_rect(&mut pm, pop_swatch_x, y_c_head + 8.0, 18.0, 13.0, 1.5, 1.5);
        draw_bold_cjk(&mut pm, fonts, 20.0, pop_lbl_x, y_c_head + 3.0, leg_pop, INK_SUB);

        let box_y = 464.0f32;
        let box_h = 220.0f32;
        fill_round_rect(&mut pm, MARGIN, box_y, CONTENT_W, box_h, 14.0, Some(SURFACE_ALT), None);

        let now_iso = format!(
            "{:04}-{:02}-{:02}T{:02}:00",
            now.year(),
            now.month(),
            now.day(),
            now.hour()
        );
        let start_idx = hourly
            .time
            .iter()
            .position(|t| t.as_str() >= now_iso.as_str())
            .unwrap_or(0);
        let end_idx = (start_idx + 25)
            .min(hourly.time.len())
            .min(hourly.temperature_2m.len());

        if end_idx > start_idx + 1 {
            let indices: Vec<usize> = (start_idx..end_idx).step_by(3).collect();
            let n = indices.len();

            let base_y = box_y + 170.0;
            stroke_line_butt(&mut pm, MARGIN + 20.0, base_y, wf - MARGIN - 20.0, base_y, LINE_LIGHT, 1.4);

            if n >= 2 {
                let mut tmin = f64::INFINITY;
                let mut tmax = f64::NEG_INFINITY;
                for &idx in &indices {
                    let v = hourly.temperature_2m[idx];
                    if v < tmin { tmin = v; }
                    if v > tmax { tmax = v; }
                }
                let span = (tmax - tmin).max(2.0);
                let px0 = MARGIN + 46.0;
                let px1 = wf - MARGIN - 46.0;
                let top_y = box_y + 38.0;
                let bot_y = box_y + 92.0; // Keep >=20px clearance above max precipitation labels

                let mid_y = (top_y + bot_y) * 0.5;
                stroke_line_butt(&mut pm, MARGIN + 24.0, mid_y, wf - MARGIN - 24.0, mid_y, SURFACE_KEY, 1.0);

                let mut pts = Vec::with_capacity(n);
                let mut min_k = 0usize;
                let mut max_k = 0usize;
                for (k, &idx) in indices.iter().enumerate() {
                    let x = px0 + (px1 - px0) * (k as f32) / ((n - 1) as f32);
                    let temp_v = hourly.temperature_2m[idx];
                    let y = bot_y - (bot_y - top_y) * (((temp_v - tmin) / span) as f32);
                    if temp_v <= hourly.temperature_2m[indices[min_k]] {
                        min_k = k;
                    }
                    if temp_v >= hourly.temperature_2m[indices[max_k]] {
                        max_k = k;
                    }
                    pts.push((x, y, idx));
                }

                // 1) Hatched precipitation bars behind curve (capped at 32px)
                for &(x, _, idx) in &pts {
                    let pop = hourly
                        .precipitation_probability
                        .get(idx)
                        .and_then(|v| *v)
                        .unwrap_or(0);
                    if pop > 0 {
                        let bh = (32.0 * (pop as f32 / 100.0)).max(8.0);
                        let bw = 26.0;
                        let by = base_y - bh;
                        fill_hatched_round_rect(&mut pm, x - bw * 0.5, by, bw, bh, 2.0, 1.4);
                        let plbl = format!("{}%", pop);
                        let pw = measure_text(&fonts.bold, &fonts.cjk_bold, 18.0, &plbl);
                        draw_bold_num(&mut pm, fonts, 18.0, x - pw * 0.5, by - 21.0, &plbl, INK_SUB);
                    }
                }

                // 2) Smooth cubic Bezier temperature curve
                let mut pb = PathBuilder::new();
                pb.move_to(pts[0].0, pts[0].1);
                for i in 0..(pts.len() - 1) {
                    let (x0, y0, _) = pts[i];
                    let (x1, y1, _) = pts[i + 1];
                    let cx = (x0 + x1) * 0.5;
                    pb.cubic_to(cx, y0, cx, y1, x1, y1);
                }
                if let Some(path) = pb.finish() {
                    let st = Stroke {
                        width: 3.6,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    pm.stroke_path(&path, &gray_paint(INK), &st, ui_transform(), None);
                }

                // 3) Extrema highlighted nodes, bold temp & hour labels
                for (k, &(x, y, idx)) in pts.iter().enumerate() {
                    let is_extrema = k == min_k || k == max_k;
                    fill_circle(
                        &mut pm,
                        x,
                        y,
                        if is_extrema { 5.8 } else { 5.0 },
                        Some(if is_extrema { INK } else { PAPER }),
                        Some((INK, 2.6)),
                    );
                    let tlbl = format!("{}°", hourly.temperature_2m[idx].round() as i32);
                    let tw = measure_text(&fonts.bold, &fonts.cjk_bold, 23.0, &tlbl);
                    draw_bold_num(&mut pm, fonts, 23.0, x - tw * 0.5, y - 32.0, &tlbl, INK);

                    let hh = hourly.time[idx]
                        .split('T')
                        .nth(1)
                        .map(|s| &s[..2.min(s.len())])
                        .unwrap_or("00");
                    let htxt = format!("{}h", hh);
                    let hw = measure_text(&fonts.mono, &fonts.cjk_bold, 21.0, &htxt);
                    draw_bold_mono(&mut pm, fonts, 21.0, x - hw * 0.5, base_y + 10.0, &htxt, INK_SUB);
                }
            }
        }

        // 5. Compact 5-Day Forecast Strip (Soft tonal tiles, Today anchored by a crisp 2px border)
        let y_d_head = 702.0f32;
        draw_bold_cjk(&mut pm, fonts, 26.0, MARGIN, y_d_head, "未来 5 日预报", INK);
        let sub_r = "最高 / 最低";
        let sub_rw = measure_text(&fonts.cjk_bold, &fonts.bold, 20.0, sub_r);
        draw_bold_cjk(&mut pm, fonts, 20.0, wf - MARGIN - sub_rw, y_d_head + 4.0, sub_r, INK_SUB);

        let day_gap = 8.0f32;
        let day_w = (CONTENT_W - 4.0 * day_gap) / 5.0; // 136.4
        let y_dc0 = 742.0f32;
        let card_h = 152.0f32;

        for i in 0..daily.time.len().min(5) {
            let dx0 = MARGIN + (i as f32) * (day_w + day_gap);
            if i == 0 {
                fill_round_rect(&mut pm, dx0, y_dc0, day_w, card_h, 12.0, Some(SURFACE), Some((INK, 2.0)));
            } else {
                fill_round_rect(&mut pm, dx0, y_dc0, day_w, card_h, 12.0, Some(SURFACE_ALT), None);
            }

            let dt = NaiveDate::parse_from_str(&daily.time[i], "%Y-%m-%d")
                .unwrap_or_else(|_| now.date_naive());
            let dname = match i {
                0 => "今天",
                1 => "明天",
                _ => WEEKDAYS_CN[dt.weekday().num_days_from_monday() as usize],
            };
            draw_bold_cjk(&mut pm, fonts, 23.0, dx0 + 10.0, y_dc0 + 10.0, dname, INK);
            let md = format!("{}/{}", dt.month(), dt.day());
            let md_w = measure_text(&fonts.bold, &fonts.cjk_bold, 18.0, &md);
            draw_bold_num(&mut pm, fonts, 18.0, dx0 + day_w - 10.0 - md_w, y_dc0 + 14.0, &md, INK_SUB);

            let dcode = daily.weather_code.get(i).copied().unwrap_or(2);
            draw_weather_icon(&mut pm, dx0 + day_w * 0.5, y_dc0 + 74.0, 52.0, dcode, 1);

            let dhi = daily.temperature_2m_max.get(i).copied().unwrap_or(0.0).round() as i32;
            let dlo = daily.temperature_2m_min.get(i).copied().unwrap_or(0.0).round() as i32;
            let hi_str = format!("{}°", dhi);
            let lo_str = format!("/{}°", dlo);
            let mut hi_sz = 27.0f32;
            let mut lo_sz = 23.0f32;
            while hi_sz > 20.0
                && measure_text(&fonts.bold, &fonts.cjk_bold, hi_sz, &hi_str)
                    + measure_text(&fonts.bold, &fonts.cjk_bold, lo_sz, &lo_str)
                    > day_w - 10.0
            {
                hi_sz -= 1.0;
                lo_sz -= 1.0;
            }
            let hi_w = measure_text(&fonts.bold, &fonts.cjk_bold, hi_sz, &hi_str);
            let lo_w = measure_text(&fonts.bold, &fonts.cjk_bold, lo_sz, &lo_str);
            let tx = dx0 + (day_w - (hi_w + lo_w)) * 0.5;
            let hi_asc = fonts.bold.as_scaled(PxScale::from(hi_sz)).ascent();
            let lo_asc = fonts.bold.as_scaled(PxScale::from(lo_sz)).ascent();
            let hi_y = y_dc0 + 112.0;
            let lo_y = hi_y + (hi_asc - lo_asc);
            draw_bold_num(&mut pm, fonts, hi_sz, tx, hi_y, &hi_str, INK);
            draw_bold_num(&mut pm, fonts, lo_sz, tx + hi_w, lo_y, &lo_str, INK_SUB);
        }
    } else {
        fill_round_rect(&mut pm, MARGIN, 140.0, CONTENT_W, 260.0, 12.0, Some(SURFACE), None);
        draw_bold_cjk(&mut pm, fonts, 38.0, MARGIN + 26.0, 178.0, "天气数据获取失败", INK);
        draw_bold_cjk(
            &mut pm,
            fonts,
            26.0,
            MARGIN + 26.0,
            246.0,
            err_msg.unwrap_or("请检查 Wi-Fi 网络连接"),
            INK_SUB,
        );
        draw_bold_cjk(
            &mut pm,
            fonts,
            26.0,
            MARGIN + 26.0,
            298.0,
            "可点击下方「刷新天气」重试",
            INK_SUB,
        );
    }

    // 6. Footer Action Bar (Subtle 1px hairline anchor above action bar)
    stroke_line_butt(&mut pm, MARGIN, 916.0, wf - MARGIN, 916.0, LINE_LIGHT, 1.2);
    draw_footer_button(&mut pm, fonts, FooterBtn::Refresh, "刷新天气");
    draw_footer_button(&mut pm, fonts, FooterBtn::Clock, "时钟");
    draw_footer_button(&mut pm, fonts, FooterBtn::Exit, "返回阅读");

    pm
}

fn footer_button_rect(btn: FooterBtn) -> RectF {
    let y = 936.0f32;
    let h = 56.0f32;
    match btn {
        FooterBtn::Refresh => RectF::new(MARGIN, y, 216.0, h),
        FooterBtn::Clock => {
            let w = 180.0f32;
            let x = (WIDTH as f32 - w) * 0.5;
            RectF::new(x, y, w, h)
        }
        FooterBtn::Exit => {
            let w = 216.0f32;
            let x = WIDTH as f32 - MARGIN - w;
            RectF::new(x, y, w, h)
        }
    }
}

fn draw_footer_button(pm: &mut Pixmap, fonts: &Fonts, btn: FooterBtn, label: &str) {
    let r = footer_button_rect(btn);
    let bg = if btn == FooterBtn::Exit { INK } else { SURFACE };
    let fg = if btn == FooterBtn::Exit { PAPER } else { INK };
    let border = if btn == FooterBtn::Exit {
        None
    } else {
        Some((LINE_LIGHT, 1.2))
    };

    fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(bg), border);

    let txt_w = measure_text(&fonts.cjk_bold, &fonts.bold, 24.0, label);
    let icon_gap = 8.0f32;
    let icon_sz = 21.0f32;
    let total_w = txt_w + icon_gap + icon_sz;
    let start_x = r.x + (r.w - total_w) * 0.5;
    let cy = r.y + r.h * 0.5;
    let scaled = fonts.cjk_bold.as_scaled(PxScale::from(24.0));
    let txt_y = r.y + (r.h - scaled.ascent() + scaled.descent()) * 0.5;

    match btn {
        FooterBtn::Refresh => {
            draw_refresh_icon(pm, start_x + icon_sz * 0.5, cy, icon_sz, fg, 2.6);
            draw_bold_cjk(pm, fonts, 24.0, start_x + icon_sz + icon_gap, txt_y, label, fg);
        }
        FooterBtn::Clock => {
            draw_clock_icon(pm, start_x + icon_sz * 0.5, cy, icon_sz, fg, 2.4);
            draw_bold_cjk(pm, fonts, 24.0, start_x + icon_sz + icon_gap, txt_y, label, fg);
        }
        FooterBtn::Exit => {
            draw_bold_cjk(pm, fonts, 24.0, start_x, txt_y, label, fg);
            draw_arrow_right_icon(pm, start_x + txt_w + icon_gap + icon_sz * 0.5, cy, icon_sz, fg, 2.6);
        }
    }
}

// =========================================================================
// Page 2: City & Location Settings (Large Bold E-Ink Typography)
// =========================================================================

fn cancel_btn_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 112.0, 18.0, 112.0, 46.0)
}

fn segmented_rect() -> RectF {
    RectF::new(MARGIN, 94.0, CONTENT_W, 58.0)
}

fn tab_rect(idx: usize) -> RectF {
    let seg = segmented_rect();
    let pad = 4.0;
    let gap = 4.0;
    let tw = (seg.w - 2.0 * pad - gap) * 0.5;
    RectF::new(seg.x + pad + (idx as f32) * (tw + gap), seg.y + pad, tw, seg.h - 2.0 * pad)
}

fn ip_cta_rect() -> RectF {
    RectF::new(MARGIN, 494.0, CONTENT_W, 68.0)
}

fn search_bar_rect() -> RectF {
    RectF::new(MARGIN, 168.0, CONTENT_W, 62.0)
}

fn inline_clear_rect() -> RectF {
    let sb = search_bar_rect();
    RectF::new(sb.x + sb.w - 110.0, sb.y + 10.0, 98.0, 42.0)
}

fn back_to_hot_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 180.0, 238.0, 180.0, 38.0)
}

fn preset_chip_rect(i: usize) -> RectF {
    let r = (i / 5) as f32;
    let c = (i % 5) as f32;
    let gap = 10.0;
    let cw = (CONTENT_W - 4.0 * gap) / 5.0;
    let ch = 74.0;
    RectF::new(MARGIN + c * (cw + gap), 286.0 + r * (ch + 12.0), cw, ch)
}

fn result_row_rect(i: usize) -> RectF {
    RectF::new(MARGIN, 286.0 + (i as f32) * 64.0, CONTENT_W, 64.0)
}

fn prev_page_rect() -> RectF {
    RectF::new(MARGIN, 626.0, 178.0, 54.0)
}

fn next_page_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 178.0, 626.0, 178.0, 54.0)
}

#[derive(Copy, Clone)]
pub(crate) enum KeyStyle {
    Letter,
    Fn,
    Submit,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum QwertyAction {
    Char(char),
    Backspace,
    Clear,
    Submit,
}

pub(crate) struct QwertyKey {
    pub(crate) rect: RectF,
    pub(crate) label: &'static str,
    pub(crate) action: QwertyAction,
    pub(crate) style: KeyStyle,
}

pub(crate) const KEYBOARD_TRAY_Y: f32 = 700.0;

pub(crate) fn qwerty_keys() -> Vec<QwertyKey> {
    let mut keys = Vec::with_capacity(31);
    let tray_pad = 18.0f32;
    let inner_w = WIDTH as f32 - 2.0 * tray_pad; // 722
    let gap = 7.0f32;
    let kh = 62.0f32;
    let row_step = 72.0f32;
    let y0 = KEYBOARD_TRAY_Y + 18.0; // 718

    const R0: [(&str, char); 10] = [
        ("Q", 'q'), ("W", 'w'), ("E", 'e'), ("R", 'r'), ("T", 't'),
        ("Y", 'y'), ("U", 'u'), ("I", 'i'), ("O", 'o'), ("P", 'p'),
    ];
    let w0 = (inner_w - 9.0 * gap) / 10.0;
    for (i, &(lbl, ch)) in R0.iter().enumerate() {
        keys.push(QwertyKey {
            rect: RectF::new(tray_pad + (i as f32) * (w0 + gap), y0, w0, kh),
            label: lbl,
            action: QwertyAction::Char(ch),
            style: KeyStyle::Letter,
        });
    }

    const R1: [(&str, char); 9] = [
        ("A", 'a'), ("S", 's'), ("D", 'd'), ("F", 'f'), ("G", 'g'),
        ("H", 'h'), ("J", 'j'), ("K", 'k'), ("L", 'l'),
    ];
    let indent1 = 26.0f32;
    let inner1 = inner_w - 2.0 * indent1;
    let w1 = (inner1 - 8.0 * gap) / 9.0;
    for (i, &(lbl, ch)) in R1.iter().enumerate() {
        keys.push(QwertyKey {
            rect: RectF::new(tray_pad + indent1 + (i as f32) * (w1 + gap), y0 + row_step, w1, kh),
            label: lbl,
            action: QwertyAction::Char(ch),
            style: KeyStyle::Letter,
        });
    }

    const R2: [(&str, char); 7] = [
        ("Z", 'z'), ("X", 'x'), ("C", 'c'), ("V", 'v'), ("B", 'b'), ("N", 'n'), ("M", 'm'),
    ];
    let u2 = (inner_w - 7.0 * gap) / 9.35;
    let mut x2 = tray_pad;
    for &(lbl, ch) in R2.iter() {
        keys.push(QwertyKey {
            rect: RectF::new(x2, y0 + 2.0 * row_step, u2, kh),
            label: lbl,
            action: QwertyAction::Char(ch),
            style: KeyStyle::Letter,
        });
        x2 += u2 + gap;
    }
    keys.push(QwertyKey {
        rect: RectF::new(x2, y0 + 2.0 * row_step, tray_pad + inner_w - x2, kh),
        label: "退格",
        action: QwertyAction::Backspace,
        style: KeyStyle::Fn,
    });

    let u3 = (inner_w - 2.0 * gap) / 8.5;
    let w_clr = u3 * 1.6;
    let w_spc = u3 * 4.4;
    let x_spc = tray_pad + w_clr + gap;
    let x_sub = x_spc + w_spc + gap;
    let w_sub = tray_pad + inner_w - x_sub;
    let y3 = y0 + 3.0 * row_step;

    keys.push(QwertyKey {
        rect: RectF::new(tray_pad, y3, w_clr, kh),
        label: "清空",
        action: QwertyAction::Clear,
        style: KeyStyle::Fn,
    });
    keys.push(QwertyKey {
        rect: RectF::new(x_spc, y3, w_spc, kh),
        label: "空格",
        action: QwertyAction::Char(' '),
        style: KeyStyle::Letter,
    });
    keys.push(QwertyKey {
        rect: RectF::new(x_sub, y3, w_sub, kh),
        label: "确定",
        action: QwertyAction::Submit,
        style: KeyStyle::Submit,
    });

    keys
}

pub(crate) fn draw_qwerty_keyboard(pm: &mut Pixmap, fonts: &Fonts, submit_label: &str) {
    fill_rect(pm, 0.0, KEYBOARD_TRAY_Y, WIDTH as f32, HEIGHT as f32 - KEYBOARD_TRAY_Y, SURFACE_TRAY);
    stroke_line_butt(pm, 0.0, KEYBOARD_TRAY_Y, WIDTH as f32, KEYBOARD_TRAY_Y, LINE_LIGHT, 1.5);

    for kb in qwerty_keys() {
        let r = kb.rect;
        let label = if matches!(kb.action, QwertyAction::Submit) {
            submit_label
        } else {
            kb.label
        };
        let (bg, fg, fsz, is_letter) = match kb.style {
            KeyStyle::Letter => {
                if kb.label == "空格" {
                    (PAPER, INK, 23.0, false)
                } else {
                    (PAPER, INK, 28.0, true)
                }
            }
            KeyStyle::Fn => (SURFACE_KEY, INK, 23.0, false),
            KeyStyle::Submit => (INK, PAPER, 23.0, false),
        };
        fill_round_rect(pm, r.x, r.y, r.w, r.h, 8.0, Some(bg), None);
        if matches!(kb.action, QwertyAction::Backspace) {
            let tw = measure_text(&fonts.cjk_bold, &fonts.bold, fsz, label);
            let iw = 24.0f32;
            let gap = 7.0f32;
            let sx = r.x + (r.w - (iw + gap + tw)) * 0.5;
            draw_backspace_icon(pm, sx + iw * 0.5, r.y + r.h * 0.5, iw, fg, 2.2);
            draw_bold_cjk(pm, fonts, fsz, sx + iw + gap, r.y + (r.h - fsz) * 0.5 - fsz * 0.08, label, fg);
        } else if is_letter {
            draw_centered_bold_num(pm, fonts, fsz, r.x, r.y, r.w, r.h, label, fg);
        } else {
            draw_centered_bold_cjk(pm, fonts, fsz, r.x, r.y, r.w, r.h, label, fg);
        }
    }
}

pub(crate) fn hit_test_qwerty(x: f32, y: f32) -> Option<QwertyAction> {
    for kb in qwerty_keys() {
        if kb.rect.contains(x, y) {
            return Some(kb.action);
        }
    }
    None
}

struct KeyButton {
    rect: RectF,
    #[allow(dead_code)]
    label: &'static str,
    hit: EditHit,
}

fn keyboard_buttons() -> Vec<KeyButton> {
    qwerty_keys()
        .into_iter()
        .map(|k| KeyButton {
            rect: k.rect,
            label: k.label,
            hit: match k.action {
                QwertyAction::Char(c) => EditHit::KeyChar(c),
                QwertyAction::Backspace => EditHit::KeyBackspace,
                QwertyAction::Clear => EditHit::KeyClear,
                QwertyAction::Submit => EditHit::SearchCity,
            },
        })
        .collect()
}

fn format_coord_dms(lat: f64, lon: f64) -> String {
    let ns = if lat >= 0.0 { "N" } else { "S" };
    let ew = if lon >= 0.0 { "E" } else { "W" };
    format!("{:.4}° {}, {:.4}° {}", lat.abs(), ns, lon.abs(), ew)
}

pub fn render_city_edit(fonts: &Fonts, st: &EditState) -> Pixmap {
    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);

    // Header with single clean anchor line
    draw_bold_cjk(&mut pm, fonts, 36.0, MARGIN, 18.0, "城市与定位设置", INK);
    let cbtn = cancel_btn_rect();
    fill_round_rect(
        &mut pm,
        cbtn.x,
        cbtn.y,
        cbtn.w,
        cbtn.h,
        10.0,
        Some(SURFACE),
        Some((LINE_LIGHT, 1.2)),
    );
    draw_centered_bold_cjk(&mut pm, fonts, 22.0, cbtn.x, cbtn.y, cbtn.w, cbtn.h, "取消", INK);
    stroke_line_butt(&mut pm, MARGIN, 78.0, WIDTH as f32 - MARGIN, 78.0, INK, 2.0);

    // Segmented Mode Switcher (Soft track, solid active pill — zero harsh outer border)
    let seg = segmented_rect();
    fill_round_rect(&mut pm, seg.x, seg.y, seg.w, seg.h, 10.0, Some(SURFACE), None);
    let tabs = [
        (LocMode::Auto, "IP 自动定位"),
        (LocMode::City, "手动输入城市"),
    ];
    for (i, (mode, label)) in tabs.iter().enumerate() {
        let tr = tab_rect(i);
        let active = st.tab == *mode;
        if active {
            fill_round_rect(&mut pm, tr.x, tr.y, tr.w, tr.h, 7.0, Some(INK), None);
        }
        let fg = if active { PAPER } else { INK };
        let txt_w = measure_text(&fonts.cjk_bold, &fonts.bold, 24.0, label);
        let icon_sz = 21.0;
        let gap = 10.0;
        let sx = tr.x + (tr.w - (icon_sz + gap + txt_w)) * 0.5;
        let cy = tr.y + tr.h * 0.5;
        if *mode == LocMode::Auto {
            draw_wifi_icon(&mut pm, sx + icon_sz * 0.5, cy, icon_sz, fg, 2.4);
        } else {
            draw_search_icon(&mut pm, sx + icon_sz * 0.5, cy, icon_sz, fg, 2.4);
        }
        draw_bold_cjk(&mut pm, fonts, 24.0, sx + icon_sz + gap, tr.y + 11.0, label, fg);
    }

    match st.tab {
        LocMode::Auto => render_ip_tab(&mut pm, fonts, st),
        LocMode::City => render_manual_tab(&mut pm, fonts, st),
    }

    pm
}

fn render_ip_tab(pm: &mut Pixmap, fonts: &Fonts, st: &EditState) {
    let card_y = 174.0f32;
    let card_h = 296.0f32;
    fill_round_rect(pm, MARGIN, card_y, CONTENT_W, card_h, 14.0, Some(SURFACE), None);

    // IP Hero row
    let badge_x = MARGIN + 24.0;
    let badge_y = card_y + 22.0;
    fill_round_rect(pm, badge_x, badge_y, 62.0, 62.0, 14.0, Some(PAPER), None);
    draw_pin_icon(pm, badge_x + 31.0, badge_y + 31.0, 32.0, INK, 2.5);

    let title_x = badge_x + 78.0;
    let city_disp = truncate_text(&fonts.cjk_bold, &fonts.bold, 32.0, &st.cur_city, 310.0);
    draw_bold_cjk(pm, fonts, 32.0, title_x, badge_y - 2.0, &city_disp, INK);
    draw_bold_cjk(pm, fonts, 20.0, title_x, badge_y + 38.0, "Wi-Fi 公网 IP 自动识别", INK_SUB);

    let tag_txt = if st.cur_mode == LocMode::Auto { "当前生效中" } else { "未启用" };
    let tag_w = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, tag_txt) + 26.0;
    let tag_x = MARGIN + CONTENT_W - 24.0 - tag_w;
    fill_round_rect(pm, tag_x, badge_y + 14.0, tag_w, 36.0, 18.0, Some(PAPER), Some((INK, 1.5)));
    draw_centered_bold_cjk(pm, fonts, 19.0, tag_x, badge_y + 14.0, tag_w, 36.0, tag_txt, INK);

    // Key-value list (one light hairline separator below hero)
    let inner_x0 = MARGIN + 24.0;
    let inner_x1 = MARGIN + CONTENT_W - 24.0;
    stroke_line_butt(pm, inner_x0, card_y + 100.0, inner_x1, card_y + 100.0, LINE_LIGHT, 1.4);
    let coord_str = format_coord_dms(st.cur_lat, st.cur_lon);
    let rows = [
        ("当前经纬度", coord_str.as_str(), true),
        ("定位来源", "Wi-Fi 公网 IP", false),
        ("刷新策略", "每次刷新自动校准位置", false),
    ];
    for (i, &(k, v, is_mono)) in rows.iter().enumerate() {
        let ry = card_y + 118.0 + (i as f32) * 54.0;
        draw_bold_cjk(pm, fonts, 23.0, inner_x0, ry, k, INK_SUB);
        if is_mono {
            let vw = measure_text(&fonts.mono, &fonts.cjk_bold, 22.0, v);
            draw_bold_mono(pm, fonts, 22.0, inner_x1 - vw, ry + 1.0, v, INK);
        } else {
            let vw = measure_text(&fonts.cjk_bold, &fonts.bold, 23.0, v);
            draw_bold_cjk(pm, fonts, 23.0, inner_x1 - vw, ry, v, INK);
        }
    }

    // Primary CTA Button
    let cta = ip_cta_rect();
    fill_round_rect(pm, cta.x, cta.y, cta.w, cta.h, 10.0, Some(INK), None);
    let cta_lbl = "立即通过 Wi-Fi IP 定位并应用";
    let lw = measure_text(&fonts.cjk_bold, &fonts.bold, 25.0, cta_lbl);
    let sx = cta.x + (cta.w - (24.0 + 10.0 + lw)) * 0.5;
    draw_target_icon(pm, sx + 12.0, cta.y + cta.h * 0.5, 24.0, PAPER, 2.5);
    draw_bold_cjk(pm, fonts, 25.0, sx + 34.0, cta.y + 18.0, cta_lbl, PAPER);

    // Optional live status line (partial refresh target RECT_IP_STATUS)
    if !st.status_msg.is_empty() {
        draw_bold_cjk(pm, fonts, 22.0, MARGIN, 578.0, &st.status_msg, INK);
    }

    // Tip text with a single clean left accent bar (instead of a 4-sided box)
    let tip_y = 632.0f32;
    fill_rect(pm, MARGIN + 4.0, tip_y + 4.0, 4.0, 126.0, LINE_LIGHT);
    let tx = MARGIN + 22.0;
    draw_bold_cjk(pm, fonts, 21.0, tx, tip_y, "说明：开启 IP 自动定位后，切换网络或", INK);
    draw_bold_cjk(pm, fonts, 21.0, tx, tip_y + 34.0, "出行时刷新天气即可自动更新城市。若", INK_SUB);
    draw_bold_cjk(pm, fonts, 21.0, tx, tip_y + 68.0, "使用代理或手机热点导致定位偏差，请", INK_SUB);
    draw_bold_cjk(pm, fonts, 21.0, tx, tip_y + 102.0, "切换至「手动输入城市」固定所在城市。", INK_SUB);
}

fn render_manual_tab(pm: &mut Pixmap, fonts: &Fonts, st: &EditState) {
    // 1. Unified Full-Width Search Bar
    let sb = search_bar_rect();
    fill_round_rect(pm, sb.x, sb.y, sb.w, sb.h, 10.0, Some(PAPER), Some((INK, 2.0)));
    draw_search_icon(pm, sb.x + 28.0, sb.y + sb.h * 0.5, 24.0, INK, 2.5);

    let text_x = sb.x + 54.0;
    if st.city_input.is_empty() {
        draw_bold_cjk(
            pm,
            fonts,
            22.0,
            text_x,
            sb.y + 18.0,
            "输入拼音或英文城市名（如 Hangzhou）",
            INK_MUTED,
        );
    } else {
        let disp = truncate_text(&fonts.bold, &fonts.cjk_bold, 30.0, &st.city_input, sb.w - 182.0);
        draw_bold_num(pm, fonts, 30.0, text_x, sb.y + 14.0, &disp, INK);
        let tw = measure_text(&fonts.bold, &fonts.cjk_bold, 30.0, &disp);
        fill_rect(pm, text_x + tw + 4.0, sb.y + 15.0, 3.0, 32.0, INK);

        let clr = inline_clear_rect();
        fill_round_rect(pm, clr.x, clr.y, clr.w, clr.h, 8.0, Some(SURFACE), None);
        let clbl = "清空";
        let clw = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, clbl);
        let ctot = 14.0 + 6.0 + clw;
        let csx = clr.x + (clr.w - ctot) * 0.5;
        draw_close_icon(pm, csx + 7.0, clr.y + clr.h * 0.5, 14.0, INK, 2.2);
        draw_bold_cjk(pm, fonts, 19.0, csx + 20.0, clr.y + 10.0, clbl, INK);
    }

    // 2. Middle Area (fixed vertical space)
    if !st.searched {
        draw_bold_cjk(pm, fonts, 22.0, MARGIN, 244.0, "常用城市快捷切换", INK);
        let right_msg = if st.status_msg.is_empty() {
            "可输入拼音搜全球"
        } else {
            st.status_msg.as_str()
        };
        let rw = measure_text(&fonts.cjk_bold, &fonts.bold, 20.0, right_msg);
        let rcol = if st.status_msg.is_empty() { INK_SUB } else { INK };
        draw_bold_cjk(pm, fonts, 20.0, WIDTH as f32 - MARGIN - rw, 246.0, right_msg, rcol);

        for (i, &(cname, _, _)) in PRESET_CITIES.iter().enumerate() {
            let r = preset_chip_rect(i);
            let selected = !st.cur_city.is_empty() && st.cur_city.starts_with(cname);
            // Soft borderless tiles — only selected city gets a crisp outline + dot
            if selected {
                fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(SURFACE), Some((INK, 2.2)));
                fill_circle(pm, r.x + r.w - 11.0, r.y + 11.0, 4.2, Some(INK), None);
            } else {
                fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(SURFACE), None);
            }
            let csz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 28.0, 22.0, cname, r.w - 16.0);
            draw_centered_bold_cjk(pm, fonts, csz, r.x, r.y, r.w, r.h, cname, INK);
        }
    } else {
        let total = st.candidates.len();
        let header_lbl = if total == 0 && !st.status_msg.is_empty() {
            "搜索结果".to_string()
        } else {
            format!("匹配结果（{} 条）", total)
        };
        draw_bold_cjk(pm, fonts, 22.0, MARGIN, 244.0, &header_lbl, INK);

        let back_txt = "← 返回常用城市";
        let bw = measure_text(&fonts.cjk_bold, &fonts.bold, 21.0, back_txt);
        let bx = WIDTH as f32 - MARGIN - bw;
        draw_bold_cjk(pm, fonts, 21.0, bx, 245.0, back_txt, INK);

        if total == 0 {
            fill_round_rect(pm, MARGIN, 290.0, CONTENT_W, 168.0, 12.0, Some(SURFACE), None);
            let msg1 = if st.status_msg.is_empty() {
                format!("未找到「{}」", st.city_input)
            } else {
                st.status_msg.clone()
            };
            let m1_sz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 25.0, 19.0, &msg1, CONTENT_W - 40.0);
            draw_centered_bold_cjk(pm, fonts, m1_sz, MARGIN, 322.0, CONTENT_W, 38.0, &msg1, INK);
            draw_centered_bold_cjk(
                pm,
                fonts,
                21.0,
                MARGIN,
                376.0,
                CONTENT_W,
                34.0,
                "请检查拼写，或返回常用城市",
                INK_SUB,
            );
        } else {
            const PER_PAGE: usize = 5;
            let total_pages = (total + PER_PAGE - 1) / PER_PAGE;
            let page = st.cand_page.min(total_pages.saturating_sub(1));
            let start = page * PER_PAGE;
            let slice = &st.candidates[start..(start + PER_PAGE).min(total)];

            // Clean open list: light top/bottom & row hairlines without side cages
            let list_top = 286.0f32;
            let list_bot = list_top + (slice.len() as f32) * 64.0;
            stroke_line_butt(pm, MARGIN, list_top, MARGIN + CONTENT_W, list_top, LINE_LIGHT, 1.2);
            stroke_line_butt(pm, MARGIN, list_bot, MARGIN + CONTENT_W, list_bot, LINE_LIGHT, 1.2);
            for (i, cand) in slice.iter().enumerate() {
                let rr = result_row_rect(i);
                if i > 0 {
                    stroke_line_butt(pm, rr.x + 8.0, rr.y, rr.x + rr.w - 8.0, rr.y, LINE_LIGHT, 1.2);
                }

                let coord_str = format!("{:.2},{:.2}", cand.lat, cand.lon);
                let go_str = "选择 →";
                let go_w = measure_text(&fonts.cjk_bold, &fonts.bold, 20.0, go_str);
                let coord_w = measure_text(&fonts.mono, &fonts.cjk_bold, 18.0, &coord_str);
                let go_x = rr.x + rr.w - 10.0 - go_w;
                let coord_x = go_x - 14.0 - coord_w;

                draw_bold_cjk(pm, fonts, 20.0, go_x, rr.y + 19.0, go_str, INK);
                draw_bold_mono(pm, fonts, 18.0, coord_x, rr.y + 21.0, &coord_str, INK_MUTED);

                let max_left_w = coord_x - (rr.x + 8.0) - 14.0;
                let name_disp = truncate_text(&fonts.cjk_bold, &fonts.bold, 26.0, &cand.name, max_left_w);
                draw_bold_cjk(pm, fonts, 26.0, rr.x + 8.0, rr.y + 16.0, &name_disp, INK);

                if !cand.region.is_empty() {
                    let nw = measure_text(&fonts.cjk_bold, &fonts.bold, 26.0, &name_disp);
                    let rem_w = max_left_w - nw - 12.0;
                    if rem_w > 48.0 {
                        let reg_disp = truncate_text(&fonts.cjk_bold, &fonts.bold, 20.0, &cand.region, rem_w);
                        draw_bold_cjk(pm, fonts, 20.0, rr.x + 8.0 + nw + 12.0, rr.y + 20.0, &reg_disp, INK_SUB);
                    }
                }
            }

            // Pagination Bar
            let prev_r = prev_page_rect();
            let next_r = next_page_rect();
            let prev_ok = page > 0;
            let next_ok = page + 1 < total_pages;

            draw_page_button(pm, fonts, prev_r, "‹ 上一页", prev_ok);
            let page_txt = format!("第 {} / {} 页", page + 1, total_pages);
            draw_centered_bold_cjk(
                pm,
                fonts,
                21.0,
                prev_r.x + prev_r.w,
                prev_r.y,
                next_r.x - (prev_r.x + prev_r.w),
                prev_r.h,
                &page_txt,
                INK_SUB,
            );
            draw_page_button(pm, fonts, next_r, "下一页 ›", next_ok);
        }
    }

    // 3. Clean Flat E-Ink Virtual Keyboard Tray (subtle top hairline)
    draw_qwerty_keyboard(pm, fonts, "搜索定位");
}

fn draw_page_button(pm: &mut Pixmap, fonts: &Fonts, r: RectF, label: &str, enabled: bool) {
    if enabled {
        fill_round_rect(pm, r.x, r.y, r.w, r.h, 8.0, Some(SURFACE), Some((LINE_LIGHT, 1.2)));
        draw_centered_bold_cjk(pm, fonts, 22.0, r.x, r.y, r.w, r.h, label, INK);
    } else {
        draw_centered_bold_cjk(pm, fonts, 22.0, r.x, r.y, r.w, r.h, label, INK_DISABLED);
    }
}

pub fn hit_test_edit(sx: u32, sy: u32, st: &EditState) -> Option<EditHit> {
    let x = sx as f32;
    let y = sy as f32;

    if cancel_btn_rect().contains(x, y) {
        return Some(EditHit::Cancel);
    }

    for (i, mode) in [LocMode::Auto, LocMode::City].iter().enumerate() {
        if tab_rect(i).contains(x, y) {
            return Some(EditHit::SwitchTab(*mode));
        }
    }

    match st.tab {
        LocMode::Auto => {
            if ip_cta_rect().contains(x, y) {
                return Some(EditHit::ApplyAutoIp);
            }
        }
        LocMode::City => {
            if !st.city_input.is_empty() && inline_clear_rect().contains(x, y) {
                return Some(EditHit::InlineClear);
            }
            if !st.searched {
                for i in 0..PRESET_CITIES.len() {
                    if preset_chip_rect(i).contains(x, y) {
                        return Some(EditHit::PresetCity(i));
                    }
                }
            } else {
                if back_to_hot_rect().contains(x, y) {
                    return Some(EditHit::BackToHot);
                }
                if !st.candidates.is_empty() {
                    const PER_PAGE: usize = 5;
                    let total = st.candidates.len();
                    let total_pages = (total + PER_PAGE - 1) / PER_PAGE;
                    let page = st.cand_page.min(total_pages.saturating_sub(1));
                    let start = page * PER_PAGE;
                    let count = (total - start).min(PER_PAGE);

                    for i in 0..count {
                        if result_row_rect(i).contains(x, y) {
                            return Some(EditHit::SelectCandidate(start + i));
                        }
                    }
                    if page > 0 && prev_page_rect().contains(x, y) {
                        return Some(EditHit::PrevPage);
                    }
                    if page + 1 < total_pages && next_page_rect().contains(x, y) {
                        return Some(EditHit::NextPage);
                    }
                }
            }

            for kb in keyboard_buttons() {
                if kb.rect.contains(x, y) {
                    return Some(kb.hit);
                }
            }
        }
    }

    None
}

// =========================================================================
// Framebuffer Output (Kobo FB + FBInk)
// =========================================================================

#[derive(Copy, Clone)]
struct FbLayout {
    fb_w: u32,
    fb_h: u32,
    bpp: u32,
    stride_bytes: usize,
    invert_8bpp: bool,
    is_hwtcon: bool,
    swap_rb_32bpp: bool,
}

impl Default for FbLayout {
    fn default() -> Self {
        Self {
            fb_w: WIDTH,
            fb_h: HEIGHT,
            bpp: 32,
            stride_bytes: (STRIDE_PX * 4) as usize,
            invert_8bpp: false,
            is_hwtcon: false,
            swap_rb_32bpp: false,
        }
    }
}

#[cfg(unix)]
fn query_fb_layout(file: &fs::File) -> FbLayout {
    use std::os::unix::io::AsRawFd;

    #[repr(C)]
    #[derive(Default)]
    struct FbBitfield {
        offset: u32,
        length: u32,
        msb_right: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct FbVarScreeninfo {
        xres: u32,
        yres: u32,
        xres_virtual: u32,
        yres_virtual: u32,
        xoffset: u32,
        yoffset: u32,
        bits_per_pixel: u32,
        grayscale: u32,
        red: FbBitfield,
        green: FbBitfield,
        blue: FbBitfield,
        transp: FbBitfield,
        nonstd: u32,
        activate: u32,
        height: u32,
        width: u32,
        accel_flags: u32,
        pixclock: u32,
        left_margin: u32,
        right_margin: u32,
        upper_margin: u32,
        lower_margin: u32,
        hsync_len: u32,
        vsync_len: u32,
        sync: u32,
        vmode: u32,
        rotate: u32,
        colorspace: u32,
        reserved: [u32; 4],
    }

    #[repr(C)]
    struct FbFixScreeninfo {
        id: [u8; 16],
        smem_start: libc::c_ulong,
        smem_len: u32,
        fb_type: u32,
        type_aux: u32,
        visual: u32,
        xpanstep: u16,
        ypanstep: u16,
        ywrapstep: u16,
        line_length: u32,
        mmio_start: libc::c_ulong,
        mmio_len: u32,
        accel: u32,
        capabilities: u16,
        reserved: [u16; 2],
    }

    const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
    const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;

    let fd = file.as_raw_fd();
    let mut vinfo = FbVarScreeninfo::default();
    let mut finfo: FbFixScreeninfo = unsafe { std::mem::zeroed() };
    let rc_v = unsafe { libc::ioctl(fd, FBIOGET_VSCREENINFO as _, &mut vinfo as *mut FbVarScreeninfo) };
    let rc_f = unsafe { libc::ioctl(fd, FBIOGET_FSCREENINFO as _, &mut finfo as *mut FbFixScreeninfo) };

    if rc_v != 0 || rc_f != 0 || vinfo.xres == 0 || vinfo.yres == 0 {
        return FbLayout::default();
    }

    let bpp = match vinfo.bits_per_pixel {
        8 | 16 | 32 => vinfo.bits_per_pixel,
        _ => 32,
    };
    let bytes_per_px = bpp / 8;
    let stride_bytes = finfo.line_length.max(vinfo.xres * bytes_per_px) as usize;
    FbLayout {
        fb_w: vinfo.xres,
        fb_h: vinfo.yres,
        bpp,
        stride_bytes,
        invert_8bpp: bpp == 8 && vinfo.grayscale == 2,
        is_hwtcon: finfo.id.starts_with(b"hwtcon"),
        swap_rb_32bpp: bpp == 32 && vinfo.red.offset == 16 && vinfo.blue.offset == 0,
    }
}

#[cfg(not(unix))]
fn query_fb_layout(_file: &fs::File) -> FbLayout {
    FbLayout::default()
}

#[cfg(unix)]
struct FbMapping {
    ptr: *mut u8,
    len: usize,
}

#[cfg(unix)]
unsafe impl Send for FbMapping {}

#[cfg(unix)]
impl FbMapping {
    fn new(file: &fs::File, len: usize) -> Option<Self> {
        use std::os::unix::io::AsRawFd;
        if len == 0 {
            return None;
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED || ptr.is_null() {
            None
        } else {
            Some(Self {
                ptr: ptr as *mut u8,
                len,
            })
        }
    }

    unsafe fn as_mut_slice(&self) -> &mut [u8] {
        std::slice::from_raw_parts_mut(self.ptr, self.len)
    }
}

#[cfg(unix)]
impl Drop for FbMapping {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr as *mut libc::c_void, self.len);
        }
    }
}

struct FbDevice {
    file: Option<fs::File>,
    layout: FbLayout,
    mirror: Vec<u8>,
    #[cfg(unix)]
    map: Option<FbMapping>,
    #[cfg(unix)]
    hwtcon_marker: u32,
    #[cfg(unix)]
    last_hwtcon_marker: u32,
}

static FB_DEV: OnceLock<Mutex<FbDevice>> = OnceLock::new();

fn open_fb_and_layout() -> (Option<fs::File>, FbLayout) {
    let file = OpenOptions::new().read(true).write(true).open(FB_PATH).ok();
    let layout = file.as_ref().map(query_fb_layout).unwrap_or_default();
    (file, layout)
}

fn fb_device() -> &'static Mutex<FbDevice> {
    FB_DEV.get_or_init(|| {
        let (file, layout) = open_fb_and_layout();
        let mirror_len = layout.stride_bytes.saturating_mul(layout.fb_h as usize);
        let dev = FbDevice {
            file,
            layout,
            mirror: vec![255u8; mirror_len],
            #[cfg(unix)]
            map: None,
            #[cfg(unix)]
            hwtcon_marker: 1,
            #[cfg(unix)]
            last_hwtcon_marker: 0,
        };
        let mut dev = dev;
        #[cfg(unix)]
        {
            if let Some(ref file) = dev.file {
                dev.map = FbMapping::new(file, mirror_len);
            }
        }
        Mutex::new(dev)
    })
}

fn ensure_fb_open(dev: &mut FbDevice) {
    if dev.file.is_none() {
        let (file, layout) = open_fb_and_layout();
        if file.is_some() {
            let need_len = layout.stride_bytes.saturating_mul(layout.fb_h as usize);
            if dev.mirror.len() != need_len {
                dev.mirror.resize(need_len, 255u8);
            }
            dev.layout = layout;
            dev.file = file;
            #[cfg(unix)]
            {
                dev.map = dev
                    .file
                    .as_ref()
                    .and_then(|f| FbMapping::new(f, need_len));
            }
        }
    }
}

#[inline]
fn write_pixel_to_slice(dst: &mut [u8], gray: u8, bpp: u32, invert_8bpp: bool) {
    match bpp {
        8 => {
            dst[0] = if invert_8bpp { 255 - gray } else { gray };
        }
        16 => {
            let g5 = (gray >> 3) as u16;
            let g6 = (gray >> 2) as u16;
            let rgb565 = (g5 << 11) | (g6 << 5) | g5;
            dst[0] = (rgb565 & 0xFF) as u8;
            dst[1] = (rgb565 >> 8) as u8;
        }
        _ => {
            dst[0] = gray;
            dst[1] = gray;
            dst[2] = gray;
            dst[3] = 255;
        }
    }
}

fn copy_rect_to_buf(
    dst: &mut [u8],
    src: &[u8],
    layout: FbLayout,
    pm_w: usize,
    px0: u32,
    py0: u32,
    copy_w: u32,
    copy_h: u32,
) {
    let bpp = layout.bpp;
    let bytes_per_px = (bpp / 8) as usize;
    let stride = layout.stride_bytes;

    // Full-width 32bpp copy (whole screen): rows are contiguous on both sides.
    if bpp == 32 && !layout.swap_rb_32bpp && px0 == 0 && copy_w as usize == pm_w && stride == pm_w * 4 {
        let start_src = (py0 as usize) * pm_w * 4;
        let start_dst = (py0 as usize) * stride;
        let n = (copy_h as usize) * stride;
        if start_src + n <= src.len() && start_dst + n <= dst.len() {
            dst[start_dst..start_dst + n].copy_from_slice(&src[start_src..start_src + n]);
            return;
        }
    }

    for r in 0..copy_h as usize {
        let sy = py0 as usize + r;
        let s_row = (sy * pm_w + px0 as usize) * 4;
        let d_row = sy * stride + px0 as usize * bytes_per_px;
        if bpp == 32 {
            let row_bytes = copy_w as usize * 4;
            if s_row + row_bytes <= src.len() && d_row + row_bytes <= dst.len() {
                if layout.swap_rb_32bpp {
                    for c in 0..copy_w as usize {
                        let si = s_row + c * 4;
                        let di = d_row + c * 4;
                        dst[di] = src[si + 2];
                        dst[di + 1] = src[si + 1];
                        dst[di + 2] = src[si];
                        dst[di + 3] = src[si + 3];
                    }
                } else {
                    dst[d_row..d_row + row_bytes]
                        .copy_from_slice(&src[s_row..s_row + row_bytes]);
                }
            }
        } else {
            for c in 0..copy_w as usize {
                let gray = src[s_row + c * 4];
                let d = d_row + c * bytes_per_px;
                if d + bytes_per_px <= dst.len() {
                    write_pixel_to_slice(
                        &mut dst[d..d + bytes_per_px],
                        gray,
                        bpp,
                        layout.invert_8bpp,
                    );
                }
            }
        }
    }
}

fn blit_physical_rect(
    dev: &mut FbDevice,
    pm: &Pixmap,
    px0: u32,
    py0: u32,
    width: u32,
    height: u32,
) -> (u32, u32, u32, u32) {
    let layout = dev.layout;
    if layout.fb_w == 0 || layout.fb_h == 0 {
        return (0, 0, 0, 0);
    }
    let px0 = px0.min(layout.fb_w - 1);
    let py0 = py0.min(layout.fb_h - 1);
    let copy_w = width
        .min(layout.fb_w - px0)
        .min(pm.width().saturating_sub(px0));
    let copy_h = height
        .min(layout.fb_h - py0)
        .min(pm.height().saturating_sub(py0));
    if copy_w == 0 || copy_h == 0 {
        return (0, 0, 0, 0);
    }
    let pm_w = pm.width() as usize;
    let src = pm.data();

    // Fast path: write straight to the mmap'ed framebuffer (no mirror copy + write syscall).
    #[cfg(unix)]
    if let Some(ref map) = dev.map {
        let dst = unsafe { map.as_mut_slice() };
        copy_rect_to_buf(dst, src, layout, pm_w, px0, py0, copy_w, copy_h);
        return (py0, px0, copy_w, copy_h);
    }

    // Fallback for platforms/device nodes where mmap is not available.
    copy_rect_to_buf(
        &mut dev.mirror,
        src,
        layout,
        pm_w,
        px0,
        py0,
        copy_w,
        copy_h,
    );
    flush_mirror_rect(dev, py0, px0, copy_w, copy_h);
    (py0, px0, copy_w, copy_h)
}

fn flush_mirror_rect(dev: &mut FbDevice, fb_top: u32, fb_left: u32, fb_w: u32, fb_h: u32) {
    let stride = dev.layout.stride_bytes;
    let bytes_per_px = (dev.layout.bpp / 8) as usize;
    let row_bytes = (fb_w as usize) * bytes_per_px;
    if row_bytes == 0 || fb_h == 0 {
        return;
    }
    let Some(ref mut fb) = dev.file else {
        return;
    };
    if fb_left == 0 && row_bytes == stride {
        let start = (fb_top as usize) * stride;
        let end = ((fb_top + fb_h) as usize)
            .saturating_mul(stride)
            .min(dev.mirror.len());
        if start < end {
            let _ = fb.seek(SeekFrom::Start(start as u64));
            let _ = fb.write_all(&dev.mirror[start..end]);
        }
    } else {
        for r in 0..fb_h {
            let y = (fb_top + r) as usize;
            let off = y * stride + (fb_left as usize) * bytes_per_px;
            if off + row_bytes <= dev.mirror.len() {
                let _ = fb.seek(SeekFrom::Start(off as u64));
                let _ = fb.write_all(&dev.mirror[off..off + row_bytes]);
            }
        }
    }
}

pub fn write_framebuffer(pm: &Pixmap, mode: RefreshMode) {
    let mut guard = fb_device().lock().unwrap();
    let dev = &mut *guard;
    ensure_fb_open(dev);
    let layout = dev.layout;
    let _ = blit_physical_rect(dev, pm, 0, 0, layout.fb_w, layout.fb_h);

    let mut cmd = Command::new(FBINK_BIN);
    cmd.args(["-q", "-s", "-W", "GC16", "-D", "ORDERED"]);
    if matches!(mode, RefreshMode::Flash) {
        cmd.arg("-f");
    }
    let _ = cmd.status();
}

#[allow(dead_code)]
pub fn write_framebuffer_rect(pm: &Pixmap, top: u32, left: u32, width: u32, height: u32) {
    write_framebuffer_rect_wave(pm, top, left, width, height, PartialWave::Gl16);
}

#[cfg(unix)]
fn hwtcon_send_partial(
    dev: &mut FbDevice,
    top: u32,
    left: u32,
    width: u32,
    height: u32,
    wave: PartialWave,
) -> bool {
    use std::os::unix::io::AsRawFd;

    if !dev.layout.is_hwtcon {
        return false;
    }
    let Some(ref file) = dev.file else {
        return false;
    };

    #[repr(C)]
    struct HwtconRect {
        top: u32,
        left: u32,
        width: u32,
        height: u32,
    }
    #[repr(C)]
    struct HwtconUpdateData {
        update_region: HwtconRect,
        waveform_mode: u32,
        update_mode: u32,
        update_marker: u32,
        flags: u32,
        dither_mode: i32,
    }
    #[repr(C)]
    struct HwtconMarkerData {
        update_marker: u32,
        collision_test: u32,
    }

    const HWTCON_SEND_UPDATE: libc::c_ulong = 1076119086;
    const HWTCON_WAIT_FOR_UPDATE_COMPLETE: libc::c_ulong = 3221767727;
    const HWTCON_WAIT_FOR_UPDATE_SUBMISSION: libc::c_ulong = 1074021943;

    let fd = file.as_raw_fd();
    if matches!(wave, PartialWave::Gc16) && dev.last_hwtcon_marker != 0 {
        let mut m = HwtconMarkerData {
            update_marker: dev.last_hwtcon_marker,
            collision_test: 0,
        };
        unsafe {
            libc::ioctl(fd, HWTCON_WAIT_FOR_UPDATE_COMPLETE as _, &mut m as *mut HwtconMarkerData);
        }
    }

    let marker = dev.hwtcon_marker;
    dev.hwtcon_marker = dev.hwtcon_marker.wrapping_add(1).max(1);

    let (waveform_mode, flags, dither_mode) = match wave {
        PartialWave::Du => (1, 0, 0),
        PartialWave::Gc16 => (2, 1, 0x100), // ORDERED
        PartialWave::Gl16 => (3, 1, 0x100), // ORDERED
        PartialWave::A2 => (6, 0, 0),
    };

    let mut data = HwtconUpdateData {
        update_region: HwtconRect {
            top,
            left,
            width,
            height,
        },
        waveform_mode,
        update_mode: 0, // UPDATE_MODE_PARTIAL
        update_marker: marker,
        flags,
        dither_mode,
    };

    let rc = unsafe { libc::ioctl(fd, HWTCON_SEND_UPDATE as _, &mut data as *mut HwtconUpdateData) };
    if rc != 0 {
        return false;
    }
    dev.last_hwtcon_marker = marker;
    if matches!(wave, PartialWave::Gl16 | PartialWave::Gc16) {
        let mut m = marker;
        unsafe {
            libc::ioctl(fd, HWTCON_WAIT_FOR_UPDATE_SUBMISSION as _, &mut m as *mut u32);
        }
    }
    true
}

#[cfg(not(unix))]
fn hwtcon_send_partial(
    _dev: &mut FbDevice,
    _top: u32,
    _left: u32,
    _width: u32,
    _height: u32,
    _wave: PartialWave,
) -> bool {
    false
}

pub fn write_framebuffer_rect_wave(
    pm: &Pixmap,
    top: u32,
    left: u32,
    width: u32,
    height: u32,
    wave: PartialWave,
) {
    let top = top.min(HEIGHT - 1);
    let left = left.min(WIDTH - 1);
    let width = width.min(WIDTH - left);
    let height = height.min(HEIGHT - top);
    if width == 0 || height == 0 {
        return;
    }

    let m = ui_metrics();
    let px0 = ((m.off_x + left as f32 * m.scale).floor() as i32)
        .clamp(0, m.phys_w as i32) as u32;
    let px1 = ((m.off_x + (left + width) as f32 * m.scale).ceil() as i32)
        .clamp(px0 as i32, m.phys_w as i32) as u32;
    let py0 = ((m.off_y + top as f32 * m.scale).floor() as i32)
        .clamp(0, m.phys_h as i32) as u32;
    let py1 = ((m.off_y + (top + height) as f32 * m.scale).ceil() as i32)
        .clamp(py0 as i32, m.phys_h as i32) as u32;
    let phys_w = px1.saturating_sub(px0);
    let phys_h = py1.saturating_sub(py0);
    if phys_w == 0 || phys_h == 0 {
        return;
    }

    let ((fb_top, fb_left, fb_w, fb_h), sent_direct) = {
        let mut guard = fb_device().lock().unwrap();
        let dev = &mut *guard;
        ensure_fb_open(dev);
        let rect = blit_physical_rect(dev, pm, px0, py0, phys_w, phys_h);
        let direct = if rect.2 > 0 && rect.3 > 0 {
            hwtcon_send_partial(dev, rect.0, rect.1, rect.2, rect.3, wave)
        } else {
            true
        };
        (rect, direct)
    };

    if fb_w == 0 || fb_h == 0 || sent_direct {
        return;
    }
    let rect_arg = format!("top={},left={},width={},height={}", fb_top, fb_left, fb_w, fb_h);
    let mut cmd = Command::new(FBINK_BIN);
    match wave {
        PartialWave::Du => {
            cmd.args(["-q", "-s", &rect_arg, "-W", "DU"]);
        }
        PartialWave::Gl16 => {
            cmd.args(["-q", "-s", &rect_arg, "-W", "GL16", "-D", "ORDERED"]);
        }
        PartialWave::Gc16 => {
            cmd.args(["-q", "-s", &rect_arg, "-W", "GC16", "-D", "ORDERED"]);
        }
        PartialWave::A2 => {
            cmd.args(["-q", "-s", &rect_arg, "-W", "A2"]);
        }
    }
    let _ = cmd.status();
}

pub fn flash_button_feedback(fonts: &Fonts, text: &str, btn: FooterBtn) {
    let r = footer_button_rect(btn);
    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);
    let bg = if btn == FooterBtn::Exit { 40 } else { SURFACE_KEY };
    let fg = if btn == FooterBtn::Exit { PAPER } else { INK };
    fill_round_rect(&mut pm, r.x, r.y, r.w, r.h, 10.0, Some(bg), None);
    draw_centered_bold_cjk(&mut pm, fonts, 24.0, r.x, r.y, r.w, r.h, text, fg);
    write_framebuffer_rect_wave(
        &pm,
        r.y.floor() as u32,
        r.x.floor() as u32,
        r.w.ceil() as u32,
        r.h.ceil() as u32,
        PartialWave::Du,
    );
}


// =========================================================================
// Page 3: Full-Screen Clock & Date Dashboard
// =========================================================================

#[cfg_attr(not(test), allow(dead_code))]
pub fn render_clock_dashboard(
    fonts: &Fonts,
    city: &str,
    data: Option<&WeatherData>,
    show_toast: bool,
) -> Pixmap {
    render_clock_dashboard_with_work(fonts, city, data, show_toast, None)
}

pub fn render_clock_dashboard_with_work(
    fonts: &Fonts,
    city: &str,
    data: Option<&WeatherData>,
    show_toast: bool,
    work_ctx: Option<&crate::work_ui::ClockWorkView<'_>>,
) -> Pixmap {
    if let Some(wctx) = work_ctx {
        if wctx.cfg.enabled {
            return crate::work_ui::render_work_clock_2_0(fonts, city, data, show_toast, wctx);
        }
    }

    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);

    // 1. Top status bar
    let top_y = 24.0f32;
    let city_summary = if let Some(d) = data {
        format!(
            "{} · {}°C {}",
            city,
            d.current.temperature_2m.round() as i32,
            wmo_desc(d.current.weather_code)
        )
    } else {
        city.to_string()
    };
    draw_bold_cjk(&mut pm, fonts, 22.0, MARGIN, top_y, &city_summary, INK_SUB);

    let bat = read_battery_cached();
    let bat_x = WIDTH as f32 - MARGIN - 34.0;
    draw_battery_icon(&mut pm, bat_x, top_y, bat.percent, bat.charging);
    if let Some(pct) = bat.percent {
        let pct_str = format!("{}%", pct);
        let pw = measure_text(&fonts.bold, &fonts.cjk_bold, 22.0, &pct_str);
        draw_bold_num(&mut pm, fonts, 22.0, bat_x - pw - 8.0, top_y - 2.0, &pct_str, INK);
    }

    let now = work_ctx.map(|w| w.now).unwrap_or_else(now_cn);

    // 2. Large Centered Time Display (HH:MM)
    let time_str = format!("{:02}:{:02}", now.hour(), now.minute());
    let mut time_sz = 212.0f32;
    let max_time_w = CONTENT_W - 20.0;
    while time_sz > 140.0
        && measure_text(&fonts.bold, &fonts.cjk_bold, time_sz, &time_str) > max_time_w
    {
        time_sz -= 2.0;
    }
    let tw = measure_text(&fonts.bold, &fonts.cjk_bold, time_sz, &time_str);
    let tx = (WIDTH as f32 - tw) * 0.5;
    draw_bold_num(&mut pm, fonts, time_sz, tx, 220.0, &time_str, INK);

    // 3. Date & Weekday Card
    let card_y = 490.0f32;
    let card_h = 106.0f32;
    fill_round_rect(&mut pm, MARGIN, card_y, CONTENT_W, card_h, 16.0, Some(SURFACE), None);

    let date_str = format!("{}年 {:02}月{:02}日", now.year(), now.month(), now.day());
    const WEEKDAYS_FULL: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
    let wk_idx = now.weekday().num_days_from_monday() as usize;
    let wk_str = WEEKDAYS_FULL.get(wk_idx).copied().unwrap_or("星期一");

    draw_bold_cjk(&mut pm, fonts, 36.0, MARGIN + 28.0, card_y + 32.0, &date_str, INK);
    let ww = measure_text(&fonts.cjk_bold, &fonts.bold, 32.0, wk_str);
    draw_bold_cjk(
        &mut pm,
        fonts,
        32.0,
        WIDTH as f32 - MARGIN - 28.0 - ww,
        card_y + 34.0,
        wk_str,
        INK_SUB,
    );

    // 4. Weather Detail Row (Icon + Range / Feels)
    if let Some(d) = data {
        let w_y = 638.0f32;
        let hi = d.daily.temperature_2m_max.first().map(|v| v.round() as i32);
        let lo = d.daily.temperature_2m_min.first().map(|v| v.round() as i32);
        let feels = d.current.apparent_temperature.round() as i32;
        let cond = wmo_desc(d.current.weather_code);

        let w_txt = if let (Some(l), Some(h)) = (lo, hi) {
            format!("今日 {}° – {}° · 体感 {}° · {}", l, h, feels, cond)
        } else {
            format!("体感 {}° · {}", feels, cond)
        };

        let fsz = 24.0f32;
        let txt_w = measure_text(&fonts.cjk_bold, &fonts.bold, fsz, &w_txt);
        let icon_sz = 36.0f32;
        let gap = 12.0f32;
        let tot_w = icon_sz + gap + txt_w;
        let start_x = (WIDTH as f32 - tot_w) * 0.5;

        draw_weather_icon(
            &mut pm,
            start_x + icon_sz * 0.5,
            w_y + icon_sz * 0.5,
            icon_sz,
            d.current.weather_code,
            d.current.is_day,
        );
        draw_bold_cjk(&mut pm, fonts, fsz, start_x + icon_sz + gap, w_y + 6.0, &w_txt, INK_SUB);
    }

    // 5. Clean-clock subtle hint pill + Footer Actions
    if work_ctx.is_some() {
        let hint = "纯时钟模式（轻触上方时钟区返回天气）";
        let hw = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, hint) + 44.0;
        let hx = (WIDTH as f32 - hw) * 0.5;
        fill_round_rect(&mut pm, hx, 736.0, hw, 44.0, 22.0, Some(PAPER), Some((LINE_LIGHT, 1.5)));
        draw_centered_bold_cjk(&mut pm, fonts, 19.0, hx, 736.0, hw, 44.0, hint, INK_MUTED);
        crate::work_ui::draw_clock_footer_bar(&mut pm, fonts, false);
    }

    // 6. Toast Capsule Notification (3s auto-dismiss)
    if show_toast {
        let toast_txt = "轻触屏幕任意位置切换到天气";
        let toast_fsz = 20.0f32;
        let tw = measure_text(&fonts.cjk_bold, &fonts.bold, toast_fsz, toast_txt);
        let toast_w = (tw + 52.0).min(CONTENT_W);
        let toast_h = 46.0f32;
        let toast_x = (WIDTH as f32 - toast_w) * 0.5;
        let toast_y = 892.0f32;

        fill_round_rect(
            &mut pm,
            toast_x - 3.0,
            toast_y - 3.0,
            toast_w + 6.0,
            toast_h + 6.0,
            (toast_h + 6.0) * 0.5,
            Some(PAPER),
            None,
        );
        fill_round_rect(&mut pm, toast_x, toast_y, toast_w, toast_h, toast_h * 0.5, Some(INK), None);
        draw_centered_bold_cjk(
            &mut pm,
            fonts,
            toast_fsz,
            toast_x,
            toast_y,
            toast_w,
            toast_h,
            toast_txt,
            PAPER,
        );
    }

    pm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::{CurrentWeather, DailyWeather, HourlyWeather};

    fn make_base_edit_state(tab: LocMode) -> EditState {
        EditState {
            tab,
            cur_mode: LocMode::Auto,
            cur_city: "佛山市".to_string(),
            cur_lat: 23.0242,
            cur_lon: 113.1334,
            city_input: String::new(),
            searched: false,
            candidates: Vec::new(),
            cand_page: 0,
            status_msg: String::new(),
        }
    }

    fn make_cands(n: usize) -> Vec<CityCandidate> {
        let base = [
            ("成都", "四川, 中国", 30.67, 104.07),
            ("成华区", "四川, 中国", 30.66, 104.10),
            ("承德", "河北, 中国", 40.97, 117.94),
            ("城固", "陕西, 中国", 33.16, 107.33),
            ("澄迈", "海南, 中国", 19.74, 110.01),
            ("城口", "重庆, 中国", 31.95, 108.66),
            ("澄江", "云南, 中国", 24.67, 102.91),
        ];
        base.iter()
            .take(n)
            .map(|&(name, region, lat, lon)| CityCandidate {
                name: name.to_string(),
                region: region.to_string(),
                lat,
                lon,
            })
            .collect()
    }

    fn rect_center(r: RectF) -> (u32, u32) {
        ((r.x + r.w * 0.5) as u32, (r.y + r.h * 0.5) as u32)
    }

    #[test]
    fn test_hit_testing_all_controls() {
        let mut st = make_base_edit_state(LocMode::Auto);

        let (cx, cy) = rect_center(cancel_btn_rect());
        assert_eq!(hit_test_edit(cx, cy, &st), Some(EditHit::Cancel));

        let (tx0, ty0) = rect_center(tab_rect(0));
        let (tx1, ty1) = rect_center(tab_rect(1));
        assert_eq!(hit_test_edit(tx0, ty0, &st), Some(EditHit::SwitchTab(LocMode::Auto)));
        assert_eq!(hit_test_edit(tx1, ty1, &st), Some(EditHit::SwitchTab(LocMode::City)));

        let (ax, ay) = rect_center(ip_cta_rect());
        assert_eq!(hit_test_edit(ax, ay, &st), Some(EditHit::ApplyAutoIp));

        st.tab = LocMode::City;
        let (icx, icy) = rect_center(inline_clear_rect());
        assert_eq!(hit_test_edit(icx, icy, &st), None);

        for i in 0..PRESET_CITIES.len() {
            let (px, py) = rect_center(preset_chip_rect(i));
            assert_eq!(hit_test_edit(px, py, &st), Some(EditHit::PresetCity(i)));
        }

        for kb in keyboard_buttons() {
            let (kx, ky) = rect_center(kb.rect);
            assert_eq!(hit_test_edit(kx, ky, &st), Some(kb.hit));
        }

        st.city_input = "Cheng".to_string();
        assert_eq!(hit_test_edit(icx, icy, &st), Some(EditHit::InlineClear));

        st.searched = true;
        st.candidates = make_cands(7);
        st.cand_page = 0;

        let (bx, by) = rect_center(back_to_hot_rect());
        assert_eq!(hit_test_edit(bx, by, &st), Some(EditHit::BackToHot));

        for i in 0..5 {
            let (rx, ry) = rect_center(result_row_rect(i));
            assert_eq!(hit_test_edit(rx, ry, &st), Some(EditHit::SelectCandidate(i)));
        }

        let (px, py) = rect_center(prev_page_rect());
        let (nx, ny) = rect_center(next_page_rect());
        assert_eq!(hit_test_edit(px, py, &st), None);
        assert_eq!(hit_test_edit(nx, ny, &st), Some(EditHit::NextPage));

        st.cand_page = 1;
        assert_eq!(hit_test_edit(px, py, &st), Some(EditHit::PrevPage));
        assert_eq!(hit_test_edit(nx, ny, &st), None);
        let (rx0, ry0) = rect_center(result_row_rect(0));
        assert_eq!(hit_test_edit(rx0, ry0, &st), Some(EditHit::SelectCandidate(5)));
    }

    #[test]
    fn test_render_ui_previews() {
        let cjk_path = if std::path::Path::new("C:/Windows/Fonts/NotoSansSC-VF.ttf").exists() {
            "C:/Windows/Fonts/NotoSansSC-VF.ttf"
        } else if std::path::Path::new("C:/Windows/Fonts/simhei.ttf").exists() {
            "C:/Windows/Fonts/simhei.ttf"
        } else if std::path::Path::new(FONT_CJK_PATH).exists() {
            FONT_CJK_PATH
        } else {
            return;
        };

        let cjk_bytes = fs::read(cjk_path).expect("read cjk font");
        let bold_bytes = fs::read("C:/Windows/Fonts/arialbd.ttf").ok();
        let mono_bytes = fs::read("C:/Windows/Fonts/consola.ttf").ok();
        let fonts = Fonts::from_bytes(&cjk_bytes, bold_bytes.as_deref(), mono_bytes.as_deref()).unwrap();

        let now = now_cn();
        let mut h_times = Vec::new();
        let mut h_temps = Vec::new();
        let mut h_pops = Vec::new();
        let sample_temps = [17.0, 18.0, 18.5, 19.0, 18.5, 18.0, 18.0, 17.5, 17.0, 17.0, 16.0, 15.5, 15.0, 14.5, 14.2, 14.0, 14.0, 14.0, 14.0, 15.0, 16.0, 17.0, 19.0, 20.5, 22.0];
        let sample_pops = [60, 55, 50, 45, 40, 35, 30, 25, 20, 20, 18, 16, 15, 12, 10, 10, 10, 10, 10, 8, 6, 5, 2, 0, 0];
        for i in 0..25 {
            let dt = now + chrono::Duration::hours(i as i64);
            h_times.push(format!("{:04}-{:02}-{:02}T{:02}:00", dt.year(), dt.month(), dt.day(), dt.hour()));
            h_temps.push(sample_temps[i]);
            h_pops.push(Some(sample_pops[i]));
        }

        let mut d_times = Vec::new();
        for i in 0..5 {
            let d = now.date_naive() + chrono::Days::new(i);
            d_times.push(d.format("%Y-%m-%d").to_string());
        }

        let wdata = WeatherData {
            current: CurrentWeather {
                temperature_2m: 17.0,
                relative_humidity_2m: 64.0,
                apparent_temperature: 16.0,
                is_day: 1,
                weather_code: 3,
                wind_speed_10m: 5.0,
            },
            hourly: HourlyWeather {
                time: h_times,
                temperature_2m: h_temps,
                precipitation_probability: h_pops,
            },
            daily: DailyWeather {
                time: d_times,
                weather_code: vec![51, 1, 3, 2, 3],
                temperature_2m_max: vec![19.0, 24.0, 25.0, 24.0, 23.0],
                temperature_2m_min: vec![12.0, 14.0, 15.0, 13.0, 15.0],
                precipitation_probability_max: vec![Some(67), Some(10), Some(20), Some(15), Some(30)],
                sunrise: vec!["2026-11-26T06:48".into()],
                sunset: vec!["2026-11-26T17:41".into()],
                uv_index_max: vec![5.8, 6.2, 5.0, 5.5, 4.8],
            },
        };

        let pm1 = render_dashboard(&fonts, "佛山市", Some(&wdata), 30, None, None, "IP 自动");
        assert_eq!(pm1.width(), WIDTH);
        assert_eq!(pm1.height(), HEIGHT);

        let st_auto = make_base_edit_state(LocMode::Auto);
        let pm2 = render_city_edit(&fonts, &st_auto);

        let mut st_hot = make_base_edit_state(LocMode::City);
        st_hot.cur_city = "广州".to_string();
        let pm3 = render_city_edit(&fonts, &st_hot);

        let st_search = EditState {
            tab: LocMode::City,
            city_input: "Cheng".to_string(),
            searched: true,
            candidates: make_cands(7),
            cand_page: 0,
            ..st_auto.clone()
        };
        let pm4 = render_city_edit(&fonts, &st_search);

        let st_empty = EditState {
            tab: LocMode::City,
            city_input: "Xyzabc".to_string(),
            searched: true,
            candidates: Vec::new(),
            cand_page: 0,
            status_msg: "未找到与「Xyzabc」匹配的城市".to_string(),
            ..st_auto
        };
        let pm5 = render_city_edit(&fonts, &st_empty);

        let pm_clk_toast = render_clock_dashboard(&fonts, "佛山市", Some(&wdata), true);
        assert_eq!(pm_clk_toast.width(), WIDTH);
        assert_eq!(pm_clk_toast.height(), HEIGHT);

        let pm_clk_clean = render_clock_dashboard(&fonts, "佛山市", Some(&wdata), false);
        assert_eq!(pm_clk_clean.width(), WIDTH);
        assert_eq!(pm_clk_clean.height(), HEIGHT);

        let mut wcfg = crate::work_mode::WorkModeConfig::default();
        wcfg.monthly_salary = 15000.0;
        let fake_mon = {
            use chrono::TimeZone;
            chrono::FixedOffset::east_opt(8 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 11, 30, 14, 25, 0)
                .unwrap()
        };
        let mut wrt = crate::work_mode::WorkRuntime::new(&wcfg, "2026-11-30");
        let demo_gif = std::path::Path::new("docs/demo.gif");
        if demo_gif.is_file() {
            if let Ok(player) = crate::gif_stage::GifPlayer::load_file(demo_gif) {
                wrt.gif = Some(player);
                wrt.gif_error = None;
        wcfg.gif_path = "demo.gif".to_string();
            }
        }
        wrt.trigger_next_reminder(&wcfg);
        let pm_clk_work_knock = render_clock_dashboard_with_work(
            &fonts,
            "佛山市",
            Some(&wdata),
            false,
            Some(&crate::work_ui::ClockWorkView {
                cfg: &wcfg,
                runtime: &wrt,
                now: fake_mon,
            }),
        );

        wcfg.hero_mode = crate::work_mode::HeroMode::Salary;
        let pm_v2_salary = render_clock_dashboard_with_work(
            &fonts,
            "佛山市",
            Some(&wdata),
            false,
            Some(&crate::work_ui::ClockWorkView {
                cfg: &wcfg,
                runtime: &wrt,
                now: fake_mon,
            }),
        );

        wrt.kegel_reps = 3;
        let pm_v2_fs_direct = crate::work_ui::render_fullscreen_reminder(&fonts, &wcfg, &wrt, fake_mon);
        wcfg.stealth_mode = true;
        let pm_v2_fs_stealth = crate::work_ui::render_fullscreen_reminder(&fonts, &wcfg, &wrt, fake_mon);
        wcfg.stealth_mode = false;
        wrt.fullscreen_mode = crate::work_mode::FullscreenMode::OffWork;
        wrt.stats.health_checkins = 4;
        let pm_v2_offwork = crate::work_ui::render_fullscreen_reminder(&fonts, &wcfg, &wrt, fake_mon);

        wcfg.hero_mode = crate::work_mode::HeroMode::Countdown;
        wrt.dismiss_banner();
        let pm_clk_work_idle = render_clock_dashboard_with_work(
            &fonts,
            "佛山市",
            Some(&wdata),
            false,
            Some(&crate::work_ui::ClockWorkView {
                cfg: &wcfg,
                runtime: &wrt,
                now: fake_mon,
            }),
        );

        let mut wst = crate::work_ui::WorkSettingsState::from_config(&wcfg);
        let pm_ws_1 = crate::work_ui::render_work_settings(&fonts, &wst);
        wst.tab = crate::work_ui::SettingsTab::Gif;
        wst.gif_files = vec![
            crate::gif_stage::GifFileInfo { name: "demo.gif".to_string(), size_bytes: 23042 },
            crate::gif_stage::GifFileInfo { name: "capybara-loop.gif".to_string(), size_bytes: 184320 },
            crate::gif_stage::GifFileInfo { name: "coffee-break.gif".to_string(), size_bytes: 96320 },
        ];
        wst.cfg.gif_path = "demo.gif".to_string();
        let pm_ws_2 = crate::work_ui::render_work_settings(&fonts, &wst);
        wst.tab = crate::work_ui::SettingsTab::Reminders;
        let pm_ws_3 = crate::work_ui::render_work_settings(&fonts, &wst);
        wst.tab = crate::work_ui::SettingsTab::Phone;
        let pm_ws_phone = crate::work_ui::render_work_settings(&fonts, &wst);

        let pm_clk_capy = render_clock_dashboard_with_work(
            &fonts,
            "佛山市",
            Some(&wdata),
            false,
            Some(&crate::work_ui::ClockWorkView {
                cfg: &wcfg,
                runtime: &wrt,
                now: fake_mon,
            }),
        );

        let mut wrt_empty = wrt.clone();
        wrt_empty.gif = None;
        wrt_empty.gif_error = None;
        wcfg.gif_path.clear();
        let pm_clk_gif_empty = render_clock_dashboard_with_work(
            &fonts,
            "佛山市",
            Some(&wdata),
            false,
            Some(&crate::work_ui::ClockWorkView {
                cfg: &wcfg,
                runtime: &wrt_empty,
                now: fake_mon,
            }),
        );

        if let Ok(dir) = std::env::var("KOBO_DUMP_DIR") {
            let _ = fs::create_dir_all(&dir);
            pm1.save_png(format!("{}/1_dashboard.png", dir)).unwrap();
            pm2.save_png(format!("{}/2_edit_auto.png", dir)).unwrap();
            pm3.save_png(format!("{}/3_edit_hot.png", dir)).unwrap();
            pm4.save_png(format!("{}/4_edit_search.png", dir)).unwrap();
            pm5.save_png(format!("{}/5_edit_empty.png", dir)).unwrap();
            pm_clk_toast.save_png(format!("{}/6_clock_toast.png", dir)).unwrap();
            pm_clk_clean.save_png(format!("{}/7_clock_clean.png", dir)).unwrap();
            pm_clk_work_knock.save_png(format!("{}/8_clock_work_gif.png", dir)).unwrap();
            pm_clk_gif_empty.save_png(format!("{}/9_clock_work_gif_empty.png", dir)).unwrap();
            pm_ws_1.save_png(format!("{}/10_work_settings_schedule.png", dir)).unwrap();
            pm_ws_2.save_png(format!("{}/11_work_settings_gif.png", dir)).unwrap();
            pm_ws_3.save_png(format!("{}/12_work_settings_reminders.png", dir)).unwrap();
            pm_ws_phone.save_png(format!("{}/13_work_settings_phone.png", dir)).unwrap();
            let _ = &pm_clk_capy;
            let _ = &pm_clk_work_idle;
            pm_v2_salary.save_png(format!("{}/14_v2_salary_hero.png", dir)).unwrap();
            pm_v2_fs_direct.save_png(format!("{}/15_v2_fullscreen_kegel_direct.png", dir)).unwrap();
            pm_v2_fs_stealth.save_png(format!("{}/16_v2_fullscreen_kegel_stealth.png", dir)).unwrap();
            pm_v2_offwork.save_png(format!("{}/17_v2_offwork_celebrate.png", dir)).unwrap();
        }
    }
}
