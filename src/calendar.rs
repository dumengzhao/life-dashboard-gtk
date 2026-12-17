//! 月历模型：农历/节气/节日（tyme4rs）
use tyme4rs::tyme::solar::{SolarDay, SolarMonth};
use tyme4rs::tyme::{Culture, Tyme};

pub const ZODIAC: [&str; 12] = ["鼠", "牛", "虎", "兔", "龍", "蛇", "馬", "羊", "猴", "雞", "狗", "豬"];

const WEEKDAY_CN: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub fn weekday_cn() -> [&'static str; 7] {
    WEEKDAY_CN
}

/// 公历 -> 周几（周日/周一...），与 get_name 的周一=1 口径一致的文字版本
pub fn weekday_name(y: i32, m: i32, d: i32) -> &'static str {
    match weekday_mon1(y, m, d) {
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        6 => "周六",
        _ => "周日",
    }
}

/// 补充节日：国内纪念日（M-D 索引）
fn extra_domestic() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("4-24", &["中国航天日"]),
        ("4-30", &["全国交通安全反思日"]),
        ("6-6", &["全国爱眼日"]),
        ("6-11", &["中国人口日"]),
        ("6-25", &["全国土地日"]),
        ("8-8", &["全民健身日"]),
        ("8-19", &["中国医师节"]),
        ("8-22", &["邓小平诞辰纪念日"]),
        ("9-3", &["抗日战争胜利纪念日"]),
        ("9-5", &["中华慈善日"]),
        ("9-9", &["毛泽东逝世纪念日"]),
        ("9-18", &["九一八事变纪念日"]),
        ("9-20", &["全国爱牙日"]),
        ("9-30", &["烈士纪念日"]),
        ("11-8", &["中国记者节"]),
        ("11-9", &["全国消防安全日"]),
        ("12-2", &["全国交通安全日"]),
        ("12-4", &["国家宪法日"]),
        ("12-13", &["南京大屠杀死难者国家公祭日"]),
        ("12-26", &["毛泽东诞辰纪念日"]),
    ]
}

/// 补充节日：国际/世界节日
fn extra_world() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("1-27", &["国际大屠杀纪念日"]),
        ("2-2", &["世界湿地日"]),
        ("2-10", &["国际气象节"]),
        ("3-3", &["世界野生动植物日"]),
        ("3-15", &["国际消费者权益日"]),
        ("3-21", &["世界森林日", "世界睡眠日", "国际消除种族歧视日"]),
        ("3-22", &["世界水日"]),
        ("3-23", &["世界气象日"]),
        ("3-24", &["世界防治结核病日"]),
        ("4-2", &["世界自闭症日"]),
        ("4-7", &["世界卫生日"]),
        ("4-22", &["世界地球日"]),
        ("4-23", &["世界读书日"]),
        ("4-26", &["世界知识产权日"]),
        ("5-3", &["世界新闻自由日"]),
        ("5-8", &["世界红十字日"]),
        ("5-12", &["国际护士节"]),
        ("5-15", &["国际家庭日"]),
        ("5-17", &["世界电信日"]),
        ("5-18", &["国际博物馆日"]),
        ("5-20", &["世界计量日"]),
        ("5-22", &["国际生物多样性日"]),
        ("5-31", &["世界无烟日"]),
        ("6-5", &["世界环境日"]),
        ("6-8", &["世界海洋日"]),
        ("6-14", &["世界献血者日"]),
        ("6-17", &["世界防治荒漠化日"]),
        ("6-20", &["世界难民日"]),
        ("6-21", &["国际瑜伽日"]),
        ("6-26", &["国际禁毒日"]),
        ("7-11", &["世界人口日"]),
        ("7-18", &["曼德拉国际日"]),
        ("7-30", &["国际友谊日"]),
        ("8-12", &["国际青年日"]),
        ("8-19", &["世界人道主义日"]),
        ("9-8", &["国际扫盲日"]),
        ("9-14", &["世界清洁地球日"]),
        ("9-15", &["国际民主日"]),
        ("9-16", &["国际臭氧层保护日"]),
        ("9-21", &["国际和平日"]),
        ("9-27", &["世界旅游日"]),
        ("10-4", &["世界动物日"]),
        ("10-9", &["世界邮政日"]),
        ("10-10", &["世界精神卫生日"]),
        ("10-13", &["国际减灾日"]),
        ("10-15", &["国际盲人节"]),
        ("10-16", &["世界粮食日"]),
        ("10-17", &["国际消除贫困日"]),
        ("10-24", &["联合国日"]),
        ("10-31", &["世界城市日", "世界勤俭日"]),
        ("11-1", &["万圣节"]),
        ("11-14", &["联合国糖尿病日"]),
        ("11-17", &["国际大学生节"]),
        ("11-19", &["世界厕所日"]),
        ("11-21", &["世界问候日"]),
        ("11-25", &["国际消除对妇女暴力日"]),
        ("12-1", &["世界艾滋病日"]),
        ("12-3", &["国际残疾人日"]),
        ("12-5", &["国际志愿者日"]),
        ("12-9", &["国际反腐败日"]),
        ("12-10", &["世界人权日"]),
        ("12-11", &["国际山岳日"]),
        ("12-21", &["国际篮球日"]),
        ("12-25", &["圣诞节"]),
    ]
}

fn lookup(table: &[(&str, &[&str])], key: &str) -> Vec<String> {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// 周一=1 .. 周日=7
fn weekday_mon1(year: i32, month: i32, day: i32) -> i32 {
    // Sakamoto 算法，0=周日
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    if month < 3 {
        y -= 1;
    }
    let w = (y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day) % 7;
    if w == 0 {
        7
    } else {
        w
    }
}

#[derive(Clone)]
pub struct Cell {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub in_month: bool,
    pub is_today: bool,
    /// 节假日/周末 -> #4fc3f7
    pub accent: bool,
    pub lunar: String,
    pub key: String,
}

pub struct Month {
    pub cells: Vec<Cell>,
    pub month: i32,
    pub today_info: String,
    pub zodiac_current: usize,
}

fn day_cell(
    solar: &SolarDay,
    view_y: i32,
    view_m: i32,
    today_y: i32,
    today_m: i32,
    today_d: i32,
) -> Cell {
    let y = solar.get_year() as i32;
    let m = solar.get_month() as i32;
    let d = solar.get_day() as i32;
    let wd = weekday_mon1(y, m, d); // 1..7

    let lunar = solar.get_lunar_day();
    let lunar_fest = lunar.get_festival().map(|f| f.get_name()).unwrap_or_default();

    // 节气日：与昨天比较节气名
    let term_today = solar.get_term().get_name();
    let term_yesterday = solar.next(-1).get_term().get_name();
    let term = if term_today != term_yesterday { term_today } else { String::new() };

    let solar_fest = solar.get_festival().map(|f| f.get_name()).unwrap_or_default();

    let key_md = format!("{}-{}", m, d);
    let mut lunar_items: Vec<String> = Vec::new();
    if !lunar_fest.is_empty() {
        lunar_items.push(lunar_fest.clone());
    }
    if !term.is_empty() && !lunar_fest.contains(&term) {
        lunar_items.push(term);
    }

    let mut domestic: Vec<String> = Vec::new();
    if !solar_fest.is_empty() {
        domestic.push(solar_fest);
    }
    for n in lookup(extra_domestic(), &key_md) {
        if !domestic.contains(&n) {
            domestic.push(n);
        }
    }

    let mut world: Vec<String> = Vec::new();
    for n in lookup(extra_world(), &key_md) {
        if !world.contains(&n) {
            world.push(n);
        }
    }

    let mut names: Vec<String> = Vec::new();
    for n in lunar_items.into_iter().chain(domestic).chain(world) {
        if !names.contains(&n) {
            names.push(n);
        }
    }

    let lunar_text = if names.is_empty() {
        lunar.get_name()
    } else {
        names.join("  ")
    };

    let in_month = y == view_y && m == view_m;
    let is_today = y == today_y && m == today_m && d == today_d;

    let is_weekend = wd == 6 || wd == 7;
    let is_holiday = solar.get_legal_holiday().is_some();

    Cell {
        year: y,
        month: m,
        day: d,
        in_month,
        is_today,
        accent: is_weekend || is_holiday,
        lunar: lunar_text,
        key: format!("{}-{}-{}", y, m, d),
    }
}

/// 「今日信息」文案：独立于正在浏览的月份计算，翻到其他月份时仍显示真实今天。
fn today_info_for(y: i32, m: i32, d: i32) -> String {
    let Some(solar) = SolarMonth::from_ym(y as isize, m as usize)
        .get_days()
        .into_iter()
        .find(|s| s.get_day() as i32 == d)
    else {
        return String::new();
    };
    let lunar = solar.get_lunar_day();
    let cyc = solar.get_sixty_cycle_day().get_year();
    format!(
        "{}/{}/{} {}{}•{}({})年",
        y,
        m,
        d,
        lunar.get_lunar_month().get_name(),
        lunar.get_name(),
        cyc.get_name(),
        cyc.get_earth_branch().get_zodiac().get_name()
    )
}

/// 以「今天」当前月构建（旧调用方 / dump / 示例用）。
pub fn build(year: i32, month: i32, day: i32) -> Month {
    build_view(year, month, year, month, day)
}

/// 按要显示的月份构建日历：`view_y/view_m` 是正在浏览的月（决定月网格与生肖），
/// `today_*` 是真实今天（只用于今日标记与「今日信息」，翻月后保持不变）。
pub fn build_view(
    view_y: i32,
    view_m: i32,
    today_y: i32,
    today_m: i32,
    today_d: i32,
) -> Month {
    let cur = SolarMonth::from_ym(view_y as isize, view_m as usize);
    let (py, pm) = if view_m == 1 {
        (view_y - 1, 12)
    } else {
        (view_y, view_m - 1)
    };
    let (ny, nm) = if view_m == 12 {
        (view_y + 1, 1)
    } else {
        (view_y, view_m + 1)
    };
    let prev = SolarMonth::from_ym(py as isize, pm as usize);
    let next = SolarMonth::from_ym(ny as isize, nm as usize);

    let prev_days = prev.get_days();
    let cur_days = cur.get_days();
    let next_days = next.get_days();

    let lead = (weekday_mon1(view_y, view_m, 1) - 1) as usize;

    let mut cells: Vec<Cell> = Vec::with_capacity(42);
    if lead > 0 {
        let start = prev_days.len().saturating_sub(lead);
        for d in &prev_days[start..] {
            cells.push(day_cell(
                d, view_y, view_m, today_y, today_m, today_d,
            ));
        }
    }
    for d in &cur_days {
        cells.push(day_cell(
            d, view_y, view_m, today_y, today_m, today_d,
        ));
    }
    let rest = 42usize.saturating_sub(cells.len());
    for d in next_days.iter().take(rest) {
        cells.push(day_cell(
            d, view_y, view_m, today_y, today_m, today_d,
        ));
    }

    let zodiac_current = (((today_y - 4) % 12 + 12) % 12) as usize;

    Month {
        cells,
        month: view_m,
        today_info: today_info_for(today_y, today_m, today_d),
        zodiac_current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_view_keeps_real_today_info_when_browsing_other_month() {
        let m = build_view(2026, 11, 2026, 12, 17);
        assert_eq!(m.month, 11);
        assert!(m.today_info.starts_with("2026/12/17"), "{}", m.today_info);
        assert!(m.cells.iter().all(|c| !c.is_today));
        assert_eq!(m.zodiac_current, 6, "2026 丙午马年");
    }

    #[test]
    fn build_view_marks_today_only_in_real_today() {
        let m = build_view(2026, 12, 2026, 12, 17);
        let today: Vec<_> = m.cells.iter().filter(|c| c.is_today).collect();
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].key, "2026-12-17");
        assert!(m.today_info.starts_with("2026/12/17"));
    }

    #[test]
    fn build_view_marks_today_in_adjacent_grid_days_and_keeps_zodiac() {
        // 2026-12-01 落在 2026 年 11 月月历的尾随格里：仍应标记今日，但 in_month 为 false
        let m = build_view(2026, 11, 2026, 12, 1);
        let today: Vec<_> = m.cells.iter().filter(|c| c.is_today).collect();
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].key, "2026-12-1");
        assert!(!today[0].in_month);
        assert!(m.today_info.starts_with("2026/12/1"));
        // 翻到其他年份浏览时，右侧生肖仍按真实今天年份高亮
        let other = build_view(2025, 6, 2026, 12, 1);
        assert_eq!(other.zodiac_current, m.zodiac_current);
    }
}
