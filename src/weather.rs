//! 和风天气直连（JWT）+ 时间同步
use crate::config::NetCfg;
use base64::Engine as _;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// NTP 校时偏移（毫秒）：和风 JWT 的 iat/exp 也用它校正本机错误时钟
static TIME_OFFSET_MS: AtomicI64 = AtomicI64::new(0);

pub fn set_time_offset(ms: i64) {
    TIME_OFFSET_MS.store(ms, Ordering::SeqCst);
}

fn corrected_now_ms() -> i64 {
    now_ms() + TIME_OFFSET_MS.load(Ordering::SeqCst)
}

/// 国内 NTP 服务器（UDP 123），按优先级尝试
const NTP_HOSTS: [&str; 3] = ["ntp.aliyun.com", "cn.pool.ntp.org", "ntp.ntsc.ac.cn"];
/// HTTP 兜底：苏宁（返回 {"currentTime": 毫秒}）
const TIME_URL_SUNING: &str = "https://f.m.suning.com/api/ct.do";
/// 最后的兜底
const TIME_URL_AKAMAI: &str = "https://time.akamai.com/?ms";

#[derive(Clone, Default)]
pub struct Day {
    pub week: String,
    pub date: String,
    pub icon_day: String,
    pub icon_night: String,
    pub text_day: String,
    pub text_night: String,
    pub tmin: String,
    pub tmax: String,
}

impl Day {
    pub fn icon(&self) -> String {
        if self.text_day == self.text_night {
            self.icon_day.clone()
        } else {
            format!("{} {}", self.icon_day, self.icon_night)
        }
    }
    pub fn text(&self) -> String {
        if self.text_day == self.text_night {
            self.text_day.clone()
        } else {
            format!("{}转{}", self.text_day, self.text_night)
        }
    }
}

#[derive(Clone, Default)]
pub struct Hour {
    pub hour: String,
    pub temp: String,
    pub icon: String,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Weather {
    pub city: String,
    pub update: String,
    pub temp: String,
    pub text: String,
    pub icon: String,
    pub feels_like: String,
    pub humidity: String,
    pub pressure: String,
    pub min: String,
    pub max: String,
    pub sunrise: String,
    pub sunset: String,
    pub wind_dir: String,
    pub wind_scale: String,
    pub daily: Vec<Day>,
    pub hourly: Vec<Hour>,
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn normalize_host(raw: &str) -> Option<String> {
    let h = raw.trim().trim_end_matches('/');
    let h = h
        .strip_prefix("https://")
        .or_else(|| h.strip_prefix("http://"))
        .unwrap_or(h);
    if h.is_empty() {
        None
    } else {
        Some(h.to_string())
    }
}

/// 天气配置是否完整（Host + JWT 三项 + 一种位置方式）
pub fn configured(cfg: &NetCfg) -> bool {
    normalize_host(&cfg.qweather_host).is_some()
        && !cfg.qweather_kid.trim().is_empty()
        && !cfg.qweather_sub.trim().is_empty()
        && !cfg.qweather_key.trim().is_empty()
        && cfg.weather_location().is_some()
}

fn b64url(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

/// 按和风文档用 Ed25519 私钥签发 JWT（有效期 24h，提前 30s 生效）
fn make_jwt(cfg: &NetCfg) -> Result<String, String> {
    let kid = cfg.qweather_kid.trim();
    let sub = cfg.qweather_sub.trim();
    let mut key: String = cfg
        .qweather_key
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    key = key
        .replace("-----BEGINPRIVATEKEY-----", "")
        .replace("-----ENDPRIVATEKEY-----", "");
    if kid.is_empty() || sub.is_empty() || key.is_empty() {
        return Err("JWT 凭据不完整".into());
    }
    let der = base64::engine::general_purpose::STANDARD
        .decode(&key)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&key))
        .map_err(|e| format!("私钥不是有效 Base64: {e}"))?;
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
        .map_err(|e| format!("Ed25519 私钥无效: {e:?}"))?;
    let secs = corrected_now_ms() / 1000;
    let iat = secs - 30;
    let exp = iat + 86400;
    let header = serde_json::json!({ "alg": "EdDSA", "kid": kid }).to_string();
    let payload = serde_json::json!({ "sub": sub, "iat": iat, "exp": exp }).to_string();
    let signing = format!(
        "{}.{}",
        b64url(header.as_bytes()),
        b64url(payload.as_bytes())
    );
    let sig = pair.sign(signing.as_bytes());
    Ok(format!("{signing}.{}", b64url(sig.as_ref())))
}

fn qw_get(host: &str, token: &str, path: &str) -> Result<Value, String> {
    let url = format!("https://{host}{path}");
    let resp = ureq::get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| format!("请求失败: {e}"))?;
    resp.into_json().map_err(|e| format!("解析 JSON 失败: {e}"))
}

fn check_code(v: &Value) -> Result<(), String> {
    let ok = match v.get("code") {
        Some(Value::String(s)) => s == "200",
        Some(Value::Number(n)) => n.as_i64() == Some(200),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("code={}", s(v, "code")))
    }
}

static CITY_CACHE: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 用 GeoAPI 把位置解析成“城市 · 区县”显示文案；按 location 缓存，避免切换/刷新时重复查
fn lookup_city(host: &str, token: &str, loc: &str, cancelled: &dyn Fn() -> bool) -> Option<String> {
    if let Ok(g) = CITY_CACHE.lock() {
        if let Some(name) = g.get(loc) {
            return Some(name.clone());
        }
    }
    if cancelled() {
        return None;
    }
    let v = qw_get(
        host,
        token,
        &format!("/geo/v2/city/lookup?location={loc}&lang=zh"),
    )
    .ok()?;
    if cancelled() {
        return None;
    }
    let first = v.get("location")?.as_array()?.first()?;
    let name = s(first, "name");
    let adm2 = s(first, "adm2");
    if name.is_empty() {
        return None;
    }
    let display = if !adm2.is_empty() && adm2 != name {
        format!("{adm2} · {name}")
    } else {
        name
    };
    if let Ok(mut g) = CITY_CACHE.lock() {
        g.insert(loc.to_string(), display.clone());
    }
    Some(display)
}

/// 当前本地日期 MM-DD（用校时后的时间），用于跨午夜强制刷新 7 日预报
fn today_mmdd() -> String {
    let secs = corrected_now_ms() / 1000;
    match gtk::glib::DateTime::from_unix_local(secs) {
        Ok(dt) => format!("{:02}-{:02}", dt.month(), dt.day_of_month()),
        Err(_) => String::new(),
    }
}

fn parse_now(root: &Value, w: &mut Weather) -> Result<(), String> {
    check_code(root)?;
    let n = root.get("now").ok_or("缺少 now")?;
    w.temp = s(n, "temp");
    w.text = s(n, "text");
    w.icon = s(n, "icon");
    w.feels_like = s(n, "feelsLike");
    w.humidity = s(n, "humidity");
    w.pressure = s(n, "pressure");
    w.wind_dir = s(n, "windDir");
    w.wind_scale = s(n, "windScale");
    let up = s(root, "updateTime");
    if up.len() >= 16 {
        w.update = up[11..16].to_string();
    }
    Ok(())
}

fn parse_daily(root: &Value, w: &mut Weather) -> Result<(), String> {
    check_code(root)?;
    let daily = root
        .get("daily")
        .and_then(|d| d.as_array())
        .ok_or("缺少 daily")?;
    if daily.is_empty() {
        return Err("daily 为空".into());
    }
    let mut out = Vec::new();
    let mut sunrise = String::new();
    let mut sunset = String::new();
    for (i, d) in daily.iter().take(7).enumerate() {
        if i == 0 {
            sunrise = s(d, "sunrise");
            sunset = s(d, "sunset");
        }
        let fx = s(d, "fxDate");
        let (y, m, dd) = if fx.len() >= 10 {
            (
                fx[0..4].parse::<i32>().unwrap_or(0),
                fx[5..7].parse::<i32>().unwrap_or(1),
                fx[8..10].parse::<i32>().unwrap_or(1),
            )
        } else {
            (0, 1, 1)
        };
        let date = if fx.len() > 6 {
            fx[5..].replace('-', "/")
        } else {
            fx.clone()
        };
        // 前三天用「今天 / 明天 / 后天」，其余用周几
        let week = match i {
            0 => "今天".to_string(),
            1 => "明天".to_string(),
            2 => "后天".to_string(),
            _ => crate::calendar::weekday_name(y, m, dd).to_string(),
        };
        out.push(Day {
            week,
            date,
            icon_day: s(d, "iconDay"),
            icon_night: s(d, "iconNight"),
            text_day: s(d, "textDay"),
            text_night: s(d, "textNight"),
            tmin: s(d, "tempMin"),
            tmax: s(d, "tempMax"),
        });
    }
    w.daily = out;
    w.sunrise = sunrise;
    w.sunset = sunset;
    if let Some(d) = w.daily.first() {
        w.min = d.tmin.clone();
        w.max = d.tmax.clone();
    }
    Ok(())
}

fn parse_hourly(root: &Value, w: &mut Weather) -> Result<(), String> {
    check_code(root)?;
    let hourly = root
        .get("hourly")
        .and_then(|h| h.as_array())
        .ok_or("缺少 hourly")?;
    let mut out = Vec::new();
    for h in hourly.iter().take(12) {
        let ft = s(h, "fxTime");
        let hour = if ft.len() >= 13 {
            let hv = ft[11..13].parse::<i32>().unwrap_or(0) % 24;
            format!("{hv}时")
        } else {
            String::new()
        };
        out.push(Hour {
            hour,
            temp: s(h, "temp"),
            icon: s(h, "icon"),
            text: s(h, "text"),
        });
    }
    w.hourly = out;
    Ok(())
}

struct QwCache {
    key: String,
    weather: Weather,
    daily_at: Option<Instant>,
    hourly_at: Option<Instant>,
}

static QW_CACHE: Mutex<Option<QwCache>> = Mutex::new(None);

/// 直连和风 v7：实时每 5 分钟；小时每 30 分钟；7 日每 1 小时；force=true 全部重拉。
/// 不再调用空气质量接口；cancelled 用于配置反复切换时让旧请求立即退出，不占网络也不写回旧位置缓存。
pub fn fetch_weather(cfg: &NetCfg, force: bool, cancelled: &dyn Fn() -> bool) -> Option<Weather> {
    let host = normalize_host(&cfg.qweather_host)?;
    let loc = match cfg.weather_location() {
        Some(l) => l,
        None => {
            eprintln!("[weather] 未配置有效的天气位置（城市编码或经纬度）");
            return None;
        }
    };
    let token = match make_jwt(cfg) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[weather] 生成和风 JWT 失败: {e}");
            return None;
        }
    };
    if cancelled() {
        return None;
    }
    let key = format!("{host}|{loc}");
    // 只在读写缓存时短暂加锁，网络请求期间不持锁，避免旧请求把新请求堵在锁外
    let (mut wx, mut daily_at, mut hourly_at) = {
        let guard = match QW_CACHE.lock() {
            Ok(g) => g,
            Err(_) => return None,
        };
        match guard.as_ref() {
            Some(c) if c.key == key => (c.weather.clone(), c.daily_at, c.hourly_at),
            _ => (Weather::default(), None, None),
        }
    };
    if wx.city.is_empty() {
        if let Some(name) = lookup_city(&host, &token, &loc, cancelled) {
            wx.city = name;
        }
        if cancelled() {
            return None;
        }
    }
    let now_i = Instant::now();
    let now_res = qw_get(
        &host,
        &token,
        &format!("/v7/weather/now?location={loc}&lang=zh"),
    )
    .and_then(|v| parse_now(&v, &mut wx));
    if cancelled() {
        return None;
    }
    if let Err(e) = now_res {
        eprintln!("[weather] 实时天气获取失败: {e}");
        return None;
    }
    let today = today_mmdd();
    let date_changed =
        !today.is_empty() && wx.daily.first().map(|d| d.date.as_str()) != Some(today.as_str());
    let need_daily = force
        || date_changed
        || daily_at.is_none_or(|t| now_i.duration_since(t) >= Duration::from_secs(3600));
    if need_daily {
        if cancelled() {
            return None;
        }
        let res = qw_get(
            &host,
            &token,
            &format!("/v7/weather/7d?location={loc}&lang=zh"),
        )
        .and_then(|v| parse_daily(&v, &mut wx));
        if cancelled() {
            return None;
        }
        match res {
            Ok(()) => daily_at = Some(now_i),
            Err(e) => {
                eprintln!("[weather] 7 日预报获取失败（保留旧数据）: {e}");
                if wx.daily.is_empty() {
                    return None;
                }
            }
        }
    }
    let need_hourly =
        force || hourly_at.is_none_or(|t| now_i.duration_since(t) >= Duration::from_secs(1800));
    if need_hourly {
        if cancelled() {
            return None;
        }
        let res = qw_get(
            &host,
            &token,
            &format!("/v7/weather/24h?location={loc}&lang=zh"),
        )
        .and_then(|v| parse_hourly(&v, &mut wx));
        if cancelled() {
            return None;
        }
        match res {
            Ok(()) => hourly_at = Some(now_i),
            Err(e) => {
                eprintln!("[weather] 小时预报获取失败（保留旧数据）: {e}");
                if wx.hourly.is_empty() {
                    return None;
                }
            }
        }
    }
    if cancelled() {
        return None;
    }
    if let Some(d) = wx.daily.first() {
        wx.min = d.tmin.clone();
        wx.max = d.tmax.clone();
    }
    eprintln!("[weather] 更新成功 [{}] {}° {}", wx.city, wx.temp, wx.text);
    let out = wx.clone();
    let mut guard = match QW_CACHE.lock() {
        Ok(g) => g,
        Err(_) => return None,
    };
    if cancelled() {
        return None;
    }
    *guard = Some(QwCache {
        key,
        weather: wx,
        daily_at,
        hourly_at,
    });
    Some(out)
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 一次 SNTP 查询（纯 std，UDP 123）：返回 服务器时刻-本地时刻 的毫秒偏移
fn ntp_offset(host: &str, timeout: std::time::Duration) -> Option<(i64, i64)> {
    use std::net::{ToSocketAddrs, UdpSocket};
    let addrs: Vec<_> = (host, 123u16).to_socket_addrs().ok()?.collect();
    for addr in addrs {
        let bind = if addr.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let sock = match UdpSocket::bind(bind) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if sock.set_read_timeout(Some(timeout)).is_err() {
            continue;
        }
        let mut req = [0u8; 48];
        req[0] = 0x1B; // LI=0, VN=3, Mode=3(client)
        let t0 = now_ms();
        if sock.send_to(&req, addr).is_err() {
            continue;
        }
        let mut buf = [0u8; 48];
        let n = match sock.recv_from(&mut buf) {
            Ok((n, _)) => n,
            Err(_) => continue,
        };
        let t1 = now_ms();
        if n < 48 {
            continue;
        }
        // 服务器发回时刻：bytes 40..44 为 1900 起的秒数，44..48 为小数部分
        let secs = u32::from_be_bytes([buf[40], buf[41], buf[42], buf[43]]) as i64;
        let frac = u32::from_be_bytes([buf[44], buf[45], buf[46], buf[47]]) as i64;
        if secs == 0 {
            continue;
        }
        let server_ms = (secs - 2_208_988_800) * 1000 + frac * 1000 / 0x1_0000_0000;
        return Some((server_ms - (t0 + (t1 - t0) / 2), t1 - t0));
    }
    None
}

/// HTTP 兜底：从 JSON 里取毫秒时间戳
fn http_offset(url: &str, key: Option<&str>) -> Option<i64> {
    let t0 = now_ms();
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .ok()?;
    let body = resp.into_string().ok()?;
    let t1 = now_ms();
    let server_ms = match key {
        Some(k) => {
            let v: serde_json::Value = serde_json::from_str(&body).ok()?;
            let raw = v.get(k)?;
            raw.as_i64()
                .or_else(|| raw.as_str().and_then(|s| s.parse::<i64>().ok()))?
        }
        None => {
            let secs: f64 = body.trim().parse().ok()?;
            if !secs.is_finite() || secs <= 0.0 {
                return None;
            }
            (secs * 1000.0) as i64
        }
    };
    if server_ms <= 0 {
        return None;
    }
    Some(server_ms - (t0 + (t1 - t0) / 2))
}

/// 校时：国内 NTP → 苏宁 HTTP → Akamai 兜底
pub fn sync_time() -> Option<i64> {
    // 三家国内 NTP 都问一遍，取 RTT 最小的那次（RTT/2 就是最大误差来源）
    let mut best: Option<(i64, i64, &str)> = None;
    for host in NTP_HOSTS {
        if let Some((off, rtt)) = ntp_offset(host, std::time::Duration::from_secs(3)) {
            if best.map(|(_, r, _)| rtt < r).unwrap_or(true) {
                best = Some((off, rtt, host));
            }
            // 已经很快了就不再多问，省掉启动时的等待
            if rtt < 60 {
                break;
            }
        }
    }
    if let Some((off, rtt, host)) = best {
        eprintln!("[time] NTP {host} 成功 rtt={rtt}ms");
        set_time_offset(off);
        return Some(off);
    }
    if let Some(off) = http_offset(TIME_URL_SUNING, Some("currentTime")) {
        eprintln!("[time] HTTP {} 成功", TIME_URL_SUNING);
        set_time_offset(off);
        return Some(off);
    }
    if let Some(off) = http_offset(TIME_URL_AKAMAI, None) {
        eprintln!("[time] HTTP {} 成功", TIME_URL_AKAMAI);
        set_time_offset(off);
        return Some(off);
    }
    eprintln!("[time] 所有时间源都失败，暂用本机时钟");
    None
}
