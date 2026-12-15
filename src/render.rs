//! Cairo 绘制：按「1% 内容宽 / 1% 内容高」的比例坐标换算
use crate::State;
use gtk::cairo;
use gtk::gdk::prelude::GdkContextExt;
use gtk::pango;
use std::collections::HashMap;

const ACCENT: (f64, f64, f64) = (0.3098, 0.7647, 0.9686); // #4fc3f7
const WHITE: (f64, f64, f64) = (1.0, 1.0, 1.0);
const RED: (f64, f64, f64) = (1.0, 0.0, 0.0);
const AMBER: (f64, f64, f64) = (1.0, 0.702, 0.0); // #ffb300
const MONTH_BG: (f64, f64, f64) = (150.0 / 255.0, 150.0 / 255.0, 150.0 / 255.0);

const UI_FONT: &str = "Noto Sans CJK SC";
const ICON_FONT: &str = "qweather-icons";

fn set(cr: &cairo::Context, c: (f64, f64, f64), a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

fn layout(cr: &cairo::Context, text: &str, size: f64, weight: pango::Weight, family: &str) -> pango::Layout {
    let l = pangocairo::functions::create_layout(cr);
    let mut fd = pango::FontDescription::new();
    fd.set_family(family);
    fd.set_absolute_size(size * f64::from(pango::SCALE));
    fd.set_weight(weight);
    l.set_font_description(Some(&fd));
    l.set_text(text);
    l
}

fn text_size(cr: &cairo::Context, text: &str, size: f64, weight: pango::Weight, family: &str) -> (f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (w, h) = l.pixel_size();
    (w as f64, h as f64)
}

/// 在 (x, y_top) 处绘制，anchor: 0=左, 0.5=中, 1=右
#[allow(clippy::too_many_arguments)]
fn draw_text(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    y_top: f64,
    size: f64,
    c: (f64, f64, f64),
    a: f64,
    weight: pango::Weight,
    family: &str,
    anchor: f64,
) -> (f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (w, h) = l.pixel_size();
    let x0 = x - w as f64 * anchor;
    cr.move_to(x0, y_top);
    set(cr, c, a);
    pangocairo::functions::show_layout(cr, &l);
    (w as f64, h as f64)
}

/// 文字墨迹盒（宽, 高, 墨迹相对 layout 顶部的 y 偏移, layout）
fn ink_run(cr: &cairo::Context, text: &str, size: f64, weight: pango::Weight, family: &str) -> (pango::Layout, f64, f64, f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (_, ink_r) = l.pixel_extents();
    (l, ink_r.width() as f64, ink_r.height() as f64, ink_r.y() as f64, ink_r.x() as f64)
}

/// 在给定盒子里垂直居中绘制（用墨迹盒，避免行高把布局撑出边界）
#[allow(clippy::too_many_arguments)]
fn draw_in_box(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    box_y: f64,
    box_h: f64,
    size: f64,
    c: (f64, f64, f64),
    a: f64,
    weight: pango::Weight,
    family: &str,
    anchor: f64,
) -> f64 {
    let (l, w, h, iy, ix) = ink_run(cr, text, size, weight, family);
    let top = box_y + (box_h - h) / 2.0 - iy;
    cr.move_to(x - w * anchor - ix, top);
    set(cr, c, a);
    pangocairo::functions::show_layout(cr, &l);
    w
}

fn round_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.close_path();
}

/// 全窗口静态场景缓存：背景 + 左右栏所有不随时间变化的内容。
/// 特效/跑马灯动画帧只贴这张图 + 画时钟/滚动文字/粒子，不再重复排版整页文字。
pub struct Backdrop {
    cal: CalCache,
    bg: Option<gtk::gdk_pixbuf::Pixbuf>,
    scene: Option<cairo::ImageSurface>,
    key: Option<u64>,
}

impl Backdrop {
    pub fn new() -> Self {
        Self { cal: CalCache::new(), bg: None, scene: None, key: None }
    }

    pub fn set_source(&mut self, bg: Option<gtk::gdk_pixbuf::Pixbuf>) {
        self.bg = bg;
        self.scene = None;
        self.key = None;
    }
}

pub struct Geometry {
    pub rx: f64,
    pub ry: f64,
    pub rw: f64,
    pub rh: f64,
    pub u: f64,
    pub v: f64,
}

pub fn geometry(w: i32, h: i32) -> Geometry {
    let sw = w as f64;
    let sh = h as f64;
    let mut rw = sw.min(sh * 16.0 / 9.0);
    if rw < 480.0 {
        rw = 480.0_f64.min(sw);
    }
    let rh = rw * 9.0 / 16.0;
    Geometry {
        rx: (sw - rw) / 2.0,
        ry: (sh - rh) / 2.0,
        rw,
        rh,
        u: rw / 100.0,
        v: rh / 100.0,
    }
}

/// 日历区几何（绘制与命中测试共用，避免两处常量漂移）
pub struct CalGeom {
    pub x0: f64,
    pub cal_y: f64,
    pub cal_w: f64,
    pub pad: f64,
    pub wd_col: f64,
    pub wd_gap: f64,
    pub wd_h: f64,
    pub cell_w: f64,
    pub grid_y: f64,
    pub grid_h: f64,
    pub total_h: f64,
    pub month: i32,
}

pub fn cal_geom(g: &Geometry, st: &State) -> CalGeom {
    let u = g.u;
    let v = g.v;
    let cal_y = g.ry + 31.4 * v; // 时钟 23 + 今日信息 8 + 间距 0.4
    let cal_w = 39.9 * u;
    let pad = 0.5 * u;
    let cell_w = (cal_w - 2.0 * pad) / 7.0;
    let wd_gap = 0.5 * u;
    let wd_col = (cal_w - 2.0 * pad - 6.0 * wd_gap) / 7.0;
    let wd_h = 1.4 * u * 1.2 + 0.8 * u;
    let grid_y = cal_y + pad + wd_h;
    let grid_h = cell_w * 6.0;
    CalGeom {
        x0: g.rx,
        cal_y,
        cal_w,
        pad,
        wd_col,
        wd_gap,
        wd_h,
        cell_w,
        grid_y,
        grid_h,
        total_h: pad + wd_h + grid_h + pad,
        month: st.month.month,
    }
}

/// 是否有格子的文字超出格子宽度（决定滚动动画要不要跑）
pub fn needs_anim(g: &Geometry, st: &State) -> bool {
    let cg = cal_geom(g, st);
    let inner = cg.cell_w - 2.0 * 0.3 * g.u;
    let size = 1.5 * g.u * 0.9;
    st.month
        .cells
        .iter()
        .any(|c| c.lunar.chars().count() as f64 * size > inner)
}

pub fn cell_at(g: &Geometry, x: f64, y: f64, st: &State) -> Option<String> {
    let cg = cal_geom(g, st);
    let gx = cg.x0 + cg.pad;
    if x < gx || x > gx + cg.cell_w * 7.0 || y < cg.grid_y || y > cg.grid_y + cg.grid_h {
        return None;
    }
    let c = ((x - gx) / cg.cell_w) as usize;
    let r = ((y - cg.grid_y) / cg.cell_w) as usize;
    st.month.cells.get(r * 7 + c).map(|c| c.key.clone())
}

fn paint_backdrop(
    cr: &cairo::Context,
    w: i32,
    h: i32,
    dark: bool,
    bg: Option<&gtk::gdk_pixbuf::Pixbuf>,
) {
    if dark {
        cr.set_source_rgb(0x12 as f64 / 255.0, 0x12 as f64 / 255.0, 0x12 as f64 / 255.0);
        cr.paint().ok();
    } else {
        if let Some(pb) = bg {
            let (pw, ph) = (pb.width() as f64, pb.height() as f64);
            let s = (w as f64 / pw).max(h as f64 / ph);
            let dw = pw * s;
            let dh = ph * s;
            cr.save().ok();
            cr.translate((w as f64 - dw) / 2.0, (h as f64 - dh) / 2.0);
            cr.scale(dw / pw, dh / ph);
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            cr.paint().ok();
            cr.restore().ok();
        } else {
            cr.set_source_rgb(0.06, 0.07, 0.09);
            cr.paint().ok();
        }
        // 主题底色：rgba(0,0,0,0.5)
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.5);
        cr.paint().ok();
    }
}

fn hash_bytes(k: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *k ^= b as u64;
        *k = k.wrapping_mul(0x100000001b3);
    }
    *k ^= 0xff;
    *k = k.wrapping_mul(0x100000001b3);
}

fn hash_i32(k: &mut u64, v: i32) {
    hash_bytes(k, &v.to_le_bytes());
}

fn hash_str(k: &mut u64, s: &str) {
    hash_bytes(k, s.as_bytes());
}

fn hash_opt_str(k: &mut u64, s: &Option<String>) {
    match s {
        Some(v) => {
            hash_bytes(k, &[1]);
            hash_str(k, v);
        }
        None => hash_bytes(k, &[0]),
    }
}

fn big_temp_cqh() -> f64 {
    static V: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("BIG_TEMP")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(15.0)
    })
}

/// 静态场景指纹：任何会改变面板静态文字/图形的状态变化都会换 key
fn scene_key(w: i32, h: i32, st: &State) -> u64 {
    let mut k = 0xcbf29ce484222325u64;
    hash_i32(&mut k, w);
    hash_i32(&mut k, h);
    hash_bytes(&mut k, &[st.theme_dark as u8]);
    hash_i32(&mut k, st.date.0);
    hash_i32(&mut k, st.date.1);
    hash_i32(&mut k, st.date.2);
    hash_str(&mut k, &st.month.today_info);
    hash_i32(&mut k, st.month.month);
    hash_i32(&mut k, st.month.zodiac_current as i32);
    hash_opt_str(&mut k, &st.selected);
    hash_bytes(&mut k, &[st.weather_err as u8]);
    match &st.weather {
        Some(wx) => {
            hash_bytes(&mut k, &[1]);
            hash_str(&mut k, &wx.city);
            hash_str(&mut k, &wx.update);
            hash_str(&mut k, &wx.temp);
            hash_str(&mut k, &wx.text);
            hash_str(&mut k, &wx.icon);
            hash_str(&mut k, &wx.min);
            hash_str(&mut k, &wx.max);
            hash_i32(&mut k, wx.daily.len() as i32);
            for d in &wx.daily {
                hash_str(&mut k, &d.week);
                hash_str(&mut k, &d.date);
                hash_str(&mut k, &d.icon_day);
                hash_str(&mut k, &d.icon_night);
                hash_str(&mut k, &d.text_day);
                hash_str(&mut k, &d.text_night);
                hash_str(&mut k, &d.tmin);
                hash_str(&mut k, &d.tmax);
            }
            hash_i32(&mut k, wx.hourly.len() as i32);
            for hr in &wx.hourly {
                hash_str(&mut k, &hr.hour);
                hash_str(&mut k, &hr.temp);
                hash_str(&mut k, &hr.icon);
                hash_str(&mut k, &hr.text);
            }
        }
        None => hash_bytes(&mut k, &[0]),
    }
    hash_opt_str(&mut k, &st.indoor_temp);
    hash_opt_str(&mut k, &st.indoor_hum);
    hash_bytes(&mut k, &big_temp_cqh().to_le_bytes());
    k
}

fn draw_scene_content(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    cache: &mut CalCache,
) {
    cr.save().ok();
    round_rect(cr, g.rx, g.ry, g.rw, g.rh, 1.2 * g.u);
    cr.clip();

    // 左右分隔线 0.1u + 0.3u（白 50%）
    set(cr, WHITE, 0.5);
    cr.rectangle(g.rx + 39.9 * g.u, g.ry, 0.4 * g.u, g.rh);
    cr.fill().ok();

    draw_left_static(cr, g, st, cache);
    draw_right_static(cr, g, st);

    cr.restore().ok();
}

fn build_scene(
    w: i32,
    h: i32,
    st: &State,
    cache: &mut CalCache,
    bg: Option<&gtk::gdk_pixbuf::Pixbuf>,
) -> Option<cairo::ImageSurface> {
    let surf = cairo::ImageSurface::create(cairo::Format::Rgb24, w.max(1), h.max(1)).ok()?;
    let cr = cairo::Context::new(&surf).ok()?;
    paint_backdrop(&cr, w, h, st.theme_dark, bg);
    let g = geometry(w, h);
    draw_scene_content(&cr, &g, st, cache);
    Some(surf)
}

pub fn draw(cr: &cairo::Context, w: i32, h: i32, st: &State, bd: &mut Backdrop) {
    let g = geometry(w, h);
    // HiDPI（cairo 带缩放）时不用 1x 场景缓存，保证清晰度
    let scale1 = (cr.matrix().xx() - 1.0).abs() < 0.01;

    if scale1 {
        let key = scene_key(w, h, st);
        if bd.scene.is_none() || bd.key != Some(key) {
            bd.scene = build_scene(w, h, st, &mut bd.cal, bd.bg.as_ref());
            bd.key = if bd.scene.is_some() { Some(key) } else { None };
        }
        if let Some(s) = &bd.scene {
            cr.set_source_surface(s, 0.0, 0.0).ok();
            cr.paint().ok();
        } else {
            paint_backdrop(cr, w, h, st.theme_dark, bd.bg.as_ref());
            draw_scene_content(cr, &g, st, &mut bd.cal);
        }
    } else {
        paint_backdrop(cr, w, h, st.theme_dark, bd.bg.as_ref());
        draw_scene_content(cr, &g, st, &mut bd.cal);
    }

    let clip = cr
        .clip_extents()
        .unwrap_or((0.0, 0.0, w as f64, h as f64));
    let split = g.rx + 40.0 * g.u;
    cr.save().ok();
    round_rect(cr, g.rx, g.ry, g.rw, g.rh, 1.2 * g.u);
    cr.clip();
    if clip.2 > g.rx && clip.0 < split && clip.3 > g.ry && clip.1 < g.ry + g.rh {
        draw_left_dynamic(cr, &g, st, &bd.cal);
    }
    if clip.2 > split && clip.0 < g.rx + g.rw && clip.3 > g.ry && clip.1 < g.ry + g.rh {
        draw_indoor_label(cr, &g, st);
    }
    cr.restore().ok();

    // 天气特效（雨/雪）盖在最上层，但透明度很低，不影响阅读
    st.effect.draw(cr, st.theme_dark);

    // 外边框：任一侧留白 > 20px 时显示
    let has_margin = g.rx > 20.0 || g.ry > 20.0 || (w as f64 - g.rx - g.rw) > 20.0 || (h as f64 - g.ry - g.rh) > 20.0;
    if has_margin {
        cr.save().ok();
        round_rect(cr, g.rx, g.ry, g.rw, g.rh, 1.2 * g.u);
        set(cr, WHITE, 0.5);
        cr.set_line_width(0.1 * g.u);
        cr.stroke().ok();
        cr.restore().ok();
    }
}

/// 左栏静态部分：今日信息 + 月历（滚动中的农历文字留给动画帧）
fn draw_left_static(cr: &cairo::Context, g: &Geometry, st: &State, cache: &mut CalCache) {
    let u = g.u;
    let v = g.v;
    let x0 = g.rx;
    let y0 = g.ry;
    let width = 39.9 * u;

    // ---- 今日信息：高度 8cqh ----
    let time_h = 23.0 * v;
    let info_y = y0 + time_h;
    let info_h = 8.0 * v;
    let info_size = 2.3 * u;
    let (_, ih) = text_size(cr, &st.month.today_info, info_size, pango::Weight::Normal, UI_FONT);
    draw_text(
        cr,
        &st.month.today_info,
        x0 + width / 2.0,
        info_y + (info_h - ih) / 2.0,
        info_size,
        WHITE,
        1.0,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );

    // ---- 日历：静态层缓存 ----
    let cg = cal_geom(g, st);
    let key = CalKey {
        w: g.rw.round() as i32,
        h: g.rh.round() as i32,
        first: st.month.cells.first().map(|c| c.key.clone()).unwrap_or_default(),
        sel: st.selected.clone(),
    };
    // HiDPI（cairo 带缩放）时不缓存，保证清晰度
    let cacheable = (cr.matrix().xx() - 1.0).abs() < 0.01;

    if cacheable && (cache.surf.is_none() || cache.key.as_ref() != Some(&key)) {
        if let Ok(surf) = cairo::ImageSurface::create(
            cairo::Format::ARgb32,
            (cg.cal_w.ceil() as i32).max(1),
            (cg.total_h.ceil() as i32).max(1),
        ) {
            if let Ok(cc) = cairo::Context::new(&surf) {
                cc.translate(-cg.x0, -cg.cal_y);
                draw_calendar(&cc, g, st, &cg);
            }
            cache.surf = Some(surf);
            cache.key = Some(key);
            cache.scroll = calendar_scroll(cr, g, st, &cg);
        }
    }

    if cacheable {
        if let Some(surf) = &cache.surf {
            cr.set_source_surface(surf, cg.x0, cg.cal_y).ok();
            cr.paint().ok();
        }
    } else {
        draw_calendar(cr, g, st, &cg);
    }
}

/// 左栏动态部分：每秒变化的时钟 + 超宽农历跑马灯
fn draw_left_dynamic(cr: &cairo::Context, g: &Geometry, st: &State, cache: &CalCache) {
    let u = g.u;
    let v = g.v;
    let x0 = g.rx;
    let y0 = g.ry;
    let width = 39.9 * u;

    // ---- 时钟：高度 23cqh（每秒变化，实时绘制） ----
    let time_h = 23.0 * v;
    let clock_size = 8.0 * u;
    // 视觉微调：时钟整体上移一点，拉开与「今日信息」的间距；其余元素位置不变
    let clock_lift = 2.44 * v;
    draw_text(
        cr,
        &st.clock,
        x0 + width / 2.0,
        y0 + 0.5 * v + (time_h - 0.5 * v - clock_size * 1.2) / 2.0 - clock_lift,
        clock_size,
        ACCENT,
        1.0,
        pango::Weight::Normal,
        UI_FONT,
        0.5,
    );

    if !cache.scroll.is_empty() {
        let cg = cal_geom(g, st);
        draw_calendar_marquee(cr, g, st, &cg, &cache.scroll);
    }
}

#[derive(PartialEq, Clone)]
pub struct CalKey {
    w: i32,
    h: i32,
    first: String,
    sel: Option<String>,
}

/// 日历静态层缓存（月份/选中状态/尺寸变化时重建）
pub struct CalCache {
    surf: Option<cairo::ImageSurface>,
    key: Option<CalKey>,
    /// 超出格子、需要跑马灯的农历文字 (格子下标, 文字宽度)
    scroll: Vec<(usize, f64)>,
}

impl CalCache {
    pub fn new() -> Self {
        Self { surf: None, key: None, scroll: Vec::new() }
    }
}

/// 找出需要滚动的农历格；只在日历缓存重建时算一次，动画帧不再重排全部格子
fn calendar_scroll(cr: &cairo::Context, g: &Geometry, st: &State, cg: &CalGeom) -> Vec<(usize, f64)> {
    let inner_w = cg.cell_w - 2.0 * 0.3 * g.u;
    let lunar_size = 1.5 * g.u * 0.9;
    let mut out = Vec::new();
    for (idx, cell) in st.month.cells.iter().enumerate() {
        let (tw, _) = text_size(cr, &cell.lunar, lunar_size, pango::Weight::Normal, UI_FONT);
        if tw > inner_w {
            out.push((idx, tw));
        }
    }
    out
}

/// 月历静态内容：月份大数字、表头、日期/选中/今日框、不滚动的农历
fn draw_calendar(cr: &cairo::Context, g: &Geometry, st: &State, cg: &CalGeom) {
    let u = g.u;
    let x0 = cg.x0;
    let pad = cg.pad;
    let cell_w = cg.cell_w;
    let grid_y = cg.grid_y;

    // 月份大数字：最先绘制，位于最底层
        let bg_text = cg.month.to_string();
        let bg_size = 30.0 * u;
        let (_, bgh) = text_size(cr, &bg_text, bg_size, pango::Weight::Bold, UI_FONT);
        draw_text(
            cr,
            &bg_text,
            x0 + cg.cal_w / 2.0,
            cg.cal_y + (cg.total_h - bgh) / 2.0,
            bg_size,
            MONTH_BG,
            0.5,
            pango::Weight::Bold,
            UI_FONT,
            0.5,
        );

        // 星期表头（周一开始）
        let wd_size = 1.4 * u;
        for (i, name) in crate::calendar::weekday_cn().iter().enumerate() {
            let cx = x0 + pad + i as f64 * (cg.wd_col + cg.wd_gap) + cg.wd_col / 2.0;
            draw_text(
                cr,
                name,
                cx,
                cg.cal_y + pad + 0.4 * u + (cg.wd_h - 0.8 * u - wd_size * 1.2) / 2.0,
                wd_size,
                WHITE,
                1.0,
                pango::Weight::Normal,
                UI_FONT,
                0.5,
            );
        }

    let clip = cr.clip_extents().unwrap_or((0.0, 0.0, 9999.0, 9999.0));
    for (idx, cell) in st.month.cells.iter().enumerate() {
        let r = idx / 7;
        let c = idx % 7;
        let cx = x0 + pad + c as f64 * cell_w;
        let cy = grid_y + r as f64 * cell_w;
        if cy + cell_w < clip.1 || cy > clip.3 || cx + cell_w < clip.0 || cx > clip.2 {
            continue;
        }

        let selected = st.selected.as_deref() == Some(cell.key.as_str());
        let border = 0.3 * u;
        let inner_w = cell_w - 2.0 * border;
        let inner_h = cell_w - 2.0 * border;
        let day_size = 2.2 * u;
        let lunar_size = 1.5 * u * 0.9;
        let (color, alpha) = if cell.is_today {
            (RED, 1.0)
        } else if cell.accent {
            (ACCENT, 1.0)
        } else {
            (WHITE, 1.0)
        };
        let l_top = cy + border + inner_h * 0.5 + (inner_h * 0.5 - lunar_size * 1.2) / 2.0;
        let (tw, _) = text_size(cr, &cell.lunar, lunar_size, pango::Weight::Normal, UI_FONT);
        let scrolling = tw > inner_w;

        // 选中底色
        if selected {
            round_rect(cr, cx, cy, cell_w, cell_w, 0.8 * u);
            set(cr, AMBER, 0.12);
            cr.fill().ok();
        }
        // 今日/选中的边框
        if selected || cell.is_today {
            round_rect(cr, cx + border / 2.0, cy + border / 2.0, cell_w - border, cell_w - border, 0.8 * u);
            if cell.is_today {
                set(cr, RED, 1.0);
            } else {
                set(cr, AMBER, 1.0);
            }
            cr.set_line_width(border);
            cr.stroke().ok();
        }

        // 公历日
        let day_top = cy + border + (inner_h * 0.5 - day_size * 1.2) / 2.0;
        draw_text(
            cr,
            &cell.day.to_string(),
            cx + cell_w / 2.0,
            day_top,
            day_size,
            color,
            alpha,
            pango::Weight::Semibold,
            UI_FONT,
            0.5,
        );

        // 不滚动的农历文字（滚动的那部分交给动画帧）
        if !scrolling {
            cr.save().ok();
            cr.rectangle(cx + border, cy + border + inner_h * 0.5, inner_w, inner_h * 0.5);
            cr.clip();
            draw_text(
                cr,
                &cell.lunar,
                cx + cell_w / 2.0,
                l_top,
                lunar_size,
                color,
                alpha,
                pango::Weight::Normal,
                UI_FONT,
                0.5,
            );
            cr.restore().ok();
        }
    }
}

/// 动画帧：只画缓存里记录的、超出格子需要滚动的农历文字
fn draw_calendar_marquee(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    cg: &CalGeom,
    scroll: &[(usize, f64)],
) {
    let u = g.u;
    let border = 0.3 * u;
    let lunar_size = 1.5 * u * 0.9;
    let clip = cr.clip_extents().unwrap_or((0.0, 0.0, 9999.0, 9999.0));
    for &(idx, tw) in scroll {
        let cell = match st.month.cells.get(idx) {
            Some(c) => c,
            None => continue,
        };
        let r = idx / 7;
        let c = idx % 7;
        let cx = cg.x0 + cg.pad + c as f64 * cg.cell_w;
        let cy = cg.grid_y + r as f64 * cg.cell_w;
        if cy + cg.cell_w < clip.1 || cy > clip.3 || cx + cg.cell_w < clip.0 || cx > clip.2 {
            continue;
        }
        let inner_w = cg.cell_w - 2.0 * border;
        let inner_h = cg.cell_w - 2.0 * border;
        let (color, alpha) = if cell.is_today {
            (RED, 1.0)
        } else if cell.accent {
            (ACCENT, 1.0)
        } else {
            (WHITE, 1.0)
        };
        let l_top = cy + border + inner_h * 0.5 + (inner_h * 0.5 - lunar_size * 1.2) / 2.0;
        cr.save().ok();
        cr.rectangle(cx + border, cy + border + inner_h * 0.5, inner_w, inner_h * 0.5);
        cr.clip();
        let period = tw + lunar_size * 1.6;
        let off = (st.anim * 18.0) % period;
        let mut x = cx + border + inner_w / 2.0 - tw / 2.0 - off;
        while x > cx + border - tw {
            x -= period;
        }
        while x < cx + border + inner_w {
            draw_text(cr, &cell.lunar, x, l_top, lunar_size, color, alpha, pango::Weight::Normal, UI_FONT, 0.0);
            x += period;
        }
        cr.restore().ok();
    }
}


fn icon_char(map: &HashMap<String, u32>, code: &str) -> Option<char> {
    map.get(code).and_then(|c| char::from_u32(*c))
}

/// 右上环境温湿度块下面的小标签（室内数据到达后显示实时时钟，属于动态层）
fn draw_indoor_label(cr: &cairo::Context, g: &Geometry, st: &State) {
    let u = g.u;
    let v = g.v;
    let x0 = g.rx + 40.3 * u;
    let width = 100.0 * u - 40.3 * u;
    let card_h = 20.0 * v;
    let t_h = 6.0 * v;
    let h_h = 6.0 * v;
    let tsp_h = 2.4 * v;
    let tsp_m = 0.8 * v;
    let block = t_h + h_h + tsp_h;
    let gap = ((card_h - block - tsp_m) / 4.0).max(0.0);
    let rx = x0 + width - 1.6 * u;
    let y3 = gap + t_h + gap + h_h + gap + tsp_m;
    let label = if st.indoor_seen {
        if st.mqtt_down {
            format!("{} (断开)", st.clock)
        } else {
            st.clock.clone()
        }
    } else {
        "环境温湿度".to_string()
    };
    draw_in_box(
        cr,
        &label,
        rx,
        g.ry + y3,
        tsp_h,
        2.4 * v,
        WHITE,
        1.0,
        pango::Weight::Normal,
        UI_FONT,
        1.0,
    );
}

fn draw_right_static(cr: &cairo::Context, g: &Geometry, st: &State) {
    let u = g.u;
    let v = g.v;
    let x0 = g.rx + 40.3 * u;
    let y0 = g.ry;
    let width = 100.0 * u - 40.3 * u;

    // ---- 天气卡片 20cqh ----
    let card_h = 20.0 * v;
    let empty_wx = crate::weather::Weather::default();
    let w = st.weather.as_ref().unwrap_or(&empty_wx);

    // 左上：城市 + 更新时间
    let city_size = 4.0 * v;
    let up_size = 3.2 * v;
    let bx = x0 + 0.8 * u;
    let by = y0 + 1.2 * v;
    let (city_w, city_h) = text_size(cr, &w.city, city_size, pango::Weight::Normal, UI_FONT);
    let (_, up_h) = text_size(cr, "更新于00:00", up_size, pango::Weight::Normal, UI_FONT);
    draw_text(cr, &w.city, bx, by, city_size, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.0);
    let mut up_text = if w.update.is_empty() { String::new() } else { format!("更新于{}", w.update) };
    if st.weather_err {
        // 刷新失败时保留旧数据，但让用户知道这不是最新值
        up_text = if up_text.is_empty() {
            "刷新失败".to_string()
        } else {
            format!("{}（失败）", up_text)
        };
    }
    if !up_text.is_empty() {
        draw_text(
            cr,
            &up_text,
            bx + city_w + 1.1 * u,
            by + city_h - up_h,
            up_size,
            WHITE,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
    }

    // 右上：环境温湿度（三等分均布）
    let t_h = 6.0 * v;
    let h_h = 6.0 * v;
    let tsp_h = 2.4 * v;
    let tsp_m = 0.8 * v;
    let block = t_h + h_h + tsp_h;
    let gap = ((card_h - block - tsp_m) / 4.0).max(0.0);
    let rx = x0 + width - 1.6 * u;
    let y1 = gap;
    let y2 = y1 + t_h + gap;
    let it = st.indoor_temp.clone().unwrap_or_else(|| "--°".into());
    draw_in_box(cr, &it, rx, y0 + y1, t_h, 6.0 * v, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 1.0);
    let ih = st.indoor_hum.clone().unwrap_or_else(|| "--%".into());
    draw_in_box(cr, &ih, rx, y0 + y2, h_h, 6.0 * v, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 1.0);

    // 底部：实时温度（line-height 1 盒子贴底）
    let big_cqh: f64 = big_temp_cqh();
    let big_box_h = big_cqh * v;
    let big_text = if w.temp.is_empty() { "--°".to_string() } else { format!("{}°", w.temp) };
    let big_w = draw_in_box(cr, &big_text, x0 + 0.4 * u, y0 + card_h - big_box_h, big_box_h, big_cqh * v, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.0);

    // 描述 / 图标 / 最值
    let desc_size = 5.0 * v;
    let icon_size = 4.0 * v;
    let mm_size = 4.0 * v;
    let mm_box_h = 4.0 * v;
    let row_h = 5.0 * v;
    // 「阴 ☁」这一行与下方「最低/最高」之间的间距（只加大描述行的下边距）
    let inner_gap = 2.1 * v;
    // 天气信息组（描述/图标 + 最值）：在城市行下沿与卡片底边之间垂直居中，上下留白相等
    let block_h = row_h + inner_gap + mm_box_h;
    let area_top = 6.2 * v;
    let row_top = area_top + ((card_h - area_top - block_h) / 2.0).max(0.0);
    let mm_top = row_top + row_h + inner_gap;
    let now_x = x0 + 0.4 * u + big_w + 1.6 * u;
    let desc_w = draw_in_box(cr, &w.text, now_x, y0 + row_top, row_h, desc_size, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.0);
    if let Some(ch) = icon_char(&st.icons, &w.icon) {
        draw_in_box(
            cr,
            &ch.to_string(),
            now_x + desc_w + 0.8 * u,
            y0 + row_top,
            row_h,
            icon_size,
            WHITE,
            1.0,
            pango::Weight::Normal,
            ICON_FONT,
            0.0,
        );
    }
    let mm = if w.min.is_empty() {
        String::new()
    } else {
        format!("最低{}°  最高{}°", w.min, w.max)
    };
    draw_in_box(cr, &mm, now_x, y0 + mm_top, mm_box_h, mm_size, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.0);

    // ---- 7 日预报 ----
    let day7_y = y0 + card_h;
    let day7_h = 18.0 * u;
    set(cr, WHITE, 0.5);
    cr.rectangle(x0, day7_y, width, 0.1 * u);
    cr.fill().ok();
    cr.rectangle(x0, day7_y + day7_h - 0.1 * u, width, 0.1 * u);
    cr.fill().ok();

    let pad_x = 0.5 * u;
    let pad_y = 0.7 * u;
    let gap = 0.2 * u;
    let item_w = (width - 2.0 * pad_x - 6.0 * gap) / 7.0;
    let item_h = day7_h - 2.0 * pad_y;
    for (i, d) in w.daily.iter().enumerate().take(7) {
        let ix = x0 + pad_x + i as f64 * (item_w + gap);
        let iy = day7_y + pad_y;
        round_rect(cr, ix, iy, item_w, item_h, 1.5 * u);
        set(cr, WHITE, 0.3);
        cr.set_line_width(0.2 * u);
        cr.stroke().ok();

        let ib = 0.2 * u;
        let iw = item_w - 2.0 * ib;
        let ih = item_h - 2.0 * ib;
        let week_size = 1.6 * u;
        let icon2 = 2.2 * u;
        let text_size2 = 1.5 * u;
        let temp_size2 = 1.6 * u;
        let (_, wh) = text_size(cr, "周日", week_size, pango::Weight::Normal, UI_FONT);
        let (_, dh) = text_size(cr, "00-00", week_size, pango::Weight::Normal, UI_FONT);
        let (_, ihh) = text_size(cr, "x", icon2, pango::Weight::Normal, ICON_FONT);
        let (_, th) = text_size(cr, "雷阵雨", text_size2, pango::Weight::Normal, UI_FONT);
        let (_, mh) = text_size(cr, "-00° - -00°", temp_size2, pango::Weight::Normal, UI_FONT);
        let content = wh + dh + ihh + th + mh;
        let space = ((ih - content) / 6.0).max(0.0);
        let cx = ix + item_w / 2.0;
        // 卡片内容裁剪到边框内
        cr.save().ok();
        cr.rectangle(ix + ib, iy + ib, iw, ih);
        cr.clip();
        let mut yy = iy + ib + space;
        draw_text(cr, &d.week, cx, yy, week_size, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.5);
        yy += wh + space;
        draw_text(cr, &d.date, cx, yy, week_size, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.5);
        yy += dh + space;
        // 图标（白天/夜间可能两个）
        let icons: Vec<char> = d.icon().split_whitespace().filter_map(|c| icon_char(&st.icons, c)).collect();
        let icon_str: String = icons
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        if !icon_str.is_empty() {
            draw_text(cr, &icon_str, cx, yy, icon2, WHITE, 1.0, pango::Weight::Normal, ICON_FONT, 0.5);
        }
        yy += ihh + space;
        draw_text(cr, &d.text(), cx, yy, text_size2, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.5);
        yy += th + space;
        draw_text(
            cr,
            &format!("{}° - {}°", d.tmin, d.tmax),
            cx,
            yy,
            temp_size2,
            WHITE,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
        cr.restore().ok();
    }

    // ---- 生肖（底部） ----
    let z_pad_top = 1.0 * u;
    let z_pad_x = 0.5 * u;
    let z_gap = 0.6 * u;
    let z_border = 0.15 * u;
    let z_font = 2.0 * u;
    let z_item_h = z_font * 1.2 + 2.0 * 0.5 * u + 2.0 * z_border;
    let zodiac_h = 2.0 * z_pad_top + 2.0 * z_item_h + z_gap;
    let zo_y = y0 + g.rh - zodiac_h;
    let z_w = width - 2.0 * z_pad_x;
    let z_col = (z_w - 5.0 * z_gap) / 6.0;
    let names = crate::calendar::ZODIAC;
    for (i, zodiac) in names.iter().enumerate() {
        let r = i / 6;
        let c = i % 6;
        let ix = x0 + z_pad_x + c as f64 * (z_col + z_gap);
        let iy = zo_y + z_pad_top + r as f64 * (z_item_h + z_gap);
        round_rect(cr, ix, iy, z_col, z_item_h, 0.6 * u);
        set(cr, WHITE, 0.25);
        cr.set_line_width(z_border);
        cr.stroke().ok();
        let on = i == st.month.zodiac_current;
        let color = if on { ACCENT } else { WHITE };
        let (_, nh) = text_size(cr, zodiac, z_font, pango::Weight::Semibold, UI_FONT);
        draw_text(
            cr,
            zodiac,
            ix + z_col / 2.0,
            iy + (z_item_h - nh) / 2.0,
            z_font,
            color,
            1.0,
            pango::Weight::Semibold,
            UI_FONT,
            0.5,
        );
    }

    // ---- 12 小时走势 ----
    let h24_top = day7_y + day7_h;
    let h24_bottom = zo_y;
    let h24_h = (h24_bottom - h24_top).max(0.0);
    if !w.hourly.is_empty() {
        let n = w.hourly.len();
        let col_w = 4.8 * u;
        let total_w = col_w * n as f64;
        let vb_w = 576.0;
        let k = 6.0;
        let top_pad = 30.0;
        let bottom_pad = 10.0;

        let mut vals: Vec<f64> = w.hourly.iter().map(|h| h.temp.parse::<f64>().unwrap_or(0.0)).collect();
        if vals.is_empty() {
            vals.push(0.0);
        }
        let dmax = vals.iter().cloned().fold(f64::MIN, f64::max);
        let dmin = vals.iter().cloned().fold(f64::MAX, f64::min);
        let vb_h = (dmax - dmin) * k + top_pad + bottom_pad;
        let chart_h = vb_h / vb_w * total_w;
        let item_h24 = 1.7 * u * 1.2 * 2.0 + 2.2 * u + 2.0 * 0.2 * u;
        let block_h = chart_h + 0.4 * u + item_h24;
        let start_y = h24_top + ((h24_h - block_h) / 2.0).max(0.0);
        let start_x = x0 + (width - total_w) / 2.0;
        let scale = total_w / vb_w;

        // 折线
        cr.save().ok();
        cr.translate(start_x, start_y);
        cr.scale(scale, scale);
        cr.set_line_width(2.0);
        set(cr, WHITE, 1.0);
        let col = vb_w / n as f64;
        let mut pts = Vec::new();
        for (j, h) in w.hourly.iter().enumerate() {
            let t = h.temp.parse::<f64>().unwrap_or(dmin);
            let cx = j as f64 * col + col / 2.0;
            let cy = vb_h - ((t - dmin) * k + bottom_pad);
            pts.push((cx, cy));
        }
        if pts.len() > 1 {
            cr.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..] {
                cr.line_to(p.0, p.1);
            }
            cr.stroke().ok();
        }
        for (j, p) in pts.iter().enumerate() {
            cr.arc(p.0, p.1, 5.0, 0.0, std::f64::consts::TAU);
            cr.fill().ok();
            let t = w.hourly.get(j).map(|h| h.temp.clone()).unwrap_or_default();
            let l = layout(cr, &format!("{}°", t), 20.0, pango::Weight::Normal, UI_FONT);
            let (lw, lh) = l.pixel_size();
            cr.move_to(p.0 - lw as f64 / 2.0, p.1 - 12.0 - lh as f64);
            pangocairo::functions::show_layout(cr, &l);
        }
        cr.restore().ok();

        // 每小时项
        let row_y = start_y + chart_h + 0.4 * u;
        for (j, h) in w.hourly.iter().enumerate() {
            let cx = start_x + j as f64 * col_w + col_w / 2.0;
            // 每小时列各自裁剪
            cr.save().ok();
            cr.rectangle(start_x + j as f64 * col_w, row_y, col_w, item_h24);
            cr.clip();
            let (_, th1) = text_size(cr, "00H", 1.7 * u, pango::Weight::Normal, UI_FONT);
            let (_, ih2) = text_size(cr, "x", 2.2 * u, pango::Weight::Normal, ICON_FONT);
            let mut yy = row_y;
            draw_text(cr, &h.hour, cx, yy, 1.7 * u, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.5);
            yy += th1;
            if let Some(ch) = icon_char(&st.icons, &h.icon) {
                draw_text(cr, &ch.to_string(), cx, yy + 0.2 * u, 2.2 * u, WHITE, 1.0, pango::Weight::Normal, ICON_FONT, 0.5);
            }
            yy += ih2 + 0.4 * u;
            draw_text(cr, &h.text, cx, yy, 1.7 * u, WHITE, 1.0, pango::Weight::Normal, UI_FONT, 0.5);
            cr.restore().ok();
        }
    }
}
