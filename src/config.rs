//! 数据源配置（和风天气直连 JWT），存放在用户目录，源码与二进制里不含真实地址与凭据
use std::path::PathBuf;

#[derive(Clone, Default)]
pub struct NetCfg {
    pub qweather_host: String,
    pub qweather_kid: String,
    pub qweather_sub: String,
    pub qweather_key: String,
    /// city = 用城市编码；coord = 用经纬度（两者只生效一个）
    pub qweather_loc_mode: String,
    pub qweather_city: String,
    pub qweather_lat: String,
    pub qweather_lon: String,
}

impl NetCfg {
    pub fn loc_mode(&self) -> &str {
        match self.qweather_loc_mode.trim() {
            "city" => "city",
            "coord" => "coord",
            _ => {
                let lat = self.qweather_lat.trim();
                let lon = self.qweather_lon.trim();
                if self.qweather_city.trim().is_empty() && !lat.is_empty() && !lon.is_empty() {
                    "coord"
                } else {
                    "city"
                }
            }
        }
    }

    /// 和风 v7 location 参数：城市编码，或 "经度,纬度"（最多两位小数）
    pub fn weather_location(&self) -> Option<String> {
        if self.loc_mode() == "coord" {
            let lon: f64 = self.qweather_lon.trim().parse().ok()?;
            let lat: f64 = self.qweather_lat.trim().parse().ok()?;
            if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
                return None;
            }
            Some(format!("{lon:.2},{lat:.2}"))
        } else {
            let c = self.qweather_city.trim();
            if c.is_empty() {
                None
            } else {
                Some(c.to_string())
            }
        }
    }
}

pub fn config_dir() -> PathBuf {
    let mut p = gtk::glib::user_config_dir();
    p.push("life-panel");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// 可选的自定义背景；不存在时用打包内置的背景图
pub fn background_path() -> PathBuf {
    config_dir().join("background.jpg")
}

pub fn net_path() -> PathBuf {
    let mut p = config_dir();
    p.push("network.conf");
    p
}

fn set_private(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

impl NetCfg {
    pub fn load() -> Self {
        let mut cfg = NetCfg::default();
        let text = match std::fs::read_to_string(net_path()) {
            Ok(t) => t,
            Err(_) => return cfg,
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (k, v) = match line.split_once('=') {
                Some(kv) => kv,
                None => continue,
            };
            let v = v.trim().to_string();
            match k.trim() {
                "qweather_host" => cfg.qweather_host = v,
                "qweather_kid" => cfg.qweather_kid = v,
                "qweather_sub" => cfg.qweather_sub = v,
                "qweather_key" => cfg.qweather_key = v,
                "qweather_loc_mode" => cfg.qweather_loc_mode = v,
                "qweather_city" => cfg.qweather_city = v,
                "qweather_lat" => cfg.qweather_lat = v,
                "qweather_lon" => cfg.qweather_lon = v,
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = net_path();
        let body = format!(
            "# Life Dashboard 数据源配置（本文件含访问凭据，权限 600，不要提交到任何仓库）\n\
             qweather_host={}\n\
             qweather_kid={}\n\
             qweather_sub={}\n\
             qweather_key={}\n\
             qweather_loc_mode={}\n\
             qweather_city={}\n\
             qweather_lat={}\n\
             qweather_lon={}\n",
            self.qweather_host.trim(),
            self.qweather_kid.trim(),
            self.qweather_sub.trim(),
            self.qweather_key.trim().replace(['\n', '\r'], ""),
            self.loc_mode(),
            self.qweather_city.trim(),
            self.qweather_lat.trim(),
            self.qweather_lon.trim(),
        );
        let tmp = path.with_extension("conf.tmp");
        std::fs::write(&tmp, body)?;
        set_private(&tmp);
        std::fs::rename(&tmp, &path)?;
        set_private(&path);
        Ok(())
    }
}

/// Home Assistant 只读连接配置；两者留空表示关闭 HA 接入
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HaCfg {
    pub url: String,
    pub token: String,
}

pub fn ha_api_path() -> PathBuf {
    let mut p = config_dir();
    p.push("ha_api.conf");
    p
}

impl HaCfg {
    pub fn configured(&self) -> bool {
        !self.url.trim().is_empty() && !self.token.trim().is_empty()
    }

    pub fn load() -> Self {
        let mut cfg = HaCfg::default();
        let Ok(text) = std::fs::read_to_string(ha_api_path()) else {
            return cfg;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim() {
                "ha_url" => cfg.url = v,
                "ha_token" => cfg.token = v,
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = ha_api_path();
        let body = format!(
            "# Life Dashboard Home Assistant 连接配置（含访问令牌，权限 600，不要提交到任何仓库）\n\
             # 留空即关闭 HA 接入；当前版本仅做只读轮询，不会向设备发送控制指令\n\
             ha_url={}\n\
             ha_token={}\n",
            self.url.trim().replace(['\n', '\r'], ""),
            self.token.trim().replace(['\n', '\r'], ""),
        );
        let tmp = path.with_extension("conf.tmp");
        std::fs::write(&tmp, body)?;
        set_private(&tmp);
        std::fs::rename(&tmp, &path)?;
        set_private(&path);
        Ok(())
    }
}
