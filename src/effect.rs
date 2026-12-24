//! 天气特效：下雨 / 下雪的全屏粒子层（纯 Cairo，无额外依赖）
//! 只在当前天气匹配雨/雪时启用，由主循环按 15 fps 推进并重绘。
use gtk::cairo;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    None,
    Rain,
    Snow,
    Sleet,
}

impl Kind {
    /// 从和风天气图标码 + 文案判断（3xx=雨，4xx=雪，404/405/456/457=雨夹雪）
    pub fn from_weather(icon: &str, text: &str) -> Kind {
        let code: u32 = icon.trim().parse().unwrap_or(0);
        let rain_code = (300..=399).contains(&code);
        let snow_code = (400..=499).contains(&code);
        let rain_text = text.contains('雨');
        let snow_text = text.contains('雪') || text.contains("霰") || text.contains("冰粒");
        let rain = rain_code || rain_text;
        let snow = snow_code || snow_text;
        match (rain, snow) {
            (true, true) => Kind::Sleet,
            (true, false) => Kind::Rain,
            (false, true) => Kind::Snow,
            (false, false) => Kind::None,
        }
    }
}

fn rnd(seed: &mut u32) -> f64 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f64 / 16_777_216.0
}

struct Drop {
    x: f64,
    y: f64,
    len: f64,
    speed: f64,
}

struct Flake {
    x: f64,
    y: f64,
    /// 圆点雪花为半径；晶体雪花为六条主臂的长度
    r: f64,
    speed: f64,
    phase: f64,
    rot: f64,
    spin: f64,
    /// 0 = 远处小圆点；1/2/3 = 不同分叉的六角雪花
    shape: u8,
}

pub struct Effect {
    pub kind: Kind,
    rain: Vec<Drop>,
    snow: Vec<Flake>,
    w: f64,
    h: f64,
    t: f64,
    seed: u32,
}

impl Effect {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() ^ (d.as_secs() as u32).rotate_left(7))
            .unwrap_or(0x5eed_1234);
        Self {
            kind: Kind::None,
            rain: Vec::new(),
            snow: Vec::new(),
            w: 0.0,
            h: 0.0,
            t: 0.0,
            seed,
        }
    }

    fn rand(&mut self) -> f64 {
        // LCG，够用且零依赖
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.seed >> 8) as f64 / 16_777_216.0
    }

    pub fn set_kind(&mut self, kind: Kind) {
        if kind == self.kind {
            return;
        }
        self.kind = kind;
        self.spawn();
    }

    pub fn set_size(&mut self, w: f64, h: f64) {
        if (self.w - w).abs() < 1.0 && (self.h - h).abs() < 1.0 {
            return;
        }
        self.w = w;
        self.h = h;
        self.spawn();
    }

    fn spawn(&mut self) {
        self.rain.clear();
        self.snow.clear();
        let (w, h) = (self.w.max(1.0), self.h.max(1.0));
        if matches!(self.kind, Kind::Rain | Kind::Sleet) {
            let n = ((w * h / 7000.0) as usize).clamp(150, 320);
            for _ in 0..n {
                let x = self.rand() * w;
                let y = self.rand() * h;
                let len = 13.0 + self.rand() * 20.0;
                let speed = 700.0 + self.rand() * 420.0;
                self.rain.push(Drop { x, y, len, speed });
            }
        }
        if matches!(self.kind, Kind::Snow | Kind::Sleet) {
            let n = ((w * h / 16000.0) as usize).clamp(80, 180);
            for _ in 0..n {
                let x = self.rand() * w;
                let y = self.rand() * h;
                // 大部分是近处六角晶体，少量远处小圆点，形成远近层次
                let (r, shape) = if self.rand() < 0.42 {
                    (0.6 + self.rand() * 1.3, 0)
                } else {
                    let r = 2.0 + self.rand() * 3.8;
                    let shape = 1 + (self.rand() * 3.0) as u8;
                    (r, shape.min(3))
                };
                let speed = 36.0 + r * 12.0 + self.rand() * 36.0;
                let phase = self.rand() * std::f64::consts::TAU;
                let rot = self.rand() * std::f64::consts::TAU;
                let spin = (self.rand() - 0.5) * 0.9;
                self.snow.push(Flake {
                    x,
                    y,
                    r,
                    speed,
                    phase,
                    rot,
                    spin,
                    shape,
                });
            }
        }
    }

    pub fn update(&mut self, dt: f64) {
        if self.kind == Kind::None {
            return;
        }
        self.t += dt;
        let (w, h) = (self.w, self.h);
        let mut seed = self.seed;
        if !self.rain.is_empty() {
            for d in &mut self.rain {
                d.y += d.speed * dt;
                if d.y - d.len > h {
                    d.y = -d.len;
                    d.x = rnd(&mut seed) * w;
                }
            }
        }
        if !self.snow.is_empty() {
            let t = self.t;
            for f in &mut self.snow {
                f.y += f.speed * dt;
                let sway = 9.0 + f.r * 2.2;
                f.x += (t * 1.3 + f.phase).sin() * sway * dt;
                f.rot += f.spin * dt;
                if f.y - f.r > h {
                    f.y = -f.r;
                    f.x = rnd(&mut seed) * w;
                }
                if f.x < -10.0 {
                    f.x = w + 5.0;
                } else if f.x > w + 10.0 {
                    f.x = -5.0;
                }
            }
        }
        self.seed = seed;
    }

    pub fn draw(&self, cr: &cairo::Context, dark: bool) {
        if std::env::var_os("LIFE_DEBUG").is_some() {
            eprintln!(
                "[effect] kind={:?} rain={} snow={} size={}x{}",
                self.kind,
                self.rain.len(),
                self.snow.len(),
                self.w,
                self.h
            );
        }
        if self.kind == Kind::None {
            return;
        }
        cr.save().ok();

        if !self.rain.is_empty() {
            // 雨：细长斜线，透明度低，保证文字可读
            if dark {
                cr.set_source_rgba(0.80, 0.88, 1.0, 0.46);
            } else {
                cr.set_source_rgba(0.18, 0.28, 0.44, 0.34);
            }
            cr.set_line_width(1.4);
            for d in &self.rain {
                cr.move_to(d.x, d.y);
                cr.line_to(d.x - d.len * 0.18, d.y + d.len);
            }
            cr.stroke().ok();
        }

        if !self.snow.is_empty() {
            let tau = std::f64::consts::TAU;
            // 远处小圆点：低透明度，作为背景雪雾
            let dot_a = if dark { 0.55 } else { 0.72 };
            cr.set_source_rgba(1.0, 1.0, 1.0, dot_a);
            for f in &self.snow {
                if f.shape == 0 {
                    cr.new_sub_path();
                    cr.arc(f.x, f.y, f.r, 0.0, tau);
                }
            }
            cr.fill().ok();

            // 近处雪花：六角主臂 + 两侧斜分叉，不同形状/旋转/飘移
            let flake_a = if dark { 0.82 } else { 0.94 };
            cr.save().ok();
            cr.set_source_rgba(1.0, 1.0, 1.0, flake_a);
            cr.set_line_width(1.0);
            let mut has_crystal = false;
            for f in &self.snow {
                if f.shape == 0 {
                    continue;
                }
                has_crystal = true;
                let l = f.r;
                // 三种分叉形态：1=中段一对；2=近梢一对；3=两对分叉
                let branches: &[(f64, f64)] = if l < 3.2 {
                    &[(0.62, 0.30)]
                } else {
                    match f.shape {
                        1 => &[(0.60, 0.32)],
                        2 => &[(0.78, 0.34)],
                        _ => &[(0.50, 0.32), (0.78, 0.24)],
                    }
                };
                for k in 0..6 {
                    let a = f.rot + k as f64 * tau / 6.0;
                    let (ca, sa) = (a.cos(), a.sin());
                    cr.move_to(f.x, f.y);
                    cr.line_to(f.x + ca * l, f.y + sa * l);
                    for &(along, frac) in branches {
                        let bx = f.x + ca * l * along;
                        let by = f.y + sa * l * along;
                        let bl = l * frac;
                        for sign in [-1.0, 1.0] {
                            let ba = a + sign * std::f64::consts::FRAC_PI_3;
                            cr.move_to(bx, by);
                            cr.line_to(bx + ba.cos() * bl, by + ba.sin() * bl);
                        }
                    }
                }
            }
            if has_crystal {
                cr.stroke().ok();
                // 花心小亮点
                for f in &self.snow {
                    if f.shape != 0 {
                        cr.new_sub_path();
                        cr.arc(f.x, f.y, (0.35 + f.r * 0.12).min(1.1), 0.0, tau);
                    }
                }
                cr.fill().ok();
            }
            cr.restore().ok();
        }

        cr.restore().ok();
    }
}
#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn weather_mapping() {
        assert_eq!(Kind::from_weather("305", "小雨"), Kind::Rain);
        assert_eq!(Kind::from_weather("400", "小雪"), Kind::Snow);
        assert_eq!(Kind::from_weather("404", "雨夹雪"), Kind::Sleet);
        assert_eq!(Kind::from_weather("104", "阴"), Kind::None);
        assert_eq!(Kind::from_weather("100", "晴"), Kind::None);
        // 图标码缺失时看文案
        assert_eq!(Kind::from_weather("", "雷阵雨"), Kind::Rain);
        assert_eq!(Kind::from_weather("", "大雪"), Kind::Snow);
    }
}
