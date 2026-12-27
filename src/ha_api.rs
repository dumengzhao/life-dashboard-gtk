//! Home Assistant 客户端：REST 全量状态 + WebSocket 设备注册表与 state_changed 订阅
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
    /// 同设备需要合并到卡片上的补充实体（温湿度计的温度+湿度、插座功率/电量）
    pub extra_entity_ids: Vec<String>,
    /// 该设备下所有未排除实体的 id（用于把旧布局里误绑的附属实体迁移到主控）
    pub all_entity_ids: Vec<String>,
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

fn parse_state_entity(item: &Value) -> Option<HaEntity> {
    let obj = item.as_object()?;
    let entity_id = obj.get("entity_id").and_then(Value::as_str)?;
    let entity_id = entity_id.trim();
    if entity_id.is_empty() {
        return None;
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
    Some(HaEntity {
        entity_id: entity_id.to_string(),
        state,
        name,
        unit,
        attributes,
    })
}

/// 解析 state_changed 事件里的实体状态
pub fn parse_state_changed_event(event: &Value) -> Option<HaEntity> {
    let data = event.get("data")?;
    let new_state = data.get("new_state")?;
    if new_state.is_null() {
        return None;
    }
    parse_state_entity(new_state)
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
        if let Some(e) = parse_state_entity(item) {
            entities.push(e);
        }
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

fn entity_primary_score(e: &HaEntity, device_name: &str) -> u16 {
    let Some(kind) = entity_kind(e) else {
        return 999;
    };
    let mut score = kind_priority(kind) as u32 * 100;
    if kind == TileKind::Sensor && !is_temp_entity(e) {
        score += 50;
    }
    // 同一设备有多个同类实体时，避开模式/保护/提醒/指示灯等附属开关或传感器
    let text = format!("{} {}", e.entity_id, e.name).to_ascii_lowercase();
    const SECONDARY: [&str; 29] = [
        "mode",
        "protect",
        "limit",
        "delay",
        "over_",
        "over ",
        "lock",
        "locked",
        "loop",
        "alarm",
        "indicator",
        "screen",
        "child",
        "countdown",
        "physical_controls_locked",
        "勿扰",
        "保护",
        "限制",
        "锁定",
        "童锁",
        "倒计时",
        "提醒",
        "指示灯",
        "延时",
        "循环",
        "屏幕",
        "提示音",
        "风干",
        "设备温度",
    ];
    let bad = SECONDARY.iter().filter(|k| text.contains(**k)).count() as u32;
    score += bad * 30;
    let name_l = e.name.to_ascii_lowercase();
    let extra = if !device_name.is_empty() {
        name_l
            .replace(&device_name.to_ascii_lowercase(), "")
            .chars()
            .count()
    } else {
        name_l.chars().count()
    };
    score += (extra as u32).min(80);
    score.min(u16::MAX as u32) as u16
}

fn is_power_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let dc = e
        .attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    let unit = e.unit.to_ascii_lowercase();
    dc.eq_ignore_ascii_case("power") || unit == "w" || unit == "kw"
}

fn is_energy_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let dc = e
        .attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    let unit = e.unit.to_ascii_lowercase();
    dc.eq_ignore_ascii_case("energy") || unit == "kwh" || unit == "wh"
}

fn entity_state_number(e: &HaEntity) -> Option<f64> {
    e.state.trim().parse::<f64>().ok()
}

fn is_filter_life_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    id.contains("filter_life")
        || e.name.contains("滤芯剩余")
        || (e.name.contains("滤芯") && e.name.contains("寿命"))
}

fn is_self_clean_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    (id.contains("self_clean") || e.name.contains("自清洁状态"))
        && !id.contains("clean_left")
        && !e.name.contains("剩余")
}

fn is_clean_left_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    id.contains("clean_left") || e.name.contains("清洁剩余时间")
}

fn is_fault_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    id.contains("_fault") || (e.name.contains("故障") && e.attributes.get("options").is_some())
}

fn is_battery_entity(e: &HaEntity) -> bool {
    if e.domain() != "sensor" {
        return false;
    }
    let dc = e
        .attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    dc.eq_ignore_ascii_case("battery")
        || e.entity_id.to_ascii_lowercase().contains("battery")
        || e.name.contains("电池")
}

fn is_lock_entity(e: &HaEntity) -> bool {
    if e.domain() != "switch" {
        return false;
    }
    let id = e.entity_id.to_ascii_lowercase();
    id.contains("physical_controls_locked")
        || id.contains("child_lock")
        || e.name.contains("物理控制锁")
        || e.name.contains("童锁")
}

fn is_self_clean_start_entity(e: &HaEntity) -> bool {
    e.domain() == "button"
        && (e
            .entity_id
            .to_ascii_lowercase()
            .contains("start_self_clean")
            || e.name.contains("开始自清洁"))
}

fn is_self_clean_stop_entity(e: &HaEntity) -> bool {
    e.domain() == "button"
        && (e.entity_id.to_ascii_lowercase().contains("stop_self_clean")
            || e.name.contains("停止自清洁"))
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
    let mut all_for_device: HashMap<String, Vec<HaEntity>> = HashMap::new();
    for e in states {
        if excluded.contains(&e.entity_id) {
            continue;
        }
        if let Some(did) = dev_of.get(&e.entity_id) {
            all_for_device
                .entry(did.clone())
                .or_default()
                .push(e.clone());
            if entity_kind(e).is_some() {
                groups.entry(did.clone()).or_default().push(e.clone());
            }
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
            let provisional_name = if !reg_name.is_empty() {
                reg_name
            } else if !manufacturer.is_empty() && !model.is_empty() {
                format!("{manufacturer} {model}")
            } else if !model.is_empty() {
                model.clone()
            } else {
                String::new()
            };
            let Some(primary) = grp
                .iter()
                .min_by_key(|e| entity_primary_score(e, &provisional_name))
                .cloned()
            else {
                continue;
            };
            // 温湿度计设备：温度主控 + 湿度补充；智能插座设备：主开关 + 同设备功率/电量传感器
            let extra_entity_ids = match entity_kind(&primary) {
                Some(TileKind::Sensor) => {
                    let primary_is_temp = is_temp_entity(&primary);
                    let mut ids: Vec<String> = grp
                        .iter()
                        .filter(|e| {
                            e.entity_id != primary.entity_id
                                && if primary_is_temp {
                                    is_humidity_entity(e) && !is_temp_entity(e)
                                } else {
                                    is_temp_entity(e) && !is_humidity_entity(e)
                                }
                        })
                        .map(|e| e.entity_id.clone())
                        .collect();
                    if let Some(list) = all_for_device.get(id) {
                        for e in list {
                            if e.entity_id != primary.entity_id
                                && is_battery_entity(e)
                                && !ids.contains(&e.entity_id)
                            {
                                ids.push(e.entity_id.clone());
                            }
                        }
                    }
                    ids
                }
                Some(TileKind::Socket) => all_for_device
                    .get(id)
                    .map(|list| {
                        list.iter()
                            .filter(|e| {
                                e.entity_id != primary.entity_id
                                    && (is_power_entity(e)
                                        || is_energy_entity(e)
                                        || is_lock_entity(e)
                                        || (e.domain() == "sensor" && is_temp_entity(e)))
                            })
                            .map(|e| e.entity_id.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
                Some(TileKind::Humidifier) => all_for_device
                    .get(id)
                    .map(|list| {
                        list.iter()
                            .filter(|e| {
                                e.entity_id != primary.entity_id
                                    && (is_filter_life_entity(e)
                                        || is_self_clean_entity(e)
                                        || is_clean_left_entity(e)
                                        || is_fault_entity(e)
                                        || is_self_clean_start_entity(e)
                                        || is_self_clean_stop_entity(e))
                            })
                            .map(|e| e.entity_id.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            for e in grp {
                used.insert(e.entity_id.clone());
            }
            let name = if !provisional_name.is_empty() {
                provisional_name
            } else {
                primary.name.clone()
            };
            let all_entity_ids = all_for_device
                .get(id)
                .map(|list| list.iter().map(|e| e.entity_id.clone()).collect())
                .unwrap_or_default();
            out.push(HaDevice {
                id: id.to_string(),
                name,
                manufacturer,
                model,
                primary,
                entity_count: grp.len(),
                extra_entity_ids,
                all_entity_ids,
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
            all_entity_ids: vec![e.entity_id.clone()],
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

fn ws_connect_auth(cfg: &HaCfg) -> Result<Ws, String> {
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
    Ok(ws)
}

fn fetch_registry_via_ws(cfg: &HaCfg, states: &[HaEntity]) -> Result<Vec<HaDevice>, String> {
    let mut ws = ws_connect_auth(cfg)?;
    let dev_list = ws_command(&mut ws, 1, "config/device_registry/list")?;
    let ent_list = ws_command(&mut ws, 2, "config/entity_registry/list")?;
    let _ = ws.close(None);
    build_devices_from_registry(&dev_list, &ent_list, states)
}

/// 长连接订阅 state_changed 事件；断线按退避自动重连，gen 改变时退出
pub fn subscribe_states(
    cfg: &HaCfg,
    gen: &std::sync::Arc<std::sync::atomic::AtomicU64>,
    my: u64,
    on_state: &mut dyn FnMut(HaEntity),
    on_connected: &mut dyn FnMut(),
    on_error: &mut dyn FnMut(&str),
) {
    use std::sync::atomic::Ordering;
    let mut backoff = 1u64;
    let mut last_err: Option<String> = None;
    loop {
        if gen.load(Ordering::SeqCst) != my {
            break;
        }
        match ws_connect_auth(cfg) {
            Ok(mut ws) => {
                let sub = serde_json::json!({
                    "id": 1,
                    "type": "subscribe_events",
                    "event_type": "state_changed"
                });
                if let Err(e) = ws.send(Message::Text(sub.to_string())) {
                    on_error(&format!("订阅 state_changed 失败：{e}"));
                } else {
                    let mut subscribed = false;
                    while gen.load(Ordering::SeqCst) == my {
                        match ws.read() {
                            Ok(Message::Text(text)) => {
                                if gen.load(Ordering::SeqCst) != my {
                                    break;
                                }
                                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                    match v.get("type").and_then(Value::as_str) {
                                        Some("result")
                                            if v.get("id").and_then(Value::as_u64) == Some(1) =>
                                        {
                                            if v.get("success").and_then(Value::as_bool)
                                                == Some(true)
                                            {
                                                if !subscribed {
                                                    subscribed = true;
                                                    backoff = 1;
                                                    last_err = None;
                                                    on_connected();
                                                }
                                            } else {
                                                on_error("订阅 state_changed 被拒绝");
                                                break;
                                            }
                                        }
                                        Some("event") => {
                                            if let Some(ev) = v.get("event") {
                                                if let Some(e) = parse_state_changed_event(ev) {
                                                    on_state(e);
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            Ok(Message::Ping(p)) => {
                                let _ = ws.send(Message::Pong(p));
                            }
                            Ok(Message::Close(_)) => break,
                            Ok(_) => {}
                            Err(tungstenite::Error::Io(ref e))
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) =>
                            {
                                continue;
                            }
                            Err(e) => {
                                let msg = format!("WebSocket 读取失败：{e}");
                                if last_err.as_deref() != Some(msg.as_str()) {
                                    on_error(&msg);
                                    last_err = Some(msg);
                                }
                                break;
                            }
                        }
                    }
                }
            }
            Err(e) => {
                if last_err.as_deref() != Some(e.as_str()) {
                    on_error(&e);
                    last_err = Some(e);
                }
            }
        }
        if gen.load(Ordering::SeqCst) != my {
            break;
        }
        for _ in 0..backoff {
            if gen.load(Ordering::SeqCst) != my {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        backoff = (backoff * 2).min(10);
    }
}

/// 整个布局与最新设备注册表的同步结果
pub struct LayoutSync {
    /// 发生变更的卡片数量
    pub changed: usize,
    /// 其中因设备改名而更新标题的卡片数量
    pub renamed: usize,
}

/// 按最新设备注册表同步所有布局卡片：设备名称、主控实体、补充实体
pub fn sync_layout_with_devices(layout: &mut ha::Layout, devices: &[HaDevice]) -> LayoutSync {
    let mut res = LayoutSync {
        changed: 0,
        renamed: 0,
    };
    for tile in &mut layout.tiles {
        let Some(eid) = tile.entity_id.as_deref() else {
            continue;
        };
        let Some(dev) = devices.iter().find(|d| {
            d.id == eid || d.primary.entity_id == eid || d.all_entity_ids.iter().any(|x| x == eid)
        }) else {
            continue;
        };
        let mut tile_changed = false;
        if entity_kind(&dev.primary) == Some(tile.kind) {
            if dev.primary.entity_id != eid {
                tile.entity_id = Some(dev.primary.entity_id.clone());
                tile_changed = true;
            }
            if !dev.extra_entity_ids.is_empty() && tile.extra_entity_ids != dev.extra_entity_ids {
                tile.extra_entity_ids = dev.extra_entity_ids.clone();
                tile_changed = true;
            }
        }
        let name = dev.name.trim();
        if !name.is_empty() && tile.label != name {
            tile.label = name.to_string();
            res.renamed += 1;
            tile_changed = true;
        }
        if tile_changed {
            res.changed += 1;
        }
    }
    res
}

#[derive(Clone, Debug)]
pub struct EnergyStats {
    pub today_kwh: f64,
    pub month_kwh: f64,
    pub week_kwh: Vec<f64>,
    pub week_labels: Vec<String>,
}

/// 在已连接的 WS 上执行一次 JSON-RPC 查询并等待对应 id 的结果
fn ws_query_value(ws: &mut Ws, id: u64, payload: Value) -> Result<Value, String> {
    ws.send(Message::Text(payload.to_string()))
        .map_err(|e| format!("发送 HA 统计查询失败：{e}"))?;
    loop {
        let v = ws_read_json(ws)?;
        if v.get("id").and_then(Value::as_u64) == Some(id) {
            if v.get("success").and_then(Value::as_bool) == Some(true) {
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
            let msg = v
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(format!("HA 统计查询失败：{msg}"));
        }
    }
}

/// 把「日期 -> 当日 kWh」汇总为 今日 / 近一月 / 近 7 天柱图（与原单设备逻辑完全一致）
fn aggregate_socket_days(
    by_day: &HashMap<String, f64>,
    today_dt: &gtk::glib::DateTime,
    today_key: &str,
) -> Result<EnergyStats, String> {
    let today_kwh = by_day.get(today_key).copied().unwrap_or(0.0);
    let month_kwh = by_day.values().sum::<f64>();
    let names = ["一", "二", "三", "四", "五", "六", "日"];
    let mut week_kwh = Vec::with_capacity(7);
    let mut week_labels = Vec::with_capacity(7);
    for i in 0..7 {
        let day = today_dt
            .add_days(-(6 - i))
            .map_err(|_| "计算最近一周日期失败".to_string())?;
        let key = day
            .format("%Y-%m-%d")
            .map_err(|_| "格式化最近一周日期失败".to_string())?
            .to_string();
        let mut v = by_day.get(&key).copied().unwrap_or(0.0);
        if i == 6 {
            v = today_kwh;
        }
        week_kwh.push(v);
        let wd = day.day_of_week();
        let idx = (wd - 1).rem_euclid(7) as usize;
        week_labels.push(names[idx].to_string());
    }
    Ok(EnergyStats {
        today_kwh,
        month_kwh,
        week_kwh,
        week_labels,
    })
}

/// 批量获取多个插座的用电统计：全程复用一条 WS 连接，按实体批量查询并按类型合并时间窗。
/// 功率实体：近 8 天小时均值（精确算今日与近 7 天柱图）+ 近 33 天日均值×24h（算月累计，免拉 33 天全部小时点）。
/// 电量实体：近 33 天日 change。
pub fn fetch_socket_energy_batch(
    cfg: &HaCfg,
    targets: &[(String, String, bool)],
) -> Vec<(String, Result<EnergyStats, String>)> {
    if targets.is_empty() {
        return Vec::new();
    }
    let mut ws = match ws_connect_auth(cfg) {
        Ok(w) => w,
        Err(e) => {
            return targets
                .iter()
                .map(|(tid, _, _)| (tid.clone(), Err(e.clone())))
                .collect()
        }
    };

    use gtk::glib::DateTime;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let today_dt = match DateTime::now_local() {
        Ok(d) => d,
        Err(_) => {
            return targets
                .iter()
                .map(|(tid, _, _)| (tid.clone(), Err("获取本地时间失败".into())))
                .collect()
        }
    };
    let today_key = match today_dt.format("%Y-%m-%d") {
        Ok(k) => k.to_string(),
        Err(_) => {
            return targets
                .iter()
                .map(|(tid, _, _)| (tid.clone(), Err("格式化日期失败".into())))
                .collect()
        }
    };
    let iso_fmt = "%Y-%m-%dT%H:%M:%S+00:00";
    let fmt_t = |t: i64| -> Result<String, String> {
        DateTime::from_unix_utc(t)
            .and_then(|d| d.format(iso_fmt))
            .map(|s| s.to_string())
            .map_err(|_| "格式化时间失败".to_string())
    };
    let (Ok(start_33), Ok(start_8), Ok(end_t)) = (
        fmt_t(now_secs - 33 * 86400),
        fmt_t(now_secs - 8 * 86400),
        fmt_t(now_secs + 7200),
    ) else {
        let _ = ws.close(None);
        return targets
            .iter()
            .map(|(tid, _, _)| (tid.clone(), Err("格式化统计时间失败".into())))
            .collect();
    };

    let mut results: HashMap<String, Result<EnergyStats, String>> = HashMap::new();

    // 功率实体组：批量两条查询（hour 近 8 天 + day 近 33 天）
    let power_eids: Vec<String> = {
        let mut seen = Vec::new();
        for (_, eid, hourly) in targets {
            if *hourly && !seen.contains(eid) {
                seen.push(eid.clone());
            }
        }
        seen
    };
    if !power_eids.is_empty() {
        let q_hour = serde_json::json!({
            "id": 101,
            "type": "recorder/statistics_during_period",
            "start_time": start_8,
            "end_time": end_t,
            "statistic_ids": power_eids,
            "period": "hour",
            "types": ["mean"]
        });
        let q_day = serde_json::json!({
            "id": 102,
            "type": "recorder/statistics_during_period",
            "start_time": start_33,
            "end_time": end_t,
            "statistic_ids": power_eids,
            "period": "day",
            "types": ["mean"]
        });
        let res_hour = ws_query_value(&mut ws, 101, q_hour);
        let res_day = ws_query_value(&mut ws, 102, q_day);
        match (res_hour, res_day) {
            (Ok(hour_res), Ok(day_res)) => {
                for eid in &power_eids {
                    let mut by_day: HashMap<String, f64> = HashMap::new();
                    // 先用日统计算月累计（日均 W × 24h / 1000 = 当日 kWh）
                    if let Some(arr) = day_res.get(eid).and_then(Value::as_array) {
                        for b in arr {
                            if let Some(k) = stats_bucket_day_key(b) {
                                let mean = b
                                    .get("mean")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    .max(0.0);
                                *by_day.entry(k).or_insert(0.0) += mean * 24.0 / 1000.0;
                            }
                        }
                    }
                    // 再用近 8 天逐小时均值覆盖近期日期，保证今日未结束时段与近 7 天柱图精确
                    if let Some(arr) = hour_res.get(eid).and_then(Value::as_array) {
                        let mut recent: HashMap<String, f64> = HashMap::new();
                        for b in arr {
                            if let Some(k) = stats_bucket_day_key(b) {
                                let mean = b
                                    .get("mean")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    .max(0.0);
                                *recent.entry(k).or_insert(0.0) += mean / 1000.0;
                            }
                        }
                        for (k, v) in recent {
                            by_day.insert(k, v);
                        }
                    }
                    results.insert(
                        eid.clone(),
                        aggregate_socket_days(&by_day, &today_dt, &today_key),
                    );
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                for eid in &power_eids {
                    results.insert(eid.clone(), Err(e.clone()));
                }
            }
        }
    }

    // 电量实体组：批量一条查询（day change）
    let energy_eids: Vec<String> = {
        let mut seen = Vec::new();
        for (_, eid, hourly) in targets {
            if !*hourly && !seen.contains(eid) {
                seen.push(eid.clone());
            }
        }
        seen
    };
    if !energy_eids.is_empty() {
        let q_day = serde_json::json!({
            "id": 103,
            "type": "recorder/statistics_during_period",
            "start_time": start_33,
            "end_time": end_t,
            "statistic_ids": energy_eids,
            "period": "day",
            "types": ["change"]
        });
        match ws_query_value(&mut ws, 103, q_day) {
            Ok(day_res) => {
                for eid in &energy_eids {
                    let mut by_day: HashMap<String, f64> = HashMap::new();
                    if let Some(arr) = day_res.get(eid).and_then(Value::as_array) {
                        for b in arr {
                            if let Some(k) = stats_bucket_day_key(b) {
                                let change = b
                                    .get("change")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    .max(0.0);
                                by_day.insert(k, change);
                            }
                        }
                    }
                    results.insert(
                        eid.clone(),
                        aggregate_socket_days(&by_day, &today_dt, &today_key),
                    );
                }
            }
            Err(e) => {
                for eid in &energy_eids {
                    results.insert(eid.clone(), Err(e.clone()));
                }
            }
        }
    }

    let _ = ws.close(None);
    targets
        .iter()
        .map(|(tid, eid, _)| {
            let r = results
                .remove(eid)
                .unwrap_or_else(|| Err("未返回统计结果".into()));
            (tid.clone(), r)
        })
        .collect()
}

fn stats_bucket_day_key(b: &Value) -> Option<String> {
    let start_ms = b
        .get("start")
        .and_then(Value::as_i64)
        .or_else(|| b.get("start").and_then(Value::as_f64).map(|v| v as i64))?;
    let dt = gtk::glib::DateTime::from_unix_local(start_ms / 1000).ok()?;
    let k = dt.format("%Y-%m-%d").ok()?;
    Some(k.to_string())
}

/// 调用 Home Assistant 服务（目前只用于加湿器开关/模式/目标湿度/自清洁）
pub fn call_service(cfg: &HaCfg, domain: &str, service: &str, data: Value) -> Result<(), String> {
    let (base, token) = api_base(cfg)?;
    http_client()
        .post(&format!("{base}/api/services/{domain}/{service}"))
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", "application/json")
        .send_json(data)
        .map_err(request_error)?;
    Ok(())
}

/// 把面板模式转换为当前设备 available_modes 里的实际值
pub fn humidifier_mode_value(hum: &ha::Humidifier, mode: ha::HumMode) -> String {
    let candidates: &[&str] = match mode {
        ha::HumMode::Smart => &["auto", "smart", "恒湿"],
        ha::HumMode::Sleep => &["sleep"],
        ha::HumMode::Strong => &["boost", "strong", "强力"],
        ha::HumMode::Dry => &["风干", "dry"],
    };
    for c in candidates {
        if let Some(actual) = hum
            .available_modes
            .iter()
            .find(|m| m.eq_ignore_ascii_case(c))
        {
            return actual.clone();
        }
    }
    candidates[0].to_string()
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

fn parse_fan_speed(s: &str) -> Option<FanSpeed> {
    let v = s.trim().to_ascii_lowercase();
    Some(match v.as_str() {
        "auto" | "自动" => FanSpeed::Auto,
        "low" | "低" | "低风" | "一档" | "1档" | "1" => FanSpeed::Level(1),
        "二档" | "2档" | "2" => FanSpeed::Level(2),
        "三档" | "3档" | "3" => FanSpeed::Level(3),
        "medium" | "mid" | "中" | "中风" | "四档" | "4档" | "4" => FanSpeed::Level(4),
        "五档" | "5档" | "5" => FanSpeed::Level(5),
        "六档" | "6档" | "6" => FanSpeed::Level(6),
        "high" | "高" | "高风" | "七档" | "7档" | "7" => FanSpeed::Level(7),
        _ => return None,
    })
}

pub fn ac_mode_value(mode: AcMode) -> &'static str {
    match mode {
        AcMode::Cool => "cool",
        AcMode::Heat => "heat",
        AcMode::Fan => "fan_only",
        AcMode::Dry => "dry",
    }
}

pub fn ac_fan_value(ac: &ha::Ac, fan: FanSpeed) -> String {
    let candidates: &[&str] = match fan {
        FanSpeed::Auto => &["auto", "自动"],
        FanSpeed::Level(1) => &["一档", "1档", "1", "low"],
        FanSpeed::Level(2) => &["二档", "2档", "2"],
        FanSpeed::Level(3) => &["三档", "3档", "3"],
        FanSpeed::Level(4) => &["四档", "4档", "4", "medium", "mid"],
        FanSpeed::Level(5) => &["五档", "5档", "5"],
        FanSpeed::Level(6) => &["六档", "6档", "6"],
        FanSpeed::Level(7) => &["七档", "7档", "7", "high"],
        FanSpeed::Level(_) => &["一档", "1档", "1"],
    };
    for c in candidates {
        if let Some(actual) = ac
            .available_fan_modes
            .iter()
            .find(|m| m.eq_ignore_ascii_case(c))
        {
            return actual.clone();
        }
    }
    candidates[0].to_string()
}

fn apply_humidifier_primary(hum: &mut ha::Humidifier, e: &HaEntity) {
    hum.on = e.state != "off";
    hum.target_rh = e
        .attr_f64(&["humidity", "target_humidity"])
        .map(|v| v.round().clamp(0.0, 100.0) as i32);
    hum.room_rh = e
        .attr_f64(&["current_humidity"])
        .map(|v| v.round().clamp(0.0, 100.0) as i32);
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
        "dry" | "风干" => Some(HumMode::Dry),
        _ => None,
    };
    hum.available_modes = e
        .attributes
        .get("available_modes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    hum.min_humidity = e
        .attr_f64(&["min_humidity"])
        .map(|v| v.round().clamp(0.0, 100.0) as i32);
    hum.max_humidity = e
        .attr_f64(&["max_humidity"])
        .map(|v| v.round().clamp(0.0, 100.0) as i32);
}

#[cfg(test)]
pub fn apply_to_demo(d: &mut ha::Demo, entities: &[HaEntity]) {
    apply_lookup(d, |id| entities.iter().find(|e| e.entity_id == id));
}

pub fn apply_map_to_demo(d: &mut ha::Demo, entities: &HashMap<String, HaEntity>) {
    apply_lookup(d, |id| entities.get(id));
}

fn apply_lookup<'a, F>(d: &mut ha::Demo, find: F)
where
    F: Fn(&str) -> Option<&'a HaEntity>,
{
    for tile in &d.layout.tiles {
        if tile.kind == TileKind::Humidifier {
            let Some(ha::DeviceState::Humidifier(hum)) = d.states.get_mut(&tile.id) else {
                continue;
            };
            if let Some(e) = tile.entity_id.as_deref().and_then(&find) {
                if valid_state(&e.state) {
                    apply_humidifier_primary(hum, e);
                }
            }
            for id in &tile.extra_entity_ids {
                let Some(x) = find(id) else { continue };
                if is_self_clean_start_entity(x) {
                    hum.self_clean_start_entity = Some(x.entity_id.clone());
                } else if is_self_clean_stop_entity(x) {
                    hum.self_clean_stop_entity = Some(x.entity_id.clone());
                } else if is_filter_life_entity(x) {
                    if let Some(v) = entity_state_number(x) {
                        hum.filter_life_pct = Some(v.round().clamp(0.0, 100.0) as i32);
                    }
                } else if is_self_clean_entity(x) {
                    if valid_state(&x.state) {
                        hum.self_clean = Some(x.state.trim().to_string());
                    }
                } else if is_clean_left_entity(x) {
                    if let Some(v) = entity_state_number(x) {
                        hum.clean_left_min = Some(v.round().max(0.0) as i32);
                    }
                } else if is_fault_entity(x) {
                    let st = x.state.trim();
                    if valid_state(st) {
                        hum.fault = Some(st.to_string());
                        hum.water_shortage = st.contains("缺水");
                    }
                }
            }
            continue;
        }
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
                if is_battery_entity(e) {
                    if let Some(v) = entity_state_number(e) {
                        sensor.battery_pct = Some(v.round().clamp(0.0, 100.0) as i32);
                    }
                    continue;
                }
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
                ac.target = e.attr_f64(&["temperature"]);
                ac.room_c = e.attr_f64(&["current_temperature"]);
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
                };
                ac.fan = e
                    .attributes
                    .get("fan_mode")
                    .and_then(Value::as_str)
                    .and_then(parse_fan_speed);
                ac.available_fan_modes = e
                    .attributes
                    .get("fan_modes")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                ac.min_temp = e.attr_f64(&["min_temp"]);
                ac.max_temp = e.attr_f64(&["max_temp"]);
                ac.temp_step = e.attr_f64(&["target_temp_step"]);
            }
            ha::DeviceState::Humidifier(_) => {}
            ha::DeviceState::Sensor(_) => {}
            ha::DeviceState::Socket(sock) => {
                sock.on = e.state == "on";
                let mut power =
                    e.attr_f64(&["current_power_w", "power_w", "current_power", "power"]);
                for extra_id in &tile.extra_entity_ids {
                    let Some(x) = find(extra_id) else { continue };
                    if is_lock_entity(x) {
                        let st = x.state.trim().to_ascii_lowercase();
                        sock.locked =
                            !matches!(st.as_str(), "" | "off" | "unavailable" | "unknown" | "none");
                        continue;
                    } else if is_energy_entity(x) {
                        sock.energy_entity = Some(x.entity_id.clone());
                    } else if is_power_entity(x) {
                        sock.power_entity = Some(x.entity_id.clone());
                    } else if x.domain() == "sensor" && is_temp_entity(x) {
                        if let Some(v) = entity_state_number(x) {
                            sock.temp_c = Some(v);
                        }
                        continue;
                    }
                    if !valid_state(&x.state) {
                        continue;
                    }
                    let Some(v) = entity_state_number(x) else {
                        continue;
                    };
                    let unit = x.unit.to_ascii_lowercase();
                    if is_power_entity(x) && power.is_none() {
                        power = Some(if unit == "kw" { v * 1000.0 } else { v });
                    }
                }
                sock.power_w = if sock.on {
                    power.map(|v| v.max(0.0)).or(Some(0.0))
                } else {
                    Some(0.0)
                };
                // 今日/近一月/一周用电由统计线程按功率小时积分后回填
            }
            ha::DeviceState::Scene(_) => {}
            ha::DeviceState::Tv(tv) => {
                tv.on = !matches!(e.state.as_str(), "off" | "standby");
                tv.volume = e
                    .attr_f64(&["volume_level"])
                    .map(|v| (v * 50.0).round().clamp(0.0, 50.0) as i32);
                tv.source = e
                    .attributes
                    .get("source")
                    .and_then(Value::as_str)
                    .or_else(|| e.attributes.get("app_name").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
            }
            ha::DeviceState::Speaker(sp) => {
                sp.on = !matches!(e.state.as_str(), "off" | "standby");
                sp.playing = e.state == "playing";
                sp.volume = e
                    .attr_f64(&["volume_level"])
                    .map(|v| (v * 40.0).round().clamp(0.0, 40.0) as i32);
                let title = e
                    .attributes
                    .get("media_title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let artist = e
                    .attributes
                    .get("media_artist")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                sp.track_text = match (title, artist) {
                    (Some(t), Some(a)) => Some(format!("{t} · {a}")),
                    (Some(t), None) => Some(t.to_string()),
                    (None, Some(a)) => Some(a.to_string()),
                    (None, None) => e
                        .attributes
                        .get("app_name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                };
                sp.position = e.attr_f64(&["media_position"]);
                sp.duration = e.attr_f64(&["media_duration"]).filter(|v| *v > 0.0);
            }
            ha::DeviceState::Camera(cam) => {
                // HA camera 的 idle 表示在线但未在推流
                cam.online = !matches!(e.state.as_str(), "off" | "unavailable" | "unknown");
                cam.brand = e
                    .attributes
                    .get("brand")
                    .and_then(Value::as_str)
                    .or_else(|| e.attributes.get("manufacturer").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                cam.model = e
                    .attributes
                    .get("model_name")
                    .and_then(Value::as_str)
                    .or_else(|| e.attributes.get("model").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                cam.resolution = e
                    .attributes
                    .get("resolution")
                    .and_then(Value::as_str)
                    .or_else(|| e.attributes.get("video_resolution").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                cam.fps = e
                    .attributes
                    .get("frame_rate")
                    .or_else(|| e.attributes.get("fps"))
                    .map(|v| {
                        v.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| v.to_string())
                    })
                    .filter(|s| !s.trim().is_empty());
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
                tile("socket_living", ha::TileKind::Socket, "客厅插座", 21),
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
        assert_eq!(ac.target, Some(25.0));
        assert!((ac.room_c.unwrap() - 24.6).abs() < 1e-6);
        assert_eq!(ac.mode, Some(ha::AcMode::Cool));
        assert_eq!(ac.fan, Some(ha::FanSpeed::Level(7)));
        let Some(ha::DeviceState::Sensor(sensor)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        assert!((sensor.temp_c.unwrap() - 22.5).abs() < 1e-6);
        assert_eq!(sensor.hum, Some(51));
        let Some(ha::DeviceState::Socket(sock)) = d.states.get("socket_living") else {
            panic!("socket missing");
        };
        assert!(sock.on);
        assert!((sock.power_w.unwrap() - 35.2).abs() < 1e-6);
        // 未绑定卡片保持空值，不显示假数据
        let Some(ha::DeviceState::Humidifier(hum)) = d.states.get("humid_living") else {
            panic!("humid missing");
        };
        assert_eq!(hum.target_rh, None);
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
                t.extra_entity_ids = vec![
                    "sensor.filter_life".into(),
                    "sensor.self_clean".into(),
                    "sensor.clean_left_time".into(),
                    "sensor.fault".into(),
                    "button.start_self_clean".into(),
                    "button.stop_self_clean".into(),
                ];
            }
        }
        let mut d = ha::Demo::with_layout(layout);
        let entities = vec![
            HaEntity {
                entity_id: "humidifier.xiaomi_test".into(),
                state: "on".into(),
                name: "加湿器".into(),
                unit: String::new(),
                attributes: json!({
                    "current_humidity": 85,
                    "humidity": 70,
                    "mode": "boost",
                    "available_modes": ["auto", "sleep", "boost", "风干"],
                    "min_humidity": 40,
                    "max_humidity": 70
                }),
            },
            HaEntity {
                entity_id: "sensor.filter_life".into(),
                state: "21".into(),
                name: "滤芯剩余寿命".into(),
                unit: "%".into(),
                attributes: json!({}),
            },
            HaEntity {
                entity_id: "sensor.self_clean".into(),
                state: "In Progress".into(),
                name: "自清洁状态".into(),
                unit: String::new(),
                attributes: json!({}),
            },
            HaEntity {
                entity_id: "sensor.clean_left_time".into(),
                state: "5".into(),
                name: "清洁剩余时间".into(),
                unit: "min".into(),
                attributes: json!({}),
            },
            HaEntity {
                entity_id: "sensor.fault".into(),
                state: "缺水".into(),
                name: "加湿器故障".into(),
                unit: String::new(),
                attributes: json!({"options":["正常","缺水"]}),
            },
            HaEntity {
                entity_id: "button.start_self_clean".into(),
                state: "unknown".into(),
                name: "开始自清洁".into(),
                unit: String::new(),
                attributes: json!({}),
            },
            HaEntity {
                entity_id: "button.stop_self_clean".into(),
                state: "unknown".into(),
                name: "停止自清洁".into(),
                unit: String::new(),
                attributes: json!({}),
            },
        ];
        apply_to_demo(&mut d, &entities);
        let Some(ha::DeviceState::Humidifier(h)) = d.states.get("humid_living") else {
            panic!("humidifier missing");
        };
        assert!(h.on);
        assert_eq!(h.room_rh, Some(85));
        assert_eq!(h.target_rh, Some(70));
        assert_eq!(h.mode, Some(ha::HumMode::Strong));
        assert_eq!(h.min_humidity, Some(40));
        assert_eq!(h.max_humidity, Some(70));
        assert_eq!(humidifier_mode_value(h, ha::HumMode::Smart), "auto");
        assert_eq!(humidifier_mode_value(h, ha::HumMode::Sleep), "sleep");
        assert_eq!(humidifier_mode_value(h, ha::HumMode::Strong), "boost");
        assert_eq!(humidifier_mode_value(h, ha::HumMode::Dry), "风干");
        assert_eq!(h.filter_life_pct, Some(21));
        assert_eq!(h.self_clean.as_deref(), Some("In Progress"));
        assert_eq!(h.clean_left_min, Some(5));
        assert_eq!(h.fault.as_deref(), Some("缺水"));
        assert!(h.water_shortage);
        assert_eq!(
            h.self_clean_start_entity.as_deref(),
            Some("button.start_self_clean")
        );
        assert_eq!(
            h.self_clean_stop_entity.as_deref(),
            Some("button.stop_self_clean")
        );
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
                t.extra_entity_ids = vec![
                    "sensor.mini_relative_humidity".into(),
                    "sensor.mini_battery_level".into(),
                ];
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
                state: "67".into(),
                name: "相对湿度".into(),
                unit: "%".into(),
                attributes: json!({"device_class":"humidity"}),
            },
            HaEntity {
                entity_id: "sensor.mini_battery_level".into(),
                state: "100".into(),
                name: "电池电量".into(),
                unit: "%".into(),
                attributes: json!({"device_class":"battery"}),
            },
        ];
        apply_to_demo(&mut d, &entities);
        let Some(ha::DeviceState::Sensor(s)) = d.states.get("sensor_living") else {
            panic!("sensor missing");
        };
        assert_eq!(s.temp_c, Some(15.0));
        assert_eq!(s.hum, Some(67));
        assert_eq!(s.battery_pct, Some(100));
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
        assert!(d
            .extra_entity_ids
            .contains(&"sensor.mini_humidity".to_string()));
        assert!(d
            .extra_entity_ids
            .contains(&"sensor.mini_battery_level".to_string()));
        assert_eq!(d.entity_count, 2);
    }

    #[test]
    fn smart_plug_uses_main_switch_and_power_sensors() {
        let states = vec![
            HaEntity {
                entity_id: "switch.plug_mode".into(),
                state: "off".into(),
                name: "电脑 * 指示灯勿扰模式 勿扰模式".into(),
                unit: String::new(),
                attributes: json!({"device_class":"switch"}),
            },
            HaEntity {
                entity_id: "switch.plug_on".into(),
                state: "on".into(),
                name: "电脑 开关 开关".into(),
                unit: String::new(),
                attributes: json!({"device_class":"switch"}),
            },
            HaEntity {
                entity_id: "switch.plug_protect".into(),
                state: "off".into(),
                name: "电脑 * 充电保护 开关".into(),
                unit: String::new(),
                attributes: json!({"device_class":"switch"}),
            },
            HaEntity {
                entity_id: "switch.plug_physical_controls_locked".into(),
                state: "on".into(),
                name: "电脑 物理控制锁 物理控制锁".into(),
                unit: String::new(),
                attributes: json!({"device_class":"switch"}),
            },
            HaEntity {
                entity_id: "sensor.plug_power".into(),
                state: "116".into(),
                name: "电脑 功耗参数 电功率".into(),
                unit: "W".into(),
                attributes: json!({"device_class":"power"}),
            },
            HaEntity {
                entity_id: "sensor.plug_energy".into(),
                state: "0.01".into(),
                name: "电脑 功耗参数 耗电量".into(),
                unit: "kWh".into(),
                attributes: json!({"device_class":"energy"}),
            },
        ];
        let dev_list = json!([{"id":"dev_plug","name":"电脑"}]);
        let ent_list = json!([
            {"entity_id":"switch.plug_mode","device_id":"dev_plug"},
            {"entity_id":"switch.plug_on","device_id":"dev_plug"},
            {"entity_id":"switch.plug_protect","device_id":"dev_plug"},
            {"entity_id":"switch.plug_physical_controls_locked","device_id":"dev_plug"},
            {"entity_id":"sensor.plug_power","device_id":"dev_plug"},
            {"entity_id":"sensor.plug_energy","device_id":"dev_plug"}
        ]);
        let devices = build_devices_from_registry(&dev_list, &ent_list, &states).unwrap();
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.primary.entity_id, "switch.plug_on");
        assert!(d
            .extra_entity_ids
            .contains(&"sensor.plug_power".to_string()));
        assert!(d
            .extra_entity_ids
            .contains(&"sensor.plug_energy".to_string()));

        // 旧布局误绑到勿扰模式开关时应自动迁移到主开关
        let mut old_layout = Layout::default();
        old_layout
            .add_entity_tile("switch.plug_mode", ha::TileKind::Socket, "电脑")
            .unwrap();
        assert!(sync_layout_with_devices(&mut old_layout, &devices).changed > 0);
        assert_eq!(
            old_layout.tiles[0].entity_id.as_deref(),
            Some("switch.plug_on")
        );
        assert!(old_layout.tiles[0]
            .extra_entity_ids
            .contains(&"sensor.plug_power".to_string()));

        let mut layout = Layout::default();
        layout
            .add_entity_tile_with_extra(
                &d.primary.entity_id,
                ha::TileKind::Socket,
                &d.name,
                &d.extra_entity_ids,
            )
            .unwrap();
        let mut demo = ha::Demo::with_layout(layout);
        apply_to_demo(&mut demo, &states);
        let tile_id = &d.primary.entity_id;
        let Some(ha::DeviceState::Socket(sock)) = demo.states.get(tile_id) else {
            panic!("socket missing");
        };
        assert!(sock.on);
        assert!(sock.locked);
        assert_eq!(sock.power_w, Some(116.0));
        assert_eq!(sock.today_kwh, None);
        assert_eq!(sock.month_kwh, None);
        assert!(sock.week_kwh.is_empty());
    }

    #[test]
    fn sync_layout_with_devices_updates_all_device_names() {
        let states = vec![
            HaEntity {
                entity_id: "switch.plug_a".into(),
                state: "on".into(),
                name: "A".into(),
                unit: String::new(),
                attributes: json!({}),
            },
            HaEntity {
                entity_id: "switch.plug_b".into(),
                state: "off".into(),
                name: "B".into(),
                unit: String::new(),
                attributes: json!({}),
            },
        ];
        let dev_list = json!([
            {"id":"dev_a","name_by_user":"新名字 A"},
            {"id":"dev_b","name_by_user":"新名字 B"}
        ]);
        let ent_list = json!([
            {"entity_id":"switch.plug_a","device_id":"dev_a"},
            {"entity_id":"switch.plug_b","device_id":"dev_b"}
        ]);
        let devices = build_devices_from_registry(&dev_list, &ent_list, &states).unwrap();
        let mut layout = Layout::default();
        layout
            .add_entity_tile("switch.plug_a", ha::TileKind::Socket, "旧名字 A")
            .unwrap();
        layout
            .add_entity_tile("switch.plug_b", ha::TileKind::Socket, "旧名字 B")
            .unwrap();
        let res = sync_layout_with_devices(&mut layout, &devices);
        assert_eq!(res.changed, 2);
        assert_eq!(res.renamed, 2);
        assert_eq!(layout.tiles[0].label, "新名字 A");
        assert_eq!(layout.tiles[1].label, "新名字 B");
        assert_eq!(sync_layout_with_devices(&mut layout, &devices).changed, 0);
    }

    #[test]
    fn press_button_posts_service_call_with_entity_id() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let mut req = Vec::new();
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req);
                if let Some(pos) = text.find("\r\n\r\n") {
                    let headers = &text[..pos];
                    let need = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if req.len() >= pos + 4 + need {
                        break;
                    }
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]")
                .unwrap();
            String::from_utf8_lossy(&req).to_string()
        });
        let cfg = HaCfg {
            url: format!("http://{}", addr),
            token: "test-token".into(),
        };
        call_service(
            &cfg,
            "button",
            "press",
            serde_json::json!({ "entity_id": "button.start_self_clean" }),
        )
        .unwrap();
        let req = server.join().unwrap();
        assert!(req.starts_with("POST /api/services/button/press "));
        assert!(req.contains("Authorization: Bearer test-token"));
        assert!(req.contains("button.start_self_clean"));
    }

    #[test]
    fn subscribe_states_receives_state_changed_event() {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            ws.send(tungstenite::Message::Text(
                json!({"type":"auth_required"}).to_string(),
            ))
            .unwrap();
            let mut authed = false;
            loop {
                let tungstenite::Message::Text(text) = ws.read().unwrap() else {
                    continue;
                };
                let v: Value = serde_json::from_str(&text).unwrap();
                match v.get("type").and_then(Value::as_str) {
                    Some("auth") => {
                        authed = true;
                        ws.send(tungstenite::Message::Text(
                            json!({"type":"auth_ok"}).to_string(),
                        ))
                        .unwrap();
                    }
                    Some("subscribe_events") if authed => {
                        assert_eq!(
                            v.get("event_type").and_then(Value::as_str),
                            Some("state_changed")
                        );
                        let id = v.get("id").and_then(Value::as_u64).unwrap();
                        ws.send(tungstenite::Message::Text(
                            json!({"id":id,"type":"result","success":true}).to_string(),
                        ))
                        .unwrap();
                        ws.send(tungstenite::Message::Text(
                            json!({
                                "id":id,
                                "type":"event",
                                "event":{
                                    "event_type":"state_changed",
                                    "data":{
                                        "entity_id":"sensor.temp",
                                        "new_state":{
                                            "entity_id":"sensor.temp",
                                            "state":"23.5",
                                            "attributes":{
                                                "friendly_name":"温度",
                                                "unit_of_measurement":"°C"
                                            }
                                        }
                                    }
                                }
                            })
                            .to_string(),
                        ))
                        .unwrap();
                        break;
                    }
                    _ => {}
                }
            }
        });
        let cfg = HaCfg {
            url: format!("http://{}", addr),
            token: "test-token".into(),
        };
        let gen = Arc::new(AtomicU64::new(1));
        let gen_cb = gen.clone();
        let mut got: Vec<HaEntity> = Vec::new();
        let mut connected = false;
        let mut errs: Vec<String> = Vec::new();
        subscribe_states(
            &cfg,
            &gen,
            1,
            &mut |e| {
                got.push(e);
                gen_cb.store(2, Ordering::SeqCst);
            },
            &mut || connected = true,
            &mut |e| errs.push(e.to_string()),
        );
        server.join().unwrap();
        assert!(connected);
        assert!(errs.is_empty(), "errors: {errs:?}");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].entity_id, "sensor.temp");
        assert_eq!(got[0].state, "23.5");
        assert_eq!(got[0].unit, "°C");
    }
}

#[cfg(test)]
mod energy_batch_tests {
    #[test]
    fn aggregate_socket_days_computes_today_month_and_week() {
        let now_secs = 1_767_000_000i64; // fixed epoch
        let today = gtk::glib::DateTime::from_unix_local(now_secs).unwrap();
        let today_key = today.format("%Y-%m-%d").unwrap().to_string();
        let mut by_day = std::collections::HashMap::new();
        by_day.insert(today_key.clone(), 1.25);
        for i in 1..7 {
            let d = today.add_days(-i).unwrap();
            by_day.insert(d.format("%Y-%m-%d").unwrap().to_string(), i as f64);
        }
        let st = super::aggregate_socket_days(&by_day, &today, &today_key).unwrap();
        assert!((st.today_kwh - 1.25).abs() < 1e-9);
        // month = sum of all entries in by_day (1.25 + 1+..+6 = 22.25)
        assert!((st.month_kwh - 22.25).abs() < 1e-9);
        assert_eq!(st.week_kwh.len(), 7);
        assert_eq!(st.week_labels.len(), 7);
        assert!((st.week_kwh[6] - st.today_kwh).abs() < 1e-9);
    }
}
