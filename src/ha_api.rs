//! Home Assistant 只读 REST 客户端：轮询实体状态并映射到面板显示
use crate::config::HaCfg;
use crate::ha::{self, AcMode, FanSpeed, HumMode, TileKind};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

pub fn configured(cfg: &HaCfg) -> bool {
    cfg.configured()
}

/// Home Assistant 设备注册表中的设备（聚合其下受支持实体，只选一个主控实体建卡）
#[derive(Clone, Debug, PartialEq)]
pub struct HaDevice {
    pub id: String,
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    /// 设备对应的主控实体（每个设备只生成这一张卡片）
    pub primary: HaEntity,
    /// 该设备下识别到的受支持实体数量
    pub entity_count: usize,
    /// 同设备需要合并到卡片上的补充实体（温湿度计的温度+湿度）
    pub extra_entity_ids: Vec<String>,
}

fn is_temp_entity(e: &HaEntity) -> bool {
    let dc = e
        .attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    let unit = e.unit.to_ascii_lowercase();
    dc.eq_ignore_ascii_case("temperature")
        || unit.contains("°c")
        || unit.contains('℃')
        || unit.contains("°f")
        || unit == "c"
        || e.attributes.get("temperature").is_some()
        || e.attributes.get("current_temperature").is_some()
}

fn is_humidity_entity(e: &HaEntity) -> bool {
    let dc = e
        .attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    if dc.eq_ignore_ascii_case("humidity") {
        return true;
    }
    // 有明确非湿度 device_class（如 battery）的不按名称猜测
    if !dc.is_empty() {
        return false;
    }
    let unit = e.unit.to_ascii_lowercase();
    if unit != "%" && unit != "％" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    let name = e.name.to_ascii_lowercase();
    id.contains("humid")
        || name.contains("humidity")
        || name.contains("相对湿度")
        || name.contains(" 湿度")
        || name == "湿度"
}

/// 由支持面板卡片的实体域推导卡片类型
pub fn entity_kind(e: &HaEntity) -> Option<TileKind> {
    match e.domain() {
        "climate" => Some(TileKind::Ac),
        "humidifier" => Some(TileKind::Humidifier),
        "switch" => Some(TileKind::Socket),
        "scene" | "script" => Some(TileKind::Scene),
        "camera" => Some(TileKind::Camera),
        "sensor" => (is_temp_entity(e) || is_humidity_entity(e)).then_some(TileKind::Sensor),
        "media_player" => {
            let hint = format!("{} {}", e.entity_id, e.name).to_ascii_lowercase();
            let is_tv = e
                .attributes
                .get("device_class")
                .and_then(|v| v.as_str())
                .is_some_and(|v| v.to_ascii_lowercase().contains("tv"))
                || hint.contains("tv")
                || e.name.contains("电视");
            Some(if is_tv {
                TileKind::Tv
            } else {
                TileKind::Speaker
            })
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HaEntity {
    pub entity_id: String,
    pub state: String,
    pub name: String,
    pub unit: String,
    pub attributes: Value,
}

impl HaEntity {
    pub fn domain(&self) -> &str {
        self.entity_id.split_once('.').map(|(d, _)| d).unwrap_or("")
    }

    pub fn attr_f64(&self, keys: &[&str]) -> Option<f64> {
        attr_f64(&self.attributes, keys)
    }
}

fn attr_f64(attrs: &Value, keys: &[&str]) -> Option<f64> {
    for key in keys {
        let Some(v) = attrs.get(*key) else { continue };
        if let Some(f) = v.as_f64() {
            return Some(f);
        }
        if let Some(s) = v.as_str() {
            if let Ok(f) = s.trim().parse::<f64>() {
                return Some(f);
            }
        }
    }
    None
}

fn valid_state(state: &str) -> bool {
    !matches!(state.trim(), "" | "unavailable" | "unknown" | "none")
}

fn http_client() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout_read(Duration::from_secs(5))
        .timeout_write(Duration::from_secs(5))
        .build()
}

fn request_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("Home Assistant 返回 HTTP {code}"),
        ureq::Error::Transport(t) => format!("连接 Home Assistant 失败：{t}"),
    }
}

fn api_base(cfg: &HaCfg) -> Result<(String, String), String> {
    let base = cfg.url.trim().trim_end_matches('/').to_string();
    let token = cfg.token.trim().to_string();
    if base.is_empty() || token.is_empty() {
        return Err("未配置 Home Assistant 地址或长期访问令牌".into());
    }
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err("Home Assistant 地址需以 http:// 或 https:// 开头".into());
    }
    Ok((base, token))
}

/// 只读获取全部实体（GET /api/states），不会调用任何服务
pub fn fetch_states(cfg: &HaCfg) -> Result<Vec<HaEntity>, String> {
    let (base, token) = api_base(cfg)?;
    let resp = http_client()
        .get(&format!("{base}/api/states"))
        .set("Authorization", &format!("Bearer {token}"))
        .set("Accept", "application/json")
        .call()
        .map_err(request_error)?;
    let val: Value = resp
        .into_json()
        .map_err(|e| format!("解析 Home Assistant 响应失败：{e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Home Assistant 响应格式不是实体列表".to_string())?;
    let mut entities = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(entity_id) = obj.get("entity_id").and_then(Value::as_str) else {
            continue;
        };
        let entity_id = entity_id.trim();
        if entity_id.is_empty() {
            continue;
        }
        let state = match obj.get("state") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let attributes = obj.get("attributes").cloned().unwrap_or(Value::Null);
        let name = attributes
            .get("friendly_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(entity_id)
            .to_string();
        let unit = attributes
            .get("unit_of_measurement")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        entities.push(HaEntity {
            entity_id: entity_id.to_string(),
            state,
            name,
            unit,
            attributes,
        });
    }
    entities.sort_by(|a, b| a.entity_id.cmp(&b.entity_id));
    Ok(entities)
}

type Ws = WebSocket<MaybeTlsStream<std::net::TcpStream>>;

fn ws_read_json(ws: &mut Ws) -> Result<Value, String> {
    loop {
        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    return Ok(v);
                }
            }
            Ok(Message::Ping(_))
            | Ok(Message::Pong(_))
            | Ok(Message::Binary(_))
            | Ok(Message::Frame(_)) => {}
            Ok(Message::Close(_)) => return Err("Home Assistant WebSocket 连接已关闭".into()),
            Err(e) => return Err(format!("读取 Home Assistant WebSocket 失败：{e}")),
        }
    }
}

fn ws_command(ws: &mut Ws, id: u64, kind: &str) -> Result<Value, String> {
    let payload = serde_json::json!({ "id": id, "type": kind });
    ws.send(Message::Text(payload.to_string()))
        .map_err(|e| format!("发送 Home Assistant WebSocket 命令失败：{e}"))?;
    loop {
        let v = ws_read_json(ws)?;
        if v.get("id").and_then(Value::as_u64) == Some(id) {
            if v.get("success").and_then(Value::as_bool) == Some(true) {
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
            let err = v
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(format!("Home Assistant 命令 {kind} 失败：{err}"));
        }
    }
}

fn entity_priority(e: &HaEntity) -> u8 {
    match entity_kind(e) {
        Some(TileKind::Sensor) => {
            if is_temp_entity(e) {
                7
            } else {
                8
            }
        }
        Some(kind) => kind_priority(kind),
        None => 99,
    }
}

fn kind_priority(kind: TileKind) -> u8 {
    match kind {
        TileKind::Ac => 0,
        TileKind::Tv => 1,
        TileKind::Speaker => 2,
        TileKind::Camera => 3,
        TileKind::Humidifier => 4,
        TileKind::Socket => 5,
        TileKind::Scene => 6,
        TileKind::Sensor => 7,
    }
}

fn build_devices_from_registry(
    dev_list: &Value,
    ent_list: &Value,
    states: &[HaEntity],
) -> Result<Vec<HaDevice>, String> {
    let mut excluded: HashSet<String> = HashSet::new();
    let mut dev_of: HashMap<String, String> = HashMap::new();
    if let Some(arr) = ent_list.as_array() {
        for item in arr {
            let Some(eid) = item.get("entity_id").and_then(Value::as_str) else {
                continue;
            };
            let disabled = item.get("disabled_by").and_then(Value::as_str).is_some();
            let hidden = item.get("hidden_by").and_then(Value::as_str).is_some();
            let category = item
                .get("entity_category")
                .and_then(Value::as_str)
                .is_some();
            if disabled || hidden || category {
                excluded.insert(eid.to_string());
                continue;
            }
            if let Some(did) = item
                .get("device_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                dev_of.insert(eid.to_string(), did.to_string());
            }
        }
    }

    let mut groups: HashMap<String, Vec<HaEntity>> = HashMap::new();
    for e in states {
        if entity_kind(e).is_none() || excluded.contains(&e.entity_id) {
            continue;
        }
        if let Some(did) = dev_of.get(&e.entity_id) {
            groups.entry(did.clone()).or_default().push(e.clone());
        }
    }

    let mut out = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    if let Some(arr) = dev_list.as_array() {
        for item in arr {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(grp) = groups.get(id) else {
                continue;
            };
            let Some(primary) = grp.iter().min_by_key(|e| entity_priority(e)).cloned() else {
                continue;
            };
            // 温湿度计设备：温度主控 + 湿度补充（或反过来），避免同设备其他传感器互相覆盖
            let extra_entity_ids = if entity_kind(&primary) == Some(TileKind::Sensor) {
                let primary_is_temp = is_temp_entity(&primary);
                grp.iter()
                    .filter(|e| {
                        e.entity_id != primary.entity_id
                            && if primary_is_temp {
                                is_humidity_entity(e) && !is_temp_entity(e)
                            } else {
                                is_temp_entity(e) && !is_humidity_entity(e)
                            }
                    })
                    .map(|e| e.entity_id.clone())
                    .collect()
            } else {
                Vec::new()
            };
            for e in grp {
                used.insert(e.entity_id.clone());
            }
            let reg_name = item
                .get("name_by_user")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    item.get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("")
                .to_string();
            let manufacturer = item
                .get("manufacturer")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let model = item
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let name = if !reg_name.is_empty() {
                reg_name
            } else if !manufacturer.is_empty() && !model.is_empty() {
                format!("{manufacturer} {model}")
            } else if !model.is_empty() {
                model.clone()
            } else {
                primary.name.clone()
            };
            out.push(HaDevice {
                id: id.to_string(),
                name,
                manufacturer,
                model,
                primary,
                entity_count: grp.len(),
                extra_entity_ids,
            });
        }
    }

    // 不属于任何设备注册表条目的受支持实体（例如场景、辅助元素等）单独作为一项
    for e in states {
        if entity_kind(e).is_none()
            || excluded.contains(&e.entity_id)
            || used.contains(&e.entity_id)
        {
            continue;
        }
        out.push(HaDevice {
            id: e.entity_id.clone(),
            name: e.name.clone(),
            manufacturer: String::new(),
            model: String::new(),
            primary: e.clone(),
            entity_count: 1,
            extra_entity_ids: Vec::new(),
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(out)
}

fn fetch_registry_via_ws(cfg: &HaCfg, states: &[HaEntity]) -> Result<Vec<HaDevice>, String> {
    let base = cfg.url.trim().trim_end_matches('/');
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return Err("Home Assistant 地址需以 http:// 或 https:// 开头".into());
    };
    let url = format!("{ws_base}/api/websocket");
    let (mut ws, _) = tungstenite::connect(url.as_str())
        .map_err(|e| format!("连接 Home Assistant WebSocket 失败：{e}"))?;
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
            let _ = s.set_write_timeout(Some(Duration::from_secs(8)));
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(Some(Duration::from_secs(8)));
            let _ = s.sock.set_write_timeout(Some(Duration::from_secs(8)));
        }
        _ => {}
    }
    let first = ws_read_json(&mut ws)?;
    match first.get("type").and_then(Value::as_str) {
        Some("auth_required") => {
            let payload = serde_json::json!({
                "type": "auth",
                "access_token": cfg.token.trim(),
            });
            ws.send(Message::Text(payload.to_string()))
                .map_err(|e| format!("发送 WebSocket 认证失败：{e}"))?;
            let auth = ws_read_json(&mut ws)?;
            match auth.get("type").and_then(Value::as_str) {
                Some("auth_ok") => {}
                Some("auth_invalid") => return Err("Home Assistant 令牌认证失败".into()),
                _ => return Err("Home Assistant WebSocket 认证响应异常".into()),
            }
        }
        Some("auth_ok") => {}
        _ => return Err("Home Assistant WebSocket 握手响应异常".into()),
    }
    let dev_list = ws_command(&mut ws, 1, "config/device_registry/list")?;
    let ent_list = ws_command(&mut ws, 2, "config/entity_registry/list")?;
    let _ = ws.close(None);
    build_devices_from_registry(&dev_list, &ent_list, states)
}

/// 通过 REST 获取实时状态 + WebSocket 获取设备/实体注册表，返回按设备聚合的列表
pub fn fetch_snapshot(cfg: &HaCfg) -> Result<(Vec<HaEntity>, Vec<HaDevice>), String> {
    let states = fetch_states(cfg)?;
    let devices = fetch_registry_via_ws(cfg, &states)?;
    Ok((states, devices))
}

/// 将只读轮询结果写入本地展示模型；未绑定或无对应实体的卡片保持原值
fn apply_sensor_entity(sensor: &mut ha::Sensor, e: &HaEntity) {
    let mut have_temp = false;
    if let Some(v) = e.attr_f64(&["temperature", "current_temperature"]) {
        sensor.temp_c = Some(v);
        have_temp = true;
    }
    if let Some(v) = e.attr_f64(&["humidity", "current_humidity"]) {
        sensor.hum = Some(v.round().clamp(0.0, 100.0) as i32);
    }
    if let Ok(v) = e.state.trim().parse::<f64>() {
        let unit = e.unit.to_ascii_lowercase();
        if unit.contains("°c") || unit.contains('℃') || unit == "c" {
            if !have_temp {
                sensor.temp_c = Some(v);
            }
        } else if unit.contains("°f") || unit == "f" {
            if !have_temp {
                sensor.temp_c = Some((v - 32.0) * 5.0 / 9.0);
            }
        } else if unit == "%" || unit == "％" {
            sensor.hum = Some(v.round().clamp(0.0, 100.0) as i32);
        }
    }
}

pub fn apply_to_demo(d: &mut ha::Demo, entities: &[HaEntity]) {
    let find = |id: &str| entities.iter().find(|e| e.entity_id == id);
    for tile in &d.layout.tiles {
        if tile.kind == TileKind::Sensor {
            let Some(ha::DeviceState::Sensor(sensor)) = d.states.get_mut(&tile.id) else {
                continue;
            };
            let mut ids: Vec<&str> = Vec::new();
            if let Some(id) = tile.entity_id.as_deref() {
                ids.push(id);
            }
            for x in &tile.extra_entity_ids {
                ids.push(x.as_str());
            }
            for id in ids {
                let Some(e) = find(id) else { continue };
                if !valid_state(&e.state) {
                    continue;
                }
                apply_sensor_entity(sensor, e);
            }
            continue;
        }
        let Some(id) = tile.entity_id.as_deref() else {
            continue;
        };
        let Some(e) = find(id) else { continue };
        if !valid_state(&e.state) {
            continue;
        }
        let Some(state) = d.states.get_mut(&tile.id) else {
            continue;
        };
        match state {
            ha::DeviceState::Ac(ac) => {
                ac.on = e.state != "off";
                if let Some(t) = e.attr_f64(&["temperature"]) {
                    ac.target = t.round().clamp(16.0, 30.0) as i32;
                }
                if let Some(t) = e.attr_f64(&["current_temperature"]) {
                    ac.room_c = t;
                }
                let mode = e
                    .attributes
                    .get("hvac_mode")
                    .and_then(Value::as_str)
                    .unwrap_or(&e.state)
                    .to_ascii_lowercase();
                ac.mode = match mode.as_str() {
                    "heat" | "heating" => Some(AcMode::Heat),
                    "cool" | "cooling" => Some(AcMode::Cool),
                    "fan_only" | "fan" => Some(AcMode::Fan),
                    "dry" => Some(AcMode::Dry),
                    _ => None,
                }
                .unwrap_or(ac.mode);
                let fan = e
                    .attributes
                    .get("fan_mode")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                ac.fan = match fan.as_str() {
                    "auto" | "自动" => Some(FanSpeed::Auto),
                    "low" | "一档" | "二档" => Some(FanSpeed::Low),
                    "medium" | "mid" | "三档" | "四档" => Some(FanSpeed::Mid),
                    "high" | "五档" | "六档" | "七档" => Some(FanSpeed::High),
                    _ => None,
                }
                .unwrap_or(ac.fan);
            }
            ha::DeviceState::Humidifier(hum) => {
                hum.on = e.state != "off";
                if let Some(v) = e.attr_f64(&["humidity", "target_humidity"]) {
                    hum.target_rh = v.round().clamp(0.0, 100.0) as i32;
                }
                if let Some(v) = e.attr_f64(&["current_humidity"]) {
                    hum.room_rh = v.round().clamp(0.0, 100.0) as i32;
                }
                let mode = e
                    .attributes
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                hum.mode = match mode.as_str() {
                    "smart" | "auto" => Some(HumMode::Smart),
                    "sleep" => Some(HumMode::Sleep),
                    "strong" | "boost" => Some(HumMode::Strong),
                    _ => None,
                }
                .unwrap_or(hum.mode);
                hum.water_pct = e
                    .attr_f64(&["water_level", "water_pct", "water_percent"])
                    .map(|v| v.round().clamp(0.0, 100.0) as i32);
            }
            ha::DeviceState::Sensor(_) => {}
            ha::DeviceState::Socket(sock) => {
                sock.on = e.state == "on";
                if sock.on {
                    if let Some(v) = e.attr_f64(&["current_power_w", "power_w", "current_power"]) {
                        sock.power_w = v.max(0.0);
                    }
                } else {
                    sock.power_w = 0.0;
                }
                if let Some(v) = e.attr_f64(&["today_energy_kwh", "today_kwh"]) {
                    sock.today_kwh = v.max(0.0);
                }
            }
            ha::DeviceState::Scene(_) => {}
            ha::DeviceState::Tv(tv) => {
                tv.on = matches!(
                    e.state.as_str(),
                    "on" | "playing" | "paused" | "idle" | "buffering"
                );
                if let Some(v) = e.attr_f64(&["volume_level"]) {
                    tv.volume = (v * 50.0).round().clamp(0.0, 50.0) as i32;
                }
                if let Some(src) = e.attributes.get("source").and_then(Value::as_str) {
                    if let Some(i) = ha::Tv::SOURCES.iter().position(|s| *s == src) {
                        tv.source_idx = i;
                    }
                }
            }
            ha::DeviceState::Speaker(sp) => {
                sp.on = !matches!(e.state.as_str(), "off" | "standby");
                sp.playing = e.state == "playing";
                if let Some(v) = e.attr_f64(&["volume_level"]) {
                    sp.volume = (v * 40.0).round().clamp(0.0, 40.0) as i32;
                }
            }
            ha::DeviceState::Camera(cam) => {
                cam.online = !matches!(e.state.as_str(), "off" | "idle" | "unavailable")
                    || e.state == "streaming"
                    || e.state == "recording";
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ha::{self, Layout};
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn test_layout() -> Layout {
        let tile = |id: &str, kind: ha::TileKind, label: &str, col| ha::Tile {
            id: id.into(),
            kind,
            slot: 0,
            label: label.into(),
            visible: true,
            page: 0,
            col,
            row: 0,
            entity_id: None,
            extra_entity_ids: Vec::new(),
        };
        Layout {
            pages: 1,
            sensor_id: Some("sensor_living".into()),
            tiles: vec![
                tile("ac_living", ha::TileKind::Ac, "客厅空调", 0),
                tile("humid_living", ha::TileKind::Humidifier, "客厅加湿器", 10),
                tile("sensor_living", ha::TileKind::Sensor, "客厅温湿度", 18),
                tile("socket_living", ha::TileKind::Socket, "客厅插座", 20),
            ],
        }
    }

    fn sample_entities() -> Vec<HaEntity> {
        vec![
            HaEntity {
                entity_id: "climate.living".into(),
                state: "cool".into(),
                name: "客厅空调".into(),
                unit: String::new(),
                attributes: json!({
                    "temperature": 25,
                    "current_temperature": 24.6,
                    "hvac_mode": "cool",
                    "fan_mode": "high"
                }),
            },
            HaEntity {
                entity_id: "sensor.living_temp".into(),
                state: "22.5".into(),
                name: "客厅温度".into(),
                unit: "°C".into(),
                attributes: json!({ "temperature": 22.5, "humidity": 51 }),
            },
            HaEntity {
                entity_id: "switch.socket_a".into(),
                state: "on".into(),
                name: "客厅插座".into(),
                unit: String::new(),
                attributes: json!({ "current_power_w": 35.2 }),
            },
        ]
    }

    #[test]
    fn fetch_states_uses_read_only_get_and_bearer_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = json!([
            {
                "entity_id": "sensor.living_temp",
                "state": "22.5",
                "attributes": { "friendly_name": "客厅温度", "unit_of_measurement": "°C" }
            },
            {
                "entity_id": "climate.living",
                "state": "cool",
                "attributes": { "friendly_name": "客厅空调", "temperature": 25 }
            }
        ])
        .to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let mut req = Vec::new();
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                if req.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&req).to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
            req
        });
        let cfg = HaCfg {
            url: format!("http://{}", addr),
            token: "test-token".into(),
        };
        let entities = fetch_states(&cfg).unwrap();
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /api/states "));
        assert!(req.contains("Authorization: Bearer test-token"));
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].entity_id, "climate.living");
        assert_eq!(entities[1].unit, "°C");
    }

    #[test]
    fn apply_to_demo_maps_bound_entities_only() {
        let mut layout = test_layout();
        for t in &mut layout.tiles {
            match t.id.as_str() {
                "ac_living" => t.entity_id = Some("climate.living".into()),
                "sensor_living" => t.entity_id = Some("sensor.living_temp".into()),
                "socket_living" => t.entity_id = Some("switch.socket_a".into()),
                _ => {}
            }
        }
        let mut d = ha::Demo::with_layout(layout);
        apply_to_demo(&mut d, &sample_entities());
        let Some(ha::DeviceState::Ac(ac)) = d.states.get("ac_living") else {
            panic!("ac missing");
        };
        assert!(ac.on);
        assert_eq!(ac.target, 25);
        assert!((ac.room_c - 24.6).abs() < 1e-6);
        assert_eq!(ac.mode, ha::AcMode::Cool);
        assert_eq!(ac.fan, ha::FanSpeed::High);
        let Some(ha::DeviceState::Sensor(sensor)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        assert!((sensor.temp_c.unwrap() - 22.5).abs() < 1e-6);
        assert_eq!(sensor.hum, Some(51));
        let Some(ha::DeviceState::Socket(sock)) = d.states.get("socket_living") else {
            panic!("socket missing");
        };
        assert!(sock.on);
        assert!((sock.power_w - 35.2).abs() < 1e-6);
        // 未绑定卡片保持本地模拟值
        let Some(ha::DeviceState::Humidifier(hum)) = d.states.get("humid_living") else {
            panic!("humid missing");
        };
        assert_eq!(hum.target_rh, 55);
    }

    #[test]
    fn apply_to_demo_skips_unavailable_state() {
        let mut layout = test_layout();
        for t in &mut layout.tiles {
            if t.id == "sensor_living" {
                t.entity_id = Some("sensor.living_temp".into());
            }
        }
        let mut d = ha::Demo::with_layout(layout);
        let Some(ha::DeviceState::Sensor(before)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        let before = before.temp_c;
        let entities = vec![HaEntity {
            entity_id: "sensor.living_temp".into(),
            state: "unavailable".into(),
            name: "x".into(),
            unit: "°C".into(),
            attributes: json!({}),
        }];
        apply_to_demo(&mut d, &entities);
        let Some(ha::DeviceState::Sensor(after)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        assert_eq!(after.temp_c, before);
        assert_eq!(after.hum, None);
    }

    #[test]
    fn fetch_snapshot_groups_devices_and_picks_primary() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let states = json!([
            {"entity_id":"climate.living","state":"cool","attributes":{"friendly_name":"客厅空调实体","temperature":25}},
            {"entity_id":"sensor.living_temp","state":"22.5","attributes":{"friendly_name":"客厅温度","unit_of_measurement":"°C","temperature":22.5}},
            {"entity_id":"switch.socket_living","state":"on","attributes":{"friendly_name":"客厅插座"}}
        ])
        .to_string();
        let server = std::thread::spawn(move || {
            // 1) REST /api/states
            let (mut rest, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let mut req = Vec::new();
            loop {
                let n = rest.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                if req.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                states.len(), states
            );
            rest.write_all(resp.as_bytes()).unwrap();
            drop(rest);

            // 2) WebSocket /api/websocket
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            ws.send(tungstenite::Message::Text(
                json!({"type":"auth_required","ha_version":"2024.1"}).to_string(),
            ))
            .unwrap();
            let mut authed = false;
            let mut cmds = 0usize;
            while cmds < 2 {
                let msg = ws.read().unwrap();
                let tungstenite::Message::Text(text) = msg else {
                    continue;
                };
                let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                match v.get("type").and_then(|x| x.as_str()) {
                    Some("auth") => {
                        assert_eq!(
                            v.get("access_token").and_then(|x| x.as_str()),
                            Some("test-token")
                        );
                        ws.send(tungstenite::Message::Text(
                            json!({"type":"auth_ok"}).to_string(),
                        ))
                        .unwrap();
                        authed = true;
                    }
                    Some("config/device_registry/list") if authed => {
                        let id = v.get("id").and_then(|x| x.as_u64()).unwrap();
                        let result = json!([
                            {"id":"dev_ac","name":"客厅空调设备","name_by_user":"客厅空调","manufacturer":"Xiaomi","model":"M1"}
                        ]);
                        ws.send(tungstenite::Message::Text(
                            json!({"id":id,"type":"result","success":true,"result":result})
                                .to_string(),
                        ))
                        .unwrap();
                        cmds += 1;
                    }
                    Some("config/entity_registry/list") if authed => {
                        let id = v.get("id").and_then(|x| x.as_u64()).unwrap();
                        let result = json!([
                            {"entity_id":"climate.living","device_id":"dev_ac"},
                            {"entity_id":"sensor.living_temp","device_id":"dev_ac"},
                            {"entity_id":"switch.socket_living","device_id":null}
                        ]);
                        ws.send(tungstenite::Message::Text(
                            json!({"id":id,"type":"result","success":true,"result":result})
                                .to_string(),
                        ))
                        .unwrap();
                        cmds += 1;
                    }
                    _ => {}
                }
            }
        });
        let cfg = HaCfg {
            url: format!("http://{}", addr),
            token: "test-token".into(),
        };
        let (_states, devices) = fetch_snapshot(&cfg).unwrap();
        server.join().unwrap();
        assert_eq!(devices.len(), 2);
        let ac = devices.iter().find(|d| d.id == "dev_ac").unwrap();
        assert_eq!(ac.name, "客厅空调");
        assert_eq!(ac.primary.entity_id, "climate.living");
        assert_eq!(ac.entity_count, 2);
        let sw = devices
            .iter()
            .find(|d| d.id == "switch.socket_living")
            .unwrap();
        assert!(sw.entity_count == 1 && sw.primary.entity_id == "switch.socket_living");
    }

    #[test]
    fn apply_to_demo_refreshes_humidifier_attributes() {
        let mut layout = test_layout();
        for t in &mut layout.tiles {
            if t.id == "humid_living" {
                t.entity_id = Some("humidifier.xiaomi_test".into());
            }
        }
        let mut d = ha::Demo::with_layout(layout);
        let entities = vec![HaEntity {
            entity_id: "humidifier.xiaomi_test".into(),
            state: "on".into(),
            name: "加湿器".into(),
            unit: String::new(),
            attributes: json!({
                "current_humidity": 85,
                "humidity": 70,
                "mode": "boost"
            }),
        }];
        apply_to_demo(&mut d, &entities);
        let Some(ha::DeviceState::Humidifier(h)) = d.states.get("humid_living") else {
            panic!("humidifier missing");
        };
        assert!(h.on);
        assert_eq!(h.room_rh, 85);
        assert_eq!(h.target_rh, 70);
        assert_eq!(h.mode, ha::HumMode::Strong);
        assert_eq!(h.water_pct, None);
    }

    #[test]
    fn sensor_card_combines_temperature_and_humidity_entities() {
        assert!(entity_kind(&HaEntity {
            entity_id: "sensor.mini_battery_level".into(),
            state: "100".into(),
            name: "电池电量".into(),
            unit: "%".into(),
            attributes: json!({"device_class":"battery"}),
        })
        .is_none());
        let mut layout = test_layout();
        for t in &mut layout.tiles {
            if t.id == "sensor_living" {
                t.entity_id = Some("sensor.mini_temperature".into());
                t.extra_entity_ids = vec!["sensor.mini_relative_humidity".into()];
            }
        }
        let mut d = ha::Demo::with_layout(layout);
        let entities = vec![
            HaEntity {
                entity_id: "sensor.mini_temperature".into(),
                state: "15.0".into(),
                name: "温度".into(),
                unit: "°C".into(),
                attributes: json!({"device_class":"temperature"}),
            },
            HaEntity {
                entity_id: "sensor.mini_relative_humidity".into(),
                state: "71".into(),
                name: "相对湿度".into(),
                unit: "%".into(),
                attributes: json!({"device_class":"humidity"}),
            },
        ];
        apply_to_demo(&mut d, &entities);
        let Some(ha::DeviceState::Sensor(s)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        assert_eq!(s.temp_c, Some(15.0));
        assert_eq!(s.hum, Some(71));
    }

    #[test]
    fn device_registry_groups_temp_humidity_device() {
        let states = vec![
            HaEntity {
                entity_id: "sensor.mini_temperature".into(),
                state: "15.0".into(),
                name: "温湿度计 温度".into(),
                unit: "°C".into(),
                attributes: json!({"device_class":"temperature"}),
            },
            HaEntity {
                entity_id: "sensor.mini_humidity".into(),
                state: "71".into(),
                name: "温湿度计 相对湿度".into(),
                unit: "%".into(),
                attributes: json!({"device_class":"humidity"}),
            },
            HaEntity {
                entity_id: "sensor.mini_battery_level".into(),
                state: "100".into(),
                name: "温湿度计 电池电量".into(),
                unit: "%".into(),
                attributes: json!({"device_class":"battery"}),
            },
        ];
        let dev_list = json!([{"id":"dev_th","name":"米家温湿度计"}]);
        let ent_list = json!([
            {"entity_id":"sensor.mini_temperature","device_id":"dev_th"},
            {"entity_id":"sensor.mini_humidity","device_id":"dev_th"},
            {"entity_id":"sensor.mini_battery_level","device_id":"dev_th"}
        ]);
        let devices = build_devices_from_registry(&dev_list, &ent_list, &states).unwrap();
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.name, "米家温湿度计");
        assert_eq!(d.primary.entity_id, "sensor.mini_temperature");
        assert_eq!(d.extra_entity_ids, vec!["sensor.mini_humidity"]);
        assert_eq!(d.entity_count, 2);
    }
}
