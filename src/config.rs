//! 数据源配置（天气接口 / MQTT），存放在用户目录，源码与二进制里不含真实地址
use std::path::PathBuf;

#[derive(Clone, Default)]
pub struct NetCfg {
    pub weather_url: String,
    pub mqtt_url: String,
    pub mqtt_user: String,
    pub mqtt_pass: String,
    pub mqtt_topic: String,
}

pub fn config_dir() -> PathBuf {
    let mut p = gtk::glib::user_config_dir();
    p.push("life-panel");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// 可选的自定义背景（放在本机，不进仓库）；不存在时用内置中性背景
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
                "weather_url" => cfg.weather_url = v,
                "mqtt_url" => cfg.mqtt_url = v,
                "mqtt_user" => cfg.mqtt_user = v,
                "mqtt_pass" => cfg.mqtt_pass = v,
                "mqtt_topic" => cfg.mqtt_topic = v,
                _ => {}
            }
        }
        if cfg.mqtt_topic.trim().is_empty() {
            cfg.mqtt_topic = "iot/dashboard/sensor/th".to_string();
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = net_path();
        let body = format!(
            "# Life Dashboard 数据源配置（本文件含访问凭据，权限 600，不要提交到任何仓库）\n\
             weather_url={}\n\
             mqtt_url={}\n\
             mqtt_user={}\n\
             mqtt_pass={}\n\
             mqtt_topic={}\n",
            self.weather_url.trim(),
            self.mqtt_url.trim(),
            self.mqtt_user.trim(),
            self.mqtt_pass.trim(),
            if self.mqtt_topic.trim().is_empty() {
                "iot/dashboard/sensor/th"
            } else {
                self.mqtt_topic.trim()
            }
        );
        let tmp = path.with_extension("conf.tmp");
        std::fs::write(&tmp, body)?;
        set_private(&tmp);
        std::fs::rename(&tmp, &path)?;
        set_private(&path);
        Ok(())
    }
}
