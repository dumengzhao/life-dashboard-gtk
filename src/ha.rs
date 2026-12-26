//! 智能家居设备状态、布局与本地动作模型（只读版本由 Home Assistant 轮询状态映射）
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcMode {
    Cool,
    Heat,
    Fan,
    Dry,
}
impl AcMode {
    pub const ALL: [AcMode; 4] = [AcMode::Cool, AcMode::Heat, AcMode::Fan, AcMode::Dry];
    pub fn label(self) -> &'static str {
        match self {
            AcMode::Cool => "制冷",
            AcMode::Heat => "制热",
            AcMode::Fan => "送风",
            AcMode::Dry => "除湿",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanSpeed {
    Auto,
    /// 1..=7 档
    Level(u8),
}
impl FanSpeed {
    pub fn step(self, delta: i32) -> Self {
        match self {
            FanSpeed::Auto => {
                if delta >= 0 {
                    FanSpeed::Level(1)
                } else {
                    FanSpeed::Level(7)
                }
            }
            FanSpeed::Level(n) => {
                let next = (n as i32 + delta).clamp(1, 7) as u8;
                FanSpeed::Level(next)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HumMode {
    Smart,
    Sleep,
    Strong,
    Dry,
}
impl HumMode {
    pub const ALL: [HumMode; 4] = [
        HumMode::Smart,
        HumMode::Sleep,
        HumMode::Strong,
        HumMode::Dry,
    ];
    pub fn label(self) -> &'static str {
        match self {
            HumMode::Smart => "恒湿",
            HumMode::Sleep => "睡眠",
            HumMode::Strong => "强力",
            HumMode::Dry => "风干",
        }
    }
}

#[derive(Clone)]
pub struct Ac {
    pub on: bool,
    /// 未提供的 HA 属性保持 None，界面显示 --，不伪造数值
    pub room_c: Option<f64>,
    pub target: Option<f64>,
    pub mode: Option<AcMode>,
    pub fan: Option<FanSpeed>,
    /// HA 能力范围
    pub available_fan_modes: Vec<String>,
    pub min_temp: Option<f64>,
    pub max_temp: Option<f64>,
    pub temp_step: Option<f64>,
}

#[derive(Clone)]
pub struct Humidifier {
    pub on: bool,
    pub room_rh: Option<i32>,
    pub target_rh: Option<i32>,
    pub mode: Option<HumMode>,
    /// 加湿滤芯剩余率（%）；HA 未提供时为 None
    pub filter_life_pct: Option<i32>,
    /// 自清洁状态原始值（Ready / In Progress / Finished）
    pub self_clean: Option<String>,
    /// 自清洁剩余时间（分钟）
    pub clean_left_min: Option<i32>,
    /// 故障/状态枚举（正常 / 缺水 / 电机故障等）
    pub fault: Option<String>,
    /// 缺水报警状态
    pub water_shortage: bool,
    /// HA 自清洁开始/停止按钮实体 id
    pub self_clean_start_entity: Option<String>,
    pub self_clean_stop_entity: Option<String>,
    /// HA 提供的可选模式、目标湿度范围
    pub available_modes: Vec<String>,
    pub min_humidity: Option<i32>,
    pub max_humidity: Option<i32>,
}

#[derive(Clone)]
pub struct Sensor {
    /// 未获取到对应实体/属性时保持 None，界面显示 --，不伪造数值
    pub temp_c: Option<f64>,
    pub hum: Option<i32>,
    /// 同设备电池电量（%）
    pub battery_pct: Option<i32>,
}

#[derive(Clone)]
pub struct Socket {
    pub name: String,
    pub on: bool,
    pub power_w: Option<f64>,
    pub today_kwh: Option<f64>,
    pub month_kwh: Option<f64>,
    /// 最近 7 天用电量（kWh），按时间顺序最后一项为今天
    pub week_kwh: Vec<f64>,
    /// 最近 7 天对应的星期标签（一..日）
    pub week_labels: Vec<String>,
    /// 同设备用于查询统计的用电量实体
    pub energy_entity: Option<String>,
    /// 同设备实时功率实体（用于按小时统计积分计算真实用电量）
    pub power_entity: Option<String>,
    /// 设备温度（°C）
    pub temp_c: Option<f64>,
    /// 物理控制锁/童锁是否上锁
    pub locked: bool,
}

#[derive(Clone)]
pub struct Scene {
    pub name: String,
}

#[derive(Clone)]
pub struct Tv {
    pub on: bool,
    pub volume: Option<i32>,
    /// 实际信号源名称；HA 未提供时为 None
    pub source: Option<String>,
    /// 本地模拟动作循环用的索引
    pub source_idx: usize,
}
impl Tv {
    pub const SOURCES: [&'static str; 3] = ["HDMI 1", "HDMI 2", "投屏"];
    pub fn source(&self) -> &str {
        self.source.as_deref().unwrap_or("--")
    }
}

#[derive(Clone)]
pub struct Speaker {
    pub on: bool,
    pub playing: bool,
    pub volume: Option<i32>,
    /// 媒体标题（或 标题 · 艺术家）；HA 未提供时为 None
    pub track_text: Option<String>,
    /// 本地模拟动作循环用的索引
    pub track_idx: usize,
    pub position: Option<f64>,
    pub duration: Option<f64>,
}
impl Speaker {
    pub const TRACKS: [&'static str; 3] = ["轻音乐 · 客厅", "新闻播报 · 客厅", "雨声白噪音"];
    pub fn track(&self) -> &str {
        self.track_text.as_deref().unwrap_or("--")
    }
}

#[derive(Clone)]
pub struct Camera {
    pub name: String,
    pub online: bool,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub resolution: Option<String>,
    pub fps: Option<String>,
}

/// 每张卡片独立的运行时状态（按 Layout Tile.id 存储，支持同类型多设备）
#[derive(Clone)]
pub enum DeviceState {
    Ac(Ac),
    Humidifier(Humidifier),
    Sensor(Sensor),
    Socket(Socket),
    Scene(Scene),
    Tv(Tv),
    Speaker(Speaker),
    Camera(Camera),
}
impl DeviceState {
    pub fn kind(&self) -> TileKind {
        match self {
            DeviceState::Ac(_) => TileKind::Ac,
            DeviceState::Humidifier(_) => TileKind::Humidifier,
            DeviceState::Sensor(_) => TileKind::Sensor,
            DeviceState::Socket(_) => TileKind::Socket,
            DeviceState::Scene(_) => TileKind::Scene,
            DeviceState::Tv(_) => TileKind::Tv,
            DeviceState::Speaker(_) => TileKind::Speaker,
            DeviceState::Camera(_) => TileKind::Camera,
        }
    }

    pub fn new(kind: TileKind, label: &str) -> Self {
        match kind {
            TileKind::Ac => DeviceState::Ac(Ac {
                on: false,
                room_c: None,
                target: None,
                mode: None,
                fan: None,
                available_fan_modes: Vec::new(),
                min_temp: Some(16.0),
                max_temp: Some(30.0),
                temp_step: Some(1.0),
            }),
            TileKind::Humidifier => DeviceState::Humidifier(Humidifier {
                on: false,
                room_rh: None,
                target_rh: None,
                mode: None,
                filter_life_pct: None,
                self_clean: None,
                clean_left_min: None,
                fault: None,
                water_shortage: false,
                self_clean_start_entity: None,
                self_clean_stop_entity: None,
                available_modes: Vec::new(),
                min_humidity: Some(30),
                max_humidity: Some(80),
            }),
            TileKind::Sensor => DeviceState::Sensor(Sensor {
                temp_c: None,
                hum: None,
                battery_pct: None,
            }),
            TileKind::Socket => DeviceState::Socket(Socket {
                name: label.to_string(),
                on: false,
                power_w: None,
                today_kwh: None,
                month_kwh: None,
                week_kwh: Vec::new(),
                week_labels: Vec::new(),
                energy_entity: None,
                power_entity: None,
                temp_c: None,
                locked: false,
            }),
            TileKind::Scene => DeviceState::Scene(Scene {
                name: label.to_string(),
            }),
            TileKind::Tv => DeviceState::Tv(Tv {
                on: false,
                volume: None,
                source: None,
                source_idx: 0,
            }),
            TileKind::Speaker => DeviceState::Speaker(Speaker {
                on: false,
                playing: false,
                volume: None,
                track_text: None,
                track_idx: 0,
                position: None,
                duration: None,
            }),
            TileKind::Camera => DeviceState::Camera(Camera {
                name: label.to_string(),
                online: false,
                brand: None,
                model: None,
                resolution: None,
                fps: None,
            }),
        }
    }
}

pub const GRID_COLS: usize = 24;
pub const GRID_ROWS: usize = 4;
pub const MAX_PAGES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileKind {
    Ac,
    Humidifier,
    Sensor,
    Socket,
    Scene,
    Tv,
    Speaker,
    Camera,
}
impl TileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TileKind::Ac => "ac",
            TileKind::Humidifier => "humidifier",
            TileKind::Sensor => "sensor",
            TileKind::Socket => "socket",
            TileKind::Scene => "scene",
            TileKind::Tv => "tv",
            TileKind::Speaker => "speaker",
            TileKind::Camera => "camera",
        }
    }
    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "ac" => TileKind::Ac,
            "humidifier" => TileKind::Humidifier,
            "sensor" => TileKind::Sensor,
            "socket" => TileKind::Socket,
            "scene" => TileKind::Scene,
            "tv" => TileKind::Tv,
            "speaker" => TileKind::Speaker,
            "camera" => TileKind::Camera,
            _ => return None,
        })
    }
    pub fn span(self) -> (usize, usize) {
        match self {
            TileKind::Ac => (10, 4),
            TileKind::Humidifier => (8, 4),
            TileKind::Sensor | TileKind::Socket | TileKind::Scene => (3, 2),
            TileKind::Tv | TileKind::Speaker | TileKind::Camera => (8, 4),
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            TileKind::Ac => "空调",
            TileKind::Humidifier => "加湿器",
            TileKind::Sensor => "温湿度计",
            TileKind::Socket => "插座",
            TileKind::Scene => "场景按钮",
            TileKind::Tv => "电视",
            TileKind::Speaker => "音箱",
            TileKind::Camera => "摄像机",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: String,
    pub kind: TileKind,
    pub slot: usize,
    pub label: String,
    pub visible: bool,
    pub page: usize,
    pub col: usize,
    pub row: usize,
    /// 只读绑定的 Home Assistant entity_id；None 表示未绑定
    pub entity_id: Option<String>,
    /// 同一设备附带的补充实体（如温湿度计的另一个温度/湿度实体）
    pub extra_entity_ids: Vec<String>,
}
impl Tile {
    pub fn span(&self) -> (usize, usize) {
        self.kind.span()
    }
}

/// 智能家居布局配置（本地 JSON；后续绑定 HA entity 也放这里）
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub pages: usize,
    pub sensor_id: Option<String>,
    pub tiles: Vec<Tile>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            // 默认不内置任何演示设备；设备只来自 Home Assistant API 实体
            pages: 3,
            sensor_id: None,
            tiles: Vec::new(),
        }
    }
}

impl Layout {
    pub fn path() -> std::path::PathBuf {
        crate::config::config_dir().join("ha_layout.json")
    }

    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        match Self::from_json(&text) {
            Some(l) if l.validate().is_ok() => l,
            _ => {
                eprintln!("[ha] ha_layout.json 无效，回退默认布局");
                Self::default()
            }
        }
    }

    fn from_json(text: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        // v1 使用 12×2 栅格；v2 拆为 24×4，旧坐标按 2 倍迁移
        let version = v.get("version").and_then(|x| x.as_u64()).unwrap_or(1);
        let pages = v
            .get("pages")
            .and_then(|x| x.as_u64())
            .unwrap_or(2)
            .clamp(1, MAX_PAGES as u64) as usize;
        let mut sensor_id = v
            .get("sensor_id")
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let arr = v.get("tiles")?.as_array()?;
        let mut tiles = Vec::with_capacity(arr.len());
        for t in arr {
            let id = t.get("id")?.as_str()?.to_string();
            let kind = TileKind::from_str(t.get("kind")?.as_str()?)?;
            let slot = t.get("slot").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let label = t
                .get("label")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let visible = t.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);
            let page = t.get("page").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let mut col = t.get("col").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let mut row = t.get("row").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            if version < 2 {
                col *= 2;
                row *= 2;
            }
            let entity_id = t
                .get("entity_id")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let extra_entity_ids = t
                .get("extra_entity_ids")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            tiles.push(Tile {
                id,
                kind,
                slot,
                label: if label.is_empty() {
                    kind.title().into()
                } else {
                    label
                },
                visible,
                page,
                col,
                row,
                entity_id,
                extra_entity_ids,
            });
        }
        // 旧版本内置的演示/测试卡片（未绑定任何 HA 实体）不属于用户真实设备，迁移时清空
        const LEGACY_DEMO_IDS: [&str; 11] = [
            "ac_living",
            "humid_living",
            "sensor_living",
            "socket_living",
            "socket_study",
            "scene_home",
            "scene_movie",
            "scene_sleep",
            "tv_living",
            "speaker_living",
            "camera_living",
        ];
        let legacy_demo = !tiles.is_empty()
            && tiles
                .iter()
                .all(|t| t.entity_id.is_none() && LEGACY_DEMO_IDS.contains(&t.id.as_str()));
        if legacy_demo {
            tiles.clear();
            sensor_id = None;
        }
        Some(Self {
            pages,
            sensor_id,
            tiles,
        })
    }

    fn find_free_spot(&self, sw: usize, sh: usize) -> Option<(usize, usize, usize)> {
        let fits = |page: usize, col: usize, row: usize| {
            self.tiles.iter().all(|t| {
                if t.page != page {
                    return true;
                }
                let (tw, th) = t.span();
                col + sw <= t.col || col >= t.col + tw || row + sh <= t.row || row >= t.row + th
            })
        };
        for page in 0..self.pages {
            for row in 0..=(GRID_ROWS - sh) {
                for col in 0..=(GRID_COLS - sw) {
                    if fits(page, col, row) {
                        return Some((page, col, row));
                    }
                }
            }
        }
        if self.pages < MAX_PAGES {
            return Some((self.pages, 0, 0));
        }
        None
    }

    /// 按 entity_id 创建并放置一张新卡片（同一实体不可重复添加）
    pub fn add_entity_tile(
        &mut self,
        entity_id: &str,
        kind: TileKind,
        label: &str,
    ) -> Result<String, String> {
        self.add_entity_tile_with_extra(entity_id, kind, label, &[])
    }

    pub fn add_entity_tile_with_extra(
        &mut self,
        entity_id: &str,
        kind: TileKind,
        label: &str,
        extra_entity_ids: &[String],
    ) -> Result<String, String> {
        let entity_id = entity_id.trim();
        if entity_id.is_empty() {
            return Err("实体 ID 为空".into());
        }
        if self
            .tiles
            .iter()
            .any(|t| t.entity_id.as_deref() == Some(entity_id))
        {
            return Err(format!("实体已添加：{entity_id}"));
        }
        let (sw, sh) = kind.span();
        let (page, col, row) = self
            .find_free_spot(sw, sh)
            .ok_or_else(|| "没有空位，可先删除部分设备或调整布局".to_string())?;
        let mut id = entity_id.to_string();
        let mut n = 2usize;
        while self.tiles.iter().any(|t| t.id == id) {
            id = format!("{entity_id}_{n}");
            n += 1;
        }
        let old_pages = self.pages;
        self.pages = self.pages.max(page + 1);
        self.tiles.push(Tile {
            id: id.clone(),
            kind,
            slot: 0,
            label: if label.trim().is_empty() {
                kind.title().into()
            } else {
                label.trim().to_string()
            },
            visible: true,
            page,
            col,
            row,
            entity_id: Some(entity_id.to_string()),
            extra_entity_ids: extra_entity_ids.to_vec(),
        });
        if let Err(e) = self.validate() {
            self.tiles.pop();
            self.pages = old_pages;
            return Err(e);
        }
        Ok(id)
    }

    /// 校验边界、重叠、重复 id、温湿度计引用；所有卡片（含隐藏）都占位避免恢复显示时重叠
    pub fn validate(&self) -> Result<(), String> {
        if self.pages == 0 || self.pages > MAX_PAGES {
            return Err("页数超出范围".into());
        }
        let mut occupied = std::collections::HashSet::new();
        for (i, t) in self.tiles.iter().enumerate() {
            if self.tiles[..i].iter().any(|o| o.id == t.id) {
                return Err(format!("设备 id 重复：{}", t.id));
            }
            if t.page >= self.pages {
                return Err(format!("{} 的页超出范围", t.label));
            }
            if let Some(id) = &t.entity_id {
                if id.is_empty() || !id.contains('.') || id.chars().any(char::is_whitespace) {
                    return Err(format!("{} 的 HA 实体 ID 格式无效：{}", t.label, id));
                }
            }
            let (sw, sh) = t.span();
            if t.col + sw > GRID_COLS || t.row + sh > GRID_ROWS {
                return Err(format!("{} 超出栅格范围", t.label));
            }
            for r in t.row..t.row + sh {
                for c in t.col..t.col + sw {
                    if !occupied.insert((t.page, r, c)) {
                        return Err(format!("{} 与其他设备重叠", t.label));
                    }
                }
            }
        }
        if let Some(id) = &self.sensor_id {
            let Some(t) = self.tiles.iter().find(|t| &t.id == id) else {
                return Err("温湿度计设备不存在".into());
            };
            if t.kind != TileKind::Sensor {
                return Err("温湿度计选择错误".into());
            }
        }
        Ok(())
    }

    pub fn save(&self) -> Result<(), String> {
        self.validate()?;
        let tiles: Vec<serde_json::Value> = self
            .tiles
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id,
                    "kind": t.kind.as_str(),
                    "slot": t.slot,
                    "label": t.label,
                    "visible": t.visible,
                    "page": t.page,
                    "col": t.col,
                    "row": t.row,
                    "entity_id": t.entity_id,
                    "extra_entity_ids": t.extra_entity_ids,
                })
            })
            .collect();
        let body = serde_json::json!({
            "version": 3,
            "pages": self.pages,
            "sensor_id": self.sensor_id,
            "tiles": tiles,
        });
        let text = serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?;
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写入布局配置失败：{e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &path).map_err(|e| format!("保存布局配置失败：{e}"))
    }
}

/// 所有可点击控件 / 手势动作
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PagePrev,
    PageNext,
    PageTo(usize),
    AcPower(usize),
    AcTempDec(usize),
    AcTempInc(usize),
    AcMode(usize, usize),
    AcFanStep(usize, i32),
    AcFanAuto(usize),
    HumPower(usize),
    HumTargetDec(usize),
    HumTargetInc(usize),
    HumMode(usize, usize),
    HumSelfClean(usize),
    SocketOpen(usize),
    SocketToggle(usize),
    Scene(usize),
    TvPower(usize),
    TvVolDec(usize),
    TvVolInc(usize),
    TvSource(usize),
    SpeakerPower(usize),
    SpeakerPlay(usize),
    SpeakerPrev(usize),
    SpeakerNext(usize),
    SpeakerVolDec(usize),
    SpeakerVolInc(usize),
    DetailBack,
    SocketPower,
    SocketTimer(usize),
}

#[derive(Clone, Copy)]
pub struct Pointer {
    pub start_x: f64,
    pub start_y: f64,
    pub dx: f64,
    pub dy: f64,
    pub active: bool,
    pub cancelled: bool,
    pub hit: Option<Action>,
}

#[derive(Clone, Copy)]
pub struct Slide {
    pub from: f64,
    pub target: f64,
    pub target_page: Option<usize>,
    pub start: Instant,
    pub duration_ms: f64,
}
impl Slide {
    /// ease-out cubic 当前偏移
    pub fn current(&self) -> f64 {
        let t = (self.start.elapsed().as_secs_f64() * 1000.0 / self.duration_ms).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        self.from + (self.target - self.from) * e
    }
}

pub struct Demo {
    /// 每张卡片独立的设备状态，键为 Tile.id
    pub states: std::collections::HashMap<String, DeviceState>,
    /// 当前左右滑动页
    pub page: usize,
    /// 插座详情页打开的是哪张卡片（layout.tiles 下标）
    pub detail_socket: Option<usize>,
    /// 详情页选中的定时关闭（分钟）；None = 未设置
    pub detail_timer: Option<u32>,
    /// 场景按钮点击后的短暂高亮 (layout.tiles 下标, 触发时刻)
    pub scene_flash: Option<(usize, Instant)>,
    pub pointer: Option<Pointer>,
    pub slide: Option<Slide>,
    /// 可配置布局（位置/可见/页/右上角温湿度计）
    pub layout: Layout,
}

impl Default for Demo {
    fn default() -> Self {
        let layout = Layout::default();
        let mut states = std::collections::HashMap::new();
        for tile in &layout.tiles {
            let st = DeviceState::new(tile.kind, &tile.label);
            states.insert(tile.id.clone(), st);
        }
        Self {
            states,
            page: 0,
            detail_socket: None,
            detail_timer: None,
            scene_flash: None,
            pointer: None,
            slide: None,
            layout,
        }
    }
}

impl Demo {
    pub fn with_layout(layout: Layout) -> Self {
        let mut d = Self::default();
        d.set_layout(layout);
        d
    }

    /// 替换布局并保留同 id 卡片的状态；新增卡片初始化为默认状态，移除的丢弃
    pub fn set_layout(&mut self, layout: Layout) {
        let mut old = std::mem::take(&mut self.states);
        let mut states = std::collections::HashMap::with_capacity(layout.tiles.len());
        for tile in &layout.tiles {
            let mut st = match old.remove(&tile.id) {
                Some(st) if st.kind() == tile.kind => st,
                _ => DeviceState::new(tile.kind, &tile.label),
            };
            match &mut st {
                DeviceState::Socket(s) => s.name = tile.label.clone(),
                DeviceState::Scene(s) => s.name = tile.label.clone(),
                DeviceState::Camera(s) => s.name = tile.label.clone(),
                _ => {}
            }
            states.insert(tile.id.clone(), st);
        }
        self.layout = layout;
        self.states = states;
        self.page = self.page.min(self.page_count() - 1);
        self.pointer = None;
        self.slide = None;
        self.scene_flash = None;
        self.detail_socket = self
            .detail_socket
            .filter(|&i| matches!(self.layout.tiles.get(i), Some(t) if t.kind == TileKind::Socket));
        if self.detail_socket.is_none() {
            self.detail_timer = None;
        }
    }

    /// 运行时分页数：到最后一个可见设备所在页（配置里多出的空白编辑页不显示）
    pub fn page_count(&self) -> usize {
        let max_page = self
            .layout
            .tiles
            .iter()
            .filter(|t| t.visible)
            .map(|t| t.page + 1)
            .max()
            .unwrap_or(1);
        max_page.clamp(1, self.layout.pages.clamp(1, MAX_PAGES))
    }

    /// 右上角温湿度数据：仅来自配置选中的温湿度计；没有选中时返回 None
    pub fn selected_sensor(&self) -> Option<(String, Option<f64>, Option<i32>)> {
        let id = self.layout.sensor_id.as_deref()?;
        let tile = self
            .layout
            .tiles
            .iter()
            .find(|t| t.id == id && t.kind == TileKind::Sensor)?;
        let Some(DeviceState::Sensor(s)) = self.states.get(&tile.id) else {
            return None;
        };
        Some((tile.label.clone(), s.temp_c, s.hum))
    }

    fn state_mut_at(&mut self, idx: usize) -> Option<&mut DeviceState> {
        let id = self.layout.tiles.get(idx)?.id.clone();
        self.states.get_mut(&id)
    }

    /// 执行一个本地模拟动作（后续替换成 HA service 调用）
    pub fn apply(&mut self, act: Action) {
        match act {
            Action::PagePrev => {
                if self.detail_socket.is_none() && self.page > 0 {
                    self.page -= 1;
                }
            }
            Action::PageNext => {
                if self.detail_socket.is_none() && self.page + 1 < self.page_count() {
                    self.page += 1;
                }
            }
            Action::PageTo(p) => {
                if self.detail_socket.is_none() {
                    self.page = p.min(self.page_count() - 1);
                }
            }
            Action::AcPower(idx) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    a.on = !a.on;
                }
            }
            Action::AcTempDec(idx) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    if let Some(t) = a.target {
                        a.target = Some((t - 1.0).clamp(16.0, 30.0));
                    }
                }
            }
            Action::AcTempInc(idx) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    if let Some(t) = a.target {
                        a.target = Some((t + 1.0).clamp(16.0, 30.0));
                    }
                }
            }
            Action::AcMode(idx, i) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    if let Some(m) = AcMode::ALL.get(i) {
                        a.mode = Some(*m);
                    }
                }
            }
            Action::AcFanStep(idx, delta) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    if let Some(f) = a.fan {
                        a.fan = Some(f.step(delta));
                    }
                }
            }
            Action::AcFanAuto(idx) => {
                if let Some(DeviceState::Ac(a)) = self.state_mut_at(idx) {
                    a.fan = Some(FanSpeed::Auto);
                }
            }
            Action::HumPower(idx) => {
                if let Some(DeviceState::Humidifier(h)) = self.state_mut_at(idx) {
                    h.on = !h.on;
                }
            }
            Action::HumTargetDec(idx) => {
                if let Some(DeviceState::Humidifier(h)) = self.state_mut_at(idx) {
                    if let Some(v) = h.target_rh {
                        h.target_rh = Some((v - 5).clamp(30, 80));
                    }
                }
            }
            Action::HumTargetInc(idx) => {
                if let Some(DeviceState::Humidifier(h)) = self.state_mut_at(idx) {
                    if let Some(v) = h.target_rh {
                        h.target_rh = Some((v + 5).clamp(30, 80));
                    }
                }
            }
            Action::HumMode(idx, i) => {
                if let Some(DeviceState::Humidifier(h)) = self.state_mut_at(idx) {
                    if let Some(m) = HumMode::ALL.get(i) {
                        h.mode = Some(*m);
                    }
                }
            }
            Action::HumSelfClean(_) => {}
            Action::SocketToggle(idx) => {
                if let Some(DeviceState::Socket(sock)) = self.state_mut_at(idx) {
                    sock.on = !sock.on;
                    sock.power_w = Some(if sock.on { 114.0 } else { 0.0 });
                }
            }
            Action::SocketOpen(idx) => {
                if matches!(self.layout.tiles.get(idx), Some(t) if t.kind == TileKind::Socket) {
                    self.detail_socket = Some(idx);
                    self.detail_timer = None;
                }
            }
            Action::Scene(idx) => {
                if matches!(self.state_mut_at(idx), Some(DeviceState::Scene(_))) {
                    self.scene_flash = Some((idx, Instant::now()));
                }
            }
            Action::TvPower(idx) => {
                if let Some(DeviceState::Tv(t)) = self.state_mut_at(idx) {
                    t.on = !t.on;
                }
            }
            Action::TvVolDec(idx) => {
                if let Some(DeviceState::Tv(t)) = self.state_mut_at(idx) {
                    if let Some(v) = t.volume {
                        t.volume = Some((v - 1).clamp(0, 50));
                    }
                }
            }
            Action::TvVolInc(idx) => {
                if let Some(DeviceState::Tv(t)) = self.state_mut_at(idx) {
                    if let Some(v) = t.volume {
                        t.volume = Some((v + 1).clamp(0, 50));
                    }
                }
            }
            Action::TvSource(idx) => {
                if let Some(DeviceState::Tv(t)) = self.state_mut_at(idx) {
                    t.source_idx = (t.source_idx + 1) % Tv::SOURCES.len();
                    t.source = Some(Tv::SOURCES[t.source_idx].to_string());
                }
            }
            Action::SpeakerPower(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    sp.on = !sp.on;
                    if !sp.on {
                        sp.playing = false;
                    }
                }
            }
            Action::SpeakerPlay(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    if sp.on {
                        sp.playing = !sp.playing;
                    }
                }
            }
            Action::SpeakerPrev(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    sp.track_idx =
                        (sp.track_idx + Speaker::TRACKS.len() - 1) % Speaker::TRACKS.len();
                    sp.track_text = Some(Speaker::TRACKS[sp.track_idx].to_string());
                }
            }
            Action::SpeakerNext(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    sp.track_idx = (sp.track_idx + 1) % Speaker::TRACKS.len();
                    sp.track_text = Some(Speaker::TRACKS[sp.track_idx].to_string());
                }
            }
            Action::SpeakerVolDec(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    if let Some(v) = sp.volume {
                        sp.volume = Some((v - 1).clamp(0, 40));
                    }
                }
            }
            Action::SpeakerVolInc(idx) => {
                if let Some(DeviceState::Speaker(sp)) = self.state_mut_at(idx) {
                    if let Some(v) = sp.volume {
                        sp.volume = Some((v + 1).clamp(0, 40));
                    }
                }
            }
            Action::DetailBack => self.detail_socket = None,
            Action::SocketPower => {
                if let Some(i) = self.detail_socket {
                    if let Some(DeviceState::Socket(sock)) = self.state_mut_at(i) {
                        sock.on = !sock.on;
                        sock.power_w = Some(if sock.on { 42.6 } else { 0.0 });
                    }
                }
            }
            Action::SocketTimer(slot) => {
                self.detail_timer = match slot {
                    0 => Some(15),
                    1 => Some(30),
                    2 => Some(60),
                    _ => None,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_layout() -> Layout {
        let tile = |id: &str, kind: TileKind, slot: usize, label: &str, page, col, row| Tile {
            id: id.into(),
            kind,
            slot,
            label: label.into(),
            visible: true,
            page,
            col,
            row,
            entity_id: None,
            extra_entity_ids: Vec::new(),
        };
        Layout {
            pages: 3,
            sensor_id: Some("sensor_living".into()),
            tiles: vec![
                tile("ac_living", TileKind::Ac, 0, "客厅空调", 0, 0, 0),
                tile(
                    "humid_living",
                    TileKind::Humidifier,
                    0,
                    "客厅加湿器",
                    0,
                    10,
                    0,
                ),
                tile("sensor_living", TileKind::Sensor, 0, "客厅温湿度", 0, 18, 0),
                tile("socket_living", TileKind::Socket, 0, "客厅插座", 0, 21, 0),
                tile("socket_study", TileKind::Socket, 1, "书房插座", 0, 18, 2),
                tile("scene_home", TileKind::Scene, 0, "回家模式", 0, 21, 2),
                tile("scene_movie", TileKind::Scene, 1, "观影模式", 2, 0, 0),
                tile("scene_sleep", TileKind::Scene, 2, "睡眠模式", 2, 3, 0),
                tile("tv_living", TileKind::Tv, 0, "客厅电视", 1, 0, 0),
                tile("speaker_living", TileKind::Speaker, 0, "客厅音箱", 1, 8, 0),
                tile("camera_living", TileKind::Camera, 0, "客厅摄像机", 1, 16, 0),
            ],
        }
    }

    fn tile_idx(d: &Demo, id: &str) -> usize {
        d.layout.tiles.iter().position(|t| t.id == id).unwrap()
    }

    #[test]
    fn demo_actions_drive_layout_state() {
        let mut d = Demo::with_layout(test_layout());
        if let Some(DeviceState::Ac(ac)) = d.states.get_mut("ac_living") {
            ac.on = true;
            ac.room_c = Some(24.6);
            ac.target = Some(26.0);
            ac.mode = Some(AcMode::Cool);
            ac.fan = Some(FanSpeed::Auto);
        }
        if let Some(DeviceState::Humidifier(h)) = d.states.get_mut("humid_living") {
            h.on = true;
            h.target_rh = Some(55);
            h.mode = Some(HumMode::Smart);
        }
        if let Some(DeviceState::Speaker(sp)) = d.states.get_mut("speaker_living") {
            sp.on = true;
            sp.playing = true;
        }
        assert_eq!(d.page, 0);
        d.apply(Action::PageNext);
        assert_eq!(d.page, 1);
        d.apply(Action::PagePrev);
        assert_eq!(d.page, 0);

        let ac_i = tile_idx(&d, "ac_living");
        let hum_i = tile_idx(&d, "humid_living");
        let sock_i = tile_idx(&d, "socket_living");
        let scene_i = tile_idx(&d, "scene_movie");
        let tv_i = tile_idx(&d, "tv_living");
        let spk_i = tile_idx(&d, "speaker_living");

        let Some(DeviceState::Ac(ac)) = d.states.get("ac_living") else {
            panic!("ac state missing");
        };
        let target = ac.target;
        d.apply(Action::AcTempInc(ac_i));
        d.apply(Action::AcMode(ac_i, 1));
        d.apply(Action::AcFanStep(ac_i, 3));
        d.apply(Action::AcPower(ac_i));
        let Some(DeviceState::Ac(ac)) = d.states.get("ac_living") else {
            panic!("ac state missing");
        };
        assert_eq!(ac.target, target.map(|t| t + 1.0));
        assert_eq!(ac.mode, Some(AcMode::Heat));
        assert_eq!(ac.fan, Some(FanSpeed::Level(1)));
        assert!(!ac.on);
        d.apply(Action::AcFanStep(ac_i, 2));
        d.apply(Action::AcFanAuto(ac_i));
        let Some(DeviceState::Ac(ac)) = d.states.get("ac_living") else {
            panic!("ac state missing");
        };
        assert_eq!(ac.fan, Some(FanSpeed::Auto));

        d.apply(Action::HumTargetInc(hum_i));
        d.apply(Action::HumMode(hum_i, 2));
        let Some(DeviceState::Humidifier(h)) = d.states.get("humid_living") else {
            panic!("humid state missing");
        };
        assert_eq!(h.target_rh, Some(60));
        assert_eq!(h.mode, Some(HumMode::Strong));

        d.apply(Action::SocketOpen(sock_i));
        assert_eq!(d.detail_socket, Some(sock_i));
        let was_on = match d.states.get("socket_living") {
            Some(DeviceState::Socket(s)) => s.on,
            _ => panic!("socket state missing"),
        };
        d.apply(Action::SocketPower);
        let Some(DeviceState::Socket(sock)) = d.states.get("socket_living") else {
            panic!("socket state missing");
        };
        assert_eq!(sock.on, !was_on);
        assert_eq!(sock.power_w, Some(if sock.on { 42.6 } else { 0.0 }));
        d.apply(Action::SocketTimer(1));
        assert_eq!(d.detail_timer, Some(30));
        d.apply(Action::SocketTimer(3));
        assert_eq!(d.detail_timer, None);
        d.apply(Action::DetailBack);
        assert_eq!(d.detail_socket, None);

        d.apply(Action::Scene(scene_i));
        assert!(d.scene_flash.is_some_and(|(i, _)| i == scene_i));
        d.apply(Action::TvSource(tv_i));
        let Some(DeviceState::Tv(tv)) = d.states.get("tv_living") else {
            panic!("tv state missing");
        };
        assert_eq!(tv.source(), "HDMI 2");
        d.apply(Action::SpeakerPlay(spk_i));
        let Some(DeviceState::Speaker(sp)) = d.states.get("speaker_living") else {
            panic!("speaker state missing");
        };
        assert!(!sp.playing);
    }

    #[test]
    fn add_entity_tile_creates_dynamic_devices() {
        let mut layout = test_layout();
        let id = layout
            .add_entity_tile("climate.bedroom", TileKind::Ac, "卧室空调")
            .unwrap();
        assert_eq!(id, "climate.bedroom");
        assert!(layout
            .add_entity_tile("climate.bedroom", TileKind::Ac, "卧室空调")
            .is_err());
        let tile = layout.tiles.iter().find(|t| t.id == id).unwrap();
        assert_eq!(tile.entity_id.as_deref(), Some("climate.bedroom"));
        assert_eq!(tile.label, "卧室空调");
        layout.validate().unwrap();

        let mut d = Demo::with_layout(layout);
        assert!(matches!(
            d.states.get("climate.bedroom"),
            Some(DeviceState::Ac(_))
        ));
        assert!(matches!(
            d.states.get("ac_living"),
            Some(DeviceState::Ac(_))
        ));
        // 删除后仍保留其他设备状态
        let mut layout2 = d.layout.clone();
        layout2.tiles.retain(|t| t.id != "climate.bedroom");
        d.set_layout(layout2);
        assert!(!d.states.contains_key("climate.bedroom"));
        assert!(d.states.contains_key("ac_living"));
    }

    #[test]
    fn layout_json_migrates_v1_and_reads_entity_id() {
        let v1 = r#"{
            "version": 1,
            "pages": 1,
            "sensor_id": "sensor_living",
            "tiles": [
                {"id":"ac_living","kind":"ac","slot":0,"label":"客厅空调","visible":true,"page":0,"col":0,"row":0},
                {"id":"humid_living","kind":"humidifier","slot":0,"label":"客厅加湿器","visible":true,"page":0,"col":5,"row":0,"entity_id":" humidifier.living "},
                {"id":"sensor_living","kind":"sensor","slot":0,"label":"客厅温湿度","visible":true,"page":0,"col":9,"row":0}
            ]
        }"#;
        let layout = Layout::from_json(v1).unwrap();
        assert_eq!(layout.tiles[0].col, 0);
        assert_eq!(layout.tiles[1].col, 10);
        assert_eq!(
            layout.tiles[1].entity_id.as_deref(),
            Some("humidifier.living")
        );
        assert_eq!(layout.tiles[2].row, 0);
        layout.validate().unwrap();

        let bad = r#"{
            "version": 3,
            "pages": 1,
            "tiles": [
                {"id":"ac_living","kind":"ac","slot":0,"label":"客厅空调","visible":true,"page":0,"col":0,"row":0,"entity_id":"bad id"}
            ]
        }"#;
        let bad_layout = Layout::from_json(bad).unwrap();
        assert!(bad_layout.validate().is_err());
    }
}
