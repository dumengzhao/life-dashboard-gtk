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

/// deb 包文件名里的架构
fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86" => "i386",
        _ => "amd64",
    }
}

/// 按当前运行形态选择要下载的发布资产：AppImage 更新自身，deb/其它安装更新 deb 里的二进制
fn asset_name(tag: &str) -> String {
    if appimage_path().is_some() {
        APPIMAGE_NAME.to_string()
    } else {
        format!(
            "life-panel_{}_{}.deb",
            tag.trim_start_matches('v'),
            deb_arch()
        )
    }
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
        .map(|s| {
            s.split(['?', '#'])
                .next()
                .unwrap_or(s)
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("无法从 {final_url} 解析版本号"))?;
    let asset = format!("{}/releases/download/{}/{}", base(), tag, asset_name(&tag));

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

/// 新文件能否正常跑起来并报出期望版本（只跑 --version，不连网、不开窗口）
fn smoke_ok(path: &std::path::Path, expected: &str) -> bool {
    use std::process::{Command, Stdio};
    let mut child = match Command::new(path)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    return false;
                }
                let mut out = String::new();
                if let Some(mut r) = child.stdout.take() {
                    let _ = r.read_to_string(&mut out);
                }
                return out.contains(expected.trim().trim_start_matches('v'));
            }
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

/// 当前可执行文件如果是 AppImage，返回其路径
pub fn appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "无法确定用户主目录（HOME 为空）".to_string())
}

/// 更新落点：AppImage 替换自身；家目录内运行的可执行文件直接替换；系统目录安装（deb）落到用户目录
fn update_target() -> Result<PathBuf, String> {
    if let Some(p) = appimage_path() {
        return Ok(p);
    }
    let cur = std::env::current_exe().map_err(|e| format!("无法定位当前程序: {e}"))?;
    let home = home_dir()?;
    let user_bin = home.join(".local").join("bin").join("life-panel");
    if cur == user_bin || cur.starts_with(&home) {
        Ok(cur)
    } else {
        Ok(user_bin)
    }
}

fn download(rel: &Release) -> Result<Vec<u8>, String> {
    if rel.url.is_empty() {
        return Err("Release 没有可下载的地址".into());
    }
    let resp = ureq::get(&rel.url)
        .set("User-Agent", UA)
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .map_err(|e| format!("下载失败: {e}"))?;
    let mut buf: Vec<u8> = Vec::with_capacity(rel.size.min(64 * 1024 * 1024) as usize + 4096);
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
    Ok(buf)
}

/// 从下载的 deb 中解出新的可执行文件（不需要 root，也不调用 apt）
fn extract_deb_binary(deb: &[u8]) -> Result<Vec<u8>, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "life-panel-update-{}-{}",
        std::process::id(),
        stamp
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    let deb_path = dir.join("pkg.deb");
    let result = (|| -> Result<Vec<u8>, String> {
        std::fs::write(&deb_path, deb).map_err(|e| format!("写入临时 deb 失败: {e}"))?;
        let out = std::process::Command::new("dpkg-deb")
            .arg("-x")
            .arg(&deb_path)
            .arg(&dir)
            .output()
            .map_err(|e| format!("无法执行 dpkg-deb: {e}"))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(format!("解包 deb 失败: {msg}"));
        }
        let candidates = [
            dir.join("usr/lib/life-panel/life-panel"),
            dir.join("usr/bin/life-panel"),
        ];
        let payload = candidates
            .iter()
            .find(|p| p.is_file())
            .ok_or_else(|| "deb 里找不到 life-panel 可执行文件".to_string())?;
        std::fs::read(payload).map_err(|e| format!("读取 deb 内程序失败: {e}"))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// 下载 -> 校验 -> 解包/自检 -> 原子替换。返回被替换（或写入）的路径
pub fn download_and_apply(rel: &Release) -> Result<PathBuf, String> {
    let is_appimage = appimage_path().is_some();
    let target = update_target()?;
    let buf = download(rel)?;

    // 太小基本可以判定不是有效包
    let min_size = if is_appimage { 1024 * 1024 } else { 256 * 1024 };
    if buf.len() < min_size {
        return Err(format!("下载内容过小（{} 字节），已丢弃", buf.len()));
    }

    let downloaded = buf.len();
    let payload = if is_appimage {
        buf
    } else {
        eprintln!("[update] 下载完成 {} 字节，开始解包 deb", downloaded);
        extract_deb_binary(&buf)?
    };

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败: {e}"))?;
    }
    let tmp = target.with_extension("new");
    std::fs::write(&tmp, &payload).map_err(|e| format!("写入临时文件失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    // 替换前先让新文件自报一次版本，跑不起来或版本不符就绝不覆盖现有包
    eprintln!(
        "[update] 下载完成 {} 字节（期望 {}），开始自检",
        downloaded, rel.size
    );
    if !smoke_ok(&tmp, &rel.version) {
        let _ = std::fs::remove_file(&tmp);
        return Err("新版本自检失败（无法运行或版本不符），已保留现有版本".into());
    }
    eprintln!("[update] 自检通过，替换 {}", target.display());
    // rename 是原子的：正在运行的旧程序（旧 inode）不受影响
    std::fs::rename(&tmp, &target).map_err(|e| format!("替换失败: {e}"))?;
    Ok(target)
}

/// 更新完成后重启：systemd 托管时交给 systemd；否则重新拉起自身并退出。
/// 拉起失败时保留当前进程，避免面板直接消失。
pub fn restart(target: &std::path::Path) {
    if std::env::var_os("INVOCATION_ID").is_some() {
        match std::process::Command::new("systemctl")
            .args(["--user", "restart", "life-panel"])
            .spawn()
        {
            Ok(_) => {}
            Err(e) => eprintln!("[update] 无法调用 systemctl 重启：{e}（下次启动生效）"),
        }
    } else {
        match std::process::Command::new(target).spawn() {
            Ok(_) => gtk::main_quit(),
            Err(e) => eprintln!("[update] 无法启动新版本 {e}，保留当前进程继续运行"),
        }
    }
}
