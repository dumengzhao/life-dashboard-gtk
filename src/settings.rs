//! 数据源设置：独立顶层窗口（不设 parent、不设 modal）
//! 注：GNOME 的 org.gnome.mutter attach-modal-dialogs=true 会把带父窗口的模态对话框吸附到父窗口，
//! 因此这里刻意不用 transient parent，也不设 modal，窗口可独立移动、独立存在。
use crate::config::NetCfg;
use gtk::prelude::*;
use std::rc::Rc;

const CSS: &str = r#"
.lp-window { background-color: #141821; }
.lp-card {
  background-color: #171b23;
  border: 1px solid rgba(255,255,255,0.14);
  border-radius: 12px;
  padding: 14px 16px;
}
.lp-title { color: #f2f4f8; font-size: 17px; font-weight: 600; }
.lp-label { color: #c9d1dc; }
.lp-hint  { color: #7d8797; font-size: 90%; }
.lp-entry { min-width: 340px; }
.lp-coord { min-width: 150px; }
.lp-window radiobutton, .lp-window checkbutton { color: #e6eaf2; }
.lp-window radiobutton label, .lp-window checkbutton label { color: #e6eaf2; }
"#;

fn install_css() {
    let provider = gtk::CssProvider::new();
    let _ = provider.load_from_data(CSS.as_bytes());
    if let Some(screen) = gtk::gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn hint_text() -> String {
    format!(
        "和风天气直连：Host/JWT 或位置留空则关闭天气；位置方式二选一（城市编码 / 经纬度）。保存到 {}（权限 600），保存后立即生效",
        crate::config::net_path().display()
    )
}

#[derive(Clone)]
pub struct SettingsUi {
    win: gtk::Window,
    hint: gtk::Label,
    host: gtk::Entry,
    kid: gtk::Entry,
    sub: gtk::Entry,
    key: gtk::Entry,
    mode_city: gtk::RadioButton,
    mode_coord: gtk::RadioButton,
    city: gtk::Entry,
    lat: gtk::Entry,
    lon: gtk::Entry,
    mqtt_url: gtk::Entry,
    user: gtk::Entry,
    pass: gtk::Entry,
    topic: gtk::Entry,
}

impl SettingsUi {
    pub fn new<FS, FC>(on_save: FS, on_close: FC) -> Self
    where
        FS: Fn(NetCfg) + 'static,
        FC: Fn() + Clone + 'static,
    {
        install_css();

        // 独立顶层窗口：无 parent、非 modal
        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title("Life Dashboard · 数据源设置");
        win.set_resizable(true);
        win.set_size_request(560, 380);
        win.set_position(gtk::WindowPosition::Center);
        win.set_keep_above(true);
        win.style_context().add_class("lp-window");

        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        outer.set_border_width(12);
        outer.style_context().add_class("lp-window");

        let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        card.style_context().add_class("lp-card");

        let title = gtk::Label::new(Some("数据源设置"));
        title.set_xalign(0.0);
        title.style_context().add_class("lp-title");
        card.add(&title);

        let grid = gtk::Grid::new();
        grid.set_row_spacing(6);
        grid.set_column_spacing(10);
        let row = std::cell::Cell::new(0i32);
        let add_field = |label: &str, value: &str, mask: bool, ph: &str| -> gtk::Entry {
            let l = gtk::Label::new(Some(label));
            l.set_xalign(1.0);
            l.style_context().add_class("lp-label");
            let e = gtk::Entry::new();
            e.set_text(value);
            e.set_visibility(!mask);
            e.set_placeholder_text(Some(ph));
            e.set_hexpand(true);
            e.style_context().add_class("lp-entry");
            let r = row.get();
            grid.attach(&l, 0, r, 1, 1);
            grid.attach(&e, 1, r, 1, 1);
            row.set(r + 1);
            e
        };

        let host = add_field(
            "和风 API Host",
            "",
            false,
            "abcxyz.qweatherapi.com",
        );
        let kid = add_field("JWT 凭据 ID (kid)", "", false, "控制台凭据 ID");
        let sub = add_field("JWT 项目 ID (sub)", "", false, "控制台项目 ID");
        let key = add_field(
            "Ed25519 私钥",
            "",
            true,
            "PKCS#8 私钥（单行 Base64 或 PEM）",
        );

        let mode_label = gtk::Label::new(Some("位置方式"));
        mode_label.set_xalign(1.0);
        mode_label.style_context().add_class("lp-label");
        let mode_city = gtk::RadioButton::with_label("城市编码");
        let mode_coord = gtk::RadioButton::with_label_from_widget(&mode_city, "经纬度");
        mode_city.set_active(true);
        let mode_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        mode_box.add(&mode_city);
        mode_box.add(&mode_coord);
        let r = row.get();
        grid.attach(&mode_label, 0, r, 1, 1);
        grid.attach(&mode_box, 1, r, 1, 1);
        row.set(r + 1);

        let city = add_field("城市编码", "", false, "101010100");
        let coord_row = row.get();
        let coord_label = gtk::Label::new(Some("纬度 / 经度"));
        coord_label.set_xalign(1.0);
        coord_label.style_context().add_class("lp-label");
        let coord_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let lat = gtk::Entry::new();
        lat.set_placeholder_text(Some("39.92"));
        lat.set_hexpand(true);
        lat.style_context().add_class("lp-coord");
        let lon = gtk::Entry::new();
        lon.set_placeholder_text(Some("116.41"));
        lon.set_hexpand(true);
        lon.style_context().add_class("lp-coord");
        coord_box.add(&lat);
        coord_box.add(&lon);
        grid.attach(&coord_label, 0, coord_row, 1, 1);
        grid.attach(&coord_box, 1, coord_row, 1, 1);
        row.set(coord_row + 1);
        let mqtt_url = add_field("MQTT 地址", "", false, "wss://<服务器>/mqtt");
        let user = add_field("MQTT 用户名", "", false, "只读账号");
        let pass = add_field("MQTT 密码", "", true, "口令");
        let topic = add_field(
            "MQTT 主题",
            "iot/dashboard/sensor/th",
            false,
            "iot/dashboard/sensor/th",
        );
        card.add(&grid);

        {
            let city = city.clone();
            let lat = lat.clone();
            let lon = lon.clone();
            let coord_btn = mode_coord.clone();
            mode_coord.connect_toggled(move |_| {
                let coord = coord_btn.is_active();
                city.set_sensitive(!coord);
                lat.set_sensitive(coord);
                lon.set_sensitive(coord);
            });
        }

        let show_pass = gtk::CheckButton::with_label("显示密钥/密码");
        show_pass.set_halign(gtk::Align::Start);
        show_pass.connect_toggled({
            let pass = pass.clone();
            let key = key.clone();
            move |c| {
                pass.set_visibility(c.is_active());
                key.set_visibility(c.is_active());
            }
        });
        card.add(&show_pass);

        let hint = gtk::Label::new(Some(&hint_text()));
        hint.set_xalign(0.0);
        hint.set_line_wrap(true);
        hint.set_max_width_chars(64);
        hint.style_context().add_class("lp-hint");
        card.add(&hint);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btns.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("返回");
        let save = gtk::Button::with_label("保存");
        btns.add(&cancel);
        btns.add(&save);
        card.add(&btns);

        outer.set_center_widget(Some(&card));
        win.add(&outer);

        let close = {
            let win = win.clone();
            let on_close = Rc::new(on_close);
            move || {
                win.hide();
                on_close();
            }
        };

        {
            let close = close.clone();
            cancel.connect_clicked(move |_| close());
        }
        {
            let close = close.clone();
            win.connect_delete_event(move |_, _| {
                close();
                gtk::glib::Propagation::Stop
            });
        }
        {
            let close = close.clone();
            win.connect_key_press_event(move |_, ev| {
                if ev.keyval().name().as_deref() == Some("Escape") {
                    close();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
        }
        {
            let h = host.clone();
            let k = kid.clone();
            let s = sub.clone();
            let ky = key.clone();
            let md_coord = mode_coord.clone();
            let c = city.clone();
            let la = lat.clone();
            let lo = lon.clone();
            let m = mqtt_url.clone();
            let u = user.clone();
            let p = pass.clone();
            let t = topic.clone();
            let save_cb = Rc::new(on_save);
            let close2 = close.clone();
            let hint = hint.clone();
            save.connect_clicked(move |_| {
                let cfg = NetCfg {
                    qweather_host: h.text().to_string(),
                    qweather_kid: k.text().to_string(),
                    qweather_sub: s.text().to_string(),
                    qweather_key: ky.text().to_string(),
                    qweather_loc_mode: if md_coord.is_active() {
                        "coord".into()
                    } else {
                        "city".into()
                    },
                    qweather_city: c.text().to_string(),
                    qweather_lat: la.text().to_string(),
                    qweather_lon: lo.text().to_string(),
                    mqtt_url: m.text().to_string(),
                    mqtt_user: u.text().to_string(),
                    mqtt_pass: p.text().to_string(),
                    mqtt_topic: t.text().to_string(),
                };
                if let Err(e) = cfg.save() {
                    eprintln!("[settings] 保存配置失败: {e}");
                    hint.set_markup(&format!(
                        "<span foreground='#ff6b6b'>保存失败：{}</span>",
                        gtk::glib::markup_escape_text(&e.to_string())
                    ));
                    return;
                }
                save_cb(cfg);
                close2();
            });
        }

        win.connect_map(|_| eprintln!("[settings] window mapped"));
        win.connect_unmap(|_| eprintln!("[settings] window unmapped"));
        outer.show_all();

        SettingsUi {
            win,
            hint,
            host,
            kid,
            sub,
            key,
            mode_city,
            mode_coord,
            city,
            lat,
            lon,
            mqtt_url,
            user,
            pass,
            topic,
        }
    }

    /// 将设置窗口置顶/聚焦；被遮挡时用 iconify → deiconify 让合成器重新激活
    pub fn present(&self, token: Option<&str>) {
        let was_mapped = self.win.is_mapped();
        self.win.set_keep_above(true);
        if !self.win.get_visible() {
            self.win.show();
        }
        self.win.deiconify();
        self.win.present();
        self.win.grab_focus();
        if let Some(g) = self.win.window() {
            g.raise();
        }
        // Wayland 下 set_startup_id 会立刻用 token 激活窗口，放在 present 之后
        if let Some(t) = token {
            self.win.set_startup_id(t);
        }
        if was_mapped && !self.win.is_active() && token.is_none() {
            self.win.iconify();
            let w = self.win.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                w.deiconify();
                w.present();
                w.grab_focus();
                if let Some(g) = w.window() {
                    g.raise();
                }
            });
        }
    }

    /// 主窗口需要置顶时，让设置窗口退出 always-on-top 层并下移
    pub fn lower(&self) {
        self.win.set_keep_above(false);
        if let Some(g) = self.win.window() {
            g.lower();
        }
    }

    pub fn show_with_token(&self, cur: &NetCfg, token: Option<&str>) {
        self.host.set_text(&cur.qweather_host);
        self.kid.set_text(&cur.qweather_kid);
        self.sub.set_text(&cur.qweather_sub);
        self.key.set_text(&cur.qweather_key);
        let mode = cur.loc_mode();
        if mode == "coord" {
            self.mode_coord.set_active(true);
        } else {
            self.mode_city.set_active(true);
        }
        let coord = mode == "coord";
        self.city.set_sensitive(!coord);
        self.lat.set_sensitive(coord);
        self.lon.set_sensitive(coord);
        self.city.set_text(&cur.qweather_city);
        self.lat.set_text(&cur.qweather_lat);
        self.lon.set_text(&cur.qweather_lon);
        self.mqtt_url.set_text(&cur.mqtt_url);
        self.user.set_text(&cur.mqtt_user);
        self.pass.set_text(&cur.mqtt_pass);
        let topic = if cur.mqtt_topic.trim().is_empty() {
            "iot/dashboard/sensor/th"
        } else {
            cur.mqtt_topic.as_str()
        };
        self.topic.set_text(topic);
        self.hint.set_text(&hint_text());
        self.present(token);
        if std::env::var_os("LIFE_DEBUG").is_some() {
            let w = self.win.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                let (ww, hh) = w.size();
                eprintln!("[settings] window size {ww}x{hh}");
            });
        }
    }
}
