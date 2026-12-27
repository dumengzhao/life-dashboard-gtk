//! Cairo 绘制：按「1% 内容宽 / 1% 内容高」的比例坐标换算
use crate::calendar;
use crate::theme::{self, Rgba};
use crate::State;
use gtk::cairo;
use gtk::pango;
use std::collections::HashMap;

const WHITE: (f64, f64, f64) = (1.0, 1.0, 1.0);

pub(crate) const UI_FONT: &str = "Noto Sans CJK SC";
/// 7 日天气卡片区高度（1% 内容宽为单位）；其余竖向空间留给小时折线与生肖
const DAY7_H_U: f64 = 23.0;
const WAVE_LINE_W_U: f64 = 0.28;
/// 三条折线（小时 / 7 日最高 / 7 日最低）的霓虹流动速度：
/// 每单位 anim 固定推进的屏幕距离（u），不随折线宽度变化
pub(crate) const MONO_FONT: &str = "Noto Sans Mono CJK SC";
const ICON_FONT: &str = "qweather-icons";

// 赛博朋克调色板

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    /// 兼容旧绘制分支的语义色（均取自当前主题 token）
    pub(crate) accent: (f64, f64, f64),
    pub(crate) text: (f64, f64, f64),
    pub(crate) today: (f64, f64, f64),
    pub(crate) select: (f64, f64, f64),
    pub(crate) cyber: bool,
    pub(crate) glow_k: f64,
    pub(crate) t: &'static theme::ThemeTokens,
}

pub(crate) fn palette(st: &State) -> Palette {
    let t = st.theme.tokens();
    Palette {
        accent: t.secondary.rgb(),
        text: t.text_primary.rgb(),
        today: t.primary.rgb(),
        select: t.primary.rgb(),
        cyber: true,
        glow_k: st.glow.px() / 7.0,
        t,
    }
}

pub(crate) fn set(cr: &cairo::Context, c: (f64, f64, f64), a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

pub(crate) fn set_rgba(cr: &cairo::Context, c: Rgba, scale: f64) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a * scale);
}

/// 发光强度对应的半径缩放（标准炫酷=1.0，护眼微光≈0.29，高能赛博=2.0）
pub(crate) fn glow_k(st: &State) -> f64 {
    st.glow.px() / 7.0
}

/// 对 ARgb32（小端预乘 BGRA）做 3 次可分离前缀和盒式模糊，近似高斯柔光
fn blur_argb_premul(surf: &mut cairo::ImageSurface, radius: usize) {
    if radius == 0 {
        return;
    }
    let (w, h, stride) = (
        surf.width() as usize,
        surf.height() as usize,
        surf.stride() as usize,
    );
    let Ok(data) = surf.data() else {
        return;
    };
    let mut src = data.to_vec();
    drop(data);
    let mut tmp = vec![0u8; src.len()];

    for _ in 0..3 {
        // 横向：src -> tmp（每行前缀和，区间外不留残值）
        let mut prefix = Vec::with_capacity(w + 1);
        for y in 0..h {
            let row = y * stride;
            prefix.clear();
            prefix.push([0u32; 4]);
            let mut acc = [0u32; 4];
            for x in 0..w {
                for c in 0..4 {
                    acc[c] += src[row + x * 4 + c] as u32;
                }
                prefix.push(acc);
            }
            for x in 0..w {
                let l = x.saturating_sub(radius);
                let r_end = (x + radius + 1).min(w);
                let cnt = (r_end - l) as u32;
                for c in 0..4 {
                    tmp[row + x * 4 + c] = ((prefix[r_end][c] - prefix[l][c]) / cnt) as u8;
                }
            }
        }
        // 纵向：tmp -> src（按列前缀和，不改动源数据）
        let mut prefix = vec![[0u32; 4]; h + 1];
        for x in 0..w {
            let mut acc = [0u32; 4];
            prefix[0] = [0u32; 4];
            for y in 0..h {
                let off = y * stride + x * 4;
                for c in 0..4 {
                    acc[c] += tmp[off + c] as u32;
                }
                prefix[y + 1] = acc;
            }
            for y in 0..h {
                let top = y.saturating_sub(radius);
                let bot = (y + radius + 1).min(h);
                let cnt = (bot - top) as u32;
                let off = y * stride + x * 4;
                for c in 0..4 {
                    src[off + c] = ((prefix[bot][c] - prefix[top][c]) / cnt) as u8;
                }
            }
        }
    }
    if let Ok(mut d2) = surf.data() {
        d2.copy_from_slice(&src);
    }
    surf.mark_dirty();
}

/// 柔光外发光：把圆角边框画进离屏小画布做模糊，呈现向外柔和扩散的光晕（非硬边加粗环）
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_rect_glow(
    cr: &cairo::Context,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    c: Rgba,
    spread: f64,
) {
    if spread <= 0.05 || c.a <= 0.0 {
        return;
    }
    // 离屏缩小渲染半径做模糊再放大贴回，兼具柔和光斑与性能
    let scale = 0.5_f64.min(220.0 / (w + spread * 4.0).max(1.0));
    let pad = spread * 3.2;
    let pw = ((w + 2.0 * pad) * scale).ceil().max(4.0) as i32;
    let ph = ((h + 2.0 * pad) * scale).ceil().max(4.0) as i32;
    let blur_r = ((spread * scale) / 1.7).round().max(1.0) as usize;

    // 主层：紧凑明亮光晕；扩散层：偏移更大半径的柔和外溢（不规则外扩感）
    for (off_dx, off_dy, extra_blur, a_scale, lw_k) in [
        (0.0, 0.0, 0.0, 1.15, 0.55),
        (spread * 0.35, -spread * 0.28, spread * 0.45, 0.65, 0.9),
    ] {
        let Ok(mut surf) = cairo::ImageSurface::create(cairo::Format::ARgb32, pw, ph) else {
            continue;
        };
        if let Ok(sc) = cairo::Context::new(&surf) {
            sc.save().ok();
            sc.scale(scale, scale);
            sc.translate(pad, pad);
            round_rect(&sc, 0.0, 0.0, w, h, r);
            set_rgba(&sc, c, (c.a * a_scale).min(1.0));
            sc.set_line_width((spread * lw_k).max(0.8));
            sc.set_line_join(cairo::LineJoin::Round);
            sc.stroke().ok();
            sc.restore().ok();
        }
        let rr = if extra_blur > 0.0 {
            blur_r + ((extra_blur * scale) / 1.7) as usize
        } else {
            blur_r
        };
        blur_argb_premul(&mut surf, rr);
        cr.save().ok();
        cr.translate(x - pad + off_dx * 0.5, y - pad + off_dy * 0.5);
        cr.scale(1.0 / scale, 1.0 / scale);
        cr.set_source_surface(&surf, 0.0, 0.0).ok();
        cr.paint().ok();
        cr.restore().ok();
    }
}

/// 折线光晕档位参数：(alpha, 底宽倍数, 模糊半径)，低档轻、中档淡、高档浓
fn curve_glow_params(st: &State, u: f64) -> (f64, f64, f64) {
    match st.glow {
        crate::theme::GlowLevel::Soft => (0.22, 1.25, u * 0.40),
        crate::theme::GlowLevel::Normal => (0.36, 1.40, u * 0.60),
        crate::theme::GlowLevel::High => (0.85, 2.40, u * 14.0 * 0.085),
    }
}

/// 折线绘制：柔光扩散底（离屏模糊缓存到静态场景）+ 清晰主线，不再是加宽硬阴影
fn draw_curve_with_glow(
    cr: &cairo::Context,
    segments: &[Vec<(f64, f64)>],
    col: (f64, f64, f64),
    u: f64,
    glow: (f64, f64, f64),
) {
    let (g_alpha, g_w, blur_px) = glow;
    let mut runs: Vec<Vec<(f64, f64)>> =
        segments.iter().filter(|s| s.len() >= 2).cloned().collect();
    if runs.is_empty() {
        return;
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for r in &runs {
        for &(x, y) in r {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    let scale = 0.5;
    let pad = blur_px * 3.2 + u;
    let pw = ((max_x - min_x + 2.0 * pad) * scale).ceil().max(8.0) as i32;
    let ph = ((max_y - min_y + 2.0 * pad) * scale).ceil().max(8.0) as i32;
    if let Ok(mut surf) = cairo::ImageSurface::create(cairo::Format::ARgb32, pw, ph) {
        if let Ok(sc) = cairo::Context::new(&surf) {
            sc.save().ok();
            sc.scale(scale, scale);
            sc.translate(pad - min_x, pad - min_y);
            sc.set_line_cap(cairo::LineCap::Round);
            sc.set_line_join(cairo::LineJoin::Round);
            for seg in &runs {
                sc.move_to(seg[0].0, seg[0].1);
                for &(x, y) in &seg[1..] {
                    sc.line_to(x, y);
                }
            }
            sc.set_source_rgba(col.0, col.1, col.2, g_alpha);
            sc.set_line_width(WAVE_LINE_W_U * u * g_w);
            sc.stroke().ok();
            sc.restore().ok();
        }
        let radius = ((blur_px * scale) / 1.7).round().max(1.0) as usize;
        blur_argb_premul(&mut surf, radius);
        cr.save().ok();
        cr.translate(min_x - pad, min_y - pad);
        cr.scale(1.0 / scale, 1.0 / scale);
        cr.set_source_surface(&surf, 0.0, 0.0).ok();
        cr.paint().ok();
        cr.restore().ok();
    }
    // 清晰主折线
    cr.save().ok();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.new_path();
    for seg in runs.drain(..) {
        cr.move_to(seg[0].0, seg[0].1);
        for &(x, y) in &seg[1..] {
            cr.line_to(x, y);
        }
    }
    set(cr, col, 1.0);
    cr.set_line_width(WAVE_LINE_W_U * u);
    cr.stroke().ok();
    cr.restore().ok();
}

/// 兼容旧调用点的恒等色变换（主题色由 token 直接提供，不再覆写为纯白）
pub(crate) fn ink(c: (f64, f64, f64)) -> (f64, f64, f64) {
    c
}

fn show_layout(cr: &cairo::Context, l: &pango::Layout) {
    pangocairo::functions::show_layout(cr, l);
}

/// 霓虹文字：先用字形路径描一圈低透明宽边做辉光，再正常填充
#[allow(clippy::too_many_arguments)]
fn draw_text_neon(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    y_top: f64,
    size: f64,
    c: (f64, f64, f64),
    weight: pango::Weight,
    family: &str,
    anchor: f64,
) -> (f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (w, h) = l.pixel_size();
    let x0 = x - w as f64 * anchor;
    cr.save().ok();
    cr.move_to(x0, y_top);
    pangocairo::functions::layout_path(cr, &l);
    set(cr, ink(c), 0.28);
    cr.set_line_width((size * 0.09).max(2.0));
    cr.set_line_join(cairo::LineJoin::Round);
    cr.stroke().ok();
    cr.restore().ok();
    cr.move_to(x0, y_top);
    set(cr, ink(c), 1.0);
    show_layout(cr, &l);
    (w as f64, h as f64)
}

/// 主温度波形渐变：青/洋红霓虹色带随 anim 纵向流动（周期循环，首尾同色无缝衔接）
fn temp_wave_gradient(
    ink_top: f64,
    ink_h: f64,
    anim: f64,
    c1: (f64, f64, f64),
    c2: (f64, f64, f64),
) -> cairo::LinearGradient {
    let h = ink_h.max(1.0);
    let period = h * 0.9;
    let span = period * 3.0;
    let offset = (anim * period * 0.16) % period;
    let start = ink_top - offset;
    let g = cairo::LinearGradient::new(0.0, start, 0.0, start + span);
    let colors = [c1, c2, c1, c2, c1, c2, c1];
    for (i, c) in colors.iter().enumerate() {
        g.add_color_stop_rgb(i as f64 / 6.0, c.0, c.1, c.2);
    }
    g
}

fn big_temp_text(st: &State) -> String {
    let t = st.weather.as_ref().map(|w| w.temp.as_str()).unwrap_or("");
    if t.is_empty() {
        "--°".to_string()
    } else {
        format!("{t}°")
    }
}

/// 主温度盒子几何：返回 (ink 左边界 x, 盒子顶 y, 盒高, 字号)
fn big_temp_box(g: &Geometry) -> (f64, f64, f64, f64) {
    let u = g.u;
    let v = g.v;
    let card_h = 20.0 * v;
    let big_cqh = big_temp_cqh();
    let box_h = big_cqh * v;
    let size = big_cqh * v;
    (
        g.rx + 40.3 * u + 0.8 * u,
        g.ry + card_h - box_h - 0.5 * v,
        box_h,
        size,
    )
}

/// 主温度外沿紫色辉光（静态层只画一次）
fn draw_big_temp_glow(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    box_y: f64,
    box_h: f64,
    size: f64,
    glow: (f64, f64, f64),
) {
    let (l, _w, h, iy, ix) = ink_run(cr, text, size, pango::Weight::Semibold, MONO_FONT);
    let top = box_y + (box_h - h) / 2.0 - iy;
    cr.save().ok();
    cr.move_to(x - ix, top);
    pangocairo::functions::layout_path(cr, &l);
    set(cr, ink(glow), 0.24);
    cr.set_line_width((size * 0.07).max(2.0));
    cr.set_line_join(cairo::LineJoin::Round);
    cr.stroke().ok();
    cr.restore().ok();
}

/// 主温度动态渐变填充：字形 alpha 遮罩缓存 + 每帧仅替换流动渐变
fn draw_big_temp_gradient(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    slot: &mut Option<TempCache>,
) {
    let pal = palette(st);
    if !pal.cyber {
        return;
    }
    let text = big_temp_text(st);
    let (box_x, box_y, box_h, size) = big_temp_box(g);
    let scale1 = (cr.matrix().xx() - 1.0).abs() < 0.01;
    if scale1 {
        let key = format!(
            "{}|{}|{}|{}",
            text,
            g.rw.round() as i32,
            g.rh.round() as i32,
            size.round() as i32
        );
        if slot.as_ref().is_none_or(|c| c.key != key) {
            let (l_measure, _w, h, iy, ix) =
                ink_run(cr, &text, size, pango::Weight::Semibold, MONO_FONT);
            let (fw, fh) = l_measure.pixel_size();
            let mut built = false;
            if fw > 0 && fh > 0 {
                if let Ok(mask) = cairo::ImageSurface::create(cairo::Format::ARgb32, fw, fh) {
                    if let Ok(cc) = cairo::Context::new(&mask) {
                        // 确保遮罩背景全透明
                        cc.save().ok();
                        cc.set_operator(cairo::Operator::Source);
                        cc.set_source_rgba(0.0, 0.0, 0.0, 0.0);
                        cc.paint().ok();
                        cc.restore().ok();
                        let l = layout(&cc, &text, size, pango::Weight::Semibold, MONO_FONT);
                        cc.set_source_rgb(1.0, 1.0, 1.0);
                        cc.move_to(0.0, 0.0);
                        show_layout(&cc, &l);
                        let ink_top = box_y + (box_h - h) / 2.0;
                        *slot = Some(TempCache {
                            key: key.clone(),
                            mask,
                            place_x: box_x - ix,
                            place_y: ink_top - iy,
                            ink_top,
                            ink_h: h,
                        });
                        built = true;
                    }
                }
            }
            if !built {
                *slot = None;
            }
        }
        if let Some(c) = slot.as_ref() {
            cr.save().ok();
            let grad = temp_wave_gradient(
                c.ink_top,
                c.ink_h,
                st.anim,
                pal.t.curve_high.rgb(),
                pal.t.curve_low.rgb(),
            );
            cr.set_source(&grad).ok();
            cr.mask_surface(&c.mask, c.place_x, c.place_y).ok();
            cr.restore().ok();
            return;
        }
    }
    // HiDPI 或遮罩创建失败时直接实时绘制渐变文字
    let (l, _w, h, iy, ix) = ink_run(cr, &text, size, pango::Weight::Semibold, MONO_FONT);
    let ink_top = box_y + (box_h - h) / 2.0;
    let grad = temp_wave_gradient(
        ink_top,
        h,
        st.anim,
        pal.t.curve_high.rgb(),
        pal.t.curve_low.rgb(),
    );
    cr.save().ok();
    cr.move_to(box_x - ix, ink_top - iy);
    cr.set_source(&grad).ok();
    show_layout(cr, &l);
    cr.restore().ok();
}

#[allow(clippy::too_many_arguments)]
fn draw_in_box_neon(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    box_y: f64,
    box_h: f64,
    size: f64,
    c: (f64, f64, f64),
    weight: pango::Weight,
    family: &str,
    anchor: f64,
) -> f64 {
    let (l, w, h, iy, ix) = ink_run(cr, text, size, weight, family);
    let top = box_y + (box_h - h) / 2.0 - iy;
    cr.save().ok();
    cr.move_to(x - w * anchor - ix, top);
    pangocairo::functions::layout_path(cr, &l);
    set(cr, ink(c), 0.24);
    cr.set_line_width((size * 0.07).max(2.0));
    cr.set_line_join(cairo::LineJoin::Round);
    cr.stroke().ok();
    cr.restore().ok();
    cr.move_to(x - w * anchor - ix, top);
    set(cr, ink(c), 1.0);
    show_layout(cr, &l);
    w
}

fn layout(
    cr: &cairo::Context,
    text: &str,
    size: f64,
    weight: pango::Weight,
    family: &str,
) -> pango::Layout {
    let l = pangocairo::functions::create_layout(cr);
    let mut fd = pango::FontDescription::new();
    fd.set_family(family);
    fd.set_absolute_size(size * f64::from(pango::SCALE));
    fd.set_weight(weight);
    l.set_font_description(Some(&fd));
    l.set_text(text);
    l
}

pub(crate) fn text_size(
    cr: &cairo::Context,
    text: &str,
    size: f64,
    weight: pango::Weight,
    family: &str,
) -> (f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (w, h) = l.pixel_size();
    (w as f64, h as f64)
}

/// 在 (x, y_top) 处绘制，anchor: 0=左, 0.5=中, 1=右
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text(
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
    set(cr, ink(c), a);
    show_layout(cr, &l);
    (w as f64, h as f64)
}

/// 保留原色的文字绘制（用于日历节假日/周末/今日的颜色区分，不套白字覆盖）
#[allow(clippy::too_many_arguments)]
fn draw_text_keep_color(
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
fn ink_run(
    cr: &cairo::Context,
    text: &str,
    size: f64,
    weight: pango::Weight,
    family: &str,
) -> (pango::Layout, f64, f64, f64, f64) {
    let l = layout(cr, text, size, weight, family);
    let (_, ink_r) = l.pixel_extents();
    (
        l,
        ink_r.width() as f64,
        ink_r.height() as f64,
        ink_r.y() as f64,
        ink_r.x() as f64,
    )
}

/// 在给定盒子里垂直居中绘制（用墨迹盒，避免行高把布局撑出边界）
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_in_box(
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
    set(cr, ink(c), a);
    show_layout(cr, &l);
    w
}

pub(crate) fn round_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(
        x + r,
        y + h - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.close_path();
}

/// 全窗口静态场景缓存：背景 + 左右栏所有不随时间变化的内容。
/// 特效/跑马灯动画帧只贴这张图 + 画时钟/滚动文字/粒子，不再重复排版整页文字。
struct ClockGlowCache {
    key: String,
    surf: cairo::ImageSurface,
    ox: f64,
    oy: f64,
}

pub struct Backdrop {
    cal: CalCache,
    clock_glow: Option<ClockGlowCache>,
    indoor: Option<IndoorCache>,
    temp: Option<TempCache>,
    scene: Option<cairo::ImageSurface>,
    key: Option<u64>,
}

/// 右上室内温湿度/时间块缓存：智能家居温湿度计变化时才重新排版
struct IndoorCache {
    key: String,
    surf: cairo::ImageSurface,
    w: f64,
    margin: f64,
}

/// 主温度字形 alpha 遮罩缓存：动画帧只换渐变、不重新排版
struct TempCache {
    key: String,
    mask: cairo::ImageSurface,
    place_x: f64,
    place_y: f64,
    ink_top: f64,
    ink_h: f64,
}

impl Backdrop {
    pub fn new() -> Self {
        Self {
            cal: CalCache::new(),
            clock_glow: None,
            indoor: None,
            temp: None,
            scene: None,
            key: None,
        }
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
        // 水平居中，内容区垂直靠顶：屏幕比 16:9 更高时剩余空间全部留在下方
        rx: (sw - rw) / 2.0,
        ry: 0.0,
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
}

pub fn cal_geom(g: &Geometry, _st: &State) -> CalGeom {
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

fn paint_theme_backdrop(cr: &cairo::Context, w: i32, h: i32, st: &State) {
    let t = st.theme.tokens();
    let (wf, hf) = (w as f64, h as f64);
    // 对角线性渐变底（bgStart -> bgMid -> bgEnd）
    let bg = cairo::LinearGradient::new(0.0, 0.0, wf * 0.85, hf);
    bg.add_color_stop_rgba(0.0, t.bg_start.r, t.bg_start.g, t.bg_start.b, 1.0);
    bg.add_color_stop_rgba(0.52, t.bg_mid.r, t.bg_mid.g, t.bg_mid.b, 1.0);
    bg.add_color_stop_rgba(1.0, t.bg_end.r, t.bg_end.g, t.bg_end.b, 1.0);
    cr.set_source(&bg).ok();
    cr.paint().ok();

    // 三处环境光晕（ambient1/2/3）
    for (ax, ay, rad, c) in [
        (0.14, 0.18, 0.46, t.ambient1),
        (0.86, 0.24, 0.50, t.ambient2),
        (0.50, 0.96, 0.55, t.ambient3),
    ] {
        if c.a <= 0.0 {
            continue;
        }
        let (px, py) = (wf * ax, hf * ay);
        let g = cairo::RadialGradient::new(px, py, 0.0, px, py, wf * rad);
        g.add_color_stop_rgba(0.0, c.r, c.g, c.b, c.a);
        g.add_color_stop_rgba(1.0, c.r, c.g, c.b, 0.0);
        cr.set_source(&g).ok();
        cr.paint().ok();
    }

    // 透视霓虹网格（可开关）
    if st.grid_on {
        let horizon = hf * 0.60;
        let cx = wf * 0.5;
        cr.save().ok();
        cr.set_line_width(1.0);
        set_rgba(cr, t.grid, 0.55);
        for i in -14..=14 {
            let bx = cx + i as f64 * wf * 0.09;
            let tx = cx + (bx - cx) * 0.10;
            cr.move_to(tx, horizon);
            cr.line_to(bx, hf);
        }
        cr.stroke().ok();
        let mut y = horizon + 7.0;
        let mut step = 6.0;
        while y < hf {
            cr.move_to(0.0, y);
            cr.line_to(wf, y);
            y += step;
            step *= 1.32;
        }
        cr.stroke().ok();

        // 地平线霓虹光带
        let hg = cairo::LinearGradient::new(0.0, 0.0, wf, 0.0);
        hg.add_color_stop_rgba(0.0, t.hud2.r, t.hud2.g, t.hud2.b, 0.0);
        hg.add_color_stop_rgba(0.35, t.hud2.r, t.hud2.g, t.hud2.b, 0.40);
        hg.add_color_stop_rgba(0.65, t.hud1.r, t.hud1.g, t.hud1.b, 0.35);
        hg.add_color_stop_rgba(1.0, t.hud1.r, t.hud1.g, t.hud1.b, 0.0);
        cr.set_source(&hg).ok();
        cr.rectangle(0.0, horizon - 0.8, wf, 1.8);
        cr.fill().ok();
        cr.restore().ok();
    }
}

/// 主题背景（由当前配色 token 决定）
fn paint_backdrop(cr: &cairo::Context, w: i32, h: i32, st: &State) {
    paint_theme_backdrop(cr, w, h, st);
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
    hash_bytes(
        &mut k,
        &[st.theme_dark as u8, st.cyber as u8, st.grid_on as u8],
    );
    hash_str(&mut k, st.glow.as_str());
    hash_str(&mut k, st.theme.id);
    hash_i32(&mut k, st.date.0);
    hash_i32(&mut k, st.date.1);
    hash_i32(&mut k, st.date.2);
    hash_i32(&mut k, st.view.0);
    hash_i32(&mut k, st.view.1);
    hash_str(&mut k, &st.month.today_info);
    hash_i32(&mut k, st.month.month);
    hash_i32(&mut k, st.month.zodiac_current as i32);
    hash_opt_str(&mut k, &st.selected);
    // 拖动中静态场景不含日历；只切换一次，偏移量 dx 不进 key（避免每帧重建）
    hash_bytes(
        &mut k,
        &[st.cal_drag.as_ref().is_some_and(|d| d.active) as u8],
    );
    hash_bytes(&mut k, &[st.weather_err as u8]);
    match &st.weather {
        Some(wx) => {
            hash_bytes(&mut k, &[1]);
            hash_str(&mut k, &wx.city);
            hash_str(&mut k, &wx.update);
            hash_str(&mut k, &wx.temp);
            hash_str(&mut k, &wx.text);
            hash_str(&mut k, &wx.icon);
            hash_str(&mut k, &wx.feels_like);
            hash_str(&mut k, &wx.humidity);
            hash_str(&mut k, &wx.pressure);
            hash_str(&mut k, &wx.min);
            hash_str(&mut k, &wx.max);
            hash_str(&mut k, &wx.sunrise);
            hash_str(&mut k, &wx.sunset);
            hash_str(&mut k, &wx.wind_dir);
            hash_str(&mut k, &wx.wind_scale);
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
    hash_bytes(&mut k, &big_temp_cqh().to_le_bytes());
    k
}

fn draw_scene_content(cr: &cairo::Context, g: &Geometry, st: &State, cache: &mut CalCache) {
    cr.save().ok();
    round_rect(cr, g.rx, g.ry, g.rw, g.rh, 1.2 * g.u);
    cr.clip();

    if st.cyber {
        // 叠一层主题底色，压低背景网格亮度保证文字可读
        let bgm = st.theme.tokens().bg_mid;
        cr.set_source_rgba(bgm.r, bgm.g, bgm.b, 0.22);
        cr.paint().ok();
    }

    draw_left_static(cr, g, st, cache);
    draw_right_static(cr, g, st);

    cr.restore().ok();
}

fn build_scene(w: i32, h: i32, st: &State, cache: &mut CalCache) -> Option<cairo::ImageSurface> {
    let surf = cairo::ImageSurface::create(cairo::Format::Rgb24, w.max(1), h.max(1)).ok()?;
    let cr = cairo::Context::new(&surf).ok()?;
    paint_backdrop(&cr, w, h, st);
    let g = geometry(w, h);
    draw_scene_content(&cr, &g, st, cache);
    Some(surf)
}

/// 悬浮「主题配色」按钮与下拉框几何（按钮贴上边框、居中于时钟中点/分钟数字上方）
pub struct ThemeMenuGeom {
    pub bx: f64,
    pub by: f64,
    pub bw: f64,
    pub bh: f64,
    pub mx: f64,
    pub my: f64,
    pub mw: f64,
    pub mh: f64,
    pub row_h: f64,
    pub pad: f64,
}

pub fn theme_menu_geom(g: &Geometry) -> ThemeMenuGeom {
    let u = g.u;
    let bw = 13.5 * u;
    let bh = 2.35 * u;
    let bx = g.rx + 39.9 * u / 2.0 - bw / 2.0;
    let by = g.ry;
    let mw = 22.0 * u;
    let row_h = 3.0 * u;
    let pad = 0.35 * u;
    let mh = crate::theme::THEMES.len() as f64 * row_h + 2.0 * pad;
    let mx = (bx + bw / 2.0 - mw / 2.0).max(g.rx + 0.5 * u);
    let my = by + bh + 0.35 * u;
    ThemeMenuGeom {
        bx,
        by,
        bw,
        bh,
        mx,
        my,
        mw,
        mh,
        row_h,
        pad,
    }
}

pub fn theme_menu_hit_button(g: &Geometry, x: f64, y: f64) -> bool {
    let m = theme_menu_geom(g);
    x >= m.bx && x <= m.bx + m.bw && y >= m.by - 0.2 * g.u && y <= m.by + m.bh
}

/// 悬浮唤醒热区：略宽于按钮但仍位于时钟字形上方，方便鼠标移入唤起
pub fn theme_menu_hit_btn_zone(g: &Geometry, x: f64, y: f64) -> bool {
    let m = theme_menu_geom(g);
    x >= m.bx - 0.8 * g.u
        && x <= m.bx + m.bw + 0.8 * g.u
        && y >= m.by
        && y <= m.by + m.bh + 0.25 * g.u
}

pub fn theme_menu_hit_item(g: &Geometry, x: f64, y: f64) -> Option<usize> {
    let m = theme_menu_geom(g);
    if x < m.mx || x > m.mx + m.mw || y < m.my + m.pad || y > m.my + m.mh - m.pad {
        return None;
    }
    let idx = ((y - m.my - m.pad) / m.row_h) as usize;
    if idx < crate::theme::THEMES.len() {
        Some(idx)
    } else {
        None
    }
}

pub fn theme_menu_contains(g: &Geometry, x: f64, y: f64) -> bool {
    let m = theme_menu_geom(g);
    (x >= m.bx && x <= m.bx + m.bw && y >= m.by && y <= m.by + m.bh)
        || (x >= m.mx && x <= m.mx + m.mw && y >= m.my && y <= m.my + m.mh)
}

fn draw_theme_switcher(cr: &cairo::Context, g: &Geometry, st: &State) {
    let t = st.theme.tokens();
    let u = g.u;
    let m = theme_menu_geom(g);
    cr.save().ok();

    // 悬浮按钮：仅鼠标悬停或下拉展开时显示，贴上边框
    if st.theme_menu_open || st.theme_hover_btn {
        round_rect(cr, m.bx, m.by - 0.2 * u, m.bw, m.bh + 0.2 * u, 0.7 * u);
        cr.set_source_rgba(t.bg_start.r, t.bg_start.g, t.bg_start.b, 1.0);
        cr.fill_preserve().ok();
        set(cr, t.primary.rgb(), 0.75);
        cr.set_line_width(0.12 * u);
        cr.stroke().ok();

        let label = format!("{} ▾", st.theme.name);
        draw_in_box(
            cr,
            &label,
            m.bx + m.bw / 2.0,
            m.by - 0.2 * u,
            m.bh + 0.2 * u,
            1.3 * u,
            t.text_primary.rgb(),
            1.0,
            pango::Weight::Medium,
            UI_FONT,
            0.5,
        );
    }

    if st.theme_menu_open {
        // 下拉浮层：实底确保覆盖下层时钟/日历文字清晰可读
        round_rect(cr, m.mx, m.my, m.mw, m.mh, 0.9 * u);
        cr.set_source_rgb(t.bg_start.r, t.bg_start.g, t.bg_start.b);
        cr.fill().ok();
        round_rect(cr, m.mx, m.my, m.mw, m.mh, 0.9 * u);
        cr.set_source_rgba(t.card_bg.r, t.card_bg.g, t.card_bg.b, 1.0);
        cr.fill().ok();

        for (i, th) in crate::theme::THEMES.iter().enumerate() {
            let iy = m.my + m.pad + i as f64 * m.row_h;
            let active = th.id == st.theme.id;
            let hover = st.theme_menu_hover == i;
            if active || hover {
                round_rect(
                    cr,
                    m.mx + 0.4 * u,
                    iy + 0.1 * u,
                    m.mw - 0.8 * u,
                    m.row_h - 0.2 * u,
                    0.5 * u,
                );
                set_rgba(
                    cr,
                    if active {
                        t.primary_soft
                    } else {
                        t.secondary_soft
                    },
                    1.0,
                );
                cr.fill().ok();
            }
            // 色点预览
            cr.arc(
                m.mx + 1.6 * u,
                iy + m.row_h / 2.0,
                0.48 * u,
                0.0,
                std::f64::consts::TAU,
            );
            set(cr, th.tokens().primary.rgb(), 1.0);
            cr.fill().ok();

            draw_in_box(
                cr,
                th.name,
                m.mx + 2.8 * u,
                iy,
                m.row_h,
                1.55 * u,
                if active {
                    t.primary.rgb()
                } else {
                    t.text_primary.rgb()
                },
                1.0,
                if active {
                    pango::Weight::Semibold
                } else {
                    pango::Weight::Normal
                },
                UI_FONT,
                0.0,
            );
            if active {
                draw_in_box(
                    cr,
                    "✓",
                    m.mx + m.mw - 2.2 * u,
                    iy,
                    m.row_h,
                    1.5 * u,
                    t.primary.rgb(),
                    1.0,
                    pango::Weight::Bold,
                    UI_FONT,
                    0.5,
                );
            }
        }
        round_rect(cr, m.mx, m.my, m.mw, m.mh, 0.9 * u);
        set(cr, t.primary.rgb(), 0.65);
        cr.set_line_width(0.14 * u);
        cr.stroke().ok();
    }
    cr.restore().ok();
}

pub fn draw(cr: &cairo::Context, w: i32, h: i32, st: &State, bd: &mut Backdrop) {
    let g = geometry(w, h);
    // HiDPI（cairo 带缩放）时不用 1x 场景缓存，保证清晰度
    let scale1 = (cr.matrix().xx() - 1.0).abs() < 0.01;

    if scale1 {
        let key = scene_key(w, h, st);
        if bd.scene.is_none() || bd.key != Some(key) {
            bd.scene = build_scene(w, h, st, &mut bd.cal);
            bd.key = if bd.scene.is_some() { Some(key) } else { None };
        }
        if let Some(s) = &bd.scene {
            cr.set_source_surface(s, 0.0, 0.0).ok();
            cr.paint().ok();
        } else {
            paint_backdrop(cr, w, h, st);
            draw_scene_content(cr, &g, st, &mut bd.cal);
        }
    } else {
        paint_backdrop(cr, w, h, st);
        draw_scene_content(cr, &g, st, &mut bd.cal);
    }

    let clip = cr.clip_extents().unwrap_or((0.0, 0.0, w as f64, h as f64));
    let split = g.rx + 40.0 * g.u;
    cr.save().ok();
    round_rect(cr, g.rx, g.ry, g.rw, g.rh, 1.2 * g.u);
    cr.clip();
    if clip.2 > g.rx && clip.0 < split && clip.3 > g.ry && clip.1 < g.ry + g.rh {
        // 拖动翻月时，日历单独叠加在静态场景之上（静态场景未含日历）
        draw_drag_calendar(cr, &g, st, &mut bd.cal);
        draw_left_dynamic(cr, &g, st, &bd.cal, &mut bd.clock_glow);
    }
    if clip.2 > split && clip.0 < g.rx + g.rw && clip.3 > g.ry && clip.1 < g.ry + g.rh {
        draw_indoor_block(cr, &g, st, &mut bd.indoor);
    }
    if st.cyber
        && clip.2 > g.rx + 40.0 * g.u
        && clip.0 < g.rx + 72.0 * g.u
        && clip.3 > g.ry + 4.0 * g.v
        && clip.1 < g.ry + 20.5 * g.v
    {
        draw_big_temp_gradient(cr, &g, st, &mut bd.temp);
    }
    cr.restore().ok();

    // 4:3 等屏幕底部剩余空间：智能家居设备布局区（16:9 自动隐藏）
    // 局部重绘时钟/主温度时不跑整片设备卡绘制
    if st.ha.detail_socket.is_some() || clip.3 > g.ry + g.rh {
        crate::ha_ui::draw(cr, w, h, &g, st);
    }

    // 天气特效（雨/雪）盖在最上层，但透明度很低，不影响阅读
    st.effect.draw(cr, st.theme_dark);

    if st.cyber {
        // 四角 HUD 括号：hud1/hud2 双色 + 发光强度外辉光 + 动态呼吸脉冲
        let t = st.theme.tokens();
        let pulse = 1.0;
        let len = 2.8 * g.u;
        let off = 1.1 * g.u;
        let (l, top, b) = (g.rx + off, g.ry + off, g.ry + g.rh - off);
        let col_r = g.rx + 39.9 * g.u - 0.5 * off;
        let paths1 = [
            (l, top + len, l, top, l + len, top),
            (col_r - len, b, col_r, b, col_r, b - len),
        ];
        let paths2 = [
            (l, b - len, l, b, l + len, b),
            (col_r - len, top, col_r, top, col_r, top + len),
        ];
        cr.save().ok();
        cr.set_line_join(cairo::LineJoin::Round);
        // 外发光晕层
        for (col, group) in [(t.hud1, paths1), (t.hud2, paths2)] {
            for (x1, y1, x2, y2, x3, y3) in group {
                cr.move_to(x1, y1);
                cr.line_to(x2, y2);
                cr.line_to(x3, y3);
            }
            set(cr, col.rgb(), (0.12 * pulse * glow_k(st)).min(0.45));
            cr.set_line_width(0.32 * g.u * (0.6 + 1.4 * glow_k(st)));
            cr.stroke().ok();
            cr.new_path();
        }
        // 主线条
        cr.set_line_width(0.36 * g.u);
        for (col, group) in [(t.hud1, paths1), (t.hud2, paths2)] {
            for (x1, y1, x2, y2, x3, y3) in group {
                cr.move_to(x1, y1);
                cr.line_to(x2, y2);
                cr.line_to(x3, y3);
            }
            set(cr, col.rgb(), 0.92 * pulse);
            cr.stroke().ok();
            cr.new_path();
        }
        cr.restore().ok();
    }
    // 悬浮主题切换按钮与下拉（置顶于所有图层之上）
    draw_theme_switcher(cr, &g, st);
}

/// 左栏静态部分：今日信息 + 月历（滚动中的农历文字留给动画帧）
fn draw_left_static(cr: &cairo::Context, g: &Geometry, st: &State, cache: &mut CalCache) {
    let pal = palette(st);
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
    let (_, ih) = text_size(
        cr,
        &st.month.today_info,
        info_size,
        pango::Weight::Normal,
        UI_FONT,
    );
    let info_top = info_y + (info_h - ih) / 2.0;
    if pal.cyber {
        // 赛博：公历日期青色、农历干支淡紫，带霓虹描边辉光
        let (date_part, lunar_part) = st
            .month
            .today_info
            .split_once(' ')
            .unwrap_or((st.month.today_info.as_str(), ""));
        let (dw, _) = text_size(cr, date_part, info_size, pango::Weight::Semibold, MONO_FONT);
        let (lw, _) = text_size(cr, lunar_part, info_size, pango::Weight::Normal, UI_FONT);
        let (spw, _) = text_size(cr, " ", info_size, pango::Weight::Normal, UI_FONT);
        let total_w = if lunar_part.is_empty() {
            dw
        } else {
            dw + spw + lw
        };
        let start_x = x0 + width / 2.0 - total_w / 2.0;
        draw_text_neon(
            cr,
            date_part,
            start_x,
            info_top,
            info_size,
            pal.accent,
            pango::Weight::Semibold,
            MONO_FONT,
            0.0,
        );
        if !lunar_part.is_empty() {
            draw_text_neon(
                cr,
                lunar_part,
                start_x + dw + spw,
                info_top,
                info_size,
                pal.select,
                pango::Weight::Normal,
                UI_FONT,
                0.0,
            );
        }
    } else {
        draw_text(
            cr,
            &st.month.today_info,
            x0 + width / 2.0,
            info_top,
            info_size,
            pal.text,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
    }

    // 拖动翻月：静态场景里不画日历，由 draw_drag_calendar 在动态层按偏移
    // 叠加当前月与相邻月（避免残留旧月内容，也避免每帧重建整幅静态场景）
    if st.cal_drag.as_ref().is_some_and(|d| d.active) {
        return;
    }

    // ---- 日历：静态层缓存 ----
    let cg = cal_geom(g, st);
    let key = cal_key(g, st, st.view, st.selected.as_deref());
    // HiDPI（cairo 带缩放）时不缓存，保证清晰度
    let cacheable = (cr.matrix().xx() - 1.0).abs() < 0.01;

    if cacheable && (cache.surf.is_none() || cache.key.as_ref() != Some(&key)) {
        if let Some((surf, scroll)) =
            build_cal_surface(g, st, &st.month, st.selected.as_deref(), true)
        {
            cache.surf = Some(surf);
            cache.key = Some(key);
            cache.scroll = scroll;
        }
    }

    if cacheable {
        if let Some(surf) = &cache.surf {
            cr.set_source_surface(surf, cg.x0, cg.cal_y).ok();
            cr.paint().ok();
        }
    } else {
        draw_calendar(cr, g, st, &cg, &st.month, st.selected.as_deref(), true);
    }
}

/// 左栏动态部分：每秒变化的时钟 + 超宽农历跑马灯
/// 时钟分段布局：HH / MM / SS 位置由完整字符串锚定，冒号隐藏时数字位置绝不偏移
struct ClockParts {
    hh: pango::Layout,
    mm: pango::Layout,
    ss: pango::Layout,
    c1: pango::Layout,
    c2: pango::Layout,
    w_total: f64,
    x_mm: f64,
    x_ss: f64,
    x_c1: f64,
    x_c2: f64,
}

fn clock_colons_visible(clock_str: &str) -> bool {
    clock_str
        .get(6..8)
        .and_then(|s| s.parse::<u32>().ok())
        .is_some_and(|sec| sec % 2 == 0)
}

impl ClockParts {
    fn new(cr: &cairo::Context, clock_str: &str, size: f64, weight: pango::Weight) -> Self {
        let full = layout(cr, clock_str, size, weight, UI_FONT);
        let (w, _) = full.pixel_size();
        let x_at = |idx: i32| -> f64 { full.index_to_pos(idx).x() as f64 / pango::SCALE as f64 };
        Self {
            hh: layout(
                cr,
                clock_str.get(0..2).unwrap_or("00"),
                size,
                weight,
                UI_FONT,
            ),
            mm: layout(
                cr,
                clock_str.get(3..5).unwrap_or("00"),
                size,
                weight,
                UI_FONT,
            ),
            ss: layout(
                cr,
                clock_str.get(6..8).unwrap_or("00"),
                size,
                weight,
                UI_FONT,
            ),
            c1: layout(cr, ":", size, weight, UI_FONT),
            c2: layout(cr, ":", size, weight, UI_FONT),
            w_total: w as f64,
            x_mm: x_at(3),
            x_ss: x_at(6),
            x_c1: x_at(2),
            x_c2: x_at(5),
        }
    }

    fn segments(&self, show_colon: bool) -> Vec<(&pango::Layout, f64)> {
        let mut v = vec![
            (&self.hh, 0.0),
            (&self.mm, self.x_mm),
            (&self.ss, self.x_ss),
        ];
        if show_colon {
            v.push((&self.c1, self.x_c1));
            v.push((&self.c2, self.x_c2));
        }
        v
    }

    fn draw_show(&self, cr: &cairo::Context, x_left: f64, y_top: f64, show_colon: bool) {
        for (l, dx) in self.segments(show_colon) {
            cr.move_to(x_left + dx, y_top);
            pangocairo::functions::show_layout(cr, l);
        }
    }
}

fn draw_left_dynamic(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    cache: &CalCache,
    glow_slot: &mut Option<ClockGlowCache>,
) {
    let pal = palette(st);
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
    let clock_x = x0 + width / 2.0;
    let clock_y = y0 + 0.5 * v + (time_h - 0.5 * v - clock_size * 1.2) / 2.0 - clock_lift;
    // 主题时钟：clockText 主字 + clockGlow 外辉光；两个冒号按奇偶秒同步显隐，数字位置固定
    let clock_weight = pango::Weight::Semibold;
    let parts = ClockParts::new(cr, &st.clock, clock_size, clock_weight);
    let cw = parts.w_total as i32;
    let start_x = clock_x - parts.w_total / 2.0;
    let gk = glow_k(st);
    let show_colon = clock_colons_visible(&st.clock);
    let ckey = format!(
        "{}|{}|{}|{}|{}|{}",
        st.clock,
        show_colon as u8,
        st.theme.id,
        st.glow.as_str(),
        clock_size.round() as i32,
        cr.matrix().xx().round() as i32
    );
    let rebuild = glow_slot.as_ref().is_none_or(|c| c.key != ckey);
    if rebuild {
        let pad = clock_size * (0.18 + 0.42 * gk);
        let sw = (cw as f64 + 2.0 * pad).ceil() as i32;
        let sh = (clock_size * 1.6 + 2.0 * pad).ceil() as i32;
        let ok_surf = cairo::ImageSurface::create(cairo::Format::ARgb32, sw.max(8), sh.max(8))
            .ok()
            .map(|mut surf| {
                if let Ok(sc) = cairo::Context::new(&surf) {
                    sc.set_line_join(cairo::LineJoin::Round);
                    for pass in [(0.55, clock_size * 0.10), (0.95, clock_size * 0.04)] {
                        for (l, dx) in parts.segments(show_colon) {
                            sc.move_to(dx + pad, pad + clock_size * 0.1);
                            pangocairo::functions::layout_path(&sc, l);
                            set_rgba(&sc, pal.t.clock_glow, pass.0);
                            sc.set_line_width(pass.1);
                            sc.stroke().ok();
                        }
                    }
                }
                let radius = ((clock_size * 0.075 * gk) / 1.7).max(1.0) as usize;
                blur_argb_premul(&mut surf, radius);
                surf
            });
        if let Some(surf) = ok_surf {
            *glow_slot = Some(ClockGlowCache {
                key: ckey.clone(),
                surf,
                ox: start_x - pad,
                oy: clock_y - pad - clock_size * 0.1,
            });
        }
    }
    if let Some(c) = glow_slot.as_ref() {
        cr.save().ok();
        cr.set_source_surface(&c.surf, c.ox, c.oy).ok();
        cr.paint().ok();
        cr.restore().ok();
    }
    cr.save().ok();
    set(cr, pal.t.clock_text.rgb(), 1.0);
    parts.draw_show(cr, start_x, clock_y, show_colon);
    cr.restore().ok();

    // 拖动时跑马灯由 draw_drag_calendar 按拖动偏移重画，这里不重复画在原点
    let dragging = st.cal_drag.as_ref().is_some_and(|d| d.active);
    if !dragging && !cache.scroll.is_empty() {
        let cg = cal_geom(g, st);
        draw_calendar_marquee(cr, g, st, &st.month, &cg, &cache.scroll);
    }
}

#[derive(PartialEq, Clone)]
pub struct CalKey {
    w: i32,
    h: i32,
    theme_dark: bool,
    cyber: bool,
    theme_id: &'static str,
    glow: theme::GlowLevel,
    /// 正在浏览的月份（翻月后内容不同；同月号跨年也要区分）
    view: (i32, i32),
    /// 真实今天：跨天后今日高亮/今日信息会变
    date: (i32, i32, i32),
    sel: Option<String>,
}

/// 日历静态层缓存（浏览月/选中状态/尺寸/主题变化时重建）。
/// 另存左右相邻月各一张，拖动翻月时直接平移复用，不逐帧重画。
pub struct CalCache {
    surf: Option<cairo::ImageSurface>,
    key: Option<CalKey>,
    prev_surf: Option<(CalKey, cairo::ImageSurface)>,
    next_surf: Option<(CalKey, cairo::ImageSurface)>,
    /// 超出格子、需要跑马灯的农历文字 (格子下标, 文字宽度)
    scroll: Vec<(usize, f64)>,
}

impl CalCache {
    pub fn new() -> Self {
        Self {
            surf: None,
            key: None,
            prev_surf: None,
            next_surf: None,
            scroll: Vec::new(),
        }
    }
}

fn cal_key(g: &Geometry, st: &State, view: (i32, i32), selected: Option<&str>) -> CalKey {
    CalKey {
        w: g.rw.round() as i32,
        h: g.rh.round() as i32,
        theme_dark: st.theme_dark,
        cyber: st.cyber,
        theme_id: st.theme.id,
        glow: st.glow,
        view,
        date: st.date,
        sel: selected.map(str::to_string),
    }
}

/// 把某一月的静态日历画到离屏 ARgb32 surface（画布大小与日历区一致，
/// 坐标平移到原点），返回 surface 与需要跑马灯的农历格列表。
fn build_cal_surface(
    g: &Geometry,
    st: &State,
    month: &calendar::Month,
    selected: Option<&str>,
    skip_scrolling: bool,
) -> Option<(cairo::ImageSurface, Vec<(usize, f64)>)> {
    let cg = cal_geom(g, st);
    let surf = cairo::ImageSurface::create(
        cairo::Format::ARgb32,
        (cg.cal_w.ceil() as i32).max(1),
        (cg.total_h.ceil() as i32).max(1),
    )
    .ok()?;
    let cc = cairo::Context::new(&surf).ok()?;
    cc.translate(-cg.x0, -cg.cal_y);
    draw_calendar(&cc, g, st, &cg, month, selected, skip_scrolling);
    let scroll = if skip_scrolling {
        calendar_scroll(&cc, g, month, &cg)
    } else {
        Vec::new()
    };
    Some((surf, scroll))
}

/// 找出需要滚动的农历格；只在日历缓存重建时算一次，动画帧不再重排全部格子
fn calendar_scroll(
    cr: &cairo::Context,
    g: &Geometry,
    month: &calendar::Month,
    cg: &CalGeom,
) -> Vec<(usize, f64)> {
    let inner_w = cg.cell_w - 2.0 * 0.3 * g.u;
    let lunar_size = 1.5 * g.u * 0.9;
    let mut out = Vec::new();
    for (idx, cell) in month.cells.iter().enumerate() {
        let (tw, _) = text_size(cr, &cell.lunar, lunar_size, pango::Weight::Normal, UI_FONT);
        if tw > inner_w {
            out.push((idx, tw));
        }
    }
    out
}

/// 月历静态内容：月份大数字、表头、日期/选中/今日框、不滚动的农历
/// `skip_scrolling = true` 时超长农历跳过（留给动态跑马灯）；拖动预览页用 false，
/// 直接把被裁切的农历画进缓存图，避免预览时出现空白格。
fn draw_calendar(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    cg: &CalGeom,
    month: &calendar::Month,
    selected: Option<&str>,
    skip_scrolling: bool,
) {
    let pal = palette(st);
    let u = g.u;
    let x0 = cg.x0;
    let pad = cg.pad;
    let cell_w = cg.cell_w;
    let grid_y = cg.grid_y;

    // 月份大数字：最先绘制，位于最底层
    let bg_text = month.month.to_string();
    let bg_size = 30.0 * u;
    let (_, bgh) = text_size(cr, &bg_text, bg_size, pango::Weight::Bold, UI_FONT);
    draw_text(
        cr,
        &bg_text,
        x0 + cg.cal_w / 2.0,
        cg.cal_y + (cg.total_h - bgh) / 2.0,
        bg_size,
        pal.t.watermark.rgb(),
        pal.t.watermark.a,
        pango::Weight::Bold,
        UI_FONT,
        0.5,
    );

    // 星期表头（周一开始）：周末列保留强调色，与工作日区分
    let wd_size = 1.4 * u;
    for (i, name) in crate::calendar::weekday_cn().iter().enumerate() {
        let cx = x0 + pad + i as f64 * (cg.wd_col + cg.wd_gap) + cg.wd_col / 2.0;
        let wd_color = if i >= 5 {
            pal.t.weekend.rgb()
        } else {
            pal.t.text_secondary.rgb()
        };
        draw_text_keep_color(
            cr,
            name,
            cx,
            cg.cal_y + pad + 0.4 * u + (cg.wd_h - 0.8 * u - wd_size * 1.2) / 2.0,
            wd_size,
            wd_color,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
    }

    let clip = cr.clip_extents().unwrap_or((0.0, 0.0, 9999.0, 9999.0));
    for (idx, cell) in month.cells.iter().enumerate() {
        let r = idx / 7;
        let c = idx % 7;
        let cx = x0 + pad + c as f64 * cell_w;
        let cy = grid_y + r as f64 * cell_w;
        if cy + cell_w < clip.1 || cy > clip.3 || cx + cell_w < clip.0 || cx > clip.2 {
            continue;
        }

        let selected = selected == Some(cell.key.as_str());
        let border = 0.3 * u;
        let inner_w = cell_w - 2.0 * border;
        let inner_h = cell_w - 2.0 * border;
        let day_size = 2.2 * u;
        let lunar_size = 1.5 * u * 0.9;
        // 今日/周末与法定节假日按主题语义色区分，普通日期用主文字色
        let (day_color, lunar_color) = if cell.is_today {
            (pal.t.text_primary.rgb(), pal.t.text_primary.rgb())
        } else if cell.accent {
            (pal.t.weekend.rgb(), pal.t.weekend.rgb())
        } else {
            (pal.t.text_primary.rgb(), pal.t.text_secondary.rgb())
        };
        let l_top = cy + border + inner_h * 0.5 + (inner_h * 0.5 - lunar_size * 1.2) / 2.0;
        let (tw, _) = text_size(cr, &cell.lunar, lunar_size, pango::Weight::Normal, UI_FONT);
        let scrolling = tw > inner_w;

        if cell.is_today {
            draw_rect_glow(
                cr,
                cx + border / 2.0,
                cy + border / 2.0,
                cell_w - border,
                cell_w - border,
                0.8 * u,
                pal.t.primary_glow,
                u * 0.45 * glow_k(st),
            );
        }
        // 今日/选中底色
        if selected || cell.is_today {
            round_rect(cr, cx, cy, cell_w, cell_w, 0.8 * u);
            set_rgba(cr, pal.t.today_bg, 1.0);
            cr.fill().ok();
        }
        // 今日/选中的边框
        if selected || cell.is_today {
            round_rect(
                cr,
                cx + border / 2.0,
                cy + border / 2.0,
                cell_w - border,
                cell_w - border,
                0.8 * u,
            );
            if cell.is_today {
                set(cr, pal.t.primary.rgb(), 1.0);
            } else {
                set(cr, pal.t.secondary.rgb(), 0.85);
            }
            cr.set_line_width(border);
            cr.stroke().ok();
        }

        // 公历日
        let day_top = cy + border + (inner_h * 0.5 - day_size * 1.2) / 2.0;
        draw_text_keep_color(
            cr,
            &cell.day.to_string(),
            cx + cell_w / 2.0,
            day_top,
            day_size,
            day_color,
            1.0,
            pango::Weight::Semibold,
            if pal.cyber { MONO_FONT } else { UI_FONT },
            0.5,
        );

        // 不滚动的农历文字（滚动的那部分交给动画帧；预览页则直接裁切绘制）
        if !scrolling || !skip_scrolling {
            cr.save().ok();
            cr.rectangle(
                cx + border,
                cy + border + inner_h * 0.5,
                inner_w,
                inner_h * 0.5,
            );
            cr.clip();
            draw_text_keep_color(
                cr,
                &cell.lunar,
                cx + cell_w / 2.0,
                l_top,
                lunar_size,
                lunar_color,
                1.0,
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
    month: &calendar::Month,
    cg: &CalGeom,
    scroll: &[(usize, f64)],
) {
    let pal = palette(st);
    let u = g.u;
    let border = 0.3 * u;
    let lunar_size = 1.5 * u * 0.9;
    let clip = cr.clip_extents().unwrap_or((0.0, 0.0, 9999.0, 9999.0));
    for &(idx, tw) in scroll {
        let cell = match month.cells.get(idx) {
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
        // 今日/周末与法定节假日按主题语义色区分，普通日期用主文字色
        let (_, lunar_color) = if cell.is_today {
            (pal.t.text_primary.rgb(), pal.t.text_primary.rgb())
        } else if cell.accent {
            (pal.t.weekend.rgb(), pal.t.weekend.rgb())
        } else {
            (pal.t.text_primary.rgb(), pal.t.text_secondary.rgb())
        };
        let l_top = cy + border + inner_h * 0.5 + (inner_h * 0.5 - lunar_size * 1.2) / 2.0;
        cr.save().ok();
        cr.rectangle(
            cx + border,
            cy + border + inner_h * 0.5,
            inner_w,
            inner_h * 0.5,
        );
        cr.clip();
        let period = tw + lunar_size * 1.6;
        let off = (st.anim * 18.0) % period;
        let mut x = cx + border + inner_w / 2.0 - tw / 2.0 - off;
        while x > cx + border - tw {
            x -= period;
        }
        while x < cx + border + inner_w {
            draw_text_keep_color(
                cr,
                &cell.lunar,
                x,
                l_top,
                lunar_size,
                lunar_color,
                1.0,
                pango::Weight::Normal,
                UI_FONT,
                0.0,
            );
            x += period;
        }
        cr.restore().ok();
    }
}

/// 拖动翻月时的日历层：当前月随拖动偏移，另一侧露出相邻月（预览页）。
/// 调用方已套好面板圆角裁剪；这里再裁到日历区，横向平移只在日历区内生效。
pub fn draw_drag_calendar(cr: &cairo::Context, g: &Geometry, st: &State, cache: &mut CalCache) {
    let Some(d) = st.cal_drag.as_ref().filter(|d| d.active) else {
        return;
    };
    let cg = cal_geom(g, st);
    let scale1 = (cr.matrix().xx() - 1.0).abs() < 0.01;

    cr.save().ok();
    cr.rectangle(cg.x0, cg.cal_y, cg.cal_w, cg.total_h);
    cr.clip();

    if !scale1 {
        // HiDPI：直接按平移重绘两页，不走 1x 缓存
        if d.dx > 0.0 {
            if let Some(month) = &d.prev {
                cr.save().ok();
                cr.translate(d.dx - cg.cal_w, 0.0);
                draw_calendar(cr, g, st, &cg, month, None, false);
                cr.restore().ok();
            }
        } else if d.dx < 0.0 {
            if let Some(month) = &d.next {
                cr.save().ok();
                cr.translate(d.dx + cg.cal_w, 0.0);
                draw_calendar(cr, g, st, &cg, month, None, false);
                cr.restore().ok();
            }
        }
        cr.save().ok();
        cr.translate(d.dx, 0.0);
        draw_calendar(cr, g, st, &cg, &st.month, st.selected.as_deref(), true);
        let scroll = calendar_scroll(cr, g, &st.month, &cg);
        if !scroll.is_empty() {
            draw_calendar_marquee(cr, g, st, &st.month, &cg, &scroll);
        }
        cr.restore().ok();
        cr.restore().ok();
        return;
    }

    // 当前月缓存（与静态层共用 cache.surf；选中状态在开始拖动时已清空）
    let cur_key = cal_key(g, st, st.view, st.selected.as_deref());
    if cache.surf.is_none() || cache.key.as_ref() != Some(&cur_key) {
        if let Some((surf, scroll)) =
            build_cal_surface(g, st, &st.month, st.selected.as_deref(), true)
        {
            cache.surf = Some(surf);
            cache.key = Some(cur_key);
            cache.scroll = scroll;
        }
    }
    if d.dx > 0.0 {
        if let Some(month) = &d.prev {
            let key = cal_key(g, st, d.prev_ym, None);
            if cache.prev_surf.as_ref().is_none_or(|(k, _)| k != &key) {
                if let Some((surf, _)) = build_cal_surface(g, st, month, None, false) {
                    cache.prev_surf = Some((key, surf));
                }
            }
        }
    } else if d.dx < 0.0 {
        if let Some(month) = &d.next {
            let key = cal_key(g, st, d.next_ym, None);
            if cache.next_surf.as_ref().is_none_or(|(k, _)| k != &key) {
                if let Some((surf, _)) = build_cal_surface(g, st, month, None, false) {
                    cache.next_surf = Some((key, surf));
                }
            }
        }
    }

    let paint_at = |surf: &cairo::ImageSurface, x: f64| {
        cr.set_source_surface(surf, x, cg.cal_y).ok();
        cr.paint().ok();
    };
    if d.dx > 0.0 {
        if let Some((_, surf)) = &cache.prev_surf {
            paint_at(surf, cg.x0 + d.dx - cg.cal_w);
        }
    } else if d.dx < 0.0 {
        if let Some((_, surf)) = &cache.next_surf {
            paint_at(surf, cg.x0 + d.dx + cg.cal_w);
        }
    }
    if let Some(surf) = &cache.surf {
        paint_at(surf, cg.x0 + d.dx);
    }
    if !cache.scroll.is_empty() {
        cr.save().ok();
        cr.translate(d.dx, 0.0);
        draw_calendar_marquee(cr, g, st, &st.month, &cg, &cache.scroll);
        cr.restore().ok();
    }
    cr.restore().ok();
}

fn icon_char(map: &HashMap<String, u32>, code: &str) -> Option<char> {
    map.get(code).and_then(|c| char::from_u32(*c))
}

/// 实心图标变体：和风图标字体给每个编号都有一套 `<code>-fill` 字形；
/// 找不到时退回描边版，避免新图标码缺变体时整块空白。
fn icon_char_fill(map: &HashMap<String, u32>, code: &str) -> Option<char> {
    let fill_key = format!("{code}-fill");
    icon_char(map, &fill_key).or_else(|| icon_char(map, code))
}

fn ink_width(
    cr: &cairo::Context,
    text: &str,
    size: f64,
    weight: pango::Weight,
    family: &str,
) -> f64 {
    ink_run(cr, text, size, weight, family).1
}

/// "07:24" → "7:24"；缺失时返回 "--"
fn hm_display(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return "--".to_string();
    }
    if let Some((h, m)) = s.split_once(':') {
        if let Ok(hv) = h.parse::<i32>() {
            return format!("{hv}:{m}");
        }
    }
    s.to_string()
}

/// 顶部天气信息行：日出/日落/湿度/气压/降水/空气质量
fn weather_info_parts(w: &crate::weather::Weather) -> Vec<String> {
    let sunrise = hm_display(&w.sunrise);
    let sunset = hm_display(&w.sunset);
    let pressure = if w.pressure.trim().is_empty() {
        "--".to_string()
    } else {
        w.pressure.trim().to_string()
    };
    let dir = w.wind_dir.trim();
    let scale = w.wind_scale.trim();
    let wind = match (dir.is_empty(), scale.is_empty()) {
        (false, false) => format!("{dir} {scale}级"),
        (false, true) => dir.to_string(),
        (true, false) => format!("{scale}级"),
        (true, true) => "--".to_string(),
    };
    vec![
        format!("🌅 {sunrise}"),
        format!("🌇 {sunset}"),
        format!("🌡️ {pressure}hPa"),
        format!("🌬️ {wind}"),
    ]
}

fn indoor_texts(st: &State) -> (String, String, String, String) {
    let city_raw = st
        .weather
        .as_ref()
        .map(|w| w.city.as_str())
        .unwrap_or("")
        .trim();
    let city = if city_raw.is_empty() {
        "--".to_string()
    } else {
        city_raw.to_string()
    };
    let it = st.indoor_temp.clone().unwrap_or_else(|| "--°".into());
    let ih = st.indoor_hum.clone().unwrap_or_else(|| "--%".into());
    let label = st
        .indoor_time
        .clone()
        .unwrap_or_else(|| "环境温湿度".to_string());
    (city, it, ih, label)
}

fn city_segments(city: &str) -> Vec<&str> {
    city.split('·')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 城市行宽度：赛博模式下按「上级 · 下级」分段绘制，期间用中点分隔
fn city_width(
    cr: &cairo::Context,
    city: &str,
    size: f64,
    weight: pango::Weight,
    cyber: bool,
) -> f64 {
    if !cyber {
        return text_size(cr, city, size, weight, UI_FONT).0;
    }
    let parts = city_segments(city);
    if parts.len() < 2 {
        return ink_width(cr, city, size, weight, UI_FONT);
    }
    let dot_w = ink_width(cr, "·", size, weight, UI_FONT);
    let gap = 0.28 * size;
    parts
        .iter()
        .map(|p| ink_width(cr, p, size, weight, UI_FONT))
        .sum::<f64>()
        + (parts.len() - 1) as f64 * (dot_w + 2.0 * gap)
}

/// 右侧三行块的实际宽度，用于让顶部表情信息行避让它
fn indoor_block_width(cr: &cairo::Context, g: &Geometry, st: &State) -> f64 {
    let pal = palette(st);
    let num_font = if pal.cyber { MONO_FONT } else { UI_FONT };
    let weight = if pal.cyber {
        pango::Weight::Semibold
    } else {
        pango::Weight::Normal
    };
    let v = g.v;
    let (city, it, ih, label) = indoor_texts(st);
    let w_city = city_width(cr, &city, 4.6 * v, weight, pal.cyber);
    let value_size = 6.0 * v;
    let w_combo = ink_width(cr, &it, value_size, weight, num_font)
        + ink_width(cr, "/", value_size, weight, num_font)
        + ink_width(cr, &ih, value_size, weight, num_font);
    let w_lb = text_size(cr, &label, 2.4 * v, weight, UI_FONT).0;
    w_city.max(w_combo).max(w_lb)
}

/// 右上块：当前天气城市 + 室内温湿度（来自智能家居温湿度计）
/// （动态层，缓存成小图，动画帧只贴图）
fn draw_indoor_block(
    cr: &cairo::Context,
    g: &Geometry,
    st: &State,
    slot: &mut Option<IndoorCache>,
) {
    let pal = palette(st);
    let num_font = if pal.cyber { MONO_FONT } else { UI_FONT };
    let weight = if pal.cyber {
        pango::Weight::Semibold
    } else {
        pango::Weight::Normal
    };
    let u = g.u;
    let v = g.v;
    let x0 = g.rx + 40.3 * u;
    let y0 = g.ry;
    let width = 100.0 * u - 40.3 * u;
    let card_h = 20.0 * v;
    // 保持原布局：右侧三行仍在卡片顶部开始排布
    let t_h = 6.0 * v;
    let h_h = 6.0 * v;
    let tsp_h = 2.4 * v;
    let tsp_m = 0.8 * v;
    let block = t_h + h_h + tsp_h;
    let gap = ((card_h - block - tsp_m) / 4.0).max(0.0);
    let rx = x0 + width - 1.6 * u;
    let y1 = gap;
    let y2 = y1 + t_h + gap;
    let y3 = y2 + h_h + gap + tsp_m;
    let (city, it, ih, label) = indoor_texts(st);
    let city_size = 4.6 * v;
    let slash = "/";
    let c_city = if pal.cyber { pal.accent } else { pal.text };
    let c_it = if pal.cyber { pal.accent } else { pal.text };
    let c_ih = if pal.cyber { pal.today } else { pal.text };
    let c_sl = WHITE;
    let c_lb = if pal.cyber { pal.select } else { pal.text };
    let value_size = 6.0 * v;
    let draw_indoor_text = |cc: &cairo::Context,
                            text: &str,
                            x: f64,
                            y: f64,
                            h: f64,
                            size: f64,
                            color: (f64, f64, f64),
                            font: &str,
                            anchor: f64| {
        if pal.cyber {
            draw_in_box_neon(cc, text, x, y, h, size, color, weight, font, anchor);
        } else {
            draw_in_box(cc, text, x, y, h, size, color, 1.0, weight, font, anchor);
        }
    };
    let city_segs = city_segments(&city);
    let draw_city = |cc: &cairo::Context, right_edge: f64, origin_y: f64| {
        if !pal.cyber {
            draw_indoor_text(
                cc,
                &city,
                right_edge,
                origin_y + y1,
                t_h,
                city_size,
                c_city,
                UI_FONT,
                1.0,
            );
            return;
        }
        if city_segs.len() >= 2 {
            let w_city = city_width(cc, &city, city_size, weight, true);
            let gap = 0.28 * city_size;
            let dot_w = ink_width(cc, "·", city_size, weight, UI_FONT);
            let mut x = right_edge - w_city;
            for (i, part) in city_segs.iter().enumerate() {
                // 两级：上级用第二种色（洋红），下级用第一种色（青）
                let col = if i == 0 { pal.today } else { pal.accent };
                draw_indoor_text(
                    cc,
                    part,
                    x,
                    origin_y + y1,
                    t_h,
                    city_size,
                    col,
                    UI_FONT,
                    0.0,
                );
                x += ink_width(cc, part, city_size, weight, UI_FONT);
                if i + 1 < city_segs.len() {
                    x += gap;
                    draw_indoor_text(
                        cc,
                        "·",
                        x,
                        origin_y + y1,
                        t_h,
                        city_size,
                        pal.text,
                        UI_FONT,
                        0.0,
                    );
                    x += dot_w + gap;
                }
            }
        } else {
            // 只有一级：用第一种色（青）
            let w_city = ink_width(cc, &city, city_size, weight, UI_FONT);
            draw_indoor_text(
                cc,
                &city,
                right_edge - w_city,
                origin_y + y1,
                t_h,
                city_size,
                pal.accent,
                UI_FONT,
                0.0,
            );
        }
    };
    let scale1 = (cr.matrix().xx() - 1.0).abs() < 0.01;
    if scale1 {
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            city,
            it,
            ih,
            label,
            st.theme.id,
            pal.cyber as u8,
            g.rw.round() as i32,
            g.rh.round() as i32
        );
        if slot.as_ref().is_none_or(|c| c.key != key) {
            let w_city = city_width(cr, &city, city_size, weight, pal.cyber);
            let w_it = ink_width(cr, &it, value_size, weight, num_font);
            let w_sl = ink_width(cr, slash, value_size, weight, num_font);
            let w_ih = ink_width(cr, &ih, value_size, weight, num_font);
            let w_combo = w_it + w_sl + w_ih;
            let w_lb = text_size(cr, &label, 2.4 * v, weight, UI_FONT).0;
            let margin = 6.0;
            let sw = w_city.max(w_combo).max(w_lb).ceil() + margin * 2.0;
            let sh = (y3 + tsp_h + margin).ceil();
            let mut built = false;
            if let Ok(surf) = cairo::ImageSurface::create(
                cairo::Format::ARgb32,
                sw.max(1.0) as i32,
                sh.max(1.0) as i32,
            ) {
                if let Ok(cc) = cairo::Context::new(&surf) {
                    let srx = sw - margin;
                    draw_city(&cc, srx, 0.0);
                    let left = srx - w_combo;
                    draw_indoor_text(
                        &cc,
                        &it,
                        left + w_it,
                        y2,
                        h_h,
                        value_size,
                        c_it,
                        num_font,
                        1.0,
                    );
                    draw_indoor_text(
                        &cc,
                        slash,
                        left + w_it + w_sl,
                        y2,
                        h_h,
                        value_size,
                        c_sl,
                        num_font,
                        1.0,
                    );
                    draw_indoor_text(&cc, &ih, srx, y2, h_h, value_size, c_ih, num_font, 1.0);
                    draw_indoor_text(&cc, &label, srx, y3, tsp_h, 2.4 * v, c_lb, UI_FONT, 1.0);
                    *slot = Some(IndoorCache {
                        key,
                        surf,
                        w: sw,
                        margin,
                    });
                    built = true;
                }
            }
            if !built {
                *slot = None;
            }
        }
        if let Some(c) = slot.as_ref() {
            let x = rx - (c.w - c.margin);
            cr.set_source_surface(&c.surf, x, y0).ok();
            cr.paint().ok();
            return;
        }
    }
    // 非 1x 缩放（HiDPI）时实时绘制
    draw_city(cr, rx, y0);
    let w_it = ink_width(cr, &it, value_size, weight, num_font);
    let w_sl = ink_width(cr, slash, value_size, weight, num_font);
    let w_ih = ink_width(cr, &ih, value_size, weight, num_font);
    let left = rx - (w_it + w_sl + w_ih);
    draw_indoor_text(
        cr,
        &it,
        left + w_it,
        y0 + y2,
        h_h,
        value_size,
        c_it,
        num_font,
        1.0,
    );
    draw_indoor_text(
        cr,
        slash,
        left + w_it + w_sl,
        y0 + y2,
        h_h,
        value_size,
        c_sl,
        num_font,
        1.0,
    );
    draw_indoor_text(cr, &ih, rx, y0 + y2, h_h, value_size, c_ih, num_font, 1.0);
    draw_indoor_text(cr, &label, rx, y0 + y3, tsp_h, 2.4 * v, c_lb, UI_FONT, 1.0);
}

/// 底部十二生肖区高度（u 为单位）：与 draw_right_static 的生肖布局一致
fn zodiac_band_height(u: f64) -> f64 {
    let z_pad_top = 1.0 * u;
    let z_gap = 0.6 * u;
    let z_border = 0.15 * u;
    let z_font = 2.0 * u;
    let z_item_h = z_font * 1.2 + 2.0 * 0.5 * u + 2.0 * z_border;
    2.0 * z_pad_top + 2.0 * z_item_h + z_gap
}

/// 7 日预报区顶部 y：固定在生肖区上方（交换后位于小时走势下方）
fn day7_band_top(g: &Geometry) -> f64 {
    g.ry + g.rh - zodiac_band_height(g.u) - DAY7_H_U * g.u
}

/// 小时走势区顶部 y：紧接天气卡片（交换后位于 7 日预报上方）
fn hourly_band_top(g: &Geometry) -> f64 {
    g.ry + 20.0 * g.v
}

/// 小时走势的屏幕像素布局：
/// - 顶部温度值固定一行（贴顶留边距）
/// - 底部小时 + 天气文字固定一行（贴底留边距）
/// - 中间全部留给温度折线与节点天气图标
struct HourlyGeom {
    col_w: f64,
    start_x: f64,
    dmin: f64,
    dmax: f64,
    plot_top: f64,
    plot_bottom: f64,
    temp_y: f64,
    temp_h: f64,
    temp_size: f64,
    icon_size: f64,
    hour_y: f64,
    hour_h: f64,
    hour_size: f64,
    desc_y: f64,
    desc_h: f64,
    desc_size: f64,
}

fn hourly_geom(g: &Geometry, st: &State) -> Option<HourlyGeom> {
    let w = st.weather.as_ref()?;
    if w.hourly.is_empty() {
        return None;
    }
    let u = g.u;
    let x0 = g.rx + 40.3 * u;
    let width = 100.0 * u - 40.3 * u;
    let day7_y = day7_band_top(g);
    let h24_top = hourly_band_top(g);
    let n = w.hourly.len();
    let col_w = 4.8 * u;
    let total_w = col_w * n as f64;
    let start_x = x0 + (width - total_w) / 2.0;
    let vals: Vec<f64> = w
        .hourly
        .iter()
        .map(|h| h.temp.parse::<f64>().unwrap_or(0.0))
        .collect();
    let dmax = vals.iter().cloned().fold(f64::MIN, f64::max);
    let dmin = vals.iter().cloned().fold(f64::MAX, f64::min);
    // 上下留边距但不浪费；行高按 Pango 行框约 1.5x 字号估算
    let edge_pad = 0.45 * u;
    let temp_size = 1.5 * u;
    let temp_h = temp_size * 1.5;
    let icon_size = 1.8 * u;
    let hour_size = 1.4 * u;
    let hour_h = hour_size * 1.5;
    // 底部天气文字调大（连续相同的只显示一次，见下方绘制循环）
    let desc_size = 1.45 * u;
    let desc_h = desc_size * 1.5;
    let text_gap = 0.08 * u;
    let gap = 0.22 * u;
    let bottom_h = hour_h + text_gap + desc_h;
    let temp_y = h24_top + edge_pad;
    let bottom_bottom = day7_y - edge_pad;
    let hour_y = bottom_bottom - bottom_h;
    let desc_y = hour_y + hour_h + text_gap;
    // 节点天气图标要完整放在温度行与底部行之间，再各留一点间隙
    let mut plot_top = temp_y + temp_h + gap + icon_size * 0.5;
    let mut plot_bottom = hour_y - gap - icon_size * 0.5;
    if plot_bottom < plot_top {
        let mid = (plot_top + plot_bottom) * 0.5;
        plot_top = mid;
        plot_bottom = mid;
    }
    Some(HourlyGeom {
        col_w,
        start_x,
        dmin,
        dmax,
        plot_top,
        plot_bottom,
        temp_y,
        temp_h,
        temp_size,
        icon_size,
        hour_y,
        hour_h,
        hour_size,
        desc_y,
        desc_h,
        desc_size,
    })
}

fn hourly_points(hg: &HourlyGeom, w: &crate::weather::Weather) -> Vec<(f64, f64)> {
    let span = hg.dmax - hg.dmin;
    w.hourly
        .iter()
        .enumerate()
        .map(|(j, h)| {
            let t = h.temp.parse::<f64>().unwrap_or(hg.dmin);
            let x = hg.start_x + j as f64 * hg.col_w + hg.col_w / 2.0;
            let y = if span.abs() < 1e-6 {
                (hg.plot_top + hg.plot_bottom) / 2.0
            } else {
                hg.plot_bottom - (t - hg.dmin) / span * (hg.plot_bottom - hg.plot_top)
            };
            (x, y)
        })
        .collect()
}

fn hourly_temp_color(pal: &Palette, j: usize) -> (f64, f64, f64) {
    if !pal.cyber {
        WHITE
    } else if j.is_multiple_of(2) {
        pal.accent
    } else {
        pal.today
    }
}

fn hourly_hour_color(pal: &Palette, j: usize) -> (f64, f64, f64) {
    if !pal.cyber {
        pal.text
    } else if j.is_multiple_of(2) {
        pal.today
    } else {
        pal.accent
    }
}

/// 小时折线节点上的天气图标（取代原来的圆点）：实心变体按小时序号青/洋红交替。
fn draw_hourly_point_icons(
    cr: &cairo::Context,
    hg: &HourlyGeom,
    pts: &[(f64, f64)],
    w: &crate::weather::Weather,
    pal: &Palette,
    st: &State,
) {
    let size = hg.icon_size;
    let box_h = size * 1.2;
    for (j, p) in pts.iter().enumerate() {
        let Some(h) = w.hourly.get(j) else { continue };
        let Some(ch) = icon_char_fill(&st.icons, &h.icon) else {
            continue;
        };
        draw_in_box(
            cr,
            &ch.to_string(),
            p.0,
            p.1 - box_h / 2.0,
            box_h,
            size,
            hourly_temp_color(pal, j),
            1.0,
            pango::Weight::Normal,
            ICON_FONT,
            0.5,
        );
    }
}

#[derive(Clone)]
struct Day7Geom {
    centers: Vec<f64>,
    lows: Vec<Option<f64>>,
    highs: Vec<Option<f64>>,
    high_min: f64,
    high_max: f64,
    low_min: f64,
    low_max: f64,
    y_high_top: f64,
    y_high_bot: f64,
    y_low_top: f64,
    y_low_bot: f64,
    icon_size: f64,
    label_size: f64,
    label_box_h: f64,
    label_gap: f64,
}

impl Day7Geom {
    fn map_lane(t: f64, min: f64, max: f64, top: f64, bot: f64) -> f64 {
        let span = max - min;
        if span.abs() < 1e-6 {
            (top + bot) / 2.0
        } else {
            bot - (t - min) / span * (bot - top)
        }
    }
    fn map_y_high(&self, t: f64) -> f64 {
        Self::map_lane(
            t,
            self.high_min,
            self.high_max,
            self.y_high_top,
            self.y_high_bot,
        )
    }
    fn map_y_low(&self, t: f64) -> f64 {
        Self::map_lane(
            t,
            self.low_min,
            self.low_max,
            self.y_low_top,
            self.y_low_bot,
        )
    }
}

/// 7 日卡片布局与折线映射几何（与 draw_right_static 中卡片内容布局保持一致）
fn day7_geom(g: &Geometry, st: &State) -> Option<Day7Geom> {
    let w = st.weather.as_ref()?;
    let n7 = w.daily.len().min(7);
    if n7 == 0 {
        return None;
    }
    let u = g.u;
    let x0 = g.rx + 40.3 * u;
    let width = 100.0 * u - 40.3 * u;
    let day7_y = day7_band_top(g);
    let day7_h = DAY7_H_U * u;
    let pad_x = 0.5 * u;
    let pad_y = 0.0;
    let gap = 0.2 * u;
    let item_w = (width - 2.0 * pad_x - 6.0 * gap) / 7.0;
    let item_h = day7_h - 2.0 * pad_y;
    let ib = 0.2 * u;
    let y_week = ib + 0.35 * u;
    let week_band = 1.70 * u;
    let date_band = 1.70 * u;
    let y_date = y_week + week_band;
    let text_band = 1.75 * u;
    // 折线节点已有天气图标，卡片上下的日/夜大图标去掉，空间让给中间折线
    let y_day_text = y_date + date_band + 0.10 * u;
    let y_night_text = item_h - ib - 0.35 * u - text_band;
    let middle_top_rel = y_day_text + text_band + 0.25 * u;
    let middle_bottom_rel = y_night_text - 0.25 * u;
    let card_top = day7_y + pad_y;
    let mid_top = card_top + middle_top_rel;
    let mid_bot = card_top + middle_bottom_rel;
    let icon_size = 1.8 * u;
    let label_size = 1.65 * u;
    let label_box_h = 1.65 * u;
    let label_gap = 0.10 * u;
    let label_clear = label_box_h + label_gap + icon_size * 0.5;
    // 最高温、最低温各占独立纵向轨道，中间至少留出一个图标高 + 间隙，
    // 这样即使某天温差很小，两枚天气图标也不会叠在一起
    let lane_gap = 0.30 * u;
    let min_center_sep = icon_size + lane_gap;
    let y_high_top = mid_top + label_clear;
    let y_low_bot = mid_bot - label_clear;
    let avail = (y_low_bot - y_high_top - min_center_sep).max(0.0);
    let lane_span = avail / 2.0;
    let y_high_bot = y_high_top + lane_span;
    let y_low_top = y_low_bot - lane_span;
    let mut lows: Vec<Option<f64>> = Vec::with_capacity(n7);
    let mut highs: Vec<Option<f64>> = Vec::with_capacity(n7);
    let mut high_min = f64::INFINITY;
    let mut high_max = f64::NEG_INFINITY;
    let mut low_min = f64::INFINITY;
    let mut low_max = f64::NEG_INFINITY;
    for d in w.daily.iter().take(7) {
        let lo = d.tmin.trim().parse::<f64>().ok();
        let hi = d.tmax.trim().parse::<f64>().ok();
        if let Some(v) = hi {
            high_min = high_min.min(v);
            high_max = high_max.max(v);
        }
        if let Some(v) = lo {
            low_min = low_min.min(v);
            low_max = low_max.max(v);
        }
        lows.push(lo);
        highs.push(hi);
    }
    if !high_min.is_finite() {
        high_min = 0.0;
        high_max = 0.0;
    }
    if !low_min.is_finite() {
        low_min = 0.0;
        low_max = 0.0;
    }
    let centers: Vec<f64> = (0..n7)
        .map(|i| x0 + pad_x + i as f64 * (item_w + gap) + item_w / 2.0)
        .collect();
    Some(Day7Geom {
        centers,
        lows,
        highs,
        high_min,
        high_max,
        low_min,
        low_max,
        y_high_top,
        y_high_bot,
        y_low_top,
        y_low_bot,
        icon_size,
        label_size,
        label_box_h,
        label_gap,
    })
}

fn day7_icon_color(pal: &Palette, i: usize) -> (f64, f64, f64) {
    if i.is_multiple_of(2) {
        pal.accent
    } else {
        pal.today
    }
}

/// 7 日双折线节点的天气图标：最高温节点放日间图标、最低温节点放夜间图标（实心，青/洋红按天交替）。
fn draw_day7_point_icons(cr: &cairo::Context, hg: &Day7Geom, pal: &Palette, st: &State) {
    let Some(w) = st.weather.as_ref() else { return };
    let size = hg.icon_size;
    let box_h = size * 1.2;
    for (i, d) in w.daily.iter().take(7).enumerate() {
        if i >= hg.centers.len() {
            break;
        }
        let cx = hg.centers[i];
        let color = day7_icon_color(pal, i);
        if let Some(ch) = icon_char_fill(&st.icons, &d.icon_day) {
            if let Some(Some(t)) = hg.highs.get(i) {
                let y = hg.map_y_high(*t);
                draw_in_box(
                    cr,
                    &ch.to_string(),
                    cx,
                    y - box_h / 2.0,
                    box_h,
                    size,
                    color,
                    1.0,
                    pango::Weight::Normal,
                    ICON_FONT,
                    0.5,
                );
            }
        }
        if let Some(ch) = icon_char_fill(&st.icons, &d.icon_night) {
            if let Some(Some(t)) = hg.lows.get(i) {
                let y = hg.map_y_low(*t);
                draw_in_box(
                    cr,
                    &ch.to_string(),
                    cx,
                    y - box_h / 2.0,
                    box_h,
                    size,
                    color,
                    1.0,
                    pango::Weight::Normal,
                    ICON_FONT,
                    0.5,
                );
            }
        }
    }
}

fn draw_right_static(cr: &cairo::Context, g: &Geometry, st: &State) {
    let pal = palette(st);
    let num_font = if pal.cyber { MONO_FONT } else { UI_FONT };
    let u = g.u;
    let v = g.v;
    let x0 = g.rx + 40.3 * u;
    let y0 = g.ry;
    let width = 100.0 * u - 40.3 * u;

    // ---- 天气卡片 20cqh ----
    let card_h = 20.0 * v;
    let empty_wx = crate::weather::Weather::default();
    let w = st.weather.as_ref().unwrap_or(&empty_wx);

    // 顶部表情信息行：按右侧块宽度自适应字号；赛博主题分段交替两种主题色
    let info_base = 1.55 * u;
    let info_parts = weather_info_parts(w);
    let info_sep = " | ";
    let sep_w_base = text_size(cr, info_sep, info_base, pango::Weight::Normal, UI_FONT).0;
    let info_w: f64 = info_parts
        .iter()
        .map(|p| text_size(cr, p, info_base, pango::Weight::Normal, UI_FONT).0)
        .sum::<f64>()
        + sep_w_base * (info_parts.len().saturating_sub(1)) as f64;
    let block_left = x0 + width - 1.6 * u - indoor_block_width(cr, g, st);
    let info_left = x0 + 0.8 * u;
    let max_w = (block_left - info_left - 1.4 * u).max(1.0);
    let info_size = if info_w > max_w && info_w > 0.0 {
        info_base * max_w / info_w
    } else {
        info_base
    };
    let info_y = y0 + 1.2 * v;
    let mut cur_x = info_left;
    for (i, part) in info_parts.iter().enumerate() {
        if i > 0 {
            let (sw, _) = draw_text(
                cr,
                info_sep,
                cur_x,
                info_y,
                info_size,
                pal.text,
                if pal.cyber { 0.72 } else { 1.0 },
                pango::Weight::Normal,
                UI_FONT,
                0.0,
            );
            cur_x += sw;
        }
        let color = if pal.cyber {
            if i.is_multiple_of(2) {
                pal.accent
            } else {
                pal.today
            }
        } else {
            pal.text
        };
        let (pw, _) = draw_text(
            cr,
            part,
            cur_x,
            info_y,
            info_size,
            color,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
        cur_x += pw;
    }
    let up_size = 2.6 * v;
    let mut up_text = if w.update.is_empty() {
        String::new()
    } else {
        format!("更新于{}", w.update)
    };
    if st.weather_err {
        // 刷新失败时保留旧数据，但让用户知道这不是最新值
        up_text = if up_text.is_empty() {
            "刷新失败".to_string()
        } else {
            format!("{}（失败）", up_text)
        };
    }

    // 底部：实时温度（line-height 1 盒子贴底）
    // 赛博主题：辉光固定在静态层，渐变填充在动态层逐帧绘制形成流动效果
    let big_cqh: f64 = big_temp_cqh();
    let big_box_h = big_cqh * v;
    let big_text = big_temp_text(st);
    let big_size = big_cqh * v;
    let big_x = x0 + 0.8 * u;
    let big_y = y0 + card_h - big_box_h - 0.5 * v;
    let big_w = if pal.cyber {
        draw_big_temp_glow(cr, &big_text, big_x, big_y, big_box_h, big_size, pal.select);
        ink_width(cr, &big_text, big_size, pango::Weight::Semibold, MONO_FONT)
    } else {
        draw_in_box(
            cr,
            &big_text,
            big_x,
            big_y,
            big_box_h,
            big_size,
            WHITE,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        )
    };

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
    let now_x = big_x + big_w + 1.6 * u;
    let desc_w = draw_in_box(
        cr,
        &w.text,
        now_x,
        y0 + row_top,
        row_h,
        desc_size,
        pal.text,
        1.0,
        pango::Weight::Normal,
        UI_FONT,
        0.0,
    );
    let mut row_right = now_x + desc_w;
    if let Some(ch) = icon_char(&st.icons, &w.icon) {
        let icon_w = draw_in_box(
            cr,
            &ch.to_string(),
            now_x + desc_w + 0.8 * u,
            y0 + row_top,
            row_h,
            icon_size,
            pal.text,
            1.0,
            pango::Weight::Normal,
            ICON_FONT,
            0.0,
        );
        row_right = now_x + desc_w + 0.8 * u + icon_w;
    }
    let stat_size = 3.8 * v;
    let mut stat_x = row_right + 2.8 * u;
    if !w.feels_like.trim().is_empty() {
        let fl = w.feels_like.trim();
        let feels_emoji = match fl.parse::<f64>() {
            Ok(v) if v <= 5.0 => "🥶",
            Ok(v) if v >= 28.0 => "🥵",
            _ => "😊",
        };
        let feels = format!("{feels_emoji} {fl}°");
        let feels_w = draw_in_box(
            cr,
            &feels,
            stat_x,
            y0 + row_top,
            row_h,
            stat_size,
            if pal.cyber { pal.select } else { WHITE },
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
        stat_x += feels_w + 0.9 * u;
    }
    if !w.humidity.trim().is_empty() {
        let hum = format!("💧 {}", w.humidity.trim());
        draw_in_box(
            cr,
            &hum,
            stat_x,
            y0 + row_top,
            row_h,
            stat_size,
            if pal.cyber { pal.accent } else { WHITE },
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
    }
    let mm = if w.min.is_empty() {
        String::new()
    } else {
        format!("最低{}°  最高{}°", w.min, w.max)
    };
    let mm_w = draw_in_box(
        cr,
        &mm,
        now_x,
        y0 + mm_top,
        mm_box_h,
        mm_size,
        if pal.cyber { pal.accent } else { WHITE },
        1.0,
        pango::Weight::Normal,
        num_font,
        0.0,
    );
    if !up_text.is_empty() {
        draw_in_box(
            cr,
            &up_text,
            now_x + mm_w + 1.0 * u,
            y0 + mm_top,
            mm_box_h,
            up_size,
            if pal.cyber { pal.select } else { WHITE },
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
    }

    // ---- 7 日预报（交换后位于小时走势下方、生肖上方） ----
    let zodiac_h = zodiac_band_height(u);
    let zo_y = y0 + g.rh - zodiac_h;
    let day7_y = zo_y - DAY7_H_U * u;
    let day7_h = DAY7_H_U * u;

    let pad_x = 0.5 * u;
    let pad_y = 0.0;
    let gap = 0.2 * u;
    let item_w = (width - 2.0 * pad_x - 6.0 * gap) / 7.0;
    let item_h = day7_h - 2.0 * pad_y;
    let ib = 0.2 * u;
    let iw = item_w - 2.0 * ib;
    let ih = item_h - 2.0 * ib;
    let week_size = 1.6 * u;
    let date_size = 1.6 * u;
    let text_size2 = 1.5 * u;
    // 卡片纵向分区：星期/日期/日间文字 —— 中间折线区（节点带天气图标）—— 夜间文字
    let y_week = ib + 0.35 * u;
    let week_band = 1.70 * u;
    let date_band = 1.70 * u;
    let y_date = y_week + week_band;
    let text_band = 1.75 * u;
    let y_day_text = y_date + date_band + 0.10 * u;
    let y_night_text = item_h - ib - 0.35 * u - text_band;

    for (i, d) in w.daily.iter().enumerate().take(7) {
        let ix = x0 + pad_x + i as f64 * (item_w + gap);
        let iy = day7_y + pad_y;
        if pal.cyber {
            let is_today = i == 0;
            if is_today {
                draw_rect_glow(
                    cr,
                    ix,
                    iy,
                    item_w,
                    item_h,
                    1.5 * u,
                    pal.t.primary_glow,
                    u * 0.45 * glow_k(st),
                );
            }
            round_rect(cr, ix, iy, item_w, item_h, 1.5 * u);
            set_rgba(
                cr,
                if is_today {
                    pal.t.forecast_today_bg
                } else {
                    pal.t.forecast_bg
                },
                1.0,
            );
            cr.fill().ok();
            set_rgba(
                cr,
                if is_today {
                    pal.t.forecast_today_border
                } else {
                    pal.t.forecast_border
                },
                1.0,
            );
            round_rect(cr, ix, iy, item_w, item_h, 1.5 * u);
            cr.set_line_width(0.2 * u);
            cr.stroke().ok();
        } else {
            round_rect(cr, ix, iy, item_w, item_h, 1.5 * u);
            set(cr, WHITE, 0.3);
            cr.set_line_width(0.2 * u);
            cr.stroke().ok();
        }

        let cx = ix + item_w / 2.0;
        let week_color = pal.t.text_secondary.rgb();
        let date_color = pal.t.text_primary.rgb();
        let weather_color = pal.t.text_secondary.rgb();
        // 卡片内容裁剪到边框内
        cr.save().ok();
        cr.rectangle(ix + ib, iy + ib, iw, ih);
        cr.clip();
        draw_in_box(
            cr,
            &d.week,
            cx,
            iy + y_week,
            week_band,
            week_size,
            week_color,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
        draw_in_box(
            cr,
            &d.date,
            cx,
            iy + y_date,
            date_band,
            date_size,
            date_color,
            1.0,
            pango::Weight::Normal,
            num_font,
            0.5,
        );
        draw_in_box(
            cr,
            &d.text_day,
            cx,
            iy + y_day_text,
            text_band,
            text_size2,
            weather_color,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
        draw_in_box(
            cr,
            &d.text_night,
            cx,
            iy + y_night_text,
            text_band,
            text_size2,
            weather_color,
            1.0,
            pango::Weight::Normal,
            UI_FONT,
            0.5,
        );
        cr.restore().ok();
    }

    // 7 日最高/最低温双折线 + 温度标注（静态主题色）
    if let Some(hg7) = day7_geom(g, st) {
        let low_label_color = pal.t.curve_low.rgb();
        let high_label_color = pal.t.curve_high.rgb();
        // 静态主题高低温双折线（各自温区映射 + 模糊柔光，随静态场景缓存）
        // 中低档位弱化折线光晕，仅高档呈现明显扩散柔光
        let glow_p = curve_glow_params(st, u);
        for (vals, high, col) in [
            (&hg7.lows, false, pal.t.curve_low.rgb()),
            (&hg7.highs, true, pal.t.curve_high.rgb()),
        ] {
            let mut segs: Vec<Vec<(f64, f64)>> = Vec::new();
            let mut cur: Vec<(f64, f64)> = Vec::new();
            for (i, v) in vals.iter().enumerate() {
                if i >= hg7.centers.len() {
                    break;
                }
                if let Some(t) = v {
                    let x = hg7.centers[i];
                    let y = if high {
                        hg7.map_y_high(*t)
                    } else {
                        hg7.map_y_low(*t)
                    };
                    cur.push((x, y));
                } else if !cur.is_empty() {
                    segs.push(std::mem::take(&mut cur));
                }
            }
            if !cur.is_empty() {
                segs.push(cur);
            }
            draw_curve_with_glow(cr, &segs, col, u, glow_p);
        }
        draw_day7_point_icons(cr, &hg7, &pal, st);
        // 上折线（最高温）上方显示温度，下折线（最低温）下方显示温度
        for (i, d) in w.daily.iter().take(7).enumerate() {
            if i >= hg7.centers.len() {
                break;
            }
            let cx = hg7.centers[i];
            if let Some(Some(t)) = hg7.highs.get(i) {
                let text = format!("{}°", d.tmax.trim());
                let y = hg7.map_y_high(*t);
                draw_in_box(
                    cr,
                    &text,
                    cx,
                    y - hg7.icon_size * 0.5 - hg7.label_gap - hg7.label_box_h,
                    hg7.label_box_h,
                    hg7.label_size,
                    high_label_color,
                    1.0,
                    pango::Weight::Normal,
                    num_font,
                    0.5,
                );
            }
            if let Some(Some(t)) = hg7.lows.get(i) {
                let text = format!("{}°", d.tmin.trim());
                let y = hg7.map_y_low(*t);
                draw_in_box(
                    cr,
                    &text,
                    cx,
                    y + hg7.icon_size * 0.5 + hg7.label_gap,
                    hg7.label_box_h,
                    hg7.label_size,
                    low_label_color,
                    1.0,
                    pango::Weight::Normal,
                    num_font,
                    0.5,
                );
            }
        }
    }

    // ---- 生肖（底部） ----
    let z_pad_top = 1.0 * u;
    let z_pad_x = 0.5 * u;
    let z_gap = 0.6 * u;
    let z_border = 0.15 * u;
    let z_font = 2.0 * u;
    let z_item_h = z_font * 1.2 + 2.0 * 0.5 * u + 2.0 * z_border;
    let z_w = width - 2.0 * z_pad_x;
    let z_col = (z_w - 5.0 * z_gap) / 6.0;
    let names = crate::calendar::ZODIAC;
    for (i, zodiac) in names.iter().enumerate() {
        let r = i / 6;
        let c = i % 6;
        let ix = x0 + z_pad_x + c as f64 * (z_col + z_gap);
        let iy = zo_y + z_pad_top + r as f64 * (z_item_h + z_gap);
        let on = i == st.month.zodiac_current;
        round_rect(cr, ix, iy, z_col, z_item_h, 0.6 * u);
        if pal.cyber {
            if on {
                draw_rect_glow(
                    cr,
                    ix,
                    iy,
                    z_col,
                    z_item_h,
                    0.6 * u,
                    pal.t.zodiac_active_glow,
                    u * 0.35 * glow_k(st),
                );
                set_rgba(cr, pal.t.zodiac_active_bg, 1.0);
                cr.fill_preserve().ok();
                set(cr, pal.t.zodiac_active_border.rgb(), 1.0);
            } else {
                set_rgba(cr, pal.t.zodiac_bg, 1.0);
                cr.fill_preserve().ok();
                set_rgba(cr, pal.t.zodiac_border, 1.0);
            }
        } else {
            set(cr, WHITE, 0.25);
        }
        cr.set_line_width(z_border);
        cr.stroke().ok();
        let color = if on {
            pal.t.text_primary.rgb()
        } else {
            pal.t.text_secondary.rgb()
        };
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

    // ---- 12 小时走势（交换后位于天气卡与 7 日预报之间） ----
    let h24_clip_top = hourly_band_top(g);
    let h24_clip_h = (day7_y - h24_clip_top).max(0.0);
    cr.save().ok();
    cr.rectangle(x0, h24_clip_top, width, h24_clip_h);
    cr.clip();
    if let Some(hg) = hourly_geom(g, st) {
        let pts = hourly_points(&hg, w);
        // 顶部温度值：固定一行贴顶（留边距），不再跟着节点浮动
        for (j, h) in w.hourly.iter().enumerate() {
            let cx = hg.start_x + j as f64 * hg.col_w + hg.col_w / 2.0;
            let text = format!("{}°", h.temp);
            draw_in_box(
                cr,
                &text,
                cx,
                hg.temp_y,
                hg.temp_h,
                hg.temp_size,
                hourly_temp_color(&pal, j),
                1.0,
                pango::Weight::Normal,
                num_font,
                0.5,
            );
        }
        // 静态主题折线（模糊柔光）+ 节点天气图标（随静态场景缓存一次绘制）
        draw_curve_with_glow(
            cr,
            std::slice::from_ref(&pts),
            pal.t.curve_high.rgb(),
            u,
            curve_glow_params(st, u),
        );
        draw_hourly_point_icons(cr, &hg, &pts, w, &pal, st);
        // 底部：小时 + 天气文字（图标已上移到折线节点），贴底留边距。
        // 连续相同的天气只显示第一列（阴、阴、阴 → 阴、空、空），切换时才显示下一段。
        let mut last_desc = String::new();
        let mut desc_run = 0usize;
        for (j, h) in w.hourly.iter().enumerate() {
            let col_x = hg.start_x + j as f64 * hg.col_w;
            let cx = col_x + hg.col_w / 2.0;
            cr.save().ok();
            cr.rectangle(col_x, hg.hour_y, hg.col_w, hg.hour_h + 0.08 * u + hg.desc_h);
            cr.clip();
            draw_in_box(
                cr,
                &h.hour,
                cx,
                hg.hour_y,
                hg.hour_h,
                hg.hour_size,
                hourly_hour_color(&pal, j),
                1.0,
                pango::Weight::Normal,
                num_font,
                0.5,
            );
            if last_desc != h.text {
                // 底部天气文字按显示出的天气段交替着色：紫/金（经典主题紫/蓝），
                // 空白列不占色序，始终不同于顶部温度与小时标签的颜色
                let desc_color = if pal.cyber {
                    if desc_run.is_multiple_of(2) {
                        pal.select
                    } else {
                        (1.0, 0.72, 0.25)
                    }
                } else if desc_run.is_multiple_of(2) {
                    pal.select
                } else {
                    pal.accent
                };
                // 放大后的 4 字以上长天气（如「雷阵雨伴有冰雹」）按列宽缩到放得下，
                // 常规 1~3 字保持放大字号
                let max_desc_w = hg.col_w - 0.30 * u;
                let (tw, _) = text_size(cr, &h.text, hg.desc_size, pango::Weight::Normal, UI_FONT);
                let desc_size = if tw > max_desc_w && tw > 0.0 {
                    hg.desc_size * max_desc_w / tw
                } else {
                    hg.desc_size
                };
                draw_in_box(
                    cr,
                    &h.text,
                    cx,
                    hg.desc_y,
                    hg.desc_h,
                    desc_size,
                    desc_color,
                    1.0,
                    pango::Weight::Normal,
                    UI_FONT,
                    0.5,
                );
                desc_run += 1;
                last_desc = h.text.clone();
            }
            cr.restore().ok();
        }
    }
    cr.restore().ok();
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_colons_alternate_by_second() {
        assert!(super::clock_colons_visible("12:34:00"));
        assert!(!super::clock_colons_visible("12:34:01"));
        assert!(super::clock_colons_visible("12:34:02"));
        assert!(!super::clock_colons_visible("12:34:03"));
    }

    #[test]
    fn blur_argb_is_symmetric_and_preserves_energy_away_from_edges() {
        let mut s = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 64, 64).unwrap();
        let stride = s.stride() as usize;
        {
            let mut d = s.data().unwrap();
            for y in 29..36 {
                for x in 29..36 {
                    let off = y * stride + x * 4;
                    d[off..off + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        s.mark_dirty();
        super::blur_argb_premul(&mut s, 3);
        let (p_c, p_1, p_2, l34, l30, l32x34, l32x30, sum) = {
            let d = s.data().unwrap();
            let px = |x: usize, y: usize| d[y * stride + x * 4 + 3];
            let sum: u32 = (0..64)
                .flat_map(|y| (0..64).map(move |x| (x, y)))
                .map(|(x, y)| px(x, y) as u32)
                .sum();
            (
                px(32, 32),
                px(33, 32),
                px(41, 32),
                px(34, 32),
                px(30, 32),
                px(32, 34),
                px(32, 30),
                sum,
            )
        };
        assert!(p_c > p_2 && p_1 > p_2, "{p_c} {p_1} {p_2}");
        assert_eq!(l34, l30);
        assert_eq!(l32x34, l32x30);
        let expect = 255.0 * 49.0;
        assert!(
            (sum as f64 - expect).abs() / expect < 0.1,
            "unexpected energy: {sum}"
        );
    }
}
