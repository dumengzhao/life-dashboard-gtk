//! 托盘图标 + 菜单（StatusNotifierItem，ksni 纯 Rust 实现）
use gtk::{gdk_pixbuf, gio, glib};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, SubMenu};
use ksni::{Icon, Tray};

use crate::{theme, Msg, TrayCmd, TrayPrefs};

pub struct LifeTray {
    tx: glib::Sender<Msg>,
    icons: Vec<Icon>,
    pub dark: bool,
    pub manual: bool,
    pub fullscreen: bool,
    pub startup_full: bool,
    pub theme_id: &'static str,
    pub glow: theme::GlowLevel,
    pub grid_on: bool,
    pub theme_auto: bool,
    pub theme_auto_secs: u64,
    pub update_label: String,
    pub update_ready: bool,
    pub update_busy: bool,
}

pub fn tray_icons(size: i32) -> Vec<Icon> {
    let bytes = glib::Bytes::from_static(include_bytes!("../assets/icon.png"));
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    let pb = match gdk_pixbuf::Pixbuf::from_stream(&stream, gio::Cancellable::NONE) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    let pb = pb.scale_simple(size, size, gdk_pixbuf::InterpType::Bilinear);
    let pb = match pb {
        Some(p) => p,
        None => return Vec::new(),
    };
    let (w, h, stride, nch) = (
        pb.width() as usize,
        pb.height() as usize,
        pb.rowstride() as usize,
        pb.n_channels() as usize,
    );
    let px = pb.read_pixel_bytes();
    let data = px.as_ref();
    let mut argb = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let o = y * stride + x * nch;
            let (r, g, b, a) = if nch >= 4 {
                (data[o], data[o + 1], data[o + 2], data[o + 3])
            } else {
                (data[o], data[o + 1], data[o + 2], 255)
            };
            argb.extend_from_slice(&[a, r, g, b]); // ARGB32, network byte order
        }
    }
    vec![Icon {
        width: w as i32,
        height: h as i32,
        data: argb,
    }]
}

impl LifeTray {
    fn send(&self, cmd: TrayCmd) {
        // Wayland 下必须带 xdg_activation token，gtk_window_set_startup_id 后 present 才能真正置顶/聚焦
        let token = ksni::current_xdg_activation_token();
        if std::env::var_os("LIFE_DEBUG").is_some() {
            eprintln!("[tray] cmd token={}", token.is_some());
        }
        let _ = self.tx.send(Msg::Tray(cmd, token));
    }

    fn check(label: &str, checked: bool, cmd: TrayCmd) -> MenuItem<Self> {
        MenuItem::Checkmark(CheckmarkItem {
            label: label.to_string(),
            checked,
            activate: Box::new(move |t: &mut Self| t.send(cmd)),
            ..Default::default()
        })
    }
}

impl Tray for LifeTray {
    fn id(&self) -> String {
        "life-panel".into()
    }

    fn title(&self) -> String {
        "Life Dashboard".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    /// 单击托盘图标：把面板叫回来
    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayCmd::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::Standard(StandardItem {
                label: "显示面板".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::Show)),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: if self.fullscreen {
                    "退出全屏".into()
                } else {
                    "全屏显示".into()
                },
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::ToggleFullscreen)),
                ..Default::default()
            }),
            LifeTray::check("启动时全屏", self.startup_full, TrayCmd::ToggleStartupFull),
            MenuItem::Separator,
            MenuItem::SubMenu(SubMenu {
                label: "主题".into(),
                submenu: vec![
                    LifeTray::check("自动（6:00-20:00）", !self.manual, TrayCmd::ThemeAuto),
                    LifeTray::check("亮色", self.manual && !self.dark, TrayCmd::ThemeLight),
                    LifeTray::check("暗色", self.manual && self.dark, TrayCmd::ThemeDark),
                ],
                ..Default::default()
            }),
            MenuItem::SubMenu(SubMenu {
                label: "配色主题".into(),
                submenu: theme::THEMES
                    .iter()
                    .map(|t| LifeTray::check(t.name, self.theme_id == t.id, TrayCmd::Theme(t)))
                    .collect(),
                ..Default::default()
            }),
            MenuItem::SubMenu(SubMenu {
                label: "发光强度".into(),
                submenu: [
                    theme::GlowLevel::Soft,
                    theme::GlowLevel::Normal,
                    theme::GlowLevel::High,
                ]
                .into_iter()
                .map(|g| LifeTray::check(g.label(), self.glow == g, TrayCmd::Glow(g)))
                .collect(),
                ..Default::default()
            }),
            LifeTray::check("透视网格", self.grid_on, TrayCmd::ToggleGrid),
            LifeTray::check("主题自动切换", self.theme_auto, TrayCmd::ToggleThemeAuto),
            MenuItem::SubMenu(SubMenu {
                label: format!("自动切换间隔（{}秒）", self.theme_auto_secs),
                submenu: [15u64, 30, 60, 120, 300, 600]
                    .into_iter()
                    .map(|sec| {
                        LifeTray::check(
                            &format!("{sec}秒"),
                            self.theme_auto_secs == sec,
                            TrayCmd::ThemeInterval(sec),
                        )
                    })
                    .collect(),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "立即刷新数据".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::Refresh)),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: self.update_label.clone(),
                enabled: !self.update_busy,
                activate: Box::new(|t: &mut Self| {
                    if t.update_ready {
                        t.send(TrayCmd::InstallUpdate)
                    } else {
                        t.send(TrayCmd::CheckUpdate)
                    }
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "智能家居设置…".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::HaSettings)),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "设置…".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::Settings)),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "退出面板".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayCmd::Quit)),
                ..Default::default()
            }),
        ]
    }
}

pub fn spawn(tx: glib::Sender<Msg>, p: TrayPrefs) -> Option<Handle<LifeTray>> {
    let tray = LifeTray {
        tx,
        icons: tray_icons(32),
        dark: p.dark,
        manual: p.manual,
        fullscreen: p.fullscreen,
        startup_full: p.startup_full,
        theme_id: p.theme_id,
        glow: p.glow,
        grid_on: p.grid_on,
        theme_auto: p.theme_auto,
        theme_auto_secs: p.theme_auto_secs,
        update_label: "检查更新".into(),
        update_ready: false,
        update_busy: false,
    };
    // 开机自启时可能早于桌面托盘 watcher 就绪：先注册并等 watcher 上线，避免托盘图标丢失
    match tray.assume_sni_available(true).spawn() {
        Ok(h) => Some(h),
        Err(e) => {
            eprintln!("[tray] 托盘初始化失败: {e}");
            None
        }
    }
}
