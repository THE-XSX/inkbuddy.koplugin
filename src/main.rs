mod device;
mod gif_stage;
mod input;
mod pets;
mod phone_server;
mod render;
mod weather;
mod work_mode;
mod work_ui;

use chrono::{Datelike, Timelike};
use input::{run_event_loop, InputMsg};
use render::{
    flash_button_feedback, hit_test_edit, render_city_edit, render_clock_dashboard_with_work,
    render_dashboard, write_framebuffer, write_framebuffer_rect_wave, EditHit, EditState, Fonts,
    FooterBtn, PartialWave, RefreshMode, DASH_FOOTER_MIN_Y, DASH_HEADER_MAX_X, DASH_HEADER_MAX_Y,
    RECT_CLOCK_GIF, RECT_CLOCK_TOAST, RECT_FS_TIMER, RECT_HERO_FULL, RECT_IP_STATUS,
    RECT_MANUAL_HEADER_AND_BODY, RECT_MANUAL_MIDDLE, RECT_RESULTS_ONLY, RECT_SEARCH_BAR,
};
use work_mode::{
    compute_work_progress, get_reminder_display_copy, FullscreenMode, HeroMode, ReminderItem,
    ReminderKind, ReminderStyle, WorkPhase, WorkRuntime,
};
use work_ui::{
    apply_work_settings_hit, hit_test_clock, hit_test_fullscreen_reminder, hit_test_work_settings,
    render_fullscreen_reminder, render_work_settings, ClockHit, ClockWorkView, FullscreenHit,
    SettingsAction, SettingsTab, WorkSettingsHit, WorkSettingsState,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};
use weather::{
    build_agent, clear_loc_cache, fetch_ip_location, fetch_weather, load_cached_weather, now_cn,
    read_config, resolve_location, save_config, search_cities, write_loc_cache, LocMode,
    WeatherData, PRESET_CITIES,
};

struct SharedLocation {
    city: String,
    lat: f64,
    lon: f64,
    mode: LocMode,
}

fn mode_label(mode: LocMode) -> &'static str {
    match mode {
        LocMode::Auto => "IP 自动",
        LocMode::City => "手动指定",
    }
}

fn write_fb_rect_tuple_wave(pm: &tiny_skia::Pixmap, r: (u32, u32, u32, u32), wave: PartialWave) {
    write_framebuffer_rect_wave(pm, r.0, r.1, r.2, r.3, wave);
}

fn render_once(
    agent: &ureq::Agent,
    fonts: &Fonts,
    in_edit: &AtomicBool,
    in_clock: &AtomicBool,
    shared_loc: &Mutex<SharedLocation>,
    cached_weather: &Mutex<Option<WeatherData>>,
    flash: bool,
    use_cache_first: bool,
) -> u64 {
    let cfg = read_config();
    let refresh_min = cfg.refresh_minutes;
    let eff_mode = cfg.effective_mode();

    let (city, lat, lon) = resolve_location(agent, &cfg);
    {
        let mut sl = shared_loc.lock().unwrap();
        sl.city = city.clone();
        sl.lat = lat;
        sl.lon = lon;
        sl.mode = eff_mode;
    }

    if use_cache_first {
        let cached_opt = cached_weather.lock().unwrap().clone();
        if let Some(ref cached) = cached_opt {
            if !in_edit.load(Ordering::Relaxed) && !in_clock.load(Ordering::Relaxed) {
                let pm = render_dashboard(
                    fonts,
                    &city,
                    Some(cached),
                    refresh_min,
                    None,
                    Some("更新中..."),
                    mode_label(eff_mode),
                );
                write_framebuffer(&pm, if flash { RefreshMode::Flash } else { RefreshMode::Gc16 });
            }
        }
    }

    let mut err: Option<String> = None;
    let data = match fetch_weather(agent, lat, lon) {
        Ok(d) => {
            *cached_weather.lock().unwrap() = Some(d.clone());
            Some(d)
        }
        Err(e) => {
            err = Some(e);
            cached_weather.lock().unwrap().clone()
        }
    };
    if !in_edit.load(Ordering::Relaxed) && !in_clock.load(Ordering::Relaxed) {
        let err_ref = if data.is_some() { None } else { err.as_deref() };
        let pm = render_dashboard(
            fonts,
            &city,
            data.as_ref(),
            refresh_min,
            err_ref,
            None,
            mode_label(eff_mode),
        );
        let mode = if flash && !use_cache_first {
            RefreshMode::Flash
        } else {
            RefreshMode::Gc16
        };
        write_framebuffer(&pm, mode);
    }
    refresh_min
}

fn run_bench() {
    let t0 = Instant::now();
    let fonts = Fonts::load().expect("load fonts");
    let t1 = Instant::now();
    let agent = build_agent();
    let cfg = read_config();
    let t2 = Instant::now();
    let (city, lat, lon) = resolve_location(&agent, &cfg);
    let t3 = Instant::now();
    let data = fetch_weather(&agent, lat, lon).ok().or_else(load_cached_weather);
    let t4 = Instant::now();
    let pm = render_dashboard(
        &fonts,
        &city,
        data.as_ref(),
        cfg.refresh_minutes,
        None,
        None,
        mode_label(cfg.effective_mode()),
    );
    let t5 = Instant::now();
    println!(
        "font={:.3}s tls_init={:.3}s loc={:.3}s api={:.3}s render={:.3}s size={}x{}",
        (t1 - t0).as_secs_f64(),
        (t2 - t1).as_secs_f64(),
        (t3 - t2).as_secs_f64(),
        (t4 - t3).as_secs_f64(),
        (t5 - t4).as_secs_f64(),
        pm.width(),
        pm.height()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--bench") {
        run_bench();
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--dump-ui") {
        let out_dir = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("/tmp/ui_shots");
        let _ = std::fs::create_dir_all(out_dir);
        let fonts = Fonts::load().expect("load fonts");
        let agent = build_agent();
        let cfg = read_config();
        let (city, lat, lon) = resolve_location(&agent, &cfg);
        let data = load_cached_weather().or_else(|| fetch_weather(&agent, lat, lon).ok());
        let pm1 = render_dashboard(&fonts, &city, data.as_ref(), cfg.refresh_minutes, None, None, mode_label(cfg.effective_mode()));
        let _ = pm1.save_png(format!("{}/weather_1_dashboard.png", out_dir));

        let st_auto = EditState {
            tab: LocMode::Auto,
            cur_mode: cfg.effective_mode(),
            cur_city: city.clone(),
            cur_lat: lat,
            cur_lon: lon,
            city_input: String::new(),
            searched: false,
            candidates: Vec::new(),
            cand_page: 0,
            status_msg: String::new(),
        };
        let _ = render_city_edit(&fonts, &st_auto).save_png(format!("{}/weather_2_edit_auto.png", out_dir));

        let st_presets = EditState {
            tab: LocMode::City,
            ..st_auto.clone()
        };
        let _ = render_city_edit(&fonts, &st_presets).save_png(format!("{}/weather_3_edit_city_presets.png", out_dir));

        let cands = vec![
            weather::CityCandidate { name: "成都".into(), region: "四川, 中国".into(), lat: 30.67, lon: 104.07 },
            weather::CityCandidate { name: "成华区".into(), region: "四川, 中国".into(), lat: 30.66, lon: 104.10 },
            weather::CityCandidate { name: "承德".into(), region: "河北, 中国".into(), lat: 40.97, lon: 117.94 },
            weather::CityCandidate { name: "城固".into(), region: "陕西, 中国".into(), lat: 33.16, lon: 107.33 },
            weather::CityCandidate { name: "澄迈".into(), region: "海南, 中国".into(), lat: 19.74, lon: 110.01 },
            weather::CityCandidate { name: "城口".into(), region: "重庆, 中国".into(), lat: 31.95, lon: 108.66 },
            weather::CityCandidate { name: "澄江".into(), region: "云南, 中国".into(), lat: 24.67, lon: 102.91 },
        ];
        let st_search = EditState {
            tab: LocMode::City,
            city_input: "Cheng".into(),
            searched: true,
            candidates: cands,
            cand_page: 0,
            ..st_auto
        };
        let _ = render_city_edit(&fonts, &st_search).save_png(format!("{}/weather_4_edit_city_search.png", out_dir));

        let now = now_cn();
        let today = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
        let mut wcfg = cfg.work_mode.clone();
        wcfg.monthly_salary = 15000.0;
        if wcfg.gif_path.trim().is_empty()
            && std::path::Path::new("/mnt/onboard/.adds/alpine/gifs/demo.gif").is_file()
        {
            wcfg.gif_path = "demo.gif".to_string();
        }
        let mut wrt = WorkRuntime::new(&wcfg, &today);
        wrt.trigger_next_reminder(&wcfg);
        let pm_clk1 = render_clock_dashboard_with_work(
            &fonts,
            &city,
            data.as_ref(),
            true,
            Some(&ClockWorkView { cfg: &wcfg, runtime: &wrt, now }),
        );
        let _ = pm_clk1.save_png(format!("{}/weather_5_clock_toast.png", out_dir));

        let pm_fs = render_fullscreen_reminder(&fonts, &wcfg, &wrt, now);
        let _ = pm_fs.save_png(format!("{}/weather_5b_fullscreen_rem.png", out_dir));

        wcfg.enabled = false;
        let pm_clk2 = render_clock_dashboard_with_work(
            &fonts,
            &city,
            data.as_ref(),
            false,
            Some(&ClockWorkView { cfg: &wcfg, runtime: &wrt, now }),
        );
        let _ = pm_clk2.save_png(format!("{}/weather_6_clock_clean.png", out_dir));

        println!("Dumped weather UI PNGs to {}", out_dir);
        return;
    }

    gif_stage::ensure_gif_dir();
    phone_server::start();

    let fonts = match Fonts::load() {
        Ok(f) => Arc::new(f),
        Err(e) => {
            eprintln!("Font error: {}", e);
            return;
        }
    };
    let agent = build_agent();
    let shared_loc = Arc::new(Mutex::new(SharedLocation {
        city: "广州".to_string(),
        lat: 23.1317,
        lon: 113.266,
        mode: LocMode::Auto,
    }));
    let cached_weather = Arc::new(Mutex::new(load_cached_weather()));
    let in_edit = Arc::new(AtomicBool::new(false));
    let in_clock = Arc::new(AtomicBool::new(false));

    if args.iter().any(|a| a == "--once") {
        render_once(
            &agent,
            &fonts,
            &in_edit,
            &in_clock,
            &shared_loc,
            &cached_weather,
            true,
            false,
        );
        return;
    }

    struct DashSignal {
        pending: bool,
        flash: bool,
    }

    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::new((Mutex::new(DashSignal { pending: false, flash: false }), Condvar::new()));

    let stop_w = stop.clone();
    let signal_w = signal.clone();
    let fonts_w = fonts.clone();
    let in_edit_w = in_edit.clone();
    let in_clock_w = in_clock.clone();
    let loc_w = shared_loc.clone();
    let cw_w = cached_weather.clone();
    let agent_w = agent.clone();

    std::thread::spawn(move || {
        let mut interval_min = render_once(
            &agent_w,
            &fonts_w,
            &in_edit_w,
            &in_clock_w,
            &loc_w,
            &cw_w,
            true,
            true,
        );
        while !stop_w.load(Ordering::Relaxed) {
            let (lock, cv) = &*signal_w;
            let mut guard = lock.lock().unwrap();
            let timeout = Duration::from_secs((interval_min.max(1)) * 60);
            let res = cv.wait_timeout_while(guard, timeout, |sig| {
                !sig.pending && !stop_w.load(Ordering::Relaxed)
            });
            guard = res.unwrap().0;
            let do_flash = guard.flash;
            guard.pending = false;
            guard.flash = false;
            drop(guard);

            if stop_w.load(Ordering::Relaxed) {
                break;
            }
            if !in_edit_w.load(Ordering::Relaxed) && !in_clock_w.load(Ordering::Relaxed) {
                interval_min = render_once(
                    &agent_w,
                    &fonts_w,
                    &in_edit_w,
                    &in_clock_w,
                    &loc_w,
                    &cw_w,
                    do_flash,
                    false,
                );
            }
        }
    });

    enum ScreenState {
        Dashboard,
        Clock {
            toast_deadline: Option<Instant>,
            last_minute: u32,
            work_cfg: work_mode::WorkModeConfig,
            runtime: WorkRuntime,
            canvas: tiny_skia::Pixmap,
        },
        FullscreenReminder {
            last_minute: u32,
            work_cfg: work_mode::WorkModeConfig,
            runtime: WorkRuntime,
            canvas: tiny_skia::Pixmap,
        },
        WorkSettings {
            state: WorkSettingsState,
            runtime: WorkRuntime,
        },
        CityEdit(EditState),
    }

    fn ms_until_next_minute() -> i32 {
        let now = now_cn();
        let rem_secs = (60u32).saturating_sub(now.second()).max(1);
        let ms = rem_secs as i32 * 1000 - (now.timestamp_subsec_millis() as i32).min(950);
        ms.clamp(50, 60_500)
    }

    fn next_poll_timeout_ms(screen: &ScreenState) -> i32 {
        let now = Instant::now();
        let min_deadline = |acc: i32, target: Instant| -> i32 {
            let d = target.saturating_duration_since(now).as_millis().min(i32::MAX as u128) as i32;
            acc.min(d.max(20))
        };

        match screen {
            ScreenState::Dashboard | ScreenState::CityEdit(_) => -1,
            ScreenState::WorkSettings { state, .. } => {
                if state.tab == SettingsTab::Phone {
                    400
                } else {
                    -1
                }
            }
            ScreenState::Clock {
                toast_deadline,
                work_cfg,
                runtime,
                ..
            } => {
                let mut ms = ms_until_next_minute();
                if let Some(td) = toast_deadline {
                    ms = min_deadline(ms, *td);
                }
                if work_cfg.enabled {
                    if toast_deadline.is_none() {
                        if let Some(ref gif) = runtime.gif {
                            if let Some(d) = gif.next_deadline() {
                                ms = min_deadline(ms, d);
                            }
                        }
                    }
                    if let Some(bu) = runtime.banner_until {
                        ms = min_deadline(ms, bu);
                    }
                    ms = min_deadline(ms, runtime.next_reminder_at);
                    if phone_server::is_running() {
                        ms = ms.min(600);
                    }
                }
                ms
            }
            ScreenState::FullscreenReminder {
                work_cfg, runtime, ..
            } => {
                let mut ms = ms_until_next_minute();
                if runtime.fullscreen_mode == FullscreenMode::Reminder && !work_cfg.must_confirm_reminder {
                    ms = ms.min(1000);
                }
                ms
            }
        }
    }

    let mut screen = Some(ScreenState::Dashboard);

    let trigger_dash_refresh = |signal: &Arc<(Mutex<DashSignal>, Condvar)>, flash: bool| {
        let (lock, cv) = &**signal;
        let mut g = lock.lock().unwrap();
        g.pending = true;
        g.flash |= flash;
        cv.notify_one();
    };

    run_event_loop(|msg| match msg {
        InputMsg::PowerKey => {
            stop.store(true, Ordering::Relaxed);
            trigger_dash_refresh(&signal, false);
            match screen.as_mut().unwrap() {
                ScreenState::Dashboard => {
                    flash_button_feedback(&fonts, "退出中...", FooterBtn::Exit);
                }
                ScreenState::Clock { runtime, .. }
                | ScreenState::FullscreenReminder { runtime, .. }
                | ScreenState::WorkSettings { runtime, .. } => {
                    runtime.flush_stats();
                }
                _ => {}
            }
            None
        }
        InputMsg::Tap(sx, sy) => {
            let cur = screen.take().unwrap();
            let mut keep_running = true;
            let next_screen = match cur {
                ScreenState::Dashboard => {
                    if sy <= DASH_HEADER_MAX_Y && sx <= DASH_HEADER_MAX_X {
                        let cfg = read_config();
                        let sl = shared_loc.lock().unwrap();
                        let st = EditState {
                            tab: cfg.effective_mode(),
                            cur_mode: sl.mode,
                            cur_city: sl.city.clone(),
                            cur_lat: sl.lat,
                            cur_lon: sl.lon,
                            city_input: String::new(),
                            searched: false,
                            candidates: Vec::new(),
                            cand_page: 0,
                            status_msg: String::new(),
                        };
                        drop(sl);
                        in_edit.store(true, Ordering::Relaxed);
                        let pm = render_city_edit(&fonts, &st);
                        write_framebuffer(&pm, RefreshMode::Flash);
                        ScreenState::CityEdit(st)
                    } else if sy >= DASH_FOOTER_MIN_Y {
                        if sx < 265 {
                            flash_button_feedback(&fonts, "刷新中...", FooterBtn::Refresh);
                            trigger_dash_refresh(&signal, true);
                            ScreenState::Dashboard
                        } else if sx < 495 {
                            in_clock.store(true, Ordering::Relaxed);
                            let sl = shared_loc.lock().unwrap();
                            let city = sl.city.clone();
                            drop(sl);
                            let cached = cached_weather.lock().unwrap().clone();
                            let cfg = read_config();
                            let now = now_cn();
                            let today = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
                            let mut runtime = WorkRuntime::new(&cfg.work_mode, &today);
                            let init_prog = compute_work_progress(
                                &cfg.work_mode,
                                now,
                                runtime.stats.extra_salary_earned,
                            );
                            runtime.last_phase = Some(init_prog.phase);
                            let canvas = render_clock_dashboard_with_work(
                                &fonts,
                                &city,
                                cached.as_ref(),
                                true,
                                Some(&ClockWorkView {
                                    cfg: &cfg.work_mode,
                                    runtime: &runtime,
                                    now,
                                }),
                            );
                            write_framebuffer(&canvas, RefreshMode::Flash);
                            ScreenState::Clock {
                                toast_deadline: Some(Instant::now() + Duration::from_secs(3)),
                                last_minute: now.minute(),
                                work_cfg: cfg.work_mode,
                                runtime,
                                canvas,
                            }
                        } else {
                            stop.store(true, Ordering::Relaxed);
                            trigger_dash_refresh(&signal, false);
                            flash_button_feedback(&fonts, "退出中...", FooterBtn::Exit);
                            keep_running = false;
                            ScreenState::Dashboard
                        }
                    } else {
                        ScreenState::Dashboard
                    }
                }
                ScreenState::Clock {
                    mut toast_deadline,
                    mut last_minute,
                    mut work_cfg,
                    mut runtime,
                    mut canvas,
                } => {
                    let hit = hit_test_clock(sx, sy, work_cfg.enabled);
                    let now = now_cn();

                    match hit {
                        ClockHit::BackWeather => {
                            runtime.flush_stats();
                            in_clock.store(false, Ordering::Relaxed);
                            let sl = shared_loc.lock().unwrap();
                            let city = sl.city.clone();
                            let mode = sl.mode;
                            drop(sl);
                            let cached = cached_weather.lock().unwrap().clone();
                            let cfg = read_config();
                            let pm = render_dashboard(
                                &fonts,
                                &city,
                                cached.as_ref(),
                                cfg.refresh_minutes,
                                None,
                                None,
                                mode_label(mode),
                            );
                            write_framebuffer(&pm, RefreshMode::Flash);
                            ScreenState::Dashboard
                        }
                        ClockHit::ToggleHeroMode => {
                            work_cfg.hero_mode = if work_cfg.hero_mode == HeroMode::Countdown {
                                HeroMode::Salary
                            } else {
                                HeroMode::Countdown
                            };
                            let mut cfg = read_config();
                            cfg.work_mode.hero_mode = work_cfg.hero_mode;
                            save_config(&cfg);
                            work_ui::redraw_hero_inplace(&mut canvas, &fonts, &work_cfg, &runtime, now);
                            write_fb_rect_tuple_wave(&canvas, RECT_HERO_FULL, PartialWave::Gl16);
                            ScreenState::Clock {
                                toast_deadline,
                                last_minute,
                                work_cfg,
                                runtime,
                                canvas,
                            }
                        }
                        ClockHit::ToggleWorkMode => {
                            work_cfg.enabled = !work_cfg.enabled;
                            let mut cfg = read_config();
                            cfg.work_mode.enabled = work_cfg.enabled;
                            save_config(&cfg);
                            if work_cfg.enabled {
                                runtime.reset_schedules(&work_cfg);
                            }
                            last_minute = now.minute();
                            let sl = shared_loc.lock().unwrap();
                            let city = sl.city.clone();
                            drop(sl);
                            let cached = cached_weather.lock().unwrap().clone();
                            canvas = render_clock_dashboard_with_work(
                                &fonts,
                                &city,
                                cached.as_ref(),
                                toast_deadline.is_some(),
                                Some(&ClockWorkView {
                                    cfg: &work_cfg,
                                    runtime: &runtime,
                                    now,
                                }),
                            );
                            write_framebuffer(&canvas, RefreshMode::Flash);
                            ScreenState::Clock {
                                toast_deadline,
                                last_minute,
                                work_cfg,
                                runtime,
                                canvas,
                            }
                        }
                        ClockHit::OpenSettings => {
                            let st = WorkSettingsState::from_config(&work_cfg);
                            let pm = render_work_settings(&fonts, &st);
                            write_framebuffer(&pm, RefreshMode::Flash);
                            ScreenState::WorkSettings { state: st, runtime }
                        }
                        ClockHit::GifTap => {
                            if let Some(ref mut gif) = runtime.gif {
                                gif.toggle_pause(Instant::now());
                                toast_deadline = None;
                                work_ui::redraw_gif_stage_inplace(&mut canvas, &fonts, &work_cfg, &runtime);
                                write_fb_rect_tuple_wave(&canvas, RECT_CLOCK_GIF, PartialWave::Gl16);
                                ScreenState::Clock {
                                    toast_deadline,
                                    last_minute,
                                    work_cfg,
                                    runtime,
                                    canvas,
                                }
                            } else {
                                let st = WorkSettingsState::from_config_tab(&work_cfg, SettingsTab::Gif);
                                let pm = render_work_settings(&fonts, &st);
                                write_framebuffer(&pm, RefreshMode::Flash);
                                screen = Some(ScreenState::WorkSettings { state: st, runtime });
                                return Some(-1);
                            }
                        }
                    }
                }
                ScreenState::FullscreenReminder {
                    mut last_minute,
                    mut work_cfg,
                    mut runtime,
                    mut canvas,
                } => {
                    let now = now_cn();
                    let prog = compute_work_progress(
                        &work_cfg,
                        now,
                        runtime.stats.extra_salary_earned,
                    );
                    let fallback = ReminderItem {
                        kind: ReminderKind::Kegel,
                        label: "提肛".to_string(),
                        text: String::new(),
                        enabled: true,
                    };
                    let item = runtime
                        .active_reminder
                        .as_ref()
                        .or_else(|| work_cfg.reminders.first())
                        .unwrap_or(&fallback);
                    let has_dots = get_reminder_display_copy(item, &prog, work_cfg.stealth_mode).has_dots;

                    match hit_test_fullscreen_reminder(sx, sy, runtime.fullscreen_mode, has_dots) {
                        None => ScreenState::FullscreenReminder {
                            last_minute,
                            work_cfg,
                            runtime,
                            canvas,
                        },
                        Some(FullscreenHit::DoneOrBack) => {
                            if runtime.fullscreen_mode == FullscreenMode::Reminder {
                                runtime.complete_health_checkin();
                            } else {
                                runtime.flush_stats();
                            }
                            let sl = shared_loc.lock().unwrap();
                            let city = sl.city.clone();
                            drop(sl);
                            let cached = cached_weather.lock().unwrap().clone();
                            let clk_canvas = render_clock_dashboard_with_work(
                                &fonts,
                                &city,
                                cached.as_ref(),
                                false,
                                Some(&ClockWorkView {
                                    cfg: &work_cfg,
                                    runtime: &runtime,
                                    now,
                                }),
                            );
                            write_framebuffer(&clk_canvas, RefreshMode::Flash);
                            ScreenState::Clock {
                                toast_deadline: None,
                                last_minute: now.minute(),
                                work_cfg,
                                runtime,
                                canvas: clk_canvas,
                            }
                        }
                        Some(FullscreenHit::NextReminder) => {
                            runtime.advance_reminder_item(&work_cfg);
                            runtime.kegel_reps = 0;
                            runtime.rem_countdown_sec = 45;
                            runtime.last_sec_tick = Instant::now();
                            last_minute = now.minute();
                            canvas = render_fullscreen_reminder(&fonts, &work_cfg, &runtime, now);
                            write_framebuffer(&canvas, RefreshMode::Flash);
                            ScreenState::FullscreenReminder {
                                last_minute,
                                work_cfg,
                                runtime,
                                canvas,
                            }
                        }
                        Some(FullscreenHit::ToggleStealth) => {
                            work_cfg.stealth_mode = !work_cfg.stealth_mode;
                            let mut cfg = read_config();
                            cfg.work_mode.stealth_mode = work_cfg.stealth_mode;
                            save_config(&cfg);
                            canvas = render_fullscreen_reminder(&fonts, &work_cfg, &runtime, now);
                            write_framebuffer(&canvas, RefreshMode::Flash);
                            ScreenState::FullscreenReminder {
                                last_minute,
                                work_cfg,
                                runtime,
                                canvas,
                            }
                        }
                        Some(FullscreenHit::TapKegelDots) => {
                            runtime.kegel_reps = if runtime.kegel_reps >= 10 {
                                1
                            } else {
                                runtime.kegel_reps + 1
                            };
                            work_ui::redraw_kegel_dots_inplace(&mut canvas, &fonts, &runtime);
                            write_fb_rect_tuple_wave(
                                &canvas,
                                work_ui::RECT_FS_KEGEL_DOTS,
                                PartialWave::Du,
                            );
                            ScreenState::FullscreenReminder {
                                last_minute,
                                work_cfg,
                                runtime,
                                canvas,
                            }
                        }
                    }
                }
                ScreenState::WorkSettings {
                    mut state,
                    mut runtime,
                } => {
                    if let Some(hit) = hit_test_work_settings(sx, sy, &state) {
                        let is_tab_switch = matches!(hit, WorkSettingsHit::SwitchTab(_));
                        match apply_work_settings_hit(&mut state, hit) {
                            SettingsAction::Stay => {
                                let pm = render_work_settings(&fonts, &state);
                                write_framebuffer(
                                    &pm,
                                    if is_tab_switch {
                                        RefreshMode::Flash
                                    } else {
                                        RefreshMode::Gc16
                                    },
                                );
                                ScreenState::WorkSettings { state, runtime }
                            }
                            SettingsAction::SaveAndReturnToClock { preview_reminder } => {
                                let mut cfg = read_config();
                                if preview_reminder {
                                    state.cfg.enabled = true;
                                }
                                cfg.work_mode = state.cfg.clone();
                                save_config(&cfg);

                                let now = now_cn();
                                let today = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
                                runtime.stats.ensure_date(&today);
                                runtime.reset_schedules(&cfg.work_mode);
                                runtime.reload_gif(&cfg.work_mode);

                                if preview_reminder {
                                    runtime.trigger_next_reminder(&cfg.work_mode);
                                    if cfg.work_mode.reminder_style == ReminderStyle::Fullscreen {
                                        let fs_canvas = render_fullscreen_reminder(
                                            &fonts,
                                            &cfg.work_mode,
                                            &runtime,
                                            now,
                                        );
                                        write_framebuffer(&fs_canvas, RefreshMode::Flash);
                                        let next = ScreenState::FullscreenReminder {
                                            last_minute: now.minute(),
                                            work_cfg: cfg.work_mode,
                                            runtime,
                                            canvas: fs_canvas,
                                        };
                                        let ms = next_poll_timeout_ms(&next);
                                        screen = Some(next);
                                        return Some(ms);
                                    }
                                }

                                let sl = shared_loc.lock().unwrap();
                                let city = sl.city.clone();
                                drop(sl);
                                let cached = cached_weather.lock().unwrap().clone();
                                let clk_canvas = render_clock_dashboard_with_work(
                                    &fonts,
                                    &city,
                                    cached.as_ref(),
                                    false,
                                    Some(&ClockWorkView {
                                        cfg: &cfg.work_mode,
                                        runtime: &runtime,
                                        now,
                                    }),
                                );
                                write_framebuffer(&clk_canvas, RefreshMode::Flash);
                                ScreenState::Clock {
                                    toast_deadline: None,
                                    last_minute: now.minute(),
                                    work_cfg: cfg.work_mode,
                                    runtime,
                                    canvas: clk_canvas,
                                }
                            }
                        }
                    } else {
                        ScreenState::WorkSettings { state, runtime }
                    }
                }
                ScreenState::CityEdit(mut st) => {
                    let Some(hit) = hit_test_edit(sx, sy, &st) else {
                        screen = Some(ScreenState::CityEdit(st));
                        return Some(-1);
                    };

                    match hit {
                        EditHit::Cancel => {
                            in_edit.store(false, Ordering::Relaxed);
                            let sl = shared_loc.lock().unwrap();
                            let cached = cached_weather.lock().unwrap().clone();
                            let cfg = read_config();
                            let pm = render_dashboard(
                                &fonts,
                                &sl.city,
                                cached.as_ref(),
                                cfg.refresh_minutes,
                                None,
                                None,
                                mode_label(sl.mode),
                            );
                            drop(sl);
                            write_framebuffer(&pm, RefreshMode::Flash);
                            ScreenState::Dashboard
                        }
                        EditHit::SwitchTab(mode) => {
                            if st.tab != mode {
                                st.tab = mode;
                                st.status_msg.clear();
                                let pm = render_city_edit(&fonts, &st);
                                write_framebuffer(&pm, RefreshMode::Flash);
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::ApplyAutoIp => {
                            st.status_msg = "正在通过 Wi-Fi IP 定位...".to_string();
                            let pm = render_city_edit(&fonts, &st);
                            write_fb_rect_tuple_wave(&pm, RECT_IP_STATUS, PartialWave::Gl16);

                            clear_loc_cache();
                            let mut cfg = read_config();
                            cfg.mode = Some(LocMode::Auto);
                            cfg.city.clear();
                            cfg.lat = None;
                            cfg.lon = None;
                            save_config(&cfg);

                            match fetch_ip_location(&agent) {
                                Ok((city, lat, lon)) => {
                                    write_loc_cache(&cfg, &city, lat, lon);
                                    {
                                        let mut sl = shared_loc.lock().unwrap();
                                        sl.city = city.clone();
                                        sl.lat = lat;
                                        sl.lon = lon;
                                        sl.mode = LocMode::Auto;
                                    }
                                    in_edit.store(false, Ordering::Relaxed);
                                    let cached = cached_weather.lock().unwrap().clone();
                                    let pm2 = render_dashboard(
                                        &fonts,
                                        &city,
                                        cached.as_ref(),
                                        cfg.refresh_minutes,
                                        None,
                                        Some("更新中..."),
                                        mode_label(LocMode::Auto),
                                    );
                                    write_framebuffer(&pm2, RefreshMode::Flash);
                                    trigger_dash_refresh(&signal, false);
                                    ScreenState::Dashboard
                                }
                                Err(e) => {
                                    st.status_msg = e;
                                    let pm2 = render_city_edit(&fonts, &st);
                                    write_fb_rect_tuple_wave(&pm2, RECT_IP_STATUS, PartialWave::Gl16);
                                    ScreenState::CityEdit(st)
                                }
                            }
                        }
                        EditHit::PresetCity(idx) => {
                            if let Some(&(cname, clat, clon)) = PRESET_CITIES.get(idx) {
                                let mut cfg = read_config();
                                cfg.mode = Some(LocMode::City);
                                cfg.city = cname.to_string();
                                cfg.lat = None;
                                cfg.lon = None;
                                save_config(&cfg);
                                write_loc_cache(&cfg, cname, clat, clon);
                                {
                                    let mut sl = shared_loc.lock().unwrap();
                                    sl.city = cname.to_string();
                                    sl.lat = clat;
                                    sl.lon = clon;
                                    sl.mode = LocMode::City;
                                }

                                in_edit.store(false, Ordering::Relaxed);
                                let cached = cached_weather.lock().unwrap().clone();
                                let pm2 = render_dashboard(
                                    &fonts,
                                    cname,
                                    cached.as_ref(),
                                    cfg.refresh_minutes,
                                    None,
                                    Some("更新中..."),
                                    mode_label(LocMode::City),
                                );
                                write_framebuffer(&pm2, RefreshMode::Flash);
                                trigger_dash_refresh(&signal, false);
                                ScreenState::Dashboard
                            } else {
                                ScreenState::CityEdit(st)
                            }
                        }
                        EditHit::SearchCity => {
                            if st.city_input.trim().is_empty() {
                                st.searched = false;
                                st.status_msg = "请先输入城市拼音或英文".to_string();
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_MANUAL_MIDDLE, PartialWave::Gl16);
                                screen = Some(ScreenState::CityEdit(st));
                                return Some(-1);
                            }
                            st.status_msg = "正在搜索城市...".to_string();
                            let pm = render_city_edit(&fonts, &st);
                            write_fb_rect_tuple_wave(&pm, RECT_MANUAL_MIDDLE, PartialWave::Gl16);

                            match search_cities(&agent, &st.city_input) {
                                Ok(list) => {
                                    st.searched = true;
                                    st.candidates = list;
                                    st.cand_page = 0;
                                    st.status_msg.clear();
                                    let pm2 = render_city_edit(&fonts, &st);
                                    write_fb_rect_tuple_wave(&pm2, RECT_MANUAL_MIDDLE, PartialWave::Gl16);
                                }
                                Err(e) => {
                                    st.searched = true;
                                    st.candidates.clear();
                                    st.cand_page = 0;
                                    st.status_msg = e;
                                    let pm2 = render_city_edit(&fonts, &st);
                                    write_fb_rect_tuple_wave(&pm2, RECT_MANUAL_MIDDLE, PartialWave::Gl16);
                                }
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::PrevPage => {
                            if st.cand_page > 0 {
                                st.cand_page -= 1;
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_RESULTS_ONLY, PartialWave::Gl16);
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::NextPage => {
                            let total_pages = (st.candidates.len() + 4) / 5;
                            if st.cand_page + 1 < total_pages {
                                st.cand_page += 1;
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_RESULTS_ONLY, PartialWave::Gl16);
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::SelectCandidate(idx) => {
                            if let Some(cand) = st.candidates.get(idx).cloned() {
                                let mut cfg = read_config();
                                cfg.mode = Some(LocMode::City);
                                cfg.city = cand.name.clone();
                                cfg.lat = None;
                                cfg.lon = None;
                                save_config(&cfg);
                                write_loc_cache(&cfg, &cand.name, cand.lat, cand.lon);
                                {
                                    let mut sl = shared_loc.lock().unwrap();
                                    sl.city = cand.name.clone();
                                    sl.lat = cand.lat;
                                    sl.lon = cand.lon;
                                    sl.mode = LocMode::City;
                                }

                                in_edit.store(false, Ordering::Relaxed);
                                let cached = cached_weather.lock().unwrap().clone();
                                let pm2 = render_dashboard(
                                    &fonts,
                                    &cand.name,
                                    cached.as_ref(),
                                    cfg.refresh_minutes,
                                    None,
                                    Some("更新中..."),
                                    mode_label(LocMode::City),
                                );
                                write_framebuffer(&pm2, RefreshMode::Flash);
                                trigger_dash_refresh(&signal, false);
                                ScreenState::Dashboard
                            } else {
                                ScreenState::CityEdit(st)
                            }
                        }
                        EditHit::KeyChar(ch) => {
                            if st.city_input.len() < 24 {
                                let next_ch = if st.city_input.is_empty() || st.city_input.ends_with(' ') {
                                    ch.to_ascii_uppercase()
                                } else {
                                    ch.to_ascii_lowercase()
                                };
                                st.city_input.push(next_ch);
                            }
                            if st.searched || !st.candidates.is_empty() || !st.status_msg.is_empty() {
                                st.searched = false;
                                st.candidates.clear();
                                st.cand_page = 0;
                                st.status_msg.clear();
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_MANUAL_HEADER_AND_BODY, PartialWave::Gl16);
                            } else {
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_SEARCH_BAR, PartialWave::Du);
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::KeyBackspace => {
                            st.city_input.pop();
                            if st.searched || !st.candidates.is_empty() || !st.status_msg.is_empty() {
                                st.searched = false;
                                st.candidates.clear();
                                st.cand_page = 0;
                                st.status_msg.clear();
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_MANUAL_HEADER_AND_BODY, PartialWave::Gl16);
                            } else {
                                let pm = render_city_edit(&fonts, &st);
                                write_fb_rect_tuple_wave(&pm, RECT_SEARCH_BAR, PartialWave::Du);
                            }
                            ScreenState::CityEdit(st)
                        }
                        EditHit::KeyClear | EditHit::InlineClear | EditHit::BackToHot => {
                            st.city_input.clear();
                            st.searched = false;
                            st.candidates.clear();
                            st.cand_page = 0;
                            st.status_msg.clear();
                            let pm = render_city_edit(&fonts, &st);
                            write_fb_rect_tuple_wave(&pm, RECT_MANUAL_HEADER_AND_BODY, PartialWave::Gl16);
                            ScreenState::CityEdit(st)
                        }
                    }
                }
            };
            let ms = next_poll_timeout_ms(&next_screen);
            screen = Some(next_screen);
            if keep_running { Some(ms) } else { None }
        }
        InputMsg::Tick => {
            let cur = screen.take().unwrap();
            let next_screen = match cur {
                ScreenState::Clock {
                    mut toast_deadline,
                    mut last_minute,
                    mut work_cfg,
                    mut runtime,
                    mut canvas,
                } => {
                    let now_inst = Instant::now();
                    let now_dt = now_cn();
                    let today = format!("{:04}-{:02}-{:02}", now_dt.year(), now_dt.month(), now_dt.day());
                    runtime.stats.ensure_date(&today);

                    let mut need_redraw_full = false;
                    let mut clear_toast_only = false;
                    let mut need_reminder_redraw = false;
                    let mut enter_fullscreen = false;

                    if let Some(deadline) = toast_deadline {
                        if now_inst >= deadline {
                            toast_deadline = None;
                            clear_toast_only = true;
                        }
                    }

                    let cur_min = now_dt.minute();
                    if cur_min != last_minute {
                        last_minute = cur_min;
                        need_redraw_full = true;
                    }

                    let phone_actions = phone_server::take_actions();
                    if !phone_actions.is_empty() {
                        let mut cfg = read_config();
                        let mut dirty = false;
                        for act in phone_actions {
                            match act {
                                phone_server::PhoneAction::GifSelected { name } => {
                                    work_cfg.gif_path = name.clone();
                                    cfg.work_mode.gif_path = name;
                                    dirty = true;
                                }
                                phone_server::PhoneAction::ReminderAdded { label, text } => {
                                    let item = ReminderItem {
                                        kind: ReminderKind::Custom,
                                        label,
                                        text,
                                        enabled: true,
                                    };
                                    work_cfg.reminders.push(item.clone());
                                    cfg.work_mode.reminders.push(item);
                                    dirty = true;
                                }
                                phone_server::PhoneAction::Notice => {}
                            }
                        }
                        if dirty {
                            save_config(&cfg);
                            runtime.reload_gif(&work_cfg);
                            need_redraw_full = true;
                        }
                    }

                    if work_cfg.enabled {
                        let prog = compute_work_progress(
                            &work_cfg,
                            now_dt,
                            runtime.stats.extra_salary_earned,
                        );
                        if runtime.last_phase == Some(WorkPhase::Working)
                            && prog.phase == WorkPhase::OffWork
                            && runtime.stats.offwork_celebrated_date != today
                        {
                            runtime.stats.offwork_celebrated_date = today.clone();
                            runtime.stats.save();
                            runtime.fullscreen_mode = FullscreenMode::OffWork;
                            runtime.last_phase = Some(prog.phase);
                            enter_fullscreen = true;
                        } else {
                            runtime.last_phase = Some(prog.phase);
                            if let Some(rem_end) = runtime.banner_until {
                                if now_inst >= rem_end {
                                    runtime.dismiss_banner();
                                    need_reminder_redraw = true;
                                }
                            }
                            if now_inst >= runtime.next_reminder_at {
                                runtime.trigger_next_reminder(&work_cfg);
                                if work_cfg.reminder_style == ReminderStyle::Fullscreen {
                                    enter_fullscreen = true;
                                } else {
                                    need_reminder_redraw = true;
                                }
                            }
                        }
                    }

                    if enter_fullscreen {
                        let fs_canvas = render_fullscreen_reminder(&fonts, &work_cfg, &runtime, now_dt);
                        write_framebuffer(&fs_canvas, RefreshMode::Flash);
                        ScreenState::FullscreenReminder {
                            last_minute: cur_min,
                            work_cfg,
                            runtime,
                            canvas: fs_canvas,
                        }
                    } else {
                        let mut gif_advanced = false;
                        let mut gif_wave = PartialWave::A2;
                        if work_cfg.enabled && toast_deadline.is_none() && !clear_toast_only {
                            if let Some(ref mut gif) = runtime.gif {
                                if gif.advance_if_due(now_inst) {
                                    gif_advanced = true;
                                    gif_wave = if runtime.banner_reminder.is_some()
                                        && work_cfg.reminder_style == ReminderStyle::Banner
                                    {
                                        PartialWave::Gl16
                                    } else {
                                        gif.current_wave()
                                    };
                                }
                            }
                        } else if clear_toast_only {
                            if let Some(ref mut gif) = runtime.gif {
                                gif.resync(now_inst);
                            }
                        }

                        if need_redraw_full {
                            let sl = shared_loc.lock().unwrap();
                            let city = sl.city.clone();
                            drop(sl);
                            let cached = cached_weather.lock().unwrap().clone();
                            canvas = render_clock_dashboard_with_work(
                                &fonts,
                                &city,
                                cached.as_ref(),
                                toast_deadline.is_some(),
                                Some(&ClockWorkView {
                                    cfg: &work_cfg,
                                    runtime: &runtime,
                                    now: now_dt,
                                }),
                            );
                            let mode = if cur_min == 0 {
                                RefreshMode::Flash
                            } else {
                                RefreshMode::Gc16
                            };
                            write_framebuffer(&canvas, mode);
                        } else {
                            if clear_toast_only {
                                work_ui::redraw_gif_stage_inplace(&mut canvas, &fonts, &work_cfg, &runtime);
                                write_fb_rect_tuple_wave(&canvas, RECT_CLOCK_TOAST, PartialWave::Gl16);
                            }
                            if need_reminder_redraw {
                                work_ui::redraw_gif_stage_inplace(&mut canvas, &fonts, &work_cfg, &runtime);
                                write_fb_rect_tuple_wave(&canvas, RECT_CLOCK_GIF, PartialWave::Gl16);
                            }
                            if gif_advanced && !need_reminder_redraw {
                                work_ui::redraw_gif_stage_inplace(&mut canvas, &fonts, &work_cfg, &runtime);
                                write_fb_rect_tuple_wave(&canvas, RECT_CLOCK_GIF, gif_wave);
                            }
                        }

                        ScreenState::Clock {
                            toast_deadline,
                            last_minute,
                            work_cfg,
                            runtime,
                            canvas,
                        }
                    }
                }
                ScreenState::FullscreenReminder {
                    mut last_minute,
                    work_cfg,
                    mut runtime,
                    mut canvas,
                } => {
                    let now_inst = Instant::now();
                    let now_dt = now_cn();
                    let mut return_to_clock = false;
                    let mut redraw_timer = false;

                    if now_dt.minute() != last_minute {
                        last_minute = now_dt.minute();
                        canvas = render_fullscreen_reminder(&fonts, &work_cfg, &runtime, now_dt);
                        write_framebuffer(&canvas, RefreshMode::Flash);
                    }

                    if runtime.fullscreen_mode == FullscreenMode::Reminder
                        && !work_cfg.must_confirm_reminder
                        && now_inst.duration_since(runtime.last_sec_tick) >= Duration::from_secs(1)
                    {
                        let elapsed_s = now_inst.duration_since(runtime.last_sec_tick).as_secs();
                        runtime.last_sec_tick = now_inst;
                        runtime.rem_countdown_sec = runtime.rem_countdown_sec.saturating_sub(elapsed_s);
                        if runtime.rem_countdown_sec == 0 {
                            return_to_clock = true;
                        } else if runtime.rem_countdown_sec % 5 == 0 {
                            redraw_timer = true;
                        }
                    }

                    if return_to_clock {
                        if let Some(ref mut gif) = runtime.gif {
                            gif.resync(now_inst);
                        }
                        let sl = shared_loc.lock().unwrap();
                        let city = sl.city.clone();
                        drop(sl);
                        let cached = cached_weather.lock().unwrap().clone();
                        let clk_canvas = render_clock_dashboard_with_work(
                            &fonts,
                            &city,
                            cached.as_ref(),
                            false,
                            Some(&ClockWorkView {
                                cfg: &work_cfg,
                                runtime: &runtime,
                                now: now_dt,
                            }),
                        );
                        write_framebuffer(&clk_canvas, RefreshMode::Flash);
                        ScreenState::Clock {
                            toast_deadline: None,
                            last_minute: now_dt.minute(),
                            work_cfg,
                            runtime,
                            canvas: clk_canvas,
                        }
                    } else {
                        if redraw_timer {
                            work_ui::redraw_fs_timer_inplace(&mut canvas, &fonts, &work_cfg, &runtime);
                            write_fb_rect_tuple_wave(&canvas, RECT_FS_TIMER, PartialWave::Du);
                        }
                        ScreenState::FullscreenReminder {
                            last_minute,
                            work_cfg,
                            runtime,
                            canvas,
                        }
                    }
                }
                ScreenState::WorkSettings { mut state, runtime } => {
                    let actions = phone_server::take_actions();
                    if !actions.is_empty() {
                        let mut cfg = read_config();
                        let mut dirty = false;
                        for act in actions {
                            match act {
                                phone_server::PhoneAction::GifSelected { name } => {
                                    state.cfg.gif_path = name;
                                    dirty = true;
                                }
                                phone_server::PhoneAction::ReminderAdded { label, text } => {
                                    state.cfg.reminders.push(ReminderItem {
                                        kind: ReminderKind::Custom,
                                        label,
                                        text,
                                        enabled: true,
                                    });
                                    dirty = true;
                                }
                                phone_server::PhoneAction::Notice => {}
                            }
                        }
                        if dirty {
                            state.refresh_gif_files();
                            cfg.work_mode = state.cfg.clone();
                            cfg.work_mode.sanitize();
                            save_config(&cfg);
                        }
                        let pm = render_work_settings(&fonts, &state);
                        write_framebuffer(&pm, RefreshMode::Gc16);
                    }
                    ScreenState::WorkSettings { state, runtime }
                }
                other => other,
            };
            let ms = next_poll_timeout_ms(&next_screen);
            screen = Some(next_screen);
            Some(ms)
        }
    });
}
