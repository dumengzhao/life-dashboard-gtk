//! 底部智能家居设备区布局与只读卡片绘制
use gtk::cairo;
use gtk::pango;

use crate::ha::{self, AcMode, Action, Demo, FanSpeed, HumMode};
use crate::render::{
    draw_in_box, draw_rect_glow, palette, round_rect, set, set_rgba, text_size, Geometry, Palette,
    MONO_FONT, UI_FONT,
};
use crate::State;

const WHITE: (f64, f64, f64) = (1.0, 1.0, 1.0);

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    fn center_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn center_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
}

#[derive(Clone, Copy)]
pub struct HaGeom {
    pub strip_y: f64,
    pub cards_x: f64,
    pub cards_y: f64,
    pub cards_w: f64,
    pub cards_h: f64,
    pub page_w: f64,
    pub col_w: f64,
    pub row_h: f64,
    pub gap: f64,
    pub u: f64,
}

/// 4:3 等高于 16:9 的屏幕底部剩余空间；标准 16:9 返回 None（不显示 HA 区）
pub fn geom(_w: i32, h: i32, g: &Geometry) -> Option<HaGeom> {
    let u = g.u;
    let strip_y = g.ry + g.rh;
    let strip_h = h as f64 - strip_y;
    if strip_h < 12.0 * u || u <= 0.0 {
        return None;
    }
    let pad_x = 0.8 * u;
    let content_x = g.rx + pad_x;
    let content_w = g.rw - 2.0 * pad_x;
    let cards_x = content_x;
    let cards_w = content_w;
    // 不设工具条/标题行：上下留白比原来缩小一半，卡片区随之变高
    let margin_y = ((strip_h - 15.9 * u) / 4.0).max(0.3 * u);
    let cards_y = strip_y + margin_y;
    let cards_h = (strip_h - 2.0 * margin_y).max(4.0 * u);
    if cards_h < 4.0 * u {
        return None;
    }
    let gap = 0.5 * u;
    let row_h = (cards_h - (ha::GRID_ROWS - 1) as f64 * gap) / ha::GRID_ROWS as f64;
    let col_w = (content_w - (ha::GRID_COLS - 1) as f64 * gap) / ha::GRID_COLS as f64;
    if col_w <= 0.0 || row_h <= 0.0 {
        return None;
    }
    Some(HaGeom {
        strip_y,
        cards_x,
        cards_y,
        cards_w,
        cards_h,
        page_w: content_w,
        col_w,
        row_h,
        gap,
        u,
    })
}

fn grid_rect(hg: &HaGeom, page_x: f64, col: usize, row: usize, cols: usize, rows: usize) -> Rect {
    Rect {
        x: page_x + col as f64 * (hg.col_w + hg.gap),
        y: hg.cards_y + row as f64 * (hg.row_h + hg.gap),
        w: cols as f64 * hg.col_w + (cols.saturating_sub(1)) as f64 * hg.gap,
        h: rows as f64 * hg.row_h + (rows.saturating_sub(1)) as f64 * hg.gap,
    }
}

fn fit_size(
    cr: &cairo::Context,
    text: &str,
    size: f64,
    max_w: f64,
    weight: pango::Weight,
    family: &str,
) -> f64 {
    let (tw, _) = text_size(cr, text, size, weight, family);
    if tw > max_w && tw > 0.0 {
        size * max_w / tw
    } else {
        size
    }
}

fn accent_color(pal: &Palette, idx: usize) -> (f64, f64, f64) {
    match idx % 3 {
        0 => pal.accent,
        1 => pal.today,
        _ => pal.select,
    }
}

fn draw_card_bg(
    cr: &cairo::Context,
    r: Rect,
    pal: &Palette,
    accent: (f64, f64, f64),
    on: bool,
    u: f64,
) {
    let rad = 0.85 * u;
    if pal.cyber {
        if on {
            draw_rect_glow(
                cr,
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                pal.t.card_glow_primary,
                u * 0.35 * pal.glow_k,
            );
        }
        round_rect(cr, r.x, r.y, r.w, r.h, rad);
        set_rgba(cr, pal.t.card_bg, 1.0);
        cr.fill().ok();
        round_rect(
            cr,
            r.x + 0.05 * u,
            r.y + 0.05 * u,
            r.w - 0.1 * u,
            r.h - 0.1 * u,
            rad,
        );
        if on {
            set_rgba(cr, pal.t.card_border_primary, 1.0);
        } else {
            set_rgba(cr, pal.t.card_border_idle, 1.0);
        }
        cr.set_line_width(0.1 * u);
        cr.stroke().ok();
        if on {
            cr.save().ok();
            round_rect(cr, r.x, r.y, r.w, r.h, rad);
            cr.clip();
            let lg = cairo::LinearGradient::new(r.x, r.y, r.x + r.w, r.y);
            lg.add_color_stop_rgba(0.0, accent.0, accent.1, accent.2, 0.6);
            lg.add_color_stop_rgba(0.55, accent.0, accent.1, accent.2, 0.1);
            lg.add_color_stop_rgba(1.0, accent.0, accent.1, accent.2, 0.0);
            cr.rectangle(r.x, r.y, r.w, 0.16 * u);
            cr.set_source(&lg).ok();
            cr.fill().ok();
            cr.restore().ok();
        }
    } else {
        round_rect(cr, r.x, r.y, r.w, r.h, rad);
        set(cr, WHITE, 0.075);
        cr.fill().ok();
        round_rect(
            cr,
            r.x + 0.05 * u,
            r.y + 0.05 * u,
            r.w - 0.1 * u,
            r.h - 0.1 * u,
            rad,
        );
        if on {
            set(cr, accent, 0.68);
        } else {
            set(cr, WHITE, 0.22);
        }
        cr.set_line_width(0.1 * u);
        cr.stroke().ok();
    }
}

fn draw_power_pill(
    cr: &cairo::Context,
    r: Rect,
    on: bool,
    accent: (f64, f64, f64),
    pal: &Palette,
    u: f64,
) {
    let rad = r.h * 0.5;
    round_rect(cr, r.x, r.y, r.w, r.h, rad);
    if on {
        set(cr, accent, 0.88);
        cr.fill().ok();
    } else {
        set(cr, WHITE, 0.055);
        cr.fill_preserve().ok();
        set(cr, WHITE, 0.22);
        cr.set_line_width(0.09 * u);
        cr.stroke().ok();
    }
    let ink = if on {
        pal.t.btn_ink_primary.rgb()
    } else {
        pal.text
    };
    // 电源图标（圆弧 + 竖线），不使用“开/关”文字
    let s = (r.h * 0.58).min(r.w * 0.55).max(0.5 * u);
    let cx = r.center_x();
    let cy = r.center_y() + s * 0.03;
    let rad = s * 0.36;
    let alpha = if on { 0.95 } else { 0.62 };
    set(cr, ink, alpha);
    cr.set_line_width((s * 0.13).max(1.2));
    cr.set_line_cap(cairo::LineCap::Round);
    let gap = 0.58;
    let start = -std::f64::consts::FRAC_PI_2 + gap;
    let end = -std::f64::consts::FRAC_PI_2 - gap + std::f64::consts::TAU;
    cr.arc(cx, cy + rad * 0.08, rad, start, end);
    cr.stroke().ok();
    cr.move_to(cx, cy - rad * 1.42);
    cr.line_to(cx, cy - rad * 0.02);
    cr.stroke().ok();
}

fn draw_lock_pill(cr: &cairo::Context, r: Rect, accent: (f64, f64, f64), pal: &Palette, u: f64) {
    let rad = r.h * 0.5;
    round_rect(cr, r.x, r.y, r.w, r.h, rad);
    set(cr, accent, 0.12);
    cr.fill_preserve().ok();
    set(cr, accent, 0.55);
    cr.set_line_width(0.09 * u);
    cr.stroke().ok();
    let s = (r.h * 0.62).min(r.w * 0.55).max(0.5 * u);
    let cx = r.center_x();
    let cy = r.center_y();
    let bw = s * 0.64;
    let bh = s * 0.48;
    let body_x = cx - bw / 2.0;
    let body_y = cy - bh * 0.10;
    // 锁梁：上半圆弧
    let shackle_r = s * 0.21;
    cr.arc(
        cx,
        body_y,
        shackle_r,
        std::f64::consts::PI,
        std::f64::consts::TAU,
    );
    set(cr, accent, 0.95);
    cr.set_line_width((s * 0.13).max(1.2));
    cr.set_line_cap(cairo::LineCap::Round);
    cr.stroke().ok();
    // 锁体
    round_rect(cr, body_x, body_y, bw, bh, s * 0.09);
    set(cr, accent, 0.95);
    cr.fill().ok();
    // 锁孔
    cr.arc(cx, body_y + bh * 0.45, s * 0.06, 0.0, std::f64::consts::TAU);
    set(cr, pal.t.btn_ink_secondary.rgb(), 0.95);
    cr.fill().ok();
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    cr: &cairo::Context,
    r: Rect,
    label: &str,
    active: bool,
    accent: (f64, f64, f64),
    pal: &Palette,
    u: f64,
    alpha: f64,
) {
    let rad = (r.h * 0.36).min(0.55 * u);
    round_rect(cr, r.x, r.y, r.w, r.h, rad);
    if active {
        draw_rect_glow(
            cr,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            pal.t.primary_glow,
            u * 0.28 * pal.glow_k * alpha,
        );
        set(cr, accent, 0.2 * alpha);
        cr.fill_preserve().ok();
        set(cr, accent, 0.85 * alpha);
        cr.set_line_width(0.1 * u);
        cr.stroke().ok();
    } else {
        set_rgba(cr, pal.t.ctrl_bg, alpha);
        cr.fill_preserve().ok();
        set_rgba(cr, pal.t.ctrl_border, alpha);
        cr.set_line_width(0.09 * u);
        cr.stroke().ok();
    }
    draw_in_box(
        cr,
        label,
        r.center_x(),
        r.y,
        r.h,
        1.12 * u,
        if active { accent } else { pal.text },
        if active { 1.0 * alpha } else { 0.72 * alpha },
        if active {
            pango::Weight::Semibold
        } else {
            pango::Weight::Normal
        },
        UI_FONT,
        0.5,
    );
}

fn draw_step_btn(
    cr: &cairo::Context,
    r: Rect,
    glyph: &str,
    accent: (f64, f64, f64),
    pal: &Palette,
    u: f64,
    alpha: f64,
) {
    let rad = (r.h * 0.32).min(0.55 * u);
    round_rect(cr, r.x, r.y, r.w, r.h, rad);
    set_rgba(cr, pal.t.ctrl_bg, alpha);
    cr.fill_preserve().ok();
    set_rgba(cr, pal.t.ctrl_border, alpha);
    cr.set_line_width(0.09 * u);
    cr.stroke().ok();
    draw_in_box(
        cr,
        glyph,
        r.center_x(),
        r.y,
        r.h,
        1.7 * u,
        accent,
        0.95 * alpha,
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
}

struct AcCtl {
    power: Rect,
    minus: Rect,
    plus: Rect,
    modes: [Rect; 4],
    fan_minus: Rect,
    fan_bar: Rect,
    fan_plus: Rect,
    fan_auto: Rect,
    label_y: f64,
    fan_label_y: f64,
    value_row: Rect,
    room_y: f64,
    mode_label_x: f64,
}
fn ac_ctl(r: Rect, u: f64) -> AcCtl {
    let pad = 0.8 * u;
    let header_y = r.y + 0.55 * u;
    let header_h = 2.05 * u;
    let power = Rect {
        x: r.x + r.w - pad - 3.45 * u,
        y: header_y + (header_h - 1.55 * u) / 2.0,
        w: 3.45 * u,
        h: 1.55 * u,
    };
    let body = r.y + 4.0 * u;
    let tx = r.x + pad;
    let tw = 11.0 * u;
    let label_y = body + 0.30 * u;
    let row_y = body + 1.80 * u;
    let row_h = 4.35 * u;
    let minus = Rect {
        x: tx,
        y: row_y,
        w: 2.55 * u,
        h: row_h,
    };
    let plus = Rect {
        x: tx + tw - 2.55 * u,
        y: row_y,
        w: 2.55 * u,
        h: row_h,
    };
    let value_row = Rect {
        x: minus.x + minus.w + 0.25 * u,
        y: row_y,
        w: (plus.x - 0.25 * u) - (minus.x + minus.w + 0.25 * u),
        h: row_h,
    };
    let room_y = row_y + row_h + 0.60 * u;
    let mode_x = tx + tw + 0.8 * u;
    let right_w = (r.x + r.w - pad) - mode_x;
    let btn_gap = 0.55 * u;
    let mode_h = 4.0 * u;
    let mode_bw = (right_w - 3.0 * btn_gap) / 4.0;
    let modes = std::array::from_fn(|i| Rect {
        x: mode_x + i as f64 * (mode_bw + btn_gap),
        y: row_y,
        w: mode_bw,
        h: mode_h,
    });
    let fan_label_y = row_y + mode_h + 0.12 * u;
    let fan_row_y = fan_label_y + 0.95 * u;
    let fan_row_h = 4.0 * u;
    // 减号、长条、加号、A 四个控件保持同一高度
    let ctl_h = 2.6 * u;
    let ctl_y = fan_row_y + (fan_row_h - ctl_h) / 2.0;
    let step_w = 2.6 * u;
    let auto_w = 2.6 * u;
    let fan_gap = 0.55 * u;
    let fan_minus = Rect {
        x: mode_x,
        y: ctl_y,
        w: step_w,
        h: ctl_h,
    };
    let fan_auto = Rect {
        x: mode_x + right_w - auto_w,
        y: ctl_y,
        w: auto_w,
        h: ctl_h,
    };
    let fan_plus = Rect {
        x: fan_auto.x - fan_gap - step_w,
        y: ctl_y,
        w: step_w,
        h: ctl_h,
    };
    let fan_bar = Rect {
        x: fan_minus.x + fan_minus.w + fan_gap,
        y: ctl_y,
        w: (fan_plus.x - fan_gap) - (fan_minus.x + fan_minus.w + fan_gap),
        h: ctl_h,
    };
    AcCtl {
        power,
        minus,
        plus,
        modes,
        fan_minus,
        fan_bar,
        fan_plus,
        fan_auto,
        label_y,
        fan_label_y,
        value_row,
        room_y,
        mode_label_x: mode_x,
    }
}

fn fmt_temp(t: f64) -> String {
    if (t.fract()).abs() < 0.05 {
        format!("{:.0}°", t)
    } else {
        format!("{:.1}°", t)
    }
}

fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn draw_ac(cr: &cairo::Context, r: Rect, ac: &ha::Ac, name: &str, pal: &Palette, u: f64) {
    let accent = pal.accent;
    let dim = if ac.on { 1.0 } else { 0.58 };
    draw_card_bg(cr, r, pal, accent, ac.on, u);
    let ctl = ac_ctl(r, u);
    let pad = 0.8 * u;
    draw_in_box(
        cr,
        name,
        r.x + pad,
        r.y + 0.55 * u,
        2.05 * u,
        1.3 * u,
        pal.text,
        0.96,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    draw_power_pill(cr, ctl.power, ac.on, accent, pal, u);
    // 温度区
    draw_in_box(
        cr,
        "设定温度",
        r.x + pad,
        ctl.label_y,
        1.2 * u,
        0.88 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    // 关机或送风模式下该机型不允许设置温度
    let temp_enabled = ac.on && ac.mode != Some(AcMode::Fan);
    let temp_dim = if temp_enabled { 1.0 } else { 0.38 };
    draw_step_btn(cr, ctl.minus, "-", accent, pal, u, temp_dim);
    draw_step_btn(cr, ctl.plus, "+", accent, pal, u, temp_dim);
    let target_text = ac.target.map(fmt_temp).unwrap_or_else(|| "--°".into());
    let target_size = fit_size(
        cr,
        &target_text,
        3.0 * u,
        (ctl.value_row.w - 0.25 * u).max(1.0 * u),
        pango::Weight::Semibold,
        MONO_FONT,
    );
    draw_in_box(
        cr,
        &target_text,
        ctl.value_row.center_x(),
        ctl.value_row.y,
        ctl.value_row.h,
        target_size,
        if temp_enabled { accent } else { pal.text },
        if temp_enabled { 1.0 } else { 0.55 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
    let room_text = match ac.room_c {
        Some(t) => format!("室温 {:.1}°C", t),
        None => "室温 --".into(),
    };
    draw_in_box(
        cr,
        &room_text,
        r.x + pad + 5.5 * u,
        ctl.room_y,
        1.15 * u,
        0.92 * u,
        pal.text,
        0.56,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );
    // 模式
    draw_in_box(
        cr,
        "模式",
        ctl.mode_label_x,
        ctl.label_y,
        1.2 * u,
        0.88 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    for (i, mode) in AcMode::ALL.iter().enumerate() {
        draw_pill_btn(
            cr,
            ctl.modes[i],
            mode.label(),
            ac.mode == Some(*mode),
            accent,
            pal,
            u,
            dim,
        );
    }
    // 第二排：风速调节与等级长条
    draw_in_box(
        cr,
        "风速",
        ctl.mode_label_x,
        ctl.fan_label_y,
        0.95 * u,
        0.78 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_step_btn(cr, ctl.fan_minus, "-", accent, pal, u, dim);
    draw_step_btn(cr, ctl.fan_plus, "+", accent, pal, u, dim);
    let b = ctl.fan_bar;
    let radius = b.h * 0.5;
    round_rect(cr, b.x, b.y, b.w, b.h, radius);
    set(cr, WHITE, 0.055);
    cr.fill_preserve().ok();
    set(cr, WHITE, 0.14);
    cr.set_line_width(0.08 * u);
    cr.stroke().ok();
    // 7 档刻度
    set(cr, WHITE, 0.10);
    cr.set_line_width(0.05 * u);
    for i in 1..7 {
        let x = b.x + b.w * i as f64 / 7.0;
        cr.move_to(x, b.y + 0.35 * u);
        cr.line_to(x, b.y + b.h - 0.35 * u);
    }
    cr.stroke().ok();
    let (frac, fill_alpha) = match ac.fan {
        Some(FanSpeed::Level(n)) => ((n.clamp(1, 7) as f64) / 7.0, 0.85 * dim),
        Some(FanSpeed::Auto) => (1.0, 0.22 * dim),
        None => (0.0, 0.0),
    };
    if frac > 0.0 {
        let fw = (b.w * frac).max(b.h.min(b.w));
        round_rect(cr, b.x, b.y, fw, b.h, radius);
        set(cr, accent, fill_alpha);
        cr.fill().ok();
    }
    draw_pill_btn(
        cr,
        ctl.fan_auto,
        "A",
        ac.fan == Some(FanSpeed::Auto),
        accent,
        pal,
        u,
        dim,
    );
}

struct HumCtl {
    power: Rect,
    minus: Rect,
    plus: Rect,
    modes: [Rect; 4],
    label_y: f64,
    value_row: Rect,
    room_y: f64,
    right_x: f64,
    clean_btn: Rect,
    water_label_y: f64,
    water_bar: Rect,
}
fn hum_ctl(r: Rect, u: f64) -> HumCtl {
    let pad = 0.8 * u;
    let header_y = r.y + 0.55 * u;
    let header_h = 2.05 * u;
    let power = Rect {
        x: r.x + r.w - pad - 3.45 * u,
        y: header_y + (header_h - 1.55 * u) / 2.0,
        w: 3.45 * u,
        h: 1.55 * u,
    };
    let body = r.y + 4.0 * u;
    let tx = r.x + pad;
    let tw = 11.0 * u;
    let label_y = body + 0.30 * u;
    let row_y = body + 1.80 * u;
    let row_h = 4.35 * u;
    let minus = Rect {
        x: tx,
        y: row_y,
        w: 2.55 * u,
        h: row_h,
    };
    let plus = Rect {
        x: tx + tw - 2.55 * u,
        y: row_y,
        w: 2.55 * u,
        h: row_h,
    };
    let value_row = Rect {
        x: minus.x + minus.w + 0.25 * u,
        y: row_y,
        w: (plus.x - 0.25 * u) - (minus.x + minus.w + 0.25 * u),
        h: row_h,
    };
    let room_y = row_y + row_h + 0.60 * u;
    let right_x = tx + tw + 0.8 * u;
    let right_w = (r.x + r.w - pad) - right_x;
    let mb_gap = 0.45 * u;
    let mb_w = (right_w - 3.0 * mb_gap) / 4.0;
    let modes = std::array::from_fn(|i| Rect {
        x: right_x + i as f64 * (mb_w + mb_gap),
        y: row_y,
        w: mb_w,
        h: 4.35 * u,
    });
    let clean_btn = Rect {
        x: right_x,
        y: row_y + 4.80 * u,
        w: right_w,
        h: 1.65 * u,
    };
    let water_label_y = row_y + 4.35 * u + 2.55 * u;
    let water_bar = Rect {
        x: right_x,
        y: water_label_y + 1.45 * u,
        w: right_w,
        h: 0.85 * u,
    };
    HumCtl {
        power,
        minus,
        plus,
        modes,
        label_y,
        value_row,
        room_y,
        right_x,
        clean_btn,
        water_label_y,
        water_bar,
    }
}

fn draw_humidifier(
    cr: &cairo::Context,
    r: Rect,
    hm: &ha::Humidifier,
    name: &str,
    pal: &Palette,
    u: f64,
) {
    let accent = pal.today;
    let dim = if hm.on { 1.0 } else { 0.58 };
    draw_card_bg(cr, r, pal, accent, hm.on, u);
    let ctl = hum_ctl(r, u);
    let pad = 0.8 * u;
    draw_in_box(
        cr,
        name,
        r.x + pad,
        r.y + 0.55 * u,
        2.05 * u,
        1.3 * u,
        pal.text,
        0.96,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    draw_power_pill(cr, ctl.power, hm.on, accent, pal, u);
    draw_in_box(
        cr,
        "目标湿度",
        r.x + pad,
        ctl.label_y,
        1.2 * u,
        0.88 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_step_btn(cr, ctl.minus, "-", accent, pal, u, dim);
    draw_step_btn(cr, ctl.plus, "+", accent, pal, u, dim);
    let target_text = hm
        .target_rh
        .map(|v| format!("{}%", v))
        .unwrap_or_else(|| "--%".into());
    draw_in_box(
        cr,
        &target_text,
        ctl.value_row.center_x(),
        ctl.value_row.y,
        ctl.value_row.h,
        2.85 * u,
        if hm.on { accent } else { pal.text },
        if hm.on { 1.0 } else { 0.55 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
    let current_text = match hm.room_rh {
        Some(v) => format!("当前 {}%", v),
        None => "当前 --%".into(),
    };
    draw_in_box(
        cr,
        &current_text,
        r.x + pad + 5.5 * u,
        ctl.room_y,
        1.15 * u,
        0.92 * u,
        pal.text,
        0.56,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );
    // 缺水/故障提示
    let alarm_text = if hm.water_shortage {
        Some("缺水".to_string())
    } else {
        hm.fault
            .as_deref()
            .filter(|s| !s.is_empty() && *s != "正常")
            .map(String::from)
    };
    if let Some(warn) = alarm_text {
        draw_in_box(
            cr,
            &warn,
            r.x + pad,
            ctl.room_y + 2.75 * u,
            1.15 * u,
            0.95 * u,
            (1.0, 0.35, 0.42),
            0.95,
            pango::Weight::Semibold,
            UI_FONT,
            0.0,
        );
    }
    draw_in_box(
        cr,
        "模式",
        ctl.right_x,
        ctl.label_y,
        1.2 * u,
        0.88 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    for (i, mode) in HumMode::ALL.iter().enumerate() {
        draw_pill_btn(
            cr,
            ctl.modes[i],
            mode.label(),
            hm.mode == Some(*mode),
            accent,
            pal,
            u,
            dim,
        );
    }
    let self_clean_text = match hm.self_clean.as_deref() {
        None => "自清洁 --".to_string(),
        Some(raw) => {
            let lower = raw.to_ascii_lowercase();
            match lower.as_str() {
                "ready" => "自清洁 就绪".into(),
                "in progress" | "in_progress" | "inprogress" => match hm.clean_left_min {
                    Some(m) if m > 0 => format!("自清洁中 · 剩余 {} 分钟", m),
                    Some(_) => "自清洁中".into(),
                    None => "自清洁中 · 剩余 --".into(),
                },
                "finished" => "自清洁 已完成".into(),
                _ => format!("自清洁 {}", raw),
            }
        }
    };
    let cleaning = hm
        .self_clean
        .as_deref()
        .is_some_and(|s| s.to_ascii_lowercase().contains("progress"));
    draw_in_box(
        cr,
        &self_clean_text,
        r.x + pad,
        ctl.room_y + 1.55 * u,
        1.05 * u,
        0.82 * u,
        if cleaning { accent } else { pal.text },
        if cleaning { 0.95 } else { 0.55 },
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    if hm.self_clean_start_entity.is_some() || hm.self_clean_stop_entity.is_some() {
        draw_pill_btn(
            cr,
            ctl.clean_btn,
            if cleaning {
                "停止自清洁"
            } else {
                "开始自清洁"
            },
            cleaning,
            accent,
            pal,
            u,
            dim,
        );
    }
    let filter_label = match hm.filter_life_pct {
        Some(v) => format!("滤芯剩余  {}%", v),
        None => "滤芯剩余  --".to_string(),
    };
    draw_in_box(
        cr,
        &filter_label,
        ctl.right_x,
        ctl.water_label_y,
        1.15 * u,
        0.92 * u,
        pal.text,
        0.58,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let bar = ctl.water_bar;
    round_rect(cr, bar.x, bar.y, bar.w, bar.h, bar.h * 0.5);
    set(cr, WHITE, 0.07);
    cr.fill().ok();
    if let Some(pct) = hm.filter_life_pct {
        let fill_w = bar.w * (pct.clamp(0, 100) as f64 / 100.0);
        if fill_w > 0.1 * u {
            round_rect(cr, bar.x, bar.y, fill_w, bar.h, bar.h * 0.5);
            set(cr, accent, 0.85 * dim);
            cr.fill().ok();
        }
    }
}

fn draw_sensor(cr: &cairo::Context, r: Rect, s: &ha::Sensor, name: &str, pal: &Palette, u: f64) {
    draw_card_bg(cr, r, pal, pal.accent, true, u);
    let pad = 0.7 * u;
    let inner = r.w - 2.0 * pad;
    draw_in_box(
        cr,
        name,
        r.x + pad,
        r.y + 0.5 * u,
        1.1 * u,
        fit_size(cr, name, 0.9 * u, inner, pango::Weight::Normal, UI_FONT),
        pal.text,
        0.6,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let temp_part = match s.temp_c {
        Some(t) => format!("{:.1}°", t),
        None => "--°".to_string(),
    };
    let hum_part = match s.hum {
        Some(h) => format!("{}%", h),
        None => "--%".to_string(),
    };
    let value_text = format!("{temp_part}/{hum_part}");
    draw_in_box(
        cr,
        &value_text,
        r.x + pad,
        r.y + 1.75 * u,
        2.35 * u,
        fit_size(
            cr,
            &value_text,
            2.05 * u,
            inner,
            pango::Weight::Semibold,
            MONO_FONT,
        ),
        pal.accent,
        0.98,
        pango::Weight::Semibold,
        MONO_FONT,
        0.0,
    );
    let battery_text = match s.battery_pct {
        Some(v) => format!("电量 {}%", v),
        None => "电量 --".to_string(),
    };
    draw_in_box(
        cr,
        &battery_text,
        r.x + pad,
        r.y + 4.9 * u,
        1.15 * u,
        0.92 * u,
        pal.today,
        0.88,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    // 底部细进度条表示电池电量
    let bar = Rect {
        x: r.x + pad,
        y: r.y + r.h - 1.25 * u,
        w: inner,
        h: 0.42 * u,
    };
    round_rect(cr, bar.x, bar.y, bar.w, bar.h, bar.h * 0.5);
    set(cr, WHITE, 0.08);
    cr.fill().ok();
    if let Some(b) = s.battery_pct {
        let fw = bar.w * (b.clamp(0, 100) as f64 / 100.0);
        if fw > 0.1 * u {
            round_rect(cr, bar.x, bar.y, fw, bar.h, bar.h * 0.5);
            set(cr, pal.today, 0.8);
            cr.fill().ok();
        }
    }
}

fn sock_power_rect(r: Rect, u: f64) -> Rect {
    let pad = 0.65 * u;
    Rect {
        x: r.x + r.w - pad - 2.35 * u,
        y: r.y + 0.45 * u,
        w: 2.35 * u,
        h: 1.15 * u,
    }
}

fn draw_socket(cr: &cairo::Context, r: Rect, sock: &ha::Socket, pal: &Palette, u: f64) {
    draw_card_bg(cr, r, pal, pal.accent, sock.on, u);
    let pad = 0.65 * u;
    let inner = r.w - 2.0 * pad;
    let power = sock_power_rect(r, u);
    let name_w = (power.x - r.x - pad - 0.25 * u).max(1.0 * u);
    draw_in_box(
        cr,
        &sock.name,
        r.x + pad,
        r.y + 0.38 * u,
        1.12 * u,
        fit_size(
            cr,
            &sock.name,
            0.86 * u,
            name_w,
            pango::Weight::Semibold,
            UI_FONT,
        ),
        pal.text,
        0.86,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    if sock.locked {
        draw_lock_pill(cr, power, pal.accent, pal, u);
    } else {
        draw_power_pill(cr, power, sock.on, pal.accent, pal, u);
    }

    // 模板 D：上方大功率，底部 今日 / 温度 / 近一月 三列等宽
    let temp_text = match sock.temp_c {
        Some(t) => format!("{:.0}°C", t),
        None => "--°C".into(),
    };
    let today = sock
        .today_kwh
        .map(|v| format!("{:.1}", v))
        .unwrap_or_else(|| "--".into());
    let month = sock
        .month_kwh
        .map(|v| format!("{:.1}", v))
        .unwrap_or_else(|| "--".into());
    let power_v = sock
        .power_w
        .map(|v| format!("{:.0}", v))
        .unwrap_or_else(|| "--".into());
    let body_top = r.y + 1.55 * u;
    let body_bottom = r.y + r.h - 0.35 * u;
    let body_h = (body_bottom - body_top).max(2.0 * u);
    let row_h = 1.18 * u;
    let inset = (body_h * 0.09).min(0.65 * u);
    let bottom_y = (body_bottom - row_h - inset).max(body_top + row_h + 0.1 * u);
    let cx = r.center_x();
    let col_gap = 0.15 * u;
    let col_w = (inner - 2.0 * col_gap) / 3.0;
    let col_center = |i: usize| r.x + pad + col_w / 2.0 + i as f64 * (col_w + col_gap);
    // 底部左侧：今日用电
    draw_in_box(
        cr,
        &today,
        col_center(0),
        bottom_y,
        row_h,
        fit_size(
            cr,
            &today,
            1.36 * u,
            col_w,
            pango::Weight::Semibold,
            MONO_FONT,
        ),
        if sock.on { pal.accent } else { pal.text },
        if sock.on { 0.88 } else { 0.55 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
    // 底部中间：设备温度（无圆点）
    draw_in_box(
        cr,
        &temp_text,
        col_center(1),
        bottom_y,
        row_h,
        fit_size(
            cr,
            &temp_text,
            1.28 * u,
            col_w,
            pango::Weight::Normal,
            UI_FONT,
        ),
        pal.text,
        0.62,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );
    // 底部右侧：近一月用电
    draw_in_box(
        cr,
        &month,
        col_center(2),
        bottom_y,
        row_h,
        fit_size(
            cr,
            &month,
            1.36 * u,
            col_w,
            pango::Weight::Semibold,
            MONO_FONT,
        ),
        if sock.on { pal.accent } else { pal.text },
        if sock.on { 0.88 } else { 0.55 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
    // 当前功率：进一步上移，字体再放大
    let center_top = body_top;
    let center_h = (body_h * 0.54).max(2.6 * u);
    let center_font = (center_h * 1.0).min(3.25 * u).max(1.8 * u);
    draw_in_box(
        cr,
        &power_v,
        cx,
        center_top,
        center_h,
        fit_size(
            cr,
            &power_v,
            center_font,
            inner * 0.56,
            pango::Weight::Semibold,
            MONO_FONT,
        ),
        if sock.on { pal.accent } else { pal.text },
        if sock.on { 0.98 } else { 0.55 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneCardState {
    ReadOnly,
    Flash,
    Idle,
}

fn draw_scene(
    cr: &cairo::Context,
    r: Rect,
    scene: &ha::Scene,
    idx: usize,
    state: SceneCardState,
    pal: &Palette,
    u: f64,
) {
    let flash = state == SceneCardState::Flash;
    let accent = accent_color(pal, idx);
    draw_card_bg(cr, r, pal, accent, flash, u);
    let pad = 0.6 * u;
    let inner = r.w - 2.0 * pad;
    draw_in_box(
        cr,
        "场景",
        r.x + pad,
        r.y + 0.45 * u,
        0.95 * u,
        0.74 * u,
        pal.text,
        0.45,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_in_box(
        cr,
        &scene.name,
        r.center_x(),
        r.y + (r.h - 2.2 * u) / 2.0 - 0.25 * u,
        2.2 * u,
        fit_size(
            cr,
            &scene.name,
            1.18 * u,
            inner,
            pango::Weight::Semibold,
            UI_FONT,
        ),
        if flash { accent } else { pal.text },
        if flash { 1.0 } else { 0.94 },
        pango::Weight::Semibold,
        UI_FONT,
        0.5,
    );
    let status = match state {
        SceneCardState::ReadOnly => "只读",
        SceneCardState::Flash => "已执行",
        SceneCardState::Idle => "轻触执行",
    };
    draw_in_box(
        cr,
        status,
        r.center_x(),
        r.y + r.h - 1.6 * u,
        1.05 * u,
        0.74 * u,
        if flash { accent } else { pal.text },
        if flash { 0.92 } else { 0.38 },
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );
}

struct TvCtl {
    power: Rect,
    vol_dec: Rect,
    vol_inc: Rect,
    source: Rect,
    preview: Rect,
    label_y: f64,
    right_x: f64,
    right_w: f64,
}
fn tv_ctl(r: Rect, u: f64) -> TvCtl {
    let pad = 0.8 * u;
    let header_y = r.y + 0.55 * u;
    let header_h = 2.05 * u;
    let power = Rect {
        x: r.x + r.w - pad - 3.45 * u,
        y: header_y + (header_h - 1.55 * u) / 2.0,
        w: 3.45 * u,
        h: 1.55 * u,
    };
    let content_top = r.y + 3.05 * u;
    let content_bottom = r.y + r.h - 0.65 * u;
    let ch = (content_bottom - content_top).max(1.0);
    let pw = 15.0 * u;
    let ph = pw * 9.0 / 16.0;
    let preview = Rect {
        x: r.x + pad,
        y: content_top + ((ch - ph) / 2.0).max(0.0),
        w: pw,
        h: ph,
    };
    let right_x = r.x + pad + pw + 0.9 * u;
    let right_w = (r.x + r.w - pad) - right_x;
    let label_y = content_top + ((ch - 7.7 * u) / 2.0).max(0.0);
    let row_y = label_y + 1.55 * u;
    let row_h = 2.85 * u;
    let bw = 2.4 * u;
    let vol_dec = Rect {
        x: right_x,
        y: row_y,
        w: bw,
        h: row_h,
    };
    let vol_inc = Rect {
        x: right_x + right_w - bw,
        y: row_y,
        w: bw,
        h: row_h,
    };
    let source = Rect {
        x: right_x,
        y: row_y + row_h + 0.7 * u,
        w: right_w,
        h: 2.55 * u,
    };
    TvCtl {
        power,
        vol_dec,
        vol_inc,
        source,
        preview,
        label_y,
        right_x,
        right_w,
    }
}

fn draw_tv(cr: &cairo::Context, r: Rect, tv: &ha::Tv, name: &str, pal: &Palette, u: f64) {
    let accent = pal.select;
    let dim = if tv.on { 1.0 } else { 0.55 };
    draw_card_bg(cr, r, pal, accent, tv.on, u);
    let ctl = tv_ctl(r, u);
    let pad = 0.8 * u;
    draw_in_box(
        cr,
        name,
        r.x + pad,
        r.y + 0.55 * u,
        2.05 * u,
        1.3 * u,
        pal.text,
        0.96,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    draw_power_pill(cr, ctl.power, tv.on, accent, pal, u);
    // 左侧屏幕预览
    let p = ctl.preview;
    round_rect(cr, p.x, p.y, p.w, p.h, 0.55 * u);
    let bg = cairo::LinearGradient::new(p.x, p.y, p.x + p.w, p.y + p.h);
    if tv.on {
        bg.add_color_stop_rgb(0.0, 0.05, 0.07, 0.18);
        bg.add_color_stop_rgb(1.0, 0.03, 0.03, 0.08);
    } else {
        bg.add_color_stop_rgb(0.0, 0.025, 0.025, 0.04);
        bg.add_color_stop_rgb(1.0, 0.015, 0.015, 0.025);
    }
    cr.set_source(&bg).ok();
    cr.fill().ok();
    cr.save().ok();
    round_rect(cr, p.x, p.y, p.w, p.h, 0.55 * u);
    cr.clip();
    if tv.on {
        set(cr, accent, 0.12);
        cr.arc(
            p.x + p.w * 0.82,
            p.y + p.h * 0.25,
            p.w * 0.52,
            0.0,
            std::f64::consts::TAU,
        );
        cr.fill().ok();
        draw_in_box(
            cr,
            tv.source(),
            p.center_x(),
            p.y,
            p.h,
            2.2 * u,
            pal.text,
            0.95,
            pango::Weight::Semibold,
            MONO_FONT,
            0.5,
        );
    } else {
        draw_in_box(
            cr,
            "已关机",
            p.center_x(),
            p.y,
            p.h,
            1.15 * u,
            pal.text,
            0.36,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
    }
    cr.restore().ok();
    round_rect(
        cr,
        p.x + 0.05 * u,
        p.y + 0.05 * u,
        p.w - 0.1 * u,
        p.h - 0.1 * u,
        0.55 * u,
    );
    set(cr, accent, if tv.on { 0.32 } else { 0.14 });
    cr.set_line_width(0.09 * u);
    cr.stroke().ok();
    // 右侧音量/信号源
    draw_in_box(
        cr,
        "音量",
        ctl.right_x,
        ctl.label_y,
        1.15 * u,
        0.9 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_step_btn(cr, ctl.vol_dec, "-", accent, pal, u, dim);
    draw_step_btn(cr, ctl.vol_inc, "+", accent, pal, u, dim);
    let vol_text = tv
        .volume
        .map(|v| v.to_string())
        .unwrap_or_else(|| "--".into());
    draw_in_box(
        cr,
        &vol_text,
        ctl.right_x + ctl.right_w / 2.0,
        ctl.vol_dec.y,
        ctl.vol_dec.h,
        1.9 * u,
        if tv.on { accent } else { pal.text },
        if tv.on { 0.98 } else { 0.5 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
    draw_pill_btn(
        cr,
        ctl.source,
        &format!("信号源  {}", tv.source()),
        false,
        accent,
        pal,
        u,
        dim,
    );
}

struct SpkCtl {
    power: Rect,
    prev: Rect,
    play: Rect,
    next: Rect,
    vol_dec: Rect,
    vol_inc: Rect,
    body: f64,
    vol_label_y: f64,
    left_x: f64,
    left_w: f64,
    right_x: f64,
    right_w: f64,
}
fn spk_ctl(r: Rect, u: f64) -> SpkCtl {
    let pad = 0.8 * u;
    let header_y = r.y + 0.55 * u;
    let header_h = 2.05 * u;
    let power = Rect {
        x: r.x + r.w - pad - 3.45 * u,
        y: header_y + (header_h - 1.55 * u) / 2.0,
        w: 3.45 * u,
        h: 1.55 * u,
    };
    let content_top = r.y + 3.05 * u;
    let content_bottom = r.y + r.h - 0.65 * u;
    let ch = (content_bottom - content_top).max(1.0);
    let body = content_top + ((ch - 8.2 * u) / 2.0).max(0.0);
    let right_w = 11.2 * u;
    let right_x = r.x + r.w - pad - right_w;
    let left_x = r.x + pad;
    let left_w = right_x - 0.9 * u - left_x;
    let vol_label_y = content_top + ((ch - 4.5 * u) / 2.0).max(0.0);
    let row_y = vol_label_y + 1.55 * u;
    let row_h = 2.85 * u;
    let bw = 2.4 * u;
    let vol_dec = Rect {
        x: right_x,
        y: row_y,
        w: bw,
        h: row_h,
    };
    let vol_inc = Rect {
        x: right_x + right_w - bw,
        y: row_y,
        w: bw,
        h: row_h,
    };
    let ctrl_y = body + 5.1 * u;
    let ctrl_h = 3.1 * u;
    let gap = 0.45 * u;
    let play_w = 5.5 * u;
    let side_w = (left_w - play_w - 2.0 * gap) / 2.0;
    let prev = Rect {
        x: left_x,
        y: ctrl_y,
        w: side_w,
        h: ctrl_h,
    };
    let play = Rect {
        x: prev.x + prev.w + gap,
        y: ctrl_y,
        w: play_w,
        h: ctrl_h,
    };
    let next = Rect {
        x: play.x + play.w + gap,
        y: ctrl_y,
        w: side_w,
        h: ctrl_h,
    };
    SpkCtl {
        power,
        prev,
        play,
        next,
        vol_dec,
        vol_inc,
        body,
        vol_label_y,
        left_x,
        left_w,
        right_x,
        right_w,
    }
}

fn draw_speaker(cr: &cairo::Context, r: Rect, sp: &ha::Speaker, name: &str, pal: &Palette, u: f64) {
    let accent = pal.today;
    let dim = if sp.on { 1.0 } else { 0.55 };
    draw_card_bg(cr, r, pal, accent, sp.on, u);
    let ctl = spk_ctl(r, u);
    let pad = 0.8 * u;
    draw_in_box(
        cr,
        name,
        r.x + pad,
        r.y + 0.55 * u,
        2.05 * u,
        1.3 * u,
        pal.text,
        0.96,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    draw_power_pill(cr, ctl.power, sp.on, accent, pal, u);
    // 左：曲目/进度/播放控制
    draw_in_box(
        cr,
        if sp.on && sp.playing {
            "正在播放"
        } else if sp.on {
            "已暂停"
        } else {
            "已关闭"
        },
        ctl.left_x,
        ctl.body,
        1.2 * u,
        0.86 * u,
        if sp.on && sp.playing {
            accent
        } else {
            pal.text
        },
        if sp.on { 0.72 } else { 0.4 },
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_in_box(
        cr,
        sp.track(),
        ctl.left_x,
        ctl.body + 1.3 * u,
        1.7 * u,
        fit_size(
            cr,
            sp.track(),
            1.3 * u,
            ctl.left_w,
            pango::Weight::Semibold,
            UI_FONT,
        ),
        pal.text,
        if sp.on { 0.95 } else { 0.45 },
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    // 进度条
    let bar = Rect {
        x: ctl.left_x,
        y: ctl.body + 3.2 * u,
        w: ctl.left_w,
        h: 0.46 * u,
    };
    round_rect(cr, bar.x, bar.y, bar.w, bar.h, bar.h * 0.5);
    set(cr, WHITE, 0.08);
    cr.fill().ok();
    let frac = match (sp.position, sp.duration) {
        (Some(p), Some(d)) if d > 0.0 => (p / d).clamp(0.0, 1.0),
        _ => 0.0,
    };
    if sp.on && frac > 0.0 {
        round_rect(cr, bar.x, bar.y, bar.w * frac, bar.h, bar.h * 0.5);
        set(cr, accent, 0.85);
        cr.fill().ok();
    }
    let time_text = match (sp.position, sp.duration) {
        (Some(p), Some(d)) => format!("{} / {}", fmt_time(p), fmt_time(d)),
        _ => "--:-- / --:--".into(),
    };
    draw_in_box(
        cr,
        &time_text,
        ctl.left_x,
        ctl.body + 3.8 * u,
        1.05 * u,
        0.78 * u,
        pal.text,
        0.4,
        pango::Weight::Normal,
        MONO_FONT,
        0.0,
    );
    draw_pill_btn(cr, ctl.prev, "上一首", false, accent, pal, u, dim);
    draw_pill_btn(
        cr,
        ctl.play,
        if sp.on && sp.playing {
            "暂停"
        } else {
            "播放"
        },
        sp.on && sp.playing,
        accent,
        pal,
        u,
        dim,
    );
    draw_pill_btn(cr, ctl.next, "下一首", false, accent, pal, u, dim);
    // 右：音量
    draw_in_box(
        cr,
        "音量",
        ctl.right_x,
        ctl.vol_label_y,
        1.15 * u,
        0.9 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_step_btn(cr, ctl.vol_dec, "-", accent, pal, u, dim);
    draw_step_btn(cr, ctl.vol_inc, "+", accent, pal, u, dim);
    let vol_text = sp
        .volume
        .map(|v| v.to_string())
        .unwrap_or_else(|| "--".into());
    draw_in_box(
        cr,
        &vol_text,
        ctl.right_x + ctl.right_w / 2.0,
        ctl.vol_dec.y,
        ctl.vol_dec.h,
        1.9 * u,
        if sp.on { accent } else { pal.text },
        if sp.on { 0.98 } else { 0.5 },
        pango::Weight::Semibold,
        MONO_FONT,
        0.5,
    );
}

fn draw_camera(cr: &cairo::Context, r: Rect, cam: &ha::Camera, st: &State, pal: &Palette, u: f64) {
    let accent = pal.accent;
    draw_card_bg(cr, r, pal, accent, cam.online, u);
    let pad = 0.8 * u;
    let header_y = r.y + 0.55 * u;
    draw_in_box(
        cr,
        &cam.name,
        r.x + pad,
        header_y,
        2.05 * u,
        1.3 * u,
        pal.text,
        0.96,
        pango::Weight::Semibold,
        UI_FONT,
        0.0,
    );
    let dot_x = r.x + r.w - pad - 4.3 * u;
    let dot_r = 0.22 * u;
    cr.arc(
        dot_x,
        header_y + 1.05 * u,
        dot_r,
        0.0,
        std::f64::consts::TAU,
    );
    if cam.online {
        set(cr, accent, 0.95);
    } else {
        set(cr, WHITE, 0.25);
    }
    cr.fill().ok();
    draw_in_box(
        cr,
        if cam.online {
            "在线 · 1080p"
        } else {
            "离线"
        },
        r.x + r.w - pad,
        header_y,
        2.05 * u,
        0.84 * u,
        if cam.online { accent } else { pal.text },
        if cam.online { 0.9 } else { 0.45 },
        pango::Weight::Normal,
        UI_FONT,
        1.0,
    );
    let content_top = r.y + 3.05 * u;
    let content_bottom = r.y + r.h - 0.65 * u;
    let ch = (content_bottom - content_top).max(1.0);
    let pw = 19.2 * u;
    let ph = pw * 9.0 / 16.0;
    let preview = Rect {
        x: r.x + pad,
        y: content_top + ((ch - ph) / 2.0).max(0.0),
        w: pw,
        h: ph,
    };
    // 16:9 预览占位
    round_rect(cr, preview.x, preview.y, preview.w, preview.h, 0.55 * u);
    let bg = cairo::LinearGradient::new(
        preview.x,
        preview.y,
        preview.x + preview.w,
        preview.y + preview.h,
    );
    bg.add_color_stop_rgb(0.0, 0.025, 0.045, 0.10);
    bg.add_color_stop_rgb(0.55, 0.05, 0.03, 0.10);
    bg.add_color_stop_rgb(1.0, 0.015, 0.025, 0.055);
    cr.set_source(&bg).ok();
    cr.fill().ok();
    cr.save().ok();
    round_rect(cr, preview.x, preview.y, preview.w, preview.h, 0.55 * u);
    cr.clip();
    // 透视网格 + 地平线，模拟监控画面
    if pal.cyber {
        set(cr, accent, 0.12);
        cr.set_line_width(0.06 * u);
        let hz = preview.y + preview.h * 0.58;
        cr.move_to(preview.x, hz);
        cr.line_to(preview.x + preview.w, hz);
        cr.stroke().ok();
        for i in 0..5 {
            let t = i as f64 / 4.0;
            let y = hz + (preview.y + preview.h - hz) * t * t;
            cr.move_to(preview.x, y);
            cr.line_to(preview.x + preview.w, y);
            cr.stroke().ok();
        }
        for i in -3..=3 {
            let bottom_x = preview.center_x() + i as f64 * preview.w * 0.18;
            cr.move_to(preview.center_x(), hz);
            cr.line_to(bottom_x, preview.y + preview.h);
            cr.stroke().ok();
        }
        set(cr, pal.today, 0.1);
        cr.arc(
            preview.x + preview.w * 0.82,
            preview.y + preview.h * 0.2,
            preview.w * 0.3,
            0.0,
            std::f64::consts::TAU,
        );
        cr.fill().ok();
    }
    // LIVE 标签
    let live = Rect {
        x: preview.x + 0.7 * u,
        y: preview.y + 0.6 * u,
        w: 3.25 * u,
        h: 1.15 * u,
    };
    round_rect(cr, live.x, live.y, live.w, live.h, live.h * 0.5);
    set(cr, (0.02, 0.02, 0.04), 0.62);
    cr.fill().ok();
    cr.arc(
        live.x + 0.55 * u,
        live.center_y(),
        0.16 * u,
        0.0,
        std::f64::consts::TAU,
    );
    set(
        cr,
        if cam.online { pal.today } else { pal.text },
        if cam.online { 0.95 } else { 0.35 },
    );
    cr.fill().ok();
    draw_in_box(
        cr,
        if cam.online { "LIVE" } else { "OFFLINE" },
        live.x + 0.88 * u,
        live.y,
        live.h,
        0.72 * u,
        pal.text,
        0.92,
        pango::Weight::Semibold,
        MONO_FONT,
        0.0,
    );
    // 中间占位提示
    draw_in_box(
        cr,
        "只读状态 · 未加载预览",
        preview.center_x(),
        preview.y + preview.h * 0.38,
        preview.h * 0.24,
        0.95 * u,
        pal.text,
        0.55,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );
    // 右下时间
    draw_in_box(
        cr,
        &st.clock[..st.clock.len().min(5)],
        preview.x + preview.w - 0.65 * u,
        preview.y + preview.h - 1.65 * u,
        1.05 * u,
        0.78 * u,
        pal.text,
        0.72,
        pango::Weight::Normal,
        MONO_FONT,
        1.0,
    );
    cr.restore().ok();
    round_rect(
        cr,
        preview.x + 0.05 * u,
        preview.y + 0.05 * u,
        preview.w - 0.1 * u,
        preview.h - 0.1 * u,
        0.55 * u,
    );
    set(cr, accent, if cam.online { 0.3 } else { 0.12 });
    cr.set_line_width(0.09 * u);
    cr.stroke().ok();
    // 右侧参数
    let info_x = preview.x + preview.w + 0.9 * u;
    let info_w = (r.x + r.w - pad) - info_x;
    let res_text = match (&cam.resolution, &cam.fps) {
        (Some(r), Some(f)) => format!("{} · {} fps", r, f),
        (Some(r), None) => r.clone(),
        (None, Some(f)) => format!("-- · {} fps", f),
        (None, None) => "--".into(),
    };
    let lines = [
        ("状态", if cam.online { "在线" } else { "离线" }.to_string()),
        ("品牌", cam.brand.clone().unwrap_or_else(|| "--".into())),
        ("型号", cam.model.clone().unwrap_or_else(|| "--".into())),
        ("分辨率", res_text),
    ];
    let row_h = (preview.h - 0.4 * u) / lines.len() as f64;
    for (i, (k, v)) in lines.iter().enumerate() {
        let y = preview.y + 0.2 * u + i as f64 * row_h;
        draw_in_box(
            cr,
            k,
            info_x,
            y,
            row_h * 0.48,
            0.78 * u,
            pal.text,
            0.42,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
        draw_in_box(
            cr,
            v,
            info_x,
            y + row_h * 0.45,
            row_h * 0.55,
            fit_size(cr, v, 1.02 * u, info_w, pango::Weight::Semibold, UI_FONT),
            if i == 0 && cam.online {
                accent
            } else {
                pal.text
            },
            0.9,
            pango::Weight::Semibold,
            UI_FONT,
            0.0,
        );
    }
}

struct DetailCtl {
    panel: Rect,
    back: Rect,
    power: Rect,
    power_label_y: f64,
    power_status_y: f64,
    stats_title_y: f64,
    stat_boxes: [Rect; 4],
    timer_title_y: f64,
    timer_status_y: f64,
    timers: [Rect; 4],
    stats_x: f64,
    timer_x: f64,
}
fn detail_ctl(hg: &HaGeom, u: f64) -> DetailCtl {
    let panel = Rect {
        x: hg.cards_x,
        y: hg.cards_y,
        w: hg.cards_w,
        h: hg.cards_h,
    };
    let pad = 1.2 * u;
    let left_x = panel.x + pad;
    let left_y = panel.y + pad;
    let left_w = 15.0 * u;
    let power = Rect {
        x: left_x + 1.0 * u,
        y: left_y + 5.1 * u,
        w: left_w - 2.0 * u,
        h: 4.3 * u,
    };
    let timer_w = 22.0 * u;
    let timer_x = panel.x + panel.w - pad - timer_w;
    let stats_x = left_x + left_w + 1.0 * u;
    let stats_w = timer_x - 1.0 * u - stats_x;
    let gap = 0.5 * u;
    let box_w = (stats_w - 3.0 * gap) / 4.0;
    let box_y = left_y + 5.1 * u;
    let box_h = 6.1 * u;
    let stat_boxes = [
        Rect {
            x: stats_x,
            y: box_y,
            w: box_w,
            h: box_h,
        },
        Rect {
            x: stats_x + box_w + gap,
            y: box_y,
            w: box_w,
            h: box_h,
        },
        Rect {
            x: stats_x + 2.0 * (box_w + gap),
            y: box_y,
            w: box_w,
            h: box_h,
        },
        Rect {
            x: stats_x + 3.0 * (box_w + gap),
            y: box_y,
            w: box_w,
            h: box_h,
        },
    ];
    let tb_gap = 0.5 * u;
    let tb_w = (timer_w - tb_gap) / 2.0;
    let tb_h = 3.0 * u;
    let tb_y = left_y + 5.6 * u;
    let timers = [
        Rect {
            x: timer_x,
            y: tb_y,
            w: tb_w,
            h: tb_h,
        },
        Rect {
            x: timer_x + tb_w + tb_gap,
            y: tb_y,
            w: tb_w,
            h: tb_h,
        },
        Rect {
            x: timer_x,
            y: tb_y + tb_h + tb_gap,
            w: tb_w,
            h: tb_h,
        },
        Rect {
            x: timer_x + tb_w + tb_gap,
            y: tb_y + tb_h + tb_gap,
            w: tb_w,
            h: tb_h,
        },
    ];
    let back = Rect {
        x: left_x,
        y: left_y + 0.4 * u,
        w: 4.25 * u,
        h: 1.35 * u,
    };
    DetailCtl {
        panel,
        back,
        power,
        power_label_y: left_y + 0.55 * u,
        power_status_y: left_y + 2.4 * u,
        stats_title_y: left_y + 0.55 * u,
        stat_boxes,
        timer_title_y: left_y + 0.55 * u,
        timer_status_y: left_y + 3.0 * u,
        timers,
        stats_x,
        timer_x,
    }
}

fn draw_detail(cr: &cairo::Context, hg: &HaGeom, d: &Demo, idx: usize, pal: &Palette, u: f64) {
    let Some(tile) = d.layout.tiles.get(idx) else {
        return;
    };
    let Some(ha::DeviceState::Socket(sock)) = d.states.get(&tile.id) else {
        return;
    };
    let ctl = detail_ctl(hg, u);
    let accent = pal.accent;
    draw_card_bg(cr, ctl.panel, pal, accent, sock.on, u);
    draw_pill_btn(cr, ctl.back, "< 返回", false, accent, pal, u, 1.0);
    // 左：电源控制
    draw_in_box(
        cr,
        "插座控制",
        ctl.back.x + ctl.back.w + 0.6 * u,
        ctl.power_label_y,
        1.3 * u,
        0.95 * u,
        pal.text,
        0.62,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_in_box(
        cr,
        &format!("当前状态：{}", if sock.on { "开启" } else { "关闭" }),
        ctl.panel.x + 2.2 * u,
        ctl.power_status_y,
        1.4 * u,
        1.0 * u,
        if sock.on { accent } else { pal.text },
        if sock.on { 0.95 } else { 0.55 },
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let pr = ctl.power;
    let rad = 0.7 * u;
    round_rect(cr, pr.x, pr.y, pr.w, pr.h, rad);
    if sock.on {
        set(cr, accent, 0.2);
        cr.fill_preserve().ok();
        set(cr, accent, 0.88);
    } else {
        set(cr, WHITE, 0.045);
        cr.fill_preserve().ok();
        set(cr, WHITE, 0.22);
    }
    cr.set_line_width(0.11 * u);
    cr.stroke().ok();
    draw_in_box(
        cr,
        if sock.on {
            "关闭插座"
        } else {
            "打开插座"
        },
        pr.center_x(),
        pr.y,
        pr.h,
        1.3 * u,
        if sock.on { accent } else { pal.text },
        0.95,
        pango::Weight::Semibold,
        UI_FONT,
        0.5,
    );
    // 左下方设备信息
    draw_in_box(
        cr,
        &sock.name,
        ctl.panel.x + 2.2 * u,
        ctl.power.y + ctl.power.h + 1.0 * u,
        1.2 * u,
        1.0 * u,
        pal.text,
        0.48,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    // 中：实时数据 4 格
    draw_in_box(
        cr,
        "实时数据",
        ctl.stats_x,
        ctl.stats_title_y,
        1.3 * u,
        0.95 * u,
        pal.text,
        0.62,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let vals = [
        (
            "实时功率",
            if sock.on {
                match sock.power_w {
                    Some(p) => format!("{:.1} W", p),
                    None => "-- W".into(),
                }
            } else {
                "0.0 W".into()
            },
        ),
        (
            "用电量",
            match sock.today_kwh {
                Some(v) => format!("{:.2} kWh", v),
                None => "-- kWh".into(),
            },
        ),
        ("通电时长", "--".into()),
        (
            "当前状态",
            if sock.on {
                "开启".into()
            } else {
                "关闭".into()
            },
        ),
    ];
    for (i, (k, v)) in vals.iter().enumerate() {
        let b = ctl.stat_boxes[i];
        round_rect(cr, b.x, b.y, b.w, b.h, 0.65 * u);
        set(cr, WHITE, 0.035);
        cr.fill().ok();
        round_rect(
            cr,
            b.x + 0.04 * u,
            b.y + 0.04 * u,
            b.w - 0.08 * u,
            b.h - 0.08 * u,
            0.65 * u,
        );
        set(cr, WHITE, 0.1);
        cr.set_line_width(0.08 * u);
        cr.stroke().ok();
        draw_in_box(
            cr,
            k,
            b.x + 0.75 * u,
            b.y + 0.55 * u,
            1.0 * u,
            0.78 * u,
            pal.text,
            0.45,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
        draw_in_box(
            cr,
            v,
            b.x + 0.75 * u,
            b.y + 1.75 * u,
            2.2 * u,
            fit_size(
                cr,
                v,
                1.32 * u,
                b.w - 1.5 * u,
                pango::Weight::Semibold,
                UI_FONT,
            ),
            if i == 0 && sock.on { accent } else { pal.text },
            if i == 0 && sock.on { 0.96 } else { 0.9 },
            pango::Weight::Semibold,
            UI_FONT,
            0.0,
        );
    }
    draw_in_box(
        cr,
        "预览占位数据 · 后续接入 Home Assistant 实体",
        ctl.stats_x,
        ctl.stat_boxes[0].y + ctl.stat_boxes[0].h + 0.8 * u,
        1.1 * u,
        0.78 * u,
        pal.text,
        0.34,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    // 右：定时关闭
    draw_in_box(
        cr,
        "定时关闭",
        ctl.timer_x,
        ctl.timer_title_y,
        1.3 * u,
        0.95 * u,
        pal.text,
        0.62,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    draw_in_box(
        cr,
        &match d.detail_timer {
            Some(m) => format!("下次关闭：{} 分钟后", m),
            None => "下次关闭：未设置".into(),
        },
        ctl.timer_x,
        ctl.timer_status_y,
        1.2 * u,
        0.92 * u,
        if d.detail_timer.is_some() {
            pal.today
        } else {
            pal.text
        },
        if d.detail_timer.is_some() { 0.9 } else { 0.46 },
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let labels = ["15 分钟", "30 分钟", "1 小时", "取消定时"];
    let selected = [
        d.detail_timer == Some(15),
        d.detail_timer == Some(30),
        d.detail_timer == Some(60),
        d.detail_timer.is_none(),
    ];
    for i in 0..4 {
        draw_pill_btn(
            cr,
            ctl.timers[i],
            labels[i],
            selected[i],
            accent,
            pal,
            u,
            1.0,
        );
    }
}

/// 绘制底部智能家居区
pub fn draw(cr: &cairo::Context, w: i32, h: i32, g: &Geometry, st: &State) {
    let Some(hg) = geom(w, h, g) else {
        return;
    };
    let pal = palette(st);
    let u = hg.u;
    let d = &st.ha;
    if let Some(idx) = d.detail_socket {
        draw_detail(cr, &hg, d, idx, &pal, u);
        return;
    }
    let offset = if let Some(sl) = d.slide {
        sl.current()
    } else if let Some(p) = d.pointer {
        if p.active {
            p.dx
        } else {
            0.0
        }
    } else {
        0.0
    };
    cr.save().ok();
    cr.rectangle(hg.cards_x, hg.cards_y, hg.cards_w, hg.cards_h);
    cr.clip();
    for p in 0..d.page_count() {
        let page_x = hg.cards_x + (p as f64 - d.page as f64) * hg.page_w + offset;
        if page_x >= hg.cards_x + hg.cards_w || page_x + hg.page_w <= hg.cards_x {
            continue;
        }
        draw_page(cr, &hg, page_x, p, d, &pal, st);
    }
    cr.restore().ok();
}

fn draw_page(
    cr: &cairo::Context,
    hg: &HaGeom,
    page_x: f64,
    page: usize,
    d: &Demo,
    pal: &Palette,
    st: &State,
) {
    let u = hg.u;
    for (idx, tile) in d
        .layout
        .tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.visible && t.page == page)
    {
        let Some(state) = d.states.get(&tile.id) else {
            continue;
        };
        let (cols, rows) = tile.span();
        let r = grid_rect(hg, page_x, tile.col, tile.row, cols, rows);
        match state {
            ha::DeviceState::Ac(ac) => draw_ac(cr, r, ac, &tile.label, pal, u),
            ha::DeviceState::Humidifier(hum) => draw_humidifier(cr, r, hum, &tile.label, pal, u),
            ha::DeviceState::Sensor(sensor) => draw_sensor(cr, r, sensor, &tile.label, pal, u),
            ha::DeviceState::Socket(sock) => draw_socket(cr, r, sock, pal, u),
            ha::DeviceState::Scene(scene) => {
                let flash = d
                    .scene_flash
                    .is_some_and(|(i, t)| i == idx && t.elapsed().as_secs_f64() < 1.2);
                let state = if tile.entity_id.is_some() {
                    SceneCardState::ReadOnly
                } else if flash {
                    SceneCardState::Flash
                } else {
                    SceneCardState::Idle
                };
                draw_scene(cr, r, scene, idx, state, pal, u);
            }
            ha::DeviceState::Tv(tv) => draw_tv(cr, r, tv, &tile.label, pal, u),
            ha::DeviceState::Speaker(sp) => draw_speaker(cr, r, sp, &tile.label, pal, u),
            ha::DeviceState::Camera(cam) => draw_camera(cr, r, cam, st, pal, u),
        }
    }
}

/// 命中测试：返回点击动作（相对当前静止页）
pub fn hit_test(w: i32, h: i32, g: &Geometry, d: &Demo, x: f64, y: f64) -> Option<Action> {
    let hg = geom(w, h, g)?;
    if x < g.rx || x > g.rx + g.rw || y < hg.strip_y || y > h as f64 {
        return None;
    }
    let u = hg.u;
    if d.detail_socket.is_some() {
        let dc = detail_ctl(&hg, u);
        if dc.back.contains(x, y) {
            return Some(Action::DetailBack);
        }
        if dc.power.contains(x, y) {
            return Some(Action::SocketPower);
        }
        for (i, r) in dc.timers.iter().enumerate() {
            if r.contains(x, y) {
                return Some(Action::SocketTimer(i));
            }
        }
        return None;
    }
    let cards = Rect {
        x: hg.cards_x,
        y: hg.cards_y,
        w: hg.cards_w,
        h: hg.cards_h,
    };
    if !cards.contains(x, y) {
        return None;
    }
    let base = hg.cards_x;
    let page = d.page.min(d.page_count() - 1);
    for (idx, tile) in d
        .layout
        .tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.visible && t.page == page)
    {
        let Some(state) = d.states.get(&tile.id) else {
            continue;
        };
        let (cols, rows) = tile.span();
        let r = grid_rect(&hg, base, tile.col, tile.row, cols, rows);
        if !r.contains(x, y) {
            continue;
        }
        // 已绑定 HA 实体的卡片：仅加湿器放行开关/目标湿度/模式/自清洁，其余仍只读
        if tile.entity_id.is_some() {
            if let ha::DeviceState::Socket(sock) = state {
                if !sock.locked && sock_power_rect(r, u).contains(x, y) {
                    return Some(Action::SocketToggle(idx));
                }
            }
            if let ha::DeviceState::Ac(ac) = state {
                let ctl = ac_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::AcPower(idx));
                }
                let temp_enabled = ac.on && ac.mode != Some(ha::AcMode::Fan);
                if temp_enabled && ctl.minus.contains(x, y) {
                    return Some(Action::AcTempDec(idx));
                }
                if temp_enabled && ctl.plus.contains(x, y) {
                    return Some(Action::AcTempInc(idx));
                }
                for (i, b) in ctl.modes.iter().enumerate() {
                    if b.contains(x, y) {
                        return Some(Action::AcMode(idx, i));
                    }
                }
                if ctl.fan_minus.contains(x, y) {
                    return Some(Action::AcFanStep(idx, -1));
                }
                if ctl.fan_plus.contains(x, y) {
                    return Some(Action::AcFanStep(idx, 1));
                }
                if ctl.fan_auto.contains(x, y) {
                    return Some(Action::AcFanAuto(idx));
                }
            }
            if let ha::DeviceState::Humidifier(h) = state {
                let ctl = hum_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::HumPower(idx));
                }
                if ctl.minus.contains(x, y) {
                    return Some(Action::HumTargetDec(idx));
                }
                if ctl.plus.contains(x, y) {
                    return Some(Action::HumTargetInc(idx));
                }
                for (i, b) in ctl.modes.iter().enumerate() {
                    if b.contains(x, y) {
                        return Some(Action::HumMode(idx, i));
                    }
                }
                if ctl.clean_btn.contains(x, y)
                    && (h.self_clean_start_entity.is_some() || h.self_clean_stop_entity.is_some())
                {
                    return Some(Action::HumSelfClean(idx));
                }
            }
            continue;
        }
        match state {
            ha::DeviceState::Ac(_) => {
                let ctl = ac_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::AcPower(idx));
                }
                if ctl.minus.contains(x, y) {
                    return Some(Action::AcTempDec(idx));
                }
                if ctl.plus.contains(x, y) {
                    return Some(Action::AcTempInc(idx));
                }
                for (i, b) in ctl.modes.iter().enumerate() {
                    if b.contains(x, y) {
                        return Some(Action::AcMode(idx, i));
                    }
                }
                if ctl.fan_minus.contains(x, y) {
                    return Some(Action::AcFanStep(idx, -1));
                }
                if ctl.fan_plus.contains(x, y) {
                    return Some(Action::AcFanStep(idx, 1));
                }
                if ctl.fan_auto.contains(x, y) {
                    return Some(Action::AcFanAuto(idx));
                }
            }
            ha::DeviceState::Humidifier(_) => {
                let ctl = hum_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::HumPower(idx));
                }
                if ctl.minus.contains(x, y) {
                    return Some(Action::HumTargetDec(idx));
                }
                if ctl.plus.contains(x, y) {
                    return Some(Action::HumTargetInc(idx));
                }
                for (i, b) in ctl.modes.iter().enumerate() {
                    if b.contains(x, y) {
                        return Some(Action::HumMode(idx, i));
                    }
                }
            }
            ha::DeviceState::Socket(sock) => {
                if sock_power_rect(r, u).contains(x, y) {
                    if !sock.locked {
                        return Some(Action::SocketToggle(idx));
                    }
                    return None;
                }
                return Some(Action::SocketOpen(idx));
            }
            ha::DeviceState::Scene(_) => return Some(Action::Scene(idx)),
            ha::DeviceState::Tv(_) => {
                let ctl = tv_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::TvPower(idx));
                }
                if ctl.vol_dec.contains(x, y) {
                    return Some(Action::TvVolDec(idx));
                }
                if ctl.vol_inc.contains(x, y) {
                    return Some(Action::TvVolInc(idx));
                }
                if ctl.source.contains(x, y) {
                    return Some(Action::TvSource(idx));
                }
            }
            ha::DeviceState::Speaker(_) => {
                let ctl = spk_ctl(r, u);
                if ctl.power.contains(x, y) {
                    return Some(Action::SpeakerPower(idx));
                }
                if ctl.play.contains(x, y) {
                    return Some(Action::SpeakerPlay(idx));
                }
                if ctl.prev.contains(x, y) {
                    return Some(Action::SpeakerPrev(idx));
                }
                if ctl.next.contains(x, y) {
                    return Some(Action::SpeakerNext(idx));
                }
                if ctl.vol_dec.contains(x, y) {
                    return Some(Action::SpeakerVolDec(idx));
                }
                if ctl.vol_inc.contains(x, y) {
                    return Some(Action::SpeakerVolInc(idx));
                }
            }
            ha::DeviceState::Sensor(_) | ha::DeviceState::Camera(_) => {}
        }
    }
    None
}
