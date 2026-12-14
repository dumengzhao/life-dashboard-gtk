//! 天气抓取 + 时间同步
use serde_json::Value;

/// 天气接口只在用户配置里出现（见 config::NetCfg.weather_url），源码与二进制不含真实地址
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
    pub min: String,
    pub max: String,
    pub daily: Vec<Day>,
    pub hourly: Vec<Hour>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn parse_weather(root: &Value) -> Option<Weather> {
    let code = root.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
    if code != 200 {
        return None;
    }
    let data = root.get("data")?;
    let mut w = Weather::default();

    if let Some(city) = data.get("city") {
        w.city = format!("{} · {}", s(city, "city"), s(city, "district"));
    }

    let mut now_min = String::new();
    let mut now_max = String::new();

    if let Some(daily) = data.get("days").and_then(|d| d.get("daily")).and_then(|d| d.as_array()) {
        for (i, d) in daily.iter().take(7).enumerate() {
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
            let date = if fx.len() > 6 { fx[5..].to_string() } else { fx.clone() };
            let day = Day {
                week: crate::calendar::weekday_name(y, m, dd).to_string(),
                date,
                icon_day: s(d, "iconDay"),
                icon_night: s(d, "iconNight"),
                text_day: s(d, "textDay"),
                text_night: s(d, "textNight"),
                tmin: s(d, "tempMin"),
                tmax: s(d, "tempMax"),
            };
            if i == 0 {
                now_min = day.tmin.clone();
                now_max = day.tmax.clone();
            }
            w.daily.push(day);
        }
    }

    if let Some(now) = data.get("now") {
        if let Some(n) = now.get("now") {
            w.temp = s(n, "temp");
            w.text = s(n, "text");
            w.icon = s(n, "icon");
            w.min = now_min;
            w.max = now_max;
        }
        let up = s(now, "updateTime");
        if up.len() >= 16 {
            w.update = up[11..16].to_string();
        }
    }

    if let Some(hourly) = data.get("hours").and_then(|h| h.get("hourly")).and_then(|h| h.as_array()) {
        for h in hourly.iter().take(12) {
            let ft = s(h, "fxTime");
            let hour = if ft.len() >= 13 {
                let hv = ft[11..13].parse::<i32>().unwrap_or(0) % 24;
                format!("{}H", hv)
            } else {
                String::new()
            };
            w.hourly.push(Hour {
                hour,
                temp: s(h, "temp"),
                icon: s(h, "icon"),
                text: s(h, "text"),
            });
        }
    }

    Some(w)
}

/// base 为配置里的天气接口地址；为空表示未配置，直接返回 None
pub fn fetch_weather(base: &str) -> Option<Weather> {
    let base = base.trim();
    if base.is_empty() {
        return None;
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    let url = format!("{}{}_t={}", base, sep, now_ms());
    let resp = ureq::get(&url).timeout(std::time::Duration::from_secs(25)).call();
    match resp {
        Ok(r) => {
            let v: Value = r.into_json().ok()?;
            parse_weather(&v)
        }
        Err(e) => {
            eprintln!("[weather] 请求失败: {e}");
            None
        }
    }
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
        let bind = if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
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
        return Some(off);
    }
    if let Some(off) = http_offset(TIME_URL_SUNING, Some("currentTime")) {
        eprintln!("[time] HTTP {} 成功", TIME_URL_SUNING);
        return Some(off);
    }
    if let Some(off) = http_offset(TIME_URL_AKAMAI, None) {
        eprintln!("[time] HTTP {} 成功", TIME_URL_AKAMAI);
        return Some(off);
    }
    eprintln!("[time] 所有时间源都失败，暂用本机时钟");
    None
}
