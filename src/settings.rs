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
  padding: 18px 20px;
}
.lp-title { color: #f2f4f8; font-size: 17px; font-weight: 600; }
.lp-label { color: #c9d1dc; }
.lp-hint  { color: #7d8797; font-size: 90%; }
.lp-entry { min-width: 300px; }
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
        "留空则对应功能关闭。保存到 {}（权限 600），保存后立即生效",
        crate::config::net_path().display()
    )
}

#[derive(Clone)]
pub struct SettingsUi {
    win: gtk::Window,
    hint: gtk::Label,
    weather: gtk::Entry,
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
        // 尺寸交给内容自然撑开：窗口高度 = 卡片高度 + 外边距，不再留大片空白
        win.set_resizable(true);
        win.set_size_request(480, 380);
        win.set_position(gtk::WindowPosition::Center);
        win.set_keep_above(true);
        win.style_context().add_class("lp-window");

        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        outer.set_border_width(16);
        outer.style_context().add_class("lp-window");

        let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
        // 作为 center widget 时必须显式居中，否则默认 Fill 会随窗口拉伸把卡片撑满
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        card.style_context().add_class("lp-card");

        let title = gtk::Label::new(Some("数据源设置"));
        title.set_xalign(0.0);
        title.style_context().add_class("lp-title");
        card.add(&title);

        let grid = gtk::Grid::new();
        grid.set_row_spacing(9);
        grid.set_column_spacing(10);
        let mut row = 0i32;
        let mut add_field = |label: &str, value: &str, mask: bool, ph: &str| -> gtk::Entry {
            let l = gtk::Label::new(Some(label));
            l.set_xalign(1.0);
            l.style_context().add_class("lp-label");
            let e = gtk::Entry::new();
            e.set_text(value);
            e.set_visibility(!mask);
            e.set_placeholder_text(Some(ph));
            e.set_hexpand(true);
            e.style_context().add_class("lp-entry");
            grid.attach(&l, 0, row, 1, 1);
            grid.attach(&e, 1, row, 1, 1);
            row += 1;
            e
        };

        let weather = add_field(
            "天气接口地址",
            "",
            false,
            "https://<服务器>/api/<天气接口>?<查询参数>",
        );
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

        let show_pass = gtk::CheckButton::with_label("显示密码");
        show_pass.set_halign(gtk::Align::Start);
        show_pass.connect_toggled({
            let pass = pass.clone();
            move |c| pass.set_visibility(c.is_active())
        });
        card.add(&show_pass);

        let hint = gtk::Label::new(Some(&hint_text()));
        hint.set_xalign(0.0);
        hint.set_line_wrap(true);
        hint.set_max_width_chars(56);
        hint.style_context().add_class("lp-hint");
        card.add(&hint);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btns.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("返回");
        let save = gtk::Button::with_label("保存");
        btns.add(&cancel);
        btns.add(&save);
        card.add(&btns);

        // 用 center widget：窗口被拉高/拉宽时卡片保持居中，不被拉变形
        outer.set_center_widget(Some(&card));
        win.add(&outer);

        // 关闭辅助：隐藏 + 通知调用方（用于恢复全屏）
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
            let w = weather.clone();
            let m = mqtt_url.clone();
            let u = user.clone();
            let p = pass.clone();
            let t = topic.clone();
            let save_cb = Rc::new(on_save);
            let close2 = close.clone();
            let hint = hint.clone();
            save.connect_clicked(move |_| {
                let cfg = NetCfg {
                    weather_url: w.text().to_string(),
                    mqtt_url: m.text().to_string(),
                    mqtt_user: u.text().to_string(),
                    mqtt_pass: p.text().to_string(),
                    mqtt_topic: t.text().to_string(),
                };
                if let Err(e) = cfg.save() {
                    eprintln!("[settings] 保存配置失败: {e}");
                    // 写盘失败就留在窗口里并报错，避免用户以为已经存上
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
        // 只 show 内容、不 show 窗口：否则启动瞬间会把设置窗口闪一下
        outer.show_all();

        SettingsUi {
            win,
            hint,
            weather,
            mqtt_url,
            user,
            pass,
            topic,
        }
    }

    pub fn show(&self, cur: &NetCfg) {
        self.weather.set_text(&cur.weather_url);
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
        self.win.show();
        self.win.deiconify();
        self.win.present();
        if std::env::var_os("LIFE_DEBUG").is_some() {
            let w = self.win.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                let (ww, hh) = w.size();
                eprintln!("[settings] window size {ww}x{hh}");
            });
        }
    }
}
