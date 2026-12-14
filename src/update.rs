//! 通过 GitHub Releases 自更新（仓库公开，无需任何凭据，也不依赖有限流的 REST API）
use std::io::Read;
use std::path::PathBuf;

const REPO: &str = "dumengzhao/life-dashboard-gtk";
const APPIMAGE_NAME: &str = "LifeDashboard-x86_64.AppImage";
const UA: &str = "life-panel-updater";

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

pub fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

/// latest 是否比 current 新（按数字段比较，忽略预发布后缀）
pub fn is_newer(latest: &str, current: &str) -> bool {
    parse_ver(latest) > parse_ver(current)
}

pub fn latest_release() -> Result<Release, String> {
    // 刻意不走 api.github.com：匿名额度只有 60 次/小时，共享出口 IP 很容易被限流。
    // GitHub 的 /releases/latest 会 302 到 /releases/tag/<tag>，跟随重定向即可拿到版本号。
    let url = format!("https://github.com/{REPO}/releases/latest");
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
    let asset = format!("https://github.com/{REPO}/releases/download/{tag}/{APPIMAGE_NAME}");
    Ok(Release {
        version: tag,
        url: asset,
        size: 0,
        digest: None,
    })
}

/// 当前可执行文件如果不是 AppImage（比如用 deb 安装），返回 None
pub fn appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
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
        return Err(format!("文件大小不符：期望 {} 实际 {}", rel.size, buf.len()));
    }
    if let Some(digest) = &rel.digest {
        let got = format!("sha256:{}", sha256_hex(&buf));
        if !digest.eq_ignore_ascii_case(&got) {
            return Err("sha256 校验失败，已丢弃下载文件".into());
        }
    }

    let tmp = target.with_extension("new");
    std::fs::write(&tmp, &buf).map_err(|e| format!("写入临时文件失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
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