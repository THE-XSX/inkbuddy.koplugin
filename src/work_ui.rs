use crate::gif_stage::{self, GifDisplayMode, GifFileInfo, GIF_DIR, GIF_INNER_MAX_H, GIF_INNER_MAX_W};
use crate::phone_server;
use crate::render::{
    draw_battery_icon, draw_bold_cjk, draw_bold_num, draw_centered_bold_cjk,
    draw_centered_bold_num, draw_clock_icon, draw_droplet_icon, fill_circle, fill_rect,
    fill_rect_fast, fill_round_rect, fit_text_size, gray_paint, measure_text, new_screen_pixmap,
    read_battery_cached, stroke_line, stroke_line_butt, truncate_text, ui_transform, Fonts, RectF,
    CONTENT_W, INK, INK_DISABLED, INK_MUTED, INK_SUB, LINE_LIGHT, MARGIN, PAPER, SURFACE,
    SURFACE_KEY, WIDTH,
};
use crate::weather::{wmo_desc, WeatherData};
use crate::work_mode::{
    compute_work_progress, format_duration_cn, format_hm, format_thousands_yuan,
    get_reminder_display_copy, FullscreenMode, HeroMode, ReminderItem, ReminderKind, ReminderStyle,
    WorkModeConfig, WorkPhase, WorkProgress, WorkRuntime,
};
use ab_glyph::{Font, PxScale, ScaleFont};
use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use qrcode::{Color as QrColor, QrCode};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke};

pub struct ClockWorkView<'a> {
    pub cfg: &'a WorkModeConfig,
    pub runtime: &'a WorkRuntime,
    pub now: DateTime<FixedOffset>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ClockHit {
    BackWeather,
    ToggleHeroMode,
    GifTap,
    ToggleWorkMode,
    OpenSettings,
}

fn clock_footer_rect(idx: usize) -> RectF {
    let y = 936.0f32;
    let h = 56.0f32;
    match idx {
        0 => RectF::new(MARGIN, y, 210.0, h),
        1 => RectF::new(MARGIN + 224.0, y, 266.0, h),
        _ => RectF::new(WIDTH as f32 - MARGIN - 210.0, y, 210.0, h),
    }
}

fn work_topbar_rect() -> RectF {
    RectF::new(0.0, 0.0, WIDTH as f32, 58.0)
}

fn work_hero_rect() -> RectF {
    RectF::new(0.0, 58.0, WIDTH as f32, 334.0)
}

fn clock_gif_stage_rect() -> RectF {
    RectF::new(MARGIN, 408.0, CONTENT_W, 506.0)
}

fn centered_text_top(fonts: &Fonts, size: f32, center_y: f32) -> f32 {
    let scaled = fonts.cjk_bold.as_scaled(PxScale::from(size));
    center_y - (scaled.ascent() - scaled.descent()) * 0.5
}

fn centered_num_top(fonts: &Fonts, size: f32, center_y: f32) -> f32 {
    let scaled = fonts.bold.as_scaled(PxScale::from(size));
    center_y - (scaled.ascent() - scaled.descent()) * 0.5
}

fn draw_switch(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, on: bool) {
    let r = h * 0.5;
    fill_round_rect(pm, x, y, w, h, r, Some(if on { INK } else { LINE_LIGHT }), None);
    let kr = (r - 4.0).max(4.0);
    let kx = if on { x + w - r } else { x + r };
    fill_circle(pm, kx, y + r, kr, Some(PAPER), None);
}

fn draw_choice_chip(
    pm: &mut Pixmap,
    fonts: &Fonts,
    r: RectF,
    label: &str,
    active: bool,
    font_sz: f32,
) {
    if active {
        fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(INK), None);
    } else {
        fill_round_rect(
            pm,
            r.x,
            r.y,
            r.w,
            r.h,
            10.0,
            Some(PAPER),
            Some((LINE_LIGHT, 1.0)),
        );
    }
    draw_centered_bold_cjk(
        pm,
        fonts,
        font_sz,
        r.x,
        r.y,
        r.w,
        r.h,
        label,
        if active { PAPER } else { INK },
    );
}

fn draw_progress_rail(
    pm: &mut Pixmap,
    fonts: &Fonts,
    x: f32,
    label_y: f32,
    rail_y: f32,
    w: f32,
    progress: f32,
    label_sz: f32,
) {
    let pct = (progress * 100.0).round().clamp(0.0, 100.0) as i32;
    let left_txt = format!("已搬砖 {}%", pct);
    let right_txt = format!("剩余 {}%", 100 - pct);
    draw_bold_cjk(pm, fonts, label_sz, x, label_y, &left_txt, INK);
    let rw = measure_text(&fonts.cjk_bold, &fonts.bold, label_sz, &right_txt);
    draw_bold_cjk(pm, fonts, label_sz, x + w - rw, label_y, &right_txt, INK_MUTED);

    let bar_h = 8.0f32;
    let r = bar_h * 0.5;
    fill_round_rect(pm, x, rail_y, w, bar_h, r, Some(SURFACE_KEY), None);
    let fill_w = (w * progress).clamp(0.0, w);
    if fill_w >= 4.0 {
        fill_round_rect(pm, x, rail_y, fill_w, bar_h, r.min(fill_w * 0.5), Some(INK), None);
    }
}

pub fn hit_test_clock(sx: u32, sy: u32, work_enabled: bool) -> ClockHit {
    let x = sx as f32;
    let y = sy as f32;

    if clock_footer_rect(0).contains(x, y) {
        return ClockHit::BackWeather;
    }
    if clock_footer_rect(1).contains(x, y) {
        return ClockHit::ToggleWorkMode;
    }
    if clock_footer_rect(2).contains(x, y) {
        return ClockHit::OpenSettings;
    }

    if work_enabled {
        if work_topbar_rect().contains(x, y) {
            return ClockHit::BackWeather;
        }
        if work_hero_rect().contains(x, y) {
            return ClockHit::ToggleHeroMode;
        }
        if clock_gif_stage_rect().contains(x, y) {
            return ClockHit::GifTap;
        }
    }

    ClockHit::BackWeather
}

pub(crate) fn draw_clock_footer_bar(pm: &mut Pixmap, fonts: &Fonts, work_enabled: bool) {
    let items = [
        ("返回天气", false),
        (
            if work_enabled { "牛马模式 · 开" } else { "开启牛马模式" },
            work_enabled,
        ),
        ("牛马设置", false),
    ];
    for (i, &(label, active)) in items.iter().enumerate() {
        let r = clock_footer_rect(i);
        let bg = if active { INK } else { SURFACE };
        let fg = if active { PAPER } else { INK };
        let border = if active { None } else { Some((LINE_LIGHT, 1.2)) };
        fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(bg), border);
        draw_centered_bold_cjk(pm, fonts, 23.0, r.x, r.y, r.w, r.h, label, fg);
    }
}

pub const RECT_FS_KEGEL_DOTS: (u32, u32, u32, u32) = (612, 110, 538, 120);

pub fn gif_stage_dirty_rect(_cfg: &WorkModeConfig, rt: &WorkRuntime) -> Option<(u32, u32, u32, u32)> {
    let full = crate::render::RECT_CLOCK_GIF;
    let Some(ref gif) = rt.gif else {
        return Some(full);
    };
    if gif.paused || rt.banner_reminder.is_some() {
        return Some(full);
    }
    let Some((dx, dy, dw, dh)) = gif.current_dirty_logical_rect() else {
        return None;
    };
    let r = clock_gif_stage_rect();
    let inner_x = r.x + 12.0;
    let inner_y = r.y + 12.0;
    let fx = inner_x + ((GIF_INNER_MAX_W as f32 - gif.logical_width) * 0.5).max(0.0);
    let fy = inner_y + ((GIF_INNER_MAX_H as f32 - gif.logical_height) * 0.5).max(0.0);
    let pad = 2.0f32;
    let x0 = (fx + dx - pad).floor().max(full.1 as f32) as u32;
    let y0 = (fy + dy - pad).floor().max(full.0 as f32) as u32;
    let x1 = (fx + dx + dw + pad)
        .ceil()
        .min((full.1 + full.2) as f32) as u32;
    let y1 = (fy + dy + dh + pad)
        .ceil()
        .min((full.0 + full.3) as f32) as u32;
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w == 0 || h == 0 {
        Some(full)
    } else {
        Some((y0, x0, w, h))
    }
}

pub fn redraw_gif_stage_inplace(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
) {
    let r = clock_gif_stage_rect();
    if rt.gif.is_none() {
        fill_rect(pm, r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, PAPER);
    }
    let prog = compute_work_progress(cfg, crate::weather::now_cn(), rt.stats.extra_salary_earned);
    draw_gif_stage(pm, fonts, cfg, rt, &prog);
}

/// Fast path for steady animation ticks: skips clearing the background when no overlay
/// covers the stage, because `blit_frame_to_pixmap` overwrites every opaque pixel in place.
pub fn redraw_gif_frame_inplace(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
) {
    let Some(ref gif) = rt.gif else {
        redraw_gif_stage_inplace(pm, fonts, cfg, rt);
        return;
    };
    if gif.paused || rt.banner_reminder.is_some() {
        redraw_gif_stage_inplace(pm, fonts, cfg, rt);
        return;
    }
    let r = clock_gif_stage_rect();
    let inner_x = r.x + 12.0;
    let inner_y = r.y + 12.0;
    let fx = inner_x + ((GIF_INNER_MAX_W as f32 - gif.logical_width) * 0.5).max(0.0);
    let fy = inner_y + ((GIF_INNER_MAX_H as f32 - gif.logical_height) * 0.5).max(0.0);
    gif_stage::blit_frame_to_pixmap(
        pm,
        gif.current_frame(),
        gif.width,
        gif.height,
        fx,
        fy,
        gif.logical_width,
        gif.logical_height,
    );
}

pub fn redraw_hero_inplace(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
    now: DateTime<FixedOffset>,
) {
    let r = work_hero_rect();
    fill_rect(pm, r.x, r.y + 1.0, r.w, r.h - 1.0, PAPER);
    let prog = compute_work_progress(cfg, now, rt.stats.extra_salary_earned);
    draw_work_hero(pm, fonts, cfg, rt, &prog);
}

pub fn redraw_kegel_dots_inplace(pm: &mut Pixmap, fonts: &Fonts, rt: &WorkRuntime) {
    let (top, left, width, height) = RECT_FS_KEGEL_DOTS;
    fill_rect(pm, left as f32, top as f32, width as f32, height as f32, INK);
    draw_kegel_dots_block(pm, fonts, rt);
}

pub fn redraw_fs_timer_inplace(pm: &mut Pixmap, fonts: &Fonts, cfg: &WorkModeConfig, rt: &WorkRuntime) {
    let (top, left, width, height) = crate::render::RECT_FS_TIMER;
    fill_rect(pm, left as f32, top as f32, width as f32, height as f32, INK);
    draw_fs_timer_badge(pm, fonts, cfg, rt);
}

pub fn render_work_clock_2_0(
    fonts: &Fonts,
    city: &str,
    data: Option<&WeatherData>,
    show_toast: bool,
    view: &ClockWorkView<'_>,
) -> Pixmap {
    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);

    let cfg = view.cfg;
    let rt = view.runtime;
    let now = view.now;
    let prog = compute_work_progress(cfg, now, rt.stats.extra_salary_earned);

    // 1. Top Compact Bar (y = 0..58)
    draw_work_topbar(&mut pm, fonts, city, data, now);

    // 2. Hero Zone (y = 58..392)
    draw_work_hero(&mut pm, fonts, cfg, rt, &prog);

    // 3. GIF Stage (y = 408..914)
    draw_gif_stage(&mut pm, fonts, cfg, rt, &prog);

    // 4. Footer 3-Button Bar (y = 936..992)
    draw_clock_footer_bar(&mut pm, fonts, true);

    // 6. Optional 3s Toast Capsule (floating over GIF stage)
    if show_toast {
        let toast_txt = "点主区切换主角 · 点 GIF 暂停/选择";
        let toast_fsz = 18.0f32;
        let tw = measure_text(&fonts.cjk_bold, &fonts.bold, toast_fsz, toast_txt);
        let toast_w = (tw + 44.0).min(CONTENT_W - 8.0);
        let toast_h = 44.0f32;
        let toast_x = (WIDTH as f32 - toast_w) * 0.5;
        let toast_y = 854.0f32;
        fill_round_rect(
            &mut pm,
            toast_x - 3.0,
            toast_y - 3.0,
            toast_w + 6.0,
            toast_h + 6.0,
            (toast_h + 6.0) * 0.5,
            Some(SURFACE),
            None,
        );
        fill_round_rect(
            &mut pm,
            toast_x,
            toast_y,
            toast_w,
            toast_h,
            toast_h * 0.5,
            Some(INK),
            None,
        );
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

fn draw_work_topbar(
    pm: &mut Pixmap,
    fonts: &Fonts,
    city: &str,
    data: Option<&WeatherData>,
    now: DateTime<FixedOffset>,
) {
    let time_str = format!("{:02}:{:02}", now.hour(), now.minute());
    draw_bold_num(pm, fonts, 26.0, MARGIN, 15.0, &time_str, INK);
    let tw = measure_text(&fonts.bold, &fonts.cjk_bold, 26.0, &time_str);

    const WK_SHORT: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    let wk = WK_SHORT
        .get(now.weekday().num_days_from_monday() as usize)
        .copied()
        .unwrap_or("周一");
    let date_str = format!("·  {}月{}日 {}", now.month(), now.day(), wk);
    draw_bold_cjk(pm, fonts, 19.0, MARGIN + tw + 10.0, 20.0, &date_str, INK_MUTED);

    let bat = read_battery_cached();
    let bat_x = WIDTH as f32 - MARGIN - 34.0;
    draw_battery_icon(pm, bat_x, 20.0, bat.percent, bat.charging);

    let mut right_edge = bat_x - 8.0;
    if let Some(pct) = bat.percent {
        let pct_str = format!("{}%", pct);
        let pw = measure_text(&fonts.bold, &fonts.cjk_bold, 19.0, &pct_str);
        draw_bold_num(pm, fonts, 19.0, right_edge - pw, 20.0, &pct_str, INK);
        right_edge -= pw + 14.0;
    }

    let weather_str = if let Some(d) = data {
        format!(
            "{} · {}°C {}",
            city,
            d.current.temperature_2m.round() as i32,
            wmo_desc(d.current.weather_code)
        )
    } else {
        city.to_string()
    };
    let max_ww = (right_edge - (MARGIN + tw + 165.0)).max(120.0);
    let w_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 19.0, &weather_str, max_ww);
    let ww = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, &w_fit);
    draw_bold_cjk(pm, fonts, 19.0, right_edge - ww, 20.0, &w_fit, INK_SUB);
}

fn draw_hero_kicker(pm: &mut Pixmap, fonts: &Fonts, text: &str) {
    let ksz = 21.0f32;
    let kw = measure_text(&fonts.cjk_bold, &fonts.bold, ksz, text);
    let kx = (WIDTH as f32 - kw) * 0.5;
    draw_bold_cjk(pm, fonts, ksz, kx, 114.0, text, INK_MUTED);
}

fn draw_work_hero(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    _rt: &WorkRuntime,
    prog: &WorkProgress,
) {
    let span_str = format!("{}–{}", format_hm(cfg.start_minutes), format_hm(cfg.end_minutes));
    let rx = WIDTH as f32 - MARGIN;

    match cfg.hero_mode {
        HeroMode::Countdown => {
            let light_badge = prog.phase == WorkPhase::RestDay;
            if light_badge {
                fill_circle(pm, MARGIN + 5.0, 89.0, 4.5, None, Some((INK, 2.0)));
            } else {
                fill_circle(pm, MARGIN + 5.0, 89.0, 4.5, Some(INK), None);
            }
            draw_bold_cjk(pm, fonts, 21.0, MARGIN + 19.0, 75.0, &prog.badge, INK);

            let meta = format!("{} · 点按切换 ⇄", span_str);
            let mw = measure_text(&fonts.cjk_bold, &fonts.bold, 18.0, &meta);
            draw_bold_cjk(pm, fonts, 18.0, rx - mw, 78.0, &meta, INK_MUTED);

            draw_hero_kicker(pm, fonts, &prog.kicker);

            if prog.is_time_hero {
                let sz = fit_text_size(
                    &fonts.bold,
                    &fonts.cjk_bold,
                    148.0,
                    100.0,
                    &prog.hero_main,
                    CONTENT_W - 16.0,
                );
                let gw = measure_text(&fonts.bold, &fonts.cjk_bold, sz, &prog.hero_main);
                draw_bold_num(pm, fonts, sz, (WIDTH as f32 - gw) * 0.5, 138.0, &prog.hero_main, INK);
            } else {
                let gw = measure_text(&fonts.cjk_bold, &fonts.bold, 74.0, &prog.hero_main);
                draw_bold_cjk(pm, fonts, 74.0, (WIDTH as f32 - gw) * 0.5, 170.0, &prog.hero_main, INK);
            }

            draw_progress_rail(pm, fonts, MARGIN, 294.0, 322.0, CONTENT_W, prog.progress, 16.0);

            // Minimal salary line (no card)
            let cy = 360.0f32;
            let label = "今日已赚";
            draw_bold_cjk(
                pm,
                fonts,
                16.0,
                MARGIN,
                centered_text_top(fonts, 16.0, cy),
                label,
                INK_MUTED,
            );
            let lw = measure_text(&fonts.cjk_bold, &fonts.bold, 16.0, label);
            if cfg.monthly_salary > 0.0 {
                let val = if prog.phase == WorkPhase::RestDay {
                    prog.daily_salary
                } else {
                    prog.earned_today
                };
                let val_str = format!("¥{:.2}", val);
                draw_bold_num(
                    pm,
                    fonts,
                    28.0,
                    MARGIN + lw + 10.0,
                    centered_num_top(fonts, 28.0, cy),
                    &val_str,
                    INK,
                );
                let daily = format!("日薪 ¥{:.2}", prog.daily_salary);
                let dw = measure_text(&fonts.cjk_bold, &fonts.bold, 14.0, &daily);
                draw_bold_cjk(
                    pm,
                    fonts,
                    14.0,
                    rx - dw,
                    centered_text_top(fonts, 14.0, cy),
                    &daily,
                    INK_MUTED,
                );
            } else {
                draw_bold_cjk(
                    pm,
                    fonts,
                    20.0,
                    MARGIN + lw + 10.0,
                    centered_text_top(fonts, 20.0, cy),
                    "未设置月薪",
                    INK_SUB,
                );
                let hint = "前往设置填写";
                let hw = measure_text(&fonts.cjk_bold, &fonts.bold, 14.0, hint);
                draw_bold_cjk(
                    pm,
                    fonts,
                    14.0,
                    rx - hw,
                    centered_text_top(fonts, 14.0, cy),
                    hint,
                    INK_MUTED,
                );
            }
        }
        HeroMode::Salary => {
            let badge = "实时薪资主角";
            fill_circle(pm, MARGIN + 5.0, 89.0, 4.5, Some(INK), None);
            draw_bold_cjk(pm, fonts, 21.0, MARGIN + 19.0, 75.0, badge, INK);

            let meta = if cfg.monthly_salary > 0.0 {
                format!(
                    "月薪 ¥{} · 点按切换 ⇄",
                    format_thousands_yuan(cfg.monthly_salary)
                )
            } else {
                "月薪未设置 · 点按切换 ⇄".to_string()
            };
            let mw = measure_text(&fonts.cjk_bold, &fonts.bold, 18.0, &meta);
            draw_bold_cjk(pm, fonts, 18.0, rx - mw, 78.0, &meta, INK_MUTED);

            let kicker = if prog.phase == WorkPhase::RestDay {
                "预估日薪金额"
            } else {
                "今日已赚入账"
            };
            draw_hero_kicker(pm, fonts, kicker);

            let (main_money, rate_sub) = if cfg.monthly_salary > 0.0 {
                let val = if prog.phase == WorkPhase::RestDay {
                    prog.daily_salary
                } else {
                    prog.earned_today
                };
                (
                    format!("¥{:.2}", val),
                    format!(
                        "实时流速 ¥{:.3}/秒 · 日薪目标 ¥{:.2}",
                        prog.salary_per_sec, prog.daily_salary
                    ),
                )
            } else {
                (
                    "未设置".to_string(),
                    "月薪未设定 · 请前往「牛马设置 → 上班与薪资」填写".to_string(),
                )
            };
            let sz = fit_text_size(
                &fonts.bold,
                &fonts.cjk_bold,
                124.0,
                72.0,
                &main_money,
                CONTENT_W - 24.0,
            );
            let gw = measure_text(&fonts.bold, &fonts.cjk_bold, sz, &main_money);
            draw_bold_num(pm, fonts, sz, (WIDTH as f32 - gw) * 0.5, 134.0, &main_money, INK);

            let sub_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 18.0, &rate_sub, CONTENT_W - 20.0);
            let sw = measure_text(&fonts.cjk_bold, &fonts.bold, 18.0, &sub_fit);
            draw_bold_cjk(pm, fonts, 18.0, (WIDTH as f32 - sw) * 0.5, 276.0, &sub_fit, INK_MUTED);

            draw_progress_rail(pm, fonts, MARGIN, 304.0, 332.0, CONTENT_W, prog.progress, 16.0);
        }
    }
}

fn draw_lightning_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: u8) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx + 0.08 * s, cy - 0.44 * s);
    pb.line_to(cx - 0.28 * s, cy + 0.06 * s);
    pb.line_to(cx + 0.02 * s, cy + 0.06 * s);
    pb.line_to(cx - 0.08 * s, cy + 0.44 * s);
    pb.line_to(cx + 0.28 * s, cy - 0.06 * s);
    pb.line_to(cx - 0.02 * s, cy - 0.06 * s);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &gray_paint(color), FillRule::Winding, ui_transform(), None);
    }
}

fn draw_banner_overlay(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
    prog: &WorkProgress,
) {
    if cfg.reminder_style != ReminderStyle::Banner {
        return;
    }
    let Some(ref item) = rt.banner_reminder else {
        return;
    };
    let copy = get_reminder_display_copy(item, prog, cfg.stealth_mode);
    let r = clock_gif_stage_rect();
    let bw = r.w - 24.0;
    let bh = 56.0f32;
    let x = r.x + 12.0;
    let y = r.y + r.h - bh - 12.0;
    fill_round_rect(pm, x, y, bw, bh, 12.0, Some(INK), None);
    draw_reminder_icon(pm, item.kind, x + 26.0, y + bh * 0.5, 22.0, PAPER);
    let full = format!("{} · {}", copy.title, copy.sub);
    let fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 17.0, &full, bw - 60.0);
    draw_bold_cjk(
        pm,
        fonts,
        17.0,
        x + 48.0,
        centered_text_top(fonts, 17.0, y + bh * 0.5),
        &fit,
        PAPER,
    );
}

fn draw_gif_stage(
    pm: &mut Pixmap,
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
    prog: &WorkProgress,
) {
    let r = clock_gif_stage_rect();

    if let Some(ref gif) = rt.gif {
        // No frame line: let the GIF float directly on the paper background.
        let inner_x = r.x + 12.0;
        let inner_y = r.y + 12.0;
        let fx = inner_x + ((GIF_INNER_MAX_W as f32 - gif.logical_width) * 0.5).max(0.0);
        let fy = inner_y + ((GIF_INNER_MAX_H as f32 - gif.logical_height) * 0.5).max(0.0);
        fill_rect_fast(pm, r.x, r.y, r.w, r.h, PAPER);
        gif_stage::blit_frame_to_pixmap(
            pm,
            gif.current_frame(),
            gif.width,
            gif.height,
            fx,
            fy,
            gif.logical_width,
            gif.logical_height,
        );
        if gif.paused {
            let txt = "已暂停 · 轻点继续";
            let fsz = 15.0f32;
            let tw = measure_text(&fonts.cjk_bold, &fonts.bold, fsz, txt);
            let w = tw + 28.0;
            let h = 32.0f32;
            let x = r.x + (r.w - w) * 0.5;
            let y = r.y + r.h - h - 16.0;
            fill_round_rect(pm, x, y, w, h, 16.0, Some(PAPER), Some((INK, 1.4)));
            draw_centered_bold_cjk(pm, fonts, fsz, x, y, w, h, txt, INK);
        }
        draw_banner_overlay(pm, fonts, cfg, rt, prog);
        return;
    }

    fill_round_rect(pm, r.x, r.y, r.w, r.h, 18.0, Some(SURFACE), None);
    let cx = r.x + r.w * 0.5;
    let icon_w = 66.0f32;
    let icon_h = 48.0f32;
    let icon_x = cx - icon_w * 0.5;
    let icon_y = r.y + 130.0;
    fill_round_rect(pm, icon_x, icon_y, icon_w, icon_h, 10.0, Some(PAPER), Some((LINE_LIGHT, 1.4)));
    let mut tri = PathBuilder::new();
    tri.move_to(cx - 8.0, icon_y + 12.0);
    tri.line_to(cx + 13.0, icon_y + 24.0);
    tri.line_to(cx - 8.0, icon_y + 36.0);
    tri.close();
    if let Some(p) = tri.finish() {
        pm.fill_path(&p, &gray_paint(INK_DISABLED), FillRule::Winding, ui_transform(), None);
    }

    if let Some(ref err) = rt.gif_error {
        let title = "GIF 加载失败";
        let tw = measure_text(&fonts.cjk_bold, &fonts.bold, 22.0, title);
        draw_bold_cjk(pm, fonts, 22.0, cx - tw * 0.5, icon_y + 74.0, title, INK);
        let detail = truncate_text(
            &fonts.cjk_bold,
            &fonts.bold,
            15.0,
            &format!("{} · {}", cfg.gif_path, err),
            CONTENT_W - 40.0,
        );
        let dw = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, &detail);
        draw_bold_cjk(pm, fonts, 15.0, cx - dw * 0.5, icon_y + 112.0, &detail, INK_MUTED);
        let path_line = format!("文件夹：{}", GIF_DIR);
        let pw = measure_text(&fonts.cjk_bold, &fonts.bold, 14.0, &path_line);
        draw_bold_cjk(pm, fonts, 14.0, cx - pw * 0.5, icon_y + 142.0, &path_line, INK_MUTED);
        let hint = "手机扫码上传请到「手机传输」页，或轻点此处打开设置";
        let hw = measure_text(&fonts.cjk_bold, &fonts.bold, 13.0, hint);
        draw_bold_cjk(pm, fonts, 13.0, cx - hw * 0.5, icon_y + 176.0, hint, INK_DISABLED);
        draw_banner_overlay(pm, fonts, cfg, rt, prog);
        return;
    }

    let title = "GIF 动图区域";
    let tw = measure_text(&fonts.cjk_bold, &fonts.bold, 22.0, title);
    draw_bold_cjk(pm, fonts, 22.0, cx - tw * 0.5, icon_y + 74.0, title, INK_SUB);
    let l1 = "用手机扫码上传，或把 .gif 文件放入：";
    let w1 = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, l1);
    draw_bold_cjk(pm, fonts, 15.0, cx - w1 * 0.5, icon_y + 112.0, l1, INK_MUTED);
    let w2 = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, GIF_DIR);
    draw_bold_cjk(pm, fonts, 15.0, cx - w2 * 0.5, icon_y + 136.0, GIF_DIR, INK_SUB);
    let l3 = "在「牛马设置 → 手机传输」页扫码，或在「GIF 动图」页选择";
    let w3 = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, l3);
    draw_bold_cjk(pm, fonts, 15.0, cx - w3 * 0.5, icon_y + 168.0, l3, INK_MUTED);
    let hint = "轻点此处也可打开设置";
    let wh = measure_text(&fonts.cjk_bold, &fonts.bold, 13.0, hint);
    draw_bold_cjk(pm, fonts, 13.0, cx - wh * 0.5, icon_y + 202.0, hint, INK_DISABLED);
    draw_banner_overlay(pm, fonts, cfg, rt, prog);
}

fn draw_reminder_icon(pm: &mut Pixmap, kind: ReminderKind, cx: f32, cy: f32, s: f32, color: u8) {
    let sw = if s > 40.0 { 5.0 } else { 2.4 };
    match kind {
        ReminderKind::Water => {
            if s <= 40.0 {
                draw_droplet_icon(pm, cx, cy, s, color);
            } else {
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - 0.36 * s);
                pb.cubic_to(
                    cx + 0.24 * s,
                    cy - 0.08 * s,
                    cx + 0.30 * s,
                    cy + 0.36 * s,
                    cx,
                    cy + 0.36 * s,
                );
                pb.cubic_to(
                    cx - 0.30 * s,
                    cy + 0.36 * s,
                    cx - 0.24 * s,
                    cy - 0.08 * s,
                    cx,
                    cy - 0.36 * s,
                );
                pb.close();
                if let Some(p) = pb.finish() {
                    let st = Stroke {
                        width: sw,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    pm.stroke_path(&p, &gray_paint(color), &st, ui_transform(), None);
                }
            }
        }
        ReminderKind::Countdown => draw_clock_icon(pm, cx, cy, s, color, sw),
        ReminderKind::Walk => {
            fill_circle(pm, cx, cy - 0.30 * s, 0.11 * s, Some(color), None);
            stroke_line(pm, cx, cy - 0.16 * s, cx - 0.04 * s, cy + 0.10 * s, color, sw);
            stroke_line(pm, cx - 0.04 * s, cy + 0.10 * s, cx - 0.22 * s, cy + 0.38 * s, color, sw);
            stroke_line(pm, cx - 0.04 * s, cy + 0.10 * s, cx + 0.20 * s, cy + 0.36 * s, color, sw);
            stroke_line(pm, cx - 0.22 * s, cy - 0.02 * s, cx + 0.20 * s, cy + 0.02 * s, color, sw);
        }
        ReminderKind::Kegel => {
            stroke_line(pm, cx - 0.26 * s, cy + 0.18 * s, cx, cy - 0.08 * s, color, sw);
            stroke_line(pm, cx, cy - 0.08 * s, cx + 0.26 * s, cy + 0.18 * s, color, sw);
            stroke_line(pm, cx - 0.20 * s, cy - 0.06 * s, cx, cy - 0.32 * s, color, sw);
            stroke_line(pm, cx, cy - 0.32 * s, cx + 0.20 * s, cy - 0.06 * s, color, sw);
            if s > 40.0 {
                stroke_line(pm, cx - 0.24 * s, cy + 0.34 * s, cx + 0.24 * s, cy + 0.34 * s, color, sw);
            }
        }
        ReminderKind::Eyes => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - 0.42 * s, cy);
            pb.quad_to(cx, cy - 0.34 * s, cx + 0.42 * s, cy);
            pb.quad_to(cx, cy + 0.34 * s, cx - 0.42 * s, cy);
            pb.close();
            if let Some(p) = pb.finish() {
                let st = Stroke {
                    width: sw,
                    ..Stroke::default()
                };
                pm.stroke_path(&p, &gray_paint(color), &st, ui_transform(), None);
            }
            fill_circle(pm, cx, cy, 0.12 * s, Some(color), None);
        }
        ReminderKind::Custom => {
            stroke_line(pm, cx, cy - 0.36 * s, cx, cy + 0.36 * s, color, sw);
            stroke_line(pm, cx - 0.36 * s, cy, cx + 0.36 * s, cy, color, sw);
            stroke_line(pm, cx - 0.22 * s, cy - 0.22 * s, cx + 0.22 * s, cy + 0.22 * s, color, sw * 0.8);
            stroke_line(pm, cx + 0.22 * s, cy - 0.22 * s, cx - 0.22 * s, cy + 0.22 * s, color, sw * 0.8);
        }
    }
}

// =========================================================================
// Page 3B: Fullscreen Inverted Reminder & Off-Work Celebration (Black BG)
// =========================================================================

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FullscreenHit {
    DoneOrBack,
    NextReminder,
    ToggleStealth,
    TapKegelDots,
}

fn fs_cta_rect(is_offwork: bool) -> RectF {
    if is_offwork {
        RectF::new(30.0, 908.0, WIDTH as f32 - 60.0, 82.0)
    } else {
        RectF::new(30.0, 804.0, WIDTH as f32 - 60.0, 82.0)
    }
}

fn fs_next_btn_rect() -> RectF {
    RectF::new(136.0, 912.0, 224.0, 50.0)
}

fn fs_stealth_btn_rect() -> RectF {
    RectF::new(382.0, 912.0, 240.0, 50.0)
}

fn fs_kegel_dots_rect() -> RectF {
    RectF::new(146.0, 618.0, 466.0, 62.0)
}

pub fn hit_test_fullscreen_reminder(
    sx: u32,
    sy: u32,
    mode: FullscreenMode,
    has_dots: bool,
) -> Option<FullscreenHit> {
    let x = sx as f32;
    let y = sy as f32;
    let is_offwork = mode == FullscreenMode::OffWork;

    if fs_cta_rect(is_offwork).contains(x, y) {
        return Some(FullscreenHit::DoneOrBack);
    }
    if !is_offwork {
        if has_dots && fs_kegel_dots_rect().contains(x, y) {
            return Some(FullscreenHit::TapKegelDots);
        }
        if fs_next_btn_rect().contains(x, y) {
            return Some(FullscreenHit::NextReminder);
        }
        if fs_stealth_btn_rect().contains(x, y) {
            return Some(FullscreenHit::ToggleStealth);
        }
    }
    None
}

fn draw_fs_timer_badge(pm: &mut Pixmap, fonts: &Fonts, cfg: &WorkModeConfig, rt: &WorkRuntime) {
    let timer_badge = if cfg.must_confirm_reminder {
        "必须打卡关闭".to_string()
    } else {
        format!("{}s 后自动返回", rt.rem_countdown_sec)
    };
    let tbw = measure_text(&fonts.cjk_bold, &fonts.bold, 17.0, &timer_badge) + 30.0;
    fill_round_rect(pm, WIDTH as f32 - 30.0 - tbw, 22.0, tbw, 36.0, 18.0, None, Some((190, 1.4)));
    draw_centered_bold_cjk(
        pm,
        fonts,
        17.0,
        WIDTH as f32 - 30.0 - tbw,
        22.0,
        tbw,
        36.0,
        &timer_badge,
        PAPER,
    );
}

fn draw_kegel_dots_block(pm: &mut Pixmap, fonts: &Fonts, rt: &WorkRuntime) {
    let dr = fs_kegel_dots_rect();
    fill_round_rect(pm, dr.x, dr.y, dr.w, dr.h, 31.0, None, Some((96, 1.4)));
    let step = 42.0f32;
    let x0 = dr.x + (dr.w - 9.0 * step) * 0.5;
    let cy = dr.y + dr.h * 0.5;
    for i in 0..10u8 {
        let cx = x0 + (i as f32) * step;
        if i < rt.kegel_reps {
            fill_circle(pm, cx, cy, 12.5, Some(PAPER), None);
        } else {
            fill_circle(pm, cx, cy, 12.5, None, Some((PAPER, 2.4)));
        }
    }
    let rep_msg = if rt.kegel_reps >= 10 {
        "已完成 10 / 10 次 · 点击下方按钮收工".to_string()
    } else {
        format!("已完成 {} / 10 次 · 轻点圆点打卡", rt.kegel_reps)
    };
    let rw = measure_text(&fonts.cjk_bold, &fonts.bold, 18.0, &rep_msg);
    draw_bold_cjk(pm, fonts, 18.0, (WIDTH as f32 - rw) * 0.5, 697.0, &rep_msg, 196);
}

pub fn render_fullscreen_reminder(
    fonts: &Fonts,
    cfg: &WorkModeConfig,
    rt: &WorkRuntime,
    now: DateTime<FixedOffset>,
) -> Pixmap {
    let mut pm = new_screen_pixmap();
    pm.fill(Color::BLACK);

    let prog = compute_work_progress(cfg, now, rt.stats.extra_salary_earned);

    if rt.fullscreen_mode == FullscreenMode::OffWork {
        let top_l = format!("{} · 准点下班打卡", format_hm(cfg.end_minutes));
        draw_bold_cjk(&mut pm, fonts, 20.0, 30.0, 28.0, &top_l, PAPER);
        let badge = "搬砖进度 100%";
        let bw = measure_text(&fonts.cjk_bold, &fonts.bold, 17.0, badge) + 30.0;
        fill_round_rect(&mut pm, WIDTH as f32 - 30.0 - bw, 22.0, bw, 36.0, 18.0, None, Some((190, 1.4)));
        draw_centered_bold_cjk(&mut pm, fonts, 17.0, WIDTH as f32 - 30.0 - bw, 22.0, bw, 36.0, badge, PAPER);
        stroke_line_butt(&mut pm, 30.0, 74.0, WIDTH as f32 - 30.0, 74.0, 72, 1.2);

        draw_offwork_cow(&mut pm, WIDTH as f32 * 0.5, 244.0);

        let title = "今日搬砖结束，快跑！";
        let tsz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 56.0, 42.0, title, WIDTH as f32 - 60.0);
        let tw = measure_text(&fonts.cjk_bold, &fonts.bold, tsz, title);
        draw_bold_cjk(&mut pm, fonts, tsz, (WIDTH as f32 - tw) * 0.5, 412.0, title, PAPER);

        let sub = "关掉电脑，把烦恼留在工位，今晚的时间属于你自己";
        let ssz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 23.0, 18.0, sub, WIDTH as f32 - 70.0);
        let sw = measure_text(&fonts.cjk_bold, &fonts.bold, ssz, sub);
        draw_bold_cjk(&mut pm, fonts, ssz, (WIDTH as f32 - sw) * 0.5, 494.0, sub, 208);

        let sec_lbl = "今日战报";
        let slw = measure_text(&fonts.cjk_bold, &fonts.bold, 16.0, sec_lbl);
        draw_bold_cjk(
            &mut pm,
            fonts,
            16.0,
            (WIDTH as f32 - slw) * 0.5,
            558.0,
            sec_lbl,
            180,
        );

        let bx = 30.0f32;
        let by = 592.0f32;
        let bw_box = WIDTH as f32 - 60.0;
        let bh_box = 136.0f32;
        fill_round_rect(&mut pm, bx, by, bw_box, bh_box, 16.0, None, Some((200, 1.6)));
        let col_w = bw_box / 3.0;
        stroke_line_butt(&mut pm, bx + col_w, by + 16.0, bx + col_w, by + bh_box - 16.0, 96, 1.0);
        stroke_line_butt(&mut pm, bx + 2.0 * col_w, by + 16.0, bx + 2.0 * col_w, by + bh_box - 16.0, 96, 1.0);

        let earned_str = if cfg.monthly_salary > 0.0 {
            format!("¥{:.2}", prog.daily_salary + rt.stats.extra_salary_earned)
        } else {
            "无价".to_string()
        };
        let work_hours = cfg.daily_work_seconds() / 3600.0;
        let cols = [
            ("今日入账", earned_str),
            ("今日工时", format!("{:.1} 小时", work_hours)),
            ("健康打卡", format!("{} 次", rt.stats.health_checkins)),
        ];
        for (i, (lbl, val)) in cols.iter().enumerate() {
            let cx = bx + (i as f32) * col_w;
            draw_centered_bold_cjk(&mut pm, fonts, 18.0, cx, by + 22.0, col_w, 26.0, lbl, 196);
            let vsz = fit_text_size(&fonts.bold, &fonts.cjk_bold, 35.0, 22.0, val, col_w - 20.0);
            draw_centered_bold_num(&mut pm, fonts, vsz, cx, by + 66.0, col_w, 46.0, val, PAPER);
        }

        let cta = fs_cta_rect(true);
        fill_round_rect(&mut pm, cta.x, cta.y, cta.w, cta.h, 16.0, Some(PAPER), None);
        draw_centered_bold_cjk(&mut pm, fonts, 27.0, cta.x, cta.y, cta.w, cta.h, "明天再战，返回主屏", INK);
        return pm;
    }

    let fallback = ReminderItem {
        kind: ReminderKind::Kegel,
        label: "提肛".to_string(),
        text: String::new(),
        enabled: true,
    };
    let item = rt
        .active_reminder
        .as_ref()
        .or_else(|| cfg.reminders.first())
        .unwrap_or(&fallback);
    let copy = get_reminder_display_copy(item, &prog, cfg.stealth_mode);

    let top_l = format!("定时健康提醒 · {:02}:{:02}", now.hour(), now.minute());
    draw_bold_cjk(&mut pm, fonts, 20.0, 30.0, 28.0, &top_l, PAPER);
    draw_fs_timer_badge(&mut pm, fonts, cfg, rt);
    stroke_line_butt(&mut pm, 30.0, 74.0, WIDTH as f32 - 30.0, 74.0, 72, 1.2);

    // Filled white disc + crisp black icon
    let cx = WIDTH as f32 * 0.5;
    let cy = 222.0f32;
    fill_circle(&mut pm, cx, cy, 80.0, Some(PAPER), None);
    fill_circle(&mut pm, cx, cy, 94.0, None, Some((72, 1.4)));
    draw_reminder_icon(&mut pm, item.kind, cx, cy, 82.0, INK);

    let tsz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 60.0, 40.0, &copy.title, WIDTH as f32 - 64.0);
    let tw = measure_text(&fonts.cjk_bold, &fonts.bold, tsz, &copy.title);
    draw_bold_cjk(&mut pm, fonts, tsz, (WIDTH as f32 - tw) * 0.5, 356.0, &copy.title, PAPER);

    let ssz = fit_text_size(&fonts.cjk_bold, &fonts.bold, 24.0, 19.0, &copy.sub, WIDTH as f32 - 80.0);
    let sw = measure_text(&fonts.cjk_bold, &fonts.bold, ssz, &copy.sub);
    draw_bold_cjk(&mut pm, fonts, ssz, (WIDTH as f32 - sw) * 0.5, 450.0, &copy.sub, 208);

    if copy.has_dots {
        draw_kegel_dots_block(&mut pm, fonts, rt);
    }

    let cta = fs_cta_rect(false);
    fill_round_rect(&mut pm, cta.x, cta.y, cta.w, cta.h, 16.0, Some(PAPER), None);
    draw_centered_bold_cjk(
        &mut pm,
        fonts,
        26.0,
        cta.x,
        cta.y,
        cta.w,
        48.0,
        "已完成，返回主屏",
        INK,
    );
    draw_centered_bold_cjk(
        &mut pm,
        fonts,
        15.0,
        cta.x,
        cta.y + 48.0,
        cta.w,
        22.0,
        "健康打卡 +10",
        INK_MUTED,
    );

    let nb = fs_next_btn_rect();
    fill_round_rect(&mut pm, nb.x, nb.y, nb.w, nb.h, 12.0, None, Some((160, 1.4)));
    draw_centered_bold_cjk(&mut pm, fonts, 18.0, nb.x, nb.y, nb.w, nb.h, "换一条提醒", PAPER);

    let sb = fs_stealth_btn_rect();
    let stxt = if cfg.stealth_mode {
        "暗语防社死: 开"
    } else {
        "切换暗语防社死"
    };
    if cfg.stealth_mode {
        fill_round_rect(&mut pm, sb.x, sb.y, sb.w, sb.h, 12.0, Some(PAPER), None);
        draw_centered_bold_cjk(&mut pm, fonts, 18.0, sb.x, sb.y, sb.w, sb.h, stxt, INK);
    } else {
        fill_round_rect(&mut pm, sb.x, sb.y, sb.w, sb.h, 12.0, None, Some((160, 1.4)));
        draw_centered_bold_cjk(&mut pm, fonts, 18.0, sb.x, sb.y, sb.w, sb.h, stxt, PAPER);
    }

    pm
}

fn draw_offwork_cow(pm: &mut Pixmap, cx: f32, cy: f32) {
    // Celebration sparkles
    stroke_line(pm, cx - 122.0, cy - 60.0, cx - 108.0, cy - 46.0, PAPER, 4.0);
    stroke_line(pm, cx - 108.0, cy - 60.0, cx - 122.0, cy - 46.0, PAPER, 4.0);
    stroke_line(pm, cx + 118.0, cy - 68.0, cx + 132.0, cy - 54.0, PAPER, 4.0);
    stroke_line(pm, cx + 132.0, cy - 68.0, cx + 118.0, cy - 54.0, PAPER, 4.0);
    fill_circle(pm, cx - 84.0, cy - 86.0, 5.0, Some(PAPER), None);
    fill_circle(pm, cx + 100.0, cy - 8.0, 5.0, Some(PAPER), None);

    // Tossed flying tie on upper-right
    let tx = cx + 78.0;
    let ty = cy - 66.0;
    let mut tie = PathBuilder::new();
    tie.move_to(tx, ty);
    tie.line_to(tx + 18.0, ty - 14.0);
    tie.line_to(tx + 46.0, ty - 34.0);
    tie.line_to(tx + 28.0, ty - 4.0);
    tie.close();
    if let Some(p) = tie.finish() {
        pm.fill_path(&p, &gray_paint(PAPER), FillRule::Winding, ui_transform(), None);
    }

    // Body + arms + legs (white strokes on black)
    fill_round_rect(pm, cx - 42.0, cy + 10.0, 84.0, 62.0, 26.0, Some(INK), Some((PAPER, 4.5)));
    stroke_line(pm, cx - 42.0, cy + 28.0, cx - 72.0, cy - 12.0, PAPER, 5.0);
    stroke_line(pm, cx + 42.0, cy + 28.0, cx + 68.0, cy - 18.0, PAPER, 5.0);
    stroke_line(pm, cx - 22.0, cy + 70.0, cx - 40.0, cy + 90.0, PAPER, 5.5);
    stroke_line(pm, cx + 22.0, cy + 70.0, cx + 44.0, cy + 88.0, PAPER, 5.5);

    // Horns & ears
    for side in [-1.0f32, 1.0f32] {
        let mut hp = PathBuilder::new();
        hp.move_to(cx + side * 32.0, cy - 52.0);
        hp.quad_to(cx + side * 46.0, cy - 84.0, cx + side * 20.0, cy - 78.0);
        if let Some(p) = hp.finish() {
            let st = Stroke { width: 4.5, line_cap: LineCap::Round, ..Stroke::default() };
            pm.stroke_path(&p, &gray_paint(PAPER), &st, ui_transform(), None);
        }
        fill_round_rect(pm, cx + side * 50.0 - 12.0, cy - 42.0, 24.0, 14.0, 7.0, Some(INK), Some((PAPER, 4.0)));
    }

    // Head
    fill_round_rect(pm, cx - 48.0, cy - 64.0, 96.0, 82.0, 34.0, Some(INK), Some((PAPER, 4.8)));
    // Happy ^ ^ eyes
    for side in [-1.0f32, 1.0f32] {
        let ex = cx + side * 20.0;
        stroke_line(pm, ex - 9.0, cy - 28.0, ex, cy - 37.0, PAPER, 4.2);
        stroke_line(pm, ex, cy - 37.0, ex + 9.0, cy - 28.0, PAPER, 4.2);
    }
    // Snout
    fill_round_rect(pm, cx - 32.0, cy - 18.0, 64.0, 30.0, 14.0, Some(INK), Some((PAPER, 4.2)));
    fill_circle(pm, cx - 14.0, cy - 3.0, 3.8, Some(PAPER), None);
    fill_circle(pm, cx + 14.0, cy - 3.0, 3.8, Some(PAPER), None);
}

// =========================================================================
// Page 4: Work Mode Settings Screen (3 Tabs)
// =========================================================================

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum SettingsTab {
    Schedule,
    Gif,
    Reminders,
    Phone,
}

#[derive(Clone)]
pub struct WorkSettingsState {
    pub tab: SettingsTab,
    pub cfg: WorkModeConfig,
    pub salary_input: String,
    pub rem_page: usize,
    pub status_msg: String,
    pub gif_files: Vec<GifFileInfo>,
    pub gif_page: usize,
}

impl WorkSettingsState {
    pub fn from_config(cfg: &WorkModeConfig) -> Self {
        let sal = if cfg.monthly_salary > 0.0 {
            format!("{}", cfg.monthly_salary.round() as u64)
        } else {
            String::new()
        };
        Self {
            tab: SettingsTab::Schedule,
            cfg: cfg.clone(),
            salary_input: sal,
            rem_page: 0,
            status_msg: String::new(),
            gif_files: gif_stage::list_gif_files(),
            gif_page: 0,
        }
    }

    pub fn from_config_tab(cfg: &WorkModeConfig, tab: SettingsTab) -> Self {
        let mut st = Self::from_config(cfg);
        st.tab = tab;
        st
    }

    pub fn refresh_gif_files(&mut self) {
        self.gif_files = gif_stage::list_gif_files();
        let total_pages = ((self.gif_files.len() + GIF_PER_PAGE - 1) / GIF_PER_PAGE).max(1);
        if self.gif_page >= total_pages {
            self.gif_page = total_pages - 1;
        }
        self.status_msg = format!("已刷新 GIF 列表（{} 个）", self.gif_files.len());
    }

    pub fn sync_salary_from_input(&mut self) {
        self.cfg.monthly_salary = self.salary_input.parse::<f64>().unwrap_or(0.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkSettingsHit {
    SaveAndExit,
    SwitchTab(SettingsTab),
    ToggleEnabled,
    AdjustStart(i16),
    AdjustEnd(i16),
    ToggleWeekday(usize),
    SalaryPreset(u32),
    SalaryDigit(char),
    SalaryBackspace,
    SalaryClear,
    GifRefresh,
    GifClear,
    SetGifMode(GifDisplayMode),
    SelectGif(usize),
    GifPrevPage,
    GifNextPage,
    AdjustReminderInterval(i64),
    PreviewReminderNow,
    ToggleReminderStyle,
    ToggleStealthMode,
    ToggleMustConfirm,
    ToggleReminder(usize),
    DeleteReminder(usize),
    RemPrevPage,
    RemNextPage,
    QuickRemPhrase(usize),
}

pub enum SettingsAction {
    Stay,
    SaveAndReturnToClock { preview_reminder: bool },
}

const QUICK_REM_PHRASES: [&str; 4] = ["深呼吸", "伸懒腰", "吃水果", "放松眼睛"];
const REMINDER_STEPS: [u64; 7] = [5, 10, 15, 20, 30, 45, 60];
const GIF_PER_PAGE: usize = 5;

fn save_btn_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 144.0, 18.0, 144.0, 46.0)
}

fn seg_tab_rect(idx: usize) -> RectF {
    let seg_x = MARGIN;
    let seg_y = 94.0;
    let seg_w = CONTENT_W;
    let seg_h = 56.0;
    let pad = 4.0;
    let gap = 4.0;
    let count = 4.0f32;
    let tw = (seg_w - 2.0 * pad - (count - 1.0) * gap) / count;
    RectF::new(seg_x + pad + (idx as f32) * (tw + gap), seg_y + pad, tw, seg_h - 2.0 * pad)
}

fn toggle_enabled_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 180.0, 178.0, 160.0, 46.0)
}

fn time_step_rect(row: usize, btn_idx: usize) -> RectF {
    let y = if row == 0 { 266.0 } else { 334.0 };
    let h = 48.0;
    let right_edge = WIDTH as f32 - MARGIN - 20.0;
    let step_w = 66.0;
    let gap = 8.0;
    let val_w = 104.0;
    let x_p30 = right_edge - step_w;
    let x_p5 = x_p30 - gap - step_w;
    let x_val = x_p5 - gap - val_w;
    let x_m5 = x_val - gap - step_w;
    let x_m30 = x_m5 - gap - step_w;
    let xs = [x_m30, x_m5, x_p5, x_p30];
    RectF::new(xs[btn_idx], y, step_w, h)
}

fn weekday_chip_rect(idx: usize) -> RectF {
    let lx = MARGIN + 20.0;
    let total_w = CONTENT_W - 40.0;
    let gap = 8.0;
    let cw = (total_w - 6.0 * gap) / 7.0;
    RectF::new(lx + (idx as f32) * (cw + gap), 418.0, cw, 50.0)
}

fn salary_clear_btn_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 116.0, 548.0, 96.0, 46.0)
}

const SALARY_PRESETS: [(&str, u32); 6] = [
    ("5千", 5000),
    ("8千", 8000),
    ("1万", 10000),
    ("1.5万", 15000),
    ("2万", 20000),
    ("3万", 30000),
];

fn salary_preset_rect(idx: usize) -> RectF {
    let lx = MARGIN + 20.0;
    let total_w = CONTENT_W - 40.0;
    let gap = 8.0;
    let cw = (total_w - 5.0 * gap) / 6.0;
    RectF::new(lx + (idx as f32) * (cw + gap), 664.0, cw, 44.0)
}

fn salary_keypad_rect(idx: usize) -> RectF {
    let r = idx / 3;
    let c = idx % 3;
    let lx = MARGIN + 20.0;
    let total_w = CONTENT_W - 40.0;
    let gap = 10.0;
    let cw = (total_w - 2.0 * gap) / 3.0;
    let ch = 58.0;
    RectF::new(lx + (c as f32) * (cw + gap), 724.0 + (r as f32) * (ch + 10.0), cw, ch)
}

fn list_page_rect(is_next: bool) -> RectF {
    if is_next {
        RectF::new(WIDTH as f32 - MARGIN - 140.0, 524.0, 140.0, 38.0)
    } else {
        RectF::new(MARGIN, 524.0, 140.0, 38.0)
    }
}

fn gif_mode_chip_rect(idx: usize) -> RectF {
    let lx = MARGIN + 108.0;
    let total_w = CONTENT_W - 108.0;
    let gap = 10.0;
    let cw = (total_w - 2.0 * gap) / 3.0;
    RectF::new(lx + (idx as f32) * (cw + gap), 264.0, cw, 42.0)
}

fn gif_refresh_btn_rect() -> RectF {
    RectF::new(MARGIN, 316.0, 162.0, 42.0)
}

fn gif_clear_btn_rect() -> RectF {
    RectF::new(MARGIN + 176.0, 316.0, 140.0, 42.0)
}

fn gif_row_rect(row: usize) -> RectF {
    RectF::new(MARGIN, 368.0 + (row as f32) * 76.0, CONTENT_W, 68.0)
}

fn gif_pager_rect(is_next: bool) -> RectF {
    if is_next {
        RectF::new(WIDTH as f32 - MARGIN - 140.0, 758.0, 140.0, 42.0)
    } else {
        RectF::new(MARGIN, 758.0, 140.0, 42.0)
    }
}

fn phone_link_btn_rect() -> RectF {
    RectF::new((WIDTH as f32 - 310.0) * 0.5, 836.0, 310.0, 46.0)
}

// Tab 3 (Reminders 2.0) coordinates
fn rem_interval_rect(is_plus: bool) -> RectF {
    if is_plus {
        RectF::new(344.0, 178.0, 54.0, 40.0)
    } else {
        RectF::new(172.0, 178.0, 54.0, 40.0)
    }
}

fn rem_preview_rect() -> RectF {
    RectF::new(WIDTH as f32 - MARGIN - 188.0, 178.0, 170.0, 40.0)
}

fn rem_opt_rect(idx: usize) -> RectF {
    // 3 toggle options across CONTENT_W - 32 (682px) at y = 228, h = 40
    let lx = MARGIN + 16.0;
    let gap = 8.0;
    let w0 = 250.0f32;
    let w1 = 212.0f32;
    let w2 = (CONTENT_W - 32.0) - w0 - w1 - 2.0 * gap;
    match idx {
        0 => RectF::new(lx, 228.0, w0, 40.0),
        1 => RectF::new(lx + w0 + gap, 228.0, w1, 40.0),
        _ => RectF::new(lx + w0 + gap + w1 + gap, 228.0, w2, 40.0),
    }
}

fn rem_row_rect(row: usize) -> RectF {
    RectF::new(MARGIN + 16.0, 292.0 + (row as f32) * 56.0, CONTENT_W - 32.0, 50.0)
}

fn rem_del_rect(row: usize) -> RectF {
    let r = rem_row_rect(row);
    RectF::new(r.x + r.w - 68.0, r.y + 7.0, 60.0, r.h - 14.0)
}

fn quick_rem_rect(idx: usize) -> RectF {
    let gap = 10.0;
    let cw = (CONTENT_W - 3.0 * gap) / 4.0;
    RectF::new(MARGIN + (idx as f32) * (cw + gap), 570.0, cw, 44.0)
}

pub fn render_work_settings(fonts: &Fonts, st: &WorkSettingsState) -> Pixmap {
    let mut pm = new_screen_pixmap();
    pm.fill(Color::WHITE);

    draw_bold_cjk(&mut pm, fonts, 34.0, MARGIN, 18.0, "牛马模式设置", INK);
    let sbtn = save_btn_rect();
    fill_round_rect(&mut pm, sbtn.x, sbtn.y, sbtn.w, sbtn.h, 12.0, Some(INK), None);
    draw_centered_bold_cjk(&mut pm, fonts, 21.0, sbtn.x, sbtn.y, sbtn.w, sbtn.h, "保存返回", PAPER);
    stroke_line_butt(&mut pm, MARGIN, 78.0, WIDTH as f32 - MARGIN, 78.0, INK, 1.6);

    fill_round_rect(&mut pm, MARGIN, 94.0, CONTENT_W, 56.0, 12.0, Some(SURFACE), None);
    let tabs = [
        (SettingsTab::Schedule, "上班与薪资"),
        (SettingsTab::Gif, "GIF 动图"),
        (SettingsTab::Reminders, "健康提醒"),
        (SettingsTab::Phone, "手机传输"),
    ];
    for (i, (tab, lbl)) in tabs.iter().enumerate() {
        let tr = seg_tab_rect(i);
        let active = st.tab == *tab;
        if active {
            fill_round_rect(&mut pm, tr.x, tr.y, tr.w, tr.h, 9.0, Some(INK), None);
        }
        draw_centered_bold_cjk(
            &mut pm,
            fonts,
            19.0,
            tr.x,
            tr.y,
            tr.w,
            tr.h,
            lbl,
            if active { PAPER } else { INK_SUB },
        );
    }

    match st.tab {
        SettingsTab::Schedule => render_tab_schedule(&mut pm, fonts, st),
        SettingsTab::Gif => render_tab_gif(&mut pm, fonts, st),
        SettingsTab::Reminders => render_tab_reminders(&mut pm, fonts, st),
        SettingsTab::Phone => render_tab_phone(&mut pm, fonts, st),
    }

    pm
}

fn draw_step_btn(pm: &mut Pixmap, fonts: &Fonts, r: RectF, label: &str) {
    fill_round_rect(pm, r.x, r.y, r.w, r.h, 9.0, Some(PAPER), Some((LINE_LIGHT, 1.0)));
    draw_centered_bold_num(pm, fonts, 18.0, r.x, r.y, r.w, r.h, label, INK);
}

fn render_tab_schedule(pm: &mut Pixmap, fonts: &Fonts, st: &WorkSettingsState) {
    fill_round_rect(pm, MARGIN, 166.0, CONTENT_W, 70.0, 14.0, Some(SURFACE), None);
    draw_bold_cjk(pm, fonts, 23.0, MARGIN + 20.0, 176.0, "桌面牛马模式", INK);
    draw_bold_cjk(
        pm,
        fonts,
        15.0,
        MARGIN + 20.0,
        204.0,
        "桌面 GIF · 薪资计时 · 健康提醒",
        INK_MUTED,
    );
    let on = st.cfg.enabled;
    let sw_x = WIDTH as f32 - MARGIN - 20.0 - 92.0;
    let sw_y = 180.0f32;
    draw_switch(pm, sw_x, sw_y, 92.0, 42.0, on);
    let state_txt = if on { "已开启" } else { "已关闭" };
    let stw = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, state_txt);
    draw_bold_cjk(
        pm,
        fonts,
        19.0,
        sw_x - 14.0 - stw,
        centered_text_top(fonts, 19.0, sw_y + 21.0),
        state_txt,
        if on { INK_SUB } else { INK_MUTED },
    );

    fill_round_rect(pm, MARGIN, 248.0, CONTENT_W, 272.0, 14.0, Some(SURFACE), None);
    let rows = [
        ("上班时间", format_hm(st.cfg.start_minutes), 0usize),
        ("下班时间", format_hm(st.cfg.end_minutes), 1usize),
    ];
    for (title, val, r_idx) in rows {
        let y = if r_idx == 0 { 266.0 } else { 334.0 };
        draw_bold_cjk(
            pm,
            fonts,
            23.0,
            MARGIN + 20.0,
            centered_text_top(fonts, 23.0, y + 24.0),
            title,
            INK,
        );
        let labels = ["-30", "-5", "+5", "+30"];
        for (bi, lbl) in labels.iter().enumerate() {
            draw_step_btn(pm, fonts, time_step_rect(r_idx, bi), lbl);
        }
        let r_m5 = time_step_rect(r_idx, 1);
        let r_p5 = time_step_rect(r_idx, 2);
        let vx = r_m5.x + r_m5.w + 8.0;
        let vw = r_p5.x - 8.0 - vx;
        fill_round_rect(pm, vx, y, vw, 48.0, 10.0, Some(PAPER), Some((INK, 1.6)));
        draw_centered_bold_num(pm, fonts, 27.0, vx, y, vw, 48.0, &val, INK);
    }

    const WK_SHORT: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
    for (i, lbl) in WK_SHORT.iter().enumerate() {
        let r = weekday_chip_rect(i);
        let active = st.cfg.workdays[i];
        draw_choice_chip(pm, fonts, r, lbl, active, 22.0);
    }
    let dur_mins = (st.cfg.end_minutes as i64 - st.cfg.start_minutes as i64).max(30);
    let wk_summary = format!(
        "每周工作 {} 天 · 每日 {}",
        st.cfg.workday_count(),
        format_duration_cn(dur_mins)
    );
    draw_bold_cjk(pm, fonts, 18.0, MARGIN + 20.0, 483.0, &wk_summary, INK_MUTED);

    fill_round_rect(pm, MARGIN, 532.0, CONTENT_W, 472.0, 14.0, Some(SURFACE), None);
    draw_bold_cjk(
        pm,
        fonts,
        22.0,
        MARGIN + 20.0,
        centered_text_top(fonts, 22.0, 571.0),
        "月薪 (元)",
        INK,
    );

    let clr_r = salary_clear_btn_rect();
    let box_x = MARGIN + 150.0;
    let box_w = clr_r.x - 12.0 - box_x;
    fill_round_rect(pm, box_x, 548.0, box_w, 46.0, 10.0, Some(PAPER), Some((INK, 1.6)));
    if st.salary_input.is_empty() {
        draw_bold_cjk(
            pm,
            fonts,
            19.0,
            box_x + 14.0,
            centered_text_top(fonts, 19.0, 571.0),
            "点击下方数字输入月薪",
            INK_DISABLED,
        );
    } else {
        draw_bold_num(
            pm,
            fonts,
            26.0,
            box_x + 14.0,
            centered_num_top(fonts, 26.0, 571.0),
            &format!("¥ {}", st.salary_input),
            INK,
        );
    }
    fill_round_rect(pm, clr_r.x, clr_r.y, clr_r.w, clr_r.h, 9.0, Some(SURFACE_KEY), None);
    draw_centered_bold_cjk(pm, fonts, 19.0, clr_r.x, clr_r.y, clr_r.w, clr_r.h, "清空", INK_SUB);

    let calc_line = if st.cfg.monthly_salary > 0.0 {
        let m_days = st.cfg.monthly_work_days();
        let daily = st.cfg.monthly_salary / m_days;
        let per_sec = daily / st.cfg.daily_work_seconds();
        format!(
            "计薪 {:.2}天/月 · 日薪 ¥{:.2} · 每秒 ¥{}",
            m_days,
            daily,
            crate::work_mode::format_money_delta(per_sec)
        )
    } else {
        "输入月薪后，自动计算日薪与实时进账".to_string()
    };
    let fit_calc = truncate_text(&fonts.cjk_bold, &fonts.bold, 18.0, &calc_line, CONTENT_W - 40.0);
    draw_bold_cjk(pm, fonts, 18.0, MARGIN + 20.0, 614.0, &fit_calc, INK_MUTED);

    for (i, &(lbl, val)) in SALARY_PRESETS.iter().enumerate() {
        let r = salary_preset_rect(i);
        let active = st.cfg.monthly_salary.round() as u32 == val;
        draw_choice_chip(pm, fonts, r, lbl, active, 18.0);
    }

    const KEYPAD_LABELS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "清空", "0", "退格"];
    for (i, lbl) in KEYPAD_LABELS.iter().enumerate() {
        let r = salary_keypad_rect(i);
        let is_fn = i == 9 || i == 11;
        fill_round_rect(
            pm,
            r.x,
            r.y,
            r.w,
            r.h,
            12.0,
            Some(if is_fn { SURFACE_KEY } else { PAPER }),
            None,
        );
        if is_fn {
            draw_centered_bold_cjk(pm, fonts, 21.0, r.x, r.y, r.w, r.h, lbl, INK_SUB);
        } else {
            draw_centered_bold_num(pm, fonts, 28.0, r.x, r.y, r.w, r.h, lbl, INK);
        }
    }
}

fn draw_gif_pagination(pm: &mut Pixmap, fonts: &Fonts, page: usize, total_pages: usize) {
    let pr = gif_pager_rect(false);
    let nr = gif_pager_rect(true);
    let prev_ok = page > 0;
    let next_ok = page + 1 < total_pages;
    if prev_ok {
        fill_round_rect(pm, pr.x, pr.y, pr.w, pr.h, 10.0, Some(SURFACE), None);
    }
    draw_centered_bold_cjk(
        pm,
        fonts,
        17.0,
        pr.x,
        pr.y,
        pr.w,
        pr.h,
        "‹ 上一页",
        if prev_ok { INK } else { INK_DISABLED },
    );
    let ptxt = format!("{} / {}", page + 1, total_pages);
    draw_centered_bold_cjk(
        pm,
        fonts,
        16.0,
        pr.x + pr.w,
        pr.y,
        nr.x - (pr.x + pr.w),
        pr.h,
        &ptxt,
        INK_MUTED,
    );
    if next_ok {
        fill_round_rect(pm, nr.x, nr.y, nr.w, nr.h, 10.0, Some(SURFACE), None);
    }
    draw_centered_bold_cjk(
        pm,
        fonts,
        17.0,
        nr.x,
        nr.y,
        nr.w,
        nr.h,
        "下一页 ›",
        if next_ok { INK } else { INK_DISABLED },
    );
}

const GIF_MODES: [GifDisplayMode; 3] = [
    GifDisplayMode::Dither,
    GifDisplayMode::Quality,
    GifDisplayMode::Crisp,
];

fn render_tab_gif(pm: &mut Pixmap, fonts: &Fonts, st: &WorkSettingsState) {
    let profile = gif_stage::device_profile();
    fill_round_rect(pm, MARGIN, 162.0, CONTENT_W, 92.0, 14.0, Some(SURFACE), None);
    draw_bold_cjk(
        pm,
        fonts,
        22.0,
        MARGIN + 20.0,
        centered_text_top(fonts, 22.0, 188.0),
        "GIF 动图",
        INK,
    );
    let cap = if st.cfg.gif_mode == GifDisplayMode::Quality {
        let tag = if profile.has_color { "彩色" } else { "灰阶" };
        format!("{} · {} fps · GL16{}", profile.device_name, profile.quality_fps, tag)
    } else {
        format!("{} · {} fps · {}", profile.device_name, profile.max_fps, profile.waveform)
    };
    let cw = measure_text(&fonts.cjk_bold, &fonts.bold, 14.0, &cap);
    draw_bold_cjk(
        pm,
        fonts,
        14.0,
        WIDTH as f32 - MARGIN - 20.0 - cw,
        centered_text_top(fonts, 14.0, 188.0),
        &cap,
        INK_MUTED,
    );
    let folder = format!("目录：{} · 放入 .gif 后点刷新，保存生效", GIF_DIR);
    let folder_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 13.5, &folder, CONTENT_W - 40.0);
    draw_bold_cjk(pm, fonts, 13.5, MARGIN + 20.0, 218.0, &folder_fit, INK_SUB);

    draw_bold_cjk(
        pm,
        fonts,
        17.0,
        MARGIN + 4.0,
        centered_text_top(fonts, 17.0, 285.0),
        "显示效果",
        INK_SUB,
    );
    for (i, &mode) in GIF_MODES.iter().enumerate() {
        draw_choice_chip(
            pm,
            fonts,
            gif_mode_chip_rect(i),
            mode.label(profile.has_color),
            st.cfg.gif_mode == mode,
            16.0,
        );
    }

    let rbtn = gif_refresh_btn_rect();
    fill_round_rect(pm, rbtn.x, rbtn.y, rbtn.w, rbtn.h, 10.0, Some(INK), None);
    draw_centered_bold_cjk(pm, fonts, 17.0, rbtn.x, rbtn.y, rbtn.w, rbtn.h, "刷新 GIF 列表", PAPER);
    let cbtn = gif_clear_btn_rect();
    fill_round_rect(pm, cbtn.x, cbtn.y, cbtn.w, cbtn.h, 10.0, Some(SURFACE), None);
    draw_centered_bold_cjk(
        pm,
        fonts,
        17.0,
        cbtn.x,
        cbtn.y,
        cbtn.w,
        cbtn.h,
        "清除选择",
        if st.cfg.gif_path.is_empty() { INK_DISABLED } else { INK_SUB },
    );
    let right_txt = if !st.status_msg.is_empty() {
        st.status_msg.clone()
    } else if st.cfg.gif_path.is_empty() {
        "未选择 GIF".to_string()
    } else {
        format!("当前：{}", st.cfg.gif_path)
    };
    let right_x = cbtn.x + cbtn.w + 16.0;
    let max_rw = WIDTH as f32 - MARGIN - right_x;
    let right_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 15.0, &right_txt, max_rw);
    let rw = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, &right_fit);
    draw_bold_cjk(
        pm,
        fonts,
        15.0,
        WIDTH as f32 - MARGIN - rw,
        centered_text_top(fonts, 15.0, rbtn.y + rbtn.h * 0.5),
        &right_fit,
        INK_MUTED,
    );

    let total = st.gif_files.len();
    if total == 0 {
        fill_round_rect(pm, MARGIN, 368.0, CONTENT_W, 200.0, 14.0, Some(SURFACE), None);
        draw_centered_bold_cjk(pm, fonts, 20.0, MARGIN, 420.0, CONTENT_W, 30.0, "还没有 GIF 文件", INK_SUB);
        draw_centered_bold_cjk(
            pm,
            fonts,
            15.0,
            MARGIN,
            456.0,
            CONTENT_W,
            24.0,
            "把 .gif 放进上面的文件夹",
            INK_MUTED,
        );
        draw_centered_bold_cjk(
            pm,
            fonts,
            15.0,
            MARGIN,
            484.0,
            CONTENT_W,
            24.0,
            "然后点「刷新 GIF 列表」",
            INK_MUTED,
        );
    } else {
        let total_pages = ((total + GIF_PER_PAGE - 1) / GIF_PER_PAGE).max(1);
        let page = st.gif_page.min(total_pages - 1);
        let start = page * GIF_PER_PAGE;
        let end = (start + GIF_PER_PAGE).min(total);
        for (row_i, idx) in (start..end).enumerate() {
            let info = &st.gif_files[idx];
            let rr = gif_row_rect(row_i);
            let selected = !st.cfg.gif_path.is_empty() && st.cfg.gif_path == info.name;
            if selected {
                fill_round_rect(pm, rr.x, rr.y, rr.w, rr.h, 14.0, Some(INK), None);
            } else {
                fill_round_rect(pm, rr.x, rr.y, rr.w, rr.h, 14.0, Some(SURFACE), None);
            }
            let icon_x = rr.x + 16.0;
            let icon_y = rr.y + 17.0;
            fill_round_rect(pm, icon_x, icon_y, 44.0, 34.0, 8.0, Some(PAPER), None);
            draw_centered_bold_cjk(pm, fonts, 12.0, icon_x, icon_y, 44.0, 34.0, "GIF", INK);
            let text_x = rr.x + 76.0;
            let right_reserved = 96.0;
            let name = truncate_text(
                &fonts.cjk_bold,
                &fonts.bold,
                19.0,
                &info.name,
                rr.w - (text_x - rr.x) - right_reserved,
            );
            draw_bold_cjk(
                pm,
                fonts,
                19.0,
                text_x,
                centered_text_top(fonts, 19.0, rr.y + 24.0),
                &name,
                if selected { PAPER } else { INK },
            );
            let size_txt = if info.size_bytes >= 1024 * 1024 {
                format!("{:.2} MB", info.size_bytes as f64 / 1048576.0)
            } else {
                format!("{:.0} KB", info.size_bytes as f64 / 1024.0)
            };
            draw_bold_cjk(
                pm,
                fonts,
                13.0,
                text_x,
                centered_text_top(fonts, 13.0, rr.y + 48.0),
                &size_txt,
                if selected { 208 } else { INK_MUTED },
            );
            let action = if selected { "使用中" } else { "选择 ›" };
            let aw = measure_text(&fonts.cjk_bold, &fonts.bold, 15.0, action);
            draw_bold_cjk(
                pm,
                fonts,
                15.0,
                rr.x + rr.w - 20.0 - aw,
                centered_text_top(fonts, 15.0, rr.y + rr.h * 0.5),
                action,
                if selected { PAPER } else { INK_MUTED },
            );
        }
        if total_pages > 1 {
            draw_gif_pagination(pm, fonts, page, total_pages);
        }
    }
    draw_phone_link_btn(pm, fonts, "手机扫码上传 GIF / 选择文件");
    draw_centered_bold_cjk(
        pm,
        fonts,
        13.0,
        MARGIN,
        894.0,
        CONTENT_W,
        22.0,
        "选择后点右上角「保存返回」生效 · 帧率自动按设备局刷上限优化",
        INK_DISABLED,
    );
}

fn render_tab_reminders(pm: &mut Pixmap, fonts: &Fonts, st: &WorkSettingsState) {
    fill_round_rect(pm, MARGIN, 166.0, CONTENT_W, 114.0, 14.0, Some(SURFACE), None);
    draw_bold_cjk(
        pm,
        fonts,
        20.0,
        MARGIN + 16.0,
        centered_text_top(fonts, 20.0, 198.0),
        "提醒频率",
        INK,
    );

    let r_minus = rem_interval_rect(false);
    let r_plus = rem_interval_rect(true);
    draw_step_btn(pm, fonts, r_minus, "-");
    draw_step_btn(pm, fonts, r_plus, "+");
    let vx = r_minus.x + r_minus.w + 6.0;
    let vw = r_plus.x - 6.0 - vx;
    fill_round_rect(pm, vx, 178.0, vw, 40.0, 9.0, Some(PAPER), Some((LINE_LIGHT, 1.0)));
    draw_centered_bold_cjk(
        pm,
        fonts,
        19.0,
        vx,
        178.0,
        vw,
        40.0,
        &format!("{} 分", st.cfg.reminder_interval_mins),
        INK,
    );

    let pbtn = rem_preview_rect();
    fill_round_rect(pm, pbtn.x, pbtn.y, pbtn.w, pbtn.h, 10.0, Some(INK), None);
    draw_centered_bold_cjk(pm, fonts, 17.0, pbtn.x, pbtn.y, pbtn.w, pbtn.h, "回时钟测试一条", PAPER);

    let style_lbl = if st.cfg.reminder_style == ReminderStyle::Fullscreen {
        "样式: 全屏反白强提醒"
    } else {
        "样式: 横幅条模式"
    };
    let stealth_lbl = if st.cfg.stealth_mode {
        "防社死暗语: 开"
    } else {
        "防社死暗语: 关"
    };
    let confirm_lbl = if st.cfg.must_confirm_reminder {
        "必须打卡: 开"
    } else {
        "必须打卡: 关"
    };
    let opts = [
        (style_lbl, st.cfg.reminder_style == ReminderStyle::Fullscreen),
        (stealth_lbl, st.cfg.stealth_mode),
        (confirm_lbl, st.cfg.must_confirm_reminder),
    ];
    for (i, &(lbl, active)) in opts.iter().enumerate() {
        let r = rem_opt_rect(i);
        draw_choice_chip(pm, fonts, r, lbl, active, 16.0);
    }

    const PER_PAGE: usize = 4;
    let total = st.cfg.reminders.len();
    let total_pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);
    let page = st.rem_page.min(total_pages - 1);
    let start = page * PER_PAGE;
    let end = (start + PER_PAGE).min(total);

    for (row_i, idx) in (start..end).enumerate() {
        let item = &st.cfg.reminders[idx];
        let rr = rem_row_rect(row_i);
        let cy = rr.y + rr.h * 0.5;
        fill_round_rect(pm, rr.x, rr.y, rr.w, rr.h, 12.0, Some(SURFACE), None);

        let sw_x = rr.x + 14.0;
        draw_switch(pm, sw_x, cy - 13.0, 46.0, 26.0, item.enabled);

        let is_custom = matches!(item.kind, ReminderKind::Custom);
        let label_x = rr.x + 72.0;
        let text_max = if is_custom {
            rr.x + rr.w - 78.0 - label_x
        } else {
            rr.x + rr.w - 16.0 - label_x
        };
        let label_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 19.0, &item.label, text_max);
        let lw = measure_text(&fonts.cjk_bold, &fonts.bold, 19.0, &label_fit);
        draw_bold_cjk(
            pm,
            fonts,
            19.0,
            label_x,
            centered_text_top(fonts, 19.0, cy),
            &label_fit,
            if item.enabled { INK } else { INK_MUTED },
        );
        let sep_x = label_x + lw + 8.0;
        let text_max2 = label_x + text_max - sep_x - 14.0;
        if text_max2 > 24.0 {
            draw_bold_cjk(
                pm,
                fonts,
                16.0,
                sep_x,
                centered_text_top(fonts, 16.0, cy),
                "·",
                INK_DISABLED,
            );
            let text_fit = truncate_text(&fonts.cjk_bold, &fonts.bold, 15.0, &item.text, text_max2);
            draw_bold_cjk(
                pm,
                fonts,
                15.0,
                sep_x + 14.0,
                centered_text_top(fonts, 15.0, cy),
                &text_fit,
                INK_MUTED,
            );
        }

        if is_custom {
            let dr = rem_del_rect(row_i);
            fill_round_rect(pm, dr.x, dr.y, dr.w, dr.h, 8.0, Some(PAPER), Some((LINE_LIGHT, 1.0)));
            draw_centered_bold_cjk(pm, fonts, 16.0, dr.x, dr.y, dr.w, dr.h, "删除", INK_SUB);
        }
    }

    if total_pages > 1 {
        draw_list_pagination(pm, fonts, page, total_pages);
    } else if !st.status_msg.is_empty() {
        draw_bold_cjk(pm, fonts, 17.0, MARGIN + 16.0, 533.0, &st.status_msg, INK_MUTED);
    }

    for (i, &phrase) in QUICK_REM_PHRASES.iter().enumerate() {
        let r = quick_rem_rect(i);
        fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(SURFACE), None);
        draw_centered_bold_cjk(pm, fonts, 18.0, r.x, r.y, r.w, r.h, &format!("+{}", phrase), INK);
    }

    fill_round_rect(pm, MARGIN, 630.0, CONTENT_W, 144.0, 14.0, Some(SURFACE), None);
    draw_centered_bold_cjk(
        pm,
        fonts,
        18.0,
        MARGIN,
        646.0,
        CONTENT_W,
        28.0,
        "用手机输入中文自定义提醒",
        INK_SUB,
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        14.0,
        MARGIN,
        682.0,
        CONTENT_W,
        24.0,
        "已移除设备上的英文键盘：扫码后在手机填写中文标题与说明",
        INK_MUTED,
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        14.0,
        MARGIN,
        708.0,
        CONTENT_W,
        24.0,
        "添加后会自动出现在上方列表，可单独开关或删除",
        INK_MUTED,
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        13.0,
        MARGIN,
        738.0,
        CONTENT_W,
        22.0,
        "上方快捷词条仍可直接点选，作为自定义提醒加入",
        INK_DISABLED,
    );
    draw_phone_link_btn(pm, fonts, "手机扫码输入自定义提醒");
}

fn draw_list_pagination(pm: &mut Pixmap, fonts: &Fonts, page: usize, total_pages: usize) {
    let pr = list_page_rect(false);
    let nr = list_page_rect(true);
    let prev_ok = page > 0;
    let next_ok = page + 1 < total_pages;
    if prev_ok {
        fill_round_rect(pm, pr.x, pr.y, pr.w, pr.h, 10.0, Some(SURFACE), None);
    }
    draw_centered_bold_cjk(
        pm,
        fonts,
        18.0,
        pr.x,
        pr.y,
        pr.w,
        pr.h,
        "‹ 上一页",
        if prev_ok { INK } else { INK_DISABLED },
    );

    let ptxt = format!("{} / {}", page + 1, total_pages);
    draw_centered_bold_cjk(
        pm,
        fonts,
        17.0,
        pr.x + pr.w,
        pr.y,
        nr.x - (pr.x + pr.w),
        pr.h,
        &ptxt,
        INK_MUTED,
    );

    if next_ok {
        fill_round_rect(pm, nr.x, nr.y, nr.w, nr.h, 10.0, Some(SURFACE), None);
    }
    draw_centered_bold_cjk(
        pm,
        fonts,
        18.0,
        nr.x,
        nr.y,
        nr.w,
        nr.h,
        "下一页 ›",
        if next_ok { INK } else { INK_DISABLED },
    );
}

fn draw_phone_link_btn(pm: &mut Pixmap, fonts: &Fonts, label: &str) {
    let r = phone_link_btn_rect();
    fill_round_rect(pm, r.x, r.y, r.w, r.h, 10.0, Some(INK), None);
    draw_centered_bold_cjk(pm, fonts, 16.0, r.x, r.y, r.w, r.h, label, PAPER);
}

fn draw_qr_code(pm: &mut Pixmap, data: &str, x: f32, y: f32, size: f32) {
    let Ok(code) = QrCode::new(data.as_bytes()) else {
        return;
    };
    let width = code.width();
    let colors = code.to_colors();
    let quiet = 2usize;
    let total = width + quiet * 2;
    let module = (size / total as f32).floor().max(1.0);
    let draw_size = module * total as f32;
    let ox = (x + (size - draw_size) * 0.5).round();
    let oy = (y + (size - draw_size) * 0.5).round();
    fill_rect(pm, ox, oy, draw_size, draw_size, PAPER);
    for row in 0..width {
        for col in 0..width {
            if colors[row * width + col] == QrColor::Dark {
                let px = ox + (col + quiet) as f32 * module;
                let py = oy + (row + quiet) as f32 * module;
                fill_rect(pm, px, py, module, module, INK);
            }
        }
    }
}

fn render_tab_phone(pm: &mut Pixmap, fonts: &Fonts, st: &WorkSettingsState) {
    let url = phone_server::base_url();
    draw_centered_bold_cjk(
        pm,
        fonts,
        21.0,
        MARGIN,
        172.0,
        CONTENT_W,
        28.0,
        "手机扫码，上传 GIF / 输入中文提醒",
        INK_SUB,
    );
    let qr_size = 264.0f32;
    let qr_x = (WIDTH as f32 - qr_size) * 0.5;
    let qr_y = 210.0f32;
    draw_qr_code(pm, &url, qr_x, qr_y, qr_size);

    draw_centered_bold_cjk(pm, fonts, 21.0, MARGIN, 486.0, CONTENT_W, 30.0, &url, INK);

    let status = phone_server::status_text();
    let status_line = truncate_text(
        &fonts.cjk_bold,
        &fonts.bold,
        16.0,
        &format!("状态：{}", status),
        CONTENT_W - 20.0,
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        16.0,
        MARGIN,
        526.0,
        CONTENT_W,
        24.0,
        &status_line,
        INK_MUTED,
    );

    let lines = [
        "1. 手机连接同一个 Wi-Fi，扫码打开上传页面",
        "2. 上传 GIF 会自动设为当前动图；输入中文标题和说明即可添加提醒",
        "3. 完成后回到这里，点右上角「保存返回」查看",
    ];
    for (i, line) in lines.iter().enumerate() {
        draw_centered_bold_cjk(
            pm,
            fonts,
            15.0,
            MARGIN,
            580.0 + (i as f32) * 30.0,
            CONTENT_W,
            24.0,
            line,
            INK_MUTED,
        );
    }
    let path_line = truncate_text(
        &fonts.cjk_bold,
        &fonts.bold,
        13.0,
        &format!("GIF 保存目录：{}", GIF_DIR),
        CONTENT_W - 30.0,
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        13.0,
        MARGIN,
        694.0,
        CONTENT_W,
        22.0,
        &path_line,
        INK_DISABLED,
    );
    let count_line = format!(
        "已发现 {} 个 GIF · 当前共 {} 条提醒",
        st.gif_files.len(),
        st.cfg.reminders.len()
    );
    draw_centered_bold_cjk(
        pm,
        fonts,
        14.0,
        MARGIN,
        730.0,
        CONTENT_W,
        24.0,
        &count_line,
        INK_MUTED,
    );
}

pub fn hit_test_work_settings(sx: u32, sy: u32, st: &WorkSettingsState) -> Option<WorkSettingsHit> {
    let x = sx as f32;
    let y = sy as f32;

    if save_btn_rect().contains(x, y) {
        return Some(WorkSettingsHit::SaveAndExit);
    }

    for (i, tab) in [
        SettingsTab::Schedule,
        SettingsTab::Gif,
        SettingsTab::Reminders,
        SettingsTab::Phone,
    ]
    .iter()
    .enumerate()
    {
        if seg_tab_rect(i).contains(x, y) {
            return Some(WorkSettingsHit::SwitchTab(*tab));
        }
    }

    match st.tab {
        SettingsTab::Schedule => {
            if toggle_enabled_rect().contains(x, y) {
                return Some(WorkSettingsHit::ToggleEnabled);
            }
            let deltas = [-30i16, -5, 5, 30];
            for (bi, &d) in deltas.iter().enumerate() {
                if time_step_rect(0, bi).contains(x, y) {
                    return Some(WorkSettingsHit::AdjustStart(d));
                }
                if time_step_rect(1, bi).contains(x, y) {
                    return Some(WorkSettingsHit::AdjustEnd(d));
                }
            }
            for i in 0..7 {
                if weekday_chip_rect(i).contains(x, y) {
                    return Some(WorkSettingsHit::ToggleWeekday(i));
                }
            }
            if salary_clear_btn_rect().contains(x, y) {
                return Some(WorkSettingsHit::SalaryClear);
            }
            for (i, &(_, val)) in SALARY_PRESETS.iter().enumerate() {
                if salary_preset_rect(i).contains(x, y) {
                    return Some(WorkSettingsHit::SalaryPreset(val));
                }
            }
            const KEY_VALS: [Option<WorkSettingsHit>; 12] = [
                Some(WorkSettingsHit::SalaryDigit('1')),
                Some(WorkSettingsHit::SalaryDigit('2')),
                Some(WorkSettingsHit::SalaryDigit('3')),
                Some(WorkSettingsHit::SalaryDigit('4')),
                Some(WorkSettingsHit::SalaryDigit('5')),
                Some(WorkSettingsHit::SalaryDigit('6')),
                Some(WorkSettingsHit::SalaryDigit('7')),
                Some(WorkSettingsHit::SalaryDigit('8')),
                Some(WorkSettingsHit::SalaryDigit('9')),
                Some(WorkSettingsHit::SalaryClear),
                Some(WorkSettingsHit::SalaryDigit('0')),
                Some(WorkSettingsHit::SalaryBackspace),
            ];
            for (i, hit_opt) in KEY_VALS.into_iter().enumerate() {
                if salary_keypad_rect(i).contains(x, y) {
                    return hit_opt;
                }
            }
        }
        SettingsTab::Gif => {
            for (i, &mode) in GIF_MODES.iter().enumerate() {
                if gif_mode_chip_rect(i).contains(x, y) {
                    return Some(WorkSettingsHit::SetGifMode(mode));
                }
            }
            if gif_refresh_btn_rect().contains(x, y) {
                return Some(WorkSettingsHit::GifRefresh);
            }
            if gif_clear_btn_rect().contains(x, y) {
                return Some(WorkSettingsHit::GifClear);
            }
            if phone_link_btn_rect().contains(x, y) {
                return Some(WorkSettingsHit::SwitchTab(SettingsTab::Phone));
            }
            let total = st.gif_files.len();
            if total > 0 {
                let total_pages = ((total + GIF_PER_PAGE - 1) / GIF_PER_PAGE).max(1);
                let page = st.gif_page.min(total_pages - 1);
                let start = page * GIF_PER_PAGE;
                let end = (start + GIF_PER_PAGE).min(total);
                for (row_i, idx) in (start..end).enumerate() {
                    if gif_row_rect(row_i).contains(x, y) {
                        return Some(WorkSettingsHit::SelectGif(idx));
                    }
                }
                if total_pages > 1 {
                    if page > 0 && gif_pager_rect(false).contains(x, y) {
                        return Some(WorkSettingsHit::GifPrevPage);
                    }
                    if page + 1 < total_pages && gif_pager_rect(true).contains(x, y) {
                        return Some(WorkSettingsHit::GifNextPage);
                    }
                }
            }
        }
        SettingsTab::Reminders => {
            if rem_interval_rect(false).contains(x, y) {
                return Some(WorkSettingsHit::AdjustReminderInterval(-1));
            }
            if rem_interval_rect(true).contains(x, y) {
                return Some(WorkSettingsHit::AdjustReminderInterval(1));
            }
            if rem_preview_rect().contains(x, y) {
                return Some(WorkSettingsHit::PreviewReminderNow);
            }
            if rem_opt_rect(0).contains(x, y) {
                return Some(WorkSettingsHit::ToggleReminderStyle);
            }
            if rem_opt_rect(1).contains(x, y) {
                return Some(WorkSettingsHit::ToggleStealthMode);
            }
            if rem_opt_rect(2).contains(x, y) {
                return Some(WorkSettingsHit::ToggleMustConfirm);
            }

            const PER_PAGE: usize = 4;
            let total = st.cfg.reminders.len();
            let total_pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);
            let page = st.rem_page.min(total_pages - 1);
            let start = page * PER_PAGE;
            let count = (total - start).min(PER_PAGE);

            for row_i in 0..count {
                let idx = start + row_i;
                let is_custom = matches!(st.cfg.reminders[idx].kind, ReminderKind::Custom);
                if is_custom && rem_del_rect(row_i).contains(x, y) {
                    return Some(WorkSettingsHit::DeleteReminder(idx));
                }
                if rem_row_rect(row_i).contains(x, y) {
                    return Some(WorkSettingsHit::ToggleReminder(idx));
                }
            }

            if total_pages > 1 {
                if page > 0 && list_page_rect(false).contains(x, y) {
                    return Some(WorkSettingsHit::RemPrevPage);
                }
                if page + 1 < total_pages && list_page_rect(true).contains(x, y) {
                    return Some(WorkSettingsHit::RemNextPage);
                }
            }

            for i in 0..QUICK_REM_PHRASES.len() {
                if quick_rem_rect(i).contains(x, y) {
                    return Some(WorkSettingsHit::QuickRemPhrase(i));
                }
            }
            if phone_link_btn_rect().contains(x, y) {
                return Some(WorkSettingsHit::SwitchTab(SettingsTab::Phone));
            }
        }
        SettingsTab::Phone => {}
    }

    None
}

fn step_choice(cur: u64, choices: &[u64], dir: i64) -> u64 {
    let idx = choices
        .iter()
        .enumerate()
        .min_by_key(|(_, &v)| (v as i64 - cur as i64).abs())
        .map(|(i, _)| i)
        .unwrap_or(0);
    let next = if dir > 0 {
        (idx + 1).min(choices.len() - 1)
    } else {
        idx.saturating_sub(1)
    };
    choices[next]
}

pub fn apply_work_settings_hit(st: &mut WorkSettingsState, hit: WorkSettingsHit) -> SettingsAction {
    st.status_msg.clear();
    match hit {
        WorkSettingsHit::SaveAndExit => {
            st.cfg.sanitize();
            return SettingsAction::SaveAndReturnToClock {
                preview_reminder: false,
            };
        }
        WorkSettingsHit::SwitchTab(tab) => {
            st.tab = tab;
        }
        WorkSettingsHit::ToggleEnabled => {
            st.cfg.enabled = !st.cfg.enabled;
        }
        WorkSettingsHit::AdjustStart(delta) => {
            let next = (st.cfg.start_minutes as i16 + delta).clamp(0, 23 * 60 + 25) as u16;
            st.cfg.start_minutes = next;
            if st.cfg.end_minutes < st.cfg.start_minutes + 30 {
                st.cfg.end_minutes = (st.cfg.start_minutes + 30).min(23 * 60 + 55);
            }
        }
        WorkSettingsHit::AdjustEnd(delta) => {
            let min_end = (st.cfg.start_minutes + 30) as i16;
            let next = (st.cfg.end_minutes as i16 + delta).clamp(min_end, 23 * 60 + 55) as u16;
            st.cfg.end_minutes = next;
        }
        WorkSettingsHit::ToggleWeekday(idx) => {
            if idx < 7 {
                let active_cnt = st.cfg.workday_count();
                if !st.cfg.workdays[idx] || active_cnt > 1 {
                    st.cfg.workdays[idx] = !st.cfg.workdays[idx];
                }
            }
        }
        WorkSettingsHit::SalaryPreset(val) => {
            st.salary_input = val.to_string();
            st.sync_salary_from_input();
        }
        WorkSettingsHit::SalaryDigit(ch) => {
            if st.salary_input.len() < 7 {
                if st.salary_input == "0" {
                    st.salary_input.clear();
                }
                st.salary_input.push(ch);
                st.sync_salary_from_input();
            }
        }
        WorkSettingsHit::SalaryBackspace => {
            st.salary_input.pop();
            st.sync_salary_from_input();
        }
        WorkSettingsHit::SalaryClear => {
            st.salary_input.clear();
            st.sync_salary_from_input();
        }
        WorkSettingsHit::GifRefresh => {
            st.refresh_gif_files();
        }
        WorkSettingsHit::GifClear => {
            st.cfg.gif_path.clear();
            st.status_msg = "已清除 GIF 选择".to_string();
        }
        WorkSettingsHit::SetGifMode(mode) => {
            st.cfg.gif_mode = mode;
            let has_color = gif_stage::device_profile().has_color;
            st.status_msg = format!("已切换为「{}」，保存返回生效", mode.label(has_color));
        }
        WorkSettingsHit::SelectGif(idx) => {
            if let Some(info) = st.gif_files.get(idx).cloned() {
                st.cfg.gif_path = info.name.clone();
                st.status_msg = format!("已选择 {}", info.name);
            }
        }
        WorkSettingsHit::GifPrevPage => {
            st.gif_page = st.gif_page.saturating_sub(1);
        }
        WorkSettingsHit::GifNextPage => {
            let total_pages = ((st.gif_files.len() + GIF_PER_PAGE - 1) / GIF_PER_PAGE).max(1);
            if st.gif_page + 1 < total_pages {
                st.gif_page += 1;
            }
        }
        WorkSettingsHit::AdjustReminderInterval(dir) => {
            st.cfg.reminder_interval_mins =
                step_choice(st.cfg.reminder_interval_mins, &REMINDER_STEPS, dir);
        }
        WorkSettingsHit::PreviewReminderNow => {
            st.cfg.sanitize();
            return SettingsAction::SaveAndReturnToClock {
                preview_reminder: true,
            };
        }
        WorkSettingsHit::ToggleReminderStyle => {
            st.cfg.reminder_style = if st.cfg.reminder_style == ReminderStyle::Fullscreen {
                ReminderStyle::Banner
            } else {
                ReminderStyle::Fullscreen
            };
        }
        WorkSettingsHit::ToggleStealthMode => {
            st.cfg.stealth_mode = !st.cfg.stealth_mode;
        }
        WorkSettingsHit::ToggleMustConfirm => {
            st.cfg.must_confirm_reminder = !st.cfg.must_confirm_reminder;
        }
        WorkSettingsHit::ToggleReminder(idx) => {
            if let Some(r) = st.cfg.reminders.get_mut(idx) {
                r.enabled = !r.enabled;
            }
        }
        WorkSettingsHit::DeleteReminder(idx) => {
            let can_delete = st
                .cfg
                .reminders
                .get(idx)
                .map(|r| matches!(r.kind, ReminderKind::Custom))
                .unwrap_or(false);
            if can_delete {
                st.cfg.reminders.remove(idx);
                let total_pages = ((st.cfg.reminders.len() + 3) / 4).max(1);
                if st.rem_page >= total_pages {
                    st.rem_page = total_pages - 1;
                }
            }
        }
        WorkSettingsHit::RemPrevPage => {
            st.rem_page = st.rem_page.saturating_sub(1);
        }
        WorkSettingsHit::RemNextPage => {
            let total_pages = ((st.cfg.reminders.len() + 3) / 4).max(1);
            if st.rem_page + 1 < total_pages {
                st.rem_page += 1;
            }
        }
        WorkSettingsHit::QuickRemPhrase(i) => {
            if let Some(&phrase) = QUICK_REM_PHRASES.get(i) {
                st.cfg.reminders.push(ReminderItem {
                    kind: ReminderKind::Custom,
                    label: phrase.to_string(),
                    text: format!("{}时间到！打工人劳逸结合", phrase),
                    enabled: true,
                });
                st.rem_page = ((st.cfg.reminders.len() + 3) / 4).saturating_sub(1);
                st.status_msg = format!("已添加提醒「{}」", phrase);
            }
        }
    }
    SettingsAction::Stay
}

#[cfg(test)]
mod tests {
    use super::*;

    fn center(r: RectF) -> (u32, u32) {
        ((r.x + r.w * 0.5) as u32, (r.y + r.h * 0.5) as u32)
    }

    #[test]
    fn test_clock_hit_testing() {
        let (wx, wy) = center(clock_footer_rect(0));
        assert_eq!(hit_test_clock(wx, wy, true), ClockHit::BackWeather);
        assert_eq!(hit_test_clock(wx, wy, false), ClockHit::BackWeather);

        let (tx, ty) = center(clock_footer_rect(1));
        assert_eq!(hit_test_clock(tx, ty, true), ClockHit::ToggleWorkMode);
        assert_eq!(hit_test_clock(tx, ty, false), ClockHit::ToggleWorkMode);

        let (sx, sy) = center(clock_footer_rect(2));
        assert_eq!(hit_test_clock(sx, sy, true), ClockHit::OpenSettings);

        let (tbx, tby) = center(work_topbar_rect());
        assert_eq!(hit_test_clock(tbx, tby, true), ClockHit::BackWeather);

        let (hx, hy) = center(work_hero_rect());
        assert_eq!(hit_test_clock(hx, hy, true), ClockHit::ToggleHeroMode);
        assert_eq!(hit_test_clock(hx, hy, false), ClockHit::BackWeather);

        let (px, py) = center(clock_gif_stage_rect());
        assert_eq!(hit_test_clock(px, py, true), ClockHit::GifTap);
        assert_eq!(hit_test_clock(px, py, false), ClockHit::BackWeather);
    }

    #[test]
    fn test_fullscreen_hit_testing() {
        let (cx, cy) = center(fs_cta_rect(false));
        assert_eq!(
            hit_test_fullscreen_reminder(cx, cy, FullscreenMode::Reminder, true),
            Some(FullscreenHit::DoneOrBack)
        );
        let (dx, dy) = center(fs_kegel_dots_rect());
        assert_eq!(
            hit_test_fullscreen_reminder(dx, dy, FullscreenMode::Reminder, true),
            Some(FullscreenHit::TapKegelDots)
        );
        assert_eq!(
            hit_test_fullscreen_reminder(dx, dy, FullscreenMode::Reminder, false),
            None
        );
        let (nx, ny) = center(fs_next_btn_rect());
        assert_eq!(
            hit_test_fullscreen_reminder(nx, ny, FullscreenMode::Reminder, true),
            Some(FullscreenHit::NextReminder)
        );
        let (sx, sy) = center(fs_stealth_btn_rect());
        assert_eq!(
            hit_test_fullscreen_reminder(sx, sy, FullscreenMode::Reminder, true),
            Some(FullscreenHit::ToggleStealth)
        );
        let (ocx, ocy) = center(fs_cta_rect(true));
        assert_eq!(
            hit_test_fullscreen_reminder(ocx, ocy, FullscreenMode::OffWork, false),
            Some(FullscreenHit::DoneOrBack)
        );
    }

    #[test]
    fn test_work_settings_interactions() {
        let mut st = WorkSettingsState::from_config(&WorkModeConfig::default());
        assert_eq!(st.cfg.start_minutes, 8 * 60 + 30);

        let (ax, ay) = center(time_step_rect(0, 2));
        let hit = hit_test_work_settings(ax, ay, &st).unwrap();
        assert_eq!(hit, WorkSettingsHit::AdjustStart(5));
        apply_work_settings_hit(&mut st, hit);
        assert_eq!(st.cfg.start_minutes, 8 * 60 + 35);

        let (px, py) = center(salary_preset_rect(2));
        let h2 = hit_test_work_settings(px, py, &st).unwrap();
        apply_work_settings_hit(&mut st, h2);
        assert_eq!(st.cfg.monthly_salary, 10000.0);

        let (t2x, t2y) = center(seg_tab_rect(2));
        let h_tab2 = hit_test_work_settings(t2x, t2y, &st).unwrap();
        apply_work_settings_hit(&mut st, h_tab2);
        assert_eq!(st.tab, SettingsTab::Reminders);

        let (stx, sty) = center(rem_opt_rect(1));
        let h_st = hit_test_work_settings(stx, sty, &st).unwrap();
        assert_eq!(h_st, WorkSettingsHit::ToggleStealthMode);
        apply_work_settings_hit(&mut st, h_st);
        assert!(st.cfg.stealth_mode);

        let (gt_x, gt_y) = center(seg_tab_rect(1));
        let h_gt = hit_test_work_settings(gt_x, gt_y, &st).unwrap();
        apply_work_settings_hit(&mut st, h_gt);
        assert_eq!(st.tab, SettingsTab::Gif);
        let (mx, my) = center(gif_mode_chip_rect(1));
        let h_mode = hit_test_work_settings(mx, my, &st).unwrap();
        assert_eq!(h_mode, WorkSettingsHit::SetGifMode(GifDisplayMode::Quality));
        apply_work_settings_hit(&mut st, h_mode);
        assert_eq!(st.cfg.gif_mode, GifDisplayMode::Quality);
    }
}
