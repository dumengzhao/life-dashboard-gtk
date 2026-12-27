mod calendar;
mod config;
mod effect;
mod ha;
mod ha_api;
mod ha_settings;
mod ha_ui;
mod render;
mod settings;
mod theme;
mod tray;
mod update;
mod weather;

use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use render::Backdrop;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TrayPrefs {
    pub dark: bool,
    pub manual: bool,
    pub fullscreen: bool,
    pub startup_full: bool,
    pub theme_id: &'static str,
    pub glow: theme::GlowLevel,
    pub grid_on: bool,
    pub theme_auto: bool,
    pub theme_auto_secs: u64,
}

impl TrayPrefs {
    fn of(s: &State, fullscreen: bool) -> Self {
        Self {
            dark: s.theme_dark,
            manual: s.manual,
            fullscreen,
            startup_full: s.startup_full,
            theme_id: s.theme.id,
            glow: s.glow,
            grid_on: s.grid_on,
            theme_auto: s.theme_auto,
            theme_auto_secs: s.theme_interval_secs,
        }
    }
}

const ICON_JSON: &str = include_str!("../assets/qweather-icons.json");

/// 松手后的缓动归位/翻页动画参数（Copy，供定时器与释放事件共享）
#[derive(Clone, Copy)]
pub struct CalSettle {
    pub from: f64,
    pub target: f64,
    /// 动画结束后要切换到的月份；None 表示弹回原月
    pub commit: Option<(i32, i32)>,
    pub start: Instant,
    pub duration_ms: f64,
}

/// 鼠标拖动翻月状态：按下日历区即记录起点，横向拖动超过阈值后才激活；
/// 激活后日历跟随鼠标偏移，松手时超过阈值才切换月份，拖回原点松手不切换。
pub struct CalDrag {
    pub start_x: f64,
    pub start_y: f64,
    pub dx: f64,
    pub dy: f64,
    pub active: bool,
    /// 未激活时位移超出点按容差 → 不再当作点击选中格子
    pub cancelled: bool,
    pub prev_ym: (i32, i32),
    pub next_ym: (i32, i32),
    pub prev: Option<calendar::Month>,
    pub next: Option<calendar::Month>,
    /// 松手后的缓动归位动画；Some 表示正在动画中，期间忽略新的鼠标事件
    pub settle: Option<CalSettle>,
}

pub struct State {
    pub theme_dark: bool,
    pub startup_full: bool,
    pub manual: bool,
    pub prev_auto: i8,
    pub offset_ms: i64,
    pub clock: String,
    /// 当前公历日期 (年, 月, 日)，用于跨天（含休眠/校时跳秒）重建日历
    pub date: (i32, i32, i32),
    /// 正在浏览的月份 (年, 月)：默认当前月，拖动翻月后变化
    pub view: (i32, i32),
    pub month: calendar::Month,
    /// 日历拖动状态（鼠标/触摸通用）
    pub cal_drag: Option<CalDrag>,
    pub weather: Option<weather::Weather>,
    pub icons: HashMap<String, u32>,
    /// 右上角室内温湿度缓存（来源：智能家居配置选中的温湿度计）
    pub indoor_temp: Option<String>,
    pub indoor_hum: Option<String>,
    pub indoor_time: Option<String>,
    pub selected: Option<String>,
    pub selected_until: Instant,
    pub weather_err: bool,
    pub upd_label: String,
    pub upd_ready: bool,
    pub upd_busy: bool,
    pub upd_release: Option<update::Release>,
    /// 当前配色主题
    pub theme: &'static theme::Theme,
    /// 发光强度档位
    pub glow: theme::GlowLevel,
    /// 透视网格开关
    pub grid_on: bool,
    pub theme_auto: bool,
    pub theme_interval_secs: u64,
    pub theme_auto_since: Instant,
    pub theme_menu_open: bool,
    pub theme_menu_hover: usize,
    pub theme_hover_btn: bool,
    /// 主题化布局标记（旧经典分支待清理）
    pub cyber: bool,
    /// 全屏雨雪特效（按当前天气自动启用）
    pub effect: effect::Effect,
    /// 由 --effect 强制指定时，忽略天气自动切换
    pub effect_force: bool,
    pub needs_anim: bool,
    pub anim: f64,
    /// 天气数据源配置（来自 ~/.config/life-panel/network.conf）
    pub net: config::NetCfg,
    /// 底部智能家居设备区（本地交互模型；绑定实体后叠加只读轮询结果）
    pub ha: ha::Demo,
    /// Home Assistant 只读连接配置
    pub ha_cfg: config::HaCfg,
    /// 最新的实体状态缓存（WebSocket 事件 / REST 兜底共同更新）
    pub ha_entities: HashMap<String, ha_api::HaEntity>,
    /// 最近一次只读轮询错误（用于避免重复刷日志）
    pub ha_last_err: Option<String>,
    /// 主线程消息发送器（用于自清洁按钮异步调用后刷新状态）
    pub ha_ws_connected: bool,
    pub ha_tx: Option<glib::Sender<Msg>>,
}

#[derive(Clone, Copy)]
pub enum TrayCmd {
    Quit,
    Show,
    ToggleFullscreen,
    ToggleStartupFull,
    ThemeAuto,
    ThemeLight,
    ThemeDark,
    Theme(&'static theme::Theme),
    Glow(theme::GlowLevel),
    ToggleGrid,
    ToggleThemeAuto,
    ThemeInterval(u64),
    Refresh,
    Settings,
    /// 打开智能家居设置（温湿度计选择 + 拖动布局）
    HaSettings,
    CheckUpdate,
    InstallUpdate,
    /// 定时自动更新：检查 → 下载 → 自检替换 → 重启，无需用户点击
    AutoUpdate,
}

pub enum Msg {
    Weather(Option<weather::Weather>),
    /// 刷新失败但保留旧数据（仅在界面上标一下）
    WeatherErr,
    Offset(i64),
    Tray(TrayCmd, Option<String>),
    Config(config::NetCfg),
    HaSettings(ha::Layout, config::HaCfg),
    HaStates(Result<Vec<ha_api::HaEntity>, String>),
    /// 启动时一次性的设备注册表快照：用于自动迁移旧布局绑定
    HaBootSnapshot(Result<(Vec<ha_api::HaEntity>, Vec<ha_api::HaDevice>), String>),
    /// 自清洁按钮调用结果
    HaActionDone(Result<(), String>),
    /// WebSocket state_changed 推送的单个实体状态
    HaEntityUpdate(ha_api::HaEntity),
    /// WebSocket 订阅成功/重连成功，触发一次全量兜底刷新
    HaWsConnected,
    HaWsDisconnected,
    /// 插座用电量统计结果
    HaSocketStats(Vec<(String, Result<ha_api::EnergyStats, String>)>),
    Update(UptEvent),
}

pub enum UptEvent {
    /// 手动检查结果：Some = 有新版本（等点击安装）；None = 已是最新
    Found(Option<update::Release>),
    /// 自动更新发现新版本：直接进入下载安装
    AutoFound(update::Release),
    Downloading,
    Installed(std::path::PathBuf),
    Failed(String),
}

/// 悬浮主题切换按钮/下拉的点击处理；返回 true 表示已消费该事件
fn theme_menu_press(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    g: &render::Geometry,
    x: f64,
    y: f64,
) -> bool {
    let open = st.borrow().theme_menu_open;
    if render::theme_menu_hit_button(g, x, y) {
        let mut s = st.borrow_mut();
        s.theme_menu_open = !s.theme_menu_open;
        s.theme_menu_hover = usize::MAX;
        drop(s);
        area.queue_draw();
        return true;
    }
    if !open {
        return false;
    }
    if let Some(idx) = render::theme_menu_hit_item(g, x, y) {
        if let Some(th) = theme::THEMES.get(idx) {
            let mut s = st.borrow_mut();
            s.theme = th;
            s.theme_auto_since = Instant::now();
            s.theme_menu_open = false;
            s.theme_menu_hover = usize::MAX;
            save_theme(&s);
        }
    } else {
        st.borrow_mut().theme_menu_open = false;
    }
    area.queue_draw();
    true
}

fn theme_path() -> std::path::PathBuf {
    let mut p = glib::user_config_dir();
    p.push("life-panel");
    let _ = std::fs::create_dir_all(&p);
    p.push("theme");
    p
}

fn startup_pref_path() -> std::path::PathBuf {
    let mut p = glib::user_config_dir();
    p.push("life-panel");
    let _ = std::fs::create_dir_all(&p);
    p.push("startup_full");
    p
}

/// 启动时是否全屏；没有配置文件时默认 false（窗口模式启动，托盘仍可切全屏）
fn load_startup_full() -> Option<bool> {
    std::fs::read_to_string(startup_pref_path())
        .ok()
        .map(|s| s.trim() == "1")
}

fn save_startup_full(on: bool) {
    let _ = std::fs::write(startup_pref_path(), if on { "1" } else { "0" });
}

#[derive(Clone, Copy)]
struct ThemePrefsFile {
    dark: bool,
    manual: bool,
    glow: theme::GlowLevel,
    grid_on: bool,
    theme: Option<&'static theme::Theme>,
    theme_auto: bool,
    theme_auto_secs: u64,
}

impl Default for ThemePrefsFile {
    fn default() -> Self {
        Self {
            dark: false,
            manual: false,
            glow: theme::GlowLevel::Normal,
            grid_on: true,
            theme: None,
            theme_auto: false,
            theme_auto_secs: 60,
        }
    }
}

/// 解析 theme 配置文件；兼容旧 5 字段与旧 6 字段（含已移除的动态特效项）格式
fn parse_theme_prefs(txt: &str) -> ThemePrefsFile {
    let parts: Vec<&str> = txt.split_whitespace().collect();
    if parts.is_empty() {
        return ThemePrefsFile::default();
    }
    let mut p = ThemePrefsFile {
        dark: parts.first().is_some_and(|v| *v == "1"),
        manual: parts.get(1).is_some_and(|v| *v == "1"),
        glow: parts
            .get(3)
            .map(|g| theme::GlowLevel::from_str(g))
            .unwrap_or(theme::GlowLevel::Normal),
        theme: parts.get(2).map(|id| theme::by_id(id)),
        ..ThemePrefsFile::default()
    };
    match parts.len() {
        6 => {
            p.grid_on = parts.get(5).is_none_or(|v| *v != "0");
        }
        n if n >= 7 => {
            p.grid_on = parts.get(4).is_none_or(|v| *v != "0");
            p.theme_auto = parts.get(5).is_some_and(|v| *v == "1");
            p.theme_auto_secs = parts
                .get(6)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(5, 86400);
        }
        _ => {
            p.grid_on = parts.get(4).is_none_or(|v| *v != "0");
        }
    }
    p
}

fn load_theme_prefs() -> ThemePrefsFile {
    std::fs::read_to_string(theme_path())
        .ok()
        .map(|s| parse_theme_prefs(&s))
        .unwrap_or_default()
}

fn save_theme(s: &State) {
    let _ = std::fs::write(
        theme_path(),
        format!(
            "{} {} {} {} {} {} {}",
            s.theme_dark as u8,
            s.manual as u8,
            s.theme.id,
            s.glow.as_str(),
            s.grid_on as u8,
            s.theme_auto as u8,
            s.theme_interval_secs
        ),
    );
}

fn cli_theme_interval(args: &[String]) -> Option<u64> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--theme-interval" {
            return it
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .map(|v| v.clamp(5, 86400));
        }
    }
    None
}

fn cli_glow(args: &[String]) -> Option<theme::GlowLevel> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--glow" {
            return it.next().map(|g| theme::GlowLevel::from_str(g));
        }
    }
    None
}

/// 命令行 `--theme <id>` 仅覆盖本次运行的主题，不写入配置
fn cli_theme(args: &[String]) -> Option<&'static theme::Theme> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--theme" {
            return it.next().map(|id| theme::by_id(id));
        }
    }
    None
}

/// fontconfig 里是否已索引该文件（注意 fc-match 对带连字符的家族名不可靠，用 fc-list :file= 判断）
fn font_installed(path: &std::path::Path) -> bool {
    std::process::Command::new("fc-list")
        .arg(format!(":file={}", path.display()))
        .arg("family")
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

fn install_icons_font() {
    let dir = glib::user_data_dir().join("fonts");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("qweather-icons.ttf");
    if !path.exists() {
        let _ = std::fs::write(&path, include_bytes!("../assets/qweather-icons.ttf"));
    }
    // 文件在但 fontconfig 缓存被清过时也要重建，否则图标会变成豆腐块
    if !font_installed(&path) {
        let _ = std::process::Command::new("fc-cache")
            .arg("-f")
            .arg(&dir)
            .output();
    }
}

/// 后台下载更新、自检并替换当前文件（手动点击与自动更新共用）
fn spawn_update_download(tx: glib::Sender<Msg>, rel: update::Release) {
    std::thread::spawn(move || {
        let ev = match update::download_and_apply(&rel) {
            Ok(p) => UptEvent::Installed(p),
            Err(e) => UptEvent::Failed(e),
        };
        let _ = tx.send(Msg::Update(ev));
    });
}

/// 月份加减（处理跨年）：delta = ±1 为相邻月
fn shift_month((y, m): (i32, i32), delta: i32) -> (i32, i32) {
    let total = y * 12 + (m - 1) + delta;
    (total.div_euclid(12), total.rem_euclid(12) + 1)
}

/// 日历拖动：超过这个位移（u 为单位，约 10px@1600）才开始跟手翻月
const CAL_DRAG_SLOP_U: f64 = 0.7;
/// 松手时偏移超过日历宽度的这个比例才真正切换月份
const CAL_DRAG_COMMIT_FRAC: f64 = 0.25;
/// 松手后跟随缓动回弹 / 滑到下一页的时长（毫秒）
const CAL_DRAG_SETTLE_MS: f64 = 260.0;
/// 翻到其他月份后无操作自动回到当前月的秒数
const CAL_AUTO_RETURN_SECS: u32 = 60;

fn now_local(offset_ms: i64) -> glib::DateTime {
    let secs = (weather::now_ms() + offset_ms) / 1000;
    glib::DateTime::from_unix_local(secs).unwrap_or_else(|_| glib::DateTime::now_local().unwrap())
}

/// 右上角温湿度：只从智能家居当前选中的温湿度计读取；没有选中显示 --，不回退 MQTT
fn indoor_from_ha(ha: &ha::Demo) -> (Option<String>, Option<String>, Option<String>) {
    match ha.selected_sensor() {
        Some((label, temp, hum)) => (
            temp.map(|t| format!("{:.1}°", t)),
            hum.map(|h| format!("{}%", h)),
            Some(label),
        ),
        None => (None, None, None),
    }
}

fn sync_indoor_from_ha(s: &mut State) {
    let (temp, hum, label) = indoor_from_ha(&s.ha);
    s.indoor_temp = temp;
    s.indoor_hum = hum;
    s.indoor_time = label;
}

fn make_state() -> State {
    let icons: HashMap<String, u32> = serde_json::from_str(ICON_JSON).unwrap_or_default();
    let now = glib::DateTime::now_local().unwrap();
    let (y, m, d, hh) = (now.year(), now.month(), now.day_of_month(), now.hour());
    let auto_dark = !(6..20).contains(&hh);
    let has_cfg = std::fs::read_to_string(theme_path()).is_ok();
    let tp = load_theme_prefs();
    let (ld, lm, glow, grid_on) = (tp.dark, tp.manual, tp.glow, tp.grid_on);
    let (mut dark, manual) = if has_cfg {
        (ld, lm)
    } else {
        (auto_dark, false)
    };
    if !manual {
        dark = auto_dark;
    }
    let ha = ha::Demo::with_layout(ha::Layout::load());
    let (indoor_temp, indoor_hum, indoor_time) = indoor_from_ha(&ha);
    State {
        theme_dark: dark,
        startup_full: load_startup_full().unwrap_or(false),
        manual,
        prev_auto: if auto_dark { 1 } else { 0 },
        offset_ms: 0,
        clock: format!("{:02}:{:02}:{:02}", hh, now.minute(), now.second()),
        date: (y, m, d),
        view: (y, m),
        month: calendar::build(y, m, d),
        cal_drag: None,
        weather: None,
        icons,
        indoor_temp,
        indoor_hum,
        indoor_time,
        selected: None,
        selected_until: Instant::now(),
        weather_err: false,
        upd_label: "检查更新".into(),
        upd_ready: false,
        upd_busy: false,
        upd_release: None,
        theme: cli_theme(&std::env::args().collect::<Vec<_>>())
            .or(tp.theme)
            .unwrap_or(theme::THEMES[0]),
        glow: cli_glow(&std::env::args().collect::<Vec<_>>()).unwrap_or(glow),
        grid_on,
        theme_auto: tp.theme_auto,
        theme_interval_secs: cli_theme_interval(&std::env::args().collect::<Vec<_>>())
            .unwrap_or(tp.theme_auto_secs),
        theme_auto_since: Instant::now(),
        theme_menu_open: std::env::args().any(|a| a == "--theme-menu"),
        theme_menu_hover: usize::MAX,
        theme_hover_btn: false,
        cyber: true,
        effect: effect::Effect::new(),
        effect_force: false,
        needs_anim: false,
        anim: 0.0,
        net: config::NetCfg::load(),
        ha,
        ha_cfg: config::HaCfg::load(),
        ha_entities: HashMap::new(),
        ha_last_err: None,
        ha_ws_connected: false,
        ha_tx: None,
    }
}

/// 造一份示例天气数据：文档截图用，避免把真实城市/天气写进仓库
fn fixture_weather() -> weather::Weather {
    let days = [
        ("周日", "12/14", "100", "150", "晴", "晴", "1", "9"),
        ("周一", "12/15", "101", "151", "多云", "多云", "2", "10"),
        ("周二", "12/16", "305", "305", "小雨", "小雨", "3", "8"),
        ("周三", "12/17", "400", "400", "小雪", "小雪", "-1", "4"),
        ("周四", "12/18", "104", "104", "阴", "阴", "0", "6"),
        ("周五", "12/19", "102", "151", "少云", "多云", "2", "11"),
        ("周六", "12/20", "100", "150", "晴", "晴", "3", "12"),
    ];
    let hours = [
        ("13时", "6", "100", "晴"),
        ("14时", "7", "100", "晴"),
        ("15时", "8", "101", "多云"),
        ("16时", "8", "101", "多云"),
        ("17时", "7", "104", "阴"),
        ("18时", "6", "104", "阴"),
        ("19时", "5", "305", "小雨"),
        ("20时", "4", "305", "小雨"),
        ("21时", "4", "400", "小雪"),
        ("22时", "3", "400", "小雪"),
        ("23时", "2", "150", "晴"),
        ("0时", "2", "150", "晴"),
    ];
    weather::Weather {
        city: "示例城市 · 示例区".into(),
        update: "12:00".into(),
        temp: "8".into(),
        text: "晴".into(),
        icon: "100".into(),
        feels_like: "-3".into(),
        humidity: "83".into(),
        pressure: "1017".into(),
        min: "1".into(),
        max: "9".into(),
        sunrise: "07:30".into(),
        sunset: "17:30".into(),
        wind_dir: "东南风".into(),
        wind_scale: "3".into(),
        daily: days
            .iter()
            .map(|(w, d, id_, in_, td, tn, tmin, tmax)| weather::Day {
                week: w.to_string(),
                date: d.to_string(),
                icon_day: id_.to_string(),
                icon_night: in_.to_string(),
                text_day: td.to_string(),
                text_night: tn.to_string(),
                tmin: tmin.to_string(),
                tmax: tmax.to_string(),
            })
            .collect(),
        hourly: hours
            .iter()
            .map(|(h, t, i, txt)| weather::Hour {
                hour: h.to_string(),
                temp: t.to_string(),
                icon: i.to_string(),
                text: txt.to_string(),
            })
            .collect(),
    }
}

/// 离屏渲染一帧到 PNG，用于校对布局
fn shot(path: &str, w: i32, h: i32, dark: bool, with_data: bool) {
    install_icons_font();
    let mut st = make_state();
    st.theme_dark = dark;
    eprintln!("[shot] state ok");
    if let Some(k) = effect_arg(&std::env::args().collect::<Vec<_>>()) {
        st.effect.set_kind(k);
        st.effect.set_size(w as f64, h as f64);
        // 用多个小步推进（单步 1.5s 会把所有粒子一次性推到底部并反弹到屏幕外）
        for _ in 0..30 {
            st.effect.update(0.05);
        }
    }
    if std::env::args().any(|a| a == "--fixture") {
        st.weather = Some(fixture_weather());
        st.indoor_temp = Some("16.5°".into());
        st.indoor_hum = Some("50%".into());
        st.indoor_time = Some("14:30:00".into());
    } else if with_data {
        st.weather = weather::fetch_weather(&st.net, true, &|| false);
        eprintln!("[shot] weather ok");
        st.indoor_temp = Some("22°".into());
        st.indoor_hum = Some("45%".into());
        st.indoor_time = Some("14:30:00".into());
    }
    eprintln!("[shot] begin render");
    let surf = gtk::cairo::ImageSurface::create(gtk::cairo::Format::Rgb24, w, h).unwrap();
    let cr = gtk::cairo::Context::new(&surf).unwrap();
    let mut bd = Backdrop::new();
    render::draw(&cr, w, h, &st, &mut bd);
    drop(cr);
    eprintln!("[shot] render done");
    let mut f = std::fs::File::create(path).unwrap();
    surf.write_to_png(&mut f).unwrap();
    println!("wrote {path} {w}x{h} dark={dark}");
}

fn dump_year(year: i32) {
    let mut months = serde_json::Map::new();
    for m in 1..=12 {
        let month = calendar::build(year, m, 15);
        let cells: Vec<serde_json::Value> = month
            .cells
            .iter()
            .filter(|c| c.in_month)
            .map(|c| serde_json::json!({ "key": c.key, "accent": c.accent, "lunar": c.lunar }))
            .collect();
        months.insert(m.to_string(), serde_json::Value::Array(cells));
    }
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({ "year": year, "months": months })).unwrap()
    );
}

fn dump_json() {
    let now = glib::DateTime::now_local().unwrap();
    let (y, m, d) = (now.year(), now.month(), now.day_of_month());
    let month = calendar::build(y, m, d);
    let cells: Vec<serde_json::Value> = month
        .cells
        .iter()
        .map(|c| {
            serde_json::json!({
                "key": c.key,
                "day": c.day,
                "in_month": c.in_month,
                "today": c.is_today,
                "accent": c.accent,
                "lunar": c.lunar,
            })
        })
        .collect();

    let cfg = config::NetCfg::load();
    let weather = match weather::fetch_weather(&cfg, true, &|| false) {
        Some(w) => serde_json::json!({
            "city": w.city,
            "update": if w.update.is_empty() { String::new() } else { format!("更新于{}", w.update) },
            "temp": if w.temp.is_empty() { "--°".to_string() } else { format!("{}°", w.temp) },
            "text": w.text,
            "icon": w.icon,
            "minmax": if w.min.is_empty() { String::new() } else { format!("最低{}°  最高{}°", w.min, w.max) },
            "daily": w.daily.iter().map(|x| vec![
                x.week.clone(), x.date.clone(), x.icon(), x.text(),
                format!("{}° - {}°", x.tmin, x.tmax),
            ]).collect::<Vec<_>>(),
            "hourly": w.hourly.iter().map(|x| vec![
                x.hour.clone(), x.temp.clone(), x.icon.clone(), x.text.clone(),
            ]).collect::<Vec<_>>(),
        }),
        None => serde_json::Value::Null,
    };

    let out = serde_json::json!({
        "cells": cells,
        "today_info": month.today_info,
        "center_month": month.month,
        "zodiac_current": month.zodiac_current,
        "weather": weather,
    });
    println!("{}", serde_json::to_string(&out).unwrap());
}

fn dump() {
    let now = glib::DateTime::now_local().unwrap();
    let (y, m, d) = (now.year(), now.month(), now.day_of_month());
    let month = calendar::build(y, m, d);
    println!(
        "cells={} month={} zodiac_current={}",
        month.cells.len(),
        month.month,
        month.zodiac_current
    );
    for r in 0..6 {
        let mut line = String::new();
        for c in 0..7 {
            let cell = &month.cells[r * 7 + c];
            line.push_str(&format!(
                "{:>3}[{}]{}",
                cell.day,
                if cell.lunar.chars().count() > 8 {
                    cell.lunar.chars().take(8).collect::<String>()
                } else {
                    cell.lunar.clone()
                },
                if cell.is_today {
                    "*"
                } else if cell.accent {
                    "#"
                } else {
                    " "
                }
            ));
            line.push(' ');
        }
        println!("{line}");
    }
    println!("today_info: {}", month.today_info);
    let cfg = config::NetCfg::load();
    match weather::fetch_weather(&cfg, true, &|| false) {
        Some(w) => {
            println!(
                "weather: {} {}° {} icon={} {}~{} update={}",
                w.city, w.temp, w.text, w.icon, w.min, w.max, w.update
            );
            println!(
                "daily({}): {:?}",
                w.daily.len(),
                w.daily
                    .iter()
                    .take(3)
                    .map(|d| format!("{} {} {}~{} {}", d.week, d.date, d.tmin, d.tmax, d.text()))
                    .collect::<Vec<_>>()
            );
            println!(
                "hourly({}): {:?}",
                w.hourly.len(),
                w.hourly
                    .iter()
                    .take(3)
                    .map(|h| format!("{} {}° {}", h.hour, h.temp, h.text))
                    .collect::<Vec<_>>()
            );
        }
        None => println!("weather: fetch failed"),
    }
    println!("time offset: {:?} ms", weather::sync_time());
}

/// 把当前 主题/发光/特效/全屏 状态推给托盘（菜单里的勾选跟着变）
fn sync_tray(
    handle: &Rc<OnceCell<ksni::blocking::Handle<tray::LifeTray>>>,
    last: &Rc<Cell<TrayPrefs>>,
    prefs: TrayPrefs,
) {
    if last.get() == prefs {
        return;
    }
    last.set(prefs);
    if let Some(h) = handle.get() {
        h.update(|t| {
            t.dark = prefs.dark;
            t.manual = prefs.manual;
            t.fullscreen = prefs.fullscreen;
            t.startup_full = prefs.startup_full;
            t.theme_id = prefs.theme_id;
            t.glow = prefs.glow;
            t.grid_on = prefs.grid_on;
            t.theme_auto = prefs.theme_auto;
            t.theme_auto_secs = prefs.theme_auto_secs;
        });
    }
}

/// 进入全屏（全屏时系统不显示标题栏）
fn enter_fullscreen(win: &gtk::Window, fs: &Cell<bool>) {
    if std::env::var_os("LIFE_DEBUG").is_some() {
        eprintln!("[fullscreen] enter");
    }
    win.fullscreen();
    fs.set(true);
}

/// 退出全屏 -> 普通窗口。
/// Wayland 下客户端不能指定窗口位置，unfullscreen 会还原「全屏前的几何」；
/// 启动时我们故意延后 300ms 才进全屏，那时窗口已被 WM 摆到屏幕中间，
/// 所以这里能还原成一个位置正常的窗口（而不是 (0,0) 被顶栏压住）。
fn exit_to_window(win: &gtk::Window, fs: &Cell<bool>) {
    win.unfullscreen();
    fs.set(false);
}

/// 将窗口带到最前：先正常 present/raise；若已被其他窗口遮挡（非 active），
/// 用 iconify → deiconify 让 WM/Wayland 合成器重新聚焦并置顶（绕过焦点窃取限制）
fn bring_to_front(win: &gtk::Window, token: Option<&str>) {
    let was_mapped = win.is_mapped();
    if !win.get_visible() {
        win.show();
    }
    win.deiconify();
    win.present();
    win.grab_focus();
    if let Some(g) = win.window() {
        g.raise();
    }
    // Wayland 下 GTK3 的 set_startup_id 会立刻用该 token 发 xdg_activation 请求；
    // 放在 present 之后，避免 present 用无效时间戳再发一次激活把有效请求覆盖/淹没
    if let Some(t) = token {
        win.set_startup_id(t);
    }
    if was_mapped && !win.is_active() && token.is_none() {
        win.iconify();
        let w = win.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            w.deiconify();
            w.present();
            w.grab_focus();
            if let Some(g) = w.window() {
                g.raise();
            }
        });
    }
}

/// 打开设置窗口：必要时先退出全屏，避免被全屏面板遮挡
fn open_settings(
    win: &gtk::Window,
    fs: &Rc<Cell<bool>>,
    was_full: &Rc<Cell<bool>>,
    settings_open: &Rc<Cell<bool>>,
    sui: &settings::SettingsUi,
    token: Option<&str>,
) {
    settings_open.set(true);
    if fs.get() {
        exit_to_window(win, fs);
        was_full.set(true);
    }
    sui.show_with_token(&config::NetCfg::load(), token);
}

/// 打开智能家居设置窗口：必要时先退出全屏，避免被全屏面板遮挡
fn open_ha_settings(
    win: &gtk::Window,
    fs: &Rc<Cell<bool>>,
    was_full: &Rc<Cell<bool>>,
    open: &Rc<Cell<bool>>,
    sui: &ha_settings::HaSettingsUi,
    layout: &ha::Layout,
    token: Option<&str>,
) {
    open.set(true);
    if fs.get() {
        exit_to_window(win, fs);
        was_full.set(true);
    }
    sui.show_with_layout(layout, token);
}

/// 解析 --effect rain|snow|sleet
fn effect_arg(args: &[String]) -> Option<effect::Kind> {
    let i = args.iter().position(|a| a == "--effect")?;
    Some(match args.get(i + 1)?.as_str() {
        "rain" => effect::Kind::Rain,
        "snow" => effect::Kind::Snow,
        "sleet" => effect::Kind::Sleet,
        _ => effect::Kind::None,
    })
}

struct BusyGuard {
    busy: Arc<AtomicBool>,
    gen: Arc<std::sync::atomic::AtomicU64>,
    my: u64,
}
impl Drop for BusyGuard {
    fn drop(&mut self) {
        if self.gen.load(Ordering::SeqCst) == self.my {
            self.busy.store(false, Ordering::SeqCst);
        }
    }
}

fn request_weather(
    tx: &glib::Sender<Msg>,
    busy: &Arc<AtomicBool>,
    gen: &Arc<std::sync::atomic::AtomicU64>,
    cfg: config::NetCfg,
    force: bool,
    clear_on_fail: bool,
) {
    // force = 配置变更/手动刷新：即使上一次还在飞也要重来，旧结果按代际丢弃
    if !force && busy.swap(true, Ordering::SeqCst) {
        return;
    }
    busy.store(true, Ordering::SeqCst);
    let my = gen.fetch_add(1, Ordering::SeqCst) + 1;
    let tx = tx.clone();
    let busy = busy.clone();
    let gen = gen.clone();
    std::thread::spawn(move || {
        let _guard = BusyGuard {
            busy: busy.clone(),
            gen: gen.clone(),
            my,
        };
        if gen.load(Ordering::SeqCst) != my {
            return;
        }
        let w = weather::fetch_weather(&cfg, force, &|| gen.load(Ordering::SeqCst) != my);
        if gen.load(Ordering::SeqCst) != my {
            return;
        }
        match w {
            Some(d) => {
                let _ = tx.send(Msg::Weather(Some(d)));
            }
            // 配置变更导致的失败：清空旧数据；普通刷新失败：保留旧数据并标记
            None => {
                if clear_on_fail {
                    let _ = tx.send(Msg::Weather(None));
                } else {
                    let _ = tx.send(Msg::WeatherErr);
                }
            }
        }
    });
}

fn spawn_ha_ws(tx: glib::Sender<Msg>, gen: Arc<std::sync::atomic::AtomicU64>, cfg: config::HaCfg) {
    let my = gen.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let tx_state = tx.clone();
        let tx_conn = tx.clone();
        let tx_err = tx.clone();
        ha_api::subscribe_states(
            &cfg,
            &gen,
            my,
            &mut |entity| {
                let _ = tx_state.send(Msg::HaEntityUpdate(entity));
            },
            &mut || {
                let _ = tx_conn.send(Msg::HaWsConnected);
            },
            &mut |err| {
                eprintln!("[ha] WebSocket：{err}");
                let _ = tx_err.send(Msg::HaWsDisconnected);
            },
        );
    });
}

fn socket_stats_targets(s: &State) -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    for tile in &s.ha.layout.tiles {
        if let Some(ha::DeviceState::Socket(sock)) = s.ha.states.get(&tile.id) {
            if let Some(pid) = &sock.power_entity {
                out.push((tile.id.clone(), pid.clone(), true));
            } else if let Some(eid) = &sock.energy_entity {
                out.push((tile.id.clone(), eid.clone(), false));
            }
        }
    }
    out
}

fn request_socket_stats(
    tx: &glib::Sender<Msg>,
    busy: &Arc<AtomicBool>,
    cfg: config::HaCfg,
    targets: Vec<(String, String, bool)>,
) {
    if targets.is_empty() || busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let tx = tx.clone();
    let busy = busy.clone();
    std::thread::spawn(move || {
        let out = ha_api::fetch_socket_energy_batch(&cfg, &targets);
        busy.store(false, Ordering::SeqCst);
        let _ = tx.send(Msg::HaSocketStats(out));
    });
}

fn request_ha_states(
    tx: &glib::Sender<Msg>,
    busy: &Arc<AtomicBool>,
    gen: &Arc<std::sync::atomic::AtomicU64>,
    cfg: config::HaCfg,
    force: bool,
) {
    if !ha_api::configured(&cfg) {
        gen.fetch_add(1, Ordering::SeqCst);
        busy.store(false, Ordering::SeqCst);
        return;
    }
    if !force && busy.swap(true, Ordering::SeqCst) {
        return;
    }
    busy.store(true, Ordering::SeqCst);
    let my = gen.fetch_add(1, Ordering::SeqCst) + 1;
    let tx = tx.clone();
    let busy = busy.clone();
    let gen = gen.clone();
    std::thread::spawn(move || {
        let _guard = BusyGuard {
            busy: busy.clone(),
            gen: gen.clone(),
            my,
        };
        if gen.load(Ordering::SeqCst) != my {
            return;
        }
        let res = ha_api::fetch_states(&cfg);
        if gen.load(Ordering::SeqCst) != my {
            return;
        }
        let _ = tx.send(Msg::HaStates(res));
    });
}

fn request_time_sync(tx: &glib::Sender<Msg>, busy: &Arc<AtomicBool>) {
    if busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let tx = tx.clone();
    let busy = busy.clone();
    std::thread::spawn(move || {
        let off = weather::sync_time();
        busy.store(false, Ordering::SeqCst);
        if let Some(ms) = off {
            eprintln!("[time] 校时完成 offset={}ms", ms);
            let _ = tx.send(Msg::Offset(ms));
        }
    });
}

/// 只同步「检查更新」这一项的状态（避免把整份 TrayView 传进来）
fn sync_tray_update(
    handle: &Rc<OnceCell<ksni::blocking::Handle<tray::LifeTray>>>,
    last: &Rc<RefCell<(String, bool, bool)>>,
    label: &str,
    ready: bool,
    busy: bool,
) {
    let cur = (label.to_string(), ready, busy);
    if *last.borrow() == cur {
        return;
    }
    *last.borrow_mut() = cur.clone();
    if let Some(h) = handle.get() {
        h.update(|t| {
            t.update_label = cur.0.clone();
            t.update_ready = cur.1;
            t.update_busy = cur.2;
        });
    }
}

/// 日历区按下（鼠标左键 / 触摸按下共用）：命中日历区返回 true。
fn calendar_press(
    st: &Rc<RefCell<State>>,
    auto_ret: &Rc<RefCell<Option<glib::SourceId>>>,
    g: &render::Geometry,
    x: f64,
    y: f64,
) -> bool {
    let (in_cal, view) = {
        let s = st.borrow();
        let cg = render::cal_geom(g, &s);
        (
            x >= cg.x0 && x <= cg.x0 + cg.cal_w && y >= cg.cal_y && y <= cg.cal_y + cg.total_h,
            s.view,
        )
    };
    if !in_cal {
        return false;
    }
    let mut s = st.borrow_mut();
    // 松手后的缓动动画还没结束：忽略这次按下，不抢动画
    if s.cal_drag.as_ref().is_some_and(|d| d.settle.is_some()) {
        return true;
    }
    // 开始新的日历交互：先拆掉旧的自动回归定时器，结束后再按新状态重排
    cancel_auto_return(auto_ret);
    s.cal_drag = Some(CalDrag {
        start_x: x,
        start_y: y,
        dx: 0.0,
        dy: 0.0,
        active: false,
        cancelled: false,
        prev_ym: shift_month(view, -1),
        next_ym: shift_month(view, 1),
        prev: None,
        next: None,
        settle: None,
    });
    true
}

/// 指针/触摸移动（拖动跟随）：有按下中的日历交互返回 true。
fn calendar_motion(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    g: &render::Geometry,
    x: f64,
    y: f64,
) -> bool {
    let (slop, cal_rect) = {
        let s = st.borrow();
        let cg = render::cal_geom(g, &s);
        (
            (CAL_DRAG_SLOP_U * g.u).max(6.0),
            (cg.x0, cg.cal_y, cg.cal_w, cg.total_h),
        )
    };
    let mut s = st.borrow_mut();
    if s.cal_drag.as_ref().is_some_and(|d| d.settle.is_some()) {
        return true;
    }
    let Some(mut d) = s.cal_drag.take() else {
        return false;
    };
    let dx = x - d.start_x;
    let dy = y - d.start_y;
    let old_active = d.active;
    let old_dx = d.dx;
    let old_cancelled = d.cancelled;
    let mut activated = false;
    if !d.active {
        if dx.abs() >= slop && dx.abs() > dy.abs() * 1.2 {
            // 横向意图明确：进入拖动状态
            d.active = true;
            activated = true;
            d.dx = dx.clamp(-cal_rect.2, cal_rect.2);
            d.dy = dy;
        } else if dx.abs() >= slop || dy.abs() >= slop {
            // 竖向或其他方向移动过多：取消点按选中
            d.cancelled = true;
        }
    } else {
        // 跟手：偏移限制在一页内；拖回原点则 dx = 0，松手不切月
        d.dx = dx.clamp(-cal_rect.2, cal_rect.2);
        d.dy = dy;
    }
    if activated {
        s.selected = None;
        let (ty, tm, td) = s.date;
        d.prev = Some(calendar::build_view(d.prev_ym.0, d.prev_ym.1, ty, tm, td));
        d.next = Some(calendar::build_view(d.next_ym.0, d.next_ym.1, ty, tm, td));
    }
    let moved = d.active != old_active || d.dx != old_dx || d.cancelled != old_cancelled;
    let dragging = d.active;
    s.cal_drag = Some(d);
    drop(s);
    if moved && (dragging || activated) {
        area.queue_draw_area(
            (cal_rect.0 - 1.0) as i32,
            (cal_rect.1 - 1.0) as i32,
            (cal_rect.2 + 2.0).ceil() as i32,
            (cal_rect.3 + 2.0).ceil() as i32,
        );
    }
    true
}

/// 缓动结束后的统一结算：清拖动、按需切月、重算动画并重绘整幅、重排回归定时器。
fn finish_cal_settle(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    auto_ret: &Rc<RefCell<Option<glib::SourceId>>>,
    g: &render::Geometry,
    se: CalSettle,
) {
    let mut s = st.borrow_mut();
    s.cal_drag = None;
    if let Some(ym) = se.commit {
        switch_view_month(&mut s, ym);
    }
    s.selected = None;
    s.needs_anim = render::needs_anim(g, &s);
    drop(s);
    area.queue_draw();
    schedule_auto_return(auto_ret, st.clone(), area.clone());
}

/// 启动缓动归位/滑页动画（松手与触摸取消共用）。
fn begin_cal_settle(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    auto_ret: &Rc<RefCell<Option<glib::SourceId>>>,
    mut d: CalDrag,
    se: CalSettle,
    g: &render::Geometry,
) {
    if (se.target - se.from).abs() < 0.5 {
        // 已经贴在目标位置：无需动画，直接结算
        finish_cal_settle(st, area, auto_ret, g, se);
        return;
    }
    d.settle = Some(se);
    st.borrow_mut().cal_drag = Some(d);
    // 16ms 逐帧推进 ease-out 缓动；结束后再真正切月/清状态并重绘整幅
    let st_t = st.clone();
    let area_t = area.clone();
    let auto_ret_t = auto_ret.clone();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let alloc = area_t.allocation();
        let g = render::geometry(alloc.width(), alloc.height());
        let mut s = st_t.borrow_mut();
        let Some(se) = s.cal_drag.as_ref().and_then(|d| d.settle) else {
            // 缓动被跨天等清理掉：仍按当前浏览月重排回归定时器
            drop(s);
            schedule_auto_return(&auto_ret_t, st_t.clone(), area_t.clone());
            return glib::ControlFlow::Break;
        };
        let t = (se.start.elapsed().as_secs_f64() * 1000.0 / se.duration_ms).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let dx = se.from + (se.target - se.from) * eased;
        if t >= 1.0 {
            s.cal_drag = None;
            if let Some(ym) = se.commit {
                switch_view_month(&mut s, ym);
            }
            s.selected = None;
            s.needs_anim = render::needs_anim(&g, &s);
            drop(s);
            area_t.queue_draw();
            schedule_auto_return(&auto_ret_t, st_t.clone(), area_t.clone());
            return glib::ControlFlow::Break;
        }
        if let Some(d) = s.cal_drag.as_mut() {
            d.dx = dx;
        }
        let cg = render::cal_geom(&g, &s);
        drop(s);
        area_t.queue_draw_area(
            (cg.x0 - 1.0) as i32,
            (cg.cal_y - 1.0) as i32,
            (cg.cal_w + 2.0).ceil() as i32,
            (cg.total_h + 2.0).ceil() as i32,
        );
        glib::ControlFlow::Continue
    });
}

/// 指针/触摸抬起：拖过阈值才切月；未激活视为点击选中。
fn calendar_release(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    auto_ret: &Rc<RefCell<Option<glib::SourceId>>>,
    g: &render::Geometry,
) -> bool {
    let mut s = st.borrow_mut();
    if s.cal_drag.is_none() {
        return false;
    }
    // 缓动动画进行中，忽略多余的 release
    if s.cal_drag.as_ref().is_some_and(|d| d.settle.is_some()) {
        return true;
    }
    let Some(d) = s.cal_drag.take() else {
        return false;
    };
    if d.active {
        let cg = render::cal_geom(g, &s);
        let threshold = cg.cal_w * CAL_DRAG_COMMIT_FRAC;
        let (target_dx, commit) = if d.dx >= threshold {
            (cg.cal_w, Some(d.prev_ym))
        } else if d.dx <= -threshold {
            (-cg.cal_w, Some(d.next_ym))
        } else {
            (0.0, None)
        };
        let se = CalSettle {
            from: d.dx,
            target: target_dx,
            commit,
            start: Instant::now(),
            duration_ms: CAL_DRAG_SETTLE_MS,
        };
        drop(s);
        begin_cal_settle(st, area, auto_ret, d, se, g);
        return true;
    }
    if !d.cancelled {
        // 点按：在按下位置选格子高亮 30s
        let hit = render::cell_at(g, d.start_x, d.start_y, &s);
        if let Some(key) = hit {
            s.selected = Some(key);
            s.selected_until = Instant::now() + Duration::from_secs(30);
            drop(s);
            area.queue_draw();
        } else {
            drop(s);
        }
    } else {
        drop(s);
    }
    schedule_auto_return(auto_ret, st.clone(), area.clone());
    true
}

/// 触摸被系统取消：不当作点击、不提交切月；拖动的偏移缓动回原月。
fn calendar_cancel(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    auto_ret: &Rc<RefCell<Option<glib::SourceId>>>,
    g: &render::Geometry,
) {
    let mut s = st.borrow_mut();
    if s.cal_drag.is_none() || s.cal_drag.as_ref().is_some_and(|d| d.settle.is_some()) {
        return;
    }
    let Some(d) = s.cal_drag.take() else {
        return;
    };
    if d.active {
        let se = CalSettle {
            from: d.dx,
            target: 0.0,
            commit: None,
            start: Instant::now(),
            duration_ms: CAL_DRAG_SETTLE_MS,
        };
        drop(s);
        begin_cal_settle(st, area, auto_ret, d, se, g);
    } else {
        drop(s);
        schedule_auto_return(auto_ret, st.clone(), area.clone());
    }
}

fn queue_ha_redraw(area: &gtk::DrawingArea, w: i32, h: i32, g: &render::Geometry) {
    let _ = w;
    let strip_top = g.ry + g.rh;
    area.queue_draw_area(
        (g.rx - 1.0) as i32,
        (strip_top - 1.0) as i32,
        (g.rw + 2.0).ceil() as i32,
        (h as f64 - strip_top + 2.0).ceil() as i32,
    );
}

fn ha_press(st: &Rc<RefCell<State>>, w: i32, h: i32, g: &render::Geometry, x: f64, y: f64) -> bool {
    let Some(hg) = ha_ui::geom(w, h, g) else {
        return false;
    };
    if x < g.rx || x > g.rx + g.rw || y < hg.strip_y || y > h as f64 {
        return false;
    }
    let mut s = st.borrow_mut();
    if s.ha.slide.is_some() {
        return false;
    }
    let hit = ha_ui::hit_test(w, h, g, &s.ha, x, y);
    s.ha.pointer = Some(ha::Pointer {
        start_x: x,
        start_y: y,
        dx: 0.0,
        dy: 0.0,
        active: false,
        cancelled: false,
        hit,
    });
    true
}

fn ha_motion(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    w: i32,
    h: i32,
    g: &render::Geometry,
    x: f64,
    y: f64,
) -> bool {
    let mut s = st.borrow_mut();
    if s.ha.slide.is_some() {
        return false;
    }
    let Some(mut p) = s.ha.pointer.take() else {
        return false;
    };
    let Some(hg) = ha_ui::geom(w, h, g) else {
        s.ha.pointer = Some(p);
        return false;
    };
    let dx = x - p.start_x;
    let dy = y - p.start_y;
    let slop = (0.7 * g.u).max(6.0);
    let old_dx = p.dx;
    let old_active = p.active;
    if !p.active {
        if s.ha.detail_socket.is_none() && dx.abs() >= slop && dx.abs() > dy.abs() * 1.2 {
            p.active = true;
            p.hit = None;
        } else if dx.abs() >= slop || dy.abs() >= slop {
            p.cancelled = true;
            p.hit = None;
        }
    }
    if p.active {
        let mut d = dx;
        let can_prev = s.ha.page > 0;
        let can_next = s.ha.page + 1 < s.ha.page_count();
        if d > 0.0 && !can_prev {
            d = (d * 0.25).min(hg.page_w * 0.18);
        }
        if d < 0.0 && !can_next {
            d = (d * 0.25).max(-hg.page_w * 0.18);
        }
        p.dx = d.clamp(-hg.page_w, hg.page_w);
        p.dy = dy;
    }
    let changed = p.active != old_active || p.dx != old_dx;
    s.ha.pointer = Some(p);
    drop(s);
    if changed {
        queue_ha_redraw(area, w, h, g);
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn start_ha_slide(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    w: i32,
    h: i32,
    g: &render::Geometry,
    from: f64,
    target: f64,
    target_page: Option<usize>,
) {
    if (target - from).abs() < 0.5 {
        let mut s = st.borrow_mut();
        s.ha.slide = None;
        if let Some(p) = target_page {
            let pc = s.ha.page_count();
            s.ha.page = p.min(pc - 1);
        }
        drop(s);
        queue_ha_redraw(area, w, h, g);
        return;
    }
    let start = Instant::now();
    {
        let mut s = st.borrow_mut();
        s.ha.slide = Some(ha::Slide {
            from,
            target,
            target_page,
            start,
            duration_ms: 220.0,
        });
    }
    queue_ha_redraw(area, w, h, g);
    let st_t = st.clone();
    let area_t = area.clone();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let alloc = area_t.allocation();
        let (w, h) = (alloc.width(), alloc.height());
        let g = render::geometry(w, h);
        let mut s = st_t.borrow_mut();
        let Some(sl) = s.ha.slide else {
            return glib::ControlFlow::Break;
        };
        if sl.start != start {
            return glib::ControlFlow::Break;
        }
        let done = sl.start.elapsed().as_secs_f64() * 1000.0 >= sl.duration_ms;
        if done {
            s.ha.slide = None;
            if let Some(p) = sl.target_page {
                let pc = s.ha.page_count();
                s.ha.page = p.min(pc - 1);
            }
            drop(s);
            queue_ha_redraw(&area_t, w, h, &g);
            return glib::ControlFlow::Break;
        }
        drop(s);
        queue_ha_redraw(&area_t, w, h, &g);
        glib::ControlFlow::Continue
    });
}

fn ha_release(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    w: i32,
    h: i32,
    g: &render::Geometry,
) -> bool {
    let mut s = st.borrow_mut();
    let Some(p) = s.ha.pointer.take() else {
        return false;
    };
    if s.ha.slide.is_some() {
        return true;
    }
    if p.active {
        let Some(hg) = ha_ui::geom(w, h, g) else {
            return true;
        };
        let threshold = hg.page_w * 0.12;
        let target_page = if p.dx <= -threshold && s.ha.page + 1 < s.ha.page_count() {
            Some(s.ha.page + 1)
        } else if p.dx >= threshold && s.ha.page > 0 {
            Some(s.ha.page - 1)
        } else {
            None
        };
        let target_dx = match target_page {
            Some(t) if t > s.ha.page => -hg.page_w,
            Some(_) => hg.page_w,
            None => 0.0,
        };
        let from = p.dx;
        drop(s);
        start_ha_slide(st, area, w, h, g, from, target_dx, target_page);
        return true;
    }
    let action = if p.cancelled { None } else { p.hit };
    drop(s);
    if let Some(act) = action {
        execute_ha_action(st, area, w, h, g, act);
    }
    true
}

fn execute_ha_action(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    w: i32,
    h: i32,
    g: &render::Geometry,
    act: ha::Action,
) {
    let mut flash = None;
    let mut control: Option<(config::HaCfg, String, String, serde_json::Value)> = None;
    {
        let mut s = st.borrow_mut();
        let handled = match act {
            ha::Action::HumPower(idx)
            | ha::Action::HumTargetDec(idx)
            | ha::Action::HumTargetInc(idx)
            | ha::Action::HumMode(idx, _)
            | ha::Action::HumSelfClean(idx) => {
                let mut h_control = None;
                let mut bound = false;
                if let Some(tile) = s.ha.layout.tiles.get(idx) {
                    if let Some(eid) = tile.entity_id.as_deref() {
                        bound = true;
                        if let Some(ha::DeviceState::Humidifier(hum)) = s.ha.states.get(&tile.id) {
                            let cfg = s.ha_cfg.clone();
                            match act {
                                ha::Action::HumPower(_) => {
                                    let svc = if hum.on { "turn_off" } else { "turn_on" };
                                    h_control = Some((
                                        cfg,
                                        "humidifier".into(),
                                        svc.into(),
                                        serde_json::json!({ "entity_id": eid }),
                                    ));
                                }
                                ha::Action::HumTargetDec(_) | ha::Action::HumTargetInc(_) => {
                                    if let Some(cur) = hum.target_rh {
                                        let step = if matches!(act, ha::Action::HumTargetInc(_)) {
                                            5
                                        } else {
                                            -5
                                        };
                                        let min = hum.min_humidity.unwrap_or(30);
                                        let max = hum.max_humidity.unwrap_or(80);
                                        let next = (cur + step).clamp(min, max);
                                        if next != cur {
                                            h_control = Some((
                                                cfg,
                                                "humidifier".into(),
                                                "set_humidity".into(),
                                                serde_json::json!({
                                                    "entity_id": eid,
                                                    "humidity": next
                                                }),
                                            ));
                                        }
                                    }
                                }
                                ha::Action::HumMode(_, i) => {
                                    if let Some(mode) = ha::HumMode::ALL.get(i) {
                                        if hum.mode != Some(*mode) {
                                            let value = ha_api::humidifier_mode_value(hum, *mode);
                                            h_control = Some((
                                                cfg,
                                                "humidifier".into(),
                                                "set_mode".into(),
                                                serde_json::json!({
                                                    "entity_id": eid,
                                                    "mode": value
                                                }),
                                            ));
                                        }
                                    }
                                }
                                ha::Action::HumSelfClean(_) => {
                                    let cleaning = hum.self_clean.as_deref().is_some_and(|v| {
                                        v.to_ascii_lowercase().contains("progress")
                                    });
                                    let target = if cleaning {
                                        hum.self_clean_stop_entity.clone()
                                    } else {
                                        hum.self_clean_start_entity.clone()
                                    };
                                    if let Some(entity) = target {
                                        h_control = Some((
                                            cfg,
                                            "button".into(),
                                            "press".into(),
                                            serde_json::json!({ "entity_id": entity }),
                                        ));
                                    } else {
                                        eprintln!("[ha] 未找到可用的自清洁按钮实体");
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                control = h_control;
                bound
            }
            ha::Action::AcPower(idx)
            | ha::Action::AcTempDec(idx)
            | ha::Action::AcTempInc(idx)
            | ha::Action::AcMode(idx, _)
            | ha::Action::AcFanStep(idx, _)
            | ha::Action::AcFanAuto(idx) => {
                let mut a_control = None;
                let mut bound = false;
                if let Some(tile) = s.ha.layout.tiles.get(idx) {
                    if let Some(eid) = tile.entity_id.as_deref() {
                        bound = true;
                        if let Some(ha::DeviceState::Ac(ac)) = s.ha.states.get(&tile.id) {
                            let cfg = s.ha_cfg.clone();
                            match act {
                                ha::Action::AcPower(_) => {
                                    let svc = if ac.on { "turn_off" } else { "turn_on" };
                                    a_control = Some((
                                        cfg,
                                        "climate".into(),
                                        svc.into(),
                                        serde_json::json!({ "entity_id": eid }),
                                    ));
                                }
                                ha::Action::AcTempDec(_) | ha::Action::AcTempInc(_) => {
                                    if ac.on
                                        && ac.mode != Some(ha::AcMode::Fan)
                                        && ac.target.is_some()
                                    {
                                        let cur = ac.target.unwrap_or(26.0);
                                        let step = ac.temp_step.unwrap_or(1.0).max(0.1);
                                        let min = ac.min_temp.unwrap_or(16.0);
                                        let max = ac.max_temp.unwrap_or(30.0);
                                        let dir = if matches!(act, ha::Action::AcTempInc(_)) {
                                            1.0
                                        } else {
                                            -1.0
                                        };
                                        let raw = (cur + dir * step).clamp(min, max);
                                        let k = ((raw - min) / step).round();
                                        let next = ((min + k * step).clamp(min, max) * 10.0)
                                            .round()
                                            / 10.0;
                                        if (next - cur).abs() > 1e-6 {
                                            a_control = Some((
                                                cfg,
                                                "climate".into(),
                                                "set_temperature".into(),
                                                serde_json::json!({
                                                    "entity_id": eid,
                                                    "temperature": next
                                                }),
                                            ));
                                        }
                                    }
                                }
                                ha::Action::AcMode(_, i) => {
                                    if let Some(mode) = ha::AcMode::ALL.get(i) {
                                        if ac.mode != Some(*mode) {
                                            let value = ha_api::ac_mode_value(*mode);
                                            a_control = Some((
                                                cfg,
                                                "climate".into(),
                                                "set_hvac_mode".into(),
                                                serde_json::json!({
                                                    "entity_id": eid,
                                                    "hvac_mode": value
                                                }),
                                            ));
                                        }
                                    }
                                }
                                ha::Action::AcFanStep(_, delta) => {
                                    let next = match ac.fan {
                                        Some(f) => Some(f.step(delta)),
                                        None => Some(if delta >= 0 {
                                            ha::FanSpeed::Level(1)
                                        } else {
                                            ha::FanSpeed::Level(7)
                                        }),
                                    };
                                    if let Some(next) = next {
                                        if ac.fan != Some(next) {
                                            let value = ha_api::ac_fan_value(ac, next);
                                            a_control = Some((
                                                cfg,
                                                "climate".into(),
                                                "set_fan_mode".into(),
                                                serde_json::json!({
                                                    "entity_id": eid,
                                                    "fan_mode": value
                                                }),
                                            ));
                                        }
                                    }
                                }
                                ha::Action::AcFanAuto(_) if ac.fan != Some(ha::FanSpeed::Auto) => {
                                    let value = ha_api::ac_fan_value(ac, ha::FanSpeed::Auto);
                                    a_control = Some((
                                        cfg,
                                        "climate".into(),
                                        "set_fan_mode".into(),
                                        serde_json::json!({
                                            "entity_id": eid,
                                            "fan_mode": value
                                        }),
                                    ));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                control = a_control;
                bound
            }
            ha::Action::SocketToggle(idx) => {
                let mut s_control = None;
                let mut bound = false;
                if let Some(tile) = s.ha.layout.tiles.get(idx) {
                    if let Some(eid) = tile.entity_id.as_deref() {
                        bound = true;
                        if let Some(ha::DeviceState::Socket(sock)) = s.ha.states.get(&tile.id) {
                            if !sock.locked {
                                let svc = if sock.on { "turn_off" } else { "turn_on" };
                                s_control = Some((
                                    s.ha_cfg.clone(),
                                    "switch".into(),
                                    svc.into(),
                                    serde_json::json!({ "entity_id": eid }),
                                ));
                            }
                        }
                    }
                }
                control = s_control;
                bound
            }
            _ => false,
        };
        if !handled {
            s.ha.apply(act);
            flash = s.ha.scene_flash;
        }
    }
    if let Some((cfg, domain, service, data)) = control {
        if let Some(tx) = st.borrow().ha_tx.clone() {
            std::thread::spawn(move || {
                let res = ha_api::call_service(&cfg, &domain, &service, data);
                let _ = tx.send(Msg::HaActionDone(res));
            });
        }
    }
    queue_ha_redraw(area, w, h, g);
    if let ha::Action::Scene(idx) = act {
        if let Some((i, start)) = flash {
            if i == idx {
                let st2 = st.clone();
                let area2 = area.clone();
                glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                    let mut s = st2.borrow_mut();
                    if s.ha
                        .scene_flash
                        .is_some_and(|(i, t)| i == idx && t == start)
                    {
                        s.ha.scene_flash = None;
                        drop(s);
                        let alloc = area2.allocation();
                        let (w, h) = (alloc.width(), alloc.height());
                        let g = render::geometry(w, h);
                        queue_ha_redraw(&area2, w, h, &g);
                    }
                });
            }
        }
    }
}

fn ha_cancel(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    w: i32,
    h: i32,
    g: &render::Geometry,
) {
    let mut s = st.borrow_mut();
    let Some(p) = s.ha.pointer.take() else {
        return;
    };
    if p.active {
        drop(s);
        start_ha_slide(st, area, w, h, g, p.dx, 0.0, None);
    } else {
        drop(s);
    }
}

/// 切换正在浏览的月份并重建月历（保留真实今天信息）
fn switch_view_month(s: &mut State, ym: (i32, i32)) {
    let (ty, tm, td) = s.date;
    s.view = ym;
    s.month = calendar::build_view(ym.0, ym.1, ty, tm, td);
    s.selected = None;
}

/// 取消未触发的自动回归当前月定时器（先 remove 掉旧 source，频繁拖动不堆积）
fn cancel_auto_return(slot: &Rc<RefCell<Option<glib::SourceId>>>) {
    if let Some(id) = slot.borrow_mut().take() {
        id.remove();
    }
}

/// （重新）排程自动回归当前月：若已经浏览当前月则不排程并取消旧定时器。
/// 每次拖动/点按日历结束时调用，旧的 GLib Source 会先被销毁再建新的。
fn schedule_auto_return(
    slot: &Rc<RefCell<Option<glib::SourceId>>>,
    st: Rc<RefCell<State>>,
    area: gtk::DrawingArea,
) {
    cancel_auto_return(slot);
    {
        let s = st.borrow();
        let (ty, tm, _) = s.date;
        if s.view == (ty, tm) || s.cal_drag.is_some() {
            return;
        }
    }
    let slot2 = slot.clone();
    let id = glib::timeout_add_seconds_local(CAL_AUTO_RETURN_SECS, move || {
        // 先清槽：本 source 自动销毁后不应留着旧 id 让下次误 remove
        slot2.borrow_mut().take();
        let alloc = area.allocation();
        let g = render::geometry(alloc.width(), alloc.height());
        let mut s = st.borrow_mut();
        // 定时器到点时若正好又在拖动/缓动，不打断，由那次交互结束重新排程
        if s.cal_drag.is_some() {
            return glib::ControlFlow::Break;
        }
        let (ty, tm, _) = s.date;
        if s.view != (ty, tm) {
            switch_view_month(&mut s, (ty, tm));
            s.needs_anim = render::needs_anim(&g, &s);
            drop(s);
            area.queue_draw();
        }
        glib::ControlFlow::Break
    });
    *slot.borrow_mut() = Some(id);
}

fn tick(
    st: &Rc<RefCell<State>>,
    area: &gtk::DrawingArea,
    tray_h: &Rc<OnceCell<ksni::blocking::Handle<tray::LifeTray>>>,
    tray_last: &Rc<Cell<TrayPrefs>>,
    fs: &Rc<Cell<bool>>,
) {
    let mut s = st.borrow_mut();
    let dt = now_local(s.offset_ms);
    let (y, mo, d) = (dt.year(), dt.month(), dt.day_of_month());
    let (hh, mi, ss) = (dt.hour(), dt.minute(), dt.second());
    s.clock = format!("{:02}:{:02}:{:02}", hh, mi, ss);

    // 跨天重建日历：按日期变化判断，避免休眠/校时跳秒错过 00:00:00 后不再更新。
    // - 原本就在当前月：跟随跳到新的当前月（含跨月 1 号自动翻页）
    // - 正在浏览其他月：保留浏览月，只更新真实今天标记与今日信息
    if s.date != (y, mo, d) {
        let was_current = s.view == (s.date.0, s.date.1);
        s.date = (y, mo, d);
        if was_current {
            s.view = (y, mo);
            s.month = calendar::build_view(y, mo, y, mo, d);
        } else {
            s.month = calendar::build_view(s.view.0, s.view.1, y, mo, d);
        }
        // 跨天瞬间若正在拖动，丢弃这次拖动（旧相邻月快照已不含新的今日标记）
        s.cal_drag = None;
    }

    // 主题：6:00-20:00 亮色
    let desired: i8 = if (6..20).contains(&hh) { 0 } else { 1 };
    let want_dark = desired == 1;
    if !s.manual {
        if s.theme_dark != want_dark {
            s.theme_dark = want_dark;
            save_theme(&s);
        }
    } else if desired != s.prev_auto {
        s.manual = false;
        s.theme_dark = want_dark;
        save_theme(&s);
    }
    s.prev_auto = desired;

    // 主题自动切换：按设定间隔循环轮换 10 套配色
    if s.theme_auto
        && s.theme_auto_since.elapsed()
            >= Duration::from_secs(s.theme_interval_secs.clamp(5, 86400))
    {
        s.theme = theme::next(s.theme);
        s.theme_auto_since = Instant::now();
        save_theme(&s);
    }

    if s.selected.is_some() && Instant::now() >= s.selected_until {
        s.selected = None;
    }

    // 是否有超宽文字需要滚动（决定动画定时器是否干活）
    let alloc = area.allocation();
    let g = render::geometry(alloc.width(), alloc.height());
    s.needs_anim = render::needs_anim(&g, &s);

    let prefs = TrayPrefs::of(&s, fs.get());
    let needs_anim = s.needs_anim;
    drop(s);
    if std::env::var_os("LIFE_DEBUG").is_some() {
        let a = area.allocation();
        eprintln!(
            "[dbg] mapped={} visible={} alloc={}x{} fs={} anim={}",
            area.is_mapped(),
            area.is_visible(),
            a.width(),
            a.height(),
            fs.get(),
            needs_anim
        );
    }
    sync_tray(tray_h, tray_last, prefs);
    if area.is_mapped() {
        area.queue_draw();
    }
}

/// 每次都按「距下一个整秒还有多少毫秒」重新排程，避免累积漂移
fn schedule_tick(
    st: Rc<RefCell<State>>,
    area: gtk::DrawingArea,
    tray_h: Rc<OnceCell<ksni::blocking::Handle<tray::LifeTray>>>,
    tray_last: Rc<Cell<TrayPrefs>>,
    fs: Rc<Cell<bool>>,
) {
    let delay = (1000 - weather::now_ms() % 1000).clamp(1, 1000) as u64;
    glib::timeout_add_local(Duration::from_millis(delay), move || {
        tick(&st, &area, &tray_h, &tray_last, &fs);
        schedule_tick(
            st.clone(),
            area.clone(),
            tray_h.clone(),
            tray_last.clone(),
            fs.clone(),
        );
        glib::ControlFlow::Break
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // 只打印版本并退出：更新器的自检依赖这个路径（不连网、不开窗口）
    // 命令行直接检查并更新（便于脚本化与测试）
    if args.iter().any(|a| a == "--check-update") {
        let cur = update::current_version();
        println!("当前版本 {cur}");
        match update::latest_release() {
            Ok(rel) => {
                if !update::is_newer(&rel.version, &cur) {
                    println!("已是最新（{}）", rel.version);
                    return;
                }
                println!("发现 {}（{} 字节），开始下载", rel.version, rel.size);
                match update::download_and_apply(&rel) {
                    Ok(p) => println!("更新完成：{}", p.display()),
                    Err(e) => {
                        eprintln!("更新失败：{e}");
                        std::process::exit(1);
                    }
                }
            }
            Err(e) => {
                eprintln!("检查失败：{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("life-panel {}", update::current_version());
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--dump-year") {
        let year = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(2026);
        dump_year(year);
        return;
    }
    if args.iter().any(|a| a == "--dump-json") {
        dump_json();
        return;
    }
    if args.iter().any(|a| a == "--dump") {
        dump();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--shot") {
        let path = args
            .get(i + 1)
            .cloned()
            .unwrap_or_else(|| "/tmp/shot.png".into());
        let w = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(1600);
        let h = args.get(i + 3).and_then(|s| s.parse().ok()).unwrap_or(900);
        let dark = args.iter().any(|a| a == "--dark");
        shot(&path, w, h, dark, !args.iter().any(|a| a == "--nodata"));
        return;
    }
    install_icons_font();
    if gtk::init().is_err() {
        eprintln!("gtk init failed");
        return;
    }

    eprintln!("[boot] life-panel {}", update::current_version());
    let st = Rc::new(RefCell::new(make_state()));
    // 强制天气特效（测试/截图用）：--effect rain|snow|sleet
    if let Some(kind) = effect_arg(&args) {
        let mut s = st.borrow_mut();
        s.effect.set_kind(kind);
        s.effect_force = true;
    }

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Life Dashboard");
    // 默认非全屏窗口用 4:3，便于在窗口模式看到底部智能家居区（完整 16:9 面板 + 下方区域）
    window.set_default_size(1280, 960);
    // 托盘可用时，关窗 = 收进托盘（进程继续跑）；没有托盘才真正退出
    let tray_ok = Rc::new(Cell::new(false));
    {
        let tray_ok2 = tray_ok.clone();
        window.connect_delete_event(move |w, _| {
            if tray_ok2.get() {
                w.hide();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.connect_destroy(|_| {
        // 仅退出当前进程；systemd 托管的 Restart=always 会在异常/意外销毁后自动拉起。
        // 真正的「退出面板」由托盘 TrayCmd::Quit 显式 stop 服务。
        gtk::main_quit();
    });

    let area = gtk::DrawingArea::new();
    area.set_can_focus(true);
    area.add_events(
        gdk::EventMask::BUTTON_PRESS_MASK
            | gdk::EventMask::BUTTON_MOTION_MASK
            | gdk::EventMask::POINTER_MOTION_MASK
            | gdk::EventMask::LEAVE_NOTIFY_MASK
            | gdk::EventMask::BUTTON_RELEASE_MASK
            | gdk::EventMask::TOUCH_MASK
            | gdk::EventMask::KEY_PRESS_MASK,
    );

    // 数据通道要早于设置浮层建立（保存回调需要发送 Msg::Config）
    #[allow(deprecated)] // glib 的 async-channel 迁移会引入额外依赖，这里保持同步 channel
    let (tx, rx) = glib::MainContext::channel::<Msg>(glib::Priority::default());
    st.borrow_mut().ha_tx = Some(tx.clone());

    window.add(&area);

    let start_full = if args.iter().any(|a| a == "--windowed") {
        false
    } else if args.iter().any(|a| a == "--full") {
        true
    } else {
        load_startup_full().unwrap_or(false)
    };
    let fs = Rc::new(Cell::new(start_full));

    // 全屏闲置 3 秒后隐藏鼠标指针，鼠标移动/按键时恢复
    let cursor_last_activity = Rc::new(Cell::new(Instant::now()));
    let cursor_hidden = Rc::new(Cell::new(false));
    let blank_cursor = gdk::Display::default()
        .and_then(|d| gdk::Cursor::for_display(&d, gdk::CursorType::BlankCursor));
    {
        let area_show = area.clone();
        let last = cursor_last_activity.clone();
        let hidden = cursor_hidden.clone();
        let show: Rc<dyn Fn()> = Rc::new(move || {
            last.set(Instant::now());
            if hidden.replace(false) {
                if let Some(w) = area_show.window() {
                    w.set_cursor(None);
                }
            }
        });
        {
            let show = show.clone();
            area.connect_motion_notify_event(move |_, _| {
                show();
                glib::Propagation::Proceed
            });
        }
        // 单击/松手也视为活动（连接顺序先于后面的业务事件处理器）
        let show_p = show.clone();
        area.connect_button_press_event(move |_, _| {
            show_p();
            glib::Propagation::Proceed
        });
        let show_r = show.clone();
        area.connect_button_release_event(move |_, _| {
            show_r();
            glib::Propagation::Proceed
        });
    }
    {
        let fs = fs.clone();
        let area = area.clone();
        let last = cursor_last_activity.clone();
        let hidden = cursor_hidden.clone();
        let blank = blank_cursor.clone();
        let was_full = Rc::new(Cell::new(false));
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let full = fs.get();
            if full != was_full.get() {
                was_full.set(full);
                last.set(Instant::now());
                if !full && hidden.replace(false) {
                    if let Some(w) = area.window() {
                        w.set_cursor(None);
                    }
                }
            }
            if full && last.get().elapsed() >= Duration::from_secs(3) {
                if !hidden.replace(true) {
                    if let Some(w) = area.window() {
                        w.set_cursor(blank.as_ref());
                    }
                }
            } else if !full {
                if let Some(w) = area.window() {
                    w.set_cursor(None);
                }
                hidden.set(false);
            }
            glib::ControlFlow::Continue
        });
    }

    // 设置 = 独立顶层窗口（无 parent / 非模态）。打开前若面板是全屏，先退出全屏，
    // 否则设置窗口可能被全屏面板盖住；关闭时再恢复。
    let was_full = Rc::new(Cell::new(false));
    let settings_open = Rc::new(Cell::new(false));
    let sui = {
        let tx_s = tx.clone();
        let win_p = window.clone();
        let fs_p = fs.clone();
        let was_p = was_full.clone();
        let open_p = settings_open.clone();
        settings::SettingsUi::new(
            move |cfg| {
                let _ = tx_s.send(Msg::Config(cfg));
            },
            move || {
                open_p.set(false);
                if was_p.replace(false) && !fs_p.get() {
                    enter_fullscreen(&win_p, &fs_p);
                }
            },
        )
    };
    // 智能家居设置 = 独立窗口：右上角温湿度计 + 拖动布局 + 显示开关
    let ha_was_full = Rc::new(Cell::new(false));
    let ha_settings_open = Rc::new(Cell::new(false));
    let ha_sui = {
        let tx_s = tx.clone();
        let win_p = window.clone();
        let fs_p = fs.clone();
        let was_p = ha_was_full.clone();
        let open_p = ha_settings_open.clone();
        ha_settings::HaSettingsUi::new(
            move |layout, cfg| {
                let _ = tx_s.send(Msg::HaSettings(layout, cfg));
            },
            move || {
                open_p.set(false);
                if was_p.replace(false) && !fs_p.get() {
                    enter_fullscreen(&win_p, &fs_p);
                }
            },
        )
    };
    window.show_all();

    // --settings：启动即打开数据源设置（首次配置或排查时用）
    let start_with_settings = args.iter().any(|a| a == "--settings");
    if start_with_settings {
        open_settings(&window, &fs, &was_full, &settings_open, &sui, None);
    }
    // --ha-settings：启动即打开智能家居设置（布局/温湿度计选择预览）
    let start_with_ha_settings = args.iter().any(|a| a == "--ha-settings");
    if start_with_ha_settings {
        let layout = st.borrow().ha.layout.clone();
        open_ha_settings(
            &window,
            &fs,
            &ha_was_full,
            &ha_settings_open,
            &ha_sui,
            &layout,
            None,
        );
    }

    // 延后进全屏：让窗口管理器先记住正常几何；若设置窗口开着则不抢焦点
    if start_full && !start_with_settings && !start_with_ha_settings {
        let w = window.clone();
        let fs0 = fs.clone();
        let open0 = settings_open.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            // fs 的初值就是 start_full，这里不能再用 !fs 判断，否则永远不会真的进全屏
            if !open0.get() {
                enter_fullscreen(&w, &fs0);
            }
        });
    }

    let bd0 = Backdrop::new();
    let bd = Rc::new(RefCell::new(bd0));
    let tray_h: Rc<OnceCell<ksni::blocking::Handle<tray::LifeTray>>> = Rc::new(OnceCell::new());
    let tray_last: Rc<Cell<TrayPrefs>> = Rc::new(Cell::new(TrayPrefs::of(&st.borrow(), fs.get())));
    let upd_last: Rc<RefCell<(String, bool, bool)>> =
        Rc::new(RefCell::new((String::new(), false, false)));

    // ---- 绘制 ----
    {
        let st = st.clone();
        let bd = bd.clone();
        area.connect_draw(move |area, cr| {
            let alloc = area.allocation();
            let guard = st.borrow_mut();
            let mut b = bd.borrow_mut();
            render::draw(cr, alloc.width(), alloc.height(), &guard, &mut b);
            glib::Propagation::Proceed
        });
    }

    // ---- 输入 ----
    {
        let st = st.clone();
        let st_press = st.clone();
        // 翻到其他月份后的自动回归定时器槽：同一时刻最多一个 SourceId
        let auto_ret: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
        let auto_ret_p = auto_ret.clone();
        let window2 = window.clone();
        let fs = fs.clone();
        area.connect_button_press_event(move |area, ev| {
            let (x, y) = ev.position();
            let alloc = area.allocation();
            let (w, h) = (alloc.width(), alloc.height());
            let g = render::geometry(w, h);

            // 悬浮主题切换按钮/下拉优先于时钟全屏热区
            if ev.button() == 1 && theme_menu_press(&st_press, area, &g, x, y) {
                return glib::Propagation::Stop;
            }
            if st_press.borrow().theme_menu_open {
                st_press.borrow_mut().theme_menu_open = false;
                area.queue_draw();
                return glib::Propagation::Stop;
            }

            // 左上角 20x20 隐形热区：手动切换昼夜
            if x < 20.0 && y < 20.0 {
                let mut s = st_press.borrow_mut();
                s.theme_dark = !s.theme_dark;
                s.manual = true;
                save_theme(&s);
                area.queue_draw();
                return glib::Propagation::Stop;
            }

            // 时钟区域点击：全屏切换
            if x >= g.rx && x <= g.rx + 39.9 * g.u && y >= g.ry && y <= g.ry + 23.0 * g.v {
                if fs.get() {
                    exit_to_window(&window2, &fs);
                } else {
                    enter_fullscreen(&window2, &fs);
                }
                return glib::Propagation::Stop;
            }

            // 日历区按下：开始跟踪拖动（松手时若没拖动则当作点击选中格子）
            if ev.button() == 1 && calendar_press(&st_press, &auto_ret_p, &g, x, y) {
                return glib::Propagation::Stop;
            }
            // 底部智能家居区按下：卡片点击或左右拖动翻页
            if ev.button() == 1 && ha_press(&st_press, w, h, &g, x, y) {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });

        // 拖动跟随：横向位移超过阈值才进入翻月/翻页状态
        let stm = st.clone();
        area.connect_motion_notify_event(move |area, ev| {
            let (x, y) = ev.position();
            let alloc = area.allocation();
            let (w, h) = (alloc.width(), alloc.height());
            let g = render::geometry(w, h);
            {
                let in_btn_zone = render::theme_menu_hit_btn_zone(&g, x, y);
                let menu_open = stm.borrow().theme_menu_open;
                let mut changed = false;
                {
                    let mut s = stm.borrow_mut();
                    if s.theme_hover_btn != in_btn_zone {
                        s.theme_hover_btn = in_btn_zone;
                        changed = true;
                    }
                    if menu_open {
                        let hov = render::theme_menu_hit_item(&g, x, y).unwrap_or(usize::MAX);
                        if s.theme_menu_hover != hov {
                            s.theme_menu_hover = hov;
                            changed = true;
                        }
                    }
                }
                if changed {
                    area.queue_draw();
                }
                if menu_open && (in_btn_zone || render::theme_menu_contains(&g, x, y)) {
                    return glib::Propagation::Stop;
                }
            }
            if calendar_motion(&stm, area, &g, x, y) {
                return glib::Propagation::Stop;
            }
            if ha_motion(&stm, area, w, h, &g, x, y) {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });

        // 鼠标离开窗口时隐藏悬浮主题按钮（下拉展开时仍保留按钮用于关闭）
        {
            let st_leave = st.clone();
            area.connect_leave_notify_event(move |area, _| {
                let mut s = st_leave.borrow_mut();
                if s.theme_hover_btn {
                    s.theme_hover_btn = false;
                    drop(s);
                    area.queue_draw();
                }
                glib::Propagation::Proceed
            });
        }

        // 松手结算：日历拖动切换月份，或智能家居页切换/卡片点击
        let stm2 = st.clone();
        let auto_ret_r = auto_ret.clone();
        area.connect_button_release_event(move |area, _ev| {
            let alloc = area.allocation();
            let (w, h) = (alloc.width(), alloc.height());
            let g = render::geometry(w, h);
            if calendar_release(&stm2, area, &auto_ret_r, &g) {
                return glib::Propagation::Stop;
            }
            if ha_release(&stm2, area, w, h, &g) {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });

        // 触摸事件：与鼠标共用同一套按下/拖动/抬起状态机。
        // 系统把触摸模拟成指针事件时交给鼠标路径，避免重复响应。
        let st_touch = st.clone();
        let auto_ret_touch = auto_ret.clone();
        let touch_active = Rc::new(Cell::new(false));
        let touch_owner = Rc::new(Cell::new(0u8));
        let touch_seq: Rc<RefCell<Option<gdk::EventSequence>>> = Rc::new(RefCell::new(None));
        area.connect_touch_event(move |area, ev| {
            let Some(te) = ev.downcast_ref::<gdk::EventTouch>() else {
                return glib::Propagation::Proceed;
            };
            if te.is_emulating_pointer() {
                return glib::Propagation::Proceed;
            }
            let (x, y) = te.position();
            let alloc = area.allocation();
            let (w, h) = (alloc.width(), alloc.height());
            let g = render::geometry(w, h);
            let seq = te.event_sequence();
            let same_current = touch_active.get()
                && match (touch_seq.borrow().as_ref(), seq.as_ref()) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => true,
                    _ => false,
                };
            match ev.event_type() {
                gdk::EventType::TouchBegin => {
                    // 多指：只跟踪第一根落在日历/智能家居区的手指
                    if touch_active.get() {
                        return glib::Propagation::Stop;
                    }
                    if theme_menu_press(&st_touch, area, &g, x, y) {
                        return glib::Propagation::Stop;
                    }
                    if calendar_press(&st_touch, &auto_ret_touch, &g, x, y) {
                        touch_active.set(true);
                        touch_owner.set(1);
                        *touch_seq.borrow_mut() = seq;
                        return glib::Propagation::Stop;
                    }
                    if ha_press(&st_touch, w, h, &g, x, y) {
                        touch_active.set(true);
                        touch_owner.set(2);
                        *touch_seq.borrow_mut() = seq;
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                }
                gdk::EventType::TouchUpdate => {
                    if !same_current {
                        return glib::Propagation::Proceed;
                    }
                    let handled = match touch_owner.get() {
                        1 => calendar_motion(&st_touch, area, &g, x, y),
                        2 => ha_motion(&st_touch, area, w, h, &g, x, y),
                        _ => false,
                    };
                    if handled {
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                gdk::EventType::TouchEnd => {
                    if !same_current {
                        return glib::Propagation::Proceed;
                    }
                    let owner = touch_owner.get();
                    touch_active.set(false);
                    touch_owner.set(0);
                    *touch_seq.borrow_mut() = None;
                    let handled = match owner {
                        1 => calendar_release(&st_touch, area, &auto_ret_touch, &g),
                        2 => ha_release(&st_touch, area, w, h, &g),
                        _ => false,
                    };
                    if handled {
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                gdk::EventType::TouchCancel => {
                    if !same_current {
                        return glib::Propagation::Proceed;
                    }
                    let owner = touch_owner.get();
                    touch_active.set(false);
                    touch_owner.set(0);
                    *touch_seq.borrow_mut() = None;
                    match owner {
                        1 => calendar_cancel(&st_touch, area, &auto_ret_touch, &g),
                        2 => ha_cancel(&st_touch, area, w, h, &g),
                        _ => {}
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }

    // ESC 退出全屏 / F11 切换
    {
        let window3 = window.clone();
        let fs3 = fs.clone();
        let st_esc = st.clone();
        let area_esc = area.clone();
        window.connect_key_press_event(move |_, ev| {
            if let Some(k) = ev.keyval().name().map(|n| n.to_string()) {
                if k == "Escape" && st_esc.borrow().theme_menu_open {
                    st_esc.borrow_mut().theme_menu_open = false;
                    area_esc.queue_draw();
                    return glib::Propagation::Stop;
                }
                if k == "Escape" && fs3.get() {
                    exit_to_window(&window3, &fs3);
                } else if k == "F11" {
                    if fs3.get() {
                        exit_to_window(&window3, &fs3);
                    } else {
                        enter_fullscreen(&window3, &fs3);
                    }
                }
            }
            glib::Propagation::Proceed
        });
    }

    // ---- 数据线程 ----

    // 天气：启动时拉一次，之后每 5 分钟一次（地址每次从配置读，设置页改完立即生效）
    let weather_busy = Arc::new(AtomicBool::new(false));
    let weather_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let tx1 = tx.clone();
        let b1 = weather_busy.clone();
        let g1 = weather_gen.clone();
        let st1 = st.clone();
        // 等 NTP 校时（1s 启动）先写入偏移，再由 Msg::Offset 或这里发起首次拉取
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            let s = st1.borrow();
            let cfg = s.net.clone();
            let need = s.weather.is_none();
            drop(s);
            if need && weather::configured(&cfg) {
                request_weather(&tx1, &b1, &g1, cfg, false, false);
            }
        });
        let tx2 = tx.clone();
        let b2 = weather_busy.clone();
        let g2 = weather_gen.clone();
        let st2 = st.clone();
        glib::timeout_add_seconds_local(300, move || {
            let cfg = st2.borrow().net.clone();
            if weather::configured(&cfg) {
                request_weather(&tx2, &b2, &g2, cfg, false, false);
            }
            glib::ControlFlow::Continue
        });
    }
    // 智能家居：WebSocket 订阅 state_changed 实时更新；REST 仅启动快照与低频兜底
    let ha_busy = Arc::new(AtomicBool::new(false));
    let ha_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let ha_ws_gen = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let tx1 = tx.clone();
        let st1 = st.clone();
        let wsgen1 = ha_ws_gen.clone();
        glib::timeout_add_local_once(Duration::from_secs(1), move || {
            let cfg = st1.borrow().ha_cfg.clone();
            if ha_api::configured(&cfg) {
                // 启动快照：REST 状态 + 设备注册表（迁移旧布局）+ 开启 WebSocket 订阅
                let tx_snap = tx1.clone();
                let cfg_snap = cfg.clone();
                std::thread::spawn(move || {
                    let res = ha_api::fetch_snapshot(&cfg_snap);
                    let _ = tx_snap.send(Msg::HaBootSnapshot(res));
                });
                spawn_ha_ws(tx1, wsgen1, cfg);
            }
        });
        let tx2 = tx.clone();
        let b2 = ha_busy.clone();
        let g2 = ha_gen.clone();
        let st2 = st.clone();
        glib::timeout_add_seconds_local(30, move || {
            let (cfg, ws_on) = {
                let s = st2.borrow();
                (s.ha_cfg.clone(), s.ha_ws_connected)
            };
            // WebSocket 实时订阅在线时不做全量 /api/states 轮询，仅离线/断线时兜底
            if !ws_on && ha_api::configured(&cfg) {
                request_ha_states(&tx2, &b2, &g2, cfg, false);
            }
            glib::ControlFlow::Continue
        });
    }
    // 插座用电量统计：启动后拉一次，之后每 60 秒刷新
    let socket_stats_busy = Arc::new(AtomicBool::new(false));
    {
        let tx1 = tx.clone();
        let st1 = st.clone();
        let b1 = socket_stats_busy.clone();
        glib::timeout_add_local_once(Duration::from_secs(4), move || {
            let s = st1.borrow();
            let cfg = s.ha_cfg.clone();
            let targets = socket_stats_targets(&s);
            drop(s);
            if ha_api::configured(&cfg) {
                request_socket_stats(&tx1, &b1, cfg, targets);
            }
        });
        let tx2 = tx.clone();
        let st2 = st.clone();
        let b2 = socket_stats_busy.clone();
        glib::timeout_add_seconds_local(60, move || {
            let s = st2.borrow();
            let cfg = s.ha_cfg.clone();
            let targets = socket_stats_targets(&s);
            drop(s);
            if ha_api::configured(&cfg) {
                request_socket_stats(&tx2, &b2, cfg, targets);
            }
            glib::ControlFlow::Continue
        });
    }
    // 自动更新：启动 30 秒后检查一次，之后每 30 分钟自动检查、下载、安装并重启
    {
        let tx1 = tx.clone();
        glib::timeout_add_local_once(Duration::from_secs(30), move || {
            let _ = tx1.send(Msg::Tray(TrayCmd::AutoUpdate, None));
        });
        let tx2 = tx.clone();
        glib::timeout_add_seconds_local(30 * 60, move || {
            let _ = tx2.send(Msg::Tray(TrayCmd::AutoUpdate, None));
            glib::ControlFlow::Continue
        });
    }

    // 校时：启动后 1 秒对一次，之后每 30 分钟一次
    {
        let tx = tx.clone();
        let busy = Arc::new(AtomicBool::new(false));
        let tx1 = tx.clone();
        let b1 = busy.clone();
        glib::timeout_add_local_once(Duration::from_secs(1), move || request_time_sync(&tx1, &b1));
        let tx2 = tx.clone();
        let b2 = busy.clone();
        glib::timeout_add_seconds_local(1800, move || {
            request_time_sync(&tx2, &b2);
            glib::ControlFlow::Continue
        });
    }
    {
        let st = st.clone();
        let area2 = area.clone();
        let window4 = window.clone();
        let fs4 = fs.clone();
        let tray_h4 = tray_h.clone();
        let tray_last4 = tray_last.clone();
        let tx4 = tx.clone();
        let sui4 = sui.clone();
        let was4 = was_full.clone();
        let open4 = settings_open.clone();
        let hasui4 = ha_sui.clone();
        let ha_was4 = ha_was_full.clone();
        let ha_open4 = ha_settings_open.clone();
        let upd_last4 = upd_last.clone();
        let busy4 = weather_busy.clone();
        let genw4 = weather_gen.clone();
        let habusy4 = ha_busy.clone();
        let hagen4 = ha_gen.clone();
        let wsgen4 = ha_ws_gen.clone();
        rx.attach(None, move |msg| {
            let mut s = st.borrow_mut();
            let mut want_settings = false;
            let mut settings_token: Option<String> = None;
            let mut want_ha_settings = false;
            let mut ha_settings_token: Option<String> = None;
            // 重绘范围：2 = 全窗，1 = 智能家居区 + 右上温湿度，0 = 无需重绘
            let mut redraw_mode = 2u8;
            match msg {
                Msg::Weather(w) => {
                    // Some = 新数据；None = 配置变更后清空
                    if !s.effect_force {
                        // 天气被清空（配置删掉）时也要收起特效
                        let kind = w
                            .as_ref()
                            .map(|wx| effect::Kind::from_weather(&wx.icon, &wx.text))
                            .unwrap_or(effect::Kind::None);
                        s.effect.set_kind(kind);
                    }
                    s.weather = w;
                    s.weather_err = false;
                }
                Msg::WeatherErr => {
                    // 普通刷新失败：保留旧数据，只在界面上标记
                    s.weather_err = true;
                }
                Msg::Update(ev) => match ev {
                    UptEvent::Found(Some(r)) => {
                        eprintln!("[update] 发现新版本 {}", r.version);
                        s.upd_label = format!("更新到 {}", r.version);
                        s.upd_ready = true;
                        s.upd_busy = false;
                        s.upd_release = Some(r);
                    }
                    UptEvent::Found(None) => {
                        s.upd_label = format!("已是最新 v{}", update::current_version());
                        s.upd_ready = false;
                        s.upd_busy = false;
                        s.upd_release = None;
                    }
                    UptEvent::AutoFound(r) => {
                        eprintln!("[update] 自动更新：发现新版本 {}", r.version);
                        s.upd_label = format!("正在下载更新 {}…", r.version);
                        s.upd_ready = false;
                        s.upd_busy = true;
                        s.upd_release = Some(r.clone());
                        spawn_update_download(tx4.clone(), r);
                    }
                    UptEvent::Downloading => {
                        s.upd_label = "正在下载更新…".into();
                        s.upd_busy = true;
                    }
                    UptEvent::Installed(path) => {
                        s.upd_label = "更新完成，正在重启…".into();
                        s.upd_busy = true;
                        update::restart(&path);
                    }
                    UptEvent::Failed(e) => {
                        eprintln!("[update] {e}");
                        s.upd_label = "更新失败，点击重试".into();
                        s.upd_ready = false;
                        s.upd_busy = false;
                    }
                },
                Msg::Offset(off) => {
                    s.offset_ms = off;
                    weather::set_time_offset(off);
                    if weather::configured(&s.net) && (s.weather.is_none() || s.weather_err) {
                        let cfg2 = s.net.clone();
                        request_weather(&tx4, &busy4, &genw4, cfg2, true, false);
                    }
                }
                Msg::HaSettings(layout, cfg) => {
                    let old_cfg = s.ha_cfg.clone();
                    let was_enabled = ha_api::configured(&old_cfg);
                    let enabled = ha_api::configured(&cfg);
                    let cfg_changed = old_cfg != cfg;
                    s.ha.set_layout(layout);
                    s.ha.detail_socket = None;
                    s.ha.detail_timer = None;
                    s.ha.pointer = None;
                    s.ha.slide = None;
                    if cfg_changed {
                        s.ha_cfg = cfg.clone();
                        s.ha_last_err = None;
                        if was_enabled && !enabled {
                            // 关闭 HA 接入：停止轮询/订阅并回到本地模拟状态
                            let layout = s.ha.layout.clone();
                            s.ha = ha::Demo::with_layout(layout);
                            s.ha_entities.clear();
                            hagen4.fetch_add(1, Ordering::SeqCst);
                            habusy4.store(false, Ordering::SeqCst);
                            wsgen4.fetch_add(1, Ordering::SeqCst);
                        } else if enabled {
                            request_ha_states(&tx4, &habusy4, &hagen4, cfg.clone(), true);
                            spawn_ha_ws(tx4.clone(), wsgen4.clone(), cfg);
                        }
                    } else if enabled {
                        // 布局/绑定变化：先用缓存实体刷新展示，并立即再拉一次最新状态
                        {
                            let sm = &mut *s;
                            ha_api::apply_map_to_demo(&mut sm.ha, &sm.ha_entities);
                        }
                        request_ha_states(&tx4, &habusy4, &hagen4, cfg.clone(), true);
                    }
                    sync_indoor_from_ha(&mut s);
                }
                Msg::HaActionDone(res) => match res {
                    Ok(()) => {
                        request_ha_states(&tx4, &habusy4, &hagen4, s.ha_cfg.clone(), true);
                    }
                    Err(e) => eprintln!("[ha] 控制操作失败：{e}"),
                },
                Msg::HaEntityUpdate(entity) => {
                    if ha_api::configured(&s.ha_cfg) {
                        let eid = entity.entity_id.as_str();
                        // 只处理面板卡片绑定的实体；无关传感器事件不重映射、不重绘
                        let relevant = s.ha.layout.tiles.iter().any(|t| {
                            t.entity_id.as_deref() == Some(eid)
                                || t.extra_entity_ids.iter().any(|x| x == eid)
                        });
                        if relevant {
                            s.ha_entities.insert(entity.entity_id.clone(), entity);
                            let sm = &mut *s;
                            ha_api::apply_map_to_demo(&mut sm.ha, &sm.ha_entities);
                            sync_indoor_from_ha(&mut s);
                            redraw_mode = 1;
                        } else {
                            redraw_mode = 0;
                        }
                    }
                }
                Msg::HaWsConnected => {
                    s.ha_ws_connected = true;
                    if ha_api::configured(&s.ha_cfg) {
                        // 订阅成功/重连后做一次全量刷新，补齐断线期间漏掉的事件
                        request_ha_states(&tx4, &habusy4, &hagen4, s.ha_cfg.clone(), true);
                    }
                    redraw_mode = 1;
                }
                Msg::HaWsDisconnected => {
                    s.ha_ws_connected = false;
                    redraw_mode = 0;
                    if ha_api::configured(&s.ha_cfg) {
                        request_ha_states(&tx4, &habusy4, &hagen4, s.ha_cfg.clone(), false);
                    }
                }
                Msg::HaSocketStats(list) => {
                    redraw_mode = 1;
                    for (tile_id, res) in list {
                        match res {
                            Ok(stats) => {
                                if let Some(ha::DeviceState::Socket(sock)) =
                                    s.ha.states.get_mut(&tile_id)
                                {
                                    sock.today_kwh = Some(stats.today_kwh);
                                    sock.month_kwh = Some(stats.month_kwh);
                                    sock.week_kwh = stats.week_kwh.clone();
                                    sock.week_labels = stats.week_labels.clone();
                                }
                            }
                            Err(e) => eprintln!("[ha] 插座用电统计失败：{e}"),
                        }
                    }
                }
                Msg::HaBootSnapshot(res) => match res {
                    Ok((entities, devices)) if ha_api::configured(&s.ha_cfg) => {
                        let mut layout = s.ha.layout.clone();
                        if ha_api::sync_layout_with_devices(&mut layout, &devices).changed > 0 {
                            if let Err(e) = layout.save() {
                                eprintln!("[ha] 迁移布局保存失败：{e}");
                            }
                            s.ha.set_layout(layout);
                            s.ha.detail_socket = None;
                            s.ha.detail_timer = None;
                            s.ha.pointer = None;
                            s.ha.slide = None;
                        }
                        s.ha_entities = entities
                            .into_iter()
                            .map(|e| (e.entity_id.clone(), e))
                            .collect();
                        {
                            let sm = &mut *s;
                            ha_api::apply_map_to_demo(&mut sm.ha, &sm.ha_entities);
                        }
                        sync_indoor_from_ha(&mut s);
                    }
                    Err(e)
                        if ha_api::configured(&s.ha_cfg)
                            && s.ha_last_err.as_deref() != Some(e.as_str()) =>
                    {
                        eprintln!("[ha] 启动设备快照失败：{e}");
                        s.ha_last_err = Some(e);
                    }
                    _ => {}
                },
                Msg::HaStates(res) => match res {
                    Ok(entities) if !ha_api::configured(&s.ha_cfg) => {
                        // 已关闭 HA 接入：丢弃迟到的轮询结果
                        let _ = entities;
                    }
                    Ok(entities) => {
                        redraw_mode = 1;
                        if s.ha_last_err.is_some() {
                            eprintln!("[ha] 只读轮询恢复");
                        }
                        s.ha_last_err = None;
                        s.ha_entities = entities
                            .into_iter()
                            .map(|e| (e.entity_id.clone(), e))
                            .collect();
                        {
                            let sm = &mut *s;
                            ha_api::apply_map_to_demo(&mut sm.ha, &sm.ha_entities);
                        }
                        sync_indoor_from_ha(&mut s);
                    }
                    Err(e) => {
                        redraw_mode = 0;
                        // 仅只读轮询失败：保留旧数据，错误变化时才记日志
                        if s.ha_last_err.as_deref() != Some(e.as_str()) {
                            eprintln!("[ha] 只读轮询失败：{e}");
                            s.ha_last_err = Some(e);
                        }
                    }
                },
                Msg::Config(cfg) => {
                    let old = s.net.clone();
                    let weather_changed = old.qweather_host.trim() != cfg.qweather_host.trim()
                        || old.qweather_kid.trim() != cfg.qweather_kid.trim()
                        || old.qweather_sub.trim() != cfg.qweather_sub.trim()
                        || old.qweather_key.trim() != cfg.qweather_key.trim()
                        || old.loc_mode() != cfg.loc_mode()
                        || old.weather_location() != cfg.weather_location();
                    s.net = cfg;
                    if weather_changed {
                        if weather::configured(&s.net) {
                            s.weather_err = false;
                            let cfg2 = s.net.clone();
                            request_weather(&tx4, &busy4, &genw4, cfg2, true, false);
                        } else {
                            genw4.fetch_add(1, Ordering::SeqCst);
                            busy4.store(false, Ordering::SeqCst);
                            s.weather = None;
                            s.weather_err = false;
                        }
                    }
                }
                Msg::Tray(cmd, token) => match cmd {
                    TrayCmd::Quit => {
                        // 由 systemd 托管时交给 systemd 停（否则 Restart=always 会立刻拉起）
                        if std::env::var_os("INVOCATION_ID").is_some() {
                            let _ = std::process::Command::new("systemctl")
                                .args(["--user", "stop", "life-panel"])
                                .spawn();
                        } else {
                            gtk::main_quit();
                        }
                    }
                    TrayCmd::Show => {
                        // 设置窗口开着且可能处于 always-on-top 层，先让出层级，保证主窗口能置顶
                        if settings_open.get() {
                            sui4.lower();
                        }
                        if ha_open4.get() {
                            hasui4.lower();
                        }
                        bring_to_front(&window4, token.as_deref());
                        if fs4.get() {
                            window4.fullscreen();
                        }
                    }
                    TrayCmd::ToggleFullscreen => {
                        if fs4.get() {
                            exit_to_window(&window4, &fs4);
                        } else {
                            enter_fullscreen(&window4, &fs4);
                        }
                    }
                    TrayCmd::ToggleStartupFull => {
                        s.startup_full = !s.startup_full;
                        save_startup_full(s.startup_full);
                        let on = s.startup_full;
                        if on != fs4.get() {
                            if on {
                                enter_fullscreen(&window4, &fs4);
                            } else {
                                exit_to_window(&window4, &fs4);
                            }
                        }
                    }
                    TrayCmd::ThemeAuto => {
                        let hh = now_local(s.offset_ms).hour();
                        s.manual = false;
                        s.theme_dark = !(6..20).contains(&hh);
                        save_theme(&s);
                    }
                    TrayCmd::ThemeLight => {
                        s.manual = true;
                        s.theme_dark = false;
                        save_theme(&s);
                    }
                    TrayCmd::ThemeDark => {
                        s.manual = true;
                        s.theme_dark = true;
                        save_theme(&s);
                    }
                    TrayCmd::Theme(t) => {
                        s.theme = t;
                        s.theme_auto_since = Instant::now();
                        save_theme(&s);
                    }
                    TrayCmd::Glow(g) => {
                        s.glow = g;
                        save_theme(&s);
                    }
                    TrayCmd::ToggleGrid => {
                        s.grid_on = !s.grid_on;
                        save_theme(&s);
                    }
                    TrayCmd::ToggleThemeAuto => {
                        s.theme_auto = !s.theme_auto;
                        s.theme_auto_since = Instant::now();
                        save_theme(&s);
                    }
                    TrayCmd::ThemeInterval(sec) => {
                        s.theme_interval_secs = sec.clamp(5, 86400);
                        s.theme_auto_since = Instant::now();
                        save_theme(&s);
                    }
                    TrayCmd::Refresh => {
                        if !weather::configured(&s.net) {
                            want_settings = true;
                            settings_token = token.clone();
                        } else {
                            let cfg2 = s.net.clone();
                            request_weather(&tx4, &busy4, &genw4, cfg2, true, false);
                        }
                    }
                    TrayCmd::Settings => {
                        want_settings = true;
                        settings_token = token.clone();
                    }
                    TrayCmd::HaSettings => {
                        want_ha_settings = true;
                        ha_settings_token = token.clone();
                    }
                    TrayCmd::CheckUpdate => {
                        if s.upd_busy {
                            return glib::ControlFlow::Continue;
                        }
                        s.upd_label = "检查更新中…".into();
                        s.upd_busy = true;
                        let tx = tx4.clone();
                        std::thread::spawn(move || {
                            let ev = match update::latest_release() {
                                Ok(r) => {
                                    if update::is_newer(&r.version, &update::current_version()) {
                                        UptEvent::Found(Some(r))
                                    } else {
                                        UptEvent::Found(None)
                                    }
                                }
                                Err(e) => UptEvent::Failed(e),
                            };
                            let _ = tx.send(Msg::Update(ev));
                        });
                    }
                    TrayCmd::AutoUpdate => {
                        // 忙（正在检查/下载/安装）时跳过本轮，避免重复安装
                        if s.upd_busy {
                            return glib::ControlFlow::Continue;
                        }
                        s.upd_label = "检查更新中…".into();
                        s.upd_busy = true;
                        let tx = tx4.clone();
                        std::thread::spawn(move || {
                            let ev = match update::latest_release() {
                                Ok(r) => {
                                    if update::is_newer(&r.version, &update::current_version()) {
                                        UptEvent::AutoFound(r)
                                    } else {
                                        UptEvent::Found(None)
                                    }
                                }
                                Err(e) => UptEvent::Failed(e),
                            };
                            let _ = tx.send(Msg::Update(ev));
                        });
                    }
                    TrayCmd::InstallUpdate => {
                        if s.upd_busy {
                            return glib::ControlFlow::Continue;
                        }
                        if let Some(rel) = s.upd_release.clone() {
                            s.upd_label = "正在下载更新…".into();
                            s.upd_busy = true;
                            spawn_update_download(tx4.clone(), rel);
                        }
                    }
                },
            }
            let prefs = TrayPrefs::of(&s, fs4.get());
            let (upd_label, upd_ready, upd_busy) = (s.upd_label.clone(), s.upd_ready, s.upd_busy);
            drop(s);
            if want_settings {
                open_settings(
                    &window4,
                    &fs4,
                    &was4,
                    &open4,
                    &sui4,
                    settings_token.as_deref(),
                );
            }
            if want_ha_settings {
                let layout = st.borrow().ha.layout.clone();
                open_ha_settings(
                    &window4,
                    &fs4,
                    &ha_was4,
                    &ha_open4,
                    &hasui4,
                    &layout,
                    ha_settings_token.as_deref(),
                );
            }
            sync_tray(&tray_h4, &tray_last4, prefs);
            sync_tray_update(&tray_h4, &upd_last4, &upd_label, upd_ready, upd_busy);
            match redraw_mode {
                0 => {}
                1 => {
                    let a = area2.allocation();
                    let (w, h) = (a.width(), a.height());
                    let g = render::geometry(w, h);
                    queue_ha_redraw(&area2, w, h, &g);
                    area2.queue_draw_area(
                        (g.rx + 40.3 * g.u) as i32,
                        g.ry as i32,
                        (g.rw - 40.3 * g.u) as i32 + 2,
                        (20.0 * g.v) as i32 + 2,
                    );
                }
                _ => area2.queue_draw(),
            }
            glib::ControlFlow::Continue
        });
    }

    // ---- 托盘（--no-tray 可关掉，省 ~20 MB） ----
    if !args.iter().any(|a| a == "--no-tray") {
        let prefs = TrayPrefs::of(&st.borrow(), fs.get());
        if let Some(h) = tray::spawn(tx.clone(), prefs) {
            tray_ok.set(true);
            let _ = tray_h.set(h);
            tray_last.set(prefs);
        }
    }

    // ---- 时钟：对齐到整秒后每秒一次 ----
    schedule_tick(
        st.clone(),
        area.clone(),
        tray_h.clone(),
        tray_last.clone(),
        fs.clone(),
    );

    // ---- 动画（赛博主温度流动渐变 / 雨雪特效 / 滚动文字） ----
    // 每 66ms 推进一步；步长加大让霓虹渐变/滚动等动画更快（原 0.066）
    const ANIM_STEP: f64 = 0.20;
    {
        let st = st.clone();
        let area = area.clone();
        glib::timeout_add_local(Duration::from_millis(66), move || {
            let mode = {
                let mut s = st.borrow_mut();
                if !area.is_mapped() {
                    0
                } else if s.effect.kind != effect::Kind::None {
                    let a = area.allocation();
                    s.effect.set_size(a.width() as f64, a.height() as f64);
                    s.effect.update(0.066);
                    if s.cyber {
                        s.anim += ANIM_STEP;
                    }
                    1
                } else if s.cyber || s.needs_anim {
                    s.anim += ANIM_STEP;
                    3
                } else if s.needs_anim {
                    s.anim += ANIM_STEP;
                    2
                } else {
                    0
                }
            };
            match mode {
                1 => area.queue_draw(),
                3 => {
                    let a = area.allocation();
                    let g = render::geometry(a.width(), a.height());
                    if st.borrow().needs_anim {
                        area.queue_draw_area(
                            g.rx as i32,
                            g.ry as i32,
                            (39.9 * g.u) as i32 + 2,
                            g.rh as i32,
                        );
                    } else {
                        area.queue_draw_area(
                            g.rx as i32,
                            g.ry as i32,
                            (39.9 * g.u) as i32 + 2,
                            (12.4 * g.u) as i32 + 2,
                        );
                    }
                    area.queue_draw_area(
                        (g.rx + 40.3 * g.u) as i32,
                        g.ry as i32,
                        (26.0 * g.u) as i32 + 2,
                        (10.9 * g.u) as i32 + 2,
                    );
                }
                _ => {}
            }
            glib::ControlFlow::Continue
        });
    }

    gtk::main();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_month_rolls_year_both_ways() {
        assert_eq!(shift_month((2026, 1), -1), (2025, 12));
        assert_eq!(shift_month((2026, 12), 1), (2027, 1));
        assert_eq!(shift_month((2026, 12), -1), (2026, 11));
        assert_eq!(shift_month((2026, 1), 1), (2026, 2));
    }
}
