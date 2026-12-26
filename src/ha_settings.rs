//! 智能家居设置窗口：右上角温湿度计选择 + 拖动摆放布局 + 显示/隐藏
use crate::config::HaCfg;
use crate::ha::{self, Layout, TileKind};
use crate::ha_api::{self, HaDevice, HaEntity};
use crate::render::{draw_in_box, round_rect, set, text_size, UI_FONT};
use gtk::glib;
use gtk::prelude::*;
use gtk::{cairo, pango};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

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
.lp-error { color: #ff7a8a; font-size: 90%; }
.lp-window checkbutton, .lp-window checkbutton label { color: #e6eaf2; }
.lp-window combobox button { min-width: 200px; }
.lp-window entry { min-width: 160px; }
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

#[derive(Clone, Copy, Debug)]
struct ERect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl ERect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

struct EGeom {
    grid_x: f64,
    grid_w: f64,
    col_w: f64,
    row_h: f64,
    gap: f64,
    label_h: f64,
    page_gap: f64,
    block_h: f64,
    start_y: f64,
    pages: usize,
}
impl EGeom {
    fn page_label_y(&self, page: usize) -> f64 {
        self.start_y + page as f64 * (self.block_h + self.page_gap)
    }
    fn grid_y(&self, page: usize) -> f64 {
        self.page_label_y(page) + self.label_h
    }
    fn tile_rect(&self, page: usize, col: usize, row: usize, cols: usize, rows: usize) -> ERect {
        ERect {
            x: self.grid_x + col as f64 * (self.col_w + self.gap),
            y: self.grid_y(page) + row as f64 * (self.row_h + self.gap),
            w: cols as f64 * self.col_w + (cols.saturating_sub(1)) as f64 * self.gap,
            h: rows as f64 * self.row_h + (rows.saturating_sub(1)) as f64 * self.gap,
        }
    }
}

fn editor_geom(w: f64, h: f64, pages: usize) -> EGeom {
    let margin = 10.0;
    let label_h = 18.0;
    let page_gap = 12.0;
    let gap = 4.0;
    let pages = pages.max(1);
    let max_w = (w - 2.0 * margin).max(120.0);
    let max_h = (h
        - 2.0 * margin
        - pages as f64 * label_h
        - (pages.saturating_sub(1)) as f64 * page_gap
        - pages as f64 * gap)
        .max(40.0);
    let max_row_h = max_h / (pages as f64 * ha::GRID_ROWS as f64);
    let col_w_by_w = (max_w - (ha::GRID_COLS - 1) as f64 * gap) / ha::GRID_COLS as f64;
    let col_w = col_w_by_w.min(max_row_h / 1.02).max(8.0);
    let row_h = col_w * 1.02;
    let grid_w = ha::GRID_COLS as f64 * col_w + (ha::GRID_COLS - 1) as f64 * gap;
    let grid_h = ha::GRID_ROWS as f64 * row_h + (ha::GRID_ROWS - 1) as f64 * gap;
    let block_h = label_h + grid_h;
    let total_h = pages as f64 * block_h + (pages.saturating_sub(1)) as f64 * page_gap;
    let start_x = margin + ((w - 2.0 * margin - grid_w) / 2.0).max(0.0);
    let start_y = margin + ((h - 2.0 * margin - total_h) / 2.0).max(0.0);
    EGeom {
        grid_x: start_x,
        grid_w,
        col_w,
        row_h,
        gap,
        label_h,
        page_gap,
        block_h,
        start_y,
        pages,
    }
}

fn kind_color(kind: TileKind) -> (f64, f64, f64) {
    match kind {
        TileKind::Ac => (0.0, 0.93, 1.0),
        TileKind::Humidifier => (1.0, 0.25, 0.8),
        TileKind::Sensor => (0.35, 0.92, 0.62),
        TileKind::Socket => (0.25, 0.78, 1.0),
        TileKind::Scene => (0.72, 0.5, 1.0),
        TileKind::Tv => (0.62, 0.55, 1.0),
        TileKind::Speaker => (1.0, 0.72, 0.25),
        TileKind::Camera => (0.35, 0.82, 1.0),
    }
}

fn fit_font(cr: &cairo::Context, text: &str, size: f64, max_w: f64, weight: pango::Weight) -> f64 {
    let (tw, _) = text_size(cr, text, size, weight, UI_FONT);
    if tw > max_w && tw > 0.0 {
        size * max_w / tw
    } else {
        size
    }
}

fn tile_rect(g: &EGeom, tile: &ha::Tile) -> ERect {
    let (sw, sh) = tile.span();
    g.tile_rect(tile.page, tile.col, tile.row, sw, sh)
}

fn draw_grid(cr: &cairo::Context, g: &EGeom, ed: &Editor, now: Instant) {
    for page in 0..g.pages {
        let ly = g.page_label_y(page);
        draw_in_box(
            cr,
            &format!("第 {} 页", page + 1),
            g.grid_x,
            ly,
            g.label_h,
            12.0,
            (0.78, 0.84, 0.92),
            0.92,
            pango::Weight::Semibold,
            UI_FONT,
            0.0,
        );
        draw_in_box(
            cr,
            "拖动卡片摆放 · 其他卡片让位预览 · 拖回原位取消",
            g.grid_x + g.grid_w,
            ly,
            g.label_h,
            10.0,
            (0.62, 0.68, 0.78),
            0.55,
            pango::Weight::Normal,
            UI_FONT,
            1.0,
        );
        let gy = g.grid_y(page);
        let gh = ha::GRID_ROWS as f64 * g.row_h + (ha::GRID_ROWS - 1) as f64 * g.gap;
        round_rect(cr, g.grid_x, gy, g.grid_w, gh, 8.0);
        set(cr, (1.0, 1.0, 1.0), 0.045);
        cr.fill().ok();
        round_rect(cr, g.grid_x + 0.5, gy + 0.5, g.grid_w - 1.0, gh - 1.0, 8.0);
        set(cr, (1.0, 1.0, 1.0), 0.14);
        cr.set_line_width(1.0);
        cr.stroke().ok();
        set(cr, (1.0, 1.0, 1.0), 0.06);
        cr.set_line_width(0.8);
        for c in 1..ha::GRID_COLS {
            let x = g.grid_x + c as f64 * (g.col_w + g.gap) - g.gap * 0.5;
            cr.move_to(x, gy + 2.0);
            cr.line_to(x, gy + gh - 2.0);
        }
        for r in 1..ha::GRID_ROWS {
            let y = gy + r as f64 * (g.row_h + g.gap) - g.gap * 0.5;
            cr.move_to(g.grid_x + 2.0, y);
            cr.line_to(g.grid_x + g.grid_w - 2.0, y);
        }
        cr.stroke().ok();
    }
    // 非拖动卡片：按当前预览布局绘制，并带位移退避动画
    for (i, tile) in ed.preview.tiles.iter().enumerate() {
        if ed.drag.as_ref().is_some_and(|d| d.idx == i) {
            continue;
        }
        let rect = ed.visual_rect(i, g, now);
        draw_tile(cr, rect, tile, 1.0, false, false);
    }
    if let Some(d) = &ed.drag {
        let color = if d.valid {
            (0.0, 0.93, 1.0)
        } else {
            (1.0, 0.3, 0.35)
        };
        round_rect(
            cr,
            d.target_rect.x,
            d.target_rect.y,
            d.target_rect.w,
            d.target_rect.h,
            7.0,
        );
        set(cr, color, 0.08);
        cr.fill_preserve().ok();
        set(cr, color, 0.9);
        cr.set_line_width(2.0);
        cr.stroke().ok();
        let tile = &ed.layout.tiles[d.idx];
        let (sw, sh) = tile.span();
        let rw = sw as f64 * g.col_w + (sw.saturating_sub(1)) as f64 * g.gap;
        let rh = sh as f64 * g.row_h + (sh.saturating_sub(1)) as f64 * g.gap;
        let raw = ERect {
            x: d.raw_x,
            y: d.raw_y,
            w: rw,
            h: rh,
        };
        draw_tile(cr, raw, tile, 0.92, !d.valid, true);
    }
}

fn draw_tile(
    cr: &cairo::Context,
    r: ERect,
    tile: &ha::Tile,
    alpha: f64,
    invalid: bool,
    dragging: bool,
) {
    let color = if invalid {
        (1.0, 0.3, 0.35)
    } else {
        kind_color(tile.kind)
    };
    let hidden = !tile.visible;
    let base_a = if hidden { 0.35 } else { 1.0 } * alpha;
    round_rect(cr, r.x, r.y, r.w, r.h, 7.0);
    set(cr, color, 0.13 * base_a);
    cr.fill_preserve().ok();
    round_rect(cr, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 7.0);
    if dragging || invalid {
        set(cr, color, 0.95);
        cr.set_line_width(2.0);
    } else {
        set(cr, color, if hidden { 0.28 } else { 0.62 } * base_a);
        cr.set_line_width(1.2);
    }
    cr.stroke().ok();
    if hidden && !dragging {
        cr.save().ok();
        round_rect(cr, r.x, r.y, r.w, r.h, 7.0);
        cr.clip();
        set(cr, (1.0, 1.0, 1.0), 0.06);
        cr.set_line_width(2.0);
        cr.move_to(r.x, r.y + r.h);
        cr.line_to(r.x + r.w, r.y);
        cr.stroke().ok();
        cr.restore().ok();
    }
    let max_w = (r.w - 8.0).max(4.0);
    let pad = 5.0;
    let big = r.w >= 100.0 && r.h >= 55.0;
    let title_size = fit_font(
        cr,
        &tile.label,
        if big { 13.0 } else { 10.0 },
        max_w,
        pango::Weight::Semibold,
    );
    draw_in_box(
        cr,
        &tile.label,
        r.x + r.w / 2.0,
        r.y + if big { 8.0 } else { 2.0 },
        r.h - if big { 16.0 } else { 4.0 },
        title_size,
        (0.92, 0.95, 1.0),
        if hidden { 0.42 } else { 0.96 } * alpha,
        pango::Weight::Semibold,
        UI_FONT,
        0.5,
    );
    if big {
        draw_in_box(
            cr,
            tile.kind.title(),
            r.x + pad,
            r.y + 3.0,
            16.0,
            9.0,
            color,
            0.8 * base_a,
            pango::Weight::Normal,
            UI_FONT,
            0.0,
        );
    }
    if hidden && r.h > 30.0 {
        draw_in_box(
            cr,
            "隐藏",
            r.x + r.w - pad,
            r.y + r.h - 18.0,
            15.0,
            9.0,
            (1.0, 0.75, 0.35),
            0.78 * alpha,
            pango::Weight::Normal,
            UI_FONT,
            1.0,
        );
    }
}

struct Drag {
    idx: usize,
    grab_dx: f64,
    grab_dy: f64,
    raw_x: f64,
    raw_y: f64,
    target: (usize, usize, usize),
    target_rect: ERect,
    valid: bool,
}

struct Editor {
    /// 已提交布局（拖动预览不改这里）
    layout: Layout,
    /// 当前显示布局：拖动中为“让位”后的最终预览
    preview: Layout,
    drag: Option<Drag>,
    anim_from: Vec<Option<ERect>>,
    anim_start: Instant,
    anim_ms: f64,
}

fn rect_lerp(a: ERect, b: ERect, t: f64) -> ERect {
    ERect {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        w: a.w + (b.w - a.w) * t,
        h: a.h + (b.h - a.h) * t,
    }
}

fn rect_dist(a: ERect, b: ERect) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs()
}

impl Editor {
    fn visual_rect(&self, i: usize, g: &EGeom, now: Instant) -> ERect {
        let target = tile_rect(g, &self.preview.tiles[i]);
        if let Some(from) = self.anim_from.get(i).and_then(|x| *x) {
            let t = (now.duration_since(self.anim_start).as_secs_f64() * 1000.0 / self.anim_ms)
                .clamp(0.0, 1.0);
            if t < 1.0 {
                let e = 1.0 - (1.0 - t).powi(3);
                return rect_lerp(from, target, e);
            }
        }
        target
    }

    fn needs_frame(&self, now: Instant) -> bool {
        self.anim_from.iter().any(|x| x.is_some())
            && now.duration_since(self.anim_start).as_millis() < self.anim_ms as u128 + 40
    }

    fn set_preview(&mut self, g: &EGeom, new: Layout, now: Instant) {
        if self.preview == new {
            return;
        }
        let len = self.preview.tiles.len();
        let drag_idx = self.drag.as_ref().map(|d| d.idx);
        let current: Vec<ERect> = (0..len).map(|i| self.visual_rect(i, g, now)).collect();
        let mut from = vec![None; len];
        for (i, val) in from.iter_mut().enumerate() {
            if Some(i) == drag_idx {
                continue;
            }
            let target = tile_rect(g, &new.tiles[i]);
            if rect_dist(current[i], target) > 0.2 {
                *val = Some(current[i]);
            }
        }
        self.preview = new;
        self.anim_from = from;
        self.anim_start = now;
        self.anim_ms = 150.0;
    }
}

/// 拖动到目标格后计算预览布局：目标格上的卡片退避到最近空位（同页优先，其次其他页）
fn layout_with_move(base: &Layout, idx: usize, target: (usize, usize, usize)) -> Option<Layout> {
    let tile = &base.tiles[idx];
    let (sw, sh) = tile.span();
    if target.0 >= base.pages || target.1 + sw > ha::GRID_COLS || target.2 + sh > ha::GRID_ROWS {
        return None;
    }
    let mut out = base.clone();
    out.tiles[idx].page = target.0;
    out.tiles[idx].col = target.1;
    out.tiles[idx].row = target.2;

    // 目标矩形覆盖到的其他卡片
    let mut displaced: Vec<usize> = Vec::new();
    for (j, o) in base.tiles.iter().enumerate() {
        if j == idx || o.page != target.0 {
            continue;
        }
        let (ow, oh) = o.span();
        let overlap = target.1 < o.col + ow
            && target.1 + sw > o.col
            && target.2 < o.row + oh
            && target.2 + sh > o.row;
        if overlap {
            displaced.push(j);
        }
    }
    // 面积大的先安顿，便于小卡片填缝
    displaced.sort_by_key(|&j| {
        let (w, h) = base.tiles[j].span();
        std::cmp::Reverse(w * h)
    });

    // 当前已占位（不含拖动卡和被退避卡）
    let mut placed: Vec<(usize, usize, usize, usize, usize)> = Vec::with_capacity(base.tiles.len());
    for (j, o) in base.tiles.iter().enumerate() {
        if j == idx || displaced.contains(&j) {
            continue;
        }
        let (ow, oh) = o.span();
        placed.push((o.page, o.col, o.row, ow, oh));
    }
    placed.push((target.0, target.1, target.2, sw, sh));

    for j in displaced {
        let (dw, dh) = base.tiles[j].span();
        let old = &base.tiles[j];
        let mut best: Option<(f64, (usize, usize, usize))> = None;
        for p in 0..base.pages {
            for row in 0..=(ha::GRID_ROWS - dh) {
                for col in 0..=(ha::GRID_COLS - dw) {
                    let overlap = placed.iter().any(|&(pp, pc, pr, pw, ph)| {
                        p == pp && col < pc + pw && col + dw > pc && row < pr + ph && row + dh > pr
                    });
                    if overlap {
                        continue;
                    }
                    let score = (p as f64 - old.page as f64).abs() * 10000.0
                        + ((col as f64 - old.col as f64).abs()
                            + (row as f64 - old.row as f64).abs())
                            * 10.0
                        + (p as f64 - target.0 as f64).abs();
                    if best.as_ref().is_none_or(|(s, _)| score < *s) {
                        best = Some((score, (p, col, row)));
                    }
                }
            }
        }
        let (_, (p, col, row)) = best?;
        out.tiles[j].page = p;
        out.tiles[j].col = col;
        out.tiles[j].row = row;
        placed.push((p, col, row, dw, dh));
    }
    out.validate().ok()?;
    Some(out)
}

fn drop_target(
    g: &EGeom,
    layout: &Layout,
    idx: usize,
    desired_x: f64,
    desired_y: f64,
) -> ((usize, usize, usize), ERect) {
    let tile = &layout.tiles[idx];
    let (sw, sh) = tile.span();
    let mut best: Option<(f64, (usize, usize, usize), ERect)> = None;
    for p in 0..g.pages {
        let gy = g.grid_y(p);
        // 按卡片左上角吸附，避免宽/高卡片因尺寸产生偏移
        let col_f = ((desired_x - g.grid_x) / (g.col_w + g.gap))
            .round()
            .clamp(0.0, (ha::GRID_COLS - sw) as f64);
        let row_f = ((desired_y - gy) / (g.row_h + g.gap))
            .round()
            .clamp(0.0, (ha::GRID_ROWS - sh) as f64);
        let col = col_f as usize;
        let row = row_f as usize;
        let rect = g.tile_rect(p, col, row, sw, sh);
        let dist = (desired_x - rect.x).powi(2) + (desired_y - rect.y).powi(2);
        if best.as_ref().is_none_or(|(d, _, _)| dist < *d) {
            best = Some((dist, (p, col, row), rect));
        }
    }
    let (_, target, rect) = best.expect("pages >= 1");
    (target, rect)
}

fn candidate_domains(kind: TileKind) -> &'static [&'static str] {
    match kind {
        TileKind::Ac => &["climate"],
        TileKind::Humidifier => &["humidifier", "fan", "switch"],
        TileKind::Sensor => &["sensor"],
        TileKind::Socket => &["switch"],
        TileKind::Scene => &["scene", "script"],
        TileKind::Tv | TileKind::Speaker => &["media_player"],
        TileKind::Camera => &["camera"],
    }
}

fn binding_from_combo(combo: &gtk::ComboBoxText) -> Option<String> {
    let text = combo.active_text()?;
    let text = text.trim();
    if text.is_empty() || text == "-- 不绑定 --" {
        return None;
    }
    let id = text.rsplit(" · ").next().unwrap_or(text).trim();
    if id.is_empty() || id == "-- 不绑定 --" {
        None
    } else {
        Some(id.to_string())
    }
}

fn combo_bindings(
    bindings: &[(String, TileKind, gtk::ComboBoxText)],
) -> Vec<(String, Option<String>)> {
    bindings
        .iter()
        .map(|(id, _, combo)| (id.clone(), binding_from_combo(combo)))
        .collect()
}

fn populate_bindings(
    bindings: &[(String, TileKind, gtk::ComboBoxText)],
    values: &[(String, Option<String>)],
    entities: &[HaEntity],
) {
    for (tile_id, kind, combo) in bindings {
        let desired = values
            .iter()
            .find(|(id, _)| id == tile_id)
            .and_then(|(_, v)| v.clone());
        combo.remove_all();
        combo.append(Some(""), "-- 不绑定 --");
        let domains = candidate_domains(*kind);
        let mut present = false;
        if let Some(id) = desired.as_deref() {
            if domains.iter().any(|d| id.starts_with(&format!("{d}."))) {
                present = entities.iter().any(|e| e.entity_id == id);
            }
        }
        for e in entities.iter().filter(|e| domains.contains(&e.domain())) {
            let label = if e.name == e.entity_id {
                e.entity_id.clone()
            } else {
                format!("{} · {}", e.name, e.entity_id)
            };
            combo.append(Some(&e.entity_id), &label);
        }
        if let Some(id) = desired.as_deref() {
            if !present {
                combo.append(Some(id), id);
            }
            if !combo.set_active_id(Some(id)) {
                combo.set_active(Some(0));
            }
        } else {
            combo.set_active_id(Some(""));
        }
    }
}

fn populate_sensor_combo(combo: &gtk::ComboBoxText, layout: &Layout) {
    combo.remove_all();
    combo.append(Some("__none__"), "-- 不使用 --");
    for t in layout.tiles.iter().filter(|t| t.kind == TileKind::Sensor) {
        combo.append(Some(&t.id), &format!("{} ({})", t.label, t.id));
    }
    if let Some(id) = layout.sensor_id.as_deref() {
        if !combo.set_active_id(Some(id)) {
            combo.set_active_id(Some("__none__"));
        }
    } else {
        combo.set_active_id(Some("__none__"));
    }
}

/// 将布局替换为按 HA 设备生成的卡片（每个设备只取一个主控实体）
fn regenerate_layout_from_devices(layout: &mut Layout, devices: &[HaDevice]) -> usize {
    let mut fresh = Layout {
        pages: 3,
        sensor_id: None,
        tiles: Vec::new(),
    };
    let mut added = 0usize;
    for dev in devices {
        let Some(kind) = ha_api::entity_kind(&dev.primary) else {
            continue;
        };
        if fresh
            .add_entity_tile_with_extra(
                &dev.primary.entity_id,
                kind,
                &dev.name,
                &dev.extra_entity_ids,
            )
            .is_ok()
        {
            added += 1;
        }
    }
    if added > 0 {
        if fresh.sensor_id.is_none() {
            fresh.sensor_id = fresh
                .tiles
                .iter()
                .find(|t| t.kind == TileKind::Sensor)
                .map(|t| t.id.clone());
        }
        *layout = fresh;
    }
    added
}

type RebuildHolder = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

#[derive(Clone)]
pub struct HaSettingsUi {
    win: gtk::Window,
    state: Rc<RefCell<Editor>>,
    combo: gtk::ComboBoxText,
    ha_url: gtk::Entry,
    ha_token: gtk::Entry,
    ha_status: gtk::Label,
    rebuild: Rc<dyn Fn()>,
    refresh: Rc<dyn Fn(bool)>,
    error: gtk::Label,
    area: gtk::DrawingArea,
}

impl HaSettingsUi {
    pub fn new<FS, FC>(on_save: FS, on_close: FC) -> Self
    where
        FS: Fn(Layout, HaCfg) + 'static,
        FC: Fn() + Clone + 'static,
    {
        install_css();
        let default = Layout::default();
        let state = Rc::new(RefCell::new(Editor {
            layout: default.clone(),
            preview: default.clone(),
            drag: None,
            anim_from: vec![None; default.tiles.len()],
            anim_start: Instant::now(),
            anim_ms: 150.0,
        }));

        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title("Life Dashboard · 智能家居设置");
        win.set_resizable(true);
        win.set_default_size(1080, 760);
        win.set_size_request(980, 620);
        win.set_position(gtk::WindowPosition::Center);
        win.set_keep_above(true);
        win.style_context().add_class("lp-window");

        let outer = gtk::Box::new(gtk::Orientation::Vertical, 12);
        outer.set_border_width(12);
        outer.style_context().add_class("lp-window");

        let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        card.style_context().add_class("lp-card");
        card.set_vexpand(true);

        let title = gtk::Label::new(Some("智能家居设置"));
        title.set_xalign(0.0);
        title.style_context().add_class("lp-title");
        card.add(&title);

        let hint = gtk::Label::new(Some(
            "左侧设备来自 Home Assistant 设备注册表：每台设备只生成一个主控卡片；在 HA 改了名称或增删设备后，点「更新设备信息」刷新整个设备列表。勾选加入/显示，移除删除卡片；拖动右侧卡片调整位置。",
        ));
        hint.set_xalign(0.0);
        hint.set_line_wrap(true);
        hint.set_max_width_chars(76);
        hint.style_context().add_class("lp-hint");
        card.add(&hint);

        // Home Assistant 连接配置
        let ha_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let ha_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let url_lbl = gtk::Label::new(Some("HA 地址"));
        url_lbl.style_context().add_class("lp-label");
        let ha_url = gtk::Entry::new();
        ha_url.set_placeholder_text(Some("http://homeassistant.local:8123"));
        ha_url.set_hexpand(true);
        let token_lbl = gtk::Label::new(Some("令牌"));
        token_lbl.style_context().add_class("lp-label");
        let ha_token = gtk::Entry::new();
        ha_token.set_visibility(false);
        ha_token.set_placeholder_text(Some("长期访问令牌"));
        ha_token.set_width_chars(18);
        let test_btn = gtk::Button::with_label("测试连接并拉取实体");
        ha_row.add(&url_lbl);
        ha_row.add(&ha_url);
        ha_row.add(&token_lbl);
        ha_row.add(&ha_token);
        ha_row.add(&test_btn);
        ha_box.add(&ha_row);
        let ha_status = gtk::Label::new(Some(
            "留空地址或令牌则关闭 HA；状态实时订阅，空调/加湿器/插座主开关会下发控制。",
        ));
        ha_status.set_xalign(0.0);
        ha_status.set_line_wrap(true);
        ha_status.style_context().add_class("lp-hint");
        ha_box.add(&ha_status);
        card.add(&ha_box);

        // 右上角温湿度计选择（随传感器卡片动态增删刷新）
        let sensor_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let sensor_lbl = gtk::Label::new(Some("右上角温湿度计"));
        sensor_lbl.style_context().add_class("lp-label");
        let combo = gtk::ComboBoxText::new();
        sensor_row.add(&sensor_lbl);
        sensor_row.add(&combo);
        card.add(&sensor_row);

        // 左：动态设备列表（按当前布局卡片生成，可增删）；右：可拖动布局画布
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        body.set_vexpand(true);
        let area = gtk::DrawingArea::new();

        let left_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let list_header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let list_title = gtk::Label::new(Some("设备列表"));
        list_title.set_xalign(0.0);
        list_title.set_hexpand(true);
        list_title.style_context().add_class("lp-label");
        let update_btn = gtk::Button::with_label("更新设备信息");
        update_btn.set_tooltip_text(Some("重新拉取 Home Assistant 设备注册表并同步所有卡片"));
        list_header.add(&list_title);
        list_header.add(&update_btn);
        left_box.add(&list_header);
        let list_scroll =
            gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        list_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        list_scroll.set_size_request(270, 380);
        let list_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        list_box.set_border_width(4);
        list_scroll.add(&list_box);
        left_box.add(&list_scroll);
        body.add(&left_box);

        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_size_request(620, 380);
        area.add_events(
            gtk::gdk::EventMask::BUTTON_PRESS_MASK
                | gtk::gdk::EventMask::BUTTON1_MOTION_MASK
                | gtk::gdk::EventMask::BUTTON_RELEASE_MASK,
        );
        {
            let state = state.clone();
            area.connect_draw(move |area, cr| {
                let alloc = area.allocation();
                let s = state.borrow();
                let geom = editor_geom(alloc.width() as f64, alloc.height() as f64, s.layout.pages);
                draw_grid(cr, &geom, &s, Instant::now());
                glib::Propagation::Proceed
            });
        }
        {
            // 退避/落位缓动动画的 60fps 定时重绘（没有动画时不重绘）
            let state = state.clone();
            let area_timer = area.clone();
            glib::timeout_add_local(Duration::from_millis(16), move || {
                if area_timer.is_mapped() && state.borrow().needs_frame(Instant::now()) {
                    area_timer.queue_draw();
                }
                glib::ControlFlow::Continue
            });
        }
        {
            let state = state.clone();
            let area2 = area.clone();
            area.connect_button_press_event(move |area, ev| {
                let (x, y) = ev.position();
                let alloc = area.allocation();
                let now = Instant::now();
                let mut s = state.borrow_mut();
                let geom = editor_geom(alloc.width() as f64, alloc.height() as f64, s.layout.pages);
                let mut hit = None;
                for i in (0..s.layout.tiles.len()).rev() {
                    let rect = s.visual_rect(i, &geom, now);
                    if rect.contains(x, y) {
                        hit = Some((i, rect));
                        break;
                    }
                }
                if let Some((idx, rect)) = hit {
                    let tile = s.layout.tiles[idx].clone();
                    let (sw, sh) = tile.span();
                    s.preview = s.layout.clone();
                    s.anim_from = vec![None; s.layout.tiles.len()];
                    s.anim_start = now;
                    s.drag = Some(Drag {
                        idx,
                        grab_dx: x - rect.x,
                        grab_dy: y - rect.y,
                        raw_x: rect.x,
                        raw_y: rect.y,
                        target: (tile.page, tile.col, tile.row),
                        target_rect: geom.tile_rect(tile.page, tile.col, tile.row, sw, sh),
                        valid: true,
                    });
                    drop(s);
                    area2.queue_draw();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let state = state.clone();
            let area2 = area.clone();
            area.connect_motion_notify_event(move |area, ev| {
                let (x, y) = ev.position();
                let alloc = area.allocation();
                let Some((idx, grab_dx, grab_dy)) = state
                    .borrow()
                    .drag
                    .as_ref()
                    .map(|d| (d.idx, d.grab_dx, d.grab_dy))
                else {
                    return glib::Propagation::Proceed;
                };
                let geom = editor_geom(
                    alloc.width() as f64,
                    alloc.height() as f64,
                    state.borrow().layout.pages,
                );
                let now = Instant::now();
                let desired_x = x - grab_dx;
                let desired_y = y - grab_dy;
                let mut s = state.borrow_mut();
                let (target, target_rect) =
                    drop_target(&geom, &s.layout, idx, desired_x, desired_y);
                let preview_opt = layout_with_move(&s.layout, idx, target);
                let valid = preview_opt.is_some();
                let new_preview = preview_opt.unwrap_or_else(|| s.layout.clone());
                s.set_preview(&geom, new_preview, now);
                if let Some(d) = s.drag.as_mut() {
                    d.raw_x = desired_x;
                    d.raw_y = desired_y;
                    d.target = target;
                    d.target_rect = target_rect;
                    d.valid = valid;
                }
                drop(s);
                area2.queue_draw();
                glib::Propagation::Stop
            });
        }
        {
            let state = state.clone();
            let area2 = area.clone();
            area.connect_button_release_event(move |area, _ev| {
                let alloc = area.allocation();
                let now = Instant::now();
                let geom = editor_geom(
                    alloc.width() as f64,
                    alloc.height() as f64,
                    state.borrow().layout.pages,
                );
                let mut s = state.borrow_mut();
                let Some(d) = s.drag.take() else {
                    return glib::Propagation::Proceed;
                };
                let len = s.layout.tiles.len();
                let current: Vec<ERect> = (0..len).map(|i| s.visual_rect(i, &geom, now)).collect();
                // 松手提交当前预览；若拖回原位/无效，预览本来就等于原布局（取消）
                s.layout = s.preview.clone();
                let mut from = vec![None; len];
                for i in 0..len {
                    let target = tile_rect(&geom, &s.layout.tiles[i]);
                    let cur = if i == d.idx {
                        ERect {
                            x: d.raw_x,
                            y: d.raw_y,
                            w: target.w,
                            h: target.h,
                        }
                    } else {
                        current[i]
                    };
                    if rect_dist(cur, target) > 0.2 {
                        from[i] = Some(cur);
                    }
                }
                s.anim_from = from;
                s.anim_start = now;
                s.anim_ms = 160.0;
                drop(s);
                area2.queue_draw();
                glib::Propagation::Stop
            });
        }
        let entities: Rc<RefCell<Vec<HaEntity>>> = Rc::new(RefCell::new(Vec::new()));
        let devices: Rc<RefCell<Vec<HaDevice>>> = Rc::new(RefCell::new(Vec::new()));
        let bindings_rc: Rc<RefCell<Vec<(String, TileKind, gtk::ComboBoxText)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let error = gtk::Label::new(Some(""));
        error.set_xalign(0.0);
        error.style_context().add_class("lp-error");

        let rebuild_holder: RebuildHolder = Rc::new(RefCell::new(None));
        let rebuild: Rc<dyn Fn()> = {
            let state = state.clone();
            let list_box = list_box.clone();
            let bindings_rc = bindings_rc.clone();
            let entities = entities.clone();
            let devices = devices.clone();
            let area = area.clone();
            let sensor_combo = combo.clone();
            let error = error.clone();
            let holder = rebuild_holder.clone();
            let f: Rc<dyn Fn()> = Rc::new(move || {
                for child in list_box.children() {
                    list_box.remove(&child);
                }
                bindings_rc.borrow_mut().clear();
                let layout = state.borrow().layout.clone();
                let supported = devices.borrow().clone();

                if !supported.is_empty() {
                    let title = gtk::Label::new(Some(
                        "HA 设备（来自 API 设备列表 · 勾选加入/显示 · 移除删除卡片）",
                    ));
                    title.set_xalign(0.0);
                    title.set_line_wrap(true);
                    title.style_context().add_class("lp-label");
                    list_box.add(&title);

                    for dev in &supported {
                        let Some(kind) = ha_api::entity_kind(&dev.primary) else {
                            continue;
                        };
                        let eid = dev.primary.entity_id.clone();
                        let name = dev.name.clone();
                        let tile_idx = layout
                            .tiles
                            .iter()
                            .position(|t| t.entity_id.as_deref() == Some(eid.as_str()));
                        let tile = tile_idx.and_then(|i| layout.tiles.get(i));
                        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
                        let top = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                        let cb =
                            gtk::CheckButton::with_label(&format!("{} · {}", kind.title(), name));
                        cb.set_active(tile.is_some_and(|t| t.visible));
                        cb.set_hexpand(true);
                        let del = gtk::Button::with_label("移除");
                        del.set_sensitive(tile.is_some());
                        top.add(&cb);
                        top.add(&del);
                        {
                            let state = state.clone();
                            let area = area.clone();
                            let sensor_combo = sensor_combo.clone();
                            let error = error.clone();
                            let del2 = del.clone();
                            let eid_cb = eid.clone();
                            let name_cb = name.clone();
                            let extra_cb = dev.extra_entity_ids.clone();
                            let syncing = Rc::new(Cell::new(false));
                            cb.connect_toggled(move |c| {
                                if syncing.get() {
                                    return;
                                }
                                let checked = c.is_active();
                                let res = {
                                    let mut s = state.borrow_mut();
                                    let existing = s.layout.tiles.iter().position(|t| {
                                        t.entity_id.as_deref() == Some(eid_cb.as_str())
                                    });
                                    match existing {
                                        Some(i) => {
                                            s.layout.tiles[i].visible = checked;
                                            Ok(s.layout.clone())
                                        }
                                        None if checked => {
                                            match s.layout.add_entity_tile_with_extra(
                                                &eid_cb, kind, &name_cb, &extra_cb,
                                            ) {
                                                Ok(new_id) => {
                                                    if kind == TileKind::Sensor
                                                        && s.layout.sensor_id.is_none()
                                                    {
                                                        s.layout.sensor_id = Some(new_id);
                                                    }
                                                    Ok(s.layout.clone())
                                                }
                                                Err(err) => Err(err),
                                            }
                                        }
                                        None => Ok(s.layout.clone()),
                                    }
                                };
                                match res {
                                    Ok(layout_snapshot) => {
                                        {
                                            let mut s = state.borrow_mut();
                                            s.drag = None;
                                            s.preview = s.layout.clone();
                                            s.anim_from = vec![None; s.layout.tiles.len()];
                                            s.anim_start = Instant::now();
                                            populate_sensor_combo(&sensor_combo, &s.layout);
                                        }
                                        error.set_text("");
                                        if layout_snapshot.tiles.iter().any(|t| {
                                            t.entity_id.as_deref() == Some(eid_cb.as_str())
                                        }) {
                                            del2.set_sensitive(true);
                                        }
                                        area.queue_draw();
                                    }
                                    Err(err) => {
                                        error.set_text(&err);
                                        syncing.set(true);
                                        c.set_active(false);
                                        syncing.set(false);
                                    }
                                }
                            });
                        }
                        if let Some(ti) = tile_idx {
                            let tile_id = layout.tiles[ti].id.clone();
                            let state = state.clone();
                            let area = area.clone();
                            let sensor_combo = sensor_combo.clone();
                            let error = error.clone();
                            let holder = holder.clone();
                            del.connect_clicked(move |_| {
                                {
                                    let mut s = state.borrow_mut();
                                    s.layout.tiles.retain(|t| t.id != tile_id);
                                    if s.layout.sensor_id.as_deref() == Some(tile_id.as_str()) {
                                        s.layout.sensor_id = s
                                            .layout
                                            .tiles
                                            .iter()
                                            .find(|t| t.kind == TileKind::Sensor)
                                            .map(|t| t.id.clone());
                                    }
                                    s.drag = None;
                                    s.preview = s.layout.clone();
                                    s.anim_from = vec![None; s.layout.tiles.len()];
                                    s.anim_start = Instant::now();
                                    populate_sensor_combo(&sensor_combo, &s.layout);
                                }
                                error.set_text("");
                                if let Some(func) = holder.borrow().as_ref().cloned() {
                                    func();
                                }
                                area.queue_draw();
                            });
                        }
                        let hint_text = if dev.entity_count > 1 {
                            format!(
                                "{} · 设备内 {} 个受支持实体（仅建主控卡片）",
                                eid, dev.entity_count
                            )
                        } else {
                            eid.clone()
                        };
                        let hint = gtk::Label::new(Some(&hint_text));
                        hint.set_xalign(0.0);
                        hint.set_margin_start(20);
                        hint.style_context().add_class("lp-hint");
                        row.add(&top);
                        row.add(&hint);
                        list_box.add(&row);
                    }

                    // 布局里存在但不在当前 API 设备列表中的卡片（例如旧卡片或已离线设备）
                    let unmatched: Vec<ha::Tile> = layout
                        .tiles
                        .iter()
                        .filter(|t| {
                            let bound = t.entity_id.as_deref();
                            bound.is_none()
                                || !supported
                                    .iter()
                                    .any(|d| Some(d.primary.entity_id.as_str()) == bound)
                        })
                        .cloned()
                        .collect();
                    if !unmatched.is_empty() {
                        let sub = gtk::Label::new(Some(
                            "其他布局卡片（未出现在 API 实体列表中，可隐藏或删除）",
                        ));
                        sub.set_xalign(0.0);
                        sub.set_line_wrap(true);
                        sub.set_margin_top(8);
                        sub.style_context().add_class("lp-hint");
                        list_box.add(&sub);
                        for tile in &unmatched {
                            let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
                            let top = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                            let cb = gtk::CheckButton::with_label(&format!(
                                "{} · {}",
                                tile.kind.title(),
                                tile.label
                            ));
                            cb.set_active(tile.visible);
                            cb.set_hexpand(true);
                            let del = gtk::Button::with_label("删除");
                            top.add(&cb);
                            top.add(&del);
                            {
                                let state = state.clone();
                                let area = area.clone();
                                let id = tile.id.clone();
                                cb.connect_toggled(move |c| {
                                    {
                                        let mut s = state.borrow_mut();
                                        if let Some(t) =
                                            s.layout.tiles.iter_mut().find(|t| t.id == id)
                                        {
                                            t.visible = c.is_active();
                                            if s.drag.is_none() {
                                                s.preview = s.layout.clone();
                                            }
                                        }
                                    }
                                    area.queue_draw();
                                });
                            }
                            {
                                let state = state.clone();
                                let area = area.clone();
                                let sensor_combo = sensor_combo.clone();
                                let error = error.clone();
                                let holder = holder.clone();
                                let id = tile.id.clone();
                                del.connect_clicked(move |_| {
                                    {
                                        let mut s = state.borrow_mut();
                                        s.layout.tiles.retain(|t| t.id != id);
                                        if s.layout.sensor_id.as_deref() == Some(id.as_str()) {
                                            s.layout.sensor_id = s
                                                .layout
                                                .tiles
                                                .iter()
                                                .find(|t| t.kind == TileKind::Sensor)
                                                .map(|t| t.id.clone());
                                        }
                                        s.drag = None;
                                        s.preview = s.layout.clone();
                                        s.anim_from = vec![None; s.layout.tiles.len()];
                                        s.anim_start = Instant::now();
                                        populate_sensor_combo(&sensor_combo, &s.layout);
                                    }
                                    error.set_text("");
                                    if let Some(func) = holder.borrow().as_ref().cloned() {
                                        func();
                                    }
                                    area.queue_draw();
                                });
                            }
                            let hint = gtk::Label::new(Some(
                                tile.entity_id
                                    .as_deref()
                                    .unwrap_or("本地模拟（未绑定实体）"),
                            ));
                            hint.set_xalign(0.0);
                            hint.set_margin_start(20);
                            hint.style_context().add_class("lp-hint");
                            row.add(&top);
                            row.add(&hint);
                            list_box.add(&row);
                        }
                    }
                } else {
                    // 尚未拉取 HA 实体或未配置 HA：展示本地布局卡片（可手动绑定实体）
                    let title = gtk::Label::new(Some("设备（本地布局）"));
                    title.set_xalign(0.0);
                    title.style_context().add_class("lp-label");
                    list_box.add(&title);
                    if layout.tiles.is_empty() {
                        let empty =
                            gtk::Label::new(Some("当前没有设备；配置 HA 并拉取实体后勾选添加。"));
                        empty.set_xalign(0.0);
                        empty.set_line_wrap(true);
                        empty.style_context().add_class("lp-hint");
                        list_box.add(&empty);
                    }
                    for tile in &layout.tiles {
                        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
                        let top = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                        let cb = gtk::CheckButton::with_label(&format!(
                            "{} · {}",
                            tile.kind.title(),
                            tile.label
                        ));
                        cb.set_active(tile.visible);
                        cb.set_hexpand(true);
                        let del = gtk::Button::with_label("删除");
                        top.add(&cb);
                        top.add(&del);
                        {
                            let state = state.clone();
                            let area = area.clone();
                            let id = tile.id.clone();
                            cb.connect_toggled(move |c| {
                                {
                                    let mut s = state.borrow_mut();
                                    if let Some(t) = s.layout.tiles.iter_mut().find(|t| t.id == id)
                                    {
                                        t.visible = c.is_active();
                                        if s.drag.is_none() {
                                            s.preview = s.layout.clone();
                                        }
                                    }
                                }
                                area.queue_draw();
                            });
                        }
                        {
                            let state = state.clone();
                            let area = area.clone();
                            let sensor_combo = sensor_combo.clone();
                            let error = error.clone();
                            let holder = holder.clone();
                            let id = tile.id.clone();
                            del.connect_clicked(move |_| {
                                {
                                    let mut s = state.borrow_mut();
                                    s.layout.tiles.retain(|t| t.id != id);
                                    if s.layout.sensor_id.as_deref() == Some(id.as_str()) {
                                        s.layout.sensor_id = s
                                            .layout
                                            .tiles
                                            .iter()
                                            .find(|t| t.kind == TileKind::Sensor)
                                            .map(|t| t.id.clone());
                                    }
                                    s.drag = None;
                                    s.preview = s.layout.clone();
                                    s.anim_from = vec![None; s.layout.tiles.len()];
                                    s.anim_start = Instant::now();
                                    populate_sensor_combo(&sensor_combo, &s.layout);
                                }
                                error.set_text("");
                                if let Some(func) = holder.borrow().as_ref().cloned() {
                                    func();
                                }
                                area.queue_draw();
                            });
                        }
                        let bind_combo = gtk::ComboBoxText::with_entry();
                        bind_combo.set_tooltip_text(Some(
                            "选择或输入 Home Assistant entity_id（手动绑定）",
                        ));
                        bind_combo.set_margin_start(16);
                        {
                            let ents_b = entities.borrow();
                            populate_bindings(
                                &[(tile.id.clone(), tile.kind, bind_combo.clone())],
                                &[(tile.id.clone(), tile.entity_id.clone())],
                                &ents_b,
                            );
                        }
                        bindings_rc.borrow_mut().push((
                            tile.id.clone(),
                            tile.kind,
                            bind_combo.clone(),
                        ));
                        row.add(&top);
                        row.add(&bind_combo);
                        list_box.add(&row);
                    }
                }
                list_box.show_all();
            });
            *rebuild_holder.borrow_mut() = Some(f.clone());
            f
        };

        populate_sensor_combo(&combo, &default);
        rebuild();

        let refresh: Rc<dyn Fn(bool)> = {
            let state = state.clone();
            let bindings_rc = bindings_rc.clone();
            let entities = entities.clone();
            let devices = devices.clone();
            let rebuild = rebuild.clone();
            let sensor_combo = combo.clone();
            let area = area.clone();
            let ha_url = ha_url.clone();
            let ha_token = ha_token.clone();
            let ha_status = ha_status.clone();
            Rc::new(move |is_update: bool| {
                let cfg = HaCfg {
                    url: ha_url.text().trim().to_string(),
                    token: ha_token.text().trim().to_string(),
                };
                if !cfg.configured() {
                    ha_status.set_text("请填写 HA 地址和长期访问令牌");
                    return;
                }
                ha_status.set_text(if is_update {
                    "正在更新整个设备列表并同步卡片信息…"
                } else {
                    "正在拉取设备注册表与实时状态…"
                });
                #[allow(deprecated)]
                let (ctx, crx) = glib::MainContext::channel::<
                    Result<(Vec<HaEntity>, Vec<HaDevice>), String>,
                >(glib::Priority::default());
                {
                    let state = state.clone();
                    let bindings_rc = bindings_rc.clone();
                    let entities = entities.clone();
                    let devices = devices.clone();
                    let rebuild = rebuild.clone();
                    let sensor_combo = sensor_combo.clone();
                    let area = area.clone();
                    let ha_status = ha_status.clone();
                    crx.attach(None, move |res| {
                        match res {
                            Ok((entity_list, device_list)) => {
                                let old_devices = devices.borrow().clone();
                                *entities.borrow_mut() = entity_list.clone();
                                *devices.borrow_mut() = device_list.clone();
                                let n = device_list.len();
                                let added = device_list
                                    .iter()
                                    .filter(|d| !old_devices.iter().any(|o| o.id == d.id))
                                    .count();
                                let removed = old_devices
                                    .iter()
                                    .filter(|o| !device_list.iter().any(|d| d.id == o.id))
                                    .count();
                                let (total, auto_added, synced) = {
                                    let mut s = state.borrow_mut();
                                    let mut auto_added = 0usize;
                                    // 先保留本地列表中尚未保存的手动绑定，再用最新设备注册表同步
                                    let values = combo_bindings(&bindings_rc.borrow());
                                    for tile in &mut s.layout.tiles {
                                        if let Some(v) = values
                                            .iter()
                                            .find(|(id, _)| id == &tile.id)
                                            .and_then(|(_, v)| v.clone())
                                        {
                                            tile.entity_id = Some(v);
                                        }
                                    }
                                    let synced = ha_api::sync_layout_with_devices(
                                        &mut s.layout,
                                        &device_list,
                                    );
                                    if synced.changed > 0 {
                                        s.preview = s.layout.clone();
                                        populate_sensor_combo(&sensor_combo, &s.layout);
                                    }
                                    let all_unbound = !s.layout.tiles.is_empty()
                                        && s.layout.tiles.iter().all(|t| t.entity_id.is_none());
                                    if all_unbound {
                                        auto_added = regenerate_layout_from_devices(
                                            &mut s.layout,
                                            &device_list,
                                        );
                                        if auto_added > 0 {
                                            s.drag = None;
                                            s.preview = s.layout.clone();
                                            s.anim_from = vec![None; s.layout.tiles.len()];
                                            s.anim_start = Instant::now();
                                            populate_sensor_combo(&sensor_combo, &s.layout);
                                        }
                                    } else {
                                        s.preview = s.layout.clone();
                                    }
                                    (s.layout.tiles.len(), auto_added, synced)
                                };
                                rebuild();
                                area.queue_draw();
                                let mut extra = String::new();
                                if auto_added > 0 {
                                    extra.push_str(&format!(
                                        "；已按设备生成 {auto_added} 张主控卡片"
                                    ));
                                }
                                let prefix = if is_update {
                                    let mut parts = vec![format!("共 {n} 个设备")];
                                    if added > 0 {
                                        parts.push(format!("新增 {added} 台"));
                                    }
                                    if removed > 0 {
                                        parts.push(format!("移除 {removed} 台"));
                                    }
                                    if synced.renamed > 0 {
                                        parts.push(format!("更新 {} 个名称", synced.renamed));
                                    }
                                    if synced.changed > synced.renamed {
                                        parts.push(format!("同步 {} 张卡片实体", synced.changed));
                                    }
                                    format!(
                                        "已更新设备信息：{}；面板 {} 张卡片",
                                        parts.join("，"),
                                        total
                                    )
                                } else {
                                    format!("已连接，共 {n} 个设备，面板 {total} 张卡片")
                                };
                                ha_status.set_text(&format!("{prefix}{extra}"));
                            }
                            Err(e) => ha_status.set_text(&format!("连接失败：{e}")),
                        }
                        glib::ControlFlow::Continue
                    });
                }
                std::thread::spawn(move || {
                    let _ = ctx.send(ha_api::fetch_snapshot(&cfg));
                });
            })
        };
        {
            let refresh = refresh.clone();
            test_btn.connect_clicked(move |_| refresh(false));
        }
        {
            let refresh = refresh.clone();
            update_btn.connect_clicked(move |_| refresh(true));
        }

        body.add(&area);
        card.add(&body);

        let bottom_hint = gtk::Label::new(Some(
            "隐藏的设备仍占用原位置，避免重新显示时与其他卡片重叠；拖动到其他格可调整顺序和页面。",
        ));
        bottom_hint.set_xalign(0.0);
        bottom_hint.set_line_wrap(true);
        bottom_hint.style_context().add_class("lp-hint");
        card.add(&bottom_hint);

        card.add(&error);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btns.set_halign(gtk::Align::End);
        let reset = gtk::Button::with_label("清空布局");
        let cancel = gtk::Button::with_label("取消");
        let save = gtk::Button::with_label("保存并应用");
        btns.add(&reset);
        btns.add(&cancel);
        btns.add(&save);
        card.add(&btns);
        outer.add(&card);
        win.add(&outer);

        // combo 修改当前选择
        {
            let state = state.clone();
            combo.connect_changed(move |c| {
                if let Some(id) = c.active_id() {
                    let id = id.to_string();
                    // 内部刷新下拉项时 state 可能正被借用，此时由调用方同步 sensor_id
                    if let Ok(mut s) = state.try_borrow_mut() {
                        s.layout.sensor_id = if id == "__none__" { None } else { Some(id) };
                    }
                }
            });
        }

        let close: Rc<dyn Fn()> = {
            let win = win.clone();
            let on_close = Rc::new(on_close);
            Rc::new(move || {
                win.hide();
                on_close();
            })
        };
        {
            let close = close.clone();
            cancel.connect_clicked(move |_| close());
        }
        {
            let close = close.clone();
            win.connect_delete_event(move |_, _| {
                close();
                glib::Propagation::Stop
            });
        }
        {
            let close = close.clone();
            win.connect_key_press_event(move |_, ev| {
                if ev.keyval().name().as_deref() == Some("Escape") {
                    close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let state = state.clone();
            let combo2 = combo.clone();
            let area2 = area.clone();
            let error2 = error.clone();
            let rebuild2 = rebuild.clone();
            reset.connect_clicked(move |_| {
                let default = Layout::default();
                {
                    let mut s = state.borrow_mut();
                    s.layout = default.clone();
                    s.preview = default.clone();
                    s.drag = None;
                    s.anim_from = vec![None; default.tiles.len()];
                    s.anim_start = Instant::now();
                    populate_sensor_combo(&combo2, &s.layout);
                }
                error2.set_text("");
                rebuild2();
                area2.queue_draw();
            });
        }
        {
            let state = state.clone();
            let error = error.clone();
            let close = close.clone();
            let on_save = Rc::new(on_save);
            let bindings2 = bindings_rc.clone();
            let ha_url2 = ha_url.clone();
            let ha_token2 = ha_token.clone();
            save.connect_clicked(move |_| {
                let mut layout = state.borrow().layout.clone();
                let values = combo_bindings(bindings2.borrow().as_slice());
                for tile in &mut layout.tiles {
                    // 仅更新界面中存在绑定框的卡片；API 设备列表中的实体保持不变
                    if let Some((_, v)) = values.iter().find(|(id, _)| id == &tile.id) {
                        tile.entity_id = v.clone();
                    }
                }
                if let Err(e) = layout.validate() {
                    error.set_text(&format!("布局无效：{e}"));
                    return;
                }
                if let Err(e) = layout.save() {
                    error.set_text(&format!("保存失败：{e}"));
                    return;
                }
                let cfg = HaCfg {
                    url: ha_url2.text().trim().to_string(),
                    token: ha_token2.text().trim().to_string(),
                };
                if cfg.url.is_empty() != cfg.token.is_empty() {
                    error.set_text("HA 地址和长期访问令牌需同时填写，或都留空以关闭 HA");
                    return;
                }
                if !cfg.url.is_empty()
                    && !(cfg.url.starts_with("http://") || cfg.url.starts_with("https://"))
                {
                    error.set_text("HA 地址需以 http:// 或 https:// 开头");
                    return;
                }
                if let Err(e) = cfg.save() {
                    error.set_text(&format!("保存 HA 配置失败：{e}"));
                    return;
                }
                error.set_text("");
                on_save(layout, cfg);
                close();
            });
        }

        Self {
            win,
            state,
            combo,
            ha_url,
            ha_token,
            ha_status,
            rebuild,
            refresh,
            error,
            area,
        }
    }

    fn sync_widgets(&self, layout: &Layout) {
        populate_sensor_combo(&self.combo, layout);
        self.error.set_text("");
        self.area.queue_draw();
    }

    fn present(&self, token: Option<&str>) {
        self.win.set_keep_above(true);
        if !self.win.get_visible() {
            self.win.show_all();
        }
        self.win.deiconify();
        self.win.present();
        self.win.grab_focus();
        if let Some(g) = self.win.window() {
            g.raise();
        }
        if let Some(t) = token {
            self.win.set_startup_id(t);
        }
    }

    pub fn lower(&self) {
        self.win.set_keep_above(false);
        if let Some(g) = self.win.window() {
            g.lower();
        }
    }

    pub fn show_with_layout(&self, layout: &Layout, token: Option<&str>) {
        {
            let mut s = self.state.borrow_mut();
            s.layout = layout.clone();
            s.preview = layout.clone();
            s.drag = None;
            s.anim_from = vec![None; layout.tiles.len()];
            s.anim_start = Instant::now();
        }
        self.sync_widgets(layout);
        let cfg = HaCfg::load();
        self.ha_url.set_text(&cfg.url);
        self.ha_token.set_text(&cfg.token);
        (self.rebuild)();
        if cfg.configured() {
            (self.refresh)(false);
        } else {
            self.ha_status.set_text(
                "留空地址或令牌则关闭 HA；状态实时订阅，空调/加湿器/插座主开关会下发控制。",
            );
        }
        self.present(token);
    }
}
