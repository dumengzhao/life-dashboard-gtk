//! 通过 GitHub Releases 自更新（仓库公开，无需任何凭据，也不依赖有限流的 REST API）
use std::io::Read;
use std::path::PathBuf;

const REPO: &str = "dumengzhao/life-dashboard-gtk";
const APPIMAGE_NAME: &str = "LifeDashboard-x86_64.AppImage";
const UA: &str = "life-panel-updater";

/// 发布源根地址；LIFE_UPDATE_BASE 可覆盖（本地镜像、自建 CDN、自动化测试）
fn base() -> String {
    std::env::var("LIFE_UPDATE_BASE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("https://github.com/{REPO}"))
        .trim_end_matches('/')
        .to_string()
}

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
}

pub fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn parse_ver(s: &str) -> (Vec<u64>, bool) {
    let s = s.trim().trim_start_matches('v');
    // 有 '-' 表示预发布：数字段相同视为更旧
    let (core, pre) = match s.split_once('-') {
        Some((c, _)) => (c, true),
        None => (s, false),
    };
    (
        core.split(['.', '+'])
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect(),
        pre,
    )
}

/// latest 是否比 current 新（正式版 > 同号预发布版）
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (a, a_pre) = parse_ver(latest);
    let (b, b_pre) = parse_ver(current);
    if a != b {
        return a > b;
    }
    // 同号：正式版比预发布版新
    b_pre && !a_pre
}

pub fn latest_release() -> Result<Release, String> {
    // 刻意不走 api.github.com：匿名额度只有 60 次/小时，共享出口 IP 很容易被限流。
    // GitHub 的 /releases/latest 会 302 到 /releases/tag/<tag>，跟随重定向即可拿到版本号。
    let url = format!("{}/releases/latest", base());
    let resp = ureq::get(&url)
        .set("User-Agent", UA)
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .map_err(|e| format!("请求 GitHub 失败: {e}"))?;
    let final_url = resp.get_url().to_string();
    let tag = final_url
        .split("/tag/")
        .nth(1)
        .map(|s| s.split(['?', '#']).next().unwrap_or(s).trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("无法从 {final_url} 解析版本号"))?;
    let asset = format!("{}/releases/download/{tag}/{APPIMAGE_NAME}", base());

    // 用 HEAD 拿真实大小（跟随重定向到资产存储），用于下载后的完整性检查
    let size = ureq::head(&asset)
        .set("User-Agent", UA)
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .ok()
        .and_then(|r| {
            r.header("Content-Length")
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
        .unwrap_or(0);

    Ok(Release {
        version: tag,
        url: asset,
        size,
    })
}

/// 新文件能否正常跑起来（只跑 --version，不连网、不开窗口）
fn smoke_ok(path: &std::path::Path) -> bool {
    use std::process::{Command, Stdio};
    let mut child = match Command::new(path)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(_) => return false,
        }
    }
}

/// 当前可执行文件如果不是 AppImage（比如用 deb 安装），返回 None
pub fn appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

/// 下载 -> 校验 -> 原子替换。返回被替换的 AppImage 路径
pub fn download_and_apply(rel: &Release) -> Result<PathBuf, String> {
    let target = appimage_path().ok_or("当前不是 AppImage 运行（deb 安装请用 apt 升级）")?;
    if rel.url.is_empty() {
        return Err("Release 没有可下载的地址".into());
    }
    let resp = ureq::get(&rel.url)
        .set("User-Agent", UA)
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .map_err(|e| format!("下载失败: {e}"))?;
    let mut buf: Vec<u8> = Vec::with_capacity(rel.size as usize + 4096);
    resp.into_reader()
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取下载内容失败: {e}"))?;

    if rel.size > 0 && buf.len() as u64 != rel.size {
        return Err(format!(
            "文件大小不符：期望 {} 实际 {}（下载可能被截断）",
            rel.size,
            buf.len()
        ));
    }
    // AppImage 至少 1 MB，太小基本可以判定不是有效包
    if buf.len() < 1024 * 1024 {
        return Err(format!("下载内容过小（{} 字节），已丢弃", buf.len()));
    }

    let tmp = target.with_extension("new");
    std::fs::write(&tmp, &buf).map_err(|e| format!("写入临时文件失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    // 替换前先让新文件自报一次版本，跑不起来就绝不覆盖现有包
    eprintln!(
        "[update] 下载完成 {} 字节（期望 {}），开始自检",
        buf.len(),
        rel.size
    );
    if !smoke_ok(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err("新版本自检失败（无法运行），已保留现有版本".into());
    }
    eprintln!("[update] 自检通过，替换 {}", target.display());
    // rename 是原子的：正在运行的 AppImage（旧 inode）不受影响
    std::fs::rename(&tmp, &target).map_err(|e| format!("替换失败: {e}"))?;
    Ok(target)
}

/// 更新完成后重启：systemd 托管时交给 systemd；否则重新拉起自身并退出
pub fn restart(target: &std::path::Path) {
    if std::env::var_os("INVOCATION_ID").is_some() {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "restart", "life-panel"])
            .spawn();
    } else {
        let _ = std::process::Command::new(target).spawn();
        gtk::main_quit();
    }
}