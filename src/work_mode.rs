use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use serde::{Deserialize, Serialize};
use std::fs;
use std::time::{Duration, Instant};

pub const WORK_STATS_PATH: &str = "/mnt/onboard/.adds/alpine/work_stats.json";

fn default_true() -> bool {
    true
}

fn default_start_min() -> u16 {
    8 * 60 + 30
}

fn default_end_min() -> u16 {
    17 * 60 + 30
}

fn default_workdays() -> [bool; 7] {
    [true, true, true, true, true, false, false]
}

fn default_knock_interval() -> u64 {
    5
}

fn default_reminder_interval() -> u64 {
    30
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct PetKind(pub String);

impl Default for PetKind {
    fn default() -> Self {
        Self(crate::pets::default_pet_id().to_string())
    }
}

impl PetKind {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn id(&self) -> &str {
        &self.0
    }

    pub fn label(&self) -> &str {
        crate::pets::pet_label(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HeroMode {
    #[default]
    Countdown,
    Salary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReminderStyle {
    #[default]
    Fullscreen,
    Banner,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct KnockItem {
    pub label: String,
    #[serde(default = "default_amount")]
    pub amount: f64,
    #[serde(default)]
    pub is_salary: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_amount() -> f64 {
    1.0
}

pub fn default_knock_items() -> Vec<KnockItem> {
    vec![
        KnockItem {
            label: "好运".to_string(),
            amount: 1.0,
            is_salary: false,
            enabled: true,
        },
        KnockItem {
            label: "功德".to_string(),
            amount: 1.0,
            is_salary: false,
            enabled: true,
        },
        KnockItem {
            label: "工资".to_string(),
            amount: 1.0,
            is_salary: true,
            enabled: true,
        },
        KnockItem {
            label: "摸鱼".to_string(),
            amount: 1.0,
            is_salary: false,
            enabled: true,
        },
        KnockItem {
            label: "暴富".to_string(),
            amount: 10.0,
            is_salary: false,
            enabled: false,
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderKind {
    Kegel,
    Walk,
    Water,
    Countdown,
    Eyes,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReminderItem {
    pub kind: ReminderKind,
    pub label: String,
    pub text: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_reminders() -> Vec<ReminderItem> {
    vec![
        ReminderItem {
            kind: ReminderKind::Kegel,
            label: "提肛".to_string(),
            text: "提肛时间到！悄悄练十次，健康打工人".to_string(),
            enabled: true,
        },
        ReminderItem {
            kind: ReminderKind::Walk,
            label: "起来走走".to_string(),
            text: "起来走走吧！活动颈椎和腰部，远离久坐".to_string(),
            enabled: true,
        },
        ReminderItem {
            kind: ReminderKind::Water,
            label: "喝水".to_string(),
            text: "该喝水啦！补充水分，顺便去趟洗手间".to_string(),
            enabled: true,
        },
        ReminderItem {
            kind: ReminderKind::Countdown,
            label: "下班倒计时".to_string(),
            text: "自动播报距离下班剩余时间".to_string(),
            enabled: true,
        },
        ReminderItem {
            kind: ReminderKind::Eyes,
            label: "护眼远眺".to_string(),
            text: "远眺窗外30秒，放松眼睛缓一缓".to_string(),
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WorkModeConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_start_min")]
    pub start_minutes: u16,
    #[serde(default = "default_end_min")]
    pub end_minutes: u16,
    #[serde(default = "default_workdays")]
    pub workdays: [bool; 7],
    #[serde(default)]
    pub monthly_salary: f64,
    #[serde(default = "default_knock_interval")]
    pub knock_interval_secs: u64,
    #[serde(default = "default_knock_items")]
    pub knock_items: Vec<KnockItem>,
    #[serde(default = "default_reminder_interval")]
    pub reminder_interval_mins: u64,
    #[serde(default)]
    pub reminder_style: ReminderStyle,
    #[serde(default)]
    pub stealth_mode: bool,
    #[serde(default)]
    pub must_confirm_reminder: bool,
    #[serde(default = "default_reminders")]
    pub reminders: Vec<ReminderItem>,
    #[serde(default)]
    pub pet_kind: PetKind,
    #[serde(default)]
    pub hero_mode: HeroMode,
    /// User selected GIF file name (or path); stored in `/mnt/onboard/.adds/alpine/gifs/`.
    #[serde(default)]
    pub gif_path: String,
    /// How GIFs are converted and refreshed on E-Ink (Dither / Quality / Crisp).
    #[serde(default)]
    pub gif_mode: crate::gif_stage::GifDisplayMode,
}

impl Default for WorkModeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            start_minutes: default_start_min(),
            end_minutes: default_end_min(),
            workdays: default_workdays(),
            monthly_salary: 0.0,
            knock_interval_secs: default_knock_interval(),
            knock_items: default_knock_items(),
            reminder_interval_mins: default_reminder_interval(),
            reminder_style: ReminderStyle::Fullscreen,
            stealth_mode: false,
            must_confirm_reminder: false,
            reminders: default_reminders(),
            pet_kind: PetKind::default(),
            hero_mode: HeroMode::Countdown,
            gif_path: String::new(),
            gif_mode: crate::gif_stage::GifDisplayMode::default(),
        }
    }
}

impl WorkModeConfig {
    pub fn sanitize(&mut self) {
        if !crate::pets::is_valid_pet(self.pet_kind.id()) {
            self.pet_kind = PetKind::default();
        }
        if self.workdays.iter().all(|&b| !b) {
            self.workdays = default_workdays();
        }
        self.start_minutes = self.start_minutes.min(23 * 60 + 25);
        self.end_minutes = self.end_minutes.clamp(self.start_minutes + 30, 23 * 60 + 55);
        if !self.monthly_salary.is_finite() || self.monthly_salary < 0.0 {
            self.monthly_salary = 0.0;
        }
        self.knock_interval_secs = self.knock_interval_secs.clamp(2, 60);
        self.reminder_interval_mins = self.reminder_interval_mins.clamp(1, 180);
        if self.knock_items.is_empty() {
            self.knock_items = default_knock_items();
        }
        if self.reminders.is_empty() {
            self.reminders = default_reminders();
        }
        self.gif_path = self.gif_path.trim().to_string();
    }

    pub fn salary_per_knock(&self) -> f64 {
        if self.monthly_salary <= 0.0 {
            return 0.0;
        }
        let daily = self.monthly_salary / self.monthly_work_days();
        let per_sec = daily / self.daily_work_seconds();
        per_sec * (self.knock_interval_secs.max(1) as f64)
    }

    pub fn workday_count(&self) -> usize {
        self.workdays.iter().filter(|&&b| b).count()
    }

    /// Standard 21.75 days/month for 5-day week, scaled proportionally otherwise.
    pub fn monthly_work_days(&self) -> f64 {
        let cnt = self.workday_count().max(1) as f64;
        if (cnt - 5.0).abs() < f64::EPSILON {
            21.75
        } else {
            21.75 * (cnt / 5.0)
        }
    }

    pub fn daily_work_seconds(&self) -> f64 {
        let start = self.start_minutes.min(23 * 60 + 55) as i32;
        let end = self.end_minutes.max(self.start_minutes + 30) as i32;
        ((end - start).max(30) as f64) * 60.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPhase {
    BeforeWork,
    Working,
    OffWork,
    RestDay,
}

#[derive(Debug, Clone)]
pub struct WorkProgress {
    pub phase: WorkPhase,
    pub badge: String,
    pub kicker: String,
    pub hero_main: String,
    pub is_time_hero: bool,
    pub status_title: String,
    #[allow(dead_code)]
    pub status_sub: String,
    pub progress: f32,
    pub remaining_mins: i64,
    pub daily_salary: f64,
    pub salary_per_sec: f64,
    pub salary_per_knock: f64,
    pub earned_today: f64,
}

pub fn format_hm(total_mins: u16) -> String {
    let clamped = total_mins.min(23 * 60 + 59);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

pub fn format_duration_cn(total_mins: i64) -> String {
    let m = total_mins.max(0);
    let h = m / 60;
    let rem = m % 60;
    if h > 0 && rem > 0 {
        format!("{}小时{}分", h, rem)
    } else if h > 0 {
        format!("{}小时", h)
    } else {
        format!("{}分钟", rem)
    }
}

pub fn format_amount_compact(v: f64) -> String {
    if (v - v.round()).abs() < 1e-4 {
        format!("{}", v.round() as i64)
    } else if (v * 10.0 - (v * 10.0).round()).abs() < 1e-4 {
        format!("{:.1}", v)
    } else {
        format!("{:.2}", v)
    }
}

pub fn format_money_delta(v: f64) -> String {
    if v >= 0.01 || v == 0.0 {
        format!("{:.2}", v)
    } else if v >= 0.001 {
        format!("{:.3}", v)
    } else {
        format!("{:.4}", v)
    }
}

pub fn format_thousands_yuan(v: f64) -> String {
    let rounded = v.round() as u64;
    let s = rounded.to_string();
    let mut out = String::with_capacity(s.len() + 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn compute_work_progress(
    cfg: &WorkModeConfig,
    now: DateTime<FixedOffset>,
    extra_salary_earned: f64,
) -> WorkProgress {
    let wk_idx = now.weekday().num_days_from_monday() as usize;
    let is_workday = cfg.workdays.get(wk_idx).copied().unwrap_or(false);

    let start_sec = (cfg.start_minutes as i64) * 60;
    let end_sec = (cfg.end_minutes.max(cfg.start_minutes + 30) as i64) * 60;
    let now_sec = (now.hour() as i64) * 3600 + (now.minute() as i64) * 60 + (now.second() as i64);
    let total_work_secs = (end_sec - start_sec).max(1800) as f64;

    let daily_salary = if cfg.monthly_salary > 0.0 {
        cfg.monthly_salary / cfg.monthly_work_days()
    } else {
        0.0
    };
    let salary_per_sec = daily_salary / total_work_secs;
    let salary_per_knock = salary_per_sec * (cfg.knock_interval_secs.max(1) as f64);

    let span_str = format!("{}–{}", format_hm(cfg.start_minutes), format_hm(cfg.end_minutes));

    if !is_workday {
        return WorkProgress {
            phase: WorkPhase::RestDay,
            badge: "今日休息".to_string(),
            kicker: "拒绝内卷 · 尽情摸鱼".to_string(),
            hero_main: "休息日".to_string(),
            is_time_hero: false,
            status_title: "今日休息 · 拒绝内卷，尽情摸鱼".to_string(),
            status_sub: format!("工作日设定 {} · 今日非工作日", span_str),
            progress: 0.0,
            remaining_mins: 0,
            daily_salary,
            salary_per_sec,
            salary_per_knock,
            earned_today: 0.0,
        };
    }

    if now_sec < start_sec {
        let mins_to_start = ((start_sec - now_sec) + 59) / 60;
        return WorkProgress {
            phase: WorkPhase::BeforeWork,
            badge: "上班前".to_string(),
            kicker: "距离上班还有".to_string(),
            hero_main: format_hm(mins_to_start.min(23 * 60 + 59) as u16),
            is_time_hero: true,
            status_title: format!("距离上班还有 {}", format_duration_cn(mins_to_start)),
            status_sub: format!("{} 上班 · 准备开启搬砖模式", span_str),
            progress: 0.0,
            remaining_mins: (end_sec - start_sec) / 60,
            daily_salary,
            salary_per_sec,
            salary_per_knock,
            earned_today: 0.0,
        };
    }

    if now_sec < end_sec {
        let elapsed = (now_sec - start_sec) as f64;
        let rem_secs = end_sec - now_sec;
        let rem_mins = (rem_secs + 59) / 60;
        let progress = (elapsed / total_work_secs).clamp(0.0, 1.0) as f32;
        let pct = (progress * 100.0).round() as i32;
        let is_soon = rem_mins <= 30;
        let title = if is_soon {
            format!("快下班啦！仅剩 {}", format_duration_cn(rem_mins))
        } else {
            format!("距离下班还有 {}", format_duration_cn(rem_mins))
        };
        return WorkProgress {
            phase: WorkPhase::Working,
            badge: if is_soon { "快下班啦" } else { "搬砖中" }.to_string(),
            kicker: if is_soon {
                "快下班啦！仅剩"
            } else {
                "距离下班还有"
            }
            .to_string(),
            hero_main: format_hm(rem_mins.min(23 * 60 + 59) as u16),
            is_time_hero: true,
            status_title: title,
            status_sub: format!("上班 {} · 已搬砖 {}%", span_str, pct),
            progress,
            remaining_mins: rem_mins,
            daily_salary,
            salary_per_sec,
            salary_per_knock,
            earned_today: elapsed * salary_per_sec + extra_salary_earned,
        };
    }

    WorkProgress {
        phase: WorkPhase::OffWork,
        badge: "已下班".to_string(),
        kicker: "今日搬砖达成 · 自由时间".to_string(),
        hero_main: "00:00".to_string(),
        is_time_hero: true,
        status_title: "已下班！今日搬砖达成".to_string(),
        status_sub: format!("上班 {} · 自由摸鱼时间", span_str),
        progress: 1.0,
        remaining_mins: 0,
        daily_salary,
        salary_per_sec,
        salary_per_knock,
        earned_today: daily_salary + extra_salary_earned,
    }
}

#[cfg(test)]
pub fn resolve_knock_popup(
    cfg: &WorkModeConfig,
    prog: &WorkProgress,
    item: &KnockItem,
) -> (String, f64, bool) {
    if item.is_salary && cfg.monthly_salary > 0.0 {
        let delta = prog.salary_per_knock;
        let txt = format!("{} +{}元", item.label, format_money_delta(delta));
        (txt, delta, true)
    } else {
        let txt = format!("{} +{}", item.label, format_amount_compact(item.amount));
        (txt, item.amount, false)
    }
}

#[derive(Debug, Clone)]
pub struct ReminderDisplayCopy {
    pub title: String,
    pub sub: String,
    pub has_dots: bool,
}

pub fn get_reminder_display_copy(
    item: &ReminderItem,
    prog: &WorkProgress,
    stealth: bool,
) -> ReminderDisplayCopy {
    match item.kind {
        ReminderKind::Kegel => {
            if stealth {
                ReminderDisplayCopy {
                    title: "核心肌群激活 × 10".to_string(),
                    sub: "PC 肌隐蔽打卡 · 保持自然坐姿呼吸".to_string(),
                    has_dots: true,
                }
            } else {
                ReminderDisplayCopy {
                    title: "提肛时间到！".to_string(),
                    sub: "悄悄收紧 3 秒，放松 3 秒 · 健康打工人".to_string(),
                    has_dots: true,
                }
            }
        }
        ReminderKind::Walk => {
            if stealth {
                ReminderDisplayCopy {
                    title: "工位微活动".to_string(),
                    sub: "起身舒展肩颈与腰椎 2 分钟 · 缓解久坐疲劳".to_string(),
                    has_dots: false,
                }
            } else {
                ReminderDisplayCopy {
                    title: "起来走走吧！".to_string(),
                    sub: "活动颈椎和腰部，远离久坐去茶水间逛逛".to_string(),
                    has_dots: false,
                }
            }
        }
        ReminderKind::Water => {
            if stealth {
                ReminderDisplayCopy {
                    title: "水分补给提醒".to_string(),
                    sub: "建议饮水 200ml · 保持代谢与专注力".to_string(),
                    has_dots: false,
                }
            } else {
                ReminderDisplayCopy {
                    title: "该喝水啦！".to_string(),
                    sub: "补充水分，顺便带薪去趟洗手间".to_string(),
                    has_dots: false,
                }
            }
        }
        ReminderKind::Countdown => {
            let sub = match prog.phase {
                WorkPhase::Working => {
                    format!("距离下班还有 {}，稳住能赢！", format_duration_cn(prog.remaining_mins))
                }
                WorkPhase::BeforeWork => format!("马上要上班啦，{}！", prog.status_title),
                WorkPhase::OffWork => "已经下班啦！早点休息别加班".to_string(),
                WorkPhase::RestDay => "今天休息日，好好放松享受生活！".to_string(),
            };
            let title = if prog.phase == WorkPhase::Working {
                format!("剩 {}", format_hm(prog.remaining_mins.min(23 * 60 + 59) as u16))
            } else {
                "下班播报".to_string()
            };
            ReminderDisplayCopy {
                title,
                sub,
                has_dots: false,
            }
        }
        ReminderKind::Eyes => {
            if stealth {
                ReminderDisplayCopy {
                    title: "视疲劳缓解".to_string(),
                    sub: "遵循 20-20-20 护眼法则 · 远眺放松睫状肌".to_string(),
                    has_dots: false,
                }
            } else {
                ReminderDisplayCopy {
                    title: "护眼远眺 30 秒".to_string(),
                    sub: "眺望窗外远处绿植，放松眼睛缓一缓".to_string(),
                    has_dots: false,
                }
            }
        }
        ReminderKind::Custom => ReminderDisplayCopy {
            title: item.label.clone(),
            sub: if item.text.trim().is_empty() {
                format!("{}时间到！打工人劳逸结合", item.label)
            } else {
                item.text.clone()
            },
            has_dots: false,
        },
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct WorkStats {
    pub date: String,
    pub total_knocks: u64,
    #[serde(default)]
    pub item_totals: Vec<(String, f64)>,
    #[serde(default)]
    pub extra_salary_earned: f64,
    #[serde(default)]
    pub health_checkins: u64,
    #[serde(default)]
    pub offwork_celebrated_date: String,
}

impl WorkStats {
    pub fn load_for_date(date: &str) -> Self {
        if let Ok(raw) = fs::read_to_string(WORK_STATS_PATH) {
            if let Ok(st) = serde_json::from_str::<WorkStats>(&raw) {
                if st.date == date {
                    return st;
                }
            }
        }
        Self {
            date: date.to_string(),
            total_knocks: 0,
            item_totals: Vec::new(),
            extra_salary_earned: 0.0,
            health_checkins: 0,
            offwork_celebrated_date: String::new(),
        }
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            crate::weather::atomic_write(WORK_STATS_PATH, s);
        }
    }

    pub fn ensure_date(&mut self, date: &str) {
        if self.date != date {
            self.date = date.to_string();
            self.total_knocks = 0;
            self.item_totals.clear();
            self.extra_salary_earned = 0.0;
            self.health_checkins = 0;
        }
    }

    pub fn record(&mut self, label: &str, delta: f64, is_salary: bool) {
        self.total_knocks += 1;
        if is_salary {
            self.extra_salary_earned += delta;
        }
        if let Some((_, val)) = self.item_totals.iter_mut().find(|(k, _)| k == label) {
            *val += delta;
        } else {
            self.item_totals.push((label.to_string(), delta));
        }
    }

    pub fn total_for(&self, label: &str) -> f64 {
        self.item_totals
            .iter()
            .find(|(k, _)| k == label)
            .map(|(_, v)| *v)
            .unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenMode {
    Reminder,
    OffWork,
}

#[derive(Debug, Clone)]
pub struct WorkRuntime {
    pub stats: WorkStats,
    pub knock_cursor: usize,
    pub reminder_cursor: usize,
    pub knock_active: bool,
    pub last_bubble: String,
    pub knock_anim_until: Option<Instant>,
    pub next_knock_at: Instant,
    pub active_reminder: Option<ReminderItem>,
    pub banner_reminder: Option<ReminderItem>,
    pub banner_until: Option<Instant>,
    pub next_reminder_at: Instant,
    pub fullscreen_mode: FullscreenMode,
    pub kegel_reps: u8,
    pub rem_countdown_sec: u64,
    pub last_sec_tick: Instant,
    pub last_phase: Option<WorkPhase>,
    pub stats_dirty_knocks: u64,
    pub stats_dirty: bool,
    pub last_stats_save: Instant,
    pub manual_combo: u8,
    pub gif: Option<crate::gif_stage::GifPlayer>,
    pub gif_error: Option<String>,
}

impl WorkRuntime {
    pub fn new(cfg: &WorkModeConfig, today: &str) -> Self {
        let now = Instant::now();
        let rem_m = cfg.reminder_interval_mins.max(1);
        let (gif, gif_error) =
            crate::gif_stage::load_for_config_with_mode(&cfg.gif_path, cfg.gif_mode);
        Self {
            stats: WorkStats::load_for_date(today),
            knock_cursor: 0,
            reminder_cursor: 0,
            knock_active: false,
            last_bubble: String::new(),
            knock_anim_until: None,
            next_knock_at: now + Duration::from_secs(2),
            active_reminder: None,
            banner_reminder: None,
            banner_until: None,
            next_reminder_at: now + Duration::from_secs(rem_m * 60),
            fullscreen_mode: FullscreenMode::Reminder,
            kegel_reps: 0,
            rem_countdown_sec: 45,
            last_sec_tick: now,
            last_phase: None,
            stats_dirty_knocks: 0,
            stats_dirty: false,
            last_stats_save: now,
            manual_combo: 0,
            gif,
            gif_error,
        }
    }

    pub fn reload_gif(&mut self, cfg: &WorkModeConfig) {
        let (gif, gif_error) =
            crate::gif_stage::load_for_config_with_mode(&cfg.gif_path, cfg.gif_mode);
        self.gif = gif;
        self.gif_error = gif_error;
    }

    pub fn flush_stats(&mut self) {
        if self.stats_dirty {
            self.stats.save();
            self.stats_dirty = false;
            self.stats_dirty_knocks = 0;
            self.last_stats_save = Instant::now();
        }
    }

    pub fn reset_schedules(&mut self, cfg: &WorkModeConfig) {
        let now = Instant::now();
        let interval_s = cfg.knock_interval_secs.max(2);
        let rem_m = cfg.reminder_interval_mins.max(1);
        self.next_knock_at = now + Duration::from_secs(interval_s);
        self.next_reminder_at = now + Duration::from_secs(rem_m * 60);
    }

    /// Triggers one knock and returns `true` if a salary item was hit (for partial salary refresh).
    pub fn trigger_knock(
        &mut self,
        cfg: &WorkModeConfig,
        now_dt: DateTime<FixedOffset>,
        manual: bool,
    ) -> bool {
        let today = format!("{:04}-{:02}-{:02}", now_dt.year(), now_dt.month(), now_dt.day());
        if self.stats.date != today {
            self.stats.ensure_date(&today);
            self.stats_dirty = true;
        }

        // Zero-allocation rotation over active knock items
        let active_cnt = cfg
            .knock_items
            .iter()
            .filter(|it| it.enabled && (!it.is_salary || cfg.monthly_salary > 0.0))
            .count();

        let fallback = KnockItem {
            label: "好运".to_string(),
            amount: 1.0,
            is_salary: false,
            enabled: true,
        };
        let item = if active_cnt == 0 {
            cfg.knock_items.iter().find(|it| it.enabled).unwrap_or(&fallback)
        } else {
            let idx = self.knock_cursor % active_cnt;
            self.knock_cursor = self.knock_cursor.wrapping_add(1);
            cfg.knock_items
                .iter()
                .filter(|it| it.enabled && (!it.is_salary || cfg.monthly_salary > 0.0))
                .nth(idx)
                .unwrap_or(&fallback)
        };

        let (mut bubble, delta, is_salary_hit) = if item.is_salary && cfg.monthly_salary > 0.0 {
            let d = cfg.salary_per_knock();
            (format!("{} +{}元", item.label, format_money_delta(d)), d, true)
        } else {
            (
                format!("{} +{}", item.label, format_amount_compact(item.amount)),
                item.amount,
                false,
            )
        };

        let now = Instant::now();
        if manual {
            if self.knock_active {
                self.manual_combo = self.manual_combo.saturating_add(1).max(2);
                bubble = format!("{} ×{}", bubble, self.manual_combo);
            } else {
                self.manual_combo = 1;
            }
        } else {
            self.manual_combo = 0;
        }

        self.stats.record(&item.label, delta, is_salary_hit);
        self.last_bubble = bubble;
        self.knock_active = true;
        self.knock_anim_until = Some(now + Duration::from_millis(1300));
        self.next_knock_at = now + Duration::from_secs(cfg.knock_interval_secs.max(2));

        // Throttle flash writes: flush every 20 knocks or >= 60s elapsed
        self.stats_dirty = true;
        self.stats_dirty_knocks += 1;
        if self.stats_dirty_knocks >= 20 || self.last_stats_save.elapsed() >= Duration::from_secs(60) {
            self.flush_stats();
        }
        is_salary_hit
    }

    pub fn advance_reminder_item(&mut self, cfg: &WorkModeConfig) -> ReminderItem {
        let active: Vec<&ReminderItem> = cfg.reminders.iter().filter(|r| r.enabled).collect();
        let fallback = ReminderItem {
            kind: ReminderKind::Countdown,
            label: "下班倒计时".to_string(),
            text: String::new(),
            enabled: true,
        };
        let item = if active.is_empty() {
            cfg.reminders.first().cloned().unwrap_or(fallback)
        } else {
            let idx = self.reminder_cursor % active.len();
            self.reminder_cursor = self.reminder_cursor.wrapping_add(1);
            active[idx].clone()
        };
        self.active_reminder = Some(item.clone());
        self.banner_reminder = Some(item.clone());
        item
    }

    pub fn trigger_next_reminder(&mut self, cfg: &WorkModeConfig) -> ReminderItem {
        let item = self.advance_reminder_item(cfg);
        let now = Instant::now();
        self.kegel_reps = 0;
        self.rem_countdown_sec = 45;
        self.last_sec_tick = now;
        self.fullscreen_mode = FullscreenMode::Reminder;
        self.banner_until = Some(now + Duration::from_secs(45));
        self.next_reminder_at = now + Duration::from_secs(cfg.reminder_interval_mins.max(1) * 60);
        item
    }

    pub fn dismiss_banner(&mut self) {
        self.banner_reminder = None;
        self.banner_until = None;
    }

    pub fn complete_health_checkin(&mut self) {
        self.stats.health_checkins += 1;
        self.active_reminder = None;
        self.stats.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn cn_dt(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> DateTime<FixedOffset> {
        let tz = FixedOffset::east_opt(8 * 3600).unwrap();
        tz.with_ymd_and_hms(y, m, d, hh, mm, ss).unwrap()
    }

    #[test]
    fn test_default_work_schedule_and_countdown() {
        let cfg = WorkModeConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.start_minutes, 8 * 60 + 30);
        assert_eq!(cfg.end_minutes, 17 * 60 + 30);
        assert_eq!(cfg.workdays, [true, true, true, true, true, false, false]);
        assert_eq!(cfg.reminder_style, ReminderStyle::Fullscreen);
        assert_eq!(cfg.hero_mode, HeroMode::Countdown);

        let before = compute_work_progress(&cfg, cn_dt(2026, 11, 30, 8, 0, 0), 0.0);
        assert_eq!(before.phase, WorkPhase::BeforeWork);
        assert_eq!(before.hero_main, "00:30");

        let mid = compute_work_progress(&cfg, cn_dt(2026, 11, 30, 13, 0, 0), 0.0);
        assert_eq!(mid.phase, WorkPhase::Working);
        assert!((mid.progress - 0.5).abs() < 0.001);
        assert_eq!(mid.hero_main, "04:30");

        let after = compute_work_progress(&cfg, cn_dt(2026, 11, 30, 18, 0, 0), 0.0);
        assert_eq!(after.phase, WorkPhase::OffWork);
        assert_eq!(after.hero_main, "00:00");

        let sat = compute_work_progress(&cfg, cn_dt(2026, 11, 28, 10, 0, 0), 0.0);
        assert_eq!(sat.phase, WorkPhase::RestDay);
        assert_eq!(sat.hero_main, "休息日");
    }

    #[test]
    fn test_salary_auto_calculation_and_extra_knock() {
        let mut cfg = WorkModeConfig::default();
        cfg.monthly_salary = 21750.0;
        cfg.start_minutes = 9 * 60;
        cfg.end_minutes = 18 * 60;
        cfg.knock_interval_secs = 5;

        let mid = compute_work_progress(&cfg, cn_dt(2026, 11, 30, 13, 30, 0), 1.5);
        assert!((mid.daily_salary - 1000.0).abs() < 0.01);
        assert!((mid.earned_today - 501.5).abs() < 0.01);
        assert!((mid.salary_per_knock - (1000.0 / 32400.0 * 5.0)).abs() < 1e-6);

        let sal_item = KnockItem {
            label: "工资".to_string(),
            amount: 1.0,
            is_salary: true,
            enabled: true,
        };
        let (popup, delta, is_money) = resolve_knock_popup(&cfg, &mid, &sal_item);
        assert!(is_money);
        assert!(popup.starts_with("工资 +0.15"));
        assert!((delta - mid.salary_per_knock).abs() < 1e-6);
    }

    #[test]
    fn test_runtime_knock_and_stealth_reminder_copy() {
        let mut cfg = WorkModeConfig::default();
        cfg.monthly_salary = 10000.0;
        let dt = cn_dt(2026, 11, 30, 11, 49, 0);
        let mut rt = WorkRuntime::new(&cfg, "2026-11-30");
        rt.stats.total_knocks = 0;
        rt.stats.item_totals.clear();
        rt.stats.extra_salary_earned = 0.0;

        assert!(!rt.trigger_knock(&cfg, dt, false));
        assert_eq!(rt.last_bubble, "好运 +1");

        assert!(!rt.trigger_knock(&cfg, dt, false));
        assert_eq!(rt.last_bubble, "功德 +1");

        assert!(rt.trigger_knock(&cfg, dt, false));
        assert!(rt.last_bubble.starts_with("工资 +"));
        assert!(rt.stats.extra_salary_earned > 0.0);

        let r1 = rt.trigger_next_reminder(&cfg);
        let prog = compute_work_progress(&cfg, dt, rt.stats.extra_salary_earned);
        let direct = get_reminder_display_copy(&r1, &prog, false);
        assert_eq!(direct.title, "提肛时间到！");
        assert!(direct.has_dots);

        let stealth = get_reminder_display_copy(&r1, &prog, true);
        assert_eq!(stealth.title, "核心肌群激活 × 10");
        assert!(stealth.has_dots);
    }
}
